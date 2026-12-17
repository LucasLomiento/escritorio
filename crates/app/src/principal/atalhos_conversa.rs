//! Os atalhos que valem de qualquer lugar da janela para a conversa (Configurações > Atalhos de teclado): ir para a
//! caixa da conversa (a nativa, ou o terminal do Claude) e abrir uma sessão nova no projeto aberto.

use super::Principal;
use crate::conversa::Conversa;
use gpui::{Context, Entity, Window};

impl Principal {
    /// As conversas com sessão, na ordem de preferência para o foco: as à vista (a aba ativa do editor, o painel aberto,
    /// a janela solta, a separada) e depois as abas do editor que estão atrás de outra. O `bool`: está à vista.
    pub(super) fn conversas_para_o_foco(&self, cx: &gpui::App) -> Vec<(Entity<Conversa>, Option<String>, bool)> {
        let mut v = Vec::new();
        let mut atras = Vec::new();
        if let Some((_, ide)) = &self.ide {
            let i = ide.read(cx);
            for (agente, c) in i.conversas() {
                if i.conversa_a_vista(&agente) {
                    v.push((c, Some(agente), true));
                } else {
                    atras.push((c, Some(agente), false));
                }
            }
        }
        if self.painel_aberto {
            v.push((self.painel.clone(), None, true));
        }
        if self.solta_aberta {
            v.push((self.solta.clone(), None, true));
        }
        if let Some(c) = self.separada.as_ref().and_then(|(_, c)| c.upgrade()) {
            v.push((c, None, true));
        }
        v.extend(atras);
        v
    }

    /// O foco vai para a caixa da conversa: primeiro a de uma conversa nativa à vista, senão a de qualquer sessão
    /// (a aba do editor atrás de outra vem para a frente). `false`: nenhuma sessão aberta.
    pub(super) fn focar_caixa_da_conversa(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let todas = self.conversas_para_o_foco(cx);
        let nativa = todas.iter().find(|(c, _, _)| c.read(cx).sessao_nativa_viva());
        let escolhida = nativa.or_else(|| todas.iter().find(|(c, _, _)| c.read(cx).tem_sessao_viva())).cloned();
        let Some((c, agente, a_vista)) = escolhida else {
            self.avisar(tr!("Nenhuma sessão do Claude aberta: abra uma com Nova sessão.").into(), cx);
            return false;
        };
        if !a_vista
            && let (Some(a), Some((_, ide))) = (agente, &self.ide)
        {
            ide.update(cx, |i, cx| i.revelar_conversa(&a, cx));
        }
        c.update(cx, |c, cx| c.focar_caixa(window, cx))
    }

    /// A sala aberta na IDE ou, sem ela, a do agente selecionado.
    pub(super) fn sala_da_vez(&self, cx: &gpui::App) -> Option<String> {
        let snap = &self.escritorio.read(cx).snapshot;
        let do_agente = || self.selecionado.as_ref().and_then(|id| snap.agents.iter().find(|a| &a.id == id)).map(|a| a.room_id.clone());
        self.ide.as_ref().map(|(s, _)| s.clone()).or_else(do_agente)
    }

    /// Nova sessão pelo atalho: na sala aberta na IDE ou na do agente selecionado; sem nenhuma, um aviso.
    pub(super) fn nova_sessao_pelo_atalho(&mut self, cx: &mut Context<Self>) {
        match self.sala_da_vez(cx) {
            Some(sala) => self.sessao_na_sala(sala, false, cx),
            None => self.avisar(tr!("Abra um projeto (ou escolha um agente) para começar uma sessão.").into(), cx),
        }
    }
}
