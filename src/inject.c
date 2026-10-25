#include "inject.h"

#include <aclapi.h>
#include <sddl.h>
#include <tlhelp32.h>
#include <stdint.h>
#include <stdio.h>
#include <stdarg.h>
#include <wchar.h>

#ifndef TokenIsAppContainer
#define TokenIsAppContainer ((TOKEN_INFORMATION_CLASS)29)
#endif
#ifndef APPMODEL_ERROR_NO_PACKAGE
#define APPMODEL_ERROR_NO_PACKAGE 15700L
#endif

typedef LONG(WINAPI* GetPackageFamilyNameFn)(HANDLE, UINT32*, PWSTR);

#define REMOTE_RESULT_OFFSET 0
#define REMOTE_ERROR_OFFSET 8
#define REMOTE_PATH_OFFSET 16
#define REMOTE_LOAD_TIMEOUT_MS 60000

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

/* ----------------------- DLL validation ---------------------------------- */

static BOOL validate_dll(const wchar_t* path, wchar_t* error, size_t error_cch) {
    HANDLE file;
    IMAGE_DOS_HEADER dos;
    IMAGE_FILE_HEADER file_header;
    WORD optional_magic = 0;
    DWORD signature = 0;
    DWORD read = 0;
    LARGE_INTEGER offset;
    int machine;

    file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                       NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE) {
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"Opening the DLL", code);
        return FALSE;
    }

    if (!ReadFile(file, &dos, sizeof(dos), &read, NULL) || read != sizeof(dos) ||
        dos.e_magic != IMAGE_DOS_SIGNATURE || dos.e_lfanew <= 0) {
        set_error(error, error_cch, L"%ls is not a valid PE file.", path);
        CloseHandle(file);
        return FALSE;
    }

    offset.QuadPart = dos.e_lfanew;
    if (!SetFilePointerEx(file, offset, NULL, FILE_BEGIN) ||
        !ReadFile(file, &signature, sizeof(signature), &read, NULL) ||
        read != sizeof(signature) || signature != IMAGE_NT_SIGNATURE ||
        !ReadFile(file, &file_header, sizeof(file_header), &read, NULL) ||
        read != sizeof(file_header) || file_header.SizeOfOptionalHeader < sizeof(WORD) ||
        !ReadFile(file, &optional_magic, sizeof(optional_magic), &read, NULL) ||
        read != sizeof(optional_magic)) {
        DWORD code = GetLastError();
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

    if (optional_magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC) {
        set_error(error, error_cch, L"%ls is not a PE32+ (x64) image.", path);
        return FALSE;
    }

    return TRUE;
}

/* ----------------------- package detection ------------------------------- */

static void detect_package(HANDLE process, RnkInjectInfo* info) {
    HMODULE kernel32 = GetModuleHandleW(L"kernel32.dll");
    GetPackageFamilyNameFn get_family = NULL;
    wchar_t family[128];
    UINT32 family_len = ARRAYSIZE(family);
    HANDLE token = NULL;
    DWORD is_app_container = 0;
    DWORD returned = 0;

    if (kernel32) {
        get_family = (GetPackageFamilyNameFn)(void*)GetProcAddress(kernel32, "GetPackageFamilyName");
    }
    if (get_family && get_family(process, &family_len, family) == ERROR_SUCCESS) {
        info->packaged = TRUE;
        wcsncpy_s(info->package_family, ARRAYSIZE(info->package_family), family, _TRUNCATE);
    } else {
        info->package_family[0] = L'\0';
    }

    if (OpenProcessToken(process, TOKEN_QUERY, &token)) {
        if (GetTokenInformation(token, TokenIsAppContainer, &is_app_container,
                                sizeof(is_app_container), &returned) &&
            is_app_container) {
            info->app_container = TRUE;
        }
        CloseHandle(token);
    }
}

/* ----------------------- AppContainer ACL -------------------------------- */

static BOOL acl_allows_package(PACL acl, PSID package_sid) {
    WORD i;

    if (!acl) {
        return FALSE;
    }

    for (i = 0; i < acl->AceCount; ++i) {
        LPVOID raw = NULL;
        ACE_HEADER* header;
        ACCESS_ALLOWED_ACE* allowed;
        ACCESS_MASK needed = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;

        if (!GetAce(acl, i, &raw) || !raw) {
            continue;
        }
        header = (ACE_HEADER*)raw;
        if (header->AceType != ACCESS_ALLOWED_ACE_TYPE) {
            continue;
        }
        allowed = (ACCESS_ALLOWED_ACE*)raw;
        if (!EqualSid(package_sid, (PSID)&allowed->SidStart)) {
            continue;
        }
        if ((allowed->Mask & needed) == needed) {
            return TRUE;
        }
    }
    return FALSE;
}

static void grant_package_access(const wchar_t* path, RnkInjectInfo* info) {
    PSID package_sid = NULL;
    PACL old_acl = NULL;
    PACL new_acl = NULL;
    PSECURITY_DESCRIPTOR descriptor = NULL;
    EXPLICIT_ACCESSW entry;
    DWORD result;

    if (!ConvertStringSidToSidW(L"S-1-15-2-1", &package_sid)) {
        info->acl_error = GetLastError();
        return;
    }

    result = GetNamedSecurityInfoW((LPWSTR)path, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL,
                                   NULL, &old_acl, NULL, &descriptor);
    if (result != ERROR_SUCCESS) {
        info->acl_error = result;
        LocalFree(package_sid);
        return;
    }

    if (acl_allows_package(old_acl, package_sid)) {
        info->acl_already_present = TRUE;
        LocalFree(descriptor);
        LocalFree(package_sid);
        return;
    }

    ZeroMemory(&entry, sizeof(entry));
    entry.grfAccessPermissions = GENERIC_READ | GENERIC_EXECUTE;
    entry.grfAccessMode = GRANT_ACCESS;
    entry.grfInheritance = NO_INHERITANCE;
    entry.Trustee.TrusteeForm = TRUSTEE_IS_SID;
    entry.Trustee.TrusteeType = TRUSTEE_IS_WELL_KNOWN_GROUP;
    entry.Trustee.ptstrName = (LPWSTR)package_sid;

    result = SetEntriesInAclW(1, &entry, old_acl, &new_acl);
    if (result == ERROR_SUCCESS) {
        result = SetNamedSecurityInfoW((LPWSTR)path, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL,
                                       NULL, new_acl, NULL);
        if (result == ERROR_SUCCESS) {
            info->acl_granted = TRUE;
        }
    }

    if (result != ERROR_SUCCESS) {
        info->acl_error = result;
    }
    if (new_acl) {
        LocalFree(new_acl);
    }
    LocalFree(descriptor);
    LocalFree(package_sid);
}

/* ----------------------- remote loader stub ------------------------------ */

static void put8(uint8_t** cursor, uint8_t value) {
    *(*cursor)++ = value;
}

static void put32(uint8_t** cursor, uint32_t value) {
    memcpy(*cursor, &value, sizeof(value));
    *cursor += sizeof(value);
}

static void put64(uint8_t** cursor, uint64_t value) {
    memcpy(*cursor, &value, sizeof(value));
    *cursor += sizeof(value);
}

/* sub rsp,0x28; xor edx,edx; mov r8d,8; mov rax,LoadLibraryExW; call rax;
   mov [result],rax; mov rax,GetLastError; call rax; mov rcx,&error;
   mov [rcx],eax; add rsp,0x28; ret */
static size_t build_loader_stub(uint8_t* out, uint64_t load_library_ex, uint64_t get_last_error,
                                uint64_t result_va, uint64_t error_va) {
    uint8_t* cursor = out;

    put8(&cursor, 0x48); put8(&cursor, 0x83); put8(&cursor, 0xEC); put8(&cursor, 0x28);
    put8(&cursor, 0x31); put8(&cursor, 0xD2);
    put8(&cursor, 0x41); put8(&cursor, 0xB8); put32(&cursor, 8);
    put8(&cursor, 0x48); put8(&cursor, 0xB8); put64(&cursor, load_library_ex);
    put8(&cursor, 0xFF); put8(&cursor, 0xD0);
    put8(&cursor, 0x48); put8(&cursor, 0xA3); put64(&cursor, result_va);
    put8(&cursor, 0x48); put8(&cursor, 0xB8); put64(&cursor, get_last_error);
    put8(&cursor, 0xFF); put8(&cursor, 0xD0);
    put8(&cursor, 0x48); put8(&cursor, 0xB9); put64(&cursor, error_va);
    put8(&cursor, 0x89); put8(&cursor, 0x01);
    put8(&cursor, 0x48); put8(&cursor, 0x83); put8(&cursor, 0xC4); put8(&cursor, 0x28);
    put8(&cursor, 0xC3);

    return (size_t)(cursor - out);
}

static const wchar_t* remote_error_tip(DWORD code) {
    switch (code) {
    case ERROR_MOD_NOT_FOUND:
        return L" A dependency DLL is missing, or the target cannot read the DLL's folder.";
    case ERROR_BAD_EXE_FORMAT:
        return L" The file is not a valid x64 image, or one of its dependencies is the wrong "
               L"architecture.";
    case ERROR_ACCESS_DENIED:
        return L" The target was denied access to the file. Check the ALL APPLICATION PACKAGES "
               L"permission reported above.";
    case ERROR_DLL_INIT_FAILED:
        return L" The DLL's DllMain returned FALSE during load.";
    case ERROR_NOACCESS:
        return L" The DLL touched an invalid address while loading.";
    case ERROR_DLL_NOT_FOUND:
        return L" A DLL required for this load was not found.";
    default:
        return L"";
    }
}

/* ----------------------- injection --------------------------------------- */

BOOL rnk_inject_dll(DWORD pid, const wchar_t* dll_path, RnkInjectInfo* info, wchar_t* error,
                    size_t error_cch) {
    RnkInjectInfo local_info;
    wchar_t full_path[MAX_PATH * 4];
    DWORD path_len;
    HANDLE process = NULL;
    HANDLE thread = NULL;
    void* remote_data = NULL;
    void* remote_code = NULL;
    SIZE_T written = 0;
    HMODULE kernel32;
    FARPROC load_library_ex;
    FARPROC get_last_error;
    BOOL wow64 = FALSE;
    DWORD wait_result;
    DWORD old_protect = 0;
    DWORD remote_error = 0;
    uint64_t remote_result = 0;
    SIZE_T got = 0;
    SIZE_T path_bytes;
    SIZE_T data_bytes;
    uint8_t stub[64];
    size_t stub_len;
    uint8_t zeros[REMOTE_PATH_OFFSET] = {0};

    if (!info) {
        info = &local_info;
    }
    ZeroMemory(info, sizeof(*info));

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
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"Resolving the DLL path", code);
        return FALSE;
    }

    if (!validate_dll(full_path, error, error_cch)) {
        return FALSE;
    }

    enable_debug_privilege();

    process = OpenProcess(PROCESS_CREATE_THREAD | PROCESS_QUERY_LIMITED_INFORMATION |
                              PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ |
                              SYNCHRONIZE,
                          FALSE, pid);
    if (!process) {
        DWORD code = GetLastError();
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

    detect_package(process, info);

    if (info->packaged || info->app_container) {
        info->acl_attempted = TRUE;
        grant_package_access(full_path, info);
    }

    path_bytes = (wcslen(full_path) + 1) * sizeof(wchar_t);
    data_bytes = REMOTE_PATH_OFFSET + path_bytes;
    remote_data = VirtualAllocEx(process, NULL, data_bytes, MEM_COMMIT | MEM_RESERVE,
                                 PAGE_READWRITE);
    if (!remote_data) {
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"VirtualAllocEx (path)", code);
        CloseHandle(process);
        return FALSE;
    }

    remote_code = VirtualAllocEx(process, NULL, sizeof(stub), MEM_COMMIT | MEM_RESERVE,
                                 PAGE_READWRITE);
    if (!remote_code) {
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"VirtualAllocEx (stub)", code);
        VirtualFreeEx(process, remote_data, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }

    kernel32 = GetModuleHandleW(L"kernel32.dll");
    load_library_ex = kernel32 ? GetProcAddress(kernel32, "LoadLibraryExW") : NULL;
    get_last_error = kernel32 ? GetProcAddress(kernel32, "GetLastError") : NULL;
    if (!load_library_ex || !get_last_error) {
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"Locating LoadLibraryExW", code);
        VirtualFreeEx(process, remote_code, 0, MEM_RELEASE);
        VirtualFreeEx(process, remote_data, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }

    if (!WriteProcessMemory(process, remote_data, zeros, sizeof(zeros), &written) ||
        written != sizeof(zeros) ||
        !WriteProcessMemory(process, (uint8_t*)remote_data + REMOTE_PATH_OFFSET, full_path,
                            path_bytes, &written) ||
        written != path_bytes) {
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"WriteProcessMemory (data)", code);
        VirtualFreeEx(process, remote_code, 0, MEM_RELEASE);
        VirtualFreeEx(process, remote_data, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }

    stub_len = build_loader_stub(stub, (uint64_t)(uintptr_t)load_library_ex,
                                 (uint64_t)(uintptr_t)get_last_error,
                                 (uint64_t)(uintptr_t)remote_data + REMOTE_RESULT_OFFSET,
                                 (uint64_t)(uintptr_t)remote_data + REMOTE_ERROR_OFFSET);
    if (!WriteProcessMemory(process, remote_code, stub, stub_len, &written) ||
        written != stub_len) {
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"WriteProcessMemory (stub)", code);
        VirtualFreeEx(process, remote_code, 0, MEM_RELEASE);
        VirtualFreeEx(process, remote_data, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }

    if (!VirtualProtectEx(process, remote_code, stub_len, PAGE_EXECUTE_READ, &old_protect)) {
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"VirtualProtectEx (stub)", code);
        VirtualFreeEx(process, remote_code, 0, MEM_RELEASE);
        VirtualFreeEx(process, remote_data, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }
    FlushInstructionCache(process, remote_code, stub_len);

    thread = CreateRemoteThread(process, NULL, 0, (LPTHREAD_START_ROUTINE)remote_code,
                                (uint8_t*)remote_data + REMOTE_PATH_OFFSET, 0, NULL);
    if (!thread) {
        DWORD code = GetLastError();
        set_last_error(error, error_cch, L"CreateRemoteThread", code);
        if (code == ERROR_ACCESS_DENIED) {
            append_error(error, error_cch,
                         L" The target may be a protected/UWP process; the DLL may need to be "
                         L"manual-mapped instead.");
        }
        VirtualFreeEx(process, remote_code, 0, MEM_RELEASE);
        VirtualFreeEx(process, remote_data, 0, MEM_RELEASE);
        CloseHandle(process);
        return FALSE;
    }

    wait_result = WaitForSingleObject(thread, REMOTE_LOAD_TIMEOUT_MS);

    if (wait_result == WAIT_OBJECT_0) {
        ReadProcessMemory(process, (uint8_t*)remote_data + REMOTE_RESULT_OFFSET, &remote_result,
                          sizeof(remote_result), &got);
        if (got == sizeof(remote_result)) {
            ReadProcessMemory(process, (uint8_t*)remote_data + REMOTE_ERROR_OFFSET, &remote_error,
                              sizeof(remote_error), &got);
            if (got == sizeof(remote_error)) {
                info->remote_error = remote_error;
            }
        }
    }

    if (wait_result != WAIT_OBJECT_0) {
        DWORD code = GetLastError();
        /* The remote thread may still be executing the stub, so its pages must
        * stay mapped until it exits. Freeing them here could crash the target. */
        CloseHandle(thread);
        CloseHandle(process);
        if (wait_result == WAIT_TIMEOUT) {
            set_error(error, error_cch,
                      L"LoadLibraryExW did not finish within 60 seconds. The remote thread is "
                      L"still running and the DLL may still load; check the target process "
                      L"before retrying.");
        } else {
            set_last_error(error, error_cch, L"Waiting for the remote thread", code);
        }
        return FALSE;
    }

    VirtualFreeEx(process, remote_code, 0, MEM_RELEASE);
    VirtualFreeEx(process, remote_data, 0, MEM_RELEASE);
    CloseHandle(thread);
    CloseHandle(process);

    if (remote_result == 0) {
        DWORD code = remote_error;
        set_error(error, error_cch,
                  L"Injection reached PID %lu, but LoadLibraryExW failed for %ls (error %lu).",
                  (unsigned long)pid, full_path, (unsigned long)code);
        append_error(error, error_cch, remote_error_tip(code));
        if (info->acl_attempted && !info->acl_granted && !info->acl_already_present) {
            wchar_t suffix[256];
            swprintf_s(suffix, ARRAYSIZE(suffix),
                       L" Granting ALL APPLICATION PACKAGES read/execute on the DLL failed "
                       L"(error %lu).", (unsigned long)info->acl_error);
            append_error(error, error_cch, suffix);
        } else if (!info->acl_attempted) {
            append_error(error, error_cch,
                         L" The target is not packaged, so no AppContainer permission was added.");
        }
        return FALSE;
    }

    set_error(error, error_cch, L"Loaded %ls into PID %lu (module base 0x%llX).", full_path,
              (unsigned long)pid, (unsigned long long)remote_result);
    return TRUE;
}
