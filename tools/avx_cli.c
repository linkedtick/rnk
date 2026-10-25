#include "../src/avx.h"

#include <stdio.h>
#include <wchar.h>

static LONG WINAPI crash_handler(EXCEPTION_POINTERS* info) {
    char line[256];
    DWORD written = 0;
    uintptr_t base = (uintptr_t)GetModuleHandleW(NULL);
    int len = sprintf_s(line, sizeof(line),
                        "VEH code=0x%08lX addr=%p base=%p off=0x%llX info0=%llX info1=%p "
                        "rcx=%p rax=%p r10=%p\n",
                        (unsigned long)info->ExceptionRecord->ExceptionCode,
                        info->ExceptionRecord->ExceptionAddress, (void*)base,
                        (unsigned long long)((uintptr_t)info->ExceptionRecord->ExceptionAddress -
                                             base),
                        (unsigned long long)info->ExceptionRecord->ExceptionInformation[0],
                        (void*)info->ExceptionRecord->ExceptionInformation[1],
                        (void*)info->ContextRecord->Rcx, (void*)info->ContextRecord->Rax,
                        (void*)info->ContextRecord->R10);
    if (len > 0) {
        WriteFile(GetStdHandle(STD_ERROR_HANDLE), line, (DWORD)len, &written, NULL);
    }
    ExitProcess(3);
    return EXCEPTION_EXECUTE_HANDLER;
}

int wmain(int argc, wchar_t** argv) {
    RnkCpuFeatures cpu = rnk_detect_cpu();
    int i;

    AddVectoredExceptionHandler(1, crash_handler);

    wprintf(L"CPU: SSE4.2=%d AVX=%d AVX-usable=%d AVX2=%d AVX-512F=%d\n", cpu.sse42, cpu.avx,
            cpu.avx_os, cpu.avx2, cpu.avx512f);

    if (argc < 2) {
        fwprintf(stderr, L"usage: %ls <dll> [...]\n", argv[0]);
        return 2;
    }

    for (i = 1; i < argc; ++i) {
        RnkAvxInfo info;
        wchar_t error[512];

        if (!rnk_scan_avx_file(argv[i], &info, error, ARRAYSIZE(error))) {
            fwprintf(stderr, L"FAIL %ls: %ls\n", argv[i], error);
            continue;
        }
        wprintf(L"%ls: total=%lu xmm=%lu ymm=%lu evex=%lu zmm=%lu xop=%lu insns=%lu first=0x%lX\n",
                argv[i], (unsigned long)info.total, (unsigned long)info.vex128,
                (unsigned long)info.vex256, (unsigned long)info.evex,
                (unsigned long)info.evex512, (unsigned long)info.xop,
                (unsigned long)info.instructions, (unsigned long)info.first_rva);
    }

    return 0;
}
