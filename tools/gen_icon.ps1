#Requires -Version 5.1
<#
.SYNOPSIS
    Generates minimalist OLED monochrome PNG and multi-size ICO icons for toolbx+
    using only .NET System.Drawing (no external dependencies).
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Drawing

function New-RoundedRectPath {
    param(
        [float]$X,
        [float]$Y,
        [float]$Width,
        [float]$Height,
        [float]$Radius
    )
    $r = [Math]::Min($Radius, [Math]::Min($Width / 2.0, $Height / 2.0))
    $d = [float]($r * 2.0)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc([float]$X, [float]$Y, $d, $d, [float]180.0, [float]90.0)
    $path.AddArc([float]($X + $Width - $d), [float]$Y, $d, $d, [float]270.0, [float]90.0)
    $path.AddArc([float]($X + $Width - $d), [float]($Y + $Height - $d), $d, $d, [float]0.0, [float]90.0)
    $path.AddArc([float]$X, [float]($Y + $Height - $d), $d, $d, [float]90.0, [float]90.0)
    $path.CloseFigure()
    return $path
}

function Render-ToolbxIconPngBytes {
    param([int]$Size)
    $bmp = New-Object System.Drawing.Bitmap(
        $Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb
    )
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
        $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
        $g.Clear([System.Drawing.Color]::Transparent)

        $s = [float]$Size
        $scale = [float]($s / 256.0)
        $badgeSize = [float]($s * 0.90)
        $margin = [float](($s - $badgeSize) / 2.0)
        $radius = [float](62.0 * $scale)

        $badgePath = New-RoundedRectPath -X $margin -Y $margin -Width $badgeSize -Height $badgeSize -Radius $radius
        $bgBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 0, 0, 0))
        try { $g.FillPath($bgBrush, $badgePath) } finally { $bgBrush.Dispose() }

        $hairlineW = [float][Math]::Max(1.0, 1.5 * $scale)
        $borderInset = [float]($hairlineW / 2.0)
        $borderPath = New-RoundedRectPath `
            -X ([float]($margin + $borderInset)) `
            -Y ([float]($margin + $borderInset)) `
            -Width ([float]($badgeSize - $hairlineW)) `
            -Height ([float]($badgeSize - $hairlineW)) `
            -Radius ([float][Math]::Max(1.0, $radius - $borderInset))
        $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(56, 255, 255, 255), $hairlineW)
        try { $g.DrawPath($borderPen, $borderPath) } finally { $borderPen.Dispose(); $borderPath.Dispose() }

        if ($Size -ge 24) {
            $arcW = [float][Math]::Max(1.0, 2.0 * $scale)
            $innerInset = [float]($hairlineW + $arcW * 0.75)
            $ix = [float]($margin + $innerInset)
            $iy = [float]($margin + $innerInset)
            $iw = [float]($badgeSize - $innerInset * 2.0)
            $ir = [float][Math]::Max(1.0, $radius - $innerInset)
            $id = [float]($ir * 2.0)
            $topArcPath = New-Object System.Drawing.Drawing2D.GraphicsPath
            $topArcPath.AddArc($ix, $iy, $id, $id, [float]215.0, [float]55.0)
            $topArcPath.AddLine([float]($ix + $ir), $iy, [float]($ix + $iw - $ir), $iy)
            $topArcPath.AddArc([float]($ix + $iw - $id), $iy, $id, $id, [float]270.0, [float]55.0)
            $topArcPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(224, 255, 255, 255), $arcW)
            $topArcPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
            $topArcPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
            try { $g.DrawPath($topArcPen, $topArcPath) } finally { $topArcPen.Dispose(); $topArcPath.Dispose() }
        }
        $badgePath.Dispose()

        $cx = [float]($s / 2.0)
        $cy = [float]($s / 2.0 - 4.0 * $scale)
        $arm = [float](50.0 * $scale)
        $crossW = [float][Math]::Max(1.8, 16.0 * $scale)
        $crossPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 255, 255, 255), $crossW)
        $crossPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
        $crossPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
        try {
            $g.DrawLine($crossPen, [float]($cx - $arm), $cy, [float]($cx + $arm), $cy)
            $g.DrawLine($crossPen, $cx, [float]($cy - $arm), $cx, [float]($cy + $arm))
        } finally { $crossPen.Dispose() }

        if ($Size -ge 24) {
            $tickW = [float][Math]::Max(1.0, 3.0 * $scale)
            $tickBaseY = [float]($margin + $badgeSize - 24.0 * $scale)
            $tickSpacing = [float](18.0 * $scale)
            $tickPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(140, 255, 255, 255), $tickW)
            $tickPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
            $tickPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
            try {
                for ($i = -2; $i -le 2; $i++) {
                    $tx = [float]($cx + $i * $tickSpacing)
                    $tickH = if ($i -eq 0) { [float](14.0 * $scale) } else { [float](8.0 * $scale) }
                    $g.DrawLine($tickPen, $tx, [float]($tickBaseY - $tickH), $tx, $tickBaseY)
                }
            } finally { $tickPen.Dispose() }
        }

        $dotDiameter = [float][Math]::Max(2.0, 14.0 * $scale)
        $dotX = [float]($cx + 54.0 * $scale - $dotDiameter / 2.0)
        $dotY = [float]($cy - 54.0 * $scale - $dotDiameter / 2.0)
        $dotBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 255, 255, 255))
        try { $g.FillEllipse($dotBrush, $dotX, $dotY, $dotDiameter, $dotDiameter) } finally { $dotBrush.Dispose() }

        $ms = New-Object System.IO.MemoryStream
        try {
            $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
            return $ms.ToArray()
        } finally { $ms.Dispose() }
    } finally {
        $g.Dispose()
        $bmp.Dispose()
    }
}

function Write-IcoFile {
    param([string]$Path, [int[]]$Sizes, [hashtable]$PngFramesBySize)
    $count = $Sizes.Count
    $fs = [System.IO.File]::Open($Path, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write)
    $bw = New-Object System.IO.BinaryWriter($fs)
    try {
        $bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$count)
        $offset = [uint32](6 + 16 * $count)
        foreach ($sz in $Sizes) {
            [byte[]]$payload = $PngFramesBySize[$sz]
            $dimByte = if ($sz -ge 256) { [byte]0 } else { [byte]$sz }
            $bw.Write($dimByte); $bw.Write($dimByte)
            $bw.Write([byte]0); $bw.Write([byte]0)
            $bw.Write([uint16]1); $bw.Write([uint16]32)
            $bw.Write([uint32]$payload.Length); $bw.Write([uint32]$offset)
            $offset += [uint32]$payload.Length
        }
        foreach ($sz in $Sizes) {
            [byte[]]$payload = $PngFramesBySize[$sz]
            $bw.Write($payload)
        }
    } finally {
        $bw.Dispose(); $fs.Dispose()
    }
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$assetsDir = Join-Path $repoRoot 'assets'
if (-not (Test-Path -LiteralPath $assetsDir)) { New-Item -ItemType Directory -Path $assetsDir | Out-Null }

$icoSizes = @(16, 24, 32, 48, 64, 256)
$frames = @{}
foreach ($sz in $icoSizes) { $frames[$sz] = Render-ToolbxIconPngBytes -Size $sz }

$pngPath = Join-Path $assetsDir 'toolbx-plus-256.png'
[System.IO.File]::WriteAllBytes($pngPath, [byte[]]$frames[256])

$icoPath = Join-Path $assetsDir 'toolbx-plus.ico'
Write-IcoFile -Path $icoPath -Sizes $icoSizes -PngFramesBySize $frames

Write-Host "Generated: $pngPath ($((Get-Item -LiteralPath $pngPath).Length) bytes)"
Write-Host "Generated: $icoPath ($((Get-Item -LiteralPath $icoPath).Length) bytes)"
