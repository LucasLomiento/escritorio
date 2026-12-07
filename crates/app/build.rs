//! No Windows: embute no executável o ícone do programa (o logo do campo, recurso 1: o do arquivo e o que o GPUI põe na
//! janela), o do logo alternativo (o home plate, recurso 2: o app o põe na janela se escolhido nas Configurações, ver
//! `marca`) e o nome e a versão (o que o Explorador e o Gerenciador de Tarefas mostram). Nos outros sistemas não faz
//! nada.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let pasta = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let icone = pasta.join("assets").join("brand").join("escritorio.ico");
    println!("cargo:rerun-if-changed={}", icone.display());
    let homeplate = pasta.join("assets").join("brand").join("homeplate.ico");
    println!("cargo:rerun-if-changed={}", homeplate.display());

    let versao = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let numeros: Vec<u16> = versao.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let (a, b, c) = (numeros.first().copied().unwrap_or(0), numeros.get(1).copied().unwrap_or(0), numeros.get(2).copied().unwrap_or(0));
    let caminho = icone.to_string_lossy().replace('\\', "\\\\");
    let caminho_homeplate = homeplate.to_string_lossy().replace('\\', "\\\\");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{caminho}"
2 ICON "{caminho_homeplate}"

1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041604B0"
    BEGIN
      VALUE "CompanyName", "Bullpen"
      VALUE "FileDescription", "Bullpen"
      VALUE "FileVersion", "{versao}"
      VALUE "InternalName", "escritorio-rs"
      VALUE "OriginalFilename", "escritorio-rs.exe"
      VALUE "ProductName", "Bullpen"
      VALUE "ProductVersion", "{versao}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0416, 1200
  END
END
"#
    );
    let saida = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("escritorio.rc");
    std::fs::write(&saida, rc).expect("gravar o .rc");
    embed_resource::compile(&saida, embed_resource::NONE).manifest_optional().expect("embutir o ícone");
}
