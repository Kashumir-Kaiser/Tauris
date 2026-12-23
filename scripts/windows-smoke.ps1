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

function Write-TaurisDiagnostics {
    $app = Get-Process -Name tauris -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $exe } | Select-Object -First 1
    if (!$app) { Write-Host 'Tauris exited before diagnostics.'; return }
    $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id) AND Name='msedgewebview2.exe'")
    $debugging = @($children | Where-Object { $_.CommandLine -like "*--remote-debugging-port=$port*" })
    Write-Host "Tauris WebView2 direct children=$($children.Count), expected debugging port present=$($debugging.Count)"
    Write-Host "Workspace database present=$(Test-Path (Join-Path $data 'tauris.db')), bridge present=$(Test-Path (Join-Path $data 'bridge.json'))"
    Write-Host "Window title: $($app.MainWindowTitle.Replace($env:USERPROFILE, '%USERPROFILE%'))"
    # Windows PowerShell has the desktop .NET UI Automation and drawing assemblies.
    # Restrict enumeration and PrintWindow to this installed process, never the desktop.
    $env:TAURIS_SMOKE_PID = $app.Id
    $env:TAURIS_SMOKE_REPORTS = $reports
    $diagnostics = {
        Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TaurisCapture {
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
}
'@
        $filter = [System.Windows.Automation.PropertyCondition]::new(
            [System.Windows.Automation.AutomationElement]::ProcessIdProperty, [int]$env:TAURIS_SMOKE_PID
        )
        $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
            [System.Windows.Automation.TreeScope]::Children, $filter
        )
        $index = 0
        foreach ($window in $windows) {
            $index++
            $title = $window.Current.Name.Replace($env:USERPROFILE, '%USERPROFILE%')
            Write-Output "Tauris window $index - $title, class $($window.Current.ClassName)"
            if ($window.Current.ClassName -eq '#32770' -or $title -like '*could not start*') {
                foreach ($item in $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, $filter)) {
                    if ($item.Current.ControlType -eq [System.Windows.Automation.ControlType]::Text) {
                        $message = $item.Current.Name.Replace($env:USERPROFILE, '%USERPROFILE%')
                        Write-Output "Tauris dialog text - $message"
                    }
                }
            }
            $bounds = $window.Current.BoundingRectangle
            if ($bounds.Width -lt 1 -or $bounds.Height -lt 1) { continue }
            $image = [Drawing.Bitmap]::new([int]$bounds.Width, [int]$bounds.Height)
            $graphics = [Drawing.Graphics]::FromImage($image)
            $dc = $graphics.GetHdc()
            try { $ok = [TaurisCapture]::PrintWindow([IntPtr]$window.Current.NativeWindowHandle, $dc, 2) }
            finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
            if ($ok) {
                $image.Save((Join-Path $env:TAURIS_SMOKE_REPORTS "native-$index.png"), [Drawing.Imaging.ImageFormat]::Png)
            }
            $image.Dispose()
        }
    }
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($diagnostics.ToString()))
    & powershell.exe -NoProfile -NonInteractive -EncodedCommand $encoded | Tee-Object -FilePath (Join-Path $reports 'startup.txt')
}

$policy = 'HKCU:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'
$addedPolicy = $false
$port = 0
try {
    $file = (Resolve-Path -LiteralPath $Installer).Path
    $checksum = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    "Installer SHA256 $checksum" | Tee-Object -FilePath (Join-Path $reports 'install.txt')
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
    # Shell shortcuts may launch through Explorer without this process's environment.
    # Scope the temporary policy to this executable on a disposable runner only.
    if (!(Test-Path $policy)) { New-Item $policy -Force | Out-Null }
    if ((Get-Item $policy).GetValueNames() -contains 'tauris.exe') { throw 'Unexpected existing WebView2 policy.' }
    New-ItemProperty -Path $policy -Name 'tauris.exe' -PropertyType String -Value $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS | Out-Null
    $addedPolicy = $true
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
} catch {
    try { Write-TaurisDiagnostics } catch { Write-Warning "Diagnostics unavailable ($($_.Exception.GetType().Name))" }
    throw
} finally {
    Remove-Item Env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS -ErrorAction SilentlyContinue
    if ($addedPolicy) { Remove-ItemProperty -Path $policy -Name 'tauris.exe' }
}
