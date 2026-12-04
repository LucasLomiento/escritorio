//! A janela "Meu dia" (port de `client/src/ui/daystats.ts`): para onde foi o dia — o tempo dos agentes por status,
//! com destaque para o tempo esperando você, por hora, por projeto e por conta, as maiores esperas, tokens e custo.
//! Abre no dia de hoje e se atualiza a cada 30 s (só aberta e no dia de hoje).

use super::*;
use crate::meu_dia as md;
use nucleo::estatisticas::DayStats;

const ATUALIZA_MS: u64 = 30_000;
const NOTA: &str = tm!("Tempo de agentes é a soma de todos eles: dois agentes trabalhando por 1 hora contam 2 horas. “Esperando você” é o tempo de mão levantada no escritório (permissão, pergunta ou escolha). O Escritório só conta o que acontece enquanto ele está rodando.");

/// Uma linha da dica: o status (nenhum no total), o tempo e o rótulo.
type LinhaDaDica = (Option<usize>, String, String);

/// O estado da janela.
pub(super) struct MeuDia {
    pub dia: Option<String>,
    pub hoje: String,
    pub dias: Vec<String>,
    pub dados: Option<DayStats>,
    pub carregado_em: i64,
    pub erro: Option<String>,
    pub visiveis: [bool; 4],
    pub tabela_horas: bool,
    pub tabela_salas: bool,
    pub menu_dias: bool,
    /// A coluna ou a barra sob o mouse: (título, linhas (status, valor), x em px dentro do cartão).
    pub dica: Option<(String, Vec<LinhaDaDica>)>,
    geracao: u64,
}

impl MeuDia {
    fn novo() -> Self {
        MeuDia { dia: None, hoje: String::new(), dias: Vec::new(), dados: None, carregado_em: 0, erro: None, visiveis: [true; 4], tabela_horas: false, tabela_salas: false, menu_dias: false, dica: None, geracao: 0 }
    }
}

fn cor_status(t: &Tema, i: usize) -> Hsla {
    match i {
        0 => t.st_esperando,
        1 => t.st_trabalhando,
        2 => t.apagado,
        _ => t.st_shell,
    }
}

impl Principal {
    /// O botão de gráfico e a tecla D: abre (no dia de hoje) ou fecha.
    pub(super) fn alternar_meu_dia(&mut self, cx: &mut Context<Self>) {
        if self.meu_dia.is_some() {
            self.meu_dia = None;
        } else {
            self.meu_dia = Some(MeuDia::novo());
            self.carregar_meu_dia(cx);
        }
        cx.notify();
    }

    fn carregar_meu_dia(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.meu_dia.as_mut() else { return };
        m.geracao += 1;
        let geracao = m.geracao;
        let dia = m.dia.clone();
        let t = self.escritorio.read(cx).com_nucleo(cx, move |n| {
            let dias = n.dias_com_estatisticas();
            let hoje = dias.first().cloned().unwrap_or_default();
            let d = dia.clone().unwrap_or_else(|| hoje.clone());
            (dias, hoje, n.estatisticas_do_dia(&d))
        });
        cx.spawn(async move |this, cx| {
            let r = t.await;
            let _ = this.update(cx, |p: &mut Principal, cx| {
                let Some(m) = p.meu_dia.as_mut().filter(|m| m.geracao == geracao) else { return };
                match r {
                    Some((dias, hoje, Some(d))) => {
                        m.dias = dias;
                        // hoje é o mais recente da lista (o núcleo sempre põe)
                        m.hoje = hoje;
                        m.dia = Some(d.day.clone());
                        m.dados = Some(d);
                        m.erro = None;
                        m.carregado_em = crate::escritorio::agora_ms();
                    }
                    Some((_, _, None)) => m.erro = Some(tr!("dia inválido").into()),
                    None => m.erro = Some(tr!("as estatísticas só existem com o app lendo o ~/.claude").into()),
                }
                cx.notify();
                // aberta e no dia de hoje: relê a cada 30 s
                let hoje = m.dia.is_some() && m.dia.as_deref() == Some(m.hoje.as_str());
                if hoje {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(ATUALIZA_MS)).await;
                        let _ = this.update(cx, |p: &mut Principal, cx| {
                            if p.meu_dia.as_ref().is_some_and(|m| m.geracao == geracao) {
                                p.carregar_meu_dia(cx);
                            }
                        });
                    })
                    .detach();
                }
            });
        })
        .detach();
    }

    fn escolher_dia(&mut self, dia: String, cx: &mut Context<Self>) {
        if let Some(m) = self.meu_dia.as_mut() {
            m.dia = Some(dia);
            m.menu_dias = false;
        }
        self.carregar_meu_dia(cx);
        cx.notify();
    }

    fn alternar_status(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(m) = self.meu_dia.as_mut() {
            // sempre sobra pelo menos um
            if m.visiveis[i] && m.visiveis.iter().filter(|v| **v).count() == 1 {
                return;
            }
            m.visiveis[i] = !m.visiveis[i];
        }
        cx.notify();
    }

    pub(super) fn render_meu_dia(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.meu_dia.as_ref()?;
        let t = Tema::global(cx).clone();
        let v = window.viewport_size();
        let largura = (f32::from(v.width) - 32.).min(1060.);
        let altura = (f32::from(v.height) * 0.92).min(980.);
        let cartao = |id: &'static str| div().id(id).flex().flex_col().gap(px(10.)).p(px(14.)).px(px(16.)).rounded(px(8.)).bg(t.el_fundo);
        let titulo_cartao = |titulo: &str, sub: &str| div().flex().flex_col().child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(titulo.to_string())).child(div().text_size(px(12.)).text_color(t.apagado).child(sub.to_string()));
        let status = match (&m.erro, &m.dados) {
            (Some(e), _) => trf!("Não foi possível carregar as estatísticas ({e}).", e),
            (None, None) => tr!("Carregando…").to_string(),
            (None, Some(d)) if Some(d.day.as_str()) == Some(m.hoje.as_str()) => trf!("Atualizado às {hora} · atualiza a cada 30 s", hora = md::hora(m.carregado_em)),
            _ => String::new(),
        };
        let rotulo_dia = m.dia.as_deref().map(|d| md::rotulo_dia(d, &m.hoje)).unwrap_or_else(|| tr!("Hoje").into());
        let mut corpo: Vec<AnyElement> = Vec::new();
        if let Some(d) = &m.dados {
            corpo.push(self.destaques_el(d, &t));
            if md::dia_vazio(d) {
                let hoje = d.day == m.hoje;
                corpo.push(
                    div()
                        .py(px(20.))
                        .text_color(t.apagado)
                        .child(if hoje { tr!("Ainda não há tempo registrado hoje. Os números aparecem assim que algum agente trabalhar com o Escritório aberto.") } else { tr!("Nada registrado neste dia.") })
                        .into_any_element(),
                );
            } else {
                // a legenda liga e desliga cada status em todos os gráficos
                corpo.push(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(md::STATUS.iter().enumerate().map(|(i, (_, nome))| {
                            let on = m.visiveis[i];
                            div()
                                .id(SharedString::from(format!("dia-legenda:{i}")))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(6.))
                                .text_size(px(12.5))
                                .text_color(if on { t.texto } else { t.fraco })
                                .hover(|d| d.bg(t.hover))
                                .on_click(cx.listener(move |this, _, _, cx| this.alternar_status(i, cx)))
                                .child(div().size(px(10.)).rounded(px(2.)).bg(cor_status(&t, i)).when(!on, |d| d.opacity(0.3)))
                                .child(traducao::traduzir(nome).to_string())
                        }))
                        .into_any_element(),
                );
                corpo.push(cartao("dia-horas").child(self.horas_el(d, m, &t, cx)).into_any_element());
                corpo.push(cartao("dia-salas").child(self.salas_el(d, m, &t, cx)).into_any_element());
                corpo.push(cartao("dia-esperas").child(titulo_cartao(tr!("Maiores esperas"), tr!("Quanto tempo cada agente ficou de mão levantada esperando você"))).child(self.esperas_el(d, &t)).into_any_element());
                corpo.push(cartao("dia-contas").child(titulo_cartao(tr!("Por conta"), tr!("Cada conta na cor dela, com a fatia do tempo de trabalho do dia"))).child(self.contas_el(d, &t)).into_any_element());
            }
        }
        let dias = m.dias.clone();
        let hoje = m.hoje.clone();
        let dia_atual = m.dia.clone();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000066))
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.meu_dia = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("meu-dia")
                        .w(px(largura))
                        .max_h(px(altura))
                        .flex()
                        .flex_col()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .text_size(px(13.))
                        .text_color(t.texto)
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .relative()
                                .flex()
                                .items_center()
                                .gap(px(14.))
                                .px(px(22.))
                                .pt(px(16.))
                                .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(tr!("Meu dia")))
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .id("dia-escolher")
                                        .h(px(30.))
                                        .min_w(px(132.))
                                        .px(px(10.))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.))
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(t.linha_forte)
                                        .text_size(px(12.5))
                                        .when(dias.len() > 1, |d| {
                                            d.hover(|d| d.bg(t.hover)).on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(m) = this.meu_dia.as_mut() {
                                                    m.menu_dias = !m.menu_dias;
                                                }
                                                cx.notify();
                                            }))
                                        })
                                        .child(rotulo_dia)
                                        .child(icone("chevron-down").size(px(12.)).text_color(t.apagado)),
                                )
                                .child(
                                    div()
                                        .id("dia-fechar")
                                        .size(px(26.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(6.))
                                        .hover(|d| d.bg(t.hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.meu_dia = None;
                                            cx.notify();
                                        }))
                                        .child(icone("x").size(px(14.)).text_color(t.fraco)),
                                )
                                .when(m.menu_dias, |d| {
                                    d.child(
                                        div()
                                            .id("dia-lista")
                                            .absolute()
                                            .top(px(50.))
                                            .right(px(58.))
                                            .w(px(160.))
                                            .max_h(px(320.))
                                            .overflow_y_scroll()
                                            .p(px(4.))
                                            .rounded(px(8.))
                                            .border_1()
                                            .border_color(t.linha_forte)
                                            .bg(t.elevado)
                                            .shadow_lg()
                                            .children(dias.into_iter().map(|d| {
                                                let on = dia_atual.as_deref() == Some(d.as_str());
                                                let d2 = d.clone();
                                                div()
                                                    .id(SharedString::from(format!("dia:{d}")))
                                                    .px(px(8.))
                                                    .py(px(4.))
                                                    .rounded(px(5.))
                                                    .when(on, |x| x.bg(t.selecionado))
                                                    .hover(|x| x.bg(t.hover))
                                                    .on_click(cx.listener(move |this, _, _, cx| this.escolher_dia(d2.clone(), cx)))
                                                    .child(md::rotulo_dia(&d, &hoje))
                                            })),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .id("meu-dia-corpo")
                                .flex()
                                .flex_col()
                                .gap(px(14.))
                                .px(px(22.))
                                .pt(px(10.))
                                .pb(px(22.))
                                .overflow_y_scroll()
                                .when(!status.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t.apagado).child(status)))
                                .children(corpo)
                                .child(div().text_size(px(11.5)).text_color(t.apagado).child(traducao::traduzir(NOTA))),
                        ),
                )
                .into_any_element(),
        )
    }

    fn destaques_el(&self, d: &DayStats, t: &Tema) -> AnyElement {
        let h = md::destaques(d);
        let rotulo = |cor: Option<Hsla>, texto: &str| {
            div().flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(t.apagado).children(cor.map(|c| div().size(px(9.)).rounded(px(2.)).bg(c))).child(texto.to_string())
        };
        let bloco = |cor: Option<Hsla>, nome: &str, valor: String, sub: String| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .p(px(12.))
                .px(px(14.))
                .rounded(px(8.))
                .bg(t.el_fundo)
                .child(rotulo(cor, nome))
                .child(div().mt(px(6.)).mb(px(3.)).text_size(px(20.)).font_weight(FontWeight::BOLD).child(valor))
                .child(div().text_size(px(12.)).text_color(t.apagado).child(sub))
        };
        div()
            .flex()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_grow(2.)
                    .flex_shrink(1.)
                    .flex_basis(px(0.))
                    .min_w_0()
                    .p(px(12.))
                    .px(px(14.))
                    .rounded(px(8.))
                    .bg(t.el_fundo)
                    .child(rotulo(Some(t.st_esperando), tr!("Esperando você")))
                    .child(div().mt(px(6.)).mb(px(4.)).text_size(px(44.)).line_height(px(46.)).font_weight(FontWeight::BOLD).child(h.esperando))
                    .child(div().text_size(px(12.)).text_color(t.apagado).child(h.esperas))
                    .children(h.maior.map(|x| div().text_size(px(12.)).text_color(t.apagado).child(trf!("Maior espera: {x}", x))))
                    .children(h.relogio.map(|x| div().text_size(px(12.)).text_color(t.apagado).child(x))),
            )
            .child(bloco(Some(t.st_trabalhando), tr!("Trabalhando"), h.trabalhando, tr!("soma do tempo de todos os agentes").into()))
            .child(bloco(None, tr!("Sessões"), h.sessoes, h.subagentes))
            .child(bloco(None, tr!("Pedidos"), h.pedidos, h.atividade))
            .child(bloco(None, "Tokens", h.tokens, h.tokens_detalhe))
            .child(bloco(None, tr!("Custo"), h.custo, h.custo_dica))
            .into_any_element()
    }

    fn botao_tabela(&self, id: &'static str, tabela: bool, cx: &mut Context<Self>, t: &Tema) -> impl IntoElement {
        div()
            .id(id)
            .text_size(px(12.))
            .text_color(t.apagado)
            .hover(|d| d.text_color(t.texto))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(m) = this.meu_dia.as_mut() {
                    if id == "dia-tab-horas" {
                        m.tabela_horas = !m.tabela_horas;
                    } else {
                        m.tabela_salas = !m.tabela_salas;
                    }
                }
                cx.notify();
            }))
            .child(if tabela { tr!("Ver gráfico") } else { tr!("Ver tabela") })
    }

    /// Tabela de status: nome, cada status visível e o total.
    fn tabela_el(&self, cabeca: &str, linhas: Vec<(String, nucleo::estatisticas::StatusMs)>, vis: &[bool; 4], t: &Tema) -> AnyElement {
        let cols: Vec<usize> = (0..4).filter(|i| vis[*i]).collect();
        let celula = |s: String, num: bool| div().flex_1().min_w_0().px(px(6.)).py(px(3.)).when(num, |d| d.flex().justify_end()).child(s);
        div()
            .flex()
            .flex_col()
            .text_size(px(12.))
            .child(div().flex().text_color(t.apagado).border_b_1().border_color(t.linha).child(celula(cabeca.into(), false)).children(cols.iter().map(|i| celula(traducao::traduzir(md::STATUS[*i].1).into(), true))).child(celula(tr!("Total").into(), true)))
            .children(linhas.into_iter().map(|(n, ms)| {
                div()
                    .flex()
                    .border_b_1()
                    .border_color(t.linha)
                    .child(celula(n, false))
                    .children(cols.iter().map(|i| celula(if md::ms_de(&ms, *i) > 0. { md::tempo(md::ms_de(&ms, *i)) } else { "—".into() }, true)))
                    .child(celula(md::tempo(md::total_visivel(&ms, vis)), true))
            }))
            .into_any_element()
    }

    fn horas_el(&self, d: &DayStats, m: &MeuDia, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let vis = m.visiveis;
        let cab = div()
            .flex()
            .justify_between()
            .child(div().flex().flex_col().child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(tr!("Por hora"))).child(div().text_size(px(12.)).text_color(t.apagado).child(tr!("Tempo de agentes em cada hora do dia"))))
            .child(self.botao_tabela("dia-tab-horas", m.tabela_horas, cx, t));
        if m.tabela_horas {
            let linhas = d.hours.iter().map(|h| (format!("{}h–{}h", h.hour, (h.hour + 1) % 24), h.ms)).collect();
            return div().flex().flex_col().gap(px(10.)).child(cab).child(self.tabela_el(tr!("Hora"), linhas, &vis, t)).into_any_element();
        }
        let maior = d.hours.iter().map(|h| md::total_visivel(&h.ms, &vis)).fold(0., f64::max);
        let (topo, marcas) = md::eixo(maior);
        let agora = crate::escritorio::agora_ms();
        let altura = 170.;
        let dica = m.dica.clone();
        let colunas = d.hours.iter().enumerate().map(|(i, h)| {
            let fim = d.hours.get(i + 1).map(|x| x.t).unwrap_or(h.t + 3_600_000);
            let ja = agora >= h.t && agora < fim;
            let futuro = h.t > agora;
            let titulo = format!("{}h–{}h{}", h.hour, (h.hour + 1) % 24, if ja { tr!(" · agora") } else if futuro { tr!(" · ainda não chegou") } else { "" });
            let linhas: Vec<LinhaDaDica> = if futuro {
                Vec::new()
            } else {
                (0..4)
                    .filter(|s| vis[*s] && md::ms_de(&h.ms, *s) > 0.)
                    .map(|s| (Some(s), md::tempo(md::ms_de(&h.ms, s)), traducao::traduzir(md::STATUS[s].1).to_string()))
                    .chain(std::iter::once((None, md::tempo(md::total_visivel(&h.ms, &vis)), tr!("Total").to_string())))
                    .collect()
            };
            let ms = h.ms;
            div()
                .id(SharedString::from(format!("dia-col:{}", h.t)))
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .justify_end()
                .items_center()
                .when(ja, |d| d.bg(gpui::rgba(0xffffff08)))
                .on_hover(cx.listener(move |this, sim: &bool, _, cx| {
                    if let Some(m) = this.meu_dia.as_mut() {
                        m.dica = sim.then(|| (titulo.clone(), linhas.clone()));
                    }
                    cx.notify();
                }))
                .child(div().w(gpui::relative(0.6)).flex().flex_col_reverse().children((0..4).filter(|s| vis[*s] && md::ms_de(&ms, *s) > 0.).map(|s| {
                    let a = (md::ms_de(&ms, s) / topo * altura as f64) as f32;
                    div().h(px(a.max(1.))).bg(cor_status(t, s))
                })))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(cab)
            .child(
                div()
                    .relative()
                    .h(px(altura))
                    .ml(px(46.))
                    // linhas de grade com os rótulos do eixo
                    .children(marcas.iter().map(|mk| {
                        let y = altura - (*mk / topo) as f32 * altura;
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(y))
                            .h(px(1.))
                            .bg(t.linha)
                            .child(div().absolute().right(gpui::relative(1.)).top(px(-8.)).pr(px(6.)).text_size(px(10.5)).text_color(t.apagado).whitespace_nowrap().child(md::rotulo_eixo(*mk)))
                    }))
                    .child(div().absolute().inset_0().flex().border_b_1().border_color(t.linha_forte).children(colunas))
                    .children(dica.map(|(titulo, linhas)| {
                        div()
                            .absolute()
                            .top(px(-6.))
                            .right(px(6.))
                            .p(px(8.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(t.linha_forte)
                            .bg(t.elevado)
                            .shadow_lg()
                            .text_size(px(12.))
                            .child(div().font_weight(FontWeight::SEMIBOLD).mb(px(4.)).child(titulo))
                            .children(linhas.into_iter().map(|(s, v, n)| {
                                div().flex().items_center().gap(px(6.)).children(s.map(|s| div().size(px(8.)).rounded(px(2.)).bg(cor_status(t, s)))).child(div().font_weight(FontWeight::SEMIBOLD).child(v)).child(div().text_color(t.apagado).child(n))
                            }))
                    })),
            )
            .child(div().ml(px(46.)).flex().children(d.hours.iter().map(|h| {
                let ja = agora >= h.t && agora < h.t + 3_600_000;
                div().flex_1().flex().justify_center().text_size(px(10.5)).text_color(if ja { t.texto } else { t.apagado }).child(if h.hour % 3 == 0 || ja { format!("{}h", h.hour) } else { String::new() })
            })))
            .into_any_element()
    }

    fn salas_el(&self, d: &DayStats, m: &MeuDia, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let vis = m.visiveis;
        let cab = div()
            .flex()
            .justify_between()
            .child(div().flex().flex_col().child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(tr!("Por projeto"))).child(div().text_size(px(12.)).text_color(t.apagado).child(tr!("Ordenado pelo tempo esperando você"))))
            .child(self.botao_tabela("dia-tab-salas", m.tabela_salas, cx, t));
        let salas: Vec<_> = d.rooms.iter().filter(|r| r.totals.ms.total() > 0.).collect();
        if salas.is_empty() {
            return div().flex().flex_col().gap(px(10.)).child(cab).child(div().text_color(t.apagado).child(tr!("Nenhum projeto com tempo neste dia."))).into_any_element();
        }
        if m.tabela_salas {
            let linhas = salas.iter().map(|r| (r.name.clone(), r.totals.ms)).collect();
            return div().flex().flex_col().gap(px(10.)).child(cab).child(self.tabela_el(tr!("Projeto"), linhas, &vis, t)).into_any_element();
        }
        let escala = salas.iter().map(|r| md::total_visivel(&r.totals.ms, &vis)).fold(0., f64::max).max(1.);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(cab)
            .children(salas.into_iter().map(|r| {
                let total = md::total_visivel(&r.totals.ms, &vis);
                let ms = r.totals.ms;
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap(px(10.))
                            .child(div().min_w_0().truncate().child(r.name.clone()))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .text_size(px(12.))
                                    .when(vis[0], |d| d.child(div().font_weight(FontWeight::SEMIBOLD).child(trf!("{tempo} esperando você", tempo = md::tempo(ms.waiting)))))
                                    .child(div().text_color(t.apagado).child(trf!("{tempo} no total", tempo = md::tempo(total)))),
                            ),
                    )
                    .child(div().h(px(8.)).w_full().rounded(px(3.)).overflow_hidden().flex().children((0..4).filter(|s| vis[*s] && md::ms_de(&ms, *s) > 0.).map(|s| {
                        div().h_full().w(gpui::relative((md::ms_de(&ms, s) / escala) as f32)).bg(cor_status(t, s))
                    })))
            }))
            .into_any_element()
    }

    fn esperas_el(&self, d: &DayStats, t: &Tema) -> AnyElement {
        if d.waits.is_empty() {
            return div().text_color(t.apagado).child(tr!("Nenhuma espera por você neste dia.")).into_any_element();
        }
        let maior = d.waits.iter().map(|w| w.ms).max().unwrap_or(1).max(1) as f32;
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(d.waits.iter().enumerate().map(|(i, w)| {
                let conta = d.accounts.iter().find(|a| a.id == w.account);
                let quando = if w.ongoing { trf!("desde {hora}", hora = md::hora(w.start)) } else { format!("{}–{}", md::hora(w.start), md::hora(w.end)) };
                let cor = conta.and_then(|a| crate::tema::cor(&a.color)).unwrap_or(t.apagado);
                div()
                    .flex()
                    .gap(px(10.))
                    .child(div().w(px(18.)).text_color(t.apagado).child(format!("{}", i + 1)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().w(px(70.)).font_weight(FontWeight::BOLD).child(md::tempo(w.ms as f64)))
                                    .child(div().flex_1().h(px(6.)).rounded(px(3.)).child(div().h_full().rounded(px(3.)).w(gpui::relative((w.ms as f32 / maior).max(0.02))).bg(t.st_esperando)))
                                    .when(w.ongoing, |d| d.child(div().text_size(px(11.5)).text_color(t.st_esperando).child(tr!("esperando agora")))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(12.))
                                    .child(div().px(px(4.)).rounded(px(3.)).bg(cor).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(gpui::rgb(0x111111)).child(conta.map(|a| a.short.clone()).unwrap_or_else(|| "?".into())))
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(w.agent_name.clone()))
                                    .child(div().min_w_0().truncate().text_color(t.apagado).child(trf!("em {sala} · {quando}", sala = w.room_name, quando = format!("{quando}{}", w.reason.as_ref().map(|r| format!(" · {r}")).unwrap_or_default())))),
                            ),
                    )
            }))
            .into_any_element()
    }

    fn contas_el(&self, d: &DayStats, t: &Tema) -> AnyElement {
        let contas: Vec<_> = d.accounts.iter().filter(|a| a.totals.ms.total() > 0. || a.totals.counts.tokens_in > 0.).collect();
        if contas.is_empty() {
            return div().text_color(t.apagado).child(tr!("Nenhuma conta com tempo neste dia.")).into_any_element();
        }
        let trabalho: f64 = d.accounts.iter().map(|a| a.totals.ms.working).sum();
        div()
            .flex()
            .flex_wrap()
            .gap(px(10.))
            .children(contas.into_iter().map(|a| {
                let parte = if trabalho > 0. { (a.totals.ms.working / trabalho * 100.).round() } else { 0. };
                let cor = crate::tema::cor(&a.color).unwrap_or(t.apagado);
                let c = &a.totals.counts;
                let linha = |n: &str, v: String| div().flex().justify_between().text_size(px(12.)).child(div().text_color(t.apagado).child(n.to_string())).child(div().child(v));
                let sessoes = format!("{}{}", trn!(a.totals.sessions, "{qtd} sessão", "{qtd} sessões", qtd = md::inteiro(a.totals.sessions as f64)), if a.totals.subagents > 0 { trf!(" · {qtd} sub", qtd = md::inteiro(a.totals.subagents as f64)) } else { String::new() });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .w(px(300.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(t.el_fundo)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().px(px(5.)).rounded(px(4.)).bg(cor).font_weight(FontWeight::BOLD).text_size(px(11.)).text_color(gpui::rgb(0x111111)).child(a.short.clone()))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(a.name.clone()))
                            .child(div().text_size(px(12.)).text_color(t.apagado).child(sessoes)),
                    )
                    .child(div().h(px(6.)).w_full().rounded(px(3.)).bg(t.linha).child(div().h_full().rounded(px(3.)).w(gpui::relative((parte / 100.) as f32)).bg(cor)))
                    .child(div().text_size(px(12.)).text_color(t.apagado).child(trf!("{parte}% do trabalho do dia", parte)))
                    .child(linha(tr!("Trabalhando"), md::tempo(a.totals.ms.working)))
                    .child(linha(tr!("Esperando você"), md::tempo(a.totals.ms.waiting)))
                    .child(linha("Tokens", md::tokens(c.tokens_in + c.tokens_out)))
                    .child(linha(tr!("Custo"), if c.cost_usd > 0. { md::dolares(c.cost_usd) } else { "—".into() }))
            }))
            .into_any_element()
    }
}
