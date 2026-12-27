# Draws the icon of the app in all sizes: assets\cornershot.ico and store\images\*.png.
# The shapes are those of the logo in src\sheet\paint.rs. Run it only after a change of the logo.
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot
$images = "$PSScriptRoot\images"
New-Item -ItemType Directory -Force $images | Out-Null

function Round-Box([single]$x, [single]$y, [single]$s, [single]$r) {
    $p = [Drawing.Drawing2D.GraphicsPath]::new()
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $s - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $s - $d, $y + $s - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $s - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}

# The icon with the side $side in the middle of a clear picture of $w x $h.
function New-Icon([int]$w, [int]$h, [single]$side) {
    $b = [Drawing.Bitmap]::new($w, $h)
    $g = [Drawing.Graphics]::FromImage($b)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $x = ($w - $side) / 2; $y = ($h - $side) / 2
    $from = [Drawing.PointF]::new(0, $y - 1); $to = [Drawing.PointF]::new(0, $y + $side + 1)
    $blue = [Drawing.Drawing2D.LinearGradientBrush]::new($from, $to,
        [Drawing.Color]::FromArgb(24, 134, 230), [Drawing.Color]::FromArgb(0, 92, 184))
    $g.FillPath($blue, (Round-Box $x $y $side ($side * 0.24)))
    # Small icons need thicker lines.
    $line = $side * $(if ($side -le 24) { 0.085 } elseif ($side -le 48) { 0.07 } else { 0.058 })
    $pen = [Drawing.Pen]::new([Drawing.Color]::White, $line)
    $pen.StartCap = $pen.EndCap = 'Round'
    # The four corners: a grid of 24 in 66 % of the side.
    $u = $side * 0.66 / 24; $ox = $x + $side * 0.17; $oy = $y + $side * 0.17
    foreach ($c in 0..3) {
        $state = $g.Save()
        $g.TranslateTransform($ox + 12 * $u, $oy + 12 * $u)
        $g.RotateTransform(90 * $c)
        $p = [Drawing.Drawing2D.GraphicsPath]::new()
        $p.AddLine(-8 * $u, -4 * $u, -8 * $u, -6.5 * $u)
        $p.AddArc(-8 * $u, -8 * $u, 3 * $u, 3 * $u, 180, 90)
        $p.AddLine(-6.5 * $u, -8 * $u, -4 * $u, -8 * $u)
        $g.DrawPath($pen, $p)
        $g.Restore($state)
    }
    $r = $side * 0.09
    $g.FillEllipse([Drawing.Brushes]::White, $x + $side / 2 - $r, $y + $side / 2 - $r, 2 * $r, 2 * $r)
    $g.Dispose()
    $b
}
function Save-Icon($name, $w, $h, $side) {
    $b = New-Icon $w $h $side
    $b.Save("$images\$name.png", [Drawing.Imaging.ImageFormat]::Png)
    $b.Dispose()
}

# The Store package.
foreach ($k in 100, 125, 150, 200, 400) {
    $n = { param($v) [int][math]::Round($v * $k / 100, [MidpointRounding]::AwayFromZero) }
    Save-Icon "Square44x44Logo.scale-$k" (& $n 44) (& $n 44) (& $n 40)
    Save-Icon "Square71x71Logo.scale-$k" (& $n 71) (& $n 71) (& $n 40)
    Save-Icon "Square150x150Logo.scale-$k" (& $n 150) (& $n 150) (& $n 76)
    Save-Icon "StoreLogo.scale-$k" (& $n 50) (& $n 50) (& $n 46)
}
# The taskbar and the Start menu show these without a plate.
foreach ($s in 16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256) {
    foreach ($kind in '', '_altform-unplated', '_altform-lightunplated') {
        Save-Icon "Square44x44Logo.targetsize-$s$kind" $s $s $s
    }
}
# For the page in the Store.
Save-Icon 'listing-300' 300 300 270

# The .ico file: a header, one line for each size, then the PNG pictures.
$sizes = 16, 20, 24, 32, 40, 48, 64, 256
$parts = foreach ($s in $sizes) {
    $m = [IO.MemoryStream]::new()
    $b = New-Icon $s $s $s
    $b.Save($m, [Drawing.Imaging.ImageFormat]::Png)
    $b.Dispose()
    , $m.ToArray()
}
$f = [IO.BinaryWriter]::new([IO.File]::Create("$root\assets\cornershot.ico"))
$f.Write([uint16]0); $f.Write([uint16]1); $f.Write([uint16]$sizes.Count)
$at = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = [byte]($sizes[$i] % 256)
    $f.Write($s); $f.Write($s); $f.Write([uint16]0); $f.Write([uint16]1); $f.Write([uint16]32)
    $f.Write([uint32]$parts[$i].Length); $f.Write([uint32]$at)
    $at += $parts[$i].Length
}
foreach ($p in $parts) { $f.Write([byte[]]$p) }
$f.Close()
