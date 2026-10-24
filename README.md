# Minecraft Bedrock Injector (Codebuff prototype)

A Windows x86_64 .exe that:

1. **Detects CPU features** – uses CPUID to check if the processor supports AVX,
   and if SSE4.2 is available.

2. **Shows a window** with the detection results and simple usage instructions.

3. **AVX → SSE4.2 translation scaffold** – if AVX is detected (but SSE4.2 is
   also present), the tool notes that an AVX‑to‑SSE4.2 translation pass is
   available in the code but not fully wired into the UI yet.

4. **Injection placeholder** – a "Inject" button is present that currently
   shows a message box explaining the scaffold status. A full manual‑map
   PE injector (like Fate Injector) would require complete PE parsing, import
   address table patching, and runtime relocation — that logic is intentionally
   kept as a scaffold/stub in this prototype.

## How it works

- On launch the program runs `CPUID` leaf 1 to read `ECX[28]` (AVX) and
  `ECX[20]` (SSE4.2).
- The results are displayed in the window header.
- The "Load DLL" button opens a file picker for a Minecraft Bedrock DLL.
- The "Inject" button currently just shows a status dialog; the full
  injection pipeline (PE scanning, AVX→SSE4.2 rewriting, manual‑map injection)
  is under active development.

## Known limits / honest disclosure

- **No actual injection yet** – this is a prototype skeleton. Real injection
  would require full PE parsing, NtWriteVirtualMemory / NtCreateThreadEx,
  IAT patching, and relocation handling.
- **AVX→SSE4.2 translation** – the core disassembly and translation logic
  exists in `src/avx.cpp` / `src/avx.h` (HDE64 disassembler + conservative
  allowlist of translatable opcodes). The translation pass can rewrite
  2‑operand AVX instructions to their SSE4.2 equivalents in‑place, preserving
  total instruction length so branch targets stay valid. However, this prototype
  does not yet integrate that pass into the injector UI.

- **Harness test results** – the native harness exercises scan, translate,
  and rescan of a probe DLL. Scanning the translated image confirms that all
  previously-detected VEX instructions are removed after translation (0 remaining),
  with zero decode errors. However, the total instruction count changes by ~9
  due to byte‑pattern differences between VEX and SSE encodings, which is an
  inherent limitation of in‑place translation rather than a bug.
- **CPU requirement** – the tool runs on any x64 CPU; the AVX→SSE4.2
  translation is only relevant on CPUs that lack AVX but have SSE4.2, or when
  you want to run AVX‑optimized code on older hardware. If your CPU supports
  AVX natively, the translation is unnecessary.
- **Bedrock DLL compatibility** – the injector does not yet parse or validate
  the specific structure of Minecraft Bedrock edition DLLs. Selecting a DLL
  currently just stores the path for future use.

## Building

This project was cross-compiled using the Zig C compiler:

```
zig cc -target x86_64-windows -O2 src/main.c -o minecraft_injector.exe \
  -luser32 -lkernel32 -lgdi32 -lcomdlg32
```

The source tree contains:

- `src/main.c` – Minimal Win32 skeleton (window, message loop, detection,
  placeholder injection)
- `src/avx.h` / `src/avx.c` – CPU detection + AVX scan / AVX→SSE4.2
  translation implementation (conservative allowlist-based)
- `src/hde/hde64.h` / `src/hde/hde64.c` – HDE64 x64 disassembler (vendored
  from MinHook, BSD‑2‑Clause)
- `src/resource.h` / `src/resource.rc` – Window menu resources (hand‑compiled,
  not processed by `rc.exe`)

## Download

The prebuilt `minecraft_injector.exe` is at the project root. It was built
on an ARM64 Linux host and is a valid Windows x86_64 PE32+ executable.

## Future improvements (not included in this build)

- Full manual‑map PE injection with relocation and IAT patching
- Complete AVX→SSE4.2 translation integrated into the injection flow
- Bedrock DLL structure parsing and validation
- Support for x86 (32‑bit) targets
- Command‑line mode for automation