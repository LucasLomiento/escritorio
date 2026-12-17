//! O processo que o guardião segura, no Windows: num pseudoconsole (ConPTY: o Claude Code ou o shell) ou num tubo (a
//! sessão nativa: stdin e stdout, sem console). O processo entra num Job Object do guardião antes de rodar: encerrar a
//! sessão encerra ele e tudo o que ele abriu, e se o guardião cair o sistema fecha o job e encerra tudo (o papel do
//! SIGHUP do pty no Linux).

use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList, OpenProcess, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION,
    PROCESS_TERMINATE, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::comum::Spec;

/// O processo que o guardião segura (no pseudoconsole, aberto aqui; no tubo, pelo `Command`).
pub(crate) enum Filho {
    Pty { pid: u32, processo: OwnedHandle },
    Tubo(Child),
}

impl Filho {
    pub fn id(&self) -> u32 {
        match self {
            Filho::Pty { pid, .. } => *pid,
            Filho::Tubo(c) => c.id(),
        }
    }

    fn handle(&self) -> RawHandle {
        match self {
            Filho::Pty { processo, .. } => processo.as_raw_handle(),
            Filho::Tubo(c) => c.as_raw_handle(),
        }
    }

    /// Espera o processo sair e devolve como saiu.
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        if let Filho::Tubo(c) = self {
            return c.wait();
        }
        let h = self.handle() as HANDLE;
        // SAFETY: o handle é deste processo e fica aberto enquanto `self` existir.
        unsafe {
            if WaitForSingleObject(h, INFINITE) != WAIT_OBJECT_0 {
                return Err(io::Error::last_os_error());
            }
            let mut code = 0u32;
            if GetExitCodeProcess(h, &mut code) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(ExitStatus::from_raw(code))
        }
    }
}

/// O pseudoconsole aberto (None depois de fechado), dividido entre o `Mestre` e o `Encerrador`.
type Console = Arc<Mutex<Option<HPCON>>>;

/// Tira o pseudoconsole da lista (só quem tirou fecha) e fecha numa thread: em versões antigas do Windows o fechamento
/// espera a saída ser lida, e quem lê pode estar esperando o trinco de quem chamou. Fechar manda o CTRL_CLOSE_EVENT
/// aos processos do console (o SIGHUP do Windows) e a leitura passa a ver o fim.
fn fechar_console(console: &Console) -> bool {
    let hpc = console.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(hpc) = hpc else { return false };
    std::thread::spawn(move || {
        // SAFETY: o pseudoconsole saiu da lista: só esta thread fecha.
        unsafe { ClosePseudoConsole(hpc) };
    });
    true
}

/// O pseudoconsole (para redimensionar e, depois que o processo sai, fechar: só então a leitura vê o fim).
pub(crate) struct Mestre {
    hpc: Console,
}

impl Drop for Mestre {
    fn drop(&mut self) {
        fechar_console(&self.hpc);
    }
}

/// O processo aberto: por onde ler a saída, por onde escrever, (no pty) o pseudoconsole e como encerrá-lo.
pub(crate) struct Aberto {
    pub filho: Filho,
    pub leitura: File,
    pub escrita: File,
    pub mestre: Option<Mestre>,
    pub encerrador: Encerrador,
}

/// Quanto o processo do pty tem para sair sozinho depois que o pseudoconsole fecha (o Claude Code apaga o registro da
/// sessão, como no SIGHUP do Linux) antes de o job ser encerrado.
const ESPERA_FECHAR_MS: u32 = 3000;

/// Encerra o processo do guardião e tudo o que ele abriu (o job), com o código que o Linux daria: 0 no pty (como o
/// node-pty, morto por sinal), 128 no tubo. No pty, antes fecha o pseudoconsole (o SIGHUP do Windows) e espera um pouco.
pub(crate) struct Encerrador {
    job: OwnedHandle,
    processo: OwnedHandle,
    codigo: u32,
    console: Option<Console>,
    /// Já pediu (no pty): a thread da espera encerra no fim; pedir de novo não adianta o fim.
    encerrando: AtomicBool,
}

impl Encerrador {
    /// Não bloqueia: quem chama segura o trinco do guardião. Pelos handles (não pelo PID), encerrar um processo que já
    /// saiu não atinge outro.
    pub fn encerrar(&self) {
        let Some(console) = &self.console else {
            terminar(&self.job, &self.processo, self.codigo);
            return;
        };
        if self.encerrando.swap(true, Ordering::SeqCst) {
            return;
        }
        let fechou = fechar_console(console);
        let (Ok(job), Ok(processo)) = (self.job.try_clone(), self.processo.try_clone()) else {
            terminar(&self.job, &self.processo, self.codigo);
            return;
        };
        let codigo = self.codigo;
        std::thread::spawn(move || {
            if fechou {
                // SAFETY: handle próprio desta thread.
                unsafe { WaitForSingleObject(processo.as_raw_handle() as HANDLE, ESPERA_FECHAR_MS) };
            }
            terminar(&job, &processo, codigo);
        });
    }
}

/// Encerra o job e o processo (que vai junto caso não tenha entrado no job); o que ele abriu e continua no job também.
fn terminar(job: &OwnedHandle, processo: &OwnedHandle, codigo: u32) {
    // SAFETY: handles abertos, emprestados por quem chamou.
    unsafe {
        TerminateJobObject(job.as_raw_handle() as HANDLE, codigo);
        TerminateProcess(processo.as_raw_handle() as HANDLE, codigo);
    }
}

fn erro_se(falhou: bool) -> io::Result<()> {
    if falhou { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Um job que encerra os processos dele quando o último handle fecha (o guardião sair, ou cair).
fn novo_job() -> io::Result<OwnedHandle> {
    // SAFETY: cria um job anônimo; a estrutura de limites é montada aqui e só lida pela chamada.
    unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        erro_se(h.is_null())?;
        let job = OwnedHandle::from_raw_handle(h as RawHandle);
        let mut limites: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limites.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        erro_se(
            SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &limites as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0,
        )?;
        Ok(job)
    }
}

/// Um tubo anônimo: (leitura, escrita).
fn tubo() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut r, mut w): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: as duas pontas são só saída; sem herança (atributos nulos).
    unsafe {
        erro_se(CreatePipe(&mut r, &mut w, std::ptr::null(), 0) == 0)?;
        Ok((OwnedHandle::from_raw_handle(r as RawHandle), OwnedHandle::from_raw_handle(w as RawHandle)))
    }
}

fn tamanho(cols: u16, rows: u16) -> COORD {
    COORD { X: cols.clamp(1, i16::MAX as u16) as i16, Y: rows.clamp(1, i16::MAX as u16) as i16 }
}

fn largo(s: &OsStr) -> io::Result<Vec<u16>> {
    let mut v: Vec<u16> = s.encode_wide().collect();
    if v.contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("caractere nulo no comando")));
    }
    v.push(0);
    Ok(v)
}

/// Um argumento na linha de comando do Windows (as regras do `CommandLineToArgvW` e do runtime do C, como o Rust faz).
fn citar(arg: &OsStr, sempre: bool, out: &mut Vec<u16>) -> io::Result<()> {
    let s: Vec<u16> = arg.encode_wide().collect();
    if s.contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("caractere nulo no comando")));
    }
    let especial = |c: u16| c == b' ' as u16 || c == b'\t' as u16 || c == b'"' as u16 || c == b'\n' as u16 || c == 0x0b;
    if !sempre && !s.is_empty() && !s.iter().copied().any(especial) {
        out.extend_from_slice(&s);
        return Ok(());
    }
    let barra = b'\\' as u16;
    out.push(b'"' as u16);
    let mut barras = 0usize;
    for c in s {
        if c == barra {
            barras += 1;
        } else {
            if c == b'"' as u16 {
                // as barras antes de uma aspa dobram, e a aspa vem escapada
                out.extend(std::iter::repeat_n(barra, barras + 1));
            }
            barras = 0;
        }
        out.push(c);
    }
    // as barras do fim dobram (vem a aspa de fechar depois)
    out.extend(std::iter::repeat_n(barra, barras));
    out.push(b'"' as u16);
    Ok(())
}

/// Um arquivo em lotes (`.bat`, `.cmd`): quem o roda é o `cmd.exe`.
pub(crate) fn e_lote(programa: &str) -> bool {
    std::path::Path::new(programa).extension().is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"))
}

/// O `cmd.exe` do sistema.
fn cmd_exe() -> std::path::PathBuf {
    let raiz = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::path::Path::new(&raiz).join(r"System32\cmd.exe")
}

/// `cmd.exe /d /s /c ""C:\uma pasta (x86)\npm.cmd" "run" "dev""`: com o `/s`, o cmd tira só as aspas de fora, e as de
/// dentro protegem os espaços, os parênteses e o `&`. Sem isto (o Windows monta a linha sozinho), um lote numa pasta
/// assim não roda.
fn linha_de_lote(spec: &Spec) -> io::Result<Vec<u16>> {
    let mut out = Vec::new();
    citar(cmd_exe().as_os_str(), true, &mut out)?;
    out.extend(" /d /s /c \"".encode_utf16());
    citar(OsStr::new(&spec.file), true, &mut out)?;
    for a in &spec.args {
        out.push(b' ' as u16);
        citar(OsStr::new(a), true, &mut out)?;
    }
    out.push(b'"' as u16);
    out.push(0);
    Ok(out)
}

fn linha_de_comando(spec: &Spec) -> io::Result<Vec<u16>> {
    if e_lote(&spec.file) {
        return linha_de_lote(spec);
    }
    let mut out = Vec::new();
    citar(OsStr::new(&spec.file), true, &mut out)?;
    for a in &spec.args {
        out.push(b' ' as u16);
        citar(OsStr::new(a), false, &mut out)?;
    }
    out.push(0);
    Ok(out)
}

/// O bloco de ambiente (`CHAVE=valor\0...\0\0`), em ordem alfabética sem diferença de maiúsculas, como o Windows pede.
fn bloco_de_ambiente(spec: &Spec) -> io::Result<Vec<u16>> {
    let mut pares: Vec<(&String, &String)> = spec.env.iter().filter(|(k, _)| !k.is_empty()).collect();
    pares.sort_by_key(|(k, _)| k.to_uppercase());
    let mut out = Vec::new();
    for (k, v) in pares {
        let par = format!("{k}={v}");
        if par.contains('\0') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("caractere nulo no ambiente")));
        }
        out.extend(par.encode_utf16());
        out.push(0);
    }
    if out.is_empty() {
        out.push(0);
    }
    out.push(0);
    Ok(out)
}

/// Abre o processo num pseudoconsole novo, dentro de um job (suspenso até entrar nele).
pub(crate) fn abrir_pty(spec: &Spec) -> io::Result<Aberto> {
    let comando = linha_de_comando(spec)?;
    let programa = if e_lote(&spec.file) { largo(cmd_exe().as_os_str())? } else { largo(OsStr::new(&spec.file))? };
    let pasta = largo(OsStr::new(&spec.cwd))?;
    let ambiente = bloco_de_ambiente(spec)?;
    // o pseudoconsole lê a entrada de `entrada_r` e escreve a saída em `saida_w`; o guardião usa as outras pontas
    let (entrada_r, entrada_w) = tubo()?;
    let (saida_r, saida_w) = tubo()?;
    let mut hpc: HPCON = 0;
    // SAFETY: as pontas do tubo são válidas; o pseudoconsole duplica as dele.
    let hr = unsafe { CreatePseudoConsole(tamanho(spec.cols, spec.rows), entrada_r.as_raw_handle() as HANDLE, saida_w.as_raw_handle() as HANDLE, 0, &mut hpc) };
    if hr < 0 {
        return Err(io::Error::from_raw_os_error(hr));
    }
    let mestre = Mestre { hpc: Arc::new(Mutex::new(Some(hpc))) };
    drop(entrada_r);
    drop(saida_w);
    let job = novo_job()?;

    // SAFETY: a lista de atributos vive até o fim do bloco (em u64, alinhada); as estruturas são montadas aqui; os
    // handles devolvidos pelo CreateProcessW passam a ser donos (OwnedHandle) ou são fechados logo.
    unsafe {
        let mut tam = 0usize;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut tam);
        let mut lista = vec![0u64; tam.div_ceil(8).max(1)];
        let lista_ptr = lista.as_mut_ptr() as *mut c_void;
        erro_se(InitializeProcThreadAttributeList(lista_ptr, 1, 0, &mut tam) == 0)?;
        let r = UpdateProcThreadAttribute(lista_ptr, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, hpc as *const c_void, std::mem::size_of::<HPCON>(), std::ptr::null_mut(), std::ptr::null());
        if r == 0 {
            let e = io::Error::last_os_error();
            DeleteProcThreadAttributeList(lista_ptr);
            return Err(e);
        }
        let mut si: STARTUPINFOEXW = std::mem::zeroed();
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        // stdin/stdout/stderr nulos: o processo usa o pseudoconsole, não o que o guardião herdou
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.lpAttributeList = lista_ptr;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let mut comando = comando;
        let ok = CreateProcessW(
            programa.as_ptr(),
            comando.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
            ambiente.as_ptr() as *const c_void,
            pasta.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        );
        let e = io::Error::last_os_error();
        DeleteProcThreadAttributeList(lista_ptr);
        drop(lista);
        if ok == 0 {
            return Err(e);
        }
        let processo = OwnedHandle::from_raw_handle(pi.hProcess as RawHandle);
        let thread = OwnedHandle::from_raw_handle(pi.hThread as RawHandle);
        // dentro do job antes de rodar: nada do que ele abrir escapa
        AssignProcessToJobObject(job.as_raw_handle() as HANDLE, pi.hProcess);
        ResumeThread(thread.as_raw_handle() as HANDLE);
        drop(thread);
        let encerrador = Encerrador { job, processo: processo.try_clone()?, codigo: 0, console: Some(mestre.hpc.clone()), encerrando: AtomicBool::new(false) };
        Ok(Aberto {
            filho: Filho::Pty { pid: pi.dwProcessId, processo },
            leitura: File::from(saida_r),
            escrita: File::from(entrada_w),
            mestre: Some(mestre),
            encerrador,
        })
    }
}

/// Abre o processo com stdin e stdout em tubos (sem console); o stderr vai para o do guardião (o log).
pub(crate) fn abrir_tubo(spec: &Spec) -> io::Result<Aberto> {
    let mut cmd = Command::new(&spec.file);
    cmd.args(&spec.args).current_dir(&spec.cwd).env_clear().envs(&spec.env);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).creation_flags(CREATE_NO_WINDOW);
    let job = novo_job()?;
    let mut filho = cmd.spawn()?;
    // SAFETY: handles válidos (o job e o processo que acabou de abrir).
    unsafe { AssignProcessToJobObject(job.as_raw_handle() as HANDLE, filho.as_raw_handle() as HANDLE) };
    let stdin = filho.stdin.take().ok_or_else(|| io::Error::other(tr!("o Claude Code não abriu")))?;
    let stdout = filho.stdout.take().ok_or_else(|| io::Error::other(tr!("o Claude Code não abriu")))?;
    // SAFETY: o handle do processo é válido enquanto `filho` existir; a cópia passa a ter dono próprio.
    let processo = unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(filho.as_raw_handle()) }.try_clone_to_owned()?;
    let encerrador = Encerrador { job, processo, codigo: 128, console: None, encerrando: AtomicBool::new(false) };
    Ok(Aberto {
        filho: Filho::Tubo(filho),
        leitura: File::from(OwnedHandle::from(stdout)),
        escrita: File::from(OwnedHandle::from(stdin)),
        mestre: None,
        encerrador,
    })
}

pub(crate) fn redimensionar(mestre: &Mestre, cols: u16, rows: u16) {
    if let Some(hpc) = *mestre.hpc.lock().unwrap_or_else(|e| e.into_inner()) {
        // SAFETY: pseudoconsole aberto (sai da lista antes de fechar).
        unsafe { ResizePseudoConsole(hpc, tamanho(cols, rows)) };
    }
}

/// Espera o processo sair. O handle continua aberto (o PID não é reaproveitado antes de o guardião marcar o fim).
pub(crate) fn esperar_sem_colher(filho: &Filho) {
    // SAFETY: handle deste processo, aberto enquanto `filho` existir.
    unsafe { WaitForSingleObject(filho.handle() as HANDLE, INFINITE) };
}

/// Depois que o processo saiu: fecha o pseudoconsole (até lá a leitura não vê o fim).
pub(crate) fn depois_de_sair(mestre: Option<&Mestre>) {
    if let Some(m) = mestre {
        fechar_console(&m.hpc);
    }
}

fn terminar_pid(pid: u32, codigo: u32) -> io::Result<()> {
    // SAFETY: abre o processo pelo PID só para encerrá-lo e fecha o handle em seguida.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        erro_se(h.is_null())?;
        let h = OwnedHandle::from_raw_handle(h as RawHandle);
        erro_se(TerminateProcess(h.as_raw_handle() as HANDLE, codigo) == 0)
    }
}

/// Encerra à força um processo, pelo PID.
pub(crate) fn matar_pid(pid: u32) {
    let _ = terminar_pid(pid, 1);
}

/// Pede para um processo sair, pelo PID. O Windows não tem um "por favor saia" para um processo de outro console: é o
/// mesmo que encerrar.
pub(crate) fn encerrar_pid(pid: u32) -> io::Result<()> {
    terminar_pid(pid, 1)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn citado(a: &str) -> String {
        let mut v = Vec::new();
        citar(OsStr::new(a), false, &mut v).unwrap();
        String::from_utf16(&v).unwrap()
    }

    #[test]
    fn argumentos_citados_como_o_windows_le() {
        assert_eq!(citado("simples"), "simples");
        assert_eq!(citado(""), "\"\"");
        assert_eq!(citado("com espaço"), "\"com espaço\"");
        assert_eq!(citado(r#"diz "oi""#), r#""diz \"oi\"""#);
        assert_eq!(citado(r"C:\pasta com espaço\"), r#""C:\pasta com espaço\\""#);
        assert_eq!(citado(r"a\\b"), r"a\\b");
    }
}
