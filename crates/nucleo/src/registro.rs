//! Registro de sessões ABERTAS do Claude Code: `<configDir>/sessions/<pid>.json`.
//! O arquivo existe enquanto o processo vive. Fora do Docker também confirmamos o PID
//! (um arquivo pode sobrar se o processo morrer sem limpar); no Docker os PIDs são do host.
//! Port de `server/sources/registry.ts`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::PathBuf;

use serde_json::Value;

use crate::atividade::describe_waiting_for;
use crate::cauda::ms_de;
use crate::js;
use crate::tipos::{AgentStatus, Ms};

#[derive(Clone, Debug, PartialEq)]
pub struct RegistryEntry {
    pub pid: i64,
    pub session_id: String,
    pub cwd: String,
    pub started_at: Option<Ms>,
    pub version: Option<String>,
    pub kind: Option<String>,
    pub entrypoint: Option<String>,
    pub name: Option<String>,
    /// 'busy' | 'idle' | 'waiting' | 'shell' (versões antigas não têm; 'shell' = ocioso com shell em segundo plano).
    pub status: Option<String>,
    pub waiting_for: Option<String>,
    /// Agente customizado da sessão (`claude --agent frinus`).
    pub agent: Option<String>,
    pub updated_at: Option<Ms>,
    pub status_updated_at: Option<Ms>,
}

/// Texto aparado e não vazio.
fn texto(v: Option<&Value>) -> Option<String> {
    let s = js::trim(v?.as_str()?);
    (!s.is_empty()).then(|| s.to_string())
}

fn numero(v: Option<&Value>) -> Option<f64> {
    v?.as_f64().filter(|f| f.is_finite())
}

/// Valida o JSON de um registro. Campos essenciais ausentes -> None.
pub fn parse_registry_entry(raw: &str) -> Option<RegistryEntry> {
    let j: Value = serde_json::from_str(raw).ok()?;
    let j = j.as_object()?;
    let ms = |k: &str| numero(j.get(k)).map(|f| f as Ms);
    let t = |k: &str| texto(j.get(k));
    Some(RegistryEntry {
        pid: numero(j.get("pid"))? as i64,
        session_id: t("sessionId")?,
        cwd: t("cwd")?,
        started_at: ms("startedAt"),
        version: t("version"),
        kind: t("kind"),
        entrypoint: t("entrypoint"),
        name: t("name"),
        status: t("status"),
        waiting_for: t("waitingFor"),
        agent: t("agent"),
        updated_at: ms("updatedAt"),
        status_updated_at: ms("statusUpdatedAt"),
    })
}

/// Primeira versão do Claude Code sabidamente gravando "shell" no registro (ocioso com shell em segundo plano).
/// Dela em diante, "idle" é a palavra final sobre shells: nada em segundo plano rodando.
pub const SHELL_STATUS_VERSION: &str = "2.1.292";

/// Compara versões "x.y.z" (sufixos como "-beta" são ignorados). Negativo, zero ou positivo, como no TS.
pub fn compare_versions(a: &str, b: &str) -> i64 {
    let partes = |s: &str| -> Vec<i64> { s.split(['.', '-']).take(3).map(|x| js::parse_int(x).unwrap_or(0)).collect() };
    let (pa, pb) = (partes(a), partes(b));
    for i in 0..3 {
        let (x, y) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if x != y {
            return x - y;
        }
    }
    0
}

/// Status do registro -> status do personagem.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegistryStatus {
    /// None = desconhecido; o transcript decide.
    pub status: Option<AgentStatus>,
    pub waiting_for: Option<String>,
}

pub fn registry_status(e: &RegistryEntry) -> RegistryStatus {
    let status = |s| RegistryStatus { status: Some(s), waiting_for: None };
    match e.status.as_deref() {
        Some("busy") => status(AgentStatus::Working),
        Some("idle") => status(AgentStatus::Idle),
        // Ocioso, mas com shell(s) em segundo plano rodando (monitores não contam): esperando o shell.
        Some("shell") => status(AgentStatus::Shell),
        Some("waiting") => RegistryStatus { status: Some(AgentStatus::Waiting), waiting_for: Some(describe_waiting_for(e.waiting_for.as_deref())) },
        _ => RegistryStatus::default(),
    }
}

/// O processo existe? (`kill(pid, 0)`; EPERM conta como vivo: o processo existe, só não é nosso.)
#[cfg(unix)]
pub fn pid_alive(pid: i64) -> bool {
    let Ok(p) = libc::pid_t::try_from(pid) else { return false };
    // SAFETY: o sinal 0 não é enviado; o kill só confere se o processo existe e se poderíamos sinalizá-lo.
    let r = unsafe { libc::kill(p, 0) };
    r == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// O processo existe e não saiu? (No Windows o PID de um processo que saiu continua "aberto" enquanto alguém segura um
/// handle dele: por isso confere o fim, não só a abertura. Sem acesso para abrir, conta como vivo: ele existe.)
#[cfg(windows)]
pub fn pid_alive(pid: i64) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let Ok(pid) = u32::try_from(pid) else { return false };
    if pid == 0 {
        return false;
    }
    // SAFETY: abre o processo só para consultar e fecha o handle em seguida.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let vivo = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        CloseHandle(h);
        vivo
    }
}

#[cfg(not(any(unix, windows)))]
pub fn pid_alive(_pid: i64) -> bool {
    true
}

/// Nome do erro como o Node informa (`err.code`).
pub(crate) fn codigo_do_erro(e: &io::Error) -> Option<&'static str> {
    #[cfg(unix)]
    if let Some(n) = e.raw_os_error() {
        let nome = match n {
            libc::ENOENT => "ENOENT",
            libc::EACCES => "EACCES",
            libc::EPERM => "EPERM",
            libc::ENOTDIR => "ENOTDIR",
            libc::ELOOP => "ELOOP",
            libc::EIO => "EIO",
            libc::EMFILE => "EMFILE",
            libc::ENFILE => "ENFILE",
            libc::ENAMETOOLONG => "ENAMETOOLONG",
            libc::ENOMEM => "ENOMEM",
            libc::EBUSY => "EBUSY",
            libc::EINVAL => "EINVAL",
            _ => return None,
        };
        return Some(nome);
    }
    match e.kind() {
        io::ErrorKind::NotFound => Some("ENOENT"),
        io::ErrorKind::PermissionDenied => Some("EACCES"),
        io::ErrorKind::NotADirectory => Some("ENOTDIR"),
        _ => None,
    }
}

/// Nomes de uma pasta em ordem de bytes (o `readdirSync` do Node devolve ordenado, como o libuv).
pub(crate) fn nomes_ordenados(dir: &std::path::Path) -> io::Result<Vec<OsString>> {
    let mut nomes = fs::read_dir(dir)?.filter_map(|e| e.ok().map(|e| e.file_name())).collect::<Vec<_>>();
    nomes.sort();
    Ok(nomes)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegistryPoll {
    pub entries: Vec<RegistryEntry>,
    pub ok: bool,
    pub error: Option<String>,
}

struct Cached {
    mtime_ms: f64,
    /// -1 = nunca lido com sucesso.
    size: i64,
    entry: Option<RegistryEntry>,
}

type Vivo = Box<dyn Fn(i64) -> bool + Send + Sync>;

pub struct RegistryReader {
    pub config_dir: PathBuf,
    sessions_dir: PathBuf,
    check_pid: bool,
    is_alive: Vivo,
    cache: HashMap<PathBuf, Cached>,
}

impl RegistryReader {
    /// `check_pid`: confere se o PID de cada sessão está vivo (fora do Docker).
    pub fn new(config_dir: impl Into<PathBuf>, check_pid: bool) -> Self {
        let config_dir = config_dir.into();
        Self { sessions_dir: config_dir.join("sessions"), config_dir, check_pid, is_alive: Box::new(pid_alive), cache: HashMap::new() }
    }

    /// Troca a conferência do PID (testes).
    pub fn with_is_alive(mut self, f: impl Fn(i64) -> bool + Send + Sync + 'static) -> Self {
        self.is_alive = Box::new(f);
        self
    }

    pub fn poll(&mut self) -> RegistryPoll {
        let nomes = match nomes_ordenados(&self.sessions_dir) {
            Ok(n) => n,
            Err(e) => {
                self.cache.clear();
                let error = match codigo_do_erro(&e) {
                    Some("ENOENT") => "pasta sessions/ não encontrada".to_string(),
                    code => format!("sessions/ ilegível ({})", code.unwrap_or("erro")),
                };
                return RegistryPoll { entries: Vec::new(), ok: false, error: Some(error) };
            }
        };
        let mut seen = std::collections::HashSet::new();
        let mut entries = Vec::new();
        for nome in nomes {
            if !nome.as_encoded_bytes().ends_with(b".json") {
                continue;
            }
            let file = self.sessions_dir.join(&nome);
            seen.insert(file.clone());
            let Ok(st) = fs::metadata(&file) else { continue };
            let (mtime_ms, size) = (ms_de(st.modified()), st.len() as i64);
            let mudou = self.cache.get(&file).is_none_or(|c| c.mtime_ms != mtime_ms || c.size != size);
            if mudou {
                let entry = fs::read(&file).ok().and_then(|b| parse_registry_entry(&String::from_utf8_lossy(&b)));
                match entry {
                    Some(entry) => {
                        self.cache.insert(file.clone(), Cached { mtime_ms, size, entry: Some(entry) });
                    }
                    // JSON inválido (arquivo sendo gravado): mantém a última versão boa e tenta de novo no próximo ciclo.
                    None => {
                        self.cache.entry(file.clone()).or_insert(Cached { mtime_ms: 0.0, size: -1, entry: None });
                    }
                }
            }
            let Some(e) = self.cache.get(&file).and_then(|c| c.entry.as_ref()) else { continue };
            if self.check_pid && !(self.is_alive)(e.pid) {
                continue;
            }
            entries.push(e.clone());
        }
        self.cache.retain(|f, _| seen.contains(f));
        RegistryPoll { entries, ok: true, error: None }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes::PastaTemp;
    use serde_json::json;
    use std::collections::HashSet;

    fn entry(pid: i64, extra: Value) -> String {
        let mut j = json!({ "pid": pid, "sessionId": format!("s-{pid}"), "cwd": "/projetos/app", "startedAt": 1, "kind": "interactive", "status": "idle" });
        for (k, v) in extra.as_object().unwrap() {
            if v.is_null() {
                j.as_object_mut().unwrap().remove(k);
            } else {
                j[k] = v.clone();
            }
        }
        j.to_string()
    }

    fn pasta() -> (PastaTemp, PathBuf) {
        let tmp = PastaTemp::nova();
        let sessions = tmp.dir.join("sessions");
        fs::create_dir(&sessions).unwrap();
        (tmp, sessions)
    }

    #[test]
    fn mapeia_busy_idle_waiting_shell() {
        let st = |extra| registry_status(&parse_registry_entry(&entry(1, extra)).unwrap());
        let s = |status| RegistryStatus { status: Some(status), waiting_for: None };
        assert_eq!(st(json!({ "status": "busy" })), s(AgentStatus::Working));
        assert_eq!(st(json!({ "status": "idle" })), s(AgentStatus::Idle));
        // Ocioso com shell em segundo plano rodando (Claude Code 2.1.292+).
        assert_eq!(st(json!({ "status": "shell" })), s(AgentStatus::Shell));
        assert_eq!(
            st(json!({ "status": "waiting", "waitingFor": "input needed" })),
            RegistryStatus { status: Some(AgentStatus::Waiting), waiting_for: Some("responder uma pergunta".into()) }
        );
        assert_eq!(
            st(json!({ "status": "waiting", "waitingFor": "Allow Bash(rm -rf x)?" })),
            RegistryStatus { status: Some(AgentStatus::Waiting), waiting_for: Some("aprovar uma permissão".into()) }
        );
        assert_eq!(st(json!({ "status": null })), RegistryStatus::default());
    }

    #[test]
    fn compara_versoes_do_claude_code() {
        assert_eq!(compare_versions("2.1.292", "2.1.292"), 0);
        assert!(compare_versions("2.1.300", "2.1.292") > 0);
        assert!(compare_versions("2.1.29", "2.1.292") < 0);
        assert!(compare_versions("2.2.0-beta", "2.1.999") > 0);
    }

    #[test]
    fn rejeita_registros_sem_os_campos_essenciais() {
        assert_eq!(parse_registry_entry(r#"{"pid":1}"#), None);
        assert_eq!(parse_registry_entry("não é json"), None);
        let e = parse_registry_entry(&entry(7, json!({ "agent": "frinus" }))).unwrap();
        assert_eq!((e.pid, e.session_id.as_str(), e.agent.as_deref()), (7, "s-7", Some("frinus")));
    }

    #[test]
    fn lista_sessoes_vivas_ignora_key_e_confere_o_pid_fora_do_docker() {
        let (tmp, sessions) = pasta();
        fs::write(sessions.join("10.json"), entry(10, json!({}))).unwrap();
        fs::write(sessions.join("11.json"), entry(11, json!({}))).unwrap();
        fs::write(sessions.join("10.abcdef.key"), "segredo").unwrap();
        let alive: HashSet<i64> = [10].into();
        let mut reader = RegistryReader::new(&tmp.dir, true).with_is_alive(move |pid| alive.contains(&pid));
        assert_eq!(reader.poll().entries.iter().map(|e| e.pid).collect::<Vec<_>>(), [10]);
        let mut docker = RegistryReader::new(&tmp.dir, false);
        let mut pids: Vec<i64> = docker.poll().entries.iter().map(|e| e.pid).collect();
        pids.sort();
        assert_eq!(pids, [10, 11]);
    }

    #[test]
    fn json_invalido_gravacao_em_andamento_mantem_a_ultima_versao_boa() {
        let (tmp, sessions) = pasta();
        let file = sessions.join("20.json");
        fs::write(&file, entry(20, json!({ "status": "busy" }))).unwrap();
        let mut reader = RegistryReader::new(&tmp.dir, false);
        assert_eq!(reader.poll().entries[0].status.as_deref(), Some("busy"));
        fs::write(&file, r#"{"pid":20,"sessionId":"s-20","cw"#).unwrap();
        assert_eq!(reader.poll().entries[0].status.as_deref(), Some("busy"));
        fs::write(&file, entry(20, json!({ "status": "idle", "extra": "x" }))).unwrap();
        assert_eq!(reader.poll().entries[0].status.as_deref(), Some("idle"));
        fs::remove_file(&file).unwrap();
        assert!(reader.poll().entries.is_empty());
    }

    #[test]
    fn pasta_sessions_ausente_e_reportada_como_fonte_com_problema() {
        let (tmp, _) = pasta();
        let mut reader = RegistryReader::new(tmp.dir.join("nada"), false);
        let p = reader.poll();
        assert!(!p.ok);
        assert!(p.entries.is_empty());
        assert_eq!(p.error.as_deref(), Some("pasta sessions/ não encontrada"));
    }
}
