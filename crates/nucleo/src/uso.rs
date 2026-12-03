//! O uso das contas (port de `server/accounts/usage.ts` e `statusline.ts`): as janelas de 5 horas e da semana, de duas
//! fontes que não chamam API nenhuma: o cache do /usage que o Claude Code guarda no `.claude.json`
//! (`cachedUsageUtilization`) e os arquivos do tap de statusline (`<pasta de uso>/<conta>.json`). Fica o mais recente;
//! janela que já reiniciou sai; com mais de 30 min, "desatualizado".

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::tipos::{AccountUsage, Ms, UsageStatus, UsageWindow};

pub const STALE_AFTER_MS: Ms = 30 * 60_000;
const MAX_FILE_BYTES: u64 = 64 * 1024;

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}

/// Data ISO, epoch em ms ou em segundos -> epoch ms.
pub fn to_epoch_ms(v: &Value) -> Option<Ms> {
    match v {
        Value::Number(n) => {
            let x = n.as_f64()?;
            Some(if x < 1e12 { (x * 1000.).round() as Ms } else { x.round() as Ms })
        }
        Value::String(s) if !s.trim().is_empty() => chrono::DateTime::parse_from_rfc3339(s.trim()).ok().map(|d| d.timestamp_millis()),
        _ => None,
    }
}

fn janela(raw: Option<&Value>) -> Option<UsageWindow> {
    let r = raw?.as_object()?;
    let u = num(r.get("utilization")?)?;
    let resets = r.get("resets_at").or_else(|| r.get("resetsAt")).and_then(to_epoch_ms);
    Some(UsageWindow { utilization: u.clamp(0., 100.), resets_at: resets })
}

/// As janelas no formato do Claude Code (`{five_hour: {utilization, resets_at}, seven_day: …}`).
pub fn usage_from_windows(raw: &Value, source: &str, fetched_at: Ms) -> Option<AccountUsage> {
    let u = AccountUsage {
        five_hour: janela(raw.get("five_hour")),
        seven_day: janela(raw.get("seven_day")),
        seven_day_opus: janela(raw.get("seven_day_opus")),
        seven_day_sonnet: janela(raw.get("seven_day_sonnet")),
        source: source.to_string(),
        no_quota: false,
        fetched_at,
    };
    (u.five_hour.is_some() || u.seven_day.is_some() || u.seven_day_opus.is_some() || u.seven_day_sonnet.is_some()).then_some(u)
}

/// `cachedUsageUtilization` do `.claude.json` (`{fetchedAtMs, utilization: {...}}`).
pub fn usage_from_cache(c: &Value) -> Option<AccountUsage> {
    let fetched = c.get("fetchedAtMs").or_else(|| c.get("fetchedAt")).and_then(to_epoch_ms)?;
    usage_from_windows(c.get("utilization")?, "cache", fetched)
}

/// Janelas que já reiniciaram saem (os números delas não valem mais).
pub fn rollover(u: &AccountUsage, now: Ms) -> AccountUsage {
    let tira = |w: &Option<UsageWindow>| w.clone().filter(|w| w.resets_at.is_none_or(|r| r > now));
    AccountUsage { five_hour: tira(&u.five_hour), seven_day: tira(&u.seven_day), seven_day_opus: tira(&u.seven_day_opus), seven_day_sonnet: tira(&u.seven_day_sonnet), ..u.clone() }
}

/// O que mostrar dos números de várias fontes: o mais recente, com as janelas vencidas tiradas.
pub fn view(fontes: &[AccountUsage], now: Ms) -> (Option<AccountUsage>, UsageStatus) {
    let Some(best) = fontes.iter().max_by_key(|u| u.fetched_at) else { return (None, UsageStatus::Disabled) };
    let st = if now - best.fetched_at > STALE_AFTER_MS { UsageStatus::Stale } else { UsageStatus::Ok };
    (Some(rollover(best, now)), st)
}

/// Um arquivo do tap de statusline.
#[derive(Clone, Debug, PartialEq)]
pub struct ArquivoDoTap {
    pub account_id: Option<String>,
    pub config_dir: Option<String>,
    pub usage: AccountUsage,
}

pub fn ler_arquivo_do_tap(raw: &str, now: Ms, mtime: Option<Ms>) -> Option<ArquivoDoTap> {
    let j: Value = serde_json::from_str(raw).ok()?;
    let r = j.as_object()?;
    let fetched = r.get("fetchedAt").and_then(to_epoch_ms).or(mtime)?;
    let mut usage = usage_from_windows(&j, "statusline", now.min(fetched))?;
    usage.source = "statusline".into();
    let s = |k: &str| r.get(k).and_then(|v| v.as_str()).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Some(ArquivoDoTap { account_id: s("accountId"), config_dir: s("configDir"), usage })
}

/// Lê `<pasta>/*.json` com cache por arquivo (só reinterpreta o que mudou de tamanho ou data).
#[derive(Debug, Default)]
pub struct LeitorDoTap {
    pub dir: Option<PathBuf>,
    cache: HashMap<PathBuf, (u64, Ms, Option<ArquivoDoTap>)>,
}

impl LeitorDoTap {
    pub fn novo(dir: Option<PathBuf>) -> Self {
        LeitorDoTap { dir, cache: HashMap::new() }
    }

    pub fn ler(&mut self, now: Ms) -> Vec<ArquivoDoTap> {
        let Some(dir) = &self.dir else { return Vec::new() };
        let Ok(rd) = std::fs::read_dir(dir) else {
            self.cache.clear();
            return Vec::new();
        };
        let mut vistos = std::collections::HashSet::new();
        let mut out = Vec::new();
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if !m.is_file() {
                continue;
            }
            let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as Ms).unwrap_or(0);
            vistos.insert(p.clone());
            if let Some((t, mt, a)) = self.cache.get(&p) {
                if *t == m.len() && *mt == mtime {
                    out.extend(a.clone());
                    continue;
                }
            }
            let a = if m.len() > MAX_FILE_BYTES { None } else { std::fs::read_to_string(&p).ok().and_then(|t| ler_arquivo_do_tap(&t, now, Some(mtime))) };
            out.extend(a.clone());
            self.cache.insert(p, (m.len(), mtime, a));
        }
        self.cache.retain(|p, _| vistos.contains(p));
        out
    }
}

/// O arquivo do tap é desta conta? Pela pasta (o config dir); senão pelo id.
pub fn arquivo_casa(f: &ArquivoDoTap, conta_id: &str, conta_dir: &str, todas_dirs: &[String]) -> bool {
    if let Some(d) = &f.config_dir {
        let sep = crate::js::SEPARADORES;
        let d = d.trim_end_matches(sep);
        if d == conta_dir.trim_end_matches(sep) {
            return true;
        }
        // mesmo nome de pasta mas caminho diferente: só vale se nenhuma outra conta tiver esse caminho
        if todas_dirs.iter().any(|o| o.trim_end_matches(sep) == d) {
            return false;
        }
        return Path::new(d).file_name().and_then(|n| n.to_str()) == Some(conta_id);
    }
    f.account_id.as_deref() == Some(conta_id)
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn cache_do_claude_json_e_rollover() {
        let c = json!({"fetchedAtMs": 1_000_000, "utilization": {"five_hour": {"utilization": 11, "resets_at": "1970-01-01T00:20:00Z"}, "seven_day": {"utilization": 30, "resets_at": 9_999_999_999i64}}});
        let u = usage_from_cache(&c).unwrap();
        assert_eq!(u.five_hour.as_ref().unwrap().utilization, 11.);
        assert_eq!(u.five_hour.as_ref().unwrap().resets_at, Some(1_200_000));
        let (v, st) = view(&[u], 1_300_000);
        let v = v.unwrap();
        assert!(v.five_hour.is_none());
        assert!(v.seven_day.is_some());
        assert_eq!(st, UsageStatus::Ok);
    }

    #[test]
    fn arquivo_do_tap() {
        let f = ler_arquivo_do_tap(r#"{"accountId": ".claude-empresa", "configDir": "/home/x/.claude-empresa", "fetchedAt": 1790000000000, "five_hour": {"utilization": 42, "resets_at": 1790003600}}"#, 1790000000000, None).unwrap();
        assert!(arquivo_casa(&f, ".claude-empresa", "/home/x/.claude-empresa", &[]));
        assert!(!arquivo_casa(&f, ".claude", "/home/x/.claude", &["/home/x/.claude".into()]));
        assert_eq!(f.usage.five_hour.unwrap().resets_at, Some(1790003600000));
    }
}
