# 生成 VOC 图标（MSIX 各尺寸 + 窗口 / 托盘图标 + exe 用的 voc.ico）。只需在图标设计改动后运行一次。
# 第 99-5 项：方案 A「声纹 V」——深色圆角底板上，长短不一的声波竖线沿字母 V 的两笔排开，青 → 蓝紫 → 紫渐变。
# 按尺寸分三版：48 px 以上七根竖线；24～44 px 五根更粗的竖线；16 px 按像素对齐单独画、不带底板。
# 任务栏 / 托盘用不带底板的版本，渐变深一点，深色、浅色任务栏上都看得清。设计稿：界面重构\应用图标-方案A.html
# -MobileDir <mobile 目录>：改为生成手机版的图标（第 100 项：iOS 的 AppIcon 各尺寸、Android 的 mipmap），不动 Windows 的
param([string]$OutDir = "", [string]$MobileDir = "")
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = "Stop"
if (-not $OutDir) { $OutDir = if ($PSScriptRoot) { Join-Path $PSScriptRoot "Assets" } else { Join-Path (Get-Location) "deploy\windows\Assets" } }
New-Item -ItemType Directory -Force $OutDir | Out-Null
# System.Drawing 需要绝对路径（.NET 的当前目录和 PowerShell 的不一定一样）
$out = (Resolve-Path $OutDir).Path

function C([string]$hex, [int]$a = 255) {
    $v = [Convert]::ToInt32($hex, 16)
    [System.Drawing.Color]::FromArgb($a, ($v -shr 16) -band 255, ($v -shr 8) -band 255, $v -band 255)
}

# 圆角矩形路径（坐标单位：像素）
function RoundRect([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $gp = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = [Math]::Min($r * 2, [Math]::Min($w, $h))
    if ($d -le 0.01) { $gp.AddRectangle((New-Object System.Drawing.RectangleF $x, $y, $w, $h)); return $gp }
    $gp.AddArc($x, $y, $d, $d, 180, 90)
    $gp.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $gp.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $gp.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $gp.CloseFigure()
    return $gp
}

# 三段渐变（左上 → 右下），坐标按 120 网格给、乘 s
function GradBrush([float]$s, [float]$x1, [float]$y1, [float]$x2, [float]$y2, $c0, $c1, $c2) {
    $b = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.PointF ($x1 * $s), ($y1 * $s)), (New-Object System.Drawing.PointF ($x2 * $s), ($y2 * $s)), $c0, $c2
    $blend = New-Object System.Drawing.Drawing2D.ColorBlend 3
    $blend.Colors = @($c0, $c1, $c2)
    $blend.Positions = @([float]0, [float]0.55, [float]1)
    $b.InterpolationColors = $blend
    $b.WrapMode = [System.Drawing.Drawing2D.WrapMode]::TileFlipXY
    return $b
}

function Save-Bitmap($bmp, [string]$path) {
    # GDI+ 不支持超过 260 字符的路径：先存到短路径的临时文件再复制
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("voc-icon-" + [guid]::NewGuid().ToString("N") + ".png")
    $bmp.Save($tmp, [System.Drawing.Imaging.ImageFormat]::Png)
    [IO.File]::Copy($tmp, $path, $true)
    Remove-Item $tmp
}

# corner：底板圆角（120 网格）；0 = 方形铺满（iOS 自己裁圆角，图标不能透明）
function New-VocIcon([int]$size, [string]$path, [bool]$plate = $true, [float]$corner = 28) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = "AntiAlias"
    $g.PixelOffsetMode = "HighQuality"
    $g.Clear([System.Drawing.Color]::Transparent)
    if ($size -le 16) {
        # 16 px：按像素画五根 2 px 宽的竖线，不带底板
        $g.SmoothingMode = "None"
        $br = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.PointF 1, 1), (New-Object System.Drawing.PointF 15, 15), (C "14B8A6"), (C "A855F7")
        $blend = New-Object System.Drawing.Drawing2D.ColorBlend 3
        $blend.Colors = @((C "14B8A6"), (C "6366F1"), (C "A855F7"))
        $blend.Positions = @([float]0, [float]0.55, [float]1)
        $br.InterpolationColors = $blend
        $k = $size / 16.0
        foreach ($b in @(@(1, 1, 7), @(4, 4, 6), @(7, 7, 7), @(10, 4, 6), @(13, 1, 7))) {
            $g.FillRectangle($br, [float]($b[0] * $k), [float]($b[1] * $k), [float](2 * $k), [float]($b[2] * $k))
        }
        $g.Dispose(); Save-Bitmap $bmp $path; $bmp.Dispose(); return
    }
    $s = $size / 120.0
    if ($plate) {
        $gp = RoundRect 0 0 $size $size ($corner * $s)
        $bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.PointF 0, 0), (New-Object System.Drawing.PointF 0, $size), (C "1D2436"), (C "0F121B")
        $g.FillPath($bg, $gp)
        if ($corner -gt 0) {
            $edge = RoundRect (0.75 * $s) (0.75 * $s) ($size - 1.5 * $s) ($size - 1.5 * $s) (($corner - 0.7) * $s)
            $g.DrawPath((New-Object System.Drawing.Pen (C "FFFFFF" 23), ([Math]::Max(1.0, 1.5 * $s))), $edge)
        }
        $brush = GradBrush $s 20 14 100 104 (C "3BE0C8") (C "6F7BFF") (C "C06BFF")
    } else {
        $brush = GradBrush $s 10 10 110 110 (C "14B8A6") (C "6366F1") (C "A855F7")
    }
    if ($size -ge 48) {
        # 七根
        $lens = @(40, 30, 36, 28, 36, 30, 40)
        for ($i = 0; $i -lt 7; $i++) {
            $cy = 43 + (3 - [Math]::Abs($i - 3)) * 13.5
            $x = 21.5 + $i * 12.6
            $bar = RoundRect ($x * $s) (($cy - $lens[$i] / 2) * $s) (7.4 * $s) ($lens[$i] * $s) (3.7 * $s)
            $g.FillPath($brush, $bar)
        }
    } else {
        # 五根，更粗
        if ($plate) { $lens = @(38, 32, 34, 32, 38); $sp = 17; $w = 10; $base = 40; $dy = 17 }
        else { $lens = @(50, 40, 44, 40, 50); $sp = 20.5; $w = 13; $base = 30; $dy = 21 }
        $x0 = 60 - 2 * $sp - $w / 2
        for ($i = 0; $i -lt 5; $i++) {
            $cy = $base + (2 - [Math]::Abs($i - 2)) * $dy
            $bar = RoundRect (($x0 + $i * $sp) * $s) (($cy - $lens[$i] / 2) * $s) ($w * $s) ($lens[$i] * $s) ($w / 2 * $s)
            $g.FillPath($brush, $bar)
        }
    }
    $g.Dispose()
    Save-Bitmap $bmp $path
    $bmp.Dispose()
}

if ($MobileDir) {
    $m = (Resolve-Path $MobileDir).Path
    # iOS：AppIcon.appiconset 里每个文件按像素尺寸画（方形铺满）
    $set = Join-Path $m "ios\Runner\Assets.xcassets\AppIcon.appiconset"
    foreach ($f in Get-ChildItem $set -Filter "Icon-App-*.png") {
        if ($f.Name -match 'Icon-App-([\d.]+)x[\d.]+@(\d)x\.png') {
            New-VocIcon ([int][Math]::Round([double]$Matches[1] * [int]$Matches[2])) $f.FullName $true 0
        }
    }
    # Android：旧式方形图标（Android 8 起用 mipmap-anydpi-v26 里的自适应图标，这些只是备用）
    foreach ($d in @(@("mdpi", 48), @("hdpi", 72), @("xhdpi", 96), @("xxhdpi", 144), @("xxxhdpi", 192))) {
        New-VocIcon $d[1] (Join-Path $m "android\app\src\main\res\mipmap-$($d[0])\ic_launcher.png")
    }
    Write-Host "手机版图标已生成到 $m"
    return
}

New-VocIcon 256 (Join-Path $out "icon-256.png")
New-VocIcon 150 (Join-Path $out "Square150x150Logo.png")
New-VocIcon 44 (Join-Path $out "Square44x44Logo.png")
New-VocIcon 50 (Join-Path $out "StoreLogo.png")
# 任务栏「无底板」版本（Windows 会把它画在任务栏上）
New-VocIcon 44 (Join-Path $out "Square44x44Logo.targetsize-44_altform-unplated.png") $false
# 托盘图标（不带底板，32 px 五根竖线）
New-VocIcon 32 (Join-Path $out "tray-32.png") $false

# exe 里的图标（资源管理器、便携版、安装程序）：PNG 格式的 .ico，16 px 用按像素画的版本
$sizes = @(16, 24, 32, 48, 64, 256)
$pngs = @()
foreach ($sz in $sizes) {
    $p = Join-Path ([IO.Path]::GetTempPath()) ("voc-ico-" + $sz + "-" + [guid]::NewGuid().ToString("N") + ".png")
    New-VocIcon $sz $p ($sz -gt 16)
    $pngs += , [IO.File]::ReadAllBytes($p)
    Remove-Item $p
}
$ms = New-Object IO.MemoryStream
$bw = New-Object IO.BinaryWriter $ms
$bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $sz = $sizes[$i]
    $bw.Write([byte]($(if ($sz -ge 256) { 0 } else { $sz })))
    $bw.Write([byte]($(if ($sz -ge 256) { 0 } else { $sz })))
    $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([UInt16]1); $bw.Write([UInt16]32)
    $bw.Write([UInt32]$pngs[$i].Length); $bw.Write([UInt32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($b in $pngs) { $bw.Write($b) }
$bw.Flush()
[IO.File]::WriteAllBytes((Join-Path $out "voc.ico"), $ms.ToArray())
Write-Host "图标已生成到 $out"
