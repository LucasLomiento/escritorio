# Gera o instalador do Escritório para Windows: target\pacote\Escritorio-<versão>-setup.exe (+ .sha256).
#
#   powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1               compila e gera o instalador
#   powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1 -SemCompilar  usa o executável já compilado
#
# Precisa do Rust (com as ferramentas de build do Visual Studio) e do Inno Setup 6
# (winget install --id JRSoftware.InnoSetup -e). O ISCC é procurado em $env:ISCC, no PATH e na pasta do Inno Setup.
# A versão vem do Cargo.toml do crate do app (escritorio). O programa sai com o runtime do C embutido (crt-static):
# o executável não depende do vcruntime140.dll, que nem todo Windows tem.

param(
    [switch]$SemCompilar,
    # tarefas em paralelo do cargo (0 = o padrão dele)
    [int]$Jobs = 0
)

$ErrorActionPreference = 'Stop'
$raiz = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$alvo = 'x86_64-pc-windows-msvc'

function Sair([string]$mensagem) {
    Write-Host "erro: $mensagem" -ForegroundColor Red
    exit 1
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
$exe = Join-Path $meta.target_directory "$alvo\release\escritorio-rs.exe"
$saida = Join-Path $meta.target_directory 'pacote'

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
    Write-Host "Compilando o Escritório $versao (release)…"
    # com --target, o crt-static vale só para o programa (não para os build scripts)
    $antes = $env:RUSTFLAGS
    $env:RUSTFLAGS = (@($antes, '-C target-feature=+crt-static') | Where-Object { $_ }) -join ' '
    try {
        $argumentos = @('build', '--release', '--locked', '-p', 'escritorio', '--target', $alvo, '--manifest-path', (Join-Path $raiz 'Cargo.toml'))
        if ($Jobs -gt 0) { $argumentos += @('-j', "$Jobs") }
        & cargo @argumentos
        if ($LASTEXITCODE -ne 0) { Sair 'a compilação falhou' }
    } finally {
        $env:RUSTFLAGS = $antes
    }
}
if (-not (Test-Path $exe)) { Sair "não achei $exe (compile sem -SemCompilar)" }

# --- instalador -----------------------------------------------------------------------------------------------------
New-Item -ItemType Directory -Force $saida | Out-Null
Write-Host "Gerando o instalador com $iscc…"
& $iscc /Qp "/DVersao=$versao" "/DVersaoNumerica=$versaoNumerica" "/DExe=$exe" "/DRaiz=$raiz" "/O$saida" (Join-Path $PSScriptRoot 'escritorio.iss')
if ($LASTEXITCODE -ne 0) { Sair 'o ISCC falhou' }

$setup = Join-Path $saida "Escritorio-$versao-setup.exe"
$hash = (Get-FileHash -Algorithm SHA256 $setup).Hash.ToLower()
# no formato do sha256sum, sem BOM
[System.IO.File]::WriteAllText("$setup.sha256", "$hash  $(Split-Path -Leaf $setup)`n")
Write-Host "Pronto: $setup" -ForegroundColor Green
Write-Host "sha256: $hash"
