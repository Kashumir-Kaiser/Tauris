@echo off
setlocal EnableExtensions DisableDelayedExpansion
title Tauris Cloud - Get code
pushd "%~dp0"
if errorlevel 1 (
    echo Extract the whole Tauris ZIP to a writable folder and run setup there.
    pause
    exit /b 1
)
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -ExecutionPolicy Bypass -File "scripts\cloud-bootstrap.ps1" -CodeOnly
set "result=%ERRORLEVEL%"
popd
if not "%result%"=="0" (
    echo Could not get a code. Check the message above.
)
echo Press any key to close this window.
pause >nul
exit /b %result%
