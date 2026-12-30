//! Interpretação dos transcripts JSONL do Claude Code (sessão principal e subagentes).
//! Cada linha atualiza um [`TranscriptState`] (títulos, tarefas, estatísticas...) e pode gerar
//! atividades (o que o personagem está fazendo) e sinais (ciclo de vida de subagentes e shells).
//! Tipos de linha desconhecidos são ignorados; uma linha inválida nunca derruba a leitura.
//! Port de `server/sources/transcript.ts` (sem os eventos do GitHub, que ficam para o port de `github.ts`).

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value};

use crate::atividade::{ActivityDescription, describe_prompt, describe_shell_job, describe_tool, mask_secrets, special, truncate};
use crate::cauda::{LineBuffer, warn_oversized_line};
use crate::js::{self, campo, re};
use crate::shells::ShellStart;
use crate::tipos::{Activity, ActivityKind, AgentStats, Ms, TaskItem, TaskStatus};

// ------------------------------------------------------------------ tarefas

/// Status de uma atualização de tarefa (o `TaskStatus | 'deleted'` do TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskOpStatus {
    Set(TaskStatus),
    Deleted,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TaskOp {
    Replace { tasks: Vec<TaskItem> },
    Create { id: String, title: String, active_form: Option<String> },
    Update { id: String, status: Option<TaskOpStatus>, title: Option<String>, active_form: Option<String> },
    Rename { from: String, to: String },
}

fn task_status(s: &str) -> Option<TaskStatus> {
    match s {
        "pending" => Some(TaskStatus::Pending),
        "in_progress" => Some(TaskStatus::InProgress),
        "completed" => Some(TaskStatus::Completed),
        _ => None,
    }
}

pub fn apply_task_op(tasks: &[TaskItem], op: &TaskOp) -> Vec<TaskItem> {
    match op {
        TaskOp::Replace { tasks: novas } => novas.clone(),
        TaskOp::Create { id, title, active_form } => {
            let mut out: Vec<TaskItem> = tasks.iter().filter(|x| &x.id != id).cloned().collect();
            out.push(TaskItem { id: id.clone(), title: title.clone(), status: TaskStatus::Pending, active_form: active_form.clone().filter(|a| !a.is_empty()) });
            out
        }
        TaskOp::Update { id, status, title, active_form } => {
            if *status == Some(TaskOpStatus::Deleted) {
                return tasks.iter().filter(|t| &t.id != id).cloned().collect();
            }
            tasks
                .iter()
                .map(|t| {
                    if &t.id != id {
                        return t.clone();
                    }
                    let mut next = t.clone();
                    if let Some(TaskOpStatus::Set(s)) = status {
                        next.status = *s;
                    }
                    if let Some(title) = title.as_ref().filter(|x| !x.is_empty()) {
                        next.title = title.clone();
                    }
                    if let Some(af) = active_form.as_ref().filter(|x| !x.is_empty()) {
                        next.active_form = Some(af.clone());
                    }
                    next
                })
                .collect()
        }
        TaskOp::Rename { from, to } => tasks.iter().map(|t| if &t.id == from { TaskItem { id: to.clone(), ..t.clone() } } else { t.clone() }).collect(),
    }
}

fn todos_to_tasks(raw: Option<&Value>) -> Vec<TaskItem> {
    let Some(lista) = raw.and_then(Value::as_array) else { return Vec::new() };
    let mut out = Vec::new();
    for (i, item) in lista.iter().enumerate() {
        if !js::e_objeto(Some(item)) {
            continue;
        }
        let t = Some(item);
        let Some(title) = s(campo(t, "content")).or_else(|| s(campo(t, "subject"))).or_else(|| s(campo(t, "title"))) else { continue };
        let status = campo(t, "status").and_then(Value::as_str).and_then(task_status).unwrap_or(TaskStatus::Pending);
        out.push(TaskItem {
            id: s(campo(t, "id")).map_or_else(|| (i + 1).to_string(), String::from),
            title: truncate(title, 120),
            status,
            active_form: s(campo(t, "activeForm")).map(|af| truncate(af, 120)),
        });
    }
    out
}

// ------------------------------------------------------------------ estado

#[derive(Clone, Debug, PartialEq)]
pub struct SpawnInfo {
    pub tool_use_id: String,
    /// 'Agent' | 'Task' | 'Workflow'.
    pub tool: String,
    pub description: Option<String>,
    pub subagent_type: Option<String>,
    pub name: Option<String>,
    pub background: bool,
    pub at: Ms,
}

/// Sinais para o ciclo de vida dos subagentes (extraídos do transcript de quem os disparou) e dos
/// shells que o agente espera (Bash/Monitor; ver `shells.rs`).
#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptSignal {
    Spawn(SpawnInfo),
    Launched { tool_use_id: String, agent_id: Option<String>, run_id: Option<String>, task_id: Option<String> },
    Finished { tool_use_id: String, agent_id: Option<String>, run_id: Option<String>, error: bool },
    Notification { tool_use_id: Option<String>, task_id: Option<String>, status: Option<String>, summary: Option<String> },
    Stopped { task_id: String },
    /// Bash (primeiro ou segundo plano) ou Monitor chamado.
    ShellStart(ShellStart),
    /// tool_result de um Bash/Monitor: `task_id` = id da tarefa em segundo plano, quando houver.
    ShellResult { tool_use_id: String, task_id: Option<String>, error: bool, output: Option<String> },
    /// Fim de turno ou interrupção: nenhum comando em primeiro plano segue rodando.
    TurnEnd,
}

impl TranscriptSignal {
    /// Sinais que interessam ao rastreador de shells (inclusive no começo do arquivo, lido em segundo plano).
    pub fn is_shell_signal(&self) -> bool {
        matches!(self, Self::ShellStart(_) | Self::ShellResult { .. } | Self::Notification { .. } | Self::Stopped { .. } | Self::TurnEnd)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedActivity {
    pub activity: Activity,
    /// Torna-se a atividade atual do agente (erros de ferramentas antigas só vão para o histórico).
    pub current: bool,
    /// Chamada de ferramenta que originou a atividade, quando houver.
    pub tool_use_id: Option<String>,
}

/// A atividade atual (a última com `current`).
#[derive(Clone, Debug, PartialEq)]
pub struct CurrentActivity {
    pub id: String,
    pub tool_use_id: Option<String>,
    pub kind: ActivityKind,
    pub at: Ms,
    pub msg_id: Option<String>,
}

/// Transcript de um fork (subagente que herda o contexto do pai). Ele começa com uma linha
/// 'fork-context-ref' e a CÓPIA da chamada Agent do pai seguida do resultado dela ("Fork started…")
/// junto com a instrução do fork.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForkStage {
    /// A próxima linha de assistant é a cópia da chamada.
    ExpectSpawn,
    ExpectResult,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptState {
    pub custom_title: Option<String>,
    pub agent_name: Option<String>,
    pub ai_title: Option<String>,
    pub last_prompt: Option<String>,
    pub tasks: Vec<TaskItem>,
    /// TaskCreate aguardando o id real (tool_use id -> id provisório).
    pub pending_task_creates: IndexMap<String, String>,
    /// Operações de tarefas feitas desde o início da janela lida (até o prefixo do arquivo ser mesclado).
    pub task_ops_log: Option<Vec<TaskOp>>,
    pub saw_task_replace: bool,
    pub stats: AgentStats,
    pub cost_seen: bool,
    pub model: Option<String>,
    pub git_branch: Option<String>,
    pub permission_mode: Option<String>,
    pub first_at: Option<Ms>,
    pub last_at: Option<Ms>,
    /// stop_reason da última linha de assistant (None = ainda não houve, ou veio null).
    pub last_stop_reason: Option<String>,
    /// O turno terminou (fim de turno, end_turn ou interrupção) e nada novo começou.
    pub ended: bool,
    /// Ferramentas chamadas que ainda não tiveram resultado.
    pub pending_tools: IndexMap<String, String>,
    /// Nomes das ferramentas por tool_use id (para erros e resultados de subagentes).
    pub tool_names: IndexMap<String, String>,
    /// TaskStop/KillShell: tool_use id -> id da tarefa parada.
    pub stop_requests: IndexMap<String, String>,
    /// Uso de tokens já contado por mensagem (as linhas de uma mensagem trazem o uso parcial): (entrada, saída).
    pub usage_by_msg: IndexMap<String, (f64, f64)>,
    /// Ids das primeiras mensagens da janela lida (para não contar duas vezes ao mesclar o prefixo).
    pub first_msg_ids: Option<HashSet<String>>,
    /// Mensagens cujo uso não deve ser contado (pertencem à janela já lida).
    pub skip_usage: Option<HashSet<String>>,
    pub current: Option<CurrentActivity>,
    pub seq: u64,
    pub fork: Option<ForkStage>,
    /// tool_use id da chamada herdada (o mesmo do meta.json do fork): não é uma ferramenta do fork.
    pub inherited_spawn: Option<String>,
}

impl Default for TranscriptState {
    fn default() -> Self {
        Self::new(false)
    }
}

impl TranscriptState {
    /// `createTranscriptState({ trackPrefix })`.
    pub fn new(track_prefix: bool) -> Self {
        Self {
            custom_title: None,
            agent_name: None,
            ai_title: None,
            last_prompt: None,
            tasks: Vec::new(),
            pending_task_creates: IndexMap::new(),
            task_ops_log: track_prefix.then(Vec::new),
            saw_task_replace: false,
            stats: AgentStats::default(),
            cost_seen: false,
            model: None,
            git_branch: None,
            permission_mode: None,
            first_at: None,
            last_at: None,
            last_stop_reason: None,
            ended: false,
            pending_tools: IndexMap::new(),
            tool_names: IndexMap::new(),
            stop_requests: IndexMap::new(),
            usage_by_msg: IndexMap::new(),
            first_msg_ids: track_prefix.then(HashSet::new),
            skip_usage: None,
            current: None,
            seq: 0,
            fork: None,
            inherited_spawn: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ParseContext {
    /// Prefixo dos ids de atividade (o id do agente), para que sejam únicos no escritório.
    pub id_prefix: String,
    pub now: Ms,
    /// false = só atualiza o estado (leitura do prefixo em segundo plano).
    pub activities: bool,
}

impl ParseContext {
    pub fn new(id_prefix: impl Into<String>, now: Ms) -> Self {
        Self { id_prefix: id_prefix.into(), now, activities: true }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineResult {
    pub activities: Vec<ParsedActivity>,
    pub signals: Vec<TranscriptSignal>,
    /// Título, tarefas, estatísticas ou metadados mudaram.
    pub changed: bool,
    /// Epoch ms da linha (o `timestamp` dela ou, sem ele, o `now` do contexto).
    pub at: Ms,
}

impl LineResult {
    fn vazio(at: Ms) -> Self {
        Self { activities: Vec::new(), signals: Vec::new(), changed: false, at }
    }
}

// ------------------------------------------------------------------ utilidades

const MAX_TRACKED: usize = 512;
const FIRST_MSG_IDS: usize = 48;

/// Texto com algo além de espaços (sem aparar).
fn s(v: Option<&Value>) -> Option<&str> {
    v?.as_str().filter(|x| !js::trim(x).is_empty())
}

static TRUTHY: LazyLock<Regex> = LazyLock::new(|| re(r"^(true|1|yes)$", "i"));

fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(x)) => TRUTHY.is_match(js::trim(x)),
        _ => false,
    }
}

fn remember<V>(map: &mut IndexMap<String, V>, key: &str, value: V, max: usize) {
    map.shift_remove(key);
    map.insert(key.to_string(), value);
    if map.len() > max {
        map.shift_remove_index(0);
    }
}

fn to_ms(v: Option<&Value>) -> Option<Ms> {
    js::data_para_ms(v?.as_str()?)
}

fn text_of(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Array(blocos)) => blocos.iter().map(|b| campo(Some(b), "text").and_then(Value::as_str).unwrap_or("")).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

static TAG_HTML: LazyLock<Regex> = LazyLock::new(|| re(r"<\/?[a-z_-]+>", "gi"));

fn first_line(texto: &str, max: usize) -> Option<String> {
    let line = texto.split('\n').find(|l| !js::trim(l).is_empty())?;
    Some(truncate(&TAG_HTML.replace_all(line, ""), max))
}

/// Campos de um `<task-notification>` (resultado de tarefa em segundo plano).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskNotification {
    pub task_id: Option<String>,
    pub tool_use_id: Option<String>,
    pub status: Option<String>,
    pub summary: Option<String>,
}

/// Conteúdo de `<nome>...</nome>` (o primeiro), aparado; vazio = None.
fn tag(text: &str, nome: &str) -> Option<String> {
    let abre = format!("<{nome}>");
    let fecha = format!("</{nome}>");
    let ini = text.find(&abre)? + abre.len();
    let fim = text[ini..].find(&fecha)? + ini;
    let v = js::trim(&text[ini..fim]);
    (!v.is_empty()).then(|| v.to_string())
}

/// Extrai os campos de um `<task-notification>` (resultado de tarefa em segundo plano).
pub fn parse_task_notification(text: &str) -> TaskNotification {
    TaskNotification { task_id: tag(text, "task-id"), tool_use_id: tag(text, "tool-use-id"), status: tag(text, "status"), summary: tag(text, "summary") }
}

static MONITOR_ID: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^(?:Monitor|Started|Watching|Task)\b[^"]{0,80}?\b(?:task|monitor)?\s*id\b[':\s]*([A-Za-z0-9_-]{4,})"#, "i"));
static BASH_BG_ID: LazyLock<Regex> = LazyLock::new(|| re(r#"^Command\b[^"]{0,60}?\bbackground\w*\b[^"]{0,60}?\bID:\s*([A-Za-z0-9_-]{4,})"#, "i"));

static ARQUIVO_DA_SAIDA: LazyLock<Regex> = LazyLock::new(|| re(r"Output is being written to:\s*(\S[^\r\n]*?\.output)\b", ""));

/// O arquivo da saída de uma tarefa em segundo plano, no texto do resultado ("… Output is being written to: x.output").
/// Só um arquivo `.output`: é o que o app lê para mostrar o fim da saída.
pub fn arquivo_da_saida(texto: &str) -> Option<String> {
    ARQUIVO_DA_SAIDA.captures(js::corta16(texto, 2_000)).map(|c| js::trim(&c[1]).to_string())
}

/// Id da tarefa em segundo plano no tool_result de um Bash/Monitor: `toolUseResult.backgroundTaskId`
/// ("Command running in background with ID: bo0ov3q3l..." no texto) ou campos equivalentes.
pub fn background_id_of(tur: Option<&Value>, content: Option<&Value>, tool: Option<&str>) -> Option<String> {
    for k in ["backgroundTaskId", "backgroundId", "shellId", "bash_id", "monitorId"] {
        if let Some(v) = s(campo(tur, k)) {
            return Some(js::trim(v).to_string());
        }
    }
    if tool == Some("Monitor")
        && let Some(v) = s(campo(tur, "taskId")).or_else(|| s(campo(tur, "task_id")))
    {
        return Some(js::trim(v).to_string());
    }
    // a ferramenta PowerShell do Claude Code no Windows é como o Bash (run_in_background, o mesmo texto)
    if !matches!(tool, Some("Bash" | "PowerShell" | "Monitor")) {
        return None;
    }
    // Só o começo do texto, na forma do próprio Claude Code ("Command running in background with ID: x"):
    // a saída de um comando em primeiro plano pode conter qualquer coisa (inclusive essa frase).
    let texto = text_of(content);
    let head = js::corta16(js::trim_start(&texto).split('\n').next().unwrap_or(""), 300);
    let re = if tool == Some("Monitor") { &*MONITOR_ID } else { &*BASH_BG_ID };
    re.captures(head).map(|c| c[1].to_string())
}

static INTERRUPTED: LazyLock<Regex> = LazyLock::new(|| re(r"^\[Request interrupted by user", ""));
static REJECTED: LazyLock<Regex> = LazyLock::new(|| re(r"doesn't want to proceed|tool use was rejected|user rejected", "i"));
// Mensagens "de sistema" gravadas como user (comandos locais, lembretes, saída de bash...).
static SYSTEM_TAG: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^<(local-command-[\w-]+|command-stdout|command-stderr|system-reminder|bash-[\w-]+|user-memory-input|user-prompt-submit-hook|persisted-output)\b", "")
});
static COMMAND_TAG: LazyLock<Regex> = LazyLock::new(|| re(r"^<command-(name|message|args)>", ""));
static TASK_NUMBER: LazyLock<Regex> = LazyLock::new(|| re(r"#(\w+)", ""));
static YOUR_DIRECTIVE: LazyLock<Regex> = LazyLock::new(|| re(r"^your directive:\s*", "i"));
// Comandos de barra que não são instruções de trabalho.
const LOCAL_COMMANDS: &[&str] = &[
    "/clear", "/compact", "/model", "/cost", "/usage", "/status", "/config", "/login", "/logout", "/exit", "/quit", "/resume", "/context", "/mcp", "/help",
    "/permissions", "/memory", "/doctor", "/theme", "/vim", "/terminal-setup", "/rename", "/agents", "/hooks", "/ide", "/statusline", "/output-style",
    "/add-dir", "/plugin", "/rewind", "/export", "/release-notes", "/upgrade",
];

// ------------------------------------------------------------------ parser

#[derive(Default)]
struct PushOpts<'x> {
    suffix: &'x str,
    tool: Option<&'x str>,
    tool_use_id: Option<&'x str>,
    current: Option<bool>,
    duration_ms: Option<f64>,
    msg_id: Option<&'x str>,
}

#[derive(Clone, Copy)]
enum Meta {
    CustomTitle,
    AgentName,
    AiTitle,
    LastPrompt,
    PermissionMode,
}

struct LineParser<'a> {
    s: &'a mut TranscriptState,
    ctx: &'a ParseContext,
    j: &'a Map<String, Value>,
    at: Ms,
    out: LineResult,
}

impl<'a> LineParser<'a> {
    fn j(&self, k: &str) -> Option<&'a Value> {
        let j: &'a Map<String, Value> = self.j;
        j.get(k)
    }

    fn next_id(&mut self, suffix: &str) -> String {
        let meio = match s(self.j.get("uuid")) {
            Some(u) => u.to_string(),
            None => {
                self.s.seq += 1;
                format!("x{}", self.s.seq)
            }
        };
        format!("{}#{meio}{suffix}", self.ctx.id_prefix)
    }

    fn push(&mut self, desc: ActivityDescription, opts: PushOpts) {
        if !self.ctx.activities {
            return;
        }
        let activity = Activity {
            id: self.next_id(opts.suffix),
            kind: desc.kind,
            icon: desc.icon.to_string(),
            text: desc.text,
            detail: desc.detail,
            tool: opts.tool.filter(|t| !t.is_empty()).map(String::from),
            at: self.at,
            duration_ms: opts.duration_ms.map(|d| d as i64),
            error: desc.kind == ActivityKind::Error,
            questions: desc.questions,
        };
        let current = opts.current.unwrap_or(true);
        let tool_use_id = opts.tool_use_id.filter(|t| !t.is_empty()).map(String::from);
        if current {
            self.s.current = Some(CurrentActivity {
                id: activity.id.clone(),
                tool_use_id: tool_use_id.clone(),
                kind: activity.kind,
                at: self.at,
                msg_id: opts.msg_id.map(String::from),
            });
        }
        self.out.activities.push(ParsedActivity { activity, current, tool_use_id });
    }

    fn changed(&mut self) {
        self.out.changed = true;
    }

    fn task_op(&mut self, op: TaskOp) {
        if matches!(op, TaskOp::Replace { .. }) {
            self.s.saw_task_replace = true;
        }
        self.s.tasks = apply_task_op(&self.s.tasks, &op);
        if let Some(log) = &mut self.s.task_ops_log {
            log.push(op);
        }
        self.changed();
    }

    fn run(&mut self) {
        if let Some(branch) = s(self.j("gitBranch"))
            && branch != "HEAD"
            && self.s.git_branch.as_deref() != Some(branch)
        {
            self.s.git_branch = Some(branch.to_string());
            self.changed();
        }
        let tipo = self.j("type").and_then(Value::as_str).unwrap_or("");
        match tipo {
            "assistant" => self.assistant(),
            "user" => self.user(),
            "system" => self.system(),
            "custom-title" => self.meta(Meta::CustomTitle, self.j("customTitle").and_then(Value::as_str)),
            "agent-name" => self.meta(Meta::AgentName, self.j("agentName").and_then(Value::as_str)),
            "ai-title" => self.meta(Meta::AiTitle, self.j("aiTitle").and_then(Value::as_str)),
            "last-prompt" => {
                if let Some(p) = s(self.j("lastPrompt"))
                    && !js::trim_start(p).starts_with('<')
                {
                    let v = truncate(&mask_secrets(js::corta16(p, 1_000)), 200);
                    self.meta(Meta::LastPrompt, Some(&v));
                }
            }
            "permission-mode" => self.meta(Meta::PermissionMode, self.j("permissionMode").and_then(Value::as_str)),
            "fork-context-ref" => self.s.fork = Some(ForkStage::ExpectSpawn),
            "cost-state" => self.cost(),
            "queue-operation" => {
                if let Some(content) = s(self.j("content"))
                    && self.j("operation").and_then(Value::as_str) == Some("enqueue")
                    && js::trim_start(content).starts_with("<task-notification>")
                {
                    self.notification(content, false);
                }
            }
            "attachment" => {
                let att = self.j("attachment");
                if let Some(prompt) = s(campo(att, "prompt"))
                    && campo(att, "type").and_then(Value::as_str) == Some("queued_command")
                    && js::trim_start(prompt).starts_with("<task-notification>")
                {
                    self.notification(prompt, false);
                }
            }
            _ => {}
        }
    }

    fn meta(&mut self, key: Meta, v: Option<&str>) {
        let Some(value) = v.map(js::trim).filter(|x| !x.is_empty()) else { return };
        let alvo = match key {
            Meta::CustomTitle => &mut self.s.custom_title,
            Meta::AgentName => &mut self.s.agent_name,
            Meta::AiTitle => &mut self.s.ai_title,
            Meta::LastPrompt => &mut self.s.last_prompt,
            Meta::PermissionMode => &mut self.s.permission_mode,
        };
        if alvo.as_deref() == Some(value) {
            return;
        }
        *alvo = Some(value.to_string());
        self.changed();
    }

    fn cost(&mut self) {
        let j = self.j;
        let num = |k: &str| j.get(k).and_then(Value::as_f64);
        let stats = &mut self.s.stats;
        if let Some(c) = num("totalCostUSD") {
            stats.cost_usd = Some(js::round(c * 10_000.0) / 10_000.0);
        }
        if let Some(a) = num("totalLinesAdded") {
            stats.lines_added = Some(a as u64);
        }
        if let Some(r) = num("totalLinesRemoved") {
            stats.lines_removed = Some(r as u64);
        }
        self.s.cost_seen = true;
        self.changed();
    }

    fn usage(&mut self, msg_id: &str, u: Option<&Value>) {
        if !js::e_objeto(u) {
            return;
        }
        let n = |k: &str| campo(u, k).and_then(Value::as_f64).unwrap_or(0.0);
        let tin = n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
        let tout = n("output_tokens");
        let st = &mut *self.s;
        if st.skip_usage.as_ref().is_some_and(|x| x.contains(msg_id)) {
            return;
        }
        if let Some(first) = &mut st.first_msg_ids
            && first.len() < FIRST_MSG_IDS
            && !st.usage_by_msg.contains_key(msg_id)
        {
            first.insert(msg_id.to_string());
        }
        // Linhas da mesma mensagem repetem o uso (às vezes parcial): conta só o acréscimo.
        let (pin, pout) = st.usage_by_msg.get(msg_id).copied().unwrap_or((0.0, 0.0));
        let d_in = (tin - pin).max(0.0);
        let d_out = (tout - pout).max(0.0);
        remember(&mut st.usage_by_msg, msg_id, (tin.max(pin), tout.max(pout)), 256);
        if d_in != 0.0 || d_out != 0.0 {
            st.stats.tokens_in += d_in as u64;
            st.stats.tokens_out += d_out as u64;
            self.changed();
        }
    }

    fn assistant(&mut self) {
        let j = self.j;
        let Some(m) = j.get("message").filter(|m| js::e_objeto(Some(m))) else { return };
        let m = Some(m);
        if self.s.fork == Some(ForkStage::ExpectSpawn) {
            // Cópia da chamada que criou o fork (vem do transcript do pai): não conta como atividade,
            // ferramenta, uso de tokens nem disparo de subagente do próprio fork.
            let spawn = campo(m, "content").and_then(Value::as_array).and_then(|blocos| {
                blocos.iter().find(|b| {
                    let b = Some(*b);
                    campo(b, "type").and_then(Value::as_str) == Some("tool_use") && matches!(campo(b, "name").and_then(Value::as_str), Some("Agent" | "Task"))
                })
            });
            if let Some(id) = s(campo(spawn, "id")) {
                self.s.fork = Some(ForkStage::ExpectResult);
                self.s.inherited_spawn = Some(id.to_string());
                return;
            }
            self.s.fork = None;
        }
        if let Some(model) = s(campo(m, "model"))
            && model != "<synthetic>"
            && self.s.model.as_deref() != Some(model)
        {
            self.s.model = Some(model.to_string());
            self.changed();
        }
        let msg_id = match s(campo(m, "id")).or_else(|| s(j.get("requestId"))).or_else(|| s(j.get("uuid"))) {
            Some(id) => id.to_string(),
            None => {
                self.s.seq += 1;
                format!("x{}", self.s.seq)
            }
        };
        self.usage(&msg_id, campo(m, "usage"));
        let stop = campo(m, "stop_reason").and_then(Value::as_str);
        self.s.last_stop_reason = stop.map(String::from);
        self.s.ended = stop == Some("end_turn") && self.s.pending_tools.is_empty();

        let Some(blocks) = campo(m, "content").and_then(Value::as_array) else { return };
        for (i, b) in blocks.iter().enumerate() {
            if !js::e_objeto(Some(b)) {
                continue;
            }
            let b = Some(b);
            let suffix = format!(":{i}");
            match campo(b, "type").and_then(Value::as_str) {
                Some("thinking" | "redacted_thinking") => {
                    // Um único "Pensando…" por mensagem.
                    if let Some(cur) = &self.s.current
                        && cur.kind == ActivityKind::Think
                        && (cur.msg_id.as_deref() == Some(&msg_id) || self.at - cur.at < 30_000)
                    {
                        continue;
                    }
                    self.push(special::think(), PushOpts { suffix: &suffix, msg_id: Some(&msg_id), ..PushOpts::default() });
                }
                Some("text") => {
                    if let Some(text) = s(campo(b, "text")) {
                        self.push(special::respond(Some(text)), PushOpts { suffix: &suffix, msg_id: Some(&msg_id), ..PushOpts::default() });
                    }
                }
                Some("tool_use") => self.tool_use(b, &suffix, &msg_id),
                _ => {}
            }
        }
    }

    fn tool_use(&mut self, b: Option<&Value>, suffix: &str, msg_id: &str) {
        let name = s(campo(b, "name")).unwrap_or("ferramenta").to_string();
        let id = s(campo(b, "id")).map_or_else(|| format!("{msg_id}{suffix}"), String::from);
        let vazio = Value::Object(Map::new());
        let input_v = campo(b, "input").filter(|v| js::e_objeto(Some(v))).unwrap_or(&vazio);
        let input = Some(input_v);
        self.s.stats.tool_calls += 1;
        self.s.ended = false;
        remember(&mut self.s.tool_names, &id, name.clone(), MAX_TRACKED);
        remember(&mut self.s.pending_tools, &id, name.clone(), 128);
        self.changed();
        self.push(describe_tool(&name, input_v), PushOpts { suffix, tool: Some(&name), tool_use_id: Some(&id), msg_id: Some(msg_id), ..PushOpts::default() });

        match name.as_str() {
            "Agent" | "Task" | "Workflow" => {
                if name != "Workflow" {
                    self.s.stats.subagents += 1;
                }
                let spawn = SpawnInfo {
                    tool_use_id: id.clone(),
                    tool: name.clone(),
                    description: s(campo(input, "description")).map(String::from),
                    subagent_type: s(campo(input, "subagent_type")).map(String::from),
                    name: s(campo(input, "name")).map(String::from),
                    background: truthy(campo(input, "run_in_background")),
                    at: self.at,
                };
                self.out.signals.push(TranscriptSignal::Spawn(spawn));
            }
            "TodoWrite" => self.task_op(TaskOp::Replace { tasks: todos_to_tasks(campo(input, "todos")) }),
            "TaskCreate" => {
                let Some(title) = s(campo(input, "subject")).or_else(|| s(campo(input, "description"))) else { return };
                let tid = format!("pending:{id}");
                remember(&mut self.s.pending_task_creates, &id, tid.clone(), 64);
                let active_form = s(campo(input, "activeForm")).map(|af| truncate(af, 120));
                self.task_op(TaskOp::Create { id: tid, title: truncate(title, 120), active_form });
            }
            "TaskUpdate" => {
                let tid = match campo(input, "taskId") {
                    Some(Value::Number(n)) => Some(js::numero(n)),
                    v => s(v).map(String::from),
                };
                let Some(tid) = tid else { return };
                let status = match campo(input, "status").and_then(Value::as_str) {
                    Some("deleted") => Some(TaskOpStatus::Deleted),
                    Some(x) => task_status(x).map(TaskOpStatus::Set),
                    None => None,
                };
                self.task_op(TaskOp::Update {
                    id: tid,
                    status,
                    title: s(campo(input, "subject")).map(|t| truncate(t, 120)),
                    active_form: s(campo(input, "activeForm")).map(|af| truncate(af, 120)),
                });
            }
            "TaskStop" | "KillShell" | "KillBash" => {
                let tid = ["task_id", "taskId", "shell_id", "bash_id", "id"].into_iter().find_map(|k| s(campo(input, k)));
                if let Some(tid) = tid {
                    remember(&mut self.s.stop_requests, &id, tid.to_string(), 64);
                }
            }
            "Bash" | "PowerShell" | "Monitor" => {
                let job = describe_shell_job(&name, input_v);
                let timeout_ms = if name == "Monitor" { campo(input, "timeout_ms").and_then(Value::as_f64).filter(|t| t.is_finite()) } else { None };
                let shell = ShellStart {
                    tool_use_id: id.clone(),
                    label: job.label,
                    command: job.command,
                    background: name == "Monitor" || truthy(campo(input, "run_in_background")),
                    kind: job.kind,
                    at: self.at,
                    timeout_ms,
                };
                self.out.signals.push(TranscriptSignal::ShellStart(shell));
            }
            _ => {}
        }
    }

    fn user(&mut self) {
        let j = self.j;
        if j.get("isMeta") == Some(&Value::Bool(true)) {
            return self.meta_notifications();
        }
        let content = campo(j.get("message"), "content");
        let blocos = match content {
            Some(Value::String(text)) => return self.user_text(text),
            Some(Value::Array(b)) => b,
            _ => return,
        };
        let mut texts: Vec<&str> = Vec::new();
        let mut results: Vec<&Value> = Vec::new();
        for b in blocos {
            if !js::e_objeto(Some(b)) {
                continue;
            }
            match campo(Some(b), "type").and_then(Value::as_str) {
                Some("tool_result") => results.push(b),
                Some("text") => {
                    if let Some(t) = campo(Some(b), "text").and_then(Value::as_str) {
                        texts.push(t);
                    }
                }
                _ => {}
            }
        }
        if self.s.fork == Some(ForkStage::ExpectResult) && results.iter().any(|r| s(campo(Some(r), "tool_use_id")) == self.s.inherited_spawn.as_deref()) {
            // Resultado da chamada herdada ("Fork started…"): não é o fim de nada. A instrução do fork vem
            // no texto, depois do bloco <fork-boilerplate>: é o "prompt" dele.
            self.s.fork = None;
            let directive = fork_directive(&texts.join("\n"));
            if !directive.is_empty() {
                self.user_text(&directive);
            }
            return;
        }
        let interrupted = texts.iter().any(|t| INTERRUPTED.is_match(js::trim_start(t)));
        for r in &results {
            self.tool_result(r, interrupted);
        }
        if interrupted {
            self.interrupted();
        } else if results.is_empty() && !texts.is_empty() {
            self.user_text(&texts.join("\n"));
        }
    }

    fn interrupted(&mut self) {
        self.s.ended = true;
        self.s.pending_tools.clear();
        self.out.signals.push(TranscriptSignal::TurnEnd);
        self.push(special::interrupted(), PushOpts { suffix: ":int", ..PushOpts::default() });
    }

    fn user_text(&mut self, raw: &str) {
        let text = js::trim_start(raw);
        if text.is_empty() {
            return;
        }
        if text.starts_with("<task-notification>") {
            return self.notification(text, true);
        }
        if INTERRUPTED.is_match(text) {
            return self.interrupted();
        }
        if SYSTEM_TAG.is_match(text) || text.starts_with("Caveat:") {
            return;
        }
        let mut prompt = text.to_string();
        if COMMAND_TAG.is_match(text) {
            let cmd = tag_cru(text, "command-name").map(js::trim).unwrap_or("");
            let args = tag_cru(text, "command-args").map(js::trim).unwrap_or("");
            if cmd.is_empty() || LOCAL_COMMANDS.contains(&cmd) {
                return;
            }
            prompt = js::trim(&format!("{cmd} {args}")).to_string();
        }
        self.s.ended = false;
        let last = truncate(&mask_secrets(js::corta16(&prompt, 1_000)), 200);
        self.meta(Meta::LastPrompt, Some(&last));
        self.push(describe_prompt(&prompt), PushOpts::default());
    }

    /// Nos subagentes, a 2.1.355 grava o aviso da tarefa como linha meta (`origin.kind` "task-notification"), com um
    /// texto do sistema antes do `<task-notification>`; uma linha pode juntar mais de um aviso.
    fn meta_notifications(&mut self) {
        if self.j("origin").and_then(|o| campo(Some(o), "kind")).and_then(Value::as_str) != Some("task-notification") {
            return;
        }
        let texto = text_of(campo(self.j.get("message"), "content"));
        let mut resto = texto.as_str();
        while let Some(ini) = resto.find("<task-notification>") {
            let aviso = &resto[ini..];
            let fim = aviso.find("</task-notification>").map_or(aviso.len(), |f| f + "</task-notification>".len());
            self.notification(&aviso[..fim], true);
            resto = &aviso[fim..];
        }
    }

    fn notification(&mut self, text: &str, with_activity: bool) {
        let n = parse_task_notification(text);
        let summary = n.summary.clone();
        self.out.signals.push(TranscriptSignal::Notification { tool_use_id: n.tool_use_id, task_id: n.task_id, status: n.status, summary: n.summary });
        if with_activity {
            self.push(special::background_result(summary.as_deref()), PushOpts::default());
        }
        // (No TS, aqui também sai o evento do GitHub de um CI lançado em segundo plano; ver o cabeçalho.)
    }

    fn tool_result(&mut self, b: &Value, interrupted: bool) {
        let b = Some(b);
        let Some(id) = s(campo(b, "tool_use_id")).map(String::from) else { return };
        let name = self.s.tool_names.get(&id).cloned();
        let name = name.as_deref();
        self.s.pending_tools.shift_remove(&id);
        let is_error = campo(b, "is_error") == Some(&Value::Bool(true));
        let tur = self.j("toolUseResult").filter(|t| js::e_objeto(Some(t)));

        if is_error && !interrupted {
            let content = text_of(campo(b, "content"));
            if REJECTED.is_match(&content) {
                self.push(special::rejected(name), PushOpts { suffix: &format!(":r:{id}"), ..PushOpts::default() });
            } else {
                // Só vira a atividade atual se for o erro da ferramenta em andamento.
                let current = self.s.current.as_ref().is_none_or(|c| c.tool_use_id.as_deref() == Some(&id));
                let detalhe = first_line(&content, 140);
                self.push(
                    special::error(name, detalhe.as_deref()),
                    PushOpts { suffix: &format!(":e:{id}"), tool: name, current: Some(current), ..PushOpts::default() },
                );
            }
        }

        let is_spawn = matches!(name, Some("Agent" | "Task" | "Workflow"))
            || campo(tur, "agentId").is_some_and(Value::is_string)
            || campo(tur, "runId").is_some_and(Value::is_string);
        if is_spawn {
            let agent_id = s(campo(tur, "agentId")).map(String::from);
            let run_id = s(campo(tur, "runId")).map(String::from);
            if campo(tur, "status").and_then(Value::as_str) == Some("async_launched") || campo(tur, "isAsync") == Some(&Value::Bool(true)) {
                let task_id = s(campo(tur, "taskId")).map(String::from);
                self.out.signals.push(TranscriptSignal::Launched { tool_use_id: id.clone(), agent_id, run_id, task_id });
            } else {
                self.out.signals.push(TranscriptSignal::Finished { tool_use_id: id.clone(), agent_id, run_id, error: is_error });
            }
        }

        if let Some(provisional) = self.s.pending_task_creates.shift_remove(&id) {
            let task = campo(tur, "task").filter(|t| js::e_objeto(Some(t)));
            let nulo = |v: &Option<&Value>| matches!(v, None | Some(Value::Null));
            let raw_id = [campo(task, "id"), campo(tur, "taskId"), campo(tur, "id")].into_iter().find(|v| !nulo(v)).flatten();
            let real = match raw_id {
                Some(Value::String(x)) => Some(x.clone()),
                Some(Value::Number(n)) => Some(js::numero(n)),
                _ => TASK_NUMBER.captures(&text_of(campo(b, "content"))).map(|c| c[1].to_string()),
            };
            if let Some(real) = real.filter(|r| !r.is_empty() && *r != provisional) {
                self.task_op(TaskOp::Rename { from: provisional, to: real });
            }
        }

        if let Some(stopped) = self.s.stop_requests.shift_remove(&id)
            && !is_error
        {
            self.out.signals.push(TranscriptSignal::Stopped { task_id: stopped });
        }

        // Bash/Monitor: em segundo plano o resultado traz o id da tarefa; em primeiro plano, é o fim do comando.
        let bg_id = background_id_of(tur, campo(b, "content"), name);
        if matches!(name, Some("Bash" | "PowerShell" | "Monitor")) || (name.is_none() && bg_id.is_some()) {
            let task_id = bg_id.filter(|_| !is_error);
            let output = task_id.as_ref().and_then(|_| arquivo_da_saida(&text_of(campo(b, "content"))));
            self.out.signals.push(TranscriptSignal::ShellResult { tool_use_id: id.clone(), task_id, error: is_error, output });
        }
        // (No TS, aqui também saem os eventos do GitHub do resultado; ver o cabeçalho.)
    }

    fn system(&mut self) {
        match self.j("subtype").and_then(Value::as_str) {
            Some("turn_duration") => {
                let ms = self.j("durationMs").and_then(Value::as_f64);
                self.s.ended = true;
                self.out.signals.push(TranscriptSignal::TurnEnd);
                self.push(special::turn_done(ms), PushOpts { duration_ms: ms, ..PushOpts::default() });
            }
            Some("compact_boundary") => self.push(special::compact(), PushOpts::default()),
            Some("api_error") => {
                if let Some(cur) = &self.s.current
                    && cur.kind == ActivityKind::Wait
                    && self.at - cur.at < 60_000
                {
                    return;
                }
                self.push(special::api_retry(), PushOpts::default());
            }
            _ => {}
        }
    }
}

/// `/<nome>([\s\S]*?)<\/nome>/.exec(text)?.[1]` (sem aparar).
fn tag_cru<'t>(text: &'t str, nome: &str) -> Option<&'t str> {
    let abre = format!("<{nome}>");
    let fecha = format!("</{nome}>");
    let ini = text.find(&abre)? + abre.len();
    let fim = text[ini..].find(&fecha)? + ini;
    Some(&text[ini..fim])
}

/// Instrução de um fork: o texto depois do bloco `<fork-boilerplate>`, sem o rótulo "Your directive:".
pub fn fork_directive(text: &str) -> String {
    const FIM: &str = "</fork-boilerplate>";
    let rest = match text.rfind(FIM) {
        Some(end) => &text[end + FIM.len()..],
        None => text,
    };
    js::trim(&YOUR_DIRECTIVE.replace(js::trim(rest), "")).to_string()
}

/// JSON.parse aceita `\ud800` solto (vira meio caractere); o serde_json recusa a linha inteira. Para não perder a
/// linha, troca cada metade solta por U+FFFD.
pub(crate) fn sem_substitutos_soltos(raw: &str) -> Option<String> {
    if !raw.contains("\\u") {
        return None;
    }
    let b = raw.as_bytes();
    let hex = |i: usize| -> Option<u16> {
        let h = raw.get(i..i + 4)?;
        if h.bytes().all(|c| c.is_ascii_hexdigit()) { u16::from_str_radix(h, 16).ok() } else { None }
    };
    let mut out = String::with_capacity(raw.len());
    let mut mudou = false;
    let mut i = 0;
    let mut copiado = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            i += 1;
            continue;
        }
        if b.get(i + 1) != Some(&b'u') {
            i += 2;
            continue;
        }
        let Some(u) = hex(i + 2) else {
            i += 2;
            continue;
        };
        if (0xD800..0xDC00).contains(&u) {
            let par = (b.get(i + 6) == Some(&b'\\') && b.get(i + 7) == Some(&b'u')).then(|| hex(i + 8)).flatten();
            if par.is_some_and(|l| (0xDC00..0xE000).contains(&l)) {
                i += 12;
                continue;
            }
        } else if !(0xDC00..0xE000).contains(&u) {
            i += 6;
            continue;
        }
        out.push_str(&raw[copiado..i]);
        out.push_str("\\ufffd");
        mudou = true;
        i += 6;
        copiado = i;
    }
    if !mudou {
        return None;
    }
    out.push_str(&raw[copiado..]);
    Some(out)
}

/// Interpreta uma linha JSONL. Linhas inválidas ou desconhecidas não geram nada.
pub fn parse_line(state: &mut TranscriptState, raw: &str, ctx: &ParseContext) -> LineResult {
    let j: Value = match serde_json::from_str(raw) {
        Ok(j) => j,
        Err(_) => match sem_substitutos_soltos(raw).and_then(|r| serde_json::from_str(&r).ok()) {
            Some(j) => j,
            None => return LineResult::vazio(ctx.now),
        },
    };
    let Value::Object(rec) = &j else { return LineResult::vazio(ctx.now) };
    let at = to_ms(rec.get("timestamp"));
    if let Some(at) = at {
        if state.first_at.is_none_or(|f| at < f) {
            state.first_at = Some(at);
        }
        if state.last_at.is_none_or(|l| at > l) {
            state.last_at = Some(at);
        }
    }
    let at = at.unwrap_or(ctx.now);
    let mut p = LineParser { s: state, ctx, j: rec, at, out: LineResult::vazio(at) };
    p.run();
    p.out
}

/// Título exibido: custom-title > agent-name > ai-title > último prompt (truncado).
pub fn title_of(state: &TranscriptState) -> Option<String> {
    let t = state.custom_title.as_ref().or(state.agent_name.as_ref()).or(state.ai_title.as_ref()).or(state.last_prompt.as_ref())?;
    (!t.is_empty()).then(|| truncate(t, 90))
}

// ------------------------------------------------------------------ prefixo do arquivo

// Linhas que importam para títulos/tarefas/estatísticas anteriores à janela lida no boot.
const PREFIX_MARKERS: &[&str] = &[
    "\"type\":\"assistant\"",
    "\"type\":\"custom-title\"",
    "\"type\":\"agent-name\"",
    "\"type\":\"ai-title\"",
    "\"type\":\"last-prompt\"",
    "\"type\":\"cost-state\"",
    "\"type\":\"permission-mode\"",
    // Início de um fork: a cópia da chamada Agent do pai que vem logo depois não é dele.
    "\"type\":\"fork-context-ref\"",
    // Lançamentos em segundo plano (para casar a notificação de término com o subagente/workflow).
    "\"async_launched\"",
    // Shells em segundo plano: lançamento e término (para saber quais ainda rodam). As versões sem `toolUseResult`
    // (a 2.1.355) só dizem o id no texto do resultado.
    "\"backgroundTaskId\"",
    "background with ID",
    "moved to the background",
    "<task-notification>",
];

/// A linha importa para o prefixo? `abertos`: os Bash/Monitor em segundo plano ainda sem resultado (o resultado traz
/// o id da tarefa, que o TaskStop usa: sem ele, a tarefa parada pareceria rodar até sair pela idade).
fn prefix_relevant(state: &TranscriptState, abertos: &HashSet<String>, line: &str) -> bool {
    if PREFIX_MARKERS.iter().any(|m| line.contains(m)) {
        return true;
    }
    if !abertos.is_empty() && line.contains("\"tool_result\"") && abertos.iter().any(|id| line.contains(id.as_str())) {
        return true;
    }
    if (!state.pending_task_creates.is_empty() || !state.stop_requests.is_empty()) && line.contains("\"tool_result\"") {
        return state.pending_task_creates.keys().chain(state.stop_requests.keys()).any(|id| line.contains(id.as_str()));
    }
    false
}

/// Sinal de shell com o horário da linha que o gerou.
#[derive(Clone, Debug, PartialEq)]
pub struct ShellEvent {
    pub signal: TranscriptSignal,
    pub at: Ms,
}

#[derive(Clone, Debug, Default)]
pub struct ScanOpts {
    pub id_prefix: String,
    /// Quantas atividades do trecho devolver (0 = nenhuma: só o estado).
    pub keep_activities: usize,
}

#[derive(Clone, Debug)]
pub struct PrefixScan {
    pub state: TranscriptState,
    /// Só os lançamentos em segundo plano ('launched').
    pub signals: Vec<TranscriptSignal>,
    pub activities: Vec<Activity>,
    pub shell_events: Vec<ShellEvent>,
}

/// Lê os bytes `[0, end)` de um transcript, só para recuperar títulos, tarefas e estatísticas anteriores à janela
/// lida no boot — e os lançamentos em segundo plano ('launched'), que casam notificações futuras com subagentes,
/// e os sinais de shells (`shell_events`), para achar shells em segundo plano ainda abertos.
/// Com `keep_activities`, também devolve as últimas N atividades desse trecho (ids com `id_prefix`),
/// para a linha do tempo longa não começar só no fim do arquivo.
/// (No TS é assíncrona, em stream; aqui lê em pedaços de 1 MiB — quem chama decide a thread.)
pub fn scan_prefix(path: &Path, end: u64, skip_usage: HashSet<String>, opts: &ScanOpts) -> io::Result<PrefixScan> {
    let mut state = TranscriptState::new(false);
    let mut signals = Vec::new();
    let mut shell_events = Vec::new();
    let mut activities: Vec<Activity> = Vec::new();
    state.skip_usage = Some(skip_usage);
    if end == 0 {
        return Ok(PrefixScan { state, signals, activities, shell_events });
    }
    let keep = opts.keep_activities;
    let ctx = ParseContext { id_prefix: opts.id_prefix.clone(), now: js::agora_ms(), activities: keep > 0 };
    let mut abertos: HashSet<String> = HashSet::new();
    let mut toma = |state: &mut TranscriptState, line: &str| {
        if keep == 0 && !prefix_relevant(state, &abertos, line) {
            return;
        }
        let r = parse_line(state, line, &ctx);
        for sig in r.signals {
            match &sig {
                TranscriptSignal::ShellStart(s) if s.background => {
                    abertos.insert(s.tool_use_id.clone());
                }
                TranscriptSignal::ShellResult { tool_use_id, .. } => {
                    abertos.remove(tool_use_id);
                }
                _ => {}
            }
            if matches!(sig, TranscriptSignal::Launched { .. }) {
                signals.push(sig.clone());
            }
            if sig.is_shell_signal() {
                shell_events.push(ShellEvent { signal: sig, at: r.at });
            }
        }
        if keep > 0 && !r.activities.is_empty() {
            activities.extend(r.activities.into_iter().map(|a| a.activity));
            if activities.len() > keep * 2 {
                activities.drain(..activities.len() - keep);
            }
        }
    };
    let mut pending = LineBuffer::new();
    let mut discarded = 0;
    let mut f = File::open(path)?.take(end);
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let fed = pending.push(&buf[..n]);
        discarded += fed.discarded;
        for line in fed.lines {
            let line = String::from_utf8_lossy(&line);
            if !line.is_empty() {
                toma(&mut state, &line);
            }
        }
    }
    if let Some(rest) = pending.flush() {
        let line = String::from_utf8_lossy(&rest);
        if !line.is_empty() {
            toma(&mut state, &line);
        }
    }
    if discarded > 0 {
        warn_oversized_line(path);
    }
    state.skip_usage = None;
    if activities.len() > keep {
        activities.drain(..activities.len() - keep);
    }
    Ok(PrefixScan { state, signals, activities, shell_events })
}

/// Mescla o que veio do prefixo do arquivo no estado montado a partir da janela final.
pub fn merge_prefix(state: &mut TranscriptState, prefix: &TranscriptState) {
    fn se_vazio(a: &mut Option<String>, b: &Option<String>) {
        if a.is_none() {
            a.clone_from(b);
        }
    }
    se_vazio(&mut state.custom_title, &prefix.custom_title);
    se_vazio(&mut state.agent_name, &prefix.agent_name);
    se_vazio(&mut state.ai_title, &prefix.ai_title);
    se_vazio(&mut state.last_prompt, &prefix.last_prompt);
    se_vazio(&mut state.model, &prefix.model);
    se_vazio(&mut state.git_branch, &prefix.git_branch);
    se_vazio(&mut state.permission_mode, &prefix.permission_mode);
    if let Some(p) = prefix.first_at
        && state.first_at.is_none_or(|f| p < f)
    {
        state.first_at = Some(p);
    }
    if !state.saw_task_replace
        && let Some(log) = &state.task_ops_log
    {
        state.tasks = log.iter().fold(prefix.tasks.clone(), |tasks, op| apply_task_op(&tasks, op));
    }
    state.task_ops_log = None;
    state.stats.tool_calls += prefix.stats.tool_calls;
    state.stats.tokens_in += prefix.stats.tokens_in;
    state.stats.tokens_out += prefix.stats.tokens_out;
    state.stats.subagents += prefix.stats.subagents;
    if !state.cost_seen && prefix.cost_seen {
        state.cost_seen = true;
        if prefix.stats.cost_usd.is_some() {
            state.stats.cost_usd = prefix.stats.cost_usd;
        }
        if prefix.stats.lines_added.is_some() {
            state.stats.lines_added = prefix.stats.lines_added;
        }
        if prefix.stats.lines_removed.is_some() {
            state.stats.lines_removed = prefix.stats.lines_removed;
        }
    }
    state.first_msg_ids = None;
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::cauda::{FileTail, MAX_LINE_BYTES, foi_avisado, texto_linha_grande};
    use crate::testes::l::{self, Via};
    use crate::testes::{LineOpts, PastaTemp, at};
    use serde_json::json;

    fn t0() -> Ms {
        js::data_para_ms("2026-10-06T10:00:00Z").unwrap()
    }

    fn feed(state: &mut TranscriptState, lines: &[String]) -> Vec<LineResult> {
        let ctx = ParseContext::new("acc:1", t0());
        lines.iter().map(|l| parse_line(state, l, &ctx)).collect()
    }

    fn acts(results: &[LineResult]) -> Vec<ParsedActivity> {
        results.iter().flat_map(|r| r.activities.clone()).collect()
    }

    fn o() -> LineOpts {
        LineOpts::default()
    }

    fn msg(id: &'static str) -> LineOpts {
        LineOpts { msg_id: Some(id), ..o() }
    }

    fn task(id: &str, title: &str, status: TaskStatus, active_form: Option<&str>) -> TaskItem {
        TaskItem { id: id.into(), title: title.into(), status, active_form: active_form.map(Into::into) }
    }

    fn saida(mut sinal: TranscriptSignal, arquivo: &str) -> TranscriptSignal {
        if let TranscriptSignal::ShellResult { output, .. } = &mut sinal {
            *output = Some(arquivo.into());
        }
        sinal
    }

    fn notif(tool_use_id: Option<&str>, task_id: Option<&str>, status: Option<&str>, summary: Option<&str>) -> TranscriptSignal {
        TranscriptSignal::Notification {
            tool_use_id: tool_use_id.map(Into::into),
            task_id: task_id.map(Into::into),
            status: status.map(Into::into),
            summary: summary.map(Into::into),
        }
    }

    fn shell_result(tool_use_id: &str, task_id: Option<&str>, error: bool) -> TranscriptSignal {
        TranscriptSignal::ShellResult { tool_use_id: tool_use_id.into(), task_id: task_id.map(Into::into), error, output: None }
    }

    fn so_shell_start(r: &LineResult) -> &ShellStart {
        match r.signals.as_slice() {
            [TranscriptSignal::ShellStart(s)] => s,
            outros => panic!("esperava um shellStart: {outros:?}"),
        }
    }

    // parseLine — atividades
    #[test]
    fn prompt_pensamento_ferramenta_resposta_e_fim_de_turno() {
        let t0 = t0();
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::prompt("Arruma o bug do carrinho", at(t0)),
                l::assistant(vec![l::thinking()], LineOpts { at: Some(t0 + 1000), msg_id: Some("m1"), ..o() }),
                l::assistant(vec![l::tool("tu1", "Read", json!({ "file_path": "/p/src/Cart.tsx" }))], LineOpts { at: Some(t0 + 2000), msg_id: Some("m1"), ..o() }),
                l::result("tu1", "conteúdo", at(t0 + 2500)),
                l::assistant(vec![l::text("Pronto, corrigi.")], LineOpts { at: Some(t0 + 3000), msg_id: Some("m2"), stop: Some("end_turn"), ..o() }),
                l::system("turn_duration", json!({ "durationMs": 65_000 }), at(t0 + 3100)),
            ],
        );
        let a = acts(&r);
        use ActivityKind::*;
        assert_eq!(a.iter().map(|x| x.activity.kind).collect::<Vec<_>>(), [Prompt, Think, Read, Respond, Done]);
        assert_eq!((a[2].activity.text.as_str(), a[2].activity.tool.as_deref(), a[2].activity.at), ("Lendo Cart.tsx", Some("Read"), t0 + 2000));
        assert_eq!((a[4].activity.text.as_str(), a[4].activity.duration_ms), ("Concluiu em 1min 5s", Some(65_000)));
        assert!(a.iter().all(|x| x.activity.id.starts_with("acc:1#")));
        assert_eq!(a.iter().map(|x| &x.activity.id).collect::<HashSet<_>>().len(), a.len());
        assert!(s.ended);
        assert_eq!(s.stats.tool_calls, 1);
    }

    #[test]
    fn ignora_meta_comandos_locais_lembretes_e_tipos_desconhecidos() {
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::meta("Caveat: mensagens locais", o()),
                l::prompt("<command-name>/clear</command-name>\n<command-message>clear</command-message>", o()),
                l::prompt("<local-command-stdout>ok</local-command-stdout>", o()),
                l::prompt("<system-reminder>x</system-reminder>", o()),
                l::raw("file-history-snapshot", json!({ "snapshot": {} })),
                l::raw("tipo-do-futuro", json!({ "x": 1 })),
                "isto não é json".into(),
                "[]".into(),
            ],
        );
        assert!(acts(&r).is_empty());
    }

    #[test]
    fn comando_de_barra_de_trabalho_vira_prompt() {
        let mut s = TranscriptState::default();
        let a = acts(&feed(
            &mut s,
            &[l::prompt("<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>123</command-args>", o())],
        ));
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].activity.kind, ActivityKind::Prompt);
        assert_eq!(a[0].activity.detail.as_deref(), Some("/review 123"));
    }

    #[test]
    fn um_unico_pensando_por_mensagem() {
        let t0 = t0();
        let mut s = TranscriptState::default();
        let a = acts(&feed(
            &mut s,
            &[
                l::assistant(vec![l::thinking()], LineOpts { at: Some(t0), msg_id: Some("m1"), ..o() }),
                l::assistant(vec![l::thinking()], LineOpts { at: Some(t0 + 100), msg_id: Some("m1"), ..o() }),
            ],
        ));
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn erro_de_ferramenta_antiga_vai_para_o_historico_sem_virar_a_atividade_atual() {
        let t0 = t0();
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::assistant(vec![l::tool("a", "Bash", json!({ "command": "npm test" })), l::tool("b", "Read", json!({ "file_path": "/x/y.ts" }))], at(t0)),
                l::result("a", "Exit code 1\nfalhou", LineOpts { error: true, ..at(t0 + 10) }),
                l::result("b", "Arquivo inexistente", LineOpts { error: true, ..at(t0 + 20) }),
            ],
        );
        let errors: Vec<ParsedActivity> = acts(&r).into_iter().filter(|x| x.activity.kind == ActivityKind::Error).collect();
        assert_eq!(errors.len(), 2);
        let e = &errors[0];
        assert_eq!((e.current, e.activity.text.as_str(), e.activity.detail.as_deref(), e.activity.error), (false, "Erro em Bash", Some("Exit code 1"), true));
        assert!(errors[1].current);
    }

    #[test]
    fn interrupcao_e_recusa() {
        let t0 = t0();
        let mut s = TranscriptState::default();
        let a = acts(&feed(
            &mut s,
            &[
                l::assistant(vec![l::tool("a", "Edit", json!({ "file_path": "/x/a.ts" }))], at(t0)),
                l::result(
                    "a",
                    "The user doesn't want to proceed with this tool use.",
                    LineOpts { error: true, extra_text: Some("[Request interrupted by user for tool use]".into()), ..o() },
                ),
                l::assistant(vec![l::tool("b", "Write", json!({ "file_path": "/x/b.ts" }))], at(t0 + 10)),
                l::result("b", "The user doesn't want to proceed with this tool use. The tool use was rejected", LineOpts { error: true, ..o() }),
            ],
        ));
        assert_eq!(a.iter().map(|x| x.activity.text.as_str()).collect::<Vec<_>>(), ["Editando a.ts", "Interrompido por você", "Escrevendo b.ts", "Você recusou: Write"]);
        assert!(!s.ended);
    }

    #[test]
    fn compactacao_erro_de_api_e_resultado_em_segundo_plano() {
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::system("compact_boundary", json!({ "compactMetadata": {} }), o()),
                l::system("api_error", json!({ "retryAttempt": 1 }), o()),
                l::system("api_error", json!({ "retryAttempt": 2 }), o()),
                l::notification("toolu_bg", "completed", "Tudo certo", o()),
            ],
        );
        let a = acts(&r);
        assert_eq!(a.iter().map(|x| x.activity.kind).collect::<Vec<_>>(), [ActivityKind::Compact, ActivityKind::Wait, ActivityKind::Other]);
        assert_eq!(a[2].activity.detail.as_deref(), Some("Tudo certo"));
        assert_eq!(r[3].signals, [notif(Some("toolu_bg"), Some("t1"), Some("completed"), Some("Tudo certo"))]);
    }

    // parseLine — títulos, tarefas e números
    #[test]
    fn titulo_custom_title_agent_name_ai_title_ultimo_prompt() {
        let mut s = TranscriptState::default();
        feed(&mut s, &[l::prompt("Faz a página de checkout com resumo", o())]);
        assert_eq!(title_of(&s).as_deref(), Some("Faz a página de checkout com resumo"));
        feed(&mut s, &[l::raw("ai-title", json!({ "aiTitle": "Checkout" }))]);
        assert_eq!(title_of(&s).as_deref(), Some("Checkout"));
        feed(&mut s, &[l::raw("agent-name", json!({ "agentName": "Agente X" }))]);
        assert_eq!(title_of(&s).as_deref(), Some("Agente X"));
        feed(&mut s, &[l::raw("custom-title", json!({ "customTitle": "Loja" }))]);
        assert_eq!(title_of(&s).as_deref(), Some("Loja"));
    }

    #[test]
    fn todowrite_substitui_a_lista_taskcreate_taskupdate_editam() {
        let mut s = TranscriptState::default();
        feed(
            &mut s,
            &[l::assistant(
                vec![l::tool(
                    "t1",
                    "TodoWrite",
                    json!({ "todos": [
                        { "content": "Ler código", "status": "completed", "activeForm": "Lendo código" },
                        { "content": "Corrigir", "status": "in_progress", "activeForm": "Corrigindo" },
                    ] }),
                )],
                o(),
            )],
        );
        assert_eq!(
            s.tasks.iter().map(|t| (t.id.as_str(), t.title.as_str(), t.status)).collect::<Vec<_>>(),
            [("1", "Ler código", TaskStatus::Completed), ("2", "Corrigir", TaskStatus::InProgress)]
        );
        let mut s2 = TranscriptState::default();
        feed(
            &mut s2,
            &[
                l::assistant(vec![l::tool("c1", "TaskCreate", json!({ "subject": "Escrever testes", "activeForm": "Escrevendo testes" }))], o()),
                l::result("c1", "Task #7 created successfully", LineOpts { tool_use_result: Some(json!({ "task": { "id": "7", "subject": "Escrever testes" } })), ..o() }),
                l::assistant(vec![l::tool("c2", "TaskCreate", json!({ "subject": "Revisar" }))], o()),
                l::result("c2", "Task #8 created successfully: Revisar", o()),
                l::assistant(vec![l::tool("u1", "TaskUpdate", json!({ "taskId": "7", "status": "in_progress" }))], o()),
                l::assistant(vec![l::tool("u2", "TaskUpdate", json!({ "taskId": "8", "status": "deleted" }))], o()),
            ],
        );
        assert_eq!(s2.tasks, [task("7", "Escrever testes", TaskStatus::InProgress, Some("Escrevendo testes"))]);
    }

    #[test]
    fn tokens_linhas_da_mesma_mensagem_contam_uma_vez() {
        let mut s = TranscriptState::default();
        let uso = |i: u64, out: u64, cr: u64, cc: u64| json!({ "input_tokens": i, "output_tokens": out, "cache_read_input_tokens": cr, "cache_creation_input_tokens": cc });
        feed(
            &mut s,
            &[
                l::assistant(vec![l::thinking()], LineOpts { usage: Some(uso(2, 3, 1000, 50)), ..msg("m1") }),
                l::assistant(vec![l::tool("x", "Bash", json!({ "command": "ls" }))], LineOpts { usage: Some(uso(2, 40, 1000, 50)), ..msg("m1") }),
                l::assistant(vec![l::text("ok")], LineOpts { usage: Some(uso(5, 7, 0, 0)), ..msg("m2") }),
            ],
        );
        assert_eq!(s.stats.tokens_in, 1052 + 5);
        assert_eq!(s.stats.tokens_out, 40 + 7);
        assert_eq!(s.stats.tool_calls, 1);
    }

    #[test]
    fn cost_state_mais_recente_vale_modelo_branch_e_modo_de_permissao() {
        let mut s = TranscriptState::default();
        feed(
            &mut s,
            &[
                l::raw("cost-state", json!({ "totalCostUSD": 0.5, "totalLinesAdded": 10, "totalLinesRemoved": 2 })),
                l::raw("cost-state", json!({ "totalCostUSD": 1.23456, "totalLinesAdded": 30, "totalLinesRemoved": 4 })),
                l::raw("permission-mode", json!({ "permissionMode": "auto" })),
                l::assistant(vec![l::text("oi")], LineOpts { model: Some("claude-opus-teste"), git_branch: Some("feat/x"), ..o() }),
                l::assistant(vec![l::text("oi")], LineOpts { model: Some("<synthetic>"), git_branch: Some("HEAD"), ..o() }),
            ],
        );
        assert_eq!((s.stats.cost_usd, s.stats.lines_added, s.stats.lines_removed), (Some(1.2346), Some(30), Some(4)));
        assert_eq!(s.model.as_deref(), Some("claude-opus-teste"));
        assert_eq!(s.git_branch.as_deref(), Some("feat/x"));
        assert_eq!(s.permission_mode.as_deref(), Some("auto"));
    }

    // parseLine — sinais de subagentes
    #[test]
    fn agent_em_primeiro_plano_spawn_e_termino() {
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::assistant(vec![l::tool("toolu_a", "Agent", json!({ "description": "Revisar código", "subagent_type": "Explore", "prompt": "..." }))], o()),
                l::result("toolu_a", "resumo", LineOpts { tool_use_result: Some(json!({ "status": "completed", "agentId": "abc123", "totalTokens": 10 })), ..o() }),
            ],
        );
        match r[0].signals.as_slice() {
            [TranscriptSignal::Spawn(sp)] => assert_eq!(
                (sp.tool_use_id.as_str(), sp.tool.as_str(), sp.description.as_deref(), sp.subagent_type.as_deref(), sp.background),
                ("toolu_a", "Agent", Some("Revisar código"), Some("Explore"), false)
            ),
            outros => panic!("{outros:?}"),
        }
        assert_eq!(r[1].signals, [TranscriptSignal::Finished { tool_use_id: "toolu_a".into(), agent_id: Some("abc123".into()), run_id: None, error: false }]);
        assert_eq!(s.stats.subagents, 1);
    }

    #[test]
    fn em_segundo_plano_lancado_nao_termina_e_depois_notificacao() {
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::assistant(vec![l::tool("toolu_b", "Agent", json!({ "description": "Pesquisar", "subagent_type": "fork", "run_in_background": "true" }))], o()),
                l::result("toolu_b", "lançado", LineOpts { tool_use_result: Some(json!({ "isAsync": true, "status": "async_launched", "agentId": "bg1" })), ..o() }),
                l::assistant(vec![l::tool("toolu_w", "Workflow", json!({ "scriptPath": "/x.js" }))], o()),
                l::result("toolu_w", "ok", LineOpts { tool_use_result: Some(json!({ "status": "async_launched", "taskId": "w1", "runId": "wf_1" })), ..o() }),
                l::assistant(vec![l::tool("toolu_s", "TaskStop", json!({ "task_id": "w1" }))], o()),
                l::result("toolu_s", "parado", o()),
            ],
        );
        assert!(matches!(&r[0].signals[0], TranscriptSignal::Spawn(sp) if sp.background));
        assert_eq!(r[1].signals, [TranscriptSignal::Launched { tool_use_id: "toolu_b".into(), agent_id: Some("bg1".into()), run_id: None, task_id: None }]);
        assert_eq!(
            r[3].signals,
            [TranscriptSignal::Launched { tool_use_id: "toolu_w".into(), agent_id: None, run_id: Some("wf_1".into()), task_id: Some("w1".into()) }]
        );
        assert_eq!(r[5].signals, [TranscriptSignal::Stopped { task_id: "w1".into() }]);
    }

    #[test]
    fn fork_a_copia_herdada_nao_vira_spawn_nem_termino_a_instrucao_vira_o_prompt() {
        let mut s = TranscriptState::default();
        let mut lines = l::fork_start("fk1", "toolu_fk", "Desenhe as poses novas", LineOpts { agent_id: Some("fk1"), ..o() });
        lines.push(l::assistant(vec![l::tool("r1", "Read", json!({ "file_path": "/projetos/demo/a.ts" }))], LineOpts { agent_id: Some("fk1"), ..o() }));
        let r = feed(&mut s, &lines);
        assert!(r.iter().all(|x| x.signals.is_empty()));
        let a = acts(&r);
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].activity.kind, ActivityKind::Prompt);
        assert!(a[0].activity.text.contains("Desenhe as poses novas"));
        assert_eq!((a[1].activity.kind, a[1].activity.text.as_str()), (ActivityKind::Read, "Lendo a.ts"));
        assert_eq!((s.stats.subagents, s.stats.tool_calls), (0, 1));
        assert_eq!(s.last_prompt.as_deref(), Some("Desenhe as poses novas"));
        assert!(!s.pending_tools.contains_key("toolu_fk"));
        assert_eq!(fork_directive("<fork-boilerplate>\nregras\n</fork-boilerplate>\n\nYour directive: Faça X"), "Faça X");
    }

    #[test]
    fn notificacao_enfileirada_queue_operation_tambem_sinaliza_sem_atividade() {
        let mut s = TranscriptState::default();
        let line = json!({
            "type": "queue-operation",
            "operation": "enqueue",
            "content": "<task-notification><tool-use-id>toolu_q</tool-use-id><status>completed</status></task-notification>",
        })
        .to_string();
        let r = parse_line(&mut s, &line, &ParseContext::new("p", t0()));
        assert!(r.activities.is_empty());
        assert_eq!(r.signals, [notif(Some("toolu_q"), None, Some("completed"), None)]);
    }

    /// Subagente na 2.1.355: o aviso vem numa linha meta (`origin.kind` "task-notification") com o texto do sistema
    /// antes, e uma linha pode juntar dois avisos. Outra linha meta que cite um aviso não conta.
    #[test]
    fn aviso_de_tarefa_numa_linha_meta_do_subagente() {
        let mut s = TranscriptState::default();
        let aviso = |id: &str| format!("<task-notification>\n<task-id>{id}</task-id>\n<tool-use-id>toolu_{id}</tool-use-id>\n<status>completed</status>\n<summary>Background command \"x\" completed (exit code 0)</summary>\n</task-notification>");
        let linha = |origem: Option<&str>, texto: String| {
            let mut j = json!({ "type": "user", "isMeta": true, "isSidechain": true, "message": { "role": "user", "content": texto } });
            if let Some(o) = origem {
                j["origin"] = json!({ "kind": o, "producer": "session-task" });
            }
            j.to_string()
        };
        let aviso_do_sistema = "[SYSTEM NOTIFICATION - NOT USER INPUT]\nThis is an automated background-task event, NOT a message from the user.\n\n";
        let ctx = ParseContext::new("p", t0());
        let r = parse_line(&mut s, &linha(Some("task-notification"), format!("{aviso_do_sistema}{}\n\n{}", aviso("b1"), aviso("b2"))), &ctx);
        let ids: Vec<_> = r
            .signals
            .iter()
            .filter_map(|x| match x {
                TranscriptSignal::Notification { task_id, status, .. } => Some((task_id.clone(), status.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(ids, [(Some("b1".into()), Some("completed".into())), (Some("b2".into()), Some("completed".into()))]);
        assert!(parse_line(&mut s, &linha(None, aviso("b3")), &ctx).signals.is_empty());
    }

    #[test]
    fn parse_task_notification_campos() {
        assert_eq!(
            parse_task_notification("<task-notification><task-id>x</task-id><status>killed</status></task-notification>"),
            TaskNotification { task_id: Some("x".into()), tool_use_id: None, status: Some("killed".into()), summary: None }
        );
    }

    // parseLine — sinais de shells
    #[test]
    fn bash_em_segundo_plano_inicio_lancamento_e_termino_pela_fila_e_pela_mensagem() {
        let t0 = t0();
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::assistant(
                    vec![l::tool(
                        "toolu_bg",
                        "Bash",
                        json!({ "command": "API_TOKEN=abc123456 vendor/bin/phpunit", "description": "Rodar a suíte completa em grupos com phpunit", "run_in_background": true, "timeout": 600000 }),
                    )],
                    at(t0),
                ),
                l::bg_launched("toolu_bg", "bo0ov3q3l", at(t0 + 500)),
                l::shell_notification(
                    Via::Queue,
                    "bo0ov3q3l",
                    Some("toolu_bg"),
                    "completed",
                    Some("Background command \"x\" completed (exit code 0)"),
                    at(t0 + 60_000),
                ),
                l::shell_notification(Via::Message, "bo0ov3q3l", Some("toolu_bg"), "completed", None, at(t0 + 60_100)),
            ],
        );
        assert_eq!(
            r[0].signals,
            [TranscriptSignal::ShellStart(ShellStart {
                tool_use_id: "toolu_bg".into(),
                label: "Rodar a suíte completa em grupos com phpunit".into(),
                command: Some("API_TOKEN=*** vendor/bin/phpunit".into()),
                background: true,
                kind: crate::tipos::ShellKind::Shell,
                at: t0,
                timeout_ms: None,
            })]
        );
        assert_eq!(r[1].signals, [saida(shell_result("toolu_bg", Some("bo0ov3q3l"), false), "/tmp/tasks/bo0ov3q3l.output")]);
        assert_eq!(r[1].at, t0 + 500);
        assert!(r[2].activities.is_empty());
        assert_eq!(r[2].at, t0 + 60_000);
        assert_eq!(r[2].signals, [notif(Some("toolu_bg"), Some("bo0ov3q3l"), Some("completed"), Some("Background command \"x\" completed (exit code 0)"))]);
        assert!(matches!(&r[3].signals[0], TranscriptSignal::Notification { task_id: Some(t), .. } if t == "bo0ov3q3l"));
        assert_eq!(r[3].activities[0].activity.text, "Recebeu resultado em segundo plano");
    }

    #[test]
    fn bash_em_primeiro_plano_inicio_sem_segundo_plano_e_resultado_sem_id() {
        let mut s = TranscriptState::default();
        let r = feed(&mut s, &[l::assistant(vec![l::tool("fg", "Bash", json!({ "command": "npm test" }))], o()), l::result("fg", "ok, 10 testes", o())]);
        let sh = so_shell_start(&r[0]);
        assert_eq!((sh.tool_use_id.as_str(), sh.label.as_str(), sh.background), ("fg", "Rodando testes", false));
        assert_eq!(r[1].signals, [shell_result("fg", None, false)]);
    }

    #[test]
    fn a_saida_de_um_comando_em_primeiro_plano_nao_e_confundida_com_um_id_de_segundo_plano() {
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::assistant(vec![l::tool("fg", "Bash", json!({ "command": "cat log" }))], o()),
                l::result("fg", "linha 1\nCommand running in background with ID: bzzzz", o()),
                l::assistant(vec![l::tool("fg2", "Bash", json!({ "command": "jq . t.jsonl" }))], o()),
                // Caso real: um comando que imprime o JSON de um tool_result com essa frase na primeira linha.
                l::result("fg2", r#"[{"tool_use_id":"toolu_x","type":"tool_result","content":"Command running in background with ID: bo0ov3q3l. Output"}]"#, o()),
                l::assistant(vec![l::tool("bg", "Bash", json!({ "command": "sleep 99", "run_in_background": true }))], o()),
                // Versões sem toolUseResult.backgroundTaskId: o id vem do texto do próprio Claude Code.
                l::result("bg", "Command running in background with ID: b7x2k9. Output is being written to: /tmp/x", o()),
            ],
        );
        assert_eq!(r[1].signals, [shell_result("fg", None, false)]);
        assert_eq!(r[3].signals, [shell_result("fg2", None, false)]);
        assert_eq!(r[5].signals, [shell_result("bg", Some("b7x2k9"), false)]);
    }

    /// A ferramenta PowerShell do Claude Code no Windows: em segundo plano é uma tarefa como a do Bash (o mesmo texto
    /// com o id), e a atividade descreve o comando.
    #[test]
    fn powershell_em_segundo_plano_e_uma_tarefa_como_a_do_bash() {
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::assistant(
                    vec![l::tool("ps", "PowerShell", json!({ "command": "powershell -File testes.ps1", "description": "Testes e medidas", "run_in_background": true }))],
                    o(),
                ),
                l::result("ps", "Command running in background with ID: b5z9xhz7l. Output is being written to: C:\\tmp\\b5z9xhz7l.output", o()),
                l::assistant(vec![l::tool("ps2", "PowerShell", json!({ "command": "Get-ChildItem" }))], o()),
                l::result("ps2", "a.txt", o()),
            ],
        );
        let inicio = r[0].signals.iter().find_map(|x| match x {
            TranscriptSignal::ShellStart(st) => Some((st.background, st.label.clone())),
            _ => None,
        });
        assert_eq!(inicio, Some((true, "Testes e medidas".to_string())));
        assert_eq!(
            r[1].signals,
            [TranscriptSignal::ShellResult { tool_use_id: "ps".into(), task_id: Some("b5z9xhz7l".into()), error: false, output: Some("C:\\tmp\\b5z9xhz7l.output".into()) }]
        );
        assert_eq!(r[3].signals, [shell_result("ps2", None, false)]);
        assert!(r[0].activities.iter().any(|a| a.activity.text.contains("Testes e medidas")), "{:?}", r[0].activities.iter().map(|a| &a.activity.text).collect::<Vec<_>>());
    }

    #[test]
    fn monitor_killshell_taskstop_fim_de_turno_e_interrupcao() {
        let mut s = TranscriptState::default();
        let r = feed(
            &mut s,
            &[
                l::assistant(
                    vec![l::tool("mon", "Monitor", json!({ "description": "erros no deploy.log", "command": "tail -f deploy.log | grep --line-buffered ERROR", "timeout_ms": 600000 }))],
                    o(),
                ),
                l::result("mon", "Monitor started with ID: m4k2z9", LineOpts { tool_use_result: Some(json!({ "taskId": "m4k2z9" })), ..o() }),
                l::assistant(vec![l::tool("k1", "KillShell", json!({ "shell_id": "bo0ov3q3l" }))], o()),
                l::result("k1", "killed", o()),
                l::system("turn_duration", json!({ "durationMs": 1_000 }), o()),
                l::prompt("[Request interrupted by user]", o()),
            ],
        );
        let sh = so_shell_start(&r[0]);
        assert_eq!(
            (sh.kind, sh.background, sh.label.as_str(), sh.timeout_ms),
            (crate::tipos::ShellKind::Monitor, true, "erros no deploy.log", Some(600_000.0))
        );
        assert_eq!(r[1].signals, [shell_result("mon", Some("m4k2z9"), false)]);
        assert_eq!(r[3].signals, [TranscriptSignal::Stopped { task_id: "bo0ov3q3l".into() }]);
        assert_eq!(r[4].signals, [TranscriptSignal::TurnEnd]);
        assert_eq!(r[5].signals, [TranscriptSignal::TurnEnd]);
    }

    #[test]
    fn lancamento_cujo_tool_use_ficou_antes_da_janela_ainda_sinaliza() {
        let mut s = TranscriptState::default();
        let r = feed(&mut s, &[l::bg_launched("toolu_antes", "bantes1", o())]);
        assert_eq!(r[0].signals, [saida(shell_result("toolu_antes", Some("bantes1"), false), "/tmp/tasks/bantes1.output")]);
    }

    #[test]
    fn scan_prefix_devolve_os_sinais_de_shell_do_comeco_do_arquivo_com_o_horario_de_cada_linha() {
        let t0 = t0();
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("s.jsonl");
        let lines = [
            l::assistant(vec![l::tool("b1", "Bash", json!({ "command": "npm run build", "run_in_background": true }))], at(t0)),
            l::bg_launched("b1", "bbuild", at(t0 + 1_000)),
            l::shell_notification(Via::Queue, "bbuild", Some("b1"), "completed", None, at(t0 + 9_000)),
        ];
        let texto: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&file, &texto).unwrap();
        let prefix = scan_prefix(&file, texto.len() as u64, HashSet::new(), &ScanOpts::default()).unwrap();
        let tipo = |s: &TranscriptSignal| match s {
            TranscriptSignal::ShellStart(_) => "shellStart",
            TranscriptSignal::ShellResult { .. } => "shellResult",
            TranscriptSignal::Notification { .. } => "notification",
            _ => "outro",
        };
        assert_eq!(
            prefix.shell_events.iter().map(|e| (tipo(&e.signal), e.at)).collect::<Vec<_>>(),
            [("shellStart", t0), ("shellResult", t0 + 1_000), ("notification", t0 + 9_000)]
        );
    }

    /// O começo do transcript de um subagente (lido só com as linhas que importam) na 2.1.355, sem `toolUseResult`: o
    /// resultado do Bash em segundo plano só diz o id no texto. Sem essa linha, o TaskStop com o id não casava e a
    /// tarefa parada parecia rodar até sair pela idade (24 h).
    #[test]
    fn scan_prefix_casa_o_task_stop_com_o_id_do_texto_do_resultado() {
        let t0 = t0();
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("agent-x.jsonl");
        let lines = [
            l::assistant(vec![l::tool("b1", "Bash", json!({ "command": "sleep 999", "run_in_background": true }))], at(t0)),
            l::result("b1", "Command running in background with ID: bparado. Output is being written to: /tmp/x", at(t0 + 1_000)),
            l::assistant(vec![l::tool("b2", "Bash", json!({ "command": "cargo test", "run_in_background": true }))], at(t0 + 2_000)),
            l::result("b2", "Command running in background with ID: brodando. Output is being written to: /tmp/y", at(t0 + 3_000)),
            l::assistant(vec![l::tool("s1", "TaskStop", json!({ "task_id": "bparado" }))], at(t0 + 4_000)),
            l::result("s1", r#"{"message":"Successfully stopped task: bparado (sleep 999)"}"#, at(t0 + 4_100)),
        ];
        let texto: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&file, &texto).unwrap();
        let prefix = scan_prefix(&file, texto.len() as u64, HashSet::new(), &ScanOpts::default()).unwrap();
        let mut shells = crate::shells::ShellTracker::new();
        for e in &prefix.shell_events {
            match &e.signal {
                TranscriptSignal::ShellStart(s) => shells.start("sub", s),
                TranscriptSignal::ShellResult { tool_use_id, task_id, error, .. } => shells.result(tool_use_id, task_id.as_deref(), *error, e.at),
                TranscriptSignal::Stopped { task_id } => {
                    shells.stop(task_id, e.at);
                }
                _ => {}
            }
        }
        let abertos: Vec<Option<String>> = shells.open_background().into_iter().map(|j| j.task_id).collect();
        assert_eq!(abertos, [Some("brodando".to_string())]);
    }

    #[test]
    fn scan_prefix_ignora_linha_acima_do_teto_e_le_as_vizinhas() {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("s.jsonl");
        let mut body = format!("{}\n", l::raw("custom-title", json!({ "customTitle": "Antes" }))).into_bytes();
        body.extend_from_slice(br#"{"type":"agent-name","sessionId":"sess-teste","agentName":""#);
        body.extend(std::iter::repeat_n(0x6e, MAX_LINE_BYTES));
        body.extend_from_slice(b"\"}\n");
        body.extend_from_slice(format!("{}\n", l::raw("ai-title", json!({ "aiTitle": "Depois" }))).as_bytes());
        std::fs::write(&file, &body).unwrap();
        let prefix = scan_prefix(&file, body.len() as u64, HashSet::new(), &ScanOpts::default()).unwrap();
        assert_eq!(prefix.state.custom_title.as_deref(), Some("Antes"));
        assert_eq!(prefix.state.ai_title.as_deref(), Some("Depois"));
        // Booleano de propósito: o valor antigo é a linha gigante, e o diff não pode imprimi-la.
        assert!(prefix.state.agent_name.is_none());
        assert!(foi_avisado(&format!("oversize-line:{}", file.display())));
        assert!(texto_linha_grande(&file).contains("8 MiB"));
    }

    // janela final + prefixo em segundo plano
    #[test]
    fn mescla_titulos_tarefas_e_numeros_sem_contar_duas_vezes() {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("s.jsonl");
        let uso = |out: u64| json!({ "input_tokens": 1, "output_tokens": out, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0 });
        let prefix_lines = [
            l::raw("custom-title", json!({ "customTitle": "Projeto antigo" })),
            l::assistant(vec![l::tool("c1", "TaskCreate", json!({ "subject": "Primeira" }))], msg("p1")),
            l::result("c1", "Task #1 created successfully", o()),
            l::raw("cost-state", json!({ "totalCostUSD": 2, "totalLinesAdded": 5, "totalLinesRemoved": 1 })),
            // Mensagem que atravessa a fronteira: primeira linha no prefixo...
            l::assistant(vec![l::thinking()], LineOpts { usage: Some(uso(1)), ..msg("mx") }),
        ];
        let tail_lines = [
            // ...e a segunda (uso final) na janela.
            l::assistant(vec![l::tool("t9", "Bash", json!({ "command": "ls" }))], LineOpts { usage: Some(uso(50)), ..msg("mx") }),
            l::assistant(vec![l::tool("u1", "TaskUpdate", json!({ "taskId": "1", "status": "completed" }))], msg("t2")),
        ];
        let prefix_text: String = prefix_lines.iter().map(|l| format!("{l}\n")).collect();
        let tail_text: String = tail_lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&file, format!("{prefix_text}{tail_text}")).unwrap();
        let end = prefix_text.len() as u64;

        let mut tail = FileTail::new(&file);
        tail.offset = end;
        let mut state = TranscriptState::new(true);
        let ctx = ParseContext::new("a", t0());
        for line in tail.read().unwrap().lines {
            parse_line(&mut state, &line, &ctx);
        }
        assert!(state.tasks.is_empty());
        let tail_tokens_out = state.stats.tokens_out;

        let prefix = scan_prefix(&file, end, state.first_msg_ids.clone().unwrap(), &ScanOpts::default()).unwrap();
        merge_prefix(&mut state, &prefix.state);
        assert_eq!(title_of(&state).as_deref(), Some("Projeto antigo"));
        assert_eq!(state.tasks, [task("1", "Primeira", TaskStatus::Completed, None)]);
        assert_eq!(state.stats.cost_usd, Some(2.0));
        assert_eq!(state.stats.tool_calls, 3);
        // 'mx' foi contada só pela janela (uso final); 'p1' veio do prefixo.
        assert_eq!(state.stats.tokens_out, tail_tokens_out + 5);
    }

    fn taskcreate_preserva_a_tarefa_concluida_do_prefixo(antes: bool) {
        let mut prefix = TranscriptState::default();
        feed(
            &mut prefix,
            &[
                l::assistant(vec![l::tool("c1", "TaskCreate", json!({ "subject": "Antiga" }))], o()),
                l::result("c1", "Task #1 created successfully", o()),
                l::assistant(vec![l::tool("u1", "TaskUpdate", json!({ "taskId": "1", "status": "completed" }))], o()),
            ],
        );
        let mut state = TranscriptState::new(true);
        feed(&mut state, &[l::assistant(vec![l::tool("c2", "TaskCreate", json!({ "subject": "Nova" }))], o())]);
        let result = l::result("c2", "Task #29 created successfully", o());
        if antes {
            feed(&mut state, std::slice::from_ref(&result));
        }
        merge_prefix(&mut state, &prefix);
        if !antes {
            assert_eq!(state.tasks.len(), 2);
            assert_eq!(state.tasks[0], task("1", "Antiga", TaskStatus::Completed, None));
            feed(&mut state, &[result]);
        }
        assert_eq!(state.tasks, [task("1", "Antiga", TaskStatus::Completed, None), task("29", "Nova", TaskStatus::Pending, None)]);
    }

    #[test]
    fn taskcreate_preserva_a_tarefa_concluida_do_prefixo_quando_o_resultado_chega_antes_da_mesclagem() {
        taskcreate_preserva_a_tarefa_concluida_do_prefixo(true);
    }

    #[test]
    fn taskcreate_preserva_a_tarefa_concluida_do_prefixo_quando_o_resultado_chega_depois_da_mesclagem() {
        taskcreate_preserva_a_tarefa_concluida_do_prefixo(false);
    }

    #[test]
    fn apply_task_op_ignora_atualizacao_de_tarefa_desconhecida() {
        let op = TaskOp::Update { id: "9".into(), status: Some(TaskOpStatus::Set(TaskStatus::Completed)), title: None, active_form: None };
        assert!(apply_task_op(&[], &op).is_empty());
    }

    // Só do port: o JSON.parse aceita metade de par substituto solta; a linha não pode sumir.
    #[test]
    fn linha_com_substituto_solto_nao_se_perde() {
        let mut s = TranscriptState::default();
        let line = r#"{"type":"custom-title","customTitle":"a\ud800b 😀 c\\ud800"}"#;
        parse_line(&mut s, line, &ParseContext::new("p", t0()));
        assert_eq!(s.custom_title.as_deref(), Some("a\u{FFFD}b 😀 c\\ud800"));
    }
}
