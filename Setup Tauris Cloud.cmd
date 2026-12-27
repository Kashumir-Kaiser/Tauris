@echo off
setlocal EnableExtensions DisableDelayedExpansion
title Tauris Cloud setup
pushd "%~dp0"
if errorlevel 1 (
    echo Extract the whole Tauris ZIP to a writable folder and run setup there.
    pause
    exit /b 1
)
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -ExecutionPolicy Bypass -File "scripts\cloud-bootstrap.ps1"
set "result=%ERRORLEVEL%"
popd
if not "%result%"=="0" (
    echo Tauris Cloud setup did not finish. Check the message above and run this file again.
)
echo Press any key to close this window.
pause >nul
exit /b %result%
