#Requires -Version 5.1
# Called by setup-cloud.mjs. Prepare runs before provisioning. Pair accepts
# credentials only on stdin and never sends them to a child process.
param([Parameter(Mandatory)][ValidateSet('Prepare','Pair')][string]$Phase)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'cloud-hash.ps1')
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $env:LOCALAPPDATA 'Tauris\tauris.exe'
$state = Join-Path $env:LOCALAPPDATA 'TaurisCloud'
$pairing = Join-Path $state 'desktop.bin'
$binding = Join-Path $env:LOCALAPPDATA 'TaurisData\cloud-binding.json'
$report = Join-Path $state 'desktop-status.json'
$protocol = 'tauris-cloud-workspace-v5'
$bulkProtocol = 'tauris-cloud-bulk-v4'
$toolsProtocol = 'tauris-cloud-tools-v3'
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

function Assert-Hash([string]$Path, [string]$Expected) {
    if ($Expected -cnotmatch '^[0-9a-f]{64}$' -or
        (Get-TaurisSHA256 $Path) -ne $Expected) {
        throw 'Tauris installer checksum mismatch. No installer was run. Download a fresh Windows bundle.'
    }
}

function Get-Installer([string]$Version, [string]$Stage) {
    $manifest = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'cloud-installer.json') -Raw | ConvertFrom-Json
    if ($manifest.version -cne $Version -or $manifest.run -cnotmatch '^\d+$' -or $manifest.artifact -cnotmatch '^\d+$') {
        throw 'No verified Windows installer for this version. Download the matching Tauris Cloud Windows bundle.'
    }
    $name = 'Tauris-Setup-x64.exe'
    $bundled = Join-Path $root "release\$name"
    $path = Join-Path $Stage $name
    if (Test-Path -LiteralPath $bundled -PathType Leaf) {
        Copy-Item -LiteralPath $bundled -Destination $path
    } else {
        # Only the source ZIP / standalone updater needs to fetch the public
        # Actions archive. Trust neither the mirror nor a checksum inside it.
        $run = $manifest.run
        $artifact = $manifest.artifact
        $zip = Join-Path $Stage 'installer.zip'
        $url = "https://nightly.link/Kashumir-Kaiser/Tauris/actions/runs/$run/Tauris-Setup-x64.zip"
        $ProgressPreference = 'SilentlyContinue'
        Write-Host 'Downloading the precompiled Windows installer from GitHub Actions via nightly.link...'
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $url -TimeoutSec 900 -OutFile $zip
        } catch {
            throw "Download the Windows bundle or install the prebuilt EXE from https://github.com/Kashumir-Kaiser/Tauris/actions/runs/$run/artifacts/$artifact and rerun setup."
        }
        Assert-Hash $zip $manifest.archiveSha256
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive = [IO.Compression.ZipFile]::OpenRead($zip)
        try {
            $entry = $archive.GetEntry($name)
            if (!$entry) { throw 'Installer missing from the Windows archive.' }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $path)
        } finally { $archive.Dispose() }
    }
    Assert-Hash $path $manifest.exeSha256
    return $path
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
    $stage = Join-Path $state ([Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($stage) | Out-Null
    try {
        $installer = Get-Installer $version $stage
        if (Get-Desktop) { throw 'Quit Tauris before installing the updated app.' }
        Write-Host 'Installing the verified, precompiled Tauris app for this Windows account...'
        $setup = Start-Process -FilePath $installer -ArgumentList '/S' -PassThru
        if (!$setup.WaitForExit(300000) -or $setup.ExitCode -ne 0 -or !(Test-Compatible $exe)) {
            throw 'Could not verify the new Tauris installation. Check the installer and rerun setup.'
        }
    } finally { Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue }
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
            if ($saved.protocol -cnotin @($legacyProtocol, $independentProtocol, $toolsProtocol, $bulkProtocol, $protocol) -or $saved.url -cne $request.url -or $saved.token -cne $request.token) {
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
