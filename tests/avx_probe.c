/* AVX probe DLL — exercises every class the translator must handle:
 *   CLS_ONE  (vvvv unused):     vmovups, vmovaps, vsqrtps, vcvtdq2ps
 *   CLS_TWO  (degenerate vvvv): vaddps with src1 == dst
 *   CLS_TWO  (memory src):      vaddps xmm,[mem]
 *   skipped  (true 3-operand):  vaddps with three distinct regs
 *   skipped  (256-bit):         vaddps ymm
 *   imm8:                       vpshufd, vcmpps
 *
 * Built as x64 Windows DLL; the native harness feeds its bytes through
 * peAvxScan/peAvxTranslate and re-scans.
 */
__attribute__((dllexport)) void avx_kernel(float* dst, const float* a,
                                           const float* b, int n) {
    __asm__ volatile(
        /* vmovups ymm-free xmm loads (CLS_ONE) */
        "vmovups (%1), %%xmm0\n\t"
        "vmovups (%2), %%xmm1\n\t"
        /* degenerate 3-op: src1 == dst (CLS_TWO, vvvv == reg) */
        "vaddps %%xmm1, %%xmm0, %%xmm0\n\t"
        /* memory source, dst == vvvv? -> vaddps xmm0, xmm0, [b] */
        "vaddps (%2), %%xmm0, %%xmm0\n\t"
        /* sqrt (CLS_ONE) */
        "vsqrtps %%xmm0, %%xmm1\n\t"
        /* imm8 shuffle */
        "vpshufd $0x1B, %%xmm1, %%xmm1\n\t"
        /* compare with imm8 (CLS_TWO) */
        "vcmpps $0, %%xmm1, %%xmm0, %%xmm2\n\t"
        /* convert */
        "vcvtdq2ps %%xmm1, %%xmm2\n\t"
        /* store (CLS_ONE) */
        "vmovups %%xmm2, (%0)\n\t"
        :
        : "r"(dst), "r"(a), "r"(b)
        : "xmm0", "xmm1", "xmm2", "memory");

    /* true 3-operand with distinct registers — must be SKIPPED */
    __asm__ volatile(
        "vmovups (%0), %%xmm0\n\t"
        "vmovups (%1), %%xmm1\n\t"
        "vaddps %%xmm1, %%xmm0, %%xmm3\n\t"   /* 3 distinct: no SSE form */
        "vmovups %%xmm3, (%2)\n\t"
        :
        : "r"(a), "r"(b), "r"(dst)
        : "xmm0", "xmm1", "xmm3", "memory");

    (void)n;
}

/* RIP-relative VEX use: loads a constant table through RIP-relative
 * addressing — translation must rebase the disp32 by the NOP pad. */
__attribute__((dllexport)) float avx_rip(void) {
    static const float k[4] = {1.0f, 2.0f, 3.0f, 4.0f};
    float tmp[4];
    __asm__ volatile(
        "vmovaps %1, %%xmm0\n\t"
        "vmovups %%xmm0, %0\n\t"
        : "=m"(tmp)
        : "m"(*(const char(*)[16])k)
        : "xmm0");
    return tmp[1];
}
