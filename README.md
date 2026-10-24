# RNK - Minecraft Bedrock Injector

A Windows x64 tool that loads a user-selected DLL into Minecraft Bedrock
(`Minecraft.Windows.exe`) or any other 64-bit process.

## Status

Working:

- CPU feature detection (CPUID + XGETBV) shown in the UI.
- Process discovery through a Toolhelp32 snapshot.
- x64 DLL validation (DOS/NT headers, machine type, DLL flag).
- Injection via `VirtualAllocEx` + `WriteProcessMemory` +
  `CreateRemoteThread(LoadLibraryW)`.
- Win32 UI with DLL picker, manual PID entry, auto-detect, and a log.

Not implemented yet:

- **Manual-map injection.** The remote thread relies on the Windows loader, so
  the DLL and its dependencies must be loadable by the target.
- **AVX -> SSE4.2 translation.** `src/avx.cpp` is still a scaffold, is not part
  of the build, and does not currently compile. A DLL that executes AVX code
  will crash on a CPU without usable AVX.
- 32-bit (WOW64) targets, and anything that blocks remote threads or arbitrary
  DLL loads (for example UWP/AppContainer or protected processes). Such cases
  produce an error dialog; bypassing them is out of scope.

## Layout

- `src/main.c` - Win32 UI and CPU feature display.
- `src/inject.c`, `src/inject.h` - process lookup, DLL validation, injection.
- `src/avx.cpp`, `src/avx.h`, `src/hde/` - future AVX translation work, not
  compiled by the current build.
- `src/resource.h`, `src/resource.rc` - unused menu/dialog definitions kept for
  possible future use.
- `build.bat` - MSVC build script; output goes to `build\rnk.exe`.

## Building

Requires Visual Studio Build Tools with the "Desktop development with C++"
workload. From a normal command prompt:

```
build.bat
```

The script locates Visual Studio with `vswhere`, initializes the x64 MSVC
environment, and compiles `src\main.c` and `src\inject.c`.

The historical `minecraft_injector.exe` and `.pdb` at the repository root were
built from the earlier scaffold. They are not produced by this build and do not
reflect the current source; use `build\rnk.exe`.

## Usage

1. Start Minecraft (or the x64 target process).
2. Run `build\rnk.exe`.
3. Click **Browse...** and select a 64-bit DLL.
4. Leave **Target PID** blank to auto-detect `Minecraft.Windows.exe`, or enter a
   PID manually. **Auto-detect** fills in the current Minecraft PID.
5. Click **Inject DLL**. The log records the result and a message box reports
   success or the specific failure.

Use only DLLs you trust. The tool does not validate what the DLL does; its
`DllMain` runs inside the target process with that process's privileges.

## How injection works

1. Validate the selected file is a PE32+ DLL for `IMAGE_FILE_MACHINE_AMD64`.
2. Open the target with `PROCESS_CREATE_THREAD | PROCESS_VM_OPERATION |
   PROCESS_VM_WRITE | PROCESS_QUERY_INFORMATION`, after best-effort enabling of
   `SeDebugPrivilege`.
3. Reject WOW64 targets.
4. Write the absolute DLL path into the target with `VirtualAllocEx` and
   `WriteProcessMemory`.
5. Run `LoadLibraryW` in the target with `CreateRemoteThread`.
6. Treat a zero remote-thread exit code as a load failure and report it.

## Credits

- `src/hde/` - HDE64 x64 length disassembler, vendored from MinHook
  (BSD-2-Clause).
