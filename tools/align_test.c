#include <windows.h>
#include <intrin.h>

#pragma comment(lib, "user32.lib")

static void log_line(const char* text) {
    HANDLE h = CreateFileA("C:\\Users\\user\\Downloads\\rnk-main\\rnk-main\\build\\align.log",
                           FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL,
                           OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    DWORD written;
    if (h != INVALID_HANDLE_VALUE) {
        SetFilePointer(h, 0, NULL, FILE_END);
        WriteFile(h, text, (DWORD)lstrlenA(text), &written, NULL);
        CloseHandle(h);
    }
}

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, LPVOID reserved) {
    (void)inst;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        void* ra = _AddressOfReturnAddress();
        char buf[160];
        wsprintfA(buf, "pid=%lu ra=%p align=%llu\r\n", GetCurrentProcessId(), ra,
                  (unsigned long long)((uintptr_t)ra & 15u));
        log_line(buf);
    }
    return TRUE;
}
