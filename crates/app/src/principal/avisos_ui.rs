//! Os avisos na janela principal: os toasts no canto de baixo, à direita (acima do feed, à esquerda da gaveta), o
//! sino e o estalo, a notificação do sistema com a janela em segundo plano e o título "(N) Escritório".

use super::*;
use crate::avisos::Som;
use nucleo::tipos::{Notice, NoticeLevel};
use std::time::Instant;

impl Principal {
    pub(super) fn receber_avisos(&mut self, avisos: &[Notice], window: &mut Window, cx: &mut Context<Self>) {
        let prefs = crate::preferencias::Preferencias::global(cx).clone();
        let escondida = !window.is_window_active();
        let agora = Instant::now();
        for n in avisos {
            // o sino toca mesmo com a janela em segundo plano (é ele que chama você de volta); o estalo, só à vista
            let som = match n.level {
                NoticeLevel::Alert => Some(Som::Sino),
                NoticeLevel::Success => Some(Som::Estalo),
                _ => None,
            };
            if let Some(som) = som {
                if let Some(g) = self.agendador.decidir(som, prefs.sons, prefs.volume, escondida, agora) {
                    crate::avisos::tocar(som, g);
                }
            }
            if n.level == NoticeLevel::Alert && prefs.notificacoes && escondida {
                let (texto, agente) = (n.text.clone(), n.agent_id.clone());
                let janela = window.window_handle();
                cx.spawn(async move |this, cx| {
                    let clicou = cx.background_executor().spawn(async move { crate::avisos::notificar(&texto, Some("utilities-terminal")) }).await;
                    if !clicou {
                        return;
                    }
                    let _ = janela.update(cx, |_, w, _| w.activate_window());
                    if let Some(id) = agente {
                        let _ = this.update(cx, |p: &mut Principal, cx| p.selecionar_e_mostrar(&id, cx));
                    }
                })
                .detach();
            }
            self.toasts.empurrar(n.clone(), agora);
        }
        cx.notify();
    }

    /// Um aviso daqui mesmo (o "Não deu: …" de uma ação).
    pub(super) fn avisar(&mut self, texto: String, cx: &mut Context<Self>) {
        let n = Notice { id: format!("local:{}", crate::escritorio::agora_ms()), level: NoticeLevel::Warn, text: texto, agent_id: None, room_id: None, at: crate::escritorio::agora_ms() };
        self.toasts.empurrar(n, Instant::now());
        cx.notify();
    }

    /// Seleciona o agente, leva a IDE ao projeto dele e abre o painel dele à direita.
    pub(super) fn selecionar_e_mostrar(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selecionado = Some(id.to_string());
        self.abrir_ide_do_selecionado(cx);
        self.gaveta = Some(id.to_string());
        self.gaveta_sala = None;
        self.estado_gaveta = Default::default();
        let id2 = id.to_string();
        self.escritorio.update(cx, |e, _| {
            e.detalhe_de = Some(id2);
            e.historia.clear();
        });
        cx.notify();
    }

    /// O título da janela: "(N) Escritório" com gente esperando você.
    pub(super) fn atualizar_titulo(&mut self, snap: &OfficeSnapshot, window: &mut Window) {
        let esperando = modelo::contadores(snap, crate::escritorio::agora_ms()).esperando;
        let titulo = if esperando > 0 { format!("({esperando}) Escritório") } else { "Escritório".to_string() };
        if titulo != self.titulo {
            window.set_window_title(&titulo);
            self.titulo = titulo;
        }
    }

    pub(super) fn render_toasts(&mut self, snap: &OfficeSnapshot, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.toasts.limpar(&snap.agents, Instant::now());
        if self.toasts.lista.is_empty() {
            return None;
        }
        let t = Tema::global(cx).clone();
        let direita = if self.gaveta.is_some() || self.gaveta_sala.is_some() { crate::gaveta::LARGURA } else { 0. } + 12.;
        let baixo = ALTURA_RODAPE + if self.feed_aberto { ALTURA_FEED } else { 0. } + 12.;
        let escala = (2.0 * self.escala_tela).round() as u32;
        let itens: Vec<AnyElement> = self
            .toasts
            .lista
            .clone()
            .into_iter()
            .map(|toast| {
                let agente = toast.aviso.agent_id.as_ref().and_then(|id| snap.agents.iter().find(|a| &a.id == id)).cloned();
                let (c1, c2, c3) = (toast.chave.clone(), toast.chave.clone(), toast.chave.clone());
                let aviso = toast.aviso.clone();
                let responder = toast.aviso.level == NoticeLevel::Alert && agente.as_ref().is_some_and(|a| a.permission.is_some());
                let id_resp = toast.aviso.agent_id.clone();
                div()
                    .id(SharedString::from(format!("toast:{}", toast.chave)))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .pr(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(t.linha_forte)
                    .bg(t.elevado)
                    .shadow_lg()
                    .overflow_hidden()
                    .on_hover(cx.listener(move |this, sim: &bool, _, cx| {
                        this.toasts.pausar(&c1, *sim, Instant::now());
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id(SharedString::from(format!("toast-corpo:{}", toast.chave)))
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .flex_1()
                            .min_w_0()
                            .py(px(9.))
                            .pl(px(12.))
                            .pr(px(4.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // mostrar no escritório: o agente (ou a sala) do aviso
                                if let Some(id) = aviso.agent_id.as_ref().filter(|id| this.escritorio.read(cx).snapshot.agents.iter().any(|a| &a.id == *id)) {
                                    this.selecionar_e_mostrar(id, cx);
                                } else if let Some(sala) = &aviso.room_id {
                                    this.abrir_sala(sala, cx);
                                    cx.notify();
                                }
                            }))
                            .children(agente.as_ref().map(|a| {
                                div()
                                    .flex_none()
                                    .size(px(22.))
                                    .rounded(px(4.))
                                    .overflow_hidden()
                                    .flex()
                                    .items_end()
                                    .justify_center()
                                    .bg(t.el_fundo)
                                    .child(img(self.avatares.de(a, escala)).flex_none().size(px(26.)))
                            }))
                            .child(div().flex_1().min_w_0().text_size(px(12.5)).line_height(gpui::relative(1.35)).child(toast.aviso.text.clone()))
                            .when(toast.repeticoes > 1, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(999.))
                                        .bg(gpui::rgba(0xffffff14))
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.apagado)
                                        .child(format!("×{}", toast.repeticoes)),
                                )
                            }),
                    )
                    .when(responder, |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("toast-resp:{}", toast.chave)))
                                .flex_none()
                                .mx(px(2.))
                                .px(px(9.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(gpui::rgba(0xffb54799))
                                .bg(gpui::rgba(0xffb54729))
                                .hover(|d| d.bg(gpui::rgba(0xffb54747)))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(gpui::rgb(0xffe2b5))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(id) = id_resp.clone() {
                                        this.toasts.fechar(&c3);
                                        this.selecionado = Some(id);
                                        this.abrir_ide_do_selecionado(cx);
                                        this.abrir_conversa(cx);
                                        cx.notify();
                                    }
                                }))
                                .child("Responder"),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("toast-x:{}", toast.chave)))
                            .flex_none()
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .hover(|d| d.bg(t.hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toasts.fechar(&c2);
                                cx.notify();
                            }))
                            .child(icone("x").size(px(14.)).text_color(t.fraco)),
                    )
                    .into_any_element()
            })
            .collect();
        Some(div().absolute().right(px(direita)).bottom(px(baixo)).w(px(344.)).flex().flex_col().gap(px(8.)).children(itens).into_any_element())
    }
}
