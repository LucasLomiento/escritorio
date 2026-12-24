//! A janela principal fechada com o app na bandeja e aberta de novo (pela bandeja, por um segundo Office aberto pelo menu
//! ou pelo clique numa notificação) volta como estava: o projeto aberto na IDE, o agente selecionado, o painel do lado,
//! o de baixo e a barra lateral.

use super::*;

/// O que a janela mostrava quando fechou.
struct Retrato {
    sala: Option<String>,
    selecionado: Option<String>,
    gaveta: Option<String>,
    gaveta_sala: Option<String>,
    painel_aberto: bool,
    /// A sessão à vista no painel de baixo.
    painel_agente: Option<String>,
    lateral_aberta: bool,
    terminal_separado: bool,
}

/// O retrato da última janela fechada, até a próxima abrir.
struct Guardado(Option<Retrato>);

impl gpui::Global for Guardado {}

/// A principal foi fechada com o terminal separado ligado (as conversas em janelas do sistema)?
pub(crate) fn fechou_com_o_terminal_separado(cx: &gpui::App) -> bool {
    cx.try_global::<Guardado>().and_then(|g| g.0.as_ref()).is_some_and(|r| r.terminal_separado)
}

impl Principal {
    /// Ao fechar, guarda o que a janela mostrava (para a próxima, aberta neste mesmo app).
    pub(super) fn lembrar_ao_fechar(cx: &mut Context<Self>) {
        cx.on_release(|p: &mut Principal, cx| {
            let r = Retrato {
                sala: p.ide.as_ref().map(|(id, _)| id.clone()),
                selecionado: p.selecionado.clone(),
                gaveta: p.gaveta.clone(),
                gaveta_sala: p.gaveta_sala.clone(),
                painel_aberto: p.painel_aberto,
                painel_agente: p.painel.read(cx).agente_id.clone(),
                lateral_aberta: p.lateral_aberta,
                terminal_separado: p.terminal_separado,
            };
            cx.set_global(Guardado(Some(r)));
        })
        .detach();
    }

    /// Na janela aberta de novo, volta ao que a anterior mostrava (o que ainda existe).
    pub(super) fn voltar_como_estava(&mut self, cx: &mut Context<Self>) {
        let Some(r) = cx.has_global::<Guardado>().then(|| cx.global_mut::<Guardado>().0.take()).flatten() else { return };
        let snap = self.escritorio.read(cx).snapshot.clone();
        let agente = |id: Option<String>| id.filter(|id| snap.agents.iter().any(|a| &a.id == id));
        self.selecionado = agente(r.selecionado);
        self.abrir_ide_do_selecionado(cx);
        if let Some(sala) = r.sala.and_then(|id| snap.rooms.iter().find(|s| s.id == id)) {
            self.garantir_ide(sala, &snap, cx);
        }
        self.gaveta = agente(r.gaveta);
        if let Some(id) = self.gaveta.clone() {
            self.escritorio.update(cx, |e, _| {
                e.detalhe_de = Some(id);
                e.historia.clear();
            });
        }
        self.gaveta_sala = r.gaveta_sala.filter(|id| snap.rooms.iter().any(|s| &s.id == id));
        self.painel_aberto = r.painel_aberto;
        if self.painel_aberto {
            let no_painel = agente(r.painel_agente);
            self.painel.update(cx, |c, cx| match no_painel {
                Some(id) => c.seguir(id, cx),
                None => c.retomar(cx),
            });
        }
        self.lateral_aberta = r.lateral_aberta;
    }
}
