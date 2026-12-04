//! O modelo do "Meu dia" (port de `client/src/ui/daystats-model.ts`): formatos, destaques, escalas e rótulos. O
//! desenho fica em `principal/meu_dia_ui.rs`; os números vêm do núcleo (`nucleo::estatisticas`).

use nucleo::estatisticas::{DayStats, StatusMs};

/// Os status com tempo, na ordem em que as barras empilham (o nome, traduzido com `traducao::traduzir` ao mostrar).
pub const STATUS: [(&str, &str); 4] = [("waiting", tm!("Esperando você")), ("working", tm!("Trabalhando")), ("idle", tm!("Ocioso")), ("shell", tm!("Esperando o shell"))];

pub fn ms_de(ms: &StatusMs, i: usize) -> f64 {
    match i {
        0 => ms.waiting,
        1 => ms.working,
        2 => ms.idle,
        _ => ms.shell,
    }
}

pub fn total_visivel(ms: &StatusMs, vis: &[bool; 4]) -> f64 {
    (0..4).filter(|i| vis[*i]).map(|i| ms_de(ms, i)).sum()
}

/// Tempo de agente: "12 s", "3 min", "2 h 10 min" (passa de 24 h sem virar dias).
pub fn tempo(ms: f64) -> String {
    let v = if ms.is_finite() { ms.max(0.) } else { 0. };
    if v < 60_000. {
        return format!("{} s", (v / 1_000.).floor());
    }
    if v < 3_600_000. {
        return format!("{} min", (v / 60_000.).floor());
    }
    let h = (v / 3_600_000.).floor();
    let m = ((v % 3_600_000.) / 60_000.).floor();
    if m > 0. { format!("{h} h {m} min") } else { format!("{h} h") }
}

/// "12.345" ("12,345" em inglês)
pub fn inteiro(n: f64) -> String {
    traducao::milhar(n.max(0.).round() as u64)
}

/// Até uma casa decimal, com separador de milhar: "1.446,4" ("1,446.4" em inglês).
fn uma_casa(v: f64) -> String {
    let r = (v * 10.).round() / 10.;
    let inteira = inteiro(r.trunc());
    let dec = ((r.fract() * 10.).round() as i64).abs();
    let virgula = if traducao::ingles() { '.' } else { ',' };
    if dec == 0 { inteira } else { format!("{inteira}{virgula}{dec}") }
}

/// Tokens compactos: "850", "12,3 k", "1,2 M".
pub fn tokens(n: f64) -> String {
    let v = n.max(0.);
    if v < 1_000. {
        inteiro(v)
    } else if v < 1_000_000. {
        format!("{} k", uma_casa(v / 1_000.))
    } else {
        format!("{} M", uma_casa(v / 1_000_000.))
    }
}

/// "US$ 1,23" ("$1.23" em inglês)
pub fn dolares(n: f64) -> String {
    let c = (n.max(0.) * 100.).round() as u64;
    if traducao::ingles() {
        return format!("${}.{:02}", inteiro((c / 100) as f64), c % 100);
    }
    format!("US$ {},{:02}", inteiro((c / 100) as f64), c % 100)
}

pub fn hora(t: i64) -> String {
    chrono::DateTime::from_timestamp_millis(t).map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default()
}


/// Os destaques do topo.
pub struct Destaques {
    pub esperando: String,
    pub maior: Option<String>,
    pub relogio: Option<String>,
    pub esperas: String,
    pub trabalhando: String,
    pub sessoes: String,
    pub subagentes: String,
    pub tokens: String,
    pub tokens_detalhe: String,
    pub custo: String,
    pub custo_dica: String,
    pub pedidos: String,
    pub atividade: String,
}

pub fn destaques(s: &DayStats) -> Destaques {
    let t = &s.totals;
    let c = &t.counts;
    Destaques {
        esperando: tempo(t.ms.waiting),
        maior: s.waits.first().map(|w| {
            let (tempo, agente, sala, hora) = (tempo(w.ms as f64), &w.agent_name, &w.room_name, hora(w.start));
            if w.ongoing { trf!("{tempo} · {agente} em {sala}, às {hora} (ainda esperando)", tempo, agente, sala, hora) } else { trf!("{tempo} · {agente} em {sala}, às {hora}", tempo, agente, sala, hora) }
        }),
        relogio: (s.wait_wall_ms > 0).then(|| trf!("Alguém esperou por você durante {tempo} do dia", tempo = tempo(s.wait_wall_ms as f64))),
        esperas: if t.waits > 0 {
            trn!(t.waits, "{qtd} espera", "{qtd} esperas", qtd = inteiro(t.waits as f64))
        } else if t.ms.waiting > 0. {
            tr!("só esperas de poucos segundos").into()
        } else {
            tr!("nenhuma espera").into()
        },
        trabalhando: tempo(t.ms.working),
        sessoes: inteiro(t.sessions as f64),
        subagentes: trn!(t.subagents, "{qtd} subagente", "{qtd} subagentes", qtd = inteiro(t.subagents as f64)),
        tokens: tokens(c.tokens_in + c.tokens_out),
        tokens_detalhe: trf!("{entrada} entrada · {saida} saída", entrada = tokens(c.tokens_in), saida = tokens(c.tokens_out)),
        custo: if c.cost_usd > 0. { dolares(c.cost_usd) } else { "—".into() },
        custo_dica: if c.cost_usd > 0. {
            tr!("Custo calculado pelo próprio Claude Code").into()
        } else if c.tokens_in + c.tokens_out > 0. {
            tr!("Os transcripts não trouxeram o custo").into()
        } else {
            tr!("Nenhum gasto registrado").into()
        },
        pedidos: inteiro(c.prompts),
        atividade: format!(
            "{} · {}",
            trn!(c.tool_calls as usize, "{qtd} ferramenta", "{qtd} ferramentas", qtd = inteiro(c.tool_calls)),
            trn!(c.tasks_done as usize, "{qtd} tarefa concluída", "{qtd} tarefas concluídas", qtd = inteiro(c.tasks_done))
        ),
    }
}

/// O dia não tem nada para mostrar?
pub fn dia_vazio(s: &DayStats) -> bool {
    s.totals.ms.total() == 0. && s.totals.counts.tokens_in == 0. && s.waits.is_empty()
}

const MINUTOS_REDONDOS: [f64; 19] = [5., 10., 15., 20., 30., 45., 60., 90., 120., 180., 240., 300., 360., 480., 600., 720., 960., 1200., 1440.];

/// Eixo vertical "redondo": o topo (ms) e as marcas (ms), de baixo para cima, sem o zero.
pub fn eixo(valor: f64) -> (f64, Vec<f64>) {
    let minutos = (valor / 60_000.).max(1.);
    let topo = MINUTOS_REDONDOS.iter().copied().find(|m| *m >= minutos).unwrap_or((minutos / 1440.).ceil() * 1440.);
    let unidades: &[f64] = if topo >= 120. { &[60., 30.] } else { &[5.] };
    let mut partes = 1.;
    'fora: for u in unidades {
        for n in [4., 3., 2.] {
            let passo = topo / n;
            if passo.fract() == 0. && passo % u == 0. {
                partes = n;
                break 'fora;
            }
        }
    }
    let passo = topo / partes;
    (topo * 60_000., (1..=partes as usize).map(|i| i as f64 * passo * 60_000.).collect())
}

/// "30 min", "1 h", "1 h 30"
pub fn rotulo_eixo(ms: f64) -> String {
    let min = (ms / 60_000.).round() as i64;
    if min < 60 {
        return format!("{min} min");
    }
    let (h, m) = (min / 60, min % 60);
    if m > 0 { format!("{h} h {m:02}") } else { format!("{h} h") }
}

/// "Hoje", "Ontem" ou "qui., 01/10".
pub fn rotulo_dia(dia: &str, hoje: &str) -> String {
    if dia == hoje {
        return tr!("Hoje").into();
    }
    let (Some(d), Some(h)) = (nucleo::estatisticas::parse_day_key(dia), nucleo::estatisticas::parse_day_key(hoje)) else { return dia.into() };
    if (h - d).num_days() == 1 {
        return tr!("Ontem").into();
    }
    use chrono::Datelike;
    if traducao::ingles() {
        return format!("{}, {}", traducao::dia_da_semana(d.weekday().num_days_from_sunday(), true), traducao::dia_mes(d.day(), d.month()));
    }
    let semana = ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."];
    format!("{}, {}", semana[d.weekday().num_days_from_monday() as usize], d.format("%d/%m"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn formatos() {
        assert_eq!(tempo(12_500.), "12 s");
        assert_eq!(tempo(3. * 60_000. + 5.), "3 min");
        assert_eq!(tempo(2. * 3_600_000. + 10. * 60_000.), "2 h 10 min");
        assert_eq!(tempo(3_600_000.), "1 h");
        assert_eq!(inteiro(12345.), "12.345");
        assert_eq!(tokens(850.), "850");
        assert_eq!(tokens(12_340.), "12,3 k");
        assert_eq!(tokens(1_200_000.), "1,2 M");
        assert_eq!(tokens(1_446_400_000.), "1.446,4 M");
        assert_eq!(dolares(1.234), "US$ 1,23");
        assert_eq!(dolares(1234.5), "US$ 1.234,50");
    }

    #[test]
    fn eixo_redondo() {
        assert_eq!(eixo(25. * 60_000.).0, 30. * 60_000.);
        assert_eq!(eixo(25. * 60_000.).1.len(), 3);
        assert_eq!(rotulo_eixo(90. * 60_000.), "1 h 30");
        assert_eq!(eixo(100. * 60_000.).0, 120. * 60_000.);
    }

    #[test]
    fn dias() {
        assert_eq!(rotulo_dia("2026-11-30", "2026-11-30"), "Hoje");
        assert_eq!(rotulo_dia("2026-11-29", "2026-11-30"), "Ontem");
        assert_eq!(rotulo_dia("2026-11-26", "2026-11-30"), "qui., 26/11");
    }
}
