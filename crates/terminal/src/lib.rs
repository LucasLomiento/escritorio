//! Terminal desenhado pelo GPUI sobre o `alacritty_terminal`: o terminal interativo do Escritório, igual ao do app original
//! (`client/src/ui/ptypane.ts`, xterm.js): fonte Lilex 13 px com altura de linha 1,2, fundo transparente, as 16 cores do
//! foot com o texto, o cursor e a seleção do tema do Zed, cursor em bloco sem piscar, 10.000 linhas de histórico, as
//! teclas do xterm.js com Shift+Enter em CSI-u, copiar/colar como no foot e mouse relatado em SGR.
//!
//! Uso (o dono liga a vista às sessões):
//!
//! ```ignore
//! let vista = cx.new(|cx| TerminalView::new(cx, Cores::do_foot().com_tema(texto, cursor, selecao)));
//! cx.subscribe(&vista, |dono, _, ev: &EventoTerminal, cx| match ev {
//!     EventoTerminal::Entrada(s) => { sessoes.entrada(&id, s).ok(); }
//!     EventoTerminal::Tamanho { cols, rows } => { sessoes.redimensionar(&id, *cols, *rows).ok(); }
//!     _ => {}
//! }).detach();
//! // a tela atual e depois a saída ao vivo:
//! vista.update(cx, |v, cx| { v.limpar(cx); v.redimensionar_para(a.cols, a.rows, cx); v.alimentar(a.tela.as_bytes(), cx) });
//! ```

// o texto visível (a caixa da busca) em tr!/trf!, com o inglês em crates/traducao/en/terminal.toml
#[macro_use]
extern crate traducao;

#[cfg(windows)]
pub mod area_de_transferencia;
pub mod busca;
pub mod caixas;
pub mod claude;
pub mod colagem;
pub mod links;
pub mod cores;
mod emoji;
pub mod metricas;
pub mod motor;
pub mod mouse;
pub mod teclas;
mod vista;

pub use cores::Cores;
pub use colagem::citar_caminho;
pub use vista::{EventoTerminal, Fonte, GravarImagem, TerminalView};

gpui::actions!(terminal, [TabNoTerminal, TabParaTrasNoTerminal]);

/// As teclas que o próprio terminal trata (buscar, copiar, colar, rolar), do jeito que o app as configurou: o app põe
/// este global; sem ele, valem as padrão ([`teclas::atalho`]). O resto das teclas vai ao programa.
#[derive(Clone)]
pub struct AtalhosDoTerminal(pub std::rc::Rc<QualAtalho>);

/// A pergunta do [`AtalhosDoTerminal`]: a tecla é de qual atalho do terminal (`None`: vai ao programa).
pub type QualAtalho = dyn Fn(&gpui::Keystroke, &gpui::App) -> Option<teclas::Atalho>;

impl gpui::Global for AtalhosDoTerminal {}

static LARGURA_CELULA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A largura de uma célula do último terminal desenhado (em pixels lógicos; 7,8 antes do primeiro): quem desenha texto
/// ao lado de um terminal (a conversa filtrada) alinha por ela.
pub fn largura_celula() -> f32 {
    match LARGURA_CELULA.load(std::sync::atomic::Ordering::Relaxed) {
        0 => 7.8,
        b => f32::from_bits(b),
    }
}

pub(crate) fn guardar_largura_celula(l: f32) {
    LARGURA_CELULA.store(l.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// As teclas que a interface prende para si (Tab e Shift+Tab pulam entre campos, no contexto da raiz) vão para o
/// programa quando o terminal tem o foco: o Claude Code usa Tab para completar e Shift+Tab para trocar o modo.
/// Chamar uma vez, depois do `gpui_kit::init`.
pub fn registrar_teclas(cx: &mut gpui::App) {
    cx.bind_keys([gpui::KeyBinding::new("tab", TabNoTerminal, Some("Terminal")), gpui::KeyBinding::new("shift-tab", TabParaTrasNoTerminal, Some("Terminal"))]);
}
