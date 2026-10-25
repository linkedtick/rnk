#include <windows.h>
#include <stdio.h>

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    wchar_t exe[MAX_PATH];
    wchar_t log_path[MAX_PATH];
    FILE* file;

    (void)instance;
    (void)reserved;

    if (reason != DLL_PROCESS_ATTACH) {
        return TRUE;
    }

    GetModuleFileNameW(NULL, exe, ARRAYSIZE(exe));
    GetTempPathW(ARRAYSIZE(log_path), log_path);
    wcscat_s(log_path, ARRAYSIZE(log_path), L"rnk_test_dll.log");

    file = _wfopen(log_path, L"a, ccs=UTF-8");
    if (file) {
        fwprintf(file, L"loaded pid=%lu exe=%ls dll=%ls\n",
                 (unsigned long)GetCurrentProcessId(), exe, L"test_dll.dll");
        fclose(file);
    }
    return TRUE;
}
