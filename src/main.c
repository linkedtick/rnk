#include <windows.h>
#include <commdlg.h>
#include <stdio.h>
#include <stdarg.h>
#include <string.h>
#include <wchar.h>

#include "inject.h"
#include "avx.h"

#define APP_TITLE L"RNK Injector"
#define WINDOW_CLASS L"RnkInjectorWindow"

#define IDC_DLL_PATH 1001
#define IDC_BROWSE 1002
#define IDC_PID 1003
#define IDC_FIND 1004
#define IDC_INJECT 1005
#define IDC_LOG 1006
#define IDC_CPU 1007

#define CLIENT_WIDTH 460
#define CLIENT_HEIGHT 260

static HWND g_dll_edit;
static HWND g_pid_edit;
static HWND g_log;
static HWND g_inject_button;
static HFONT g_ui_font;
static HFONT g_title_font;
static int g_avx_usable;

static DWORD find_minecraft(void) {
    static const wchar_t* names[] = {
        L"Minecraft.Windows.exe",
        L"MinecraftWindows10.exe",
    };
    DWORD pid = 0;
    size_t i;

    for (i = 0; i < ARRAYSIZE(names); ++i) {
        if (rnk_find_process(names[i], &pid)) {
            return pid;
        }
    }
    return 0;
}

static void trim_in_place(wchar_t* text) {
    wchar_t* start = text;
    size_t len;

    while (*start == L' ' || *start == L'\t') {
        ++start;
    }
    if (start != text) {
        memmove(text, start, (wcslen(start) + 1) * sizeof(wchar_t));
    }

    len = wcslen(text);
    while (len > 0 && (text[len - 1] == L' ' || text[len - 1] == L'\t' ||
                       text[len - 1] == L'\r' || text[len - 1] == L'\n')) {
        text[--len] = L'\0';
    }
}

static void log_line(const wchar_t* fmt, ...) {
    wchar_t line[1024];
    va_list args;
    int len;

    if (!g_log) {
        return;
    }

    va_start(args, fmt);
    _vsnwprintf_s(line, ARRAYSIZE(line), _TRUNCATE, fmt, args);
    va_end(args);

    len = GetWindowTextLengthW(g_log);
    SendMessageW(g_log, EM_SETSEL, (WPARAM)len, (LPARAM)len);
    SendMessageW(g_log, EM_REPLACESEL, FALSE, (LPARAM)line);
    SendMessageW(g_log, EM_REPLACESEL, FALSE, (LPARAM)L"\r\n");
    SendMessageW(g_log, EM_SCROLLCARET, 0, 0);
}

static void detect_minecraft_target(void) {
    DWORD pid = find_minecraft();
    wchar_t pid_text[32];

    if (pid != 0) {
        swprintf_s(pid_text, ARRAYSIZE(pid_text), L"%lu", (unsigned long)pid);
        SetWindowTextW(g_pid_edit, pid_text);
        log_line(L"Found Minecraft (PID %lu).", (unsigned long)pid);
    } else {
        SetWindowTextW(g_pid_edit, L"");
        log_line(L"Minecraft not found. Start it and click Auto-detect, or enter a PID manually.");
    }
}

static void browse_for_dll(HWND hwnd) {
    wchar_t path[MAX_PATH] = L"";
    OPENFILENAMEW dialog;

    GetWindowTextW(g_dll_edit, path, ARRAYSIZE(path));

    ZeroMemory(&dialog, sizeof(dialog));
    dialog.lStructSize = sizeof(dialog);
    dialog.hwndOwner = hwnd;
    dialog.lpstrFilter = L"DLL files (*.dll)\0*.dll\0All files (*.*)\0*.*\0";
    dialog.lpstrFile = path;
    dialog.nMaxFile = ARRAYSIZE(path);
    dialog.lpstrTitle = L"Select a 64-bit DLL";
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;

    if (GetOpenFileNameW(&dialog)) {
        SetWindowTextW(g_dll_edit, path);
        log_line(L"Selected DLL: %ls", path);
    }
}

static void report_dll_scan(const wchar_t* path) {
    RnkAvxInfo avx;
    wchar_t scan_error[512];

    if (!rnk_scan_avx_file(path, &avx, scan_error, ARRAYSIZE(scan_error))) {
        log_line(L"AVX scan skipped: %ls", scan_error);
        return;
    }

    if (avx.total == 0) {
        log_line(L"AVX scan: no VEX/EVEX/XOP instructions in executable sections.");
    } else {
        log_line(L"AVX scan: %lu instruction(s) - %lu XMM VEX, %lu YMM VEX, %lu EVEX "
                 L"(%lu ZMM), %lu XOP. First at RVA 0x%lX.",
                 (unsigned long)avx.total, (unsigned long)avx.vex128,
                 (unsigned long)avx.vex256, (unsigned long)avx.evex,
                 (unsigned long)avx.evex512, (unsigned long)avx.xop,
                 (unsigned long)avx.first_rva);
    }

    if (avx.total != 0 && !g_avx_usable) {
        log_line(L"Note: this CPU has no usable AVX. The DLL is loaded unchanged and is never "
                 L"rewritten; clients that choose SIMD code at runtime stay on their SSE path.");
    }
}

static void inject_now(HWND hwnd) {
    wchar_t dll_path[MAX_PATH * 4] = L"";
    wchar_t pid_text[32] = L"";
    wchar_t error[4096];
    wchar_t* end = NULL;
    unsigned long parsed_pid;
    DWORD pid = 0;
    BOOL ok;
    RnkInjectInfo info;

    GetWindowTextW(g_dll_edit, dll_path, ARRAYSIZE(dll_path));
    trim_in_place(dll_path);
    if (dll_path[0] == L'\0') {
        MessageBoxW(hwnd, L"Select a DLL first.", APP_TITLE, MB_OK | MB_ICONWARNING);
        return;
    }

    report_dll_scan(dll_path);

    GetWindowTextW(g_pid_edit, pid_text, ARRAYSIZE(pid_text));
    trim_in_place(pid_text);

    if (pid_text[0] != L'\0') {
        if (pid_text[0] < L'0' || pid_text[0] > L'9') {
            MessageBoxW(hwnd, L"Target PID must be a decimal number.", APP_TITLE,
                        MB_OK | MB_ICONWARNING);
            return;
        }
        parsed_pid = wcstoul(pid_text, &end, 10);
        if (end == pid_text || *end != L'\0' || parsed_pid == 0 ||
            parsed_pid > 0xFFFFFFFFUL) {
            MessageBoxW(hwnd, L"Target PID is not a valid process ID.", APP_TITLE,
                        MB_OK | MB_ICONWARNING);
            return;
        }
        pid = (DWORD)parsed_pid;
    } else {
        pid = find_minecraft();
        if (pid == 0) {
            MessageBoxW(hwnd,
                        L"Minecraft.Windows.exe was not found. Start Minecraft, or enter a "
                        L"target PID manually.",
                        APP_TITLE, MB_OK | MB_ICONWARNING);
            return;
        }
        swprintf_s(pid_text, ARRAYSIZE(pid_text), L"%lu", (unsigned long)pid);
        SetWindowTextW(g_pid_edit, pid_text);
    }

    log_line(L"Injecting %ls into PID %lu...", dll_path, (unsigned long)pid);
    SetWindowTextW(g_inject_button, L"Injecting...");
    EnableWindow(g_inject_button, FALSE);
    UpdateWindow(hwnd);

    ok = rnk_inject_dll(pid, dll_path, &info, error, ARRAYSIZE(error));

    EnableWindow(g_inject_button, TRUE);
    SetWindowTextW(g_inject_button, L"Inject DLL");

    if (info.packaged && info.package_family[0] != L'\0') {
        log_line(L"Target package: %ls", info.package_family);
    }
    if (info.acl_granted) {
        log_line(L"Granted ALL APPLICATION PACKAGES read+execute on the DLL.");
    } else if (info.acl_already_present) {
        log_line(L"DLL already grants read+execute to ALL APPLICATION PACKAGES.");
    } else if (info.acl_attempted && info.acl_error != 0) {
        log_line(L"Warning: could not grant AppContainer access to the DLL (error %lu).",
                 (unsigned long)info.acl_error);
    }
    if (!ok && info.remote_error != 0) {
        log_line(L"Remote LoadLibraryExW error: %lu", (unsigned long)info.remote_error);
    }

    log_line(ok ? L"OK: %ls" : L"ERROR: %ls", error);

    MessageBoxW(hwnd, error, ok ? L"Injection succeeded" : L"Injection failed",
                MB_OK | (ok ? MB_ICONINFORMATION : MB_ICONERROR));
}

static HWND create_control(HWND parent, HINSTANCE instance, const wchar_t* class_name,
                           const wchar_t* text, DWORD style, DWORD ex_style, int x, int y,
                           int width, int height, int id) {
    HWND control = CreateWindowExW(ex_style, class_name, text, style, x, y, width, height,
                                   parent, (HMENU)(INT_PTR)id, instance, NULL);
    if (control && g_ui_font) {
        SendMessageW(control, WM_SETFONT, (WPARAM)g_ui_font, TRUE);
    }
    return control;
}

static BOOL create_controls(HWND hwnd, HINSTANCE instance) {
    RnkCpuFeatures cpu;
    wchar_t cpu_text[256];
    HWND title;

    g_ui_font = CreateFontW(-14, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                            OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
                            DEFAULT_PITCH | FF_DONTCARE, L"Segoe UI");
    g_title_font = CreateFontW(-22, 0, 0, 0, FW_SEMIBOLD, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                               OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
                               DEFAULT_PITCH | FF_DONTCARE, L"Segoe UI");

    title = create_control(hwnd, instance, L"STATIC", L"RNK Injector", WS_CHILD | WS_VISIBLE,
                           0, 16, 10, 428, 28, 0);
    if (title && g_title_font) {
        SendMessageW(title, WM_SETFONT, (WPARAM)g_title_font, TRUE);
    }

    cpu = rnk_detect_cpu();
    g_avx_usable = cpu.avx_os;
    swprintf_s(cpu_text, ARRAYSIZE(cpu_text),
               L"CPU: SSE4.2 %ls   |   AVX %ls   |   AVX2 %ls",
               cpu.sse42 ? L"YES" : L"NO",
               g_avx_usable ? L"YES" : (cpu.avx ? L"NOT ENABLED BY OS" : L"NO"),
               cpu.avx2 ? L"YES" : L"NO");
    create_control(hwnd, instance, L"STATIC", cpu_text, WS_CHILD | WS_VISIBLE, 0, 16, 40, 428,
                   18, IDC_CPU);

    create_control(hwnd, instance, L"STATIC", L"DLL:", WS_CHILD | WS_VISIBLE, 0, 16, 72, 30, 20,
                   0);
    g_dll_edit = create_control(hwnd, instance, L"EDIT", L"",
                                WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL,
                                WS_EX_CLIENTEDGE, 52, 68, 316, 24, IDC_DLL_PATH);
    create_control(hwnd, instance, L"BUTTON", L"Browse...",
                   WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON, 0, 376, 68, 68, 24,
                   IDC_BROWSE);

    create_control(hwnd, instance, L"STATIC", L"PID:", WS_CHILD | WS_VISIBLE, 0, 16, 106, 30, 20,
                   0);
    g_pid_edit = create_control(hwnd, instance, L"EDIT", L"",
                                WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_NUMBER | ES_AUTOHSCROLL,
                                WS_EX_CLIENTEDGE, 52, 102, 70, 24, IDC_PID);
    create_control(hwnd, instance, L"BUTTON", L"Auto-detect",
                   WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON, 0, 130, 102, 90, 24,
                   IDC_FIND);
    create_control(hwnd, instance, L"STATIC", L"blank = Minecraft",
                   WS_CHILD | WS_VISIBLE, 0, 228, 106, 216, 18, 0);

    g_inject_button = create_control(hwnd, instance, L"BUTTON", L"Inject DLL",
                                     WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON, 0,
                                     16, 138, 428, 32, IDC_INJECT);

    g_log = create_control(hwnd, instance, L"EDIT", L"",
                           WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL |
                               ES_READONLY,
                           WS_EX_CLIENTEDGE, 16, 178, 428, 66, IDC_LOG);

    if (!g_dll_edit || !g_pid_edit || !g_inject_button || !g_log) {
        return FALSE;
    }

    log_line(L"Ready. Select a DLL, then click Inject.");
    if (!g_avx_usable) {
        log_line(L"This CPU does not expose usable AVX. DLLs are loaded unchanged; AVX code is "
                 L"never rewritten to SSE.");
    }
    detect_minecraft_target();

    return TRUE;
}

static LRESULT CALLBACK window_proc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    switch (msg) {
    case WM_CREATE: {
        CREATESTRUCTW* create = (CREATESTRUCTW*)lparam;
        if (!create_controls(hwnd, create->hInstance)) {
            return -1;
        }
        return 0;
    }
    case WM_COMMAND:
        switch (LOWORD(wparam)) {
        case IDC_BROWSE:
            browse_for_dll(hwnd);
            return 0;
        case IDC_FIND:
            detect_minecraft_target();
            return 0;
        case IDC_INJECT:
            inject_now(hwnd);
            return 0;
        default:
            break;
        }
        break;
    case WM_CTLCOLORSTATIC: {
        HDC dc = (HDC)wparam;
        if ((HWND)lparam == g_log) {
            SetBkColor(dc, GetSysColor(COLOR_WINDOW));
            return (LRESULT)GetSysColorBrush(COLOR_WINDOW);
        }
        SetBkMode(dc, TRANSPARENT);
        return (LRESULT)GetSysColorBrush(COLOR_BTNFACE);
    }
    case WM_DESTROY:
        if (g_ui_font) {
            DeleteObject(g_ui_font);
            g_ui_font = NULL;
        }
        if (g_title_font) {
            DeleteObject(g_title_font);
            g_title_font = NULL;
        }
        PostQuitMessage(0);
        return 0;
    default:
        break;
    }

    return DefWindowProcW(hwnd, msg, wparam, lparam);
}

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE previous_instance, PWSTR command_line,
                    int show_command) {
    WNDCLASSEXW window_class;
    RECT rect;
    HWND hwnd;
    MSG message;

    (void)previous_instance;
    (void)command_line;

    window_class.cbSize = sizeof(window_class);
    window_class.style = 0;
    window_class.lpfnWndProc = window_proc;
    window_class.cbClsExtra = 0;
    window_class.cbWndExtra = 0;
    window_class.hInstance = instance;
    window_class.hIcon = LoadIconW(NULL, IDI_APPLICATION);
    window_class.hCursor = LoadCursorW(NULL, IDC_ARROW);
    window_class.hbrBackground = GetSysColorBrush(COLOR_BTNFACE);
    window_class.lpszMenuName = NULL;
    window_class.lpszClassName = WINDOW_CLASS;
    window_class.hIconSm = LoadIconW(NULL, IDI_APPLICATION);

    if (!RegisterClassExW(&window_class)) {
        return 1;
    }

    rect.left = 0;
    rect.top = 0;
    rect.right = CLIENT_WIDTH;
    rect.bottom = CLIENT_HEIGHT;
    AdjustWindowRect(&rect, WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, FALSE);

    hwnd = CreateWindowExW(0, WINDOW_CLASS, APP_TITLE,
                           WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                           CW_USEDEFAULT, CW_USEDEFAULT, rect.right - rect.left,
                           rect.bottom - rect.top, NULL, NULL, instance, NULL);
    if (!hwnd) {
        return 1;
    }

    ShowWindow(hwnd, show_command);
    UpdateWindow(hwnd);

    while (GetMessageW(&message, NULL, 0, 0) > 0) {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }

    return (int)message.wParam;
}
