#Requires -Version 5.1
# Called by setup-cloud.mjs. Prepare runs before provisioning. Pair accepts
# credentials only on stdin and never sends them to a child process.
param([Parameter(Mandatory)][ValidateSet('Prepare','Pair')][string]$Phase)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $env:LOCALAPPDATA 'Tauris\tauris.exe'
$state = Join-Path $env:LOCALAPPDATA 'TaurisCloud'
$pairing = Join-Path $state 'desktop.bin'
$binding = Join-Path $env:LOCALAPPDATA 'TaurisData\cloud-binding.json'
$report = Join-Path $state 'desktop-status.json'
$protocol = 'tauris-cloud-tools-v3'
$independentProtocol = 'tauris-cloud-independent-v2'
$legacyProtocol = 'tauris-cloud-desktop-dpapi-v1'

function Test-Compatible([string]$Path) {
    # The first compatible build and the preceding release have the same
    # product version. Check the pairing protocol actually compiled into Rust.
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    return [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Path)).Contains($protocol)
}

function Get-Desktop {
    $apps = @(Get-Process -Name tauris,tauris-web -ErrorAction SilentlyContinue)
    if (!$apps.Count) { return }
    if ($apps.Count -ne 1 -or $apps[0].Path -ne $exe -or !(Test-Path -LiteralPath $pairing)) {
        throw 'Save your work, quit Tauris from the tray and stop any browser host, then rerun setup.'
    }
    return $apps[0]
}

function Install-Compilers {
    # Let the user and the vendor handle OS prompts and license agreements.
    # Keep any selected toolchain and PATH changes local to this build.
    $homeDir = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $env:PATH = (Join-Path $homeDir 'bin') + ';' + $env:PATH
    if (!(Get-Command rustc.exe -ErrorAction SilentlyContinue)) {
        Write-Host 'The app build needs Rust. Complete any Rust installer prompts.'
        if (!(Get-Command winget.exe -ErrorAction SilentlyContinue)) {
            throw 'Install stable x64 MSVC Rust from https://rustup.rs/ and reopen setup.'
        }
        & winget.exe install --source winget --id Rustlang.Rustup --exact --interactive
        if ($LASTEXITCODE -ne 0 -or !(Get-Command rustc.exe -ErrorAction SilentlyContinue)) {
            throw 'Rust installation did not finish. Install stable x64 MSVC Rust and reopen setup.'
        }
    }
    if (Get-Command rustup.exe -ErrorAction SilentlyContinue) {
        $toolchain = 'stable-x86_64-pc-windows-msvc'
        if (!(& rustup.exe toolchain list | Select-String -SimpleMatch $toolchain)) {
            & rustup.exe toolchain install $toolchain --profile minimal --no-self-update
            if ($LASTEXITCODE -ne 0) { throw 'Could not install the stable x64 Rust toolchain.' }
        }
        $env:RUSTUP_TOOLCHAIN = $toolchain
    }
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        $found = & $vswhere -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($found) { return }
    }
    if (!(Get-Command winget.exe -ErrorAction SilentlyContinue)) {
        throw 'Install Visual Studio Build Tools with Desktop development with C++ and a Windows SDK, then reopen setup.'
    }
    Write-Host 'The app build needs Microsoft C++ Build Tools. Review and complete the installer.'
    & winget.exe install --source winget --id Microsoft.VisualStudio.2022.BuildTools --exact --interactive --override '--wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
    if ($LASTEXITCODE -ne 0) {
        throw 'Finish installing Desktop development with C++ and a Windows SDK, then reopen setup.'
    }
}

function Prepare-Desktop {
    $app = Get-Desktop
    if (Test-Compatible $exe) {
        Write-Host 'The installed Tauris supports the full set of cloud tools.'
        return
    }
    if ($app) { throw 'Quit the running copy of Tauris from the tray before upgrading.' }
    $version = (Get-Content -Raw -LiteralPath (Join-Path $root 'package.json') | ConvertFrom-Json).version
    if (Test-Path -LiteralPath $exe) {
        $installed = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
        if ($installed.ProductName -ne 'Tauris' -or [version]$installed.ProductVersion -gt [version]$version) {
            throw 'An unrecognized or newer app occupies the Tauris installation directory. Nothing was replaced.'
        }
    }
    $installer = Join-Path $root 'release\Tauris-Setup-x64.exe'
    $build = Join-Path $root 'src-tauri\target\x86_64-pc-windows-msvc\release'
    $original = Join-Path $build "bundle\nsis\Tauris_${version}_x64-setup.exe"
    # Reuse only a matching local NSIS build with the new pairing capability.
    if (!(Test-Path -LiteralPath $installer -PathType Leaf) -or
        !(Test-Path -LiteralPath $original -PathType Leaf) -or
        !(Test-Compatible (Join-Path $build 'tauris.exe')) -or
        (Get-FileHash -LiteralPath $installer).Hash -ne (Get-FileHash -LiteralPath $original).Hash) {
        Install-Compilers
        & node.exe (Join-Path $PSScriptRoot 'build-windows.mjs')
        if ($LASTEXITCODE -ne 0) { throw 'The Windows build failed. Check the first build error above.' }
    }
    if (Get-Desktop) { throw 'Quit Tauris before installing the updated app.' }
    Write-Host 'Installing Tauris for this Windows account...'
    $setup = Start-Process -FilePath $installer -ArgumentList '/S' -PassThru
    if (!$setup.WaitForExit(300000) -or $setup.ExitCode -ne 0 -or !(Test-Compatible $exe)) {
        throw 'Could not verify the new Tauris installation. Check the installer and rerun setup.'
    }
}

function Save-Pairing([bool]$Running = $false) {
    try {
        $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
        if ($request.url -cnotmatch '^https://[a-z0-9-]+\.[a-z0-9-]+\.workers\.dev$' -or
            $request.token -cnotmatch '^[0-9a-f]{64}$') { throw 'Invalid pairing' }
    } catch { throw 'Expected a workers.dev origin and desktop token from Tauris setup.' }
    Add-Type -AssemblyName System.Security
    $scope = [Security.Cryptography.DataProtectionScope]::CurrentUser
    $upgrade = Test-Path -LiteralPath $pairing
    if ($upgrade) {
        try {
            $bytes = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($pairing), $null, $scope)
            $saved = [Text.Encoding]::UTF8.GetString($bytes) | ConvertFrom-Json
            if ($saved.protocol -cnotin @($legacyProtocol, $independentProtocol, $protocol) -or $saved.url -cne $request.url -or $saved.token -cne $request.token) {
                throw 'Different pairing'
            }
        } catch { throw 'The existing encrypted desktop pairing differs. It was left unchanged.' }
        if ($saved.protocol -ceq $protocol) { return }
        if ($Running) { throw 'Quit Tauris from the system tray and rerun setup to upgrade the pairing.' }
    }
    $data = @{protocol=$protocol; url=$request.url; token=$request.token} | ConvertTo-Json -Compress
    $bytes = [Security.Cryptography.ProtectedData]::Protect([Text.Encoding]::UTF8.GetBytes($data), $null, $scope)
    [IO.Directory]::CreateDirectory($state) | Out-Null
    $stage = Join-Path $state ([Guid]::NewGuid().ToString('N'))
    try {
        [IO.File]::WriteAllBytes($stage, $bytes)
        if ($upgrade) {
            # Preserve the same origin and key. Only this setup can opt an old
            # pairing into the new tool protocol, after matching both values.
            [IO.File]::Replace($stage, $pairing, "$stage.bak")
            [IO.File]::Delete("$stage.bak")
        } else {
            [IO.File]::Move($stage, $pairing)
        }
    } finally {
        if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage }
    }
}

function Start-PairedDesktop {
    if (!(Test-Compatible $exe)) { throw 'Install the updated Tauris before pairing.' }
    $app = Get-Desktop
    Save-Pairing -Running ([bool]$app)
    if (!$app) {
        if (Test-Path -LiteralPath $report) { Remove-Item -LiteralPath $report }
        $env:TAURIS_CLOUD_ENROLL = '1'
        $app = Start-Process -FilePath $exe -WorkingDirectory (Split-Path -Parent $exe) -PassThru
    }
    Write-Host 'Waiting for Tauris to sync deadlines and entity metadata...'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt 90 -and !$app.HasExited) {
        if (Test-Path -LiteralPath $report) {
            $status = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
            if ($status.pid -eq $app.Id) {
                if ($status.state -eq 'connected') { Write-Host 'Desktop sync verified.'; return }
                if ($status.state -eq 'paused') { throw 'Sync is paused. To resume, enable Cloudflare sync under Settings > Tauris Cloud and rerun setup.' }
            }
        }
        Start-Sleep -Milliseconds 500
    }
    throw 'No successful sync yet. Check Settings > Tauris Cloud, then rerun setup.'
}

try {
    Set-Location -LiteralPath $root
    if ([Environment]::OSVersion.Platform -ne 'Win32NT') { throw 'Cloud desktop setup requires Windows.' }
    if ($env:TAURIS_DATA_DIR -or $env:TAURIS_CLOUD_WORKSPACE -or $env:TAURIS_CLOUD_URL -or
        $env:TAURIS_CLOUD_TOKEN -or $env:TAURIS_RECOVERY) {
        throw 'Custom workspace or manual cloud settings detected. Follow docs/cloud.md to preserve your configuration.'
    }
    if ((Test-Path -LiteralPath $binding) -and !(Test-Path -LiteralPath $pairing)) {
        throw 'An existing cloud binding has no matching Windows pairing. Check docs/cloud.md before switching deployments.'
    }
    if ((Test-Path -LiteralPath $pairing) -and !(Test-Path -LiteralPath (Join-Path $state 'setup.bin'))) {
        throw 'The desktop is already paired but its setup record is missing. Restore setup.bin before proceeding.'
    }
    $registered = Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tauris' -ErrorAction SilentlyContinue
    if ($registered -and $registered.PSObject.Properties['InstallLocation'] -and
        $registered.InstallLocation -and (Join-Path ($registered.InstallLocation.Trim('"')) 'tauris.exe') -ne $exe) {
        throw 'A custom Tauris installation was detected. Use the manual setup in docs/cloud.md.'
    }
    if ($Phase -eq 'Prepare') { Prepare-Desktop } else { Start-PairedDesktop }
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
