Add-Type -AssemblyName System.Drawing

function New-RoundedPath([float]$x, [float]$y, [float]$width, [float]$height, [float]$radius) {
    $path     = New-Object System.Drawing.Drawing2D.GraphicsPath
    $diameter = $radius * 2
    $path.AddArc($x, $y, $diameter, $diameter, 180, 90)
    $path.AddArc($x + $width - $diameter, $y, $diameter, $diameter, 270, 90)
    $path.AddArc($x + $width - $diameter, $y + $height - $diameter, $diameter, $diameter, 0, 90)
    $path.AddArc($x, $y + $height - $diameter, $diameter, $diameter, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-IconPng([int]$size) {
    $bitmap   = New-Object System.Drawing.Bitmap $size, $size
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.SmoothingMode   = 'AntiAlias'
    $graphics.PixelOffsetMode = 'HighQuality'
    $graphics.Clear([System.Drawing.Color]::Transparent)

    $background = [System.Drawing.ColorTranslator]::FromHtml('#1F2433')
    $key        = [System.Drawing.Color]::White
    $accent     = [System.Drawing.ColorTranslator]::FromHtml('#8DB4FF')
    $graphics.FillPath((New-Object System.Drawing.SolidBrush $background), (New-RoundedPath 0 0 $size $size ($size * 0.22)))

    $padding  = [Math]::Max(2, [Math]::Round($size * 0.17))
    $gap      = [Math]::Max(1, [Math]::Round($size * 0.065))
    $keySize  = [Math]::Floor(($size - $padding * 2 - $gap * 2) / 3)
    $offset   = [Math]::Floor(($size - ($keySize * 3 + $gap * 2)) / 2)
    $radius   = [Math]::Max(0.5, $keySize * 0.28)

    for ($index = 0; $index -lt 9; $index ++) {
        $x     = $offset + ($index % 3) * ($keySize + $gap)
        $y     = $offset + [Math]::Floor($index / 3) * ($keySize + $gap)
        $color = if ($index -eq 8) { $accent } else { $key }
        $graphics.FillPath((New-Object System.Drawing.SolidBrush $color), (New-RoundedPath $x $y $keySize $keySize $radius))
    }

    $stream = New-Object System.IO.MemoryStream
    $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose()
    $bitmap.Dispose()
    return ,$stream.ToArray()
}

$sizes  = @(16, 20, 24, 32, 40, 48, 64, 256)
$images = $sizes | ForEach-Object { ,(New-IconPng $_) }
$output = New-Object System.IO.MemoryStream
$writer = New-Object System.IO.BinaryWriter $output
$writer.Write([uint16]0)
$writer.Write([uint16]1)
$writer.Write([uint16]$sizes.Count)
$dataOffset = 6 + 16 * $sizes.Count

for ($index = 0; $index -lt $sizes.Count; $index ++) {
    $dimension = if ($sizes[$index] -ge 256) { 0 } else { $sizes[$index] }
    $writer.Write([byte]$dimension)
    $writer.Write([byte]$dimension)
    $writer.Write([byte]0)
    $writer.Write([byte]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)
    $writer.Write([uint32]$images[$index].Length)
    $writer.Write([uint32]$dataOffset)
    $dataOffset += $images[$index].Length
}

foreach ($image in $images) {
    $writer.Write([byte[]]$image)
}

$writer.Flush()
[IO.File]::WriteAllBytes((Join-Path $PSScriptRoot 'icon.ico'), $output.ToArray())
