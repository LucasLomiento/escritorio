//! Sessão nativa: o Claude Code no modo estruturado (o mesmo canal do SDK oficial), em vez da tela do terminal (port de
//! `nativo/protocolo.ts`).
//!
//! ```text
//! claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
//!        --replay-user-messages --permission-prompt-tool stdio [--resume <sessão> [--fork-session]] [-n <nome>]
//! ```
//!
//! Uma mensagem JSON por linha nos dois sentidos. O Escritório manda: `user` (o que você digitou, com imagens),
//! `control_request` (initialize, interrupt, set_permission_mode, set_model) e `control_response` (a resposta a um
//! pedido de permissão ou pergunta). O Claude manda: `system` (init, status, thinking_tokens, tarefas), `stream_event`
//! (a resposta chegando aos pedaços), `assistant`/`user` completos (os mesmos uuid do transcript), `result` (fim do
//! turno), `control_request` (can_use_tool: pedido de permissão, AskUserQuestion, ExitPlanMode) e `control_response`
//! (às perguntas do Escritório). A conversa continua sendo lida do transcript; daqui sai o que ele não tem: trabalhando
//! ou não, a resposta ao vivo, a fila, o modo, o modelo e os comandos. Tudo aqui é puro (sem processo nem rede).

use std::collections::{HashMap, HashSet};

use nucleo::atividade::describe_tool;
use nucleo::tipos::{AoVivo, Ms, NativoComando, NativoEstado, NativoModelo, NativoNaFila, NativoRemoto};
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

/// Id do pedido `initialize` (a resposta traz comandos, modelos e o modo).
pub const ID_INICIO: &str = "escritorio-inicio";

/// Começo dos ids dos pedidos `remote_control` (ligar e desligar): a resposta é lida pelo id, também a que vem do diário
/// do guardião depois de o app reabrir.
pub const ID_REMOTO_LIGAR: &str = "escritorio-remoto-on-";
pub const ID_REMOTO_DESLIGAR: &str = "escritorio-remoto-off-";

/// O pedido do Remote Control: liga (com o nome da sessão em claude.ai/code) ou desliga. Quem conecta é o Claude Code.
pub fn pedido_remoto(id: &str, ligar: bool, nome: Option<&str>) -> Value {
    let mut r = json!({"subtype": "remote_control", "enabled": ligar});
    if let Some(n) = nome.map(js::trim).filter(|n| ligar && !n.is_empty()) {
        r["name"] = Value::String(corta(n, 60));
    }
    pedido_de_controle(id, r)
}

pub fn args_nativos(resume: Option<&str>, fork: bool, nome: Option<&str>) -> Vec<String> {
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
    a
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
}

/// Texto mais longo guardado da resposta ao vivo (o resto chega pelo transcript).
const AO_VIVO_MAX: usize = 200_000;
const FILA_MAX: usize = 50;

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
    /// Pedidos de permissão sem resposta, por request_id.
    pub pedidos: HashMap<String, PedidoNativo>,
    /// Ferramentas em andamento (tool_use sem resultado ainda), na ordem, para a fase.
    ferramentas: Vec<(String, String)>,
    seq_fila: u64,
    /// Mensagens que abriram um turno (mandadas com ele parado): um comando local (/context) não volta como replay.
    abriram: HashSet<String>,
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
            pedidos: HashMap::new(),
            ferramentas: Vec::new(),
            seq_fila: 0,
            abriram: HashSet::new(),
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
        }
    }

    /// O Escritório mandou uma mensagem: com ele trabalhando, ela fica na fila até ele ler.
    pub fn enviada(&mut self, texto: &str, imagens: u32) -> NativoNaFila {
        self.seq_fila += 1;
        let item = NativoNaFila { id: format!("f{}", self.seq_fila), texto: texto.to_string(), imagens };
        self.fila.push(item.clone());
        if self.fila.len() > FILA_MAX {
            self.fila.remove(0);
        }
        if !self.ocupado {
            self.abriram.insert(item.id.clone());
            self.comecar(None);
        }
        self.erro = None;
        item
    }

    fn comecar(&mut self, at: Option<Ms>) {
        let at = at.unwrap_or_else(|| (self.agora)());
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
            Some("control_cancel_request") => {
                let Some(id) = texto(m.get("request_id")) else { return Vec::new() };
                if self.pedidos.remove(id).is_none() {
                    return Vec::new();
                }
                return vec![Efeito::Cancelado(id.to_string())];
            }
            Some("control_response") => {
                let vazio = Map::new();
                self.resposta(objeto(m.get("response")).unwrap_or(&vazio));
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
            // a ponte do Remote Control: caiu (ou a organização desligou) a conexão ligada agora
            Some("bridge_state") => {
                let epoca = numero(m.get("bridge_epoch")).map(|n| n.max(0.0) as u64);
                let desta = epoca.is_none() || self.epoca_remoto.is_none() || epoca == self.epoca_remoto;
                let ligado = self.remoto.as_ref().is_some_and(|r| r.url.is_some());
                match m.get("state").and_then(Value::as_str) {
                    Some("failed") if ligado && desta => {
                        self.remoto = Some(NativoRemoto { conectando: false, url: None, erro: Some(tr!("a conexão com claude.ai/code caiu").into()) });
                    }
                    Some("policy_disabled") if desta => {
                        self.remoto = Some(NativoRemoto { conectando: false, url: None, erro: Some(tr!("o Remote Control foi desligado pela organização").into()) });
                    }
                    _ => {}
                }
            }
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
            // nos dois idiomas: o idioma pode ter mudado no meio da compactação
            Some("compact_boundary") if self.fase.as_deref().is_some_and(|f| f == COMPACTANDO || f == traducao::em_ingles(COMPACTANDO)) => {
                self.fase = Some(traduzir(PENSANDO).into());
            }
            _ => {}
        }
    }

    /// Pedaço da resposta chegando (só o principal: subagentes vêm com parent_tool_use_id).
    fn trecho(&mut self, e: &Map<String, Value>) {
        match e.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                let id = texto(objeto(e.get("message")).and_then(|m| m.get("id"))).unwrap_or("").to_string();
                self.comecar(None);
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
                            self.fila.remove(k);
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
                return;
            }
        }
        if verdadeiro(m.get("parent_tool_use_id")) {
            return;
        }
        // O Claude leu uma mensagem: ela sai da fila (a com o mesmo texto; um replay sem par tira a mais antiga). Outras
        // mensagens de "usuário" (avisos de tarefas, comandos) não mexem na fila.
        let t = texto_de(content);
        let k = match self.fila.iter().position(|f| f.texto == t) {
            Some(i) => i,
            None if m.get("isReplay") == Some(&Value::Bool(true)) && !self.fila.is_empty() => 0,
            None => return,
        };
        let at = texto(m.get("timestamp")).and_then(js::data_iso_ms);
        if !self.ocupado {
            self.comecar(at);
        }
        let item = self.fila.remove(k);
        self.abriram.remove(&item.id);
    }

    fn resultado(&mut self, m: &Map<String, Value>) {
        self.terminar();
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
        // O que continuou na fila depois do fim do turno vira o próximo turno (o Claude manda o replay quando ler).
        if !self.fila.is_empty() {
            self.comecar(None);
        }
    }

    fn pedido(&mut self, m: &Map<String, Value>) -> Vec<Efeito> {
        let vazio = Map::new();
        let r = objeto(m.get("request")).unwrap_or(&vazio);
        let Some(request_id) = texto(m.get("request_id")) else { return Vec::new() };
        if r.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
            return Vec::new();
        }
        let Some(tool) = texto(r.get("tool_name")) else { return Vec::new() };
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

    /// Respostas às perguntas do Escritório: o initialize traz comandos, modelos e o modo.
    fn resposta(&mut self, r: &Map<String, Value>) {
        let id = texto(r.get("request_id"));
        if let Some(i) = id {
            if i.starts_with(ID_REMOTO_LIGAR) {
                return self.resposta_remoto(true, r);
            }
            if i.starts_with(ID_REMOTO_DESLIGAR) {
                return self.resposta_remoto(false, r);
            }
        }
        if r.get("subtype").and_then(Value::as_str) == Some("error") {
            if id != Some(ID_INICIO) {
                self.erro = Some(texto(r.get("error")).map(|e| corta(e, 600)).unwrap_or_else(|| tr!("o Claude recusou o pedido").into()));
            }
            return;
        }
        let Some(corpo) = objeto(r.get("response")) else { return };
        if id != Some(ID_INICIO) {
            return;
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
                    })
                })
                .collect();
        }
        if let Some(modo) = texto(corpo.get("current_permission_mode")) {
            self.modo = modo.to_string();
        }
        if let Some(Value::Bool(d)) = corpo.get("remote_control_available") {
            self.remoto_disponivel = *d;
        }
    }

    /// Mensagem que o Escritório tinha mandado antes de reabrir: volta para a fila (o replay dela a tira de novo).
    fn entrada_antiga(&mut self, msg: &Map<String, Value>) {
        match msg.get("type").and_then(Value::as_str) {
            Some("user") => {
                let content = objeto(msg.get("message")).and_then(|m| m.get("content"));
                let imagens = content.and_then(Value::as_array).map(|a| a.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("image")).count()).unwrap_or(0);
                self.enviada(&texto_de(content), imagens as u32);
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
        self.pedidos.clear();
        self.remoto = None;
        self.encerrado = Some(code);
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
            None => json!({"behavior": "deny", "message": tr!("O Escritório não conseguiu entregar as respostas. Pergunte de novo.")}),
        },
        DecisaoTomada::Aprovar { sugestao } => {
            let mut r = json!({"behavior": "allow", "updatedInput": pedido.input});
            let escolhida = sugestao.and_then(|i| pedido.suggestions.as_array().and_then(|l| l.get(i))).filter(|s| s.is_object());
            if let Some(s) = escolhida {
                r["updatedPermissions"] = json!([s]);
            }
            r
        }
        DecisaoTomada::Recusar { motivo, interromper } => {
            let motivo = motivo.as_deref().map(|m| corta(js::trim(m), 1_000)).filter(|m| !m.is_empty());
            let message = match motivo {
                Some(m) => trf!("Recusado pelo usuário no Escritório: {m}", m),
                None => tr!("Recusado pelo usuário no Escritório.").into(),
            };
            let mut r = json!({"behavior": "deny", "message": message});
            if *interromper {
                r["interrupt"] = Value::Bool(true);
            }
            r
        }
    }
}
