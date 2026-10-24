#define IDABOUT 101
#define IDEXIT 102
#include <windows.h>
#include <stdio.h>
#include <stdbool.h>
#include <intrin.h>

/* ----------------------- tiny AVX/SSE detection --------------------------- */

bool hasAVX(void) {
    int info[4];
    __cpuid(info, 1);
    return (info[2] & (1 << 28)) != 0;
}

bool hasSSE42(void) {
    int info[4];
    __cpuid(info, 1);
    return (info[2] & (1 << 20)) != 0;
}

/* ----------------------- window procedure ------------------------------- */

LRESULT CALLBACK WndProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    static char dllPath[MAX_PATH] = {};
    static bool avxDetected = false;
    static char statusBuf[256] = {};

    switch (msg) {
    case WM_CREATE: {
        avxDetected = hasAVX();
        bool sse42 = hasSSE42();
        snprintf(statusBuf, sizeof(statusBuf),
                 "AVX: %s  |  SSE4.2: %s",
                 avxDetected ? "YES" : "NO - will translate AVX->SSE4.2",
                 sse42 ? "YES" : "NO");
        SetTimer(hwnd, 1, 200, NULL);
        break;
    }
    case WM_TIMER:
        InvalidateRect(hwnd, NULL, TRUE);
        break;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, RGB(255,255,255));

        char buf[256];
        TextOut(dc, 10, 10, "Minecraft Bedrock Injector (Codebuff prototype)", 47);

        TextOut(dc, 10, 40, statusBuf, lstrlen(statusBuf));

        /* AVX->SSE4.2 translation summary */
        snprintf(buf, sizeof(buf),
                 "Translation: AVX->SSE4.2 pass %s",
                 avxDetected ? "ready (stub)" : "no AVX CPU");
        TextOut(dc, 10, 70, buf, lstrlen(buf));

        TextOut(dc, 10, 100, "Controls:", lstrlen("Controls:"));
        TextOut(dc, 10, 120, "1. Click 'Load Bedrock DLL' to select a Minecraft Bedrock DLL", 55);
        TextOut(dc, 10, 140, "2. Click 'Inject' to attempt manual‑map injection (skeleton)", 55);
        TextOut(dc, 10, 160, "3. Tool checks CPU features and tries AVX->SSE4.2 translation if needed", 55);

        EndPaint(hwnd, &ps);
        break;
    }
    case WM_COMMAND: {
        int wmId = LOWORD(wParam);
        switch (wmId) {
        case 1001: { /* Load DLL */
            OPENFILENAME ofn;
            char szFile[MAX_PATH] = {};
            ZeroMemory(&ofn, sizeof(ofn));
            ofn.lStructSize = sizeof(ofn);
            ofn.hwndOwner = hwnd;
            ofn.lpstrFilter = "DLL Files\0*.dll\0All Files\0*.*\0";
            ofn.lpstrFile = szFile;
            ofn.nMaxFile = MAX_PATH;
            ofn.Flags = OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST;
            if (GetOpenFileName(&ofn)) {
                lstrcpy(dllPath, szFile);
                MessageBox(hwnd, szFile, "Selected DLL", MB_OK);
            }
            break;
        }
        case 1002: { /* Inject */
            if (dllPath[0]) {
                /* Scaffold: in a full build we would parse PE, do AVX->SSE4.2 translation,
                   then manual‑map inject. For now just report. */
                char msg[512];
                snprintf(msg, sizeof(msg),
                         "Injector scaffold:\n"
                         "  • AVX detected: %s\n"
                         "  • SSE4.2 detected: %s\n"
                         "  • AVX->SSE4.2 translation: stub (not yet implemented)\n"
                         "  • Manual‑map injection: skeleton only",
                         hasAVX() ? "YES" : "NO",
                         hasSSE42() ? "YES" : "NO");
                MessageBox(hwnd, msg, "Inject", MB_OK);
            } else {
                MessageBox(hwnd, "No DLL selected.", "Inject", MB_OK);
            }
            break;
        }
        case IDABOUT:
            MessageBox(hwnd,
                "Minecraft Bedrock Injector (Codebuff prototype)\n"
                "AVX→SSE4.2 translation + manual‑map injection scaffold",
                "About", MB_OK);
            break;
        case IDEXIT:
            DestroyWindow(hwnd);
            break;
        default:
            return DefWindowProc(hwnd, msg, wParam, lParam);
        }
        break;
    }
    case WM_DESTROY:
        PostQuitMessage(0);
        break;
    default:
        return DefWindowProc(hwnd, msg, wParam, lParam);
    }
    return 0;
}

/* ----------------------- entry point ------------------------------------ */

int APIENTRY WinMain(HINSTANCE hInstance, HINSTANCE hPrevInstance,
                     LPSTR lpCmdLine, int nCmdShow) {
    const char CLASS_NAME[] = "MinecraftInjClass";

    WNDCLASS wc = {};
    wc.lpfnWndProc = WndProc;
    wc.hInstance = hInstance;
    wc.lpszClassName = CLASS_NAME;
    wc.hCursor = LoadCursor(NULL, IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);

    if (!RegisterClass(&wc)) return 0;

    HWND hwnd = CreateWindowEx(
        0, CLASS_NAME, "Minecraft Bedrock Injector",
        WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 600, 350,
        NULL, NULL, hInstance, NULL);

    if (!hwnd) return 0;

    ShowWindow(hwnd, nCmdShow);
    UpdateWindow(hwnd);

    MSG msg;
    while (GetMessage(&msg, NULL, 0, 0)) {
        TranslateMessage(&msg);
        DispatchMessage(&msg);
    }

    return (int)msg.wParam;
}