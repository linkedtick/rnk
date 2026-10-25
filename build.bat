@echo off
setlocal
set "ROOT=%~dp0"
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"

if not exist "%VSWHERE%" (
    echo error: vswhere.exe not found. Install Visual Studio Build Tools with the C++ workload.
    exit /b 1
)

for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSDIR=%%i"
if not defined VSDIR (
    echo error: no Visual Studio installation with the C++ x64 toolset was found.
    exit /b 1
)

call "%VSDIR%\Common7\Tools\VsDevCmd.bat" -arch=x64 -host_arch=x64 >nul
if errorlevel 1 (
    echo error: failed to initialize the Visual Studio environment.
    exit /b 1
)

if not exist "%ROOT%build" mkdir "%ROOT%build"
pushd "%ROOT%"

cl /nologo /W4 /O2 /utf-8 /DUNICODE /D_UNICODE ^
    src\main.c src\inject.c src\avx.c src\hde\hde64.c ^
    /Fe:build\rnk.exe ^
    /link /SUBSYSTEM:WINDOWS user32.lib gdi32.lib comdlg32.lib advapi32.lib

set "RESULT=%ERRORLEVEL%"
popd
exit /b %RESULT%
