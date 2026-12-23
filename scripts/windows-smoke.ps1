# Run only on a disposable, clean Windows runner. The app is launched from
# the installed shortcuts, with no dev server or test hooks in the binary.
param([Parameter(Mandatory)][string]$Installer)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Tauris.lnk'
$start = Join-Path ([Environment]::GetFolderPath('Programs')) 'Tauris.lnk'
$install = Join-Path $env:LOCALAPPDATA 'Tauris'
$exe = Join-Path $install 'tauris.exe'
$data = Join-Path $env:LOCALAPPDATA 'TaurisData'
$reports = Join-Path $PSScriptRoot '..\reports\windows-smoke'
$driver = Join-Path $PSScriptRoot '..\tests\windows-smoke.mjs'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Use a fresh GitHub-hosted Windows runner.'
}
foreach ($path in $install, $desktop, $start, $data, (Join-Path $env:LOCALAPPDATA 'com.kashumirkaiser.tauris')) {
    if (Test-Path -LiteralPath $path) { throw "Expected a clean Windows user profile. Found $path" }
}
if ((Get-Process -Name tauris -ErrorAction SilentlyContinue) -or $env:TAURIS_DATA_DIR -or $env:TAURIS_BACKUP_DIR -or $env:TAURIS_RECOVERY) {
    throw 'A Tauris process or workspace override already exists.'
}
New-Item -ItemType Directory -Force -Path $reports | Out-Null

function Wait-TaurisWindow([bool]$Visible) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $app = Get-Process -Name tauris -ErrorAction SilentlyContinue |
            Where-Object { $_.Path -eq $exe -and ($_.MainWindowHandle -ne 0) -eq $Visible } |
            Select-Object -First 1
        if ($app) {
            Write-Host "Tauris PID $($app.Id), visible=$Visible after $($timer.ElapsedMilliseconds) ms"
            return $app
        }
        Start-Sleep -Milliseconds 100
    } while ($timer.Elapsed.TotalSeconds -lt 60)
    throw "Timed out waiting for Tauris (visible=$Visible)"
}

function Invoke-TaurisDriver([string]$Phase) {
    & node $driver $port $Phase $reports
    if ($LASTEXITCODE -ne 0) { throw "WebView2 check failed during $Phase" }
}

Start-Transcript -Path (Join-Path $reports 'install.txt') | Out-Null
try {
    $file = (Resolve-Path -LiteralPath $Installer).Path
    Get-FileHash -LiteralPath $file -Algorithm SHA256 | Format-List
    $setup = Start-Process -FilePath $file -ArgumentList '/S' -PassThru
    if (!$setup.WaitForExit(300000) -or $setup.ExitCode -ne 0) { throw 'Silent installation failed or timed out.' }

    foreach ($name in 'tauris.exe', 'tauris-mcp.exe', 'tauris-web.exe', 'dist\index.html') {
        if (!(Test-Path -LiteralPath (Join-Path $install $name) -PathType Leaf)) { throw "Missing installed file $name" }
    }
    $shell = New-Object -ComObject WScript.Shell
    foreach ($link in $desktop, $start) {
        if (!(Test-Path -LiteralPath $link) -or $shell.CreateShortcut($link).TargetPath -ne $exe) {
            throw "Missing or incorrect shortcut $link"
        }
    }
    Write-Host 'Installed app, MCP adapter, web host, assets and both shortcuts verified.'

    # Only this CI test process and its children receive the debugging port.
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"
    Start-Process -FilePath $desktop
    $first = Wait-TaurisWindow $true
    Invoke-TaurisDriver 'create'
    if (!(Test-Path -LiteralPath (Join-Path $data 'tauris.db'))) { throw 'Default workspace was not created.' }
    if (!$first.CloseMainWindow()) { throw 'Could not close the app window.' }
    $hidden = Wait-TaurisWindow $false
    if ($hidden.Id -ne $first.Id) { throw 'App exited instead of hiding in the tray.' }
    Start-Process -FilePath $start
    $restored = Wait-TaurisWindow $true
    if ($restored.Id -ne $first.Id) { throw 'Start shortcut launched a duplicate app.' }
    Invoke-TaurisDriver 'restore'
    if (!$first.WaitForExit(30000)) { throw 'Tauris did not quit.' }
    Start-Process -FilePath $desktop
    $second = Wait-TaurisWindow $true
    Invoke-TaurisDriver 'reopen'
    if (!$second.WaitForExit(30000)) { throw 'Tauris did not quit after reopening.' }
    Write-Host 'Fresh Windows install, editing, close-to-tray, single instance and cold restart passed.'
} finally {
    Remove-Item Env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS -ErrorAction SilentlyContinue
    Stop-Transcript | Out-Null
}
