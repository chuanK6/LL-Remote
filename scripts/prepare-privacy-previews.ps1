$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$target = Join-Path $root 'src/assets/privacy-previews'
[IO.Directory]::CreateDirectory($target) | Out-Null
foreach ($index in 1..13) {
    $original = [Drawing.Image]::FromFile((Join-Path $root "component-tools/privacy-wallpapers/$index.png"))
    try {
        $height = [int][Math]::Round(640 * $original.Height / $original.Width)
        $preview = [Drawing.Bitmap]::new(640, $height)
        try {
            $graphics = [Drawing.Graphics]::FromImage($preview)
            try {
                $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
                $graphics.DrawImage($original, 0, 0, 640, $height)
            } finally { $graphics.Dispose() }
            $preview.Save((Join-Path $target "$index.jpg"), [Drawing.Imaging.ImageFormat]::Jpeg)
        } finally { $preview.Dispose() }
    } finally { $original.Dispose() }
}
