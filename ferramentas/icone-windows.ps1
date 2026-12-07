# Gera o ícone do programa no Windows (crates/app/assets/brand/escritorio.ico) a partir do logo (icon-512.png, feito
# por ferramentas/logo.ps1). O logo é pixel art numa grade de 16x16 (cada célula, 32x32 pixels no icon-512.png): cada
# tamanho do ícone pega a cor do meio de cada célula e a desenha num quadrado de floor(t/16) pixels (vizinho mais
# próximo, sem suavização: 16, 32 e 48 saem nítidos), centralizado se t não for múltiplo de 16 (o 24 vai com a grade
# em 16 px e margem de 4). Cada tamanho vai como PNG dentro do .ico (Windows Vista em diante).
# Uso: pwsh ferramentas/icone-windows.ps1 [-Origem icon-512.png] [-Destino escritorio.ico] (o ferramentas/logo.ps1 já o
# chama para os dois logos; os nomes são de arquivos em crates/app/assets/brand)

param(
    [string]$Origem = 'icon-512.png',
    [string]$Destino = 'escritorio.ico'
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$marca = Join-Path $PSScriptRoot '..\crates\app\assets\brand'
$bitmap = New-Object System.Drawing.Bitmap ((Resolve-Path (Join-Path $marca $Origem)).Path)
if ($bitmap.Width -ne 512 -or $bitmap.Height -ne 512) { throw "o $Origem precisa ter 512x512" }
$celula = 512 / 16
# a grade: a cor do meio de cada célula
$grade = New-Object 'System.Drawing.Color[,]' 16, 16
for ($y = 0; $y -lt 16; $y++) {
    for ($x = 0; $x -lt 16; $x++) {
        $grade[$x, $y] = $bitmap.GetPixel($x * $celula + $celula / 2, $y * $celula + $celula / 2)
    }
}
$bitmap.Dispose()

$tamanhos = 256, 128, 64, 48, 32, 24, 16

$imagens = foreach ($t in $tamanhos) {
    $escala = [math]::Floor($t / 16)
    $margem = [math]::Floor(($t - 16 * $escala) / 2)
    $bmp = New-Object System.Drawing.Bitmap $t, $t, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.Dispose()
    for ($y = 0; $y -lt 16; $y++) {
        for ($x = 0; $x -lt 16; $x++) {
            $cor = $grade[$x, $y]
            if ($cor.A -eq 0) { continue }
            for ($dy = 0; $dy -lt $escala; $dy++) {
                for ($dx = 0; $dx -lt $escala; $dx++) {
                    $bmp.SetPixel($margem + $x * $escala + $dx, $margem + $y * $escala + $dy, $cor)
                }
            }
        }
    }
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $ms.ToArray()
}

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
$arquivo = Join-Path (Resolve-Path $marca) $Destino
[System.IO.File]::WriteAllBytes($arquivo, $saida.ToArray())
"ícone gravado: $arquivo ($($saida.Length) bytes)"
