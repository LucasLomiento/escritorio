# Gera os logos do Bullpen (pixel art numa grade de 16x16) em crates/app/assets/brand/, ampliados por vizinho mais
# próximo, com fundo transparente:
#   - o principal, o campo de beisebol: icon-512.png (32x), logo-mark.png (2x, 32 px), logo-mark@4x.png (8x, 128 px)
#     e o escritorio.ico (o ícone do executável, da janela e do instalador);
#   - o alternativo, o home plate (a base do rebatedor com o prompt >_), escolhido em Configurações > Aparência:
#     homeplate-512.png, homeplate-mark.png, homeplate-mark@4x.png e homeplate.ico.
# O .ico de cada um sai de ferramentas/icone-windows.ps1, a partir do PNG de 512 (os tamanhos pequenos desenhados
# célula a célula, nítidos). Nada é baixado nem instalado: só o System.Drawing do .NET.
# Uso: pwsh ferramentas/logo.ps1

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

# '.' = transparente
$campo = @(
    '................'
    '....gggggggg....'
    '.gggggggggggggg.'
    'gggggggggggggggg'
    'gggggggggggggggg'
    'gggggggwwggggggg'
    'ggggggddddgggggg'
    'gggggddhhddggggg'
    '.gggddhhhhddggg.'
    '..gwwhhddhhwwg..'
    '...wwhhddhhww...'
    '....ddhhhhdd....'
    '.....ddhhdd.....'
    '......dddd......'
    '.......ww.......'
    '................'
)
$coresCampo = @{
    'g' = '#3C8048'  # gramado
    'h' = '#5AA65E'  # grama do infield
    'd' = '#C08350'  # terra
    'w' = '#F4EFE6'  # bases
}

# o home plate com o >_ do terminal (uma linha acima do desenho original, para ficar no meio na vertical)
$homeplate = @(
    '................'
    '.kkkkkkkkkkkkkk.'
    '.kwwwwwwwwwwwwk.'
    '.kwwwwwwwwwwwwk.'
    '.kwwgwwwwwwwwwk.'
    '.kwwwgwwwwwwwwk.'
    '.kwwwwgwwwwwwwk.'
    '.kwwwgwwwwwwwwk.'
    '.kwwgwwwggggwwk.'
    '..kwwwwwwwwwwk..'
    '...kwwwwwwwwk...'
    '....kwwwwwwk....'
    '.....kwwwwk.....'
    '......kwwk......'
    '.......kk.......'
    '................'
)
$coresHomeplate = @{
    'k' = '#0B0B0D'  # contorno
    'w' = '#F4EFE6'  # a base
    'g' = '#2E9E57'  # o prompt
}

# Desenha a grade em t x t pixels: cada célula vira um quadrado de floor(t/16) pixels, centralizado se t não for
# múltiplo de 16.
function Desenhar-Logo($grade, $cores, [int]$t) {
    $escala = [math]::Floor($t / 16)
    if ($escala -lt 1) { throw "tamanho $t menor que a grade (16)" }
    $margem = [math]::Floor(($t - 16 * $escala) / 2)
    $bmp = New-Object System.Drawing.Bitmap $t, $t, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.Dispose()
    for ($y = 0; $y -lt 16; $y++) {
        for ($x = 0; $x -lt 16; $x++) {
            $c = [string]$grade[$y][$x]
            if ($c -eq '.') { continue }
            $cor = [System.Drawing.ColorTranslator]::FromHtml($cores[$c])
            for ($dy = 0; $dy -lt $escala; $dy++) {
                for ($dx = 0; $dx -lt $escala; $dx++) {
                    $bmp.SetPixel($margem + $x * $escala + $dx, $margem + $y * $escala + $dy, $cor)
                }
            }
        }
    }
    , $bmp
}

$marca = Resolve-Path (Join-Path $PSScriptRoot '../crates/app/assets/brand')
$logos = @(
    @{ Grade = $campo; Cores = $coresCampo; Png = 'icon-512.png', 'logo-mark.png', 'logo-mark@4x.png'; Ico = 'escritorio.ico' }
    @{ Grade = $homeplate; Cores = $coresHomeplate; Png = 'homeplate-512.png', 'homeplate-mark.png', 'homeplate-mark@4x.png'; Ico = 'homeplate.ico' }
)
foreach ($logo in $logos) {
    foreach ($linha in $logo.Grade) {
        if ($linha.Length -ne 16) { throw "linha da grade sem 16 colunas: '$linha'" }
        foreach ($c in $linha.ToCharArray()) {
            if ($c -ne '.' -and -not $logo.Cores.ContainsKey([string]$c)) { throw "cor sem definição: '$c'" }
        }
    }
    if ($logo.Grade.Count -ne 16) { throw 'a grade precisa de 16 linhas' }
    $tamanhos = 512, 32, 128
    for ($i = 0; $i -lt 3; $i++) {
        $bmp = Desenhar-Logo $logo.Grade $logo.Cores $tamanhos[$i]
        $destino = Join-Path $marca $logo.Png[$i]
        $bmp.Save($destino, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        "logo gravado: $destino ($($tamanhos[$i]) px)"
    }
    # o .ico do Windows, com os tamanhos pequenos desenhados direto da grade (nítidos, sem redução)
    & (Join-Path $PSScriptRoot 'icone-windows.ps1') -Origem $logo.Png[0] -Destino $logo.Ico
}
