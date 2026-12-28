@echo off
setlocal EnableExtensions DisableDelayedExpansion
title Update Tauris Cloud
echo Save your work and quit Tauris from the system tray.
echo This updates the existing Windows app and Cloudflare Worker from Tauris main.
pushd "%SystemRoot%\System32"
if errorlevel 1 exit /b 1
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -ExecutionPolicy Bypass -Command ^
  "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue';" ^
  "$created = $false; $result = 1;" ^
  "try {" ^
  "  $cache = Join-Path $env:LOCALAPPDATA 'TaurisCloud';" ^
  "  if (!(Test-Path -LiteralPath (Join-Path $cache 'setup.bin') -PathType Leaf)) {" ^
  "    throw 'No saved setup.bin. Run the updater on the PC and Windows account used for Tauris Cloud setup.';" ^
  "  };" ^
  "  if (Get-Process -Name tauris,tauris-web -ErrorAction SilentlyContinue) {" ^
  "    throw 'Tauris is still running. Save your work, quit it from the tray and open this updater again.';" ^
  "  };" ^
  "  $stage = Join-Path $cache ([IO.Path]::GetRandomFileName());" ^
  "  New-Item -ItemType Directory -Path $stage | Out-Null; $created = $true;" ^
  "  $zip = Join-Path $stage 'main.zip';" ^
  "  Write-Host 'Downloading Tauris from github.com/Kashumir-Kaiser/Tauris ...';" ^
  "  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12;" ^
  "  Invoke-WebRequest -UseBasicParsing -MaximumRedirection 0 -TimeoutSec 120 -Uri 'https://codeload.github.com/Kashumir-Kaiser/Tauris/zip/refs/heads/main' -OutFile $zip;" ^
  "  Add-Type -AssemblyName System.IO.Compression.FileSystem;" ^
  "  [IO.Compression.ZipFile]::ExtractToDirectory($zip, $stage);" ^
  "  Push-Location -LiteralPath (Join-Path $stage 'Tauris-main');" ^
  "  try {" ^
  "    if (!(Test-Path -LiteralPath '.\Setup Tauris Cloud.cmd' -PathType Leaf)) { throw 'The download is missing the Tauris setup launcher.' };" ^
  "    & '.\Setup Tauris Cloud.cmd'; $result = $LASTEXITCODE;" ^
  "  } finally { Pop-Location };" ^
  "} catch { [Console]::Error.WriteLine($_.Exception.Message) }" ^
  "finally {" ^
  "  if ($created) {" ^
  "    try { Remove-Item -LiteralPath $stage -Recurse -Force }" ^
  "    catch { Write-Warning ('Some temporary build files remain in ' + $stage) }" ^
  "  }" ^
  "}; exit $result"
set "result=%ERRORLEVEL%"
popd
if not "%result%"=="0" (
    echo Update did not finish. Check the message above.
    pause
)
exit /b %result%
