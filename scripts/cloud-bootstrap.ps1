#Requires -Version 5.1
param([switch]$CodeOnly)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'cloud-hash.ps1')

function Test-TaurisNode([string]$Path) {
    if (!$Path -or !(Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    $npm = Join-Path (Split-Path -Parent $Path) 'node_modules\npm\bin\npm-cli.js'
    if (!(Test-Path -LiteralPath $npm -PathType Leaf)) { return $false }
    & $Path -e "process.exit(process.arch === 'x64' && parseInt(process.versions.node) >= 24 ? 0 : 1)"
    return $LASTEXITCODE -eq 0
}

function Get-TaurisNode([string]$Cache) {
    $installed = Get-Command node.exe -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($installed -and (Test-TaurisNode $installed.Source)) { return $installed.Source }
    $standard = Join-Path $env:ProgramFiles 'nodejs\node.exe'
    if (Test-TaurisNode $standard) { return $standard }

    # Pinned to the Windows x64 archive in https://nodejs.org/dist/v24.24.0/SHASUMS256.txt.
    $version = 'v24.24.0'
    $sha256 = '97cde0e6f2bfc44422cdb37ea507ca06f257b8bd70852ee532d44684e46561fc'
    $name = "node-$version-win-x64"
    $directory = Join-Path $Cache $name
    $node = Join-Path $directory 'node.exe'
    if (Test-TaurisNode $node) { return $node }

    Write-Host 'Downloading a private copy of Node.js for Tauris. Your system PATH will stay unchanged.'
    $stage = Join-Path $Cache ([Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($stage) | Out-Null
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $zip = Join-Path $stage 'node.zip'
        Invoke-WebRequest -UseBasicParsing -Uri "https://nodejs.org/dist/$version/$name.zip" -OutFile $zip
        if ((Get-TaurisSHA256 $zip) -ne $sha256) {
            throw 'The Node.js download failed verification. Check your connection and try again.'
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($zip, $stage)
        [IO.Directory]::Move((Join-Path $stage $name), $directory)
    } finally {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
    if (!(Test-TaurisNode $node)) { throw "Could not start Node.js from $directory." }
    return $node
}

$lock = $null
try {
    Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
    if (!(Test-Path -LiteralPath 'cloud\package-lock.json') -or !(Test-Path -LiteralPath 'scripts\setup-cloud.mjs')) {
        throw 'Extract the whole Tauris project ZIP before starting setup.'
    }
    $cache = Join-Path $env:LOCALAPPDATA 'TaurisCloud'
    [IO.Directory]::CreateDirectory($cache) | Out-Null
    # Older launchers can still be waiting for an invisible dialog while
    # holding setup.lock. Code recovery reads the last committed DPAPI file
    # and replaces only the short-lived D1 pairing verifier.
    if ($CodeOnly) {
        Write-Host 'Getting a new one-time code for your existing Tauris Cloud connection...'
        if (!(Test-Path -LiteralPath (Join-Path $cache 'setup.bin') -PathType Leaf)) {
            throw 'No saved Tauris Cloud setup for this Windows user. Run this on the PC and Windows account used for setup.'
        }
    } else {
        try {
            $lock = [IO.File]::Open((Join-Path $cache 'setup.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
        } catch [IO.IOException] {
            throw 'Could not lock the setup directory. Check that another setup is not running.'
        }
        Write-Host 'Tauris Cloud setup'
        Write-Host 'Quit any running copy of Tauris from the system tray. Save your work first.'
        Write-Host 'Use one HTTPS plugin with the PC on or off. No tunnel or ongoing terminal is needed.'
        Write-Host 'Initial setup turns off local MCP and enables background sync at sign-in.'
        Write-Host 'Cloudflare stores deadline and entity metadata, plus queued requests until sync.'
        Write-Host 'Files stay local. Requested files and excerpts can pass through Cloudflare'
        Write-Host 'to ChatGPT while Tauris runs. Reconnect your plugin to approve workspace edits.'
    }
    $node = Get-TaurisNode $cache
    $bin = Split-Path -Parent $node
    $env:PATH = "$bin;$env:PATH"
    if (!$CodeOnly -or !(Test-Path -LiteralPath 'cloud\node_modules\wrangler\bin\wrangler.js')) {
        Write-Host 'Installing the locked Cloudflare tools...'
        & $node (Join-Path $bin 'node_modules\npm\bin\npm-cli.js') ci --prefix cloud --include=dev --include=optional --ignore-scripts --prefer-offline --no-fund --no-audit
        if ($LASTEXITCODE -ne 0) { throw 'Could not install Cloudflare tools. Check your network and folder permissions.' }
    }
    $mode = @()
    if ($CodeOnly) { $mode = @('--code-only') }
    & $node --use-system-ca --dns-result-order=ipv4first 'scripts\setup-cloud.mjs' @mode
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
} finally {
    if ($lock) { $lock.Dispose() }
}
