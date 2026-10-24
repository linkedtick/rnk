#pragma once
#include <stdint.h>
#include <stdbool.h>
#include <string.h>

/* CPU features returned by detectCpu() */
struct CpuFeatures {
    bool sse42;
    bool osxsave;
    bool avx;
    bool avxOs;
    bool avx2;
    bool avx512f;
};

/* Opaque PE info returned by parsePe(); caller frees nothing. */
struct PeInfo;

/* Detect SSE/AVX support via CPUID + XGETBV. */
struct CpuFeatures detectCpu(void);

/* Parse a PE image from memory. Returns true on success; caller fills outPe. */
bool parsePe(const uint8_t* data, size_t n, struct PeInfo* out);

/* Scan an x64 PE for AVX/EVEX/XOP usage. fills stats outPe. */
void peAvxScan(const uint8_t* pe, size_t n, struct AvxStats* out);

/* Try to translate every translatable AVX instr to SSE4.2 in-place.
   Returns true on success; applied is filled with counts; why[0] set on failure. */
bool peAvxTranslate(uint8_t* pe, size_t n, struct AvxStats* applied, char* why, size_t whyMax);

/* Free any heap allocations made by parsePe (if any). */
void freePe(struct PeInfo* p);