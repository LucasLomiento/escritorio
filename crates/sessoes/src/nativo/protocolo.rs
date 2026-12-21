//! Sessão nativa: o Claude Code no modo estruturado (o mesmo canal do SDK oficial), em vez da tela do terminal (port de
//! `nativo/protocolo.ts`).
//!
//! ```text
//! claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
//!        --replay-user-messages --permission-prompt-tool stdio [--resume <sessão> [--fork-session]] [-n <nome>]
//!        [--permission-mode <modo>] [--model <modelo>] [--effort <nível>] [--prompt-suggestions]
//! ```
//!
//! Uma mensagem JSON por linha nos dois sentidos. O Escritório manda: `user` (o que você digitou, com imagens),
//! `control_request` (initialize, interrupt, set_permission_mode, set_model) e `control_response` (a resposta a um
//! pedido de permissão ou pergunta). O Claude manda: `system` (init, status, thinking_tokens, tarefas), `stream_event`
//! (a resposta chegando aos pedaços), `assistant`/`user` completos (os mesmos uuid do transcript), `result` (fim do
//! turno), `prompt_suggestion` (o próximo pedido previsto, depois do turno, com `--prompt-suggestions`),
//! `control_request` (can_use_tool: pedido de permissão, AskUserQuestion, ExitPlanMode) e `control_response` (às
//! perguntas do Escritório). A conversa continua sendo lida do transcript; daqui sai o que ele não tem: trabalhando
//! ou não, a resposta ao vivo, a fila, o modo, o modelo e os comandos. Tudo aqui é puro (sem processo nem rede).

use std::collections::{HashMap, HashSet};

use nucleo::atividade::describe_tool;
use nucleo::tipos::{AoVivo, Ms, NativoAviso, NativoCache, NativoComando, NativoEstado, NativoModelo, NativoNaFila, NativoRemoto};
use serde_json::{Map, Value, json};
use traducao::traduzir;

use crate::js::{self, corta16, len16, numero, objeto, texto};
use crate::permissoes::Resposta;

/// Argumentos fixos do modo estruturado.
pub const ARGS_NATIVO: [&str; 10] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
    "--replay-user-messages",
    "--permission-prompt-tool",
    "stdio",
];

/// Variável que o hook de permissões do app original (escritorio-permissoes) olha para não disputar os pedidos com a
/// sessão nativa. A sessão nativa deste app também a leva: o hook do app original continua instalado.
pub const VAR_NATIVO: &str = "ESCRITORIO_NATIVO";
/// Guarda como cada arquivo estava antes de uma mensagem sua (o que o Claude Code do terminal já faz), para o `/rewind`.
pub const VAR_PONTOS: &str = "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING";

/// Id do pedido `initialize` (a resposta traz comandos, modelos e o modo).
pub const ID_INICIO: &str = "escritorio-inicio";

/// Começo dos ids dos pedidos `remote_control` (ligar e desligar): a resposta é lida pelo id, também a que vem do diário
/// do guardião depois de o app reabrir.
pub const ID_REMOTO_LIGAR: &str = "escritorio-remoto-on-";
pub const ID_REMOTO_DESLIGAR: &str = "escritorio-remoto-off-";
/// Começo dos ids dos pedidos `rename_session` (o nome novo da conversa vai também para o Remote Control).
pub const ID_RENOMEAR: &str = "escritorio-renomear-";

/// Começo dos ids dos pedidos `get_settings` (o esforço em uso) e `apply_flag_settings` (mudar o esforço só nesta
/// sessão, sem escrever nada no `~/.claude`).
pub const ID_AJUSTES: &str = "escritorio-ajustes-";
pub const ID_ESFORCO: &str = "escritorio-esforco-";
/// E do `set_model` (a resposta pede o esforço de novo: cada modelo tem o seu).
pub const ID_MODELO: &str = "escritorio-modelo-";
/// E do `set_permission_mode` (a resposta traz o modo que valeu; recusado, a tela volta ao de antes).
pub const ID_MODO: &str = "escritorio-modo-";

/// Os níveis de esforço que o Claude Code conhece (`supportedEffortLevels`), do menor para o maior.
pub const ESFORCOS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// O pedido que muda o esforço desta sessão: as configurações "de linha de comando" (`apply_flag_settings`), que valem
/// só para o processo, como o `--effort`. A extensão do VS Code grava também no settings.json; o Escritório não.
pub fn pedido_esforco(id: &str, nivel: &str) -> Value {
    pedido_de_controle(id, json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": nivel}}))
}

/// O pedido das configurações em uso (a resposta traz `applied.effort`).
pub fn pedido_ajustes(id: &str) -> Value {
    pedido_de_controle(id, json!({"subtype": "get_settings"}))
}

/// O pedido do Remote Control: liga (com o nome da sessão em claude.ai/code) ou desliga. Quem conecta é o Claude Code.
pub fn pedido_remoto(id: &str, ligar: bool, nome: Option<&str>) -> Value {
    let mut r = json!({"subtype": "remote_control", "enabled": ligar});
    if let Some(n) = nome.map(js::trim).filter(|n| ligar && !n.is_empty()) {
        r["name"] = Value::String(corta(n, 60));
    }
    pedido_de_controle(id, r)
}

/// O pedido que renomeia a conversa (`rename_session`, com `source: "host"`, o `renameSession` do SDK): o Claude Code
/// grava o nome na conversa (o `custom-title` do transcript, como o `/rename`) e, com o Remote Control ligado, troca o
/// título da sessão em claude.ai/code e no app do celular. O nome vai numa linha só, com até 120 caracteres.
pub fn pedido_renomear(id: &str, titulo: &str) -> Value {
    let limpo = titulo.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    pedido_de_controle(id, json!({"subtype": "rename_session", "title": corta(&limpo, 120), "source": "host"}))
}

/// O argumento que liga as sugestões de próximo pedido: depois de cada turno, o Claude Code manda um
/// `prompt_suggestion` com o pedido que ele prevê (gasta um pouco da cota do plano).
pub const ARG_SUGESTOES: &str = "--prompt-suggestions";

/// Os argumentos da sessão nativa: os fixos, a conversa a retomar (ou copiar), o nome, os ajustes com que ela volta
/// (o modo, o modelo e o esforço; ver [`crate::memoria`]) e, com `sugestoes`, o [`ARG_SUGESTOES`].
pub fn args_nativos(resume: Option<&str>, fork: bool, nome: Option<&str>, ajustes: &crate::memoria::AjustesDaConversa, sugestoes: bool) -> Vec<String> {
    let mut a: Vec<String> = ARGS_NATIVO.iter().map(|s| s.to_string()).collect();
    if let Some(r) = resume.filter(|r| !r.is_empty()) {
        a.push("--resume".into());
        a.push(r.into());
        if fork {
            a.push("--fork-session".into());
        }
    }
    if let Some(n) = nome.filter(|n| !n.is_empty()) {
        a.push("-n".into());
        a.push(n.into());
    }
    a.extend(ajustes.args());
    if sugestoes {
        a.push(ARG_SUGESTOES.into());
    }
    a
}

/// O texto de um `prompt_suggestion` (`{"type": "prompt_suggestion", "suggestion": "..."}`): aparado, com até
/// [`SUGESTAO_MAX`] caracteres; vazio ou sem texto = nenhum.
pub fn sugestao_de(m: &Map<String, Value>) -> Option<String> {
    let s = js::trim(m.get("suggestion").and_then(Value::as_str)?);
    (!s.is_empty()).then(|| corta(s, SUGESTAO_MAX))
}

/// Imagem colada na mensagem.
#[derive(Clone, Debug, PartialEq)]
pub struct Imagem {
    pub media_type: String,
    /// Base64.
    pub data: String,
}

pub const TIPOS_IMAGEM: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Mensagem do usuário (texto e imagens), como o SDK manda.
pub fn mensagem_do_usuario(texto: &str, imagens: &[Imagem]) -> Value {
    let mut content: Vec<Value> = imagens.iter().map(|i| json!({"type": "image", "source": {"type": "base64", "media_type": i.media_type, "data": i.data}})).collect();
    if !texto.is_empty() {
        content.push(json!({"type": "text", "text": texto}));
    }
    json!({"type": "user", "session_id": "", "parent_tool_use_id": null, "message": {"role": "user", "content": content}})
}

pub fn pedido_de_controle(id: &str, request: Value) -> Value {
    json!({"type": "control_request", "request_id": id, "request": request})
}

pub fn resposta_de_controle(id: &str, response: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}})
}

/// A resposta de erro a um pedido do Claude que o Escritório não atende (o CLI não fica esperando).
pub fn erro_de_controle(id: &str, erro: &str) -> Value {
    json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": erro}})
}

/// Um uuid v4 aleatório (o da mensagem mandada: o replay volta com ele).
pub fn uuid_novo() -> String {
    let mut b = js::aleatorio(16);
    b.resize(16, 0);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// Pedido de permissão (can_use_tool) que o Claude mandou e espera resposta.
#[derive(Clone, Debug, PartialEq)]
pub struct PedidoNativo {
    pub request_id: String,
    pub tool: String,
    pub input: Map<String, Value>,
    pub suggestions: Value,
    pub tool_use_id: Option<String>,
    /// Subagente que pediu (o Claude manda o id dele quando não é o principal).
    pub agent_id: Option<String>,
}

/// O que a sessão precisa fazer depois de uma mensagem do Claude.
#[derive(Clone, Debug, PartialEq)]
pub enum Efeito {
    Pedido(Box<PedidoNativo>),
    Cancelado(String),
    FimDoTurno,
    /// Pedir as configurações em uso (o esforço): depois do initialize, de trocar o modelo ou o esforço.
    PedirAjustes,
    /// O Claude Code aceitou o `set_model` ou a mudança de esforço com este id: agora dá para lembrar (e pedir as
    /// configurações em uso, como o [`Efeito::PedirAjustes`]).
    AjusteAceito(String),
    /// Mandar esta resposta ao Claude (um pedido que o Escritório não atende: recusado na hora, para ele não esperar).
    Mandar(Value),
    /// A resposta a uma pergunta do app ([`super::perguntas`]), para quem perguntou: o corpo ou o erro do Claude Code.
    Respondida { id: String, resposta: Result<Value, String> },
}

/// Texto mais longo guardado da resposta ao vivo (o resto chega pelo transcript).
const AO_VIVO_MAX: usize = 200_000;
/// Texto mais longo guardado de uma sugestão de próximo pedido.
pub const SUGESTAO_MAX: usize = 2_000;
/// Mensagens na fila (mandadas e ainda não lidas); com ela cheia, a sessão não manda mais.
pub const FILA_MAX: usize = 50;

// as fases aparecem na conversa: traduzidas ao entrar (`traducao::traduzir`)
const PENSANDO: &str = tm!("Pensando");
const COMPACTANDO: &str = tm!("Compactando a conversa");

fn verdadeiro(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Some(_) => true,
    }
}

fn corta(s: &str, n: usize) -> String {
    corta16(s, n).to_string()
}

/// Estado de uma sessão, montado a partir das mensagens (ver [`NativoEstado`]).
pub struct Leitor {
    pub session_id: Option<String>,
    pub ocupado: bool,
    pub desde: Option<Ms>,
    pub fase: Option<String>,
    tokens_resposta: u64,
    tokens_pensando: u64,
    pub modo: String,
    /// O Claude Code já disse o modo de verdade (a resposta do initialize ou o `system`/`init`): antes, o `modo` é só o
    /// padrão.
    pub iniciado: bool,
    /// Pedidos `set_permission_mode` sem resposta: o id e o modo de antes (recusado, volta a ele).
    modos_pedidos: Vec<(String, String)>,
    /// Pedidos `set_model` e de esforço sem resposta: o id e o que valia antes (recusado, a tela volta a ele).
    modelos_pedidos: Vec<(String, Option<String>, Option<String>)>,
    esforcos_pedidos: Vec<(String, Option<String>)>,
    pub modelo: Option<String>,
    pub modelos: Vec<NativoModelo>,
    pub comandos: Vec<NativoComando>,
    pub comandos_terminal: Vec<String>,
    pub fila: Vec<NativoNaFila>,
    pub ao_vivo: Option<AoVivo>,
    /// (usados, janela).
    pub contexto: Option<(u64, Option<u64>)>,
    pub erro: Option<String>,
    pub encerrado: Option<i32>,
    pub remoto: Option<NativoRemoto>,
    pub remoto_disponivel: bool,
    /// A `bridge_epoch` da conexão ligada (uma queda de uma conexão anterior não derruba a atual).
    epoca_remoto: Option<u64>,
    pub modelo_servido: Option<String>,
    pub esforco: Option<String>,
    /// O cache do prompt (como o `promptCacheRecord` da extensão) e o id da resposta que o renovou por último.
    pub cache: Option<NativoCache>,
    cache_msg: Option<String>,
    /// Quando saiu o último pedido ao modelo que ainda não teve resposta (a âncora do cache).
    pedido_em: Option<Ms>,
    /// Tentando de novo ou no limite de uso (`avisos.rs`).
    pub aviso: Option<NativoAviso>,
    /// O próximo pedido que o Claude Code prevê (o último `prompt_suggestion`): sai quando um turno começa, quando
    /// uma mensagem é mandada e quando o processo sai.
    pub sugestao: Option<String>,
    /// Pedidos de permissão sem resposta, por request_id.
    pub pedidos: HashMap<String, PedidoNativo>,
    /// Ferramentas em andamento (tool_use sem resultado ainda), na ordem, para a fase.
    ferramentas: Vec<(String, String)>,
    seq_fila: u64,
    /// Mensagens que abriram um turno (mandadas com ele parado): um comando local (/context) não volta como replay.
    abriram: HashSet<String>,
    /// O uuid com que cada mensagem da fila foi mandada (pelo id do item): o replay volta com ele.
    uuids_fila: HashMap<String, String>,
    agora: Box<dyn Fn() -> Ms + Send>,
}

impl Default for Leitor {
    fn default() -> Self {
        Leitor::novo(Box::new(js::agora_ms))
    }
}

impl Leitor {
    pub fn novo(agora: Box<dyn Fn() -> Ms + Send>) -> Leitor {
        Leitor {
            session_id: None,
            ocupado: false,
            desde: None,
            fase: None,
            tokens_resposta: 0,
            tokens_pensando: 0,
            modo: "default".into(),
            iniciado: false,
            modos_pedidos: Vec::new(),
            modelos_pedidos: Vec::new(),
            esforcos_pedidos: Vec::new(),
            modelo: None,
            modelos: Vec::new(),
            comandos: Vec::new(),
            comandos_terminal: Vec::new(),
            fila: Vec::new(),
            ao_vivo: None,
            contexto: None,
            erro: None,
            encerrado: None,
            remoto: None,
            remoto_disponivel: false,
            epoca_remoto: None,
            modelo_servido: None,
            esforco: None,
            cache: None,
            cache_msg: None,
            pedido_em: None,
            aviso: None,
            sugestao: None,
            pedidos: HashMap::new(),
            ferramentas: Vec::new(),
            seq_fila: 0,
            abriram: HashSet::new(),
            uuids_fila: HashMap::new(),
            agora,
        }
    }

    pub fn estado(&self) -> NativoEstado {
        let tokens = self.tokens_resposta + self.tokens_pensando;
        NativoEstado {
            ocupado: self.ocupado,
            desde: self.desde,
            fase: self.fase.clone().filter(|f| !f.is_empty()),
            tokens: (self.ocupado && tokens > 0).then_some(tokens),
            modo: self.modo.clone(),
            modelo: self.modelo.clone().filter(|m| !m.is_empty()),
            modelos: self.modelos.clone(),
            comandos: self.comandos.clone(),
            comandos_terminal: self.comandos_terminal.clone(),
            fila: self.fila.clone(),
            ao_vivo: self.ao_vivo.clone().filter(|a| !a.texto.is_empty() || a.pensando),
            contexto_usados: self.contexto.map(|c| c.0),
            contexto_janela: self.contexto.and_then(|c| c.1),
            erro: self.erro.clone().filter(|e| !e.is_empty()),
            encerrado: self.encerrado,
            remoto: self.remoto.clone(),
            remoto_disponivel: self.remoto_disponivel,
            modelo_servido: self.modelo_servido.clone().filter(|m| !m.is_empty()),
            esforco: self.esforco.clone().filter(|e| !e.is_empty()),
            cache: self.cache.clone(),
            aviso: self.aviso.clone(),
            sugestao: self.sugestao.clone(),
        }
    }

    /// O Escritório mandou uma mensagem: com ele trabalhando, ela fica na fila até ele ler.
    pub fn enviada(&mut self, texto: &str, imagens: u32) -> NativoNaFila {
        self.enviada_com_uuid(texto, imagens, None)
    }

    /// Como [`Leitor::enviada`], com o uuid com que a mensagem foi mandada (o replay dela volta com ele). Passando de
    /// [`FILA_MAX`], a mais antiga sai da lista (o Claude ainda vai lê-la) e o erro avisa.
    pub fn enviada_com_uuid(&mut self, texto: &str, imagens: u32, uuid: Option<&str>) -> NativoNaFila {
        self.seq_fila += 1;
        let item = NativoNaFila { id: format!("f{}", self.seq_fila), texto: texto.to_string(), imagens };
        self.fila.push(item.clone());
        if let Some(u) = uuid.filter(|u| !u.is_empty()) {
            self.uuids_fila.insert(item.id.clone(), u.to_string());
        }
        let transbordou = self.fila.len() > FILA_MAX;
        if transbordou {
            let saiu = self.fila.remove(0);
            self.uuids_fila.remove(&saiu.id);
            self.abriram.remove(&saiu.id);
        }
        // a pessoa mandou outra coisa (ou a sugestão): a sugestão de antes não vale mais
        self.sugestao = None;
        if !self.ocupado {
            self.abriram.insert(item.id.clone());
            self.comecar(None);
        }
        self.erro = transbordou.then(|| trf!("A fila passou de {n} mensagens: a mais antiga saiu da lista (o Claude ainda vai lê-la).", n = FILA_MAX));
        super::avisos::ao_enviar(&mut self.aviso);
        self.anotar_pedido();
        item
    }

    fn comecar(&mut self, at: Option<Ms>) {
        let at = at.unwrap_or_else(|| (self.agora)());
        // um turno começou (ou continua): a sugestão era para depois do anterior
        self.sugestao = None;
        self.ocupado = true;
        self.desde.get_or_insert(at);
        self.fase.get_or_insert_with(|| traduzir(PENSANDO).into());
    }

    fn terminar(&mut self) {
        self.ocupado = false;
        self.desde = None;
        self.fase = None;
        self.tokens_resposta = 0;
        self.tokens_pensando = 0;
        self.ao_vivo = None;
        self.ferramentas.clear();
    }

    /// Uma linha de saída do Claude (ou do diário do guardião, ao reconectar).
    pub fn linha(&mut self, linha: &str) -> Vec<Efeito> {
        let Ok(v) = serde_json::from_str::<Value>(linha) else { return Vec::new() };
        match v.as_object() {
            Some(m) => self.mensagem(m),
            None => Vec::new(),
        }
    }

    pub fn mensagem(&mut self, m: &Map<String, Value>) -> Vec<Efeito> {
        match m.get("type").and_then(Value::as_str) {
            Some("system") => self.sistema(m),
            // os pedaços de um subagente (com parent_tool_use_id) não são a resposta da conversa principal
            Some("stream_event") if verdadeiro(m.get("parent_tool_use_id")) => {}
            Some("stream_event") => {
                if let Some(e) = objeto(m.get("event")) {
                    self.trecho(e);
                } else {
                    self.trecho(&Map::new());
                }
            }
            Some("assistant") => self.assistente(m),
            Some("user") => self.usuario(m),
            Some("result") => {
                self.resultado(m);
                return vec![Efeito::FimDoTurno];
            }
            Some("control_request") => return self.pedido(m),
            Some("rate_limit_event") => super::avisos::ao_limite(&mut self.aviso, m),
            // o próximo pedido previsto (depois do turno): não abre nem fecha turno, não entra na conversa
            Some("prompt_suggestion") => {
                if let Some(s) = sugestao_de(m) {
                    self.sugestao = Some(s);
                }
            }
            Some("control_cancel_request") => {
                let Some(id) = texto(m.get("request_id")) else { return Vec::new() };
                if self.pedidos.remove(id).is_none() {
                    return Vec::new();
                }
                return vec![Efeito::Cancelado(id.to_string())];
            }
            Some("control_response") => {
                let vazio = Map::new();
                return self.resposta(objeto(m.get("response")).unwrap_or(&vazio)).into_iter().collect();
            }
            // o que o Escritório mandou antes de o app reabrir (diário do guardião)
            Some("escritorio_in") => {
                let vazio = Map::new();
                self.entrada_antiga(objeto(m.get("msg")).unwrap_or(&vazio));
            }
            _ => {}
        }
        Vec::new()
    }

    fn sistema(&mut self, m: &Map<String, Value>) {
        if let Some(sid) = texto(m.get("session_id")) {
            self.session_id = Some(sid.to_string());
        }
        match m.get("subtype").and_then(Value::as_str) {
            Some("init") => {
                if let Some(modelo) = texto(m.get("model")) {
                    self.modelo = Some(modelo.to_string());
                }
                if let Some(modo) = texto(m.get("permissionMode")) {
                    self.modo = modo.to_string();
                    self.iniciado = true;
                }
                if let Some(fora) = m.get("terminal_slash_commands").and_then(Value::as_array) {
                    self.comandos_terminal = fora.iter().filter_map(Value::as_str).map(str::to_string).collect();
                }
                if self.comandos.is_empty()
                    && let Some(cmds) = m.get("slash_commands").and_then(Value::as_array)
                {
                    let fora = &self.comandos_terminal;
                    self.comandos = cmds
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|c| !fora.iter().any(|f| f == c))
                        .map(|name| NativoComando { name: name.to_string(), description: String::new(), argument_hint: None, aliases: Vec::new() })
                        .collect();
                }
            }
            Some("status") => {
                if let Some(modo) = texto(m.get("permissionMode")) {
                    self.modo = modo.to_string();
                }
                match m.get("status").and_then(Value::as_str) {
                    Some("requesting") => {
                        self.comecar(None);
                        if self.ferramentas.is_empty() {
                            self.fase = Some(traduzir(PENSANDO).into());
                        }
                    }
                    Some("compacting") => {
                        self.comecar(None);
                        self.fase = Some(traduzir(COMPACTANDO).into());
                    }
                    _ => {}
                }
            }
            // a lista mudou no meio da sessão (skill nova, plugin recarregado): a do initialize, com descrições
            Some("commands_changed") => {
                if let Some(cmds) = m.get("commands").and_then(Value::as_array) {
                    self.comandos = comandos_de(cmds);
                }
            }
            // a ponte do Remote Control: caiu (ou a organização desligou) a conexão ligada agora, ou falhou ainda
            // conectando (antes da resposta ao pedido)
            Some("bridge_state") => {
                let epoca = numero(m.get("bridge_epoch")).map(|n| n.max(0.0) as u64);
                let desta = epoca.is_none() || self.epoca_remoto.is_none() || epoca == self.epoca_remoto;
                let ligado = self.remoto.as_ref().is_some_and(|r| r.url.is_some());
                let conectando = self.remoto.as_ref().is_some_and(|r| r.conectando);
                let motivo = texto(m.get("error")).or_else(|| texto(m.get("message"))).map(|e| corta(e, 300));
                match m.get("state").and_then(Value::as_str) {
                    Some("failed") if ligado && desta => {
                        let e = match motivo {
                            Some(e) => trf!("a conexão com claude.ai/code caiu ({e})", e),
                            None => tr!("a conexão com claude.ai/code caiu").into(),
                        };
                        self.remoto = Some(NativoRemoto { conectando: false, url: None, erro: Some(e) });
                    }
                    Some("failed") if conectando => {
                        let e = match motivo {
                            Some(e) => trf!("não conectou com claude.ai/code ({e})", e),
                            None => tr!("não conectou com claude.ai/code").into(),
                        };
                        self.remoto = Some(NativoRemoto { conectando: false, url: None, erro: Some(e) });
                    }
                    Some("policy_disabled") if desta => {
                        self.remoto = Some(NativoRemoto { conectando: false, url: None, erro: Some(tr!("o Remote Control foi desligado pela organização").into()) });
                    }
                    _ => {}
                }
            }
            Some("api_retry") => self.aviso = Some(super::avisos::de_tentativa(m, (self.agora)())),
            Some("rate_limit_event") => super::avisos::ao_limite(&mut self.aviso, m),
            Some("thinking_tokens") => {
                if let Some(n) = numero(m.get("estimated_tokens")) {
                    self.tokens_pensando = self.tokens_pensando.max(n.max(0.0) as u64);
                }
            }
            Some("task_started") => {
                if m.get("is_backgrounded") != Some(&Value::Bool(true))
                    && let Some(d) = texto(m.get("description"))
                {
                    self.fase = Some(d.to_string());
                }
            }
            Some("compact_boundary") => {
                // nos dois idiomas: o idioma pode ter mudado no meio da compactação
                if self.fase.as_deref().is_some_and(|f| f == COMPACTANDO || f == traducao::em_ingles(COMPACTANDO)) {
                    self.fase = Some(traduzir(PENSANDO).into());
                }
                self.compactou();
            }
            _ => {}
        }
    }

    /// Pedaço da resposta chegando (só o principal: os de subagentes, com parent_tool_use_id, nem chegam aqui).
    fn trecho(&mut self, e: &Map<String, Value>) {
        match e.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                let msg = objeto(e.get("message"));
                let id = texto(msg.and_then(|m| m.get("id"))).unwrap_or("").to_string();
                if let Some(u) = objeto(msg.and_then(|m| m.get("usage"))) {
                    self.quadro_do_cache(&id, u);
                }
                self.comecar(None);
                super::avisos::ao_continuar(&mut self.aviso);
                self.ao_vivo = Some(AoVivo { id, texto: String::new(), pensando: false, uuid: None });
            }
            Some("content_block_start") => {
                let b = objeto(e.get("content_block"));
                let tipo = b.and_then(|b| b.get("type")).and_then(Value::as_str);
                let vivo = self.ao_vivo.get_or_insert_with(|| AoVivo { id: String::new(), texto: String::new(), pensando: false, uuid: None });
                match tipo {
                    Some("thinking") | Some("redacted_thinking") => {
                        vivo.pensando = true;
                        self.fase = Some(traduzir(PENSANDO).into());
                    }
                    Some("text") => {
                        // um bloco de texto novo: o anterior (com uuid) já está indo para o transcript
                        *vivo = AoVivo { id: vivo.id.clone(), texto: String::new(), pensando: false, uuid: None };
                        self.fase = Some(tr!("Escrevendo").into());
                    }
                    Some("tool_use") => {
                        if let Some(nome) = texto(b.and_then(|b| b.get("name"))) {
                            self.fase = Some(trf!("Preparando {nome}", nome));
                        }
                    }
                    _ => {}
                }
            }
            Some("content_block_delta") => {
                let d = objeto(e.get("delta"));
                if d.and_then(|d| d.get("type")).and_then(Value::as_str) == Some("text_delta")
                    && let Some(t) = d.and_then(|d| d.get("text")).and_then(Value::as_str)
                    && let Some(vivo) = self.ao_vivo.as_mut()
                {
                    if len16(&vivo.texto) < AO_VIVO_MAX {
                        vivo.texto.push_str(t);
                    }
                    vivo.pensando = false;
                    self.tokens_resposta += (js::round(len16(t) as f64 / 4.0) as u64).max(1);
                }
            }
            Some("message_delta") => {
                if let Some(out) = numero(objeto(e.get("usage")).and_then(|u| u.get("output_tokens"))) {
                    self.tokens_resposta = self.tokens_resposta.max(out.max(0.0) as u64);
                }
            }
            _ => {}
        }
    }

    /// Bloco completo (o mesmo uuid do transcript): o texto ao vivo some quando a conversa mostrar este uuid.
    fn assistente(&mut self, m: &Map<String, Value>) {
        if verdadeiro(m.get("parent_tool_use_id")) {
            return;
        }
        let vazio = Map::new();
        let msg = objeto(m.get("message")).unwrap_or(&vazio);
        let blocos: &[Value] = msg.get("content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let uuid = texto(m.get("uuid")).map(str::to_string);
        // o modelo que respondeu de verdade (a saída de um comando local vem como "<synthetic>")
        if let Some(modelo) = texto(msg.get("model")).filter(|x| *x != "<synthetic>") {
            self.modelo_servido = Some(modelo.to_string());
            if let Some(u) = objeto(msg.get("usage")) {
                let id = texto(msg.get("id")).unwrap_or("").to_string();
                self.quadro_do_cache(&id, u);
            }
        }
        for raw in blocos {
            let Some(b) = raw.as_object() else { continue };
            match b.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let Some(t) = b.get("text").and_then(Value::as_str) else { continue };
                    if msg.get("model").and_then(Value::as_str) == Some("<synthetic>") {
                        // a saída de um comando local (/context, /model): ele não volta como replay; o mandado com ele
                        // trabalhando sai da fila aqui (o mandado parado sai no fim do turno)
                        if m.contains_key("local_command_source")
                            && let Some(k) = self.fila.iter().position(|f| f.texto.starts_with('/') && !self.abriram.contains(&f.id))
                        {
                            let item = self.fila.remove(k);
                            self.uuids_fila.remove(&item.id);
                        }
                        continue;
                    }
                    let id = texto(msg.get("id")).map(str::to_string).or_else(|| self.ao_vivo.as_ref().map(|a| a.id.clone())).unwrap_or_default();
                    self.ao_vivo = Some(AoVivo { id, texto: corta(t, AO_VIVO_MAX), pensando: false, uuid: uuid.clone() });
                }
                Some("tool_use") => {
                    let id = texto(b.get("id"));
                    let nome = texto(b.get("name")).unwrap_or("ferramenta");
                    let input = b.get("input").filter(|v| v.is_object()).cloned().unwrap_or_else(|| Value::Object(Map::new()));
                    let desc = describe_tool(nome, &input);
                    if let Some(id) = id {
                        match self.ferramentas.iter_mut().find(|(k, _)| k == id) {
                            Some(f) => f.1 = desc.text.clone(),
                            None => self.ferramentas.push((id.to_string(), desc.text.clone())),
                        }
                    }
                    self.fase = Some(desc.text);
                    if self.ao_vivo.as_ref().is_some_and(|a| a.uuid.is_none()) {
                        self.ao_vivo = None;
                    }
                }
                _ => {}
            }
        }
        if !self.ocupado && !blocos.is_empty() {
            self.comecar(None);
        }
    }

    /// Resultado de ferramenta (a fase volta para a próxima em andamento) ou mensagem do usuário lida (sai da fila).
    fn usuario(&mut self, m: &Map<String, Value>) {
        let content = objeto(m.get("message")).and_then(|msg| msg.get("content"));
        if let Some(blocos) = content.and_then(Value::as_array) {
            let mut resultado = false;
            for b in blocos.iter().filter_map(Value::as_object) {
                if b.get("type").and_then(Value::as_str) == Some("tool_result") {
                    resultado = true;
                    if let Some(id) = texto(b.get("tool_use_id")) {
                        self.ferramentas.retain(|(k, _)| k != id);
                    }
                }
            }
            if resultado {
                self.fase = Some(self.ferramentas.last().map(|f| f.1.clone()).unwrap_or_else(|| traduzir(PENSANDO).into()));
                // o resultado volta ao modelo num pedido novo (só os do principal renovam o cache dele)
                if !verdadeiro(m.get("parent_tool_use_id")) {
                    self.anotar_pedido();
                }
                return;
            }
        }
        if verdadeiro(m.get("parent_tool_use_id")) {
            return;
        }
        if m.get("isCompactSummary") == Some(&Value::Bool(true)) {
            self.compactou();
        }
        // O Claude leu uma mensagem: ela sai da fila. O replay volta com o uuid com que ela foi mandada; sem ele (uma
        // mandada sem uuid), vale o mesmo texto, e um replay sem uuid e sem par tira a mais antiga. Um replay com um
        // uuid que não é de nenhuma da fila (de outro cliente, como o Remote Control) não mexe nela, nem as outras
        // mensagens de "usuário" (avisos de tarefas, comandos).
        let t = texto_de(content);
        let replay = m.get("isReplay") == Some(&Value::Bool(true));
        let k = match texto(m.get("uuid")) {
            Some(u) => self
                .fila
                .iter()
                .position(|f| self.uuids_fila.get(&f.id).is_some_and(|x| x == u))
                .or_else(|| self.fila.iter().position(|f| f.texto == t && !self.uuids_fila.contains_key(&f.id))),
            None => self.fila.iter().position(|f| f.texto == t).or_else(|| (replay && !self.fila.is_empty()).then_some(0)),
        };
        let Some(k) = k else { return };
        let at = texto(m.get("timestamp")).and_then(js::data_iso_ms);
        if !self.ocupado {
            self.comecar(at);
        }
        let item = self.fila.remove(k);
        self.abriram.remove(&item.id);
        self.uuids_fila.remove(&item.id);
        self.anotar_pedido();
    }

    fn resultado(&mut self, m: &Map<String, Value>) {
        self.terminar();
        super::avisos::ao_terminar(&mut self.aviso);
        let usage = objeto(m.get("usage"));
        let soma = |u: Option<&Map<String, Value>>| -> f64 {
            ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().map(|k| numero(u.and_then(|u| u.get(*k))).unwrap_or(0.0)).sum()
        };
        let usados = soma(usage);
        let it = usage.and_then(|u| u.get("iterations")).and_then(Value::as_array).and_then(|a| a.last()).and_then(Value::as_object);
        let ultimo = if it.is_some() { soma(it) } else { 0.0 };
        let janela = objeto(m.get("modelUsage")).and_then(|mu| mu.values().find_map(|u| numero(objeto(Some(u)).and_then(|u| u.get("contextWindow")))));
        if ultimo != 0.0 || usados != 0.0 {
            let n = if ultimo != 0.0 { ultimo } else { usados };
            self.contexto = Some((n.max(0.0) as u64, janela.filter(|j| *j != 0.0).map(|j| j.max(0.0) as u64)));
        }
        let subtipo = m.get("subtype");
        let erro = m.get("is_error") == Some(&Value::Bool(true)) || subtipo.and_then(Value::as_str).is_some_and(|s| s.starts_with("error"));
        if erro {
            let motivo = texto(m.get("result")).map(str::to_string).or_else(|| {
                m.get("errors").and_then(Value::as_array).map(|e| e.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" · "))
            });
            self.erro = Some(match motivo.filter(|s| !s.is_empty()) {
                Some(s) => corta(&s, 600),
                None => {
                    let s = match subtipo {
                        None | Some(Value::Null) => "?".to_string(),
                        Some(Value::String(s)) => s.clone(),
                        Some(v) => v.to_string(),
                    };
                    trf!("o turno terminou com erro ({s})", s)
                }
            });
        }
        // A mensagem que abriu o turno e não voltou como replay era um comando local (/context, /compact): já rodou.
        let abriram = std::mem::take(&mut self.abriram);
        self.fila.retain(|f| !abriram.contains(&f.id));
        let fila = &self.fila;
        self.uuids_fila.retain(|id, _| fila.iter().any(|f| f.id == *id));
        // O que continuou na fila depois do fim do turno vira o próximo turno (o Claude manda o replay quando ler).
        if !self.fila.is_empty() {
            self.comecar(None);
        }
    }

    fn pedido(&mut self, m: &Map<String, Value>) -> Vec<Efeito> {
        let vazio = Map::new();
        let r = objeto(m.get("request")).unwrap_or(&vazio);
        let Some(request_id) = texto(m.get("request_id")) else { return Vec::new() };
        // Todo pedido tem resposta (o Claude fica esperando até ela vir): o MCP pedindo dados (elicitation) é recusado;
        // o resto que o Escritório não atende (request_user_dialog, hook_callback, mcp_message…) volta com erro.
        match r.get("subtype").and_then(Value::as_str) {
            Some("can_use_tool") => {}
            Some("elicitation") => return vec![Efeito::Mandar(resposta_de_controle(request_id, json!({"action": "decline"})))],
            outro => {
                let erro = format!("unsupported control request in Office: {}", outro.unwrap_or("?"));
                return vec![Efeito::Mandar(erro_de_controle(request_id, &erro))];
            }
        }
        let Some(tool) = texto(r.get("tool_name")) else {
            return vec![Efeito::Mandar(resposta_de_controle(request_id, json!({"behavior": "deny", "message": tr!("O Office não conseguiu mostrar este pedido.")})))];
        };
        let pedido = PedidoNativo {
            request_id: request_id.to_string(),
            tool: tool.to_string(),
            input: objeto(r.get("input")).cloned().unwrap_or_default(),
            suggestions: r.get("permission_suggestions").cloned().unwrap_or(Value::Null),
            tool_use_id: texto(r.get("tool_use_id")).map(str::to_string),
            agent_id: texto(r.get("agent_id")).map(str::to_string),
        };
        self.pedidos.insert(pedido.request_id.clone(), pedido.clone());
        vec![Efeito::Pedido(Box::new(pedido))]
    }

    /// O Escritório pediu para ligar (conectando até a resposta) ou desligar o Remote Control.
    pub fn remoto_pedido(&mut self, ligar: bool) {
        self.remoto = ligar.then_some(NativoRemoto { conectando: true, url: None, erro: None });
        if !ligar {
            self.epoca_remoto = None;
        }
    }

    /// A resposta a um pedido `remote_control`: ligado traz o link da sessão; desligado não traz nada.
    fn resposta_remoto(&mut self, ligar: bool, r: &Map<String, Value>) {
        if !ligar {
            // desligar sempre desliga (um erro aqui é o Claude dizendo que já estava desligado)
            self.remoto = None;
            self.epoca_remoto = None;
            return;
        }
        if r.get("subtype").and_then(Value::as_str) == Some("error") {
            let e = texto(r.get("error")).map(|e| corta(e, 300)).unwrap_or_else(|| tr!("o Claude Code não ligou o Remote Control").into());
            self.remoto = Some(NativoRemoto { conectando: false, url: None, erro: Some(e) });
            return;
        }
        let corpo = objeto(r.get("response"));
        match corpo.and_then(|c| texto(c.get("session_url"))) {
            Some(url) => {
                self.remoto = Some(NativoRemoto { conectando: false, url: Some(url.to_string()), erro: None });
                self.epoca_remoto = numero(corpo.and_then(|c| c.get("bridge_epoch"))).map(|n| n.max(0.0) as u64);
            }
            None => self.remoto = Some(NativoRemoto { conectando: false, url: None, erro: Some(tr!("o Claude Code não devolveu o link da sessão").into()) }),
        }
    }

    /// Respostas às perguntas do Escritório: o initialize traz comandos, modelos e o modo; o `get_settings`, o esforço.
    fn resposta(&mut self, r: &Map<String, Value>) -> Option<Efeito> {
        let id = texto(r.get("request_id"));
        let erro = r.get("subtype").and_then(Value::as_str) == Some("error");
        if let Some(i) = id {
            // uma pergunta do app: só interessa a quem perguntou (o erro também, sem ir para a conversa)
            if i.starts_with(super::perguntas::ID_PERGUNTA) {
                let resposta = if erro {
                    Err(texto(r.get("error")).map(|e| corta(e, 600)).unwrap_or_else(|| tr!("o Claude recusou o pedido").into()))
                } else {
                    Ok(r.get("response").cloned().unwrap_or(Value::Null))
                };
                return Some(Efeito::Respondida { id: i.to_string(), resposta });
            }
            if i.starts_with(ID_REMOTO_LIGAR) {
                self.resposta_remoto(true, r);
                return None;
            }
            if i.starts_with(ID_REMOTO_DESLIGAR) {
                self.resposta_remoto(false, r);
                return None;
            }
            // o nome já mudou no app; recusado, só o do Remote Control fica como estava
            if i.starts_with(ID_RENOMEAR) {
                if erro {
                    let e = texto(r.get("error")).map(|e| corta(e, 300)).unwrap_or_else(|| tr!("o Claude recusou o pedido").into());
                    self.erro = Some(trf!("O nome não mudou no Remote Control: {e}", e));
                }
                return None;
            }
            // um Claude Code sem o get_settings: fica sem o esforço, sem erro na tela
            if i.starts_with(ID_AJUSTES) {
                if !erro {
                    self.ajustes(objeto(r.get("response")));
                }
                return None;
            }
            if i.starts_with(ID_ESFORCO) {
                let pos = self.esforcos_pedidos.iter().position(|(x, _)| x == i);
                let ultimo = pos.is_some_and(|p| p + 1 == self.esforcos_pedidos.len());
                let antes = pos.map(|p| self.esforcos_pedidos.remove(p).1);
                if !erro {
                    // aceito: dá para lembrar, e o que vale de verdade vem pelas configurações em uso
                    return Some(Efeito::AjusteAceito(i.to_string()));
                }
                let e = texto(r.get("error")).map(|e| corta(e, 300)).unwrap_or_else(|| tr!("o Claude recusou o pedido").into());
                self.erro = Some(trf!("Não deu para mudar o esforço: {e}", e));
                // recusado: o chip volta ao de antes (se não veio outro pedido depois); o que vale de verdade vem depois
                if let Some(a) = antes.filter(|_| ultimo) {
                    self.esforco = a;
                }
                return Some(Efeito::PedirAjustes);
            }
            if i.starts_with(ID_MODELO) {
                let pos = self.modelos_pedidos.iter().position(|(x, _, _)| x == i);
                let ultimo = pos.is_some_and(|p| p + 1 == self.modelos_pedidos.len());
                let antes = pos.map(|p| self.modelos_pedidos.remove(p));
                if !erro {
                    return Some(Efeito::AjusteAceito(i.to_string()));
                }
                let e = texto(r.get("error")).map(|e| corta(e, 300)).unwrap_or_else(|| tr!("o Claude recusou o pedido").into());
                self.erro = Some(trf!("Não deu para trocar o modelo: {e}", e));
                if let Some((_, modelo, servido)) = antes.filter(|_| ultimo) {
                    self.modelo = modelo;
                    self.modelo_servido = servido;
                }
                return None;
            }
            if i.starts_with(ID_MODO) {
                self.resposta_modo(i, r, erro);
                return None;
            }
        }
        if erro {
            let e = texto(r.get("error")).map(|e| corta(e, 600)).unwrap_or_else(|| tr!("o Claude recusou o pedido").into());
            // sem o initialize, faltam os comandos, os modelos e o modo de verdade: a conversa diz por quê
            self.erro = Some(if id == Some(ID_INICIO) { trf!("O Claude Code não começou a sessão direito (sem comandos nem modelos): {e}", e) } else { e });
            return None;
        }
        let corpo = objeto(r.get("response"))?;
        if id != Some(ID_INICIO) {
            return None;
        }
        if let Some(cmds) = corpo.get("commands").and_then(Value::as_array) {
            self.comandos = comandos_de(cmds);
        }
        if let Some(models) = corpo.get("models").and_then(Value::as_array) {
            self.modelos = models
                .iter()
                .filter_map(Value::as_object)
                .filter_map(|x| {
                    let value = texto(x.get("value"))?;
                    Some(NativoModelo {
                        value: value.to_string(),
                        display_name: texto(x.get("displayName")).unwrap_or(value).to_string(),
                        description: texto(x.get("description")).map(str::to_string),
                        resolved_model: texto(x.get("resolvedModel")).map(str::to_string),
                        esforcos: if x.get("supportsEffort") == Some(&Value::Bool(true)) {
                            x.get("supportedEffortLevels").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter(|n| ESFORCOS.contains(n)).map(str::to_string).collect()).unwrap_or_default()
                        } else {
                            Vec::new()
                        },
                    })
                })
                .collect();
        }
        if let Some(modo) = texto(corpo.get("current_permission_mode")) {
            self.modo = modo.to_string();
        }
        self.iniciado = true;
        if let Some(Value::Bool(d)) = corpo.get("remote_control_available") {
            self.remoto_disponivel = *d;
        }
        Some(Efeito::PedirAjustes)
    }

    /// A resposta do `get_settings`: o esforço em uso (`null` = o modelo não tem esforço ou está no automático).
    fn ajustes(&mut self, corpo: Option<&Map<String, Value>>) {
        let Some(aplicado) = corpo.and_then(|c| objeto(c.get("applied"))) else { return };
        self.esforco = texto(aplicado.get("effort")).filter(|e| ESFORCOS.contains(e)).map(str::to_string);
    }

    /// O Escritório pediu outro modo (`set_permission_mode` com o id `id`): até a resposta, já mostra o novo.
    pub fn modo_pedido(&mut self, id: &str, modo: &str) {
        self.modos_pedidos.push((id.to_string(), self.modo.clone()));
        if self.modos_pedidos.len() > 16 {
            self.modos_pedidos.remove(0);
        }
        self.modo = modo.to_string();
    }

    /// A resposta a um `set_permission_mode`: aceito, o modo que valeu (o Claude Code devolve `{mode}`; um "manual" vira
    /// "default"); recusado, a tela volta ao modo de antes (se não veio outro pedido depois) e mostra o motivo.
    fn resposta_modo(&mut self, id: &str, r: &Map<String, Value>, erro: bool) {
        let pos = self.modos_pedidos.iter().position(|(i, _)| i == id);
        let ultimo = pos.is_some_and(|p| p + 1 == self.modos_pedidos.len());
        let antes = pos.map(|p| self.modos_pedidos.remove(p).1);
        if erro {
            let e = texto(r.get("error")).map(|e| corta(e, 300)).unwrap_or_else(|| tr!("o Claude recusou o pedido").into());
            self.erro = Some(trf!("Não deu para mudar o modo: {e}", e));
            if let Some(a) = antes.filter(|_| ultimo) {
                self.modo = a;
            }
            return;
        }
        if let Some(m) = objeto(r.get("response")).and_then(|c| texto(c.get("mode"))).filter(|_| ultimo) {
            self.modo = m.to_string();
        }
    }

    /// O Escritório mudou o esforço (pedido com o id `id`): até a resposta, já mostra o novo; recusado, volta.
    pub fn esforco_pedido(&mut self, id: &str, nivel: &str) {
        self.esforcos_pedidos.push((id.to_string(), self.esforco.clone()));
        if self.esforcos_pedidos.len() > 16 {
            self.esforcos_pedidos.remove(0);
        }
        self.esforco = Some(nivel.to_string());
    }

    /// O Escritório trocou o modelo (`set_model` com o id `id`): o "de verdade" volta a ser o escolhido até a próxima
    /// resposta; recusado, volta ao de antes.
    pub fn modelo_pedido(&mut self, id: &str, modelo: &str) {
        self.modelos_pedidos.push((id.to_string(), self.modelo.clone(), self.modelo_servido.clone()));
        if self.modelos_pedidos.len() > 16 {
            self.modelos_pedidos.remove(0);
        }
        self.modelo = Some(modelo.to_string());
        self.modelo_servido = None;
    }

    /// Um pedido ao modelo saiu agora (a mensagem mandada, o resultado de uma ferramenta).
    fn anotar_pedido(&mut self) {
        let agora = (self.agora)();
        self.pedido_em = Some(self.pedido_em.map_or(agora, |p| p.max(agora)));
    }

    /// A conversa foi compactada: o cache não cobre a conversa nova até o próximo pedido.
    fn compactou(&mut self) {
        let agora = (self.agora)();
        self.cache = Some(NativoCache { compactado_em: Some(agora), ..self.cache.clone().unwrap_or_default() });
        self.cache_msg = None;
    }

    /// Um quadro com o uso de uma resposta do modelo (o `message_start` ao vivo ou a mensagem completa): a âncora é
    /// quando o pedido saiu; a validade, a do cache escrito (1 h ou 5 min; só lido, a de antes).
    fn quadro_do_cache(&mut self, id: &str, u: &Map<String, Value>) {
        let n = |k: &str| numero(u.get(k)).unwrap_or(0.0).max(0.0) as u64;
        let (lidos, escritos) = (n("cache_read_input_tokens"), n("cache_creation_input_tokens"));
        let total = n("input_tokens") + lidos + escritos;
        if total == 0 {
            return;
        }
        let agora = (self.agora)();
        let anterior = self.cache.clone().unwrap_or_default();
        let mesma = !id.is_empty() && self.cache_msg.as_deref() == Some(id);
        let ancora = match anterior.ancora {
            Some(a) if mesma => a,
            _ => self.pedido_em.filter(|p| *p <= agora).unwrap_or(agora),
        };
        let ttl = if lidos + escritos > 0 { ttl_do_cache(u).or(anterior.ttl_ms) } else { None };
        self.cache = Some(NativoCache { ancora: Some(ancora), ttl_ms: ttl, tokens: Some(total), compactado_em: anterior.compactado_em.filter(|_| mesma) });
        if !mesma {
            self.pedido_em = None;
            self.cache_msg = Some(id.to_string());
        }
    }

    /// Mensagem que o Escritório tinha mandado antes de reabrir: volta para a fila (o replay dela a tira de novo).
    fn entrada_antiga(&mut self, msg: &Map<String, Value>) {
        match msg.get("type").and_then(Value::as_str) {
            Some("user") => {
                let content = objeto(msg.get("message")).and_then(|m| m.get("content"));
                let imagens = content.and_then(Value::as_array).map(|a| a.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("image")).count()).unwrap_or(0);
                self.enviada_com_uuid(&texto_de(content), imagens as u32, texto(msg.get("uuid")));
            }
            Some("control_response") => {
                if let Some(id) = texto(objeto(msg.get("response")).and_then(|r| r.get("request_id"))) {
                    self.pedidos.remove(id);
                }
            }
            _ => {}
        }
    }

    /// O processo saiu.
    pub fn saiu(&mut self, code: i32) {
        self.terminar();
        self.fila.clear();
        self.uuids_fila.clear();
        self.pedidos.clear();
        self.remoto = None;
        self.sugestao = None;
        self.encerrado = Some(code);
    }
}

/// A validade do cache escrito nesta resposta: 1 h ou 5 min (`usage.cache_creation`).
fn ttl_do_cache(u: &Map<String, Value>) -> Option<i64> {
    let c = objeto(u.get("cache_creation"))?;
    let n = |k: &str| numero(c.get(k)).unwrap_or(0.0);
    if n("ephemeral_1h_input_tokens") > 0.0 {
        Some(3_600_000)
    } else if n("ephemeral_5m_input_tokens") > 0.0 {
        Some(300_000)
    } else {
        None
    }
}

/// A lista de comandos do initialize e do `commands_changed` (`{name, description, argumentHint, aliases}`).
pub fn comandos_de(cmds: &[Value]) -> Vec<NativoComando> {
    cmds.iter()
        .filter_map(Value::as_object)
        .filter_map(|c| {
            let name = texto(c.get("name"))?;
            Some(NativoComando {
                name: name.to_string(),
                description: corta(texto(c.get("description")).unwrap_or(""), 300),
                argument_hint: texto(c.get("argumentHint")).map(|h| corta(h, 120)),
                aliases: c.get("aliases").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
            })
        })
        .collect()
}

/// Texto de um `message.content` (string ou blocos).
pub fn texto_de(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_object)
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// O desfecho de um pedido no registro de permissões, como a sessão o recebe.
#[derive(Clone, Debug, PartialEq)]
pub enum DecisaoTomada {
    Aprovar { sugestao: Option<usize> },
    /// O plano (ExitPlanMode) aprovado, já passando para o modo `modo` na mesma resposta.
    AprovarPlano { modo: String },
    Recusar { motivo: Option<String>, interromper: bool },
    Responder(Vec<Resposta>),
}

/// `answers` do AskUserQuestion ({texto ORIGINAL da pergunta: rótulos ORIGINAIS escolhidos, na ordem, e o texto livre
/// no fim, juntos com ", "}), como o hook do app original faz. `None` = não bate com as perguntas.
pub fn respostas_do_ask(answers: &[Resposta], input: &Map<String, Value>) -> Option<Map<String, Value>> {
    let questions = input.get("questions").and_then(Value::as_array)?;
    if answers.is_empty() {
        return None;
    }
    let mut out = Map::new();
    for a in answers {
        let q = questions.get(a.pergunta).and_then(Value::as_object)?;
        let pergunta = texto(q.get("question"))?;
        if out.contains_key(pergunta) {
            return None;
        }
        let opcoes: &[Value] = q.get("options").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let mut partes: Vec<String> = Vec::new();
        for &i in &a.opcoes {
            let label = texto(opcoes.get(i).and_then(Value::as_object).and_then(|o| o.get("label")))?;
            partes.push(label.to_string());
        }
        if let Some(outro) = a.outro.as_deref().map(js::trim).filter(|s| !s.is_empty()) {
            partes.push(outro.to_string());
        }
        if partes.is_empty() || (q.get("multiSelect") != Some(&Value::Bool(true)) && partes.len() > 1) {
            return None;
        }
        out.insert(pergunta.to_string(), Value::String(partes.join(", ")));
    }
    Some(out)
}

/// Resposta ao can_use_tool para uma decisão: aprovar devolve a entrada (com as respostas, numa pergunta) e, se
/// escolhida, a sugestão ORIGINAL de "sempre permitir" ou de modo; recusar leva o motivo (e interrompe, se pedido).
pub fn resposta_da_decisao(d: &DecisaoTomada, pedido: &PedidoNativo) -> Value {
    match d {
        DecisaoTomada::Responder(answers) => match respostas_do_ask(answers, &pedido.input) {
            Some(answers) => {
                let mut input = pedido.input.clone();
                input.insert("answers".into(), Value::Object(answers));
                json!({"behavior": "allow", "updatedInput": input})
            }
            None => json!({"behavior": "deny", "message": tr!("O Office não conseguiu entregar as respostas. Pergunte de novo.")}),
        },
        DecisaoTomada::Aprovar { sugestao } => {
            let mut r = json!({"behavior": "allow", "updatedInput": pedido.input});
            let escolhida = sugestao.and_then(|i| pedido.suggestions.as_array().and_then(|l| l.get(i))).filter(|s| s.is_object());
            if let Some(s) = escolhida {
                r["updatedPermissions"] = json!([s]);
            }
            r
        }
        // o modo vai junto (`setMode` na sessão), como no Claude Code: nada de um set_permission_mode separado correndo
        // com a resposta
        DecisaoTomada::AprovarPlano { modo } => {
            json!({"behavior": "allow", "updatedInput": pedido.input, "updatedPermissions": [{"type": "setMode", "mode": modo, "destination": "session"}]})
        }
        DecisaoTomada::Recusar { motivo, interromper } => {
            let motivo = motivo.as_deref().map(|m| corta(js::trim(m), 1_000)).filter(|m| !m.is_empty());
            let message = match motivo {
                Some(m) => trf!("Recusado pelo usuário no Office: {m}", m),
                None => tr!("Recusado pelo usuário no Office.").into(),
            };
            let mut r = json!({"behavior": "deny", "message": message});
            if *interromper {
                r["interrupt"] = Value::Bool(true);
            }
            r
        }
    }
}
