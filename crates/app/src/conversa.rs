//! A janela da conversa (port de `client/src/ui/terminal.ts` e `termtools.ts`): a conversa da sessão reconstruída do
//! transcript, com o filtro "Tudo / Só prompts / Sem ferramentas", as ferramentas com o resultado embaixo ("⎿"), os
//! textos longos recolhidos ("… +N linhas") e o rodapé com o estado do agente.

use crate::escritorio::{Escritorio, Fonte};
use crate::janela_movel::{Arrasto, Caixa, Nada, Pegada};
use crate::markdown::{self, CoresMd};
use crate::modelo;
use crate::tema::{cor, Tema};
use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, list, px, svg, AnyElement, App, BoxShadow, Context, FontWeight, Hsla, InteractiveElement, IntoElement, ListAlignment, ListState, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use gpui::{AnimationExt, AppContext, Entity, KeyDownEvent, Subscription};
use terminal::TerminalView;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use nucleo::tipos::{AgentInfo, AgentStatus, InputKind, NativoEstado, PerguntaDaConversa, PtyInfo, SystemLevel, TerminalEntry};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub const RESULT_PREVIEW_LINES: usize = 6;
pub const INPUT_PREVIEW_LINES: usize = 10;
pub const PROMPT_PREVIEW_LINES: usize = 24;
const DOT: &str = "⏺";

thread_local! {
    /// A pasta da sessão cuja conversa está sendo desenhada (os caminhos relativos viram link a partir dela).
    static CTX_LINKS: std::cell::RefCell<markdown::CtxLinks> = const { std::cell::RefCell::new(None) };
}

fn ctx_links() -> markdown::CtxLinks {
    CTX_LINKS.with(|c| c.borrow().clone())
}
/// A fonte monoespaçada do sistema (o `ui-monospace` do app original): é dela que vêm as marcas ⏺ ✻ e o rodapé.
const MONO_SISTEMA: &str = "Adwaita Mono";

// ---------------------------------------------------------------- modelo (puro)

#[derive(Clone, Debug)]
pub enum Item {
    Ferramenta { key: String, tool: TerminalEntry, result: Option<TerminalEntry> },
    Avulso { key: String, result: TerminalEntry },
    Entrada { key: String, entry: TerminalEntry },
}

impl Item {
    pub fn key(&self) -> &str {
        match self {
            Item::Ferramenta { key, .. } | Item::Avulso { key, .. } | Item::Entrada { key, .. } => key,
        }
    }
}

fn kind_de(e: &TerminalEntry) -> &'static str {
    match e {
        TerminalEntry::User { .. } => "user",
        TerminalEntry::Assistant { .. } => "assistant",
        TerminalEntry::Thinking { .. } => "thinking",
        TerminalEntry::Tool { .. } => "tool",
        TerminalEntry::Result { .. } => "result",
        TerminalEntry::System { .. } => "system",
    }
}

pub fn entry_key(e: &TerminalEntry) -> String {
    format!("{}:{}", kind_de(e), e.id())
}

pub fn tool_key(tool_use_id: &str) -> String {
    format!("tool:{tool_use_id}")
}

/// A conversa na ordem da tela; o resultado de cada ferramenta vai junto dela.
#[derive(Default)]
pub struct Log {
    pub itens: Vec<Item>,
    indice: HashMap<String, usize>,
    vistos: HashSet<String>,
}

impl Log {
    pub fn push(&mut self, entradas: &[TerminalEntry]) {
        for e in entradas {
            let key = entry_key(e);
            if !self.vistos.insert(key.clone()) {
                continue;
            }
            match e {
                TerminalEntry::Tool { .. } => {
                    self.indice.insert(key.clone(), self.itens.len());
                    self.itens.push(Item::Ferramenta { key, tool: e.clone(), result: None });
                }
                TerminalEntry::Result { tool_use_id, .. } => {
                    let tk = tool_key(tool_use_id);
                    let livre = self.indice.get(&tk).and_then(|&i| match &mut self.itens[i] {
                        Item::Ferramenta { result, .. } if result.is_none() => Some(result),
                        _ => None,
                    });
                    match livre {
                        Some(r) => *r = Some(e.clone()),
                        None => {
                            self.indice.insert(key.clone(), self.itens.len());
                            self.itens.push(Item::Avulso { key, result: e.clone() });
                        }
                    }
                }
                _ => {
                    self.indice.insert(key.clone(), self.itens.len());
                    self.itens.push(Item::Entrada { key, entry: e.clone() });
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filtro {
    Tudo,
    Prompts,
    SemFerramentas,
}

pub const FILTROS: [(Filtro, &str, &str); 3] = [
    (Filtro::Tudo, "Tudo", "Toda a conversa"),
    (Filtro::Prompts, "Só prompts", "Só os seus prompts e as respostas finais do agente"),
    (Filtro::SemFerramentas, "Sem ferramentas", "Esconde as ferramentas e os resultados"),
];

/// Respostas finais de cada turno: os textos sem ferramenta depois deles até o próximo prompt (ou o fim).
pub fn final_answer_keys(itens: &[Item]) -> HashSet<String> {
    let mut finais = HashSet::new();
    let mut pendentes: Vec<String> = Vec::new();
    for it in itens {
        match it {
            Item::Entrada { key, entry } => match entry {
                TerminalEntry::Assistant { .. } => pendentes.push(key.clone()),
                TerminalEntry::User { .. } => finais.extend(pendentes.drain(..)),
                _ => {}
            },
            _ => pendentes.clear(),
        }
    }
    finais.extend(pendentes);
    finais
}

/// Em "Sem ferramentas", fica só o último "Pensando" de cada trecho entre duas linhas de texto.
pub fn thinking_keys(itens: &[Item]) -> HashSet<String> {
    let mut fica = HashSet::new();
    let mut ultimo: Option<String> = None;
    for it in itens {
        let Item::Entrada { key, entry } = it else { continue };
        if matches!(entry, TerminalEntry::Thinking { .. }) {
            ultimo = Some(key.clone());
            continue;
        }
        if let Some(k) = ultimo.take() {
            fica.insert(k);
        }
    }
    if let Some(k) = ultimo {
        fica.insert(k);
    }
    fica
}

/// O plano (ExitPlanMode) e as perguntas (AskUserQuestion) são conversa com você, não ferramenta: aparecem em todos os
/// filtros.
pub fn conversa_com_voce(it: &Item) -> bool {
    match it {
        Item::Ferramenta { tool: TerminalEntry::Tool { tool, input, perguntas, .. }, .. } => {
            (tool == "ExitPlanMode" && input.as_deref().is_some_and(|i| !i.trim().is_empty())) || (tool == "AskUserQuestion" && !perguntas.is_empty())
        }
        _ => false,
    }
}

/// Nos filtros: o plano sempre (esperando, a tela do Claude mostra só a pergunta de aprovar); as perguntas só depois de
/// respondidas (antes, quem pergunta é a tela do Claude, uma de cada vez).
fn conversa_no_filtro(it: &Item) -> bool {
    match it {
        Item::Ferramenta { tool: TerminalEntry::Tool { tool, .. }, result, .. } => conversa_com_voce(it) && (tool == "ExitPlanMode" || result.is_some()),
        _ => false,
    }
}

/// Na conversa filtrada, a resposta que a parte viva do Claude está mostrando (`primeira` = a primeira linha dela na
/// tela): a última resposta do turno atual cujo começo bate com ela, se o transcript já a tiver.
pub fn resposta_repetida(itens: &[Item], primeira: &str) -> Option<usize> {
    let limpa = |t: &str| -> String {
        let s: String = t.chars().filter(|c| !matches!(c, '*' | '`' | '#' | '_' | '~')).collect();
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let tela = limpa(primeira);
    if tela.chars().count() < 6 {
        return None;
    }
    for (i, it) in itens.iter().enumerate().rev() {
        match it {
            Item::Entrada { entry: TerminalEntry::User { .. }, .. } => return None,
            Item::Entrada { entry: TerminalEntry::Assistant { text, .. }, .. } => {
                let t = limpa(text);
                let n = tela.chars().count().min(t.chars().count());
                let a: String = tela.chars().take(n).collect();
                let b: String = t.chars().take(n).collect();
                return (n >= 6 && a == b).then_some(i);
            }
            _ => {}
        }
    }
    None
}

/// Um plano (ExitPlanMode) que ainda espera a sua aprovação.
pub fn plano_pendente(it: &Item) -> bool {
    matches!(it, Item::Ferramenta { tool: TerminalEntry::Tool { tool, .. }, result: None, .. } if tool == "ExitPlanMode") && conversa_com_voce(it)
}

pub fn item_visivel(it: &Item, f: Filtro, fica: &HashSet<String>) -> bool {
    if f == Filtro::Tudo || conversa_no_filtro(it) {
        return true;
    }
    let Item::Entrada { key, entry } = it else { return false };
    match f {
        Filtro::SemFerramentas => !matches!(entry, TerminalEntry::Thinking { .. }) || fica.contains(key),
        _ => matches!(entry, TerminalEntry::User { .. }) || (matches!(entry, TerminalEntry::Assistant { .. }) && fica.contains(key)),
    }
}

/// Raciocínio sem texto (o transcript só guarda a assinatura) não aparece.
fn pensamento_vazio(it: &Item) -> bool {
    matches!(it, Item::Entrada { entry: TerminalEntry::Thinking { text, .. }, .. } if text.as_deref().is_none_or(|t| t.trim().is_empty()))
}

pub struct Previa {
    pub texto: String,
    pub head_end: usize,
    pub reticencias: bool,
    pub recolhido: bool,
    pub linhas_escondidas: usize,
}

/// As primeiras `max_lines` linhas (e no máximo `max_chars`); só recolhe se sobrarem 3 linhas ou mais.
pub fn split_preview(raw: &str, max_lines: usize, max_chars: usize) -> Previa {
    let texto = raw.trim_end().to_string();
    let linhas: Vec<&str> = if texto.is_empty() { Vec::new() } else { texto.split('\n').collect() };
    let total = linhas.len();
    let n_chars = texto.chars().count();
    if total <= max_lines + 2 && n_chars <= max_chars {
        return Previa { head_end: texto.len(), texto, reticencias: false, recolhido: false, linhas_escondidas: 0 };
    }
    let mut mostradas = total.min(max_lines);
    let mut head_end = linhas[..mostradas].join("\n").len();
    let mut reticencias = false;
    if texto[..head_end].chars().count() > max_chars {
        let corte = texto.char_indices().nth(max_chars).map(|(i, _)| i).unwrap_or(texto.len());
        head_end = texto[..corte].trim_end().len();
        reticencias = true;
        mostradas = texto[..head_end].split('\n').count();
    }
    Previa { texto, head_end, reticencias, recolhido: true, linhas_escondidas: total.saturating_sub(mostradas) }
}

pub fn more_label(escondidas: usize) -> String {
    if escondidas == 0 {
        return "… mostrar tudo".into();
    }
    format!("… +{escondidas} {}", if escondidas == 1 { "linha" } else { "linhas" })
}

/// "Bash(npm test)" -> nome em destaque + argumentos.
pub fn split_tool_title(t: &str) -> (String, String) {
    if let Some(i) = t.find('(') {
        if i > 0 && t.ends_with(')') && !t[..i].chars().any(char::is_whitespace) {
            return (t[..i].to_string(), t[i..].to_string());
        }
    }
    (t.to_string(), String::new())
}

/// Um comando que já cabe inteiro no título não se repete embaixo.
pub fn show_tool_input(title: &str, input: Option<&str>, kind: Option<InputKind>) -> bool {
    let Some(i) = input.map(str::trim).filter(|s| !s.is_empty()) else { return false };
    !(kind.unwrap_or(InputKind::Text) == InputKind::Command && !i.contains('\n') && title.contains(i))
}

/// Respostas do AskUserQuestion no resultado ("Q"="A", ...).
pub fn respostas_do_resultado(texto: &str) -> HashMap<String, String> {
    let re = regex::Regex::new(r#""((?:[^"\\]|\\.)*)"="((?:[^"\\]|\\.)*)""#).expect("regex fixa");
    re.captures_iter(texto).map(|m| (m[1].replace("\\\"", "\""), m[2].replace("\\\"", "\""))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoRodape {
    Trabalhando,
    Esperando,
    Shell,
    Ocioso,
    Encerrado,
}

pub struct Rodape {
    pub tipo: TipoRodape,
    pub texto: String,
    pub desde: Option<i64>,
}

/// A linha de estado do rodapé, imitando o Claude Code.
pub fn rodape(a: Option<&AgentInfo>, agentes: &[AgentInfo], agora: i64) -> Rodape {
    let r = |tipo, texto: &str, desde| Rodape { tipo, texto: texto.to_string(), desde };
    let Some(a) = a.filter(|a| a.status != AgentStatus::Offline) else { return r(TipoRodape::Encerrado, "Sessão encerrada", None) };
    if a.status == AgentStatus::Done && a.fork {
        return r(TipoRodape::Ocioso, "Fork parado · responde de novo se receber outra mensagem", None);
    }
    if a.status == AgentStatus::Done {
        return r(TipoRodape::Encerrado, "Subagente concluído · sessão encerrada", None);
    }
    if let Some(w) = modelo::shell_wait_in(a, agentes, agora) {
        let rotulo = w.main.as_ref().map(|m| m.label.trim().to_string()).filter(|s| !s.is_empty());
        let mais = if w.jobs.len() > 1 { format!(" (+{})", w.jobs.len() - 1) } else { String::new() };
        let texto = match rotulo {
            Some(l) => format!("Esperando o shell: {l}{mais}"),
            None => "Esperando o shell terminar".into(),
        };
        return Rodape { tipo: TipoRodape::Shell, texto, desde: Some(w.since) };
    }
    match a.status {
        AgentStatus::Working => {
            let act = a.activity.as_ref().map(|x| x.text.trim().trim_end_matches('…').trim_end_matches('.').to_string()).filter(|s| !s.is_empty());
            Rodape { tipo: TipoRodape::Trabalhando, texto: format!("{}…", act.unwrap_or_else(|| "Trabalhando".into())), desde: Some(a.status_since) }
        }
        AgentStatus::Waiting => {
            let t = a.waiting_for.as_ref().map(|w| format!("Esperando você: {w}")).unwrap_or_else(|| "Esperando você".into());
            let texto = if a.permission.is_some() { t } else { format!("{t} · responda no Claude Code: este pedido não chegou ao Escritório ou passou do tempo de espera") };
            Rodape { tipo: TipoRodape::Esperando, texto, desde: Some(a.status_since) }
        }
        _ => r(TipoRodape::Ocioso, "Aguardando o próximo prompt", None),
    }
}

// ---------------------------------------------------------------- cores (as do terminal no CSS do app original)

#[derive(Clone, Copy)]
pub struct CoresTerm {
    pub fundo: Hsla,
    pub borda: Hsla,
    pub linha: Hsla,
    pub texto: Hsla,
    pub usuario: Hsla,
    pub forte: Hsla,
    pub args: Hsla,
    pub entrada: Hsla,
    pub resultado: Hsla,
    pub dim: Hsla,
    pub pensando: Hsla,
    pub ok: Hsla,
    pub erro: Hsla,
    pub md: CoresMd,
    /// O tema é escuro (os véus por cima do fundo: branco no escuro, preto no claro).
    pub escuro: bool,
}

impl CoresTerm {
    pub fn do_tema(t: &Tema) -> Self {
        let c = |h: &str| cor(h).unwrap_or_default();
        if !t.escuro {
            // tema claro: as cores saem do texto e do apagado do tema (as fixas abaixo são para fundo escuro)
            let m = |n: f32| crate::tema::misturar(t.texto, t.apagado, n);
            return CoresTerm {
                fundo: t.elevado,
                borda: t.linha_forte,
                linha: t.linha,
                texto: t.texto,
                usuario: t.texto,
                forte: t.texto,
                args: m(0.8),
                entrada: m(0.75),
                resultado: m(0.55),
                dim: t.apagado,
                pensando: c("#a4532c"),
                ok: t.sucesso,
                erro: t.erro,
                md: CoresMd {
                    codigo_fundo: crate::tema::tinta(false, 0.06),
                    forte: t.texto,
                    codigo: c("#6a3fc0"),
                    link: t.destaque,
                    linha: t.linha,
                    linha_forte: t.linha_forte,
                    apagado: t.apagado,
                    marca: t.apagado,
                    bloco_texto: t.texto,
                    titulo2: c("#1d5aa6"),
                },
                escuro: false,
            };
        }
        CoresTerm {
            fundo: t.elevado,
            borda: t.linha_forte,
            linha: t.linha,
            texto: c("#d5dceb"),
            usuario: c("#f0f3fa"),
            forte: c("#f3f6fc"),
            args: c("#c9d1e2"),
            entrada: c("#c3cbdc"),
            resultado: c("#a9b2c4"),
            dim: c("#8a93a8"),
            pensando: c("#c08a6e"),
            ok: t.sucesso,
            erro: t.erro,
            md: CoresMd {
                codigo_fundo: gpui::rgba(0x0000004d).into(),
                forte: c("#f3f6fc"),
                codigo: c("#b9b4ff"),
                link: t.destaque,
                linha: t.linha,
                linha_forte: t.linha_forte,
                apagado: t.apagado,
                marca: c("#8a93a8"),
                bloco_texto: c("#d0d8e8"),
                titulo2: c("#cfe9ff"),
            },
            escuro: true,
        }
    }

    /// Um véu por cima do fundo (o realce do prompt, faixas sutis).
    pub fn tinta(&self, alfa: f32) -> Hsla {
        crate::tema::tinta(self.escuro, alfa)
    }
}

// ---------------------------------------------------------------- a janela

/// Uma aba da barra da janela: um terminal do Claude aberto aqui na mesma sala do agente à vista.
#[derive(Clone, Debug, PartialEq)]
pub struct AbaDaSala {
    pub id: String,
    pub nome: String,
    pub status: AgentStatus,
    /// Nome repetido na sala (uma bifurcação leva o título da conversa de onde saiu): 2, 3… a partir da segunda.
    pub numero: Option<usize>,
}

/// As abas da sala do agente: os principais da mesma sala com um terminal do Claude vivo aqui (e o próprio agente,
/// mesmo sem terminal), na ordem em que começaram. Uma bifurcação aparece ao lado da conversa de onde saiu.
pub fn abas_da_sala(agente: &AgentInfo, agentes: &[AgentInfo], ptys: &[PtyInfo]) -> Vec<AbaDaSala> {
    let vivo = |id: &str| ptys.iter().any(|p| p.agent_id == id && !p.shell && p.exited_at.is_none());
    let mut v: Vec<&AgentInfo> = agentes
        .iter()
        .filter(|a| a.id == agente.id || (a.kind == nucleo::tipos::AgentKind::Main && a.room_id == agente.room_id && a.status != AgentStatus::Offline && !a.id.starts_with("demo:") && vivo(&a.id)))
        .collect();
    v.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| a.id.cmp(&b.id)));
    let mut vistos: HashMap<&str, usize> = HashMap::new();
    v.into_iter()
        .map(|a| {
            let n = vistos.entry(a.name.as_str()).or_insert(0);
            *n += 1;
            AbaDaSala { id: a.id.clone(), nome: a.name.clone(), status: a.status, numero: (*n > 1).then_some(*n) }
        })
        .collect()
}

pub struct Conversa {
    pub agente: Option<AgentInfo>,
    pub sala: String,
    log: Log,
    truncado: bool,
    filtro: Filtro,
    abertos: HashSet<String>,
    visiveis: Rc<Vec<Item>>,
    lista: ListState,
    agentes: Vec<AgentInfo>,
    agora: i64,
    pub ao_fechar: Option<Box<dyn Fn(&mut Window, &mut App)>>,
    // ---- conversa nativa
    /// A sessão nativa deste agente (pty), o estado vivo dela e as sessões do app.
    pty: Option<PtyInfo>,
    estado: Option<NativoEstado>,
    sessoes: Option<sessoes::Sessoes>,
    caixa: Option<Entity<TextareaState>>,
    _sub_caixa: Option<Subscription>,
    /// A parte viva da tela do Claude mudou de altura: redesenha (a conversa filtrada se encaixa em cima dela).
    _sub_viva: Option<Subscription>,
    /// A resposta que o Claude está escrevendo, mostrada pela parte viva (a primeira linha): a mesma resposta, se o
    /// transcript já a tiver, sai da conversa filtrada enquanto isso (para não aparecer duas vezes).
    resposta_viva: Option<String>,
    _interceptor: Option<Subscription>,
    /// O Ctrl+C que copia o que estiver selecionado na conversa (antes de chegar ao terminal do Claude, onde seria
    /// interromper).
    copiar_selecao: Option<Subscription>,
    rajada: crate::nativo_ui::Rajada,
    historico: Vec<String>,
    pos_historico: Option<usize>,
    erro: Option<String>,
    /// Quantas linhas a lista tinha com a resposta ao vivo (para recontar quando ela aparece ou some).
    com_ao_vivo: bool,
    /// As opções marcadas no cartão de perguntas (pedido, pergunta → opção).
    marcadas: (String, HashMap<usize, usize>),
    // ---- terminais
    /// A pasta e a conta do agente (para o terminal comum abrir no mesmo lugar).
    pub cwd: Option<String>,
    pub conta: Option<String>,
    /// O Claude no modo terminal: o terminal de verdade no rodapé (id do pty, vista).
    term_rodape: Option<(String, Entity<TerminalView>)>,
    /// O terminal comum (shell) aberto pelo botão Terminal, e se ele está à vista no lugar da conversa.
    shell: Option<(String, Entity<TerminalView>)>,
    /// As abas da barra (os terminais da sala); com uma só e sem o terminal comum, a barra mostra só o nome.
    abas: Vec<AbaDaSala>,
    na_aba_shell: bool,
    /// O pty do Claude que já recebeu o foco ao aparecer (cada sessão nova que aparece recebe o foco uma vez).
    focado: Option<String>,
    // ---- ações da barra
    /// Botão esperando o segundo clique ("Confirmar?"), até quando.
    confirmar: Option<(&'static str, std::time::Instant)>,
    /// Mensagem curta ao lado dos botões ("Bifurcando…", "Não deu: …") e se é erro.
    msg: Option<(String, bool)>,
    /// A busca na conversa: o campo, as ocorrências (índice da linha visível de cada uma) e a atual.
    busca: Option<Entity<gpui_kit::component::input::InputState>>,
    busca_aberta: bool,
    ocorrencias: Vec<usize>,
    ocorrencia: usize,
    _sub_busca: Option<Subscription>,
    /// O menu aberto no rodapé nativo ("modo" ou "modelo").
    menu: Option<&'static str>,
    /// Abre a conversa de outro agente (a sessão nova de Bifurcar, Assumir ou Continuar). Sem ele (janela separada),
    /// a própria janela passa a acompanhar o agente novo.
    pub ao_abrir_agente: Option<std::rc::Rc<dyn Fn(String, &mut App)>>,
    // ---- a janela
    /// De onde vêm o agente, a sessão e o transcript ao vivo.
    escritorio: Option<Entity<Escritorio>>,
    _sub_escritorio: Option<Subscription>,
    /// O agente acompanhado e a vez do acompanhamento (muda a cada troca: o anterior para sozinho).
    pub agente_id: Option<String>,
    geracao: u64,
    seguindo: bool,
    /// Na tela toda do app (botão ao lado do fechar).
    pub max: bool,
    /// Solta do lugar padrão (arrastada ou redimensionada pelas bordas).
    pub solta: Option<Caixa>,
    /// A caixa em que está agora (a janela principal informa a cada quadro; é dela que o arrasto parte).
    pub caixa_atual: Caixa,
    pub pegada: Option<Pegada>,
    /// Mora numa janela do sistema (a separada ou uma das outras).
    pub fora: Option<Fora>,
    /// O endereço da janela no Hyprland (janela do sistema, depois de posta no lugar).
    pub endereco_hypr: Option<String>,
    /// Texto para colar na caixa assim que ela existir (a menção vinda da IDE).
    colar_pendente: Option<String>,
    /// As sugestões abertas na caixa ("/" comandos, "@" arquivos).
    sug: Option<Sugestoes>,
    /// Os arquivos da pasta da sessão para o "@" (pasta, quando leu, a lista) e se está lendo.
    arquivos_sessao: Option<(String, std::time::Instant, Rc<Vec<String>>)>,
    lendo_arquivos: bool,
    /// Uma sessão encerrada do histórico mostrada aqui (no lugar de um agente).
    pub sessao_historico: Option<SessaoHistorico>,
    /// Imagens coladas ou soltas para a próxima mensagem (o envio e a miniatura).
    anexos: Vec<(sessoes::Imagem, std::sync::Arc<gpui::Image>)>,
    /// Separar (na principal) / voltar para dentro (na separada).
    pub ao_separar: Option<std::rc::Rc<dyn Fn(Option<String>, &mut Window, &mut App)>>,
    /// Abrir este agente em mais uma janela.
    pub ao_outra_janela: Option<std::rc::Rc<dyn Fn(String, &mut App)>>,
    /// A caixa mudou (devolvida ao lugar, maximizada): a principal guarda.
    pub ao_mudar_caixa: Option<std::rc::Rc<dyn Fn(&mut App)>>,
}

/// Uma sessão do histórico aberta na janela: só leitura.
#[derive(Clone, Debug)]
pub struct SessaoHistorico {
    pub titulo: String,
    pub projeto: String,
    pub inicio: i64,
    pub fim: i64,
    pub caminho: std::path::PathBuf,
    /// A pasta da sessão (os caminhos na conversa viram link a partir dela).
    pub cwd: Option<String>,
}

/// O rodapé de uma sessão encerrada: "Sessão encerrada às 14:30" (hoje), "… ontem às 14:30" ou "… em 06/10 às 14:30".
pub fn texto_encerrada(at: i64, agora: i64) -> String {
    use chrono::TimeZone;
    let (Some(d), Some(h)) = (chrono::Local.timestamp_millis_opt(at).single(), chrono::Local.timestamp_millis_opt(agora).single()) else { return "Sessão encerrada".into() };
    let hora = d.format("%H:%M");
    match (h.date_naive() - d.date_naive()).num_days() {
        0 => format!("Sessão encerrada às {hora}"),
        1 => format!("Sessão encerrada ontem às {hora}"),
        _ => format!("Sessão encerrada em {} às {hora}", d.format("%d/%m")),
    }
}

/// As sugestões da caixa: comandos ("/" no começo) ou arquivos (depois de "@").
pub struct Sugestoes {
    pub comando: bool,
    /// O trecho do gatilho (bytes) que a escolha substitui.
    pub inicio: usize,
    pub fim: usize,
    /// (o que entra, o que aparece, o detalhe)
    pub itens: Vec<(String, String, Option<String>)>,
    pub i: usize,
}

const ARQUIVOS_MS: u64 = 60_000;
const IMAGEM_MAX: usize = 7_864_320;
const ANEXOS_MAX: usize = 8;

/// O que o cursor está digitando: um comando (só no começo da mensagem) ou um arquivo depois de "@".
pub fn gatilho(texto: &str, cursor: usize) -> Option<(bool, usize, usize, String)> {
    let antes = texto.get(..cursor)?;
    if let Some(r) = antes.strip_prefix('/') {
        if !r.contains(char::is_whitespace) && !r.contains('/') {
            return Some((true, 0, cursor, r.to_string()));
        }
    }
    let at = antes.rfind('@')?;
    let termo = &antes[at + 1..];
    if termo.contains(|c: char| c.is_whitespace() || c == '@' || c == '"') {
        return None;
    }
    if at > 0 && !antes[..at].ends_with(char::is_whitespace) {
        return None;
    }
    Some((false, at, cursor, termo.to_string()))
}

/// Comandos que casam: começo do nome primeiro, depois no meio; na ordem da sessão (até 8).
pub fn filtrar_comandos(cmds: &[nucleo::tipos::NativoComando], termo: &str) -> Vec<nucleo::tipos::NativoComando> {
    let t = termo.to_lowercase();
    let inicio = cmds.iter().filter(|c| c.name.to_lowercase().starts_with(&t));
    let meio = cmds.iter().filter(|c| !t.is_empty() && !c.name.to_lowercase().starts_with(&t) && c.name.to_lowercase().contains(&t));
    inicio.chain(meio).take(8).cloned().collect()
}

/// Arquivos que casam com o termo (a busca aproximada da IDE), os melhores primeiro (até 8).
pub fn filtrar_arquivos(arquivos: &[String], termo: &str) -> Vec<String> {
    if termo.is_empty() {
        return arquivos.iter().take(8).cloned().collect();
    }
    let mut v: Vec<(&String, f64)> = arquivos.iter().map(|f| (f, crate::ide::pontuar(f, termo))).filter(|(_, p)| *p > 0.).collect();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    v.into_iter().take(8).map(|(f, _)| f.clone()).collect()
}

/// Troca o trecho do gatilho pelo escolhido (com um espaço depois): o texto novo e onde o cursor fica (bytes).
pub fn aplicar_sugestao(texto: &str, inicio: usize, fim: usize, valor: &str) -> (String, usize) {
    let depois = &texto[fim..];
    let sep = if depois.starts_with(' ') { "" } else { " " };
    (format!("{}{valor}{sep}{depois}", &texto[..inicio]), inicio + valor.len() + 1)
}

/// O tipo da imagem pelo nome do arquivo (as que o Claude aceita).
/// O caminho como um shell o leria: entre aspas simples quando tem espaço ou caractere especial.
pub(crate) fn citar_caminho(p: &str) -> String {
    if !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || "/._-+@:,%=~".contains(c)) {
        p.to_string()
    } else {
        format!("'{}'", p.replace('\'', "'\\''"))
    }
}

pub(crate) fn tipo_de_imagem(p: &std::path::Path) -> Option<&'static str> {
    match p.extension()?.to_str()?.to_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// Em que janela do sistema a conversa mora.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fora {
    /// A janela separada: recebe as conversas que a principal abre, até "Voltar para dentro do Escritório".
    Separada,
    /// Uma das outras janelas: abre num agente e segue sozinha.
    Extra,
}

/// Os principais (fora o aberto) que esperam você: o próprio ou um subagente dele (`esperandoVoce` do app original).
pub fn esperando_voce(agentes: &[AgentInfo], atual: Option<&str>) -> Vec<AgentInfo> {
    let por_id: HashMap<&str, &AgentInfo> = agentes.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut vistos = HashSet::new();
    let mut out = Vec::new();
    for a in agentes {
        if a.status != AgentStatus::Waiting || a.id.starts_with("demo:") {
            continue;
        }
        let mut main = Some(a);
        let mut i = 0;
        while let Some(m) = main {
            if m.kind == nucleo::tipos::AgentKind::Main || i >= 10 {
                break;
            }
            main = m.parent_id.as_deref().and_then(|p| por_id.get(p).copied());
            i += 1;
        }
        let Some(m) = main.filter(|m| m.kind == nucleo::tipos::AgentKind::Main) else { continue };
        if Some(m.id.as_str()) == atual || !vistos.insert(m.id.clone()) {
            continue;
        }
        out.push(m.clone());
    }
    out
}

impl Conversa {
    pub fn nova() -> Self {
        Conversa {
            agente: None,
            sala: String::new(),
            log: Log::default(),
            truncado: false,
            filtro: Filtro::Tudo,
            abertos: HashSet::new(),
            visiveis: Rc::new(Vec::new()),
            lista: ListState::new(0, ListAlignment::Bottom, px(800.)),
            agentes: Vec::new(),
            agora: 0,
            ao_fechar: None,
            pty: None,
            estado: None,
            sessoes: None,
            caixa: None,
            _sub_caixa: None,
            _sub_viva: None,
            resposta_viva: None,
            _interceptor: None,
            copiar_selecao: None,
            rajada: Default::default(),
            historico: Vec::new(),
            pos_historico: None,
            erro: None,
            com_ao_vivo: false,
            marcadas: (String::new(), HashMap::new()),
            cwd: None,
            conta: None,
            term_rodape: None,
            shell: None,
            abas: Vec::new(),
            na_aba_shell: false,
            focado: None,
            confirmar: None,
            busca: None,
            busca_aberta: false,
            ocorrencias: Vec::new(),
            ocorrencia: 0,
            _sub_busca: None,
            menu: None,
            msg: None,
            ao_abrir_agente: None,
            escritorio: None,
            _sub_escritorio: None,
            agente_id: None,
            geracao: 0,
            seguindo: false,
            max: false,
            solta: None,
            caixa_atual: Caixa { x: 0., y: 0., w: 920., h: 680. },
            pegada: None,
            fora: None,
            endereco_hypr: None,
            colar_pendente: None,
            sug: None,
            sessao_historico: None,
            arquivos_sessao: None,
            lendo_arquivos: false,
            anexos: Vec::new(),
            ao_separar: None,
            ao_outra_janela: None,
            ao_mudar_caixa: None,
        }
    }

    /// Liga a janela ao escritório (o agente, a sessão e o transcript vêm de lá) e redesenha quando ele muda.
    pub fn ligar_escritorio(&mut self, e: Entity<Escritorio>, cx: &mut Context<Self>) {
        self._sub_escritorio = Some(cx.observe(&e, |_, _, cx| cx.notify()));
        self.escritorio = Some(e);
    }

    /// Abre a conversa de um agente e acompanha o transcript dele (o fim ao abrir e o que for novo a cada 400 ms).
    pub fn seguir(&mut self, id: String, cx: &mut Context<Self>) {
        self.sessao_historico = None;
        self.agente_id = Some(id.clone());
        self.seguindo = true;
        self.geracao += 1;
        let geracao = self.geracao;
        if self.busca_aberta {
            self.fechar_busca(cx);
        }
        self.msg = None;
        self.confirmar = None;
        self.menu = None;
        self.carregar(&[], false);
        self.sincronizar(cx);
        cx.notify();
        let Some(esc) = self.escritorio.clone() else { return };
        let segue = move |c: &mut Conversa| c.seguindo && c.geracao == geracao;
        match esc.read(cx).fonte.clone() {
            // ao vivo: o transcript do agente, o fim dele ao abrir e o que for novo a cada 400 ms
            Fonte::Nucleo(nucleo, _, _) => {
                cx.spawn(async move |this, cx| {
                    // sessão recém-aberta: o transcript só aparece depois da primeira mensagem; insiste até ele surgir
                    let mut aberto = None;
                    while aberto.is_none() {
                        let n = nucleo.clone();
                        let id_ = id.clone();
                        aberto = cx
                            .background_executor()
                            .spawn(async move {
                                let caminho = n.lock().ok()?.transcript_de(&id_)?;
                                Some(nucleo::conversa::LeitorDeConversa::abrir(caminho))
                            })
                            .await;
                        if aberto.is_none() {
                            cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                            if !this.update(cx, |c, _| segue(c)).unwrap_or(false) {
                                return;
                            }
                        }
                    }
                    let Some((leitor, inicial)) = aberto else { return };
                    let ok = this
                        .update(cx, |c, cx| {
                            if segue(c) {
                                c.carregar(&inicial.entries, inicial.truncated);
                                cx.notify();
                            }
                            segue(c)
                        })
                        .unwrap_or(false);
                    if !ok {
                        return;
                    }
                    let leitor = std::sync::Arc::new(std::sync::Mutex::new(leitor));
                    loop {
                        cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                        if !this.update(cx, |c, _| segue(c)).unwrap_or(false) {
                            break;
                        }
                        let (l, n, id_) = (leitor.clone(), nucleo.clone(), id.clone());
                        let novidades = cx
                            .background_executor()
                            .spawn(async move {
                                let atual = n.lock().ok().and_then(|e| e.transcript_de(&id_));
                                l.lock().ok().map(|mut l| l.poll(atual.as_deref()))
                            })
                            .await;
                        let Some(nov) = novidades else { continue };
                        if nov.recomecou.is_none() && nov.novas.is_empty() {
                            continue;
                        }
                        let _ = this.update(cx, |c, cx| {
                            if !segue(c) {
                                return;
                            }
                            match nov.recomecou {
                                Some(i) => c.carregar(&i.entries, i.truncated),
                                None => c.acrescentar(&nov.novas),
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            // fotos de comparação: a conversa de um arquivo
            Fonte::Arquivo(_) => {
                let arquivo = std::env::var_os("ESCRITORIO_RS_CONVERSA");
                let dados = arquivo.and_then(|a| std::fs::read_to_string(a).ok()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
                let entradas: Vec<TerminalEntry> = dados
                    .as_ref()
                    .and_then(|d| d.get("entries"))
                    .and_then(|e| e.as_array())
                    .map(|v| v.iter().filter_map(|x| serde_json::from_value(x.clone()).ok()).collect())
                    .unwrap_or_default();
                let truncado = dados.as_ref().and_then(|d| d.get("truncated")).and_then(|x| x.as_bool()).unwrap_or(false);
                self.carregar(&entradas, truncado);
            }
        }
    }

    /// A sala do agente desta janela.
    /// A pasta onde a sessão roda (sem barra final): a de onde a conversa começou, mesmo levada para outra sala.
    pub fn pasta_id(&self) -> Option<String> {
        self.agente.as_ref().map(crate::modelo::pasta_do_agente)
    }

    /// Escreve o texto (a menção de um arquivo vinda da IDE) no lugar de digitar desta sessão: a caixa da conversa
    /// nativa ou o terminal do Claude. `false` se não há sessão daqui aberta.
    pub fn colar(&mut self, texto: String, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.pty.clone().filter(|p| p.exited_at.is_none()) else { return false };
        if p.nativo {
            self.na_aba_shell = false;
            self.colar_pendente = Some(texto);
            cx.notify();
            return true;
        }
        match self.sessoes.clone() {
            Some(s) => {
                let id = p.id.clone();
                std::thread::spawn(move || {
                    let _ = s.entrada(&id, &texto);
                });
                true
            }
            None => false,
        }
    }

    /// Mostra a conversa de uma sessão encerrada do histórico (só leitura).
    pub fn mostrar_sessao(&mut self, s: SessaoHistorico, cx: &mut Context<Self>) {
        self.parar();
        self.agente_id = None;
        self.agente = None;
        self.pty = None;
        self.estado = None;
        self.sala = String::new();
        self.abas.clear();
        self.msg = None;
        let caminho = s.caminho.clone();
        self.cwd = s.cwd.clone();
        self.sessao_historico = Some(s);
        self.carregar(&[], false);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (_, inicial) = cx.background_executor().spawn(async move { nucleo::conversa::LeitorDeConversa::abrir(caminho) }).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                c.carregar(&inicial.entries, inicial.truncated);
                cx.notify();
            });
        })
        .detach();
    }

    /// Para de acompanhar (a janela fechou).
    pub fn parar(&mut self) {
        self.seguindo = false;
        self.geracao += 1;
        self.menu = None;
    }

    /// O agente, a sala, a sessão deste app (nativa ou no terminal), o estado vivo dela e o lugar, lidos do escritório.
    fn sincronizar(&mut self, cx: &mut Context<Self>) {
        let (Some(esc), Some(id)) = (self.escritorio.clone(), self.agente_id.clone()) else { return };
        let e = esc.read(cx);
        let snap = &e.snapshot;
        let agente = snap.agents.iter().find(|a| a.id == id).cloned();
        let sala_info = agente.as_ref().and_then(|a| snap.rooms.iter().find(|r| r.id == a.room_id));
        let sala = sala_info.map(|r| r.name.clone()).unwrap_or_default();
        let pty = snap.ptys.iter().find(|p| p.agent_id == id && !p.shell && p.exited_at.is_none()).cloned();
        let lugar = agente.as_ref().map(|a| (a.cwd.clone().or_else(|| sala_info.map(|r| r.path.clone())), Some(a.account.clone())));
        let estado = pty.as_ref().and_then(|p| e.nativos.get(&p.id).cloned());
        let abas = agente.as_ref().map(|a| abas_da_sala(a, &snap.agents, &snap.ptys)).unwrap_or_default();
        let (agentes, agora, sessoes) = (snap.agents.clone(), e.agora, e.sessoes());
        self.abas = abas;
        self.atualizar_agente(agente, sala, agentes, agora);
        self.ligar_nativo(pty, estado, sessoes);
        if let Some((cwd, conta)) = lugar {
            self.definir_lugar(cwd, conta);
        }
    }

    /// Leva a janela até outro agente: na principal, pela seleção de lá; numa janela separada, aqui mesmo.
    fn abrir_agente(&mut self, id: String, cx: &mut Context<Self>) {
        match self.ao_abrir_agente.clone() {
            // depois deste update: a principal mexe nesta mesma janela
            Some(f) if self.fora.is_none() => cx.defer(move |cx| f(id, cx)),
            _ => self.seguir(id, cx),
        }
    }

    /// Uma ação de sessão sobre este agente (Bifurcar, Assumir, Encerrar, Continuar), numa thread de fundo; as que abrem
    /// uma sessão nova levam a janela até ela.
    fn acao_do_agente(&mut self, qual: &'static str, cx: &mut Context<Self>) {
        let (Some(s), Some(a)) = (self.sessoes.clone(), self.agente.clone()) else {
            self.msg = Some(("As sessões só abrem com o app lendo o ~/.claude (sem os modos de desenvolvimento).".into(), true));
            cx.notify();
            return;
        };
        // Assumir e Encerrar pedem um segundo clique
        if matches!(qual, "assumir" | "encerrar") {
            let ok = self.confirmar.is_some_and(|(q, ate)| q == qual && std::time::Instant::now() < ate);
            if !ok {
                self.confirmar = Some((qual, std::time::Instant::now() + std::time::Duration::from_secs(3)));
                cx.notify();
                return;
            }
        }
        self.confirmar = None;
        self.msg = Some((
            match qual {
                "bifurcar" => "Bifurcando…",
                "assumir" => "Assumindo…",
                "encerrar" => "Encerrando…",
                _ => "Continuando…",
            }
            .into(),
            false,
        ));
        cx.notify();
        let id = a.id.clone();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let a = sessoes::Abrir::default();
                    match qual {
                        "bifurcar" => s.bifurcar(&id, a).map(Some),
                        "assumir" => s.assumir(&id, a).map(Some),
                        "encerrar" => s.encerrar_agente(&id).map(|_| None),
                        _ => s.retomar(&id, a).map(Some),
                    }
                })
                .await;
            let nova = match &r {
                Ok(Some(p)) => Some(p.agent_id.clone()),
                _ => None,
            };
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                c.msg = match r {
                    Ok(_) => None,
                    Err(e) => Some((format!("Não deu: {}", e.mensagem), true)),
                };
                // a sessão nova (bifurcada, assumida ou retomada) passa a ser a conversa mostrada
                if let Some(agente) = nova {
                    c.abrir_agente(agente, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// O Claude no modo terminal (pty que não é nativo): a vista do terminal de verdade, criada uma vez por pty.
    fn terminal_do_rodape(&mut self, cx: &mut Context<Self>) -> Option<Entity<TerminalView>> {
        let p = self.pty.as_ref().filter(|p| !p.nativo && !p.shell && p.exited_at.is_none())?.clone();
        let s = self.sessoes.clone()?;
        if self.term_rodape.as_ref().is_none_or(|(id, _)| *id != p.id) {
            let vista = crate::terminal_ui::abrir(s, p.id.clone(), Some(p.cwd.clone()).filter(|c| !c.is_empty()).or_else(|| self.cwd.clone()), cx);
            let so_viva = self.filtro != Filtro::Tudo;
            vista.update(cx, |v, cx| v.so_parte_viva(so_viva, cx));
            self._sub_viva = Some(cx.subscribe(&vista, |this, vista, ev: &terminal::EventoTerminal, cx| {
                if let terminal::EventoTerminal::ParteViva(_) = ev {
                    let r = vista.read(cx).resposta_ao_vivo().map(String::from);
                    if r != this.resposta_viva {
                        this.resposta_viva = r;
                        this.refiltrar();
                    }
                    cx.notify();
                }
            }));
            self.term_rodape = Some((p.id.clone(), vista));
        }
        self.term_rodape.as_ref().map(|(_, v)| v.clone())
    }

    /// A tela do Claude (um terminal daqui, vivo) está à vista no lugar da conversa lida?
    fn claude_na_tela(&self) -> bool {
        !self.na_aba_shell && self.term_rodape.is_some() && self.pty.as_ref().is_some_and(|p| !p.nativo && !p.shell && p.exited_at.is_none())
    }

    /// Com um filtro ligado, a tela do Claude mostra só a parte viva (a caixa de digitar e o que vem com ela) e a
    /// conversa filtrada, lida do transcript, aparece em cima dela; em "Tudo", a tela inteira do Claude.
    fn aplicar_filtro_no_claude(&mut self, cx: &mut Context<Self>) {
        let so_viva = self.filtro != Filtro::Tudo;
        if let Some((_, v)) = &self.term_rodape {
            v.update(cx, |v, cx| v.so_parte_viva(so_viva, cx));
        }
    }

    /// Põe o foco na tela do Claude (as teclas vão para ele).
    pub fn focar_claude(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.terminal_do_rodape(cx) {
            v.update(cx, |v, cx| v.focar(window, cx));
        }
    }

    /// Algum terminal desta janela está com o foco (as teclas são dele, não dos atalhos do app)?
    pub fn terminal_em_foco(&self, window: &Window, cx: &App) -> bool {
        use gpui::Focusable;
        [&self.term_rodape, &self.shell].into_iter().flatten().any(|(_, v)| v.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Botão Terminal: o shell do sistema na pasta do agente, numa aba ao lado da conversa.
    fn abrir_shell(&mut self, cx: &mut Context<Self>) {
        if self.shell.is_some() {
            self.na_aba_shell = true;
            cx.notify();
            return;
        }
        let (Some(s), Some(cwd)) = (self.sessoes.clone(), self.cwd.clone()) else {
            self.erro = Some("O terminal só abre com o app lendo o ~/.claude (sem os modos de desenvolvimento).".into());
            cx.notify();
            return;
        };
        let conta = self.conta.clone();
        cx.spawn(async move |this, cx| {
            let s2 = s.clone();
            let r = cx.background_executor().spawn(async move { s2.criar_shell(&cwd, conta.as_deref(), None, None) }).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                match r {
                    Ok(p) => {
                        let vista = crate::terminal_ui::abrir(s, p.id.clone(), Some(p.cwd.clone()), cx);
                        c.shell = Some((p.id, vista));
                        c.na_aba_shell = true;
                    }
                    Err(e) => c.erro = Some(e.mensagem),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Fecha o terminal comum (o processo e a aba).
    fn fechar_shell(&mut self, cx: &mut Context<Self>) {
        if let (Some((id, _)), Some(s)) = (self.shell.take(), self.sessoes.clone()) {
            cx.background_executor().spawn(async move { let _ = s.fechar(&id); }).detach();
        }
        self.na_aba_shell = false;
        cx.notify();
    }

    /// A sessão nativa deste agente (se houver) e o estado vivo dela.
    pub fn ligar_nativo(&mut self, pty: Option<PtyInfo>, estado: Option<NativoEstado>, sessoes: Option<sessoes::Sessoes>) {
        self.pty = pty;
        self.estado = estado;
        self.sessoes = sessoes;
        // a resposta ao vivo entra e sai do fim da lista
        let tem = self.ao_vivo().is_some();
        if tem != self.com_ao_vivo {
            self.com_ao_vivo = tem;
            self.lista.reset(self.visiveis.len() + usize::from(tem));
        } else if tem {
            let n = self.visiveis.len();
            self.lista.remeasure_items(n..n + 1);
        }
    }

    /// A resposta chegando, enquanto a conversa ainda não mostra o bloco com o mesmo uuid.
    fn ao_vivo(&self) -> Option<String> {
        let v = self.estado.as_ref()?.ao_vivo.as_ref()?;
        if v.texto.trim().is_empty() {
            return None;
        }
        if let Some(u) = &v.uuid {
            let k = format!("assistant:{u}:0");
            if self.log.itens.iter().any(|i| i.key() == k) {
                return None;
            }
        }
        Some(v.texto.clone())
    }

    pub fn definir_lugar(&mut self, cwd: Option<String>, conta: Option<String>) {
        self.cwd = cwd;
        self.conta = conta;
    }

    fn nativa(&self) -> Option<(String, sessoes::Sessoes)> {
        let p = self.pty.as_ref().filter(|p| p.nativo && p.exited_at.is_none())?;
        Some((p.id.clone(), self.sessoes.clone()?))
    }

    fn enviar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, s)) = self.nativa() else { return };
        let Some(caixa) = self.caixa.clone() else { return };
        let texto = caixa.read(cx).value().to_string();
        if texto.trim().is_empty() && self.anexos.is_empty() {
            return;
        }
        let imagens: Vec<sessoes::Imagem> = std::mem::take(&mut self.anexos).into_iter().map(|(i, _)| i).collect();
        self.sug = None;
        caixa.update(cx, |c, cx| c.set_value("", window, cx));
        self.historico.push(texto.clone());
        if self.historico.len() > 100 {
            self.historico.remove(0);
        }
        self.pos_historico = None;
        self.erro = None;
        let fraca = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let r = cx.background_executor().spawn(async move { s.nativo_enviar(&id, &texto, imagens) }).await;
            if let Err(e) = r {
                let _ = fraca.update(cx, |this: &mut Conversa, cx| {
                    this.erro = Some(e.mensagem.clone());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Relê o gatilho na posição do cursor e monta as sugestões ("/" comandos da sessão, "@" arquivos da pasta).
    fn atualizar_sugestoes(&mut self, cx: &mut Context<Self>) {
        let Some(caixa) = self.caixa.clone() else { return };
        let st = caixa.read(cx);
        let r = st.selected_range();
        let texto = st.value().to_string();
        let g = if r.start == r.end { gatilho(&texto, r.end) } else { None };
        let Some((comando, inicio, fim, termo)) = g else {
            self.sug = None;
            return;
        };
        let itens: Vec<(String, String, Option<String>)> = if comando {
            let cmds = self.estado.as_ref().map(|e| e.comandos.clone()).unwrap_or_default();
            filtrar_comandos(&cmds, &termo)
                .into_iter()
                .map(|c| {
                    let det = match &c.argument_hint {
                        Some(h) if !h.is_empty() => format!("{h} · {}", c.description),
                        _ => c.description.clone(),
                    };
                    (format!("/{}", c.name), format!("/{}", c.name), (!det.is_empty()).then_some(det))
                })
                .collect()
        } else {
            let Some(cwd) = self.cwd.clone() else {
                self.sug = None;
                return;
            };
            let velho = self.arquivos_sessao.as_ref().is_none_or(|(p, em, _)| *p != cwd || em.elapsed().as_millis() as u64 > ARQUIVOS_MS);
            if velho && !self.lendo_arquivos {
                self.lendo_arquivos = true;
                let c2 = cwd.clone();
                cx.spawn(async move |this, cx| {
                    let (lista, _) = cx.background_executor().spawn(async move { crate::ide::git::arquivos(std::path::Path::new(&c2)) }).await;
                    let _ = this.update(cx, |c: &mut Conversa, cx| {
                        c.lendo_arquivos = false;
                        c.arquivos_sessao = Some((cwd, std::time::Instant::now(), Rc::new(lista)));
                        c.atualizar_sugestoes(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            let Some((_, _, lista)) = self.arquivos_sessao.clone() else {
                self.sug = None;
                return;
            };
            filtrar_arquivos(&lista, &termo).into_iter().map(|f| (crate::ide::texto_da_mencao(&f, None), f, None)).collect()
        };
        if itens.is_empty() {
            self.sug = None;
            return;
        }
        let i = self.sug.as_ref().filter(|a| a.comando == comando && a.inicio == inicio).map(|a| a.i.min(itens.len() - 1)).unwrap_or(0);
        self.sug = Some(Sugestoes { comando, inicio, fim, itens, i });
    }

    fn escolher_sugestao(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(caixa)) = (self.sug.take(), self.caixa.clone()) else { return };
        let Some((valor, _, _)) = s.itens.get(i) else { return };
        let texto = caixa.read(cx).value().to_string();
        let (novo, cursor) = aplicar_sugestao(&texto, s.inicio, s.fim.min(texto.len()), valor);
        let antes = &novo[..cursor.min(novo.len())];
        let linha = antes.matches('\n').count() as u32;
        let coluna = antes.rsplit('\n').next().unwrap_or("").chars().count() as u32;
        caixa.update(cx, |c, cx| {
            c.set_value(novo, window, cx);
            c.set_cursor_position(gpui_kit::component::input::Position::new(linha, coluna), window, cx);
        });
        self.sug = None;
        cx.notify();
    }

    /// As teclas especiais da caixa: as sugestões abertas pegam ↑ ↓ Enter Tab e Esc; Ctrl+V com imagem anexa; Esc com
    /// ele trabalhando interrompe; Shift+Tab troca o modo; ↑/↓ no começo e no fim percorrem o que você mandou.
    /// `true` = tratada (a caixa não recebe).
    fn tecla_da_caixa(&mut self, k: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        if let Some(sg) = self.sug.as_mut() {
            let n = sg.itens.len();
            match k.key.as_str() {
                "up" if !m.shift => {
                    sg.i = (sg.i + n - 1) % n;
                    cx.notify();
                    return true;
                }
                "down" if !m.shift => {
                    sg.i = (sg.i + 1) % n;
                    cx.notify();
                    return true;
                }
                "enter" | "tab" if !m.shift && !m.control => {
                    let i = sg.i;
                    self.escolher_sugestao(i, window, cx);
                    return true;
                }
                "escape" => {
                    self.sug = None;
                    cx.notify();
                    return true;
                }
                _ => {}
            }
        }
        if m.control && !m.shift && !m.alt && k.key == "v" {
            return self.colar_imagem(cx);
        }
        if k.key == "escape" && !m.control && self.estado.as_ref().is_some_and(|e| e.ocupado) {
            self.acao(cx, |s, id| s.interromper(id));
            return true;
        }
        if k.key == "tab" && m.shift && !m.control {
            let prox = crate::nativo_ui::proximo_modo(self.estado.as_ref().map(|e| e.modo.as_str()).unwrap_or("default")).to_string();
            self.acao(cx, move |s, id| s.mudar_modo(id, &prox));
            return true;
        }
        if (k.key == "up" || k.key == "down") && !m.shift && !m.alt && !m.control {
            return self.percorrer_historico(k.key == "up", window, cx);
        }
        false
    }

    /// Anexa imagens (coladas ou soltas): no máximo 8, até 7,5 MB cada.
    fn anexar(&mut self, imagens: Vec<(String, Vec<u8>)>, cx: &mut Context<Self>) {
        use base64::Engine;
        for (tipo, bytes) in imagens {
            if self.anexos.len() >= ANEXOS_MAX {
                self.erro = Some(format!("No máximo {ANEXOS_MAX} imagens por mensagem."));
                break;
            }
            if bytes.len() > IMAGEM_MAX {
                self.erro = Some("Imagem grande demais (até 7 MB).".into());
                continue;
            }
            let formato = match tipo.as_str() {
                "image/jpeg" => gpui::ImageFormat::Jpeg,
                "image/gif" => gpui::ImageFormat::Gif,
                "image/webp" => gpui::ImageFormat::Webp,
                _ => gpui::ImageFormat::Png,
            };
            let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
            self.anexos.push((sessoes::Imagem { media_type: tipo, data }, std::sync::Arc::new(gpui::Image::from_bytes(formato, bytes))));
        }
        cx.notify();
    }

    /// Ctrl+V com imagem na área de transferência: anexa (o texto continua indo para a caixa). `true` se anexou.
    fn colar_imagem(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else { return false };
        let imagens: Vec<(String, Vec<u8>)> = item
            .entries()
            .iter()
            .filter_map(|e| match e {
                gpui::ClipboardEntry::Image(i) => {
                    let tipo = match i.format {
                        gpui::ImageFormat::Png => "image/png",
                        gpui::ImageFormat::Jpeg => "image/jpeg",
                        gpui::ImageFormat::Gif => "image/gif",
                        gpui::ImageFormat::Webp => "image/webp",
                        _ => return None,
                    };
                    Some((tipo.to_string(), i.bytes.clone()))
                }
                _ => None,
            })
            .collect();
        if imagens.is_empty() {
            return false;
        }
        self.anexar(imagens, cx);
        true
    }

    /// Arquivos soltos na conversa: imagens viram anexos; o resto, @caminho (relativo à pasta da sessão).
    fn soltar(&mut self, caminhos: &[std::path::PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        // um terminal à vista (o Claude ou o comum): os caminhos vão colados nele, como no foot (o Claude Code vê o
        // caminho de uma imagem e a anexa sozinho)
        let alvo = if self.na_aba_shell { self.shell.as_ref().map(|(_, v)| v.clone()) } else { self.terminal_do_rodape(cx) };
        if let Some(v) = alvo {
            let texto = caminhos.iter().map(|p| citar_caminho(&p.to_string_lossy())).collect::<Vec<_>>().join(" ");
            v.update(cx, |v, cx| {
                v.colar(&format!("{texto} "), cx);
                v.focar(window, cx);
            });
            return;
        }
        let mut imagens = Vec::new();
        let mut mencoes = Vec::new();
        for p in caminhos {
            match tipo_de_imagem(p) {
                Some(t) => {
                    if let Ok(b) = std::fs::read(p) {
                        imagens.push((t.to_string(), b));
                    }
                }
                None => {
                    let rel = self.cwd.as_ref().and_then(|c| p.strip_prefix(c).ok()).map(|r| r.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string());
                    mencoes.push(crate::ide::texto_da_mencao(&rel, None));
                }
            }
        }
        if !imagens.is_empty() {
            self.anexar(imagens, cx);
        }
        if !mencoes.is_empty() {
            if let Some(caixa) = self.caixa.clone() {
                let texto = format!("{} ", mencoes.join(" "));
                caixa.update(cx, |c, cx| {
                    c.insert(&texto, window, cx);
                    c.focus(window, cx);
                });
            }
        }
    }

    fn acao(&self, cx: &mut Context<Self>, f: impl FnOnce(&sessoes::Sessoes, &str) -> Result<(), sessoes::Erro> + Send + 'static) {
        let Some((id, s)) = self.nativa() else { return };
        cx.background_executor().spawn(async move { let _ = f(&s, &id); }).detach();
    }

    fn escolher(&mut self, pedido: String, escolha: crate::nativo_ui::Escolha, cx: &mut Context<Self>) {
        if let crate::nativo_ui::Escolha::Marcar { pergunta, opcao } = escolha {
            if self.marcadas.0 != pedido {
                self.marcadas = (pedido, HashMap::new());
            }
            self.marcadas.1.insert(pergunta, opcao);
            cx.notify();
            return;
        }
        let Some((id, s)) = self.nativa() else { return };
        cx.background_executor()
            .spawn(async move {
                use crate::nativo_ui::Escolha;
                match escolha {
                    Escolha::Aprovar(sug) => {
                        s.responder(&pedido, sessoes::Decisao::Aprovar { sugestao: sug });
                    }
                    Escolha::Recusar => {
                        s.responder(&pedido, sessoes::Decisao::Recusar { motivo: None, interromper: false });
                    }
                    Escolha::Responder(r) => {
                        s.responder(&pedido, sessoes::Decisao::Responder(r));
                    }
                    Escolha::Marcar { .. } => {}
                    Escolha::AprovarPlano(modo) => {
                        s.responder(&pedido, sessoes::Decisao::Aprovar { sugestao: None });
                        let _ = s.mudar_modo(&id, &modo);
                    }
                }
            })
            .detach();
    }

    /// ↑ no começo da caixa (ou ↓ no fim) percorre o que você mandou.
    fn percorrer_historico(&mut self, para_cima: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(caixa) = self.caixa.clone() else { return false };
        let (texto, cursor) = {
            let c = caixa.read(cx);
            (c.value().to_string(), c.cursor())
        };
        if self.historico.is_empty() || (para_cima && texto[..cursor.min(texto.len())].contains('\n')) || (!para_cima && texto[cursor.min(texto.len())..].contains('\n')) {
            return false;
        }
        let n = self.historico.len();
        let novo = match (self.pos_historico, para_cima) {
            (None, true) => Some(n - 1),
            (Some(0), true) => Some(0),
            (Some(i), true) => Some(i - 1),
            (Some(i), false) if i + 1 < n => Some(i + 1),
            (_, false) => None,
        };
        self.pos_historico = novo;
        let valor = novo.map(|i| self.historico[i].clone()).unwrap_or_default();
        caixa.update(cx, |c, cx| c.set_value(valor, window, cx));
        true
    }

    /// Troca a conversa mostrada (o `init` do app original).
    pub fn carregar(&mut self, entradas: &[TerminalEntry], truncado: bool) {
        self.log = Log::default();
        self.log.push(entradas);
        self.truncado = truncado;
        self.abertos.clear();
        self.refiltrar();
    }

    /// Entradas novas no fim (o `append`).
    pub fn acrescentar(&mut self, entradas: &[TerminalEntry]) {
        self.log.push(entradas);
        self.refiltrar();
    }

    pub fn atualizar_agente(&mut self, a: Option<AgentInfo>, sala: String, agentes: Vec<AgentInfo>, agora: i64) {
        self.agente = a;
        self.sala = sala;
        self.agentes = agentes;
        self.agora = agora;
    }

    fn refiltrar(&mut self) {
        let fica = match self.filtro {
            Filtro::Prompts => final_answer_keys(&self.log.itens),
            Filtro::SemFerramentas => thinking_keys(&self.log.itens),
            Filtro::Tudo => HashSet::new(),
        };
        let mut v: Vec<Item> = self.log.itens.iter().filter(|it| item_visivel(it, self.filtro, &fica) && !pensamento_vazio(it)).cloned().collect();
        if let Some(r) = self.resposta_viva.as_deref().filter(|_| self.filtro != Filtro::Tudo) {
            if let Some(i) = resposta_repetida(&v, r) {
                v.remove(i);
            }
        }
        let n = v.len();
        self.visiveis = Rc::new(v);
        self.com_ao_vivo = self.ao_vivo().is_some();
        self.lista.reset(n + usize::from(self.com_ao_vivo));
    }

    fn barra(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let hist = self.sessao_historico.clone();
        let nome = match &hist {
            Some(h) => h.titulo.clone(),
            None => self.agente.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
        };
        // as ações valem para o agente principal do Claude; Assumir só quando a sessão não roda aqui
        let principal_claude = self.agente.as_ref().is_some_and(|a| a.kind == nucleo::tipos::AgentKind::Main && a.provider != Some(nucleo::tipos::Provider::Codex));
        let parado = self.agente.as_ref().is_some_and(|a| a.status == AgentStatus::Offline);
        let daqui = self.pty.is_some();
        let confirma = self.confirmar.filter(|(_, ate)| std::time::Instant::now() < *ate).map(|(q, _)| q);
        let botao = |id: &'static str, rotulo: &'static str| {
            div()
                .id(id)
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(t.el_fundo)
                .hover(|d| d.bg(t.el_hover))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.texto)
                .child(rotulo)
        };
        let icone_btn = |id: &'static str, nome: &'static str| {
            div()
                .id(id)
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .hover(|d| d.bg(t.hover))
                .child(svg().path(SharedString::from(format!("icons/{nome}.svg"))).size(px(14.)).text_color(t.fraco))
        };
        // as abas: os terminais da sala e o terminal comum (com um só terminal e sem o comum, só o nome)
        let com_abas = hist.is_none() && (self.abas.len() >= 2 || self.shell.is_some());
        let abas = com_abas.then(|| {
            let atual = self.agente_id.clone();
            let no_shell = self.na_aba_shell;
            let cor_status = |s: AgentStatus| match s {
                AgentStatus::Working => t.st_trabalhando,
                AgentStatus::Waiting => t.st_esperando,
                AgentStatus::Shell => t.st_shell,
                AgentStatus::Done => t.st_pronto,
                _ => t.st_ocioso,
            };
            let aba = |id: SharedString, ativa: bool| {
                div()
                    .id(id)
                    .flex()
                    .flex_shrink(1.)
                    .min_w(px(48.))
                    .max_w(px(220.))
                    .h(px(24.))
                    .px(px(8.))
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(5.))
                    .text_size(px(12.5))
                    .font_weight(if ativa { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if ativa { if t.escuro { cor("#f3f6fc").unwrap_or(t.texto) } else { t.texto } } else { t.apagado })
                    .when(ativa, |d| d.bg(t.selecionado))
                    .when(!ativa, |d| d.hover(|d| d.bg(t.hover).text_color(t.texto)))
                    // a aba não arrasta a janela nem a maximiza no clique duplo
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            };
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .min_w_0()
                .flex_shrink(1.)
                .overflow_hidden()
                .children(self.abas.iter().map(|a| {
                    let ativa = !no_shell && atual.as_deref() == Some(a.id.as_str());
                    let id = a.id.clone();
                    aba(SharedString::from(format!("aba:{}", a.id)), ativa)
                        .tooltip(crate::dica::dica(a.nome.clone()))
                        .child(div().flex_none().size(px(6.)).rounded_full().bg(cor_status(a.status)))
                        .child(div().min_w_0().truncate().child(a.nome.clone()))
                        // o número fica fora do corte do nome, para as abas iguais se distinguirem
                        .when_some(a.numero, |d, n| d.child(div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(n.to_string())))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.na_aba_shell = false;
                            if this.agente_id.as_deref() == Some(id.as_str()) {
                                if this.claude_na_tela() {
                                    this.focar_claude(window, cx);
                                }
                                cx.notify();
                            } else {
                                this.abrir_agente(id.clone(), cx);
                            }
                        }))
                }))
                .when(self.shell.is_some(), |d| {
                    d.child(
                        aba("aba-shell".into(), no_shell)
                            .flex_none()
                            .child("›_ Terminal")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.na_aba_shell = true;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .id("fechar-shell")
                                    .px(px(3.))
                                    .rounded(px(3.))
                                    .hover(|d| d.bg(t.el_hover))
                                    .child("×")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.fechar_shell(cx);
                                    })),
                            ),
                    )
                })
        });
        // a alça: o ícone, "terminal" e o nome ou as abas (os botões à direita não arrastam)
        let fora = self.fora;
        let max = self.max;
        let alca = div()
            .id("alca")
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(8.))
            .when(fora.is_none() && !max, |d| d.cursor(gpui::CursorStyle::OpenHand))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    if this.fora.is_some() {
                        // janela do sistema: quem move é o compositor
                        window.start_window_move();
                        return;
                    }
                    if e.click_count == 2 {
                        // clique duplo: tira da tela toda ou devolve ao lugar (e esquece a posição guardada)
                        if this.max {
                            this.max = false;
                        } else {
                            this.solta = None;
                        }
                        this.pegada = None;
                        if let Some(f) = this.ao_mudar_caixa.clone() {
                            cx.defer(move |cx| f(cx));
                        }
                        cx.notify();
                    } else if !this.max {
                        this.pegada = Some(Pegada { mouse: e.position, caixa: this.caixa_atual, borda: None });
                    }
                }),
            )
            .when(fora.is_none() && !max, |d| d.on_drag(Arrasto, |_, _, _, cx| cx.new(|_| Nada)))
            .child(svg().path("icons/square-terminal.svg").size(px(16.)).text_color(t.destaque))
            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(if hist.is_some() { "histórico" } else { "terminal" }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(10.))
                    .border_l_1()
                    .border_color(t.linha)
                    .min_w_0()
                    .flex_1()
                    .when(abas.is_none(), |d| d.child(div().min_w_0().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(if t.escuro { cor("#f3f6fc").unwrap_or(t.texto) } else { t.texto }).child(nome)))
                    .children(abas)
                    .when(hist.is_none() && !self.sala.is_empty(), |d| d.child(div().flex_none().text_size(px(12.)).text_color(t.apagado).child(format!("sala {}", self.sala))))
                    .when_some(hist.clone(), |d, h| {
                        let quando = chrono::DateTime::from_timestamp_millis(h.inicio).map(|x| x.with_timezone(&chrono::Local).format("%d/%m, %H:%M").to_string()).unwrap_or_default();
                        d.child(div().flex_none().text_size(px(12.)).text_color(t.apagado).child(format!("{} · {quando}", h.projeto)))
                    }),
            );
        let outros = esperando_voce(&self.agentes, self.agente_id.as_deref());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(34.))
            .pl(px(12.))
            .pr(px(4.))
            .border_b_1()
            .border_color(t.linha)
            .child(alca)
            .when(!self.claude_na_tela(), |d| d.child(icone_btn("buscar", "search").tooltip(crate::dica::dica("Buscar na conversa (Ctrl+F)")).on_click(cx.listener(|this, _, window, cx| {
                if this.busca_aberta {
                    this.fechar_busca(cx);
                } else {
                    this.abrir_busca(window, cx);
                }
            }))))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .children(self.msg.clone().map(|(m, erro)| div().max_w(px(220.)).truncate().text_size(px(12.)).text_color(if erro { t.erro } else { t.apagado }).child(m)))
                    .child(botao("terminal", "Terminal").on_click(cx.listener(|this, _, _, cx| this.abrir_shell(cx))))
                    .when(principal_claude, |d| d.child(botao("bifurcar", "Bifurcar").on_click(cx.listener(|this, _, _, cx| this.acao_do_agente("bifurcar", cx)))))
                    .when(principal_claude && parado, |d| d.child(botao("continuar", "Continuar conversa").on_click(cx.listener(|this, _, _, cx| this.acao_do_agente("continuar", cx)))))
                    .when(principal_claude && !parado && !daqui, |d| {
                        d.child(botao("assumir", if confirma == Some("assumir") { "Confirmar?" } else { "Assumir daqui" }).on_click(cx.listener(|this, _, _, cx| this.acao_do_agente("assumir", cx))))
                    })
                    .when(principal_claude && !parado, |d| {
                        d.child(botao("encerrar", if confirma == Some("encerrar") { "Confirmar?" } else { "Encerrar" }).on_click(cx.listener(|this, _, _, cx| this.acao_do_agente("encerrar", cx))))
                    }),
            )
            // o sino: outro terminal precisa de você (o número quando são vários)
            .when(!outros.is_empty(), |d| {
                let n = outros.len();
                d.child(
                    div()
                        .id("sino")
                        .tooltip(crate::dica::dica("Outro terminal precisa de você"))
                        .relative()
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .hover(|d| d.bg(gpui::Hsla { a: 0.15, ..t.st_esperando }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let lista = esperando_voce(&this.agentes, this.agente_id.as_deref());
                            if lista.len() == 1 {
                                this.abrir_agente(lista[0].id.clone(), cx);
                            } else {
                                this.menu = if this.menu == Some("sino") { None } else { Some("sino") };
                            }
                            cx.notify();
                        }))
                        .child(
                            svg()
                                .path("icons/bell-ring.svg")
                                .size(px(14.))
                                .text_color(t.st_esperando)
                                .with_animation("sino-pisca", gpui::Animation::new(std::time::Duration::from_millis(1400)).repeat(), |d, delta| {
                                    let x = (delta * std::f32::consts::TAU).cos() * 0.5 + 0.5;
                                    d.opacity(0.35 + 0.65 * x)
                                }),
                        )
                        .when(n > 1, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(-2.))
                                    .right(px(-3.))
                                    .min_w(px(13.))
                                    .h(px(13.))
                                    .px(px(3.))
                                    .rounded(px(7.))
                                    .bg(t.st_esperando)
                                    .text_color(gpui::rgb(0x111111))
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .line_height(px(13.))
                                    .flex()
                                    .justify_center()
                                    .child(n.to_string()),
                            )
                        }),
                )
            })
            .when(fora.is_none(), |d| {
                d.child(icone_btn("maximizar", if max { "minimize-2" } else { "maximize-2" }).tooltip(crate::dica::dica(if max { "Voltar ao tamanho" } else { "Maximizar" })).on_click(cx.listener(|this, _, window, cx| {
                    this.max = !this.max;
                    this.pegada = None;
                    // o teclado continua com o Claude
                    if !this.na_aba_shell {
                        this.focar_claude(window, cx);
                    }
                    cx.notify();
                })))
            })
            .when(self.ao_outra_janela.is_some() && self.agente_id.is_some(), |d| {
                d.child(icone_btn("outra-janela", "app-window").tooltip(crate::dica::dica("Abrir em outra janela")).on_click(cx.listener(|this, _, _, cx| {
                    if let (Some(f), Some(id)) = (this.ao_outra_janela.clone(), this.agente_id.clone()) {
                        cx.defer(move |cx| f(id, cx));
                    }
                })))
            })
            .when(fora != Some(Fora::Extra) && self.ao_separar.is_some(), |d| {
                let icone = if fora == Some(Fora::Separada) { "square-arrow-down-left" } else { "square-arrow-out-up-right" };
                d.child(icone_btn("separar", icone).tooltip(crate::dica::dica(if fora == Some(Fora::Separada) { "Voltar para dentro do Escritório" } else { "Levar para uma janela separada" })).on_click(cx.listener(|this, _, window, cx| {
                    if let Some(f) = this.ao_separar.clone() {
                        f(this.agente_id.clone(), window, cx);
                    }
                })))
            })
            .child(icone_btn("fechar", "x").tooltip(crate::dica::dica("Fechar (a sessão continua)")).on_click(cx.listener(|this, _, window, cx| {
                if let Some(f) = &this.ao_fechar {
                    f(window, cx);
                }
            })))
    }

    /// O menu do sino com mais de um terminal esperando: "Fulano — motivo".
    fn menu_sino(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.menu != Some("sino") {
            return None;
        }
        let lista = esperando_voce(&self.agentes, self.agente_id.as_deref());
        if lista.len() < 2 {
            return None;
        }
        Some(
            div()
                .id("menu-sino")
                .absolute()
                .top(px(34.))
                .right(px(60.))
                .w(px(260.))
                .p(px(4.))
                .flex()
                .flex_col()
                .rounded(px(6.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.elevado)
                .shadow_lg()
                .text_size(px(12.5))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                }))
                .children(lista.into_iter().map(|a| {
                    let id = a.id.clone();
                    div()
                        .id(SharedString::from(format!("sino:{}", a.id)))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(4.))
                        .truncate()
                        .hover(|d| d.bg(t.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            this.abrir_agente(id.clone(), cx);
                            cx.notify();
                        }))
                        .child(format!("{} — {}", a.name, modelo::motivo_da_espera(a.permission.as_ref(), a.waiting_for.as_deref(), a.activity.as_ref().map(|x| x.text.as_str()))))
                }))
                .into_any_element(),
        )
    }

    fn ferramentas(&self, t: &Tema, com_claude: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = com_claude;
        let com_filtros = !self.na_aba_shell;
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(39.))
            .pl(px(12.))
            .pr(px(10.))
            .bg(t.tinta(0.016))
            .border_b_1()
            .border_color(t.linha)
            .when(!com_filtros, |d| d.child(div().text_size(px(11.5)).text_color(t.apagado).child("Terminal do sistema na pasta do agente")))
            .when(com_filtros, |d| d.child(
                div().flex().p(px(2.)).gap(px(2.)).rounded(px(6.)).border_1().border_color(t.linha).children(FILTROS.iter().map(|(f, rotulo, _dica)| {
                    let ativo = *f == self.filtro;
                    let f = *f;
                    div()
                        .id(SharedString::from(format!("filtro:{rotulo}")))
                        .h(px(22.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .text_size(px(11.5))
                        .font_weight(if ativo { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                        .text_color(if ativo { t.texto } else { t.apagado })
                        .when(ativo, |d| d.bg(t.selecionado))
                        .when(!ativo, |d| d.hover(|d| d.bg(t.hover)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.filtro = f;
                            this.refiltrar();
                            this.aplicar_filtro_no_claude(cx);
                            // o teclado continua com o Claude
                            if this.claude_na_tela() {
                                this.focar_claude(window, cx);
                            }
                            // outra lista: a busca aberta recomeça nela
                            if this.busca_aberta {
                                let termo = this.busca.as_ref().map(|b| b.read(cx).value().to_string()).unwrap_or_default();
                                this.rebuscar(&termo);
                            }
                            cx.notify();
                        }))
                        .child(*rotulo)
                })),
            ))
    }

    /// O rodapé da conversa nativa: o pedido, o erro, a fila, a caixa de mensagem e a barra (modo, modelo, contexto).
    fn pe_nativo(&mut self, t: &Tema, c: &CoresTerm, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use crate::nativo_ui as nu;
        if self.caixa.is_none() {
            let caixa = cx.new(|cx| TextareaState::new(window, cx).submit_on_enter(true).auto_grow(1, 8).placeholder("Escreva para o Claude…"));
            self._sub_caixa = Some(cx.subscribe_in(&caixa, window, |this: &mut Conversa, caixa, ev: &InputEvent, window, cx| {
                if let InputEvent::Change = ev {
                    this.atualizar_sugestoes(cx);
                    cx.notify();
                }
                if let InputEvent::PressEnter { shift: false, secondary: false } = ev {
                    // Enter no meio de um ditado (voxtype): quebra a linha; quem manda é o seu Enter
                    if this.rajada.enter_do_ditado(crate::escritorio::agora_ms()) {
                        caixa.update(cx, |c, cx| c.insert("\n", window, cx));
                        return;
                    }
                    this.enviar(window, cx);
                }
            }));
            // as teclas que a caixa tem como atalho (Tab, Enter, setas, Esc) chegam aqui antes dela
            let fraca = cx.entity().downgrade();
            let foco_caixa = gpui::Focusable::focus_handle(caixa.read(cx), cx);
            self._interceptor = Some(cx.intercept_keystrokes(move |ev, window, cx| {
                if !foco_caixa.is_focused(window) {
                    return;
                }
                let _ = fraca.update(cx, |this: &mut Conversa, cx| {
                    if this.tecla_da_caixa(&ev.keystroke, window, cx) {
                        cx.stop_propagation();
                    }
                });
            }));
            self.caixa = Some(caixa);
        }
        let caixa = self.caixa.clone().expect("criada acima");
        if let Some(texto) = self.colar_pendente.take() {
            caixa.update(cx, |c, cx| {
                c.insert(&texto, window, cx);
                c.focus(window, cx);
            });
        }
        let est = self.estado.clone().unwrap_or_default();
        let fim = est.encerrado.is_some();
        let ocupado = est.ocupado;
        let placeholder = if fim { "A sessão terminou." } else if ocupado { "Escreva: vai para a fila e ele lê quando puder…" } else { "Escreva para o Claude…" };
        caixa.update(cx, |c, cx| c.set_placeholder(placeholder, window, cx));
        let pct = nu::porcentagem_contexto(est.contexto_usados, est.contexto_janela);
        let cor_modo = match est.modo.as_str() {
            "acceptEdits" => t.st_trabalhando,
            "plan" => t.destaque,
            "auto" | "bypassPermissions" | "dontAsk" => t.st_esperando,
            _ => t.apagado,
        };
        let chip = |id: &'static str, rotulo: String, cor: Hsla| {
            div().id(id).px(px(7.)).py(px(2.)).rounded(px(6.)).text_color(cor).hover(|d| d.bg(t.hover).text_color(t.texto)).child(rotulo)
        };
        let pedido = self.agente.as_ref().and_then(|a| a.permission.clone()).filter(|p| p.nativo);
        let fraca = cx.entity().downgrade();
        let cartao = pedido.map(|p| {
            let pid = p.id.clone();
            let f = fraca.clone();
            let vazias = HashMap::new();
            let marcadas = if self.marcadas.0 == p.id { &self.marcadas.1 } else { &vazias };
            nu::cartao(
                &p,
                marcadas,
                t,
                c,
                Rc::new(move |escolha, _, cx| {
                    let pid = pid.clone();
                    let _ = f.update(cx, |this: &mut Conversa, cx| this.escolher(pid, escolha, cx));
                }),
            )
        });
        let fila: Vec<String> = est.fila.iter().map(|f| if f.imagens > 0 { format!("{} [{} imagem(ns)]", f.texto, f.imagens) } else { f.texto.clone() }).collect();
        let modo = est.modo.clone();
        let veu = t.tinta(0.04);
        div()
            .relative()
            .flex()
            .flex_col()
            // arquivos soltos aqui: imagens viram anexos; o resto, @caminho
            .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(veu))
            .on_drop(cx.listener(|this, p: &gpui::ExternalPaths, window, cx| this.soltar(p.paths(), window, cx)))
            .drag_over::<crate::ide::ArrastoArquivo>(move |s, _, _, _| s.bg(veu))
            .on_drop(cx.listener(|this, a: &crate::ide::ArrastoArquivo, window, cx| this.soltar(std::slice::from_ref(&a.caminho), window, cx)))
            .children(cartao)
            .children(self.erro.clone().or(est.erro.clone()).map(|e| div().px(px(16.)).pt(px(6.)).text_color(t.erro).child(e)))
            .children(fila.into_iter().map(|f| {
                div().px(px(16.)).pt(px(4.)).flex().gap(px(8.)).text_color(c.dim).child("⏳").child(div().min_w_0().truncate().child(f))
            }))
            .when(!self.anexos.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap(px(8.)).pt(px(6.)).pr(px(16.)).pl(px(34.)).children(self.anexos.iter().enumerate().map(|(i, (_, im))| {
                    div()
                        .relative()
                        .child(img(im.clone()).h(px(56.)).max_w(px(120.)).rounded(px(4.)))
                        .child(
                            div()
                                .id(SharedString::from(format!("tirar-anexo:{i}")))
                                .absolute()
                                .top(px(-6.))
                                .right(px(-6.))
                                .size(px(18.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(t.elevado)
                                .border_1()
                                .border_color(t.linha_forte)
                                .text_size(px(11.))
                                .text_color(t.texto)
                                .hover(|d| d.bg(t.el_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if i < this.anexos.len() {
                                        this.anexos.remove(i);
                                    }
                                    cx.notify();
                                }))
                                .child("×"),
                        )
                })))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .mt(px(6.))
                    .pt(px(8.))
                    .px(px(16.))
                    .pb(px(6.))
                    .border_t_1()
                    .border_color(Hsla { a: 0.28, ..c.dim })
                    .font_family(SharedString::from(t.fontes.editor.clone()))
                    .line_height(px(20.15))
                    .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _window, _cx| {
                        let k = &e.keystroke;
                        let m = &k.modifiers;
                        if k.key_char.as_ref().is_some_and(|c| c.chars().count() == 1) && !m.control && !m.alt && !m.platform {
                            this.rajada.tecla(crate::escritorio::agora_ms());
                        }
                    }))
                    .child(div().flex_none().w(px(10.)).text_color(t.destaque).child("❯"))
                    .child(div().flex_1().min_w_0().child(Textarea::new(&caixa).appearance(false).bordered(false).disabled(fim)))
                    .children(self.sug.as_ref().map(|sg| {
                div()
                    .id("sugestoes")
                    .absolute()
                    .left(px(30.))
                    .right(px(16.))
                    .bottom(gpui::relative(1.))
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .p(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(t.linha_forte)
                    .bg(t.elevado)
                    .shadow_lg()
                    .font_family(SharedString::from(t.fontes.editor.clone()))
                    .children(sg.itens.iter().enumerate().map(|(i, (_, rotulo, det))| {
                        div()
                            .id(SharedString::from(format!("sug:{i}")))
                            .flex()
                            .items_baseline()
                            .gap(px(12.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .text_color(t.texto)
                            .when(i == sg.i, |d| d.bg(t.selecionado))
                            .hover(|d| d.bg(t.hover))
                            .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, _, window, cx| {
                                this.escolher_sugestao(i, window, cx);
                                cx.stop_propagation();
                            }))
                            .child(div().flex_none().whitespace_nowrap().child(rotulo.clone()))
                            .children(det.clone().map(|d| div().min_w_0().truncate().font_family(SharedString::from(t.fontes.ui.clone())).text_size(px(12.)).text_color(t.apagado).child(d)))
                    }))
                    .into_any_element()
            })),

            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(30.))
                    .pr(px(12.))
                    .pb(px(10.))
                    .font_family(SharedString::from(t.fontes.ui.clone()))
                    .text_size(px(12.))
                    .text_color(t.apagado)
                    .child(chip("nat-modo", nu::rotulo_modo(&modo), cor_modo).on_click(cx.listener(|this, _, _, cx| {
                        this.menu = if this.menu == Some("modo") { None } else { Some("modo") };
                        cx.notify();
                    })))
                    .when(est.modelo.is_some() || !est.modelos.is_empty(), |d| {
                        d.child(chip("nat-modelo", nu::nome_do_modelo(est.modelo.as_deref(), &est.modelos), t.apagado).on_click(cx.listener(|this, _, _, cx| {
                            this.menu = if this.menu == Some("modelo") { None } else { Some("modelo") };
                            cx.notify();
                        })))
                    })
                    .children(pct.map(|p| div().text_color(if p >= 80 { t.st_esperando } else { t.apagado }).child(format!("{p}% do contexto"))))
                    .when(!fim, |d| d.child(div().opacity(0.75).child(if ocupado { "Enter põe na fila · Esc interrompe" } else { "Enter envia · Shift+Enter quebra a linha" })))
                    .child(div().flex_1())
                    // continua a mesma conversa no Claude Code de verdade (para /config, /usage e o que só existe lá)
                    .when(!fim, |d| {
                        d.child(chip("nat-terminal", "Abrir no terminal".into(), if ocupado { t.fraco } else { t.apagado }).on_click(cx.listener(move |this, _, _, cx| {
                            if !ocupado {
                                this.trocar_modo(sessoes::ModoSessao::Terminal, cx);
                            }
                        })))
                    })
                    .when(ocupado && !fim, |d| {
                        d.child(chip("nat-parar", "Parar".into(), t.st_esperando).on_click(cx.listener(|this, _, _, cx| this.acao(cx, |s, id| s.interromper(id)))))
                    })
                    .child(chip("nat-enviar", "Enviar".into(), t.destaque).on_click(cx.listener(|this, _, window, cx| this.enviar(window, cx)))),
            )
            .children(self.menu.map(|qual| self.menu_rodape(qual, &est, t, cx)))
            .into_any_element()
    }

    /// O menu de modo ou de modelo, por cima da barra do rodapé (abre para cima).
    fn menu_rodape(&self, qual: &'static str, est: &NativoEstado, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        use crate::nativo_ui as nu;
        let itens: Vec<(String, String, String, bool)> = if qual == "modo" {
            nu::modos_do_menu(&est.modo).into_iter().map(|m| (m.clone(), nu::rotulo_modo(&m), nu::dica_modo(&m).to_string(), m == est.modo)).collect()
        } else {
            est.modelos.iter().map(|m| (m.value.clone(), m.display_name.clone(), m.description.clone().unwrap_or_default(), est.modelo.as_deref() == Some(m.value.as_str()))).collect()
        };
        div()
            .absolute()
            .bottom(px(34.))
            .left(px(26.))
            .w(px(320.))
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.linha_forte)
            .bg(t.elevado)
            .shadow_lg()
            .font_family(SharedString::from(t.fontes.ui.clone()))
            .text_size(px(12.5))
            .children(itens.into_iter().map(|(valor, rotulo, dica, atual)| {
                div()
                    .id(SharedString::from(format!("menu:{qual}:{valor}")))
                    .flex()
                    .flex_col()
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .when(atual, |d| d.bg(t.selecionado))
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let v = valor.clone();
                        if qual == "modo" {
                            this.acao(cx, move |s, id| s.mudar_modo(id, &v));
                        } else {
                            this.acao(cx, move |s, id| s.mudar_modelo(id, &v));
                        }
                        this.menu = None;
                        cx.notify();
                    }))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(rotulo))
                    .when(!dica.is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(t.apagado).child(dica)))
            }))
            .into_any_element()
    }

    /// O texto pesquisável de uma linha (sem acentos, minúsculas).
    fn texto_de(it: &Item) -> String {
        let t = match it {
            Item::Entrada { entry, .. } => match entry {
                TerminalEntry::User { text, .. } | TerminalEntry::Assistant { text, .. } | TerminalEntry::System { text, .. } => text.clone(),
                TerminalEntry::Thinking { text, .. } => text.clone().unwrap_or_default(),
                _ => String::new(),
            },
            Item::Ferramenta { tool: TerminalEntry::Tool { title, input, .. }, result, .. } => {
                let r = match result {
                    Some(TerminalEntry::Result { text, .. }) => text.as_str(),
                    _ => "",
                };
                format!("{title}\n{}\n{r}", input.as_deref().unwrap_or(""))
            }
            Item::Avulso { result: TerminalEntry::Result { text, .. }, .. } => text.clone(),
            _ => String::new(),
        };
        modelo::normalize_search(&t)
    }

    fn rebuscar(&mut self, termo: &str) {
        let q = modelo::normalize_search(termo);
        self.ocorrencias.clear();
        if !q.is_empty() {
            for (i, it) in self.visiveis.iter().enumerate() {
                let n = Self::texto_de(it).matches(&q).count();
                self.ocorrencias.extend(std::iter::repeat_n(i, n));
            }
        }
        // a busca começa no fim (o mais recente), como no app original
        self.ocorrencia = self.ocorrencias.len().saturating_sub(1);
        if let Some(&ix) = self.ocorrencias.get(self.ocorrencia) {
            self.lista.scroll_to_reveal_item(ix);
        }
    }

    fn ir(&mut self, passo: isize, cx: &mut Context<Self>) {
        let n = self.ocorrencias.len();
        if n == 0 {
            return;
        }
        self.ocorrencia = ((self.ocorrencia as isize + passo).rem_euclid(n as isize)) as usize;
        self.lista.scroll_to_reveal_item(self.ocorrencias[self.ocorrencia]);
        cx.notify();
    }

    fn abrir_busca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busca.is_none() {
            let campo = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).placeholder("Buscar na conversa"));
            self._sub_busca = Some(cx.subscribe_in(&campo, window, |this: &mut Conversa, campo, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => {
                    let termo = campo.read(cx).value().to_string();
                    this.rebuscar(&termo);
                    cx.notify();
                }
                InputEvent::PressEnter { shift, .. } => this.ir(if *shift { -1 } else { 1 }, cx),
                _ => {}
            }));
            self.busca = Some(campo);
        }
        self.busca_aberta = true;
        if let Some(c) = &self.busca {
            c.update(cx, |c, cx| c.focus(window, cx));
        }
        cx.notify();
    }

    fn fechar_busca(&mut self, cx: &mut Context<Self>) {
        self.busca_aberta = false;
        self.ocorrencias.clear();
        cx.notify();
    }

    /// A barra da busca (embaixo das ferramentas): o campo, "3/17", ↑ ↓ e fechar.
    fn barra_busca(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.busca_aberta {
            return None;
        }
        let campo = self.busca.clone()?;
        let n = self.ocorrencias.len();
        let contagem = if n == 0 { "0/0".to_string() } else { format!("{}/{}", self.ocorrencia + 1, n) };
        let botao = |id: &'static str, icone: &'static str| {
            div().id(id).size(px(22.)).flex().items_center().justify_center().rounded(px(4.)).hover(|d| d.bg(t.hover)).child(svg().path(SharedString::from(format!("icons/{icone}.svg"))).size(px(13.)).text_color(t.apagado))
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(34.))
                .px(px(12.))
                .border_b_1()
                .border_color(t.linha)
                .text_size(px(12.5))
                .child(svg().path("icons/search.svg").size(px(13.)).text_color(t.apagado))
                .child(div().flex_1().min_w_0().child(gpui_kit::component::input::Input::new(&campo).appearance(false).bordered(false)))
                .child(div().text_color(if n == 0 { t.fraco } else { t.apagado }).child(contagem))
                .child(botao("busca-ant", "chevron-up").on_click(cx.listener(|this, _, _, cx| this.ir(-1, cx))))
                .child(botao("busca-prox", "chevron-down").on_click(cx.listener(|this, _, _, cx| this.ir(1, cx))))
                .child(botao("busca-fechar", "x").on_click(cx.listener(|this, _, _, cx| this.fechar_busca(cx))))
                .into_any_element(),
        )
    }

    /// "Abrir no terminal" / "Abrir na conversa nativa": a mesma conversa no outro modo.
    fn trocar_modo(&mut self, modo: sessoes::ModoSessao, cx: &mut Context<Self>) {
        let (Some(s), Some(p)) = (self.sessoes.clone(), self.pty.clone()) else { return };
        self.msg = Some(("Trocando…".into(), false));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let id = p.id.clone();
            let r = cx.background_executor().spawn(async move { s.trocar_modo(&id, sessoes::Abrir { modo: Some(modo), ..Default::default() }) }).await;
            let nova = r.as_ref().ok().map(|p| p.agent_id.clone());
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                c.msg = r.err().map(|e| (format!("Não deu: {}", e.mensagem), true));
                if let Some(agente) = nova {
                    c.abrir_agente(agente, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pe(&self, t: &Tema, c: &CoresTerm) -> impl IntoElement {
        let r = rodape(self.agente.as_ref(), &self.agentes, self.agora);
        let (glifo, cor_glifo) = match r.tipo {
            TipoRodape::Trabalhando => ("✻", c.pensando),
            TipoRodape::Esperando => ("✋", t.st_esperando),
            TipoRodape::Shell => ("⏳", t.st_shell),
            TipoRodape::Ocioso => ("○", c.dim),
            TipoRodape::Encerrado => ("■", c.dim),
        };
        let tempo = r.desde.map(|d| modelo::format_elapsed(self.agora - d)).filter(|_| r.tipo != TipoRodape::Ocioso);
        let cor_texto = match r.tipo {
            TipoRodape::Shell => t.st_shell,
            TipoRodape::Esperando => t.st_esperando,
            _ => c.dim,
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(8.))
            .px(px(12.))
            .pb(px(12.))
            .bg(t.tinta(0.02))
            .text_size(px(12.5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.5))
                    .px(px(4.))
                    .pb(px(8.))
                    .text_color(cor_texto)
                    .child(div().text_color(cor_glifo).child(glifo))
                    .child(div().min_w_0().truncate().child(r.texto))
                    .children(tempo.map(|x| div().flex_none().text_color(c.dim).child(x))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(33.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.linha)
                    .text_color(t.apagado)
                    .child(div().text_color(c.dim).child(">"))
                    .child("Para responder, use o terminal do Claude Code"),
            )
    }
}

impl Conversa {
    /// A linha de estado da conversa nativa: trabalhando (com a fase e os tokens), esperando ou pronto.
    fn status_nativo(&self, t: &Tema, c: &CoresTerm) -> impl IntoElement {
        let est = self.estado.clone().unwrap_or_default();
        let (glifo, cor_glifo, texto) = if est.encerrado.is_some() {
            ("■", c.dim, "Sessão encerrada".to_string())
        } else if est.ocupado {
            let fase = est.fase.clone().unwrap_or_else(|| "Trabalhando".into());
            let tok = est.tokens.map(|n| format!(" · {} tokens", crate::gaveta::formatar_tokens(n))).unwrap_or_default();
            let tempo = est.desde.map(|d| format!(" · {}", modelo::format_elapsed(self.agora - d))).unwrap_or_default();
            ("✻", c.pensando, format!("{fase}…{tempo}{tok}"))
        } else if self.agente.as_ref().is_some_and(|a| a.permission.is_some()) {
            ("✋", t.st_esperando, "Esperando você".to_string())
        } else {
            ("○", c.dim, "Aguardando o próximo prompt".to_string())
        };
        div()
            .flex()
            .items_center()
            .gap(px(7.5))
            .pt(px(4.))
            .px(px(16.))
            .pb(px(2.))
            .text_size(px(12.5))
            .text_color(c.dim)
            .child(div().text_color(cor_glifo).child(glifo))
            .child(div().min_w_0().truncate().child(texto))
    }
}

/// Bloco de texto que recolhe quando é longo ("… +N linhas" expande; "recolher" volta).
fn recolhivel(texto: &str, max_linhas: usize, aberto: bool, chave: String, cor_texto: Hsla, c: &CoresTerm, conversa: &WeakEntity<Conversa>, ix: usize) -> AnyElement {
    let p = split_preview(texto, max_linhas, max_linhas * 200);
    if !p.recolhido {
        return div().text_color(cor_texto).child(markdown::texto_com_links(&p.texto, &ctx_links())).into_any_element();
    }
    let mostrado = if aberto { p.texto.clone() } else { format!("{}{}", &p.texto[..p.head_end], if p.reticencias { "…" } else { "" }) };
    let rotulo = if aberto { "recolher".to_string() } else { more_label(p.linhas_escondidas) };
    let conversa = conversa.clone();
    div()
        .flex()
        .flex_col()
        .child(div().text_color(cor_texto).child(markdown::texto_com_links(&mostrado, &ctx_links())))
        .child(
            div()
                .id(SharedString::from(format!("mais:{chave}")))
                .text_color(c.dim)
                .hover(|d| d.text_color(c.texto))
                .child(rotulo)
                .on_click(move |_, _, cx| {
                    let chave = chave.clone();
                    let _ = conversa.update(cx, |this, cx| {
                        if !this.abertos.remove(&chave) {
                            this.abertos.insert(chave);
                        }
                        this.lista.remeasure_items(ix..ix + 1);
                        cx.notify();
                    });
                }),
        )
        .into_any_element()
}

/// A largura de uma célula do terminal: a conversa alinha com a tela do Claude ("● texto" = 2 células).
fn celula() -> f32 {
    terminal::largura_celula()
}

fn marca(texto: &str, cor: Hsla) -> impl IntoElement {
    div().flex_none().w(px(celula())).font_family(MONO_SISTEMA).text_color(cor).child(texto.to_string())
}

fn linha(marca_el: impl IntoElement, corpo: impl IntoElement) -> gpui::Div {
    div().flex().gap(px(celula())).child(marca_el).child(div().flex_1().min_w_0().flex().flex_col().child(corpo))
}

/// As perguntas do Claude (AskUserQuestion): cada uma com a resposta (→ em verde); sem resposta ainda, as opções.
fn perguntas_bloco(perguntas: &[PerguntaDaConversa], respostas: Option<&HashMap<String, String>>, c: &CoresTerm) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .children(perguntas.iter().map(|p| {
            let resposta = respostas.and_then(|r| r.get(&p.pergunta)).filter(|r| !r.trim().is_empty());
            let pergunta = div()
                .flex()
                .flex_wrap()
                .gap_x(px(8.))
                .children(p.tag.as_ref().map(|tag| div().text_color(c.dim).child(tag.clone())))
                .child(div().font_weight(FontWeight::BOLD).text_color(c.forte).child(p.pergunta.clone()));
            let corpo: AnyElement = match resposta {
                Some(r) => div()
                    .flex()
                    .gap(px(celula()))
                    .child(div().flex_none().text_color(c.ok).child("→"))
                    .child(div().flex_1().min_w_0().text_color(c.ok).child(r.clone()))
                    .into_any_element(),
                None => div()
                    .flex()
                    .flex_col()
                    .children(p.opcoes.iter().map(|o| {
                        div()
                            .flex()
                            .gap(px(celula()))
                            .child(div().flex_none().text_color(c.dim).child("·"))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_wrap()
                                    .gap_x(px(8.))
                                    .child(div().text_color(c.texto).child(o.rotulo.clone()))
                                    .children(o.descricao.as_ref().map(|d| div().text_color(c.dim).child(d.clone()))),
                            )
                    }))
                    .into_any_element(),
            };
            div().flex().flex_col().gap(px(2.)).child(pergunta).child(corpo)
        }))
        .into_any_element()
}

/// O que você escreveu ao recusar um plano ou uma pergunta ("… the user said:\n<o pedido>").
pub fn pedido_da_recusa(texto: &str) -> Option<String> {
    let (_, r) = texto.split_once("the user said:")?;
    Some(r.trim().to_string()).filter(|r| !r.is_empty())
}

/// O plano do Claude (ExitPlanMode), como uma mensagem dele: "Plano", o estado (esperando você, aprovado, recusado) e o
/// plano em markdown; recusado com um pedido, o pedido embaixo.
fn bloco_plano(plano: &str, result: Option<&TerminalEntry>, c: &CoresTerm, t: &Tema) -> AnyElement {
    let (estado, cor_estado, pedido) = match result {
        None => ("esperando você aprovar", t.st_esperando, None),
        Some(TerminalEntry::Result { error: true, text, .. }) => ("recusado", c.erro, pedido_da_recusa(text)),
        Some(_) => ("aprovado", c.ok, None),
    };
    linha(
        marca(DOT, cor_estado),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().flex().gap(px(8.)).child(div().font_weight(FontWeight::BOLD).text_color(c.forte).child("Plano")).child(div().text_color(cor_estado).child(estado)))
            .child(markdown::render_com(plano.trim_end(), &c.md, &ctx_links()))
            .children(pedido.map(|p| {
                div()
                    .mt(px(2.))
                    .flex()
                    .gap(px(celula()))
                    .child(div().flex_none().text_color(c.dim).child(">"))
                    .child(div().flex_1().min_w_0().text_color(c.usuario).child(p))
            })),
    )
    .into_any_element()
}

/// As perguntas do Claude como uma mensagem dele: sem resposta ainda, "Perguntas" e o estado em cima.
fn bloco_das_perguntas(perguntas: &[PerguntaDaConversa], result: Option<&TerminalEntry>, c: &CoresTerm, t: &Tema) -> AnyElement {
    let respostas = match result {
        Some(TerminalEntry::Result { text, error: false, .. }) => Some(respostas_do_resultado(text)).filter(|m| !m.is_empty()),
        _ => None,
    };
    let estado = match result {
        None => Some(("esperando você", t.st_esperando)),
        Some(TerminalEntry::Result { error: true, .. }) => Some(("sem resposta", c.dim)),
        _ => None,
    };
    let cor_ponto = estado.map_or(c.ok, |(_, cor)| cor);
    linha(
        marca(DOT, cor_ponto),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(estado.map(|(e, cor)| div().flex().gap(px(8.)).child(div().font_weight(FontWeight::BOLD).text_color(c.forte).child("Perguntas")).child(div().text_color(cor).child(e))))
            .child(perguntas_bloco(perguntas, respostas.as_ref(), c)),
    )
    .into_any_element()
}

fn caixa_entrada(texto: String, kind: Option<InputKind>, aberto: bool, chave: String, c: &CoresTerm, conversa: &WeakEntity<Conversa>, ix: usize) -> AnyElement {
    let k = kind.unwrap_or(InputKind::Text);
    let caixa = div().mt(px(4.)).px(px(9.)).py(px(5.)).rounded(px(5.)).bg(c.md.codigo_fundo).border_1().border_color(c.linha);
    match k {
        InputKind::Diff => {
            let p = split_preview(&texto, INPUT_PREVIEW_LINES, INPUT_PREVIEW_LINES * 200);
            let mostrado = if aberto || !p.recolhido { p.texto.clone() } else { p.texto[..p.head_end].to_string() };
            let linhas: Vec<AnyElement> = mostrado
                .split('\n')
                .map(|l| {
                    let (fundo, cor_l) = if l.starts_with('+') {
                        (Some(Hsla { a: 0.15, ..c.ok }), c.ok)
                    } else if l.starts_with('-') {
                        (Some(Hsla { a: 0.15, ..c.erro }), c.erro)
                    } else if l.starts_with("@@") {
                        (None, c.dim)
                    } else {
                        (None, c.entrada)
                    };
                    div().when_some(fundo, |d, f| d.bg(f)).text_color(cor_l).child(if l.is_empty() { " ".to_string() } else { l.to_string() }).into_any_element()
                })
                .collect();
            let mut el = caixa.child(div().flex().flex_col().children(linhas));
            if p.recolhido {
                let conversa = conversa.clone();
                el = el.child(
                    div()
                        .id(SharedString::from(format!("mais:{chave}")))
                        .text_color(c.dim)
                        .child(if aberto { "recolher".to_string() } else { more_label(p.linhas_escondidas) })
                        .on_click(move |_, _, cx| {
                            let chave = chave.clone();
                            let _ = conversa.update(cx, |this, cx| {
                                if !this.abertos.remove(&chave) {
                                    this.abertos.insert(chave);
                                }
                                this.lista.remeasure_items(ix..ix + 1);
                                cx.notify();
                            });
                        }),
                );
            }
            el.into_any_element()
        }
        InputKind::Command => caixa
            .flex()
            .gap(px(7.8))
            .child(div().flex_none().text_color(c.ok).child("$"))
            .child(div().flex_1().min_w_0().child(recolhivel(&texto, INPUT_PREVIEW_LINES, aberto, chave, c.entrada, c, conversa, ix)))
            .into_any_element(),
        _ => caixa.child(recolhivel(&texto, INPUT_PREVIEW_LINES, aberto, chave, c.entrada, c, conversa, ix)).into_any_element(),
    }
}

fn bloco_resultado(r: &TerminalEntry, aberto: bool, chave: String, c: &CoresTerm, conversa: &WeakEntity<Conversa>, ix: usize) -> AnyElement {
    let TerminalEntry::Result { text, error, truncated, .. } = r else { return div().into_any_element() };
    let texto = text.trim_end();
    let corpo: AnyElement = if texto.is_empty() {
        div().text_color(c.dim).child(if *error { "(erro sem mensagem)" } else { "(sem saída)" }).into_any_element()
    } else {
        recolhivel(texto, RESULT_PREVIEW_LINES, aberto, chave, if *error { c.erro } else { c.resultado }, c, conversa, ix)
    };
    div()
        .flex()
        .mt(px(2.))
        .child(div().flex_none().w(px(celula() * 3.)).text_color(c.dim).child("⎿"))
        .child(div().flex_1().min_w_0().flex().flex_col().child(corpo).when(*truncated, |d| d.child(div().text_color(c.dim).child("(resultado cortado)"))))
        .into_any_element()
}

/// Uma linha da conversa.
fn render_item(it: &Item, ix: usize, abertos: &HashSet<String>, c: &CoresTerm, t: &Tema, conversa: &WeakEntity<Conversa>, realce: u8) -> AnyElement {
    let corpo: AnyElement = match it {
        Item::Entrada { key, entry } => match entry {
            TerminalEntry::User { text, .. } => div()
                .mx(px(-8.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(4.))
                .bg(c.tinta(0.067))
                .child(linha(marca(">", c.dim), recolhivel(text, PROMPT_PREVIEW_LINES, abertos.contains(key), key.clone(), c.usuario, c, conversa, ix)))
                .into_any_element(),
            TerminalEntry::Assistant { text, .. } => linha(marca(DOT, c.usuario), markdown::render_com(text, &c.md, &ctx_links())).into_any_element(),
            TerminalEntry::Thinking { text, .. } => {
                let t_ = text.clone().unwrap_or_default();
                let aberto = abertos.contains(key);
                let k = key.clone();
                let conv = conversa.clone();
                linha(
                    marca("✻", c.pensando),
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id(SharedString::from(format!("pensa:{key}")))
                                .text_color(c.dim)
                                .italic()
                                .hover(|d| d.text_color(c.texto))
                                .child("Pensando…")
                                .on_click(move |_, _, cx| {
                                    let k = k.clone();
                                    let _ = conv.update(cx, |this, cx| {
                                        if !this.abertos.remove(&k) {
                                            this.abertos.insert(k);
                                        }
                                        this.lista.remeasure_items(ix..ix + 1);
                                        cx.notify();
                                    });
                                }),
                        )
                        .when(aberto, |d| d.child(div().pl(px(2.)).text_color(c.dim).italic().child(t_.trim().to_string()))),
                )
                .into_any_element()
            }
            TerminalEntry::System { text, detail, level, .. } => {
                let cor_s = match level {
                    Some(SystemLevel::Error) => c.erro,
                    Some(SystemLevel::Warn) => t.st_esperando,
                    _ => c.dim,
                };
                let aberto = abertos.contains(key);
                let k = key.clone();
                let conv = conversa.clone();
                let tem_detalhe = detail.as_deref().is_some_and(|d| !d.trim().is_empty());
                linha(
                    marca("※", c.dim),
                    div()
                        .flex()
                        .flex_col()
                        .text_color(cor_s)
                        .child(text.clone())
                        .when(tem_detalhe, |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("det:{key}")))
                                    .text_color(c.dim)
                                    .hover(|d| d.text_color(c.texto))
                                    .child("detalhes")
                                    .on_click(move |_, _, cx| {
                                        let k = k.clone();
                                        let _ = conv.update(cx, |this, cx| {
                                            if !this.abertos.remove(&k) {
                                                this.abertos.insert(k);
                                            }
                                            this.lista.remeasure_items(ix..ix + 1);
                                            cx.notify();
                                        });
                                    }),
                            )
                        })
                        .when(aberto && tem_detalhe, |d| d.child(div().text_color(c.dim).child(detail.clone().unwrap_or_default().trim().to_string()))),
                )
                .into_any_element()
            }
            _ => div().into_any_element(),
        },
        Item::Ferramenta { tool: TerminalEntry::Tool { tool: nome_ferramenta, input: Some(plano), .. }, result, .. } if nome_ferramenta == "ExitPlanMode" && !plano.trim().is_empty() => {
            bloco_plano(plano, result.as_ref(), c, t)
        }
        Item::Ferramenta { tool: TerminalEntry::Tool { perguntas, .. }, result, .. } if !perguntas.is_empty() => bloco_das_perguntas(perguntas, result.as_ref(), c, t),
        Item::Ferramenta { key, tool, result } => {
            let TerminalEntry::Tool { title, input, input_kind, .. } = tool else { return div().into_any_element() };
            let (nome, args) = split_tool_title(title);
            let cor_ponto = match result {
                None => c.dim,
                Some(TerminalEntry::Result { error: true, .. }) => c.erro,
                Some(_) => c.ok,
            };
            let entrada: Option<AnyElement> = if show_tool_input(title, input.as_deref(), *input_kind) {
                Some(caixa_entrada(input.clone().unwrap_or_default().trim_end().to_string(), *input_kind, abertos.contains(&format!("{key}:in")), format!("{key}:in"), c, conversa, ix))
            } else {
                None
            };
            let titulo = div()
                .flex()
                .flex_wrap()
                .child(div().font_weight(FontWeight::BOLD).text_color(c.forte).child(nome))
                .when(!args.is_empty(), |d| d.child(div().text_color(c.args).child(args)));
            let mut col = div().flex().flex_col().child(titulo).children(entrada);
            if let Some(r) = result {
                col = col.child(bloco_resultado(r, abertos.contains(&format!("{key}:out")), format!("{key}:out"), c, conversa, ix));
            }
            linha(marca(DOT, cor_ponto), col).into_any_element()
        }
        Item::Avulso { key, result } => linha(marca("", c.dim), bloco_resultado(result, abertos.contains(key), key.clone(), c, conversa, ix)).into_any_element(),
    };
    // o que o botão de copiar leva: o prompt, a resposta, o comando (ou a entrada da ferramenta) ou o resultado
    let copiar: Option<String> = match it {
        Item::Entrada { entry, .. } => match entry {
            TerminalEntry::User { text, .. } | TerminalEntry::Assistant { text, .. } => Some(text.clone()),
            _ => None,
        },
        Item::Ferramenta { tool: TerminalEntry::Tool { input, title, .. }, result, .. } => {
            let entrada = input.clone().filter(|i| !i.trim().is_empty()).unwrap_or_else(|| title.clone());
            match result {
                Some(TerminalEntry::Result { text, .. }) if !text.trim().is_empty() => Some(format!("{entrada}\n\n{}", text.trim_end())),
                _ => Some(entrada),
            }
        }
        Item::Avulso { result: TerminalEntry::Result { text, .. }, .. } => Some(text.clone()),
        _ => None,
    };
    let grupo = SharedString::from(format!("linha:{}", it.key()));
    // 12 px entre as linhas
    div()
        .pt(px(if ix == 0 { 0. } else { 12. }))
        .child(
            div()
                .relative()
                .group(grupo.clone())
                // busca: a linha com a ocorrência atual acende mais que as outras com ocorrência
                .when(realce > 0, |d| d.mx(px(-8.)).px(px(8.)).rounded(px(4.)).bg(Hsla { a: if realce == 2 { 0.22 } else { 0.08 }, ..t.destaque }))
                .child(corpo)
                .children(copiar.map(|texto| {
                div()
                    .id(SharedString::from(format!("copiar:{}", it.key())))
                    .absolute()
                    .top_0()
                    .right_0()
                    .h(px(22.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(c.borda)
                    .bg(c.fundo)
                    .opacity(0.)
                    .group_hover(grupo.clone(), |s| s.opacity(1.))
                    .hover(|d| d.text_color(c.forte))
                    .text_color(c.dim)
                    .on_click(move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(texto.clone())))
                    .child(svg().path("icons/copy.svg").size(px(12.)).text_color(c.dim))
            })),
        )
        .into_any_element()
}

impl Conversa {
    /// Liga (uma vez) o Ctrl+C da seleção da conversa: com texto selecionado na janela, Ctrl+C (ou Ctrl+Shift+C) copia;
    /// sem seleção, a tecla segue para o terminal. Clicar em qualquer outro lugar (no terminal, por exemplo) desfaz a
    /// seleção, então o Ctrl+C de interromper o Claude continua valendo.
    fn ligar_copia_da_selecao(&mut self, cx: &mut Context<Self>) {
        if self.copiar_selecao.is_some() {
            return;
        }
        self.copiar_selecao = Some(cx.intercept_keystrokes(|ev, window, cx| {
            let k = &ev.keystroke;
            if k.key != "c" || !k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
                return;
            }
            if !gpui_kit::base::TextSelection::has_selection(window, cx) {
                return;
            }
            let texto = gpui_kit::base::TextSelection::selected_text(window, cx);
            if texto.trim().is_empty() {
                return;
            }
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(texto));
            cx.stop_propagation();
        }));
    }
}

impl Render for Conversa {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.seguindo {
            self.sincronizar(cx);
        }
        let claude = self.terminal_do_rodape(cx);
        let tela_do_claude = claude.is_some() && !self.na_aba_shell;
        // com um filtro ligado: a conversa filtrada em cima da parte viva do Claude (sem parte viva, como num painel de
        // tela cheia do /config, a tela dele aparece inteira)
        let altura_viva = claude.as_ref().filter(|_| tela_do_claude && self.filtro != Filtro::Tudo).and_then(|v| v.read(cx).altura_viva());
        // a tela do Claude que acaba de aparecer recebe o foco: o que você digitar vai para ele
        if tela_do_claude {
            let id = self.term_rodape.as_ref().map(|(id, _)| id.clone());
            if self.focado != id {
                self.focado = id;
                if let Some(v) = claude.clone() {
                    window.defer(cx, move |window, cx| v.update(cx, |v, cx| v.focar(window, cx)));
                }
            }
        }
        // o plano que espera aprovação já aparece na conversa filtrada: a tela do Claude mostra só a pergunta dele
        if let Some(v) = &claude {
            let pendente = self.filtro != Filtro::Tudo && self.visiveis.iter().any(plano_pendente);
            v.update(cx, |v, cx| v.plano_na_conversa(pendente, cx));
        }
        let t = Tema::global(cx).clone();
        let c = CoresTerm::do_tema(&t);
        let itens = self.visiveis.clone();
        let ao_vivo = self.ao_vivo();
        let com_ocorrencia: HashSet<usize> = if self.busca_aberta { self.ocorrencias.iter().copied().collect() } else { HashSet::new() };
        let busca_atual = if self.busca_aberta { self.ocorrencias.get(self.ocorrencia).copied() } else { None };
        let cores_md = c.md;
        let cor_ponto = c.usuario;
        let abertos = Rc::new(self.abertos.clone());
        let fraca = cx.entity().downgrade();
        let tema = t.clone();
        let nota = self.truncado;
        let fraco = t.fraco;
        let ctx: markdown::CtxLinks = self.cwd.clone().map(|c| Rc::new(std::path::PathBuf::from(c)));
        self.ligar_copia_da_selecao(cx);
        let lista = list(self.lista.clone(), move |ix, _window, _cx| {
            CTX_LINKS.with(|c| *c.borrow_mut() = ctx.clone());
            let montar = || match itens.get(ix) {
                Some(it) => {
                    let realce = if busca_atual == Some(ix) { 2 } else if com_ocorrencia.contains(&ix) { 1 } else { 0 };
                    render_item(it, ix, &abertos, &c, &tema, &fraca, realce)
                }
                // a resposta chegando, no fim
                None => match &ao_vivo {
                    Some(txt) => div().pt(px(12.)).child(linha(marca(DOT, cor_ponto), markdown::render_com(txt, &cores_md, &ctx_links()))).into_any_element(),
                    None => div().into_any_element(),
                },
            };
            // os textos de cada linha entram na seleção na ordem de leitura (folga de 10 mil trechos por linha)
            let item = crate::selecao::com(ix as u64 * 10_000, montar);
            if ix == 0 && nota {
                div()
                    .flex()
                    .flex_col()
                    .child(div().pb(px(13.)).text_size(px(11.5)).text_color(fraco).child("Conversa anterior não carregada: só as últimas entradas."))
                    .child(item)
                    .into_any_element()
            } else {
                item
            }
        })
        .size_full();
        // a lista vai no fluxo (a conversa lida) ou por cima do terminal do Claude (com um filtro ligado)
        let (lista_no_fluxo, lista_sobre_o_claude) = if altura_viva.is_some() {
            (None, Some(lista))
        } else if !self.na_aba_shell && !tela_do_claude {
            (Some(lista), None)
        } else {
            (None, None)
        };
        div()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let k = &e.keystroke;
                if k.modifiers.control && k.key == "f" && !this.claude_na_tela() {
                    this.abrir_busca(window, cx);
                    cx.stop_propagation();
                } else if k.key == "escape" && this.busca_aberta {
                    this.fechar_busca(cx);
                    cx.stop_propagation();
                }
            }))
            // arquivos soltos em qualquer lugar da janela (do gerenciador de arquivos ou da árvore da IDE): no terminal à
            // vista, o caminho vai colado; na conversa nativa, imagem vira anexo e o resto @caminho
            .on_drop(cx.listener(|this, p: &gpui::ExternalPaths, window, cx| this.soltar(p.paths(), window, cx)))
            .on_drop(cx.listener(|this, a: &crate::ide::ArrastoArquivo, window, cx| this.soltar(std::slice::from_ref(&a.caminho), window, cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            // numa janela do sistema, a janela é a própria conversa: sem borda nem sombra, o fundo é o da janela
            .when(self.fora.is_none(), |d| {
                d.rounded(px(8.)).border_1().border_color(c.borda).bg(c.fundo).shadow(vec![
                    BoxShadow { color: gpui::hsla(0., 0., 0., 0.42), offset: gpui::point(px(0.), px(12.)), blur_radius: px(32.), spread_radius: px(0.), inset: false },
                    BoxShadow { color: gpui::hsla(0., 0., 0., 0.3), offset: gpui::point(px(0.), px(2.)), blur_radius: px(6.), spread_radius: px(0.), inset: false },
                ])
            })
            .when(self.fora.is_some(), |d| d.bg(t.janela))
            .overflow_hidden()
            .text_color(c.texto)
            .text_size(px(13.))
            .child(self.barra(&t, cx))
            .child(self.ferramentas(&t, claude.is_some(), cx))
            .when(!tela_do_claude, |d| d.children(self.barra_busca(&t, cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pt(px(14.))
                    .px(px(16.))
                    .pb(px(18.))
                    .font_family(SharedString::from(t.fontes.editor.clone()))
                    .line_height(px(20.15))
                    .children(lista_no_fluxo.map(|l| div().flex_1().min_h_0().child(l))),
            )
            // o Claude num terminal daqui: a tela dele ocupa a janela (é a interface inteira do Claude Code)
            .when(tela_do_claude, |d| {
                d.children(claude.clone().map(|v| div().absolute().top(px(73.)).bottom_0().left_0().right_0().pt(px(10.)).pr(px(6.)).pb(px(6.)).pl(px(16.)).rounded_b(px(8.)).bg(c.fundo).child(v)))
            })
            // a conversa filtrada por cima da parte de cima do terminal (que fica vazia), encostada na parte viva
            .children(lista_sobre_o_claude.zip(altura_viva).map(|(l, h)| {
                div()
                    .absolute()
                    .top(px(73.))
                    .left_0()
                    .right_0()
                    // 6 px do fim do terminal + um respiro de uma linha antes da parte viva
                    .bottom(px(h + 6. + 12.))
                    .occlude()
                    .flex()
                    .flex_col()
                    .pt(px(14.))
                    .px(px(16.))
                    .pb(px(6.))
                    .font_family(SharedString::from(t.fontes.editor.clone()))
                    .line_height(px(20.15))
                    .child(div().flex_1().min_h_0().child(l))
            }))
            .when(self.na_aba_shell, |d| {
                let v = self.shell.as_ref().map(|(_, v)| v.clone());
                d.children(v.map(|v| div().absolute().top(px(73.)).bottom_0().left_0().right_0().pt(px(10.)).pr(px(6.)).pb(px(6.)).pl(px(16.)).rounded_b(px(8.)).bg(c.fundo).child(v)))
            })
            .child(if self.na_aba_shell || tela_do_claude {
                // com um terminal à vista, o rodapé da conversa sai (ele ocupa a janela toda)
                div().into_any_element()
            } else if self.nativa().is_some() {
                let pe = self.pe_nativo(&t, &c, window, cx);
                div().flex().flex_col().bg(t.tinta(0.02)).child(div().font_family(MONO_SISTEMA).child(self.status_nativo(&t, &c))).child(pe).into_any_element()
            } else if let Some(h) = &self.sessao_historico {
                let texto = texto_encerrada(h.fim.max(0), crate::escritorio::agora_ms());
                div()
                    .font_family(MONO_SISTEMA)
                    .flex()
                    .items_center()
                    .gap(px(7.5))
                    .pt(px(8.))
                    .px(px(16.))
                    .pb(px(20.))
                    .bg(t.tinta(0.02))
                    .text_size(px(12.5))
                    .text_color(c.dim)
                    .child("■")
                    .child(texto)
                    .into_any_element()
            } else {
                div().font_family(MONO_SISTEMA).child(self.pe(&t, &c)).into_any_element()
            })
            .children(self.menu_sino(&t, cx))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn agente(id: &str, sala: &str, status: &str, inicio: i64) -> AgentInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": "main", "roomId": sala, "name": format!("Conversa {id}"), "look": "f", "role": "Agente principal",
            "sessionId": id, "account": "acc", "status": status, "statusSince": 0, "startedAt": inicio, "lastEventAt": 0,
            "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
        }))
        .unwrap()
    }

    fn pty(agente: &str, shell: bool, saiu: bool) -> PtyInfo {
        serde_json::from_value(serde_json::json!({
            "id": format!("p-{agente}-{shell}"), "agentId": agente, "shell": shell, "resumed": null, "fromAgent": null,
            "forkedFrom": null, "exitedAt": if saiu { serde_json::json!(5) } else { serde_json::Value::Null }, "exitCode": null
        }))
        .unwrap()
    }

    #[test]
    fn abas_sao_os_terminais_vivos_da_mesma_sala_na_ordem_em_que_comecaram() {
        let agentes = vec![
            agente("bifurcada", "/loja", "working", 300),
            agente("original", "/loja", "idle", 100),
            agente("de-fora", "/loja", "working", 50),
            agente("outra-sala", "/app", "working", 10),
            agente("parada", "/loja", "offline", 20),
            agente("encerrada", "/loja", "idle", 30),
        ];
        let ptys = vec![pty("bifurcada", false, false), pty("original", false, false), pty("outra-sala", false, false), pty("parada", false, false), pty("encerrada", false, true), pty("de-fora", true, false)];
        let ids = |a: &AgentInfo| abas_da_sala(a, &agentes, &ptys).into_iter().map(|x| x.id).collect::<Vec<_>>();
        assert_eq!(ids(&agentes[0]), ["original", "bifurcada"]);
        // o agente à vista entra mesmo sem terminal aqui (uma sessão de fora aberta na janela)
        assert_eq!(ids(&agentes[2]), ["de-fora", "original", "bifurcada"]);
        assert_eq!(ids(&agentes[3]), ["outra-sala"]);
        // a bifurcação tem o mesmo título: ganha um número
        let mut iguais = agentes.clone();
        iguais[0].name = iguais[1].name.clone();
        let abas = abas_da_sala(&iguais[0], &iguais, &ptys);
        assert_eq!(abas.iter().map(|a| a.numero).collect::<Vec<_>>(), [None, Some(2)]);
    }

    fn tool(id: &str) -> TerminalEntry {
        TerminalEntry::Tool { id: id.into(), at: 0, tool: "Bash".into(), title: "Bash(ls)".into(), input: Some("ls".into()), input_kind: Some(InputKind::Command), perguntas: vec![] }
    }
    fn res(id: &str) -> TerminalEntry {
        TerminalEntry::Result { id: format!("{id}:r"), at: 0, tool_use_id: id.into(), text: "ok".into(), error: false, truncated: false }
    }
    fn user(id: &str) -> TerminalEntry {
        TerminalEntry::User { id: id.into(), at: 0, text: "oi".into() }
    }
    fn asst(id: &str) -> TerminalEntry {
        TerminalEntry::Assistant { id: id.into(), at: 0, text: "x".into() }
    }

    #[test]
    fn resultado_junta_na_ferramenta_e_avulso_fica_sozinho() {
        let mut l = Log::default();
        l.push(&[tool("t1"), res("t1"), res("t9")]);
        assert_eq!(l.itens.len(), 2);
        assert!(matches!(&l.itens[0], Item::Ferramenta { result: Some(_), .. }));
        assert!(matches!(&l.itens[1], Item::Avulso { .. }));
        // repetido não entra de novo
        l.push(&[tool("t1")]);
        assert_eq!(l.itens.len(), 2);
    }

    #[test]
    fn so_prompts_mostra_a_resposta_final_de_cada_turno() {
        let mut l = Log::default();
        l.push(&[user("u1"), asst("a1"), tool("t1"), res("t1"), asst("a2"), user("u2"), asst("a3")]);
        let fica = final_answer_keys(&l.itens);
        let vis: Vec<&str> = l.itens.iter().filter(|it| item_visivel(it, Filtro::Prompts, &fica)).map(|it| it.key()).collect();
        assert_eq!(vis, vec!["user:u1", "assistant:a2", "user:u2", "assistant:a3"]);
    }

    #[test]
    fn previa_recolhe_so_com_tres_linhas_a_mais() {
        let oito = (1..=8).map(|i| i.to_string()).collect::<Vec<_>>().join("\n");
        assert!(!split_preview(&oito, 6, 1200).recolhido);
        let nove = (1..=9).map(|i| i.to_string()).collect::<Vec<_>>().join("\n");
        let p = split_preview(&nove, 6, 1200);
        assert!(p.recolhido);
        assert_eq!(p.linhas_escondidas, 3);
        assert_eq!(more_label(3), "… +3 linhas");
    }

    #[test]
    fn titulo_e_entrada_da_ferramenta() {
        assert_eq!(split_tool_title("Bash(npm test)"), ("Bash".to_string(), "(npm test)".to_string()));
        assert_eq!(split_tool_title("Pensando alto"), ("Pensando alto".to_string(), String::new()));
        assert!(!show_tool_input("Bash(ls)", Some("ls"), Some(InputKind::Command)));
        assert!(show_tool_input("Bash(ls)", Some("ls\npwd"), Some(InputKind::Command)));
    }

    #[test]
    fn respostas_das_perguntas() {
        let r = respostas_do_resultado(r#"User has answered: "Cor?"="Verde", "Tam?"="P, M""#);
        assert_eq!(r.get("Cor?").map(String::as_str), Some("Verde"));
        assert_eq!(r.get("Tam?").map(String::as_str), Some("P, M"));
    }
}
