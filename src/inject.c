#include "inject.h"

#include <tlhelp32.h>
#include <stdio.h>
#include <stdarg.h>
#include <wchar.h>

static void set_error(wchar_t* error, size_t error_cch, const wchar_t* fmt, ...) {
    va_list args;

    if (!error || error_cch == 0) {
        return;
    }
    va_start(args, fmt);
    _vsnwprintf_s(error, error_cch, _TRUNCATE, fmt, args);
    va_end(args);
}

static void append_error(wchar_t* error, size_t error_cch, const wchar_t* suffix) {
    size_t len;

    if (!error || error_cch == 0) {
        return;
    }
    len = wcslen(error);
    if (len < error_cch - 1) {
        wcsncpy_s(error + len, error_cch - len, suffix, _TRUNCATE);
    }
}

static void set_last_error(wchar_t* error, size_t error_cch, const wchar_t* what, DWORD code) {
    wchar_t* message = NULL;
    size_t len;

    FormatMessageW(FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM |
                       FORMAT_MESSAGE_IGNORE_INSERTS,
                   NULL, code, MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT),
                   (LPWSTR)&message, 0, NULL);

    if (message) {
        len = wcslen(message);
        while (len > 0 && (message[len - 1] == L'\r' || message[len - 1] == L'\n' ||
                           message[len - 1] == L' ')) {
            message[--len] = L'\0';
        }
    }

    set_error(error, error_cch, L"%ls failed (error %lu)%ls%ls", what,
              (unsigned long)code, message ? L": " : L"", message ? message : L"");
    LocalFree(message);
}

static void enable_debug_privilege(void) {
    HANDLE token = NULL;
    TOKEN_PRIVILEGES privileges;

    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &token)) {
        return;
    }

    privileges.PrivilegeCount = 1;
    if (LookupPrivilegeValueW(NULL, L"SeDebugPrivilege", &privileges.Privileges[0].Luid)) {
        privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        AdjustTokenPrivileges(token, FALSE, &privileges, sizeof(privileges), NULL, NULL);
    }

    CloseHandle(token);
}

BOOL rnk_find_process(const wchar_t* exe_name, DWORD* out_pid) {
    HANDLE snapshot;
    PROCESSENTRY32W entry;
    BOOL found = FALSE;

    if (!exe_name || !out_pid) {
        return FALSE;
    }

    snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) {
        return FALSE;
    }

    entry.dwSize = sizeof(entry);
    if (Process32FirstW(snapshot, &entry)) {
        do {
            if (_wcsicmp(entry.szExeFile, exe_name) == 0) {
                *out_pid = entry.th32ProcessID;
                found = TRUE;
                break;
            }
        } while (Process32NextW(snapshot, &entry));
    }

    CloseHandle(snapshot);
    return found;
}

static BOOL validate_dll(const wchar_t* path, wchar_t* error, size_t error_cch) {
    HANDLE file;
    IMAGE_DOS_HEADER dos;
    IMAGE_FILE_HEADER file_header;
    DWORD signature = 0;
    DWORD read = 0;
    LARGE_INTEGER offset;
    int machine;
    DWORD code;

    file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                       NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE) {
        code = GetLastError();
        set_last_error(error, error_cch, L"Opening the DLL", code);
        return FALSE;
    }

    if (!ReadFile(file, &dos, sizeof(dos), &read, NULL) || read != sizeof(dos) ||
        dos.e_magic != IMAGE_DOS_SIGNATURE) {
        set_error(error, error_cch, L"%ls is not a valid PE file.", path);
        CloseHandle(file);
        return FALSE;
    }

    offset.QuadPart = dos.e_lfanew;
    if (!SetFilePointerEx(file, offset, NULL, FILE_BEGIN) ||
        !ReadFile(file, &signature, sizeof(signature), &read, NULL) ||
        read != sizeof(signature) || signature != IMAGE_NT_SIGNATURE ||
        !ReadFile(file, &file_header, sizeof(file_header), &read, NULL) ||
        read != sizeof(file_header)) {
        code = GetLastError();
        set_last_error(error, error_cch, L"Reading the DLL headers", code);
        CloseHandle(file);
        return FALSE;
    }

    CloseHandle(file);

    machine = file_header.Machine;
    if (machine != IMAGE_FILE_MACHINE_AMD64) {
        set_error(error, error_cch,
                  L"%ls is not an x64 DLL (machine type 0x%04X).", path, (unsigned)machine);
        return FALSE;
    }

    if ((file_header.Characteristics & IMAGE_FILE_DLL) == 0) {
        set_error(error, error_cch, L"%ls is an executable, not a DLL.", path);
        return FALSE;
    }

    return TRUE;
}

BOOL rnk_inject_dll(DWORD pid, const wchar_t* dll_path, wchar_t* error, size_t error_cch) {
    wchar_t full_path[MAX_PATH * 4];
    DWORD path_len;
    HANDLE process = NULL;
    HANDLE thread = NULL;
    void* remote_path = NULL;
    SIZE_T path_bytes;
    SIZE_T written = 0;
    HMODULE kernel32;
    LPTHREAD_START_ROUTINE load_library;
    BOOL wow64 = FALSE;
    DWORD exit_code = 0;
    DWORD code;
    DWORD wait_result;

    if (error && error_cch > 0) {
        error[0] = L'\0';
    }

    if (!dll_path || dll_path[0] == L'\0') {
        set_error(error, error_cch, L"No DLL selected.");
        return FALSE;
    }

    if (pid == 0) {
        set_error(error, error_cch, L"No target process selected.");
        return FALSE;
    }

    path_len = GetFullPathNameW(dll_path, ARRAYSIZE(full_path), full_path, NULL);
    if (path_len == 0 || path_len >= ARRAYSIZE(full_path)) {
        code = GetLastError();
        set_last_error(error, error_cch, L"Resolving the DLL path", code);
        return FALSE;
    }

    if (!validate_dll(full_path, error, error_cch)) {
        return FALSE;
    }

    enable_debug_privilege();

    process = OpenProcess(PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION |
                              PROCESS_VM_OPERATION | PROCESS_VM_WRITE | SYNCHRONIZE,
                          FALSE, pid);
    if (!process) {
        code = GetLastError();
        set_last_error(error, error_cch, L"OpenProcess", code);
        if (code == ERROR_ACCESS_DENIED) {
            append_error(error, error_cch,
                         L" Run as administrator if the target has higher privileges.");
        }
        return FALSE;
    }

    if (IsWow64Process(process, &wow64) && wow64) {
        set_error(error, error_cch,
                  L"Target PID %lu is a 32-bit (WOW64) process; this injector only supports "
                  L"x64 targets.", (unsigned long)pid);
        CloseHandle(process);
        return FALSE;
    }

    path_bytes = (wcslen(full_path) + 1) * sizeof(wchar_t);
    remote_path = VirtualAllocEx(process, NULL, path_bytes, MEM_COMMIT | MEM_RESERVE,
                                 PAGE_READWRITE);
    if (!remote_path) {
        code = GetLastError();
        set_last_error(error, error_cch, L"VirtualAllocEx", code);
        CloseHandle(process);
        return FALSE;
    }

    if (!WriteProcessMemory(process, remote_path, full_path, path_bytes, &written) ||
        written != path_bytes) {
        code = GetLastError();
        set_last_error(error, error_cch, L"WriteProcessMemory", code);
        VirtualFreeEx(process, remote_path, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }

    kernel32 = GetModuleHandleW(L"kernel32.dll");
    load_library = kernel32 ? (LPTHREAD_START_ROUTINE)GetProcAddress(kernel32, "LoadLibraryW") : NULL;
    if (!load_library) {
        code = GetLastError();
        set_last_error(error, error_cch, L"Locating LoadLibraryW", code);
        VirtualFreeEx(process, remote_path, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }

    thread = CreateRemoteThread(process, NULL, 0, load_library, remote_path, 0, NULL);
    if (!thread) {
        code = GetLastError();
        set_last_error(error, error_cch, L"CreateRemoteThread", code);
        if (code == ERROR_ACCESS_DENIED) {
            append_error(error, error_cch,
                         L" The target may be a protected/UWP process; the DLL may need to be "
                         L"manual-mapped instead.");
        }
        VirtualFreeEx(process, remote_path, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }

    wait_result = WaitForSingleObject(thread, 15000);
    if (wait_result == WAIT_TIMEOUT) {
        set_error(error, error_cch,
                  L"LoadLibraryW did not finish within 15 seconds. The DLL may still load; "
                  L"check the target process before retrying.");
        CloseHandle(thread);
        CloseHandle(process);
        return FALSE;
    }
    if (wait_result != WAIT_OBJECT_0) {
        code = GetLastError();
        set_last_error(error, error_cch, L"Waiting for the remote thread", code);
        VirtualFreeEx(process, remote_path, 0, MEM_RELEASE);
        CloseHandle(thread);
        CloseHandle(process);
        return FALSE;
    }

    GetExitCodeThread(thread, &exit_code);
    VirtualFreeEx(process, remote_path, 0, MEM_RELEASE);
    CloseHandle(thread);
    CloseHandle(process);

    if (exit_code == 0) {
        set_error(error, error_cch,
                  L"Injection reached PID %lu, but LoadLibraryW returned NULL. The target could "
                  L"not load %ls. Check that the DLL and its dependencies are accessible to the "
                  L"target, and that it is not blocked by UWP/AppContainer restrictions.",
                  (unsigned long)pid, full_path);
        return FALSE;
    }

    set_error(error, error_cch, L"Loaded %ls into PID %lu.", full_path, (unsigned long)pid);
    return TRUE;
}
