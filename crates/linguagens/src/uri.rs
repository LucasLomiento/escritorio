//! Caminho ↔ URI `file://`. No Windows é onde dá errado: a letra da unidade (`file:///C:/…`; o VS Code e alguns
//! servidores mandam `file:///c%3A/…`), as barras invertidas, o prefixo `\\?\` que o `canonicalize` põe (e que nenhum
//! servidor entende) e os caminhos de rede (`\\servidor\pasta` ↔ `file://servidor/pasta`). As funções de texto
//! recebem o sistema como parâmetro para os testes dos dois rodarem em qualquer máquina.

use lsp_types::Uri;
use std::path::{Path, PathBuf};

/// Tira o prefixo de caminho longo do Windows (`\\?\C:\x` → `C:\x`; `\\?\UNC\srv\x` → `\\srv\x`).
pub fn sem_prefixo_longo(p: &Path) -> PathBuf {
    PathBuf::from(texto_sem_prefixo(&p.to_string_lossy()))
}

fn texto_sem_prefixo(s: &str) -> String {
    if let Some(r) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{r}");
    }
    s.strip_prefix(r"\\?\").unwrap_or(s).to_string()
}

/// O caminho como o app compara: sem `\\?\` e, no Windows, com a letra da unidade maiúscula.
pub fn normalizar(p: &Path) -> PathBuf {
    let s = texto_sem_prefixo(&p.to_string_lossy());
    PathBuf::from(if cfg!(windows) { letra_maiuscula(&s.replace('/', "\\")) } else { s })
}

fn letra_maiuscula(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        let mut o = s.to_string();
        o[..1].make_ascii_uppercase();
        return o;
    }
    s.to_string()
}

pub fn caminho_para_uri(p: &Path) -> Option<Uri> {
    uri_de_caminho(&p.to_string_lossy(), cfg!(windows))?.parse().ok()
}

pub fn uri_para_caminho(u: &Uri) -> Option<PathBuf> {
    caminho_de_uri(u.as_str(), cfg!(windows)).map(PathBuf::from)
}

/// Bytes que vão sem escape no caminho de um URI: os não reservados e a barra.
fn livre(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/')
}

fn escapar(s: &str, out: &mut String) {
    for &b in s.as_bytes() {
        if livre(b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
}

fn desescapar(s: &str) -> Option<String> {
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

/// `C:\a b\x.rs` → `file:///C:/a%20b/x.rs`; `/home/x` → `file:///home/x`. Só caminhos absolutos.
pub(crate) fn uri_de_caminho(caminho: &str, windows: bool) -> Option<String> {
    if !windows {
        if !caminho.starts_with('/') {
            return None;
        }
        let mut out = String::from("file://");
        escapar(caminho, &mut out);
        return Some(out);
    }
    let s = texto_sem_prefixo(caminho).replace('\\', "/");
    // rede: //servidor/pasta/…
    if let Some(r) = s.strip_prefix("//") {
        let (host, resto) = r.split_once('/').unwrap_or((r, ""));
        if host.is_empty() {
            return None;
        }
        let mut out = format!("file://{host}/");
        escapar(resto, &mut out);
        return Some(out);
    }
    let b = s.as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
        return None;
    }
    let letra = (b[0] as char).to_ascii_uppercase();
    let resto = &s[2..];
    let mut out = format!("file:///{letra}:");
    escapar(if resto.is_empty() { "/" } else { resto }, &mut out);
    Some(out)
}

/// O contrário: `file:///c%3A/x` → `C:\x` (no Windows); `file:///home/x` → `/home/x`. Outros esquemas: None.
pub(crate) fn caminho_de_uri(uri: &str, windows: bool) -> Option<String> {
    let resto = uri.strip_prefix("file://").or_else(|| uri.strip_prefix("FILE://"))?;
    // sem consulta nem fragmento
    let resto = resto.split(['?', '#']).next().unwrap_or("");
    let (host, caminho) = match resto.find('/') {
        Some(i) => (&resto[..i], &resto[i..]),
        None => (resto, "/"),
    };
    let caminho = desescapar(caminho)?;
    let host = if host.eq_ignore_ascii_case("localhost") { "" } else { host };
    if !windows {
        return host.is_empty().then_some(caminho);
    }
    if !host.is_empty() {
        return Some(format!(r"\\{host}{}", caminho.replace('/', "\\")));
    }
    // /C:/x → C:\x
    let b = caminho.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[2] == b':' && b[1].is_ascii_alphabetic() {
        let c = letra_maiuscula(&caminho[1..]).replace('/', "\\");
        // "C:" sozinho é a pasta atual da unidade; a raiz é "C:\"
        return Some(if c.len() == 2 { format!("{c}\\") } else { c });
    }
    Some(caminho.replace('/', "\\"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn windows_letra_e_barras() {
        assert_eq!(uri_de_caminho(r"C:\Users\gabri\a.rs", true).as_deref(), Some("file:///C:/Users/gabri/a.rs"));
        assert_eq!(uri_de_caminho(r"c:\x", true).as_deref(), Some("file:///C:/x"));
        assert_eq!(uri_de_caminho(r"C:\", true).as_deref(), Some("file:///C:/"));
        assert_eq!(uri_de_caminho(r"D:/misto\barras/x.ts", true).as_deref(), Some("file:///D:/misto/barras/x.ts"));
    }

    #[test]
    fn windows_prefixo_longo_nao_vai_para_o_servidor() {
        assert_eq!(uri_de_caminho(r"\\?\C:\writechoice\escritorio\src\main.rs", true).as_deref(), Some("file:///C:/writechoice/escritorio/src/main.rs"));
        assert_eq!(uri_de_caminho(r"\\?\UNC\srv\pasta\a.rs", true).as_deref(), Some("file://srv/pasta/a.rs"));
        assert_eq!(sem_prefixo_longo(Path::new(r"\\?\C:\x")), PathBuf::from(r"C:\x"));
    }

    #[test]
    fn windows_rede() {
        assert_eq!(uri_de_caminho(r"\\srv\pasta\a b.rs", true).as_deref(), Some("file://srv/pasta/a%20b.rs"));
        assert_eq!(caminho_de_uri("file://srv/pasta/a%20b.rs", true).as_deref(), Some(r"\\srv\pasta\a b.rs"));
    }

    #[test]
    fn windows_volta_com_dois_pontos_escapado() {
        // o jeito do VS Code (e do rust-analyzer, às vezes): letra minúscula e %3A
        assert_eq!(caminho_de_uri("file:///c%3A/Users/gabri/a.rs", true).as_deref(), Some(r"C:\Users\gabri\a.rs"));
        assert_eq!(caminho_de_uri("file:///C:/Users/gabri/a.rs", true).as_deref(), Some(r"C:\Users\gabri\a.rs"));
        assert_eq!(caminho_de_uri("file:///c:", true).as_deref(), Some(r"C:\"));
        assert_eq!(caminho_de_uri("file://localhost/C:/x", true).as_deref(), Some(r"C:\x"));
        assert_eq!(caminho_de_uri("https://example.com/x", true), None);
    }

    #[test]
    fn acentos_espacos_e_simbolos() {
        let c = r"C:\Projetos\Ação 1\#tmp\100%.rs";
        let u = uri_de_caminho(c, true).unwrap();
        assert_eq!(u, "file:///C:/Projetos/A%C3%A7%C3%A3o%201/%23tmp/100%25.rs");
        assert_eq!(caminho_de_uri(&u, true).as_deref(), Some(c));
        // e o URI é aceito pelo lsp-types
        assert!(u.parse::<Uri>().is_ok());
        let l = "/home/gabi/Área de trabalho/x#1.rs";
        let u = uri_de_caminho(l, false).unwrap();
        assert_eq!(u, "file:///home/gabi/%C3%81rea%20de%20trabalho/x%231.rs");
        assert_eq!(caminho_de_uri(&u, false).as_deref(), Some(l));
        assert!(u.parse::<Uri>().is_ok());
    }

    #[test]
    fn unix() {
        assert_eq!(uri_de_caminho("/home/x/a.rs", false).as_deref(), Some("file:///home/x/a.rs"));
        assert_eq!(uri_de_caminho("relativo/a.rs", false), None);
        assert_eq!(caminho_de_uri("file:///home/x/a.rs", false).as_deref(), Some("/home/x/a.rs"));
        assert_eq!(caminho_de_uri("file://outra-maquina/x", false), None);
    }

    #[test]
    fn normalizar_compara_igual() {
        if cfg!(windows) {
            assert_eq!(normalizar(Path::new(r"\\?\c:\a\b")), normalizar(Path::new("C:/a/b")));
        } else {
            assert_eq!(normalizar(Path::new("/a/b")), PathBuf::from("/a/b"));
        }
        let aqui = std::env::current_dir().unwrap();
        let u = caminho_para_uri(&aqui).unwrap();
        assert_eq!(uri_para_caminho(&u).map(|p| normalizar(&p)), Some(normalizar(&aqui)));
    }
}
