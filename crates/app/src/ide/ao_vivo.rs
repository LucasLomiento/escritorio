//! O servidor ao vivo: abre uma página do projeto no navegador por `http://127.0.0.1:<porta>` e a recarrega quando um
//! arquivo que ela usa é salvo (só o CSS mudou: troca o estilo sem recarregar), como o Live Server do VS Code.
//!
//! Só este computador chega nele: escuta no 127.0.0.1 e só aceita pedidos com esse nome (uma página de fora que aponte
//! um domínio dela para cá é recusada). Só lê, só dentro da pasta do projeto, e nada que comece com ponto (`.env`,
//! `.git`). Ele acaba com o app ou no "Parar o servidor".

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

/// A porta do Live Server do VS Code; ocupada, as seguintes.
const PORTA: u16 = 5500;
const TENTATIVAS: u16 = 20;
/// De quanto em quanto tempo os arquivos servidos são conferidos.
const CONFERIR: Duration = Duration::from_millis(250);
/// O endereço dos avisos (a página fica ligada nele).
const AVISOS: &str = "/__office_ao_vivo";
const MAX_VISTOS: usize = 5_000;
const MAX_CABECALHO: u64 = 64 * 1024;

/// O que se sabe de um arquivo servido: a hora da última mudança e o tamanho (`None`: não existe).
type Marca = Option<(SystemTime, u64)>;

#[derive(Default)]
struct Mudancas {
    /// Sobe a cada mudança.
    versao: u64,
    /// A última foi só de CSS.
    so_css: bool,
}

struct Estado {
    raiz: PathBuf,
    porta: u16,
    parar: AtomicBool,
    vistos: Mutex<HashMap<PathBuf, Marca>>,
    mudancas: Mutex<Mudancas>,
    mudou: Condvar,
}

fn trava<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// O servidor de um projeto. Soltar para.
pub struct Servidor {
    estado: Arc<Estado>,
}

impl Servidor {
    /// Serve a pasta, na primeira porta livre a partir da do Live Server (nos testes, uma qualquer).
    pub fn abrir(raiz: &Path) -> std::io::Result<Servidor> {
        let raiz = std::fs::canonicalize(raiz)?;
        let tentativas = if cfg!(test) { 0 } else { TENTATIVAS };
        let ouvinte = match (0..tentativas).find_map(|n| TcpListener::bind(("127.0.0.1", PORTA + n)).ok()) {
            Some(o) => o,
            None => TcpListener::bind(("127.0.0.1", 0))?,
        };
        let porta = ouvinte.local_addr()?.port();
        let estado = Arc::new(Estado { raiz, porta, parar: AtomicBool::new(false), vistos: Default::default(), mudancas: Default::default(), mudou: Condvar::new() });
        let e = estado.clone();
        std::thread::Builder::new().name("ao-vivo".into()).spawn(move || {
            for c in ouvinte.incoming() {
                if e.parar.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(c) = c else { continue };
                let e = e.clone();
                let _ = std::thread::Builder::new().name("ao-vivo-pedido".into()).spawn(move || {
                    let _ = atender(&e, &c);
                    // o fim vai já: no Windows, um programa aberto pelo app nesta hora herda a conexão, e só soltá-la
                    // aqui a deixaria aberta até ele acabar
                    let _ = c.shutdown(Shutdown::Write);
                });
            }
        })?;
        let e = estado.clone();
        std::thread::Builder::new().name("ao-vivo-arquivos".into()).spawn(move || vigiar(&e))?;
        Ok(Servidor { estado })
    }

    pub fn porta(&self) -> u16 {
        self.estado.porta
    }

    /// O endereço de um arquivo (o caminho relativo à pasta servida, com `/`).
    pub fn endereco(&self, rel: &str) -> String {
        format!("http://127.0.0.1:{}/{}", self.estado.porta, codificar(rel))
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        self.estado.parar.store(true, Ordering::SeqCst);
        // pelo trinco: quem está entre conferir e esperar não perde o aviso
        drop(trava(&self.estado.mudancas));
        self.estado.mudou.notify_all();
        // acorda quem está esperando uma conexão
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.estado.porta).into(), Duration::from_millis(200));
    }
}

/// O caminho num endereço: cada parte codificada, as barras como estão.
fn codificar(rel: &str) -> String {
    let mut out = String::new();
    for b in rel.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn marca(p: &Path) -> Marca {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Confere os arquivos servidos e avisa as páginas depois que eles param de mudar (quem salva pode escrever em pedaços).
fn vigiar(e: &Estado) {
    let mut mudados: Vec<PathBuf> = Vec::new();
    while !e.parar.load(Ordering::SeqCst) {
        std::thread::sleep(CONFERIR);
        let vistos: Vec<(PathBuf, Marca)> = trava(&e.vistos).iter().map(|(p, m)| (p.clone(), *m)).collect();
        let mut agora = false;
        for (p, antes) in vistos {
            let m = marca(&p);
            if m != antes {
                trava(&e.vistos).insert(p.clone(), m);
                mudados.push(p);
                agora = true;
            }
        }
        if agora || mudados.is_empty() {
            continue;
        }
        let so_css = mudados.iter().all(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("css")));
        mudados.clear();
        let mut m = trava(&e.mudancas);
        m.versao += 1;
        m.so_css = so_css;
        e.mudou.notify_all();
    }
}

/// O que há no endereço pedido.
enum Achado {
    Arquivo(PathBuf),
    /// Uma pasta pedida sem a barra no fim (os endereços relativos da página sairiam errados): o endereço certo.
    Pasta(String),
    /// Nada; o caminho que faltou, se for um que a página pode ganhar depois.
    Nada(Option<PathBuf>),
}

/// Só dentro da pasta servida, e nada oculto.
fn achar(raiz: &Path, caminho: &str) -> Achado {
    let caminho = terminal::links::decodificar_url(caminho);
    let partes: Vec<&str> = caminho.split('/').filter(|p| !p.is_empty()).collect();
    if partes.iter().any(|p| p.starts_with('.') || p.contains(['\\', ':', '\0'])) {
        return Achado::Nada(None);
    }
    let pedido = partes.iter().fold(raiz.to_path_buf(), |p, x| p.join(x));
    let Ok(real) = std::fs::canonicalize(&pedido) else { return Achado::Nada(Some(pedido)) };
    // conferido de novo no caminho real: um link para fora, ou o nome curto do Windows (`ENV~1`) de um arquivo oculto
    let Ok(rel) = real.strip_prefix(raiz) else { return Achado::Nada(None) };
    if rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
        return Achado::Nada(None);
    }
    if !real.is_dir() {
        return Achado::Arquivo(real);
    }
    if !caminho.ends_with('/') {
        return Achado::Pasta(format!("/{}/", codificar(&partes.join("/"))));
    }
    // o index.html passa pelas mesmas regras (pode ser um link)
    let indice = real.join("index.html");
    match std::fs::canonicalize(&indice) {
        Ok(i) if i.is_file() && i.starts_with(raiz) => Achado::Arquivo(i),
        _ => Achado::Nada(Some(indice)),
    }
}

fn mime(p: &Path) -> &'static str {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// O que entra na página: ouve os avisos e recarrega (ou só busca o CSS de novo).
fn script(versao: u64) -> String {
    format!(
        "<script>(()=>{{const e=new EventSource(\"{AVISOS}?v={versao}\");e.onmessage=m=>{{if(m.data!==\"css\")return location.reload();\
         for(const l of document.querySelectorAll('link[rel~=\"stylesheet\"]')){{const u=new URL(l.href);if(u.origin!==location.origin)continue;\
         u.searchParams.set(\"_office\",Date.now());l.href=u.href}}}}}})()</script>"
    )
}

/// A página com o script antes do último `</body>` (sem ele, no fim).
fn com_script(pagina: &[u8], versao: u64) -> Vec<u8> {
    let alvo = b"</body";
    let onde = pagina.windows(alvo.len()).rposition(|j| j.eq_ignore_ascii_case(alvo)).unwrap_or(pagina.len());
    let mut out = pagina[..onde].to_vec();
    out.extend_from_slice(script(versao).as_bytes());
    out.extend_from_slice(&pagina[onde..]);
    out
}

/// O pedaço pedido de um arquivo (o vídeo e o áudio pedem assim): o primeiro byte e o último.
fn pedaco(range: &str, tamanho: u64) -> Option<(u64, u64)> {
    let (a, b) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let ultimo = tamanho.checked_sub(1)?;
    let (ini, fim) = match (a.is_empty(), b.is_empty()) {
        (true, false) => (tamanho.saturating_sub(b.parse().ok()?), ultimo),
        (false, true) => (a.parse().ok()?, ultimo),
        (false, false) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(ultimo)),
        (true, true) => return None,
    };
    (ini <= fim).then_some((ini, fim))
}

fn cabecalho(c: &mut &TcpStream, status: &str, tipo: &str, extra: &str, tamanho: u64) -> std::io::Result<()> {
    // o CORP: outro site aberto no navegador não usa os arquivos daqui
    write!(c, "HTTP/1.1 {status}\r\nContent-Type: {tipo}\r\nContent-Length: {tamanho}\r\nCache-Control: no-store\r\nCross-Origin-Resource-Policy: same-origin\r\n{extra}Connection: close\r\n\r\n")
}

fn responder(c: &mut &TcpStream, status: &str, tipo: &str, extra: &str, corpo: &[u8], so_cabecalho: bool) -> std::io::Result<()> {
    cabecalho(c, status, tipo, extra, corpo.len() as u64)?;
    if so_cabecalho { Ok(()) } else { c.write_all(corpo) }
}

/// Um pedido por conexão.
fn atender(e: &Estado, mut c: &TcpStream) -> std::io::Result<()> {
    const TEXTO: &str = "text/plain; charset=utf-8";
    c.set_read_timeout(Some(Duration::from_secs(10)))?;
    c.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut leitor = BufReader::new(c.take(MAX_CABECALHO));
    let mut primeira = String::new();
    leitor.read_line(&mut primeira)?;
    let mut partes = primeira.split_whitespace();
    let (metodo, alvo) = (partes.next().unwrap_or(""), partes.next().unwrap_or(""));
    let (mut host, mut range) = (String::new(), None);
    loop {
        let mut l = String::new();
        if leitor.read_line(&mut l)? == 0 || l.trim().is_empty() {
            break;
        }
        let Some((k, v)) = l.split_once(':') else { continue };
        match k.trim().to_ascii_lowercase().as_str() {
            "host" => host = v.trim().to_ascii_lowercase(),
            "range" => range = Some(v.trim().to_string()),
            _ => {}
        }
    }
    if host != format!("127.0.0.1:{}", e.porta) && host != format!("localhost:{}", e.porta) {
        return responder(&mut c, "403 Forbidden", TEXTO, "", b"403", false);
    }
    let so_cabecalho = metodo == "HEAD";
    if metodo != "GET" && !so_cabecalho {
        return responder(&mut c, "405 Method Not Allowed", TEXTO, "Allow: GET, HEAD\r\n", b"405", false);
    }
    let alvo = alvo.split('#').next().unwrap_or("");
    let (caminho, consulta) = alvo.split_once('?').unwrap_or((alvo, ""));
    if caminho == AVISOS {
        return avisar(e, c, consulta.strip_prefix("v=").and_then(|v| v.parse().ok()));
    }
    // a versão de antes de ler: uma mudança no meio ainda avisa
    let versao = trava(&e.mudancas).versao;
    let arquivo = match achar(&e.raiz, caminho) {
        Achado::Arquivo(a) => a,
        Achado::Pasta(certo) => return responder(&mut c, "301 Moved Permanently", TEXTO, &format!("Location: {certo}\r\n"), b"", so_cabecalho),
        Achado::Nada(faltou) => {
            if let Some(f) = faltou {
                ver(e, f, None);
            }
            return responder(&mut c, "404 Not Found", TEXTO, "", b"404", so_cabecalho);
        }
    };
    let m = marca(&arquivo);
    let tipo = mime(&arquivo);
    let Ok(mut f) = std::fs::File::open(&arquivo) else {
        return responder(&mut c, "404 Not Found", TEXTO, "", b"404", so_cabecalho);
    };
    ver(e, arquivo, m);
    if tipo.starts_with("text/html") {
        let mut pagina = Vec::new();
        f.read_to_end(&mut pagina)?;
        return responder(&mut c, "200 OK", tipo, "", &com_script(&pagina, versao), so_cabecalho);
    }
    let tamanho = f.metadata()?.len();
    let (status, extra, ini, quantos) = match range.as_deref().and_then(|r| pedaco(r, tamanho)) {
        Some((a, b)) => ("206 Partial Content", format!("Accept-Ranges: bytes\r\nContent-Range: bytes {a}-{b}/{tamanho}\r\n"), a, b - a + 1),
        None => ("200 OK", "Accept-Ranges: bytes\r\n".to_string(), 0, tamanho),
    };
    cabecalho(&mut c, status, tipo, &extra, quantos)?;
    if !so_cabecalho {
        f.seek(SeekFrom::Start(ini))?;
        std::io::copy(&mut f.take(quantos), &mut c)?;
    }
    Ok(())
}

/// Passa a conferir o arquivo. O que já era conferido fica com a marca de antes (a mudança ainda não avisada não se
/// perde).
fn ver(e: &Estado, p: PathBuf, m: Marca) {
    let mut v = trava(&e.vistos);
    if v.len() < MAX_VISTOS {
        v.entry(p).or_insert(m);
    }
}

/// A página ligada nos avisos, até ela fechar ou o servidor parar. `v`: a versão com que ela foi servida (mudou desde
/// então: recarrega já).
fn avisar(e: &Estado, mut c: &TcpStream, v: Option<u64>) -> std::io::Result<()> {
    write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nretry: 1000\n\n")?;
    let mut vista = v.unwrap_or_else(|| trava(&e.mudancas).versao);
    loop {
        let recado = {
            let mut m = trava(&e.mudancas);
            let ate = Instant::now() + Duration::from_secs(10);
            while m.versao == vista && !e.parar.load(Ordering::SeqCst) {
                let falta = ate.saturating_duration_since(Instant::now());
                if falta.is_zero() {
                    break;
                }
                m = e.mudou.wait_timeout(m, falta).unwrap_or_else(|x| x.into_inner()).0;
            }
            if e.parar.load(Ordering::SeqCst) {
                return Ok(());
            }
            // de mais de uma versão atrás, não se sabe o que mudou no meio
            let css = m.so_css && m.versao == vista + 1;
            let r = if m.versao == vista { ": oi\n\n" } else if css { "data: css\n\n" } else { "data: pagina\n\n" };
            vista = m.versao;
            r
        };
        // a página fechou: a escrita falha e a conexão acaba
        c.write_all(recado.as_bytes())?;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedir(s: &Servidor, metodo: &str, caminho: &str, host: Option<&str>, extra: &str) -> (String, Vec<u8>) {
        let mut c = TcpStream::connect(("127.0.0.1", s.porta())).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let host = host.map(String::from).unwrap_or_else(|| format!("127.0.0.1:{}", s.porta()));
        write!(c, "{metodo} {caminho} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n").unwrap();
        let mut tudo = Vec::new();
        c.read_to_end(&mut tudo).unwrap();
        let meio = tudo.windows(4).position(|j| j == b"\r\n\r\n").unwrap();
        (String::from_utf8(tudo[..meio].to_vec()).unwrap(), tudo[meio + 4..].to_vec())
    }

    fn pegar(s: &Servidor, caminho: &str) -> (String, Vec<u8>) {
        pedir(s, "GET", caminho, None, "")
    }

    fn projeto() -> (tempfile::TempDir, Servidor) {
        let fora = tempfile::tempdir().unwrap();
        let d = fora.path().join("site");
        std::fs::create_dir_all(d.join("minha página")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::write(fora.path().join("segredo.txt"), "fora").unwrap();
        std::fs::write(d.join(".oculto"), "CHAVE=1").unwrap();
        std::fs::write(d.join(".git/config"), "x").unwrap();
        std::fs::write(d.join("index.html"), "<html><body>olá</body></html>").unwrap();
        std::fs::write(d.join("minha página/index.html"), "dentro").unwrap();
        std::fs::write(d.join("estilo.css"), "a{}").unwrap();
        std::fs::write(d.join("video.mp4"), b"0123456789").unwrap();
        let s = Servidor::abrir(&d).unwrap();
        (fora, s)
    }

    #[test]
    fn serve_as_paginas_com_o_script_e_os_arquivos_como_sao() {
        let (_d, s) = projeto();
        for c in ["/", "/index.html", "/index.html?x=1#y"] {
            let (cab, corpo) = pegar(&s, c);
            let corpo = String::from_utf8(corpo).unwrap();
            assert!(cab.starts_with("HTTP/1.1 200") && cab.contains("text/html; charset=utf-8"), "{cab}");
            assert!(corpo.starts_with("<html><body>olá<script>") && corpo.ends_with("</script></body></html>"), "{corpo}");
        }
        assert_eq!(pegar(&s, "/estilo.css").1, b"a{}");
        // o endereço com espaço e acento, e a pasta sem a barra
        let e = s.endereco("minha página/index.html");
        assert!(e.ends_with("/minha%20p%C3%A1gina/index.html"), "{e}");
        assert!(String::from_utf8(pegar(&s, "/minha%20p%C3%A1gina/").1).unwrap().starts_with("dentro<script>"));
        let (cab, _) = pegar(&s, "//minha%20p%C3%A1gina");
        assert!(cab.starts_with("HTTP/1.1 301") && cab.contains("Location: /minha%20p%C3%A1gina/\r\n"), "{cab}");
        // um pedaço (o vídeo), e só o cabeçalho
        let (cab, corpo) = pedir(&s, "GET", "/video.mp4", None, "Range: bytes=2-4\r\n");
        assert!(cab.starts_with("HTTP/1.1 206") && cab.contains("Content-Range: bytes 2-4/10"), "{cab}");
        assert_eq!(corpo, b"234");
        let (cab, corpo) = pedir(&s, "HEAD", "/video.mp4", None, "");
        assert!(cab.contains("Content-Length: 10") && corpo.is_empty());
    }

    #[test]
    fn nada_de_fora_nem_oculto_nem_por_outro_nome() {
        let (_d, s) = projeto();
        for c in ["/.oculto", "/%2eoculto", "/.git/config", "/../segredo.txt", "/%2e%2e/segredo.txt", "/..%5csegredo.txt", "/..%2fsegredo.txt", "/nada.html", "/C:/Windows/win.ini", "/OCULTO~1"] {
            let (cab, corpo) = pegar(&s, c);
            assert!(cab.starts_with("HTTP/1.1 404"), "{c}: {cab}");
            assert_eq!(corpo, b"404", "{c}");
        }
        for h in ["site.exemplo.com", "127.0.0.1.exemplo.com:80", ""] {
            assert!(pedir(&s, "GET", "/", Some(h), "").0.starts_with("HTTP/1.1 403"), "{h}");
        }
        assert!(pedir(&s, "POST", "/", None, "").0.starts_with("HTTP/1.1 405"));
        assert!(pedir(&s, "GET", "/", Some(&format!("localhost:{}", s.porta())), "").0.starts_with("HTTP/1.1 200"));
    }

    /// A página ligada nos avisos, como o navegador.
    fn ouvir(s: &Servidor, v: u64) -> BufReader<TcpStream> {
        let mut c = TcpStream::connect(("127.0.0.1", s.porta())).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(c, "GET {AVISOS}?v={v} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", s.porta()).unwrap();
        BufReader::new(c)
    }

    fn proximo(r: &mut BufReader<TcpStream>) -> String {
        loop {
            let mut l = String::new();
            assert!(r.read_line(&mut l).unwrap() > 0, "a conexão acabou");
            if let Some(d) = l.strip_prefix("data: ") {
                return d.trim().to_string();
            }
        }
    }

    #[test]
    fn salvar_avisa_a_pagina() {
        let (d, s) = projeto();
        let d = d.path().join("site");
        pegar(&s, "/");
        pegar(&s, "/estilo.css");
        pegar(&s, "/novo.js");
        let mut r = ouvir(&s, 0);
        std::fs::write(d.join("estilo.css"), "a{color:red}").unwrap();
        assert_eq!(proximo(&mut r), "css");
        std::fs::write(d.join("index.html"), "<body>outra</body>").unwrap();
        assert_eq!(proximo(&mut r), "pagina");
        // o arquivo que faltava apareceu
        std::fs::write(d.join("novo.js"), "1").unwrap();
        assert_eq!(proximo(&mut r), "pagina");
        // a página servida antes de mudar, que só se ligou depois, recarrega já
        assert_eq!(proximo(&mut ouvir(&s, 0)), "pagina");
        // parar solta as páginas e a porta
        let porta = s.porta();
        drop(s);
        let mut resto = String::new();
        r.read_to_string(&mut resto).unwrap();
        let ate = Instant::now() + Duration::from_secs(5);
        while TcpListener::bind(("127.0.0.1", porta)).is_err() {
            assert!(Instant::now() < ate, "a porta continua ocupada");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn os_pedacos() {
        assert_eq!(pedaco("bytes=0-", 10), Some((0, 9)));
        assert_eq!(pedaco("bytes=-3", 10), Some((7, 9)));
        assert_eq!(pedaco("bytes=5-99", 10), Some((5, 9)));
        for r in ["bytes=10-", "bytes=5-2", "bytes=-", "linhas=1-2", "bytes=a-b"] {
            assert_eq!(pedaco(r, 10), None, "{r}");
        }
        assert_eq!(pedaco("bytes=0-", 0), None);
    }
}
