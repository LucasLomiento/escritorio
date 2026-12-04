//! Contas do Claude Code (um config dir por conta) e os metadados delas. Port de `server/accounts/detect.ts` e do
//! mínimo de `server/accounts/service.ts` (a lista de contas; o uso/limites do plano fica para depois).
//!
//! Privacidade (como no app original): do `.claude.json` só se lê o e-mail e a organização do perfil e o cache de uso;
//! dos arquivos de shell, só as linhas `alias X='... claude ...'`. Credenciais nunca são lidas.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::js::{self, re};
use crate::tipos::{AccountInfo, UsageStatus};

/// Variáveis de ambiente usadas na detecção (um retrato de `std::env::vars()`, ou o que o teste montar).
pub type Ambiente = HashMap<String, String>;

pub fn ambiente_do_processo() -> Ambiente {
    std::env::vars().collect()
}

/// A pasta do usuário: `$HOME`; no Windows, sem ele (ou com um caminho que não é do Windows, como o `/c/Users/...` de um
/// shell do MSYS), `%USERPROFILE%`.
pub fn casa_do_ambiente(ambiente: &Ambiente) -> String {
    let valida = |v: &&String| js::e_absoluto(v);
    let home = ambiente.get("HOME").filter(valida);
    let perfil = if cfg!(windows) { ambiente.get("USERPROFILE").filter(valida) } else { None };
    home.or(perfil).cloned().unwrap_or_else(|| js::SEP.to_string())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DetectedAccount {
    pub id: String,
    /// Caminho para exibição (no Docker, o do host, vindo de ESCRITORIO_ACCOUNTS).
    pub config_dir: String,
    pub short: String,
    pub name: String,
    pub email: Option<String>,
    pub organization: Option<String>,
    pub plan: Option<String>,
    pub color: String,
    pub cached_usage: Option<Value>,
}

/// Paleta fixa e bem distinta, atribuída na ordem estável das contas.
pub const ACCOUNT_COLORS: [&str; 5] = ["#f08a3c", "#4aa8e8", "#5cc97b", "#a77bf3", "#f06fa0"];

const RC_FILES: [&str; 4] = [".zshrc", ".bashrc", ".zprofile", ".bash_profile"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaudeAlias {
    /// Nome do alias, como digitado no shell (ex.: "d").
    pub name: String,
    /// Pasta absoluta da variável do alias (CLAUDE_CONFIG_DIR); None = conta padrão ($HOME/.claude).
    pub config_dir: Option<String>,
}

fn split_list(v: Option<&String>) -> Vec<String> {
    v.map(|v| v.split(',').map(|s| js::trim(s).to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
}

static HOME_VAR: LazyLock<Regex> = LazyLock::new(|| re(r"\$\{HOME\}|\$HOME\b", "g"));

/// Expande `~`, `$HOME` e `${HOME}` e devolve o caminho absoluto sem barra final.
pub fn expand_home(p: &str, home: &str) -> String {
    let t = js::trim(p);
    // `^~(?=\/|$)`
    let t = match t.strip_prefix('~') {
        Some(resto) if resto.is_empty() || resto.starts_with(js::SEPARADORES) => format!("{home}{resto}"),
        _ => t.to_string(),
    };
    let expanded = HOME_VAR.replace_all(&t, regex::NoExpand(home));
    js::resolve(&expanded)
}

fn is_dir(p: &Path) -> bool {
    p.is_dir()
}

fn is_file(p: &Path) -> bool {
    p.is_file()
}

/// A pasta é do Codex (um CODEX_HOME)? Só marcas que o Claude Code nunca grava, conferidas pela existência.
/// Com `projects/` é sempre do Claude Code.
pub fn is_codex_home(p: &Path) -> bool {
    if is_dir(&p.join("projects")) {
        return false;
    }
    if is_dir(&p.join("thread-writer-locks")) || is_dir(&p.join("archived_sessions")) {
        return true;
    }
    if is_file(&p.join("config.toml")) || is_file(&p.join("auth.json")) {
        return true;
    }
    let Ok(rd) = fs::read_dir(p.join("sessions")) else { return false };
    rd.flatten().any(|e| e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name().to_str().is_some_and(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit())))
}

/// Tem a cara de um config dir do Claude Code (`projects/` ou `sessions/`), sem olhar se é do Codex.
fn has_claude_layout(p: &Path) -> bool {
    is_dir(&p.join("projects")) || is_dir(&p.join("sessions"))
}

/// Config dir do Claude Code: `projects/` ou `sessions/`, e não é uma pasta do Codex.
pub fn is_claude_dir(p: &Path) -> bool {
    has_claude_layout(p) && !is_codex_home(p)
}

pub fn is_default_dir(dir: &str, home: &str) -> bool {
    js::resolve(dir) == js::resolve(&format!("{home}/.claude"))
}

/// Override vindo de ESCRITORIO_ACCOUNTS (só os objetos; os do Codex ficam de fora).
pub fn parse_account_overrides(raw: Option<&String>) -> Vec<serde_json::Map<String, Value>> {
    let Some(raw) = raw.filter(|r| !js::trim(r).is_empty()) else { return Vec::new() };
    let Ok(Value::Array(lista)) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
    lista.into_iter().filter_map(|o| if let Value::Object(m) = o { Some(m) } else { None }).collect()
}

fn claude_overrides(env: &Ambiente) -> Vec<serde_json::Map<String, Value>> {
    parse_account_overrides(env.get("ESCRITORIO_ACCOUNTS")).into_iter().filter(|o| matches!(o.get("provider"), None | Some(Value::Null)) || o.get("provider").and_then(Value::as_str) == Some("claude")).collect()
}

/// Config dirs observados. ESCRITORIO_CLAUDE_DIRS (lista separada por vírgula) substitui tudo; senão: `$HOME/.claude*`
/// com `projects/` ou `sessions/`, mais CLAUDE_CONFIG_DIR e os `mountDir` de ESCRITORIO_ACCOUNTS que existirem.
/// Pastas do Codex ficam de fora. Ordem: a conta padrão primeiro, depois alfabética.
pub fn discover_claude_dirs(env: &Ambiente, home: &str) -> Vec<String> {
    scan_claude_dirs(env, home).0
}

/// Pastas que a descoberta encontrou (ou recebeu) e recusou por serem do Codex.
pub fn codex_dirs_refused(env: &Ambiente, home: &str) -> Vec<String> {
    scan_claude_dirs(env, home).1
}

fn unique(list: Vec<String>) -> Vec<String> {
    let mut vistos = HashSet::new();
    list.into_iter().filter(|x| vistos.insert(x.clone())).collect()
}

fn scan_claude_dirs(env: &Ambiente, home: &str) -> (Vec<String>, Vec<String>) {
    let mut codex: Vec<String> = Vec::new();
    let mut not_codex = |p: &str| {
        if !is_codex_home(Path::new(p)) {
            return true;
        }
        codex.push(p.to_string());
        false
    };
    let over = split_list(env.get("ESCRITORIO_CLAUDE_DIRS"));
    if !over.is_empty() {
        let dirs = unique(over.iter().map(|p| expand_home(p, home)).collect());
        let dirs: Vec<String> = dirs.into_iter().filter(|d| not_codex(d)).collect();
        return (dirs, codex);
    }
    let mut found: Vec<String> = Vec::new();
    if let Ok(nomes) = crate::registro::nomes_ordenados(Path::new(home)) {
        for nome in nomes {
            let Some(n) = nome.to_str() else { continue };
            if !n.starts_with(".claude") {
                continue;
            }
            let p = Path::new(home).join(n);
            let Ok(meta) = fs::symlink_metadata(&p) else { continue };
            if !meta.is_dir() && !meta.file_type().is_symlink() {
                continue;
            }
            let ps = p.to_string_lossy().into_owned();
            if has_claude_layout(&p) && not_codex(&ps) {
                found.push(ps);
            }
        }
    }
    for p in split_list(env.get("CLAUDE_CONFIG_DIR")) {
        let abs = expand_home(&p, home);
        if is_dir(Path::new(&abs)) && not_codex(&abs) {
            found.push(abs);
        }
    }
    for o in claude_overrides(env) {
        let Some(m) = o.get("mountDir").and_then(Value::as_str) else { continue };
        if has_claude_layout(Path::new(m)) && not_codex(m) {
            found.push(expand_home(m, home));
        }
    }
    let mut dirs = unique(found.iter().map(|p| expand_home(p, home)).collect());
    dirs.sort_by(|a, b| {
        let da = if is_default_dir(a, home) { 0 } else { 1 };
        let db = if is_default_dir(b, home) { 0 } else { 1 };
        da.cmp(&db).then_with(|| js::compara_como_locale(a, b))
    });
    let codex = unique(codex.iter().map(|p| expand_home(p, home)).collect());
    (dirs, codex)
}

static ALIAS_RE: LazyLock<Regex> = LazyLock::new(|| re(r#"^\s*alias\s+([A-Za-z0-9_][A-Za-z0-9_.-]*)=(?:'([^']*)'|"((?:[^"\\]|\\.)*)")\s*(?:#.*)?$"#, ""));
// No TS: `claude(?=$|[\s;&|)])`; aqui o caractere seguinte é consumido (só importa se casa).
static INVOKES_CLAUDE: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|[\s;&|(])(?:[\w.~/-]*\/)?claude(?:$|[\s;&|)])", ""));
static DIR_CLAUDE: LazyLock<Regex> = LazyLock::new(|| re(r#"\bCLAUDE_CONFIG_DIR=(?:"([^"]*)"|'([^']*)'|([^\s;&|]+))"#, ""));
static BARRA_ESCAPE: LazyLock<Regex> = LazyLock::new(|| re(r"\\(.)", "g"));
static NL: LazyLock<Regex> = LazyLock::new(|| re(r"\r?\n", ""));

/// Aliases de shell que invocam o `claude`, com a pasta da conta (CLAUDE_CONFIG_DIR). Só linhas `alias NOME='...'`.
pub fn parse_claude_aliases(text: &str, home: &str) -> Vec<ClaudeAlias> {
    let mut out = Vec::new();
    for line in NL.split(text) {
        let Some(m) = ALIAS_RE.captures(line) else { continue };
        let body = match (m.get(2), m.get(3)) {
            (Some(b), _) => b.as_str().to_string(),
            (None, Some(b)) => BARRA_ESCAPE.replace_all(b.as_str(), "${1}").into_owned(),
            _ => String::new(),
        };
        if !INVOKES_CLAUDE.is_match(&body) {
            continue;
        }
        let raw = DIR_CLAUDE.captures(&body).and_then(|d| d.get(1).or(d.get(2)).or(d.get(3)).map(|x| x.as_str().to_string()));
        out.push(ClaudeAlias { name: m[1].to_string(), config_dir: raw.filter(|r| !r.is_empty()).map(|r| expand_home(&r, home)) });
    }
    out
}

/// Lê os aliases do `claude` dos arquivos de inicialização do shell do usuário.
pub fn read_shell_aliases(home: &str) -> Vec<ClaudeAlias> {
    let mut out = Vec::new();
    for f in RC_FILES {
        if let Ok(b) = fs::read(Path::new(home).join(f)) {
            out.extend(parse_claude_aliases(&String::from_utf8_lossy(&b), home));
        }
    }
    out
}

/// O atalho de cada conta: o alias mais curto (até 3 caracteres); empate = o primeiro declarado. Alias sem pasta é da
/// conta padrão. Em maiúsculas.
pub fn shortcuts_by_dir(aliases: &[ClaudeAlias], home: &str) -> HashMap<String, String> {
    let default_dir = js::resolve(&format!("{home}/.claude"));
    let mut best: HashMap<String, String> = HashMap::new();
    for a in aliases {
        if js::len16(&a.name) > 3 {
            continue;
        }
        let dir = a.config_dir.clone().unwrap_or_else(|| default_dir.clone());
        match best.get(&dir) {
            Some(cur) if js::len16(&a.name) >= js::len16(cur) => {}
            _ => {
                best.insert(dir, a.name.clone());
            }
        }
    }
    best.into_iter().map(|(d, n)| (d, n.to_uppercase())).collect()
}

fn texto(v: Option<&Value>) -> Option<String> {
    let s = js::trim(v?.as_str()?);
    (!s.is_empty()).then(|| s.to_string())
}

static ORG_GENERICA: LazyLock<Regex> = LazyLock::new(|| re(r"^(.+?)['’]s organi[sz]ation$", "i"));

/// Nome de organização que vale exibir (o gerado para contas pessoais, "<e-mail>'s Organization", fica de fora).
pub fn meaningful_organization(organization: Option<&str>, email: Option<&str>) -> Option<String> {
    let org = organization.filter(|o| !o.is_empty())?;
    if let Some(m) = ORG_GENERICA.captures(js::trim(org)) {
        let dono = js::trim(&m[1]);
        if email.is_none_or(|e| dono.to_lowercase() == js::trim(e).to_lowercase()) || m[1].contains('@') {
            return None;
        }
    }
    Some(org.to_string())
}

#[derive(Clone, Debug, Default)]
struct GlobalConfigInfo {
    email: Option<String>,
    organization: Option<String>,
    cached_usage: Option<Value>,
}

/// Lê do config global do Claude Code (`$HOME/.claude.json` para a conta padrão, `<dir>/.claude.json` para as demais)
/// só a identificação da conta e o cache de uso.
fn read_global_config(dir: &str, home: &str) -> GlobalConfigInfo {
    let candidatos: Vec<PathBuf> =
        if is_default_dir(dir, home) { vec![Path::new(home).join(".claude.json"), Path::new(dir).join(".claude.json")] } else { vec![Path::new(dir).join(".claude.json")] };
    let mut fallback: Option<GlobalConfigInfo> = None;
    for file in candidatos {
        let Ok(b) = fs::read(&file) else { continue };
        let Ok(j) = serde_json::from_str::<Value>(&String::from_utf8_lossy(&b)) else { continue };
        let profile = j.get("oauthAccount").filter(|p| p.is_object() || p.is_array());
        let cache = j.get("cachedUsageUtilization").filter(|c| c.is_object() || c.is_array()).cloned();
        let email = texto(profile.and_then(|p| p.get("emailAddress")));
        let organization = meaningful_organization(texto(profile.and_then(|p| p.get("organizationName"))).as_deref(), email.as_deref());
        let info = GlobalConfigInfo { email, organization, cached_usage: cache };
        if profile.is_some() {
            return info;
        }
        fallback.get_or_insert(info);
    }
    fallback.unwrap_or_default()
}

fn match_override<'a>(overrides: &'a [serde_json::Map<String, Value>], id: &str, dir: &str, home: &str) -> Option<&'a serde_json::Map<String, Value>> {
    let norm = |k: &str, o: &serde_json::Map<String, Value>| o.get(k).and_then(Value::as_str).filter(|p| !js::trim(p).is_empty()).map(|p| expand_home(p, home));
    overrides
        .iter()
        .find(|o| o.get("id").and_then(Value::as_str) == Some(id))
        .or_else(|| overrides.iter().find(|o| norm("mountDir", o).as_deref() == Some(dir)))
        .or_else(|| overrides.iter().find(|o| norm("configDir", o).as_deref() == Some(dir)))
}

/// Ids das contas (basename do dir), desambiguados se dois dirs tiverem o mesmo nome.
pub fn account_ids(dirs: &[String]) -> Vec<String> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    dirs.iter()
        .map(|d| {
            let base = js::basename(d);
            let base = if base.is_empty() { d.clone() } else { base.to_string() };
            let n = seen.get(&base).copied().unwrap_or(0) + 1;
            seen.insert(base.clone(), n);
            if n == 1 { base } else { format!("{base}~{n}") }
        })
        .collect()
}

/// Uma conta por config dir, NA MESMA ORDEM de `dirs`.
pub fn detect_accounts(dirs: &[String], home: &str, env: &Ambiente) -> Vec<DetectedAccount> {
    let overrides = claude_overrides(env);
    let shortcuts = shortcuts_by_dir(&read_shell_aliases(home), home);
    let ids = account_ids(dirs);
    struct Parcial<'a> {
        dir: String,
        id: String,
        ov: Option<&'a serde_json::Map<String, Value>>,
        cfg: GlobalConfigInfo,
        short: Option<String>,
    }
    let partial: Vec<Parcial> = dirs
        .iter()
        .zip(ids)
        .map(|(dir, id)| {
            let ov = match_override(&overrides, &id, &js::resolve(dir), home);
            let cfg = read_global_config(dir, home);
            let short = texto(ov.and_then(|o| o.get("short"))).map(|s| js::corta16(&s, 3).to_string()).or_else(|| shortcuts.get(&js::resolve(dir)).cloned());
            Parcial { dir: dir.clone(), id, ov, cfg, short }
        })
        .collect();
    // Contas sem atalho detectado recebem A, B, C... (sem colidir com os atalhos já usados).
    let mut used: HashSet<String> = partial.iter().filter_map(|p| p.short.clone()).filter(|s| !s.is_empty()).collect();
    let mut next = 0u8;
    let mut fallback_short = || {
        while next < 26 {
            let letter = ((b'A' + next) as char).to_string();
            next += 1;
            if used.insert(letter.clone()) {
                return letter;
            }
        }
        "?".to_string()
    };
    partial
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let short = p.short.clone().filter(|s| !s.is_empty()).unwrap_or_else(&mut fallback_short);
            let ov = |k: &str| texto(p.ov.and_then(|o| o.get(k)));
            let email = ov("email").or(p.cfg.email.clone());
            let organization = meaningful_organization(ov("organization").or(p.cfg.organization.clone()).as_deref(), email.as_deref());
            DetectedAccount {
                id: p.id.clone(),
                config_dir: ov("configDir").unwrap_or(p.dir.clone()),
                name: ov("name").unwrap_or_else(|| trf!("Conta {short}", short)),
                color: ov("color").unwrap_or_else(|| ACCOUNT_COLORS[i % ACCOUNT_COLORS.len()].to_string()),
                short,
                email,
                organization,
                plan: ov("plan"),
                cached_usage: p.ov.and_then(|o| o.get("cachedUsage")).filter(|v| !v.is_null()).cloned().or(p.cfg.cached_usage.clone()),
            }
        })
        .collect()
}

/// Uma conta observada.
#[derive(Clone, Debug, PartialEq)]
pub struct ContaEntry {
    pub id: String,
    /// Config dir lido por este processo.
    pub dir: PathBuf,
    pub detected: DetectedAccount,
}

/// As contas do Claude Code (o `AccountsService` do TS, sem o uso do plano).
#[derive(Debug, Default)]
pub struct Contas {
    dirs: Vec<String>,
    home: String,
    env: Ambiente,
    list: Vec<ContaEntry>,
    /// Os arquivos do tap de statusline (ESCRITORIO_USAGE_DIR ou ~/.escritorio/usage; só lidos).
    tap: crate::uso::LeitorDoTap,
}

impl Contas {
    pub fn new(dirs: Vec<String>, home: String, env: Ambiente) -> Self {
        let pasta_uso = std::env::var("ESCRITORIO_USAGE_DIR").ok().filter(|s| !s.trim().is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(&home).join(".escritorio").join("usage"));
        let mut c = Self { dirs, home, env, list: Vec::new(), tap: crate::uso::LeitorDoTap::novo(Some(pasta_uso)) };
        c.refresh();
        c
    }

    /// Relê os metadados (barato: dois ou três JSONs pequenos). Devolve true se algo mudou.
    pub fn refresh(&mut self) -> bool {
        let detected = detect_accounts(&self.dirs, &self.home, &self.env);
        let next: Vec<ContaEntry> = self.dirs.iter().zip(detected).map(|(dir, d)| ContaEntry { id: d.id.clone(), dir: PathBuf::from(dir), detected: d }).collect();
        let sem_uso = |l: &[ContaEntry]| l.iter().map(|e| DetectedAccount { cached_usage: None, ..e.detected.clone() }).collect::<Vec<_>>();
        let changed = sem_uso(&next) != sem_uso(&self.list);
        self.list = next;
        changed
    }

    pub fn entries(&self) -> &[ContaEntry] {
        &self.list
    }

    pub fn find(&self, id: &str) -> Option<&ContaEntry> {
        self.list.iter().find(|e| e.id == id)
    }

    pub fn id_for_dir(&self, dir: &str) -> Option<&str> {
        let abs = js::resolve(dir);
        self.list.iter().find(|e| js::resolve(&e.dir.to_string_lossy()) == abs).map(|e| e.id.as_str())
    }

    /// As contas com o uso de cada uma (o cache do /usage no `.claude.json` e o tap de statusline, o mais recente).
    pub fn list_com_uso(&mut self, now: crate::tipos::Ms) -> Vec<AccountInfo> {
        let arquivos = self.tap.ler(now);
        let dirs: Vec<String> = self.list.iter().map(|e| e.detected.config_dir.clone()).collect();
        let mut out = self.list();
        for (info, e) in out.iter_mut().zip(self.list.iter()) {
            let mut fontes = Vec::new();
            if let Some(u) = e.detected.cached_usage.as_ref().and_then(crate::uso::usage_from_cache) {
                fontes.push(u);
            }
            let outras: Vec<String> = dirs.iter().filter(|d| **d != e.detected.config_dir).cloned().collect();
            if let Some(f) = arquivos.iter().filter(|f| crate::uso::arquivo_casa(f, &e.id, &e.detected.config_dir, &outras)).max_by_key(|f| f.usage.fetched_at) {
                fontes.push(f.usage.clone());
            }
            let (u, st) = crate::uso::view(&fontes, now);
            info.usage = u;
            info.usage_status = st;
        }
        out
    }

    /// Contas no formato do protocolo (sem a contagem de sessões, que o escritório preenche; uso desligado).
    pub fn list(&self) -> Vec<AccountInfo> {
        self.list
            .iter()
            .map(|e| {
                let d = &e.detected;
                AccountInfo {
                    id: e.id.clone(),
                    provider: None,
                    short: d.short.clone(),
                    name: d.name.clone(),
                    email: d.email.clone(),
                    organization: d.organization.clone(),
                    plan: d.plan.clone(),
                    color: d.color.clone(),
                    config_dir: d.config_dir.clone(),
                    sessions: 0,
                    usage: None,
                    usage_status: UsageStatus::Disabled,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes::PastaTemp;
    use serde_json::json;

    const H: &str = "/Users/fulano";

    fn amb(pares: &[(&str, &str)]) -> Ambiente {
        pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn al(name: &str, dir: Option<&str>) -> ClaudeAlias {
        ClaudeAlias { name: name.into(), config_dir: dir.map(String::from) }
    }

    // aliases de shell
    #[test]
    fn so_linhas_alias_que_invocam_o_claude_com_config_dir_expandido() {
        let rc = [
            "export OPENAI_API_KEY=\"sk-segredo\"",
            "alias ll='ls -la'",
            "alias claude2='CLAUDE_CONFIG_DIR=\"$HOME/.claude-conta2\" claude --permission-mode auto'",
            "alias c='claude --permission-mode auto'",
            "alias f='claude --permission-mode auto --agent frinus'",
            "alias d='CLAUDE_CONFIG_DIR=\"$HOME/.claude-conta2\" claude --permission-mode auto'",
            "alias e=\"CLAUDE_CONFIG_DIR=~/.claude-trabalho/ claude\"",
            "alias sq='claude-squad'",
            "  # alias x='claude'",
            "alias w='cd ~/.claude && ls'",
        ]
        .join("\n");
        let c2 = js::resolve(&format!("{H}/.claude-conta2"));
        assert_eq!(
            parse_claude_aliases(&rc, H),
            [al("claude2", Some(&c2)), al("c", None), al("f", None), al("d", Some(&c2)), al("e", Some(&js::resolve(&format!("{H}/.claude-trabalho"))))]
        );
    }

    #[test]
    fn prefere_o_alias_mais_curto_e_usa_maiuscula() {
        let c2 = js::resolve(&format!("{H}/.claude-conta2"));
        let m = shortcuts_by_dir(&[al("claude2", Some(&c2)), al("c", None), al("f", None), al("d", Some(&c2))], H);
        assert_eq!(m.get(&js::resolve(&format!("{H}/.claude"))).map(String::as_str), Some("C"));
        assert_eq!(m.get(&c2).map(String::as_str), Some("D"));
    }

    #[test]
    fn ids_desambiguados_quando_dois_dirs_tem_o_mesmo_basename() {
        assert_eq!(account_ids(&["/a/.claude".into(), "/b/.claude".into(), "/c/.claude-x".into()]), [".claude", ".claude~2", ".claude-x"]);
    }

    fn casa() -> (PastaTemp, String) {
        let tmp = PastaTemp::nova();
        let home = tmp.dir.to_string_lossy().into_owned();
        fs::create_dir_all(tmp.dir.join(".claude/projects")).unwrap();
        fs::create_dir_all(tmp.dir.join(".claude-conta2/sessions")).unwrap();
        fs::create_dir_all(tmp.dir.join(".claude-vazio")).unwrap();
        fs::write(tmp.dir.join(".claude.json"), "{}").unwrap();
        fs::write(tmp.dir.join(".zshrc"), "alias c='claude'\nalias d='CLAUDE_CONFIG_DIR=\"$HOME/.claude-conta2\" claude'\nexport TOKEN=nao-leia\n").unwrap();
        (tmp, home)
    }

    // detecção de contas
    #[test]
    fn descobre_home_claude_com_projects_ou_sessions_padrao_primeiro() {
        let (tmp, home) = casa();
        assert_eq!(discover_claude_dirs(&amb(&[]), &home), [js::resolve(&format!("{home}/.claude")), js::resolve(&format!("{home}/.claude-conta2"))]);
        let extra = format!("{home}/outra");
        fs::create_dir(&extra).unwrap();
        assert!(discover_claude_dirs(&amb(&[("CLAUDE_CONFIG_DIR", &extra)]), &home).contains(&js::resolve(&extra)));
        assert_eq!(discover_claude_dirs(&amb(&[("ESCRITORIO_CLAUDE_DIRS", " /x/a , ~/b ")]), &home), [js::resolve("/x/a"), js::resolve(&format!("{home}/b"))]);
        drop(tmp);
    }

    #[test]
    fn pasta_do_codex_nao_vira_conta_do_claude_code_por_nenhum_caminho() {
        let (tmp, home) = casa();
        let h = &tmp.dir;
        let codex = h.join(".codex");
        fs::create_dir_all(codex.join("sessions/2026/10/09")).unwrap();
        fs::create_dir_all(codex.join("thread-writer-locks")).unwrap();
        fs::write(codex.join("config.toml"), "model = \"x\"\n").unwrap();
        fs::write(codex.join("auth.json"), "{}").unwrap();
        let disfarcado = h.join(".claude-codex");
        fs::create_dir_all(disfarcado.join("sessions/2026")).unwrap();
        for marca in ["thread-writer-locks", "archived_sessions", "config.toml", "auth.json", "sessions/2026"] {
            let p = h.join(format!("codex-{}", marca.replace('/', "-")));
            if marca.contains('.') {
                fs::create_dir_all(p.join("sessions")).unwrap();
                fs::write(p.join(marca), "").unwrap();
            } else {
                fs::create_dir_all(p.join(marca)).unwrap();
            }
            assert!(is_codex_home(&p), "{marca}");
            assert!(!is_claude_dir(&p), "{marca}");
        }
        fs::write(h.join(".claude-conta2/sessions/123.json"), "{}").unwrap();
        for p in [h.join(".claude"), h.join(".claude-conta2")] {
            assert!(is_claude_dir(&p));
        }
        let misto = h.join(".claude-misto");
        fs::create_dir_all(misto.join("projects")).unwrap();
        fs::write(misto.join("config.toml"), "").unwrap();
        assert!(!is_codex_home(&misto));
        assert!(!is_codex_home(&h.join("nao-existe")));
        assert!(!is_codex_home(&h.join(".claude-vazio")));

        let s = |p: &Path| p.to_string_lossy().into_owned();
        assert_eq!(discover_claude_dirs(&amb(&[]), &home), [js::resolve(&format!("{home}/.claude")), js::resolve(&format!("{home}/.claude-conta2")), s(&misto)]);
        assert_eq!(codex_dirs_refused(&amb(&[]), &home), [s(&disfarcado)]);
        let env = amb(&[("CLAUDE_CONFIG_DIR", &s(&codex))]);
        assert!(!discover_claude_dirs(&env, &home).contains(&s(&codex)));
        assert_eq!(codex_dirs_refused(&env, &home), [s(&disfarcado), s(&codex)]);
        let env = amb(&[("ESCRITORIO_CLAUDE_DIRS", "~/.claude,~/.codex,/x/a")]);
        assert_eq!(discover_claude_dirs(&env, &home), [js::resolve(&format!("{home}/.claude")), js::resolve("/x/a")]);
        assert_eq!(codex_dirs_refused(&env, &home), [s(&codex)]);
        let env = amb(&[("ESCRITORIO_ACCOUNTS", &json!([{ "id": ".codex", "mountDir": s(&codex) }]).to_string())]);
        assert!(!discover_claude_dirs(&env, &home).contains(&s(&codex)));
    }

    #[test]
    fn le_so_os_campos_permitidos_do_claude_json_atalhos_e_cores() {
        let (tmp, home) = casa();
        fs::write(
            tmp.dir.join(".claude.json"),
            json!({
                "oauthAccount": { "emailAddress": "a@empresa.com", "organizationName": "Empresa", "displayName": "A", "billingType": "x", "accountUuid": "nao" },
                "mcpServers": { "s": { "env": { "SECRET": "nao-pode-vazar" } } },
            })
            .to_string(),
        )
        .unwrap();
        let cache = json!({ "fetchedAtMs": 1000, "utilization": { "five_hour": { "utilization": 10, "resets_at": null } } });
        fs::write(tmp.dir.join(".claude-conta2/.claude.json"), json!({ "oauthAccount": { "emailAddress": "b@pessoal.com" }, "cachedUsageUtilization": cache }).to_string()).unwrap();
        let dirs: Vec<String> = [".claude", ".claude-conta2", ".claude-vazio"].iter().map(|d| format!("{home}/{d}")).collect();
        let accs = detect_accounts(&dirs, &home, &amb(&[]));
        let conta = |id: &str, short: &str, color: &str| DetectedAccount {
            id: id.into(),
            config_dir: format!("{home}/{id}"),
            short: short.into(),
            name: format!("Conta {short}"),
            color: color.into(),
            ..DetectedAccount::default()
        };
        assert_eq!(
            accs,
            [
                DetectedAccount { email: Some("a@empresa.com".into()), organization: Some("Empresa".into()), ..conta(".claude", "C", "#f08a3c") },
                DetectedAccount { email: Some("b@pessoal.com".into()), cached_usage: Some(cache), ..conta(".claude-conta2", "D", "#4aa8e8") },
                conta(".claude-vazio", "A", "#5cc97b"),
            ]
        );
        assert!(!format!("{accs:?}").contains("nao-pode-vazar"));
    }

    #[test]
    fn escritorio_accounts_sobrepoe_metadados_casando_por_id_ou_mount_dir() {
        let (_tmp, home) = casa();
        let env = amb(&[(
            "ESCRITORIO_ACCOUNTS",
            &json!([
                { "id": ".claude", "configDir": "/Users/x/.claude", "mountDir": format!("{home}/.claude"), "short": "C", "email": "host@x.com", "plan": "Max", "color": "#000000" },
                { "mountDir": format!("{home}/.claude-conta2"), "configDir": "/Users/x/.claude-conta2", "short": "D", "name": "Pessoal", "cachedUsage": { "fetchedAtMs": 5 } },
            ])
            .to_string(),
        )]);
        let accs = detect_accounts(&[js::resolve(&format!("{home}/.claude")), js::resolve(&format!("{home}/.claude-conta2"))], "/nenhum", &env);
        let a = &accs[0];
        assert_eq!(
            (a.id.as_str(), a.config_dir.as_str(), a.short.as_str(), a.name.as_str(), a.email.as_deref(), a.plan.as_deref(), a.color.as_str()),
            (".claude", "/Users/x/.claude", "C", "Conta C", Some("host@x.com"), Some("Max"), "#000000")
        );
        let b = &accs[1];
        assert_eq!(
            (b.id.as_str(), b.config_dir.as_str(), b.short.as_str(), b.name.as_str(), b.cached_usage.clone()),
            (".claude-conta2", "/Users/x/.claude-conta2", "D", "Pessoal", Some(json!({ "fetchedAtMs": 5 })))
        );
    }
}
