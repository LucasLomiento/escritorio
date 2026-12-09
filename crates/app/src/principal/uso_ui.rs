//! Os cartões de uso por conta na barra de cima (port de `client/src/ui/usage.ts`): a sessão de 5 horas e a semana,
//! com o reinício e a idade dos números. Ligados nas Configurações ("Mostrar uso das contas").

use super::*;
use nucleo::tipos::{AccountInfo, UsageStatus, UsageWindow};

const DIA: i64 = 86_400_000;

/// A janela pronta para mostrar: a porcentagem (None = renovada depois da leitura) e o reinício (o ícone de girar vai
/// na frente, no desenho).
struct Janela {
    pct: Option<f64>,
    reinicio: String,
}

fn duracao(ms: i64) -> String {
    let v = ms.max(0);
    if v < 60_000 {
        return format!("{} s", v / 1000);
    }
    if v < 3_600_000 {
        return format!("{} min", v / 60_000);
    }
    if v < DIA {
        let (h, m) = (v / 3_600_000, (v % 3_600_000) / 60_000);
        return if m > 0 { format!("{h} h {m} min") } else { format!("{h} h") };
    }
    let (d, h) = (v / DIA, (v % DIA) / 3_600_000);
    if h > 0 { format!("{d} d {h} h") } else { format!("{d} d") }
}

fn janela(w: Option<&UsageWindow>, buscado: i64, agora: i64, periodo: i64) -> Option<Janela> {
    let w = w?;
    let renovada = match w.resets_at {
        Some(r) => r <= agora,
        None => agora - buscado >= periodo,
    };
    if renovada {
        return Some(Janela { pct: None, reinicio: tr!("renovada").into() });
    }
    let pct = w.utilization.clamp(0., 100.).round();
    let reinicio = match w.resets_at {
        None => String::new(),
        Some(r) if r - agora < DIA => {
            let d = r - agora;
            if d < 60_000 { tr!("em menos de 1 min").to_string() } else { trf!("em {tempo}", tempo = duracao(d)) }
        }
        Some(r) => {
            use chrono::{Datelike, TimeZone};
            let (Some(x), Some(h)) = (chrono::Local.timestamp_millis_opt(r).single(), chrono::Local.timestamp_millis_opt(agora).single()) else { return Some(Janela { pct: Some(pct), reinicio: String::new() }) };
            let hora = x.format("%H:%M");
            let semana = ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."];
            if (x.date_naive() - h.date_naive()).num_days() == 1 {
                trf!("amanhã, {hora}", hora)
            } else if traducao::ingles() {
                format!("{}, {hora}", traducao::dia_da_semana(x.weekday().num_days_from_sunday(), true))
            } else {
                format!("{}, {hora}", semana[x.weekday().num_days_from_monday() as usize])
            }
        }
    };
    Some(Janela { pct: Some(pct), reinicio })
}

fn ha(at: i64, agora: i64) -> String {
    let d = agora - at;
    if d < 5_000 {
        tr!("agora").into()
    } else if d < 60_000 {
        trf!("há {n} s", n = d / 1000)
    } else if d < 3_600_000 {
        trf!("há {n} min", n = d / 60_000)
    } else if d < DIA {
        trf!("há {n} h", n = d / 3_600_000)
    } else {
        trf!("há {n} d", n = d / DIA)
    }
}

/// Quanto cabe de cada cartão de conta na barra de cima (o nome e a pasta da conta ficam na dica).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cartao {
    /// as barras e o reinício ("em …")
    Cheio,
    /// as barras
    Compacto,
    /// só as porcentagens
    Mini,
}

/// Pelo espaço que sobra na barra de cima para cada conta (a janela menos o título, os contadores e os botões).
pub(super) fn tamanho_do_cartao(largura: f32, contas: usize) -> Cartao {
    let por_conta = (largura - 780.).max(0.) / contas.max(1) as f32;
    if por_conta >= 320. {
        Cartao::Cheio
    } else if por_conta >= 200. {
        Cartao::Compacto
    } else {
        Cartao::Mini
    }
}

impl Principal {
    /// Os cartões das contas (só com a opção ligada). A janela estreita encolhe os cartões em vez de deixar eles por
    /// cima dos botões: primeiro sai o reinício ("em …"), depois as barras (ficam as porcentagens).
    pub(super) fn cartoes_de_uso(&self, contas: &[AccountInfo], largura: f32, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::preferencias::Preferencias::global(cx).mostrar_uso || contas.is_empty() {
            return None;
        }
        let tamanho = tamanho_do_cartao(largura, contas.len());
        let agora = crate::escritorio::agora_ms();
        let nivel = |p: f64| if p >= 80. { t.erro } else if p >= 50. { t.aviso } else { t.sucesso };
        // cada linha com a altura da letra: as duas cabem na barra de cima, centradas, sem encostar nas bordas
        let linha = |apagado: bool| div().flex().items_center().h(px(13.)).text_size(px(10.5)).line_height(px(13.)).when(apagado, |d| d.opacity(0.55));
        let medidor = |rotulo: &'static str, j: Option<Janela>, apagado: bool| {
            let (pct, reinicio) = match &j {
                Some(j) => (j.pct, j.reinicio.clone()),
                None => (None, String::new()),
            };
            let cor = pct.map(nivel).unwrap_or(t.apagado);
            linha(apagado)
                .gap(px(8.))
                .child(div().w(px(42.)).flex_none().text_color(t.apagado).child(rotulo))
                // a barra em pedaços (como o app original), com a parte usada na cor do nível
                .child(div().flex_1().h(px(5.)).flex().gap(px(1.)).children((0..20).map(|i| {
                    let cheio = pct.is_some_and(|p| (i as f64) < (p / 5.).floor().max(if p > 0. { 1. } else { 0. }));
                    div().flex_1().h_full().rounded(px(1.)).bg(if cheio { cor } else { t.tinta(0.1) })
                })))
                .child(div().w(px(32.)).flex_none().flex().justify_end().font_weight(FontWeight::SEMIBOLD).text_color(if pct.is_some() { cor } else { t.apagado }).child(pct.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into())))
                // o reinício com o ícone de girar (o "↻" em texto saía torto nesse tamanho)
                .when(tamanho == Cartao::Cheio, |d| {
                    d.child(
                        div()
                            .w(px(86.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .text_color(t.apagado)
                            .when(!reinicio.is_empty(), |d| d.child(icone("rotate-cw").flex_none().size(px(9.)).text_color(t.apagado)))
                            .child(div().min_w_0().truncate().child(reinicio)),
                    )
                })
        };
        // só as porcentagens (a janela estreita)
        let mini = |rotulo: &'static str, j: Option<Janela>, apagado: bool| {
            let pct = j.and_then(|j| j.pct);
            linha(apagado)
                .gap(px(6.))
                .child(div().w(px(30.)).flex_none().text_color(t.apagado).child(rotulo))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(pct.map(nivel).unwrap_or(t.apagado)).child(pct.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into())))
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .children(contas.iter().map(|a| {
                    let u = a.usage.as_ref();
                    let com_janelas = u.is_some_and(|u| u.five_hour.is_some() || u.seven_day.is_some());
                    let antigo = com_janelas && a.usage_status != UsageStatus::Ok;
                    let cor = crate::tema::cor(&a.color).unwrap_or(t.apagado);
                    // o nome, a conta e a idade dos números na dica: o cartão fica só com o quadrado e as barras
                    let mut dica = a.name.clone();
                    if let Some(e) = &a.email {
                        dica.push_str(&format!(" · {e}"));
                    } else if !a.config_dir.is_empty() {
                        dica.push_str(&format!(" · {}", a.config_dir));
                    }
                    if let Some(u) = u.filter(|_| antigo) {
                        dica.push_str(&format!("\n{}", trf!("Atualizado {quando}", quando = ha(u.fetched_at, agora))));
                    }
                    div()
                        .id(SharedString::from(format!("uso:{}", a.id)))
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .map(|d| match tamanho {
                            Cartao::Cheio => d.w(px(310.)).flex_shrink(1.).min_w(px(220.)),
                            Cartao::Compacto => d.w(px(200.)).flex_shrink(1.).min_w(px(160.)),
                            Cartao::Mini => d.flex_none(),
                        })
                        .px(px(8.))
                        .rounded(px(6.))
                        .tooltip(crate::dica::dica(dica))
                        .child(div().flex_none().size(px(22.)).rounded(px(5.)).bg(cor).flex().items_center().justify_center().font_weight(FontWeight::BOLD).text_size(px(11.5)).text_color(gpui::rgb(0x111111)).child(a.short.clone()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap(px(3.))
                                .flex_1()
                                .min_w_0()
                                .when(com_janelas, |d| {
                                    let u = u.expect("com janelas");
                                    let (j5, j7) = (janela(u.five_hour.as_ref(), u.fetched_at, agora, 5 * 3_600_000), janela(u.seven_day.as_ref(), u.fetched_at, agora, 7 * DIA));
                                    if tamanho == Cartao::Mini {
                                        d.child(mini("5h", j5, antigo)).child(mini(tr!("Sem."), j7, antigo))
                                    } else {
                                        d.child(medidor("5h", j5, antigo)).child(medidor(tr!("Semana"), j7, antigo))
                                    }
                                })
                                .when(!com_janelas && tamanho != Cartao::Mini, |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .text_size(px(11.5))
                                            .text_color(t.apagado)
                                            .child(tr!("sem dados de uso"))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("uso-ativar:{}", a.id)))
                                                    .text_color(t.destaque)
                                                    .hover(|d| d.underline())
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.ajuda_aberta = true;
                                                        cx.notify();
                                                    }))
                                                    .child(tr!("Como ativar")),
                                            ),
                                    )
                                }),
                        )
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cartoes_encolhem_com_a_janela() {
        assert_eq!(tamanho_do_cartao(1920., 2), Cartao::Cheio);
        assert_eq!(tamanho_do_cartao(1280., 2), Cartao::Compacto);
        assert_eq!(tamanho_do_cartao(1024., 2), Cartao::Mini);
        assert_eq!(tamanho_do_cartao(1280., 1), Cartao::Cheio);
    }
}
