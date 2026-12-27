param([Parameter(Mandatory)][ValidateSet('Load','Save')][string]$Action)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security
$path = Join-Path $env:LOCALAPPDATA 'TaurisCloud\setup.bin'
$scope = [Security.Cryptography.DataProtectionScope]::CurrentUser
if ($Action -eq 'Load') {
    if ([IO.File]::Exists($path)) {
        $bytes = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($path), $null, $scope)
        [Console]::Out.Write([Text.Encoding]::UTF8.GetString($bytes))
    }
    exit 0
}
$plain = [Text.Encoding]::UTF8.GetBytes([Console]::In.ReadToEnd())
$encoded = [Security.Cryptography.ProtectedData]::Protect($plain, $null, $scope)
$temp = $path + '.' + [Guid]::NewGuid().ToString('N')
try {
    [IO.File]::WriteAllBytes($temp, $encoded)
    if ([IO.File]::Exists($path)) {
        [IO.File]::Replace($temp, $path, ($temp + ".bak"))
        [IO.File]::Delete($temp + ".bak")
    } else {
        [IO.File]::Move($temp, $path)
    }
} finally {
    if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
}
