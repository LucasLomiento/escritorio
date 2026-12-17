//! O painel do agente à direita (port de `client/src/ui/drawer.ts`): o boneco grande, o nome da conversa, a conta, a
//! sala, o estado, "Abrir terminal", o que ele faz agora, os subagentes e a linha do tempo.

use crate::avatar::Avatares;
use crate::menu::AoClicar;
use crate::modelo::{self, TipoEstado};
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, img, px, svg, AnyElement, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled};
use nucleo::tipos::{AccountInfo, Activity, AgentInfo, AgentStatus, OfficeSnapshot};

pub const LARGURA: f32 = 380.0;
const PASSO_LINHA_DO_TEMPO: usize = 15;

/// Tempo relativo no passado: "agora", "há 5 s", "há 3 min", "há 2 h", "há 4 d".
pub fn tempo_relativo(at: i64, agora: i64) -> String {
    let d = agora - at;
    if d < 5_000 {
        return tr!("agora").into();
    }
    if d < 60_000 {
        return trf!("há {n} s", n = d / 1_000);
    }
    if d < 3_600_000 {
        return trf!("há {n} min", n = d / 60_000);
    }
    if d < 86_400_000 {
        return trf!("há {n} h", n = d / 3_600_000);
    }
    trf!("há {n} d", n = d / 86_400_000)
}

pub struct EstadoGaveta {
    pub detalhes_abertos: bool,
    pub linhas_do_tempo: usize,
    /// Demitir esperando o segundo clique (até quando), demitindo agora e o último erro.
    pub confirmar_demitir: Option<std::time::Instant>,
    pub demitindo: bool,
    pub erro_demitir: Option<String>,
}

impl Default for EstadoGaveta {
    fn default() -> Self {
        EstadoGaveta { detalhes_abertos: false, linhas_do_tempo: PASSO_LINHA_DO_TEMPO, confirmar_demitir: None, demitindo: false, erro_demitir: None }
    }
}

/// O tempo para confirmar o Demitir (o segundo clique).
pub const CONFIRMAR_DEMITIR: std::time::Duration = std::time::Duration::from_millis(3_500);

/// Clique duplo no nome, com o ponto do clique (x, y).
pub type AoRenomear = Box<dyn Fn(f32, f32, &mut gpui::Window, &mut gpui::App)>;

/// As ações do painel que mexem fora dele.
pub struct AcoesGaveta {
    pub fechar: AoClicar,
    pub detalhes: AoClicar,
    pub mais: AoClicar,
    pub terminal: AoClicar,
    pub demitir: AoClicar,
    /// Clique duplo no nome: renomear a conversa (o ponto embaixo do nome).
    pub renomear: AoRenomear,
    /// O lápis: o editor de personagem.
    pub personagem: AoClicar,
}

fn secao(t: &Tema, titulo: &str, extra: Option<String>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(9.))
        .mt(px(18.))
        .pt(px(16.))
        .border_t_1()
        .border_color(t.linha)
        .child(
            div()
                .flex()
                .justify_between()
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(titulo.to_string()))
                .children(extra.map(|e| div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(e))),
        )
}

pub fn chip_da_conta(c: Option<&AccountInfo>, letra_padrao: &str, tamanho: f32) -> impl IntoElement {
    let cor = c.and_then(|c| crate::tema::cor(&c.color)).unwrap_or(gpui::hsla(0.07, 0.86, 0.59, 1.));
    div()
        .flex_none()
        .size(px(tamanho))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(cor)
        .text_size(px(12.5))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(gpui::rgb(0x12151d))
        .child(c.map(|c| c.short.clone()).unwrap_or_else(|| letra_padrao.to_string()))
}

/// O painel inteiro. `ao_*`: ações dos botões (a interface decide o que fazem).
#[allow(clippy::too_many_arguments)]
pub fn render(
    a: &AgentInfo,
    snap: &OfficeSnapshot,
    historia_longa: &[Activity],
    agora: i64,
    estado: &EstadoGaveta,
    avatares: &Avatares,
    escala_tela: f32,
    t: &Tema,
    acoes: AcoesGaveta,
    editor_personagem: Option<AnyElement>,
    caixa_mensagem: Option<AnyElement>,
) -> AnyElement {
    // o lápis só para o principal real, presente
    let editavel = a.kind == nucleo::tipos::AgentKind::Main && a.status != AgentStatus::Offline && !a.id.starts_with("demo:");
    let AcoesGaveta { fechar: ao_fechar, detalhes: ao_detalhes, mais: ao_mais, terminal: ao_terminal, demitir: ao_demitir, renomear: ao_renomear, personagem: ao_personagem } = acoes;
    // Demitir: só agentes principais do Claude Code (vivos ou parados)
    let demissivel = a.kind == nucleo::tipos::AgentKind::Main && (a.guardado || (a.provider != Some(nucleo::tipos::Provider::Codex) && !a.id.starts_with("demo:")));
    let trabalhando = !a.guardado && a.status != AgentStatus::Offline;
    let confirmando = estado.confirmar_demitir.is_some_and(|ate| std::time::Instant::now() < ate);
    let rotulo_demitir = if confirmando { if trabalhando { tr!("Encerrar e demitir?") } else { tr!("Demitir mesmo?") } } else { tr!("Demitir") };
    let conta = snap.accounts.iter().find(|c| c.id == a.account);
    let sala = snap.rooms.iter().find(|r| r.id == a.room_id);
    let fora_da_pasta = a.cwd.as_deref().filter(|c| nucleo::modelo::salas::normalize_cwd(c) != a.room_id).map(|c| {
        let casa = snap.meta.casa.clone().or_else(|| std::env::var("HOME").ok());
        modelo::caminho_curto(c, casa.as_deref())
    });
    let espera = modelo::shell_wait_in(a, &snap.agents, agora);
    let status = if espera.is_some() { AgentStatus::Shell } else { a.status };
    let cor_ponto = match modelo::estado_da_linha(a, status, agora).tipo {
        TipoEstado::Trabalhando => t.st_trabalhando,
        TipoEstado::Precisa => t.st_esperando,
        TipoEstado::Shell => t.st_shell,
        TipoEstado::Pronto => t.st_pronto,
        _ => t.st_offline,
    };
    let escala = (4.0 * escala_tela).round() as u32;

    // o boneco grande e o nome: o jogador de corpo inteiro na jogada do estado (animado pela `Principal`) ou o busto
    // da pessoa
    let boneco = if avatares.jogadores() {
        div()
            .id("gaveta-jogador")
            .debug_selector(|| "gaveta-jogador".into())
            .flex_none()
            .mt(px(10.))
            .w(px(76.))
            .h(px(106.))
            .rounded(px(10.))
            .overflow_hidden()
            .flex()
            .items_end()
            .justify_center()
            .pb(px(2.))
            .bg(t.el_fundo)
            .child(img(avatares.corpo(a, status, (3.0 * escala_tela).round() as u32, crate::avatar::relogio_ms())).flex_none().w(px(72.)).h(px(102.)))
    } else {
        div()
            .id("gaveta-avatar")
            .debug_selector(|| "gaveta-avatar".into())
            .flex_none()
            .mt(px(26.))
            .size(px(76.))
            .rounded(px(10.))
            .overflow_hidden()
            .flex()
            .items_end()
            .justify_center()
            .bg(t.el_fundo)
            .child(img(avatares.de(a, escala)).flex_none().size(px(80.)))
    };
    let heroi = div()
        .flex()
        .gap(px(14.))
        .child(boneco)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .relative()
                        .pr(px(96.))
                        .child(
                            div()
                                .id("gaveta-nome")
                                .text_size(px(21.))
                                .font_weight(FontWeight(750.))
                                .line_height(px(24.))
                                .text_color(t.texto)
                                // clique duplo no nome: renomear a conversa
                                .on_click(move |e, w, cx| {
                                    if e.click_count() >= 2 {
                                        let p = e.position();
                                        ao_renomear(f32::from(p.x) - 40., f32::from(p.y) + 16., w, cx);
                                    }
                                })
                                .child(a.name.clone()),
                        )
                        .when(demissivel, |d| {
                            d.child(
                                div()
                                    .id("gaveta-demitir")
                                    .absolute()
                                    .top(px(2.))
                                    .right_0()
                                    .h(px(28.))
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .rounded(px(6.))
                                    .bg(t.el_fundo)
                                    .when(!estado.demitindo, |d| d.hover(|d| d.bg(t.el_hover)).on_click(move |_, w, cx| ao_demitir(w, cx)))
                                    .when(estado.demitindo, |d| d.opacity(0.6))
                                    .when(confirmando, |d| d.text_color(t.erro))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(rotulo_demitir),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .mt(px(8.))
                                .when(editavel, |d| d.child(
                                    div()
                                        .id("gaveta-lapis")
                                        .size(px(20.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(4.))
                                        .hover(|d| d.bg(t.hover))
                                        .on_click(move |_, w, cx| ao_personagem(w, cx))
                                        .child(svg().path("icons/pencil.svg").size(px(14.)).text_color(t.fraco)),
                                ))
                                .child(div().text_size(px(12.)).text_color(t.apagado).child(modelo::role_label(a))),
                        )
                        .children(estado.erro_demitir.clone().map(|e| div().mt(px(6.)).text_size(px(12.)).text_color(t.erro).child(trf!("Não deu: {e}", e)))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .mt(px(5.))
                        .text_size(px(12.5))
                        .child(chip_da_conta(conta, "?", 20.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(conta.map(|c| c.name.clone()).unwrap_or_else(|| a.account.clone())))
                        .children(conta.and_then(|c| c.email.clone()).map(|e| div().min_w_0().truncate().text_color(t.apagado).child(e))),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .mt(px(5.))
                        .text_size(px(12.5))
                        .child(div().text_color(t.apagado).child(tr!("Projeto")))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.destaque).child(sala.map(|s| s.name.clone()).unwrap_or_default())),
                )
                // levada para outra sala: a pasta onde ela roda (e é retomada) continua a de onde começou
                .when_some(fora_da_pasta, |d, pasta| {
                    d.child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .mt(px(5.))
                            .text_size(px(12.5))
                            .child(div().flex_none().text_color(t.apagado).child("Pasta"))
                            .child(div().min_w_0().truncate().font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.)).text_color(t.texto).child(pasta)),
                    )
                }),
        );

    let linha_estado = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(14.))
        .child(div().size(px(7.)).rounded_full().bg(cor_ponto))
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(modelo::status_label(status)))
        .child(div().text_size(px(12.)).text_color(t.apagado).child(tempo_relativo(a.status_since, agora)));

    let botao_terminal = div()
        .id("gaveta-terminal")
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(12.))
        .h(px(32.))
        .px(px(10.))
        .rounded(px(6.))
        .bg(t.el_fundo)
        .hover(|d| d.bg(t.el_hover))
        .on_click(move |_, w, cx| ao_terminal(w, cx))
        .child(svg().path("icons/square-terminal.svg").size(px(18.)).text_color(t.texto))
        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(t.texto).child(tr!("Abrir terminal")))
        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(t.texto).child(if a.status == AgentStatus::Offline { tr!("parado") } else { tr!("ao vivo") }))
        .child(div().flex_1())
        .child(div().px(px(5.)).rounded(px(4.)).border_1().border_color(t.linha).text_size(px(10.5)).text_color(t.apagado).child("T"));

    // agora
    let agora_sec = a.activity.as_ref().map(|x| {
        let detalhe = x.detail.clone().filter(|d| !d.trim().is_empty());
        secao(t, tr!("Agora"), None)
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(30.))
                            .mt(px(3.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .bg(t.el_fundo)
                            .border_1()
                            .border_color(t.linha)
                            .text_size(px(15.))
                            .children(crate::icone_emoji::icone(&x.icon, 16., t.texto, t)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(x.text.clone()))
                            .child(div().text_size(px(11.5)).text_color(t.apagado).child(tempo_relativo(x.at, agora))),
                    ),
            )
            .when_some(detalhe, |d, det| {
                d.child(
                    div()
                        .id("gaveta-detalhes")
                        .text_size(px(11.5))
                        .text_color(t.destaque)
                        .on_click(move |_, w, cx| ao_detalhes(w, cx))
                        .child(if estado.detalhes_abertos { tr!("▾ Detalhes") } else { tr!("▸ Detalhes") }),
                )
                .when(estado.detalhes_abertos, |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(7.))
                            .bg(if t.escuro { gpui::rgba(0x00000047).into() } else { t.tinta(0.05) })
                            .border_1()
                            .border_color(t.linha)
                            .font_family(SharedString::from(t.fontes.editor.clone()))
                            .text_size(px(11.5))
                            .text_color(gpui::rgb(0xcfd7e8))
                            .child(det),
                    )
                })
            })
    });

    // subagentes
    let subs: Vec<&AgentInfo> = snap.agents.iter().filter(|s| s.parent_id.as_deref() == Some(a.id.as_str())).collect();
    let subs_sec = (!subs.is_empty()).then(|| {
        secao(t, tr!("Subagentes"), Some(subs.len().to_string())).children(subs.iter().map(|s| {
            let est = modelo::estado_da_linha(s, s.status, agora);
            let cor = match est.tipo {
                TipoEstado::Trabalhando => t.st_trabalhando,
                TipoEstado::Precisa => t.st_esperando,
                TipoEstado::Shell => t.st_shell,
                TipoEstado::Pronto => t.st_pronto,
                _ => t.st_offline,
            };
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .mx(px(-6.))
                .h(px(48.))
                .px(px(8.))
                .rounded(px(6.))
                .child(
                    div()
                        .flex_none()
                        .size(px(30.))
                        .rounded(px(6.))
                        .overflow_hidden()
                        .flex()
                        .items_end()
                        .justify_center()
                        .bg(t.el_fundo)
                        .child(img(avatares.de(s, (2.0 * escala_tela).round() as u32)).flex_none().size(px(40.))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .min_w_0()
                                .child(div().min_w_0().truncate().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(s.name.clone()))
                                .child(chip_da_conta(conta, "?", 17.))
                                .child(div().flex_none().max_w(px(70.)).truncate().text_size(px(12.)).text_color(t.apagado).child(modelo::role_label(s))),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .min_w_0()
                                .child(div().flex_none().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(cor).child(est.texto))
                                .children(s.activity.as_ref().map(|x| crate::icone_emoji::com_texto(&x.icon, x.text.clone(), 12., t.apagado, t))),
                        ),
                )
                .child(div().size(px(7.)).rounded_full().bg(cor))
        }))
    });

    // linha do tempo: do mais recente para o mais antigo
    // a linha do tempo longa do núcleo; sem ela, as atividades recentes do agente
    let mut historia: Vec<&Activity> = if historia_longa.is_empty() { a.recent.iter().collect() } else { historia_longa.iter().collect() };
    historia.sort_by_key(|x| std::cmp::Reverse(x.at));
    let total = historia.len();
    let mostradas = estado.linhas_do_tempo.min(total);
    let linha_tl = |x: &Activity, primeira: bool, cor_sep: Hsla| {
        div()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(24.))
            .when(!primeira, |d| d.border_t_1().border_color(cor_sep))
            .child(div().flex().flex_none().w(px(18.)).items_center().text_size(px(12.)).children(crate::icone_emoji::icone(&x.icon, 13., t.apagado, t)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(if x.error { t.erro } else { t.texto }).child(x.text.clone()))
            .child(div().flex_none().text_size(px(11.)).text_color(t.fraco).child(tempo_relativo(x.at, agora)))
    };
    let sep = gpui::hsla(0.61, 0.33, 0.73, 0.06);
    let tl_sec = (total > 0).then(|| {
        secao(t, tr!("Linha do tempo"), Some(total.to_string()))
            .child(div().flex().flex_col().children(historia.iter().take(mostradas).enumerate().map(|(i, x)| linha_tl(x, i == 0, sep))))
            .when(mostradas < total, |d| {
                d.child(
                    div()
                        .id("gaveta-mais")
                        .self_start()
                        .mt(px(4.))
                        .h(px(28.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(t.el_fundo)
                        .hover(|d| d.bg(t.el_hover))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .on_click(move |_, w, cx| ao_mais(w, cx))
                        .child(trf!("Mostrar mais {n}", n = (total - mostradas).min(PASSO_LINHA_DO_TEMPO))),
                )
            })
    });

    // números
    let st = &a.stats;
    let numeros = secao(t, tr!("Estatísticas"), None).child(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(px(12.5))
            .children(
                [
                    (tr!("Ferramentas usadas"), st.tool_calls.to_string()),
                    (tr!("Tokens de entrada"), formatar_tokens(st.tokens_in)),
                    (tr!("Tokens de saída"), formatar_tokens(st.tokens_out)),
                    (tr!("Custo estimado"), st.cost_usd.map(|c| trf!("US$ {valor}", valor = format!("{c:.2}"))).unwrap_or_else(|| "—".into())),
                    (tr!("Linhas"), format!("+{} −{}", st.lines_added.unwrap_or(0), st.lines_removed.unwrap_or(0))),
                    (tr!("Subagentes disparados"), st.subagents.to_string()),
                    (tr!("Modelo"), a.model.clone().unwrap_or_else(|| "—".into())),
                    (tr!("Permissões"), a.permission_mode.clone().unwrap_or_else(|| tr!("padrão").into())),
                ]
                .into_iter()
                .map(|(k, v)| div().flex().justify_between().child(div().text_color(t.apagado).child(k)).child(div().text_color(t.texto).child(v))),
            ),
    );

    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(LARGURA))
        .h_full()
        .border_l_1()
        .border_color(t.linha)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(36.))
                .pl(px(14.))
                .pr(px(4.))
                .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(tr!("Agente")))
                .child(
                    div()
                        .id("gaveta-fechar")
                        .size(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .hover(|d| d.bg(t.hover))
                        .on_click(move |_, w, cx| ao_fechar(w, cx))
                        .child(svg().path("icons/x.svg").size(px(16.)).text_color(t.fraco)),
                ),
        )
        .child(
            div()
                .id("gaveta-corpo")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pt(px(16.))
                .px(px(16.))
                .pb(px(20.))
                .child(heroi)
                .children(editor_personagem)
                .child(linha_estado)
                .child(botao_terminal)
                .children(agora_sec)
                .children(caixa_mensagem.map(|c| secao(t, tr!("Mandar mensagem"), None).child(c)))
                .children(subs_sec)
                .children(tl_sec)
                .child(numeros),
        )
        .into_any_element()
}

pub fn formatar_tokens(n: u64) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    if n < 1_000_000 {
        return trf!("{n} mil", n = traducao::decimal(format!("{:.1}", n as f64 / 1_000.0)));
    }
    trf!("{n} mi", n = traducao::decimal(format!("{:.1}", n as f64 / 1_000_000.0)))
}

/// O "Nova sessão" do painel do projeto: a bolinha e o nome da IA escolhida (o Claude Code, por padrão) e, com outras
/// IAs prontas, a setinha que abre o menu para trocar a escolhida (sem abrir sessão).
fn botao_nova_sessao(
    t: &Tema,
    escolhida: Option<ponte_ias::Ia>,
    ha_outras_ias: bool,
    ao_nova: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    ao_escolher_ia: impl Fn((f32, f32), &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let (nome, cor) = match escolhida {
        Some(ia) => (ia.nome().to_string(), crate::tema::cor(ponte_ias::sessao::cor(ia)).unwrap_or(t.foco)),
        None => ("Claude".to_string(), crate::outras_ias::cor_do_claude()),
    };
    let dica = match escolhida {
        Some(ia) => trf!("O programa do {ia} no terminal, na pasta do projeto (no lugar do Claude Code)", ia = ia.nome()),
        None => tr!("O Claude Code numa sessão nova na pasta do projeto").to_string(),
    };
    div()
        .flex()
        .h(px(28.))
        .rounded(px(6.))
        .bg(t.el_fundo)
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .child(
            div()
                .id("sala-nova")
                .debug_selector(|| "sala-nova".to_string())
                .h_full()
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(6.))
                .when(ha_outras_ias, |d| d.rounded_r(px(0.)))
                .hover(|d| d.bg(t.el_hover))
                .tooltip(crate::dica::dica(dica))
                .on_click(move |_, w, cx| ao_nova(w, cx))
                .when(ha_outras_ias, |d| d.child(div().flex_none().size(px(8.)).rounded_full().bg(cor)))
                .child(tr!("Nova sessão"))
                .when(ha_outras_ias, |d| d.child(div().max_w(px(80.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(t.apagado).child(nome))),
        )
        .when(ha_outras_ias, |d| {
            d.child(div().w(px(1.)).my(px(6.)).bg(t.linha)).child(
                div()
                    .id("sala-nova-escolher")
                    .debug_selector(|| "sala-nova-escolher".to_string())
                    .h_full()
                    .w(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_r(px(6.))
                    .hover(|d| d.bg(t.el_hover))
                    .tooltip(crate::dica::dica(tr!("Trocar a IA da nova sessão")))
                    .on_click(move |e, w, cx| {
                        let p = e.position();
                        ao_escolher_ia((f32::from(p.x) - 120., f32::from(p.y) + 14.), w, cx)
                    })
                    .child(svg().path("icons/chevron-down.svg").size(px(12.)).text_color(t.fraco)),
            )
        })
}

/// O painel da sala (clique no nome da sala): cor, nome, pasta, conta, "Continuar conversa", "Nova sessão", os agentes
/// e a atividade recente. O "Nova sessão" abre com a IA `escolhida` (`None`: o Claude Code); com outras IAs prontas
/// (`ha_outras_ias`), a setinha ao lado dele só troca a escolhida (`ao_escolher_ia`, com a posição do menu).
#[allow(clippy::too_many_arguments)]
pub fn render_sala(
    sala: &nucleo::tipos::RoomInfo,
    snap: &OfficeSnapshot,
    agora: i64,
    avatares: &Avatares,
    escala_tela: f32,
    t: &Tema,
    erro: Option<String>,
    ao_fechar: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    ao_continuar: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    ao_nova: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    ao_historico: impl Fn((f32, f32), &mut gpui::Window, &mut gpui::App) + 'static,
    escolhida: Option<ponte_ias::Ia>,
    ha_outras_ias: bool,
    ao_escolher_ia: impl Fn((f32, f32), &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let casa = snap.meta.casa.clone().or_else(|| Some(nucleo::caminhos::casa()));
    let agentes: Vec<&AgentInfo> = snap.agents.iter().filter(|a| a.room_id == sala.id).collect();
    let conta = sala.account.as_ref().and_then(|id| snap.accounts.iter().find(|c| &c.id == id)).or(snap.accounts.first());
    let botao = |id: &'static str, rotulo: &'static str| {
        div().id(id).debug_selector(move || id.to_string()).h(px(28.)).px(px(10.)).flex().items_center().rounded(px(6.)).bg(t.el_fundo).hover(|d| d.bg(t.el_hover)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(rotulo)
    };
    let mut recentes: Vec<(&AgentInfo, &Activity)> = agentes.iter().flat_map(|a| a.recent.iter().map(move |x| (*a, x))).collect();
    recentes.sort_by_key(|(_, x)| std::cmp::Reverse(x.at));
    let topo = div()
        .flex()
        .gap(px(12.))
        .child(div().flex_none().size(px(44.)).rounded(px(8.)).bg(crate::principal::cor_da_sala(sala.seed)))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().text_size(px(21.)).font_weight(FontWeight(750.)).child(sala.name.clone()))
                        .child(svg().path("icons/pencil.svg").size(px(14.)).text_color(t.fraco)),
                )
                .child(div().font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.)).text_color(t.apagado).child(crate::modelo::caminho_curto(&sala.path, casa.as_deref()))),
        );
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(LARGURA))
        .h_full()
        .border_l_1()
        .border_color(t.linha)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(36.))
                .pl(px(14.))
                .pr(px(4.))
                .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(tr!("Projeto")))
                .child(
                    div()
                        .id("sala-fechar")
                        .size(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .hover(|d| d.bg(t.hover))
                        .on_click(move |_, w, cx| ao_fechar(w, cx))
                        .child(svg().path("icons/x.svg").size(px(16.)).text_color(t.fraco)),
                ),
        )
        .child(
            div()
                .id("sala-corpo")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pt(px(16.))
                .px(px(16.))
                .pb(px(20.))
                .child(topo)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .mt(px(14.))
                        .text_size(px(12.))
                        .text_color(t.apagado)
                        .child(chip_da_conta(conta, "?", 17.))
                        .child(conta.map(|c| format!("{}{}", c.name, c.email.as_ref().map(|e| format!(" · {e}")).unwrap_or_default())).unwrap_or_default()),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .mt(px(10.))
                        // "Continuar" curto: o painel é estreito e o "Nova sessão" mostra o nome da IA escolhida
                        .child(botao("sala-continuar", tr!("Continuar")).tooltip(crate::dica::dica(tr!("Continuar a última conversa desta pasta"))).on_click(move |_, w, cx| ao_continuar(w, cx)))
                        .child(botao_nova_sessao(t, escolhida, ha_outras_ias, ao_nova, ao_escolher_ia))
                        // o histórico de conversas da pasta (o relógio da extensão do VS Code): retomar uma fechada
                        .child(
                            div()
                                .id("sala-historico")
                                .debug_selector(|| "sala-historico".to_string())
                                .size(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .bg(t.el_fundo)
                                .hover(|d| d.bg(t.el_hover))
                                .tooltip(crate::dica::dica(tr!("Conversas desta pasta (retomar uma fechada)")))
                                .on_click(move |e, w, cx| {
                                    let p = e.position();
                                    ao_historico((f32::from(p.x) - 380., f32::from(p.y) + 16.), w, cx)
                                })
                                .child(svg().path("icons/rotate-ccw-clock.svg").size(px(15.)).text_color(t.texto)),
                        ),
                )
                .children(erro.map(|e| div().mt(px(8.)).text_size(px(12.)).text_color(t.erro).child(e)))
                .child(secao(t, tr!("Agentes"), Some(agentes.len().to_string())).children(agentes.iter().map(|a| {
                    let est = modelo::estado_da_linha(a, a.status, agora);
                    let cor = match est.tipo {
                        TipoEstado::Trabalhando => t.st_trabalhando,
                        TipoEstado::Precisa => t.st_esperando,
                        TipoEstado::Shell => t.st_shell,
                        TipoEstado::Pronto => t.st_pronto,
                        _ => t.st_offline,
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(44.))
                        .child(
                            div()
                                .flex_none()
                                .size(px(30.))
                                .rounded(px(6.))
                                .overflow_hidden()
                                .flex()
                                .items_end()
                                .justify_center()
                                .bg(t.el_fundo)
                                .child(img(avatares.de(a, (2.0 * escala_tela).round() as u32)).flex_none().size(px(40.))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(div().min_w_0().truncate().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(a.name.clone()))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .min_w_0()
                                        .child(div().flex_none().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(cor).child(est.texto))
                                        .children(a.activity.as_ref().map(|x| crate::icone_emoji::com_texto(&x.icon, x.text.clone(), 12., t.apagado, t))),
                                ),
                        )
                })))
                .when(!recentes.is_empty(), |d| {
                    d.child(secao(t, tr!("Atividade recente"), None).children(recentes.iter().take(12).map(|(a, x)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .h(px(24.))
                            .child(div().flex().flex_none().w(px(18.)).items_center().children(crate::icone_emoji::icone(&x.icon, 13., t.apagado, t)))
                            .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).child(format!("{}: {}", a.name, x.text)))
                            .child(div().flex_none().text_size(px(11.)).text_color(t.fraco).child(tempo_relativo(x.at, agora)))
                    })))
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tempo_relativo_como_no_app_atual() {
        assert_eq!(tempo_relativo(0, 3_000), "agora");
        assert_eq!(tempo_relativo(0, 9_000), "há 9 s");
        assert_eq!(tempo_relativo(0, 34 * 60_000), "há 34 min");
        assert_eq!(tempo_relativo(0, 5 * 3_600_000), "há 5 h");
        assert_eq!(tempo_relativo(0, 2 * 86_400_000), "há 2 d");
    }
}
