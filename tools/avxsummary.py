"""Compact AVX-usage report for a set of x64 PE files (developer tool)."""
import collections
import os
import sys

import capstone
import pefile

FAKE_V = {"verw", "verr", "vmcall", "vmclear", "vmfunc", "vmlaunch", "vmload",
          "vmmcall", "vmptrld", "vmptrst", "vmread", "vmresume", "vmrun",
          "vmsave", "vmwrite", "vmxoff", "vmxon"}


def scan(path):
    pe = pefile.PE(path, fast_load=True)
    pe.parse_data_directories()
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
    md.skipdata = True
    total = 0
    avx = collections.Counter()
    regions = collections.Counter()
    mask = 0
    zmm = 0
    ymm = 0
    for s in pe.sections:
        if not (s.Characteristics & 0x20000000):
            continue
        data = s.get_data()
        base = pe.OPTIONAL_HEADER.ImageBase + s.VirtualAddress
        for insn in md.disasm(data, base):
            total += 1
            mn = insn.mnemonic
            if mn.startswith("v") and mn not in FAKE_V:
                avx[mn] += 1
                regions[(insn.address - base) >> 16] += 1
                ops = insn.op_str
                if "zmm" in ops:
                    zmm += 1
                if "ymm" in ops:
                    ymm += 1
                if "{k" in ops or "k1" in ops or "k2" in ops or "k3" in ops:
                    mask += 1
    n = sum(avx.values())
    regs = ""
    for lo, name in ((0, ""),):
        pass
    print(f"{os.path.basename(path):<48} size={os.path.getsize(path):>10,} "
          f"avx={n:>6} ymm={ymm:>5} zmm={zmm:>4} mask={mask:>3} "
          f"insns={total:>9,} top={','.join(f'{m}:{c}' for m, c in avx.most_common(8))}")
    if n:
        top_regions = ", ".join(f"+0x{(k << 16):X}:{v}" for k, v in
                                sorted(regions.items(), key=lambda kv: -kv[1])[:6])
        print(f"    regions {top_regions}")
    pe.close()


if __name__ == "__main__":
    for p in sys.argv[1:]:
        try:
            scan(p)
        except Exception as exc:
            print(f"{os.path.basename(p):<48} ERROR {exc}")
