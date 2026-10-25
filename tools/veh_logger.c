/* Diagnostic DLL: logs first-chance exceptions with register/stack context.
 * Test-only helper for identifying client crash sites, not part of rnk.exe. */

#include <windows.h>
#include <winternl.h>
#include <tlhelp32.h>

#define LOG_MAGIC   0x474F4C56u /* VLOG */
#define EVENT_MAGIC 0x544E5645u /* EVNT */
#define BT_MAGIC    0x43525442u /* BTRC */
#define SCAN_MAGIC  0x4E414353u /* SCAN */
#define VERSION     3u

#pragma pack(push, 1)
typedef struct LogHeader {
    DWORD magic;
    DWORD version;
    DWORD pid;
    DWORD module_count;
    ULONGLONG game_base;
    ULONGLONG game_size;
    WCHAR game_path[260];
    ULONGLONG dll_base;
    WCHAR dll_path[260];
} LogHeader;

typedef struct ModuleRec {
    ULONGLONG base;
    ULONGLONG size;
    WCHAR name[64];
} ModuleRec;

typedef struct EventRec {
    DWORD magic;
    DWORD tid;
    DWORD code;
    DWORD param_count;
    ULONGLONG addr;
    ULONGLONG info0;
    ULONGLONG info1;
    ULONGLONG rip, rsp, rbp;
    ULONGLONG rax, rbx, rcx, rdx, rsi, rdi;
    ULONGLONG r8, r9, r10, r11, r12, r13, r14, r15;
    ULONGLONG stack_base, stack_limit;
    ULONGLONG q_base, q_region, q_protect;
    ULONGLONG stack[160];
    BYTE code_bytes[16];
    ULONGLONG thread_start;
    ULONGLONG ret_slot;
    ULONGLONG ret_slot_protect;
    ULONGLONG client_base;
    ULONGLONG client_data[8];
} EventRec;

typedef struct ModEvent {
    DWORD magic;
    DWORD pad;
    ModuleRec rec;
} ModEvent;

typedef struct BtRec {
    DWORD magic;
    DWORD count;
    ULONGLONG frames[32];
} BtRec;

typedef struct ScanRec {
    DWORD magic;
    DWORD count;
    ULONGLONG q[512];
} ScanRec;
#pragma pack(pop)

static ScanRec g_scan;

static HANDLE g_file = INVALID_HANDLE_VALUE;
static CRITICAL_SECTION g_lock;
static WCHAR g_path[MAX_PATH];

#define MAX_KNOWN 1024
static ULONGLONG g_known[MAX_KNOWN];
static DWORD g_known_count;

static void write_all(const void* data, DWORD size) {
    DWORD done = 0;
    const BYTE* p = (const BYTE*)data;
    while (done < size) {
        DWORD n = 0;
        if (!WriteFile(g_file, p + done, size - done, &n, NULL) || n == 0) {
            break;
        }
        done += n;
    }
}

static HANDLE open_log(WCHAR* out, DWORD cch) {
    WCHAR temp[MAX_PATH];
    HANDLE h;
    lstrcpynW(out, L"C:\\Users\\user\\AppData\\Local\\Packages\\"
                   L"Microsoft.MinecraftUWP_8wekyb3d8bbwe\\LocalState\\rnk_veh.bin", cch);
    h = CreateFileW(out, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE,
                    NULL, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h != INVALID_HANDLE_VALUE) {
        return h;
    }
    if (GetTempPathW(MAX_PATH, temp) > 0) {
        WCHAR alt[MAX_PATH];
        lstrcpynW(alt, temp, MAX_PATH);
        lstrcatW(alt, L"rnk_veh.bin");
        lstrcpynW(out, alt, cch);
        h = CreateFileW(out, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE,
                        NULL, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    }
    return h;
}

static LONG CALLBACK veh_handler(EXCEPTION_POINTERS* ep) {
    EXCEPTION_RECORD* er = ep->ExceptionRecord;
    CONTEXT* ctx = ep->ContextRecord;
    EventRec ev;
    MEMORY_BASIC_INFORMATION mbi;
    NT_TIB* tib;
    ULONG_PTR addr;

    if (g_file == INVALID_HANDLE_VALUE || ctx == NULL) {
        return EXCEPTION_CONTINUE_SEARCH;
    }

    ZeroMemory(&ev, sizeof(ev));
    ev.magic = EVENT_MAGIC;
    ev.tid = GetCurrentThreadId();
    ev.code = er->ExceptionCode;
    ev.param_count = er->NumberParameters < 4 ? er->NumberParameters : 4;
    ev.addr = (ULONGLONG)(ULONG_PTR)er->ExceptionAddress;
    ev.info0 = er->NumberParameters > 0 ? (ULONGLONG)er->ExceptionInformation[0] : 0;
    ev.info1 = er->NumberParameters > 1 ? (ULONGLONG)er->ExceptionInformation[1] : 0;
    ev.rip = (ULONGLONG)ctx->Rip;
    ev.rsp = (ULONGLONG)ctx->Rsp;
    ev.rbp = (ULONGLONG)ctx->Rbp;
    ev.rax = (ULONGLONG)ctx->Rax;
    ev.rbx = (ULONGLONG)ctx->Rbx;
    ev.rcx = (ULONGLONG)ctx->Rcx;
    ev.rdx = (ULONGLONG)ctx->Rdx;
    ev.rsi = (ULONGLONG)ctx->Rsi;
    ev.rdi = (ULONGLONG)ctx->Rdi;
    ev.r8 = (ULONGLONG)ctx->R8;
    ev.r9 = (ULONGLONG)ctx->R9;
    ev.r10 = (ULONGLONG)ctx->R10;
    ev.r11 = (ULONGLONG)ctx->R11;
    ev.r12 = (ULONGLONG)ctx->R12;
    ev.r13 = (ULONGLONG)ctx->R13;
    ev.r14 = (ULONGLONG)ctx->R14;
    ev.r15 = (ULONGLONG)ctx->R15;

    tib = (NT_TIB*)NtCurrentTeb();
    if (tib != NULL) {
        ev.stack_base = (ULONGLONG)(ULONG_PTR)tib->StackBase;
        ev.stack_limit = (ULONGLONG)(ULONG_PTR)tib->StackLimit;
    }

    addr = (ULONG_PTR)ev.info1;
    if (addr != 0 && VirtualQuery((LPCVOID)addr, &mbi, sizeof(mbi)) == sizeof(mbi)) {
        ev.q_base = (ULONGLONG)(ULONG_PTR)mbi.BaseAddress;
        ev.q_region = (ULONGLONG)mbi.RegionSize;
        ev.q_protect = mbi.Protect | ((ULONGLONG)mbi.State << 32);
    }

    __try {
        const ULONGLONG* sp = (const ULONGLONG*)(ULONG_PTR)ctx->Rsp;
        for (int i = 0; i < 160; ++i) {
            ev.stack[i] = sp[i];
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }

    __try {
        const BYTE* ip = (const BYTE*)(ULONG_PTR)ctx->Rip;
        for (int i = 0; i < 16; ++i) {
            ev.code_bytes[i] = ip[i];
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }

    __try {
        HMODULE nt = GetModuleHandleW(L"ntdll.dll");
        typedef LONG (NTAPI *QIT)(HANDLE, ULONG, PVOID, ULONG, PULONG);
        QIT qit = nt ? (QIT)GetProcAddress(nt, "NtQueryInformationThread") : NULL;
        if (qit != NULL) {
            void* start = NULL;
            qit(GetCurrentThread(), 9, &start, sizeof(start), NULL);
            ev.thread_start = (ULONGLONG)(ULONG_PTR)start;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }

    __try {
        const ULONGLONG* sp = (const ULONGLONG*)(ULONG_PTR)ctx->Rsp;
        MEMORY_BASIC_INFORMATION mbi;
        ULONGLONG slot = sp[0x278 / 8];
        ev.ret_slot = slot;
        if (slot != 0 && VirtualQuery((LPCVOID)(ULONG_PTR)slot, &mbi, sizeof(mbi)) == sizeof(mbi)) {
            ev.ret_slot_protect = mbi.Protect | ((ULONGLONG)mbi.State << 32);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }

    __try {
        HMODULE nc = GetModuleHandleW(L"Noctyrex_aligned.dll");
        if (nc == NULL) {
            nc = GetModuleHandleW(L"Noctyrex.dll");
        }
        if (nc != NULL) {
            const BYTE* p = (const BYTE*)nc;
            ev.client_base = (ULONGLONG)(ULONG_PTR)nc;
            for (int i = 0; i < 8; ++i) {
                ev.client_data[i] = *(const ULONGLONG*)(p + 0x3098E0 + i * 8);
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }

    EnterCriticalSection(&g_lock);
    write_all(&ev, sizeof(ev));
    {
        BtRec bt;
        ZeroMemory(&bt, sizeof(bt));
        bt.magic = BT_MAGIC;
        bt.count = RtlCaptureStackBackTrace(1, 32, (PVOID*)bt.frames, NULL);
        write_all(&bt, sizeof(bt));
    }
    {
        ZeroMemory(&g_scan, sizeof(g_scan));
        g_scan.magic = SCAN_MAGIC;
        {
            ULONGLONG base = ev.stack_base;
            ULONGLONG sp0 = (ULONGLONG)ctx->Rsp;
            DWORD n = 0;
            if (base > sp0) {
                n = (DWORD)((base - sp0) / sizeof(ULONGLONG));
                if (n > 512) n = 512;
            }
            g_scan.count = n;
            __try {
                const ULONGLONG* sp = (const ULONGLONG*)(ULONG_PTR)sp0;
                for (DWORD i = 0; i < n; ++i) {
                    g_scan.q[i] = sp[i];
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
            }
        }
        write_all(&g_scan, sizeof(g_scan));
    }
    FlushFileBuffers(g_file);
    LeaveCriticalSection(&g_lock);
    return EXCEPTION_CONTINUE_SEARCH;
}

static DWORD WINAPI watcher_thread(LPVOID unused) {
    (void)unused;
    for (;;) {
        HANDLE snap;
        MODULEENTRY32W me;
        Sleep(500);
        snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, GetCurrentProcessId());
        if (snap == INVALID_HANDLE_VALUE) {
            continue;
        }
        me.dwSize = sizeof(me);
        if (Module32FirstW(snap, &me)) {
            do {
                ULONGLONG base = (ULONGLONG)(ULONG_PTR)me.modBaseAddr;
                DWORD i;
                BOOL seen = FALSE;
                for (i = 0; i < g_known_count; ++i) {
                    if (g_known[i] == base) {
                        seen = TRUE;
                        break;
                    }
                }
                if (seen) {
                    continue;
                }
                if (g_known_count < MAX_KNOWN) {
                    g_known[g_known_count++] = base;
                }
                {
                    ModEvent ev;
                    ZeroMemory(&ev, sizeof(ev));
                    ev.magic = 0x55444F4Du; /* MODU */
                    ev.rec.base = base;
                    ev.rec.size = me.modBaseSize;
                    lstrcpynW(ev.rec.name, me.szModule, ARRAYSIZE(ev.rec.name));
                    EnterCriticalSection(&g_lock);
                    if (g_file != INVALID_HANDLE_VALUE) {
                        write_all(&ev, sizeof(ev));
                        FlushFileBuffers(g_file);
                    }
                    LeaveCriticalSection(&g_lock);
                }
            } while (Module32NextW(snap, &me));
        }
        CloseHandle(snap);
    }
    return 0;
}

static DWORD WINAPI init_thread(LPVOID unused) {
    LogHeader hdr;
    ModuleRec rec;
    HANDLE snap;
    MODULEENTRY32W me;
    DWORD count = 0;
    WCHAR exe[MAX_PATH];
    WCHAR self[MAX_PATH];

    (void)unused;

    GetModuleFileNameW(NULL, exe, ARRAYSIZE(exe));
    GetModuleFileNameW((HMODULE)&init_thread, self, ARRAYSIZE(self));

    g_file = open_log(g_path, ARRAYSIZE(g_path));
    if (g_file == INVALID_HANDLE_VALUE) {
        return 0;
    }
    SetFilePointer(g_file, 0, NULL, FILE_END);
    AddVectoredExceptionHandler(1, veh_handler);

    ZeroMemory(&hdr, sizeof(hdr));
    hdr.magic = LOG_MAGIC;
    hdr.version = VERSION;
    hdr.pid = GetCurrentProcessId();
    lstrcpynW(hdr.game_path, exe, ARRAYSIZE(hdr.game_path));
    lstrcpynW(hdr.dll_path, self, ARRAYSIZE(hdr.dll_path));
    hdr.dll_base = (ULONGLONG)(ULONG_PTR)GetModuleHandleW(NULL);

    snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, GetCurrentProcessId());
    if (snap != INVALID_HANDLE_VALUE) {
        me.dwSize = sizeof(me);
        if (Module32FirstW(snap, &me)) {
            do {
                if (count == 0) {
                    hdr.game_base = (ULONGLONG)(ULONG_PTR)me.modBaseAddr;
                    hdr.game_size = me.modBaseSize;
                }
                if (g_known_count < MAX_KNOWN) {
                    g_known[g_known_count++] = (ULONGLONG)(ULONG_PTR)me.modBaseAddr;
                }
                ++count;
            } while (Module32NextW(snap, &me));
        }
        CloseHandle(snap);
    }
    hdr.module_count = count;

    EnterCriticalSection(&g_lock);
    write_all(&hdr, sizeof(hdr));
    snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, GetCurrentProcessId());
    if (snap != INVALID_HANDLE_VALUE) {
        me.dwSize = sizeof(me);
        if (Module32FirstW(snap, &me)) {
            do {
                ZeroMemory(&rec, sizeof(rec));
                rec.base = (ULONGLONG)(ULONG_PTR)me.modBaseAddr;
                rec.size = me.modBaseSize;
                lstrcpynW(rec.name, me.szModule, ARRAYSIZE(rec.name));
                write_all(&rec, sizeof(rec));
            } while (Module32NextW(snap, &me));
        }
        CloseHandle(snap);
    }

    FlushFileBuffers(g_file);
    LeaveCriticalSection(&g_lock);
    CreateThread(NULL, 0, watcher_thread, NULL, 0, NULL);
    return 0;
}

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, LPVOID reserved) {
    (void)inst;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        InitializeCriticalSection(&g_lock);
        DisableThreadLibraryCalls(inst);
        CreateThread(NULL, 0, init_thread, NULL, 0, NULL);
    } else if (reason == DLL_PROCESS_DETACH) {
        DeleteCriticalSection(&g_lock);
    }
    return TRUE;
}
