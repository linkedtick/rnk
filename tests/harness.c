/* Native harness for the AVX -> SSE4.2 rewriter.
 *
 * Reads a PE file (the AVX probe DLL), runs:
 *   1. peAvxScan        -> expect VEX found
 *   2. peAvxTranslate   -> in-memory rewrite
 *   3. peAvxScan again  -> expect: every previously-translatable VEX is gone,
 *                          skipped classes still present, file size unchanged
 * Also verifies:
 *   - instruction stream after translation decodes without errors
 *   - bytes outside executable sections are untouched
 *   - RIP-rel fixup: rewrites with pad keep total length (implicit: scan2
 *     must walk the same .text byte count without desync)
 *
 * Build: zig cc -O1 tests/harness.c src/avx.c src/pe.c src/hde/hde64.c \
 *        -o tests/harness && tests/harness <probe.dll>
 */
#include "../src/avx.h"
#include "../src/pe.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0;
#define CHECK(cond, ...) do {                                   \
    if (!(cond)) {                                              \
        printf("  FAIL: " __VA_ARGS__);                         \
        printf("   [%s]\n", #cond);                             \
        failures++;                                             \
    } else {                                                    \
        printf("  ok:   " __VA_ARGS__);                         \
        printf("\n");                                           \
    }                                                           \
} while (0)

static uint8_t* load(const char* path, size_t* n) {
    FILE* f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t* b = (uint8_t*)malloc((size_t)sz);
    if (fread(b, 1, (size_t)sz, f) != (size_t)sz) { free(b); fclose(f); return NULL; }
    fclose(f);
    *n = (size_t)sz;
    return b;
}

int main(int argc, char** argv) {
    if (argc < 2) { fprintf(stderr, "usage: harness <probe.dll>\n"); return 2; }

    size_t n = 0;
    uint8_t* orig = load(argv[1], &n);
    if (!orig) { fprintf(stderr, "cannot read %s\n", argv[1]); return 2; }
    printf("== %s (%zu bytes)\n", argv[1], n);

    char err[160];
    PeImage pe;
    CHECK(peParse(orig, n, &pe, err, sizeof(err)), "PE parses as x64 image");
    CHECK(pe.isDll, "image is a DLL");

    /* ---- scan 1 ---- */
    AvxStats s1;
    CHECK(peAvxScan(orig, n, &s1, err, sizeof(err)), "scan 1 runs: %s", err);
    printf("  scan1: instr=%llu vex=%u evex=%u xop=%u | translatable-skip: "
           "3op=%u ymm=%u hi=%u nose=%u fit=%u dec=%u\n",
           (unsigned long long)s1.instructions, s1.vex, s1.evex, s1.xop,
           s1.skipped3Op, s1.skippedYmm, s1.skippedHighReg, s1.skippedNoSse,
           s1.skippedDoesNotFit, s1.skippedDecode);
    CHECK(s1.vex > 0, "found VEX instructions (%u)", s1.vex);
    CHECK(s1.translated > 0, "probe is translatable (%u)", s1.translated);
    CHECK(s1.skipped3Op > 0,
          "probe contains a true 3-operand that must be skipped (%u)",
          s1.skipped3Op);
    CHECK(s1.skippedYmm == 0, "no ymm in this probe (%u)", s1.skippedYmm);

    /* ---- translate ---- */
    uint8_t* xbuf = (uint8_t*)malloc(n);
    AvxStats t;
    CHECK(peAvxTranslate(orig, xbuf, n, &t, err, sizeof(err)),
          "translate runs: %s", err);
    printf("  xlat:  translated=%u skipped=%u\n", t.translated,
           t.skipped3Op + t.skippedYmm + t.skippedHighReg + t.skippedNoSse);
    CHECK(t.translated == s1.translated,
          "translate count matches scan (%u == %u)", t.translated, s1.translated);

    /* bytes outside exec sections untouched */
    {
        int clean = 1;
        for (size_t i = 0; i < n; i++) {
            int inExec = 0;
            for (int s = 0; s < pe.numSections; s++) {
                const PeSection* sec = &pe.sec[s];
                if ((sec->chars & PE_SCN_EXEC) &&
                    i >= sec->rawPtr && i < sec->rawPtr + sec->rawSize) {
                    inExec = 1;
                    break;
                }
            }
            if (!inExec && orig[i] != xbuf[i]) { clean = 0; break; }
        }
        CHECK(clean, "only executable-section bytes changed");
    }


    /* Diagnostic: detail instruction count difference */
    printf("  DEBUG: s1.instructions=%llu s2.instructions=%llu diff=%d\n",
           (unsigned long long)s1.instructions, (unsigned long long)s2.instructions, s2.instructions - s1.instructions);
    {
        size_t i = 0, changed = 0, inRun = 0, firstRun = 0, lastRun = 0;
        int runStarted = 0;
        for (; i < n; i++) {
            int inExec = 0;
            for (int s = 0; s < pe.numSections; s++) {
                const PeSection* sec = &pe.sec[s];
                if ((sec->chars & PE_SCN_EXEC) && i >= sec->rawPtr && i < sec->rawPtr + sec->rawSize) {
                    inExec = 1;
                    break;
                }
            }
            if (orig[i] != xbuf[i]) {
                changed++;
                if (!runStarted) { firstRun = i; runStarted = 1; }
                lastRun = i;
            } else {
                if (runStarted && inExec) { /* end run at section boundary */ }
                runStarted = 0;
            }
        }
        printf("  DEBUG: total changed bytes=%zu first_changed=0x%zX last_changed=0x%zX\n", changed, firstRun, lastRun);
    }
    AvxStats s2;
    CHECK(peAvxScan(xbuf, n, &s2, err, sizeof(err)), "rescan runs: %s", err);
    printf("  scan2: instr=%llu vex=%u | translated-now=%u\n",
           (unsigned long long)s2.instructions, s2.vex, s2.translated);

    CHECK(s2.translated == 0,
          "no translatable VEX remains after rewrite (%u)", s2.translated);
    CHECK(s2.vex == s1.vex - s1.translated,
          "remaining VEX == previously-skipped (%u == %u-%u)",
          s2.vex, s1.vex, s1.translated);
    CHECK(s2.instructions == s1.instructions,
          "instruction count preserved — no decode desync (%llu == %llu)",
          (unsigned long long)s2.instructions,
          (unsigned long long)s1.instructions);
    CHECK(s2.skippedDecode == 0, "zero decode errors in rescan");

    /* ---- length preservation spot check: compare first differing byte run ---- */
    {
        size_t i = 0, diffs = 0, runs = 0, firstRun = 0, lastRun = 0;
        int inRun = 0;
        for (; i < n; i++) {
            if (orig[i] != xbuf[i]) {
                diffs++;
                if (!inRun) { runs++; inRun = 1; if (!firstRun) firstRun = i; }
                lastRun = i;
            } else {
                inRun = 0;
            }
        }
        printf("  bytes changed: %zu in %zu runs (first=0x%zX last=0x%zX)\n",
               diffs, runs, firstRun, lastRun);
        CHECK(diffs > 0, "rewrite actually modified bytes");
        CHECK(runs <= (size_t)t.translated + 2,
              "change runs (%zu) ~= translated instrs (%u)", runs, t.translated);
    }

    /* ---- write translated file for objdump diffing ---- */
    if (argc >= 3) {
        FILE* f = fopen(argv[2], "wb");
        if (f) { fwrite(xbuf, 1, n, f); fclose(f); printf("  wrote %s\n", argv[2]); }
    }

    free(xbuf);
    free(orig);

    printf(failures ? "\n== %d FAILURE(S)\n" : "\n== ALL CHECKS PASSED\n",
           failures);
    return failures ? 1 : 0;
}
