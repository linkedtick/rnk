/* Minecraft Bedrock Injector — Win32 GUI.
 *
 * Dark-themed window (the earlier build drew white text on the default
 * white window background — that was the "white screen"): we fill the
 * client area ourselves and draw light text on it.
 *
 * Layout:
 *   [ CPU status line ]
 *   [ Process:  combo v] [Refresh]
 *   [ DLL:      edit   ] [Browse]
 *   [ Inject ]   [ status ]
 *   [ log multiline edit                    ]
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <commdlg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "pe.h"
#include "avx.h"
#include "inject.h"

#define ID_BROWSE   1001
#define ID_INJECT   1002
#define ID_REFRESH  1003
#define ID_TARGET   1004
#define ID_DLLPATH  1005
#define ID_LOG      1006

static char g_dllPath[MAX_PATH] = "";

#define WM_APP_LOG    (WM_APP + 1)   /* lParam = heap string */
#define WM_APP_DONE   (WM_APP + 2)   /* lParam = heap InjectResult */

static HWND g_hCombo, g_hDllEdit, g_hLog, g_hBtnInject, g_hBtnRefresh,
           g_hStatus;
static HBRUSH g_bgBrush, g_logBrush, g_ctlBrush;
static char g_cpuLine[256];
static volatile LONG g_busy = 0;

/* ------------------------------- colors --------------------------------- */
#define CLR_BG     RGB(24, 26, 32)
#define CLR_TEXT   RGB(230, 232, 238)
#define CLR_DIM    RGB(150, 155, 168)
#define CLR_ACCENT RGB(0, 170, 120)
#define CLR_LOGBG  RGB(14, 15, 19)
#define CLR_CTLBG  RGB(36, 39, 48)
#define CLR_ERR    RGB(255, 110, 110)

/* ------------------------------- helpers -------------------------------- */

static void logAppend(const char* msg) {
    if (!g_hLog) return;
    int len = GetWindowTextLengthA(g_hLog);
    SendMessageA(g_hLog, EM_SETSEL, (WPARAM)len, (LPARAM)len);
    SendMessageA(g_hLog, EM_REPLACESEL, FALSE, (LPARAM)msg);
    SendMessageA(g_hLog, EM_SCROLLCARET, 0, 0);
}

/* The worker posts to the main window (workers have no window of their own). */
static HWND g_hMain = NULL;

static void workerLog2(void* ctx, const char* msg) {
    (void)ctx;
    size_t n = strlen(msg) + 3;
    char* s = (char*)malloc(n);
    if (!s) return;
    snprintf(s, n, "%s\r\n", msg);
    PostMessageA(g_hMain, WM_APP_LOG, 0, (LPARAM)s);
}

static void setCpuLine(void) {
    CpuFeatures f = cpuFeatures();
    snprintf(g_cpuLine, sizeof(g_cpuLine),
             "CPU:  SSE4.2 %s   |   AVX %s%s   |   translation %s",
             f.sse42 ? "YES" : "NO",
             f.avx ? "YES" : "NO",
             f.avx ? (f.avxOs ? " (OS enabled)" : " (OS disabled)") : "",
             (!f.avxOs) ? "ACTIVE (AVX -> SSE4.2)"
                        : "not needed (CPU runs AVX natively)");
}

/* --------------------------- DLL file picker ----------------------------- */

static void browseDll(HWND hwnd) {
    char file[MAX_PATH] = "";
    OPENFILENAMEA ofn;
    memset(&ofn, 0, sizeof(ofn));
    ofn.lStructSize = sizeof(ofn);
    ofn.hwndOwner = hwnd;
    ofn.lpstrFilter = "DLL files (*.dll)\0*.dll\0All files (*.*)\0*.*\0";
    ofn.lpstrFile = file;
    ofn.nMaxFile = MAX_PATH;
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;
    ofn.lpstrDefExt = "dll";
    if (GetOpenFileNameA(&ofn)) {
        SetWindowTextA(g_hDllEdit, file);

        /* pre-scan the DLL so the user sees AVX stats before injecting */
        size_t n = 0;
        FILE* fp = fopen(file, "rb");
        if (fp) {
            fseek(fp, 0, SEEK_END);
            long sz = ftell(fp);
            fseek(fp, 0, SEEK_SET);
            if (sz > 0 && sz <= 64L * 1024 * 1024) {
                uint8_t* buf = (uint8_t*)malloc((size_t)sz);
                if (buf && fread(buf, 1, (size_t)sz, fp) == (size_t)sz) {
                    char err[160];
                    AvxStats st;
                    if (peAvxScan(buf, (size_t)sz, &st, err, sizeof(err))) {
                        char line[256];
                        snprintf(line, sizeof(line),
                                 "loaded: %s | VEX=%u EVEX=%u XOP=%u | translatable=%u",
                                 file, st.vex, st.evex, st.xop, st.translated +
                                 /* scan counts translatable implicitly */ 0);
                        logAppend(line);
                        if (st.vex) {
                            snprintf(line, sizeof(line),
                                     "  %u VEX instructions found; skipped at scan: "
                                     "3-op=%u ymm=%u hi-reg=%u no-SSE=%u",
                                     st.vex, st.skipped3Op, st.skippedYmm,
                                     st.skippedHighReg, st.skippedNoSse);
                            logAppend(line);
                        }
                    } else {
                        char line[256];
                        snprintf(line, sizeof(line), "PE parse warning: %s", err);
                        logAppend(line);
                    }
                }
                free(buf);
            }
            fclose(fp);
            (void)n;
        }
    }
}

/* ------------------------------ injection -------------------------------- */

typedef struct {
    HWND  hwnd;
    DWORD pid;
    char  path[MAX_PATH];
} WorkerArgs;

static DWORD WINAPI injectThread(LPVOID param) {
    WorkerArgs* wa = (WorkerArgs*)param;
    InjectResult res;
    injectDll(wa->pid, wa->path, &res, workerLog2, NULL);

    InjectResult* heapRes = (InjectResult*)malloc(sizeof(InjectResult));
    if (heapRes) {
        *heapRes = res;
        PostMessageA(g_hMain, WM_APP_DONE, 0, (LPARAM)heapRes);
    }
    free(wa);
    return 0;
}

static void startInject(HWND hwnd) {
    if (InterlockedCompareExchange(&g_busy, 1, 0) != 0) {
        logAppend("busy — injection already running");
        return;
    }

    char path[MAX_PATH];
    GetWindowTextA(g_hDllEdit, path, MAX_PATH);
    if (!path[0]) {
        logAppend("ERROR: choose a DLL first (Browse)");
        InterlockedExchange(&g_busy, 0);
        return;
    }

    int sel = (int)SendMessageA(g_hCombo, CB_GETCURSEL, 0, 0);
    if (sel == CB_ERR) {
        logAppend("ERROR: choose the target process (Refresh to list)");
        InterlockedExchange(&g_busy, 0);
        return;
    }
    DWORD pid = (DWORD)SendMessageA(g_hCombo, CB_GETITEMDATA, sel, 0);

    WorkerArgs* wa = (WorkerArgs*)malloc(sizeof(WorkerArgs));
    if (!wa) { InterlockedExchange(&g_busy, 0); return; }
    wa->hwnd = hwnd;
    wa->pid = pid;
    strncpy(wa->path, path, MAX_PATH - 1);
    wa->path[MAX_PATH - 1] = 0;

    EnableWindow(g_hBtnInject, FALSE);
    logAppend("--- injecting ---");

    HANDLE h = CreateThread(NULL, 0, injectThread, wa, 0, NULL);
    if (h) CloseHandle(h);
    else {
        logAppend("ERROR: cannot start worker thread");
        free(wa);
        EnableWindow(g_hBtnInject, TRUE);
        InterlockedExchange(&g_busy, 0);
    }
}

/* --------------------------- process listing ----------------------------- */

static void refreshTargets(void) {
    static ProcEntry procs[4096];
    uint32_t n = listProcesses(procs, 4096);

    DWORD prevPid = 0;
    int prev = (int)SendMessageA(g_hCombo, CB_GETCURSEL, 0, 0);
    if (prev != CB_ERR)
        prevPid = (DWORD)SendMessageA(g_hCombo, CB_GETITEMDATA, prev, 0);

    SendMessageA(g_hCombo, CB_RESETCONTENT, 0, 0);

    int autoSel = -1;
    char label[96];
    for (uint32_t i = 0; i < n; i++) {
        if (procs[i].pid == 0) continue;
        snprintf(label, sizeof(label), "%s  (pid %u)", procs[i].name,
                 procs[i].pid);
        int idx = (int)SendMessageA(g_hCombo, CB_ADDSTRING, 0, (LPARAM)label);
        SendMessageA(g_hCombo, CB_SETITEMDATA, idx, (LPARAM)procs[i].pid);

        if (_stricmp(procs[i].name, "Minecraft.Windows.exe") == 0)
            autoSel = idx;                       /* default to Bedrock */
        else if (prevPid && procs[i].pid == prevPid)
            autoSel = idx;                       /* keep previous pick */
    }

    /* prefer the previous selection over the default when both exist */
    if (prevPid) {
        for (int i = 0; i < (int)SendMessageA(g_hCombo, CB_GETCOUNT, 0, 0); i++) {
            if ((DWORD)SendMessageA(g_hCombo, CB_GETITEMDATA, i, 0) == prevPid) {
                autoSel = i;
                break;
            }
        }
    }

    if (autoSel >= 0) SendMessageA(g_hCombo, CB_SETCURSEL, autoSel, 0);

    char line[96];
    snprintf(line, sizeof(line), "%u processes; target list refreshed", n);
    logAppend(line);
}

/* ------------------------------ window proc ------------------------------ */

static LRESULT CALLBACK WndProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_CREATE: {
        g_bgBrush  = CreateSolidBrush(CLR_BG);
        g_logBrush = CreateSolidBrush(CLR_LOGBG);
        g_ctlBrush = CreateSolidBrush(CLR_CTLBG);

        HFONT font = (HFONT)GetStockObject(DEFAULT_GUI_FONT);

        /* CPU line (drawn manually in WM_PAINT) */

        CreateWindowExA(0, "STATIC", "Process:",
                        WS_CHILD | WS_VISIBLE, 14, 58, 60, 20,
                        hwnd, NULL, NULL, NULL);
        g_hCombo = CreateWindowExA(
            WS_EX_CLIENTEDGE, "COMBOBOX", "",
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | CBS_DROPDOWNLIST,
            78, 54, 380, 300, hwnd, (HMENU)(intptr_t)ID_TARGET, NULL, NULL);
        g_hBtnRefresh = CreateWindowExA(
            0, "BUTTON", "Refresh",
            WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
            466, 54, 90, 24, hwnd, (HMENU)(intptr_t)ID_REFRESH, NULL, NULL);

        CreateWindowExA(0, "STATIC", "DLL:",
                        WS_CHILD | WS_VISIBLE, 14, 92, 60, 20,
                        hwnd, NULL, NULL, NULL);
        g_hDllEdit = CreateWindowExA(
            WS_EX_CLIENTEDGE, "EDIT", "",
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL,
            78, 88, 380, 24, hwnd, (HMENU)(intptr_t)ID_DLLPATH, NULL, NULL);
        if (g_dllPath[0])
            SetWindowTextA(g_hDllEdit, g_dllPath);
        CreateWindowExA(
            0, "BUTTON", "Browse...",
            WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
            466, 88, 90, 24, hwnd, (HMENU)(intptr_t)ID_BROWSE, NULL, NULL);

        g_hBtnInject = CreateWindowExA(
            0, "BUTTON", "INJECT",
            WS_CHILD | WS_VISIBLE | BS_DEFPUSHBUTTON,
            14, 124, 130, 34, hwnd, (HMENU)(intptr_t)ID_INJECT, NULL, NULL);

        g_hStatus = CreateWindowExA(
            0, "STATIC", "ready",
            WS_CHILD | WS_VISIBLE | SS_LEFT,
            156, 130, 400, 22, hwnd, NULL, NULL, NULL);

        g_hLog = CreateWindowExA(
            WS_EX_CLIENTEDGE, "EDIT", "",
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_HSCROLL |
            ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL | ES_READONLY,
            14, 172, 542, 240, hwnd, (HMENU)(intptr_t)ID_LOG, NULL, NULL);

        SendMessageA(g_hLog, EM_SETLIMITTEXT, 60000, 0);

        for (HWND c = GetWindow(hwnd, GW_CHILD); c;
             c = GetWindow(c, GW_HWNDNEXT))
            SendMessageA(c, WM_SETFONT, (WPARAM)font, TRUE);

        setCpuLine();
        logAppend("Minecraft Bedrock Injector — manual-map (Fate-style)");
        {
            char l[256];
            snprintf(l, sizeof(l), "CPU: %s",
                     strstr(g_cpuLine, "translation ACTIVE")
                        ? "no AVX — every AVX instruction will be rewritten "
                          "to SSE4.2 before mapping"
                        : "AVX available — no translation needed");
            logAppend(l);
        }
        refreshTargets();
        logAppend("pick your client DLL, select the process, press INJECT");
        break;
    }

    case WM_CTLCOLORSTATIC: {
        HDC hdc = (HDC)wp;
        SetBkMode(hdc, TRANSPARENT);
        HWND ctl = (HWND)lp;
        if (ctl == g_hStatus) {
            SetTextColor(hdc, CLR_ACCENT);
            return (LRESULT)g_bgBrush;
        }
        SetTextColor(hdc, CLR_TEXT);
        return (LRESULT)g_bgBrush;
    }

    case WM_CTLCOLOREDIT:
    case WM_CTLCOLORLISTBOX: {
        HDC hdc = (HDC)wp;
        SetBkMode(hdc, TRANSPARENT);
        if ((HWND)lp == g_hLog) {
            SetTextColor(hdc, CLR_TEXT);
            SetBkColor(hdc, CLR_LOGBG);
            return (LRESULT)g_logBrush;
        }
        SetTextColor(hdc, CLR_TEXT);
        SetBkColor(hdc, CLR_CTLBG);
        return (LRESULT)g_ctlBrush;
    }

    case WM_CTLCOLORBTN: {
        HDC hdc = (HDC)wp;
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, CLR_TEXT);
        return (LRESULT)g_bgBrush;
    }

    case WM_ERASEBKGND: {
        RECT rc;
        GetClientRect(hwnd, &rc);
        FillRect((HDC)wp, &rc, g_bgBrush);
        return 1;
    }

    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        SetBkMode(dc, TRANSPARENT);

        SetTextColor(dc, CLR_TEXT);
        HFONT big = CreateFontA(20, 0, 0, 0, FW_BOLD, 0, 0, 0, DEFAULT_CHARSET,
                                0, 0, CLEARTYPE_QUALITY, 0, "Segoe UI");
        HFONT old = (HFONT)SelectObject(dc, big);
        TextOutA(dc, 14, 14, "Minecraft Bedrock Injector", 27);
        SelectObject(dc, old);
        DeleteObject(big);

        SetTextColor(dc, strstr(g_cpuLine, "translation ACTIVE")
                             ? CLR_ACCENT : CLR_DIM);
        TextOutA(dc, 14, 38, g_cpuLine, (int)strlen(g_cpuLine));

        EndPaint(hwnd, &ps);
        return 0;
    }

    case WM_COMMAND: {
        int id = LOWORD(wp);
        if (id == ID_BROWSE)      browseDll(hwnd);
        else if (id == ID_REFRESH) refreshTargets();
        else if (id == ID_INJECT)  startInject(hwnd);
        return 0;
    }

    case WM_APP_LOG: {
        char* s = (char*)lp;
        if (s) {
            logAppend(s);
            free(s);
        }
        return 0;
    }

    case WM_APP_DONE: {
        InjectResult* r = (InjectResult*)lp;
        if (r) {
            if (r->ok) {
                char line[256];
                snprintf(line, sizeof(line),
                         "SUCCESS — mapped at 0x%llX (%u bytes)%s",
                         (unsigned long long)r->remoteBase, r->imageSize,
                         r->neededXlat ? " [AVX translated]" : "");
                logAppend(line);
                SetWindowTextA(g_hStatus, "injected OK");
            } else {
                char line[320];
                snprintf(line, sizeof(line), "FAILED — %s", r->err);
                logAppend(line);
                SetWindowTextA(g_hStatus, "failed (see log)");
            }
            free(r);
        }
        EnableWindow(g_hBtnInject, TRUE);
        InterlockedExchange(&g_busy, 0);
        return 0;
    }

    case WM_DESTROY:
        DeleteObject(g_bgBrush);
        DeleteObject(g_logBrush);
        DeleteObject(g_ctlBrush);
        /* persist the last DLL path so the next launch remembers it */
        char dll[MAX_PATH];
        GetWindowTextA(g_hDllEdit, dll, MAX_PATH);
        GetPrivateProfileStringA("Injector", "LastDll", "",
                                 g_dllPath, sizeof(g_dllPath),
                                 "minecraft_injector.ini");
        if (dll[0])
            WritePrivateProfileStringA("Injector", "LastDll", dll,
                                       "minecraft_injector.ini");
        else
            WritePrivateProfileStringA("Injector", "LastDll", NULL,
                                       "minecraft_injector.ini");
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

/* ------------------------------- entry ----------------------------------- */

int APIENTRY WinMain(HINSTANCE hInst, HINSTANCE hPrev, LPSTR cmd, int show) {
    (void)hPrev; (void)cmd;

    WNDCLASSA wc;
    memset(&wc, 0, sizeof(wc));
    wc.lpfnWndProc   = WndProc;
    wc.hInstance      = hInst;
    wc.lpszClassName  = "MinecraftBedrockInjector";
    wc.hCursor        = LoadCursor(NULL, IDC_ARROW);
    wc.hbrBackground  = NULL;               /* we paint it ourselves */
    wc.style          = CS_HREDRAW | CS_VREDRAW;
    if (!RegisterClassA(&wc)) return 1;

    g_hMain = CreateWindowExA(
        0, "MinecraftBedrockInjector",
        "Minecraft Bedrock Injector",
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        CW_USEDEFAULT, CW_USEDEFAULT, 586, 478,
        NULL, NULL, hInst, NULL);
    if (!g_hMain) return 1;

    ShowWindow(g_hMain, show);
    UpdateWindow(g_hMain);

    MSG msg;
    while (GetMessageA(&msg, NULL, 0, 0)) {
        TranslateMessage(&msg);
        DispatchMessageA(&msg);
    }
    return (int)msg.wParam;
}
