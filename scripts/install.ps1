[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\Salem'),
    [string]$ReleaseDir,
    [switch]$VerifyAttestation,
    [switch]$NoPath
)
$ErrorActionPreference = 'Stop'
$version = '0.1.0-alpha.3'
$repo = 'mrhaubrich/salem'
$name = 'salem-windows-x86_64.zip'
if (-not [Environment]::Is64BitOperatingSystem) { throw 'Salem requires 64-bit Windows.' }
$InstallDir = [IO.Path]::GetFullPath($InstallDir)
$tmp = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$stage = Join-Path $InstallDir ('.salem-' + [guid]::NewGuid() + '.exe')
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    foreach ($file in @($name, 'SHA256SUMS')) {
        $out = Join-Path $tmp $file
        if ($ReleaseDir) {
            Copy-Item -LiteralPath (Join-Path $ReleaseDir $file) -Destination $out
        } else {
            Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/$repo/releases/download/v$version/$file" -OutFile $out
        }
    }
    $archive = Join-Path $tmp $name
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash
    $rows = @(Get-Content -LiteralPath (Join-Path $tmp 'SHA256SUMS') | Where-Object { $_ -match ('\s+' + [regex]::Escape($name) + '$') })
    if ($rows.Count -ne 1 -or $rows[0] -ne "$hash  $name") { throw 'Salem checksum mismatch' }
    if ($VerifyAttestation) {
        gh attestation verify $archive --repo $repo --signer-workflow "$repo/.github/workflows/check.yml"
        if ($LASTEXITCODE -ne 0) { throw 'Salem provenance verification failed' }
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Directory]::CreateDirectory($InstallDir) | Out-Null
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        $entry = $zip.GetEntry('salem/salem.exe')
        if (-not $entry) { throw 'Missing Salem executable' }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $stage)
    } finally { $zip.Dispose() }
    $actual = & $stage --version
    if ($LASTEXITCODE -ne 0 -or $actual -ne "salem $version") { throw 'Unexpected Salem version' }
    $bin = Join-Path $InstallDir 'salem.exe'
    if ([IO.File]::Exists($bin)) { [IO.File]::Replace($stage, $bin, (Join-Path $tmp 'previous.exe')) }
    else { [IO.File]::Move($stage, $bin) }
    if (-not $NoPath) {
        $old = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (($old -split ';') -notcontains $InstallDir) {
            $updated = (@($old, $InstallDir) | Where-Object { $_ }) -join ';'
            [Environment]::SetEnvironmentVariable('Path', $updated, 'User')
        }
        if (($env:Path -split ';') -notcontains $InstallDir) { $env:Path += ";$InstallDir" }
    }
    Write-Output "Installed Salem $version at $bin"
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Force }
    Remove-Item -LiteralPath $tmp -Recurse -Force
}
