//! O processo que o guardião segura: num pseudo-terminal (o terminal de verdade: o Claude Code ou o shell) ou num tubo
//! (a sessão nativa: stdin e stdout, sem pty; port de `nativo/tubo.ts`).

use std::fs::File;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

use rustix::fs::{Mode, OFlags};
use rustix::pty::OpenptFlags;
use rustix::termios::{InputModes, OptionalActions, Winsize};

use crate::comum::Spec;

/// O processo que o guardião segura.
pub(crate) type Filho = Child;
/// O lado mestre do pty (para redimensionar).
pub(crate) type Mestre = OwnedFd;

/// O processo aberto: por onde ler a saída, por onde escrever, (no pty) o mestre, para redimensionar, e como encerrá-lo.
pub(crate) struct Aberto {
    pub filho: Filho,
    pub leitura: File,
    pub escrita: File,
    pub mestre: Option<Mestre>,
    pub encerrador: Encerrador,
}

/// Encerra o processo do guardião: no pty, SIGHUP (como o node-pty); no tubo, SIGTERM.
pub(crate) struct Encerrador {
    pid: u32,
    tubo: bool,
}

impl Encerrador {
    pub fn encerrar(&self) {
        sinal(self.pid, if self.tubo { rustix::process::Signal::TERM } else { rustix::process::Signal::HUP });
    }
}

fn comando(spec: &Spec) -> Command {
    let mut cmd = Command::new(&spec.file);
    cmd.args(&spec.args).current_dir(&spec.cwd).env_clear().envs(&spec.env);
    cmd
}

fn tamanho(cols: u16, rows: u16) -> Winsize {
    Winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 }
}

/// Abre o processo num pty novo, como líder de uma sessão nova com o pty de terminal de controle.
pub(crate) fn abrir_pty(spec: &Spec) -> io::Result<Aberto> {
    let mestre = rustix::pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
    rustix::pty::grantpt(&mestre)?;
    rustix::pty::unlockpt(&mestre)?;
    let nome = rustix::pty::ptsname(&mestre, Vec::new())?;
    let escravo = rustix::fs::open(nome.as_c_str(), OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC, Mode::empty())?;
    rustix::termios::tcsetwinsize(&mestre, tamanho(spec.cols, spec.rows))?;
    // UTF-8 no modo canônico (apagar um caractere de vários bytes apaga ele inteiro), como o node-pty faz
    if let Ok(mut t) = rustix::termios::tcgetattr(&escravo) {
        t.input_modes |= InputModes::IUTF8;
        let _ = rustix::termios::tcsetattr(&escravo, OptionalActions::Now, &t);
    }
    let mut cmd = comando(spec);
    cmd.stdin(Stdio::from(escravo.try_clone()?)).stdout(Stdio::from(escravo.try_clone()?)).stderr(Stdio::from(escravo));
    // SAFETY: entre o fork e o exec só chamadas de sistema simples (máscara de sinais, setsid e ioctl).
    unsafe {
        cmd.pre_exec(|| {
            mascara_limpa();
            rustix::process::setsid()?;
            rustix::process::ioctl_tiocsctty(rustix::stdio::stdin())?;
            Ok(())
        });
    }
    let filho = cmd.spawn()?;
    drop(cmd);
    let leitura = File::from(mestre.try_clone()?);
    let escrita = File::from(mestre.try_clone()?);
    let encerrador = Encerrador { pid: filho.id(), tubo: false };
    Ok(Aberto { filho, leitura, escrita, mestre: Some(mestre), encerrador })
}

/// O processo começa sem sinais bloqueados (o guardião bloqueia o SIGTERM para a thread dele).
fn mascara_limpa() {
    // SAFETY: só a máscara de sinais da thread atual (no filho, entre o fork e o exec).
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::pthread_sigmask(libc::SIG_SETMASK, &set, std::ptr::null_mut());
    }
}

/// Abre o processo com stdin e stdout em tubos; o stderr vai para o do guardião (o log).
pub(crate) fn abrir_tubo(spec: &Spec) -> io::Result<Aberto> {
    let mut cmd = comando(spec);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
    // SAFETY: só a máscara de sinais, entre o fork e o exec.
    unsafe {
        cmd.pre_exec(|| {
            mascara_limpa();
            Ok(())
        });
    }
    let mut filho = cmd.spawn()?;
    let stdin = filho.stdin.take().ok_or_else(|| io::Error::other(tr!("o Claude Code não abriu")))?;
    let stdout = filho.stdout.take().ok_or_else(|| io::Error::other(tr!("o Claude Code não abriu")))?;
    let encerrador = Encerrador { pid: filho.id(), tubo: true };
    Ok(Aberto { filho, leitura: File::from(OwnedFd::from(stdout)), escrita: File::from(OwnedFd::from(stdin)), mestre: None, encerrador })
}

pub(crate) fn redimensionar(mestre: &impl AsFd, cols: u16, rows: u16) {
    let _ = rustix::termios::tcsetwinsize(mestre, tamanho(cols, rows));
}

/// Manda um sinal para um processo que este processo criou (o filho do guardião), pelo PID.
fn sinal(pid: u32, sinal: rustix::process::Signal) {
    if let Some(p) = rustix::process::Pid::from_raw(pid as i32) {
        let _ = rustix::process::kill_process(p, sinal);
    }
}

/// Encerra à força (SIGKILL) um processo, pelo PID.
pub(crate) fn matar_pid(pid: u32) {
    sinal(pid, rustix::process::Signal::KILL);
}

/// Pede para um processo sair (SIGTERM), pelo PID.
pub(crate) fn encerrar_pid(pid: u32) -> io::Result<()> {
    let p = rustix::process::Pid::from_raw(pid as i32).ok_or_else(|| io::Error::other("pid inválido"))?;
    rustix::process::kill_process(p, rustix::process::Signal::TERM).map_err(io::Error::from)
}

/// Espera o processo sair sem colher (o PID não é reaproveitado antes de o guardião marcar o fim).
pub(crate) fn esperar_sem_colher(filho: &Filho) {
    let pid = filho.id();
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

/// Depois que o processo saiu: no Linux o pty se fecha sozinho (a leitura vê o fim).
pub(crate) fn depois_de_sair(_mestre: Option<&Mestre>) {}
