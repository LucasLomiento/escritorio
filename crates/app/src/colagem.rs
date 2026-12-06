//! Imagens coladas: o print colado num terminal (Ctrl+V) é gravado em `<dados>/colagens/print-AAAAMMDD-HHMMSS.png` e
//! o caminho vai colado (o Claude Code anexa a imagem pelo caminho); os de mais de 7 dias são apagados ao gravar um novo.
//! A IDE cola a imagem como arquivo (`image.png`) e usa daqui o formato e o nome livre.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Quanto tempo um print colado fica em `colagens/`.
const VIDA_DAS_COLAGENS: Duration = Duration::from_secs(7 * 24 * 3600);

/// A pasta dos prints colados nos terminais (`$XDG_DATA_HOME/escritorio-rs/colagens`).
pub fn pasta_das_colagens() -> PathBuf {
    nucleo::Config::padrao().dados.join("colagens")
}

/// A extensão e os bytes para gravar a imagem: PNG, JPEG, GIF, WebP e SVG como vieram; o resto (o bitmap do Windows,
/// TIFF) vira PNG.
pub fn para_gravar(img: &gpui::Image) -> Result<(&'static str, Cow<'_, [u8]>), String> {
    let ext = match img.format {
        gpui::ImageFormat::Png => "png",
        gpui::ImageFormat::Jpeg => "jpg",
        gpui::ImageFormat::Gif => "gif",
        gpui::ImageFormat::Webp => "webp",
        gpui::ImageFormat::Svg => "svg",
        _ => return em_png(&img.bytes).map(|b| ("png", Cow::Owned(b))),
    };
    Ok((ext, Cow::Borrowed(&img.bytes)))
}

/// Converte para PNG. O bitmap da área de transferência do Windows às vezes vem com o alfa todo zerado (32 bits sem
/// transparência): aí a imagem é opaca, senão sairia invisível.
fn em_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(bytes).map_err(|e| trf!("imagem que não deu para ler: {e}", e))?;
    let img = if img.color().has_alpha() {
        let mut rgba = img.to_rgba8();
        if rgba.pixels().all(|p| p.0[3] == 0) {
            rgba.pixels_mut().for_each(|p| p.0[3] = 255);
        }
        image::DynamicImage::ImageRgba8(rgba)
    } else {
        img
    };
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out)
}

/// O primeiro nome que não existe, como o VS Code: `corpo.ext`, `corpo-1.ext`, `corpo-2.ext`… (`ext` vazia: sem ponto).
pub fn nome_livre(existe: impl Fn(&str) -> bool, corpo: &str, ext: &str) -> String {
    let nome = |s: &str| if ext.is_empty() { s.to_string() } else { format!("{s}.{ext}") };
    let primeiro = nome(corpo);
    if !existe(&primeiro) {
        return primeiro;
    }
    (1u32..).map(|n| nome(&format!("{corpo}-{n}"))).find(|n| !existe(n)).unwrap_or(primeiro)
}

/// O nome separado da extensão (`a.tar.gz` → `a.tar`, `gz`; `.bashrc` e `Makefile` ficam sem extensão).
pub fn corpo_e_extensao(nome: &str) -> (&str, &str) {
    match nome.rfind('.') {
        Some(i) if i > 0 => (&nome[..i], &nome[i + 1..]),
        _ => (nome, ""),
    }
}

/// Apaga os arquivos da pasta modificados há mais de `idade`. Devolve quantos apagou.
pub fn limpar_antigas(pasta: &Path, idade: Duration, agora: SystemTime) -> usize {
    let Ok(ler) = std::fs::read_dir(pasta) else { return 0 };
    let mut n = 0;
    for e in ler.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let velho = m.modified().ok().and_then(|t| agora.duration_since(t).ok()).is_some_and(|d| d > idade);
        if m.is_file() && velho && std::fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// Grava o print em `pasta/print-<carimbo>.<ext>` (com `-1`, `-2`… se já houver um do mesmo segundo), depois de
/// apagar os antigos. Devolve o caminho.
pub fn gravar_print(pasta: &Path, img: &gpui::Image, carimbo: &str, agora: SystemTime) -> Result<PathBuf, String> {
    let (ext, bytes) = para_gravar(img)?;
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    limpar_antigas(pasta, VIDA_DAS_COLAGENS, agora);
    let nome = nome_livre(|n| pasta.join(n).symlink_metadata().is_ok(), &format!("print-{carimbo}"), ext);
    let destino = pasta.join(nome);
    use std::io::Write;
    std::fs::OpenOptions::new().write(true).create_new(true).open(&destino).and_then(|mut f| f.write_all(&bytes)).map_err(|e| e.to_string())?;
    Ok(destino)
}

/// O que os terminais do app fazem com o print colado: grava em `<dados>/colagens` e devolve o caminho.
pub fn gravar_do_terminal(img: &gpui::Image) -> Option<PathBuf> {
    let carimbo = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    match gravar_print(&pasta_das_colagens(), img, &carimbo, SystemTime::now()) {
        Ok(p) => Some(p),
        Err(e) => {
            log::warn!("colar imagem no terminal: {e}");
            None
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta_de_teste(nome: &str) -> PathBuf {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/colagem").join(nome);
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn o_nome_livre_segue_o_vs_code() {
        let ocupados = ["image.png", "image-1.png", "notas"];
        let existe = |n: &str| ocupados.contains(&n);
        assert_eq!(nome_livre(existe, "image", "png"), "image-2.png");
        assert_eq!(nome_livre(existe, "image", "jpg"), "image.jpg");
        assert_eq!(nome_livre(existe, "notas", ""), "notas-1");
        assert_eq!(corpo_e_extensao("a.tar.gz"), ("a.tar", "gz"));
        assert_eq!(corpo_e_extensao(".bashrc"), (".bashrc", ""));
        assert_eq!(corpo_e_extensao("Makefile"), ("Makefile", ""));
    }

    #[test]
    fn apaga_so_as_colagens_antigas() {
        let p = pasta_de_teste("limpar");
        let agora = SystemTime::now();
        for (nome, dias) in [("velho.png", 8), ("quase.png", 6), ("novo.png", 0)] {
            let f = std::fs::File::create(p.join(nome)).unwrap();
            f.set_modified(agora - Duration::from_secs(dias * 24 * 3600)).unwrap();
        }
        std::fs::create_dir(p.join("pasta")).unwrap();
        assert_eq!(limpar_antigas(&p, VIDA_DAS_COLAGENS, agora), 1);
        assert!(!p.join("velho.png").exists());
        assert!(p.join("quase.png").exists() && p.join("novo.png").exists() && p.join("pasta").is_dir());
        assert_eq!(limpar_antigas(&p.join("nao-existe"), VIDA_DAS_COLAGENS, agora), 0);
    }

    #[test]
    fn grava_o_print_e_converte_o_bitmap() {
        let p = pasta_de_teste("gravar");
        let png = gpui::Image { format: gpui::ImageFormat::Png, bytes: vec![0x89, b'P', b'N', b'G'], id: 1 };
        let a = gravar_print(&p, &png, "20261205-101010", SystemTime::now()).unwrap();
        let b = gravar_print(&p, &png, "20261205-101010", SystemTime::now()).unwrap();
        assert_eq!(a, p.join("print-20261205-101010.png"));
        assert_eq!(b, p.join("print-20261205-101010-1.png"));
        assert_eq!(std::fs::read(&a).unwrap(), png.bytes);
        // um BMP de 2×1 em 32 bits com o alfa zerado, como o do Windows: vira PNG opaco
        let mut bmp = Vec::new();
        let rgba = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 0, 0, 0, 255, 0]).unwrap();
        image::DynamicImage::ImageRgba8(rgba).write_to(&mut std::io::Cursor::new(&mut bmp), image::ImageFormat::Bmp).unwrap();
        let img = gpui::Image { format: gpui::ImageFormat::Bmp, bytes: bmp, id: 2 };
        let (ext, bytes) = para_gravar(&img).unwrap();
        assert_eq!(ext, "png");
        let lida = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap().to_rgba8();
        assert_eq!(lida.as_raw(), &vec![255, 0, 0, 255, 0, 0, 255, 255]);
        assert!(para_gravar(&gpui::Image { format: gpui::ImageFormat::Bmp, bytes: vec![1, 2], id: 3 }).is_err());
    }
}
