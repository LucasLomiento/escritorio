//! O histórico de sessões (port de `client/src/ui/history.ts`): popover do botão de relógio com as sessões dos últimos
//! 7 dias de todas as contas, agrupadas por dia, com busca por título, projeto ou conta. Clicar abre a conversa na
//! janela da conversa (só leitura); uma sessão ainda aberta abre a conversa ao vivo do agente.

use super::*;
use nucleo::historico::SessaoRecente;

pub(super) struct HistoricoAberto {
    campo: Entity<InputState>,
    sessoes: Option<Vec<SessaoRecente>>,
    erro: Option<String>,
    _sub: Subscription,
}

/// "Hoje", "Ontem" ou "Seg., 05/10".
fn rotulo_do_dia(at: i64, agora: i64) -> String {
    use chrono::{Datelike, TimeZone};
    let (Some(d), Some(h)) = (chrono::Local.timestamp_millis_opt(at).single(), chrono::Local.timestamp_millis_opt(agora).single()) else { return String::new() };
    match (h.date_naive() - d.date_naive()).num_days() {
        0 => tr!("Hoje").into(),
        1 => tr!("Ontem").into(),
        _ if traducao::ingles() => format!("{}, {}", traducao::dia_da_semana(d.weekday().num_days_from_sunday(), true), traducao::dia_mes(d.day(), d.month())),
        _ => {
            let semana = ["Seg.", "Ter.", "Qua.", "Qui.", "Sex.", "Sáb.", "Dom."];
            format!("{}, {}", semana[d.weekday().num_days_from_monday() as usize], d.format("%d/%m"))
        }
    }
}

use crate::historico_pasta::nome_do_projeto;

impl Principal {
    pub(super) fn alternar_historico(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.historico.is_some() {
            self.historico = None;
            cx.notify();
            return;
        }
        let campo = cx.new(|cx| {
            let c = InputState::new(window, cx).placeholder(tr!("Buscar por título, projeto ou conta"));
            c.focus(window, cx);
            c
        });
        let sub = cx.subscribe(&campo, |_, _, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        });
        self.historico = Some(HistoricoAberto { campo, sessoes: None, erro: None, _sub: sub });
        let t = self.escritorio.read(cx).com_nucleo(cx, |n| n.sessoes_recentes());
        cx.spawn(async move |this, cx| {
            let r = t.await;
            let _ = this.update(cx, |p: &mut Principal, cx| {
                if let Some(h) = p.historico.as_mut() {
                    match r {
                        Some(v) => h.sessoes = Some(v),
                        None => h.erro = Some(tr!("O histórico só existe com o app lendo o ~/.claude.").into()),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Abre (ou fecha) o histórico de conversas da pasta da sala `sala_id` em `pos` (px da janela): o relógio do painel
    /// do projeto (`crate::historico_pasta`).
    pub(super) fn alternar_historico_pasta(&mut self, sala_id: &str, pos: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        if self.historico_pasta.take().is_some() {
            cx.notify();
            return;
        }
        let Some(pasta) = self.escritorio.read(cx).snapshot.rooms.iter().find(|r| r.id == sala_id).map(|r| r.path.clone()) else { return };
        let h = crate::historico_pasta::HistoricoPasta::abrir(pasta, None, self.escritorio.clone(), pos, true, window, cx);
        let sub = cx.subscribe_in(&h, window, |this: &mut Principal, _, p: &crate::historico_pasta::PedidoHistorico, window, cx| this.pedido_do_historico_pasta(p.clone(), window, cx));
        self.historico_pasta = Some((h, sub));
        cx.notify();
    }

    fn pedido_do_historico_pasta(&mut self, p: crate::historico_pasta::PedidoHistorico, window: &mut Window, cx: &mut Context<Self>) {
        use crate::historico_pasta::PedidoHistorico as P;
        self.historico_pasta = None;
        match p {
            // a retomada (ou a que já estava aberta): onde ela já está ou no lugar das Configurações
            P::AbrirAgente(id) => {
                self.gaveta_sala = None;
                self.abrir_agente(id, None, cx);
            }
            P::Ver(s) => self.abrir_do_historico(s, cx),
            P::Renomear { agente, x, y } => self.abrir_renomear_conversa(&agente, x, y, window, cx),
            P::Fechar => {}
        }
        cx.notify();
    }

    /// Esc no histórico com texto na busca: limpa a busca (o próximo Esc fecha). `true` se limpou.
    pub(super) fn limpar_busca_do_historico(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(h) = self.historico.as_ref() else { return false };
        if h.campo.read(cx).value().is_empty() {
            return false;
        }
        h.campo.update(cx, |c, cx| c.set_value("", window, cx));
        true
    }

    pub(super) fn abrir_do_historico(&mut self, s: SessaoRecente, cx: &mut Context<Self>) {
        self.historico = None;
        // ainda aberta e no escritório: a conversa ao vivo do agente
        if let Some(id) = s.agent_id.clone().filter(|id| self.escritorio.read(cx).snapshot.agents.iter().any(|a| &a.id == id)) {
            self.selecionado = Some(id);
            self.abrir_ide_do_selecionado(cx);
            self.abrir_conversa(cx);
            cx.notify();
            return;
        }
        let sh = crate::historico_pasta::sessao_historico(&s);
        // só leitura: no painel de baixo, se é lá que as sessões abrem; senão na janela solta (a aba do editor é de um
        // agente)
        if crate::preferencias::Preferencias::global(cx).lugar() == Lugar::Embaixo {
            self.painel_aberto = true;
            self.painel.update(cx, |c, cx| c.mostrar_sessao(sh, cx));
        } else {
            self.solta_aberta = true;
            self.solta.update(cx, |c, cx| c.mostrar_sessao(sh, cx));
        }
        cx.notify();
    }

    pub(super) fn render_historico(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let h = self.historico.as_ref()?;
        let t = Tema::global(cx).clone();
        let snap = self.escritorio.read(cx).snapshot.clone();
        let agora = crate::escritorio::agora_ms();
        let q = h.campo.read(cx).value().to_string();
        let termos: Vec<String> = modelo::normalize_search(&q).split_whitespace().map(String::from).collect();
        let conta_rotulo = |id: &str| snap.accounts.iter().find(|a| a.id == id).map(|a| format!("{} {}", a.name, a.short)).unwrap_or_else(|| id.to_string());
        let todas = h.sessoes.clone().unwrap_or_default();
        let mostradas: Vec<SessaoRecente> = todas
            .iter()
            .filter(|s| {
                let feno = modelo::normalize_search(&format!("{} {} {} {}", s.title.as_deref().unwrap_or(""), s.project.as_deref().unwrap_or(""), s.project_dir, conta_rotulo(&s.account)));
                termos.iter().all(|t| feno.contains(t))
            })
            .cloned()
            .collect();
        let estado = if let Some(e) = &h.erro {
            Some(e.clone())
        } else if h.sessoes.is_none() {
            Some(tr!("Carregando as sessões…").to_string())
        } else if todas.is_empty() {
            Some(tr!("Nenhuma sessão nos últimos 7 dias.").to_string())
        } else if mostradas.is_empty() {
            Some(trf!("Nenhuma sessão encontrada para “{busca}”.", busca = q.trim()))
        } else {
            None
        };
        let rodape = (!todas.is_empty()).then(|| {
            let total = trn!(todas.len(), "{n} sessão", "{n} sessões");
            if q.trim().is_empty() { total } else { trf!("{n} de {total}", n = mostradas.len(), total) }
        });
        // agrupadas pelo dia da última atividade
        let mut grupos: Vec<(String, Vec<SessaoRecente>)> = Vec::new();
        for s in mostradas {
            let rot = rotulo_do_dia(s.last_at, agora);
            match grupos.last_mut() {
                Some((r, v)) if *r == rot => v.push(s),
                _ => grupos.push((rot, vec![s])),
            }
        }
        let altura = (f32::from(window.viewport_size().height) - ALTURA_TOPO - 24.).min(640.);
        Some(
            div()
                .absolute()
                .inset_0()
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.historico = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("historico")
                        .absolute()
                        .top(px(ALTURA_TOPO + 8.))
                        .right(px(110.))
                        .w(px(400.))
                        .max_h(px(altura))
                        .flex()
                        .flex_col()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .text_size(px(13.))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .px(px(16.))
                                .pt(px(14.))
                                .pb(px(6.))
                                .child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::BOLD).child(tr!("Histórico de sessões")))
                                .child(
                                    div()
                                        .id("hist-fechar")
                                        .size(px(24.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(6.))
                                        .hover(|d| d.bg(t.hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.historico = None;
                                            cx.notify();
                                        }))
                                        .child(icone("x").size(px(14.)).text_color(t.fraco)),
                                ),
                        )
                        .child(div().px(px(16.)).pb(px(8.)).text_size(px(11.5)).text_color(t.apagado).child(tr!("Últimos 7 dias, de todas as contas. Clique para ler a conversa no terminal.")))
                        .child(
                            div()
                                .mx(px(12.))
                                .mb(px(6.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(8.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(t.linha)
                                .child(icone("search").size(px(14.)).text_color(t.apagado))
                                .child(div().flex_1().child(Input::new(&h.campo).appearance(false).with_size(Size::Size(px(13. / 0.875))))),
                        )
                        .children(estado.map(|e| div().px(px(16.)).py(px(18.)).flex().justify_center().text_size(px(12.5)).text_color(t.fraco).child(e)))
                        .child(
                            div()
                                .id("hist-lista")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .px(px(6.))
                                .pb(px(6.))
                                .children(grupos.into_iter().map(|(rot, ss)| {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(div().px(px(10.)).pt(px(8.)).pb(px(4.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(rot))
                                        .children(ss.into_iter().map(|s| {
                                            let conta = snap.accounts.iter().find(|a| a.id == s.account);
                                            let cor = conta.and_then(|a| crate::tema::cor(&a.color)).unwrap_or(t.apagado);
                                            let curta = conta.map(|a| a.short.clone()).unwrap_or_else(|| "?".into());
                                            let titulo = s.title.clone().filter(|x| !x.trim().is_empty()).unwrap_or_else(|| tr!("Sessão sem título").into());
                                            let vivo = s.agent_id.as_ref().is_some_and(|id| snap.agents.iter().any(|a| &a.id == id));
                                            let projeto = nome_do_projeto(&s);
                                            let hora = chrono::DateTime::from_timestamp_millis(s.last_at).map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default();
                                            let id = format!("hist:{}:{}", s.account, s.session_id);
                                            div()
                                                .id(SharedString::from(id))
                                                .flex()
                                                .items_start()
                                                .gap(px(9.))
                                                .px(px(10.))
                                                .py(px(7.))
                                                .rounded(px(7.))
                                                .hover(|d| d.bg(t.hover))
                                                .on_click(cx.listener(move |this, _, _, cx| this.abrir_do_historico(s.clone(), cx)))
                                                .child(div().mt(px(1.)).px(px(4.)).rounded(px(3.)).bg(cor).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(gpui::rgb(0x111111)).child(curta))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .child(div().truncate().font_weight(FontWeight::MEDIUM).child(titulo))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .gap(px(8.))
                                                                .text_size(px(11.5))
                                                                .text_color(t.apagado)
                                                                .child(div().min_w_0().truncate().child(projeto))
                                                                .child(div().flex_none().child(hora))
                                                                .when(vivo, |d| d.child(div().flex_none().text_color(t.st_trabalhando).child(tr!("aberta")))),
                                                        ),
                                                )
                                        }))
                                })),
                        )
                        .children(rodape.map(|r| div().px(px(16.)).py(px(8.)).border_t_1().border_color(t.linha).text_size(px(11.5)).text_color(t.apagado).child(r))),
                )
                .into_any_element(),
        )
    }
}
