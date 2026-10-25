# RNK - Minecraft Bedrock Injector

A Windows x64 tool that loads a user-selected DLL into Minecraft Bedrock
(`Minecraft.Windows.exe`) or another 64-bit process, including packaged
(UWP/AppContainer) Minecraft. It also reports how much AVX-family code the
selected DLL contains.

## Status

Working:

- CPU feature detection (CPUID + XGETBV) shown in the UI.
- Process discovery through a Toolhelp32 snapshot.
- x64 PE validation (DOS/NT headers, PE32+, machine type, DLL flag).
- Packaged/AppContainer detection (`GetPackageFamilyName` and
  `TokenIsAppContainer`).
- Automatic file permission for packaged targets: adds an
  `ALL APPLICATION PACKAGES` (`S-1-15-2-1`) read+execute ACE to the selected
  DLL. This is the same mechanism FateInjector uses, and it lets packaged
  Minecraft load a DLL that lives outside its package (for example in
  `Downloads` or `build`).
- Injection with a small remote x64 stub that calls
  `LoadLibraryExW(path, NULL, LOAD_WITH_ALTERED_SEARCH_PATH)`, captures the
  module handle and the remote `GetLastError`, and reports both.
- AVX/EVEX/XOP scanning of the selected DLL's executable sections (HDE64).
- Win32 UI with DLL picker, manual PID entry, auto-detect, and a log.

**AVX -> SSE4.2 translation is not performed.** The tool never rewrites a DLL
and loads it byte-for-byte unchanged on every CPU. A general AVX translator is
not a small feature: YMM/ZMM instructions need their own 256/512-bit register
state, three-operand forms cannot always map to two-operand SSE, and inserting
instructions requires relocating all branches and exception data. If a DLL does
execute AVX on a CPU without AVX, the process faults with `0xC000001D` (illegal
instruction). That was observed once with `theonly1astro.dll` (RVA 0x132E); a
targeted SSE2 rewrite of its single 7-instruction AVX block is kept in
`build/test/theonly1astro_sse.dll` as a diagnostic, but the client then faulted
in unrelated obfuscated code that writes into read-only `.pdata`, so the AVX
block was not the real blocker.

Not implemented:

- **Manual-map injection.** The remote thread relies on the Windows loader, so
  the DLL and its dependencies must be loadable by the target.
- 32-bit (WOW64) targets and protected processes.
- Granting AppContainer access to a client's sibling assets or folders. Only
  the selected DLL file gets the ACE. If a client needs files next to it, put
  those files where the package can read them.

## Layout

- `src/main.c` - Win32 UI, CPU feature display, DLL scan reporting.
- `src/inject.c`, `src/inject.h` - process lookup, PE validation, AppContainer
  ACL grant, remote loader stub, injection diagnostics.
- `src/avx.c`, `src/avx.h` - CPU detection and AVX/EVEX/XOP PE scanner.
- `src/hde/` - HDE64 x64 length disassembler (BSD-2-Clause, vendored from
  MinHook, with a bounded table walk fix in the memory-only opcode scan).
- `build.bat` - MSVC build script; output goes to `build\rnk.exe`.
- `tools/avx_cli.c` - dev-only console scanner for AVX counts.
- `tools/test_dll.c`, `tools/test_inject.c`, `tools/build_tests.bat` -
  dev-only benign test DLL, console injection harness, and their build script.

## Building

Requires Visual Studio Build Tools with the "Desktop development with C++"
workload. From a normal command prompt:

```
build.bat
```

The script locates Visual Studio with `vswhere`, initializes the x64 MSVC
environment, and compiles `src\main.c`, `src\inject.c`, `src\avx.c`, and
`src\hde\hde64.c`.

The historical `minecraft_injector.exe` and `.pdb` at the repository root were
built from an earlier scaffold. They are not produced by this build and do not
reflect the current source; use `build\rnk.exe`.

## Usage

1. Start Minecraft (or the x64 target process).
2. Run `build\rnk.exe`.
3. Click **Browse...** and select a 64-bit DLL.
4. Leave **Target PID** blank to auto-detect `Minecraft.Windows.exe`, or enter a
   PID manually. **Auto-detect** fills in the current Minecraft PID.
5. Click **Inject DLL**. The log shows the AVX scan, package family, ACL result,
   the remote loader error (on failure), and the module base (on success).

The first injection into packaged Minecraft modifies that DLL's permissions:
`ALL APPLICATION PACKAGES` gets read+execute on the file. This is required for
the package to load it and is kept for later launches. Use only DLLs you trust;
the tool does not inspect what the DLL does and `DllMain` runs with the target's
privileges.

## How injection works

1. Validate the selected file is a PE32+ DLL for `IMAGE_FILE_MACHINE_AMD64`.
2. Open the target with thread, memory read/write, and limited-query rights,
   after best-effort enabling of `SeDebugPrivilege`.
3. Reject WOW64 targets.
4. Detect whether the target is packaged/AppContainer. If so, ensure the DLL's
   DACL has an allow ACE for `S-1-15-2-1` with read+execute.
5. Allocate a read/write data page and a stub page in the target. Write the path
   and the x64 stub, then make the stub page execute/read only.
6. Run the stub with `CreateRemoteThread`; it calls `LoadLibraryExW` with
   `LOAD_WITH_ALTERED_SEARCH_PATH` and stores the result and `GetLastError`.
   Large clients get up to 60 seconds to finish loading.
7. Read the results, free the remote pages, and report the outcome. Common
   remote errors (126, 193, 5, 1114, 998) get a specific hint.

## AVX scan

`src/avx.c` walks each executable section with HDE64 and counts:

- VEX-encoded 128-bit (XMM) and 256-bit (YMM) instructions,
- EVEX instructions (including 512-bit ZMM forms),
- AMD XOP instructions.

The scan is informational. It does not change the DLL. On a CPU without
usable AVX the UI logs that the DLL is loaded unchanged and that clients which
dispatch SIMD at runtime stay on their SSE path.

## Compatibility notes

- A client that selects SIMD code at runtime works on an SSE4.2 CPU even when
  its file contains tens of thousands of AVX instructions. This was verified
  with a 47 MB client containing about 90,000 AVX/EVEX/XOP instructions: it
  loaded and stayed responsive on an SSE4.2-only laptop.
- A client that executes AVX unconditionally fails with `0xC000001D` (illegal
  instruction) at its first executed AVX instruction. This tool reports the
  scan but cannot rewrite that code; the client needs an AVX-capable CPU.
- An access violation (`0xC0000005`) inside a client after it loads is not an
  AVX problem. It usually means the client was built for another game version
  or needs files that the package cannot read.

## Credits

- `src/hde/` - HDE64 x64 length disassembler, vendored from MinHook
  (BSD-2-Clause), with additional EVEX/XOP/REX2 handling.
