//! A janela da conversa (port de `client/src/ui/terminal.ts` e `termtools.ts`): a conversa da sessão reconstruída do
//! transcript, com o filtro "Tudo / Só prompts / Sem ferramentas", as ferramentas com o resultado embaixo ("⎿"), os
//! textos longos recolhidos ("… +N linhas") e o rodapé com o estado do agente.

use crate::escritorio::{Escritorio, Fonte};
use crate::janela_movel::{Arrasto, Caixa, Nada, Pegada};
use crate::lugar_conversa::Lugar;
use crate::markdown::{self, CoresMd};
use crate::modelo;
use crate::tema::{cor, Tema};
use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, list, px, svg, AnyElement, App, BoxShadow, Context, FontWeight, Hsla, InteractiveElement, IntoElement, FollowMode, ListAlignment, ListState, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use gpui::{AnimationExt, AppContext, Entity, KeyDownEvent, Subscription};
use terminal::TerminalView;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use nucleo::tipos::{AgentInfo, AgentStatus, InputKind, NativoEstado, PerguntaDaConversa, PtyInfo, SystemLevel, TerminalEntry};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

// a barra embaixo da caixa da conversa nativa (como a da extensão do VS Code) e o microfone do ditado
mod barra_caixa;
#[cfg(test)]
mod testes_barra_caixa;
mod menu_abas;
mod paineis;
#[cfg(test)]
mod testes_paineis;
// ↑/↓ na caixa: os prompts já digitados nesta conversa e no projeto
mod setas;
// "Tentando de novo…" e "Limite de uso…" em cima da caixa da conversa nativa
mod avisos;
// a fila do app: o que vai com o Claude trabalhando espera aqui (mandar agora, editar, tirar)
mod fila;
#[cfg(test)]
mod testes_fila;
#[cfg(test)]
mod testes_claude_novo;
// Enter ou Ctrl+Enter para enviar (a preferência)
mod enviar_tecla;
// a sugestão de próximo pedido na caixa vazia (o `prompt_suggestion` do Claude Code) e o Tab que a aceita
mod proximo_pedido;
#[cfg(test)]
mod testes_proximo_pedido;
// Ctrl+Alt+↑/↓ entre os seus prompts e o foco na caixa (os atalhos da conversa)
mod navegar;
mod shells;
mod claude_novo;
// o caminho de uma edição ou leitura abre na IDE (o diff, ou o arquivo na linha)
mod abrir_ferramenta;
#[cfg(test)]
mod testes_abrir_ferramenta;
#[cfg(test)]
mod testes_setas;
#[cfg(test)]
mod testes_rolagem;
#[cfg(test)]
mod de_teste;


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
#[cfg(not(windows))]
fn mono_sistema<E: Styled>(e: E) -> E {
    e.font_family("Adwaita Mono")
}

/// No Windows, a Consolas não tem as marcas (⏺ ⎿ ✻): sem reservas, o substituto automático pega a fonte de emoji e o ⏺
/// vira o ícone colorido de "gravar". A Segoe UI Symbol tem as marcas em preto e branco.
#[cfg(windows)]
fn mono_sistema<E: Styled>(e: E) -> E {
    e.font(gpui::Font {
        family: "Consolas".into(),
        features: gpui::FontFeatures::default(),
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec!["Cascadia Mono".into(), "Segoe UI Symbol".into()])),
        weight: FontWeight::NORMAL,
        style: gpui::FontStyle::Normal,
    })
}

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

/// A lista da conversa: de baixo para cima, seguindo o fim enquanto ele está à vista (rolar para cima para de
/// seguir; voltar ao fim segue de novo).
fn lista_que_segue_o_fim() -> ListState {
    let l = ListState::new(0, ListAlignment::Bottom, px(800.));
    l.set_follow_mode(FollowMode::Tail);
    l
}

/// O que mudou entre a lista de antes e a de agora: os itens que ficaram no lugar mas mudaram por dentro (a
/// ferramenta que recebeu o resultado) e o primeiro índice em que a sequência deixa de ser a mesma (daí em diante, o
/// trecho é trocado).
pub fn diferenca(antes: &[Item], agora: &[Item]) -> (Vec<usize>, usize) {
    let desde = antes.iter().zip(agora).position(|(a, b)| a.key() != b.key()).unwrap_or(antes.len().min(agora.len()));
    let com_resultado = |it: &Item| matches!(it, Item::Ferramenta { result: Some(_), .. });
    let mudados = (0..desde).filter(|&i| com_resultado(&antes[i]) != com_resultado(&agora[i])).collect();
    (mudados, desde)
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

/// O filtro, o rótulo e a dica (traduzidos com `traducao::traduzir` ao mostrar).
pub const FILTROS: [(Filtro, &str, &str); 3] = [
    (Filtro::Tudo, tm!("Tudo"), tm!("Toda a conversa")),
    (Filtro::Prompts, tm!("Só prompts"), tm!("Só os seus prompts e as respostas finais do agente")),
    (Filtro::SemFerramentas, tm!("Sem ferramentas"), tm!("Esconde as ferramentas e os resultados")),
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
        return tr!("… mostrar tudo").into();
    }
    trn!(escondidas, "… +{n} linha", "… +{n} linhas")
}

/// "Bash(npm test)" -> nome em destaque + argumentos.
pub fn split_tool_title(t: &str) -> (String, String) {
    if let Some(i) = t.find('(')
        && i > 0 && t.ends_with(')') && !t[..i].chars().any(char::is_whitespace) {
            return (t[..i].to_string(), t[i..].to_string());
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
    let Some(a) = a.filter(|a| a.status != AgentStatus::Offline) else { return r(TipoRodape::Encerrado, tr!("Sessão encerrada"), None) };
    if a.status == AgentStatus::Done && a.fork {
        return r(TipoRodape::Ocioso, tr!("Fork parado · responde de novo se receber outra mensagem"), None);
    }
    if a.status == AgentStatus::Done {
        return r(TipoRodape::Encerrado, tr!("Subagente concluído · sessão encerrada"), None);
    }
    if let Some(w) = modelo::shell_wait_in(a, agentes, agora) {
        let rotulo = w.main.as_ref().map(|m| m.label.trim().to_string()).filter(|s| !s.is_empty());
        let mais = if w.jobs.len() > 1 { format!(" (+{})", w.jobs.len() - 1) } else { String::new() };
        let texto = match rotulo {
            Some(l) => trf!("Esperando o shell: {rotulo}", rotulo = format!("{l}{mais}")),
            None => tr!("Esperando o shell terminar").into(),
        };
        return Rodape { tipo: TipoRodape::Shell, texto, desde: Some(w.since) };
    }
    match a.status {
        AgentStatus::Working => {
            let act = a.activity.as_ref().map(|x| x.text.trim().trim_end_matches('…').trim_end_matches('.').to_string()).filter(|s| !s.is_empty());
            Rodape { tipo: TipoRodape::Trabalhando, texto: format!("{}…", act.unwrap_or_else(|| tr!("Trabalhando").into())), desde: Some(a.status_since) }
        }
        AgentStatus::Waiting => {
            let t = a.waiting_for.as_ref().map(|w| trf!("Esperando você: {w}", w)).unwrap_or_else(|| tr!("Esperando você").into());
            let texto = if a.permission.is_some() { t } else { trf!("{t} · responda no Claude Code: este pedido não chegou ao Office ou passou do tempo de espera", t) };
            Rodape { tipo: TipoRodape::Esperando, texto, desde: Some(a.status_since) }
        }
        _ => r(TipoRodape::Ocioso, tr!("Aguardando o próximo prompt"), None),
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
/// O agente com a sessão do Claude aberta aqui que já acabou (Ctrl+C duas vezes, /exit) está parado: o id dele leva o
/// PID do processo que saiu. O escritório só vê isso no ciclo seguinte; até lá a conversa mostraria o agente vivo, sem
/// terminal daqui, com "Assumir daqui" e "Encerrar" para uma sessão que não existe mais.
fn parado_se_saiu_daqui(agente: Option<AgentInfo>, ptys: &[PtyInfo]) -> Option<AgentInfo> {
    let mut a = agente?;
    let deste = |p: &&PtyInfo| p.agent_id == a.id && !p.shell;
    if a.status != AgentStatus::Offline && !ptys.iter().filter(deste).any(|p| p.exited_at.is_none()) && ptys.iter().filter(deste).any(|p| p.exited_at.is_some()) {
        a.status = AgentStatus::Offline;
    }
    Some(a)
}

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

/// Abre um agente (pelo id) em outro lugar: a conversa dele, ou mais uma janela.
pub type AbrirAgente = Rc<dyn Fn(String, &mut App)>;

/// Separa a conversa da principal, ou a devolve para dentro (com o agente, se houver).
pub type AoSeparar = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

/// A caixa da conversa mudou.
pub type AoMudarCaixa = Rc<dyn Fn(&mut App)>;

/// A pasta (e a conta) do terminal comum novo do painel: a do projeto aberto na IDE.
pub type PastaNova = Rc<dyn Fn(&App) -> (String, Option<String>)>;

/// Um botão pequeno com texto, ao lado de um aviso.
fn botao_do_aviso(id: &'static str, rotulo: &'static str, t: &Tema) -> gpui::Stateful<gpui::Div> {
    let hover = t.el_hover;
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .px(px(10.))
        .py(px(4.))
        .rounded(px(6.))
        .border_1()
        .border_color(t.linha_forte)
        .bg(t.el_fundo)
        .text_size(px(12.5))
        .text_color(t.texto)
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .child(rotulo)
}

/// Leva a sessão do agente para outro lugar (o "Mover para" da barra).
pub type AoMover = Rc<dyn Fn(String, Lugar, &mut App)>;

/// "Ver" no histórico da pasta: a conversa só para ler (a principal decide onde).
pub type AoVerHistorico = Rc<dyn Fn(nucleo::historico::SessaoRecente, &mut App)>;

/// "Renomear sessão…" no menu da aba: o agente e onde abrir o campo (px da janela).
pub type AoRenomearSessao = Rc<dyn Fn(String, f32, f32, &mut Window, &mut App)>;

/// "Revelar no escritório" no menu da aba: o agente.
pub type AoRevelar = Rc<dyn Fn(String, &mut App)>;

/// A sessão de um agente arrastada de outro lugar caiu no painel: qual e antes de qual aba ela entra (`None`: no fim).
pub type AoReceber = Rc<dyn Fn(crate::painel::Aba, Option<crate::painel::Aba>, &mut App)>;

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
    pub ao_fechar: Option<crate::menu::AoClicar>,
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
    /// O que foi mandado por esta caixa nesta execução (agente, hora, texto): entra no ↑ antes de o transcript ter.
    historico: Vec<(Option<String>, i64, String)>,
    /// O passeio do ↑/↓ em andamento (com o rascunho).
    percurso: Option<setas::Percurso>,
    erro: Option<String>,
    /// Quantas linhas a lista tinha com a resposta ao vivo (para recontar quando ela aparece ou some).
    com_ao_vivo: bool,
    /// As respostas marcadas no cartão de perguntas (o id do pedido e as respostas por pergunta).
    marcadas: (String, crate::nativo_ui::Marcadas),
    /// A pergunta à vista no cartão de várias perguntas (a aba; vale para o pedido de `marcadas`). Nada: a primeira sem
    /// resposta.
    aba_pergunta: Option<usize>,
    // ---- terminais
    /// A pasta e a conta do agente.
    pub cwd: Option<String>,
    pub conta: Option<String>,
    /// O Claude no modo terminal: o terminal de verdade no rodapé (id do pty, vista).
    term_rodape: Option<(String, Entity<TerminalView>)>,
    /// Os terminais comuns (shells) do painel, na ordem em que abriram, e o que está à vista no lugar da sessão do
    /// Claude (`conversa/shells.rs`).
    shells: Vec<shells::ShellAberto>,
    shell_atual: Option<String>,
    /// A pasta do terminal comum novo (o "+" e o Ctrl+J com o painel vazio).
    pub pasta_nova: Option<PastaNova>,
    /// Quando a conversa nasceu: os terminais guardados que não reaparecem em 20 s saem das abas.
    nasceu: std::time::Instant,
    /// A conversa passou a mostrar outra sessão: a caixa troca para o rascunho dela no próximo desenho.
    trocar_rascunho: bool,
    /// O Claude Code atualizado depois que a sessão abriu (`conversa/claude_novo.rs`).
    claude_novo: claude_novo::ClaudeNovo,
    /// As abas da barra (os terminais da sala); com uma só, a barra mostra só o nome.
    abas: Vec<AbaDaSala>,
    // ---- o lugar e o painel embaixo da IDE
    /// Onde ela está (`lugar_conversa`). Encaixada embaixo da IDE (como o painel de terminal do VS Code), as abas são as
    /// abertas nela (`painel`), de qualquer sala, e não as da sala do agente; numa aba do editor ou solta, as da sala.
    pub lugar: Lugar,
    /// As abas do painel, na ordem em que abriram (as sessões do Claude; guardadas no `interface.json`).
    pub painel: Vec<crate::painel::Aba>,
    /// Arrastando uma aba do painel: qual e onde ela cai se soltar agora; `recebendo`: a sessão arrastada de outro
    /// lugar (a aba do editor, a janela solta) está por cima do painel (ele fica marcado).
    arrasto_painel: Option<crate::painel::Aba>,
    alvo_painel: Option<crate::painel::Alvo>,
    recebendo: bool,
    /// O próximo quadro põe o foco no terminal à vista (a aba escolhida, o painel reaberto).
    focar_pendente: bool,
    avatares: crate::avatar::Avatares,
    escala: f32,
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
    /// O termo da última busca: o Enter no campo também avisa "mudou" com o mesmo texto, e aí a busca não recomeça.
    termo_buscado: String,
    _sub_busca: Option<Subscription>,
    /// O menu aberto no rodapé nativo ("modo", "modelo" ou "agentes").
    menu: Option<&'static str>,
    /// A barra da caixa da conversa nativa e o ditado (`conversa/barra_caixa.rs`).
    barra: barra_caixa::Barra,
    /// Abre a conversa de outro agente (a sessão nova de Bifurcar, Assumir ou Continuar). Sem ele (janela separada),
    /// a própria janela passa a acompanhar o agente novo.
    pub ao_abrir_agente: Option<AbrirAgente>,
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
    /// Textos para colar na caixa assim que ela existir (as menções vindas da IDE), na ordem.
    colar_pendente: Vec<String>,
    /// O campo do motivo aberto no cartão do pedido (recusar com motivo; no plano, continuar planejando): o id do
    /// pedido, o campo e o Enter dele.
    recusa: Option<(String, Entity<gpui_kit::component::input::InputState>, Subscription)>,
    /// O campo do "Outro" aberto no cartão de perguntas: o id do pedido, a pergunta, o campo e o Enter dele.
    campo_outro: Option<(String, usize, Entity<gpui_kit::component::input::InputState>, Subscription)>,
    /// As sugestões abertas na caixa ("/" comandos, "@" arquivos) e a rolagem delas (a escolhida fica à vista).
    sug: Option<Sugestoes>,
    /// A sugestão de próximo pedido que você dispensou mandando outra coisa (`conversa/proximo_pedido.rs`).
    sugestao_dispensada: Option<String>,
    rolagem_sug: gpui::ScrollHandle,
    /// Aviso embaixo da caixa (um comando que só existe no terminal), até a próxima mensagem.
    aviso: Option<String>,
    /// O aviso vem com o botão "Abrir no terminal".
    aviso_do_terminal: bool,
    /// O painel de um comando (`/mcp`, `/status`…), em cima da caixa (`conversa/paineis.rs`), e a vez dele.
    comando_aberto: Option<paineis::PainelAberto>,
    vez_painel: u64,
    /// Os arquivos da pasta da sessão para o "@" (pasta, quando leu, a lista) e se está lendo.
    arquivos_sessao: Option<(String, std::time::Instant, Rc<Vec<String>>)>,
    lendo_arquivos: bool,
    /// Uma sessão encerrada do histórico mostrada aqui (no lugar de um agente).
    pub sessao_historico: Option<SessaoHistorico>,
    /// Imagens coladas ou soltas para a próxima mensagem (o envio e a miniatura).
    anexos: Vec<(sessoes::Imagem, std::sync::Arc<gpui::Image>)>,
    /// As mensagens mandadas com o Claude trabalhando, seguras no app até o turno acabar (`conversa/fila.rs`).
    /// Uma mensagem saindo: a caixa e os anexos só se limpam quando ela sai (e outro Enter não a manda de novo).
    enviando: bool,
    /// Separar (na principal) / voltar para dentro (na separada).
    pub ao_separar: Option<AoSeparar>,
    /// Abrir este agente em mais uma janela.
    pub ao_outra_janela: Option<AbrirAgente>,
    /// O sino: ir à conversa de outro agente que precisa de você, sem trocar a desta janela.
    pub ao_atender: Option<AbrirAgente>,
    /// A caixa mudou (devolvida ao lugar, maximizada): a principal guarda.
    pub ao_mudar_caixa: Option<AoMudarCaixa>,
    /// "Nova sessão no terminal" no painel de baixo vazio.
    pub ao_nova_no_painel: Option<AoMudarCaixa>,
    /// "Mover para" (a aba do editor, o painel de baixo, a janela solta) e a sessão arrastada para o painel
    /// (`lugar_conversa.rs`; a principal faz).
    pub ao_mover: Option<AoMover>,
    pub ao_receber: Option<AoReceber>,
    // ---- o botão direito nas abas (`conversa/menu_abas.rs`)
    /// O menu aberto (do botão direito numa aba) e o foco dele (o Esc fecha).
    menu_aba: Option<(crate::menu::Menu, gpui::FocusHandle)>,
    /// O foco do menu que acabou de fechar: se o teclado ainda estiver nele, volta ao terminal à vista.
    foco_do_menu: Option<gpui::FocusHandle>,
    /// "Renomear sessão…" e "Revelar no escritório" do menu da aba de uma sessão (a principal faz).
    pub ao_renomear_sessao: Option<AoRenomearSessao>,
    pub ao_revelar: Option<AoRevelar>,
    /// O histórico de conversas da pasta (o relógio da barra, como o da extensão do VS Code) e o "Ver" dele.
    historico_pasta: Option<(Entity<crate::historico_pasta::HistoricoPasta>, Subscription)>,
    pub ao_ver_historico: Option<AoVerHistorico>,
    // ---- a faixa das abas
    /// A faixa das abas do painel rola de lado; a aba ativa e a largura da faixa no último quadro (mudando uma ou
    /// outra, a ativa volta a aparecer).
    rolagem_faixa: gpui::ScrollHandle,
    faixa_rolada: Option<crate::painel::Aba>,
    largura_faixa: f32,
    /// Nos testes, as pastas das contas (com um `history.jsonl` falso) no lugar das do escritório.
    #[cfg(test)]
    pub pastas_claude_de_teste: Option<Vec<std::path::PathBuf>>,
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
    use chrono::Datelike;
    let (Some(d), Some(h)) = (chrono::Local.timestamp_millis_opt(at).single(), chrono::Local.timestamp_millis_opt(agora).single()) else { return tr!("Sessão encerrada").into() };
    let hora = d.format("%H:%M").to_string();
    match (h.date_naive() - d.date_naive()).num_days() {
        0 => trf!("Sessão encerrada às {hora}", hora),
        1 => trf!("Sessão encerrada ontem às {hora}", hora),
        _ => trf!("Sessão encerrada em {dia} às {hora}", dia = traducao::dia_mes(d.day(), d.month()), hora),
    }
}

/// As sugestões da caixa: comandos ("/" no começo) ou arquivos (depois de "@").
pub struct Sugestoes {
    pub comando: bool,
    /// O trecho do gatilho (bytes) que a escolha substitui.
    pub inicio: usize,
    pub fim: usize,
    pub itens: Vec<Sugestao>,
    pub i: usize,
}

/// Uma linha das sugestões.
#[derive(Clone, Debug, PartialEq)]
pub struct Sugestao {
    /// O que entra na caixa.
    pub valor: String,
    /// O que aparece (o "/nome" ou o arquivo) e, ao lado, os argumentos esperados (apagados).
    pub rotulo: String,
    pub argumentos: Option<String>,
    pub detalhe: Option<String>,
    /// Um comando sem argumentos: o Enter já manda (o Tab só completa).
    pub executa: bool,
    /// Só existe no terminal do Claude Code.
    pub so_terminal: bool,
}

const ARQUIVOS_MS: u64 = 60_000;
const IMAGEM_MAX: usize = 7_864_320;
const ANEXOS_MAX: usize = 8;
/// Quantos comandos o menu de "/" mostra (rola).
const COMANDOS_MAX: usize = 80;

/// O que o cursor está digitando: um comando (só no começo da mensagem) ou um arquivo depois de "@".
pub fn gatilho(texto: &str, cursor: usize) -> Option<(bool, usize, usize, String)> {
    let antes = texto.get(..cursor)?;
    if let Some(r) = antes.strip_prefix('/')
        && !r.contains(char::is_whitespace) && !r.contains('/') {
            return Some((true, 0, cursor, r.to_string()));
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

/// Comandos que casam (no nome ou num apelido): começo do nome primeiro, depois apelido, depois no meio do nome ou na
/// descrição; na ordem da sessão.
pub fn filtrar_comandos(cmds: &[nucleo::tipos::NativoComando], termo: &str) -> Vec<nucleo::tipos::NativoComando> {
    let t = termo.to_lowercase();
    let nome = |c: &nucleo::tipos::NativoComando| c.name.to_lowercase();
    let nivel = |c: &nucleo::tipos::NativoComando| -> Option<u8> {
        if nome(c).starts_with(&t) {
            Some(0)
        } else if c.aliases.iter().any(|a| a.to_lowercase().starts_with(&t)) {
            Some(1)
        } else if t.is_empty() {
            None
        } else if nome(c).contains(&t) {
            Some(2)
        } else if t.chars().count() >= 3 && c.description.to_lowercase().contains(&t) {
            Some(3)
        } else {
            None
        }
    };
    let mut v: Vec<(u8, usize, &nucleo::tipos::NativoComando)> = cmds.iter().enumerate().filter_map(|(i, c)| nivel(c).map(|n| (n, i, c))).collect();
    v.sort_by_key(|(n, i, _)| (*n, *i));
    v.into_iter().take(COMANDOS_MAX).map(|(_, _, c)| c.clone()).collect()
}

/// As linhas do menu de "/" para o que foi digitado depois da barra.
pub fn sugestoes_de_comandos(est: &NativoEstado, termo: &str) -> Vec<Sugestao> {
    // os que o app trata e o Claude não lista no modo SDK (como a extensão do VS Code)
    let mut cmds = est.comandos.clone();
    if est.remoto_disponivel && !cmds.iter().any(|c| c.name == "remote-control") {
        cmds.push(nucleo::tipos::NativoComando {
            name: "remote-control".into(),
            description: tr!("Liga e desliga o acesso pelo celular (app Claude ou claude.ai/code)").into(),
            argument_hint: None,
            aliases: vec!["rc".into()],
        });
    }
    for (nome, oque, argumento, apelidos) in crate::nativo_paineis::comandos_do_app() {
        if !cmds.iter().any(|c| c.name == nome) {
            cmds.push(nucleo::tipos::NativoComando { name: nome.into(), description: oque.into(), argument_hint: argumento.map(Into::into), aliases: apelidos.iter().map(|a| a.to_string()).collect() });
        }
    }
    filtrar_comandos(&cmds, termo)
        .into_iter()
        .map(|c| {
            let so_terminal = est.comandos_terminal.contains(&c.name) && !crate::nativo_paineis::comandos_do_app().iter().any(|(n, ..)| *n == c.name);
            let argumentos = c.argument_hint.clone().filter(|h| !h.trim().is_empty());
            let apelidos = if c.aliases.is_empty() { String::new() } else { format!(" (/{})", c.aliases.join(", /")) };
            let detalhe = format!("{}{apelidos}", c.description.lines().next().unwrap_or("").trim());
            Sugestao {
                valor: format!("/{}", c.name),
                rotulo: format!("/{}", c.name),
                executa: argumentos.is_none() && !so_terminal,
                argumentos,
                detalhe: (!detalhe.trim().is_empty()).then_some(detalhe),
                so_terminal,
            }
        })
        .collect()
}

/// Comandos do Claude Code que só existem na tela dele no terminal (não vêm na lista do modo SDK).
const SO_NO_TERMINAL: [&str; 12] =
    ["bug", "exit", "ide", "install-github-app", "keybindings", "login", "logout", "privacy-settings", "quit", "statusline", "terminal-setup", "vim"];

/// As novidades de cada versão do Claude Code (`/release-notes`).
const NOVIDADES: &str = "https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md";

/// Um comando com "/" que o app trata em vez de mandar ao Claude (como a extensão do VS Code).
#[derive(Clone, Debug, PartialEq)]
pub enum ComandoDoApp {
    /// `/model` sem argumento: abre o seletor de modelo.
    AbrirModelos,
    /// `/model <nome>`: troca pelo canal (o seletor mostra na hora).
    Modelo(String),
    /// `/help`: abre o menu dos comandos.
    Ajuda,
    /// `/remote-control`: liga ou desliga o acesso pelo celular.
    Remoto,
    /// `/mcp`, `/status`, `/memory`…: o painel na conversa (`conversa/paineis.rs`).
    Painel(crate::nativo_paineis::Painel),
    /// `/btw <pergunta>`: a pergunta de lado.
    DeLado(String),
    /// `/copy`: copia a última resposta.
    Copiar,
    /// `/resume`: o histórico de conversas da pasta.
    Retomar,
    /// `/add-dir [pasta]`: mais uma pasta para o Claude trabalhar (vazio = escolher).
    MaisPasta(String),
    /// `/release-notes`: abre no navegador.
    Novidades,
    /// De tela cheia, só no terminal: avisa e oferece "Abrir no terminal".
    SoNoTerminal(String),
}

/// O que fazer com a mensagem: `None` = mandar ao Claude como está (os comandos do modo SDK, as skills, os de plugins
/// e o texto comum).
pub fn comando_do_app(texto: &str, est: &NativoEstado) -> Option<ComandoDoApp> {
    let t = texto.trim();
    let resto = t.strip_prefix('/')?;
    let (nome, args) = match resto.split_once(char::is_whitespace) {
        Some((n, a)) => (n, a.trim()),
        None => (resto, ""),
    };
    if nome.is_empty() || nome.contains('/') {
        return None;
    }
    // o nome de verdade (um apelido vale como o comando)
    let lista = est.comandos.iter().find(|c| c.name == nome || c.aliases.iter().any(|a| a == nome));
    let canonico = lista.map(|c| c.name.as_str()).unwrap_or(nome);
    // o Claude Code não responde este comando na conversa (não o lista ou diz que é da tela dele)
    let fora = lista.is_none() || est.comandos_terminal.iter().any(|n| n == canonico);
    match canonico {
        "model" if args.is_empty() => Some(ComandoDoApp::AbrirModelos),
        "model" => Some(ComandoDoApp::Modelo(args.to_string())),
        "help" if lista.is_none() => Some(ComandoDoApp::Ajuda),
        "remote-control" | "rc" if lista.is_none() => Some(ComandoDoApp::Remoto),
        // na conversa, o Claude Code só responderia quantos servidores há
        "mcp" if args.is_empty() => Some(ComandoDoApp::Painel(crate::nativo_paineis::Painel::Mcp)),
        // os outros painéis: quando o Claude Code não responde o comando por conta própria (aí ele segue para o Claude)
        c if args.is_empty() && fora && let Some(p) = crate::nativo_paineis::painel_do_comando(c) => Some(ComandoDoApp::Painel(p)),
        "btw" if fora => Some(ComandoDoApp::DeLado(args.to_string())),
        "copy" if fora && args.is_empty() => Some(ComandoDoApp::Copiar),
        "resume" | "continue" if fora && args.is_empty() => Some(ComandoDoApp::Retomar),
        "add-dir" if fora => Some(ComandoDoApp::MaisPasta(args.trim_matches('"').to_string())),
        "release-notes" if fora => Some(ComandoDoApp::Novidades),
        // com argumentos, o que o painel não faz (ex.: /export arquivo) é com o terminal
        c if fora && c != "mcp" && crate::nativo_paineis::comandos_do_app().iter().any(|(n, _, _, a)| *n == c || a.contains(&c)) => Some(ComandoDoApp::SoNoTerminal(c.to_string())),
        c if est.comandos_terminal.iter().any(|n| n == c) => Some(ComandoDoApp::SoNoTerminal(c.to_string())),
        c if lista.is_none() && SO_NO_TERMINAL.contains(&c) => Some(ComandoDoApp::SoNoTerminal(c.to_string())),
        _ => None,
    }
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
    /// A janela separada: a primeira, com o "Voltar para dentro do Escritório", e que guarda o lugar das próximas.
    Separada,
    /// Uma das outras janelas. A conversa que a principal abre vai para a última usada, seja ela qual for.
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
            lista: lista_que_segue_o_fim(),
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
            percurso: None,
            erro: None,
            com_ao_vivo: false,
            marcadas: (String::new(), HashMap::new()),
            aba_pergunta: None,
            cwd: None,
            conta: None,
            term_rodape: None,
            shells: Vec::new(),
            shell_atual: None,
            pasta_nova: None,
            nasceu: std::time::Instant::now(),
            trocar_rascunho: false,
            claude_novo: Default::default(),
            abas: Vec::new(),
            lugar: Lugar::Janela,
            painel: Vec::new(),
            arrasto_painel: None,
            alvo_painel: None,
            recebendo: false,
            focar_pendente: false,
            avatares: Default::default(),
            escala: 1.,
            focado: None,
            confirmar: None,
            barra: Default::default(),
            busca: None,
            busca_aberta: false,
            ocorrencias: Vec::new(),
            ocorrencia: 0,
            termo_buscado: String::new(),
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
            colar_pendente: Vec::new(),
            recusa: None,
            campo_outro: None,
            sug: None,
            sugestao_dispensada: None,
            rolagem_sug: gpui::ScrollHandle::new(),
            aviso: None,
            aviso_do_terminal: false,
            comando_aberto: None,
            vez_painel: 0,
            sessao_historico: None,
            arquivos_sessao: None,
            lendo_arquivos: false,
            anexos: Vec::new(),
            enviando: false,
            ao_separar: None,
            ao_outra_janela: None,
            ao_atender: None,
            ao_mudar_caixa: None,
            ao_nova_no_painel: None,
            ao_mover: None,
            ao_receber: None,
            menu_aba: None,
            foco_do_menu: None,
            ao_renomear_sessao: None,
            ao_revelar: None,
            historico_pasta: None,
            ao_ver_historico: None,
            rolagem_faixa: gpui::ScrollHandle::new(),
            faixa_rolada: None,
            largura_faixa: 0.,
            #[cfg(test)]
            pastas_claude_de_teste: None,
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
        self.shell_atual = None;
        // o agente escolhido aparece e, no painel, ganha uma aba
        if self.encaixada() {
            self.abrir_aba(crate::painel::Aba::Claude(id.clone()), cx);
        }
        // outra sessão na mesma caixa (o painel de baixo): cada uma com o seu rascunho
        if self.caixa.is_some() && self.agente_id.as_deref() != Some(id.as_str()) {
            self.trocar_rascunho = true;
        }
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
        self.percurso = None;
        self.carregar(&[], false);
        self.sincronizar(cx);
        cx.notify();
        let Some(esc) = self.escritorio.clone() else { return };
        // a sessão de outra IA não tem transcript do Claude Code: só o terminal
        if nucleo::tipos::e_de_outra_ia(&id) {
            return;
        }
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

    /// A pasta onde a sessão roda (sem barra final): a de onde a conversa começou, mesmo levada para outra sala.
    pub fn pasta_id(&self) -> Option<String> {
        self.agente.as_ref().map(crate::modelo::pasta_do_agente)
    }

    /// Escreve o texto (a menção de um arquivo vinda da IDE) no lugar de digitar desta sessão: a caixa da conversa
    /// nativa ou o terminal do Claude. `false` se não há sessão daqui aberta.
    pub fn colar(&mut self, texto: String, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.pty.clone().filter(|p| p.exited_at.is_none()) else { return false };
        if p.nativo {
            self.colar_pendente.push(texto);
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
        self.percurso = None;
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

    /// Abre (ou fecha) o histórico de conversas da pasta desta sessão em `pos` (px da janela).
    pub fn alternar_historico_pasta(&mut self, pos: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        if self.historico_pasta.take().is_some() {
            cx.notify();
            return;
        }
        let (Some(pasta), Some(esc)) = (self.cwd.clone(), self.escritorio.clone()) else { return };
        let atual = self.agente.as_ref().map(|a| a.session_id.clone());
        let renomeia = self.fora.is_none() && self.ao_renomear_sessao.is_some();
        let h = crate::historico_pasta::HistoricoPasta::abrir(pasta, atual, esc, pos, renomeia, window, cx);
        let sub = cx.subscribe_in(&h, window, |this: &mut Conversa, _, p: &crate::historico_pasta::PedidoHistorico, window, cx| this.pedido_do_historico(p.clone(), window, cx));
        self.historico_pasta = Some((h, sub));
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn historico_pasta_de_teste(&self) -> Option<Entity<crate::historico_pasta::HistoricoPasta>> {
        self.historico_pasta.as_ref().map(|(h, _)| h.clone())
    }

    fn pedido_do_historico(&mut self, p: crate::historico_pasta::PedidoHistorico, window: &mut Window, cx: &mut Context<Self>) {
        use crate::historico_pasta::PedidoHistorico as P;
        self.historico_pasta = None;
        match p {
            P::AbrirAgente(id) => {
                if self.agente_id.as_deref() == Some(id.as_str()) {
                    if self.claude_na_tela() {
                        self.focar_claude(window, cx);
                    }
                } else {
                    // onde ele já está ou, de preferência, no mesmo lugar desta (como o Bifurcar)
                    self.abrir_agente(id, cx);
                }
            }
            P::Ver(s) => match self.ao_ver_historico.clone() {
                Some(f) if self.fora.is_none() => cx.defer(move |cx| f(s, cx)),
                _ => self.mostrar_sessao(crate::historico_pasta::sessao_historico(&s), cx),
            },
            P::Renomear { agente, x, y } => {
                if let Some(f) = self.ao_renomear_sessao.clone() {
                    window.defer(cx, move |w, cx| f(agente, x, y, w, cx));
                }
            }
            P::Fechar => {}
        }
        cx.notify();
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
        let agente = parado_se_saiu_daqui(snap.agents.iter().find(|a| a.id == id).cloned(), &snap.ptys);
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

    /// O sino: leva à conversa do agente que chamou, onde ela já está aberta (ou numa janela dela).
    fn atender(&mut self, id: String, cx: &mut Context<Self>) {
        match self.ao_atender.clone() {
            // depois deste update: quem atende lê as conversas de todas as janelas
            Some(f) => cx.defer(move |cx| f(id, cx)),
            None => self.abrir_agente(id, cx),
        }
    }

    /// A sessão do Claude à vista (no lugar do terminal comum que estiver na frente), com o teclado nela.
    pub fn voltar_a_sessao(&mut self, cx: &mut Context<Self>) {
        if self.shell_atual.take().is_some() {
            self.focado = None;
        }
        self.pedir_foco(cx);
    }

    /// Uma ação de sessão sobre este agente (Bifurcar, Assumir, Encerrar, Continuar), numa thread de fundo; as que abrem
    /// uma sessão nova levam a janela até ela.
    fn acao_do_agente(&mut self, qual: &'static str, cx: &mut Context<Self>) {
        let Some(a) = self.agente.clone() else { return };
        // Assumir e Encerrar pedem um segundo clique
        if matches!(qual, "assumir" | "encerrar") {
            let ok = self.confirmar.is_some_and(|(q, ate)| q == qual && std::time::Instant::now() < ate);
            if !ok {
                self.confirmar = Some((qual, std::time::Instant::now() + std::time::Duration::from_secs(3)));
                cx.notify();
                return;
            }
        }
        self.acao_em(qual, a.id, cx);
    }

    /// A ação de sessão sobre o agente `id` (o da barra ou o de uma aba, pelo menu dela), já confirmada.
    fn acao_em(&mut self, qual: &'static str, id: String, cx: &mut Context<Self>) {
        let Some(s) = self.sessoes_do_app(cx) else {
            self.msg = Some((tr!("As sessões só abrem com o app lendo o ~/.claude (sem os modos de desenvolvimento).").into(), true));
            cx.notify();
            return;
        };
        self.confirmar = None;
        self.msg = Some((
            match qual {
                "bifurcar" => tr!("Bifurcando…"),
                "assumir" => tr!("Assumindo…"),
                "encerrar" => tr!("Encerrando…"),
                _ => tr!("Continuando…"),
            }
            .into(),
            false,
        ));
        cx.notify();
        let nucleo = self.escritorio.as_ref().and_then(|e| match &e.read(cx).fonte {
            Fonte::Nucleo(n, _, _) => Some(n.clone()),
            _ => None,
        });
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let a = sessoes::Abrir::default();
                    match qual {
                        "bifurcar" => s.bifurcar(&id, a).map(Some),
                        "assumir" => s.assumir(&id, a).map(Some),
                        "encerrar" => s.encerrar_agente(&id).map(|_| None),
                        _ => {
                            let r = s.retomar(&id, a);
                            // a sessão acabou antes da primeira mensagem e abriu uma nova: o parado vazio sai da sala
                            if let (Ok(p), Some(n)) = (&r, nucleo)
                                && p.resumed.is_none()
                                && let Ok(mut n) = n.lock()
                            {
                                n.remover(&id);
                            }
                            r.map(Some)
                        }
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
                    Err(e) => Some((trf!("Não deu: {e}", e = e.mensagem), true)),
                };
                // a sessão nova (bifurcada, assumida ou retomada) passa a ser a conversa mostrada; numa aba do editor, a
                // assumida e a retomada ficam na mesma aba (é a mesma conversa), a bifurcada abre outra
                if let Some(agente) = nova {
                    if c.lugar == Lugar::Editor && qual != "bifurcar" {
                        c.seguir(agente, cx);
                    } else {
                        c.abrir_agente(agente, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// O Claude no modo terminal (pty que não é nativo): a vista do terminal de verdade, criada uma vez por pty.
    fn terminal_do_rodape(&mut self, cx: &mut Context<Self>) -> Option<Entity<TerminalView>> {
        let p = self.pty.as_ref().filter(|p| !p.nativo && !p.shell && p.exited_at.is_none())?.clone();
        if let Some((id, v)) = &self.term_rodape
            && *id == p.id
        {
            return Some(v.clone());
        }
        let s = self.sessoes.clone()?;
        if self.term_rodape.as_ref().is_none_or(|(id, _)| *id != p.id) {
            let vista = crate::terminal_ui::abrir(s, p.id.clone(), Some(p.cwd.clone()).filter(|c| !c.is_empty()).or_else(|| self.cwd.clone()), cx);
            let so_viva = self.filtro_efetivo() != Filtro::Tudo;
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

    /// Os testes da interface põem um terminal (sem processo) no lugar do Claude.
    #[cfg(test)]
    pub fn por_terminal_de_teste(&mut self, id: String, vista: Entity<TerminalView>) {
        self.term_rodape = Some((id, vista));
    }

    /// A sessão à vista é de outra IA (o Codex CLI, o `agy`... no lugar do Claude Code)? Dela só vale o terminal: sem
    /// os filtros (a conversa lida do transcript), o histórico da pasta, retomar, bifurcar, assumir e trocar de modo.
    pub(crate) fn de_outra_ia(&self) -> Option<&nucleo::tipos::OutraIa> {
        self.pty.as_ref().and_then(|p| p.outra_ia.as_ref()).or_else(|| self.agente.as_ref().and_then(|a| a.outra_ia.as_ref()))
    }

    /// O filtro que vale: numa sessão de outra IA, sempre "Tudo" (a tela inteira dela).
    pub(crate) fn filtro_efetivo(&self) -> Filtro {
        if self.de_outra_ia().is_some() { Filtro::Tudo } else { self.filtro }
    }

    /// A tela do Claude (um terminal daqui, vivo) está à vista no lugar da conversa lida?
    fn claude_na_tela(&self) -> bool {
        self.term_rodape.is_some() && self.pty.as_ref().is_some_and(|p| !p.nativo && !p.shell && p.exited_at.is_none())
    }

    /// Com um filtro ligado, a tela do Claude mostra só a parte viva (a caixa de digitar e o que vem com ela) e a
    /// conversa filtrada, lida do transcript, aparece em cima dela; em "Tudo", a tela inteira do Claude.
    fn aplicar_filtro_no_claude(&mut self, cx: &mut Context<Self>) {
        let so_viva = self.filtro_efetivo() != Filtro::Tudo;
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
        let em_foco = |v: &Entity<TerminalView>| v.read(cx).focus_handle(cx).is_focused(window);
        self.term_rodape.iter().any(|(_, v)| em_foco(v)) || self.shells.iter().any(|s| em_foco(&s.vista))
    }

    /// As sessões do app: as do agente ou, sem agente, as do escritório.
    fn sessoes_do_app(&self, cx: &App) -> Option<sessoes::Sessoes> {
        self.sessoes.clone().or_else(|| self.escritorio.as_ref().and_then(|e| e.read(cx).sessoes()))
    }

    /// Põe a aba no painel e avisa a principal (que guarda as abas).
    fn abrir_aba(&mut self, aba: crate::painel::Aba, cx: &mut Context<Self>) {
        if !self.painel.contains(&aba) {
            crate::painel::abrir(&mut self.painel, aba);
            self.avisar_mudanca(cx);
        }
    }

    /// Onde a aba do painel arrastada cairia (o desenho mostra o marcador).
    fn definir_alvo_painel(&mut self, alvo: Option<crate::painel::Alvo>, cx: &mut Context<Self>) {
        if self.alvo_painel != alvo {
            self.alvo_painel = alvo;
            cx.notify();
        }
    }

    /// Soltou uma aba no painel: a dele muda de ordem (guardada no `interface.json`, como as abas); a sessão vinda de
    /// outro lugar (a aba do editor, a janela solta) entra ali pela principal. O resto (uma aba de arquivo) não cai
    /// aqui.
    fn soltar_aba_painel(&mut self, a: &crate::ide::ArrastoAba, cx: &mut Context<Self>) {
        self.arrasto_painel = None;
        self.recebendo = false;
        let alvo = self.alvo_painel.take();
        if a.grupo == crate::ide::DE_PAINEL {
            if let (Some(alvo), Some(aba)) = (alvo, crate::painel::aba_do_arrasto(&a.id))
                && crate::painel::mover(&mut self.painel, &aba, &alvo)
            {
                self.avisar_mudanca(cx);
            }
        } else if let (Some(aba), Some(f)) = (crate::painel::aba_do_arrasto(&a.id), self.ao_receber.clone()) {
            let antes = alvo.and_then(|x| x.antes);
            cx.defer(move |cx| f(aba, antes, cx));
        }
        cx.notify();
    }

    /// Para os testes: o painel está marcado para receber a sessão arrastada de outro lugar?
    #[cfg(test)]
    pub fn recebendo(&self) -> bool {
        self.recebendo
    }

    /// A aba arrastada cai aqui (a do painel ou uma sessão do Claude de outro lugar)?
    fn aceita(&self, a: &crate::ide::ArrastoAba) -> bool {
        a.grupo == crate::ide::DE_PAINEL || (crate::painel::aba_do_arrasto(&a.id).is_some() && self.ao_receber.is_some())
    }

    /// A sessão do agente arrastada de outro lugar (ou "Mover para") entra no painel antes da aba `antes` (`None`: no
    /// fim; já estando nele, muda de lugar) e fica à vista.
    pub fn receber(&mut self, id: String, antes: Option<crate::painel::Aba>, cx: &mut Context<Self>) {
        let aba = crate::painel::Aba::Claude(id.clone());
        if !self.painel.contains(&aba) {
            self.painel.push(aba.clone());
        }
        crate::painel::mover(&mut self.painel, &aba, &crate::painel::Alvo { antes });
        self.focar_pendente = true;
        self.seguir(id, cx);
        self.avisar_mudanca(cx);
    }

    /// Tira a aba da sessão do agente do painel (ela foi para outro lugar): se estava à vista, a vizinha aparece.
    /// `false`: não estava no painel.
    pub fn tirar_agente(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        use crate::painel::Aba;
        let aba = Aba::Claude(id.to_string());
        if !self.painel.contains(&aba) {
            return false;
        }
        let visiveis = self.abas_visiveis(cx);
        let atual = self.aba_ativa();
        let proxima = crate::painel::depois_de_fechar(&visiveis, &aba, atual.as_ref());
        self.painel.retain(|a| *a != aba);
        if self.agente_id.as_deref() == Some(id) {
            self.largar_agente();
        }
        // a vizinha aparece aqui mesmo (sem passar pela principal: a seleção na barra lateral não muda)
        if atual.as_ref() == Some(&aba) || atual.is_none() {
            match proxima {
                Some(Aba::Claude(c)) => self.seguir(c, cx),
                Some(s @ Aba::Shell(_)) => self.ativar(s, cx),
                None => {}
            }
        }
        self.avisar_mudanca(cx);
        cx.notify();
        true
    }

    /// No começo de cada desenho: a faixa das abas rola até a ativa quando ela muda ou a faixa muda de largura (como as
    /// abas do editor).
    fn arrumar_faixa(&mut self, cx: &mut Context<Self>) {
        if !self.encaixada() && self.shells.is_empty() {
            return;
        }
        let ativa = self.aba_ativa();
        let largura = f32::from(self.rolagem_faixa.bounds().size.width);
        let mudou = (largura - self.largura_faixa).abs() > 0.5;
        self.largura_faixa = largura;
        if (mudou || ativa != self.faixa_rolada)
            && let Some(p) = ativa.as_ref().and_then(|a| self.abas_da_barra(cx).iter().position(|x| x == a))
        {
            self.rolagem_faixa.scroll_to_item(p);
        }
        self.faixa_rolada = ativa;
    }

    fn avisar_mudanca(&self, cx: &mut Context<Self>) {
        if let Some(f) = self.ao_mudar_caixa.clone() {
            cx.defer(move |cx| f(cx));
        }
    }

    /// Encaixada no painel embaixo da IDE (as abas são as do painel)?
    pub fn encaixada(&self) -> bool {
        self.lugar == Lugar::Embaixo
    }

    /// O próximo desenho põe o teclado no terminal à vista (a aba do editor que acaba de ficar ativa).
    pub fn pedir_foco(&mut self, cx: &mut Context<Self>) {
        self.focar_pendente = true;
        cx.notify();
    }

    /// O título e o ícone da aba do editor: a sessão do histórico ou o agente; `true` no segundo quando é o Claude no
    /// terminal daqui, `false` quando é a conversa (a nativa ou a lida do transcript).
    pub fn titulo_da_aba(&self) -> (String, bool) {
        if let Some(h) = &self.sessao_historico {
            return (h.titulo.clone(), false);
        }
        if self.agente_id.is_none() {
            return ("terminal".into(), true);
        }
        let nome = self.agente.as_ref().map(|a| a.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Claude".into());
        (nome, self.term_rodape.is_some() && self.nativa().is_none())
    }

    /// Nada para mostrar: sem agente, sem sessão do histórico e sem terminal comum.
    fn vazia(&self) -> bool {
        self.agente_id.is_none() && self.sessao_historico.is_none() && self.shell_atual.is_none()
    }

    /// A aba à vista: o terminal comum escolhido ou a sessão do agente acompanhado.
    pub fn aba_ativa(&self) -> Option<crate::painel::Aba> {
        if let Some(s) = &self.shell_atual {
            return Some(crate::painel::Aba::Shell(s.clone()));
        }
        self.agente_id.clone().filter(|_| self.sessao_historico.is_none()).map(crate::painel::Aba::Claude)
    }

    /// As abas do painel que aparecem: as sessões do Claude que o escritório conhece e os terminais comuns abertos (ou
    /// vivos na lista, os guardados de antes do app fechar).
    fn abas_visiveis(&self, cx: &App) -> Vec<crate::painel::Aba> {
        use crate::painel::Aba;
        let Some(esc) = &self.escritorio else { return Vec::new() };
        let snap = &esc.read(cx).snapshot;
        self.painel
            .iter()
            .filter(|a| match a {
                Aba::Claude(id) => snap.agents.iter().any(|x| x.id == *id) || self.agente_id.as_deref() == Some(id.as_str()),
                Aba::Shell(id) => self.shells.iter().any(|s| s.id == *id) || snap.ptys.iter().any(|p| p.id == *id && p.shell && p.exited_at.is_none()),
            })
            .cloned()
            .collect()
    }

    /// As abas da barra na ordem em que aparecem: as do painel; nos outros lugares, as sessões da sala e, depois delas,
    /// os terminais comuns desta janela.
    fn abas_da_barra(&self, cx: &App) -> Vec<crate::painel::Aba> {
        use crate::painel::Aba;
        if self.encaixada() {
            return self.abas_visiveis(cx);
        }
        self.sessoes_da_barra().into_iter().map(|a| Aba::Claude(a.id)).chain(self.shells.iter().map(|s| Aba::Shell(s.id.clone()))).collect()
    }

    /// As sessões da sala na barra; a recém-aberta, que o escritório ainda não conhece, aparece sozinha.
    fn sessoes_da_barra(&self) -> Vec<AbaDaSala> {
        if !self.abas.is_empty() {
            return self.abas.clone();
        }
        self.agente_id.iter().map(|id| AbaDaSala { id: id.clone(), nome: "Claude".into(), status: AgentStatus::Offline, numero: None }).collect()
    }

    /// O agente tem uma aba nesta janela? Pelo escritório de agora, e não pela barra: a janela em outra área de trabalho
    /// não redesenha, e as abas dela podem estar velhas.
    pub fn tem_aba(&self, id: &str, cx: &App) -> bool {
        let (Some(esc), Some(atual)) = (&self.escritorio, &self.agente_id) else { return false };
        let snap = &esc.read(cx).snapshot;
        let atual = parado_se_saiu_daqui(snap.agents.iter().find(|a| a.id == *atual).cloned(), &snap.ptys);
        atual.is_some_and(|a| abas_da_sala(&a, &snap.agents, &snap.ptys).iter().any(|x| x.id == id))
    }

    /// Há alguma sessão para mostrar (Ctrl+` reabre o painel com ela)?
    pub fn tem_terminal(&self, cx: &App) -> bool {
        if self.encaixada() {
            !self.abas_visiveis(cx).is_empty()
        } else {
            self.agente_id.is_some() || self.sessao_historico.is_some()
        }
    }

    /// Reabre a janela (ou o painel) como estava: volta a acompanhar o agente e, sem nada escolhido, mostra a primeira
    /// aba.
    pub fn retomar(&mut self, cx: &mut Context<Self>) {
        self.focar_pendente = true;
        if let Some(id) = self.agente_id.clone().filter(|_| self.sessao_historico.is_none()) {
            // o terminal comum que estava à vista continua à vista
            let shell = self.shell_atual.take();
            self.seguir(id, cx);
            self.shell_atual = shell.filter(|s| self.shells.iter().any(|x| x.id == *s));
            return;
        }
        if self.shell_atual.is_some() {
            cx.notify();
            return;
        }
        if self.sessao_historico.is_none()
            && self.encaixada()
            && let Some(a) = self.abas_visiveis(cx).into_iter().next()
        {
            self.ativar(a, cx);
        }
        cx.notify();
    }

    /// Mostra a aba: um terminal comum aqui mesmo; uma sessão do Claude pela principal (que também a seleciona na barra
    /// lateral).
    fn ativar(&mut self, aba: crate::painel::Aba, cx: &mut Context<Self>) {
        self.focar_pendente = true;
        match aba {
            crate::painel::Aba::Shell(id) => {
                self.garantir_vista_do_shell(&id, cx);
                if self.shells.iter().any(|s| s.id == id) {
                    self.shell_atual = Some(id);
                }
            }
            crate::painel::Aba::Claude(id) => {
                let escondida = self.shell_atual.take().is_some();
                if self.agente_id.as_deref() != Some(id.as_str()) || self.sessao_historico.is_some() {
                    self.abrir_agente(id, cx);
                } else if escondida {
                    // a sessão volta à vista no lugar do terminal comum
                    self.focado = None;
                }
            }
        }
        cx.notify();
    }

    /// O botão do meio na aba faz o mesmo que o "×" (no soltar, sobre a mesma aba, como no VS Code).
    fn fechar_no_meio(qual: crate::painel::Aba, cx: &mut Context<Self>) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this: &mut Self, ev: &gpui::ClickEvent, window, cx| {
            if ev.is_middle_click() {
                cx.stop_propagation();
                this.fechar_aba(qual.clone(), window, cx);
            }
        })
    }

    /// Fecha a aba: a de uma sessão do Claude só sai do painel (a sessão continua); a de um terminal comum encerra o
    /// shell. Sem aba nenhuma, o painel fecha.
    fn fechar_aba(&mut self, aba: crate::painel::Aba, window: &mut Window, cx: &mut Context<Self>) {
        if !self.encaixada() {
            if let crate::painel::Aba::Shell(id) = &aba {
                // um terminal comum da janela de conversa: a aba vizinha (ou a sessão) fica no lugar do que estava à vista
                let atual = self.aba_ativa();
                let proxima = crate::painel::depois_de_fechar(&self.abas_da_barra(cx), &aba, atual.as_ref());
                self.encerrar_shell(id, cx);
                if atual.as_ref() == Some(&aba)
                    && let Some(a) = proxima
                {
                    self.ativar(a, cx);
                }
            }
            if self.vazia() {
                self.fechar_janela(window, cx);
            }
            self.avisar_mudanca(cx);
            cx.notify();
            return;
        }
        let visiveis = self.abas_visiveis(cx);
        let atual = self.aba_ativa();
        let proxima = crate::painel::depois_de_fechar(&visiveis, &aba, atual.as_ref());
        self.painel.retain(|a| *a != aba);
        match &aba {
            crate::painel::Aba::Shell(id) => self.encerrar_shell(id, cx),
            // a sessão continua; a janela só para de acompanhar (reabrir não traz a aba de volta)
            crate::painel::Aba::Claude(id) if self.agente_id.as_deref() == Some(id.as_str()) => self.largar_agente(),
            crate::painel::Aba::Claude(_) => {}
        }
        if atual.as_ref() == Some(&aba) || atual.is_none() {
            match proxima {
                Some(a) => self.ativar(a, cx),
                None => {
                    self.shell_atual = None;
                    self.fechar_janela(window, cx);
                }
            }
        }
        self.avisar_mudanca(cx);
        cx.notify();
    }

    /// Para de acompanhar o agente (a aba dele saiu do painel, ele foi para outro lugar): a sessão continua rodando.
    pub fn largar_agente(&mut self) {
        self.parar();
        self.agente_id = None;
        self.agente = None;
        self.pty = None;
        self.estado = None;
        self.sala.clear();
        self.abas.clear();
        self.term_rodape = None;
        self._sub_viva = None;
        self.focado = None;
        self.msg = None;
    }

    /// Fecha a janela (ou esconde o painel) pela principal, como o botão de fechar.
    fn fechar_janela(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &self.ao_fechar {
            f(window, cx);
        }
    }

    /// A sessão nativa deste agente (se houver) e o estado vivo dela.
    pub fn ligar_nativo(&mut self, pty: Option<PtyInfo>, estado: Option<NativoEstado>, sessoes: Option<sessoes::Sessoes>) {
        self.pty = pty;
        self.sugestao_dispensada = proximo_pedido::dispensada_depois(self.sugestao_dispensada.take(), estado.as_ref());
        self.estado = estado;
        self.sessoes = sessoes;
        // a resposta ao vivo entra e sai do fim da lista
        let tem = self.ao_vivo().is_some();
        if tem != self.com_ao_vivo {
            // só o último item entra ou sai: quem leu mais acima fica onde estava
            let n = self.visiveis.len();
            self.lista.splice(n..n + usize::from(self.com_ao_vivo), usize::from(tem));
            self.com_ao_vivo = tem;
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
        self.sug = None;
        self.dispensar_proximo_pedido();
        self.erro = None;
        self.aviso = None;
        self.aviso_do_terminal = false;
        self.barra.msg = None;
        // os comandos que o app trata (como a extensão do VS Code): não vão ao Claude
        if self.anexos.is_empty()
            && let Some(c) = comando_do_app(&texto, self.estado.as_ref().unwrap_or(&NativoEstado::default()))
        {
            self.guardar_no_historico(&texto);
            match c {
                ComandoDoApp::AbrirModelos => {
                    caixa.update(cx, |c, cx| c.set_value("", window, cx));
                    self.menu = Some("modelo");
                }
                ComandoDoApp::Modelo(m) => {
                    caixa.update(cx, |c, cx| c.set_value("", window, cx));
                    let fraca = cx.entity().downgrade();
                    cx.spawn(async move |_, cx| {
                        let r = cx.background_executor().spawn(async move { s.mudar_modelo(&id, &m) }).await;
                        if let Err(e) = r {
                            let _ = fraca.update(cx, |this: &mut Conversa, cx| {
                                this.erro = Some(e.mensagem.clone());
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }
                ComandoDoApp::Remoto => {
                    caixa.update(cx, |c, cx| c.set_value("", window, cx));
                    self.alternar_remoto(cx);
                }
                ComandoDoApp::Ajuda => self.abrir_comandos(window, cx),
                ComandoDoApp::Painel(p) => {
                    caixa.update(cx, |c, cx| c.set_value("", window, cx));
                    self.abrir_painel(p, String::new(), cx);
                }
                ComandoDoApp::DeLado(p) if p.is_empty() => self.aviso = Some(tr!("Escreva a pergunta depois do /btw.").into()),
                ComandoDoApp::DeLado(p) => {
                    caixa.update(cx, |c, cx| c.set_value("", window, cx));
                    self.abrir_painel(crate::nativo_paineis::Painel::DeLado, p, cx);
                }
                ComandoDoApp::Copiar => {
                    let ultima = self.log.itens.iter().rev().find_map(|i| match i {
                        Item::Entrada { entry: TerminalEntry::Assistant { text, .. }, .. } if !text.trim().is_empty() => Some(text.clone()),
                        _ => None,
                    });
                    self.aviso = Some(match ultima {
                        Some(texto) => {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(texto));
                            caixa.update(cx, |c, cx| c.set_value("", window, cx));
                            tr!("A última resposta foi copiada.").into()
                        }
                        None => tr!("Ainda não há resposta para copiar.").into(),
                    });
                }
                ComandoDoApp::Retomar => {
                    caixa.update(cx, |c, cx| c.set_value("", window, cx));
                    self.historico_pasta = None;
                    let t = window.viewport_size();
                    self.alternar_historico_pasta((f32::from(t.width) / 3., f32::from(t.height) / 6.), window, cx);
                }
                ComandoDoApp::MaisPasta(p) => {
                    caixa.update(cx, |c, cx| c.set_value("", window, cx));
                    self.mais_pasta(p, cx);
                }
                ComandoDoApp::Novidades => {
                    caixa.update(cx, |c, cx| c.set_value("", window, cx));
                    crate::links_ui::abrir(NOVIDADES, true, None, cx);
                }
                // fica na caixa: "Abrir no terminal" leva a conversa para lá, onde ele roda
                ComandoDoApp::SoNoTerminal(nome) => {
                    self.aviso = Some(trf!("/{nome} só existe no Claude Code do terminal: use \"Abrir no terminal\" para rodar.", nome));
                    self.aviso_do_terminal = true;
                }
            }
            cx.notify();
            return;
        }
        // a caixa e os anexos só se limpam depois de a mensagem sair; falhando, ficam (e o erro diz por quê)
        if self.enviando {
            return;
        }
        if self.segurar_se_ocupado(&texto, &caixa, window, cx) {
            return;
        }
        self.enviando = true;
        let imagens: Vec<sessoes::Imagem> = self.anexos.iter().map(|(i, _)| i.clone()).collect();
        let enviados = self.anexos.len();
        cx.spawn_in(window, async move |this, cx| {
            let mandado = texto.clone();
            let r = cx.background_executor().spawn(async move { s.nativo_enviar(&id, &mandado, imagens) }).await;
            let _ = this.update_in(cx, |this: &mut Conversa, window, cx| {
                this.enviando = false;
                match r {
                    Ok(_) => {
                        // o que foi digitado ou anexado enquanto ia fica
                        if caixa.read(cx).value() == texto.as_str() {
                            caixa.update(cx, |c, cx| c.set_value("", window, cx));
                        }
                        this.anexos.drain(..enviados.min(this.anexos.len()));
                        this.guardar_no_historico(&texto);
                    }
                    Err(e) => this.erro = Some(e.mensagem.clone()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Liga ou desliga o Remote Control desta sessão (com erro, tenta de novo).
    fn alternar_remoto(&mut self, cx: &mut Context<Self>) {
        let ligar = self.estado.as_ref().and_then(|e| e.remoto.as_ref()).is_none_or(|r| r.erro.is_some());
        let Some((id, s)) = self.nativa() else { return };
        let fraca = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let r = cx.background_executor().spawn(async move { s.controle_remoto(&id, ligar) }).await;
            if let Err(e) = r {
                let _ = fraca.update(cx, |this: &mut Conversa, cx| {
                    this.erro = Some(e.mensagem.clone());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn guardar_no_historico(&mut self, texto: &str) {
        let agente = self.agente_id.clone();
        if self.historico.last().is_none_or(|(a, _, t)| *a != agente || t != texto) {
            self.historico.push((agente, crate::escritorio::agora_ms(), texto.to_string()));
        }
        if self.historico.len() > 100 {
            self.historico.remove(0);
        }
        self.percurso = None;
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
        let itens: Vec<Sugestao> = if comando {
            sugestoes_de_comandos(self.estado.as_ref().unwrap_or(&NativoEstado::default()), &termo)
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
            filtrar_arquivos(&lista, &termo)
                .into_iter()
                .map(|f| Sugestao { valor: crate::ide::texto_da_mencao(&f, None), rotulo: f, argumentos: None, detalhe: None, executa: false, so_terminal: false })
                .collect()
        };
        if itens.is_empty() {
            self.sug = None;
            return;
        }
        let i = self.sug.as_ref().filter(|a| a.comando == comando && a.inicio == inicio).map(|a| a.i.min(itens.len() - 1)).unwrap_or(0);
        self.sug = Some(Sugestoes { comando, inicio, fim, itens, i });
    }

    /// Põe a sugestão na caixa; `mandar` (o Enter num comando sem argumentos) já envia, como no Claude Code.
    fn escolher_sugestao(&mut self, i: usize, mandar: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(caixa)) = (self.sug.take(), self.caixa.clone()) else { return };
        let Some(item) = s.itens.get(i) else { return };
        let texto = caixa.read(cx).value().to_string();
        if mandar && item.executa && s.comando && texto[s.fim.min(texto.len())..].trim().is_empty() {
            let valor = item.valor.clone();
            caixa.update(cx, |c, cx| c.set_value(valor, window, cx));
            self.enviar(window, cx);
            return;
        }
        let valor = &item.valor;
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
    /// ele trabalhando interrompe; Shift+Tab troca o modo; ↑/↓ na primeira e na última linha percorrem os prompts já digitados.
    /// `true` = tratada (a caixa não recebe).
    fn tecla_da_caixa(&mut self, k: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        if let Some(sg) = self.sug.as_mut() {
            let n = sg.itens.len();
            match k.key.as_str() {
                "up" if !m.shift => {
                    sg.i = (sg.i + n - 1) % n;
                    self.rolagem_sug.scroll_to_item(sg.i);
                    cx.notify();
                    return true;
                }
                "down" if !m.shift => {
                    sg.i = (sg.i + 1) % n;
                    self.rolagem_sug.scroll_to_item(sg.i);
                    cx.notify();
                    return true;
                }
                "enter" | "tab" if !m.shift && !m.control => {
                    let i = sg.i;
                    self.escolher_sugestao(i, k.key == "enter", window, cx);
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
        // Esc com um painel de comando aberto: fecha o painel (interromper é o próximo Esc)
        if k.key == "escape" && !m.shift && !m.control && !m.alt && self.esc_do_painel(cx) {
            return true;
        }
        if self.numero_do_cartao(k, window, cx) {
            return true;
        }
        // o Tab com a sugestão de próximo pedido à vista (a caixa vazia): ela vai para a caixa
        if self.aceitar_proximo_pedido(k, window, cx) {
            return true;
        }
        if self.atalho_de_navegacao(k, cx) {
            return true;
        }
        if m.control && !m.shift && !m.alt && k.key == "v" {
            return self.colar_imagem(cx);
        }
        if crate::atalhos::bate(cx, crate::atalhos::Acao::Interromper, k) && self.estado.as_ref().is_some_and(|e| e.ocupado) {
            self.acao(cx, |s, id| s.interromper(id));
            return true;
        }
        if crate::atalhos::bate(cx, crate::atalhos::Acao::TrocarModo, k) {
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
                self.erro = Some(trf!("No máximo {n} imagens por mensagem.", n = ANEXOS_MAX));
                break;
            }
            if bytes.len() > IMAGEM_MAX {
                self.erro = Some(tr!("Imagem grande demais (até 7 MB).").into());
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
        // o terminal do Claude à vista: os caminhos vão colados nele, como no foot (o Claude Code vê o caminho de uma
        // imagem e a anexa sozinho)
        if let Some(v) = self.terminal_do_rodape(cx) {
            let texto = terminal::colagem::texto_dos_caminhos(caminhos);
            v.update(cx, |v, cx| {
                v.colar(&texto, cx);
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
        if !mencoes.is_empty()
            && let Some(caixa) = self.caixa.clone() {
                let texto = format!("{} ", mencoes.join(" "));
                caixa.update(cx, |c, cx| {
                    c.insert(&texto, window, cx);
                    c.focus(window, cx);
                });
            }
    }

    /// O botão de anexar: escolher arquivos (imagens viram anexos; o resto, @caminho).
    fn escolher_anexos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(tr!("Anexar").into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(caminhos))) = escolha.await else { return };
            let _ = this.update_in(cx, |c: &mut Conversa, window, cx| {
                c.soltar(&caminhos, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// O botão "/" (e o /help): a caixa começa com "/" e o menu de comandos abre.
    fn abrir_comandos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(caixa) = self.caixa.clone() else { return };
        let texto = caixa.read(cx).value().to_string();
        let novo = if texto.starts_with('/') { texto } else { format!("/{texto}") };
        caixa.update(cx, |c, cx| {
            c.set_value(novo, window, cx);
            c.set_cursor_position(gpui_kit::component::input::Position::new(0, 1), window, cx);
            c.focus(window, cx);
        });
        self.atualizar_sugestoes(cx);
        cx.notify();
    }

    fn acao(&self, cx: &mut Context<Self>, f: impl FnOnce(&sessoes::Sessoes, &str) -> Result<(), sessoes::Erro> + Send + 'static) {
        let Some((id, s)) = self.nativa() else { return };
        cx.background_executor().spawn(async move { let _ = f(&s, &id); }).detach();
    }

    fn escolher(&mut self, pedido: String, escolha: crate::nativo_ui::Escolha, window: &mut Window, cx: &mut Context<Self>) {
        use crate::nativo_ui::Escolha;
        match escolha {
            Escolha::Marcar { pergunta, opcao, varias } => {
                self.marcadas_de(&pedido);
                crate::nativo_ui::marcar(&mut self.marcadas.1, pergunta, opcao, varias);
                // uma escolha só: o cartão passa para a próxima pergunta sem resposta (nas de várias, a pessoa segue
                // marcando e usa o "Próxima")
                if !varias {
                    self.ir_depois_de(&pedido, pergunta);
                }
                cx.notify();
                return;
            }
            Escolha::IrPara(pergunta) => {
                self.marcadas_de(&pedido);
                self.aba_pergunta = Some(pergunta);
                self.campo_outro = None;
                cx.notify();
                return;
            }
            Escolha::AbrirOutro(pergunta) => return self.abrir_outro(pedido, pergunta, window, cx),
            Escolha::FecharOutro => return self.fechar_outro(window, cx),
            Escolha::UsarOutro => return self.usar_outro(pedido, window, cx),
            Escolha::AbrirMotivo => return self.abrir_motivo(pedido, window, cx),
            Escolha::FecharMotivo => return self.fechar_motivo(window, cx),
            _ => {}
        }
        self.campo_outro = None;
        // o texto do campo do motivo (vazio: sem motivo); qualquer decisão fecha o campo
        let motivo = self.recusa.take().filter(|(i, _, _)| *i == pedido).map(|(_, c, _)| c.read(cx).value().to_string()).filter(|m| !m.trim().is_empty());
        let Some((_, s)) = self.nativa() else { return };
        cx.background_executor()
            .spawn(async move {
                match escolha {
                    Escolha::Aprovar(sug) => {
                        s.responder(&pedido, sessoes::Decisao::Aprovar { sugestao: sug });
                    }
                    Escolha::Recusar => {
                        s.responder(&pedido, sessoes::Decisao::Recusar { motivo: None, interromper: false });
                    }
                    // o motivo vai como `message` do deny: o Claude vê (no plano, ele continua planejando com isso)
                    Escolha::RecusarComMotivo => {
                        s.responder(&pedido, sessoes::Decisao::Recusar { motivo, interromper: false });
                    }
                    Escolha::Responder(r) => {
                        s.responder(&pedido, sessoes::Decisao::Responder(r));
                    }
                    // o modo novo vai na mesma resposta (setMode), sem um set_permission_mode separado correndo com ela
                    Escolha::AprovarPlano(modo) => {
                        s.responder(&pedido, sessoes::Decisao::AprovarPlano { modo });
                    }
                    Escolha::Marcar { .. } | Escolha::IrPara(_) | Escolha::AbrirOutro(_) | Escolha::UsarOutro | Escolha::FecharOutro | Escolha::AbrirMotivo | Escolha::FecharMotivo => {}
                }
            })
            .detach();
        cx.notify();
    }

    /// Abre o campo do motivo no cartão do pedido (o teclado vai para ele; Enter manda, Esc desiste).
    fn abrir_motivo(&mut self, pedido: String, window: &mut Window, cx: &mut Context<Self>) {
        self.campo_outro = None;
        let plano = self.agente.as_ref().and_then(|a| a.permission.as_ref()).is_some_and(|p| p.id == pedido && p.tool == "ExitPlanMode");
        let dica = if plano { tr!("O que mudar no plano (o Claude vê e continua planejando)") } else { tr!("Por que recusar (o Claude vê)") };
        let campo = cx.new(|cx| {
            let c = gpui_kit::component::input::InputState::new(window, cx).placeholder(dica);
            c.focus(window, cx);
            c
        });
        let id = pedido.clone();
        let sub = cx.subscribe_in(&campo, window, move |this: &mut Conversa, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.escolher(id.clone(), crate::nativo_ui::Escolha::RecusarComMotivo, window, cx);
            }
        });
        self.recusa = Some((pedido, campo, sub));
        cx.notify();
    }

    /// As respostas marcadas passam a ser as deste pedido (as de um pedido que já saiu vão embora).
    fn marcadas_de(&mut self, pedido: &str) {
        if self.marcadas.0 != pedido {
            self.marcadas = (pedido.to_string(), HashMap::new());
            self.aba_pergunta = None;
        }
    }

    /// Depois de responder a pergunta, o cartão mostra a próxima sem resposta (todas respondidas: fica nela).
    fn ir_depois_de(&mut self, pedido: &str, pergunta: usize) {
        if let Some(p) = self.agente.as_ref().and_then(|a| a.permission.as_ref()).filter(|p| p.id == pedido) {
            self.aba_pergunta = Some(crate::nativo_ui::depois_de_responder(p, &self.marcadas.1, pergunta));
        }
    }

    /// Abre o campo do "Outro" da pergunta, com o texto já escrito nela (o teclado vai para ele; Enter usa, Esc desiste).
    fn abrir_outro(&mut self, pedido: String, pergunta: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.recusa = None;
        let escrito = if self.marcadas.0 == pedido { self.marcadas.1.get(&pergunta).and_then(|r| r.outro.clone()) } else { None };
        let campo = cx.new(|cx| {
            let mut c = gpui_kit::component::input::InputState::new(window, cx).placeholder(tr!("A sua resposta (o Claude vê)"));
            if let Some(t) = escrito {
                c.set_value(t, window, cx);
            }
            c.focus(window, cx);
            c
        });
        let id = pedido.clone();
        let sub = cx.subscribe_in(&campo, window, move |this: &mut Conversa, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.escolher(id.clone(), crate::nativo_ui::Escolha::UsarOutro, window, cx);
            }
        });
        self.campo_outro = Some((pedido, pergunta, campo, sub));
        cx.notify();
    }

    /// O texto do campo do "Outro" vira a resposta da pergunta. Numa pergunta só, de uma escolha só, ele já responde.
    fn usar_outro(&mut self, pedido: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some((i, pergunta, campo, _)) = self.campo_outro.as_ref() else { return };
        if *i != pedido {
            return;
        }
        let (pergunta, texto) = (*pergunta, campo.read(cx).value().trim().to_string());
        let Some(p) = self.agente.as_ref().and_then(|a| a.permission.clone()).filter(|p| p.id == pedido) else { return self.fechar_outro(window, cx) };
        let Some(q) = p.questions.iter().find(|q| q.index == pergunta) else { return self.fechar_outro(window, cx) };
        if crate::nativo_ui::responde_na_hora(&p, q) && !texto.is_empty() {
            let r = sessoes::Resposta { pergunta, opcoes: vec![], outro: Some(texto) };
            return self.escolher(pedido, crate::nativo_ui::Escolha::Responder(vec![r]), window, cx);
        }
        self.marcadas_de(&pedido);
        crate::nativo_ui::escrever_outro(&mut self.marcadas.1, pergunta, &texto, q.multi_select);
        if !q.multi_select && !texto.is_empty() {
            self.ir_depois_de(&pedido, pergunta);
        }
        self.fechar_outro(window, cx);
    }

    /// Fecha o campo do "Outro" (o teclado volta à caixa).
    fn fechar_outro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.campo_outro.take().is_some()
            && let Some(caixa) = &self.caixa
        {
            caixa.update(cx, |c, cx| c.focus(window, cx));
        }
        cx.notify();
    }

    /// Com a caixa de mensagem vazia e um pedido no cartão, os números 1–9 escolhem a opção, como no Claude Code (nas
    /// perguntas, a da pergunta à vista).
    fn numero_do_cartao(&mut self, k: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        if m.control || m.alt || m.platform || m.function || m.shift {
            return false;
        }
        let Some(n) = k.key.parse::<usize>().ok().filter(|n| (1..=9).contains(n)) else { return false };
        if self.recusa.is_some() || self.campo_outro.is_some() || self.caixa.as_ref().is_none_or(|c| !c.read(cx).value().is_empty()) {
            return false;
        }
        let Some(p) = self.agente.as_ref().and_then(|a| a.permission.clone()).filter(|p| p.nativo) else { return false };
        let vazias = HashMap::new();
        let (marcadas, aba) = if self.marcadas.0 == p.id { (&self.marcadas.1, self.aba_pergunta) } else { (&vazias, None) };
        let Some(e) = crate::nativo_ui::escolha_do_numero(&p, marcadas, aba, n) else { return false };
        self.escolher(p.id.clone(), e, window, cx);
        true
    }

    /// Fecha o campo do motivo sem decidir (o teclado volta à caixa).
    fn fechar_motivo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recusa.take().is_some()
            && let Some(caixa) = &self.caixa
        {
            caixa.update(cx, |c, cx| c.focus(window, cx));
        }
        cx.notify();
    }

    /// ↑ na primeira linha da caixa (ou ↓ na última) percorre os prompts já digitados, como no Claude Code: os desta
    /// conversa e depois os do projeto (`setas`). Ao começar a subir, o que estava digitado fica guardado e volta descendo
    /// além do mais novo. O cursor vai para o fim do texto.
    fn percorrer_historico(&mut self, para_cima: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(caixa) = self.caixa.clone() else { return false };
        let (texto, cursor) = {
            let c = caixa.read(cx);
            (c.value().to_string(), c.cursor())
        };
        let antes = texto.get(..cursor).unwrap_or(&texto);
        let depois = texto.get(cursor..).unwrap_or("");
        if (para_cima && antes.contains('\n')) || (!para_cima && depois.contains('\n')) {
            return false;
        }
        if para_cima && self.percurso.is_none() {
            let lista = self.lista_do_historico(cx);
            if lista.is_empty() {
                return false;
            }
            self.percurso = Some(setas::Percurso::novo(lista, texto));
        }
        let Some(p) = self.percurso.as_mut() else { return false };
        let valor = if para_cima { p.subir() } else { p.descer() }.map(String::from);
        if p.terminou() {
            self.percurso = None;
        }
        // no mais antigo, fica onde está (a tecla não vai à caixa)
        let Some(valor) = valor else { return para_cima };
        caixa.update(cx, |c, cx| {
            let fim = valor.len();
            c.set_value(valor, window, cx);
            c.set_selected_range(fim..fim, cx);
        });
        cx.notify();
        true
    }

    /// A lista do ↑ agora: os prompts desta conversa (o transcript e o que foi mandado daqui) e os do projeto.
    fn lista_do_historico(&self, cx: &App) -> Vec<String> {
        let mut conversa = setas::prompts_do_log(&self.log.itens);
        conversa.extend(self.historico.iter().filter(|(a, _, _)| *a == self.agente_id).map(|(_, at, t)| (*at, t.clone())));
        let projeto = match self.cwd.as_deref().filter(|c| !c.is_empty()) {
            Some(cwd) => nucleo::prompts::do_projeto(&self.pastas_claude(cx), cwd),
            None => Vec::new(),
        };
        let sessao = self.agente.as_ref().map(|a| a.session_id.as_str()).filter(|s| !s.is_empty());
        setas::montar(conversa, projeto, sessao)
    }

    /// As pastas das contas do Claude Code (onde fica o `history.jsonl` de cada uma).
    fn pastas_claude(&self, cx: &App) -> Vec<std::path::PathBuf> {
        #[cfg(test)]
        if let Some(p) = &self.pastas_claude_de_teste {
            return p.clone();
        }
        let Some(esc) = &self.escritorio else { return Vec::new() };
        let contas = &esc.read(cx).snapshot.accounts;
        contas.iter().filter(|a| a.provider != Some(nucleo::tipos::Provider::Codex) && !a.config_dir.is_empty()).map(|a| std::path::PathBuf::from(&a.config_dir)).collect()
    }

    /// Troca a conversa mostrada (o `init` do app original).
    pub fn carregar(&mut self, entradas: &[TerminalEntry], truncado: bool) {
        self.log = Log::default();
        self.log.push(entradas);
        self.truncado = truncado;
        self.abertos.clear();
        self.refiltrar();
        self.ir_para_o_fim();
    }

    /// Entradas novas no fim (o `append`). A lista só desce sozinha se já estava no fim (ou com um prompt seu): quem
    /// rolou para cima para ler fica onde estava enquanto o agente escreve.
    pub fn acrescentar(&mut self, entradas: &[TerminalEntry]) {
        self.log.push(entradas);
        let antes = self.visiveis.clone();
        let tinha_ao_vivo = self.com_ao_vivo;
        self.filtrar_itens();
        let total_antes = antes.len() + usize::from(tinha_ao_vivo);
        let total = self.visiveis.len() + usize::from(self.com_ao_vivo);
        let (mudados, desde) = diferenca(&antes, &self.visiveis);
        for i in mudados {
            self.lista.remeasure_items(i..i + 1);
        }
        if desde < total_antes || total != total_antes {
            self.lista.splice(desde..total_antes, total - desde);
        }
        // um prompt seu (o que você acabou de mandar): o fim, para ver a resposta chegando
        if entradas.iter().any(|e| matches!(e, TerminalEntry::User { .. })) {
            self.ir_para_o_fim();
        }
    }

    /// Volta a seguir o fim da conversa (a lista desce sozinha com o que chega).
    fn ir_para_o_fim(&self) {
        self.lista.set_follow_mode(FollowMode::Tail);
    }

    pub fn atualizar_agente(&mut self, a: Option<AgentInfo>, sala: String, agentes: Vec<AgentInfo>, agora: i64) {
        self.agente = a;
        self.sala = sala;
        self.agentes = agentes;
        self.agora = agora;
    }

    /// Monta a lista de novo (outra conversa, outro filtro).
    fn refiltrar(&mut self) {
        self.filtrar_itens();
        self.lista.reset(self.visiveis.len() + usize::from(self.com_ao_vivo));
    }

    /// Os itens visíveis pelo filtro (sem mexer na lista da tela).
    fn filtrar_itens(&mut self) {
        let fica = match self.filtro {
            Filtro::Prompts => final_answer_keys(&self.log.itens),
            Filtro::SemFerramentas => thinking_keys(&self.log.itens),
            Filtro::Tudo => HashSet::new(),
        };
        let mut v: Vec<Item> = self.log.itens.iter().filter(|it| item_visivel(it, self.filtro, &fica) && !pensamento_vazio(it)).cloned().collect();
        if let Some(r) = self.resposta_viva.as_deref().filter(|_| self.filtro != Filtro::Tudo)
            && let Some(i) = resposta_repetida(&v, r)
        {
            v.remove(i);
        }
        self.visiveis = Rc::new(v);
        self.com_ao_vivo = self.ao_vivo().is_some();
    }

    fn barra(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let hist = self.sessao_historico.clone();
        let nome = match &hist {
            Some(h) => h.titulo.clone(),
            None => self.agente.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
        };
        // as ações valem para o agente principal do Claude; Assumir só quando a sessão não roda aqui
        // com um terminal comum à vista, as ações da sessão do Claude (escondida) saem da barra
        let com_shell = self.shell_atual.is_some();
        let principal_claude = !com_shell && self.de_outra_ia().is_none() && self.agente.as_ref().is_some_and(|a| a.kind == nucleo::tipos::AgentKind::Main && a.do_claude());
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
        // as abas: no painel, as abertas nele (sessões do Claude de qualquer sala, com "×"); na janela flutuante, os
        // terminais da sala (com um só, só o nome) e, ao lado, os terminais comuns da janela de conversa; na aba do
        // editor, só o nome (a aba é daquele agente)
        let com_abas = hist.is_none() && (self.encaixada() || (self.lugar != Lugar::Editor && (self.abas.len() >= 2 || !self.shells.is_empty())));
        let abas = com_abas.then(|| {
            use crate::painel::Aba;
            let ativa_agora = self.aba_ativa();
            let cor_status = |s: AgentStatus| match s {
                AgentStatus::Working => t.st_trabalhando,
                AgentStatus::Waiting => t.st_esperando,
                AgentStatus::Shell => t.st_shell,
                AgentStatus::Done => t.st_pronto,
                _ => t.st_ocioso,
            };
            let aba = |id: SharedString, ativa: bool| {
                // as abas não encolhem: com muitas, a faixa rola de lado (a roda do mouse, como as abas do editor)
                div()
                    .id(id)
                    .flex()
                    .flex_none()
                    .max_w(px(220.))
                    .h(px(24.))
                    .px(px(8.))
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(5.))
                    .text_size(px(12.5))
                    .font_weight(if ativa { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if ativa { cor("#f3f6fc").filter(|_| t.escuro).unwrap_or(t.texto) } else { t.apagado })
                    .when(ativa, |d| d.bg(t.selecionado))
                    .when(!ativa, |d| d.hover(|d| d.bg(t.hover).text_color(t.texto)))
                    // a aba não arrasta a janela nem a maximiza no clique duplo
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            };
            // o "×" da aba: fecha só ela (a sessão do Claude continua)
            let fechar = |id: SharedString, qual: Aba, dica: &'static str, cx: &mut Context<Self>| {
                let seletor = id.to_string();
                div()
                    .id(id)
                    .debug_selector(move || seletor)
                    .flex_none()
                    .px(px(3.))
                    .rounded(px(3.))
                    .hover(|d| d.bg(t.el_hover))
                    .tooltip(crate::dica::dica(dica))
                    .child("×")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.fechar_aba(qual.clone(), window, cx);
                    }))
            };
            // a aba de um terminal comum (no painel ou na janela de conversa)
            let aba_do_shell = |id: &str, ativa: bool, nome: String, numero: Option<usize>, cx: &mut Context<Self>| {
                let dica_aba = match self.pasta_do_shell(id) {
                    Some(p) => trf!("Terminal · {pasta}", pasta = p),
                    None => tr!("Terminal").to_string(),
                };
                aba(SharedString::from(format!("aba-shell:{id}")), ativa)
                    .tooltip(crate::dica::dica(dica_aba))
                    .child(svg().path("icons/terminal.svg").flex_none().size(px(14.)).text_color(if ativa { t.texto } else { t.apagado }))
                    .child(div().min_w_0().truncate().child(nome))
                    .when_some(numero, |d, n| d.child(div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(n.to_string())))
                    .child(fechar(SharedString::from(format!("fechar-shell:{id}")), Aba::Shell(id.to_string()), tr!("Fechar o terminal (encerra o shell)"), cx))
            };
            let faixa = div()
                .id("painel-faixa")
                .debug_selector(|| "painel-faixa".into())
                .flex()
                .items_center()
                .gap(px(2.))
                .min_w_0()
                .flex_shrink(1.)
                .overflow_x_scroll()
                .track_scroll(&self.rolagem_faixa);
            if self.encaixada() {
                let visiveis = self.abas_visiveis(cx);
                let (salas, agentes) = self.escritorio.as_ref().map(|e| (e.read(cx).snapshot.rooms.clone(), e.read(cx).snapshot.agents.clone())).unwrap_or_default();
                let escala = self.escala.round().max(1.) as u32;
                // a sessão recém-aberta ainda sem transcript não tem nome
                let nomes: Vec<String> = visiveis
                    .iter()
                    .map(|a| match a {
                        Aba::Claude(id) => agentes.iter().find(|x| x.id == *id).or(self.agente.as_ref().filter(|x| x.id == *id)).map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Claude".into()),
                        Aba::Shell(id) => self.nome_do_shell(id, cx),
                    })
                    .collect();
                let numeros = crate::painel::numerar(nomes.iter().map(|n| n.as_str()));
                // arrastando uma aba: ela fica apagada e uma risca marca onde cai
                let arrastando = cx.has_active_drag() && (self.arrasto_painel.is_some() || self.recebendo);
                let alvo = self.alvo_painel.clone().filter(|_| arrastando);
                let marcador = || div().absolute().left_0().top(px(3.)).bottom(px(3.)).w(px(2.)).bg(t.foco);
                let ultima = visiveis.last().cloned();
                let itens: Vec<AnyElement> = visiveis
                    .iter()
                    .enumerate()
                    .zip(nomes)
                    .zip(numeros)
                    .map(|(((k, a), nome), numero)| {
                        let ativa = ativa_agora.as_ref() == Some(a);
                        let qual = a.clone();
                        let nome_arrasto = nome.clone();
                        let el = match a {
                            Aba::Shell(id) => aba_do_shell(id, ativa, nome, numero, cx),
                            Aba::Claude(id) => {
                                let ag = agentes.iter().find(|x| x.id == *id).or(self.agente.as_ref().filter(|x| x.id == *id));
                                let sala = ag.and_then(|g| salas.iter().find(|r| r.id == g.room_id)).map(|r| r.name.clone()).unwrap_or_default();
                                let status = ag.map(|g| g.status).unwrap_or(AgentStatus::Offline);
                                let precisa = status == AgentStatus::Waiting;
                                let dica_aba = match (sala.is_empty(), precisa) {
                                    (_, true) if !sala.is_empty() => trf!("{nome} · projeto {sala} · precisa de você", nome, sala),
                                    (_, true) => trf!("{nome} · precisa de você", nome),
                                    (false, false) => trf!("{nome} · projeto {sala}", nome, sala),
                                    (true, false) => nome.clone(),
                                };
                                aba(SharedString::from(format!("aba:{id}")), ativa)
                                    .tooltip(crate::dica::dica(dica_aba))
                                    .children(ag.map(|g| div().flex_none().size(px(16.)).rounded(px(3.)).overflow_hidden().child(img(self.avatares.de(g, escala)).size(px(16.)))))
                                    .child(div().flex_none().size(px(6.)).rounded_full().bg(cor_status(status)))
                                    .child(div().min_w_0().truncate().child(nome))
                                    .when_some(numero, |d, n| d.child(div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(n.to_string())))
                                    .child(fechar(SharedString::from(format!("fechar-aba:{id}")), qual.clone(), tr!("Tirar do painel (a sessão continua)"), cx))
                            }
                        };
                        let q2 = qual.clone();
                        let fraca = cx.entity().downgrade();
                        let arrastada = arrastando && self.arrasto_painel.as_ref() == Some(a);
                        let antes_dela = alvo.as_ref().is_some_and(|x| x.antes.as_ref() == Some(a));
                        let depois_dela = alvo.as_ref().is_some_and(|x| x.antes.is_none()) && ultima.as_ref() == Some(a);
                        let seletor = format!("painel-aba:{}", crate::painel::id_de_arrasto(a));
                        let q3 = qual.clone();
                        el.relative()
                            // os testes de arrastar acham a aba por aqui
                            .debug_selector(move || seletor)
                            .when(arrastada, |d| d.opacity(0.5))
                            .when(antes_dela, |d| d.child(marcador()))
                            .when(depois_dela, |d| d.child(div().absolute().right_0().top(px(3.)).bottom(px(3.)).w(px(2.)).bg(t.foco)))
                            // arrastar a aba muda a ordem; a de uma sessão do Claude, arrastada para a área dos editores,
                            // vira uma aba lá (o mesmo valor do arrasto das abas do editor)
                            .on_drag(crate::ide::ArrastoAba { id: crate::painel::id_de_arrasto(&qual), grupo: crate::ide::DE_PAINEL }, move |a, _, _, cx| {
                                let aba = crate::painel::aba_do_arrasto(&a.id);
                                let _ = fraca.update(cx, |c: &mut Conversa, cx| {
                                    c.arrasto_painel = aba;
                                    c.alvo_painel = None;
                                    cx.notify();
                                });
                                let nome = nome_arrasto.clone();
                                cx.new(|_| crate::ide::FantasmaArquivo { nome })
                            })
                            .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<crate::ide::ArrastoAba>, _, cx| {
                                if ev.bounds.contains(&ev.event.position) && this.aceita(ev.drag(cx)) {
                                    let visiveis = this.abas_visiveis(cx);
                                    let direita = ev.event.position.x > ev.bounds.center().x;
                                    this.definir_alvo_painel(Some(crate::painel::alvo_sobre(&visiveis, k, direita)), cx);
                                }
                            }))
                            .on_drop(cx.listener(|this, a: &crate::ide::ArrastoAba, _, cx| this.soltar_aba_painel(a, cx)))
                            .on_click(cx.listener(move |this, _, _, cx| this.ativar(qual.clone(), cx)))
                            .on_aux_click(Self::fechar_no_meio(q2, cx))
                            // botão direito: as opções daquela aba (`conversa/menu_abas.rs`)
                            .on_mouse_down(
                                gpui::MouseButton::Right,
                                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    let (x, y) = (f32::from(e.position.x), f32::from(e.position.y));
                                    if let Aba::Claude(id) = &q3 {
                                        this.menu_da_sessao(id.clone(), x, y, false, window, cx);
                                    }
                                }),
                            )
                            .into_any_element()
                    })
                    .collect();
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .min_w_0()
                    .flex_shrink(1.)
                    .child(
                        faixa
                            // fora das abas, a aba arrastada não cai em lugar nenhum
                            .on_drag_move(cx.listener(|this, _: &gpui::DragMoveEvent<crate::ide::ArrastoAba>, _, cx| this.definir_alvo_painel(None, cx)))
                            .children(itens),
                    )
                    // o "+": um terminal comum novo na pasta do projeto, como o do painel do VS Code
                    .child(
                        div()
                            .id("painel-novo-terminal")
                            .debug_selector(|| "painel-novo-terminal".into())
                            .flex_none()
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .hover(|d| d.bg(t.hover))
                            .tooltip(crate::dica::dica(tr!("Novo terminal (na pasta do projeto)")))
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| this.novo_shell_no_projeto(cx)))
                            .child(svg().path("icons/plus.svg").size(px(15.)).text_color(t.texto)),
                    )
                    .into_any_element()
            } else {
                let nomes: Vec<String> = self.shells.iter().map(|s| self.nome_do_shell(&s.id, cx)).collect();
                let numeros = crate::painel::numerar(nomes.iter().map(|n| n.as_str()));
                let shells: Vec<AnyElement> = self
                    .shells
                    .iter()
                    .zip(nomes)
                    .zip(numeros)
                    .map(|((s, nome), numero)| {
                        let qual = Aba::Shell(s.id.clone());
                        let q2 = qual.clone();
                        let seletor = format!("janela-aba:shell:{}", s.id);
                        aba_do_shell(&s.id, ativa_agora.as_ref() == Some(&qual), nome, numero, cx)
                            .debug_selector(move || seletor)
                            .on_click(cx.listener(move |this, _, _, cx| this.ativar(qual.clone(), cx)))
                            .on_aux_click(Self::fechar_no_meio(q2, cx))
                            .into_any_element()
                    })
                    .collect();
                faixa
                    .children(self.sessoes_da_barra().into_iter().map(|a| {
                        let ativa = matches!(&ativa_agora, Some(Aba::Claude(id)) if *id == a.id);
                        let id = a.id.clone();
                        let seletor = format!("janela-aba:{}", a.id);
                        aba(SharedString::from(format!("aba:{}", a.id)), ativa)
                            .debug_selector(move || seletor)
                            .tooltip(crate::dica::dica(a.nome.clone()))
                            .child(div().flex_none().size(px(6.)).rounded_full().bg(cor_status(a.status)))
                            .child(div().min_w_0().truncate().child(a.nome.clone()))
                            // o número fica fora do corte do nome, para as abas iguais se distinguirem
                            .when_some(a.numero, |d, n| d.child(div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(n.to_string())))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.agente_id.as_deref() == Some(id.as_str()) {
                                    if this.shell_atual.is_some() {
                                        this.voltar_a_sessao(cx);
                                    } else if this.claude_na_tela() {
                                        this.focar_claude(window, cx);
                                    }
                                    cx.notify();
                                } else {
                                    this.abrir_agente(id.clone(), cx);
                                }
                            }))
                    }))
                    .children(shells)
                    .into_any_element()
            }
        });
        // a alça: o ícone (fora do painel) e o nome ou as abas (os botões à direita não arrastam)
        let fora = self.fora;
        // no painel de baixo, só as abas (cada uma se arrasta); nos outros lugares, o ícone de pegar antes do nome
        let com_pegador = !self.encaixada() || hist.is_some();
        let max = self.max;
        // encaixada embaixo, a janela não se move: só o clique duplo maximiza (na aba do editor, nem isso)
        let movel = fora.is_none() && !max && self.lugar == Lugar::Janela;
        let alca = div()
            .id("alca")
            .debug_selector(|| "alca".into())
            .flex()
            .flex_1()
            // estreita (a aba num grupo dividido): a alça fica com o ícone e o começo do nome; os botões é que cortam. No
            // painel, cabe também um pedaço da faixa das abas (que rola)
            .min_w(px(if self.encaixada() { 260. } else { 110. }))
            .overflow_hidden()
            .h_full()
            .items_center()
            .gap(px(8.))
            .when(movel, |d| d.cursor(gpui::CursorStyle::OpenHand))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    if this.fora.is_some() {
                        // janela do sistema: quem move é o compositor
                        window.start_window_move();
                        return;
                    }
                    if e.click_count == 2 && this.lugar != Lugar::Editor {
                        // clique duplo: tira da tela toda ou devolve ao lugar (e esquece a posição guardada)
                        // no painel de baixo, maximiza e volta (como o "Maximize Panel Size" do VS Code)
                        if this.max {
                            this.max = false;
                        } else if this.encaixada() {
                            this.max = true;
                            this.focar_pendente = true;
                        } else {
                            this.solta = None;
                        }
                        this.pegada = None;
                        if let Some(f) = this.ao_mudar_caixa.clone() {
                            cx.defer(move |cx| f(cx));
                        }
                        cx.notify();
                    } else if !this.max && this.lugar == Lugar::Janela {
                        this.pegada = Some(Pegada { mouse: e.position, caixa: this.caixa_atual, borda: None });
                    }
                }),
            )
            .when(movel, |d| d.on_drag(Arrasto, |_, _, _, cx| cx.new(|_| Nada)))
            .when(com_pegador, |d| d.child({
                // o ícone: arrastado para a área dos editores, a sessão à vista vira uma aba (num grupo ou dividindo,
                // como no VS Code); na aba do editor, quem arrasta é a aba da IDE
                let pegavel = fora.is_none() && self.lugar != Lugar::Editor && hist.is_none();
                let arrasto = self.agente_id.clone().filter(|_| pegavel).map(|a| crate::ide::ArrastoAba::conversa(&a, if self.encaixada() { crate::ide::DE_PAINEL } else { crate::ide::DE_FORA }));
                let nome_arrasto = self.titulo_da_aba().0;
                div()
                    .id("pegador")
                    .debug_selector(|| "pegador".into())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(svg().path("icons/square-terminal.svg").size(px(16.)).text_color(t.destaque))
                    // só a conversa do histórico (para ler) se diz: a sessão viva não precisa de rótulo
                    .when(hist.is_some(), |d| d.child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(tr!("histórico"))))
                    .when_some(arrasto, |d, arrasto| {
                        d.cursor(gpui::CursorStyle::OpenHand)
                            .tooltip(crate::dica::dica(tr!("Arraste para a área dos editores para virar uma aba")))
                            .on_drag(arrasto, move |_, _, _, cx| {
                                let nome = nome_arrasto.clone();
                                cx.new(|_| crate::ide::FantasmaArquivo { nome })
                            })
                    })
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(com_pegador, |d| d.pl(px(10.)).border_l_1().border_color(t.linha))
                    .min_w_0()
                    .flex_1()
                    .when(abas.is_none(), |d| d.child(div().min_w_0().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(cor("#f3f6fc").filter(|_| t.escuro).unwrap_or(t.texto)).child(nome)))
                    .children(abas)
                    .when(hist.is_none() && !self.sala.is_empty() && self.lugar == Lugar::Janela, |d| d.child(div().min_w(px(30.)).truncate().text_size(px(12.)).text_color(t.apagado).child(trf!("projeto {sala}", sala = self.sala))))
                    .when_some(hist.clone(), |d, h| {
                        let quando = chrono::DateTime::from_timestamp_millis(h.inicio)
                            .map(|x| {
                                use chrono::Datelike;
                                let x = x.with_timezone(&chrono::Local);
                                format!("{}, {}", traducao::dia_mes(x.day(), x.month()), x.format("%H:%M"))
                            })
                            .unwrap_or_default();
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
            // o histórico de conversas da pasta (o relógio da extensão do VS Code): retomar uma fechada
            .when(!com_shell && hist.is_none() && self.de_outra_ia().is_none() && self.cwd.is_some() && self.agente.is_some(), |d| {
                d.child(
                    icone_btn("historico-pasta", "rotate-ccw-clock")
                        .debug_selector(|| "conversa-historico-pasta".into())
                        .when(self.historico_pasta.is_some(), |d| d.bg(t.hover))
                        .tooltip(crate::dica::dica(tr!("Conversas desta pasta (retomar uma fechada)")))
                        .on_click(cx.listener(|this, e: &gpui::ClickEvent, window, cx| {
                            let p = e.position();
                            this.alternar_historico_pasta((f32::from(p.x) - 380., f32::from(p.y) + 14.), window, cx);
                        })),
                )
            })
            .when(!com_shell && !self.claude_na_tela() && !self.vazia(), |d| d.child(icone_btn("buscar", "search").tooltip(crate::dica::dica(crate::atalhos::com_tecla(cx, tr!("Buscar na conversa"), crate::atalhos::Acao::ConversaBuscar))).on_click(cx.listener(|this, _, window, cx| {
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
                    .min_w_0()
                    .overflow_hidden()
                    .children(self.msg.clone().map(|(m, erro)| div().id("msg").max_w(px(220.)).truncate().text_size(px(12.)).text_color(if erro { t.erro } else { t.apagado }).tooltip(crate::dica::dica(m.clone())).child(m)))
                    // na barra, só o que a situação pede (continuar a sessão parada, assumir a de outro terminal); Bifurcar,
                    // Abrir na conversa, Encerrar e o resto ficam no "⋯"
                    .when(principal_claude && parado, |d| d.child(botao("continuar", tr!("Continuar conversa")).on_click(cx.listener(|this, _, _, cx| this.acao_do_agente("continuar", cx)))))
                    .when(principal_claude && !parado && !daqui, |d| {
                        d.child(botao("assumir", if confirma == Some("assumir") { tr!("Confirmar?") } else { tr!("Assumir daqui") }).on_click(cx.listener(|this, _, _, cx| this.acao_do_agente("assumir", cx))))
                    }),
            )
            // um terminal na pasta da sessão, para rodar comandos sem o Claude: na janela de conversa, numa aba ao lado
            // dela; na principal (que tem o painel de baixo), o do sistema
            .when(fora.is_some() && hist.is_none() && self.cwd.is_some() && self.agente_id.is_some(), |d| {
                d.child(icone_btn("terminal-na-aba", "terminal").debug_selector(|| "barra-terminal-na-aba".into()).tooltip(crate::dica::dica(tr!("Abrir um terminal nesta pasta, numa aba ao lado"))).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(cwd) = this.cwd.clone() {
                        this.novo_shell(cwd, this.conta.clone(), cx);
                    }
                })))
            })
            .when(fora.is_none() && !com_shell && hist.is_none() && self.cwd.is_some() && self.agente_id.is_some(), |d| {
                d.child(icone_btn("terminal-externo", "terminal").debug_selector(|| "barra-terminal-externo".into()).tooltip(crate::dica::dica(tr!("Abrir um terminal nesta pasta (o do sistema, fora do Office)"))).on_click(cx.listener(|this, _, _, cx| this.abrir_terminal_externo(cx))))
            })
            // o "⋯": as ações da sessão (as do botão direito na aba) e as da janela
            .when(!com_shell && hist.is_none() && self.agente_id.is_some(), |d| {
                d.child(icone_btn("mais", "ellipsis").debug_selector(|| "barra-mais".into()).tooltip(crate::dica::dica(tr!("Mais ações"))).on_click(cx.listener(|this, e: &gpui::ClickEvent, window, cx| {
                    let p = e.position();
                    this.menu_da_barra(f32::from(p.x) - 200., f32::from(p.y) + 14., false, window, cx);
                })))
            })
            // o sino: outro terminal precisa de você (o número quando são vários)
            .when(!outros.is_empty(), |d| {
                let n = outros.len();
                d.child(
                    div()
                        .id("sino")
                        .debug_selector(|| "sino".into())
                        .tooltip(crate::dica::dica(tr!("Outro terminal precisa de você")))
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
                                this.atender(lista[0].id.clone(), cx);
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
            .when(fora.is_none() && self.lugar != Lugar::Editor, |d| {
                // no painel de baixo, a setinha do VS Code (para cima: ocupa a área central; para baixo: volta à altura)
                let icone = match (max, self.encaixada()) {
                    (true, true) => "chevron-down",
                    (false, true) => "chevron-up",
                    (true, false) => "minimize-2",
                    (false, false) => "maximize-2",
                };
                d.child(icone_btn("maximizar", icone).debug_selector(|| "barra-maximizar".into()).tooltip(crate::dica::dica(match (max, self.encaixada()) {
                    (true, true) => tr!("Restaurar o tamanho do painel (clique duplo na barra)"),
                    (true, false) => tr!("Voltar ao tamanho"),
                    (false, true) => tr!("Maximizar o painel (clique duplo na barra)"),
                    (false, false) => tr!("Maximizar"),
                })).on_click(cx.listener(|this, _, _, cx| {
                    this.max = !this.max;
                    this.pegada = None;
                    // o teclado continua no terminal à vista (o Claude ou o shell)
                    this.focar_pendente = true;
                    cx.notify();
                })))
            })
            // a janela separada volta para dentro por aqui (levar para ela, mais uma janela e mudar de lugar estão no "⋯")
            .when(fora == Some(Fora::Separada) && self.ao_separar.is_some(), |d| {
                d.child(icone_btn("separar", "square-arrow-down-left").tooltip(crate::dica::dica(tr!("Voltar para dentro do Office"))).on_click(cx.listener(|this, _, window, cx| {
                    if let Some(f) = this.ao_separar.clone() {
                        f(this.agente_id.clone(), window, cx);
                    }
                })))
            })
            .child(icone_btn("fechar", "x").tooltip(crate::dica::dica(if self.encaixada() { trf!("Fechar o painel (as sessões continuam; {tecla} reabre)", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::AlternarPainel)) } else if fora.is_some() && !self.shells.is_empty() { tr!("Fechar (a sessão continua; o terminal da aba fecha)").to_string() } else { tr!("Fechar (a sessão continua)").to_string() })).on_click(cx.listener(|this, _, window, cx| {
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
                .occlude()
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
                    let seletor = format!("sino:{}", a.id);
                    div()
                        .id(SharedString::from(seletor.clone()))
                        .debug_selector(move || seletor)
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(4.))
                        .truncate()
                        .hover(|d| d.bg(t.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            this.atender(id.clone(), cx);
                            cx.notify();
                        }))
                        .child(format!("{} — {}", a.name, modelo::motivo_da_espera(a.permission.as_ref(), a.waiting_for.as_deref(), a.activity.as_ref().map(|x| x.text.as_str()))))
                }))
                .into_any_element(),
        )
    }

    fn ferramentas(&self, t: &Tema, com_claude: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = com_claude;
        // numa sessão de outra IA, no lugar dos filtros: de quem é o terminal e a pasta
        let outra = self.de_outra_ia().map(|ia| trf!("{ia} no terminal, em {pasta}", ia = ia.nome, pasta = self.pty.as_ref().map(|p| p.cwd.clone()).or_else(|| self.cwd.clone()).unwrap_or_default()));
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
            .when_some(outra.clone(), |d, o| d.child(div().text_size(px(11.5)).text_color(t.apagado).truncate().child(o)))
            .when(outra.is_none(), |d| d.child(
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
                            this.ir_para_o_fim();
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
                        .child(traducao::traduzir(rotulo))
                })),
            ))
    }

    /// O rodapé da conversa nativa: o pedido, o erro, a fila, a caixa de mensagem e a barra (modo, modelo, contexto).
    fn pe_nativo(&mut self, t: &Tema, c: &CoresTerm, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use crate::nativo_ui as nu;
        if self.caixa.is_none() {
            let caixa = cx.new(|cx| TextareaState::new(window, cx).submit_on_enter(true).auto_grow(1, 8).placeholder(crate::nativo_ui::texto_da_caixa_vazia(false, false, false, "default")));
            self._sub_caixa = Some(cx.subscribe_in(&caixa, window, |this: &mut Conversa, caixa, ev: &InputEvent, window, cx| {
                if let InputEvent::Change = ev {
                    // o rascunho fica guardado no app: a aba desmontada (trocar de projeto) volta com ele
                    if let Some(a) = this.agente_id.clone() {
                        let texto = caixa.read(cx).value().to_string();
                        fila::guardar_rascunho(cx, &a, &texto);
                    }
                    this.atualizar_sugestoes(cx);
                    cx.notify();
                }
                if let InputEvent::PressEnter { shift: false, secondary } = ev {
                    // com "Enviar com Ctrl+Enter", o Enter só quebra a linha (`conversa/enviar_tecla.rs`)
                    if enviar_tecla::ao_enter(*secondary, enviar_tecla::ctrl_envia(cx)) == enviar_tecla::AoEnter::NovaLinha {
                        caixa.update(cx, |c, cx| c.insert("\n", window, cx));
                        return;
                    }
                    // Enter no meio de um ditado (voxtype): quebra a linha; quem manda é o seu Enter
                    if !*secondary && this.rajada.enter_do_ditado(crate::escritorio::agora_ms()) {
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
            // a caixa nova de uma sessão que tinha texto escrito (a aba que voltou) começa com ele
            if let Some(r) = self.agente_id.as_deref().and_then(|a| fila::rascunho(cx, a)) {
                caixa.update(cx, |c, cx| c.set_value(r, window, cx));
            }
            self.caixa = Some(caixa);
        }
        let caixa = self.caixa.clone().expect("criada acima");
        if std::mem::take(&mut self.trocar_rascunho) {
            let r = self.agente_id.as_deref().and_then(|a| fila::rascunho(cx, a)).unwrap_or_default();
            caixa.update(cx, |c, cx| c.set_value(r, window, cx));
        }
        // o rascunho guardado acompanha a caixa (também quando o app a limpa, ao mandar: aí ele sai)
        if let Some(a) = self.agente_id.clone() {
            let texto = caixa.read(cx).value().to_string();
            if fila::rascunho(cx, &a).unwrap_or_default() != texto {
                fila::guardar_rascunho(cx, &a, &texto);
            }
        }
        let mut colar = std::mem::take(&mut self.colar_pendente);
        // a mensagem a que a conversa voltou (`/rewind`), para você mudar e mandar de novo
        colar.extend(self.agente_id.as_deref().and_then(|a| paineis::texto_para(a, cx)));
        if !colar.is_empty() {
            caixa.update(cx, |c, cx| {
                for texto in &colar {
                    c.insert(texto, window, cx);
                }
                c.focus(window, cx);
            });
        }
        let est = self.estado.clone().unwrap_or_default();
        let fim = est.encerrado.is_some();
        let ocupado = est.ocupado;
        // o texto da caixa vazia, como o da extensão ("Peça ao Claude para editar…", "Responder ao Claude…")
        // com a sugestão de próximo pedido, ela no lugar (apagada, numa linha), com "Tab para usar" ao lado
        let proximo = self.proximo_pedido(cx);
        let placeholder: SharedString = match &proximo {
            Some(s) => proximo_pedido::em_uma_linha(s).into(),
            None => nu::texto_da_caixa_vazia(fim, ocupado, !self.log.itens.is_empty(), &est.modo).into(),
        };
        caixa.update(cx, |c, cx| c.set_placeholder(placeholder, window, cx));
        let dica_tab = proximo.is_some().then(|| {
            div()
                .flex_none()
                .ml(px(8.))
                .mt(px(2.))
                .px(px(5.))
                .rounded(px(3.))
                .border_1()
                .border_color(t.linha)
                .text_size(px(11.))
                .line_height(px(16.))
                .text_color(t.apagado)
                .whitespace_nowrap()
                .child(tr!("Tab para usar"))
        });
        let pedido = self.agente.as_ref().and_then(|a| a.permission.clone()).filter(|p| p.nativo);
        // o pedido do campo do motivo já saiu (respondido noutro lugar, cancelado): o campo some
        if self.recusa.as_ref().is_some_and(|(i, _, _)| pedido.as_ref().is_none_or(|p| p.id != *i)) {
            self.recusa = None;
        }
        if self.campo_outro.as_ref().is_some_and(|(i, _, _, _)| pedido.as_ref().is_none_or(|p| p.id != *i)) {
            self.campo_outro = None;
        }
        let fraca = cx.entity().downgrade();
        let cartao = pedido.map(|p| {
            let pid = p.id.clone();
            let f = fraca.clone();
            let vazias = HashMap::new();
            let (marcadas, aba) = if self.marcadas.0 == p.id { (&self.marcadas.1, self.aba_pergunta) } else { (&vazias, None) };
            let estado = nu::EstadoDoCartao {
                marcadas,
                aba,
                motivo: self.recusa.as_ref().map(|(_, campo, _)| campo),
                outro: self.campo_outro.as_ref().map(|(_, q, campo, _)| (*q, campo)),
            };
            let el = nu::cartao(
                &p,
                estado,
                t,
                c,
                Rc::new(move |escolha, window, cx| {
                    let pid = pid.clone();
                    let _ = f.update(cx, |this: &mut Conversa, cx| this.escolher(pid, escolha, window, cx));
                }),
            );
            // Esc no campo do motivo ou do "Outro": desiste (antes de o campo ver a tecla). O cartão rola e encolhe
            // quando não cabe: a caixa e a barra dela ficam sempre à vista
            div()
                .id("nat-cartao")
                .debug_selector(|| "nat-cartao".into())
                .min_h_0()
                .overflow_y_scroll()
                .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key != "escape" {
                        return;
                    }
                    if this.recusa.is_some() {
                        cx.stop_propagation();
                        this.fechar_motivo(window, cx);
                    } else if this.campo_outro.is_some() {
                        cx.stop_propagation();
                        this.fechar_outro(window, cx);
                    }
                }))
                .child(el)
        });
        let fila: Vec<String> = est.fila.iter().map(|f| if f.imagens > 0 { format!("{} {}", f.texto, trn!(f.imagens, "[{n} imagem]", "[{n} imagens]")) } else { f.texto.clone() }).collect();
        let fila_local = self.fila_local_el(t, c, cx);
        let claude_novo = self.aviso_claude_novo(t, cx);
        let microfone = (!fim).then(|| self.microfone(t, cx));
        let cartao_ditado = self.cartao_ditado(t, cx);
        let painel = self.painel_el(t, c, cx);
        let barra = self.barra_da_caixa(t, &est, cx);
        let veu = t.tinta(0.04);
        div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            // arquivos soltos aqui: imagens viram anexos; o resto, @caminho
            .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(veu))
            .on_drop(cx.listener(|this, p: &gpui::ExternalPaths, window, cx| this.soltar(p.paths(), window, cx)))
            .drag_over::<crate::ide::ArrastoArquivo>(move |s, _, _, _| s.bg(veu))
            .on_drop(cx.listener(|this, a: &crate::ide::ArrastoArquivo, window, cx| this.soltar(std::slice::from_ref(&a.caminho), window, cx)))
            .children(painel)
            .children(cartao)
            .children(cartao_ditado)
            .children(self.erro.clone().or(est.erro.clone()).map(|e| div().px(px(16.)).pt(px(6.)).text_color(t.erro).child(e)))
            .children(avisos::el(est.aviso.as_ref(), t, c))
            .children(claude_novo)
            .children(self.aviso.clone().map(|a| {
                let d = div().px(px(16.)).pt(px(6.)).flex().flex_wrap().items_center().gap(px(8.)).text_color(t.st_esperando).child(a);
                if !self.aviso_do_terminal {
                    return d;
                }
                d.child(
                    botao_do_aviso("nat-aviso-terminal", tr!("Abrir no terminal"), t)
                        .on_click(cx.listener(|this, _, _, cx| this.levar_ao_terminal(cx))),
                )
            }))
            // ligado, só a pílula do botão Remote Control diz (o link fica no menu dele, para copiar); aqui, só o erro
            .children(est.remoto.clone().filter(|_| !fim).and_then(|r| match (r.url, r.erro) {
                (None, Some(e)) => Some(div().px(px(16.)).pt(px(6.)).text_size(px(12.)).text_color(t.erro).child(trf!("Remote Control: {e}", e)).into_any_element()),
                _ => None,
            }))
            .children(fila.into_iter().map(|f| {
                div().px(px(16.)).pt(px(4.)).flex().items_center().gap(px(8.)).text_color(c.dim).children(crate::icone_emoji::icone("⏳", 12., c.dim, t)).child(div().min_w_0().truncate().child(f))
            }))
            .children(fila_local)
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
            // a caixa (como a da extensão): o texto em cima, com o microfone no canto; embaixo a barra (`barra_caixa.rs`)
            .child(
                div()
                    .mx(px(12.))
                    .mt(px(6.))
                    .mb(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(t.linha_forte)
                    .bg(t.el_fundo)
                    .flex()
                    .flex_col()
            .child(
                div()
                    .relative()
                    .flex()
                    .items_start()
                    .pt(px(8.))
                    .pl(px(12.))
                    .pr(px(36.))
                    .pb(px(4.))
                    .font_family(SharedString::from(t.fontes.ui.clone()))
                    .text_size(px(13.5))
                    .line_height(px(LINHA_NATIVA))
                    .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                        let k = &e.keystroke;
                        let m = &k.modifiers;
                        if k.key_char.as_ref().is_some_and(|c| c.chars().count() == 1) && !m.control && !m.alt && !m.platform {
                            this.rajada.tecla(crate::escritorio::agora_ms());
                        }
                        // Ctrl+D: o microfone (apertar e soltar; segurando, grava enquanto segura)
                        if this.tecla_do_microfone(e, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_key_up(cx.listener(|this, e: &gpui::KeyUpEvent, window, cx| {
                        if crate::atalhos::solta_a_do_microfone(cx, &e.keystroke.key) {
                            this.soltar_microfone(window, cx);
                        }
                    }))
                    .child(div().flex_1().min_w_0().child(Textarea::new(&caixa).appearance(false).bordered(false).disabled(fim)))
                    .children(dica_tab)
                    .children(microfone)
                    .children(self.sug.as_ref().map(|sg| {
                // o menu de "/" (como o da extensão do VS Code): o comando, os argumentos e a descrição; os que só
                // existem no terminal, marcados. ↑ ↓ escolhem, Enter manda (ou completa, se pede argumentos), Tab completa
                let rolagem = self.rolagem_sug.clone();
                div()
                    .id("sugestoes")
                    .occlude()
                    .absolute()
                    .left(px(-1.))
                    .right(px(-1.))
                    .bottom(gpui::relative(1.))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .track_scroll(&rolagem)
                    .p(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(t.linha_forte)
                    .bg(t.elevado)
                    .shadow_lg()
                    .font_family(SharedString::from(t.fontes.editor.clone()))
                    .children(sg.itens.iter().enumerate().map(|(i, it)| {
                        let atual = i == sg.i;
                        div()
                            .id(SharedString::from(format!("sug:{i}")))
                            .flex()
                            .items_baseline()
                            .gap(px(10.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .text_color(t.texto)
                            .when(atual, |d| d.bg(t.selecionado))
                            .hover(|d| d.bg(t.hover))
                            .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, _, window, cx| {
                                this.escolher_sugestao(i, true, window, cx);
                                cx.stop_propagation();
                            }))
                            .child(div().flex_none().whitespace_nowrap().when(it.so_terminal, |d| d.text_color(t.apagado)).child(it.rotulo.clone()))
                            .children(it.argumentos.clone().map(|a| div().flex_none().max_w(px(220.)).truncate().text_size(px(12.)).text_color(t.fraco).child(a)))
                            .children(it.detalhe.clone().map(|d| div().flex_1().min_w_0().truncate().font_family(SharedString::from(t.fontes.ui.clone())).text_size(px(12.)).text_color(t.apagado).child(d)))
                            .when(it.so_terminal, |d| {
                                d.child(div().flex_none().px(px(5.)).rounded(px(3.)).border_1().border_color(t.linha).font_family(SharedString::from(t.fontes.ui.clone())).text_size(px(11.)).text_color(t.apagado).child(tr!("no terminal")))
                            })
                    }))
                    .into_any_element()
            })),

            )
            .child(barra),
            )
            .children(self.aviso_do_ditado(t))
            // a lista das tarefas some junto com a última delas
            .children(self.menu.filter(|q| *q != "tarefas" || self.agente.as_ref().is_some_and(|a| !crate::nativo_ui::tarefas_rodando(&a.id, &self.agentes).is_empty())).map(|qual| self.menu_rodape(qual, &est, t, cx)))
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
        self.termo_buscado = termo.to_string();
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
            let campo = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).placeholder(tr!("Buscar na conversa")));
            self._sub_busca = Some(cx.subscribe_in(&campo, window, |this: &mut Conversa, campo, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => {
                    let termo = campo.read(cx).value().to_string();
                    if termo != this.termo_buscado {
                        this.rebuscar(&termo);
                        cx.notify();
                    }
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

    /// "Abrir no terminal" / "Abrir na conversa": a mesma conversa no outro modo.
    fn trocar_modo(&mut self, modo: sessoes::ModoSessao, cx: &mut Context<Self>) {
        let Some(p) = self.pty.clone() else { return };
        self.trocar_modo_do_pty(p.id, modo, cx);
    }

    /// A troca de modo da sessão no terminal `id` (o da barra ou o de uma aba, pelo menu dela).
    fn trocar_modo_do_pty(&mut self, id: String, modo: sessoes::ModoSessao, cx: &mut Context<Self>) {
        let Some(s) = self.sessoes_do_app(cx) else { return };
        self.msg = Some((tr!("Trocando…").into(), false));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { s.trocar_modo(&id, sessoes::Abrir { modo: Some(modo), ..Default::default() }) }).await;
            let nova = r.as_ref().ok().map(|p| p.agent_id.clone());
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                c.msg = r.err().map(|e| (trf!("Não deu: {e}", e = e.mensagem), true));
                if let Some(agente) = nova {
                    c.abrir_agente(agente, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pe(&self, t: &Tema, c: &CoresTerm, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .child(glifo_do_pe(glifo, cor_glifo, t))
                    .child(div().min_w_0().truncate().child(r.texto))
                    .children(tempo.map(|x| div().flex_none().text_color(c.dim).child(x))),
            )
            .child({
                // parado (a sessão acabou): a caixa vira o "Continuar conversa", que reabre o Claude Code aqui
                let parado = self.agente.as_ref().is_some_and(|a| a.status == AgentStatus::Offline && a.kind == nucleo::tipos::AgentKind::Main && a.do_claude());
                div()
                    .id("pe-caixa")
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
                    .when(!parado, |d| d.child(tr!("Para responder, use o terminal do Claude Code")))
                    .when(parado, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.border_color(t.destaque).text_color(t.texto))
                            .child(tr!("Continuar conversa: reabre o Claude Code aqui"))
                            .on_click(cx.listener(|this, _, _, cx| this.acao_do_agente("continuar", cx)))
                    })
            })
    }
}

impl Conversa {
    /// A linha de estado da conversa nativa: trabalhando (com a fase e os tokens), esperando ou pronto.
    fn status_nativo(&self, t: &Tema, c: &CoresTerm) -> impl IntoElement {
        let est = self.estado.clone().unwrap_or_default();
        let (glifo, cor_glifo, texto) = if est.encerrado.is_some() {
            ("■", c.dim, tr!("Sessão encerrada").to_string())
        } else if est.ocupado {
            let fase = est.fase.clone().unwrap_or_else(|| tr!("Trabalhando").into());
            let tok = est.tokens.map(|n| format!(" · {} tokens", crate::gaveta::formatar_tokens(n))).unwrap_or_default();
            let tempo = est.desde.map(|d| format!(" · {}", modelo::format_elapsed(self.agora - d))).unwrap_or_default();
            ("✻", c.pensando, format!("{fase}…{tempo}{tok}"))
        } else if self.agente.as_ref().is_some_and(|a| a.permission.is_some()) {
            ("✋", t.st_esperando, tr!("Esperando você").to_string())
        } else {
            ("○", c.dim, tr!("Aguardando o próximo prompt").to_string())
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
            .child(match crate::icone_emoji::nome(glifo) {
                Some(_) => glifo_do_pe(glifo, cor_glifo, t),
                None => mono_sistema(div()).text_color(cor_glifo).child(glifo).into_any_element(),
            })
            .child(div().min_w_0().truncate().child(texto))
    }
}

/// O sinal do estado no pé da conversa: ✋ e ⏳ viram o ícone (mão, ampulheta); ✻ ○ ■ ficam como texto.
fn glifo_do_pe(glifo: &'static str, cor: Hsla, t: &Tema) -> AnyElement {
    if crate::icone_emoji::nome(glifo).is_some() {
        div().flex().items_center().children(crate::icone_emoji::icone(glifo, 13., cor, t)).into_any_element()
    } else {
        div().text_color(cor).child(glifo).into_any_element()
    }
}

/// Bloco de texto que recolhe quando é longo ("… +N linhas" expande; "recolher" volta).
#[allow(clippy::too_many_arguments)]
fn recolhivel(texto: &str, max_linhas: usize, aberto: bool, chave: String, cor_texto: Hsla, c: &CoresTerm, conversa: &WeakEntity<Conversa>, ix: usize) -> AnyElement {
    let p = split_preview(texto, max_linhas, max_linhas * 200);
    if !p.recolhido {
        return div().text_color(cor_texto).child(markdown::texto_com_links(&p.texto, &ctx_links())).into_any_element();
    }
    let mostrado = if aberto { p.texto.clone() } else { format!("{}{}", &p.texto[..p.head_end], if p.reticencias { "…" } else { "" }) };
    let rotulo = if aberto { tr!("recolher").to_string() } else { more_label(p.linhas_escondidas) };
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
    mono_sistema(div().flex_none().w(px(celula()))).text_color(cor).child(texto.to_string())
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
        None => (tr!("esperando você aprovar"), t.st_esperando, None),
        Some(TerminalEntry::Result { error: true, text, .. }) => (tr!("recusado"), c.erro, pedido_da_recusa(text)),
        Some(_) => (tr!("aprovado"), c.ok, None),
    };
    linha(
        marca(DOT, cor_estado),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().flex().gap(px(8.)).child(div().font_weight(FontWeight::BOLD).text_color(c.forte).child(tr!("Plano"))).child(div().text_color(cor_estado).child(estado)))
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
        None => Some((tr!("esperando você"), t.st_esperando)),
        Some(TerminalEntry::Result { error: true, .. }) => Some((tr!("sem resposta"), c.dim)),
        _ => None,
    };
    let cor_ponto = estado.map_or(c.ok, |(_, cor)| cor);
    linha(
        marca(DOT, cor_ponto),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(estado.map(|(e, cor)| div().flex().gap(px(8.)).child(div().font_weight(FontWeight::BOLD).text_color(c.forte).child(tr!("Perguntas"))).child(div().text_color(cor).child(e))))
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
                        .child(if aberto { tr!("recolher").to_string() } else { more_label(p.linhas_escondidas) })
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
        div().text_color(c.dim).child(if *error { tr!("(erro sem mensagem)") } else { tr!("(sem saída)") }).into_any_element()
    } else {
        recolhivel(texto, RESULT_PREVIEW_LINES, aberto, chave, if *error { c.erro } else { c.resultado }, c, conversa, ix)
    };
    div()
        .flex()
        .mt(px(2.))
        .child(div().flex_none().w(px(celula() * 3.)).text_color(c.dim).child("⎿"))
        .child(div().flex_1().min_w_0().flex().flex_col().child(corpo).when(*truncated, |d| d.child(div().text_color(c.dim).child(tr!("(resultado cortado)")))))
        .into_any_element()
}

/// A altura de uma linha de texto na conversa nativa (o ponto alinha com a primeira).
const LINHA_NATIVA: f32 = 21.;

/// O marcador da conversa nativa: um ponto pequeno na altura da primeira linha.
fn ponto(cor: Hsla) -> gpui::Div {
    div().flex_none().w(px(12.)).h(px(LINHA_NATIVA)).flex().items_center().child(div().size(px(7.)).rounded_full().bg(cor))
}

fn linha_nativa(marca_el: impl IntoElement, corpo: impl IntoElement) -> gpui::Div {
    div().flex().gap(px(8.)).child(marca_el).child(div().flex_1().min_w_0().flex().flex_col().child(corpo))
}

/// Abre ou fecha uma parte recolhível (a chave em `abertos` inverte o padrão dela).
fn alternar(conversa: &WeakEntity<Conversa>, chave: String, ix: usize) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let conversa = conversa.clone();
    move |_, _, cx| {
        let chave = chave.clone();
        let _ = conversa.update(cx, |this, cx| {
            if !this.abertos.remove(&chave) {
                this.abertos.insert(chave);
            }
            this.lista.remeasure_items(ix..ix + 1);
            cx.notify();
        });
    }
}

fn seta(aberto: bool, cor: Hsla) -> impl IntoElement {
    svg().path(if aberto { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }).flex_none().size(px(12.)).text_color(cor)
}

/// Entrada e saída de ferramenta na conversa nativa: monoespaçadas e um pouco menores que o texto.
fn mono_nativo(t: &Tema) -> gpui::Div {
    div().font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.5)).line_height(px(19.))
}

/// O que a linha de uma ferramenta fechada diz do resultado: quantas linhas voltaram, ou que deu erro.
pub fn resumo_do_resultado(r: Option<&TerminalEntry>) -> Option<(String, bool)> {
    match r? {
        TerminalEntry::Result { error: true, .. } => Some((tr!("erro").to_string(), true)),
        TerminalEntry::Result { text, .. } => {
            let n = text.trim_end().lines().count();
            (n > 0).then(|| (trn!(n, "{n} linha", "{n} linhas"), false))
        }
        _ => None,
    }
}

/// Os argumentos do título sem os parênteses de fora: "Read(a.txt)" -> "a.txt".
pub fn args_sem_parenteses(args: &str) -> &str {
    args.strip_prefix('(').and_then(|a| a.strip_suffix(')')).unwrap_or(args)
}

/// Uma ferramenta abre sozinha quando mostra o que importa: a edição (o diff), as perguntas, o plano ou um erro.
pub fn ferramenta_aberta_por_padrao(tool: &TerminalEntry, result: Option<&TerminalEntry>) -> bool {
    let TerminalEntry::Tool { input, input_kind, perguntas, tool: nome, .. } = tool else { return false };
    *input_kind == Some(InputKind::Diff)
        || !perguntas.is_empty()
        || (nome == "ExitPlanMode" && input.as_deref().is_some_and(|i| !i.trim().is_empty()))
        || matches!(result, Some(TerminalEntry::Result { error: true, .. }))
}

#[allow(clippy::too_many_arguments)]
fn caixa_resultado(r: &TerminalEntry, aberto: bool, chave: String, c: &CoresTerm, t: &Tema, conversa: &WeakEntity<Conversa>, ix: usize) -> AnyElement {
    let TerminalEntry::Result { text, error, truncated, .. } = r else { return div().into_any_element() };
    let texto = text.trim_end();
    let corpo: AnyElement = if texto.is_empty() {
        div().text_color(c.dim).child(if *error { tr!("(erro sem mensagem)") } else { tr!("(sem saída)") }).into_any_element()
    } else {
        recolhivel(texto, RESULT_PREVIEW_LINES, aberto, chave, if *error { c.erro } else { c.resultado }, c, conversa, ix)
    };
    mono_nativo(t)
        .mt(px(4.))
        .px(px(9.))
        .py(px(5.))
        .rounded(px(5.))
        .border_1()
        .border_color(if *error { Hsla { a: 0.4, ..c.erro } } else { c.linha })
        .flex()
        .flex_col()
        .child(corpo)
        .when(*truncated, |d| d.child(div().text_color(c.dim).child(tr!("(resultado cortado)"))))
        .into_any_element()
}

/// Uma linha da conversa nativa, no jeito da extensão do VS Code: o prompt numa caixa, a resposta em texto corrido, cada
/// ferramenta numa linha (nome e alvo) que abre mostrando a entrada e a saída, a edição aberta com o diff colorido e o
/// pensamento recolhido.
fn corpo_nativo(it: &Item, ix: usize, abertos: &HashSet<String>, c: &CoresTerm, t: &Tema, conversa: &WeakEntity<Conversa>) -> AnyElement {
    match it {
        Item::Entrada { key, entry } => match entry {
            TerminalEntry::User { text, .. } => div()
                .px(px(12.))
                .py(px(7.))
                .rounded(px(8.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.el_fundo)
                .child(recolhivel(text, PROMPT_PREVIEW_LINES, abertos.contains(key), key.clone(), c.usuario, c, conversa, ix))
                .into_any_element(),
            TerminalEntry::Assistant { text, .. } => linha_nativa(ponto(c.usuario), markdown::render_com(text, &c.md, &ctx_links())).into_any_element(),
            TerminalEntry::Thinking { text, .. } => {
                let aberto = abertos.contains(key);
                linha_nativa(
                    ponto(Hsla { a: 0.6, ..c.pensando }),
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id(SharedString::from(format!("pensa:{key}")))
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_color(c.dim)
                                .italic()
                                .hover(|d| d.text_color(c.texto))
                                .child(tr!("Pensamento"))
                                .child(seta(aberto, c.dim))
                                .on_click(alternar(conversa, key.clone(), ix)),
                        )
                        .when(aberto, |d| d.child(div().mt(px(2.)).pl(px(10.)).border_l_2().border_color(c.linha).text_color(c.dim).italic().child(text.clone().unwrap_or_default().trim().to_string()))),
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
                let tem_detalhe = detail.as_deref().is_some_and(|d| !d.trim().is_empty());
                linha_nativa(
                    ponto(Hsla { a: 0.5, ..cor_s }),
                    div()
                        .flex()
                        .flex_col()
                        .text_color(cor_s)
                        .child(text.clone())
                        .when(tem_detalhe, |d| {
                            d.child(div().id(SharedString::from(format!("det:{key}"))).flex().items_center().gap(px(4.)).text_color(c.dim).hover(|d| d.text_color(c.texto)).child(tr!("detalhes")).child(seta(aberto, c.dim)).on_click(alternar(conversa, key.clone(), ix)))
                        })
                        // a saída de um comando local (/context, /usage…) vem em Markdown, com tabelas
                        .when(aberto && tem_detalhe, |d| d.child(div().mt(px(4.)).text_color(c.texto).child(markdown::render_com(detail.as_deref().unwrap_or("").trim(), &c.md, &ctx_links())))),
                )
                .into_any_element()
            }
            _ => div().into_any_element(),
        },
        Item::Ferramenta { key, tool, result } => {
            let TerminalEntry::Tool { title, input, input_kind, perguntas, tool: nome_ferramenta, .. } = tool else { return div().into_any_element() };
            let (nome, args) = split_tool_title(title);
            let erro = matches!(result, Some(TerminalEntry::Result { error: true, .. }));
            let cor_ponto = match result {
                None => c.dim,
                Some(_) if erro => c.erro,
                Some(_) => c.ok,
            };
            let chave = format!("{key}:abre");
            let aberto = ferramenta_aberta_por_padrao(tool, result.as_ref()) != abertos.contains(&chave);
            let respostas = result.as_ref().and_then(|r| match r {
                TerminalEntry::Result { text, error: false, .. } if !perguntas.is_empty() => Some(respostas_do_resultado(text)).filter(|m| !m.is_empty()),
                _ => None,
            });
            let resumo = if aberto { None } else { resumo_do_resultado(result.as_ref()) };
            let cabeca = div()
                .id(SharedString::from(format!("abre:{key}")))
                .flex()
                .items_center()
                .gap(px(8.))
                .mx(px(-4.))
                .px(px(4.))
                .rounded(px(4.))
                .hover(|d| d.bg(t.hover))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c.forte).child(nome))
                .when(!args.is_empty(), |d| d.child(abrir_ferramenta::args_el(nome_ferramenta, args_sem_parenteses(&args), input.as_deref(), key, c, t)))
                .children(resumo.map(|(r, e)| div().flex_none().text_size(px(12.)).text_color(if e { c.erro } else { c.dim }).child(r)))
                .child(div().flex_1())
                .child(seta(aberto, c.dim))
                .on_click(alternar(conversa, chave, ix));
            let mut col = div().flex().flex_col().child(cabeca);
            if aberto {
                let entrada: Option<AnyElement> = if !perguntas.is_empty() {
                    Some(perguntas_bloco(perguntas, respostas.as_ref(), c))
                } else if nome_ferramenta == "ExitPlanMode" && input.as_deref().is_some_and(|i| !i.trim().is_empty()) {
                    Some(div().mt(px(4.)).child(markdown::render_com(input.as_deref().unwrap_or("").trim_end(), &c.md, &ctx_links())).into_any_element())
                } else if input.as_deref().is_some_and(|i| !i.trim().is_empty()) {
                    Some(mono_nativo(t).child(caixa_entrada(input.clone().unwrap_or_default().trim_end().to_string(), *input_kind, abertos.contains(&format!("{key}:in")), format!("{key}:in"), c, conversa, ix)).into_any_element())
                } else {
                    None
                };
                col = col.children(entrada);
                // a saída de uma edição que deu certo só repete o caminho: fica de fora
                let edicao_ok = *input_kind == Some(InputKind::Diff) && !erro;
                if let Some(r) = result
                    && respostas.is_none()
                    && !edicao_ok
                {
                    col = col.child(caixa_resultado(r, abertos.contains(&format!("{key}:out")), format!("{key}:out"), c, t, conversa, ix));
                }
            }
            linha_nativa(ponto(cor_ponto), col).into_any_element()
        }
        Item::Avulso { key, result } => linha_nativa(ponto(c.dim), caixa_resultado(result, abertos.contains(key), key.clone(), c, t, conversa, ix)).into_any_element(),
    }
}

/// Uma linha da conversa (`nativa`: no jeito da extensão do VS Code; senão, como a tela do Claude Code).
#[allow(clippy::too_many_arguments)]
fn render_item(it: &Item, ix: usize, abertos: &HashSet<String>, c: &CoresTerm, t: &Tema, conversa: &WeakEntity<Conversa>, realce: u8, nativa: bool) -> AnyElement {
    let corpo: AnyElement = if nativa { corpo_nativo(it, ix, abertos, c, t, conversa) } else { match it {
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
                                .child(tr!("Pensando…"))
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
                                    .child(tr!("detalhes"))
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
    } };
    // o que o botão de copiar leva: o prompt, a resposta, o comando (ou a entrada da ferramenta) ou o resultado
    let copiar: Option<String> = match it {
        Item::Entrada { entry: TerminalEntry::User { text, .. } | TerminalEntry::Assistant { text, .. }, .. } => Some(text.clone()),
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
    // numa mensagem sua: voltar a conversa (ou os arquivos) até antes dela
    let voltar = match it {
        Item::Entrada { entry: TerminalEntry::User { id, text, .. }, .. } if nativa => id.strip_suffix(":u").map(|u| (u.to_string(), text.clone())),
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
            }))
                .children(voltar.map(|(uuid, texto)| {
                    let conversa = conversa.clone();
                    let sel = format!("voltar-aqui:{uuid}");
                    div()
                        .id(SharedString::from(sel.clone()))
                        .debug_selector(move || sel.clone())
                        .absolute()
                        .top_0()
                        .right(px(28.))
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
                        .cursor_pointer()
                        .tooltip(crate::dica::dica(tr!("Voltar até aqui")))
                        .on_click(move |_, _, cx| {
                            let _ = conversa.update(cx, |this, cx| this.abrir_volta(uuid.clone(), texto.clone(), cx));
                        })
                        .child(svg().path("icons/rotate-ccw.svg").size(px(12.)).text_color(c.dim))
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
            if k.key != "c" || !k.modifiers.control || k.modifiers.alt || k.modifiers.platform || crate::atalhos::de(cx).capturando {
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
        self.escala = window.scale_factor();
        self.avatares.definir_estilo(cx.try_global::<crate::preferencias::Preferencias>().is_none_or(|p| p.jogadores()));
        self.arrumar_faixa(cx);
        // o arrasto acabou (soltou em outro lugar): nada fica marcado
        if !cx.has_active_drag() {
            self.arrasto_painel = None;
            self.alvo_painel = None;
            self.recebendo = false;
        }
        let recebendo = self.recebendo;
        self.sincronizar_shells(window, cx);
        // um terminal comum à vista no painel: ele ocupa o lugar da sessão do Claude (que continua, na aba dela)
        let shell = self.shell_visto().map(|s| s.vista.clone());
        let claude = if shell.is_some() { None } else { self.terminal_do_rodape(cx) };
        let tela_do_claude = claude.is_some();
        // o menu da aba fechou com o teclado nele (Esc, clique fora): volta ao terminal
        if let Some(f) = self.foco_do_menu.take()
            && f.is_focused(window)
        {
            self.focar_pendente = true;
        }
        // a aba escolhida (ou o painel reaberto) leva o teclado para o terminal à vista
        if std::mem::take(&mut self.focar_pendente)
            && let Some(v) = shell.clone().or_else(|| claude.clone())
        {
            window.defer(cx, move |window, cx| v.update(cx, |v, cx| v.focar(window, cx)));
        }
        // com um filtro ligado: a conversa filtrada em cima da parte viva do Claude (sem parte viva, como num painel de
        // tela cheia do /config, a tela dele aparece inteira)
        let altura_viva = claude.as_ref().filter(|_| tela_do_claude && self.filtro_efetivo() != Filtro::Tudo).and_then(|v| v.read(cx).altura_viva());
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
        // a conversa nativa no jeito da extensão do VS Code (texto corrido; código e ferramentas em monoespaçada)
        let nativa = self.nativa().is_some();
        let fonte_codigo = nativa.then(|| SharedString::from(t.fontes.editor.clone()));
        self.ligar_copia_da_selecao(cx);
        let lista = list(self.lista.clone(), move |ix, _window, _cx| {
            CTX_LINKS.with(|c| *c.borrow_mut() = ctx.clone());
            let montar = || match itens.get(ix) {
                Some(it) => {
                    let realce = if busca_atual == Some(ix) { 2 } else if com_ocorrencia.contains(&ix) { 1 } else { 0 };
                    render_item(it, ix, &abertos, &c, &tema, &fraca, realce, nativa)
                }
                // a resposta chegando, no fim
                None => match &ao_vivo {
                    Some(txt) if nativa => div().pt(px(12.)).child(linha_nativa(ponto(cor_ponto), markdown::render_com(txt, &cores_md, &ctx_links()))).into_any_element(),
                    Some(txt) => div().pt(px(12.)).child(linha(marca(DOT, cor_ponto), markdown::render_com(txt, &cores_md, &ctx_links()))).into_any_element(),
                    None => div().into_any_element(),
                },
            };
            let montar = || markdown::com_fonte_de_codigo(fonte_codigo.clone(), montar);
            // os textos de cada linha entram na seleção na ordem de leitura (folga de 10 mil trechos por linha)
            let item = crate::selecao::com(ix as u64 * 10_000, montar);
            if ix == 0 && nota {
                div()
                    .flex()
                    .flex_col()
                    .child(div().pb(px(13.)).text_size(px(11.5)).text_color(fraco).child(tr!("Conversa anterior não carregada: só as últimas entradas.")))
                    .child(item)
                    .into_any_element()
            } else {
                item
            }
        })
        .size_full();
        // rolou para cima: a lista para de descer sozinha e um botão leva de volta ao fim
        let ir_ao_fim = (!self.lista.is_following_tail() && self.lista.item_count() > 0).then(|| {
            div()
                .id("ir-ao-fim")
                .debug_selector(|| "ir-ao-fim".into())
                .occlude()
                .absolute()
                .bottom(px(10.))
                .right(px(14.))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(5.))
                .rounded_full()
                .bg(t.elevado)
                .border_1()
                .border_color(t.linha_forte)
                .shadow_md()
                .text_size(px(12.))
                .text_color(t.texto)
                .hover(|d| d.bg(t.el_hover))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ir_para_o_fim();
                    cx.notify();
                }))
                .child(svg().path("icons/arrow-down.svg").size(px(13.)).text_color(t.texto))
                .child(tr!("Ir para o fim"))
        });
        // a lista vai no fluxo (a conversa lida) ou por cima do terminal do Claude (com um filtro ligado)
        let (lista_no_fluxo, lista_sobre_o_claude) = if altura_viva.is_some() {
            (None, Some(lista))
        } else if shell.is_some() {
            (None, None)
        } else if !tela_do_claude {
            (Some(lista), None)
        } else {
            (None, None)
        };
        // a busca da conversa filtrada vai junto com ela, por cima do Claude
        let barra_sobre = if altura_viva.is_some() { self.barra_busca(&t, cx) } else { None };
        div()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let k = &e.keystroke;
                if this.atalho_de_navegacao(k, cx) {
                    cx.stop_propagation();
                    return;
                }
                if crate::atalhos::bate(cx, crate::atalhos::Acao::ConversaBuscar, k) {
                    // a tela inteira do Claude em "Tudo" tem a busca dele: com o foco nela, ela mesma a abre e a tecla nem
                    // chega aqui. A conversa lida, ou a filtrada por cima do Claude, busca aqui
                    let terminal = this.term_rodape.as_ref().filter(|_| this.claude_na_tela() && this.filtro_efetivo() == Filtro::Tudo).map(|(_, v)| v.clone());
                    match terminal {
                        Some(v) => v.update(cx, |v, cx| v.abrir_busca(window, cx)),
                        None => this.abrir_busca(window, cx),
                    }
                    cx.stop_propagation();
                } else if k.key == "escape" && this.busca_aberta {
                    this.fechar_busca(cx);
                    if this.claude_na_tela() {
                        this.focar_claude(window, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            // arquivos soltos em qualquer lugar da janela (do gerenciador de arquivos ou da árvore da IDE): no terminal à
            // vista, o caminho vai colado; na conversa nativa, imagem vira anexo e o resto @caminho
            .on_drop(cx.listener(|this, p: &gpui::ExternalPaths, window, cx| this.soltar(p.paths(), window, cx)))
            .on_drop(cx.listener(|this, a: &crate::ide::ArrastoArquivo, window, cx| this.soltar(std::slice::from_ref(&a.caminho), window, cx)))
            // o painel de baixo recebe a sessão arrastada de outro lugar (a aba do editor, a janela solta): ela fica
            // marcada por cima dele e, solta, entra no fim das abas (ou antes da aba onde caiu)
            .when(self.fora.is_none() && self.encaixada(), |d| {
                d.on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<crate::ide::ArrastoAba>, _, cx| {
                    let a = ev.drag(cx);
                    let vem = a.grupo != crate::ide::DE_PAINEL && this.aceita(a) && ev.bounds.contains(&ev.event.position);
                    if this.recebendo != vem {
                        this.recebendo = vem;
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(|this, a: &crate::ide::ArrastoAba, _, cx| this.soltar_aba_painel(a, cx)))
            })
            // os testes de arrastar acham o painel (e a conversa em cada lugar) por aqui
            .debug_selector({
                let lugar = self.lugar.chave();
                move || format!("conversa:{lugar}")
            })
            .relative()
            .size_full()
            .flex()
            .flex_col()
            // numa janela do sistema, a janela é a própria conversa: sem borda nem sombra, o fundo é o da janela
            // encaixada embaixo da IDE: uma faixa com a borda de cima, sem sombra; numa aba do editor, ocupa o grupo
            .when(self.fora.is_none() && self.encaixada(), |d| d.border_t_1().border_color(c.borda).bg(c.fundo))
            .when(self.fora.is_none() && self.lugar == Lugar::Editor, |d| d.bg(c.fundo))
            .when(self.fora.is_none() && self.lugar == Lugar::Janela, |d| {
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
            .when(!self.vazia() && shell.is_none(), |d| d.child(self.ferramentas(&t, claude.is_some(), cx)))
            .when(!tela_do_claude && shell.is_none(), |d| d.children(self.barra_busca(&t, cx)))
            // o terminal comum à vista: a tela dele ocupa o painel embaixo da barra das abas
            .children(shell.clone().map(|v| {
                div().debug_selector(|| "painel-shell".into()).absolute().top(px(34.)).bottom_0().left_0().right_0().pt(px(6.)).pr(px(6.)).pb(px(6.)).pl(px(16.)).bg(c.fundo).child(v)
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pt(px(14.))
                    .px(px(16.))
                    .pb(px(18.))
                    .when(nativa, |d| d.font_family(SharedString::from(t.fontes.ui.clone())).text_size(px(13.5)).line_height(px(LINHA_NATIVA)))
                    .when(!nativa, |d| d.font_family(SharedString::from(t.fontes.editor.clone())).line_height(px(20.15)))
                    .children(lista_no_fluxo.map(|l| div().relative().flex_1().min_h_0().child(l).children(ir_ao_fim))),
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
                    .children(barra_sobre.map(|b| div().mx(px(-16.)).mt(px(-14.)).mb(px(8.)).child(b)))
                    .child(div().flex_1().min_h_0().child(l))
            }))
            .when(self.vazia(), |d| {
                let nova = self.ao_nova_no_painel.clone();
                d.child(
                    div()
                        .absolute()
                        .top(px(34.))
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .items_center()
                        .justify_center()
                        .text_color(t.apagado)
                        .child(crate::atalhos::com_tecla(cx, tr!("Nenhuma sessão no painel. Abra um agente ou comece uma sessão nova"), crate::atalhos::Acao::NovaSessao))
                        .children(nova.map(|f| botao_do_aviso("painel-nova-no-terminal", tr!("Nova sessão no terminal"), &t).on_click(move |_, _, cx| f(cx)))),
                )
            })
            .child(if tela_do_claude || self.vazia() || shell.is_some() {
                // com um terminal à vista, o rodapé da conversa sai (ele ocupa a janela toda)
                div().into_any_element()
            } else if self.nativa().is_some() {
                let pe = self.pe_nativo(&t, &c, window, cx);
                // o rodapé encolhe até a caixa (o cartão de um pedido grande rola) em vez de sair do painel
                div().flex().flex_col().min_h_0().bg(t.tinta(0.02)).child(div().font_family(SharedString::from(t.fontes.ui.clone())).child(self.status_nativo(&t, &c))).child(pe).into_any_element()
            } else if let Some(h) = &self.sessao_historico {
                let texto = texto_encerrada(h.fim.max(0), crate::escritorio::agora_ms());
                mono_sistema(div())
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
                mono_sistema(div()).child(self.pe(&t, &c, cx)).into_any_element()
            })
            .children(self.menu_sino(&t, cx))
            .children(self.render_menu_aba(window, cx))
            .children(self.historico_pasta.as_ref().map(|(h, _)| h.clone()))
            .when(recebendo, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_2()
                        .border_color(t.foco.opacity(0.8))
                        .bg(t.foco.opacity(0.12))
                        .text_size(px(t.fontes.ui_tamanho))
                        .text_color(t.texto)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .px(px(12.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .bg(t.elevado.opacity(0.95))
                                .child(svg().path("icons/panel-bottom.svg").size(px(16.)).text_color(t.foco))
                                .child(tr!("Soltar aqui para levar ao painel de baixo")),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cmd(name: &str, hint: &str, aliases: &[&str]) -> nucleo::tipos::NativoComando {
        nucleo::tipos::NativoComando { name: name.into(), description: format!("faz {name}"), argument_hint: Some(hint.into()), aliases: aliases.iter().map(|a| a.to_string()).collect() }
    }

    fn est_com_comandos() -> NativoEstado {
        NativoEstado {
            comandos: vec![cmd("clear", "[name]", &["reset", "new"]), cmd("compact", "<instruções>", &[]), cmd("context", "", &[]), cmd("model", "<model>", &[]), cmd("doctor", "", &[]), cmd("text-to-cad:cad", "", &[])],
            comandos_terminal: vec!["doctor".into()],
            ..Default::default()
        }
    }

    #[test]
    fn menu_de_barra_filtra_por_nome_apelido_e_meio() {
        let e = est_com_comandos();
        let nomes = |t: &str| sugestoes_de_comandos(&e, t).into_iter().map(|s| s.rotulo).collect::<Vec<_>>();
        // os 6 do Claude Code e os que o app trata
        assert_eq!(nomes("").len(), 6 + crate::nativo_paineis::comandos_do_app().len());
        // o /remote-control entra quando o Claude Code diz que dá para ligar
        let com_rc = NativoEstado { remoto_disponivel: true, ..est_com_comandos() };
        assert_eq!(sugestoes_de_comandos(&com_rc, "rem").into_iter().map(|s| s.rotulo).collect::<Vec<_>>(), ["/remote-control"]);
        assert!(sugestoes_de_comandos(&com_rc, "rem")[0].executa);
        assert_eq!(nomes("co"), ["/compact", "/context", "/copy", "/resume"]);
        // o apelido acha o comando
        assert_eq!(nomes("res")[..2], ["/resume", "/clear"]);
        // no meio do nome (o comando de plugin)
        assert_eq!(nomes("cad")[0], "/text-to-cad:cad");
        let s = sugestoes_de_comandos(&e, "c");
        let compact = s.iter().find(|x| x.rotulo == "/compact").unwrap();
        // pede argumentos: o Enter só completa
        assert!(!compact.executa);
        assert_eq!(compact.argumentos.as_deref(), Some("<instruções>"));
        assert!(s.iter().find(|x| x.rotulo == "/context").unwrap().executa);
        assert_eq!(s.iter().find(|x| x.rotulo == "/clear").unwrap().detalhe.as_deref(), Some("faz clear (/reset, /new)"));
        let doctor = &sugestoes_de_comandos(&e, "doc")[0];
        assert!(doctor.so_terminal && !doctor.executa);
    }

    #[test]
    fn comandos_que_o_app_trata() {
        use crate::nativo_paineis::Painel;
        let e = est_com_comandos();
        assert_eq!(comando_do_app("/model", &e), Some(ComandoDoApp::AbrirModelos));
        assert_eq!(comando_do_app("  /model  sonnet ", &e), Some(ComandoDoApp::Modelo("sonnet".into())));
        assert_eq!(comando_do_app("/help", &e), Some(ComandoDoApp::Ajuda));
        assert_eq!(comando_do_app("/remote-control", &e), Some(ComandoDoApp::Remoto));
        assert_eq!(comando_do_app("/rc", &e), Some(ComandoDoApp::Remoto));
        assert_eq!(comando_do_app("/doctor", &e), Some(ComandoDoApp::SoNoTerminal("doctor".into())));
        assert_eq!(comando_do_app("/resume", &e), Some(ComandoDoApp::Retomar));
        assert_eq!(comando_do_app("/mcp", &e), Some(ComandoDoApp::Painel(Painel::Mcp)));
        assert_eq!(comando_do_app("/allowed-tools", &e), Some(ComandoDoApp::Painel(Painel::Permissoes)));
        assert_eq!(comando_do_app("/btw que horas são?", &e), Some(ComandoDoApp::DeLado("que horas são?".into())));
        assert_eq!(comando_do_app("/copy", &e), Some(ComandoDoApp::Copiar));
        assert_eq!(comando_do_app("/login", &e), Some(ComandoDoApp::SoNoTerminal("login".into())));
        assert_eq!(comando_do_app("/plugins", &e), Some(ComandoDoApp::Painel(Painel::Plugins)));
        assert_eq!(comando_do_app("/plugin install x", &e), Some(ComandoDoApp::SoNoTerminal("plugin".into())));
        assert_eq!(comando_do_app("/checkpoint", &e), Some(ComandoDoApp::Painel(Painel::Voltar)));
        assert_eq!(comando_do_app("/add-dir ../x", &e), Some(ComandoDoApp::MaisPasta("../x".into())));
        assert_eq!(comando_do_app("/release-notes", &e), Some(ComandoDoApp::Novidades));
        assert_eq!(comando_do_app("/export a.txt", &e), Some(ComandoDoApp::SoNoTerminal("export".into())));
        // o que o Claude Code lista e responde na conversa vai para ele; o que ele diz ser do terminal, para o painel
        let mut com = est_com_comandos();
        com.comandos.push(cmd("status", "", &[]));
        assert_eq!(comando_do_app("/status", &com), None);
        com.comandos_terminal.push("status".into());
        assert_eq!(comando_do_app("/status", &com), Some(ComandoDoApp::Painel(Painel::Situacao)));
        assert!(!sugestoes_de_comandos(&com, "status")[0].so_terminal);
        assert_eq!(comando_do_app("/mcp reconnect x", &e), None);
        // os do modo SDK, as skills, os desconhecidos e o texto comum vão ao Claude
        for t in ["/compact foco no app", "/context", "/reset", "/text-to-cad:cad", "/nao-existe", "oi", "/usr/bin/x roda"] {
            assert_eq!(comando_do_app(t, &e), None, "{t}");
        }
    }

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

    #[test]
    fn agente_cuja_sessao_daqui_saiu_fica_parado_antes_de_o_escritorio_ver() {
        let status = |a: Option<AgentInfo>| a.map(|a| a.status);
        // o Claude do terminal daqui saiu (Ctrl+C duas vezes): parado, sem "Assumir daqui" nem "Encerrar"
        assert_eq!(status(parado_se_saiu_daqui(Some(agente("a", "/loja", "idle", 1)), &[pty("a", false, true)])), Some(AgentStatus::Offline));
        // ainda rodando aqui, ou sem terminal daqui (sessão de fora), ou só um shell que saiu: como o escritório diz
        assert_eq!(status(parado_se_saiu_daqui(Some(agente("a", "/loja", "idle", 1)), &[pty("a", false, false)])), Some(AgentStatus::Idle));
        assert_eq!(status(parado_se_saiu_daqui(Some(agente("a", "/loja", "working", 1)), &[])), Some(AgentStatus::Working));
        assert_eq!(status(parado_se_saiu_daqui(Some(agente("a", "/loja", "idle", 1)), &[pty("a", true, true)])), Some(AgentStatus::Idle));
        assert_eq!(status(parado_se_saiu_daqui(Some(agente("a", "/loja", "idle", 1)), &[pty("b", false, true)])), Some(AgentStatus::Idle));
        assert!(parado_se_saiu_daqui(None, &[pty("a", false, true)]).is_none());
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
    fn ferramenta_na_conversa_nativa_numa_linha_e_a_edicao_aberta() {
        // fechada: o nome, o alvo sem parênteses e quantas linhas voltaram (ou o erro)
        assert_eq!(args_sem_parenteses("(nota.txt)"), "nota.txt");
        assert_eq!(args_sem_parenteses("x (y)"), "x (y)");
        let tres = TerminalEntry::Result { id: "r".into(), at: 0, tool_use_id: "a".into(), text: "1
2
3
".into(), error: false, truncated: false };
        assert_eq!(resumo_do_resultado(Some(&tres)), Some(("3 linhas".to_string(), false)));
        let erro = TerminalEntry::Result { id: "r".into(), at: 0, tool_use_id: "a".into(), text: "não achou".into(), error: true, truncated: false };
        assert_eq!(resumo_do_resultado(Some(&erro)), Some(("erro".to_string(), true)));
        assert_eq!(resumo_do_resultado(Some(&TerminalEntry::Result { id: "r".into(), at: 0, tool_use_id: "a".into(), text: " ".into(), error: false, truncated: false })), None);
        assert_eq!(resumo_do_resultado(None), None);
        // abre sozinha: a edição (diff), o erro, as perguntas e o plano; o resto fica numa linha
        assert!(!ferramenta_aberta_por_padrao(&tool("a"), Some(&res("a"))));
        assert!(ferramenta_aberta_por_padrao(&tool("a"), Some(&erro)));
        let edit = TerminalEntry::Tool { id: "e".into(), at: 0, tool: "Edit".into(), title: "Edit(a.rs)".into(), input: Some("-a
+b".into()), input_kind: Some(InputKind::Diff), perguntas: vec![] };
        assert!(ferramenta_aberta_por_padrao(&edit, None));
        let plano = TerminalEntry::Tool { id: "p".into(), at: 0, tool: "ExitPlanMode".into(), title: "ExitPlanMode".into(), input: Some("# Plano".into()), input_kind: None, perguntas: vec![] };
        assert!(ferramenta_aberta_por_padrao(&plano, None));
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
