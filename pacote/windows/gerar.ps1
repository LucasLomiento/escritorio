# Gera o instalador do Bullpen para Windows: target\pacote\Escritorio-<versão>-setup.exe (+ .sha256). Fica só o
# instalador mais novo: os das outras versões (e os .sha256 deles) são apagados depois que o novo sai.
#
#   powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1               compila e gera o instalador
#   powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1 -SemCompilar  usa o executável já compilado
#   powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1 -SubirVersao patch
#       sobe a versão (patch, minor ou major) em [workspace.package] do Cargo.toml antes de compilar: o app instalado
#       só oferece o instalador novo (Configurações > Atualizações, olhando o target\pacote) se a versão for maior
#   powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1 -Distribuicao
#       compila com o perfil distribuicao (LTO completo) em vez do release: o executável sai uns 4% menor, mas cada
#       compilação leva ~6 a 9 min em vez de ~1 (para um instalador que vai ser distribuído; no dia a dia, o release)
#
# Precisa do Rust (com as ferramentas de build do Visual Studio) e do Inno Setup 6
# (winget install --id JRSoftware.InnoSetup -e). O ISCC é procurado em $env:ISCC, no PATH e na pasta do Inno Setup.
# A versão vem do crate do app (escritorio), que a herda de [workspace.package] no Cargo.toml da raiz. O programa sai
# com o runtime do C embutido (crt-static): o executável não depende do vcruntime140.dll, que nem todo Windows tem. O
# perfil distribuicao (no Cargo.toml da raiz, com -Distribuicao) é o release com LTO completo numa unidade de código só.

param(
    [switch]$SemCompilar,
    # o perfil distribuicao (executável ~4% menor, compilação bem mais lenta) em vez do release
    [switch]$Distribuicao,
    # sobe a versão do workspace antes de compilar (o Cargo.lock acompanha no build)
    [ValidateSet('patch', 'minor', 'major')]
    [string]$SubirVersao,
    # tarefas em paralelo do cargo (0 = o padrão dele)
    [int]$Jobs = 0
)

$ErrorActionPreference = 'Stop'
$raiz = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$alvo = 'x86_64-pc-windows-msvc'
$perfil = if ($Distribuicao) { 'distribuicao' } else { 'release' }

function Sair([string]$mensagem) {
    Write-Host "erro: $mensagem" -ForegroundColor Red
    exit 1
}

# --- subir a versão -------------------------------------------------------------------------------------------------
if ($SubirVersao) {
    if ($SemCompilar) { Sair '-SubirVersao precisa compilar: o executável já compilado tem a versão antiga (tire o -SemCompilar)' }
    $toml = Join-Path $raiz 'Cargo.toml'
    $texto = [System.IO.File]::ReadAllText($toml)
    # o version = "x.y.z" da seção [workspace.package] (antes da seção seguinte)
    $re = [regex]'(?m)(^\[workspace\.package\][^\[]*?^version\s*=\s*")(\d+)\.(\d+)\.(\d+)(")'
    $m = $re.Match($texto)
    if (-not $m.Success) { Sair 'não achei version = "x.y.z" em [workspace.package] do Cargo.toml da raiz' }
    $v = @([int]$m.Groups[2].Value, [int]$m.Groups[3].Value, [int]$m.Groups[4].Value)
    $antiga = $v -join '.'
    switch ($SubirVersao) {
        'major' { $v = @(($v[0] + 1), 0, 0) }
        'minor' { $v = @($v[0], ($v[1] + 1), 0) }
        'patch' { $v = @($v[0], $v[1], ($v[2] + 1)) }
    }
    $nova = $v -join '.'
    $texto = $texto.Substring(0, $m.Index) + $m.Groups[1].Value + $nova + $m.Groups[5].Value + $texto.Substring($m.Index + $m.Length)
    [System.IO.File]::WriteAllText($toml, $texto, (New-Object System.Text.UTF8Encoding $false))
    Write-Host "Versão: $antiga -> $nova (Cargo.toml; o Cargo.lock acompanha na compilação)"
}

# --- versão e pastas, pelo cargo ------------------------------------------------------------------------------------
$meta = & cargo metadata --no-deps --format-version 1 --manifest-path (Join-Path $raiz 'Cargo.toml') | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { Sair 'o cargo metadata falhou (o Rust está instalado?)' }
$pacote = $meta.packages | Where-Object { $_.name -eq 'escritorio' } | Select-Object -First 1
if (-not $pacote) { Sair 'não achei o crate escritorio no workspace' }
$versao = $pacote.version
# a versão do arquivo do Windows só aceita números: 0.1.2-beta.1 vira 0.1.2.0
$numeros = @((($versao -split '[-+]')[0] -split '\.') | ForEach-Object { [int]$_ })
while ($numeros.Count -lt 4) { $numeros += 0 }
$versaoNumerica = ($numeros[0..3] -join '.')
$exe = Join-Path $meta.target_directory "$alvo\$perfil\escritorio-rs.exe"
# o servidor MCP das outras IAs (crates/ponte-ias), que vai ao lado do programa
$exeIas = Join-Path $meta.target_directory "$alvo\$perfil\escritorio-ias.exe"
$saida = Join-Path $meta.target_directory 'pacote'
if (-not $SubirVersao -and (Test-Path (Join-Path $saida "Escritorio-$versao-setup.exe"))) {
    Write-Host ("aviso: já existe um instalador da versão $versao em $saida. Se o app instalado já é a $versao, ele não " +
        "vai ver este como atualização (só oferece versão maior). Para o app avisar: -SubirVersao patch.") -ForegroundColor Yellow
}

# --- ISCC -----------------------------------------------------------------------------------------------------------
function Get-Iscc {
    if ($env:ISCC -and (Test-Path $env:ISCC)) { return $env:ISCC }
    $cmd = Get-Command iscc.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $chaves = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1',
              'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1',
              'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1'
    foreach ($c in $chaves) {
        $local = (Get-ItemProperty $c -ErrorAction SilentlyContinue).InstallLocation
        if ($local -and (Test-Path (Join-Path $local 'ISCC.exe'))) { return (Join-Path $local 'ISCC.exe') }
    }
    $pastas = "$env:LOCALAPPDATA\Programs\Inno Setup 6", "${env:ProgramFiles(x86)}\Inno Setup 6", "$env:ProgramFiles\Inno Setup 6"
    foreach ($p in $pastas) {
        if ($p -and (Test-Path (Join-Path $p 'ISCC.exe'))) { return (Join-Path $p 'ISCC.exe') }
    }
    return $null
}
$iscc = Get-Iscc
if (-not $iscc) { Sair 'não achei o Inno Setup 6 (ISCC.exe). Instale com: winget install --id JRSoftware.InnoSetup -e' }

# --- compilar -------------------------------------------------------------------------------------------------------
if (-not $SemCompilar) {
    Write-Host "Compilando o Bullpen $versao (perfil $perfil)…"
    # com --target, o crt-static vale só para o programa (não para os build scripts)
    $antes = $env:RUSTFLAGS
    $env:RUSTFLAGS = (@($antes, '-C target-feature=+crt-static') | Where-Object { $_ }) -join ' '
    try {
        $argumentos = @('build', '--profile', $perfil, '-p', 'escritorio', '-p', 'ponte-ias', '--target', $alvo, '--manifest-path', (Join-Path $raiz 'Cargo.toml'))
        # com a versão nova, o Cargo.lock muda junto (a versão dos crates do workspace): sem --locked só nesse caso
        if (-not $SubirVersao) { $argumentos += '--locked' }
        if ($Jobs -gt 0) { $argumentos += @('-j', "$Jobs") }
        & cargo @argumentos
        if ($LASTEXITCODE -ne 0) { Sair 'a compilação falhou' }
    } finally {
        $env:RUSTFLAGS = $antes
    }
}
if (-not (Test-Path $exe)) { Sair "não achei $exe (compile sem -SemCompilar)" }
if (-not (Test-Path $exeIas)) { Sair "não achei $exeIas (compile sem -SemCompilar)" }

# --- instalador -----------------------------------------------------------------------------------------------------
New-Item -ItemType Directory -Force $saida | Out-Null
Write-Host "Gerando o instalador com $iscc…"
& $iscc /Qp "/DVersao=$versao" "/DVersaoNumerica=$versaoNumerica" "/DExe=$exe" "/DExeIas=$exeIas" "/DRaiz=$raiz" "/O$saida" (Join-Path $PSScriptRoot 'escritorio.iss')
if ($LASTEXITCODE -ne 0) { Sair 'o ISCC falhou' }

$setup = Join-Path $saida "Escritorio-$versao-setup.exe"
$hash = (Get-FileHash -Algorithm SHA256 $setup).Hash.ToLower()
# no formato do sha256sum, sem BOM
[System.IO.File]::WriteAllText("$setup.sha256", "$hash  $(Split-Path -Leaf $setup)`n")
Write-Host "Pronto: $setup" -ForegroundColor Green
Write-Host "sha256: $hash"

# só o mais novo fica: os instaladores das outras versões saem (só os deste script, pelo nome)
$antigos = Get-ChildItem $saida -File | Where-Object { $_.Name -match '^Escritorio-.+-setup\.exe(\.sha256)?$' -and $_.Name -ne (Split-Path -Leaf $setup) -and $_.Name -ne "$(Split-Path -Leaf $setup).sha256" }
foreach ($a in $antigos) { Remove-Item -LiteralPath $a.FullName -Force }
if ($antigos) { Write-Host "Apagados os instaladores antigos: $(($antigos | ForEach-Object Name) -join ', ')" }
