param(
    [string]$OutIco = "$PSScriptRoot\..\assets\icon.ico",
    [string]$OutPng = "$PSScriptRoot\..\assets\icon.png"
)
Add-Type -AssemblyName System.Drawing

function New-RoundedRectPath([System.Drawing.RectangleF]$rect, [float]$radius) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $radius * 2
    $path.AddArc($rect.X, $rect.Y, $d, $d, 180, 90)
    $path.AddArc($rect.Right - $d, $rect.Y, $d, $d, 270, 90)
    $path.AddArc($rect.Right - $d, $rect.Bottom - $d, $d, $d, 0, 90)
    $path.AddArc($rect.X, $rect.Bottom - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-IconBitmap([int]$s) {
    $bmp = New-Object System.Drawing.Bitmap($s, $s, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $u = $s / 256.0
    $pad = 10.0 * $u
    $rect = New-Object System.Drawing.RectangleF($pad, $pad, ($s - 2 * $pad), ($s - 2 * $pad))
    $path = New-RoundedRectPath $rect (60.0 * $u)

    # Soft drop shadow
    $shadowPath = New-RoundedRectPath (New-Object System.Drawing.RectangleF($rect.X, ($rect.Y + 6*$u), $rect.Width, $rect.Height)) (60.0 * $u)
    $shadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(50, 0, 0, 0))
    $g.FillPath($shadowBrush, $shadowPath)

    $gradRect = New-Object System.Drawing.RectangleF($rect.X, $rect.Y, $rect.Width, $rect.Height)
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($gradRect, [System.Drawing.Color]::FromArgb(255, 146, 160, 255), [System.Drawing.Color]::FromArgb(255, 98, 110, 242), 55.0)
    $g.FillPath($brush, $path)

    # Top-edge sheen
    $sheenRect = New-Object System.Drawing.RectangleF($rect.X, $rect.Y, $rect.Width, ($rect.Height * 0.48))
    $sheenPath = New-Object System.Drawing.Drawing2D.GraphicsPath
    $sr = 54.0 * $u
    $sheenPath.AddArc($sheenRect.X, $sheenRect.Y, $sr * 2, $sr * 2, 180, 90)
    $sheenPath.AddArc($sheenRect.Right - $sr * 2, $sheenRect.Y, $sr * 2, $sr * 2, 270, 90)
    $sheenPath.AddLine($sheenRect.Right, $sheenRect.Bottom, $sheenRect.X, $sheenRect.Bottom)
    $sheenPath.CloseFigure()
    $sheenBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($sheenRect, [System.Drawing.Color]::FromArgb(42, 255, 255, 255), [System.Drawing.Color]::FromArgb(0, 255, 255, 255), 90.0)
    $g.FillPath($sheenBrush, $sheenPath)

    $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(70, 255, 255, 255), [Math]::Max(1.0, 3.0 * $u))
    $g.DrawPath($borderPen, $path)

    # Flow glyph
    $ink = [System.Drawing.Color]::FromArgb(255, 10, 14, 26)
    $cx = 128.0 * $u
    $top = New-Object System.Drawing.PointF($cx, (84.0 * $u))
    $left = New-Object System.Drawing.PointF((68.0 * $u), (176.0 * $u))
    $right = New-Object System.Drawing.PointF((188.0 * $u), (176.0 * $u))

    $linePen = New-Object System.Drawing.Pen($ink, [Math]::Max(1.5, 26.0 * $u))
    $linePen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $linePen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawLine($linePen, $top, $left)
    $g.DrawLine($linePen, $top, $right)

    $nodeR = 38.0 * $u
    $inkBrush = New-Object System.Drawing.SolidBrush($ink)
    foreach ($pt in @($top, $left, $right)) {
        $g.FillEllipse($inkBrush, ($pt.X - $nodeR), ($pt.Y - $nodeR), ($nodeR * 2), ($nodeR * 2))
    }

    $dotR = 15.0 * $u
    $colors = @(
        @('Top', [System.Drawing.Color]::FromArgb(255, 184, 195, 255)),
        @('Left', [System.Drawing.Color]::FromArgb(255, 88, 208, 242)),
        @('Right', [System.Drawing.Color]::FromArgb(255, 70, 223, 180))
    )
    $pts = @($top, $left, $right)
    for ($i = 0; $i -lt 3; $i++) {
        $db = New-Object System.Drawing.SolidBrush([System.Drawing.Color]$colors[$i][1])
        $g.FillEllipse($db, ($pts[$i].X - $dotR), ($pts[$i].Y - $dotR), ($dotR * 2), ($dotR * 2))
        $db.Dispose()
    }

    $linePen.Dispose(); $inkBrush.Dispose(); $brush.Dispose(); $sheenBrush.Dispose(); $shadowBrush.Dispose()
    $borderPen.Dispose(); $path.Dispose(); $sheenPath.Dispose(); $shadowPath.Dispose()
    $g.Dispose()
    return $bmp
}

$dir = Split-Path -Parent $OutIco
if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }

$sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
$frames = @()
foreach ($sz in $sizes) {
    $bmp = New-IconBitmap $sz
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $frames += ,@($sz, $ms.ToArray())
    if ($sz -eq 256) { $bmp.Save($OutPng, [System.Drawing.Imaging.ImageFormat]::Png) }
    $ms.Dispose(); $bmp.Dispose()
}

$fs = [System.IO.File]::Create($OutIco)
$bw = New-Object System.IO.BinaryWriter($fs)
$bw.Write([UInt16]0)
$bw.Write([UInt16]1)
$bw.Write([UInt16]$frames.Count)
$offset = 6 + 16 * $frames.Count
foreach ($f in $frames) {
    $sz = [int]$f[0]
    $data = [byte[]]$f[1]
    $dim = if ($sz -ge 256) { 0 } else { $sz }
    $bw.Write([byte]$dim)
    $bw.Write([byte]$dim)
    $bw.Write([byte]0)
    $bw.Write([byte]0)
    $bw.Write([UInt16]1)
    $bw.Write([UInt16]32)
    $bw.Write([UInt32]$data.Length)
    $bw.Write([UInt32]$offset)
    $offset += $data.Length
}
foreach ($f in $frames) { $bw.Write([byte[]]$f[1]) }
$bw.Dispose(); $fs.Dispose()
Write-Output ("wrote " + $OutIco + " and " + $OutPng)