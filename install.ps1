# hasp installer for Windows (PowerShell 5.1+)
# Usage: irm https://raw.githubusercontent.com/UCursor/hasp/hasp-gemini/install.ps1 | iex
param(
    [string]$Version = 'latest',
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\hasp'),
    [switch]$SkipVerify
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo  = 'UCursor/hasp'
$Asset = 'hasp-windows-x86_64.zip'
$Base  = if ($Version -eq 'latest') {
    "https://github.com/$Repo/releases/latest/download"
} else {
    "https://github.com/$Repo/releases/download/$Version"
}

$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("hasp-install-" + [guid]::NewGuid().ToString('N'))
$ExtractDir = Join-Path $Tmp 'extract'
New-Item -ItemType Directory -Force -Path $ExtractDir | Out-Null

try {
    $ZipPath = Join-Path $Tmp $Asset
    Write-Host "Downloading $Asset..."
    Invoke-WebRequest -Uri "$Base/$Asset" -OutFile $ZipPath -UseBasicParsing

    if (-not $SkipVerify) {
        $SumsPath = Join-Path $Tmp 'SHA256SUMS.txt'
        try {
            Invoke-WebRequest -Uri "$Base/SHA256SUMS.txt" -OutFile $SumsPath -UseBasicParsing
        } catch {
            throw "Failed to download SHA256SUMS.txt (pass -SkipVerify to bypass): $($_.Exception.Message)"
        }
        $Expected = Get-Content $SumsPath | ForEach-Object {
            if ($_ -match '^([0-9a-fA-F]{64})\s+\*?(.+)$' -and $Matches[2].Trim() -eq $Asset) {
                $Matches[1].ToUpperInvariant()
            }
        } | Select-Object -First 1
        if (-not $Expected) {
            throw "SHA256SUMS.txt did not contain a valid SHA-256 entry for $Asset"
        }
        $Actual = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToUpperInvariant()
        if ($Actual -ne $Expected) {
            throw "SHA-256 mismatch for $Asset (expected $Expected, got $Actual)"
        }
        Write-Host 'SHA-256 verified.'
    }

    # Safe zip extraction with zip-slip path traversal and symlink protection
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $RootFull = [System.IO.Path]::GetFullPath($ExtractDir)
    if (-not $RootFull.EndsWith([System.IO.Path]::DirectorySeparatorChar)) {
        $RootFull += [System.IO.Path]::DirectorySeparatorChar
    }
    $ExtractedExe = $null
    $Archive = [System.IO.Compression.ZipFile]::OpenRead($ZipPath)
    try {
        foreach ($Entry in $Archive.Entries) {
            if ($Entry.FullName -match '(^|[\\/])\.\.([\\/]|$)' -or [System.IO.Path]::IsPathRooted($Entry.FullName)) {
                throw "Unsafe zip entry path: $($Entry.FullName)"
            }
            $DestPath = [System.IO.Path]::GetFullPath((Join-Path $ExtractDir $Entry.FullName))
            if (-not $DestPath.StartsWith($RootFull, [System.StringComparison]::OrdinalIgnoreCase)) {
                throw "Zip entry escapes target directory: $($Entry.FullName)"
            }
            if ($Entry.Name -eq 'hasp.exe') {
                $DestParent = Split-Path -Parent $DestPath
                if ($DestParent) { New-Item -ItemType Directory -Force -Path $DestParent | Out-Null }
                [System.IO.Compression.ZipFileExtensions]::ExtractToFile($Entry, $DestPath, $true)
                $ExtractedExe = $DestPath
            }
        }
    } finally {
        $Archive.Dispose()
    }

    if (-not $ExtractedExe -or -not (Test-Path -LiteralPath $ExtractedExe)) {
        throw 'Archive did not contain hasp.exe'
    }
    $Item = Get-Item -LiteralPath $ExtractedExe -Force
    if ($Item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
        throw 'Refusing to install symlinked hasp.exe'
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $Dst = Join-Path $InstallDir 'hasp.exe'
    Copy-Item -LiteralPath $ExtractedExe -Destination $Dst -Force
    Write-Host "Installed hasp to $Dst"

    $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not $UserPath -or ($UserPath.Split(';') -notcontains $InstallDir)) {
        Write-Host "Add to PATH: `$env:Path += `";$InstallDir`""
    }
} finally {
    if (Test-Path $Tmp) { Remove-Item -LiteralPath $Tmp -Recurse -Force -ErrorAction SilentlyContinue }
}
