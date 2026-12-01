//! "Onde foi meu dia" (port de `shared/daystats.ts` e `server/history/daystats.ts`): o tempo por status, as contagens,
//! os tokens, o custo e as esperas de cada dia.
//!
//! Como acumula: a cada amostra (~1 s) o rastreador olha os agentes do escritório e integra, por agente, o tempo desde
//! a amostra anterior no status em que ele estava, partindo o intervalo em `statusSince` quando o status mudou no
//! meio. O tempo cai em baldes de 1 hora alinhados em UTC, guardados por "dia de arquivo" (o dia no fuso local) em
//! `<dados>/stats/AAAA-MM-DD.json` (o mesmo formato do app original). O dia que o painel mostra é montado na consulta.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::tipos::{ActivityKind, AgentInfo, AgentKind, AgentStatus, Ms, OfficeSnapshot, TaskStatus};

pub const HOUR_MS: Ms = 3_600_000;
const DAY_MS: Ms = 24 * HOUR_MS;
/// Intervalo entre amostras acima disto não é integrado (app travado, computador dormindo).
pub const MAX_GAP_MS: Ms = 120_000;
pub const SETTLE_MS: Ms = 20_000;
pub const BOOT_SETTLE_MS: Ms = 90_000;
pub const KEEP_GONE_MS: Ms = 6 * HOUR_MS;
/// Espera mais curta que isto não entra na contagem nem no ranking.
pub const MIN_WAIT_MS: Ms = 3_000;
pub const MAX_WAITS_PER_DAY: usize = 1_000;
pub const TOP_WAITS: usize = 10;
/// Dias guardados além de hoje.
pub const RETENTION_DAYS: i64 = 30;
const JUMP_WINDOW_MS: Ms = 10_000;
const WAIT_JOIN_MS: Ms = 1_500;
const FLUSH_MS: Ms = 30_000;

// ------------------------------------------------------------------ números

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusMs {
    pub waiting: f64,
    pub working: f64,
    pub idle: f64,
    pub shell: f64,
}

impl StatusMs {
    pub fn total(&self) -> f64 {
        self.waiting + self.working + self.idle + self.shell
    }
    fn add(&mut self, o: &StatusMs) {
        self.waiting += o.waiting;
        self.working += o.working;
        self.idle += o.idle;
        self.shell += o.shell;
    }
    fn slot(&mut self, s: AgentStatus) -> Option<&mut f64> {
        match s {
            AgentStatus::Waiting => Some(&mut self.waiting),
            AgentStatus::Working => Some(&mut self.working),
            AgentStatus::Idle => Some(&mut self.idle),
            AgentStatus::Shell => Some(&mut self.shell),
            _ => None,
        }
    }
    fn rounded(&self) -> StatusMs {
        StatusMs { waiting: self.waiting.round(), working: self.working.round(), idle: self.idle.round(), shell: self.shell.round() }
    }
}

fn eh_contado(s: AgentStatus) -> bool {
    matches!(s, AgentStatus::Waiting | AgentStatus::Working | AgentStatus::Idle | AgentStatus::Shell)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StatsCounts {
    pub prompts: f64,
    pub tool_calls: f64,
    pub tasks_done: f64,
    pub tokens_in: f64,
    pub tokens_out: f64,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
}

impl StatsCounts {
    fn add(&mut self, o: &StatsCounts) {
        self.prompts += o.prompts;
        self.tool_calls += o.tool_calls;
        self.tasks_done += o.tasks_done;
        self.tokens_in += o.tokens_in;
        self.tokens_out += o.tokens_out;
        self.cost_usd += o.cost_usd;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contagem {
    Prompts,
    ToolCalls,
    TasksDone,
    TokensIn,
    TokensOut,
    CostUsd,
}

impl StatsCounts {
    fn slot(&mut self, k: Contagem) -> &mut f64 {
        match k {
            Contagem::Prompts => &mut self.prompts,
            Contagem::ToolCalls => &mut self.tool_calls,
            Contagem::TasksDone => &mut self.tasks_done,
            Contagem::TokensIn => &mut self.tokens_in,
            Contagem::TokensOut => &mut self.tokens_out,
            Contagem::CostUsd => &mut self.cost_usd,
        }
    }
}

pub fn hour_start(t: Ms) -> Ms {
    t.div_euclid(HOUR_MS) * HOUR_MS
}

/// Chama `cb` para cada pedaço de [from, to) dentro de uma hora (alinhada em UTC).
fn for_each_hour(from: Ms, to: Ms, mut cb: impl FnMut(Ms, Ms)) {
    let mut s = from;
    while s < to {
        let hs = hour_start(s);
        let e = to.min(hs + HOUR_MS);
        cb(hs, e - s);
        s = e;
    }
}

/// Une intervalos sobrepostos (o tempo de relógio com alguém esperando).
pub fn merge_intervals(list: &[(Ms, Ms)]) -> Vec<(Ms, Ms)> {
    let mut v: Vec<(Ms, Ms)> = list.iter().copied().filter(|(s, e)| e > s).collect();
    v.sort_by_key(|x| x.0);
    let mut out: Vec<(Ms, Ms)> = Vec::new();
    for (s, e) in v {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

// ------------------------------------------------------------------ dias (fuso local)

/// "AAAA-MM-DD" do instante no fuso local.
pub fn day_key_of(t: Ms) -> String {
    Local.timestamp_millis_opt(t).single().map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn local_hour_of(t: Ms) -> u32 {
    Local.timestamp_millis_opt(t).single().map(|d| d.hour()).unwrap_or(0)
}

pub fn parse_day_key(k: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(k, "%Y-%m-%d").ok().filter(|d| d.format("%Y-%m-%d").to_string() == k)
}

pub fn add_days(k: &str, n: i64) -> String {
    match parse_day_key(k) {
        Some(d) => (d + chrono::Duration::days(n)).format("%Y-%m-%d").to_string(),
        None => k.to_string(),
    }
}

/// O começo do dia `k` no fuso local (meia-noite, ou o primeiro instante que existe em dias de horário de verão).
pub fn day_start(k: &str) -> Option<Ms> {
    let d = parse_day_key(k)?;
    for min in (0..=180).step_by(15) {
        let n = d.and_hms_opt(0, 0, 0)? + chrono::Duration::minutes(min);
        if let Some(t) = Local.from_local_datetime(&n).earliest() {
            return Some(t.timestamp_millis());
        }
    }
    None
}

pub fn day_range(k: &str) -> Option<(Ms, Ms)> {
    Some((day_start(k)?, day_start(&add_days(k, 1))?))
}

/// O balde de 1 hora começando em `t` pertence ao dia [start, end)? (pelo meio da hora: fusos de meia hora)
fn hour_in_range(t: Ms, start: Ms, end: Ms) -> bool {
    let mid = t + HOUR_MS / 2;
    mid >= start && mid < end
}

// ------------------------------------------------------------------ dia de arquivo

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatsPart {
    pub ms: StatusMs,
    pub counts: StatsCounts,
}

#[derive(Clone, Debug, Default)]
pub struct HourBucket {
    pub t: Ms,
    pub ms: StatusMs,
    pub wait_wall_ms: f64,
    pub counts: StatsCounts,
    pub rooms: HashMap<String, StatsPart>,
    pub accounts: HashMap<String, StatsPart>,
    /// Quem esteve presente: 'm:<sessionId>' (sessão) ou 's:<id>' (subagente) -> (sala, conta).
    pub agents: HashMap<String, (String, String)>,
}

impl HourBucket {
    fn tem_dados(&self) -> bool {
        self.ms.total() > 0. || self.counts.prompts > 0. || self.counts.tool_calls > 0. || self.counts.tokens_in > 0. || self.counts.tokens_out > 0.
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountMeta {
    pub name: String,
    pub short: String,
    pub color: String,
}

/// Um episódio de espera por você.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitRecord {
    pub agent_id: String,
    pub agent_name: String,
    #[serde(default)]
    pub room_id: String,
    #[serde(default)]
    pub account: String,
    pub start: Ms,
    pub end: Ms,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DayData {
    pub key: String,
    pub hours: HashMap<Ms, HourBucket>,
    pub rooms: HashMap<String, String>,
    pub accounts: HashMap<String, AccountMeta>,
    pub waits: Vec<WaitRecord>,
    pub dirty: bool,
    pub updated_at: Ms,
}

impl DayData {
    fn novo(key: &str) -> Self {
        DayData { key: key.to_string(), ..Default::default() }
    }

    pub fn hours_with_data(&self) -> Vec<Ms> {
        self.hours.values().filter(|b| b.tem_dados()).map(|b| b.t).collect()
    }

    /// O JSON do arquivo (listas em vez de objetos, como no app original).
    pub fn to_file(&self) -> Value {
        let parts = |m: &HashMap<String, StatsPart>| -> Value { Value::Array(m.iter().map(|(k, p)| serde_json::json!([k, {"ms": p.ms, "counts": p.counts}])).collect()) };
        let mut horas: Vec<&HourBucket> = self.hours.values().collect();
        horas.sort_by_key(|b| b.t);
        serde_json::json!({
            "version": 1,
            "day": self.key,
            "updatedAt": self.updated_at,
            "hours": horas.iter().map(|b| serde_json::json!({
                "t": b.t,
                "ms": b.ms,
                "waitWallMs": b.wait_wall_ms,
                "counts": b.counts,
                "rooms": parts(&b.rooms),
                "accounts": parts(&b.accounts),
                "agents": b.agents.iter().map(|(k, (r, a))| serde_json::json!([k, r, a])).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "rooms": self.rooms.iter().map(|(k, v)| serde_json::json!([k, v])).collect::<Vec<_>>(),
            "accounts": self.accounts.iter().map(|(k, m)| serde_json::json!([k, m])).collect::<Vec<_>>(),
            "waits": self.waits,
        })
    }

    /// Lê o JSON de um arquivo (defensivo: pode estar truncado ou ser de outra versão).
    pub fn from_file(raw: &Value, key: &str) -> Option<DayData> {
        if raw.get("version")?.as_i64()? != 1 {
            return None;
        }
        let num = |v: Option<&Value>| v.and_then(|x| x.as_f64()).filter(|n| n.is_finite() && *n >= 0.).unwrap_or(0.);
        let ms = |v: Option<&Value>| v.and_then(|x| serde_json::from_value::<StatusMs>(x.clone()).ok()).unwrap_or_default();
        let counts = |v: Option<&Value>| v.and_then(|x| serde_json::from_value::<StatsCounts>(x.clone()).ok()).unwrap_or_default();
        let parts = |v: Option<&Value>| -> HashMap<String, StatsPart> {
            v.and_then(|x| x.as_array())
                .map(|a| {
                    a.iter()
                        .take(500)
                        .filter_map(|it| {
                            let k = it.get(0)?.as_str()?.chars().take(512).collect::<String>();
                            let p = it.get(1)?;
                            Some((k, StatsPart { ms: ms(p.get("ms")), counts: counts(p.get("counts")) }))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut d = DayData::novo(key);
        d.updated_at = num(raw.get("updatedAt")) as Ms;
        for h in raw.get("hours")?.as_array()?.iter().take(30) {
            let Some(t) = h.get("t").and_then(|x| x.as_i64()).filter(|t| t % HOUR_MS == 0) else { continue };
            let mut b = HourBucket { t, ms: ms(h.get("ms")), wait_wall_ms: num(h.get("waitWallMs")), counts: counts(h.get("counts")), rooms: parts(h.get("rooms")), accounts: parts(h.get("accounts")), agents: HashMap::new() };
            for a in h.get("agents").and_then(|x| x.as_array()).into_iter().flatten().take(5_000) {
                if let Some(k) = a.get(0).and_then(|x| x.as_str()) {
                    let s = |i: usize| a.get(i).and_then(|x| x.as_str()).unwrap_or("").to_string();
                    b.agents.insert(k.to_string(), (s(1), s(2)));
                }
            }
            d.hours.insert(t, b);
        }
        for r in raw.get("rooms").and_then(|x| x.as_array()).into_iter().flatten().take(500) {
            if let (Some(id), Some(n)) = (r.get(0).and_then(|x| x.as_str()), r.get(1).and_then(|x| x.as_str())) {
                d.rooms.insert(id.to_string(), n.chars().take(120).collect());
            }
        }
        for a in raw.get("accounts").and_then(|x| x.as_array()).into_iter().flatten().take(500) {
            if let (Some(id), Some(m)) = (a.get(0).and_then(|x| x.as_str()), a.get(1)) {
                let s = |k: &str| m.get(k).and_then(|x| x.as_str()).map(String::from);
                d.accounts.insert(id.to_string(), AccountMeta { name: s("name").unwrap_or_else(|| id.to_string()), short: s("short").unwrap_or_else(|| "?".into()), color: s("color").unwrap_or_else(|| "#8b98b3".into()) });
            }
        }
        for w in raw.get("waits").and_then(|x| x.as_array()).into_iter().flatten().take(MAX_WAITS_PER_DAY) {
            if let Ok(rec) = serde_json::from_value::<WaitRecord>(w.clone()) {
                if !rec.agent_id.is_empty() && rec.start > 0 && rec.end >= rec.start {
                    d.waits.push(rec);
                }
            }
        }
        Some(d)
    }
}

// ------------------------------------------------------------------ livro: os dias carregados

#[derive(Clone, Debug)]
pub struct AgentRef {
    pub key: String,
    pub room: String,
    pub room_name: String,
    pub account: String,
    pub account_meta: Option<AccountMeta>,
}

/// Os dias de arquivo em memória (e no disco, se `dir`).
pub struct StatsBook {
    days: HashMap<String, DayData>,
    dir: Option<PathBuf>,
}

impl StatsBook {
    pub fn new(dir: Option<PathBuf>) -> Self {
        StatsBook { days: HashMap::new(), dir }
    }

    fn arquivo(&self, key: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(format!("{key}.json")))
    }

    pub fn ler_do_disco(&self, key: &str) -> Option<DayData> {
        let t = std::fs::read_to_string(self.arquivo(key)?).ok()?;
        DayData::from_file(&serde_json::from_str(&t).ok()?, key)
    }

    pub fn day(&mut self, key: &str) -> &mut DayData {
        if !self.days.contains_key(key) {
            let d = self.ler_do_disco(key).unwrap_or_else(|| DayData::novo(key));
            self.days.insert(key.to_string(), d);
        }
        self.days.get_mut(key).expect("acabou de entrar")
    }

    pub fn peek(&self, key: &str) -> Option<&DayData> {
        self.days.get(key)
    }

    pub fn list(&self) -> impl Iterator<Item = &DayData> {
        self.days.values()
    }

    fn slot(&mut self, t: Ms) -> (&mut DayData, Ms) {
        let hs = hour_start(t);
        let key = day_key_of(hs);
        let d = self.day(&key);
        d.hours.entry(hs).or_insert_with(|| HourBucket { t: hs, ..Default::default() });
        (d, hs)
    }

    fn note(d: &mut DayData, r: &AgentRef) {
        if !r.room_name.is_empty() && d.rooms.get(&r.room) != Some(&r.room_name) {
            d.rooms.insert(r.room.clone(), r.room_name.clone());
        }
        if let Some(m) = &r.account_meta {
            if d.accounts.get(&r.account) != Some(m) {
                d.accounts.insert(r.account.clone(), m.clone());
            }
        }
    }

    fn touch(d: &mut DayData, at: Ms) {
        d.dirty = true;
        if at > d.updated_at {
            d.updated_at = at;
        }
    }

    pub fn add_ms_at(&mut self, r: &AgentRef, status: AgentStatus, hour: Ms, ms: Ms, at: Ms) {
        if ms <= 0 {
            return;
        }
        let (d, hs) = self.slot(hour);
        let b = d.hours.get_mut(&hs).expect("slot");
        let msf = ms as f64;
        if let Some(x) = b.ms.slot(status) {
            *x += msf;
        }
        if let Some(x) = b.rooms.entry(r.room.clone()).or_default().ms.slot(status) {
            *x += msf;
        }
        if let Some(x) = b.accounts.entry(r.account.clone()).or_default().ms.slot(status) {
            *x += msf;
        }
        b.agents.entry(r.key.clone()).or_insert_with(|| (r.room.clone(), r.account.clone()));
        Self::note(d, r);
        Self::touch(d, at);
    }

    pub fn mark_present(&mut self, r: &AgentRef, at: Ms) {
        let (d, hs) = self.slot(at);
        let b = d.hours.get_mut(&hs).expect("slot");
        if b.agents.contains_key(&r.key) {
            return;
        }
        b.agents.insert(r.key.clone(), (r.room.clone(), r.account.clone()));
        Self::note(d, r);
        Self::touch(d, at);
    }

    pub fn add_time(&mut self, r: &AgentRef, status: AgentStatus, from: Ms, to: Ms) {
        let mut pedacos = Vec::new();
        for_each_hour(from, to, |hs, ms| pedacos.push((hs, ms)));
        for (hs, ms) in pedacos {
            self.add_ms_at(r, status, hs, ms, to);
        }
    }

    pub fn add_count(&mut self, r: &AgentRef, k: Contagem, n: f64, at: Ms) {
        if n <= 0. {
            return;
        }
        let (d, hs) = self.slot(at);
        let b = d.hours.get_mut(&hs).expect("slot");
        *b.counts.slot(k) += n;
        *b.rooms.entry(r.room.clone()).or_default().counts.slot(k) += n;
        *b.accounts.entry(r.account.clone()).or_default().counts.slot(k) += n;
        Self::note(d, r);
        Self::touch(d, at);
    }

    pub fn add_wait_wall(&mut self, from: Ms, to: Ms) {
        let mut pedacos = Vec::new();
        for_each_hour(from, to, |hs, ms| pedacos.push((hs, ms)));
        for (hs, ms) in pedacos {
            if ms <= 0 {
                continue;
            }
            let (d, h) = self.slot(hs);
            d.hours.get_mut(&h).expect("slot").wait_wall_ms += ms as f64;
            Self::touch(d, to);
        }
    }

    /// Guarda um episódio de espera no dia em que ele começou; devolve onde ele ficou (dia, índice).
    pub fn add_wait(&mut self, rec: WaitRecord) -> (String, Ms, String) {
        let (d, _) = self.slot(rec.start);
        let chave = (d.key.clone(), rec.start, rec.agent_id.clone());
        let end = rec.end;
        d.waits.push(rec);
        if d.waits.len() > MAX_WAITS_PER_DAY {
            // cheio: sai a espera fechada mais curta (sem nenhuma fechada, a mais curta de todas)
            let len = |w: &WaitRecord| w.end - w.start;
            let pior = d
                .waits
                .iter()
                .enumerate()
                .filter(|(_, w)| !w.open && !(w.start == chave.1 && w.agent_id == chave.2))
                .min_by_key(|(_, w)| len(w))
                .map(|(i, _)| i)
                .or_else(|| d.waits.iter().enumerate().min_by_key(|(_, w)| len(w)).map(|(i, _)| i));
            if let Some(i) = pior {
                d.waits.remove(i);
            }
        }
        Self::touch(d, end);
        chave
    }

    fn wait_mut(&mut self, k: &(String, Ms, String)) -> Option<&mut WaitRecord> {
        self.days.get_mut(&k.0)?.waits.iter_mut().find(|w| w.start == k.1 && w.agent_id == k.2)
    }

    fn touch_wait(&mut self, k: &(String, Ms, String), end: Ms) {
        if let Some(d) = self.days.get_mut(&k.0) {
            Self::touch(d, end);
        }
    }

    fn remove_wait(&mut self, k: &(String, Ms, String)) {
        if let Some(d) = self.days.get_mut(&k.0) {
            if let Some(i) = d.waits.iter().position(|w| w.start == k.1 && w.agent_id == k.2) {
                let end = d.waits[i].end;
                d.waits.remove(i);
                Self::touch(d, end);
            }
        }
    }

    /// Espera ainda aberta de `agent_id` vinda de antes de um reinício (terminou depois de `since`).
    fn find_open_wait(&self, agent_id: &str, since: Ms) -> Option<(String, Ms, String)> {
        for d in self.days.values() {
            for w in d.waits.iter().rev() {
                if w.open && w.agent_id == agent_id && w.end >= since {
                    return Some((d.key.clone(), w.start, w.agent_id.clone()));
                }
            }
        }
        None
    }

    /// Grava os dias mudados; tira da memória os anteriores a `antes_de` já gravados.
    pub fn flush(&mut self, antes_de: &str) {
        if let Some(dir) = &self.dir {
            let _ = std::fs::create_dir_all(dir);
        }
        let chaves: Vec<String> = self.days.iter().filter(|(_, d)| d.dirty).map(|(k, _)| k.clone()).collect();
        for k in chaves {
            let Some(arq) = self.arquivo(&k) else { continue };
            let json = self.days[&k].to_file();
            let tmp = arq.with_extension("json.tmp");
            if std::fs::write(&tmp, serde_json::to_vec(&json).unwrap_or_default()).is_ok() && std::fs::rename(&tmp, &arq).is_ok() {
                if let Some(d) = self.days.get_mut(&k) {
                    d.dirty = false;
                }
            }
        }
        self.days.retain(|k, d| k.as_str() >= antes_de || d.dirty);
    }
}

// ------------------------------------------------------------------ consulta

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsTotals {
    pub ms: StatusMs,
    pub counts: StatsCounts,
    pub sessions: usize,
    pub subagents: usize,
    pub waits: usize,
    pub longest_wait_ms: Ms,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrupoDia {
    pub id: String,
    pub name: String,
    pub short: String,
    pub color: String,
    #[serde(flatten)]
    pub totals: StatsTotals,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HoraDia {
    pub t: Ms,
    pub hour: u32,
    pub ms: StatusMs,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EsperaDia {
    pub agent_id: String,
    pub agent_name: String,
    pub room_id: String,
    pub room_name: String,
    pub account: String,
    pub start: Ms,
    pub end: Ms,
    pub ms: Ms,
    pub reason: Option<String>,
    pub ongoing: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayStats {
    pub day: String,
    pub start: Ms,
    pub end: Ms,
    pub updated_at: Option<Ms>,
    pub totals: StatsTotals,
    pub wait_wall_ms: Ms,
    /// Do que mais esperou você para o que menos esperou.
    pub rooms: Vec<GrupoDia>,
    /// Do que mais trabalhou para o que menos trabalhou.
    pub accounts: Vec<GrupoDia>,
    pub hours: Vec<HoraDia>,
    pub waits: Vec<EsperaDia>,
}

#[derive(Default)]
struct Agg {
    ms: StatusMs,
    counts: StatsCounts,
    waits: usize,
    longest: Ms,
    agents: HashSet<String>,
}

impl Agg {
    fn fim(&self) -> StatsTotals {
        let sessions = self.agents.iter().filter(|k| k.starts_with("m:")).count();
        let subagents = self.agents.iter().filter(|k| k.starts_with("s:")).count();
        let mut counts = self.counts;
        counts.cost_usd = (counts.cost_usd * 10_000.).round() / 10_000.;
        StatsTotals { ms: self.ms.rounded(), counts, sessions, subagents, waits: self.waits, longest_wait_ms: self.longest }
    }
}

fn basename(p: &str) -> String {
    p.split(['/', '\\']).filter(|s| !s.is_empty()).next_back().unwrap_or(p).to_string()
}

/// Monta o dia `day_key` (fuso local) a partir dos dias de arquivo que o cobrem (passe também a véspera: as esperas
/// que começaram ontem e entraram por hoje).
pub fn query_day(datas: &[&DayData], day_key: &str, now: Ms) -> Option<DayStats> {
    let (start, end) = day_range(day_key)?;
    let mut sorted: Vec<&DayData> = datas.to_vec();
    sorted.sort_by(|a, b| a.key.cmp(&b.key));
    let mut room_names: HashMap<&str, &str> = HashMap::new();
    let mut acc_meta: HashMap<&str, &AccountMeta> = HashMap::new();
    let mut hours: HashMap<Ms, &HourBucket> = HashMap::new();
    let mut updated_at = 0;
    for d in &sorted {
        for (id, n) in &d.rooms {
            room_names.insert(id, n);
        }
        for (id, m) in &d.accounts {
            acc_meta.insert(id, m);
        }
        for (t, b) in &d.hours {
            if hour_in_range(*t, start, end) {
                hours.insert(*t, b);
                updated_at = updated_at.max(d.updated_at);
            }
        }
    }
    let mut total = Agg::default();
    let mut wait_wall = 0f64;
    let mut rooms: HashMap<String, Agg> = HashMap::new();
    let mut accounts: HashMap<String, Agg> = HashMap::new();
    for b in hours.values() {
        total.ms.add(&b.ms);
        total.counts.add(&b.counts);
        wait_wall += b.wait_wall_ms;
        for (id, p) in &b.rooms {
            let a = rooms.entry(id.clone()).or_default();
            a.ms.add(&p.ms);
            a.counts.add(&p.counts);
        }
        for (id, p) in &b.accounts {
            let a = accounts.entry(id.clone()).or_default();
            a.ms.add(&p.ms);
            a.counts.add(&p.counts);
        }
        for (k, (room, acc)) in &b.agents {
            total.agents.insert(k.clone());
            rooms.entry(room.clone()).or_default().agents.insert(k.clone());
            accounts.entry(acc.clone()).or_default().agents.insert(k.clone());
        }
    }
    // esperas que tocam o dia (a que atravessa a meia-noite aparece nos dois dias, com a duração inteira)
    let mut vistos = HashSet::new();
    let mut waits: Vec<&WaitRecord> = Vec::new();
    for d in &sorted {
        for w in &d.waits {
            if w.end <= start || w.start >= end || w.end - w.start < MIN_WAIT_MS {
                continue;
            }
            if vistos.insert((w.agent_id.clone(), w.start)) {
                waits.push(w);
            }
        }
    }
    for w in &waits {
        let ms = w.end - w.start;
        for a in [&mut total] {
            a.waits += 1;
            a.longest = a.longest.max(ms);
        }
        let r = rooms.entry(w.room_id.clone()).or_default();
        r.waits += 1;
        r.longest = r.longest.max(ms);
        let c = accounts.entry(w.account.clone()).or_default();
        c.waits += 1;
        c.longest = c.longest.max(ms);
    }
    let mut top = waits.clone();
    top.sort_by(|a, b| (b.end - b.start).cmp(&(a.end - a.start)).then(a.start.cmp(&b.start)));
    top.truncate(TOP_WAITS);
    let mut hour_list = Vec::new();
    let mut t = hour_start(start);
    while t < end {
        if hour_in_range(t, start, end) {
            hour_list.push(HoraDia { t, hour: local_hour_of(t.max(start)), ms: hours.get(&t).map(|b| b.ms.rounded()).unwrap_or_default() });
        }
        t += HOUR_MS;
    }
    let room_name = |id: &str| room_names.get(id).map(|s| s.to_string()).unwrap_or_else(|| basename(id));
    let mut room_list: Vec<GrupoDia> = rooms
        .iter()
        .map(|(id, a)| GrupoDia { id: id.clone(), name: room_name(id), short: String::new(), color: String::new(), totals: a.fim() })
        .collect();
    room_list.sort_by(|a, b| {
        b.totals.ms.waiting.partial_cmp(&a.totals.ms.waiting).unwrap_or(std::cmp::Ordering::Equal).then(b.totals.ms.total().partial_cmp(&a.totals.ms.total()).unwrap_or(std::cmp::Ordering::Equal)).then(a.name.cmp(&b.name))
    });
    let mut acc_list: Vec<GrupoDia> = accounts
        .iter()
        .map(|(id, a)| {
            let m = acc_meta.get(id.as_str());
            GrupoDia {
                id: id.clone(),
                name: m.map(|m| m.name.clone()).unwrap_or_else(|| id.clone()),
                short: m.map(|m| m.short.clone()).unwrap_or_else(|| "?".into()),
                color: m.map(|m| m.color.clone()).unwrap_or_else(|| "#8b98b3".into()),
                totals: a.fim(),
            }
        })
        .collect();
    acc_list.sort_by(|a, b| {
        b.totals.ms.working.partial_cmp(&a.totals.ms.working).unwrap_or(std::cmp::Ordering::Equal).then(b.totals.ms.total().partial_cmp(&a.totals.ms.total()).unwrap_or(std::cmp::Ordering::Equal)).then(a.name.cmp(&b.name))
    });
    Some(DayStats {
        day: day_key.to_string(),
        start,
        end,
        updated_at: (updated_at > 0).then_some(updated_at),
        totals: total.fim(),
        wait_wall_ms: wait_wall.round() as Ms,
        rooms: room_list,
        accounts: acc_list,
        hours: hour_list,
        waits: top
            .into_iter()
            .map(|w| EsperaDia {
                agent_id: w.agent_id.clone(),
                agent_name: w.agent_name.clone(),
                room_id: w.room_id.clone(),
                room_name: room_name(&w.room_id),
                account: w.account.clone(),
                start: w.start,
                end: w.end,
                ms: w.end - w.start,
                reason: w.reason.clone(),
                ongoing: w.open && now - w.end < 10_000,
            })
            .collect(),
    })
}

// ------------------------------------------------------------------ rastreador

#[derive(Clone, Copy, Debug, Default)]
struct Baseline {
    tool_calls: f64,
    tokens_in: f64,
    tokens_out: f64,
    cost_usd: f64,
}

impl Baseline {
    fn de(a: &AgentInfo) -> Self {
        Baseline { tool_calls: a.stats.tool_calls as f64, tokens_in: a.stats.tokens_in as f64, tokens_out: a.stats.tokens_out as f64, cost_usd: a.stats.cost_usd.unwrap_or(0.).max(0.) }
    }
    fn max(&self, o: &Baseline) -> Baseline {
        Baseline { tool_calls: self.tool_calls.max(o.tool_calls), tokens_in: self.tokens_in.max(o.tokens_in), tokens_out: self.tokens_out.max(o.tokens_out), cost_usd: self.cost_usd.max(o.cost_usd) }
    }
    fn vazio(&self) -> bool {
        self.tool_calls == 0. && self.tokens_in == 0. && self.tokens_out == 0.
    }
}

struct Track {
    session_id: String,
    status: AgentStatus,
    last_at: Ms,
    seen_at: Ms,
    hw: Baseline,
    cost_known: bool,
    fresh: bool,
    tasks_done: usize,
    settle_until: Ms,
    prompts: Vec<String>,
    wait: Option<(String, Ms, String)>,
}

fn tarefas_feitas(a: &AgentInfo) -> usize {
    a.tasks.iter().filter(|t| t.status == TaskStatus::Completed).count()
}

/// Integra o tempo de cada agente por status e soma as contagens, gravando no livro. `observe` a cada ~1 s.
pub struct StatsTracker {
    tracks: HashMap<String, Track>,
    last_sample: Option<Ms>,
    pub started_at: Ms,
    pub book: StatsBook,
    ultima_gravacao: Ms,
}

impl StatsTracker {
    pub fn new(book: StatsBook, started_at: Ms) -> Self {
        StatsTracker { tracks: HashMap::new(), last_sample: None, started_at, book, ultima_gravacao: started_at }
    }

    pub fn observe(&mut self, snap: &OfficeSnapshot, now: Ms) {
        let dt = self.last_sample.map(|l| now - l).unwrap_or(Ms::MAX);
        self.last_sample = Some(now);
        let room_names: HashMap<&str, &str> = snap.rooms.iter().map(|r| (r.id.as_str(), r.name.as_str())).collect();
        let accounts: HashMap<&str, AccountMeta> = snap.accounts.iter().map(|a| (a.id.as_str(), AccountMeta { name: a.name.clone(), short: a.short.clone(), color: a.color.clone() })).collect();
        let mut waiting: Vec<(Ms, Ms)> = Vec::new();
        let mut present = HashSet::new();
        for a in snap.agents.iter().filter(|a| !a.id.starts_with("demo:")) {
            present.insert(a.id.clone());
            let r = AgentRef {
                key: if a.kind == AgentKind::Main { format!("m:{}", a.session_id) } else { format!("s:{}", a.id) },
                room: a.room_id.clone(),
                room_name: room_names.get(a.room_id.as_str()).map(|s| s.to_string()).unwrap_or_else(|| basename(&a.room_id)),
                account: a.account.clone(),
                account_meta: accounts.get(a.account.as_str()).cloned(),
            };
            let mut sample_dt = dt;
            if !self.tracks.contains_key(&a.id) {
                let t = self.begin(a, now);
                if eh_contado(a.status) || t.fresh {
                    self.book.mark_present(&r, now);
                }
                self.tracks.insert(a.id.clone(), t);
                sample_dt = 0;
            } else {
                self.integrate(a, &r, now, &mut waiting);
            }
            if let Some(t) = self.tracks.get_mut(&a.id) {
                t.seen_at = now;
                t.status = a.status;
            }
            self.count_prompts(a, &r, now);
            self.count_deltas(a, &r, now, sample_dt);
        }
        let sumidos: Vec<String> = self.tracks.keys().filter(|k| !present.contains(*k)).cloned().collect();
        for id in sumidos {
            let seen = self.tracks[&id].seen_at;
            if now - seen > MAX_GAP_MS {
                self.close_wait(&id);
            }
            if now - seen > KEEP_GONE_MS {
                self.tracks.remove(&id);
            }
        }
        for (s, e) in merge_intervals(&waiting) {
            self.book.add_wait_wall(s, e);
        }
        // grava a cada 30 s
        if now - self.ultima_gravacao >= FLUSH_MS {
            self.gravar(now);
        }
    }

    pub fn gravar(&mut self, now: Ms) {
        self.ultima_gravacao = now;
        let hoje = day_key_of(now);
        self.book.flush(&add_days(&hoje, -1));
        // os dias além do prazo saem do disco
        if let Some(dir) = &self.book.dir {
            let limite = add_days(&hoje, -RETENTION_DAYS);
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if let Some(k) = n.strip_suffix(".json") {
                    if parse_day_key(k).is_some() && k < limite.as_str() {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
        }
    }

    fn begin(&self, a: &AgentInfo, now: Ms) -> Track {
        let cur = Baseline::de(a);
        let fresh = a.started_at >= self.started_at && (a.kind == AgentKind::Sub || cur.vazio());
        Track {
            session_id: a.session_id.clone(),
            status: a.status,
            last_at: now,
            seen_at: now,
            hw: if fresh { Baseline::default() } else { cur },
            cost_known: fresh || a.stats.cost_usd.is_some(),
            fresh,
            tasks_done: if fresh { 0 } else { tarefas_feitas(a) },
            settle_until: if fresh { 0 } else { now + SETTLE_MS.max(self.started_at + BOOT_SETTLE_MS - now) },
            prompts: Vec::new(),
            wait: None,
        }
    }

    fn integrate(&mut self, a: &AgentInfo, r: &AgentRef, now: Ms, waiting: &mut Vec<(Ms, Ms)>) {
        let (from, status_antes) = {
            let t = self.tracks.get_mut(&a.id).expect("acompanhado");
            let from = t.last_at;
            t.last_at = now;
            (from, t.status)
        };
        if now <= from {
            return;
        }
        if now - from > MAX_GAP_MS {
            self.close_wait(&a.id);
            return;
        }
        let split = (a.status_since > from && a.status_since < now).then_some(a.status_since);
        match split {
            Some(s) if status_antes != a.status => {
                self.segment(a, r, status_antes, from, s, waiting);
                self.segment(a, r, a.status, s, now, waiting);
            }
            _ => self.segment(a, r, a.status, from, now, waiting),
        }
    }

    fn segment(&mut self, a: &AgentInfo, r: &AgentRef, status: AgentStatus, s: Ms, e: Ms, waiting: &mut Vec<(Ms, Ms)>) {
        if e <= s {
            return;
        }
        if !eh_contado(status) {
            self.close_wait(&a.id);
            return;
        }
        self.book.add_time(r, status, s, e);
        if status != AgentStatus::Waiting {
            self.close_wait(&a.id);
            return;
        }
        waiting.push((s, e));
        let atual = self.tracks.get(&a.id).and_then(|t| t.wait.clone());
        if let Some(k) = &atual {
            let fim_anterior = self.book.wait_mut(k).map(|w| w.end);
            if let Some(fa) = fim_anterior {
                if s - fa <= WAIT_JOIN_MS {
                    if let Some(w) = self.book.wait_mut(k) {
                        w.end = e;
                    }
                    self.book.touch_wait(k, e);
                    return;
                }
            }
        }
        self.close_wait(&a.id);
        // espera que já estava aberta antes de um reinício: continua a mesma
        if let Some(k) = self.book.find_open_wait(&a.id, s - MAX_GAP_MS) {
            if let Some(w) = self.book.wait_mut(&k) {
                w.end = e;
            }
            self.book.touch_wait(&k, e);
            if let Some(t) = self.tracks.get_mut(&a.id) {
                t.wait = Some(k);
            }
            return;
        }
        let rec = WaitRecord { agent_id: a.id.clone(), agent_name: a.name.clone(), room_id: a.room_id.clone(), account: a.account.clone(), start: s, end: e, reason: a.waiting_for.clone(), open: true };
        let k = self.book.add_wait(rec);
        if let Some(t) = self.tracks.get_mut(&a.id) {
            t.wait = Some(k);
        }
    }

    fn close_wait(&mut self, id: &str) {
        let Some(k) = self.tracks.get_mut(id).and_then(|t| t.wait.take()) else { return };
        let Some(w) = self.book.wait_mut(&k) else { return };
        w.open = false;
        let (curta, end) = (w.end - w.start < MIN_WAIT_MS, w.end);
        if curta {
            self.book.remove_wait(&k);
        } else {
            self.book.touch_wait(&k, end);
        }
    }

    fn count_prompts(&mut self, a: &AgentInfo, r: &AgentRef, now: Ms) {
        let started = self.started_at;
        let Some(t) = self.tracks.get_mut(&a.id) else { return };
        let mut novos = Vec::new();
        for act in &a.recent {
            if act.kind != ActivityKind::Prompt || act.at < started || t.prompts.contains(&act.id) {
                continue;
            }
            t.prompts.push(act.id.clone());
            if t.prompts.len() > 64 {
                t.prompts.remove(0);
            }
            novos.push(act.at.min(now));
        }
        for at in novos {
            self.book.add_count(r, Contagem::Prompts, 1., at);
        }
    }

    fn count_deltas(&mut self, a: &AgentInfo, r: &AgentRef, now: Ms, dt: Ms) {
        let cur = Baseline::de(a);
        let done = tarefas_feitas(a);
        let Some(t) = self.tracks.get_mut(&a.id) else { return };
        if a.session_id != t.session_id {
            // /clear (transcript novo, vazio) ou /resume (antigo, com números) no mesmo processo
            t.session_id = a.session_id.clone();
            t.fresh = cur.vazio();
            t.hw = if t.fresh { Baseline::default() } else { cur };
            t.cost_known = t.fresh || a.stats.cost_usd.is_some();
            t.tasks_done = if t.fresh { 0 } else { done };
            t.settle_until = if t.fresh { 0 } else { now + SETTLE_MS };
            t.prompts.clear();
            return;
        }
        if a.stats.cost_usd.is_some() && !t.cost_known {
            t.cost_known = true;
            if !t.fresh {
                t.hw.cost_usd = t.hw.cost_usd.max(cur.cost_usd);
            }
        }
        if now < t.settle_until {
            t.hw = t.hw.max(&cur);
            t.tasks_done = done;
            return;
        }
        let d = Baseline {
            tool_calls: (cur.tool_calls - t.hw.tool_calls).max(0.),
            tokens_in: (cur.tokens_in - t.hw.tokens_in).max(0.),
            tokens_out: (cur.tokens_out - t.hw.tokens_out).max(0.),
            cost_usd: (cur.cost_usd - t.hw.cost_usd).max(0.),
        };
        t.hw = t.hw.max(&cur);
        let salto = d.tool_calls > 60. || d.tokens_in > 5_000_000. || d.tokens_out > 500_000. || d.cost_usd > 50.;
        if dt <= JUMP_WINDOW_MS && salto {
            t.tasks_done = done;
            return;
        }
        let tarefas = done.saturating_sub(t.tasks_done);
        t.tasks_done = done;
        self.book.add_count(r, Contagem::ToolCalls, d.tool_calls, now);
        self.book.add_count(r, Contagem::TokensIn, d.tokens_in, now);
        self.book.add_count(r, Contagem::TokensOut, d.tokens_out, now);
        self.book.add_count(r, Contagem::CostUsd, d.cost_usd, now);
        if tarefas > 0 {
            self.book.add_count(r, Contagem::TasksDone, tarefas as f64, now);
        }
    }

    /// Os dias (fuso local) com algum dado, do mais recente para o mais antigo (hoje sempre aparece).
    pub fn dias(&self, now: Ms) -> Vec<String> {
        let hoje = day_key_of(now);
        let limite = add_days(&hoje, -RETENTION_DAYS);
        let mut dias: HashSet<String> = HashSet::from([hoje.clone()]);
        let mut horas: Vec<Ms> = self.book.list().flat_map(|d| d.hours_with_data()).collect();
        if let Some(dir) = &self.book.dir {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                let Some(k) = n.strip_suffix(".json") else { continue };
                if parse_day_key(k).is_none() || self.book.peek(k).is_some() {
                    continue;
                }
                if let Some(d) = self.book.ler_do_disco(k) {
                    horas.extend(d.hours_with_data());
                }
            }
        }
        for t in horas {
            dias.insert(day_key_of(t + HOUR_MS / 2));
        }
        let mut v: Vec<String> = dias.into_iter().filter(|d| d.as_str() >= limite.as_str() && d.as_str() <= hoje.as_str()).collect();
        v.sort();
        v.reverse();
        v
    }

    /// O dia pedido (fuso local), dos dias de arquivo da véspera e do próprio dia.
    pub fn dia(&self, day: &str, now: Ms) -> Option<DayStats> {
        let (start, end) = day_range(day)?;
        let mut chaves = HashSet::new();
        let mut t = start - DAY_MS;
        while t < end {
            chaves.insert(day_key_of(t));
            t += 6 * HOUR_MS;
        }
        chaves.insert(day_key_of((end - 1).max(start)));
        let lidos: Vec<DayData> = chaves.iter().filter(|k| self.book.peek(k).is_none()).filter_map(|k| self.book.ler_do_disco(k)).collect();
        let mut datas: Vec<&DayData> = chaves.iter().filter_map(|k| self.book.peek(k)).collect();
        datas.extend(lidos.iter());
        query_day(&datas, day, now)
    }
}

/// Copia o histórico do app original (`<dados atual>/stats`) para a pasta deste app na primeira vez.
pub fn importar_historico(de: &Path, para: &Path) {
    if para.exists() || !de.is_dir() {
        return;
    }
    let _ = std::fs::create_dir_all(para);
    for e in std::fs::read_dir(de).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.strip_suffix(".json").is_some_and(|k| parse_day_key(k).is_some()) {
            let _ = std::fs::copy(e.path(), para.join(&n));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::tipos::{AgentStats, RoomInfo};

    fn agente(id: &str, status: AgentStatus, desde: Ms) -> AgentInfo {
        let mut a: AgentInfo = serde_json::from_value(serde_json::json!({"id": id, "kind": "main", "roomId": "/sala", "name": "Ana", "status": "idle", "sessionId": format!("s-{id}"), "account": "c"})).unwrap();
        a.status = status;
        a.status_since = desde;
        a.started_at = 0;
        a.stats = AgentStats::default();
        a
    }

    fn snap(agentes: Vec<AgentInfo>) -> OfficeSnapshot {
        let mut s = OfficeSnapshot::default();
        s.rooms = vec![serde_json::from_value::<RoomInfo>(serde_json::json!({"id": "/sala", "name": "Sala", "path": "/sala", "account": null})).unwrap()];
        s.agents = agentes;
        s
    }

    #[test]
    fn integra_o_tempo_por_status_e_conta_as_esperas() {
        let t0 = day_start(&day_key_of(1_800_000_000_000)).unwrap() + 10 * HOUR_MS;
        let mut tr = StatsTracker::new(StatsBook::new(None), t0);
        tr.observe(&snap(vec![agente("a", AgentStatus::Working, t0)]), t0);
        tr.observe(&snap(vec![agente("a", AgentStatus::Working, t0)]), t0 + 60_000);
        // passou a esperar no meio da amostra
        tr.observe(&snap(vec![agente("a", AgentStatus::Waiting, t0 + 90_000)]), t0 + 120_000);
        tr.observe(&snap(vec![agente("a", AgentStatus::Waiting, t0 + 90_000)]), t0 + 150_000);
        tr.observe(&snap(vec![agente("a", AgentStatus::Idle, t0 + 160_000)]), t0 + 170_000);
        let d = tr.dia(&day_key_of(t0), t0 + 170_000).unwrap();
        assert_eq!(d.totals.ms.working, 90_000.);
        assert_eq!(d.totals.ms.waiting, 70_000.);
        assert_eq!(d.totals.ms.idle, 10_000.);
        assert_eq!(d.totals.waits, 1);
        assert_eq!(d.waits[0].ms, 70_000);
        assert_eq!(d.totals.sessions, 1);
        assert_eq!(d.rooms[0].name, "Sala");
        assert_eq!(d.wait_wall_ms, 70_000);
    }

    #[test]
    fn arquivo_ida_e_volta() {
        let mut d = DayData::novo("2026-11-30");
        d.hours.insert(HOUR_MS * 10, HourBucket { t: HOUR_MS * 10, ms: StatusMs { working: 5.0, ..Default::default() }, ..Default::default() });
        d.waits.push(WaitRecord { agent_id: "a".into(), agent_name: "Ana".into(), room_id: "/s".into(), account: "c".into(), start: 1, end: 5000, reason: None, open: false });
        let de_volta = DayData::from_file(&d.to_file(), "2026-11-30").unwrap();
        assert_eq!(de_volta.hours[&(HOUR_MS * 10)].ms.working, 5.0);
        assert_eq!(de_volta.waits.len(), 1);
    }
}
