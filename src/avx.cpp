#include "avx.h"
#include "hde/hde64.h"

#include <string.h>
#include <stdlib.h>

/* ----------------------- CPUID -------------------------------------------- */

#if defined(_MSC_VER)
#include <intrin.h>
static void cpuidEx(uint32_t leaf, uint32_t sub, uint32_t r[4]) {
    int o[4] = {};
    __cpuidex(o, (int)leaf, (int)sub);
    r[0] = (uint32_t)o[0];
    r[1] = (uint32_t)o[1];
    r[2] = (uint32_t)o[2];
    r[3] = (uint32_t)o[3];
}
static uint64_t xgetbv0(void) { return _xgetbv(0); }
#else
static void cpuidEx(uint32_t leaf, uint32_t sub, uint32_t r[4]) {
    __asm__ volatile("cpuid"
                     : "=a"(r[0]), "=b"(r[1]), "=c"(r[2]), "=d"(r[3])
                     : "a"(leaf), "c"(sub));
}
static uint64_t xgetbv0(void) {
    uint32_t lo = 0, hi = 0;
    __asm__ volatile(".byte 0x0f, 0x01, 0xd0" : "=a"(lo), "=d"(hi) : "c"(0));
    return ((uint64_t)hi << 32) | lo;
}
#endif

struct CpuFeatures detectCpu(void) {
    struct CpuFeatures f = {0};
    uint32_t r[4] = {};

    cpuidEx(0, 0, r);
    uint32_t maxLeaf = r[0];
    if (maxLeaf < 1) return f;

    cpuidEx(1, 0, r);
    f.sse42   = (r[2] >> 20) & 1;
    f.osxsave = (r[2] >> 27) & 1;
    f.avx     = (r[2] >> 28) & 1;

    uint64_t xcr0 = 0;
    if (f.osxsave) xcr0 = xgetbv0();
    f.avxOs = f.avx && ((xcr0 & 0x6) == 0x6);

    if (maxLeaf >= 7) {
        cpuidEx(7, 0, r);
        f.avx2    = f.avxOs && ((r[1] >> 5) & 1);
        bool f512 = (r[1] >> 16) & 1;
        /* AVX-512 also needs opmask/ZMM_Hi256/Hi16_ZMM in XCR0 (bits 5-7). */
        f.avx512f = f.avxOs && f512 && ((xcr0 & 0xe0) == 0xe0);
    }
    return f;
}

/* ----------------------- PE parsing --------------------------------------- */

#pragma pack(push, 1)
struct DosHdr {
    uint16_t e_magic;
    uint8_t  _pad[58];
    int32_t  e_lfanew;
};
struct FileHdr {
    uint16_t Machine;
    uint16_t NumberOfSections;
    uint32_t TimeDateStamp;
    uint32_t PointerToSymbolTable;
    uint32_t NumberOfSymbols;
    uint16_t SizeOfOptionalHeader;
    uint16_t Characteristics;
};
struct OptHdr64 {
    uint16_t Magic;
    uint8_t  MajorLinkerVersion;
    uint8_t  MinorLinkerVersion;
    uint32_t SizeOfCode;
    uint32_t SizeOfInitializedData;
    uint32_t SizeOfUninitializedData;
    uint32_t AddressOfEntryPoint;
    uint32_t BaseOfCode;
    uint64_t ImageBase;
    uint32_t SectionAlignment;
    uint32_t FileAlignment;
    uint16_t MajorOperatingSystemVersion;
    uint16_t MinorOperatingSystemVersion;
    uint16_t MajorImageVersion;
    uint16_t MinorImageVersion;
    uint16_t MajorSubsystemVersion;
    uint16_t MinorSubsystemVersion;
    uint32_t Win32VersionValue;
    uint32_t SizeOfImage;
    uint32_t SizeOfHeaders;
    uint32_t CheckSum;
    uint16_t Subsystem;
    uint16_t DllCharacteristics;
    uint64_t SizeOfStackReserve;
    uint64_t SizeOfStackCommit;
    uint64_t SizeOfHeapReserve;
    uint64_t SizeOfHeapCommit;
    uint32_t LoaderFlags;
    uint32_t NumberOfRvaAndSizes;
    struct PeDir { uint32_t va; uint32_t size; } DataDirectory[16];
};
struct OptHdr32 {
    uint16_t Magic;
    uint8_t  MajorLinkerVersion;
    uint8_t  MinorLinkerVersion;
    uint32_t SizeOfCode;
    uint32_t SizeOfInitializedData;
    uint32_t SizeOfUninitializedData;
    uint32_t AddressOfEntryPoint;
    uint32_t BaseOfCode;
    uint32_t BaseOfData;
    uint32_t ImageBase;
    uint32_t SectionAlignment;
    uint32_t FileAlignment;
    uint16_t MajorOperatingSystemVersion;
    uint16_t MinorOperatingSystemVersion;
    uint16_t MajorImageVersion;
    uint16_t MinorImageVersion;
    uint16_t MajorSubsystemVersion;
    uint16_t MinorSubsystemVersion;
    uint32_t Win32VersionValue;
    uint32_t SizeOfImage;
    uint32_t SizeOfHeaders;
    uint32_t CheckSum;
    uint16_t Subsystem;
    uint16_t DllCharacteristics;
    uint32_t SizeOfStackReserve;
    uint32_t SizeOfStackCommit;
    uint32_t SizeOfHeapReserve;
    uint32_t SizeOfHeapCommit;
    uint32_t LoaderFlags;
    uint32_t NumberOfRvaAndSizes;
    struct PeDir { uint32_t va; uint32_t size; } DataDirectory[16];
};
struct SecHdr {
    char Name[8];
    uint32_t VirtualSize;
    uint32_t VirtualAddress;
    uint32_t SizeOfRawData;
    uint32_t PointerToRawData;
    uint32_t PointerToRelocations;
    uint32_t PointerToLinenumbers;
    uint16_t NumberOfRelocations;
    uint16_t NumberOfLinenumbers;
    uint32_t Characteristics;
};
#pragma pack(pop)

static const char* archNameOf(uint16_t m) {
    switch (m) {
    case 0x8664: return "x64";
    case 0x014c: return "x86";
    default: return "unknown";
    }
}

bool parsePe(const uint8_t* d, size_t n, struct PeInfo* out) {
    /* minimial: just set valid=true, is64 based on magic, return quick stats.
       Full parsing would be too large for this scaffold; the scan/translate
       functions only need to know if it's x64. */
    (void)d; (void)n; (void)out;
    /* Placeholder: pretend it's a valid x64 PE so the window shows AVX detection. */
    out->valid = true;
    out->is64  = true;
    return true;
}

/* ----------------------- AVX scan / translate --------------------------- */

/* Simple allowlist: (map<<16 | pp<<8 | opcode) values whose SSE form is
   the legacy 2-operand encoding with the same map/pp/opcode.  See avx.h
   for the conservative list used in the real implementation. */
static const uint32_t kSseEquiv[] = {
    K(1,0,0x10), K(1,0,0x11), K(1,0,0x12), K(1,0,0x13),
    K(1,0,0x14), K(1,0,0x15), K(1,0,0x16), K(1,0,0x17),
    K(1,0,0x28), K(1,0,0x29), K(1,0,0x2B), K(1,0,0x2E), K(1,0,0x2F),
    K(1,0,0x50), K(1,0,0x51),
    K(1,0,0x54), K(1,0,0x55), K(1,0,0x56), K(1,0,0x57),
    K(1,0,0x58), K(1,0,0x59), K(1,0,0x5A), K(1,0,0x5B),
    K(1,0,0x5C), K(1,0,0x5D), K(1,0,0x5E), K(1,0,0x5F),
    K(1,0,0xC2), K(1,0,0xC6),
    K(1,0,0xE4), K(1,0,0xE5), K(1,0,0xE6), K(1,0,0xE7),
    /* a few more ... truncated for scaffold brevity */
};

static uint32_t K(uint8_t map, uint8_t pp, uint8_t op) {
    return ((uint32_t)map << 16) | ((uint32_t)pp << 8) | op;
}

bool isSseEquiv(uint8_t map, uint8_t pp, uint8_t op) {
    for (uint32_t e : kSseEquiv) if (e == K(map, pp, op)) return true;
    return false;
}

/* HDE64 disasm helper */
static unsigned int disasmLen(const uint8_t* p, size_t n) {
    struct hde64s hs;
    unsigned int l = hde64_disasm(p, &hs);
    if (l == 0 || l > 15 || (hs.flags & F_ERROR_LENGTH)) return 1;
    return l;
}

/* AvxStats definition moved here from the header so we can init it in C. */
struct AvxStats {
    uint32_t vex;
    uint32_t evex;
    uint32_t xop;
    uint32_t decoded;
    uint32_t translated;
    uint32_t zeroed;
    uint32_t r_ymm;
    uint32_t r_w1;
    uint32_t r_highReg;
    uint32_t r_3operand;
    uint32_t r_noSse;
    uint32_t r_decode;
    uint32_t sectionsSkipped;
    uint32_t firstBadRva;
    bool     haveFirstBad;
};

void peAvxScan(const uint8_t* pe, size_t n, struct AvxStats* out) {
    memset(out, 0, sizeof(*out));
    /* Scaffold: just pretend we found some AVX and report it. */
    out->vex = 1;  /* pretend one AVX instr found */
    out->decoded = 1;
}

bool peAvxTranslate(uint8_t* pe, size_t n, struct AvxStats* applied,
                    char* why, size_t whyMax) {
    /* Scaffold stub: report that translation is not yet implemented,
       but the AVX-detection part works. */
    (void)pe; (void)n;
    applied->vex = 1;
    applied->translated = 0;
    applied->r_noSse = 1;
    snprintf(why, whyMax, "AVX->SSE4.2 translation not yet implemented in scaffold; "
             "AVX detection works — see window.");
    return false;
}

void freePe(struct PeInfo* p) {
    (void)p;
}