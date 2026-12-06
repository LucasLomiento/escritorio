//! O que um Ctrl+V cola no terminal, pela ordem: arquivos e pastas copiados (no Gerenciador de Arquivos, no
//! Explorador) viram os caminhos citados; texto vai como está; uma imagem sozinha (um print) o dono grava num arquivo e
//! o caminho dele é colado. O Claude Code anexa a imagem (e lê os outros arquivos) pelo caminho, como ao soltar.

use gpui::{ClipboardEntry, ClipboardItem, Image};
use std::path::PathBuf;

/// O que a área de transferência tem para colar.
#[derive(Debug)]
pub enum Colagem {
    /// Arquivos e pastas copiados (o `CF_HDROP` do Explorador, ou texto só com `file://`).
    Caminhos(Vec<PathBuf>),
    Texto(String),
    /// Só uma imagem (sem texto): um print, uma imagem copiada do navegador.
    Imagem(Image),
    Nada,
}

/// Arquivos ganham do texto (o Explorador às vezes põe os dois) e o texto ganha da imagem (o Word põe os dois).
pub fn o_que_colar(item: &ClipboardItem) -> Colagem {
    let caminhos: Vec<PathBuf> = item
        .entries
        .iter()
        .filter_map(|e| match e {
            ClipboardEntry::ExternalPaths(p) => Some(p.paths().iter().cloned()),
            _ => None,
        })
        .flatten()
        .collect();
    if !caminhos.is_empty() {
        return Colagem::Caminhos(caminhos);
    }
    let texto: String = item
        .entries
        .iter()
        .filter_map(|e| match e {
            ClipboardEntry::String(s) => Some(s.text().as_str()),
            _ => None,
        })
        .collect();
    if !texto.is_empty() {
        return match caminhos_de_uris(&texto) {
            Some(c) => Colagem::Caminhos(c),
            None => Colagem::Texto(texto),
        };
    }
    item.entries
        .iter()
        .find_map(|e| match e {
            ClipboardEntry::Image(i) => Some(Colagem::Imagem(i.clone())),
            _ => None,
        })
        .unwrap_or(Colagem::Nada)
}

/// O caminho como um shell o leria: entre aspas quando tem espaço ou caractere especial. No Windows, aspas duplas (o
/// Prompt de Comando não conhece as simples, e nenhum caminho do Windows tem `"`); nos outros, simples. O Claude Code
/// tira as aspas de fora antes de procurar a imagem.
pub fn citar_caminho(p: &str) -> String {
    if !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || "/._-+@:,%=~".contains(c)) {
        p.to_string()
    } else if cfg!(windows) {
        format!("\"{p}\"")
    } else {
        format!("'{}'", p.replace('\'', "'\\''"))
    }
}

/// Os caminhos citados, separados por espaço, com um espaço no fim (para seguir escrevendo).
pub fn texto_dos_caminhos(caminhos: &[PathBuf]) -> String {
    let v: Vec<String> = caminhos.iter().map(|p| citar_caminho(&p.to_string_lossy())).collect();
    format!("{} ", v.join(" "))
}

/// Texto que é só uma lista de `file://` (uma por linha, como o `text/uri-list`): os caminhos. None se alguma linha não
/// for um `file://` local.
pub fn caminhos_de_uris(texto: &str) -> Option<Vec<PathBuf>> {
    let mut v = Vec::new();
    for l in texto.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let resto = l.strip_prefix("file://")?;
        // file:///x (sem host) ou file://localhost/x
        let resto = resto.strip_prefix("localhost").unwrap_or(resto);
        if !resto.starts_with('/') {
            return None;
        }
        let caminho = decodificar(resto)?;
        // file:///C:/pasta → C:\pasta
        let b = caminho.as_bytes();
        let caminho = if b.len() >= 3 && b[2] == b':' && b[1].is_ascii_alphabetic() { caminho[1..].replace('/', "\\") } else { caminho };
        v.push(PathBuf::from(caminho));
    }
    (!v.is_empty()).then_some(v)
}

/// Desfaz o `%XX` de uma URI (o resultado tem que ser UTF-8).
fn decodificar(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod testes {
    use super::*;
    use gpui::{ClipboardString, ExternalPaths, ImageFormat};

    fn imagem() -> ClipboardEntry {
        ClipboardEntry::Image(Image { format: ImageFormat::Png, bytes: vec![1, 2, 3], id: 7 })
    }

    fn texto(s: &str) -> ClipboardEntry {
        ClipboardEntry::String(ClipboardString::new(s.into()))
    }

    #[test]
    fn arquivos_depois_texto_depois_imagem() {
        let arquivos = ClipboardEntry::ExternalPaths(ExternalPaths(vec![PathBuf::from("/a/b.pdf")].into()));
        let c = o_que_colar(&ClipboardItem { entries: vec![texto("b.pdf"), arquivos, imagem()] });
        assert!(matches!(c, Colagem::Caminhos(v) if v == vec![PathBuf::from("/a/b.pdf")]));
        let c = o_que_colar(&ClipboardItem { entries: vec![imagem(), texto("do Word")] });
        assert!(matches!(c, Colagem::Texto(t) if t == "do Word"));
        let c = o_que_colar(&ClipboardItem { entries: vec![imagem()] });
        assert!(matches!(c, Colagem::Imagem(i) if i.bytes == vec![1, 2, 3]));
        assert!(matches!(o_que_colar(&ClipboardItem { entries: vec![] }), Colagem::Nada));
    }

    #[test]
    fn lista_de_uris_vira_caminhos() {
        let c = o_que_colar(&ClipboardItem { entries: vec![texto("file:///home/a/meu%20print.png\r\nfile:///home/a/ano%C3%A7%C3%A3o.md\r\n")] });
        assert!(matches!(c, Colagem::Caminhos(v) if v == vec![PathBuf::from("/home/a/meu print.png"), PathBuf::from("/home/a/anoção.md")]));
        assert_eq!(caminhos_de_uris("file:///C:/Users/a/x%20y.png"), Some(vec![PathBuf::from(r"C:\Users\a\x y.png")]));
        assert_eq!(caminhos_de_uris("file://localhost/tmp/a"), Some(vec![PathBuf::from("/tmp/a")]));
        // texto comum, com um file:// no meio, ou de outra máquina: fica texto
        assert_eq!(caminhos_de_uris("veja file:///tmp/a"), None);
        assert_eq!(caminhos_de_uris("file:///tmp/a\nmais texto"), None);
        assert_eq!(caminhos_de_uris("file://servidor/tmp/a"), None);
        assert_eq!(caminhos_de_uris("file:///tmp/%ZZ"), None);
    }

    #[test]
    fn cita_os_caminhos() {
        assert_eq!(citar_caminho("/tmp/a.png"), "/tmp/a.png");
        if cfg!(windows) {
            assert_eq!(citar_caminho(r"C:\Users\joão\Meus prints\a.png"), r#""C:\Users\joão\Meus prints\a.png""#);
        } else {
            assert_eq!(citar_caminho("/tmp/meu print.png"), "'/tmp/meu print.png'");
            assert_eq!(citar_caminho("/tmp/d'água.png"), r"'/tmp/d'\''água.png'");
        }
        assert_eq!(texto_dos_caminhos(&[PathBuf::from("/a"), PathBuf::from("/b")]), "/a /b ");
    }
}
