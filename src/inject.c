/* Fate-style manual-map injector for x64 Windows DLLs.
 *
 * Pipeline:
 *   1. read + parse the PE (pe.h), translate AVX -> SSE4.2 in memory if the
 *      CPU cannot execute AVX (avx.h)
 *   2. VirtualAllocEx at the preferred image base (fallback: anywhere)
 *   3. build the mapped image locally (headers + sections), apply base
 *      relocations for the real remote base
 *   4. WriteProcessMemory the whole image
 *   5. resolve imports by calling LoadLibraryA/GetProcAddress *inside the
 *      target* through a small x64 calling stub (same technique Fate uses)
 *   6. register the x64 unwind info with RtlAddFunctionTable (so C++ EH /
 *      SEH works in the mapped image)
 *   7. set per-section page protections
 *   8. run TLS callbacks, then DllMain(DLL_PROCESS_ATTACH) via the stub
 *
 * The remote stub is a fixed machine-code sequence:
 *      rcx = &args { fn, a1, a2, a3 }
 *      sub rsp,28h / mov rax,[rcx] / mov rcx,[rcx+8] /
 *      mov rdx,[rcx+10h] / mov r8,[rcx+18h] / call rax / add rsp,28h / ret
 */
#include "inject.h"
#include "pe.h"
#include "avx.h"

/* deterministic ANSI toolhelp API regardless of toolchain defaults */
#ifdef UNICODE
#undef UNICODE
#endif
#ifdef _UNICODE
#undef _UNICODE
#endif

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <tlhelp32.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdarg.h>
#include <string.h>

/* ------------------------------- helpers -------------------------------- */

typedef LONG (NTAPI *NtCreateThreadEx_t)(PHANDLE, ACCESS_MASK, PVOID, HANDLE,
                                          PVOID, PVOID, ULONG, SIZE_T, SIZE_T,
                                          SIZE_T, PVOID);

static void logLine(InjLogFn log, void* ctx, const char* fmt, ...) {
    char buf[512];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof(buf), fmt, ap);
    va_end(ap);
    if (log) log(ctx, buf);
}

static void setErr(InjectResult* r, const char* fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(r->err, sizeof(r->err), fmt, ap);
    va_end(ap);
}

static void winErr(InjectResult* r, const char* what, DWORD code) {
    char msg[192];
    DWORD n = FormatMessageA(FORMAT_MESSAGE_FROM_SYSTEM |
                             FORMAT_MESSAGE_IGNORE_INSERTS,
                             NULL, code, 0, msg, sizeof(msg), NULL);
    while (n && (msg[n - 1] == '\n' || msg[n - 1] == '\r' || msg[n - 1] == ' '))
        msg[--n] = 0;
    setErr(r, "%s failed (0x%08lX%s%s)", what, code,
           n ? ": " : "", n ? msg : "");
}

static uint8_t* readFileAll(const char* path, size_t* outSize) {
    FILE* f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz <= 0 || sz > 512L * 1024 * 1024) { fclose(f); return NULL; }
    uint8_t* buf = (uint8_t*)malloc((size_t)sz);
    if (!buf) { fclose(f); return NULL; }
    if (fread(buf, 1, (size_t)sz, f) != (size_t)sz) {
        free(buf); fclose(f); return NULL;
    }
    fclose(f);
    *outSize = (size_t)sz;
    return buf;
}

/* --------------------------- process listing ----------------------------- */

static int cmpProc(const void* a, const void* b) {
    const ProcEntry* x = (const ProcEntry*)a;
    const ProcEntry* y = (const ProcEntry*)b;
    return _stricmp(x->name, y->name);
}

uint32_t listProcesses(ProcEntry* out, uint32_t max) {
    uint32_t count = 0;
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE) return 0;

    PROCESSENTRY32 pe;
    memset(&pe, 0, sizeof(pe));
    pe.dwSize = sizeof(pe);
    if (Process32First(snap, &pe)) {
        do {
            if (count < max) {
                out[count].pid = pe.th32ProcessID;
                strncpy(out[count].name, pe.szExeFile, sizeof(out[count].name) - 1);
                out[count].name[sizeof(out[count].name) - 1] = 0;
                count++;
            }
        } while (Process32Next(snap, &pe));
    }
    CloseHandle(snap);
    qsort(out, count, sizeof(ProcEntry), cmpProc);
    return count;
}

/* --------------------------- remote x64 stub ----------------------------- */

typedef struct { uint64_t fn, a1, a2, a3, reserved; } RemoteArgs;
/* 40 bytes: the stub reads r9 from offset 20h and stores the result in
   the fn slot; `reserved` keeps that read inside the struct. */

/* x64 remote calling stub.  rcx = &RemoteArgs on entry (thread param).
   r11 and rax are volatile across the callee, so the args pointer is kept
   on our own stack frame ([rsp+20h] is past the 0x20-byte home space a
   callee may use) and reloaded after the call to store the result:
     sub  rsp,28h            48 83 EC 28
     mov  [rsp+20h],rcx      48 89 4C 24 20
     mov  rax,[rcx]          48 8B 01
     mov  rcx,[rcx+8]        48 8B 49 08
     mov  r11,[rsp+20h]      4C 8B 5C 24 20
     mov  rdx,[r11+10h]      49 8B 53 10
     mov  r8,[r11+18h]       4D 8B 43 18
     mov  r9,[r11+20h]       4D 8B 4B 20
     call rax                FF D0
     mov  r11,[rsp+20h]      4C 8B 5C 24 20   (callee clobbered r11)
     mov  [r11],rax          49 89 03
     add  rsp,28h            48 83 C4 28
     ret                     C3
   Result (RAX) lands in args.fn; rcCall reads it back. */
static size_t buildStub(uint8_t* d) {
    static const uint8_t code[] = {
        0x48, 0x83, 0xEC, 0x28,
        0x48, 0x89, 0x4C, 0x24, 0x20,
        0x48, 0x8B, 0x01,
        0x48, 0x8B, 0x49, 0x08,
        0x4C, 0x8B, 0x5C, 0x24, 0x20,
        0x49, 0x8B, 0x53, 0x10,
        0x4D, 0x8B, 0x43, 0x18,
        0x4D, 0x8B, 0x4B, 0x20,
        0xFF, 0xD0,
        0x4C, 0x8B, 0x5C, 0x24, 0x20,
        0x49, 0x89, 0x03,
        0x48, 0x83, 0xC4, 0x28,
        0xC3
    };
    memcpy(d, code, sizeof(code));
    return sizeof(code);
}

typedef struct {
    HANDLE  hProc;
    uint8_t* remoteCode;    /* stub + args block                     */
    RemoteArgs* args;       /* local mirror                          */
} RemoteCall;

static bool rcInit(RemoteCall* rc, HANDLE hProc) {
    rc->hProc = hProc;
    rc->remoteCode = (uint8_t*)VirtualAllocEx(hProc, NULL, 0x1000,
                                              MEM_COMMIT | MEM_RESERVE,
                                              PAGE_EXECUTE_READWRITE);
    if (!rc->remoteCode) return false;
    uint8_t code[64];
    size_t n = buildStub(code);
    if (!WriteProcessMemory(hProc, rc->remoteCode, code, n, NULL)) {
        VirtualFreeEx(hProc, rc->remoteCode, 0, MEM_RELEASE);
        rc->remoteCode = NULL;
        return false;
    }
    rc->args = (RemoteArgs*)VirtualAllocEx(hProc, NULL, sizeof(RemoteArgs),
                                           MEM_COMMIT | MEM_RESERVE,
                                           PAGE_READWRITE);
    if (!rc->args) {
        VirtualFreeEx(hProc, rc->remoteCode, 0, MEM_RELEASE);
        rc->remoteCode = NULL;
        return false;
    }
    return true;
}

/* Call fn(a1,a2,a3) in the target.  Returns the RAX result (may be 0 on
   legitimate failure, so *ok reports thread success). */
static uint64_t rcCall(RemoteCall* rc, uint64_t fn, uint64_t a1, uint64_t a2,
                       uint64_t a3, bool* ok) {
    RemoteArgs la;
    la.fn = fn; la.a1 = a1; la.a2 = a2; la.a3 = a3; la.reserved = 0;
    if (!WriteProcessMemory(rc->hProc, rc->args, &la, sizeof(la), NULL)) {
        if (ok) *ok = false;
        return 0;
    }

    static NtCreateThreadEx_t pNtCreateThreadEx = NULL;
    static int resolved = 0;
    if (!resolved) {
        HMODULE ntdll = GetModuleHandleA("ntdll.dll");
        pNtCreateThreadEx = ntdll
            ? (NtCreateThreadEx_t)GetProcAddress(ntdll, "NtCreateThreadEx")
            : NULL;
        resolved = 1;
    }

    HANDLE hThread = NULL;
    if (pNtCreateThreadEx) {
        LONG st = pNtCreateThreadEx(&hThread, 0x1FFFFF, NULL, rc->hProc,
                                    rc->remoteCode, rc->args,
                                    0, 0, 0, 0, NULL);
        if (st != 0 || !hThread) hThread = NULL;
    }
    if (!hThread) {
        hThread = CreateRemoteThread(rc->hProc, NULL, 0,
                                     (LPTHREAD_START_ROUTINE)rc->remoteCode,
                                     rc->args, 0, NULL);
    }
    if (!hThread) { if (ok) *ok = false; return 0; }

    DWORD wait = WaitForSingleObject(hThread, 30000);
    CloseHandle(hThread);
    if (wait != WAIT_OBJECT_0) { if (ok) *ok = false; return 0; }

    RemoteArgs out;
    if (!ReadProcessMemory(rc->hProc, rc->args, &out, sizeof(out), NULL)) {
        if (ok) *ok = false;
        return 0;
    }
    if (ok) *ok = true;
    return out.fn;   /* stub overwrites fn slot with the return value */
}

static void rcFree(RemoteCall* rc) {
    if (rc->args)     VirtualFreeEx(rc->hProc, rc->args, 0, MEM_RELEASE);
    if (rc->remoteCode) VirtualFreeEx(rc->hProc, rc->remoteCode, 0, MEM_RELEASE);
    rc->args = NULL;
    rc->remoteCode = NULL;
}

/* ---------------------------- section prot ------------------------------- */

static DWORD protFromChars(uint32_t c) {
    bool x = (c & PE_SCN_EXEC) != 0;
    bool w = (c & PE_SCN_WRITE) != 0;
    bool r = (c & PE_SCN_READ) != 0;
    if (x && w) return PAGE_EXECUTE_READWRITE;
    if (x && r) return PAGE_EXECUTE_READ;
    if (x)      return PAGE_EXECUTE_READ;
    if (w)      return PAGE_READWRITE;
    if (r)      return PAGE_READONLY;
    return PAGE_NOACCESS;
}

/* ------------------------------ injection -------------------------------- */

bool injectDll(uint32_t pid, const char* dllPath,
               InjectResult* out, InjLogFn log, void* logCtx) {
    memset(out, 0, sizeof(*out));
    logLine(log, logCtx, "target pid %lu: opening process...", pid);

    HANDLE hProc = OpenProcess(PROCESS_CREATE_THREAD | PROCESS_VM_OPERATION |
                               PROCESS_VM_WRITE | PROCESS_VM_READ |
                               PROCESS_QUERY_INFORMATION,
                               FALSE, pid);
    if (!hProc) {
        winErr(out, "OpenProcess", GetLastError());
        logLine(log, logCtx, "ERROR: %s", out->err);
        return false;
    }

    /* refuse WoW64 (32-bit) targets — we are a 64-bit mapper */
    BOOL wow = FALSE;
    if (IsWow64Process(hProc, &wow) && wow) {
        setErr(out, "target is a 32-bit process; this injector maps x64 images only");
        logLine(log, logCtx, "ERROR: %s", out->err);
        CloseHandle(hProc);
        return false;
    }

    size_t fileSize = 0;
    uint8_t* fileBuf = readFileAll(dllPath, &fileSize);
    if (!fileBuf) {
        setErr(out, "cannot read file: %s", dllPath);
        logLine(log, logCtx, "ERROR: %s", out->err);
        CloseHandle(hProc);
        return false;
    }

    PeImage pe;
    char perr[160];
    if (!peParse(fileBuf, fileSize, &pe, perr, sizeof(perr))) {
        setErr(out, "PE parse: %s", perr);
        logLine(log, logCtx, "ERROR: %s", out->err);
        free(fileBuf);
        CloseHandle(hProc);
        return false;
    }
    logLine(log, logCtx, "PE ok: x64 %s, %u sections, image 0x%X bytes, entry 0x%X",
            pe.isDll ? "DLL" : "EXE", pe.numSections,
            pe.sizeOfImage, pe.entryRva);
    out->imageSize = pe.sizeOfImage;

    /* ---- AVX -> SSE4.2 translation when the CPU cannot run AVX ---- */
    CpuFeatures cf = cpuFeatures();
    logLine(log, logCtx, "CPU: SSE4.2=%s AVX=%s OS-AVX-support=%s",
            cf.sse42 ? "yes" : "no", cf.avx ? "yes" : "no",
            cf.avxOs ? "yes" : "no");

    uint8_t* srcBuf = fileBuf;
    /* Only translate if the CPU can't execute AVX AND the DLL actually
       contains AVX instructions.  A DLL with no AVX at all doesn't need
       translation, and wasting memory/time scanning+translating it is
       wasteful and was causing spurious failures. */
    if (!cf.avxOs) {
        /* Quick scan first: is there any VEX/EVEX? */
        AvxStats pre;
        char xerr[160];
        if (!peAvxScan(fileBuf, fileSize, &pre, xerr, sizeof(xerr))) {
            logLine(log, logCtx, "AVX scan warning: %s (injecting without translation)",
                    xerr);
        } else if (pre.vex == 0 && pre.evex == 0 && pre.xop == 0) {
            logLine(log, logCtx, "no AVX in this DLL — skipping translation");
        } else {
            logLine(log, logCtx, "CPU cannot execute AVX -> translating %u VEX instrs...",
                    pre.vex);
            uint8_t* xbuf = (uint8_t*)malloc(fileSize);
            AvxStats xs;
            if (!xbuf) {
                setErr(out, "translation: out of memory");
                logLine(log, logCtx, "ERROR: %s", out->err);
                free(fileBuf); CloseHandle(hProc);
                return false;
            }
            char xerr2[160];
            if (!peAvxTranslate(fileBuf, xbuf, fileSize, &xs, xerr2, sizeof(xerr2))) {
                setErr(out, "translation failed: %s", xerr2);
                logLine(log, logCtx, "ERROR: %s", out->err);
                free(xbuf); free(fileBuf); CloseHandle(hProc);
                return false;
            }
            logLine(log, logCtx,
                    "translated %u AVX instrs; %u skipped (ymm=%u 3-op=%u hi-reg=%u "
                    "no-SSE=%u)",
                    xs.translated,
                    xs.skipped3Op + xs.skippedYmm + xs.skippedHighReg +
                    xs.skippedNoSse + xs.skippedDoesNotFit,
                    xs.skippedYmm, xs.skipped3Op, xs.skippedHighReg,
                    xs.skippedNoSse);
            out->xlated = xs.translated;
            out->xlatSkipped = xs.skipped3Op + xs.skippedYmm + xs.skippedHighReg +
                               xs.skippedNoSse + xs.skippedDoesNotFit;
            out->neededXlat = (xs.translated > 0);
            if (out->xlatSkipped > 0)
                logLine(log, logCtx,
                        "WARNING: %u AVX instructions have no SSE form; the DLL may "
                        "fault if it executes them", out->xlatSkipped);
            srcBuf = xbuf;
        }
    }

    /* ---- allocate at preferred base; fall back to any free address ---- */
    LPVOID base = VirtualAllocEx(hProc, (LPVOID)(uintptr_t)pe.imageBase,
                                 pe.sizeOfImage, MEM_COMMIT | MEM_RESERVE,
                                 PAGE_READWRITE);
    if (!base) {
        /* First allocation at preferred base failed — try a fresh random address
           instead of reusing a partially-used region. */
        base = VirtualAllocEx(hProc, NULL, pe.sizeOfImage,
                              MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if (!base) {
            winErr(out, "VirtualAllocEx", GetLastError());
            logLine(log, logCtx, "ERROR: %s", out->err);
            if (srcBuf != fileBuf) free(srcBuf);
            free(fileBuf); CloseHandle(hProc);
            return false;
        }
        logLine(log, logCtx, "preferred base 0x%llX busy -> 0x%llX (reallocated)",
                (unsigned long long)(uintptr_t)pe.imageBase,
                (unsigned long long)(uintptr_t)base);
    } else {
        logLine(log, logCtx, "allocated preferred base 0x%llX",
                (unsigned long long)(uintptr_t)base);
    }
    out->remoteBase = (uintptr_t)base;

    /* ---- build mapped image locally ---- */
    uint8_t* img = (uint8_t*)calloc(1, pe.sizeOfImage);
    if (!img) {
        setErr(out, "out of memory mapping 0x%X bytes", pe.sizeOfImage);
        logLine(log, logCtx, "ERROR: %s", out->err);
        VirtualFreeEx(hProc, base, 0, MEM_RELEASE);
        if (srcBuf != fileBuf) free(srcBuf);
        free(fileBuf); CloseHandle(hProc);
        return false;
    }
    memcpy(img, srcBuf, pe.sizeOfHeaders);
    for (int i = 0; i < pe.numSections; i++) {
        const PeSection* s = &pe.sec[i];
        if (!s->rawSize) continue;
        if ((size_t)s->rawPtr + s->rawSize > fileSize) continue;
        if ((size_t)s->vaddr + s->rawSize > pe.sizeOfImage) continue;
        memcpy(img + s->vaddr, srcBuf + s->rawPtr, s->rawSize);
    }

    /* ---- relocations ---- */
    uint64_t delta = (uint64_t)(uintptr_t)base - pe.imageBase;
    if (delta) {
        const PeDir* rd = &pe.dirs[PE_DIR_BASERELOC];
        if (rd->rva && rd->size && rd->rva + rd->size <= pe.sizeOfImage) {
            uint32_t off = 0;
            uint32_t applied = 0;
            while (off + 8 <= rd->size) {
                const uint8_t* p = img + rd->rva + off;
                uint32_t pageRva, blockSize;
                memcpy(&pageRva, p, 4);
                memcpy(&blockSize, p + 4, 4);
                if (blockSize < 8) break;
                if (off + blockSize > rd->size) break;
                uint32_t entries = (blockSize - 8) / 2;
                for (uint32_t e = 0; e < entries; e++) {
                    uint16_t ent;
                    memcpy(&ent, p + 8 + e * 2, 2);
                    uint32_t type = ent >> 12;
                    uint32_t r_off = ent & 0x0FFF;
                    if (type == 0) continue;              /* ABSOLUTE padding */
                    if (type != 10) {                     /* only DIR64 on x64 */
                        setErr(out, "unsupported reloc type %u at RVA 0x%X",
                               type, pageRva + r_off);
                        logLine(log, logCtx, "ERROR: %s", out->err);
                        free(img);
                        if (srcBuf != fileBuf) free(srcBuf);
                        free(fileBuf);
                        VirtualFreeEx(hProc, base, 0, MEM_RELEASE);
                        CloseHandle(hProc);
                        return false;
                    }
                    if (pageRva + r_off + 8 <= pe.sizeOfImage) {
                        uint64_t v;
                        memcpy(&v, img + pageRva + r_off, 8);
                        v += delta;
                        memcpy(img + pageRva + r_off, &v, 8);
                        applied++;
                    }
                }
                off += blockSize;
            }
            logLine(log, logCtx, "relocations: %u applied (delta 0x%llX)",
                    applied, (unsigned long long)delta);
        }
    } else {
        logLine(log, logCtx, "relocations: none needed (mapped at preferred base)");
    }

    /* ---- write image ---- */
    SIZE_T written = 0;
    if (!WriteProcessMemory(hProc, base, img, pe.sizeOfImage, &written) ||
        written != pe.sizeOfImage) {
        winErr(out, "WriteProcessMemory", GetLastError());
        logLine(log, logCtx, "ERROR: %s", out->err);
        free(img);
        if (srcBuf != fileBuf) free(srcBuf);
        free(fileBuf);
        VirtualFreeEx(hProc, base, 0, MEM_RELEASE);
        CloseHandle(hProc);
        return false;
    }
    logLine(log, logCtx, "wrote 0x%llX bytes at 0x%llX",
            (unsigned long long)written, (unsigned long long)(uintptr_t)base);

    /* ---- remote call context ---- */
    RemoteCall rc;
    memset(&rc, 0, sizeof(rc));
    if (!rcInit(&rc, hProc)) {
        setErr(out, "cannot allocate remote stub (VirtualAllocEx/WriteProcessMemory)");
        logLine(log, logCtx, "ERROR: %s", out->err);
        free(img);
        if (srcBuf != fileBuf) free(srcBuf);
        free(fileBuf);
        VirtualFreeEx(hProc, base, 0, MEM_RELEASE);
        CloseHandle(hProc);
        return false;
    }

    HMODULE k32 = GetModuleHandleA("kernel32.dll");
    uint64_t pLoadLibraryA = (uint64_t)(uintptr_t)GetProcAddress(k32, "LoadLibraryA");
    uint64_t pGetProcAddress = (uint64_t)(uintptr_t)GetProcAddress(k32, "GetProcAddress");

    /* ---- imports ---- */
    /* Strategy: resolve imports using the local process's kernel32 addresses.
       System DLLs (kernel32, ntdll, user32, etc.) are mapped at the same
       base in every process on the same machine, so their function addresses
       are identical. For non-system DLLs, we use LoadLibraryA/GetProcAddress
       via the remote stub (which operates inside the target). */
    const PeDir* id = &pe.dirs[PE_DIR_IMPORT];
    uint32_t nDlls = 0, nFuncs = 0, nFail = 0, nLocal = 0;
    if (id->rva && id->rva < pe.sizeOfImage) {
        uint32_t descRva = id->rva;
        while (descRva + 20 <= pe.sizeOfImage) {
            uint32_t oftRva, nameRva, ftRva;
            memcpy(&oftRva,  img + descRva + 0, 4);
            memcpy(&nameRva, img + descRva + 12, 4);
            memcpy(&ftRva,   img + descRva + 16, 4);
            if (nameRva == 0) break;
            if (nameRva >= pe.sizeOfImage) { nFail++; break; }
            const char* dllName = (const char*)(img + nameRva);

            /* Check if this is a known system DLL — resolve locally */
            bool isSystem = false;
            if (_stricmp(dllName, "KERNEL32.dll") == 0 ||
                _stricmp(dllName, "kernel32.dll") == 0) {
                isSystem = true;
            } else if (_stricmp(dllName, "NTDLL.dll") == 0 ||
                       _stricmp(dllName, "ntdll.dll") == 0) {
                isSystem = true;
            } else if (_stricmp(dllName, "USER32.dll") == 0 ||
                       _stricmp(dllName, "user32.dll") == 0) {
                isSystem = true;
            } else if (_stricmp(dllName, "msvcrt.dll") == 0 ||
                       _stricmp(dllName, "msvcp140.dll") == 0 ||
                       _stricmp(dllName, "vcruntime140.dll") == 0) {
                isSystem = true;
            } else if (_stricmp(dllName, "api-ms-win-core-winrt-string-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-core-winrt-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-runtime-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-heap-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-convert-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-string-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-stdio-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-locale-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-math-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-environment-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-filesystem-l1-1-0.dll") == 0 ||
                       _stricmp(dllName, "api-ms-win-crt-utility-l1-1-0.dll") == 0) {
                isSystem = true;
            } else if (_stricmp(dllName, "WINMM.dll") == 0 ||
                       _stricmp(dllName, "winmm.dll") == 0) {
                isSystem = true;
            }

            if (isSystem) {
                /* Resolve all functions from the local process's copy of this
                   system DLL. System DLLs share the same image base across all
                   processes on the same machine, so a local GetProcAddress gives
                   the correct remote address. GetModuleHandleA returns NULL if
                   the injector itself hasn't loaded it (e.g. MSVCP140.dll),
                   so we fall back to walking the local module list. */
                HMODULE localMod = GetModuleHandleA(dllName);
                if (!localMod) {
                    /* Walk local modules to find it */
                    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE,
                                                          (DWORD)GetCurrentProcessId());
                    if (snap != INVALID_HANDLE_VALUE) {
                        MODULEENTRY32 me;
                        memset(&me, 0, sizeof(me));
                        me.dwSize = sizeof(me);
                        if (Module32First(snap, &me)) {
                            do {
                                if (_stricmp(me.szModule, dllName) == 0) {
                                    localMod = me.hModule;
                                    break;
                                }
                            } while (Module32Next(snap, &me));
                        }
                        CloseHandle(snap);
                    }
                }
                if (!localMod) {
                    logLine(log, logCtx,
                            "import: cannot find local handle for %s — trying remote",
                            dllName);
                    /* fall through to remote resolution */
                    isSystem = false;
                }
                if (!localMod) {
                    logLine(log, logCtx,
                            "import: cannot find local handle for %s — trying remote",
                            dllName);
                    isSystem = false;
                }
            }
            if (isSystem) {
                HMODULE localMod;
                GetModuleHandleA(dllName);

                uint32_t thunkRva = oftRva ? oftRva : ftRva;
                uint32_t iatRva = ftRva;
                while (thunkRva + 8 <= pe.sizeOfImage &&
                       iatRva + 8 <= pe.sizeOfImage) {
                    uint64_t thunk;
                    memcpy(&thunk, img + thunkRva, 8);
                    if (thunk == 0) break;

                    uint64_t proc = 0;
                    if (thunk & (1ULL << 63)) {
                        /* import by ordinal — call GetProcAddress(addr_of_ordinal, 0)
                           to get the function by ordinal from the local module */
                        uint64_t ord = thunk & 0xFFFF;
                        proc = (uint64_t)(uintptr_t)GetProcAddress(localMod,
                                                   (LPCSTR)(uintptr_t)ord);
                    } else {
                        uint32_t ibnRva = (uint32_t)thunk;
                        if (ibnRva + 2 >= pe.sizeOfImage) { nFail++; break; }
                        const char* fname = (const char*)(img + ibnRva + 2);
                        proc = (uint64_t)(uintptr_t)GetProcAddress(localMod,
                                                   fname);
                    }

                    if (!proc) {
                        const char* fname = "?";
                        if (!(thunk & (1ULL << 63)) &&
                            (uint32_t)thunk + 2 < pe.sizeOfImage)
                            fname = (const char*)(img + (uint32_t)thunk + 2);
                        logLine(log, logCtx,
                                "import (local): %s!%s — not found in local process",
                                dllName, fname);
                        nFail++;
                    } else {
                        nFuncs++;
                        nLocal++;
                        memcpy(img + iatRva, &proc, 8);
                        if (!WriteProcessMemory(hProc,
                                (uint8_t*)base + iatRva, &proc, 8, NULL)) {
                            nFail++;
                        }
                    }
                    thunkRva += 8;
                    iatRva += 8;
                }
            } else {
                /* Non-system DLL: use remote LoadLibraryA/GetProcAddress */
                bool ok = false;
                uint64_t hMod = rcCall(&rc, pLoadLibraryA,
                                       (uint64_t)(uintptr_t)base + nameRva, 0, 0, &ok);
                if (!ok || !hMod) {
                    logLine(log, logCtx, "import: LoadLibraryA(%s) FAILED", dllName);
                    nFail++;
                } else {
                    nDlls++;
                    uint32_t thunkRva = oftRva ? oftRva : ftRva;
                    uint32_t iatRva = ftRva;
                    while (thunkRva + 8 <= pe.sizeOfImage &&
                           iatRva + 8 <= pe.sizeOfImage) {
                        uint64_t thunk;
                        memcpy(&thunk, img + thunkRva, 8);
                        if (thunk == 0) break;

                        uint64_t proc = 0;
                        if (thunk & (1ULL << 63)) {
                            proc = rcCall(&rc, pGetProcAddress, hMod,
                                          thunk & 0xFFFF, 0, &ok);
                        } else {
                            uint32_t ibnRva = (uint32_t)thunk;
                            if (ibnRva + 2 >= pe.sizeOfImage) { nFail++; break; }
                            proc = rcCall(&rc, pGetProcAddress, hMod,
                                          (uint64_t)(uintptr_t)base + ibnRva, 0, &ok);
                        }
                        if (!ok || !proc) {
                            const char* fname = "?";
                            if (!(thunk & (1ULL << 63)) &&
                                (uint32_t)thunk + 2 < pe.sizeOfImage)
                                fname = (const char*)(img + (uint32_t)thunk + 2);
                            logLine(log, logCtx,
                                    "import (remote): %s!%s unresolved",
                                    dllName, fname);
                            nFail++;
                        } else {
                            nFuncs++;
                            memcpy(img + iatRva, &proc, 8);
                            if (!WriteProcessMemory(hProc,
                                    (uint8_t*)base + iatRva, &proc, 8, NULL)) {
                                nFail++;
                            }
                        }
                        thunkRva += 8;
                        iatRva += 8;
                    }
                }
            }
            descRva += 20;
        }
    }
    logLine(log, logCtx, "imports: %u DLLs, %u funcs (%u local, %u remote) resolved, %u failed",
            nDlls, nFuncs, nLocal,
            /* remote count = thunks processed via rcCall — not tracked separately */
            nFail);
    if (nFuncs == 0) {
        setErr(out, "import resolution failed: %u functions, 0 resolved", nFail);
        logLine(log, logCtx, "ERROR: %s", out->err);
        goto cleanup_fail;
    }
    if (nFail > 0) {
        logLine(log, logCtx,
                "WARNING: %u imports could not be resolved", nFail);
    }

    /* ---- x64 exception table (unwind info) ---- */
    const PeDir* ed = &pe.dirs[PE_DIR_EXCEPTION];
    if (ed->rva && ed->size >= 12) {
        uint64_t pRtlAddFunctionTable =
            (uint64_t)(uintptr_t)GetProcAddress(k32, "RtlAddFunctionTable");
        if (pRtlAddFunctionTable) {
            bool ok = false;
            uint64_t res = rcCall(&rc, pRtlAddFunctionTable,
                                  (uint64_t)(uintptr_t)base + ed->rva,
                                  ed->size / 12,
                                  (uint64_t)(uintptr_t)base, &ok);
            logLine(log, logCtx, "RtlAddFunctionTable: %s (%u RUNTIME_FUNCTIONs)",
                    (ok && res) ? "registered" : "FAILED", ed->size / 12);
        }
    }

    /* ---- on any subsequent failure, free the remote image so the target
       process doesn't have a half-mapped DLL that will crash it ---- */
    #define CANCEL_ERR(msg) do { \
        setErr(out, msg); \
        logLine(log, logCtx, "ERROR: %s", out->err); \
        goto cleanup_fail; \
    } while(0)

    /* ---- per-section page protections ---- */
    uint32_t protCount = 0;
    for (int i = 0; i < pe.numSections; i++) {
        const PeSection* s = &pe.sec[i];
        DWORD prot = protFromChars(s->chars);
        uint32_t vsz = s->vsize ? s->vsize : s->rawSize;
        if (!vsz) continue;
        /* page-align outward */
        uint8_t* start = (uint8_t*)base + (s->vaddr & ~0xFFFu);
        uint32_t end = (s->vaddr + vsz + 0xFFF) & ~0xFFFu;
        SIZE_T sz = end - (uint32_t)(start - (uint8_t*)base);
        DWORD old;
        if (!VirtualProtectEx(hProc, start, sz, prot, &old)) {
            CANCEL_ERR("VirtualProtectEx failed for section");
        }
        protCount++;
    }
    {
        DWORD old;
        VirtualProtectEx(hProc, base,
                         (pe.sizeOfHeaders + 0xFFF) & ~0xFFFu,
                         PAGE_READONLY, &old);
    }
    logLine(log, logCtx, "section protections: %u/%u applied",
            protCount, pe.numSections);

    /* ---- TLS callbacks ---- */
    const PeDir* td = &pe.dirs[PE_DIR_TLS];
    uint32_t nTls = 0;
    uint64_t cbArrayVa = 0;
    uint32_t tlsRva = 0;
    if (td->rva && td->rva + 40 <= pe.sizeOfImage) {
        tlsRva = td->rva;
        memcpy(&cbArrayVa, img + td->rva + 24, 8);   /* AddressOfCallBacks */
        if (cbArrayVa) {
            for (;;) {
                uint64_t fn = 0;
                SIZE_T got = 0;
                if (cbArrayVa >= (uint64_t)(uintptr_t)base &&
                    cbArrayVa + 8 <= (uint64_t)(uintptr_t)base + pe.sizeOfImage) {
                    memcpy(&fn, img + (cbArrayVa - (uint64_t)(uintptr_t)base), 8);
                } else if (!ReadProcessMemory(hProc, (LPVOID)(uintptr_t)cbArrayVa,
                                              &fn, 8, &got) || got != 8) {
                    break;
                }
                if (fn == 0) break;
                bool ok = false;
                rcCall(&rc, fn, (uint64_t)(uintptr_t)base, 1, 0, &ok);
                if (!ok) CANCEL_ERR("TLS callback failed");
                nTls++;
                if (nTls >= 64) break;
                cbArrayVa += 8;
            }
        }
    }
    logLine(log, logCtx, "TLS callbacks: %u executed", nTls);

    /* ---- DllMain ---- */
    bool dllOk = true;
    if (pe.entryRva) {
        logLine(log, logCtx, "calling DllMain(0x%llX, DLL_PROCESS_ATTACH)...",
                (unsigned long long)((uintptr_t)base + pe.entryRva));
        uint64_t res = rcCall(&rc, (uint64_t)(uintptr_t)base + pe.entryRva,
                              (uint64_t)(uintptr_t)base, 1, 0, &dllOk);
        if (!dllOk) {
            setErr(out, "DllMain thread failed (remote call did not complete)");
            logLine(log, logCtx, "ERROR: %s", out->err);
        } else if (res == 0) {
            setErr(out, "DllMain returned FALSE — the DLL refused to load");
            logLine(log, logCtx, "ERROR: %s", out->err);
        } else {
            logLine(log, logCtx, "DllMain returned TRUE — injection complete");
        }
    } else {
        logLine(log, logCtx, "no entry point — skipping DllMain");
    }

    rcFree(&rc);
    free(img);
    if (srcBuf != fileBuf) free(srcBuf);
    free(fileBuf);
    CloseHandle(hProc);

    out->ok = dllOk && out->err[0] == 0;
    return out->ok;

cleanup_fail:
    /* Image was already written to the target — free it so the target
       doesn't crash on a half-mapped DLL. We keep the stub/args around
       to call any cleanup the DLL expects, but if DllMain wasn't reached
       there's nothing useful to call back. */
    if (base && pe.entryRva == 0) {
        /* No DllMain was called, so just nuke the allocation. */
        VirtualFreeEx(hProc, base, 0, MEM_RELEASE);
        logLine(log, logCtx, "freed partial image at 0x%llX",
                (unsigned long long)(uintptr_t)base);
    }
    rcFree(&rc);
    free(img);
    if (srcBuf != fileBuf) free(srcBuf);
    free(fileBuf);
    CloseHandle(hProc);
    out->ok = false;
    return false;
}
