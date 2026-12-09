//! O lado do app de um guardião (port de `pty/guardado.ts`): abre a sessão por um guardião ([`abrir_guardiao`]), fala
//! com ele pelo socket ([`Conexao`], um [`Processo`]) e, ao reabrir, acha os guardiões que ficaram rodando
//! ([`achar_guardados`]), que voltam a ser sessões com a mesma tela.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use nucleo::tipos::PtyInfo;

use crate::comum::{self, DoGuardiao, MODO_TUBO, ParaGuardiao, Spec, UnixStream};
use crate::processo::{DoProcesso, Processo};

/// Quanto esperar o guardião abrir a sessão.
const ESPERA_ABRIR: Duration = Duration::from_secs(20);
/// Quanto esperar a primeira mensagem de um guardião achado (senão ele é dado como morto).
const ESPERA_OLA: Duration = Duration::from_secs(3);

/// Primeira mensagem do guardião: quem ele é.
#[derive(Clone, Debug, PartialEq)]
pub struct Ola {
    pub pid: u32,
    pub info: Option<PtyInfo>,
    pub cols: u16,
    pub rows: u16,
    pub tubo: bool,
}

enum EstadoOla {
    Esperando,
    Veio(Box<Ola>),
    Falhou,
}

#[derive(Default)]
struct Entrega {
    destino: Option<Box<dyn FnMut(DoProcesso) + Send>>,
    guardados: Vec<DoProcesso>,
    fim: Option<i32>,
}

impl Entrega {
    fn entregar(&mut self, m: DoProcesso) {
        match self.destino.as_mut() {
            Some(d) => d(m),
            None => self.guardados.push(m),
        }
    }
}

/// Processo que fala com um guardião. Guarda o que chega antes de o gerente ligar a saída.
pub struct Conexao {
    pid: u32,
    escrita: Mutex<Option<UnixStream>>,
    solto: AtomicBool,
    ola: Mutex<EstadoOla>,
    veio_ola: Condvar,
    entrega: Mutex<Entrega>,
}

fn trava<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Conexao {
    /// Conecta no socket do guardião (subindo: tenta de novo por um instante).
    pub fn conectar(caminho: &Path, pid: u32) -> io::Result<Arc<Conexao>> {
        let mut tentativa = 0;
        let sock = loop {
            match UnixStream::connect(caminho) {
                Ok(s) => break s,
                Err(e) if tentativa >= 20 => return Err(e),
                Err(_) => {
                    tentativa += 1;
                    thread::sleep(Duration::from_millis(100));
                }
            }
        };
        let _ = sock.set_write_timeout(Some(Duration::from_secs(5)));
        let leitura = sock.try_clone()?;
        let c = Arc::new(Conexao {
            pid,
            escrita: Mutex::new(Some(sock)),
            solto: AtomicBool::new(false),
            ola: Mutex::new(EstadoOla::Esperando),
            veio_ola: Condvar::new(),
            entrega: Mutex::new(Entrega::default()),
        });
        let c2 = c.clone();
        thread::spawn(move || c2.ler(leitura));
        Ok(c)
    }

    fn ler(&self, leitura: UnixStream) {
        let r = BufReader::new(leitura);
        for linha in r.split(b'\n') {
            let Ok(linha) = linha else { break };
            let Ok(m) = serde_json::from_slice::<DoGuardiao>(&linha) else { continue };
            match m {
                DoGuardiao::Ola { pid, info, cols, rows, modo } => {
                    let ola = Ola { pid, info: info.map(|i| *i), cols: if cols == 0 { 100 } else { cols }, rows: if rows == 0 { 30 } else { rows }, tubo: modo.as_deref() == Some(MODO_TUBO) };
                    *trava(&self.ola) = EstadoOla::Veio(Box::new(ola));
                    self.veio_ola.notify_all();
                }
                DoGuardiao::Tela { d } | DoGuardiao::Dados { d } => {
                    if !d.is_empty() {
                        let mut e = trava(&self.entrega);
                        if e.fim.is_none() {
                            e.entregar(DoProcesso::Dados(d));
                        }
                    }
                }
                DoGuardiao::Fim { code } => self.terminar(code),
            }
        }
        {
            let mut o = trava(&self.ola);
            if matches!(*o, EstadoOla::Esperando) {
                *o = EstadoOla::Falhou;
            }
        }
        self.veio_ola.notify_all();
        // o guardião sumiu sem avisar o fim (morto à força): a sessão acabou
        if !self.solto.load(Ordering::SeqCst) {
            self.terminar(-1);
        }
    }

    fn terminar(&self, code: i32) {
        let mut e = trava(&self.entrega);
        if e.fim.is_some() {
            return;
        }
        e.fim = Some(code);
        self.enviar(&ParaGuardiao::Ok);
        e.entregar(DoProcesso::Fim(code));
    }

    fn enviar(&self, m: &ParaGuardiao) {
        let mut w = trava(&self.escrita);
        if let Some(s) = w.as_mut()
            && s.write_all(comum::linha(m).as_bytes()).is_err()
        {
            // conexão quebrada: a leitura vê o fim
        }
    }

    /// Espera a primeira mensagem do guardião.
    pub fn esperar_ola(&self, ate: Duration) -> Option<Ola> {
        let limite = Instant::now() + ate;
        let mut o = trava(&self.ola);
        loop {
            match &*o {
                EstadoOla::Veio(ola) => return Some((**ola).clone()),
                EstadoOla::Falhou => return None,
                EstadoOla::Esperando => {}
            }
            let falta = limite.saturating_duration_since(Instant::now());
            if falta.is_zero() {
                return None;
            }
            o = self.veio_ola.wait_timeout(o, falta).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

impl Processo for Conexao {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn escrever(&self, dados: &str) {
        self.enviar(&ParaGuardiao::Escrever { d: dados.to_string() });
    }

    fn redimensionar(&self, cols: u16, rows: u16) {
        self.enviar(&ParaGuardiao::Redimensionar { c: cols, r: rows });
    }

    fn matar(&self) {
        self.enviar(&ParaGuardiao::Encerrar);
    }

    fn registrar(&self, info: &PtyInfo) {
        self.enviar(&ParaGuardiao::Info { info: Box::new(info.clone()) });
    }

    fn soltar(&self) {
        self.solto.store(true, Ordering::SeqCst);
        if let Some(s) = trava(&self.escrita).take() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }

    fn ligar(&self, destino: Box<dyn FnMut(DoProcesso) + Send>) {
        let mut e = trava(&self.entrega);
        e.destino = Some(destino);
        for m in std::mem::take(&mut e.guardados) {
            e.entregar(m);
        }
    }
}

/// Fecha no exec os descritores herdados (fora 0, 1 e 2): o guardião e o processo dele não seguram o que o app tinha
/// aberto. Só marca (CLOSE_RANGE_CLOEXEC): o tubo de erro do próprio `Command` continua funcionando.
#[cfg(unix)]
pub(crate) fn fechar_herdados_no_exec() {
    const CLOSE_RANGE_CLOEXEC: libc::c_uint = 1 << 2;
    // SAFETY: chamada de sistema sem memória envolvida; falhar (núcleo antigo) só deixa como estava.
    unsafe {
        libc::syscall(libc::SYS_close_range, 3 as libc::c_uint, libc::c_uint::MAX, CLOSE_RANGE_CLOEXEC);
    }
}

/// Abre a sessão por um guardião: `<comando> rodar`, numa sessão própria (Ctrl+C no terminal do app não chega nele),
/// com o pedido pelo stdin. Espera ele subir: o PID do processo vem dele.
pub fn abrir_guardiao(comando: &[OsString], spec: &Spec) -> io::Result<Arc<Conexao>> {
    let (programa, resto) = comando.split_first().ok_or_else(|| io::Error::other(tr!("sem o comando do guardião")))?;
    comum::criar_pasta(&spec.dir)?;
    #[cfg(windows)]
    let programa = &copia_do_programa(Path::new(programa), &spec.dir).map(PathBuf::into_os_string).unwrap_or_else(|_| programa.clone());
    let log = comum::abrir_privado(fs::OpenOptions::new().append(true).create(true), &spec.dir.join("guardiao.log"))?;
    let mut cmd = Command::new(programa);
    cmd.args(resto).arg("rodar").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::from(log));
    let mut filho = espalhar(&mut cmd, spec)?;
    let pedido = serde_json::to_vec(spec).map_err(io::Error::other)?;
    if let Some(mut stdin) = filho.stdin.take() {
        let _ = stdin.write_all(&pedido);
    }
    let stdout = filho.stdout.take().ok_or_else(|| io::Error::other(tr!("o guardião não abriu")))?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut l = String::new();
        let _ = BufReader::new(stdout).read_line(&mut l);
        let _ = tx.send(l);
    });
    let resposta = rx.recv_timeout(ESPERA_ABRIR);
    let pid_guardiao = filho.id();
    // o guardião segue sozinho; esta thread só colhe o processo quando ele sair (sem zumbi)
    thread::spawn(move || {
        let _ = filho.wait();
    });
    let linha = match resposta {
        Ok(l) => l,
        Err(_) => {
            // não respondeu: encerra o guardião que este app acabou de abrir (pelo PID dele)
            crate::filho::matar_pid(pid_guardiao);
            return Err(io::Error::other(tr!("o guardião não respondeu")));
        }
    };
    let linha = linha.trim();
    if let Ok(pid) = linha.parse::<u32>()
        && pid > 0
    {
        return Conexao::conectar(&comum::socket_de(&spec.dir, pid), pid);
    }
    let motivo = linha.strip_prefix("erro ").unwrap_or(tr!("o guardião não abriu o terminal"));
    Err(io::Error::other(if motivo.is_empty() { tr!("o guardião não abriu o terminal") } else { motivo }.to_string()))
}

/// No Windows, um executável em uso não pode ser trocado: se o guardião rodasse o próprio programa do app, atualizar
/// (ou recompilar) com uma sessão aberta falharia. Ele roda de uma cópia na pasta das sessões, uma por versão (o nome
/// leva o tamanho e a data do programa); as cópias de outras versões que nenhum guardião usa mais são apagadas (as em
/// uso o Windows não deixa apagar). Sem dar para copiar, fica o próprio programa.
#[cfg(windows)]
fn copia_do_programa(programa: &Path, dir: &Path) -> io::Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = fs::metadata(programa)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    meta.len().hash(&mut h);
    meta.modified()?.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0).hash(&mut h);
    let nome = format!("guardiao-{:016x}.exe", h.finish());
    let destino = dir.join(&nome);
    if !destino.is_file() {
        // copiada com outro nome e renomeada: outro app abrindo ao mesmo tempo nunca vê a cópia pela metade
        let temporario = dir.join(format!("{nome}.{}.tmp", std::process::id()));
        fs::copy(programa, &temporario)?;
        if fs::rename(&temporario, &destino).is_err() {
            let _ = fs::remove_file(&temporario);
            if !destino.is_file() {
                return Err(io::Error::other("não deu para copiar o programa do guardião"));
            }
        }
    }
    if let Ok(entradas) = fs::read_dir(dir) {
        for e in entradas.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n != nome && n.starts_with("guardiao-") && n.ends_with(".exe") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    Ok(destino)
}

/// Abre o guardião desligado do app: numa sessão própria, sem os descritores do app (Linux); sem janela de console, num
/// grupo próprio (o Ctrl+C do console do app não chega nele) e, se der, fora do job do app (o terminal que abriu o app
/// pode encerrar o job ao fechar), no Windows.
#[cfg(unix)]
fn espalhar(cmd: &mut Command, _spec: &Spec) -> io::Result<std::process::Child> {
    cmd.current_dir("/");
    // SAFETY: entre o fork e o exec só chamadas de sistema simples.
    unsafe {
        cmd.pre_exec(|| {
            rustix::process::setsid()?;
            fechar_herdados_no_exec();
            Ok(())
        });
    }
    cmd.spawn()
}

#[cfg(windows)]
fn espalhar(cmd: &mut Command, spec: &Spec) -> io::Result<std::process::Child> {
    use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
    cmd.current_dir(&spec.dir);
    let base = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    match cmd.creation_flags(base | CREATE_BREAKAWAY_FROM_JOB).spawn() {
        Ok(f) => Ok(f),
        // o job do app não deixa sair dele: o guardião fica no job (vive enquanto o job viver)
        Err(e) if e.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED as i32) => cmd.creation_flags(base).spawn(),
        Err(e) => Err(e),
    }
}

/// Um guardião que ficou rodando (o app fechou e abriu de novo), com a sessão dele.
pub struct Achado {
    pub conexao: Arc<Conexao>,
    pub info: PtyInfo,
    pub cols: u16,
    pub rows: u16,
}

/// Guardiões que ficaram rodando: conecta em cada um e devolve os que têm sessão. Os mortos são limpos (socket e
/// registro); os que nem chegaram a ser registrados por um app são encerrados.
pub fn achar_guardados(dir: &Path) -> Vec<Achado> {
    let Ok(entradas) = fs::read_dir(dir) else { return Vec::new() };
    let pids: Vec<u32> = entradas
        .flatten()
        .filter_map(|e| {
            let nome = e.file_name().to_string_lossy().into_owned();
            let n = nome.strip_suffix(".sock")?;
            (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then(|| n.parse().ok()).flatten()
        })
        .collect();
    let dir: PathBuf = dir.to_path_buf();
    let tarefas: Vec<_> = pids
        .into_iter()
        .map(|pid| {
            let dir = dir.clone();
            thread::spawn(move || achar_um(&dir, pid))
        })
        .collect();
    tarefas.into_iter().filter_map(|t| t.join().ok().flatten()).collect()
}

fn achar_um(dir: &Path, pid: u32) -> Option<Achado> {
    let limpar = || {
        let _ = fs::remove_file(comum::socket_de(dir, pid));
        let _ = fs::remove_file(comum::registro_de(dir, pid));
    };
    let Ok(c) = Conexao::conectar(&comum::socket_de(dir, pid), pid) else {
        // guardião morto: limpa o que sobrou dele
        limpar();
        return None;
    };
    let Some(ola) = c.esperar_ola(ESPERA_OLA) else {
        c.soltar();
        limpar();
        return None;
    };
    let Some(info) = ola.info else {
        // sessão que o app anterior nem chegou a registrar: não há como mostrar, então encerra
        c.matar();
        return None;
    };
    Some(Achado { conexao: c, info, cols: ola.cols, rows: ola.rows })
}
