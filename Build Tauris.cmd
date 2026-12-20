@echo off
setlocal EnableExtensions DisableDelayedExpansion
pushd "%~dp0"
if errorlevel 1 (
    echo Cannot open the Tauris project folder. Extract the whole ZIP to a writable folder first.
    pause
    exit /b 1
)

where.exe node.exe >nul 2>nul
if errorlevel 1 if exist "%ProgramFiles%\nodejs\node.exe" set "PATH=%ProgramFiles%\nodejs;%PATH%"
where.exe node.exe >nul 2>nul
if errorlevel 1 (
    echo Install Node.js 24 LTS or newer with npm from https://nodejs.org/ and reopen this file.
    goto failed
)

node.exe "scripts\build-windows.mjs"
if errorlevel 1 goto failed
if not exist "release\Tauris-Setup-x64.exe" goto failed
echo Opening the installer. Use the Tauris shortcut for everyday launches.
start "" "%CD%\release\Tauris-Setup-x64.exe"
if errorlevel 1 (
    echo Windows could not open the installer. Double-click release\Tauris-Setup-x64.exe.
    goto failed
)
popd
exit /b 0

:failed
echo.
echo Tauris setup did not start. Check the message above or see docs\windows.md.
popd
pause
exit /b 1
