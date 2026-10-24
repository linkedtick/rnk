/* Real AVX -> SSE4.2 binary rewriter.
 *
 * Walks executable sections of an x64 PE, decodes VEX-prefixed instructions
 * and rewrites the conservatively-translatable subset to their legacy SSE
 * form in place, preserving total instruction length (padding with NOPs when
 * the legacy encoding is shorter).  Length preservation keeps RIP-relative
 * addressing and branch targets valid; RIP-relative displacements are
 * rebased by the padding amount.
 *
 * Equivalence rules (AVX dst = ModRM.reg, src1 = VEX.vvvv, src2 = ModRM.rm;
 * legacy SSE dst = ModRM.reg = implicit src1, src2 = ModRM.rm):
 *   CLS_ONE: SSE form takes a single register/memory source (moves, loads,
 *            stores, converts, sqrt).  VEX.vvvv must be the unused encoding
 *            (field 1111).  Translation is always equivalent.
 *   CLS_TWO: SSE form is dst OP= src (arithmetic/logic/compare/shuffle).
 *            VEX.vvvv must equal the destination register (degenerate
 *            3-operand form where src1 == dst); then VEX and SSE compute
 *            the same thing.
 *   CLS_BOTH: both forms exist for the opcode (shift groups 71/72/73).
 *
 * Everything else (true 3-operand uses, 256-bit ymm, AVX-512 EVEX, XOP,
 * high registers xmm8-15, W=1 forms needing REX.W) is counted and skipped.
 */
#include "avx.h"
#include "pe.h"
#include "hde/hde64.h"
#include <string.h>
#include <stdio.h>

/* ----------------------------- CPU features ------------------------------ */

#if defined(_MSC_VER)
#include <intrin.h>
static void cpuidEx(uint32_t leaf, uint32_t sub, uint32_t r[4]) {
    int o[4] = {0, 0, 0, 0};
    __cpuidex(o, (int)leaf, (int)sub);
    r[0] = (uint32_t)o[0]; r[1] = (uint32_t)o[1];
    r[2] = (uint32_t)o[2]; r[3] = (uint32_t)o[3];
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

CpuFeatures cpuFeatures(void) {
    CpuFeatures f;
    uint32_t r[4];
    memset(&f, 0, sizeof(f));

    cpuidEx(0, 0, r);
    if (r[0] < 1) return f;

    cpuidEx(1, 0, r);
    f.sse42   = (r[2] >> 20) & 1;
    f.osxsave = (r[2] >> 27) & 1;
    f.avx     = (r[2] >> 28) & 1;

    uint64_t xcr0 = f.osxsave ? xgetbv0() : 0;
    f.avxOs = f.avx && ((xcr0 & 0x6) == 0x6);   /* XMM+YMM state enabled */

    if (r[0] >= 7) {
        cpuidEx(7, 0, r);
        f.avx2    = f.avxOs && ((r[1] >> 5) & 1);
        f.avx512f = f.avxOs && ((r[1] >> 16) & 1) && ((xcr0 & 0xe0) == 0xe0);
    }
    return f;
}

/* --------------------------- SSE equivalence table ------------------------ */

#define CLS_ONE   1   /* vvvv must be 1111 (unused)                */
#define CLS_TWO   2   /* vvvv must equal dst (degenerate 3-op)     */
#define CLS_BOTH  3   /* either of the above                       */

typedef struct { uint8_t map, pp, op, cls; } SseEntry;

static const SseEntry kSse[] = {
    /* map 1 (0F): SSE/SSE2/SSE3 moves, loads, stores, converts (vvvv unused) */
    {1,0,0x10,CLS_ONE}, {1,1,0x10,CLS_ONE}, {1,2,0x10,CLS_ONE}, {1,3,0x10,CLS_ONE}, /* movups/movupd/movss/movsd ld */
    {1,0,0x11,CLS_ONE}, {1,1,0x11,CLS_ONE}, {1,2,0x11,CLS_ONE}, {1,3,0x11,CLS_ONE}, /* store/reg-reg             */
    {1,0,0x12,CLS_ONE}, {1,1,0x12,CLS_ONE}, {1,3,0x12,CLS_ONE}, /* movlps/movlpd/movddup (mem src only) */
    {1,0,0x13,CLS_ONE}, {1,1,0x13,CLS_ONE},                     /* movlps/movlpd store       */
    {1,0,0x16,CLS_ONE}, {1,1,0x16,CLS_ONE},                     /* movhps/movhpD load         */
    {1,0,0x17,CLS_ONE}, {1,1,0x17,CLS_ONE},                     /* movhps/movhpd store        */
    {1,0,0x28,CLS_ONE}, {1,1,0x28,CLS_ONE},                     /* movaps/movapd ld           */
    {1,0,0x29,CLS_ONE}, {1,1,0x29,CLS_ONE},                     /* movaps/movapd st           */
    {1,0,0x2A,CLS_ONE}, {1,2,0x2A,CLS_ONE},                     /* cvtsi2ps/cvtsi2sd          */
    {1,0,0x2B,CLS_ONE}, {1,1,0x2B,CLS_ONE},                     /* movntps/movntpd            */
    {1,0,0x2C,CLS_ONE}, {1,1,0x2C,CLS_ONE}, {1,2,0x2C,CLS_ONE}, {1,3,0x2C,CLS_ONE}, /* cvtt* */
    {1,0,0x2D,CLS_ONE}, {1,1,0x2D,CLS_ONE}, {1,2,0x2D,CLS_ONE}, {1,3,0x2D,CLS_ONE}, /* cvt*  */
    {1,0,0x2E,CLS_ONE}, {1,1,0x2E,CLS_ONE},                     /* ucomiss/comiss             */
    {1,0,0x2F,CLS_ONE}, {1,1,0x2F,CLS_ONE},                     /* ucomisd/comisd             */
    {1,0,0x51,CLS_ONE}, {1,1,0x51,CLS_ONE}, {1,2,0x51,CLS_ONE}, {1,3,0x51,CLS_ONE}, /* sqrt  */
    {1,0,0x5A,CLS_ONE}, {1,1,0x5A,CLS_ONE}, {1,2,0x5A,CLS_ONE}, {1,3,0x5A,CLS_ONE}, /* cvt   */
    {1,0,0x5B,CLS_ONE}, {1,1,0x5B,CLS_ONE},                     /* cvtdq2ps/cvtps2dq          */
    {1,0,0x6E,CLS_ONE}, {1,1,0x6E,CLS_ONE},                     /* movd/movq -> xmm           */
    {1,1,0x6F,CLS_ONE}, {1,2,0x6F,CLS_ONE},                     /* movdqa/movdqu ld           */
    {1,1,0x7E,CLS_ONE}, {1,2,0x7E,CLS_ONE},                     /* movd/movq -> xmm           */
    {1,1,0x7F,CLS_ONE}, {1,2,0x7F,CLS_ONE},                     /* movdqa/movdqu st           */
    {1,1,0xD6,CLS_ONE},                                         /* movq store                 */
    {1,0,0xE6,CLS_ONE}, {1,1,0xE6,CLS_ONE}, {1,2,0xE6,CLS_ONE}, {1,3,0xE6,CLS_ONE}, /* cvt  */
    {1,0,0xE7,CLS_ONE}, {1,1,0xE7,CLS_ONE},                     /* movntdq/movntpd            */
    {1,0,0xF0,CLS_ONE}, {1,2,0xF0,CLS_ONE},                     /* lddqu/movddup              */

    /* map 1: 2-operand SSE (dst OP= src) — degenerate VEX only */
    {1,0,0x14,CLS_TWO}, {1,1,0x14,CLS_TWO},                     /* unpcklps/pd                */
    {1,0,0x15,CLS_TWO}, {1,1,0x15,CLS_TWO},                     /* unpckhps/pd                */
    {1,0,0x54,CLS_TWO}, {1,1,0x54,CLS_TWO},                     /* andps/andpd                */
    {1,0,0x55,CLS_TWO}, {1,1,0x55,CLS_TWO},                     /* andnps/andnpd              */
    {1,0,0x56,CLS_TWO}, {1,1,0x56,CLS_TWO},                     /* orps/orpd                  */
    {1,0,0x57,CLS_TWO}, {1,1,0x57,CLS_TWO},                     /* xorps/xorpd                */
    {1,0,0x58,CLS_TWO}, {1,1,0x58,CLS_TWO}, {1,2,0x58,CLS_TWO}, {1,3,0x58,CLS_TWO}, /* add */
    {1,0,0x59,CLS_TWO}, {1,1,0x59,CLS_TWO}, {1,2,0x59,CLS_TWO}, {1,3,0x59,CLS_TWO}, /* mul */
    {1,0,0x5C,CLS_TWO}, {1,1,0x5C,CLS_TWO}, {1,2,0x5C,CLS_TWO}, {1,3,0x5C,CLS_TWO}, /* sub */
    {1,0,0x5D,CLS_TWO}, {1,1,0x5D,CLS_TWO}, {1,2,0x5D,CLS_TWO}, {1,3,0x5D,CLS_TWO}, /* min */
    {1,0,0x5E,CLS_TWO}, {1,1,0x5E,CLS_TWO}, {1,2,0x5E,CLS_TWO}, {1,3,0x5E,CLS_TWO}, /* div */
    {1,0,0x5F,CLS_TWO}, {1,1,0x5F,CLS_TWO}, {1,2,0x5F,CLS_TWO}, {1,3,0x5F,CLS_TWO}, /* max */
    {1,0,0xC2,CLS_TWO}, {1,1,0xC2,CLS_TWO}, {1,2,0xC2,CLS_TWO}, {1,3,0xC2,CLS_TWO}, /* cmp+imm8 */
    {1,0,0xC4,CLS_TWO}, {1,1,0xC4,CLS_TWO},                     /* pinsrw +imm8               */
    {1,1,0xC5,CLS_ONE},                                         /* pextrw  +imm8              */
    {1,0,0xC6,CLS_TWO}, {1,1,0xC6,CLS_TWO},                     /* shufps/shufpd +imm8        */
    {1,1,0x70,CLS_ONE}, {1,2,0x70,CLS_ONE}, {1,3,0x70,CLS_ONE}, /* pshufd/lw/hw +imm8         */
    {1,1,0x71,CLS_BOTH}, {1,2,0x71,CLS_BOTH}, {1,3,0x71,CLS_BOTH},
    {1,1,0x72,CLS_BOTH}, {1,2,0x72,CLS_BOTH}, {1,3,0x72,CLS_BOTH},
    {1,1,0x73,CLS_BOTH}, {1,2,0x73,CLS_BOTH}, {1,3,0x73,CLS_BOTH},

    /* map 1 integer (66): SSE2 core */
    {1,1,0x60,CLS_TWO}, {1,1,0x61,CLS_TWO}, {1,1,0x62,CLS_TWO}, {1,1,0x63,CLS_TWO},
    {1,1,0x64,CLS_TWO}, {1,1,0x65,CLS_TWO}, {1,1,0x66,CLS_TWO}, {1,1,0x67,CLS_TWO},
    {1,1,0x68,CLS_TWO}, {1,1,0x69,CLS_TWO}, {1,1,0x6A,CLS_TWO}, {1,1,0x6B,CLS_TWO},
    {1,1,0x6C,CLS_TWO}, {1,1,0x6D,CLS_TWO},
    {1,1,0xD0,CLS_TWO}, {1,1,0xD1,CLS_TWO}, {1,1,0xD2,CLS_TWO}, {1,1,0xD3,CLS_TWO},
    {1,1,0xD4,CLS_TWO}, {1,1,0xD5,CLS_TWO}, {1,1,0xD8,CLS_TWO}, {1,1,0xD9,CLS_TWO},
    {1,1,0xDA,CLS_TWO}, {1,1,0xDB,CLS_TWO}, {1,1,0xDC,CLS_TWO}, {1,1,0xDD,CLS_TWO},
    {1,1,0xDE,CLS_TWO}, {1,1,0xDF,CLS_TWO},
    {1,1,0xE0,CLS_TWO}, {1,1,0xE1,CLS_TWO}, {1,1,0xE2,CLS_TWO}, {1,1,0xE3,CLS_TWO},
    {1,1,0xE4,CLS_TWO}, {1,1,0xE5,CLS_TWO}, {1,1,0xE8,CLS_TWO}, {1,1,0xE9,CLS_TWO},
    {1,1,0xEA,CLS_TWO}, {1,1,0xEB,CLS_TWO}, {1,1,0xEC,CLS_TWO}, {1,1,0xED,CLS_TWO},
    {1,1,0xEE,CLS_TWO}, {1,1,0xEF,CLS_TWO},
    {1,1,0xF1,CLS_TWO}, {1,1,0xF2,CLS_TWO}, {1,1,0xF3,CLS_TWO}, {1,1,0xF4,CLS_TWO},
    {1,1,0xF5,CLS_TWO}, {1,1,0xF6,CLS_TWO}, {1,1,0xF8,CLS_TWO}, {1,1,0xF9,CLS_TWO},
    {1,1,0xFA,CLS_TWO}, {1,1,0xFB,CLS_TWO}, {1,1,0xFC,CLS_TWO}, {1,1,0xFD,CLS_TWO},
    {1,1,0xFE,CLS_TWO}, {1,1,0xCB,CLS_TWO}, {1,1,0xCF,CLS_TWO},

    /* map 2 (0F38): SSSE3 + SSE4.1 */
    {2,1,0x00,CLS_TWO}, {2,1,0x01,CLS_TWO}, {2,1,0x02,CLS_TWO}, {2,1,0x03,CLS_TWO},
    {2,1,0x04,CLS_TWO}, {2,1,0x05,CLS_TWO}, {2,1,0x06,CLS_TWO}, {2,1,0x07,CLS_TWO},
    {2,1,0x08,CLS_TWO}, {2,1,0x09,CLS_TWO}, {2,1,0x0A,CLS_TWO}, {2,1,0x0B,CLS_TWO},
    {2,1,0x10,CLS_ONE}, {2,1,0x14,CLS_ONE}, {2,1,0x15,CLS_ONE}, {2,1,0x17,CLS_ONE},
    {2,1,0x1C,CLS_ONE}, {2,1,0x1D,CLS_ONE}, {2,1,0x1E,CLS_ONE},
    {2,1,0x20,CLS_ONE}, {2,1,0x21,CLS_ONE}, {2,1,0x22,CLS_ONE}, {2,1,0x23,CLS_ONE},
    {2,1,0x24,CLS_ONE}, {2,1,0x25,CLS_ONE},
    {2,1,0x28,CLS_TWO}, {2,1,0x29,CLS_TWO}, {2,1,0x2B,CLS_TWO},
    {2,1,0x2C,CLS_ONE}, {2,1,0x2D,CLS_ONE}, {2,1,0x2E,CLS_ONE}, {2,1,0x2F,CLS_ONE},
    {2,1,0x30,CLS_ONE}, {2,1,0x31,CLS_ONE}, {2,1,0x32,CLS_ONE}, {2,1,0x33,CLS_ONE},
    {2,1,0x34,CLS_ONE}, {2,1,0x35,CLS_ONE},
    {2,1,0x37,CLS_TWO}, {2,1,0x38,CLS_TWO}, {2,1,0x39,CLS_TWO}, {2,1,0x3A,CLS_TWO},
    {2,1,0x3B,CLS_TWO}, {2,1,0x3C,CLS_TWO}, {2,1,0x3D,CLS_TWO}, {2,1,0x3E,CLS_TWO},
    {2,1,0x3F,CLS_TWO}, {2,1,0x40,CLS_TWO}, {2,1,0x41,CLS_ONE},
    {2,0,0xF0,CLS_ONE}, {2,0,0xF1,CLS_ONE},                     /* movbe                      */
    {2,0,0xF6,CLS_ONE},                                         /* crc32                      */

    /* map 3 (0F3A): SSE4.1 (all carry imm8) */
    {3,1,0x08,CLS_TWO}, {3,1,0x09,CLS_TWO}, {3,1,0x0A,CLS_TWO}, {3,1,0x0B,CLS_TWO},
    {3,1,0x0C,CLS_TWO}, {3,1,0x0D,CLS_TWO}, {3,1,0x0E,CLS_TWO}, {3,1,0x0F,CLS_TWO},
    {3,1,0x10,CLS_ONE}, {3,1,0x11,CLS_ONE}, {3,1,0x12,CLS_ONE}, {3,1,0x14,CLS_ONE},
    {3,1,0x20,CLS_TWO}, {3,1,0x21,CLS_TWO}, {3,1,0x22,CLS_TWO},
    {3,1,0x40,CLS_TWO}, {3,1,0x41,CLS_TWO}, {3,1,0x42,CLS_TWO}, {3,1,0x44,CLS_TWO},
    {3,1,0x60,CLS_TWO}, {3,1,0x61,CLS_TWO}, {3,1,0x62,CLS_TWO}, {3,1,0x63,CLS_TWO},
};

static const SseEntry* findSse(uint8_t map, uint8_t pp, uint8_t op) {
    for (size_t i = 0; i < sizeof(kSse) / sizeof(kSse[0]); i++)
        if (kSse[i].map == map && kSse[i].pp == pp && kSse[i].op == op)
            return &kSse[i];
    return NULL;
}

/* ------------------------------ VEX decoding ------------------------------ */

typedef struct {
    int    vexLen;      /* 2 (C5) or 3 (C4)          */
    uint8_t map;        /* m-mmmm: 1=0F 2=0F38 3=0F3A */
    uint8_t pp;         /* 0=none 1=66 2=F3 3=F2      */
    int    L;           /* 0 = 128-bit                */
    int    W;           /* REX.W equivalent           */
    uint8_t vvvv;       /* raw inverted field         */
    int    R, X, B;     /* extension bits (1 = none)  */
} Vex;

typedef struct {
    int len;            /* tail length from modrm (incl. modrm) */
    uint8_t mod, reg, rm;
    int isRipRel;
    int dispOff;        /* offset of disp32 within tail, -1 if none */
} Tail;

static int opcodeHasImm8(uint8_t map, uint8_t op) {
    if (map == 3) return 1;                              /* every 0F3A op */
    if (map != 1) return 0;
    return op == 0xC2 || op == 0xC6 ||
           op == 0x70 || op == 0x71 || op == 0x72 || op == 0x73;
}

/* Parse tail at p (must have at least maxAvail bytes).  Returns tail length
   in *t, or -1 if it does not fit in maxAvail. */
static int parseTail(const uint8_t* p, size_t maxAvail, int imm8, Tail* t) {
    if (maxAvail < 1) return -1;
    memset(t, 0, sizeof(*t));
    t->dispOff = -1;
    t->mod = p[0] >> 6;
    t->reg = (p[0] >> 3) & 7;
    t->rm  = p[0] & 7;
    t->len = 1;

    if (t->mod != 3) {
        if (t->rm == 4) {                                /* SIB */
            if (maxAvail < 2) return -1;
            uint8_t sib = p[1];
            t->len = 2;
            if (t->mod == 0 && (sib & 7) == 5) {         /* disp32 after SIB */
                if (maxAvail < 6) return -1;
                t->dispOff = 2;
                t->len = 6;
            }
        } else if (t->mod == 0 && t->rm == 5) {          /* RIP-relative */
            if (maxAvail < 5) return -1;
            t->isRipRel = 1;
            t->dispOff = 1;
            t->len = 5;
        }
        if (t->mod == 1) {                               /* disp8 */
            if (maxAvail < (size_t)t->len + 1) return -1;
            t->len += 1;
        } else if (t->mod == 2) {                        /* disp32 */
            if (maxAvail < (size_t)t->len + 4) return -1;
            t->len += 4;
        }
    }
    if (imm8) {
        if (maxAvail < (size_t)t->len + 1) return -1;
        t->len += 1;
    }
    return t->len;
}

static int parseVex(const uint8_t* ip, size_t avail, Vex* v) {
    if (avail < 3) return -1;
    memset(v, 0, sizeof(*v));
    if (ip[0] == 0xC5) {
        uint8_t b = ip[1];
        v->vexLen = 2;
        v->map    = 1;
        v->R      = (b >> 7) & 1;
        v->X      = 1;
        v->B      = 1;
        v->vvvv   = (b >> 3) & 0xF;
        v->L      = (b >> 2) & 1;
        v->pp     = b & 3;
        v->W      = 0;
    } else {
        uint8_t b1 = ip[1], b2 = ip[2];
        v->vexLen = 3;
        v->R      = (b1 >> 7) & 1;
        v->X      = (b1 >> 6) & 1;
        v->B      = (b1 >> 5) & 1;
        v->map    = b1 & 0x1F;
        v->W      = (b2 >> 7) & 1;
        v->vvvv   = (b2 >> 3) & 0xF;
        v->L      = (b2 >> 2) & 1;
        v->pp     = b2 & 3;
    }
    return 0;
}

/* Legacy SSE prefix byte for pp, or 0. */
static uint8_t ppPrefix(uint8_t pp) {
    static const uint8_t t[4] = {0, 0x66, 0xF3, 0xF2};
    return t[pp & 3];
}

/* ------------------------------ core walker ------------------------------- */

typedef struct {
    AvxStats* st;
    uint8_t*  out;      /* NULL for scan-only                      */
    const uint8_t* secStart;
    const uint8_t* secEnd;
} WalkCtx;

/* Analyze one VEX instruction.  Returns its total length, or 0 on decode
   failure.  *xlat receives rewrite info when the instruction is
   translatable. */
static int analyzeVex(const uint8_t* ip, const uint8_t* end, AvxStats* st,
                      const SseEntry** outEntry, Vex* outV, Tail* outT, int* outImm8) {
    size_t avail = (size_t)(end - ip);
    Vex v;
    if (parseVex(ip, avail, &v) < 0) { st->skippedDecode++; return 0; }

    if (v.map < 1 || v.map > 3) { st->skippedDecode++; return 0; }

    uint8_t op = ip[v.vexLen];
    int imm8 = opcodeHasImm8(v.map, op);
    Tail t;
    if (parseTail(ip + v.vexLen + 1, avail - (size_t)v.vexLen - 1, imm8, &t) < 0) {
        st->skippedDecode++;
        return 0;
    }
    int total = v.vexLen + 1 + t.len;
    if (total > 15) { st->skippedDecode++; return 0; }

    st->vex++;

    /* classification of skips (for honest reporting) */
    if (v.L)                       { st->skippedYmm++;      return total; }
    if (v.W)                       { st->skippedNoSse++;    return total; }
    if (!v.R || !v.B)              { st->skippedHighReg++;  return total; }
    if (t.mod != 3 && t.rm == 4 && !v.X) { st->skippedHighReg++; return total; }

    const SseEntry* e = findSse(v.map, v.pp, op);
    if (!e)                        { st->skippedNoSse++;    return total; }

    /* reg-reg moves 0F 12/13: memory-form only (reg forms are movhlps/movlhps
       whose vvvv semantics differ) */
    if ((op == 0x12 || op == 0x13) && t.mod == 3 && e->cls == CLS_ONE) {
        st->skippedNoSse++;
        return total;
    }

    int vvvvReg = v.vvvv ^ 0xF;                     /* decoded vvvv register */
    int ok;
    if (e->cls == CLS_ONE)      ok = (v.vvvv == 0xF);
    else if (e->cls == CLS_TWO) ok = (vvvvReg == t.reg);
    else                        ok = (v.vvvv == 0xF) || (vvvvReg == t.reg);

    if (!ok) { st->skipped3Op++; return total; }

    st->translated++;

    if (outEntry) *outEntry = e;
    if (outV)     *outV = v;
    if (outT)     *outT = t;
    if (outImm8)  *outImm8 = imm8;
    return total;
}

/* Rewrite one translatable VEX instruction into out (length preserved). */
static void emitSse(const uint8_t* ip, int total, const Vex* v, const Tail* t,
                    uint8_t* dst) {
    int newLen = (ppPrefix(v->pp) ? 1 : 0) + (v->map == 1 ? 1 : 2) + 1 + t->len;
    int pad = total - newLen; /* >= 0 by construction */

    uint8_t* o = dst;
    if (ppPrefix(v->pp)) *o++ = ppPrefix(v->pp);
    *o++ = 0x0F;
    if (v->map == 2) *o++ = 0x38;
    if (v->map == 3) *o++ = 0x3A;
    *o++ = ip[v->vexLen];                           /* opcode */
    memcpy(o, ip + v->vexLen + 1, (size_t)t->len);  /* modrm/sib/disp/imm verbatim */
    o += t->len;

    /* Pad to original length if SSE is shorter. */
    while (o < dst + total) *o++ = 0x90;            /* NOP pad to original length */

    /* Rebase RIP-relative displacement by the padding delta. */
    if (t->isRipRel && t->dispOff >= 0) {
        uint8_t* disp = dst + (ppPrefix(v->pp) ? 1 : 0) + (v->map == 1 ? 1 : 2) + 1 + t->dispOff;
        int32_t d;
        memcpy(&d, disp, 4);
        d += pad;
        memcpy(disp, &d, 4);
    }
}

static void walkSection(WalkCtx* ctx) {
    const uint8_t* ip = ctx->secStart;
    while (ip < ctx->secEnd) {
        size_t avail = (size_t)(ctx->secEnd - ip);

        if (ip[0] == 0xC4 || ip[0] == 0xC5) {
            const SseEntry* e = NULL;
            Vex v; Tail t; int imm8 = 0;
            int total = analyzeVex(ip, ctx->secEnd, ctx->st, &e, &v, &t, &imm8);
            if (total <= 0) break;
            if (e && ctx->out) {
                emitSse(ip, total, &v, &t, ctx->out + (ip - ctx->secStart));
            }
            ctx->st->instructions++;
            ip += total;
            continue;
        }
        if (ip[0] == 0x62) {                        /* EVEX: AVX-512, not
                                                       expressible in SSE —
                                                       stop this section */
            ctx->st->evex++;
            break;
        }
        if (ip[0] == 0x8F && avail >= 2 && (ip[1] & 0x1F) >= 8) {
            ctx->st->xop++;                          /* XOP prefix */
            break;
        }

        hde64s hs;
        unsigned len = hde64_disasm(ip, &hs);
        if (len == 0 || len > 15 || (hs.flags & F_ERROR) ||
            len > avail) {
            ctx->st->skippedDecode++;
            fprintf(stderr, "[walk] decode stop at sec+%zu: bytes %02X %02X %02X %02X flags=0x%X len=%u\n",
                    (size_t)(ip - ctx->secStart), ip[0],
                    avail > 1 ? ip[1] : 0, avail > 2 ? ip[2] : 0,
                    avail > 3 ? ip[3] : 0, hs.flags, len);
            break;
        }
        ctx->st->instructions++;
        ip += len;
    }
}

/* ------------------------------ public API -------------------------------- */

static bool walkImage(const uint8_t* data, size_t n, AvxStats* out,
                      uint8_t* buf /* NULL = scan */,
                      char* err, size_t errMax) {
    PeImage pe;
    if (!peParse(data, n, &pe, err, errMax)) return false;
    memset(out, 0, sizeof(*out));

    for (int i = 0; i < pe.numSections; i++) {
        const PeSection* s = &pe.sec[i];
        if (!(s->chars & PE_SCN_EXEC) || s->rawSize == 0) continue;
        if ((size_t)s->rawPtr + s->rawSize > n) continue;

        WalkCtx ctx;
        ctx.st = out;
        ctx.out = buf ? buf + s->rawPtr : NULL;
        ctx.secStart = data + s->rawPtr;
        ctx.secEnd = data + s->rawPtr + s->rawSize;
        walkSection(&ctx);
    }
    return true;
}

bool peAvxScan(const uint8_t* data, size_t n, AvxStats* out,
               char* err, size_t errMax) {
    return walkImage(data, n, out, NULL, err, errMax);
}

bool peAvxTranslate(const uint8_t* orig, uint8_t* buf, size_t n,
                    AvxStats* out, char* err, size_t errMax) {
    memcpy(buf, orig, n);
    return walkImage(orig, n, out, buf, err, errMax);
}
