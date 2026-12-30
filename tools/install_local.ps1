#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$Target = 'x86_64-pc-windows-gnu',
    [switch]$SkipBuild,
    [switch]$Launch,
    [switch]$Uninstall,
    [switch]$Purge
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot      = Split-Path -Parent $PSScriptRoot
$AddonsRoot    = Join-Path $env:LOCALAPPDATA 'rustyfiles-addons'
$AddonDir      = Join-Path $AddonsRoot 'toolbx-plus'
$CurrentLink   = Join-Path $AddonDir 'current'
$InstalledJson = Join-Path $AddonDir 'installed.json'
$LogosDir      = Join-Path $AddonsRoot 'logos'
$LogoDst       = Join-Path $LogosDir 'toolbx-plus.png'
$ShortcutDir   = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$ShortcutPath  = Join-Path $ShortcutDir 'toolbx+.lnk'

function Stop-ToolbxPlus {
    param([string]$ExePath)
    $procs = @(Get-Process -Name 'toolbx-plus' -ErrorAction SilentlyContinue)
    if ($procs.Count -eq 0) { return }
    if ($ExePath -and (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
        try {
            Start-Process -FilePath $ExePath -ArgumentList '--quit' -WindowStyle Hidden -ErrorAction SilentlyContinue | Out-Null
        } catch {}
    }
    $deadline = (Get-Date).AddSeconds(3)
    while ((Get-Date) -lt $deadline) {
        if (@(Get-Process -Name 'toolbx-plus' -ErrorAction SilentlyContinue).Count -eq 0) { return }
        Start-Sleep -Milliseconds 150
    }
    foreach ($p in @(Get-Process -Name 'toolbx-plus' -ErrorAction SilentlyContinue)) {
        try { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } catch {}
    }
    Start-Sleep -Milliseconds 200
}

function Remove-JunctionSafe {
    param([string]$LinkPath)
    if (-not (Test-Path -LiteralPath $LinkPath)) { return }
    $item = Get-Item -LiteralPath $LinkPath -Force
    if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
        $null = & cmd.exe /c "rmdir `"$LinkPath`""
        if ($LASTEXITCODE -ne 0) { throw "Failed to remove existing junction: $LinkPath" }
    } else {
        Remove-Item -LiteralPath $LinkPath -Recurse -Force
    }
}

function Get-CargoPackageVersion {
    param([string]$CargoTomlPath)
    if (-not (Test-Path -LiteralPath $CargoTomlPath -PathType Leaf)) {
        throw "Cargo.toml not found at: $CargoTomlPath"
    }
    $inPackage = $false
    foreach ($line in Get-Content -LiteralPath $CargoTomlPath) {
        if ($line -match '^\s*\[([^\]]+)\]\s*$') {
            $inPackage = ($Matches[1].Trim() -eq 'package')
            continue
        }
        if ($inPackage -and $line -match '^\s*version\s*=\s*"([^"]+)"') {
            return $Matches[1].Trim()
        }
    }
    throw "Could not find [package].version in: $CargoTomlPath"
}

if ($Uninstall) {
    $removed = New-Object System.Collections.Generic.List[string]
    $installedExe = Join-Path $CurrentLink 'toolbx-plus.exe'
    if (Test-Path -LiteralPath $installedExe -PathType Leaf) {
        $uninstallArgs = @('--uninstall')
        if ($Purge) { $uninstallArgs += '--purge' }
        try { & $installedExe @uninstallArgs } catch { Write-Warning "Uninstall returned: $($_.Exception.Message)" }
        Start-Sleep -Milliseconds 750
    }
    Stop-ToolbxPlus -ExePath $installedExe
    if (Test-Path -LiteralPath $ShortcutPath -PathType Leaf) {
        Remove-Item -LiteralPath $ShortcutPath -Force
        $removed.Add($ShortcutPath)
    }
    if (Test-Path -LiteralPath $AddonDir) {
        Remove-JunctionSafe -LinkPath $CurrentLink
        Remove-Item -LiteralPath $AddonDir -Recurse -Force
        $removed.Add($AddonDir)
    }
    if (Test-Path -LiteralPath $LogoDst -PathType Leaf) {
        Remove-Item -LiteralPath $LogoDst -Force
        $removed.Add($LogoDst)
    }
    Write-Host 'toolbx+ uninstalled.'
    foreach ($p in $removed) { Write-Host "  - removed: $p" }
    return
}

$Version = Get-CargoPackageVersion -CargoTomlPath (Join-Path $RepoRoot 'Cargo.toml')
if (-not $SkipBuild) {
    Push-Location -LiteralPath $RepoRoot
    try {
        & cargo build --release --target $Target
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    } finally { Pop-Location }
}

$BuiltExe = Join-Path $RepoRoot "target\$Target\release\toolbx-plus.exe"
if (-not (Test-Path -LiteralPath $BuiltExe -PathType Leaf)) {
    throw "Built binary not found: $BuiltExe"
}

$ExistingExe = Join-Path $CurrentLink 'toolbx-plus.exe'
if (Test-Path -LiteralPath $ExistingExe -PathType Leaf) { Stop-ToolbxPlus -ExePath $ExistingExe } else { Stop-ToolbxPlus -ExePath $BuiltExe }

$UpdatedPaths = New-Object System.Collections.Generic.List[string]
$VersionDir   = Join-Path $AddonDir $Version
New-Item -ItemType Directory -Path $VersionDir -Force | Out-Null
$UpdatedPaths.Add($VersionDir)

$DstExe = Join-Path $VersionDir 'toolbx-plus.exe'
Copy-Item -LiteralPath $BuiltExe -Destination $DstExe -Force
$UpdatedPaths.Add($DstExe)

foreach ($entry in @(
    @{ Src = (Join-Path $RepoRoot 'LICENSE');                Dst = (Join-Path $VersionDir 'LICENSE') },
    @{ Src = (Join-Path $RepoRoot 'THIRD_PARTY_NOTICES.md'); Dst = (Join-Path $VersionDir 'THIRD_PARTY_NOTICES.md') },
    @{ Src = (Join-Path $RepoRoot 'README.md');              Dst = (Join-Path $VersionDir 'README.md') },
    @{ Src = (Join-Path $RepoRoot 'assets\toolbx-plus.ico'); Dst = (Join-Path $VersionDir 'toolbx-plus.ico') }
)) {
    if (Test-Path -LiteralPath $entry.Src -PathType Leaf) {
        Copy-Item -LiteralPath $entry.Src -Destination $entry.Dst -Force
        $UpdatedPaths.Add($entry.Dst)
    }
}

Remove-JunctionSafe -LinkPath $CurrentLink
$null = & cmd.exe /c "mklink /J `"$CurrentLink`" `"$VersionDir`""
if ($LASTEXITCODE -ne 0) { throw "Failed to create NTFS junction: $CurrentLink -> $VersionDir" }
$UpdatedPaths.Add("$CurrentLink -> $VersionDir")

$JsonPayload = [ordered]@{ version = $Version; exe = 'toolbx-plus.exe' } | ConvertTo-Json -Compress
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($InstalledJson, "$JsonPayload`n", $Utf8NoBom)
$UpdatedPaths.Add($InstalledJson)

if (-not (Test-Path -LiteralPath $ShortcutDir -PathType Container)) {
    New-Item -ItemType Directory -Path $ShortcutDir -Force | Out-Null
}
$CurrentExe = Join-Path $CurrentLink 'toolbx-plus.exe'
$CurrentIco = Join-Path $CurrentLink 'toolbx-plus.ico'
$WshShell = New-Object -ComObject WScript.Shell
$Shortcut = $WshShell.CreateShortcut($ShortcutPath)
$Shortcut.TargetPath       = $CurrentExe
$Shortcut.WorkingDirectory = $CurrentLink
$Shortcut.Description      = "toolbx+ v$Version"
if (Test-Path -LiteralPath $CurrentIco -PathType Leaf) { $Shortcut.IconLocation = "$CurrentIco,0" }
$Shortcut.Save()
$UpdatedPaths.Add($ShortcutPath)

$LogoSrc = Join-Path $RepoRoot 'assets\toolbx-plus-256.png'
if ((Test-Path -LiteralPath $LogosDir -PathType Container) -and (Test-Path -LiteralPath $LogoSrc -PathType Leaf)) {
    Copy-Item -LiteralPath $LogoSrc -Destination $LogoDst -Force
    $UpdatedPaths.Add($LogoDst)
}

Write-Host "Installed toolbx+ v$Version ($Target)"
foreach ($p in $UpdatedPaths) { Write-Host "  - $p" }

if ($Launch) {
    Start-Process -FilePath $CurrentExe -ArgumentList '--resident' -WorkingDirectory $CurrentLink
    Write-Host "Launched: $CurrentExe --resident"
}
