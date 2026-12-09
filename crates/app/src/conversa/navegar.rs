//! Os atalhos de navegação da conversa (Configurações > Atalhos de teclado > Conversa): Ctrl+Alt+↑ e Ctrl+Alt+↓ rolam
//! até o seu prompt anterior e o próximo, e a caixa da conversa recebe o foco de qualquer lugar (`principal/
//! atalhos_conversa.rs` escolhe qual conversa).

use super::{Conversa, Filtro, Item};
use crate::atalhos::{self, Acao};
use gpui::{px, Context, Keystroke, ListOffset, Window};
use nucleo::tipos::TerminalEntry;

/// O índice do prompt para onde rolar, com os prompts (`prompts`, índices crescentes na lista) e o topo da lista no
/// item `topo` (`dentro`: rolado para dentro dele). Para cima: o último antes do topo (ou o próprio, se o topo está no
/// meio dele); para baixo: o primeiro depois.
pub fn alvo(prompts: &[usize], topo: usize, dentro: bool, para_cima: bool) -> Option<usize> {
    if para_cima {
        prompts.iter().rev().find(|&&p| p < topo || (p == topo && dentro)).copied()
    } else {
        prompts.iter().find(|&&p| p > topo).copied()
    }
}

/// O item é um prompt seu?
fn eh_prompt(it: &Item) -> bool {
    matches!(it, Item::Entrada { entry: TerminalEntry::User { .. }, .. })
}

impl Conversa {
    /// A tecla é um dos atalhos de navegação? Faz e diz `true` (a tecla não segue).
    pub(super) fn atalho_de_navegacao(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        for (acao, para_cima) in [(Acao::PromptAnterior, true), (Acao::ProximoPrompt, false)] {
            if atalhos::bate(cx, acao, k) {
                return self.ir_para_prompt(para_cima, cx);
            }
        }
        false
    }

    /// Rola a lista da conversa até o prompt anterior (ou o próximo). `false`: a lista não está à vista (um terminal
    /// na frente, a tela inteira do Claude) ou não há para onde ir.
    pub(super) fn ir_para_prompt(&mut self, para_cima: bool, cx: &mut Context<Self>) -> bool {
        if self.shell_atual.is_some() || (self.claude_na_tela() && self.filtro_efetivo() == Filtro::Tudo) {
            return false;
        }
        let prompts: Vec<usize> = self.visiveis.iter().enumerate().filter(|(_, it)| eh_prompt(it)).map(|(i, _)| i).collect();
        let topo = self.lista.logical_scroll_top();
        let Some(i) = alvo(&prompts, topo.item_ix, topo.offset_in_item > px(0.), para_cima) else { return false };
        self.lista.scroll_to(ListOffset { item_ix: i, offset_in_item: px(0.) });
        cx.notify();
        true
    }

    /// Põe o foco na caixa desta conversa (a nativa) ou no terminal do Claude. `false`: não há sessão viva aqui.
    pub fn focar_caixa(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.pty.clone().filter(|p| p.exited_at.is_none() && !p.shell) else { return false };
        self.shell_atual = None;
        if !p.nativo {
            self.focar_claude(window, cx);
            cx.notify();
            return true;
        }
        match self.caixa.clone() {
            Some(c) => c.update(cx, |c, cx| c.focus(window, cx)),
            // a caixa nasce no próximo desenho: o texto vazio "colado" leva o foco para ela
            None => self.colar_pendente.push(String::new()),
        }
        cx.notify();
        true
    }

    /// Há uma sessão viva do Claude nesta conversa (para o foco da caixa)?
    pub fn tem_sessao_viva(&self) -> bool {
        self.pty.as_ref().is_some_and(|p| p.exited_at.is_none() && !p.shell)
    }

    /// A sessão viva daqui é a nativa (a da caixa)?
    pub fn sessao_nativa_viva(&self) -> bool {
        self.pty.as_ref().is_some_and(|p| p.exited_at.is_none() && !p.shell && p.nativo)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn prompt_anterior_e_proximo() {
        let prompts = [2, 7, 12];
        // do meio da lista (topo no item 9): o 7 para cima, o 12 para baixo
        assert_eq!(alvo(&prompts, 9, false, true), Some(7));
        assert_eq!(alvo(&prompts, 9, false, false), Some(12));
        // em cima de um prompt: o anterior; no meio dele, o começo dele
        assert_eq!(alvo(&prompts, 7, false, true), Some(2));
        assert_eq!(alvo(&prompts, 7, true, true), Some(7));
        assert_eq!(alvo(&prompts, 7, true, false), Some(12));
        // nas pontas, nada
        assert_eq!(alvo(&prompts, 2, false, true), None);
        assert_eq!(alvo(&prompts, 12, false, false), None);
        assert_eq!(alvo(&[], 3, false, true), None);
    }
}
