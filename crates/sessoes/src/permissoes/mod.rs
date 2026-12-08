//! Registro dos pedidos de permissão das sessões nativas (o mínimo de `server/permissions/registry.ts`): registrar,
//! listar, responder e cancelar. Sem o hook do Claude Code (este app não instala hook nenhum): todo pedido vem de uma
//! sessão nativa (o `can_use_tool` dela) e a decisão volta para ela, que responde ao Claude pelo canal. Não há hook
//! esperando nem terminal para onde devolver: sem prazo, sem órfão, sem "responder no terminal".

pub mod vista;

use nucleo::atividade::{describe_tool, mask_secrets, truncate};
use nucleo::tipos::{Activity, ActivityKind, AgentInfo, AgentStatus, AskQuestion, Ms, PermissionRequestInfo, PermissionSuggestionInfo};
use serde_json::{Map, Value};

use crate::eventos::{Evento, Eventos};
use crate::js::{self, base36, base64url, corta16, len16, trim};

/// Tempo de um pedido nativo (o mesmo do app original: não expira de verdade).
pub const MAX_TIMEOUT_MS: Ms = 24 * 60 * 60_000;
pub const MAX_PENDING: usize = 32;
const DESTINATIONS: [&str; 4] = ["session", "localSettings", "projectSettings", "userSettings"];
const MAX_SUGGESTIONS: usize = 4;
/// Modos de permissão que uma sugestão setMode pode pôr.
pub const MODES: [&str; 5] = ["default", "acceptEdits", "plan", "auto", "dontAsk"];
const MAX_MESSAGE: usize = 1_000;
const RULE_MAX: usize = 160;
/// Respostas numa decisão `answer` (o AskUserQuestion faz até 4 perguntas).
const MAX_ANSWERS: usize = 4;
/// Texto livre ("Outro") mais longo aceito numa resposta.
pub const ANSWER_OTHER_MAX: usize = 2_000;
/// Ferramenta das perguntas ao usuário.
pub const ASK_TOOL: &str = "AskUserQuestion";
const SUMMARY_MAX: usize = 300;
const FERRAMENTA_DO_PEDIDO: &str = "PermissionRequest";

/// Uma pergunta sim/não sobre um id (ex.: `<sessão>:<subagente>` aparece no Escritório?).
pub type Filtro = std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// Resposta a uma pergunta do AskUserQuestion (o `PermissionAnswer` do app original): por posição.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resposta {
    /// `AskQuestion.index`.
    pub pergunta: usize,
    /// Posições das opções escolhidas (uma só sem multiSelect).
    pub opcoes: Vec<usize>,
    /// Texto livre ("Outro"). Sem multiSelect, vale no lugar de uma opção.
    pub outro: Option<String>,
}

/// O que a pessoa decidiu (o `PermissionDecision` do app original).
#[derive(Clone, Debug, PartialEq)]
pub enum Decisao {
    /// Aprovar; com `sugestao`, aplica junto a sugestão desta posição (`PermissionSuggestionInfo.index`).
    Aprovar { sugestao: Option<usize> },
    /// Aprovar o plano (ExitPlanMode) passando para o modo `modo` (`default`, `acceptEdits`, `auto`…), na mesma resposta.
    AprovarPlano { modo: String },
    /// Recusar, com o motivo repassado ao agente; `interromper` para o agente (ele para e espera você).
    Recusar { motivo: Option<String>, interromper: bool },
    /// Responder as perguntas de um AskUserQuestion, uma por pergunta.
    Responder(Vec<Resposta>),
    /// Devolver ao terminal: não existe na sessão nativa (sempre `NaoSuportado`).
    Terminal,
}

/// Resultado de [`Registro::decidir`] (o `DecideResult` do app original).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultadoDecisao {
    Ok,
    /// Pedido desconhecido (ou já decidido: a decisão sai do registro na hora).
    NaoAchado,
    /// Sugestão de regra desconhecida.
    Invalido,
    /// Decisão que não serve para o tipo de pedido, ou respostas que não batem com as perguntas.
    RespostaInvalida,
    /// "Responder no terminal" numa sessão nativa.
    NaoSuportado,
}

/// Por que um pedido saiu do registro sem decisão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liberado {
    /// A sessão desistiu (o Claude cancelou, ou a sessão saiu).
    Cancelado,
    /// O app está fechando.
    Encerrando,
}

/// O desfecho de um pedido, como a sessão o recebe.
#[derive(Clone, Debug, PartialEq)]
pub enum Desfecho {
    Decidido(crate::nativo::protocolo::DecisaoTomada),
    Liberado(Liberado),
}

/// De quem é o pedido: a sessão (pty) e o request_id do Claude.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dono {
    pub pty: String,
    pub request_id: String,
}

/// Pedido de permissão de uma sessão nativa (o `can_use_tool` dela).
#[derive(Clone, Debug)]
pub struct PedidoDaSessao {
    pub session_id: String,
    pub tool: String,
    pub input: Map<String, Value>,
    pub suggestions: Value,
    /// Subagente que pediu.
    pub agent_id: Option<String>,
    pub cwd: Option<String>,
    /// O agente principal da sessão (`<conta>:<pid>`).
    pub agente: String,
}

/// Resultado de [`Registro::registrar`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Registrado {
    Id(String),
    /// Pergunta que o Escritório não consegue mostrar inteira: a sessão recusa e pede em texto.
    FerramentaNaoSuportada,
    /// Pedidos demais: a sessão tenta de novo depois.
    Demais,
    /// Pedido inválido (sem sessão ou ferramenta): a sessão recusa.
    Invalido,
}

/// Formato ORIGINAL de uma pergunta do AskUserQuestion: para conferir as respostas, que voltam por posição.
#[derive(Clone, Copy, Debug)]
struct AskFormat {
    multi_select: bool,
    /// Quantas opções o original tem (inclusive as que o Escritório não mostra).
    options: usize,
}

struct Pendente {
    /// Versão completa (com `input`).
    info: PermissionRequestInfo,
    /// Pergunta: o formato de `tool_input.questions`, por posição (None = entrada inválida).
    ask_format: Option<Vec<Option<AskFormat>>>,
    agente: String,
    dono: Dono,
}

fn short_str(v: Option<&Value>, max: usize) -> Option<String> {
    let s = v?.as_str()?;
    (!trim(s).is_empty() && len16(s) <= max).then(|| trim(s).to_string())
}

fn is_question(info: &PermissionRequestInfo) -> bool {
    info.tool == ASK_TOOL
}

/// `answer` só vale para perguntas, e pergunta não se aprova sem as respostas.
fn wrong_kind(info: &PermissionRequestInfo, d: &Decisao) -> bool {
    match d {
        Decisao::Responder(_) => !is_question(info) || info.questions.is_empty(),
        Decisao::Aprovar { .. } => is_question(info),
        Decisao::AprovarPlano { modo } => info.tool != "ExitPlanMode" || crate::memoria::modo_valido(modo).is_none_or(|m| m == "plan"),
        _ => false,
    }
}

fn ask_format(raw: Option<&Value>) -> Vec<Option<AskFormat>> {
    raw.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|q| {
                    q.as_object().map(|r| AskFormat {
                        multi_select: r.get("multiSelect") == Some(&Value::Bool(true)),
                        options: r.get("options").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Perguntas de verdade (com texto) no original: todas precisam aparecer no Escritório para dar para responder.
fn ask_count(raw: Option<&Value>) -> usize {
    raw.and_then(Value::as_array).map(|a| a.iter().filter(|q| js::texto(q.get("question")).is_some()).count()).unwrap_or(0)
}

fn fits_format(f: Option<&AskFormat>, a: &Resposta) -> bool {
    let Some(f) = f else { return false };
    if a.opcoes.iter().any(|&i| i >= f.options) {
        return false;
    }
    f.multi_select || a.opcoes.len() + usize::from(a.outro.is_some()) == 1
}

/// "Bash(npm test:*)" a partir de {toolName, ruleContent}.
fn rule_text(raw: &Value) -> Option<String> {
    let r = raw.as_object()?;
    let tool = short_str(r.get("toolName"), 200)?;
    let content = r.get("ruleContent").and_then(Value::as_str).filter(|c| !trim(c).is_empty());
    let t = match content {
        Some(c) => format!("{tool}({c})"),
        None => tool,
    };
    Some(truncate(&mask_secrets(&t), RULE_MAX))
}

/// Sugestões "sempre permitir" que o Escritório oferece: só `addRules` com `behavior: "allow"` num destino conhecido,
/// e `setMode` só nesta sessão. A página escolhe pela posição e a sessão aplica a sugestão ORIGINAL do Claude Code.
pub fn pick_suggestions(raw: &Value) -> Vec<PermissionSuggestionInfo> {
    let Some(lista) = raw.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for (index, s) in lista.iter().enumerate() {
        let Some(r) = s.as_object() else { continue };
        let tipo = r.get("type").and_then(Value::as_str);
        let destino = r.get("destination").and_then(Value::as_str);
        if tipo == Some("setMode")
            && destino == Some("session")
            && let Some(mode) = r.get("mode").and_then(Value::as_str).filter(|m| MODES.contains(m))
        {
            if out.len() < MAX_SUGGESTIONS {
                out.push(PermissionSuggestionInfo { index, rules: Vec::new(), mode: Some(mode.to_string()), destination: "session".into() });
            }
            continue;
        }
        let Some(destino) = destino.filter(|d| DESTINATIONS.contains(d)) else { continue };
        if tipo != Some("addRules") || r.get("behavior").and_then(Value::as_str) != Some("allow") {
            continue;
        }
        let rules: Vec<String> = r.get("rules").and_then(Value::as_array).map(|a| a.iter().filter_map(rule_text).collect()).unwrap_or_default();
        if rules.is_empty() || out.len() >= MAX_SUGGESTIONS {
            continue;
        }
        out.push(PermissionSuggestionInfo { index, rules: rules.into_iter().take(4).collect(), mode: None, destination: destino.to_string() });
    }
    out
}

/// Confere as respostas contra as perguntas do pedido e as devolve normalizadas (na ordem das perguntas, opções em
/// ordem crescente, texto livre aparado). `None` = não servem.
pub fn check_answers(questions: &[AskQuestion], answers: &[Resposta]) -> Option<Vec<Resposta>> {
    if questions.is_empty() || answers.len() != questions.len() {
        return None;
    }
    let mut por_pergunta: Vec<(usize, &Resposta)> = Vec::new();
    for a in answers {
        if por_pergunta.iter().any(|(q, _)| *q == a.pergunta) {
            return None;
        }
        por_pergunta.push((a.pergunta, a));
    }
    let mut out = Vec::new();
    for q in questions {
        let a = por_pergunta.iter().find(|(i, _)| *i == q.index)?.1;
        let mut options = a.opcoes.clone();
        options.sort_unstable();
        options.dedup();
        if options.len() != a.opcoes.len() || options.iter().any(|i| !q.options.iter().any(|o| o.index == *i)) {
            return None;
        }
        let other = a.outro.as_deref().map(trim).unwrap_or("").to_string();
        if len16(&other) > ANSWER_OTHER_MAX {
            return None;
        }
        let picks = options.len() + usize::from(!other.is_empty());
        if if q.multi_select { picks < 1 } else { picks != 1 } {
            return None;
        }
        out.push(Resposta { pergunta: q.index, opcoes: options, outro: (!other.is_empty()).then_some(other) });
    }
    Some(out)
}

/// Resumo curto das escolhas para a linha do tempo: "Banco: Redis · Testes: Unidade, E2E".
pub fn answer_summary(questions: &[AskQuestion], answers: &[Resposta]) -> String {
    let parts: Vec<String> = answers
        .iter()
        .filter_map(|a| {
            let q = questions.iter().find(|x| x.index == a.pergunta)?;
            let mut labels: Vec<String> = a.opcoes.iter().map(|i| q.options.iter().find(|o| o.index == *i).map(|o| o.label.clone()).unwrap_or_else(|| trf!("opção {n}", n = i + 1))).collect();
            if let Some(o) = a.outro.as_deref().filter(|o| !o.is_empty()) {
                labels.push(format!("“{}”", truncate(&mask_secrets(corta16(o, ANSWER_OTHER_MAX)), 80)));
            }
            let cabeca = q.header.clone().unwrap_or_else(|| truncate(&q.question, 40));
            Some(format!("{cabeca}: {}", labels.join(", ")))
        })
        .collect();
    truncate(&parts.join(" · "), SUMMARY_MAX)
}

/// Agente que ainda pode receber um pedido (não saiu nem concluiu).
fn present(a: &AgentInfo) -> bool {
    a.status != AgentStatus::Offline && a.status != AgentStatus::Done
}

/// Põe o pedido pendente no agente do snapshot. Enquanto há pedido, o agente aparece como esperando.
pub fn aplicar_permissao(a: &mut AgentInfo, p: Option<&PermissionRequestInfo>) {
    let Some(p) = p else { return };
    if !present(a) {
        return;
    }
    a.permission = Some(p.clone());
    if a.status != AgentStatus::Waiting {
        a.status = AgentStatus::Waiting;
        a.status_since = p.created_at;
    }
    if a.waiting_for.is_none() {
        a.waiting_for = Some(if is_question(p) { tr!("responder uma pergunta").into() } else { tr!("aprovar uma permissão").into() });
    }
}

/// Os pedidos em aberto das sessões nativas.
pub struct Registro {
    pendentes: Vec<Pendente>,
    seq: u64,
    max_pending: usize,
    eventos: Eventos,
    /// `<sessão>:<subagente>` aparece no Escritório como subagente? (senão o pedido vai para o principal)
    subagente_visivel: Option<Filtro>,
}

impl Registro {
    pub fn novo(eventos: Eventos) -> Registro {
        Registro { pendentes: Vec::new(), seq: 0, max_pending: MAX_PENDING, eventos, subagente_visivel: None }
    }

    pub(crate) fn com_subagentes(mut self, f: Option<Filtro>) -> Self {
        self.subagente_visivel = f;
        self
    }

    /// Pedidos em aberto.
    pub fn len(&self) -> usize {
        self.pendentes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pendentes.is_empty()
    }

    /// Registra um pedido de uma sessão nativa. O pedido fica no Escritório mesmo sem a janela aberta (é o único lugar
    /// onde ele aparece).
    pub fn registrar(&mut self, req: &PedidoDaSessao, dono: Dono, agora: Ms) -> Registrado {
        let session_id = short_str(Some(&Value::String(req.session_id.clone())), 200);
        let tool = short_str(Some(&Value::String(req.tool.clone())), 200);
        let (Some(session_id), Some(tool)) = (session_id, tool) else { return Registrado::Invalido };
        let agent_id = req.agent_id.as_ref().and_then(|a| short_str(Some(&Value::String(a.clone())), 200));
        let cwd = req.cwd.as_ref().and_then(|c| short_str(Some(&Value::String(c.clone())), 4_096));
        let input = Value::Object(req.input.clone());
        let desc = describe_tool(&tool, &input);
        let ask = tool == ASK_TOOL;
        // Pergunta: todas precisam aparecer no Escritório (cada uma tem de ter resposta).
        if ask && (desc.questions.is_empty() || desc.questions.len() != ask_count(req.input.get("questions"))) {
            return Registrado::FerramentaNaoSuportada;
        }
        if self.pendentes.len() >= self.max_pending {
            return Registrado::Demais;
        }
        // O agente: o subagente, se ele aparece no Escritório; senão o principal (com o nome do subagente).
        let (alvo, subagente) = match &agent_id {
            Some(a) => {
                let sub = format!("{session_id}:{a}");
                if self.subagente_visivel.as_ref().is_some_and(|f| f(&sub)) { (sub, None) } else { (req.agente.clone(), Some("subagente".to_string())) }
            }
            None => (req.agente.clone(), None),
        };

        self.seq += 1;
        let id = format!("p-{}-{}-{}", base36(agora.max(0) as u64), self.seq, base64url(&js::aleatorio(9)));
        let view = vista::tool_view(&tool, &req.input, cwd.as_deref());
        let questions = if ask { desc.questions.clone() } else { Vec::new() };
        let info = PermissionRequestInfo {
            id: id.clone(),
            provider: None,
            tool: tool.clone(),
            title: view.title.clone(),
            text: desc.text.clone(),
            icon: desc.icon.to_string(),
            input: view.input,
            input_kind: view.input_kind,
            subagent: subagente.clone(),
            suggestions: pick_suggestions(&req.suggestions),
            questions,
            queued: 0,
            nativo: true,
            created_at: agora,
            expires_at: agora + MAX_TIMEOUT_MS,
        };
        let ask_format = ask.then(|| ask_format(req.input.get("questions")));
        self.pendentes.push(Pendente { info: info.clone(), ask_format, agente: alvo.clone(), dono });

        let by = subagente.map(|s| trf!(" (subagente {s})", s)).unwrap_or_default();
        let atividade = |id_ativ: String, icon: &str, text: String, detail: String| Activity {
            id: id_ativ,
            kind: ActivityKind::Wait,
            icon: icon.into(),
            text,
            detail: Some(detail),
            tool: Some(FERRAMENTA_DO_PEDIDO.into()),
            at: agora,
            duration_ms: None,
            error: false,
            questions: Vec::new(),
        };
        if let Some(first) = info.questions.first().map(|q| q.question.clone()) {
            let all = info.questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join(" · ");
            let a = atividade(format!("{alvo}#perm:{id}"), "❓", truncate(&trf!("Pergunta: {first}", first), 46), truncate(&all, 300));
            self.eventos.emitir(Evento::Atividade { agente: alvo.clone(), atividade: a });
            self.eventos.emitir(Evento::Aviso { agente: alvo.clone(), texto: format!("{}{by}", truncate(&first, 120)), pergunta: true });
        } else {
            let a = atividade(format!("{alvo}#perm:{id}"), "🔐", truncate(&trf!("Pede permissão: {acao}", acao = desc.text), 46), view.title);
            self.eventos.emitir(Evento::Atividade { agente: alvo.clone(), atividade: a });
            self.eventos.emitir(Evento::Aviso { agente: alvo, texto: format!("{}{by}", desc.text), pergunta: false });
        }
        self.eventos.emitir(Evento::Pedidos);
        Registrado::Id(id)
    }

    /// A sessão desistiu do pedido (o Claude cancelou, ou a sessão saiu): some do Escritório sem decisão.
    pub fn cancelar(&mut self, id: &str) -> Option<(Dono, Desfecho)> {
        self.liberar(id, Liberado::Cancelado)
    }

    /// O app está fechando: os pedidos saem sem decisão (o Claude continua esperando; ao reabrir, voltam pelo diário).
    pub fn encerrar(&mut self) -> Vec<(Dono, Desfecho)> {
        let ids: Vec<String> = self.pendentes.iter().map(|p| p.info.id.clone()).collect();
        ids.iter().filter_map(|id| self.liberar(id, Liberado::Encerrando)).collect()
    }

    fn liberar(&mut self, id: &str, motivo: Liberado) -> Option<(Dono, Desfecho)> {
        let i = self.pendentes.iter().position(|p| p.info.id == id)?;
        let p = self.pendentes.remove(i);
        self.eventos.emitir(Evento::Pedidos);
        Some((p.dono, Desfecho::Liberado(motivo)))
    }

    /// Detalhe completo de um pedido em aberto (com os argumentos e quantos esperam depois dele, do mesmo agente).
    pub fn detalhe(&self, id: &str) -> Option<PermissionRequestInfo> {
        let i = self.pendentes.iter().position(|p| p.info.id == id)?;
        let p = &self.pendentes[i];
        let mut info = p.info.clone();
        info.queued = self.pendentes[i + 1..].iter().filter(|o| o.agente == p.agente).count() as u32;
        Some(info)
    }

    /// Todos os pedidos em aberto, na ordem de chegada, completos.
    pub fn todos(&self) -> Vec<PermissionRequestInfo> {
        self.pendentes.iter().filter_map(|p| self.detalhe(&p.info.id)).collect()
    }

    /// O pedido mais antigo de cada agente (sem `input`, que só sai pelo detalhe), com quantos esperam depois dele: o
    /// que vai no `AgentInfo.permission` do snapshot.
    pub fn por_agente(&self) -> Vec<(String, PermissionRequestInfo)> {
        let mut out: Vec<(String, PermissionRequestInfo)> = Vec::new();
        for p in &self.pendentes {
            match out.iter_mut().find(|(a, _)| *a == p.agente) {
                Some((_, info)) => info.queued += 1,
                None => {
                    let mut info = p.info.clone();
                    info.input = None;
                    info.input_kind = None;
                    info.queued = 0;
                    out.push((p.agente.clone(), info));
                }
            }
        }
        out
    }

    /// Decisão da pessoa. Com `Ok`, devolve a quem entregar o desfecho.
    pub fn decidir(&mut self, id: &str, d: &Decisao, agora: Ms) -> (ResultadoDecisao, Option<(Dono, Desfecho)>) {
        use crate::nativo::protocolo::DecisaoTomada as T;
        let Some(i) = self.pendentes.iter().position(|p| p.info.id == id) else { return (ResultadoDecisao::NaoAchado, None) };
        let p = &self.pendentes[i];
        if let Decisao::Aprovar { sugestao: Some(s) } = d
            && !p.info.suggestions.iter().any(|x| x.index == *s)
        {
            return (ResultadoDecisao::Invalido, None);
        }
        // sessão nativa: não há terminal
        if *d == Decisao::Terminal {
            return (ResultadoDecisao::NaoSuportado, None);
        }
        if wrong_kind(&p.info, d) {
            return (ResultadoDecisao::RespostaInvalida, None);
        }
        let (tomada, atividade) = match d {
            Decisao::Responder(raw) => {
                let Some(answers) = parse_answers(raw).and_then(|a| check_answers(&p.info.questions, &a)) else { return (ResultadoDecisao::RespostaInvalida, None) };
                if answers.iter().any(|a| !fits_format(p.ask_format.as_ref().and_then(|f| f.get(a.pergunta)).and_then(Option::as_ref), a)) {
                    return (ResultadoDecisao::RespostaInvalida, None);
                }
                let a = Activity {
                    id: format!("{}#perm-answer:{}", p.agente, p.info.id),
                    kind: ActivityKind::Other,
                    icon: "💬".into(),
                    text: tr!("Respondido no Bullpen").into(),
                    detail: Some(answer_summary(&p.info.questions, &answers)),
                    tool: Some(FERRAMENTA_DO_PEDIDO.into()),
                    at: agora,
                    duration_ms: None,
                    error: false,
                    questions: Vec::new(),
                };
                (T::Responder(answers), a)
            }
            Decisao::Aprovar { sugestao } => {
                let text = if sugestao.is_some() { tr!("Aprovado no Bullpen (sempre permitir)") } else { tr!("Aprovado no Bullpen") };
                let a = Activity {
                    id: format!("{}#perm-ok:{}", p.agente, p.info.id),
                    kind: ActivityKind::Other,
                    icon: "✅".into(),
                    text: text.into(),
                    detail: Some(p.info.title.clone()),
                    tool: Some(FERRAMENTA_DO_PEDIDO.into()),
                    at: agora,
                    duration_ms: None,
                    error: false,
                    questions: Vec::new(),
                };
                (T::Aprovar { sugestao: *sugestao }, a)
            }
            Decisao::AprovarPlano { modo } => {
                let modo = crate::memoria::modo_valido(modo).unwrap_or("default").to_string();
                let a = Activity {
                    id: format!("{}#perm-ok:{}", p.agente, p.info.id),
                    kind: ActivityKind::Other,
                    icon: "✅".into(),
                    text: tr!("Plano aprovado no Bullpen").into(),
                    detail: Some(p.info.title.clone()),
                    tool: Some(FERRAMENTA_DO_PEDIDO.into()),
                    at: agora,
                    duration_ms: None,
                    error: false,
                    questions: Vec::new(),
                };
                (T::AprovarPlano { modo }, a)
            }
            Decisao::Recusar { motivo, interromper } => {
                let motivo = motivo.as_deref().map(trim).filter(|m| !m.is_empty()).map(|m| corta16(m, MAX_MESSAGE).to_string());
                let detail = match &motivo {
                    Some(m) => format!("{} — {m}", p.info.title),
                    None => p.info.title.clone(),
                };
                let a = Activity {
                    id: format!("{}#perm-no:{}", p.agente, p.info.id),
                    kind: ActivityKind::Wait,
                    icon: "🚫".into(),
                    text: tr!("Recusado no Bullpen").into(),
                    detail: Some(detail),
                    tool: Some(FERRAMENTA_DO_PEDIDO.into()),
                    at: agora,
                    duration_ms: None,
                    error: false,
                    questions: Vec::new(),
                };
                (T::Recusar { motivo, interromper: *interromper }, a)
            }
            Decisao::Terminal => unreachable!(),
        };
        let p = self.pendentes.remove(i);
        self.eventos.emitir(Evento::Pedidos);
        self.eventos.emitir(Evento::Atividade { agente: p.agente.clone(), atividade });
        (ResultadoDecisao::Ok, Some((p.dono, Desfecho::Decidido(tomada))))
    }
}

/// Respostas de uma decisão `answer`: até MAX_ANSWERS, opções distintas (em ordem crescente) e/ou o texto livre
/// (aparado, até ANSWER_OTHER_MAX).
fn parse_answers(raw: &[Resposta]) -> Option<Vec<Resposta>> {
    if raw.is_empty() || raw.len() > MAX_ANSWERS {
        return None;
    }
    let mut out = Vec::new();
    for r in raw {
        let mut opcoes = r.opcoes.clone();
        opcoes.sort_unstable();
        opcoes.dedup();
        if opcoes.len() != r.opcoes.len() {
            return None;
        }
        let outro = r.outro.as_deref().map(trim).unwrap_or("");
        if len16(outro) > ANSWER_OTHER_MAX {
            return None;
        }
        out.push(Resposta { pergunta: r.pergunta, opcoes, outro: (!outro.is_empty()).then(|| outro.to_string()) });
    }
    Some(out)
}
