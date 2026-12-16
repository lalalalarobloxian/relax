# Generates assets/og-image.png (1200x630) with System.Drawing. No external assets.
Add-Type -AssemblyName System.Drawing
$W = 1200; $H = 630
$bmp = New-Object System.Drawing.Bitmap $W, $H
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit

# background
$g.Clear([System.Drawing.Color]::FromArgb(8, 10, 16))

# soft colour blobs
$teal = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(34, 53, 224, 194))
$violet = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(38, 139, 109, 255))
$g.FillEllipse($teal, -260, -300, 900, 700)
$g.FillEllipse($violet, 700, 160, 800, 700)

# waveform
$waveRect = New-Object System.Drawing.Rectangle 0, 470, $W, 120
$grad = New-Object System.Drawing.Drawing2D.LinearGradientBrush($waveRect, [System.Drawing.Color]::FromArgb(53, 224, 194), [System.Drawing.Color]::FromArgb(139, 109, 255), 0)
$pen = New-Object System.Drawing.Pen $grad, 8
$pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
$pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
$path = New-Object System.Drawing.Drawing2D.GraphicsPath
$path.AddBezier(80, 520, 180, 380, 260, 640, 360, 520)
$path.AddBezier(360, 520, 460, 400, 540, 620, 640, 520)
$path.AddBezier(640, 520, 740, 420, 820, 600, 920, 520)
$path.AddBezier(920, 520, 1000, 450, 1060, 570, 1120, 520)
$g.DrawPath($pen, $path)

# wordmark
$fontBig = New-Object System.Drawing.Font "Segoe UI", 118, ([System.Drawing.FontStyle]::Bold), ([System.Drawing.GraphicsUnit]::Pixel)
$fontTag = New-Object System.Drawing.Font "Segoe UI", 36, ([System.Drawing.FontStyle]::Regular), ([System.Drawing.GraphicsUnit]::Pixel)
$fontSmall = New-Object System.Drawing.Font "Segoe UI", 24, ([System.Drawing.FontStyle]::Regular), ([System.Drawing.GraphicsUnit]::Pixel)
$white = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(242, 244, 250))
$muted = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(163, 171, 192))
$g.DrawString("Relax", $fontBig, $white, 70, 130)
$tmSize = $g.MeasureString("Relax", $fontBig)
$fontTm = New-Object System.Drawing.Font "Segoe UI", 44, ([System.Drawing.FontStyle]::Bold), ([System.Drawing.GraphicsUnit]::Pixel)
$g.DrawString([char]0x2122, $fontTm, $muted, (70 + $tmSize.Width - 14), 142)
$g.DrawString("Clean, customizable, multi-provider music.", $fontTag, $muted, 78, 300)
$g.DrawString("Zero ads  ·  Local-first  ·  Explainable SmartRank  ·  Free to use", $fontSmall, $muted, 80, 380)
$g.DrawString("relax-tm.vercel.app", $fontSmall, $muted, 80, 575)

$g.Dispose()
$out = Join-Path $PSScriptRoot "..\assets\og-image.png"
$bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Host "wrote $out"
