//! O aviso discreto da conversa nativa, como o da extensão do VS Code: "Tentando de novo (2/10) em 5 s…" quando o Claude
//! Code repete um pedido que a API recusou (`api_retry`), e "Limite de uso: libera às 14:00" quando o limite de uso
//! recusou (ou está perto: `rate_limit_event`). Quem guarda e apaga o aviso é o leitor da sessão
//! (`sessoes::nativo::avisos`): ele some quando o turno continua.

use super::CoresTerm;
use crate::tema::Tema;
use chrono::{Datelike, TimeZone};
use gpui::{div, px, svg, AnyElement, IntoElement, ParentElement, Styled};
use nucleo::tipos::{Ms, NativoAviso};

/// Uma tentativa cujo prazo passou há mais que isto não aparece mais (o turno já deve ter seguido ou acabado).
const TENTATIVA_VELHA_MS: Ms = 120_000;

/// O texto do aviso e o detalhe (o erro da API, a janela do limite), em `agora`. `None`: nada a mostrar.
pub fn texto(a: &NativoAviso, agora: Ms) -> Option<(String, Option<String>)> {
    match a {
        NativoAviso::Tentativa { tentativa, maximo, ate, erro } => {
            if ate.is_some_and(|t| agora - t > TENTATIVA_VELHA_MS) {
                return None;
            }
            let s = ate.map(|t| ((t - agora).max(0) + 999) / 1000).unwrap_or(0);
            let n = *tentativa;
            let t = match (maximo, s) {
                (Some(max), 0) => trf!("Tentando de novo ({n}/{max})…", n, max),
                (Some(max), s) => trf!("Tentando de novo ({n}/{max}) em {s} s…", n, max, s),
                (None, 0) => trf!("Tentando de novo (tentativa {n})…", n),
                (None, s) => trf!("Tentando de novo (tentativa {n}) em {s} s…", n, s),
            };
            Some((t, erro.clone()))
        }
        NativoAviso::Limite { bloqueado, libera, janela, uso } => {
            let quando = libera.and_then(|l| quando_libera(l, agora));
            let pct = uso.map(|u| (u * 100.).round().clamp(0., 100.) as u32);
            let t = match (bloqueado, quando, pct) {
                (true, Some(q), _) => format!("{}: {q}", tr!("Limite de uso")),
                (true, None, _) => tr!("Limite de uso atingido").to_string(),
                (false, q, Some(pct)) => {
                    let base = trf!("Perto do limite de uso ({pct}%)", pct);
                    q.map(|q| format!("{base}: {q}")).unwrap_or(base)
                }
                (false, q, None) => {
                    let base = tr!("Perto do limite de uso").to_string();
                    q.map(|q| format!("{base}: {q}")).unwrap_or(base)
                }
            };
            Some((t, janela.as_deref().map(nome_da_janela)))
        }
    }
}

/// "libera às 14:00" (hoje) ou "libera em 09/12 às 14:00", na hora daqui; `None` se a hora não vale.
fn quando_libera(libera: Ms, agora: Ms) -> Option<String> {
    let l = chrono::Local.timestamp_millis_opt(libera).single()?;
    let hoje = chrono::Local.timestamp_millis_opt(agora).single()?;
    let hora = l.format("%H:%M").to_string();
    if l.date_naive() == hoje.date_naive() {
        Some(trf!("libera às {hora}", hora))
    } else {
        let dia = traducao::dia_mes(l.day(), l.month());
        Some(trf!("libera em {dia} às {hora}", dia, hora))
    }
}

/// O nome da janela do limite (`rateLimitType`); uma que esta versão não conhece fica como veio.
fn nome_da_janela(j: &str) -> String {
    match j {
        "five_hour" => tr!("limite de 5 horas").to_string(),
        "seven_day" => tr!("limite semanal").to_string(),
        "seven_day_opus" => tr!("limite semanal do Opus").to_string(),
        "seven_day_sonnet" => tr!("limite semanal do Sonnet").to_string(),
        "overage" => tr!("uso extra").to_string(),
        outro => outro.to_string(),
    }
}

/// A linha do aviso, em cima da caixa (fraca; a do limite que recusou, na cor de "esperando").
pub fn el(a: Option<&NativoAviso>, t: &Tema, c: &CoresTerm) -> Option<AnyElement> {
    let a = a?;
    let (texto, detalhe) = texto(a, crate::escritorio::agora_ms())?;
    let (glifo, cor) = match a {
        NativoAviso::Tentativa { .. } => ("rotate-cw", c.dim),
        NativoAviso::Limite { bloqueado: true, .. } => ("pause", t.st_esperando),
        NativoAviso::Limite { .. } => ("gauge", c.dim),
    };
    Some(
        div()
            .px(px(16.))
            .pt(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.5))
            .text_color(cor)
            .child(svg().path(format!("icons/{glifo}.svg")).flex_none().size(px(13.)).text_color(cor))
            .child(div().min_w_0().truncate().child(texto))
            .children(detalhe.map(|d| div().flex_none().max_w(px(260.)).truncate().text_color(c.dim).child(d)))
            .into_any_element(),
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ms(h: u32, m: u32, dia: u32) -> Ms {
        chrono::Local.with_ymd_and_hms(2026, 12, dia, h, m, 0).single().unwrap().timestamp_millis()
    }

    #[test]
    fn tentativa_com_a_contagem() {
        let agora = ms(10, 0, 8);
        let a = NativoAviso::Tentativa { tentativa: 2, maximo: Some(10), ate: Some(agora + 4_200), erro: Some("529 · overloaded_error".into()) };
        assert_eq!(texto(&a, agora), Some(("Tentando de novo (2/10) em 5 s…".into(), Some("529 · overloaded_error".into()))));
        // o prazo passou: sem a contagem
        assert_eq!(texto(&a, agora + 5_000).unwrap().0, "Tentando de novo (2/10)…");
        // sem o máximo
        let b = NativoAviso::Tentativa { tentativa: 3, maximo: None, ate: Some(agora + 1_000), erro: None };
        assert_eq!(texto(&b, agora), Some(("Tentando de novo (tentativa 3) em 1 s…".into(), None)));
        // velha demais: some
        assert_eq!(texto(&a, agora + 10 * 60_000), None);
    }

    #[test]
    fn limite_com_a_hora_que_libera() {
        let agora = ms(10, 0, 8);
        let a = NativoAviso::Limite { bloqueado: true, libera: Some(ms(14, 0, 8)), janela: Some("five_hour".into()), uso: Some(1.0) };
        assert_eq!(texto(&a, agora), Some(("Limite de uso: libera às 14:00".into(), Some("limite de 5 horas".into()))));
        // em outro dia, com a data
        let b = NativoAviso::Limite { bloqueado: true, libera: Some(ms(9, 30, 10)), janela: Some("seven_day".into()), uso: None };
        assert_eq!(texto(&b, agora), Some(("Limite de uso: libera em 10/12 às 09:30".into(), Some("limite semanal".into()))));
        // sem a hora
        let c = NativoAviso::Limite { bloqueado: true, libera: None, janela: None, uso: None };
        assert_eq!(texto(&c, agora), Some(("Limite de uso atingido".into(), None)));
        // perto do limite
        let d = NativoAviso::Limite { bloqueado: false, libera: Some(ms(14, 0, 8)), janela: Some("novo_tipo".into()), uso: Some(0.853) };
        assert_eq!(texto(&d, agora), Some(("Perto do limite de uso (85%): libera às 14:00".into(), Some("novo_tipo".into()))));
    }
}
