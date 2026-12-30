# hasp installer for Windows (PowerShell 5.1+)
# Usage: irm https://raw.githubusercontent.com/UCursor/hasp/hasp-gemini/install.ps1 | iex
param(
    [string]$Version = 'latest',
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\hasp')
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
New-Item -ItemType Directory -Force -Path $Tmp | Out-Null

try {
    $ZipPath = Join-Path $Tmp $Asset
    Write-Host "Downloading $Asset..."
    Invoke-WebRequest -Uri "$Base/$Asset" -OutFile $ZipPath -UseBasicParsing

    try {
        $SumsPath = Join-Path $Tmp 'SHA256SUMS.txt'
        Invoke-WebRequest -Uri "$Base/SHA256SUMS.txt" -OutFile $SumsPath -UseBasicParsing
        $Expected = Get-Content $SumsPath | ForEach-Object {
            if ($_ -match '^([0-9a-fA-F]{64})\s+\*?(.+)$' -and $Matches[2].Trim() -eq $Asset) {
                $Matches[1].ToUpperInvariant()
            }
        } | Select-Object -First 1
        if ($Expected) {
            $Actual = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToUpperInvariant()
            if ($Actual -ne $Expected) {
                throw "SHA-256 mismatch for $Asset (expected $Expected, got $Actual)"
            }
            Write-Host 'SHA-256 verified.'
        }
    } catch {
        if ($_.Exception.Message -match 'SHA-256 mismatch') { throw }
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Expand-Archive -Path $ZipPath -DestinationPath $Tmp -Force
    $Exe = Get-ChildItem -Path $Tmp -Recurse -Filter 'hasp.exe' | Select-Object -First 1
    if (-not $Exe) { throw 'Archive did not contain hasp.exe' }

    $Dst = Join-Path $InstallDir 'hasp.exe'
    Copy-Item -LiteralPath $Exe.FullName -Destination $Dst -Force
    Write-Host "Installed hasp to $Dst"

    $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not $UserPath -or ($UserPath.Split(';') -notcontains $InstallDir)) {
        Write-Host "Add to PATH: `$env:Path += `";$InstallDir`""
    }
} finally {
    if (Test-Path $Tmp) { Remove-Item -LiteralPath $Tmp -Recurse -Force -ErrorAction SilentlyContinue }
}
