//! Os avisos na janela principal: os toasts no canto de baixo, à direita (acima do feed, à esquerda da gaveta), o
//! sino e o estalo, a notificação do sistema com a janela em segundo plano (e o clique nela) e o título "(N) Escritório".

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
            // o sino (alguém precisa de você) e o estalo (respondeu, concluiu) tocam mesmo sem a janela em foco
            let som = match n.level {
                NoticeLevel::Alert => Some(Som::Sino),
                NoticeLevel::Success => Some(Som::Estalo),
                _ => None,
            };
            if let Some(som) = som
                && let Some(g) = self.agendador.decidir(prefs.sons, prefs.volume, agora) {
                    crate::avisos::tocar(som, g);
                }
            self.toasts.empurrar(n.clone(), agora);
        }
        // a notificação do sistema: "precisa de você" e "concluiu", com a janela sem foco (ou minimizada)
        if prefs.notificacoes && escondida {
            let pedidos: Vec<_> = {
                let agentes = &self.escritorio.read(cx).snapshot.agents;
                avisos.iter().filter_map(|n| crate::notificacoes::pedido(n, n.agent_id.as_ref().and_then(|id| agentes.iter().find(|a| &a.id == id)))).collect()
            };
            for p in self.limite_notificacoes.filtrar(pedidos, agora) {
                self.notificadas.insert(p.etiqueta.clone(), p.tipo);
                crate::notificacoes::mostrar(&p);
            }
        }
        cx.notify();
    }

    /// O clique numa notificação do sistema: o agente dela aparece selecionado, com o painel dele (no resumo, o primeiro
    /// que precisa de você; se o id mudou, o da mesma conta e sessão). `false`: ainda não achou (o app acabou de abrir
    /// pelo clique e o núcleo ainda não leu as sessões).
    pub(super) fn abrir_pela_notificacao(&mut self, clique: &crate::notificacoes::Clique, cx: &mut Context<Self>) -> bool {
        if clique.etiqueta.is_empty() {
            return true;
        }
        let id = crate::notificacoes::resolver(clique, &self.escritorio.read(cx).snapshot.agents);
        match id {
            Some(id) => {
                self.selecionar_e_mostrar(&id, cx);
                true
            }
            None => false,
        }
    }

    /// Tira as notificações do sistema que já não valem: todas, com a janela em foco; a de "precisa de você" de quem
    /// já não espera.
    pub(super) fn limpar_notificacoes(&mut self, ativa: bool, cx: &mut Context<Self>) {
        if self.notificadas.is_empty() {
            return;
        }
        let sair: Vec<String> = {
            let agentes = &self.escritorio.read(cx).snapshot.agents;
            let esperando = |id: &str| agentes.iter().any(|a| a.status == nucleo::tipos::AgentStatus::Waiting && (id == crate::notificacoes::RESUMO || a.id == id));
            self.notificadas.iter().filter(|(etiqueta, tipo)| ativa || (**tipo == crate::notificacoes::Tipo::Precisa && !esperando(etiqueta))).map(|(e, _)| e.clone()).collect()
        };
        for e in sair {
            self.notificadas.remove(&e);
            crate::notificacoes::retirar(&e);
        }
    }

    /// O clique nas notificações do sistema (do toast do Windows ou do `notify-send`, pelo canal de `notificacoes`) e a
    /// limpeza ao voltar à janela. Com `ESCRITORIO_RS_NOTIFICAR_TESTE=<segundos>`, uma notificação de teste depois desse
    /// tempo (do primeiro agente), com ou sem foco (e fora da limpeza: não some com a janela em foco).
    pub(super) fn ligar_notificacoes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let janela = window.window_handle();
        if let Some(mut cliques) = crate::notificacoes::cliques() {
            cx.spawn(async move |eu, cx| {
                use futures::StreamExt;
                // a janela vem para a frente (restaurada, se minimizada) e o agente aparece; se ele ainda não apareceu,
                // tenta de novo por até 15 s (um clique mais novo toma o lugar)
                let mut proximo = cliques.next().await;
                while let Some(mut clique) = proximo.take() {
                    log::info!("clique na notificação: {clique:?}");
                    cx.update(|cx| janela.update(cx, |_, w, _| w.activate_window())).ok();
                    for _ in 0..30 {
                        if eu.update(cx, |p: &mut Principal, cx| p.abrir_pela_notificacao(&clique, cx)).unwrap_or(true) {
                            break;
                        }
                        cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                        if let Ok(novo) = cliques.try_recv() {
                            clique = novo;
                            cx.update(|cx| janela.update(cx, |_, w, _| w.activate_window())).ok();
                        }
                    }
                    proximo = cliques.next().await;
                }
            })
            .detach();
        }
        let sub = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.limpar_notificacoes(true, cx);
            }
        });
        self._subs.push(sub);
        let Some(espera) = std::env::var("ESCRITORIO_RS_NOTIFICAR_TESTE").ok().and_then(|s| s.trim().parse::<u64>().ok()) else { return };
        cx.spawn(async move |eu, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(espera)).await;
            let _ = eu.update(cx, |p: &mut Principal, cx| {
                let agente = p.escritorio.read(cx).snapshot.agents.first().map(|a| (a.id.clone(), a.name.clone(), a.account.clone(), a.session_id.clone()));
                let (etiqueta, titulo, conta, sessao) = agente.unwrap_or_else(|| ("teste".into(), "Escritório".into(), String::new(), String::new()));
                let corpo = tr!("Notificação de teste: clique para abrir").to_string();
                crate::notificacoes::mostrar(&crate::notificacoes::Pedido { etiqueta, titulo, corpo, tipo: crate::notificacoes::Tipo::Concluiu, conta, sessao });
            });
        })
        .detach();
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
        // o aviso de versão nova (atualização por pasta) vai em cima dos outros e não some sozinho
        let atualizacao = self.render_aviso_atualizacao(cx);
        if self.toasts.lista.is_empty() && atualizacao.is_none() {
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
                                .child(tr!("Responder")),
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
        Some(div().absolute().right(px(direita)).bottom(px(baixo)).w(px(344.)).flex().flex_col().gap(px(8.)).children(atualizacao).children(itens).into_any_element())
    }
}
