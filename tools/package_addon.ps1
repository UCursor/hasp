#Requires -Version 5.1
<#
.SYNOPSIS
    Builds and packages toolbx+ as a flat Windows x64 ZIP add-on for rustyfiles.

.PARAMETER Target
    Rust compilation target triple. Defaults to x86_64-pc-windows-gnu.

.PARAMETER Version
    Override package version. Defaults to the version declared in Cargo.toml.

.PARAMETER SkipBuild
    Skip running cargo build and package the existing release binary.
#>
[CmdletBinding()]
param(
    [string]$Target = 'x86_64-pc-windows-gnu',
    [string]$Version = '',
    [switch]$SkipBuild
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $RepoRoot

try {
    if ([string]::IsNullOrWhiteSpace($Version)) {
        $cargoTomlPath = Join-Path $RepoRoot 'Cargo.toml'
        if (-not (Test-Path -LiteralPath $cargoTomlPath)) {
            throw "Cargo.toml not found at '$cargoTomlPath'."
        }
        $inPackageSection = $false
        foreach ($line in Get-Content -LiteralPath $cargoTomlPath) {
            if ($line -match '^\s*\[([^\]]+)\]\s*$') {
                $inPackageSection = ($Matches[1].Trim() -eq 'package')
                continue
            }
            if ($inPackageSection -and $line -match '^\s*version\s*=\s*"([^"]+)"') {
                $Version = $Matches[1].Trim()
                break
            }
        }
        if ([string]::IsNullOrWhiteSpace($Version)) {
            throw 'Unable to parse [package].version from Cargo.toml.'
        }
    }

    if (-not $SkipBuild) {
        Write-Host "Building toolbx-plus.exe (release, target: $Target)..."
        & cargo build --release --target $Target
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE."
        }
    }

    $exePath = Join-Path $RepoRoot "target\$Target\release\toolbx-plus.exe"
    $payloadFiles = @(
        $exePath,
        (Join-Path $RepoRoot 'LICENSE'),
        (Join-Path $RepoRoot 'THIRD_PARTY_NOTICES.md'),
        (Join-Path $RepoRoot 'README.md')
    )

    foreach ($file in $payloadFiles) {
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
            throw "Required package file not found: '$file'"
        }
    }

    $distDir = Join-Path $RepoRoot 'dist'
    if (-not (Test-Path -LiteralPath $distDir)) {
        New-Item -ItemType Directory -Path $distDir | Out-Null
    }

    $zipName = "toolbx-plus-$Version-x64.zip"
    $zipPath = Join-Path $distDir $zipName
    if (Test-Path -LiteralPath $zipPath) {
        Remove-Item -LiteralPath $zipPath -Force
    }

    # Strictly flat ZIP (no wrapper folder) using .NET ZipFile for PS 5.1 reliability.
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem

    $zipArchive = [System.IO.Compression.ZipFile]::Open(
        $zipPath,
        [System.IO.Compression.ZipArchiveMode]::Create
    )
    try {
        foreach ($file in $payloadFiles) {
            $entryName = [System.IO.Path]::GetFileName($file)
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $zipArchive,
                $file,
                $entryName,
                [System.IO.Compression.CompressionLevel]::Optimal
            ) | Out-Null
        }
    }
    finally {
        $zipArchive.Dispose()
    }

    $zipInfo = Get-Item -LiteralPath $zipPath
    $sha256 = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $sizeBytes = [int64]$zipInfo.Length

    # Write local-addons.json matching rustyfiles' exact docs/addons.md manifest schema.
    $manifest = [ordered]@{
        addons = @(
            [ordered]@{
                id           = 'toolbx-plus'
                name         = 'toolbx+'
                version      = $Version
                license      = 'MIT'
                source       = ''
                by           = 'community'
                author       = 'toolbx+ contributors'
                experimental = $true
                uninstall    = '--uninstall'
                summary      = 'Offline color picker, DPI-aware screen ruler, and app hotkey launcher for rustyfiles.'
                files        = [ordered]@{
                    x64 = [ordered]@{
                        url    = $zipInfo.FullName
                        sha256 = $sha256
                        size   = $sizeBytes
                    }
                }
            }
        )
    }

    $manifestPath = Join-Path $distDir 'local-addons.json'
    $manifestJson = $manifest | ConvertTo-Json -Depth 6
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($manifestPath, $manifestJson + "`n", $utf8NoBom)

    Write-Host ''
    Write-Host "Packaged : $zipPath"
    Write-Host "SHA-256  : $sha256"
    Write-Host "Size     : $sizeBytes bytes"
    Write-Host "Manifest : $manifestPath"
    Write-Host ''
    Write-Host "Set `$env:RUSTYFILES_ADDONS_MANIFEST = '$manifestPath' to test locally in rustyfiles."
}
finally {
    Pop-Location
}
