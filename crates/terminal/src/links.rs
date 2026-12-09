//! Endereços da web e caminhos de arquivo num texto (port de `client/src/ui/links-web.ts` e `ptylinks.ts`): com esquema
//! (https://exemplo.com, http://localhost:3000) ou só host:porta locais (localhost:3000, 127.0.0.1:8080/api); caminhos
//! com extensão (README.md, src/app.ts:12:5) ou com barra (src/componentes/, /home/x/proj, ~/Work). Quem usa confere se
//! o caminho existe antes de mostrar como link.

use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Um achado: posições em bytes no texto (fim exclusivo), o texto e se é endereço da web.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Achado {
    pub ini: usize,
    pub fim: usize,
    pub texto: String,
    pub web: bool,
}

fn re_web() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"(?i)\bhttps?://[^\s<>"'`]+|(?:\b(?:localhost|127\.0\.0\.1|0\.0\.0\.0)|\[::1\]):\d{2,5}\b(?:/[^\s<>"'`]*)?"#).expect("regex fixa"))
}

fn re_caminho() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        if cfg!(windows) {
            // também `\` e o disco (`C:\x\y.rs`, `src\a.ts:12`)
            Regex::new(r"(?:[A-Za-z]:[\\/]|~[\\/]|\.{1,2}[\\/]|[\\/])?(?:[\w@+.-]+[\\/])*[\w@+-][\w@+.-]*\.[A-Za-z][\w-]{0,11}(?::\d+(?::\d+)?)?|(?:[A-Za-z]:[\\/]|~[\\/]|\.{1,2}[\\/]|[\\/])?(?:[\w@+.-]+[\\/])+[\w@+.-]*").expect("regex fixa")
        } else {
            Regex::new(r"(?:~/|\.{1,2}/|/)?(?:[\w@+.-]+/)*[\w@+-][\w@+.-]*\.[A-Za-z][\w-]{0,11}(?::\d+(?::\d+)?)?|(?:~/|\.{1,2}/|/)?(?:[\w@+.-]+/)+[\w@+.-]*").expect("regex fixa")
        }
    })
}

/// Pontuação do fim da frase não faz parte do endereço; o ")" só entra se abriu um "(" dentro dele.
fn aparar(u: &str) -> &str {
    let tira = |s: &str| s.trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '~']).len();
    let mut fim = tira(u);
    loop {
        let s = &u[..fim];
        if s.ends_with(')') && s.matches('(').count() < s.matches(')').count() {
            fim = tira(&u[..fim - 1]);
        } else if s.ends_with(']') && !s.contains('[') {
            fim -= 1;
        } else {
            break;
        }
    }
    &u[..fim]
}

/// Os endereços da web e os candidatos a caminho de um texto (sem sobreposição: o endereço vence).
pub fn achados(texto: &str) -> Vec<Achado> {
    let mut out: Vec<Achado> = Vec::new();
    for m in re_web().find_iter(texto) {
        let u = aparar(m.as_str());
        if u.len() < 8 {
            continue;
        }
        out.push(Achado { ini: m.start(), fim: m.start() + u.len(), texto: u.to_string(), web: true });
    }
    for m in re_caminho().find_iter(texto) {
        let t = m.as_str().trim_end_matches(['.', ',']);
        if t.len() < 2 || out.iter().any(|a| m.start() < a.fim && a.ini < m.start() + t.len()) {
            continue;
        }
        // "a/b" vindo de um endereço sem esquema ou de uma fração (1/2) não interessa: precisa de letra
        if !t.chars().any(|c| c.is_alphabetic()) {
            continue;
        }
        out.push(Achado { ini: m.start(), fim: m.start() + t.len(), texto: t.to_string(), web: false });
    }
    out.sort_by_key(|a| a.ini);
    out
}

/// Endereço pronto para abrir (com http:// quando veio sem; 0.0.0.0 vira localhost); None se não for http(s).
pub fn normalizar_url(u: &str) -> Option<String> {
    let com = if u.to_ascii_lowercase().starts_with("http://") || u.to_ascii_lowercase().starts_with("https://") { u.to_string() } else { format!("http://{u}") };
    if com.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    Some(com.replacen("://0.0.0.0", "://localhost", 1))
}

/// Abre no navegador do sistema (o app em si não acessa nada), numa thread à parte. No Windows, o
/// `ShellExecuteW` pode rodar o laço de mensagens da thread (COM, DDE) enquanto espera o navegador; na thread da
/// janela, isso chama a janela de novo no meio do clique, com a GPUI já emprestada, e o panic dentro do wndproc
/// derruba o app (0xc0000409). A GPUI faz o mesmo no `open_url` dela.
pub fn abrir_url_em_fundo(u: &str) -> bool {
    let Some(url) = normalizar_url(u) else { return false };
    abrir_no_sistema_em_fundo(std::ffi::OsString::from(url))
}

/// `abrir_no_sistema` numa thread à parte (veja `abrir_url_em_fundo`): quem chama de dentro de um clique da janela usa
/// esta. `false` se nem a thread abriu.
pub fn abrir_no_sistema_em_fundo(alvo: std::ffi::OsString) -> bool {
    std::thread::Builder::new()
        .name("abrir-no-sistema".into())
        .spawn(move || {
            #[cfg(windows)]
            let _com = Com::iniciar();
            abrir_no_sistema(&alvo);
        })
        .is_ok()
}

/// O COM da thread (apartamento simples, sem DDE do OLE1), como o `ShellExecuteW` pede; desfeito no fim.
#[cfg(windows)]
struct Com(bool);

#[cfg(windows)]
impl Com {
    fn iniciar() -> Self {
        use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
        // SAFETY: sem ponteiro; a thread é nossa e o par CoUninitialize vem no Drop só se deu certo.
        let r = unsafe { CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) };
        Com(r >= 0)
    }
}

#[cfg(windows)]
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: par do CoInitializeEx bem-sucedido nesta mesma thread.
            unsafe { windows_sys::Win32::System::Com::CoUninitialize() };
        }
    }
}

/// Abre um endereço, arquivo ou pasta com o programa padrão do sistema: o `xdg-open` no Linux; no Windows, o
/// `ShellExecuteW` (sem passar pelo `cmd.exe`, que interpretaria o `&` de um endereço).
#[cfg(not(windows))]
pub fn abrir_no_sistema(alvo: &std::ffi::OsStr) -> bool {
    std::process::Command::new("xdg-open").arg(alvo).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok()
}

#[cfg(windows)]
pub fn abrir_no_sistema(alvo: &std::ffi::OsStr) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let largo = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verbo, alvo) = (largo(std::ffi::OsStr::new("open")), largo(alvo));
    if alvo[..alvo.len() - 1].contains(&0) {
        return false;
    }
    // SAFETY: textos terminados em zero, vivos durante a chamada; sem janela-mãe.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verbo.as_ptr(), alvo.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    // acima de 32 é sucesso (o "handle" devolvido é só um código)
    r as isize > 32
}

/// O caminho absoluto e a linha/coluna de um candidato (relativo a `cwd`, absoluto ou com ~/); None se não der.
pub fn resolver(texto: &str, cwd: &Path, casa: Option<&Path>) -> Option<(PathBuf, Option<(u32, u32)>)> {
    let mut t = texto.trim_end_matches(['.', ',']).to_string();
    let mut pos = None;
    // :linha ou :linha:coluna no fim
    let partes: Vec<&str> = t.rsplitn(3, ':').collect();
    let num = |s: &str| s.parse::<u32>().ok().filter(|_| !s.is_empty());
    match partes.as_slice() {
        [c, l, resto] if num(c).is_some() && num(l).is_some() => {
            pos = Some((num(l)?, num(c)?));
            t = resto.to_string();
        }
        [l, resto, ..] if num(l).is_some() => {
            pos = Some((num(l)?, 1));
            t = if partes.len() == 3 { format!("{}:{}", partes[2], resto) } else { resto.to_string() };
        }
        _ => {}
    }
    if t.is_empty() {
        return None;
    }
    let da_casa = t.strip_prefix("~/").or_else(|| if cfg!(windows) { t.strip_prefix("~\\") } else { None });
    let abs = if let Some(r) = da_casa {
        casa?.join(r)
    } else if t.starts_with('/') || Path::new(&t).is_absolute() {
        PathBuf::from(&t)
    } else {
        cwd.join(&t)
    };
    // normaliza . e .. sem tocar no disco
    let mut norm = PathBuf::new();
    for c in abs.components() {
        match c {
            std::path::Component::ParentDir => {
                if !norm.pop() {
                    return None;
                }
            }
            std::path::Component::CurDir => {}
            c => norm.push(c.as_os_str()),
        }
    }
    Some((norm, pos))
}

/// `%20` e companhia de volta a bytes (UTF-8); sequência inválida fica como está.
pub fn decodificar_url(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            let hex = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
            out.push(hex(b[i + 1]) * 16 + hex(b[i + 2]));
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod testes {
    #[test]
    fn decodifica_url() {
        assert_eq!(super::decodificar_url("/a%20b/c%C3%A7.rs"), "/a b/cç.rs");
        assert_eq!(super::decodificar_url("/100%"), "/100%");
    }

    use super::*;

    #[test]
    fn enderecos_e_caminhos() {
        let a = achados("veja https://exemplo.com/a(b). e localhost:3000/api, e src/app.ts:12:5 ou README.md.");
        let textos: Vec<&str> = a.iter().map(|x| x.texto.as_str()).collect();
        assert_eq!(textos, vec!["https://exemplo.com/a(b)", "localhost:3000/api", "src/app.ts:12:5", "README.md"]);
        assert!(a[0].web && a[1].web && !a[2].web);
        assert!(achados("metade 1/2 do total").is_empty());
    }

    #[test]
    fn resolve_relativo_absoluto_casa_e_linha() {
        let cwd = Path::new("/home/x/proj");
        assert_eq!(resolver("src/a.rs:12:5", cwd, None), Some((PathBuf::from("/home/x/proj/src/a.rs"), Some((12, 5)))));
        assert_eq!(resolver("../b.md:3", cwd, None), Some((PathBuf::from("/home/x/b.md"), Some((3, 1)))));
        assert_eq!(resolver("~/Work/c", cwd, Some(Path::new("/home/x"))), Some((PathBuf::from("/home/x/Work/c"), None)));
        assert_eq!(normalizar_url("0.0.0.0:8080/x").as_deref(), Some("http://localhost:8080/x"));
    }

    #[test]
    fn endereco_com_token_de_asteriscos_e_acentos_em_volta() {
        // o texto que fechava o app: o `***` sai do fim do endereço; os trechos caem em limites de caractere
        let t = "Para ver em 3D: http://127.0.0.1:3245/86b42d2a-4b7b?token=*** (a montagem com 2 módulos, as peças em modelos\\bandeja-cabos\\bandeja_cabos.py):";
        let a = achados(t);
        assert_eq!(a[0].texto, "http://127.0.0.1:3245/86b42d2a-4b7b?token=");
        for x in &a {
            assert!(t.is_char_boundary(x.ini) && t.is_char_boundary(x.fim), "{x:?}");
            assert_eq!(&t[x.ini..x.fim], x.texto);
        }
        assert_eq!(normalizar_url(&a[0].texto).as_deref(), Some("http://127.0.0.1:3245/86b42d2a-4b7b?token="));
        assert_eq!(normalizar_url("http://x/a b"), None);
    }

    #[cfg(windows)]
    #[test]
    fn caminhos_do_windows() {
        let a = achados(r"editei C:\proj\src\a.rs:12:5 e src\b.ts, veja .\c.md");
        let textos: Vec<&str> = a.iter().map(|x| x.texto.as_str()).collect();
        assert_eq!(textos, vec![r"C:\proj\src\a.rs:12:5", r"src\b.ts", r".\c.md"]);
        let cwd = Path::new(r"C:\proj");
        assert_eq!(resolver(r"C:\proj\src\a.rs:12:5", cwd, None), Some((PathBuf::from(r"C:\proj\src\a.rs"), Some((12, 5)))));
        assert_eq!(resolver(r"C:\proj\b.md:3", cwd, None), Some((PathBuf::from(r"C:\proj\b.md"), Some((3, 1)))));
        assert_eq!(resolver(r"src\b.ts", cwd, None), Some((PathBuf::from(r"C:\proj\src\b.ts"), None)));
        assert_eq!(resolver(r"~\Work\c", cwd, Some(Path::new(r"C:\Users\x"))), Some((PathBuf::from(r"C:\Users\x\Work\c"), None)));
    }
}
