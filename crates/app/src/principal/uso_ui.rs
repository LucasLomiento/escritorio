//! Os cartões de uso por conta na barra de cima (port de `client/src/ui/usage.ts`): a sessão de 5 horas e a semana,
//! com o reinício e a idade dos números. Ligados nas Configurações ("Mostrar uso das contas").

use super::*;
use nucleo::tipos::{AccountInfo, UsageStatus, UsageWindow};

const DIA: i64 = 86_400_000;

/// A janela pronta para mostrar: a porcentagem (None = renovada depois da leitura) e o reinício.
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
        return Some(Janela { pct: None, reinicio: tr!("↻ renovada").into() });
    }
    let pct = w.utilization.clamp(0., 100.).round();
    let reinicio = match w.resets_at {
        None => String::new(),
        Some(r) if r - agora < DIA => {
            let d = r - agora;
            if d < 60_000 { tr!("↻ em menos de 1 min").to_string() } else { trf!("↻ em {tempo}", tempo = duracao(d)) }
        }
        Some(r) => {
            use chrono::{Datelike, TimeZone};
            let (Some(x), Some(h)) = (chrono::Local.timestamp_millis_opt(r).single(), chrono::Local.timestamp_millis_opt(agora).single()) else { return Some(Janela { pct: Some(pct), reinicio: String::new() }) };
            let hora = x.format("%H:%M");
            let semana = ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."];
            if (x.date_naive() - h.date_naive()).num_days() == 1 {
                trf!("↻ amanhã, {hora}", hora)
            } else if traducao::ingles() {
                format!("↻ {}, {hora}", traducao::dia_da_semana(x.weekday().num_days_from_sunday(), true))
            } else {
                format!("↻ {}, {hora}", semana[x.weekday().num_days_from_monday() as usize])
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

impl Principal {
    /// Os cartões das contas (só com a opção ligada).
    pub(super) fn cartoes_de_uso(&self, contas: &[AccountInfo], t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::preferencias::Preferencias::global(cx).mostrar_uso || contas.is_empty() {
            return None;
        }
        let agora = crate::escritorio::agora_ms();
        let nivel = |p: f64| if p >= 80. { t.erro } else if p >= 50. { t.aviso } else { t.sucesso };
        let medidor = |rotulo: &'static str, j: Option<Janela>, apagado: bool| {
            let (pct, reinicio) = match &j {
                Some(j) => (j.pct, j.reinicio.clone()),
                None => (None, String::new()),
            };
            let cor = pct.map(nivel).unwrap_or(t.apagado);
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(11.))
                .text_size(px(9.5))
                .line_height(px(11.))
                .when(apagado, |d| d.opacity(0.55))
                .child(div().w(px(36.)).flex_none().text_color(t.apagado).child(rotulo))
                // a barra em pedaços (como o app original), com a parte usada na cor do nível
                .child(div().flex_1().h(px(6.)).relative().child(div().absolute().inset_0().flex().gap(px(1.)).children((0..20).map(|i| {
                    let cheio = pct.is_some_and(|p| (i as f64) < (p / 5.).floor().max(if p > 0. { 1. } else { 0. }));
                    div().flex_1().h_full().bg(if cheio { cor } else { gpui::rgba(0xffffff1a).into() })
                }))))
                .child(div().w(px(32.)).flex_none().flex().justify_end().font_weight(FontWeight::SEMIBOLD).text_size(px(10.)).text_color(if pct.is_some() { cor } else { t.apagado }).child(pct.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into())))
                .child(div().w(px(78.)).flex_none().truncate().text_color(t.apagado).child(reinicio))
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
                    let sub = a.email.clone().unwrap_or_else(|| a.config_dir.clone());
                    div()
                        .id(SharedString::from(format!("uso:{}", a.id)))
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .w(px(310.))
                        .flex_shrink(1.)
                        .min_w(px(220.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .child(div().flex_none().size(px(24.)).rounded(px(5.)).bg(cor).flex().items_center().justify_center().font_weight(FontWeight::BOLD).text_size(px(12.)).text_color(gpui::rgb(0x111111)).child(a.short.clone()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap(px(6.))
                                        .min_w_0()
                                        .h(px(13.))
                                        .line_height(px(13.))
                                        .text_size(px(11.))
                                        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(a.name.clone()))
                                        .child(div().min_w_0().truncate().text_size(px(10.5)).text_color(t.fraco).child(sub))
                                        .when_some(u.filter(|_| antigo), |d, u| d.child(div().flex_none().ml_auto().text_size(px(10.)).text_color(t.aviso).child(ha(u.fetched_at, agora)))),
                                )
                                .when(com_janelas, |d| {
                                    let u = u.expect("com janelas");
                                    d.child(medidor("5h", janela(u.five_hour.as_ref(), u.fetched_at, agora, 5 * 3_600_000), antigo)).child(medidor(tr!("Semana"), janela(u.seven_day.as_ref(), u.fetched_at, agora, 7 * DIA), antigo))
                                })
                                .when(!com_janelas, |d| {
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
