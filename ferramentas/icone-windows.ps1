# Gera o ícone do programa no Windows (crates/app/assets/brand/escritorio.ico) a partir da logo (icon-512.png).
# A logo é pixel art numa grade de 32x32: nos tamanhos que dividem 512 sem resto, a redução pega o pixel mais próximo
# (fica nítida); nos outros, bicúbica. Cada tamanho vai como PNG dentro do .ico (Windows Vista em diante).
# Uso: pwsh ferramentas/icone-windows.ps1

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$marca = Join-Path $PSScriptRoot '..\crates\app\assets\brand'
$origem = [System.Drawing.Image]::FromFile((Resolve-Path (Join-Path $marca 'icon-512.png')))
$tamanhos = 256, 128, 64, 48, 32, 24, 16

$imagens = foreach ($t in $tamanhos) {
    $bmp = New-Object System.Drawing.Bitmap $t, $t, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    if (512 % $t -eq 0) {
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
        $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::Half
    } else {
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    }
    $g.DrawImage($origem, 0, 0, $t, $t)
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $ms.ToArray()
}
$origem.Dispose()

# ICONDIR (6 bytes) + uma ICONDIRENTRY (16 bytes) por tamanho + os PNGs
$saida = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $saida
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$tamanhos.Count)
$deslocamento = 6 + 16 * $tamanhos.Count
for ($i = 0; $i -lt $tamanhos.Count; $i++) {
    $t = $tamanhos[$i]
    $w.Write([byte]($t % 256)); $w.Write([byte]($t % 256))  # 256 se escreve 0
    $w.Write([byte]0); $w.Write([byte]0)                     # sem paleta, reservado
    $w.Write([uint16]1); $w.Write([uint16]32)                # planos, bits por pixel
    $w.Write([uint32]$imagens[$i].Length); $w.Write([uint32]$deslocamento)
    $deslocamento += $imagens[$i].Length
}
foreach ($png in $imagens) { $w.Write($png) }
$w.Flush()
$destino = Join-Path (Resolve-Path $marca) 'escritorio.ico'
[System.IO.File]::WriteAllBytes($destino, $saida.ToArray())
"ícone gravado: $destino ($($saida.Length) bytes)"
