#pragma once

#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct RnkCpuFeatures {
    BOOL sse42;
    BOOL osxsave;
    BOOL avx;
    BOOL avx_os;
    BOOL avx2;
    BOOL avx512f;
} RnkCpuFeatures;

typedef struct RnkAvxInfo {
    uint32_t instructions;  /* instructions walked in executable sections */
    uint32_t vex128;        /* VEX-encoded, 128-bit vectors */
    uint32_t vex256;        /* VEX-encoded, 256-bit vectors (YMM) */
    uint32_t evex;          /* EVEX-encoded instructions */
    uint32_t evex512;       /* EVEX with 512-bit vectors (ZMM) */
    uint32_t xop;           /* AMD XOP instructions */
    uint32_t total;         /* all of the above together */
    uint32_t first_rva;     /* RVA of the first AVX-family instruction */
    BOOL have_first;
} RnkAvxInfo;

/* CPUID + XGETBV feature detection for this machine. */
RnkCpuFeatures rnk_detect_cpu(void);

/* Walks the executable sections of an x64 PE and counts AVX-family
   instructions. Returns FALSE only when the file cannot be opened or is not
   a readable PE; *info is always cleared first. */
BOOL rnk_scan_avx_file(const wchar_t* path, RnkAvxInfo* info, wchar_t* error,
                       size_t error_cch);

#ifdef __cplusplus
}
#endif
