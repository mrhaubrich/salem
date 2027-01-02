[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\Salem'),
    [string]$ReleaseDir,
    [switch]$VerifyAttestation,
    [switch]$NoPath,
    [switch]$NoAgents,
    [switch]$ConfirmStopped,
    [switch]$Rollback,
    [switch]$Uninstall
)
$ErrorActionPreference = 'Stop'
$version = '1.2.0'
$repo = 'mrhaubrich/salem'
$name = 'salem-windows-x86_64.zip'
if (-not [Environment]::Is64BitOperatingSystem) { throw 'Salem requires 64-bit Windows.' }
$InstallDir = [IO.Path]::GetFullPath($InstallDir)
$bin = Join-Path $InstallDir 'salem.exe'
$backup = Join-Path $InstallDir 'salem.previous.exe'
$receipt = Join-Path $InstallDir '.salem-previous.sha256'
$pending = Join-Path $InstallDir '.salem-upgrade'
$lock = Join-Path $InstallDir '.salem-install.lock'
$tmp = $null
$stage = $null
$installLock = $null
$removalMarker = $null

function Assert-SalemFile($Path) {
    $item = Get-Item -Force -LiteralPath $Path -ErrorAction SilentlyContinue
    if ($item -and ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint))) {
        throw "Unexpected Salem installation file: $Path"
    }
}

function Get-SalemHash($Path) {
    (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
}

function Read-SalemReceipt($Path) {
    Assert-SalemFile $Path
    if (-not [IO.File]::Exists($Path)) { throw "Missing Salem upgrade receipt: $Path" }
    $line = [IO.File]::ReadAllText($Path)
    if ($line -cnotmatch '\A([a-f0-9]{64}) ([a-f0-9]{64})\r?\n\z') {
        throw "Invalid Salem upgrade receipt: $Path"
    }
    @{ Incoming = $Matches[1]; Previous = $Matches[2] }
}

function Assert-SalemStopped {
    if (-not $ConfirmStopped) { throw 'Stop all Salem CLI and MCP writers, then rerun with -ConfirmStopped.' }
}

function Assert-SalemNoDaemonRegistration($Probe) {
    & $Probe check-daemon-services $bin
    if ($LASTEXITCODE -ne 0) { throw 'Cannot replace Salem while daemon startup registrations may reference it.' }
}

function Move-SalemFile($Source, $Destination) {
    if ([IO.File]::Exists($Destination)) { [IO.File]::Replace($Source, $Destination, [NullString]::Value) }
    else { [IO.File]::Move($Source, $Destination) }
}

# A pending upgrade is retired only after both the backup and receipt are published.
function Complete-SalemUpgrade($InstalledHash) {
    $pendingItem = Get-Item -Force -LiteralPath $pending -ErrorAction SilentlyContinue
    if (-not $pendingItem) { return }
    if (-not $pendingItem.PSIsContainer -or ($pendingItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected Salem upgrade directory: $pending"
    }
    $pendingReceipt = Join-Path $pending 'sha256'
    $upgrade = Read-SalemReceipt $pendingReceipt
    if ($InstalledHash -eq $upgrade.Incoming) {
        $previous = Join-Path $pending 'previous'
        Assert-SalemFile $previous
        if (-not [IO.File]::Exists($previous) -or (Get-SalemHash $previous) -ne $upgrade.Previous) {
            throw 'Salem upgrade backup checksum mismatch'
        }
        $stagedBackup = Join-Path $stage 'previous'
        $stagedReceipt = Join-Path $stage 'sha256'
        [IO.File]::Copy($previous, $stagedBackup)
        [IO.File]::Copy($pendingReceipt, $stagedReceipt)
        Move-SalemFile $stagedBackup $backup
        Move-SalemFile $stagedReceipt $receipt
    } elseif ($InstalledHash -ne $upgrade.Previous) {
        throw 'Salem interrupted upgrade checksum mismatch'
    }
    $finished = Join-Path $stage 'finished'
    [IO.Directory]::Move($pending, $finished)
    Remove-Item -LiteralPath $finished -Recurse -Force
}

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
        $result = & $bin $skillCommand $Skills 2>&1
        if ($LASTEXITCODE -eq 0) {
            $skill = $result | ConvertFrom-Json
            Write-Output "$Agent skill $($skill.action): $($skill.path)"
        }
        else { Write-Output "$Agent skill skipped (check existing files or permissions): $Skills" }
    }
    if ($Rollback) { return }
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
function Invoke-SalemAgentSetup {
    # Only consider existing user profiles. Never search a checkout for configuration.
    if ($NoAgents -or $env:SALEM_NO_AGENTS -eq '1') {
        Write-Output 'Agent setup skipped.'
        return
    }
    $script:detected = $false
    $skillCommand = if ($Rollback) { 'rollback-skill' } else { 'upgrade-skill' }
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
}

try {
    if ($Uninstall) {
        if ($Rollback) { throw 'Choose rollback or uninstall.' }
        Assert-SalemStopped
        Assert-SalemFile $bin
        Assert-SalemFile $lock
        if (-not [IO.File]::Exists($bin)) { throw 'Salem executable not found.' }
        $actual = & $bin --version
        if ($LASTEXITCODE -ne 0 -or $actual -notlike 'salem *') { throw 'Unexpected executable.' }
        if (Get-Item -Force -LiteralPath $pending -ErrorAction SilentlyContinue) {
            throw 'Resolve the pending upgrade first.'
        }
        $installLock = [IO.File]::Open($lock, 'OpenOrCreate', 'ReadWrite', 'None')
        $marker = Join-Path $InstallDir '.salem-removing'
        $markerFile = [IO.File]::Open($marker, 'CreateNew', 'Write', 'None')
        $removalMarker = $marker
        $markerFile.Dispose()
        & $bin daemon uninstall
        if ($LASTEXITCODE -ne 0) { throw 'Cannot remove the current daemon registration.' }
        Assert-SalemNoDaemonRegistration $bin
        # Windows may retain the executable mapping briefly after graceful stop.
        # Retry only file removal, never the daemon lifecycle operation.
        for ($attempt = 0; ; $attempt++) {
            try {
                Remove-Item -LiteralPath $bin -ErrorAction Stop
                break
            } catch {
                if ($attempt -ge 19 -or ($_.Exception -isnot [System.IO.IOException] -and
                    $_.Exception -isnot [System.UnauthorizedAccessException])) { throw }
                Start-Sleep -Milliseconds 100
            }
        }
        Write-Output 'Removed Salem executable. Project data, backups and agent configurations were preserved.'
        return
    }
    if ($Rollback) {
        if (-not [IO.Directory]::Exists($InstallDir)) {
            throw "Salem installation directory does not exist: $InstallDir"
        }
    } else {
        $tmp = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
        New-Item -ItemType Directory -Path $tmp | Out-Null
        foreach ($file in @($name, 'SHA256SUMS')) {
            $out = Join-Path $tmp $file
            if ($ReleaseDir) {
                Copy-Item -LiteralPath (Join-Path $ReleaseDir $file) -Destination $out
            } else {
                Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/$repo/releases/download/v$version/$file" -OutFile $out
            }
        }
        $archive = Join-Path $tmp $name
        $hash = Get-SalemHash $archive
        $rows = @(Get-Content -LiteralPath (Join-Path $tmp 'SHA256SUMS') | Where-Object { $_ -match ('\s+' + [regex]::Escape($name) + '$') })
        if ($rows.Count -ne 1 -or $rows[0] -ne "$hash  $name") { throw 'Salem checksum mismatch' }
        if ($VerifyAttestation) {
            gh attestation verify $archive --repo $repo --signer-workflow "$repo/.github/workflows/check.yml"
            if ($LASTEXITCODE -ne 0) { throw 'Salem provenance verification failed' }
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $release = Join-Path $tmp 'salem.exe'
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            $entry = $zip.GetEntry('salem/salem.exe')
            if (-not $entry) { throw 'Missing Salem executable' }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $release)
        } finally { $zip.Dispose() }
        $actual = & $release --version
        if ($LASTEXITCODE -ne 0 -or $actual -ne "salem $version") { throw 'Unexpected Salem version' }
        [IO.Directory]::CreateDirectory($InstallDir) | Out-Null
    }

    Assert-SalemFile $lock
    try {
        $installLock = [IO.File]::Open($lock, 'OpenOrCreate', 'ReadWrite', 'None')
    } catch [IO.IOException] {
        throw "Salem installation lock unavailable at $lock."
    }
    foreach ($path in @($bin, $backup, $receipt)) { Assert-SalemFile $path }
    $stage = Join-Path $InstallDir ('.salem-stage.' + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $stage | Out-Null
    $stagedBinary = Join-Path $stage 'salem.exe'
    $installedHash = if ([IO.File]::Exists($bin)) { Get-SalemHash $bin }
    Complete-SalemUpgrade $installedHash

    $handoff = $null
    if ($env:SALEM_UPDATE_WORKSPACE -or $env:SALEM_UPDATE_RECEIPT) {
        if (-not $env:SALEM_UPDATE_WORKSPACE -or -not $env:SALEM_UPDATE_RECEIPT) {
            throw 'Both update workspace and receipt are required'
        }
        Assert-SalemStopped
        if (-not [IO.File]::Exists($bin)) { throw 'An existing Salem installation is required for a handoff' }
        $handoff = Join-Path $stage 'handoff.exe'
        [IO.File]::Copy($bin, $handoff)
    }

    if ($Rollback) {
        if (-not [IO.File]::Exists($backup)) { throw 'No previous Salem installation to restore' }
        $upgrade = Read-SalemReceipt $receipt
        if ((Get-SalemHash $backup) -ne $upgrade.Previous) { throw 'Salem previous binary checksum mismatch' }
        if ($handoff) {
            $target = & $backup --version
            if ($LASTEXITCODE -ne 0 -or $target -notmatch '^salem ([0-9]+\.[0-9]+\.[0-9]+)$') { throw 'Invalid backup version' }
            $target = $Matches[1]
            & $handoff update-handoff check $env:SALEM_UPDATE_WORKSPACE $env:SALEM_UPDATE_RECEIPT rollback $target
            if ($LASTEXITCODE -ne 0) { throw 'Update handoff check failed' }
        }
        if ($installedHash -eq $upgrade.Previous) {
            if ($handoff) {
                & $handoff update-handoff finish $env:SALEM_UPDATE_WORKSPACE $env:SALEM_UPDATE_RECEIPT rollback $target $bin $backup
                if ($LASTEXITCODE -ne 0) { throw 'Update handoff health check failed' }
            }
            Write-Output "Previous Salem binary already restored at $bin"
            return
        }
        if ($installedHash -ne $upgrade.Incoming) { throw 'Salem installed binary checksum mismatch' }
        Assert-SalemStopped
        Assert-SalemNoDaemonRegistration $bin
        [IO.File]::Copy($backup, $stagedBinary)
        Invoke-SalemAgentSetup
        Move-SalemFile $stagedBinary $bin
        if ($handoff) {
            & $handoff update-handoff finish $env:SALEM_UPDATE_WORKSPACE $env:SALEM_UPDATE_RECEIPT rollback $target $bin $backup
            if ($LASTEXITCODE -ne 0) { throw 'Update handoff health check failed' }
        }
        Write-Output "Restored previous Salem binary at $bin"
        return
    }

    if ($handoff) {
        & $handoff update-handoff check $env:SALEM_UPDATE_WORKSPACE $env:SALEM_UPDATE_RECEIPT activate $version $archive
        if ($LASTEXITCODE -ne 0) { throw 'Update handoff check failed' }
    }
    $releaseHash = Get-SalemHash $release
    if ($installedHash -ne $releaseHash) {
        if ($installedHash) {
            Assert-SalemStopped
            Assert-SalemNoDaemonRegistration $release
        }
        [IO.File]::Copy($release, $stagedBinary)
        if ($installedHash) {
            $stagedUpgrade = Join-Path $stage 'upgrade'
            [IO.Directory]::CreateDirectory($stagedUpgrade) | Out-Null
            [IO.File]::Copy($bin, (Join-Path $stagedUpgrade 'previous'))
            [IO.File]::WriteAllText((Join-Path $stagedUpgrade 'sha256'), "$releaseHash $installedHash`n")
            [IO.Directory]::Move($stagedUpgrade, $pending)
        }
        Move-SalemFile $stagedBinary $bin
        Complete-SalemUpgrade $releaseHash
    }
    if ($handoff) {
        & $handoff update-handoff finish $env:SALEM_UPDATE_WORKSPACE $env:SALEM_UPDATE_RECEIPT activate $version $bin $release
        if ($LASTEXITCODE -ne 0) { throw 'Update handoff health check failed' }
    }
    if (-not $NoPath) {
        $old = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (($old -split ';') -notcontains $InstallDir) {
            $updated = (@($old, $InstallDir) | Where-Object { $_ }) -join ';'
            [Environment]::SetEnvironmentVariable('Path', $updated, 'User')
        }
        if (($env:Path -split ';') -notcontains $InstallDir) { $env:Path += ";$InstallDir" }
    }
    Write-Output "Installed Salem $version at $bin"
    Invoke-SalemAgentSetup
} finally {
    if ($removalMarker) { Remove-Item -LiteralPath $removalMarker -ErrorAction SilentlyContinue }
    if ($installLock) { $installLock.Dispose() }
    if ($stage -and [IO.Directory]::Exists($stage)) { Remove-Item -LiteralPath $stage -Recurse -Force }
    if ($tmp -and [IO.Directory]::Exists($tmp)) { Remove-Item -LiteralPath $tmp -Recurse -Force }
}
