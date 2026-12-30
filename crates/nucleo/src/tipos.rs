//! O contrato entre o núcleo e a interface: o mesmo modelo de `shared/types.ts` do app original, em Rust.
//! O núcleo monta um [`OfficeSnapshot`] e a interface só desenha o que está nele.

use serde::{Deserialize, Serialize};

/// Momento em milissegundos desde a época Unix (como o `Date.now()` do app original).
pub type Ms = i64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Main,
    Sub,
}

/// Estado de alto nível de um agente.
/// - working: processando um turno;
/// - waiting: precisa do usuário (permissão, pergunta, plano);
/// - idle: terminou o turno e espera a próxima instrução;
/// - shell: terminou o turno, mas espera shell(s) em segundo plano;
/// - done: subagente concluiu;
/// - offline: sessão encerrada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentStatus {
    Working,
    Waiting,
    Idle,
    Shell,
    Done,
    Offline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellKind {
    Shell,
    Monitor,
}

/// Um comando de shell que o agente está esperando terminar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellJob {
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub command: Option<String>,
    #[serde(default)]
    pub started_at: Ms,
    #[serde(default)]
    pub background: bool,
    pub kind: ShellKind,
    /// Arquivo onde o Claude Code grava a saída da tarefa em segundo plano ("Output is being written to: …").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityKind {
    Prompt,
    Think,
    Respond,
    Read,
    Search,
    Edit,
    Write,
    Run,
    Test,
    Git,
    Web,
    Browser,
    Plan,
    Delegate,
    Communicate,
    Ask,
    Mcp,
    Skill,
    Wait,
    Error,
    Compact,
    Done,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: String,
    pub kind: ActivityKind,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub text: String,
    pub detail: Option<String>,
    pub tool: Option<String>,
    #[serde(default)]
    pub at: Ms,
    pub duration_ms: Option<i64>,
    #[serde(default)]
    pub error: bool,
    #[serde(default)]
    pub questions: Vec<AskQuestion>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskOption {
    pub index: usize,
    #[serde(default)]
    pub label: String,
    pub description: Option<String>,
}

/// Uma pergunta do AskUserQuestion, já mascarada e cortada.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskQuestion {
    pub index: usize,
    #[serde(default)]
    pub question: String,
    pub header: Option<String>,
    #[serde(default)]
    pub multi_select: bool,
    #[serde(default)]
    pub options: Vec<AskOption>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskItem {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub status: TaskStatus,
    pub active_form: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStats {
    #[serde(default)]
    pub tool_calls: u64,
    /// input + cache read + cache creation.
    #[serde(default)]
    pub tokens_in: u64,
    #[serde(default)]
    pub tokens_out: u64,
    #[serde(rename = "costUSD")]
    pub cost_usd: Option<f64>,
    pub lines_added: Option<u64>,
    pub lines_removed: Option<u64>,
    #[serde(default)]
    pub subagents: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    /// Claude Code: principal "<conta>:<pid>", sub "<sessionId>:<agentId>".
    pub id: String,
    pub kind: AgentKind,
    pub provider: Option<Provider>,
    pub parent_id: Option<String>,
    #[serde(default)]
    pub room_id: String,
    /// Pasta onde a conversa começou (onde ela roda e é retomada). Levada para outra sala, continua a mesma.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Nome exibido: o da conversa (o escolhido no Escritório, senão o título do Claude Code).
    #[serde(default)]
    pub name: String,
    /// Nome do personagem (o boneco), usado só no editor de personagem.
    pub personagem: Option<String>,
    /// O nome exibido foi escolhido no Escritório (renomear).
    #[serde(default)]
    pub nome_proprio: bool,
    /// 'f' ou 'm': dica para a arte variar o visual.
    #[serde(default = "look_padrao")]
    pub look: char,
    #[serde(default)]
    pub role: String,
    /// Título da sessão (principal) ou descrição da tarefa (sub).
    pub title: Option<String>,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub account: String,
    pub status: AgentStatus,
    pub waiting_for: Option<String>,
    pub activity: Option<Activity>,
    #[serde(default)]
    pub recent: Vec<Activity>,
    #[serde(default)]
    pub tasks: Vec<TaskItem>,
    #[serde(default)]
    pub shells: Vec<ShellJob>,
    pub model: Option<String>,
    pub git_branch: Option<String>,
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub started_at: Ms,
    #[serde(default)]
    pub last_event_at: Ms,
    #[serde(default)]
    pub status_since: Ms,
    #[serde(default)]
    pub stats: AgentStats,
    #[serde(default)]
    pub seed: u32,
    /// Peças escolhidas no editor do personagem (o JSON de `AppearanceParts`; a interface converte com o crate `arte`).
    pub parts: Option<serde_json::Value>,
    #[serde(default)]
    pub custom: bool,
    #[serde(default)]
    pub background: bool,
    #[serde(default)]
    pub fork: bool,
    pub permission: Option<PermissionRequestInfo>,
    /// A sessão acabou, mas ele fica parado na sala até a pessoa remover.
    #[serde(default)]
    pub guardado: bool,
    pub project: Option<String>,
    #[serde(default)]
    pub can_message: bool,
    /// Sessão de outra IA (não o Claude Code) aberta aqui num terminal: o programa dela (ver [`OutraIa`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outra_ia: Option<OutraIa>,
}

impl AgentInfo {
    /// É do Claude Code (não do Codex lido do disco nem de uma sessão de outra IA)? Só estes têm transcript, retomar,
    /// bifurcar, assumir e o resto que depende do Claude.
    pub fn do_claude(&self) -> bool {
        self.provider != Some(Provider::Codex) && self.outra_ia.is_none()
    }
}

/// O começo do id do agente de uma sessão de outra IA (`outra-ia:<ia>:<pid>`): nada do Claude Code tem este id.
pub const PREFIXO_OUTRA_IA: &str = "outra-ia:";

/// O id do agente é de uma sessão de outra IA?
pub fn e_de_outra_ia(agente: &str) -> bool {
    agente.starts_with(PREFIXO_OUTRA_IA)
}

/// Uma sessão de outra IA (não o Claude Code) num terminal do app: o programa interativo dela (o Codex CLI do ChatGPT,
/// o `agy` do Gemini, o Codex CLI com o provedor da NVIDIA do Nemotron...), com a conta e as aprovações dela. Fica
/// guardada com a sessão (o guardião devolve ao reabrir o app) e vai para o agente do escritório.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutraIa {
    /// O tipo (`chatgpt`, `gemini`, `nemotron`; outro id numa IA que a pessoa acrescentar): o app monta o programa por
    /// ele ao abrir e ao restaurar.
    pub id: String,
    /// O nome que aparece ("ChatGPT"; marca, igual nos dois idiomas).
    pub nome: String,
    /// A cor da IA (`#rrggbb`): a camisa do boneco ("o outro time").
    pub cor: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub folder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomInfo {
    /// cwd normalizado do projeto.
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub slot: u32,
    #[serde(default)]
    pub seed: u32,
    #[serde(default)]
    pub created_at: Ms,
    #[serde(default)]
    pub pinned: bool,
    pub account: Option<String>,
    #[serde(default)]
    pub projects: Vec<ProjectInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    #[serde(default)]
    pub utilization: f64,
    pub resets_at: Option<Ms>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsage {
    pub five_hour: Option<UsageWindow>,
    pub seven_day: Option<UsageWindow>,
    pub seven_day_opus: Option<UsageWindow>,
    pub seven_day_sonnet: Option<UsageWindow>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub no_quota: bool,
    #[serde(default)]
    pub fetched_at: Ms,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageStatus {
    Ok,
    Stale,
    Disabled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub id: String,
    pub provider: Option<Provider>,
    #[serde(default)]
    pub short: String,
    #[serde(default)]
    pub name: String,
    pub email: Option<String>,
    pub organization: Option<String>,
    pub plan: Option<String>,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub config_dir: String,
    #[serde(default)]
    pub sessions: u32,
    pub usage: Option<AccountUsage>,
    pub usage_status: UsageStatus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    #[serde(default)]
    pub label: String,
    pub provider: Option<Provider>,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub sessions: u32,
    #[serde(default)]
    pub ok: bool,
    pub error: Option<String>,
}

/// Sessão do Claude que não foi aberta por um terminal do Escritório e ainda não foi importada.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternoInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub account: String,
    pub provider: Option<Provider>,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub room_name: String,
    pub status: AgentStatus,
    #[serde(default)]
    pub status_since: Ms,
    #[serde(default)]
    pub started_at: Ms,
    pub waiting_for: Option<String>,
    pub activity: Option<String>,
    #[serde(default)]
    pub ignorada: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyInfo {
    pub id: String,
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub agent_id: String,
    pub resumed: Option<String>,
    pub from_agent: Option<String>,
    pub forked_from: Option<String>,
    #[serde(default)]
    pub nativo: bool,
    #[serde(default)]
    pub shell: bool,
    #[serde(default)]
    pub started_at: Ms,
    pub exited_at: Option<Ms>,
    pub exit_code: Option<i32>,
    /// Terminal de outra IA (não o Claude Code): o programa dela (`None` = o Claude Code ou o shell).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outra_ia: Option<OutraIa>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotMeta {
    #[serde(default)]
    pub sources: Vec<SourceInfo>,
    #[serde(default)]
    pub started_at: Ms,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub terminal: bool,
    /// Pasta pessoal (para encurtar caminhos com "~").
    pub casa: Option<String>,
    /// Configuração das sessões de fora (`None` = recurso desligado).
    pub externos_mostrar_todas: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeSnapshot {
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub server_time: Ms,
    #[serde(default)]
    pub rooms: Vec<RoomInfo>,
    #[serde(default)]
    pub agents: Vec<AgentInfo>,
    #[serde(default)]
    pub ptys: Vec<PtyInfo>,
    #[serde(default)]
    pub externos: Vec<ExternoInfo>,
    #[serde(default)]
    pub accounts: Vec<AccountInfo>,
    pub meta: SnapshotMeta,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedItem {
    pub id: String,
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub room_id: String,
    #[serde(default)]
    pub agent_name: String,
    #[serde(default)]
    pub room_name: String,
    pub account: Option<String>,
    pub activity: Activity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoticeLevel {
    Info,
    Success,
    Warn,
    Alert,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub id: String,
    pub level: NoticeLevel,
    #[serde(default)]
    pub text: String,
    pub agent_id: Option<String>,
    pub room_id: Option<String>,
    #[serde(default)]
    pub at: Ms,
}

// ------------------------------------------------------------------ conversa (terminal)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    Command,
    Diff,
    Json,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SystemLevel {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcaoDaPergunta {
    #[serde(default)]
    pub rotulo: String,
    pub descricao: Option<String>,
}

/// Pergunta de um AskUserQuestion como aparece na conversa.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerguntaDaConversa {
    #[serde(default)]
    pub pergunta: String,
    pub tag: Option<String>,
    #[serde(default)]
    pub varias: bool,
    #[serde(default)]
    pub opcoes: Vec<OpcaoDaPergunta>,
}

/// Uma linha da conversa, lida do transcript.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum TerminalEntry {
    User { id: String, at: Ms, text: String },
    Assistant { id: String, at: Ms, text: String },
    Thinking { id: String, at: Ms, text: Option<String> },
    Tool { id: String, at: Ms, tool: String, title: String, input: Option<String>, input_kind: Option<InputKind>, perguntas: Vec<PerguntaDaConversa> },
    Result { id: String, at: Ms, tool_use_id: String, text: String, error: bool, truncated: bool },
    System { id: String, at: Ms, text: String, detail: Option<String>, level: Option<SystemLevel> },
}

impl TerminalEntry {
    pub fn id(&self) -> &str {
        match self {
            TerminalEntry::User { id, .. }
            | TerminalEntry::Assistant { id, .. }
            | TerminalEntry::Thinking { id, .. }
            | TerminalEntry::Tool { id, .. }
            | TerminalEntry::Result { id, .. }
            | TerminalEntry::System { id, .. } => id,
        }
    }
}

// ------------------------------------------------------------------ permissões

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionSuggestionInfo {
    pub index: usize,
    #[serde(default)]
    pub rules: Vec<String>,
    pub mode: Option<String>,
    #[serde(default)]
    pub destination: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestInfo {
    pub id: String,
    pub provider: Option<Provider>,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub icon: String,
    pub input: Option<String>,
    pub input_kind: Option<InputKind>,
    pub subagent: Option<String>,
    #[serde(default)]
    pub suggestions: Vec<PermissionSuggestionInfo>,
    #[serde(default)]
    pub questions: Vec<AskQuestion>,
    #[serde(default)]
    pub queued: u32,
    #[serde(default)]
    pub nativo: bool,
    #[serde(default)]
    pub created_at: Ms,
    #[serde(default)]
    pub expires_at: Ms,
}

// ------------------------------------------------------------------ conversa nativa

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativoComando {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub argument_hint: Option<String>,
    /// Outros nomes do comando (`/reset` e `/new` para o `/clear`).
    #[serde(default)]
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativoModelo {
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub display_name: String,
    pub description: Option<String>,
    /// O id que o valor escolhe (`resolvedModel`: "opus" → "claude-opus-5-5").
    #[serde(default)]
    pub resolved_model: Option<String>,
    /// Os níveis de esforço que o modelo aceita (`supportedEffortLevels`; vazio = o modelo não tem esforço).
    #[serde(default)]
    pub esforcos: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativoNaFila {
    pub id: String,
    #[serde(default)]
    pub texto: String,
    #[serde(default)]
    pub imagens: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AoVivo {
    pub id: String,
    #[serde(default)]
    pub texto: String,
    #[serde(default)]
    pub pensando: bool,
    pub uuid: Option<String>,
}

/// O Remote Control de uma sessão nativa (o acesso pelo celular ou por claude.ai/code).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativoRemoto {
    /// Pedido e sem resposta ainda (o Claude Code está conectando).
    #[serde(default)]
    pub conectando: bool,
    /// O link da sessão em claude.ai/code (ligado).
    pub url: Option<String>,
    /// Não ligou, ou a conexão caiu.
    pub erro: Option<String>,
}

/// Um aviso passageiro da conversa nativa (`system`/`api_retry` e `rate_limit_event` do Claude Code): ele está tentando
/// de novo depois de um erro da API, ou bateu (ou está perto de bater) o limite de uso. Some quando o turno continua.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo")]
pub enum NativoAviso {
    /// A tentativa `tentativa` de `maximo`, que sai em `ate` (hora, em ms); o erro que a causou (o código da API).
    Tentativa { tentativa: u32, maximo: Option<u32>, ate: Option<Ms>, erro: Option<String> },
    /// O limite de uso: `bloqueado` (recusado até liberar) ou só perto dele; quando libera (ms), qual janela
    /// (`five_hour`, `seven_day`…) e quanto já foi usado (0 a 1).
    Limite { bloqueado: bool, libera: Option<Ms>, janela: Option<String>, uso: Option<f64> },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativoEstado {
    #[serde(default)]
    pub ocupado: bool,
    pub desde: Option<Ms>,
    pub fase: Option<String>,
    pub tokens: Option<u64>,
    #[serde(default)]
    pub modo: String,
    pub modelo: Option<String>,
    #[serde(default)]
    pub modelos: Vec<NativoModelo>,
    #[serde(default)]
    pub comandos: Vec<NativoComando>,
    /// Comandos da lista que só funcionam no terminal do Claude Code (`terminal_slash_commands` do init).
    #[serde(default)]
    pub comandos_terminal: Vec<String>,
    #[serde(default)]
    pub fila: Vec<NativoNaFila>,
    pub ao_vivo: Option<AoVivo>,
    pub contexto_usados: Option<u64>,
    pub contexto_janela: Option<u64>,
    pub erro: Option<String>,
    pub encerrado: Option<i32>,
    /// Remote Control ligado, ligando ou com erro (`None` = desligado).
    pub remoto: Option<NativoRemoto>,
    /// O Claude Code diz que dá para ligar o Remote Control nesta conta (`remote_control_available`).
    #[serde(default)]
    pub remoto_disponivel: bool,
    /// O modelo que respondeu por último (o `message.model` do assistente): o usado de verdade.
    pub modelo_servido: Option<String>,
    /// O esforço em uso (`applied.effort` do `get_settings`: "low", "medium", "high", "xhigh", "max").
    pub esforco: Option<String>,
    /// O cache do prompt da conversa (quanto tempo ele ainda vale), como o relógio da extensão do VS Code.
    pub cache: Option<NativoCache>,
    /// Tentando de novo ou no limite de uso (`NativoAviso`): o aviso discreto dentro da conversa.
    #[serde(default)]
    pub aviso: Option<NativoAviso>,
    /// O próximo pedido que o Claude Code prevê depois do turno (`prompt_suggestion`, com `--prompt-suggestions`): a
    /// caixa vazia o mostra apagado, e o Tab o põe na caixa. Sai quando um turno começa ou uma mensagem é mandada.
    #[serde(default)]
    pub sugestao: Option<String>,
}

/// O cache do prompt: o pedido ao modelo que o renovou por último, a validade e quanto ele cobre.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativoCache {
    /// Quando o último pedido ao modelo saiu (o cache vale a partir daí).
    pub ancora: Option<Ms>,
    /// A validade do cache: 5 min ou 1 h (`None` = desconhecida).
    pub ttl_ms: Option<i64>,
    /// Os tokens que a próxima mensagem teria de pôr no cache de novo se ele expirar.
    pub tokens: Option<u64>,
    /// A conversa foi compactada depois (o cache não a cobre mais).
    pub compactado_em: Option<Ms>,
}

fn look_padrao() -> char {
    'f'
}
