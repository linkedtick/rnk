#pragma once

#include <windows.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Extra state reported by rnk_inject_dll(). */
typedef struct RnkInjectInfo {
    BOOL app_container;          /* target token belongs to an AppContainer */
    BOOL packaged;               /* target has a package family name */
    BOOL acl_attempted;          /* we tried to grant the package SID access */
    BOOL acl_granted;            /* the ACE was added successfully */
    BOOL acl_already_present;    /* the DLL already granted read+execute */
    DWORD acl_error;             /* failure code from the ACL step, if any */
    DWORD remote_error;          /* GetLastError from the remote LoadLibraryExW */
    wchar_t package_family[128];
} RnkInjectInfo;

/* Finds the first process whose executable name matches exe_name
   (case-insensitive) and writes its PID to out_pid. */
BOOL rnk_find_process(const wchar_t* exe_name, DWORD* out_pid);

/* Injects a 64-bit DLL into pid. The target is opened with enough rights to
   write and read memory, and when it runs in an AppContainer the DLL file is
   granted read+execute for ALL APPLICATION PACKAGES first, which is what
   packaged Minecraft requires.

   Returns TRUE on success. On failure, error receives a user-facing message.
   info is optional and receives diagnostics about the injection. */
BOOL rnk_inject_dll(DWORD pid, const wchar_t* dll_path, RnkInjectInfo* info,
                    wchar_t* error, size_t error_cch);

#ifdef __cplusplus
}
#endif
