#pragma once

#include <windows.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Finds the first process whose executable name matches exe_name
   (case-insensitive) and writes its PID to out_pid. */
BOOL rnk_find_process(const wchar_t* exe_name, DWORD* out_pid);

/* Injects a 64-bit DLL into pid by calling LoadLibraryW on a remote thread.
   Returns TRUE on success. On failure, error receives a user-facing message. */
BOOL rnk_inject_dll(DWORD pid, const wchar_t* dll_path, wchar_t* error, size_t error_cch);

#ifdef __cplusplus
}
#endif
