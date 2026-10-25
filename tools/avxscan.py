"""Developer-only PE/AVX usage scanner for client DLLs.

Not part of the shipped tool. Requires `pip install capstone pefile`.
"""
import collections
import math
import os
import sys

import capstone
import pefile


def section_entropy(data):
    if not data:
        return 0.0
    counts = collections.Counter(data)
    total = len(data)
    return -sum((c / total) * math.log2(c / total) for c in counts.values())


def scan(path):
    pe = pefile.PE(path, fast_load=False)
    machine = pe.FILE_HEADER.Machine
    print(f"\n=== {os.path.basename(path)} ({os.path.getsize(path):,} bytes) ===")
    print(f"machine=0x{machine:04X} timestamp=0x{pe.FILE_HEADER.TimeDateStamp:08X} "
          f"dll={bool(pe.FILE_HEADER.Characteristics & 0x2000)}")
    secs = []
    for s in pe.sections:
        name = s.Name.rstrip(b"\0").decode("ascii", "replace")
        frac = s.get_entropy()
        secs.append((name, s.SizeOfRawData, frac, s.Characteristics))
        print(f"  sec {name:<10} raw={s.SizeOfRawData:>10,} ent={frac:.2f} "
              f"exec={bool(s.Characteristics & 0x20000000)}")
    imps = []
    if hasattr(pe, "DIRECTORY_ENTRY_IMPORT"):
        imps = [e.dll.decode("ascii", "replace") for e in pe.DIRECTORY_ENTRY_IMPORT]
    print(f"  imports: {', '.join(imps[:12]) or '(none)'}")

    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
    md.detail = False
    md.skipdata = True
    counts = collections.Counter()
    samples = {}
    insn_count = 0
    for s in pe.sections:
        if not (s.Characteristics & 0x20000000):
            continue
        data = s.get_data()
        for insn in md.disasm(data, pe.OPTIONAL_HEADER.ImageBase + s.VirtualAddress):
            insn_count += 1
            mn = insn.mnemonic
            if mn.startswith("v"):
                counts[mn] += 1
                if mn not in samples:
                    samples[mn] = (f"{insn.address:X}", insn.op_str)
    print(f"  instructions decoded: {insn_count:,}")
    print(f"  AVX/EVEX instruction total: {sum(counts.values()):,} "
          f"({len(counts)} distinct mnemonics)")
    for mn, n in counts.most_common(60):
        addr, ops = samples[mn]
        print(f"    {n:>6}  {mn:<12} e.g. {addr}: {mn} {ops}")
    pe.close()
    return counts


if __name__ == "__main__":
    for p in sys.argv[1:]:
        try:
            scan(p)
        except Exception as exc:
            print(f"ERROR {p}: {exc}")
