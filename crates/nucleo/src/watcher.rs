//! Fonte de agentes do Claude Code. Observa as sessões ABERTAS em todas as contas e alimenta o [`Office`]: registro de
//! sessões (status), transcript da sessão (atividades, tarefas, números) e subagentes (arquivos em
//! `<sessão>/subagents/`, inclusive os de workflows). Port de `server/sources/watcher.ts`.
//!
//! O ciclo (~1 s) toca só nos registros de sessão, nos transcripts das sessões abertas e nas pastas subagents/ delas.
//! O `fs.watch` do TS (só um acelerador) fica de fora: quem chama decide o intervalo. A leitura do começo dos
//! transcripts longos, que no TS corria em segundo plano depois do ciclo, fica numa fila processada por
//! [`ClaudeWatcher::idle`] (a fachada chama no fim de cada ciclo).
//!
//! Fora deste port: a fonte do Codex e os eventos do GitHub (sinal `github` do transcript).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use indexmap::{IndexMap, IndexSet};
use regex::Regex;

use crate::atividade::special;
use crate::cauda::{FileTail, ms_de};
use crate::contas::Contas;
use crate::js::{self, re};
use crate::log;
use crate::modelo::office::{MainInput, Office, Opcoes, ShellDoneInput, SubInput, TranscriptSummary};
use crate::registro::{RegistryEntry, RegistryReader, registry_status};
use crate::shells::{SHELL_FALLBACK_MAX_AGE_MS, ShellFinish, ShellRef, ShellTracker, to_shell_job};
use crate::subagentes::{
    BOOT_RECENT_MS, IdleCheck, JournalAgent, PENDING_TOOL_TIMEOUT_MS, SubagentFile, SubagentMeta, concluded_by_idle, list_subagent_files, parse_journal,
    read_subagent_meta, session_dir_of, subagent_role,
};
use crate::tipos::{AgentStatus, Ms, ShellJob, ShellKind, SourceInfo};
use crate::transcript::{
    LineResult, ParseContext, ScanOpts, ShellEvent, SpawnInfo, TranscriptSignal, TranscriptState, merge_prefix, parse_line, scan_prefix, title_of,
};

/// cwd -> nome da pasta em projects/ (todo caractere não alfanumérico vira "-").
pub fn encode_cwd(cwd: &str) -> String {
    let mut out = String::with_capacity(cwd.len());
    for c in cwd.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else {
            // O JS troca cada unidade UTF-16: um emoji vira "--".
            for _ in 0..c.len_utf16() {
                out.push('-');
            }
        }
    }
    out
}

/// Sem status no registro (versões antigas): deduz pelo transcript.
fn status_from_transcript(state: &TranscriptState, now: Ms) -> AgentStatus {
    if state.ended {
        return AgentStatus::Idle;
    }
    if state.last_at.is_some_and(|l| now - l < 90_000) { AgentStatus::Working } else { AgentStatus::Idle }
}

/// Aplica um sinal ao rastreador de shells; devolve o término de um job, quando houver.
fn apply_shell_signal(shells: &mut ShellTracker, owner: &str, sig: &TranscriptSignal, at: Ms) -> Option<ShellFinish> {
    match sig {
        TranscriptSignal::ShellStart(s) => {
            shells.start(owner, s);
            None
        }
        TranscriptSignal::ShellResult { tool_use_id, task_id, error, output } => {
            shells.result_com_saida(tool_use_id, task_id.as_deref(), *error, output.as_deref(), at);
            None
        }
        TranscriptSignal::TurnEnd => {
            shells.end_foreground(Some(owner), at);
            None
        }
        TranscriptSignal::Notification { tool_use_id, task_id, status, summary } => {
            shells.notify(&ShellRef { tool_use_id: tool_use_id.clone(), task_id: task_id.clone() }, status.as_deref(), summary.as_deref(), at)
        }
        TranscriptSignal::Stopped { task_id } => shells.stop(task_id, at),
        _ => None,
    }
}

struct SubTracker {
    agent_id: String,
    id: String,
    file: SubagentFile,
    meta: Option<SubagentMeta>,
    tail: FileTail,
    state: TranscriptState,
    geracao: u64,
}

/// Tudo da sessão menos os subagentes (que são emprestados à parte).
struct Nucleo {
    key: String,
    dir: PathBuf,
    entry: RegistryEntry,
    session_id: String,
    transcript_path: Option<PathBuf>,
    next_resolve_at: Ms,
    tail: Option<FileTail>,
    state: TranscriptState,
    /// Muda a cada transcript (re)carregado: a leitura do começo só vale para o estado em que foi pedida.
    geracao: u64,
    custom_title_file: Option<String>,
    /// Arquivos de subagentes já vistos e fora do escritório: tamanho conhecido.
    known: HashMap<PathBuf, u64>,
    spawns: IndexMap<String, (SpawnInfo, String)>,
    launched: HashMap<String, (Option<String>, Option<String>)>,
    task_to_tool: HashMap<String, String>,
    run_to_tool: HashMap<String, String>,
    finished_tools: IndexSet<String>,
    finished_agents: IndexSet<String>,
    finished_runs: IndexSet<String>,
    journals: HashMap<String, (i64, IndexMap<String, JournalAgent>)>,
    /// Shells (Bash/Monitor) que o principal e os subagentes desta sessão estão esperando.
    shells: ShellTracker,
    workflow_agents: u64,
    last_sub_scan_at: Ms,
    /// A pasta de subagentes já foi varrida ao menos uma vez.
    scanned: bool,
    /// Quando a sessão deixou de aparecer no registro.
    missing_since: Option<Ms>,
}

struct SessionTracker {
    n: Nucleo,
    subs: IndexMap<String, SubTracker>,
}

enum Dono {
    Principal,
    Sub { agent_id: String, geracao: u64 },
}

/// Leitura do começo de um transcript longo (o `queuePrefix` do TS).
struct LeituraDoComeco {
    chave: String,
    geracao: u64,
    path: PathBuf,
    end: u64,
    skip: HashSet<String>,
    opts: ScanOpts,
    dono: Dono,
}

const MAX_SET: usize = 2_000;
/// Atividades recuperadas do começo do transcript do principal para a linha do tempo longa.
const PREFIX_HISTORY: usize = 120;
/// Tempo que uma sessão precisa ficar fora do registro para ser dada como encerrada.
const CLOSE_AFTER_MISSING_MS: Ms = 1_500;
/// Fim do transcript lido para saber se há ferramenta sem resultado.
const PENDING_PROBE_BYTES: u64 = 256 * 1024;

static EXIT_CODE: LazyLock<Regex> = LazyLock::new(|| re(r"exit code (-?\d+)", "i"));

fn add_bounded(set: &mut IndexSet<String>, v: &str) {
    set.insert(v.to_string());
    if set.len() > MAX_SET {
        set.shift_remove_index(0);
    }
}

pub type Vivo = Arc<dyn Fn(i64) -> bool + Send + Sync>;

#[derive(Clone)]
pub struct WatcherOptions {
    /// No Docker os PIDs são do host: não confere se estão vivos.
    pub in_docker: bool,
    /// Quanto do fim de cada transcript é lido ao abrir a sessão (padrão 1 MB).
    pub tail_bytes: u64,
    /// Troca a conferência do PID (testes).
    pub is_alive: Option<Vivo>,
}

impl Default for WatcherOptions {
    fn default() -> Self {
        Self { in_docker: false, tail_bytes: 1024 * 1024, is_alive: None }
    }
}

pub struct ClaudeWatcher {
    readers: IndexMap<PathBuf, RegistryReader>,
    sessions: IndexMap<String, SessionTracker>,
    source_info: HashMap<PathBuf, SourceInfo>,
    opts: WatcherOptions,
    now: Ms,
    fila: Vec<LeituraDoComeco>,
    geracao: u64,
}

/// O que as funções do ciclo compartilham (o `this` do TS, menos as sessões).
struct Ciclo<'a> {
    now: Ms,
    tail_bytes: u64,
    fila: &'a mut Vec<LeituraDoComeco>,
    geracao: &'a mut u64,
}

impl Ciclo<'_> {
    fn nova_geracao(&mut self) -> u64 {
        *self.geracao += 1;
        *self.geracao
    }
}

impl ClaudeWatcher {
    pub fn new(opts: WatcherOptions) -> Self {
        Self {
            readers: IndexMap::new(),
            sessions: IndexMap::new(),
            source_info: HashMap::new(),
            opts,
            now: 0,
            fila: Vec::new(),
            geracao: 0,
        }
    }

    /// Reconstrói as sessões abertas sem gerar avisos (o feed sai em ordem cronológica).
    pub fn boot(&mut self, office: &mut Office, contas: &Contas, now: Ms) {
        office.begin_boot();
        self.poll_com(office, contas, now, true);
        office.end_boot();
    }

    /// Um ciclo de leitura.
    pub fn poll(&mut self, office: &mut Office, contas: &Contas, now: Ms) {
        self.poll_com(office, contas, now, false);
    }

    /// As fontes (uma por conta), para `meta.sources`.
    pub fn sources(&self, contas: &Contas) -> Vec<SourceInfo> {
        contas
            .entries()
            .iter()
            .map(|e| {
                self.source_info.get(&e.dir).cloned().unwrap_or_else(|| SourceInfo {
                    label: e.id.clone(),
                    provider: None,
                    path: e.detected.config_dir.clone(),
                    sessions: 0,
                    ok: true,
                    error: None,
                })
            })
            .collect()
    }

    /// Caminho do transcript de um agente presente: principal = "<conta>:<pid>" (depois de /clear ou /resume, o
    /// transcript novo); subagente = "<sessionId>:<agentId>". None se o agente não é acompanhado.
    pub fn transcript_path_of(&self, agent_id: &str) -> Option<PathBuf> {
        if let Some(main) = self.sessions.get(agent_id) {
            return main.n.transcript_path.clone();
        }
        for t in self.sessions.values() {
            if !agent_id.starts_with(&format!("{}:", t.n.session_id)) {
                continue;
            }
            if let Some(sub) = t.subs.values().find(|s| s.id == agent_id) {
                return Some(sub.file.path.clone());
            }
        }
        None
    }

    /// Lê o começo dos transcripts longos pedidos nos ciclos anteriores (o `idle()` do TS espera a mesma fila).
    pub fn idle(&mut self, office: &mut Office) {
        let fila = std::mem::take(&mut self.fila);
        for job in fila {
            let prefix = match scan_prefix(&job.path, job.end, job.skip, &job.opts) {
                Ok(p) => p,
                Err(e) => {
                    log::aviso_uma_vez(&format!("prefix:{}", job.path.display()), &format!("Não foi possível ler o início de um transcript ({e})."));
                    continue;
                }
            };
            let Some(t) = self.sessions.get_mut(&job.chave) else { continue };
            let now = self.now;
            match job.dono {
                Dono::Principal => {
                    if t.n.geracao != job.geracao {
                        continue;
                    }
                    merge_prefix(&mut t.n.state, &prefix.state);
                    let forks = forks_de(&t.subs);
                    let key = t.n.key.clone();
                    for sig in &prefix.signals {
                        apply_signal(&mut t.n, &forks, office, &key, sig, now, true);
                    }
                    merge_older_shells(&mut t.n, &key, &prefix.shell_events, now);
                    if let Some(ct) = t.n.custom_title_file.clone()
                        && t.n.state.custom_title.is_none()
                    {
                        t.n.state.custom_title = Some(ct);
                    }
                    apply_main_summary(&t.n, office);
                    // A janela do fim (≈1 MB) pode cobrir só minutos de uma sessão longa: completa a linha do tempo.
                    office.merge_history(&key, &prefix.activities);
                }
                Dono::Sub { agent_id, geracao } => {
                    let Some(sub) = t.subs.get_mut(&agent_id).filter(|s| s.geracao == geracao) else { continue };
                    merge_prefix(&mut sub.state, &prefix.state);
                    apply_sub_summary(sub, office);
                    let id = sub.id.clone();
                    merge_older_shells(&mut t.n, &id, &prefix.shell_events, now);
                }
            }
        }
    }

    fn poll_com(&mut self, office: &mut Office, contas: &Contas, now: Ms, boot: bool) {
        self.now = now;
        office.set_now(now);
        let mut seen: HashSet<String> = HashSet::new();
        for acc in contas.entries() {
            if !self.readers.contains_key(&acc.dir) {
                let mut reader = RegistryReader::new(&acc.dir, !self.opts.in_docker);
                if let Some(f) = self.opts.is_alive.clone() {
                    reader = reader.with_is_alive(move |p| f(p));
                }
                self.readers.insert(acc.dir.clone(), reader);
            }
            let res = self.readers[&acc.dir].poll();
            self.source_info.insert(
                acc.dir.clone(),
                SourceInfo { label: acc.id.clone(), provider: None, path: acc.detected.config_dir.clone(), sessions: res.entries.len() as u32, ok: res.ok, error: res.error.clone() },
            );
            for entry in res.entries {
                let key = format!("{}:{}", acc.id, entry.pid);
                seen.insert(key.clone());
                self.sync_session(office, &key, &acc.id, &acc.dir, entry, boot);
            }
        }
        let keys: Vec<String> = self.sessions.keys().cloned().collect();
        let vivo = self.opts.is_alive.clone();
        let in_docker = self.opts.in_docker;
        for key in keys {
            let t = self.sessions.get_mut(&key).expect("existe");
            if seen.contains(&key) {
                t.n.missing_since = None;
                continue;
            }
            // Some do registro por um instante (arquivo sendo regravado)? Só fecha se continuar sumida. Com o processo já
            // encerrado não há o que esperar: fecha agora (senão, por uns segundos, a sessão que saiu parece viva).
            let desde = *t.n.missing_since.get_or_insert(now);
            let pid = t.n.entry.pid;
            let saiu = !in_docker && !vivo.as_ref().map_or_else(|| crate::registro::pid_alive(pid), |f| f(pid));
            if !boot && !saiu && now - desde < CLOSE_AFTER_MISSING_MS {
                continue;
            }
            // a primeira mensagem pode ter chegado ao transcript depois da última procura (que espera 3 s entre uma e
            // outra): procura de novo, para o agente ficar parado na sala com a conversa
            if t.n.transcript_path.is_none() && achar_transcript(&t.n).is_some() {
                office.conversa_gravada(&key);
            }
            self.sessions.shift_remove(&key);
            office.close_main(&key);
        }
    }

    fn sync_session(&mut self, office: &mut Office, key: &str, account_id: &str, dir: &Path, entry: RegistryEntry, boot: bool) {
        let now = self.now;
        let mut c = Ciclo { now, tail_bytes: self.opts.tail_bytes, fila: &mut self.fila, geracao: &mut self.geracao };
        if !self.sessions.contains_key(key) {
            let geracao = c.nova_geracao();
            self.sessions.insert(key.to_string(), new_tracker(key, dir, &entry, geracao));
            let st = registry_status(&entry);
            office.add_main(MainInput {
                id: key.to_string(),
                provider: None,
                account: account_id.to_string(),
                session_id: entry.session_id.clone(),
                cwd: entry.cwd.clone(),
                // o papel fica guardado: o do principal vai em português e é traduzido na hora de mostrar
                role: entry.agent.as_ref().map_or(tm!("Agente principal").to_string(), |a| trf!("Agente {tipo}", tipo = a)),
                started_at: entry.started_at.unwrap_or(now),
                status: st.status.unwrap_or(AgentStatus::Idle),
                waiting_for: st.waiting_for,
            });
        } else if self.sessions[key].n.session_id != entry.session_id {
            // /clear ou /resume no mesmo processo: mesmo personagem, transcript novo.
            for sub in self.sessions[key].subs.values() {
                office.complete_sub(&sub.id, false);
            }
            let geracao = c.nova_geracao();
            self.sessions.insert(key.to_string(), new_tracker(key, dir, &entry, geracao));
            office.switch_session(key, &entry.session_id);
        }
        let t = self.sessions.get_mut(key).expect("existe");
        t.n.entry = entry.clone();
        pump_main(&mut c, t, office);
        scan_subagents(&mut c, t, office, boot);
        pump_subs(&mut c, t, office);
        let st = registry_status(&entry);
        // Shells morrem com o processo: o que começou antes dele (sessão retomada) não está rodando.
        t.n.shells.prune(now, entry.started_at);
        t.n.shells.hold_foreground(st.status == Some(AgentStatus::Waiting), now);
        publish_shells(t, office);
        let mut status = st.status.unwrap_or_else(|| status_from_transcript(&t.n.state, now));
        // Ocioso com Bash em segundo plano ainda sem término no transcript = esperando o shell. Não dá para confiar no
        // "idle" do registro: a 2.1.292 gravava "shell" nesse caso, mas a 2.1.355 grava "idle" com a tarefa rodando (e as
        // antigas nunca gravaram "shell"). O término vem da `<task-notification>`, do TaskStop ou da idade.
        if status == AgentStatus::Idle && t.n.shells.has_background_shell(now, Some(SHELL_FALLBACK_MAX_AGE_MS)) {
            status = AgentStatus::Shell;
        }
        office.set_status(key, status, st.waiting_for.as_deref());
        office.fill_working_activity(key);
        office.fill_shell_activity(key);
    }
}

fn new_tracker(key: &str, dir: &Path, entry: &RegistryEntry, geracao: u64) -> SessionTracker {
    SessionTracker {
        n: Nucleo {
            key: key.to_string(),
            dir: dir.to_path_buf(),
            entry: entry.clone(),
            session_id: entry.session_id.clone(),
            transcript_path: None,
            next_resolve_at: 0,
            tail: None,
            state: TranscriptState::new(false),
            geracao,
            custom_title_file: None,
            known: HashMap::new(),
            spawns: IndexMap::new(),
            launched: HashMap::new(),
            task_to_tool: HashMap::new(),
            run_to_tool: HashMap::new(),
            finished_tools: IndexSet::new(),
            finished_agents: IndexSet::new(),
            finished_runs: IndexSet::new(),
            journals: HashMap::new(),
            shells: ShellTracker::new(),
            workflow_agents: 0,
            last_sub_scan_at: 0,
            scanned: false,
            missing_since: None,
        },
        subs: IndexMap::new(),
    }
}

fn forks_de(subs: &IndexMap<String, SubTracker>) -> HashSet<String> {
    subs.values().filter(|s| s.meta.as_ref().is_some_and(|m| m.fork)).map(|s| s.agent_id.clone()).collect()
}

/// Publica os shells de cada agente da sessão. Um shell em segundo plano de um subagente que já saiu continua
/// rodando: passa a aparecer no principal.
fn publish_shells(t: &SessionTracker, office: &mut Office) {
    let mut by_owner: HashMap<String, Vec<ShellJob>> = HashMap::new();
    for job in t.n.shells.list() {
        let mut owner = job.owner.clone();
        if owner != t.n.key && (!office.has(&owner) || office.is_sub_done(&owner)) {
            if !job.background {
                continue;
            }
            owner = t.n.key.clone();
        }
        by_owner.entry(owner).or_default().push(to_shell_job(&job));
    }
    office.set_shells(&t.n.key, by_owner.get(&t.n.key).map_or(&[][..], Vec::as_slice));
    for sub in t.subs.values() {
        office.set_shells(&sub.id, by_owner.get(&sub.id).map_or(&[][..], Vec::as_slice));
    }
}

/// Um shell em segundo plano terminou: atividade 'ShellDone' no dono (ou no principal, se o dono já saiu).
fn report_shell_done(n: &Nucleo, office: &mut Office, fin: &ShellFinish, live: bool) {
    let job = &fin.job;
    if job.kind != ShellKind::Shell || !job.background {
        return;
    }
    let mut owner = job.owner.clone();
    if !office.has(&owner) || (owner != n.key && office.is_sub_done(&owner)) {
        owner = n.key.clone();
    }
    let exit = fin.summary.as_deref().and_then(|s| EXIT_CODE.captures(s)).map(|c| c[1].to_string());
    let partes: Vec<String> = [exit.map(|e| trf!("Código de saída {codigo}", codigo = e)), job.command.clone()].into_iter().flatten().filter(|s| !s.is_empty()).collect();
    let detail = if partes.is_empty() { fin.summary.clone().filter(|s| !s.is_empty()) } else { Some(partes.join(" — ")) };
    let input = ShellDoneInput { id: job.task_id.clone().unwrap_or_else(|| job.tool_use_id.clone()), label: job.label.clone(), started_at: job.started_at, command: job.command.clone() };
    office.shell_done(&owner, &input, fin.outcome, fin.at, live, detail.as_deref());
}

// ---------------------------------------------------------------- transcript principal

fn resolve_transcript(c: &Ciclo, n: &mut Nucleo) -> Option<PathBuf> {
    if c.now < n.next_resolve_at {
        return None;
    }
    n.next_resolve_at = c.now + 3_000;
    achar_transcript(n)
}

/// `<conta>/projects/<pasta>/<sessão>.jsonl` (ou noutra pasta de `projects/`), se o Claude Code já gravou a conversa.
fn achar_transcript(n: &Nucleo) -> Option<PathBuf> {
    let name = format!("{}.jsonl", n.session_id);
    let projects = n.dir.join("projects");
    let expected = projects.join(encode_cwd(&n.entry.cwd)).join(&name);
    if expected.exists() {
        return Some(expected);
    }
    // Caminhos longos podem ser abreviados pelo Claude Code: procura pelo sessionId.
    for d in crate::registro::nomes_ordenados(&projects).unwrap_or_default() {
        let p = projects.join(d).join(&name);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn pump_main(c: &mut Ciclo, t: &mut SessionTracker, office: &mut Office) {
    if t.n.tail.is_none() {
        let Some(path) = resolve_transcript(c, &mut t.n) else { return };
        t.n.transcript_path = Some(path.clone());
        office.conversa_gravada(&t.n.key);
        load_main(c, t, office, &path);
        return;
    }
    for _ in 0..4 {
        let r = match t.n.tail.as_mut().expect("existe").read() {
            Ok(r) => r,
            Err(e) => {
                log::aviso_uma_vez(&format!("session:{}:{e}", t.n.key), &format!("Sessão {}: {e}", t.n.key));
                return;
            }
        };
        if r.reset {
            log::aviso(&format!("Transcript da sessão {} foi truncado/substituído; relendo.", t.n.key));
            let path = t.n.tail.as_ref().expect("existe").path.clone();
            load_main(c, t, office, &path);
            return;
        }
        apply_main_lines(c, t, office, &r.lines, true);
        if !r.lines.is_empty() {
            apply_main_summary(&t.n, office);
        }
        if !r.more {
            break;
        }
    }
}

/// Lê o fim do transcript (≈1 MB) e agenda a leitura do começo.
fn load_main(c: &mut Ciclo, t: &mut SessionTracker, office: &mut Office, path: &Path) {
    let mut tail = FileTail::new(path);
    let start = tail.seek_tail(c.tail_bytes);
    t.n.state = TranscriptState::new(start > 0);
    t.n.geracao = c.nova_geracao();
    let mut linhas: Vec<Vec<String>> = Vec::new();
    for _ in 0..64 {
        let Ok(r) = tail.read() else { break };
        let more = r.more;
        linhas.push(r.lines);
        if !more {
            break;
        }
    }
    t.n.tail = Some(tail);
    for l in linhas {
        apply_main_lines(c, t, office, &l, false);
    }
    t.n.custom_title_file = read_custom_title_file(&session_dir_of(path));
    if let Some(ct) = t.n.custom_title_file.clone()
        && t.n.state.custom_title.is_none()
    {
        t.n.state.custom_title = Some(ct);
    }
    apply_main_summary(&t.n, office);
    if start > 0 {
        c.fila.push(LeituraDoComeco {
            chave: t.n.key.clone(),
            geracao: t.n.geracao,
            path: path.to_path_buf(),
            end: start,
            skip: t.n.state.first_msg_ids.clone().unwrap_or_default(),
            opts: ScanOpts { id_prefix: t.n.key.clone(), keep_activities: PREFIX_HISTORY },
            dono: Dono::Principal,
        });
    }
}

/// Aplica um lote de linhas do principal. O Claude Code só grava a chamada de AskUserQuestion junto com a resposta:
/// se a pergunta chega no lote já respondida, ela vira "Recebeu a sua resposta".
fn apply_main_lines(c: &mut Ciclo, t: &mut SessionTracker, office: &mut Office, lines: &[String], live: bool) {
    let ctx = ParseContext::new(t.n.key.clone(), c.now);
    let mut results: Vec<LineResult> = lines.iter().map(|l| parse_line(&mut t.n.state, l, &ctx)).collect();
    let forks = forks_de(&t.subs);
    let key = t.n.key.clone();
    for r in &mut results {
        for a in &mut r.activities {
            if a.activity.kind == crate::tipos::ActivityKind::Ask && a.tool_use_id.as_ref().is_some_and(|id| !t.n.state.pending_tools.contains_key(id)) {
                let d = special::answered(a.activity.detail.as_deref());
                a.activity.kind = d.kind;
                a.activity.icon = d.icon.into();
                a.activity.text = d.text;
                if d.detail.is_some() {
                    a.activity.detail = d.detail;
                }
            }
        }
        apply_result(&mut t.n, &forks, office, &key, r, live);
    }
}

fn apply_main_summary(n: &Nucleo, office: &mut Office) {
    let s = &n.state;
    let mut stats = s.stats.clone();
    stats.subagents += n.workflow_agents;
    let summary = TranscriptSummary {
        title: title_of(s),
        tasks: s.tasks.clone(),
        stats,
        model: s.model.clone(),
        git_branch: s.git_branch.clone(),
        permission_mode: s.permission_mode.clone(),
        first_at: None,
        last_at: s.last_at,
    };
    office.apply_transcript(&n.key, &summary);
}

/// Shells em segundo plano que ficaram abertos no começo do arquivo: entram no rastreador, a não ser que a janela já
/// tenha mostrado o término deles.
fn merge_older_shells(n: &mut Nucleo, owner: &str, events: &[ShellEvent], now: Ms) {
    if events.is_empty() {
        return;
    }
    let mut older = ShellTracker::new();
    for e in events {
        apply_shell_signal(&mut older, owner, &e.signal, e.at);
    }
    if n.shells.merge(&older.open_background()) {
        n.shells.prune(now, n.entry.started_at);
    }
}

/// Aplica atividades e sinais de uma linha (do principal ou de um subagente).
fn apply_result(n: &mut Nucleo, forks: &HashSet<String>, office: &mut Office, agent_id: &str, r: &LineResult, live: bool) {
    // A fila já informou o fim deste shell ('ShellDone'): a entrega da mesma notificação vai só para o histórico.
    let reported = r.signals.iter().find_map(|s| match s {
        TranscriptSignal::Notification { tool_use_id, task_id, .. } => Some(n.shells.reported_recently(&ShellRef { tool_use_id: tool_use_id.clone(), task_id: task_id.clone() }, r.at)),
        _ => None,
    });
    let texto_resultado = special::background_result(None).text;
    for a in &r.activities {
        let current = a.current && !(reported == Some(true) && a.activity.text == texto_resultado);
        office.add_activity(agent_id, a.activity.clone(), current, Opcoes { feed: live, filler: false });
    }
    for sig in &r.signals {
        apply_signal(n, forks, office, agent_id, sig, r.at, live);
    }
}

fn apply_signal(n: &mut Nucleo, forks: &HashSet<String>, office: &mut Office, owner: &str, sig: &TranscriptSignal, at: Ms, live: bool) {
    if let Some(fin) = apply_shell_signal(&mut n.shells, owner, sig, at) {
        report_shell_done(n, office, &fin, live);
    }
    match sig {
        TranscriptSignal::Spawn(spawn) => {
            n.spawns.insert(spawn.tool_use_id.clone(), (spawn.clone(), owner.to_string()));
            if n.spawns.len() > MAX_SET {
                n.spawns.shift_remove_index(0);
            }
        }
        TranscriptSignal::Launched { tool_use_id, agent_id, run_id, task_id } => {
            n.launched.insert(tool_use_id.clone(), (agent_id.clone(), run_id.clone()));
            if let Some(t) = task_id {
                n.task_to_tool.insert(t.clone(), tool_use_id.clone());
            }
            if let Some(r) = run_id {
                n.run_to_tool.insert(r.clone(), tool_use_id.clone());
            }
        }
        TranscriptSignal::Finished { tool_use_id, agent_id, run_id, .. } => {
            finish_tool(n, tool_use_id);
            if let Some(a) = agent_id {
                add_bounded(&mut n.finished_agents, a);
            }
            if let Some(r) = run_id {
                add_bounded(&mut n.finished_runs, r);
            }
        }
        TranscriptSignal::Notification { tool_use_id, task_id, .. } => {
            let tool = tool_use_id.clone().or_else(|| task_id.as_ref().and_then(|t| n.task_to_tool.get(t).cloned()));
            if let Some(tool) = tool {
                finish_tool(n, &tool);
            } else if let Some(t) = task_id
                && forks.contains(t)
            {
                // fork do /btw: não nasce de uma chamada Agent, e o aviso vem com o id do próprio agente
                add_bounded(&mut n.finished_agents, t);
            }
        }
        TranscriptSignal::Stopped { task_id } => {
            if let Some(tool) = n.task_to_tool.get(task_id).cloned() {
                finish_tool(n, &tool);
            }
        }
        _ => {}
    }
}

fn finish_tool(n: &mut Nucleo, tool_use_id: &str) {
    add_bounded(&mut n.finished_tools, tool_use_id);
    if let Some((agent, run)) = n.launched.get(tool_use_id).cloned() {
        if let Some(a) = agent {
            add_bounded(&mut n.finished_agents, &a);
        }
        if let Some(r) = run {
            add_bounded(&mut n.finished_runs, &r);
        }
    }
}

// ---------------------------------------------------------------- subagentes

fn is_finished(n: &mut Nucleo, file: &SubagentFile, meta: Option<&SubagentMeta>) -> bool {
    if let Some(t) = meta.and_then(|m| m.tool_use_id.as_ref())
        && n.finished_tools.contains(t)
    {
        return true;
    }
    if n.finished_agents.contains(&file.agent_id) {
        return true;
    }
    if let Some(run) = &file.run_id {
        if n.finished_runs.contains(run) {
            return true;
        }
        if n.run_to_tool.get(run).is_some_and(|tool| n.finished_tools.contains(tool)) {
            return true;
        }
        if journal(n, run).get(&file.agent_id).is_some_and(|j| j.done) {
            return true;
        }
    }
    false
}

/// Fork que voltou a trabalhar: esquece o aviso de "concluído" da resposta anterior.
fn esquecer_conclusao(n: &mut Nucleo, sub: &SubTracker) {
    n.finished_agents.shift_remove(&sub.agent_id);
    if let Some(t) = sub.meta.as_ref().and_then(|m| m.tool_use_id.as_ref()) {
        n.finished_tools.shift_remove(t);
    }
}

fn journal(n: &mut Nucleo, run_id: &str) -> IndexMap<String, JournalAgent> {
    let Some(tp) = &n.transcript_path else { return IndexMap::new() };
    let path = session_dir_of(tp).join("subagents").join("workflows").join(run_id).join("journal.jsonl");
    let size = std::fs::metadata(&path).map_or(-1, |m| m.len() as i64);
    if let Some((s, agents)) = n.journals.get(run_id)
        && *s == size
    {
        return agents.clone();
    }
    let mut agents = IndexMap::new();
    if size >= 0
        && let Ok(b) = std::fs::read(&path)
    {
        agents = parse_journal(&String::from_utf8_lossy(&b));
    }
    n.journals.insert(run_id.to_string(), (size, agents.clone()));
    agents
}

fn scan_subagents(c: &mut Ciclo, t: &mut SessionTracker, office: &mut Office, boot: bool) {
    let Some(tp) = t.n.transcript_path.clone() else { return };
    let now = c.now;
    let busy = !matches!(t.n.entry.status.as_deref(), Some("idle" | "shell")) || !t.subs.is_empty();
    if !boot && !busy && now - t.n.last_sub_scan_at < 5_000 {
        return;
    }
    t.n.last_sub_scan_at = now;
    let files = list_subagent_files(&session_dir_of(&tp));
    let workflow_agents = files.iter().filter(|f| f.run_id.is_some()).count() as u64;
    if workflow_agents != t.n.workflow_agents {
        t.n.workflow_agents = workflow_agents;
        apply_main_summary(&t.n, office);
    }
    // Primeira varredura da sessão (boot ou sessão retomada): só entra quem foi escrito há pouco — ou quem ainda está
    // no meio de uma ferramenta.
    let first_scan = !t.n.scanned;
    for file in files {
        if t.subs.contains_key(&file.agent_id) {
            continue;
        }
        let Ok(st) = std::fs::metadata(&file.path) else { continue };
        let (size, mtime_ms) = (st.len(), ms_de(st.modified()));
        match t.n.known.get(&file.path).copied() {
            None => {
                let quieto = now as f64 - mtime_ms;
                if first_scan && quieto > BOOT_RECENT_MS as f64 && !maybe_still_running(&mut t.n, &file, quieto) && !fork_deste_processo(&t.n, &file, mtime_ms) {
                    t.n.known.insert(file.path.clone(), size);
                    continue;
                }
                open_sub(c, t, office, file, if first_scan { Modo::Replay } else { Modo::New });
            }
            Some(known) if size > known => open_sub(c, t, office, file, Modo::Regrown),
            Some(_) => {}
        }
    }
    t.n.scanned = true;
}

/// Fork escrito desde que o processo da sessão começou (ex.: o app reiniciou depois de um /btw): entra parado.
fn fork_deste_processo(n: &Nucleo, file: &SubagentFile, mtime_ms: f64) -> bool {
    n.entry.started_at.is_some_and(|inicio| mtime_ms >= inicio as f64) && read_subagent_meta(&file.meta_path).is_some_and(|m| m.fork)
}

/// Subagente quieto há mais de BOOT_RECENT_MS na primeira varredura, mas que pode estar trabalhando.
fn maybe_still_running(n: &mut Nucleo, file: &SubagentFile, quiet_ms: f64) -> bool {
    if quiet_ms >= PENDING_TOOL_TIMEOUT_MS as f64 {
        return false;
    }
    if let Some(run) = &file.run_id
        && !n.finished_runs.contains(run)
        && journal(n, run).get(&file.agent_id).is_some_and(|j| !j.done)
    {
        return true;
    }
    pending_tool_at_end(&file.path)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modo {
    /// Arquivo surgiu agora (tudo é novidade).
    New,
    /// Já existia ao abrir a sessão.
    Replay,
    /// Voltou a ser escrito depois de sair.
    Regrown,
}

/// Coloca um subagente no escritório.
fn open_sub(c: &mut Ciclo, t: &mut SessionTracker, office: &mut Office, file: SubagentFile, mode: Modo) {
    if let Err(e) = open_sub_unsafe(c, t, office, &file, mode) {
        // Arquivo problemático: ignora até ele mudar de tamanho de novo.
        let size = std::fs::metadata(&file.path).map_or(0, |m| m.len());
        t.n.known.insert(file.path.clone(), size);
        log::aviso_uma_vez(&format!("sub-open:{}", file.path.display()), &format!("Subagente {} ignorado: {e}", file.agent_id));
    }
}

fn open_sub_unsafe(c: &mut Ciclo, t: &mut SessionTracker, office: &mut Office, file: &SubagentFile, mode: Modo) -> std::io::Result<()> {
    let now = c.now;
    let meta = read_subagent_meta(&file.meta_path);
    let mut tail = FileTail::new(&file.path);
    // Arquivo novo e pequeno: seek_tail devolve 0 e lê tudo; grande: só o fim.
    let start = tail.seek_tail(c.tail_bytes);
    let mut state = TranscriptState::new(start > 0);
    let id = format!("{}:{}", t.n.session_id, file.agent_id);
    let ctx = ParseContext::new(id.clone(), now);
    let mut results: Vec<LineResult> = Vec::new();
    for _ in 0..64 {
        let r = tail.read()?;
        for line in &r.lines {
            results.push(parse_line(&mut state, line, &ctx));
        }
        if !r.more {
            break;
        }
    }
    // Subagente em segundo plano (Claude Code 2.1.3xx): o "completed" vem a cada fim de turno, e ele volta quando
    // recebe mensagem ou quando uma tarefa dele termina. Voltou a escrever depois de sair: o "concluído" não vale mais.
    let fundo = meta.as_ref().is_some_and(|m| !m.fork && m.request_shape.as_deref() == Some("background"));
    if fundo && mode == Modo::Regrown {
        t.n.finished_agents.shift_remove(&file.agent_id);
        if let Some(tu) = meta.as_ref().and_then(|m| m.tool_use_id.as_ref()) {
            t.n.finished_tools.shift_remove(tu);
        }
    }
    let finished = is_finished(&mut t.n, file, meta.as_ref())
        || (mode != Modo::New && concluded_by_idle(&IdleCheck { now, last_write_at: tail.mtime_ms, ended: state.ended, pending_tool: !state.pending_tools.is_empty() }));
    // terminou o turno com tarefa dele em segundo plano rodando: espera o shell (volta quando ela acabar)
    let espera = fundo && finished && {
        let mut proprios = ShellTracker::new();
        for r in &results {
            for sig in &r.signals {
                apply_shell_signal(&mut proprios, &id, sig, r.at);
            }
        }
        proprios.prune(now, t.n.entry.started_at);
        proprios.tem_em_segundo_plano(&id)
    };
    // o fork entra mesmo parado (fica na lista até a conversa principal sair); os outros já concluídos, não
    let fork = meta.as_ref().is_some_and(|m| m.fork);
    if finished && !fork && !espera {
        t.n.known.insert(file.path.clone(), tail.size);
        return Ok(());
    }
    let spawn = meta.as_ref().and_then(|m| m.tool_use_id.as_ref()).and_then(|tu| t.n.spawns.get(tu)).cloned();
    let parent_id = match &spawn {
        Some((_, owner)) if owner != &t.n.key && office.has(owner) && !office.is_sub_done(owner) => owner.clone(),
        _ => t.n.key.clone(),
    };
    let journal_label = file.run_id.as_ref().and_then(|run| journal(&mut t.n, run).get(&file.agent_id).and_then(|j| j.label.clone()));
    let title = meta.as_ref().and_then(|m| m.description.clone()).or_else(|| spawn.as_ref().and_then(|(s, _)| s.description.clone())).or(journal_label);
    let spawn_bg = spawn.as_ref().is_some_and(|(s, _)| s.background);
    let background = match meta.as_ref().and_then(|m| m.request_shape.as_deref()) {
        Some(shape) => shape != "foreground" || spawn_bg,
        None => spawn_bg,
    };
    let added = office.add_sub(SubInput {
        id: id.clone(),
        parent_id,
        session_id: t.n.session_id.clone(),
        role: subagent_role(meta.as_ref(), spawn.as_ref().and_then(|(s, _)| s.subagent_type.as_deref())),
        title,
        background,
        started_at: state.first_at.unwrap_or(now),
        fork,
    });
    if !added {
        return Ok(());
    }
    t.n.known.remove(&file.path);
    let geracao = c.nova_geracao();
    let first_msg_ids = state.first_msg_ids.clone();
    t.subs.insert(file.agent_id.clone(), SubTracker { agent_id: file.agent_id.clone(), id: id.clone(), file: file.clone(), meta, tail, state, geracao });
    let forks = forks_de(&t.subs);
    for r in &results {
        apply_result(&mut t.n, &forks, office, &id, r, mode == Modo::New);
    }
    apply_sub_summary(&t.subs[&file.agent_id], office);
    if espera {
        office.set_status(&id, AgentStatus::Shell, None);
    } else if finished {
        office.complete_sub(&id, false);
    }
    if start > 0 {
        c.fila.push(LeituraDoComeco {
            chave: t.n.key.clone(),
            geracao: t.n.geracao,
            path: file.path.clone(),
            end: start,
            skip: first_msg_ids.unwrap_or_default(),
            opts: ScanOpts::default(),
            dono: Dono::Sub { agent_id: file.agent_id.clone(), geracao },
        });
    }
    Ok(())
}

fn apply_sub_summary(sub: &SubTracker, office: &mut Office) {
    let s = &sub.state;
    let summary = TranscriptSummary {
        title: None,
        tasks: s.tasks.clone(),
        stats: s.stats.clone(),
        model: s.model.clone(),
        git_branch: s.git_branch.clone(),
        permission_mode: s.permission_mode.clone(),
        first_at: s.first_at,
        last_at: s.last_at,
    };
    office.apply_transcript(&sub.id, &summary);
}

fn pump_subs(c: &mut Ciclo, t: &mut SessionTracker, office: &mut Office) {
    let now = c.now;
    let ids: Vec<String> = t.subs.keys().cloned().collect();
    for agent_id in ids {
        let Some(sub) = t.subs.get(&agent_id) else { continue };
        if !office.has(&sub.id) {
            // Já saiu do escritório (período de graça encerrado).
            let (path, size) = (sub.file.path.clone(), sub.tail.size);
            t.subs.shift_remove(&agent_id);
            t.n.known.insert(path, size);
            continue;
        }
        if let Some(sub) = t.subs.get_mut(&agent_id)
            && sub.meta.is_none()
        {
            sub.meta = read_subagent_meta(&sub.file.meta_path);
        }
        let forks = forks_de(&t.subs);
        let mut fresh = 0;
        for _ in 0..4 {
            let sub = t.subs.get_mut(&agent_id).expect("existe");
            let r = match sub.tail.read() {
                Ok(r) => r,
                Err(e) => {
                    log::aviso_uma_vez(&format!("sub:{}", sub.id), &format!("Subagente {}: {e}", sub.id));
                    break;
                }
            };
            let ctx = ParseContext::new(sub.id.clone(), now);
            let id = sub.id.clone();
            let resultados: Vec<LineResult> = r.lines.iter().map(|l| parse_line(&mut sub.state, l, &ctx)).collect();
            for res in &resultados {
                fresh += res.activities.len();
                apply_result(&mut t.n, &forks, office, &id, res, true);
            }
            if !r.lines.is_empty() {
                apply_sub_summary(&t.subs[&agent_id], office);
            }
            if !r.more {
                break;
            }
        }
        let sub = &t.subs[&agent_id];
        let sub_id = sub.id.clone();
        let fork = sub.meta.as_ref().is_some_and(|m| m.fork);
        // Em segundo plano (Claude Code 2.1.3xx): como o fork, cada fim de turno manda um "concluído" e ele volta
        // quando recebe mensagem ou quando uma tarefa dele termina.
        let fundo = !fork && office.get(&sub_id).is_some_and(|a| a.background);
        if office.is_sub_done(&sub_id) {
            // Fork: cada resposta dele termina com um aviso de "concluído", e ele pode receber outra mensagem depois.
            let (file, meta) = (sub.file.clone(), sub.meta.clone());
            if fresh > 0 && (fork || fundo || !is_finished(&mut t.n, &file, meta.as_ref())) {
                let since = office.get(&sub_id).map_or(now, |a| a.status_since);
                if now - since > 3_000 {
                    if fork || fundo {
                        let sub = &t.subs[&agent_id];
                        esquecer_conclusao(&mut t.n, sub);
                    }
                    office.reactivate_sub(&sub_id);
                }
            }
            continue;
        }
        // Esperava o shell e voltou a escrever: trabalha de novo (o "concluído" do turno anterior não vale mais).
        if fresh > 0 && office.get(&sub_id).is_some_and(|a| a.status == AgentStatus::Shell) {
            let sub = &t.subs[&agent_id];
            esquecer_conclusao(&mut t.n, sub);
            office.set_status(&sub_id, AgentStatus::Working, None);
        }
        let sub = &t.subs[&agent_id];
        let (file, meta, mtime, ended, pending) = (sub.file.clone(), sub.meta.clone(), sub.tail.mtime_ms, sub.state.ended, !sub.state.pending_tools.is_empty());
        let done = is_finished(&mut t.n, &file, meta.as_ref()) || concluded_by_idle(&IdleCheck { now, last_write_at: mtime, ended, pending_tool: pending });
        // terminou o turno com tarefa dele em segundo plano rodando: espera o shell, não concluiu
        if done && fundo && t.n.shells.tem_em_segundo_plano(&sub_id) {
            t.n.shells.end_foreground(Some(&sub_id), now);
            office.set_status(&sub_id, AgentStatus::Shell, None);
            continue;
        }
        if done {
            office.complete_sub(&sub_id, true);
            // Concluiu: nada dele roda em primeiro plano (o que estiver em segundo plano passa para o principal).
            t.n.shells.end_foreground(Some(&sub_id), now);
        }
    }
}

/// A última mensagem do transcript chamou uma ferramenta que ainda não teve resultado?
pub fn pending_tool_at_end(path: &Path) -> bool {
    let mut tail = FileTail::new(path);
    tail.seek_tail(PENDING_PROBE_BYTES);
    let mut state = TranscriptState::new(false);
    let ctx = ParseContext { id_prefix: String::new(), now: 0, activities: false };
    for _ in 0..8 {
        let Ok(r) = tail.read() else { return false };
        for line in &r.lines {
            parse_line(&mut state, line, &ctx);
        }
        if !r.more {
            break;
        }
    }
    !state.pending_tools.is_empty() && !state.ended
}

/// `<sessão>/custom-title.json` {"customTitle": "..."} (título dado com /rename).
pub fn read_custom_title_file(session_dir: &Path) -> Option<String> {
    let b = std::fs::read(session_dir.join("custom-title.json")).ok()?;
    let j: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&b)).ok()?;
    let t = js::trim(j.get("customTitle")?.as_str()?);
    (!t.is_empty()).then(|| t.to_string())
}

#[cfg(test)]
mod testes;
