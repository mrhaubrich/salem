[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\Salem'),
    [string]$ReleaseDir,
    [switch]$VerifyAttestation,
    [switch]$NoPath,
    [switch]$NoAgents
)
$ErrorActionPreference = 'Stop'
$version = '0.12.0'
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

# Only consider existing user profiles. Never search a checkout for configuration.
if ($NoAgents -or $env:SALEM_NO_AGENTS -eq '1') {
    Write-Output 'Agent setup skipped.'
    return
}
$detected = $false
function Install-SalemAgent($Agent, $ProfileDir, $ConfigFile, $Skills) {
    if (-not (Test-Path -LiteralPath $ProfileDir -PathType Container)) { return }
    $script:detected = $true
    # Windows PowerShell treats redirected native stderr as error records.
    $ErrorActionPreference = 'Continue'
    $PSNativeCommandUseErrorActionPreference = $false
    if (($env:OS -eq 'Windows_NT' -and $ProfileDir -notmatch '^[A-Za-z]:[\\/]') -or
        ((Get-Item -Force -LiteralPath $ProfileDir).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Write-Output "$Agent skipped (relative or linked profile): $ProfileDir"
        return
    }
    $parent = Split-Path -Parent $Skills
    if ((Test-Path -LiteralPath $parent) -and
        ((Get-Item -Force -LiteralPath $parent).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Write-Output "$Agent skill skipped (linked directory): $Skills"
    } else {
        $result = & $bin install-skill $Skills 2>&1
        if ($LASTEXITCODE -eq 0) {
            $skill = $result | ConvertFrom-Json
            Write-Output "$Agent skill $($skill.action): $($skill.path)"
        }
        else { Write-Output "$Agent skill skipped (check existing files or permissions): $Skills" }
    }
    if ($Agent -eq 'opencode' -and (Test-Path -LiteralPath "$ProfileDir/opencode.jsonc")) {
        Write-Output "$Agent MCP skipped (JSONC profile): $ProfileDir/opencode.jsonc"
        return
    }
    $result = & $bin client $Agent install $ConfigFile 2>&1
    if ($LASTEXITCODE -eq 0) { Write-Output "$Agent MCP installed: $ConfigFile" }
    elseif ("$result" -match 'Error: (Salem already configured|existing or incompatible mcp_servers entry)') {
        Write-Output "$Agent MCP preserved (existing or incompatible entry): $ConfigFile"
    } else {
        Write-Output "$Agent MCP skipped (check configuration, backup or permissions): $ConfigFile"
    }
}
$root = $env:USERPROFILE
$codex = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { "$root/.codex" }
$xdg = if ($env:XDG_CONFIG_HOME) { $env:XDG_CONFIG_HOME } else { "$root/.config" }
$code = "$env:APPDATA/Code/User"
Install-SalemAgent codex $codex "$codex/config.toml" "$root/.agents/skills"
Install-SalemAgent claude "$root/.claude" "$root/.claude.json" "$root/.claude/skills"
Install-SalemAgent copilot "$root/.copilot" "$root/.copilot/mcp-config.json" "$root/.copilot/skills"
Install-SalemAgent vscode $code "$code/mcp.json" "$root/.agents/skills"
Install-SalemAgent opencode "$xdg/opencode" "$xdg/opencode/opencode.json" "$xdg/opencode/skills"
if (-not $detected) { Write-Output 'No supported agent profiles detected.' }
