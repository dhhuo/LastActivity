# 把一张 1024 的 PNG 转成多尺寸 .ico（16/24/32/48/64/128 用 32bpp DIB，256 用 PNG 帧）
param(
    [Parameter(Mandatory = $true)][string]$Source,
    [Parameter(Mandatory = $true)][string]$Target
)
Add-Type -AssemblyName System.Drawing

$img = [System.Drawing.Image]::FromFile((Resolve-Path $Source))
$small = @(16, 24, 32, 48, 64, 128)

function ConvertTo-DibFrame {
    param([System.Drawing.Bitmap]$Bitmap)
    $size = $Bitmap.Width
    $rect = New-Object System.Drawing.Rectangle(0, 0, $size, $size)
    $data = $Bitmap.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $stride = $data.Stride
    $buf = New-Object byte[] ($stride * $size)
    [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $buf, 0, $buf.Length)
    $Bitmap.UnlockBits($data)

    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    # BITMAPINFOHEADER
    $bw.Write([int]40)
    $bw.Write([int]$size)
    $bw.Write([int]($size * 2))
    $bw.Write([int16]1)
    $bw.Write([int16]32)
    $bw.Write([int]0)
    $bw.Write([int]($size * $size * 4))
    $bw.Write([int]0); $bw.Write([int]0); $bw.Write([int]0); $bw.Write([int]0)
    # XOR 位图：自下而上
    for ($y = $size - 1; $y -ge 0; $y--) {
        $bw.Write($buf, $y * $stride, $size * 4)
    }
    # AND 掩码：全 0（不透明），每行按 4 字节对齐
    $maskRow = [math]::Ceiling($size / 8.0)
    $pad = (4 - ($maskRow % 4)) % 4
    $zeros = New-Object byte[] ([int]$maskRow + $pad)
    for ($y = 0; $y -lt $size; $y++) { $bw.Write($zeros) }
    $bw.Flush()
    return ,$ms.ToArray()
}

$frames = @()
foreach ($size in $small) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.DrawImage($img, 0, 0, $size, $size)
    $g.Dispose()
    $frames += [pscustomobject]@{ Size = $size; Bytes = [byte[]](ConvertTo-DibFrame -Bitmap $bmp) }
    $bmp.Dispose()
}

# 256 用 PNG 帧（体积小、Vista 以上原生支持）
$bmp256 = New-Object System.Drawing.Bitmap(256, 256, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp256)
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g.Clear([System.Drawing.Color]::Transparent)
$g.DrawImage($img, 0, 0, 256, 256)
$g.Dispose()
$pngMs = New-Object System.IO.MemoryStream
$bmp256.Save($pngMs, [System.Drawing.Imaging.ImageFormat]::Png)
$frames += [pscustomobject]@{ Size = 256; Bytes = $pngMs.ToArray() }
$bmp256.Dispose(); $pngMs.Dispose(); $img.Dispose()

$out = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($out)
$bw.Write([int16]0); $bw.Write([int16]1); $bw.Write([int16]$frames.Count)
$offset = 6 + 16 * $frames.Count
foreach ($frame in $frames) {
    $dim = if ($frame.Size -ge 256) { 0 } else { $frame.Size }
    $bw.Write([byte]$dim); $bw.Write([byte]$dim)
    $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([int16]1); $bw.Write([int16]32)
    $bw.Write([int]$frame.Bytes.Length)
    $bw.Write([int]$offset)
    $offset += $frame.Bytes.Length
}
foreach ($frame in $frames) { $bw.Write([byte[]]$frame.Bytes) }
$bw.Flush()
[System.IO.File]::WriteAllBytes((Join-Path (Get-Location) $Target), $out.ToArray())
$bw.Dispose(); $out.Dispose()

$check = New-Object System.Drawing.Icon((Resolve-Path $Target).Path)
"ICO ok: {0} bytes, default {1}x{2}" -f (Get-Item $Target).Length, $check.Width, $check.Height
$check.Dispose()
