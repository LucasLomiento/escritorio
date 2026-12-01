//! Guardião de uma sessão: um processo pequeno e separado do app (o mesmo binário, `escritorio-rs guardiao rodar`) que
//! segura o processo (o Claude Code ou o shell num pty, ou a sessão nativa num tubo) e a tela dele. O app conversa com
//! ele por um socket Unix em `<pasta>/<pid>.sock` (pasta 700, socket 600: só o seu usuário). Se o app fecha ou cai, o
//! guardião continua, com o processo e a tela; o app que abrir depois acha o socket, reconecta e recebe a tela
//! inteira. Encerrar a sessão (o botão Encerrar, ou o processo sair) encerra também o guardião. Port de
//! `pty/guardiao.ts`.
//!
//! `guardiao rodar` lê o [`Spec`] (JSON) do stdin e, quando o processo está de pé e o socket pronto para conexões,
//! escreve no stdout o PID do processo (ou `erro <motivo>`). Modo tubo: a saída vai linha a linha e, no lugar da tela,
//! o guardião manda o diário ([`crate::nativo::diario`]) com o que o app precisa para remontar o estado.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use rustix::process::Signal;

use crate::comum::{self, DoGuardiao, MODO_TUBO, ParaGuardiao, Registro, Spec, Utf8};
use crate::filho::{self, Aberto};
use crate::nativo::diario::Diario;
use crate::tela::Tela;

/// Depois que o processo sai: quanto esperar o app ver o fim antes de sair mesmo assim.
const ESPERA_FIM: Duration = Duration::from_secs(120);
/// Encerrar: quanto esperar o processo sair antes de mandar o sinal de novo.
const REPETIR_SINAL: Duration = Duration::from_secs(2);
/// Depois que o processo sai: quanto esperar o resto da saída (o fim do pty) antes de avisar o fim.
const ESPERA_SAIDA: Duration = Duration::from_millis(200);

struct Cliente {
    id: u64,
    tx: Sender<String>,
    sock: UnixStream,
}

struct Estado {
    tela: Option<Tela>,
    diario: Option<Diario>,
    cliente: Option<Cliente>,
    proximo: u64,
    terminou: bool,
    registro: Registro,
}

struct Guardiao {
    dir: PathBuf,
    pid: u32,
    tubo: bool,
    estado: Mutex<Estado>,
    /// Entrada para o processo, escrita por uma thread própria: um processo que não lê não trava os comandos do app.
    escrita: Mutex<Sender<Vec<u8>>>,
    mestre: Option<OwnedFd>,
}

impl Guardiao {
    fn estado(&self) -> MutexGuard<'_, Estado> {
        self.estado.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn sair(&self) -> ! {
        let _ = fs::remove_file(comum::socket_de(&self.dir, self.pid));
        let _ = fs::remove_file(comum::registro_de(&self.dir, self.pid));
        std::process::exit(0)
    }

    /// Encerra o processo (no pty, SIGHUP como o node-pty; no tubo, SIGTERM). Só enquanto ele não saiu: depois disso o
    /// PID pode ser de outro.
    fn matar(&self, e: &Estado) {
        if !e.terminou {
            filho::sinal(self.pid, if self.tubo { Signal::TERM } else { Signal::HUP });
        }
    }
}

fn mandar(e: &Estado, m: &DoGuardiao) {
    if let Some(c) = &e.cliente {
        let _ = c.tx.send(comum::linha(m));
    }
}

/// O ponto de entrada do modo guardião: `escritorio-rs guardiao rodar` (o Spec vem pelo stdin). Nunca volta.
pub fn rodar(args: &[OsString]) -> ! {
    let modo = args.first().map(|a| a.to_string_lossy().into_owned());
    if modo.as_deref() != Some("rodar") {
        eprintln!("uso: guardiao rodar  (o pedido, em JSON, pelo stdin)");
        std::process::exit(2);
    }
    let mut texto = String::new();
    let spec: Spec = match io::stdin().read_to_string(&mut texto).map_err(|e| e.to_string()).and_then(|_| serde_json::from_str(&texto).map_err(|e| e.to_string())) {
        Ok(s) => s,
        Err(e) => falhar(&format!("pedido inválido: {e}")),
    };
    match iniciar(spec) {
        Ok(g) => atender(g),
        Err(e) => falhar(&e.to_string()),
    }
}

fn falhar(motivo: &str) -> ! {
    eprintln!("[guardião] {motivo}");
    let mut out = io::stdout();
    let _ = writeln!(out, "erro {}", motivo.replace('\n', " "));
    let _ = out.flush();
    std::process::exit(1)
}

/// Abre o processo, o socket e o registro; avisa o PID a quem abriu o guardião.
fn iniciar(spec: Spec) -> io::Result<Arc<Guardiao>> {
    comum::criar_pasta(&spec.dir)?;
    let tubo = spec.tubo();
    let Aberto { filho, leitura, escrita, mestre } = if tubo { filho::abrir_tubo(&spec)? } else { filho::abrir_pty(&spec)? };
    // SIGTERM fica para uma thread própria: bloqueado aqui, depois de abrir o processo (que não herda a máscara) e antes
    // de qualquer thread nascer (elas herdam)
    bloquear_sigterm();
    let pid = filho.id();
    let sock = comum::socket_de(&spec.dir, pid);
    let _ = fs::remove_file(&sock);
    let ouvinte = UnixListener::bind(&sock)?;
    fs::set_permissions(&sock, fs::Permissions::from_mode(0o600))?;
    let registro = Registro { pid, guardiao: std::process::id(), info: None, cols: spec.cols, rows: spec.rows, exit_code: None, modo: tubo.then(|| MODO_TUBO.to_string()) };
    comum::gravar_registro(&spec.dir, &registro)?;
    let (entrada_tx, entrada_rx) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        let mut w = escrita;
        for d in entrada_rx {
            // stdin fechado do outro lado (o processo saiu): o erro não derruba ninguém
            let _ = w.write_all(&d).and_then(|_| w.flush());
        }
    });
    let g = Arc::new(Guardiao {
        dir: spec.dir.clone(),
        pid,
        tubo,
        estado: Mutex::new(Estado {
            tela: (!tubo).then(|| Tela::nova(spec.cols, spec.rows)),
            diario: tubo.then(Diario::novo),
            cliente: None,
            proximo: 0,
            terminou: false,
            registro,
        }),
        escrita: Mutex::new(entrada_tx),
        mestre,
    });

    let (fim_saida_tx, fim_saida_rx) = mpsc::channel::<()>();
    {
        let g = g.clone();
        thread::spawn(move || {
            if g.tubo { ler_linhas(&g, leitura) } else { ler_pty(&g, leitura) }
            let _ = fim_saida_tx.send(());
        });
    }
    {
        let g = g.clone();
        thread::spawn(move || esperar_fim(&g, filho, fim_saida_rx));
    }
    {
        let g = g.clone();
        thread::spawn(move || esperar_sigterm(&g));
    }
    {
        let g = g.clone();
        thread::spawn(move || {
            for c in ouvinte.incoming().flatten() {
                conectar(&g, c);
            }
        });
    }

    // pronto para conexões: quem abriu recebe o PID; daqui em diante o stdout não serve mais (vai para /dev/null)
    let mut out = io::stdout();
    writeln!(out, "{pid}")?;
    out.flush()?;
    if let Ok(nulo) = fs::OpenOptions::new().read(true).write(true).open("/dev/null") {
        let _ = rustix::stdio::dup2_stdout(&nulo);
        let _ = rustix::stdio::dup2_stdin(&nulo);
    }
    Ok(g)
}

/// O guardião fica de pé até sair (pelo fim do processo).
fn atender(_g: Arc<Guardiao>) -> ! {
    loop {
        thread::park();
    }
}

fn ler_pty(g: &Guardiao, mut leitura: fs::File) {
    let mut dec = Utf8::default();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match leitura.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            // EIO: o processo (e todos que seguravam o pty) saiu
            Err(_) => break,
        };
        let d = dec.decodificar(&buf[..n]);
        if d.is_empty() {
            continue;
        }
        let mut e = g.estado();
        if let Some(t) = e.tela.as_mut() {
            t.escrever(d.as_bytes());
        }
        mandar(&e, &DoGuardiao::Dados { d });
    }
}

fn ler_linhas(g: &Guardiao, leitura: fs::File) {
    let mut r = BufReader::new(leitura);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
        let linha = String::from_utf8_lossy(&buf);
        let linha = linha.strip_suffix('\n').unwrap_or(&linha);
        if linha.trim().is_empty() {
            continue;
        }
        let mut e = g.estado();
        if let Some(d) = e.diario.as_mut() {
            d.saida(linha);
        }
        mandar(&e, &DoGuardiao::Dados { d: format!("{linha}\n") });
    }
}

/// Espera o processo sair (sem colher ainda, para o PID não ser reaproveitado antes de `terminou`), avisa o fim e sai
/// quando o app confirmar (ou depois de ESPERA_FIM).
fn esperar_fim(g: &Arc<Guardiao>, mut filho: std::process::Child, fim_saida: mpsc::Receiver<()>) {
    esperar_sem_colher(g.pid);
    let _ = fim_saida.recv_timeout(ESPERA_SAIDA);
    let mut e = g.estado();
    e.terminou = true;
    drop(e);
    let status = filho.wait().ok();
    // no pty, como o node-pty: morto por sinal sai com 0; no tubo, como o Node: 128
    let code = match status.and_then(|s| s.code()) {
        Some(c) => c,
        None if g.tubo => 128,
        None => 0,
    };
    let mut e = g.estado();
    e.registro.exit_code = Some(code);
    let _ = comum::gravar_registro(&g.dir, &e.registro);
    mandar(&e, &DoGuardiao::Fim { code });
    drop(e);
    thread::sleep(ESPERA_FIM);
    g.sair();
}

fn esperar_sem_colher(pid: u32) {
    loop {
        // SAFETY: siginfo é só saída; WNOWAIT deixa o processo para o `wait` de depois.
        let r = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT)
        };
        if r == 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return;
        }
    }
}

fn bloquear_sigterm() {
    // SAFETY: máscara de sinais da thread atual, com um conjunto montado aqui.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
}

/// SIGTERM no guardião: encerra o processo (o guardião sai depois, pelo fim dele).
fn esperar_sigterm(g: &Guardiao) {
    loop {
        let mut sig: libc::c_int = 0;
        // SAFETY: espera um sinal do conjunto bloqueado em `bloquear_sigterm`.
        let r = unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, libc::SIGTERM);
            libc::sigwait(&set, &mut sig)
        };
        if r == 0 && sig == libc::SIGTERM {
            let e = g.estado();
            g.matar(&e);
        }
    }
}

/// Um app conectou: vira o cliente (o anterior é desligado), recebe quem é o guardião, a tela (ou o diário) e, daí em
/// diante, a saída. Tudo sob o mesmo trinco da saída: nada se perde nem chega fora de ordem.
fn conectar(g: &Arc<Guardiao>, sock: UnixStream) {
    let (Ok(escrita), Ok(leitura)) = (sock.try_clone(), sock.try_clone()) else { return };
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        let mut w = escrita;
        for m in rx {
            if w.write_all(m.as_bytes()).is_err() {
                break;
            }
        }
    });
    let id = {
        let mut e = g.estado();
        if let Some(antigo) = e.cliente.take() {
            let _ = antigo.sock.shutdown(std::net::Shutdown::Both);
        }
        e.proximo += 1;
        let id = e.proximo;
        let ola = DoGuardiao::Ola { pid: g.pid, info: e.registro.info.clone().map(Box::new), cols: e.registro.cols, rows: e.registro.rows, modo: g.tubo.then(|| MODO_TUBO.to_string()) };
        let tela = if let Some(d) = &e.diario {
            let linhas = d.linhas();
            if linhas.is_empty() { String::new() } else { format!("{}\n", linhas.join("\n")) }
        } else if let Some(t) = e.tela.as_mut() {
            t.serializar()
        } else {
            String::new()
        };
        let _ = tx.send(comum::linha(&ola));
        let _ = tx.send(comum::linha(&DoGuardiao::Tela { d: tela }));
        if e.terminou && let Some(code) = e.registro.exit_code {
            let _ = tx.send(comum::linha(&DoGuardiao::Fim { code }));
        }
        e.cliente = Some(Cliente { id, tx, sock });
        id
    };
    let g = g.clone();
    thread::spawn(move || {
        let r = BufReader::new(leitura);
        for linha in r.split(b'\n') {
            let Ok(linha) = linha else { break };
            let Ok(m) = serde_json::from_slice::<ParaGuardiao>(&linha) else { continue };
            comando(&g, m);
        }
        let mut e = g.estado();
        if e.cliente.as_ref().is_some_and(|c| c.id == id) {
            e.cliente = None;
        }
    });
}

fn comando(g: &Arc<Guardiao>, m: ParaGuardiao) {
    match m {
        ParaGuardiao::Escrever { d } => {
            {
                let mut e = g.estado();
                if e.terminou {
                    return;
                }
                if let Some(diario) = e.diario.as_mut() {
                    for linha in d.split('\n').filter(|l| !l.trim().is_empty()) {
                        diario.entrada(linha);
                    }
                }
            }
            let _ = g.escrita.lock().unwrap_or_else(|e| e.into_inner()).send(d.into_bytes());
        }
        ParaGuardiao::Redimensionar { c, r } => {
            let mut e = g.estado();
            if e.terminou {
                return;
            }
            if let Some(m) = &g.mestre {
                filho::redimensionar(m, c, r);
            }
            if let Some(t) = e.tela.as_mut() {
                t.redimensionar(c, r);
            }
            e.registro.cols = c;
            e.registro.rows = r;
        }
        ParaGuardiao::Encerrar => {
            let e = g.estado();
            g.matar(&e);
            drop(e);
            // O bash anota um SIGHUP que chega entre um comando terminar e o readline voltar e só o atende na próxima
            // tecla: não saiu em pouco tempo, o sinal vai de novo (uma vez).
            let g = g.clone();
            thread::spawn(move || {
                thread::sleep(REPETIR_SINAL);
                let e = g.estado();
                g.matar(&e);
            });
        }
        ParaGuardiao::Info { info } => {
            let mut e = g.estado();
            e.registro.info = Some(info);
            let _ = comum::gravar_registro(&g.dir, &e.registro);
        }
        ParaGuardiao::Ok => {
            let e = g.estado();
            if e.terminou && e.registro.exit_code.is_some() {
                drop(e);
                g.sair();
            }
        }
    }
}
