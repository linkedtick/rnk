@echo off
setlocal
set "ROOT=%~dp0.."
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"

for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSDIR=%%i"
if not defined VSDIR (
    echo error: no Visual Studio C++ toolset found.
    exit /b 1
)

call "%VSDIR%\Common7\Tools\VsDevCmd.bat" -arch=x64 -host_arch=x64 >nul
if not exist "%ROOT%\build" mkdir "%ROOT%\build"

pushd "%ROOT%"
cl /nologo /W4 /O2 /utf-8 /DUNICODE /D_UNICODE /LD tools\test_dll.c /Fe:build\test_dll.dll
if errorlevel 1 (
    popd
    exit /b 1
)
cl /nologo /W4 /O2 /utf-8 /DUNICODE /D_UNICODE /LD tools\veh_logger.c /Fe:build\veh_logger.dll
if errorlevel 1 (
    popd
    exit /b 1
)
cl /nologo /W4 /O2 /utf-8 /DUNICODE /D_UNICODE /LD tools\align_test.c /Fe:build\align_test.dll
if errorlevel 1 (
    popd
    exit /b 1
)
cl /nologo /W4 /O2 /utf-8 /DUNICODE /D_UNICODE tools\test_inject.c src\inject.c /Fe:build\test_inject.exe advapi32.lib
if errorlevel 1 (
    popd
    exit /b 1
)
cl /nologo /W4 /O2 /utf-8 /DUNICODE /D_UNICODE tools\avx_cli.c src\avx.c src\hde\hde64.c /Fe:build\avx_cli.exe
set "RESULT=%ERRORLEVEL%"
popd
exit /b %RESULT%
