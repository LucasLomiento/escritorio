//! Tradução de chamadas de ferramenta do Claude Code em atividades legíveis (PT-BR).
//! Port de `shared/activity.ts`: código puro, usado na leitura dos transcripts.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::{Map, Value};
use url::Url;

use crate::js::{self, re};
use crate::tipos::{ActivityKind, AskOption, AskQuestion, ShellKind};

/// O que um agente está fazendo, já em português, mascarado e cortado.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityDescription {
    pub kind: ActivityKind,
    pub icon: &'static str,
    pub text: String,
    pub detail: Option<String>,
    /// Perguntas do AskUserQuestion (vazio = o TS não cria o campo).
    pub questions: Vec<AskQuestion>,
}

/// Atividade com marcador de ferramenta (`Activity.tool`) e, no fim de shell com falha, `error`.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkedDescription {
    pub desc: ActivityDescription,
    pub tool: &'static str,
    pub error: bool,
}

/// Como um shell em segundo plano terminou.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShellOutcome {
    Ok,
    Failed,
    Killed,
}

/// Rótulo e comando de um Bash/Monitor que o agente vai esperar (ver [`describe_shell_job`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ShellJobDescription {
    pub label: String,
    pub command: Option<String>,
    pub kind: ShellKind,
}

const MAX_QUESTIONS: usize = 4;
const MAX_OPTIONS: usize = 6;
const MAX_TEXT: usize = 46;
const MAX_DETAIL: usize = 300;

/// Marcador (Activity.tool) do fim de um shell em segundo plano: o mundo comemora (ou lamenta, com `error`).
pub const SHELL_DONE_TOOL: &str = "ShellDone";
/// Marcador (Activity.tool) do balão "Esperando o shell", sintetizado enquanto o status é 'shell'.
pub const SHELL_WAIT_TOOL: &str = "ShellWait";

/// `typeof v === 'string' ? v : ''`.
fn txt<'v>(input: &'v Map<String, Value>, chave: &str) -> &'v str {
    input.get(chave).and_then(Value::as_str).unwrap_or("")
}

/// `a || b` entre textos.
fn ou<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.is_empty() { b } else { a }
}

fn vazio_e_none(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

/// Perguntas de um AskUserQuestion para exibir no escritório (mascaradas e cortadas, como o resto).
fn ask_questions(raw: &[Value]) -> Vec<AskQuestion> {
    let clean = |v: Option<&Value>, n: usize| -> String {
        match v.and_then(Value::as_str) {
            Some(s) if !js::trim(s).is_empty() => truncate(&mask_secrets(js::corta16(s, n * 4)), n),
            _ => String::new(),
        }
    };
    // As posições contam no original (com as entradas inválidas): a resposta pelo escritório volta por elas.
    let mut out = Vec::new();
    for (index, q) in raw.iter().take(MAX_QUESTIONS).enumerate() {
        if !js::e_objeto(Some(q)) {
            continue;
        }
        let question = clean(js::campo(Some(q), "question"), 300);
        if question.is_empty() {
            continue;
        }
        let opts = js::campo(Some(q), "options").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let mut options = Vec::new();
        for (index, o) in opts.iter().take(MAX_OPTIONS).enumerate() {
            if !js::e_objeto(Some(o)) {
                continue;
            }
            let label = clean(js::campo(Some(o), "label"), 80);
            if label.is_empty() {
                continue;
            }
            let description = clean(js::campo(Some(o), "description"), 200);
            options.push(AskOption { index, label, description: Some(description).filter(|d| !d.is_empty()) });
        }
        let header = clean(js::campo(Some(q), "header"), 30);
        out.push(AskQuestion {
            index,
            question,
            header: Some(header).filter(|h| !h.is_empty()),
            multi_select: js::campo(Some(q), "multiSelect") == Some(&Value::Bool(true)),
            options,
        });
    }
    out
}

/// Colapsa espaços/quebras de linha e corta com reticências.
pub fn truncate(s: &str, n: usize) -> String {
    let mut one = String::with_capacity(s.len());
    let mut espaco = false;
    for c in s.chars() {
        if js::e_espaco(c) {
            espaco = true;
        } else {
            if espaco {
                one.push(' ');
                espaco = false;
            }
            one.push(c);
        }
    }
    if espaco {
        one.push(' ');
    }
    let one = js::trim(&one);
    if js::len16(one) > n {
        format!("{}…", js::trim_end(js::corta16(one, n.saturating_sub(1).max(1))))
    } else {
        one.to_string()
    }
}

pub fn basename(p: &str) -> String {
    let clean = p.trim_end_matches(['/', '\\']);
    match clean.rfind(['/', '\\']) {
        Some(i) => clean[i + 1..].to_string(),
        None => clean.to_string(),
    }
}

fn domain_of(url: &str) -> String {
    match Url::parse(url) {
        Ok(u) => {
            let host = u.host_str().unwrap_or("");
            host.strip_prefix("www.").unwrap_or(host).to_string()
        }
        Err(_) => truncate(url, 30),
    }
}

fn make(kind: ActivityKind, icon: &'static str, text: &str, detail: Option<&str>) -> ActivityDescription {
    // Mascara antes de cortar (um segredo cortado ao meio vazaria o começo); o recorte prévio só
    // evita rodar as expressões sobre heredocs enormes.
    ActivityDescription {
        kind,
        icon,
        text: truncate(&mask_secrets(js::corta16(text, MAX_TEXT * 8)), MAX_TEXT),
        detail: vazio_e_none(detail).map(|d| truncate(&mask_secrets(js::corta16(d, MAX_DETAIL * 4)), MAX_DETAIL)),
        questions: Vec::new(),
    }
}

static IMAGE_EXT: LazyLock<Regex> = LazyLock::new(|| re(r"\.(png|jpe?g|gif|webp|svg|bmp|ico|heic)$", "i"));
static PDF_EXT: LazyLock<Regex> = LazyLock::new(|| re(r"\.pdf$", "i"));

// ------------------------------------------------------------------ segredos

enum Troca {
    Texto(&'static str),
    /// Valor entre aspas iguais (a referência `\2`/`\3` do JS): grupos 1..=fixos e depois um dos três
    /// formatos do valor (`"..."`, `'...'` ou solto).
    Aspas { fixos: usize },
}

/// Padrões de segredos mascarados em textos e detalhes (comandos, prompts, respostas, erros).
/// Os detalhes vão para a interface e para o feed: um token colado num `curl` não pode aparecer lá.
static SECRET_PATTERNS: LazyLock<Vec<(Regex, Troca)>> = LazyLock::new(|| {
    use Troca::{Aspas, Texto};
    vec![
        // Blocos de chave privada (PEM).
        (re(r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)", "g"), Texto(tm!("[chave privada]"))),
        // Cabeçalhos com credenciais: Authorization, Cookie, X-Api-Key...
        (
            re(r#"\b(authorization|proxy-authorization|cookie|set-cookie|x-api-key|api-key|x-auth-token|private-token)(\s*:\s*)[^'"\n]+"#, "gi"),
            Texto("${1}${2}***"),
        ),
        // Bearer/Basic/Token <valor> soltos.
        (re(r"\b(Bearer|Basic)\s+[A-Za-z0-9._~+/=-]{6,}", "g"), Texto("${1} ***")),
        // URL com usuário:senha.
        (re(r#"(\b[a-z][a-z0-9+.-]*:\/\/[^\s:@/'"]+:)[^\s@/'"]+@"#, "gi"), Texto("${1}***@")),
        // Webhook: o host fica, o caminho com o segredo sai.
        (re(r"(\bhttps?:\/\/hooks\.slack\.com\/services\/)T[A-Z0-9]+\/B[A-Z0-9]+\/[A-Za-z0-9]+", "gi"), Texto("${1}***")),
        (re(r"(\bhttps?:\/\/(?:discordapp|discord)\.com\/api\/webhooks\/)\d+\/[A-Za-z0-9_-]+", "gi"), Texto("${1}***")),
        (re(r"(\bhttps?:\/\/api\.telegram\.org\/bot)\d+:[A-Za-z0-9_-]+", "gi"), Texto("${1}***")),
        // curl -u usuario:senha / --user usuario:senha.
        (re(r#"((?:^|\s)(?:-u|--user)\s+['"]?[^\s:'"]+:)[^\s'"]+"#, "g"), Texto("${1}***")),
        // --token X, --password=X, --api-key X... (no JS: `(['"]?)[^\s'"]+\2`).
        (
            re(
                r#"((?:^|\s)--?(?:token|password|passwd|pass|secret|api-key|apikey|access-token|auth-token)(?:\s+|=))(?:'([^\s'"]+)'|"([^\s'"]+)"|([^\s'"]+))"#,
                "gi",
            ),
            Aspas { fixos: 1 },
        ),
        // NOME_SENSIVEL=valor / "password": "valor" (GITHUB_TOKEN, DB_PASSWORD, client_secret, api_key...).
        // No JS: `(["']?)([^\s"'&;|,}]+)\3`.
        (
            re(
                r#"\b([A-Za-z0-9_.-]*?(?:token|secret|passw(?:or)?d|pwd|api[_-]?key|access[_-]?key|private[_-]?key|_key|credentials?))(["']?\s*[=:]\s*)(?:'([^\s"'&;|,}]+)'|"([^\s"'&;|,}]+)"|([^\s"'&;|,}]+))"#,
                "gi",
            ),
            Aspas { fixos: 2 },
        ),
        // Chaves com prefixo conhecido.
        (re(r"\bsk-(?:ant-|proj-)?[A-Za-z0-9_-]{8,}", "g"), Texto("sk-***")),
        (re(r"\bgh[pousr]_[A-Za-z0-9]{16,}", "g"), Texto("gh*_***")),
        (re(r"\bgithub_pat_[A-Za-z0-9_]{16,}", "g"), Texto("github_pat_***")),
        (re(r"\bglpat-[A-Za-z0-9_-]{16,}", "g"), Texto("glpat-***")),
        (re(r"\bxox[abposr]-[A-Za-z0-9-]{8,}", "g"), Texto("xox*-***")),
        (re(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", "g"), Texto("AKIA***")),
        (re(r"\bAIza[0-9A-Za-z_-]{30,}", "g"), Texto("AIza***")),
        (re(r"\b(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{10,}", "g"), Texto("sk_***")),
        // Token solto do npm e do Hugging Face (tamanho de token real; "npm test" e "hf" ficam).
        (re(r"\bnpm_[A-Za-z0-9]{30,}", "g"), Texto("npm_***")),
        (re(r"\bhf_[A-Za-z0-9]{30,}", "g"), Texto("hf_***")),
        // JWT.
        (re(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", "g"), Texto("eyJ***")),
    ]
});

/// Mascara segredos comuns (tokens, senhas, chaves) num texto livre.
pub fn mask_secrets(s: &str) -> String {
    let mut out = s.to_string();
    for (re, troca) in SECRET_PATTERNS.iter() {
        let novo = match troca {
            Troca::Texto(rep) => re.replace_all(&out, traducao::traduzir(rep)),
            Troca::Aspas { fixos } => re.replace_all(&out, |c: &Captures| {
                let mut r = String::new();
                for g in 1..=*fixos {
                    r.push_str(c.get(g).map_or("", |m| m.as_str()));
                }
                let q = if c.get(fixos + 1).is_some() {
                    "'"
                } else if c.get(fixos + 2).is_some() {
                    "\""
                } else {
                    ""
                };
                r.push_str(q);
                r.push_str("***");
                r.push_str(q);
                r
            }),
        };
        if let std::borrow::Cow::Owned(n) = novo {
            out = n;
        }
    }
    out
}

// ------------------------------------------------------------------ shell

/// Divide em palavras como o shell (aspas e barras invertidas), sem expandir nada. Substituições
/// `$(...)` e `` `...` `` ficam inteiras dentro da palavra (ex.: `NOW=$(date +%s)` é uma palavra só).
pub fn shell_words(s: &str) -> Vec<String> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut has = false;
    let mut q: Option<char> = None;
    let mut depth = 0u32;
    let mut tick = false;
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if q == Some('\'') {
            if ch == '\'' {
                q = None;
            } else {
                cur.push(ch);
            }
            i += 1;
            continue;
        }
        if q == Some('"') {
            if ch == '"' {
                q = None;
            } else if ch == '\\' && i + 1 < c.len() && "\"\\$`".contains(c[i + 1]) {
                i += 1;
                cur.push(c[i]);
            } else {
                cur.push(ch);
            }
            i += 1;
            continue;
        }
        if ch == '\'' || ch == '"' {
            q = Some(ch);
            has = true;
        } else if ch == '\\' && i + 1 < c.len() {
            i += 1;
            cur.push(c[i]);
            has = true;
        } else if ch == '`' {
            tick = !tick;
            cur.push(ch);
            has = true;
        } else if ch == '$' && c.get(i + 1) == Some(&'(') {
            depth += 1;
            cur.push_str("$(");
            i += 1;
            has = true;
        } else if depth > 0 && ch == '(' {
            depth += 1;
            cur.push(ch);
        } else if depth > 0 && ch == ')' {
            depth -= 1;
            cur.push(ch);
        } else if js::e_espaco(ch) && depth == 0 && !tick {
            if has {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            has = false;
        } else {
            cur.push(ch);
            has = true;
        }
        i += 1;
    }
    if has {
        out.push(cur);
    }
    out
}

/// Divide uma linha nos operadores de nível superior (`|`, `||`, `&&`, `;`, `&`), fora de aspas e subshells.
pub fn split_shell(line: &str) -> Vec<String> {
    let c: Vec<char> = line.chars().collect();
    let mut segs: Vec<String> = Vec::new();
    let mut start = 0usize;
    let mut q: Option<char> = None;
    let mut depth = 0u32;
    let mut i = 0usize;
    while i < c.len() {
        let ch = c[i];
        if let Some(aspa) = q {
            if ch == '\\' && aspa != '\'' {
                i += 1;
            } else if ch == aspa {
                q = None;
            }
            i += 1;
            continue;
        }
        if ch == '\\' {
            i += 2;
            continue;
        }
        if ch == '\'' || ch == '"' || ch == '`' {
            q = Some(ch);
            i += 1;
            continue;
        }
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth = depth.saturating_sub(1);
        }
        if depth > 0 {
            i += 1;
            continue;
        }
        let prox = c.get(i + 1).copied();
        let ant = if i > 0 { Some(c[i - 1]) } else { None };
        let len = if (ch == '&' && prox == Some('&')) || (ch == '|' && prox == Some('|')) {
            2
        } else if ch == '|' || ch == ';' || (ch == '&' && ant != Some('>') && ant != Some('<') && prox != Some('>')) {
            1
        } else {
            0
        };
        if len == 0 {
            i += 1;
            continue;
        }
        segs.push(c[start.min(i)..i].iter().collect());
        i += len - 1;
        start = i + 1;
        i += 1;
    }
    segs.push(c[start.min(c.len())..].iter().collect());
    segs.into_iter().map(|s| js::trim(&s).to_string()).filter(|s| !s.is_empty()).collect()
}

static ASSIGN: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z_][A-Za-z0-9_]*=", ""));

/// Prefixos que só modificam como o comando roda (o comando "de verdade" vem depois), com as flags
/// de cada um que levam um valor separado (ex.: `nice -n 10`, `npx -p pacote`, `sudo -u fulano`).
fn wrapper_flags(head: &str) -> Option<&'static [&'static str]> {
    Some(match head {
        "sudo" => &["-u", "-g", "-p", "-C", "-h", "-U"],
        "time" | "nohup" | "builtin" | "stdbuf" | "unbuffer" | "command" => &[],
        "exec" => &["-a"],
        "nice" => &["-n"],
        "caffeinate" => &["-t", "-w"],
        "npx" => &["-p", "--package", "-c", "--call"],
        "bunx" => &["-p", "--package"],
        "env" => &["-u", "-C", "-S", "--unset", "--chdir"],
        _ => return None,
    })
}

fn em(s: &str, lista: &[&str]) -> bool {
    lista.contains(&s)
}

/// `w.slice(i)` do JS (índice além do fim = lista vazia).
fn desde(w: &mut Vec<String>, i: usize) {
    w.drain(..i.min(w.len()));
}

/// Tira atribuições (`X=1`), prefixos (`nohup`, `npx -y`, `timeout 30`...) e devolve o comando real.
fn strip_wrappers(words: Vec<String>) -> Vec<String> {
    let mut w = words;
    for _ in 0..12 {
        if w.is_empty() {
            break;
        }
        let head = w[0].as_str();
        let segundo = w.get(1).map(String::as_str);
        if ASSIGN.is_match(head) || head == "(" || head == "{" || head == "!" {
            w.remove(0);
            continue;
        }
        if head == "command" && matches!(segundo, Some("-v" | "-V")) {
            break;
        }
        if head == "timeout" || head == "gtimeout" {
            let mut i = 1;
            while i < w.len() && w[i].starts_with('-') {
                i += if w[i] == "-s" || w[i] == "-k" { 2 } else { 1 };
            }
            desde(&mut w, i + 1);
            continue;
        }
        if (head == "pnpm" || head == "yarn") && matches!(segundo, Some("dlx" | "exec")) {
            desde(&mut w, 2);
            continue;
        }
        if head == "npm" && segundo == Some("exec") {
            desde(&mut w, 2);
            continue;
        }
        // Prefixo sozinho (`env`, `time`) é o próprio comando.
        let Some(valued) = wrapper_flags(head) else { break };
        if w.len() == 1 {
            break;
        }
        let mut i = 1;
        while i < w.len() && w[i].starts_with('-') && w[i] != "--" {
            i += if em(&w[i], valued) { 2 } else { 1 };
        }
        if w.get(i).map(String::as_str) == Some("--") {
            i += 1;
        }
        desde(&mut w, i);
    }
    while w.last().is_some_and(|l| l == ")" || l == "}") {
        w.pop();
    }
    w
}

static STDOUT_REDIRECT: LazyLock<Regex> = LazyLock::new(|| re(r"^1?(>>?)(.*)$", ""));

/// Arquivo que recebe a saída padrão (`> arquivo`, `>>arquivo`, `1> arquivo`), se houver.
fn stdout_target(args: &[String]) -> Option<String> {
    for (i, a) in args.iter().enumerate() {
        if let Some(m) = STDOUT_REDIRECT.captures(a) {
            let alvo = &m[2];
            return if alvo.is_empty() { args.get(i + 1).cloned() } else { Some(alvo.to_string()) };
        }
    }
    None
}

static IDENT: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z_]\w*$", ""));

/// Segmento que não diz o que o agente está fazendo (preparação): `cd`, `X=1`, `set -e`, `sleep 2`, `echo`...
/// Comandos do PowerShell que só preparam (como o `cd` do Bash), em minúsculas: o PowerShell não diferencia.
const POWERSHELL_PREPARO: &[&str] =
    &["set-location", "sl", "chdir", "push-location", "pop-location", "start-sleep", "clear-host", "cls", "write-host", "set-strictmode"];

fn is_noise(words: &[String]) -> bool {
    let Some(head) = words.first() else { return true };
    if words.iter().all(|x| ASSIGN.is_match(x)) {
        return true;
    }
    if em(head, &["export", "unset", "local", "readonly"]) {
        return words[1..].iter().all(|x| ASSIGN.is_match(x) || IDENT.is_match(x) || x.starts_with('-'));
    }
    if (head == "echo" || head == "printf") && stdout_target(&words[1..]).is_some_and(|t| !t.is_empty()) {
        return false;
    }
    // PowerShell (a ferramenta do Claude Code no Windows): entrar na pasta, variáveis (`$env:PATH = "..."`) e afins
    if em(&head.to_lowercase(), POWERSHELL_PREPARO) || (head.starts_with('$') && (head.contains('=') || words.get(1).is_some_and(|w| w == "="))) {
        return true;
    }
    em(
        head,
        &[
            "cd", "pushd", "popd", "set", "shopt", "source", ".", "true", "false", ":", "trap", "ulimit", "umask", "clear", "sleep", "echo",
            "printf", "do", "done", "then", "fi", "else", "esac",
        ],
    )
}

static REDIRECT_SO: LazyLock<Regex> = LazyLock::new(|| re(r"^\d*(?:>>?|<<?<?|>&|&>)$", ""));
static REDIRECT_COM_ALVO: LazyLock<Regex> = LazyLock::new(|| re(r"^\d*(?:>>?|<<?<?|>&|&>)", ""));

/// Palavras que são redirecionamentos (e o alvo, quando separado) saem da lista de argumentos.
fn without_redirects(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if REDIRECT_SO.is_match(a) {
            i += 2;
            continue;
        }
        if !REDIRECT_COM_ALVO.is_match(a) {
            out.push(a.clone());
        }
        i += 1;
    }
    out
}

/// Argumentos posicionais, pulando flags (e o valor das flags listadas em `valued`).
fn positionals(args: &[String], valued: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let clean = without_redirects(args);
    let mut i = 0;
    while i < clean.len() {
        let a = &clean[i];
        if a == "--" {
            out.extend(clean[i + 1..].iter().cloned());
            break;
        }
        if a.starts_with('-') && a.len() > 1 {
            if em(a, valued) {
                i += 1;
            }
            i += 1;
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

static SO_DIGITOS: LazyLock<Regex> = LazyLock::new(|| re(r"^\d+$", ""));

fn looks_like_file(t: &str) -> bool {
    !t.is_empty() && !t.contains('$') && !SO_DIGITOS.is_match(t) && t != "-"
}

/// "a.ts", "a.ts e b.ts", "a.ts e mais 3" (ou None se não houver arquivo legível).
fn files_label(files: &[String]) -> Option<String> {
    let names: Vec<String> = files
        .iter()
        .filter(|f| looks_like_file(f))
        .map(|f| {
            let b = basename(f);
            if b.is_empty() { f.clone() } else { b }
        })
        .collect();
    match names.len() {
        0 => None,
        1 => Some(names[0].clone()),
        2 => Some(trf!("{a} e {b}", a = names[0], b = names[1])),
        n => Some(trf!("{a} e mais {n}", a = names[0], n = n - 1)),
    }
}

const GREP_VALUED: &[&str] = &[
    "-e", "-f", "-A", "-B", "-C", "-m", "-d", "-D", "--regexp", "--file", "--max-count", "--context", "--include", "--exclude", "--exclude-dir", "-g", "-t", "-T",
    "--glob", "--type", "--type-not", "-j", "--threads", "-M", "--max-columns",
];
const CURL_VALUED: &[&str] = &[
    "-H", "-d", "-X", "-o", "-u", "-A", "-e", "-b", "-c", "-F", "-T", "-w", "-m", "-x", "-K", "-r", "-E", "-U", "-Y", "-y", "-z", "-P", "-Q", "--header", "--data",
    "--data-raw", "--data-binary", "--data-urlencode", "--json", "--request", "--output", "--user", "--user-agent", "--referer", "--cookie", "--cookie-jar",
    "--form", "--upload-file", "--write-out", "--max-time", "--connect-timeout", "--proxy", "--retry", "--retry-delay", "--cacert", "--cert", "--key",
    "--resolve", "--interface", "--limit-rate", "--range", "--config",
    // wget
    "-O", "-P", "-t", "-T", "--output-document", "--directory-prefix", "--tries", "--timeout", "--password", "--http-user", "--http-password",
];

static HTTP_TARGET: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:https?:\/\/)?(?:localhost|\[[0-9a-f:]+\]|[\w-]+(?:\.[\w-]+)+)(?::\d+)?(?:[/?#]\S*)?$", "i"));
static HTTP_SCHEME: LazyLock<Regex> = LazyLock::new(|| re(r"^https?:\/\/", "i"));

/// "Testando a API local (:4763/api/snapshot)" ou "Chamando api.github.com".
fn describe_http(args: &[String]) -> String {
    let generico = || tr!("Fazendo uma requisição HTTP").to_string();
    let clean = without_redirects(args);
    let mut target: Option<String> = None;
    let mut i = 0;
    while i < clean.len() {
        let a = &clean[i];
        if a == "--url" {
            target = clean.get(i + 1).cloned();
            break;
        }
        if a.starts_with('-') {
            if em(a, CURL_VALUED) {
                i += 1;
            }
            i += 1;
            continue;
        }
        if HTTP_TARGET.is_match(a) {
            target = Some(a.clone());
            break;
        }
        i += 1;
    }
    let Some(target) = target.filter(|t| !t.is_empty()) else { return generico() };
    let texto = if HTTP_SCHEME.is_match(&target) { target } else { format!("http://{target}") };
    let Ok(url) = Url::parse(&texto) else { return generico() };
    let host = url.host_str().unwrap_or("");
    let host = host.strip_prefix('[').unwrap_or(host);
    let host = host.strip_suffix(']').unwrap_or(host);
    if host == "localhost" || host == "0.0.0.0" || host == "::1" || host.starts_with("127.") {
        let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
        let path = format!("{port}{}", url.path());
        let o_que = if url.path().starts_with("/api") { tr!("Testando a API local") } else { tr!("Testando o servidor local") };
        return format!("{o_que} ({})", truncate(&path, 22));
    }
    trf!("Chamando {host}", host = host.strip_prefix("www.").unwrap_or(host))
}

static PT_WORDS: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(de|da|do|das|dos|para|pra|com|em|no|na|nos|nas|um|uma|os|as|que|por|sem|ao|aos|pelo|pela|e|o)\b", "gi"));
static PT_ACCENTS: LazyLock<Regex> = LazyLock::new(|| re(r"[ãõçáéíóúâêôà]", "gi"));
static PT_GERUND: LazyLock<Regex> = LazyLock::new(|| re(r"\b\w+(?:ando|endo|indo)\b", "gi"));
static EN_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(the|of|to|for|with|and|in|on|from|an|by|into|all|its|is|are|run|check|start|stop|show|list|get|read|count|find|kill|build|test|verify|wait|open|print|fetch|install|update|create|remove|screenshot)\b",
        "gi",
    )
});

/// Descrições em português às vezes vêm prontas no `description` do Bash; em inglês, não servem como texto.
pub fn looks_portuguese(s: &str) -> bool {
    let pt = PT_WORDS.find_iter(s).count();
    let accents = PT_ACCENTS.find_iter(s).count();
    let gerund = PT_GERUND.find_iter(s).count();
    let en = EN_WORDS.find_iter(s).count();
    pt + gerund + accents * 2 > en
}

fn lang(prog: &str) -> Option<&'static str> {
    Some(match prog {
        "node" => "Node",
        "python" | "python3" => "Python",
        "ruby" => "Ruby",
        "php" => "PHP",
        "deno" => "Deno",
        "bun" => "Bun",
        "tsx" | "ts-node" => "TypeScript",
        "perl" => "Perl",
        _ => return None,
    })
}

fn git_text(sub: &str) -> Option<(&'static str, &'static str)> {
    Some(match sub {
        "commit" => ("📦", tr!("Fazendo commit")),
        "push" => ("🚀", tr!("Enviando commits (git push)")),
        "pull" => ("⬇️", tr!("Atualizando do remoto (git pull)")),
        "fetch" => ("⬇️", tr!("Buscando do remoto (git fetch)")),
        "checkout" | "switch" => ("🌿", tr!("Trocando de branch")),
        "merge" => ("🔀", tr!("Fazendo merge")),
        "rebase" => ("🔀", tr!("Fazendo rebase")),
        "status" => ("🌿", tr!("Conferindo o git status")),
        "diff" => ("🌿", tr!("Conferindo as mudanças (diff)")),
        "show" => ("🌿", tr!("Olhando um commit (git show)")),
        "log" => ("🌿", tr!("Lendo o histórico do git")),
        "add" => ("🌿", tr!("Preparando arquivos (git add)")),
        "stash" => ("🌿", tr!("Guardando mudanças (stash)")),
        "clone" => ("⬇️", tr!("Clonando repositório")),
        "branch" => ("🌿", tr!("Conferindo as branches")),
        "worktree" => ("🌿", tr!("Mexendo nas worktrees")),
        "reset" => ("🌿", tr!("Desfazendo mudanças (git reset)")),
        "restore" => ("🌿", tr!("Restaurando arquivos (git restore)")),
        "tag" => ("🏷️", tr!("Mexendo nas tags")),
        "blame" => ("🌿", tr!("Vendo quem mudou cada linha")),
        "cherry-pick" => ("🍒", tr!("Trazendo um commit (cherry-pick)")),
        _ => return None,
    })
}

fn reader_valued(prog: &str) -> &'static [&'static str] {
    match prog {
        "head" => &["-n", "-c", "--lines", "--bytes"],
        "tail" => &["-n", "-c", "-s", "--lines", "--bytes"],
        "sed" | "gsed" => &["-e", "-f", "-l"],
        "awk" | "gawk" => &["-F", "-v", "-f"],
        "jq" => &["-f", "--indent", "--tab"],
        "sort" => &["-k", "-t", "-o", "-S", "-T"],
        "cut" => &["-d", "-f", "-c", "-b"],
        "column" => &["-s", "-c", "-o"],
        "bat" => &["-l", "--language", "-r", "--line-range", "-H", "--highlight-line", "--style"],
        "less" => &["-p", "-x", "-y", "-z"],
        _ => &[],
    }
}

static TEST_CMD: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(vitest|jest|pytest|phpunit|mocha|ava|rspec)\b|\b(go|cargo|deno|bun)\s+test\b|playwright\s+test|\b(npm|pnpm|yarn|bun)\s+(run\s+)?test\b|\bnode\s+--test\b|-m\s+(pytest|unittest)\b",
        "",
    )
});
static INSTALL_CMD: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(npm|pnpm|yarn|bun)\s+(i|install|add|ci)\b|\bpip3?\s+install\b|\bbrew\s+install\b|\bcomposer\s+(install|require)\b|\bpoetry\s+(add|install)\b|\bcargo\s+add\b|\bgo\s+get\b|\buv\s+(add|sync|pip\s+install)\b",
        "",
    )
});
static TYPECHECK_CMD: LazyLock<Regex> = LazyLock::new(|| re(r"\b(npm|pnpm|yarn|bun)\s+(run\s+)?(typecheck|type-check|check-types)\b", ""));
static BUILD_CMD: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(npm|pnpm|yarn|bun)\s+(run\s+)?build\b|\bvite\s+build\b|^tsc\b|\bwebpack\b|\bcargo\s+build\b|\bgo\s+build\b|^make\b|\bgradle\b|\bmvn\b|\besbuild\b|\brollup\b",
        "",
    )
});
/// O `^vite(\s|$)(?!build)` do JS fica em [`vite_dev`] (o crate `regex` não tem lookahead).
static DEV_CMD: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\b(npm|pnpm|yarn|bun)\s+(run\s+)?(dev|start|serve|preview)\b|^(next|nuxt|astro)\s+dev\b|^expo\s+start\b|^nodemon\b|^tsx\s+watch\b", "")
});
static PREVIEW: LazyLock<Regex> = LazyLock::new(|| re(r"\bpreview\b", ""));
static LINT_CMD: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\b(eslint|prettier|ruff|black|biome|rubocop|phpcs|stylelint|oxlint)\b|\b(npm|pnpm|yarn)\s+(run\s+)?(lint|format)\b", "")
});
static GREP_ALT: LazyLock<Regex> = LazyLock::new(|| re(r"\\\|", "g"));
static GREP_ESC: LazyLock<Regex> = LazyLock::new(|| re(r"\\([.()[\]{}+?*^$])", "g"));
static LSOF_PORT: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:-i)?(?:tcp)?:(\d{2,5})$", "i"));
static VERSAO: LazyLock<Regex> = LazyLock::new(|| re(r"^\d+(\.\d+)*$", ""));
static CAMINHO_LOCAL: LazyLock<Regex> = LazyLock::new(|| re(r"^(\.{0,2}\/|~\/)", ""));
static SCRIPT_EXT: LazyLock<Regex> = LazyLock::new(|| re(r"\.(sh|bash|zsh|py|rb|mjs|js|ts)$", ""));

/// `^vite(\s|$)(?!build)`: `vite` sozinho, ou seguido de um espaço que não venha antes de `build`.
fn vite_dev(text: &str) -> bool {
    let Some(resto) = text.strip_prefix("vite") else { return false };
    let mut cs = resto.chars();
    match cs.next() {
        None => true,
        Some(c) if js::e_espaco(c) => !cs.as_str().starts_with("build"),
        Some(_) => false,
    }
}

/// Descreve um comando já sem prefixos. None = não reconhecido.
fn describe_words(w: &[String], depth: u32) -> Option<ActivityDescription> {
    use ActivityKind as K;
    let first = w.first()?;
    let prog = basename(first);
    let prog = prog.as_str();
    let args = &w[1..];
    let arg = |i: usize| args.get(i).map(String::as_str);
    let text = w.join(" ");
    let mk = |kind, icon, t: &str| Some(make(kind, icon, t, None));

    if TEST_CMD.is_match(&text) {
        return mk(K::Test, "🧪", tr!("Rodando testes"));
    }
    if prog == "git" {
        let mut i = 0;
        while i < args.len() && args[i].starts_with('-') {
            i += if args[i] == "-C" || args[i] == "-c" { 2 } else { 1 };
        }
        let sub = arg(i).unwrap_or("");
        return match git_text(sub) {
            Some((icon, t)) => mk(K::Git, icon, t),
            None if !sub.is_empty() => mk(K::Git, "🌿", &format!("git {sub}")),
            None => mk(K::Git, "🌿", tr!("Usando o git")),
        };
    }
    if prog == "gh" {
        let t = format!("GitHub CLI: gh {}", args.iter().take(2).cloned().collect::<Vec<_>>().join(" "));
        return mk(K::Git, "🐙", js::trim(&t));
    }
    if INSTALL_CMD.is_match(&text) {
        return mk(K::Run, "📦", tr!("Instalando dependências"));
    }
    if (prog == "tsc" && args.iter().any(|a| a == "--noEmit")) || TYPECHECK_CMD.is_match(&text) {
        return mk(K::Run, "🔍", tr!("Conferindo os tipos (TypeScript)"));
    }
    if BUILD_CMD.is_match(&text) {
        return mk(K::Run, "🏗️", tr!("Compilando o projeto"));
    }
    if DEV_CMD.is_match(&text) || vite_dev(&text) {
        return mk(K::Run, "▶️", if PREVIEW.is_match(&text) { tr!("Subindo o preview do build") } else { tr!("Subindo o servidor de dev") });
    }
    if LINT_CMD.is_match(&text) {
        return mk(K::Run, "🧹", tr!("Rodando o linter"));
    }
    if em(prog, &["npm", "pnpm", "yarn", "bun"]) && arg(0) == Some("run") && arg(1).is_some_and(|a| !a.is_empty()) {
        return mk(K::Run, "▶️", &trf!("Rodando o script {script}", script = args[1]));
    }
    if prog == "docker" || prog == "docker-compose" {
        let partes: Vec<&str> = args.iter().filter(|a| !a.starts_with('-')).take(2).map(String::as_str).collect();
        return mk(K::Run, "🐳", js::trim(&format!("Docker: {}", partes.join(" "))));
    }
    if em(prog, &["kubectl", "helm", "terraform", "aws", "gcloud", "az", "flyctl", "fly", "vercel", "wrangler", "netlify", "railway"]) {
        return mk(K::Run, "☁️", &trf!("Mexendo na nuvem ({prog})", prog));
    }
    if em(prog, &["curl", "wget", "http", "https", "xh"]) {
        return mk(K::Web, "🌐", &describe_http(args));
    }
    if em(prog, &["psql", "mysql", "sqlite3", "redis-cli", "mongosh", "mongo", "duckdb"]) {
        return mk(K::Run, "🗄️", tr!("Consultando o banco de dados"));
    }
    if em(prog, &["rg", "grep", "egrep", "fgrep", "ag", "ack", "git-grep"]) {
        let pat = match args.iter().position(|a| a == "-e" || a == "--regexp") {
            Some(e) => args.get(e + 1).cloned(),
            None => positionals(args, GREP_VALUED).into_iter().next(),
        };
        let shown = pat.map(|p| GREP_ESC.replace_all(&GREP_ALT.replace_all(&p, " | "), "${1}").into_owned());
        return match shown.filter(|s| !s.is_empty()) {
            Some(s) => mk(K::Search, "🔎", &trf!("Buscando “{texto}”", texto = truncate(&s, 24))),
            None => mk(K::Search, "🔎", tr!("Buscando no código")),
        };
    }
    if em(prog, &["ls", "find", "tree", "fd", "du", "df", "eza", "exa"]) {
        return mk(K::Read, "📂", tr!("Explorando pastas"));
    }
    if prog == "cd" || prog == "pushd" || em(&prog.to_lowercase(), &["set-location", "sl", "chdir", "push-location"]) {
        return mk(K::Read, "📂", tr!("Mudando de pasta"));
    }
    if em(prog, &["cat", "tee", "echo", "printf"]) {
        // `cat > arquivo <<EOF`, `cat <<'EOF' >> arquivo`, `echo x > arquivo`, `tee [-a] arquivo`: escrevendo.
        let written = if prog == "tee" { positionals(args, &[]).into_iter().next() } else { stdout_target(args) };
        if let Some(wr) = written.filter(|wr| looks_like_file(wr) && wr != "/dev/null") {
            return mk(K::Write, "📝", &trf!("Escrevendo {arquivo}", arquivo = basename(&wr)));
        }
        if prog == "tee" {
            return mk(K::Write, "📝", tr!("Escrevendo um arquivo"));
        }
        if prog != "cat" {
            return mk(K::Run, "💬", tr!("Mostrando texto no terminal"));
        }
    }
    if em(prog, &["sed", "gsed", "perl"]) && args.iter().any(|a| a.starts_with("-i") || a.starts_with("--in-place") || a.starts_with("-pi")) {
        let last = positionals(args, &["-e", "-f"]).pop();
        return match last.filter(|l| looks_like_file(l) && l.contains(['.', '/'])) {
            Some(l) => mk(K::Edit, "✏️", &trf!("Editando {arquivo}", arquivo = basename(&l))),
            None => mk(K::Edit, "✏️", tr!("Editando via terminal")),
        };
    }
    if em(
        prog,
        &["cat", "head", "tail", "less", "more", "bat", "nl", "sed", "gsed", "awk", "gawk", "jq", "wc", "strings", "xxd", "od", "hexdump", "column", "sort", "uniq", "cut"],
    ) {
        // jq --arg nome valor: dois valores.
        const JQ_ARG: &[&str] = &["--arg", "--argjson", "--slurpfile", "--rawfile"];
        let jq_args: Vec<String> = if prog == "jq" {
            args.iter()
                .enumerate()
                .filter(|(i, _)| {
                    let antes = |k: usize| i.checked_sub(k).and_then(|j| args.get(j)).map_or("", String::as_str);
                    !em(antes(1), JQ_ARG) && !em(antes(2), JQ_ARG)
                })
                .map(|(_, a)| a.clone())
                .collect()
        } else {
            args.to_vec()
        };
        let mut files = positionals(&jq_args, reader_valued(prog));
        // sed/awk/jq: o primeiro posicional é o programa/filtro, não um arquivo.
        if em(prog, &["sed", "gsed", "awk", "gawk", "jq"]) && !args.iter().any(|a| a == "-e" || a == "-f") && !files.is_empty() {
            files.remove(0);
        }
        let label = files_label(&files);
        if prog == "wc" {
            let n = files.iter().filter(|f| looks_like_file(f)).count();
            let t = if n > 2 {
                trf!("Contando linhas de {n} arquivos", n)
            } else if let Some(l) = &label {
                trf!("Contando linhas de {arquivo}", arquivo = l)
            } else {
                tr!("Contando linhas").into()
            };
            return mk(K::Read, "🔢", &t);
        }
        if prog == "tail" && args.iter().any(|a| a == "-f" || a == "-F") {
            return mk(K::Read, "📜", &label.map_or(tr!("Acompanhando um log").into(), |l| trf!("Acompanhando {arquivo}", arquivo = l)));
        }
        if prog == "jq" && label.is_none() {
            return mk(K::Read, "🔎", tr!("Filtrando JSON"));
        }
        if em(prog, &["sort", "uniq", "cut", "column"]) && label.is_none() {
            return None;
        }
        return mk(K::Read, "📖", &label.map_or(tr!("Lendo arquivo").into(), |l| trf!("Lendo {arquivo}", arquivo = l)));
    }
    if em(prog, &["rm", "mv", "cp", "mkdir", "rmdir", "touch", "chmod", "chown", "ln", "rsync", "tar", "zip", "unzip", "gzip", "gunzip", "xattr"]) {
        return mk(K::Run, "🗂️", tr!("Organizando arquivos"));
    }
    if prog == "sleep" || prog == "wait" {
        return mk(K::Wait, "⏳", tr!("Aguardando um pouco"));
    }
    if prog == "open" || prog == "xdg-open" {
        return mk(K::Run, "🖥️", tr!("Abrindo no computador"));
    }
    if em(prog, &["code", "cursor", "subl", "vim", "nvim", "nano", "emacs"]) {
        return mk(K::Edit, "✏️", tr!("Abrindo no editor"));
    }
    if em(prog, &["pkill", "kill", "killall"]) {
        return mk(K::Run, "🛑", tr!("Parando um processo"));
    }
    if prog == "lsof" {
        let port = args.iter().find_map(|a| LSOF_PORT.captures(a).map(|c| c[1].to_string()));
        return mk(K::Run, "🔌", &port.map_or(tr!("Conferindo processos e portas").into(), |p| trf!("Conferindo quem usa a porta {porta}", porta = p)));
    }
    if em(prog, &["ps", "pgrep", "top", "htop", "jobs"]) {
        return mk(K::Run, "🔍", tr!("Conferindo processos"));
    }
    if em(prog, &["which", "whereis", "type"]) || (prog == "command" && matches!(arg(0), Some("-v" | "-V"))) {
        return mk(K::Search, "🔎", tr!("Procurando um programa"));
    }
    if em(prog, &["diff", "cmp", "comm", "colordiff", "delta"]) {
        return mk(K::Read, "🔀", tr!("Comparando arquivos"));
    }
    if prog == "date" {
        return mk(K::Run, "🕒", tr!("Conferindo a data e a hora"));
    }
    if prog == "env" || prog == "printenv" {
        return mk(K::Run, "🔍", tr!("Conferindo variáveis de ambiente"));
    }
    if em(prog, &["stat", "file", "md5", "md5sum", "shasum", "sha256sum", "realpath", "readlink"]) {
        return mk(K::Read, "🔍", tr!("Conferindo um arquivo"));
    }
    if prog == "claude" {
        return mk(K::Run, "🤖", tr!("Rodando o Claude Code"));
    }
    if prog == "pbcopy" || prog == "pbpaste" {
        return mk(K::Run, "📋", tr!("Usando a área de transferência"));
    }
    if em(prog, &["bash", "sh", "zsh", "fish"]) {
        if let Some(c) = args.iter().position(|a| a == "-c")
            && let Some(corpo) = args.get(c + 1).filter(|a| !a.is_empty())
            && depth < 3
        {
            return describe_line(corpo, depth + 1).desc;
        }
        let script = positionals(args, &[]).into_iter().find(|s| looks_like_file(s));
        return mk(K::Run, "▶️", &script.map_or(tr!("Executando um script de shell").into(), |s| trf!("Executando {arquivo}", arquivo = basename(&s))));
    }
    if em(prog, &["node", "python", "python3", "ruby", "php", "deno", "bun", "tsx", "ts-node", "perl", "java"]) || (prog == "go" && arg(0) == Some("run")) {
        // Ignora flags, redirecionamentos/heredoc e código inline (-e/-c '...').
        let list = without_redirects(if prog == "go" { &args[1..] } else { args });
        let codigo_inline = |a: &str| em(a, &["-e", "-c", "-p", "-r", "--eval", "--print", "--import", "--require", "--loader"]);
        let script = list.iter().enumerate().find_map(|(i, t)| {
            let antes = if i > 0 { list[i - 1].as_str() } else { "" };
            (!t.starts_with('-') && !codigo_inline(antes) && t.contains(['.', '/']) && !VERSAO.is_match(t)).then_some(t)
        });
        let primeiro = list.first().map_or("", String::as_str);
        if let Some(s) = script
            && primeiro != "-m"
            && primeiro != "-c"
        {
            return mk(K::Run, "▶️", &trf!("Executando {arquivo}", arquivo = basename(s)));
        }
        if primeiro == "-m"
            && let Some(m) = list.get(1).filter(|m| !m.is_empty())
        {
            return mk(K::Run, "▶️", &trf!("Executando o módulo {modulo}", modulo = m));
        }
        return mk(K::Run, "▶️", &trf!("Executando um script {linguagem}", linguagem = lang(prog).unwrap_or(prog)));
    }
    if CAMINHO_LOCAL.is_match(first) || SCRIPT_EXT.is_match(first) {
        return mk(K::Run, "▶️", &trf!("Executando {arquivo}", arquivo = prog));
    }
    None
}

#[derive(Default)]
struct LineDescription {
    desc: Option<ActivityDescription>,
    /// Programa principal encontrado (para o texto genérico, quando não há descrição).
    prog: Option<String>,
}

static BARRA_NL: LazyLock<Regex> = LazyLock::new(|| re(r"\\\r?\n", "g"));
static NL: LazyLock<Regex> = LazyLock::new(|| re(r"\r?\n", ""));
static SUBSHELL: LazyLock<Regex> = LazyLock::new(|| re(r"^\(.*\)$", ""));
static CHAVE_INICIO: LazyLock<Regex> = LazyLock::new(|| re(r"^\{\s*", ""));
static DO_THEN: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:do|then)\b\s*(.*)$", "s"));
static FIM_DE_BLOCO: LazyLock<Regex> = LazyLock::new(|| re(r"^(done|fi|else|esac)\b", ""));

/// `rest.replace(/^.*?;\s*(?=(do|then)\b)/s, '')`: corta até o primeiro `;` seguido (depois de espaços) de `do`/`then`.
fn ate_do_then(rest: &str) -> &str {
    let palavra = |s: &str, w: &str| s.strip_prefix(w).is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
    for (i, c) in rest.char_indices() {
        if c == ';' {
            let depois = js::trim_start(&rest[i + 1..]);
            if palavra(depois, "do") || palavra(depois, "then") {
                return depois;
            }
        }
    }
    rest
}

/// Descreve a primeira linha "de verdade" de um trecho de shell.
fn describe_line(text: &str, depth: u32) -> LineDescription {
    let juntado = BARRA_NL.replace_all(text, " ");
    let lines: Vec<&str> = NL.split(&juntado).collect();
    let util = |l: &str| {
        let t = js::trim(l);
        !t.is_empty() && !t.starts_with('#')
    };
    for (li, raw) in lines.iter().enumerate() {
        let line = js::trim(raw);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let segs = split_shell(line);
        let mut main: Option<(Vec<String>, usize)> = None;
        for (i, seg) in segs.iter().enumerate() {
            // Subshell `( ... )` ou grupo `{ ...; }` inteiro: olha dentro.
            if SUBSHELL.is_match(seg) && depth < 3 {
                let inner = describe_line(&seg[1..seg.len() - 1], depth + 1);
                if inner.desc.is_some() || inner.prog.as_deref().is_some_and(|p| !p.is_empty()) {
                    return inner;
                }
                continue;
            }
            let seg = CHAVE_INICIO.replace(seg, "");
            let words = strip_wrappers(shell_words(&seg));
            if is_noise(&words) {
                continue;
            }
            main = Some((words, i));
            break;
        }
        let Some((main, main_idx)) = main else {
            // Só preparação nesta linha (ex.: `S=/tmp/x`, `cd pasta`): segue para a próxima — a não ser
            // que seja a última; aí descreve o que houver (ex.: `sleep 5` sozinho).
            if lines[li + 1..].iter().any(|l| util(l)) {
                continue;
            }
            let words = strip_wrappers(shell_words(segs.first().map_or("", String::as_str)));
            return LineDescription { desc: describe_words(&words, depth), prog: words.into_iter().next() };
        };
        // Laços e condicionais: o que importa é o corpo (`do ...` / `then ...`), na mesma linha ou na próxima.
        if em(&main[0], &["for", "while", "until", "if", "select"]) && depth < 3 {
            let rest = segs[main_idx + 1..].join("; ");
            let body = DO_THEN.captures(ate_do_then(&rest)).map(|c| js::trim(c.get(1).map_or("", |m| m.as_str())).to_string());
            let next: Vec<&str> = body
                .as_deref()
                .into_iter()
                .chain(lines[li + 1..].iter().copied())
                .filter(|l| {
                    let t = js::trim(l);
                    !t.is_empty() && !FIM_DE_BLOCO.is_match(t)
                })
                .collect();
            let next = next.join("\n");
            let inner = if next.is_empty() { LineDescription::default() } else { describe_line(&next, depth + 1) };
            return if inner.desc.is_some() {
                inner
            } else {
                LineDescription { desc: Some(make(ActivityKind::Run, "🔁", tr!("Repetindo um comando em lote"), None)), prog: None }
            };
        }
        return LineDescription { desc: describe_words(&main, depth), prog: main.into_iter().next() };
    }
    LineDescription::default()
}

static PROG_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z][\w.+-]{0,23}$", ""));

/// Descreve um comando de shell (ferramenta Bash) no idioma da interface. A heurística olha a primeira linha
/// com um comando de verdade (pula `X=1`, `cd`, `set -e`, comentários), o primeiro segmento útil
/// (antes de `|`, `&&`, `;`) e os argumentos. O `description` do Bash só vira texto se estiver no idioma
/// da interface (o modelo costuma escrevê-lo em inglês: serve na interface em inglês); senão vai para o detalhe.
pub fn describe_command(command: &str, description: Option<&str>) -> ActivityDescription {
    let detail = js::trim(command);
    let found = describe_line(js::corta16(detail, 8_000), 0);
    if let Some(d) = found.desc {
        return make(d.kind, d.icon, &d.text, Some(detail));
    }
    let desc = description.map(js::trim).filter(|d| !d.is_empty());
    if let Some(d) = desc
        && looks_portuguese(d) != traducao::ingles()
    {
        return make(ActivityKind::Run, "💻", d, Some(detail));
    }
    let prog = basename(found.prog.as_deref().unwrap_or(""));
    let text = if PROG_NAME.is_match(&prog) { trf!("Rodando {programa}", programa = prog) } else { tr!("Rodando um comando no terminal").into() };
    let detalhe = match desc {
        Some(d) => format!("{d} — {detail}"),
        None => detail.to_string(),
    };
    make(ActivityKind::Run, "💻", &text, Some(&detalhe))
}

static SEPARADORES: LazyLock<Regex> = LazyLock::new(|| re(r"[_-]+", "g"));
static CAMEL: LazyLock<Regex> = LazyLock::new(|| re(r"([a-z])([A-Z])", "g"));

fn humanize(id: &str) -> String {
    let s = SEPARADORES.replace_all(id, " ");
    let s = CAMEL.replace_all(&s, "${1} ${2}");
    js::trim(&s).to_lowercase()
}

fn describe_mcp(name: &str, input: &Map<String, Value>) -> ActivityDescription {
    use ActivityKind as K;
    // as outras IAs do app (o servidor MCP `office`)
    if let Some(ia) = crate::conversa::outra_ia(name) {
        return make(K::Mcp, "💬", &trf!("Perguntando ao {ia}", ia), Some(txt(input, "prompt")));
    }
    match name.strip_prefix("mcp__office__") {
        Some("gerar_imagem") => return make(K::Mcp, "🎨", tr!("Gerando imagem"), Some(txt(input, "prompt"))),
        Some("pixelizar_imagem") => return make(K::Mcp, "🎨", tr!("Pixelizando imagem"), Some(txt(input, "input"))),
        Some("comparar_imagens") => return make(K::Mcp, "🎨", tr!("Comparando imagens"), Some(txt(input, "a"))),
        _ => {}
    }
    let partes: Vec<&str> = name.split("__").collect();
    let server = partes.get(1).copied().unwrap_or("");
    let tool = partes.get(2..).map(|r| r.join("__")).unwrap_or_default();
    let srv = server.strip_prefix("claude_ai_").unwrap_or(server);
    let s = srv.to_ascii_lowercase();
    let tem = |hay: &str, agulhas: &[&str]| agulhas.iter().any(|a| hay.contains(a));
    if tem(&s, &["playwright", "chrome", "browser", "puppeteer"]) {
        let url = txt(input, "url");
        if tool.contains("navigate") {
            let t = if url.is_empty() { tr!("Navegando no navegador").into() } else { trf!("Abrindo {site}", site = domain_of(url)) };
            return make(K::Browser, "🧭", &t, Some(url));
        }
        if tool.contains("screenshot") {
            return make(K::Browser, "📸", tr!("Tirando print da página"), None);
        }
        if tool.contains("click") {
            return make(K::Browser, "🖱️", tr!("Clicando na página"), None);
        }
        if tem(&tool, &["type", "fill", "form"]) {
            return make(K::Browser, "⌨️", tr!("Preenchendo formulário"), None);
        }
        if tem(&tool, &["snapshot", "read", "get_page", "find"]) {
            return make(K::Browser, "🧭", tr!("Lendo a página"), None);
        }
        return make(K::Browser, "🧭", &trf!("Navegador: {acao}", acao = humanize(&tool)), None);
    }
    if s.contains("github") {
        return make(K::Mcp, "🐙", &format!("GitHub: {}", humanize(&tool)), None);
    }
    if tem(&s, &["gmail", "mail"]) {
        return make(K::Mcp, "✉️", &trf!("E-mail: {acao}", acao = humanize(&tool)), None);
    }
    if tem(&s, &["drive", "docs", "notion", "confluence"]) {
        return make(K::Mcp, "📄", &format!("{srv}: {}", humanize(&tool)), None);
    }
    if tem(&s, &["sql", "postgres", "mysql", "mongo", "elastic", "redis", "db"]) {
        return make(K::Mcp, "🗄️", &trf!("Banco ({srv}): {acao}", srv, acao = humanize(&tool)), None);
    }
    make(K::Mcp, "🔌", &format!("{srv}: {}", humanize(&tool)), None)
}

static VAZIO: LazyLock<Map<String, Value>> = LazyLock::new(Map::new);

/// `rawInput && typeof rawInput === 'object' ? rawInput : {}` (lista vale como objeto sem campos).
fn objeto(raw: &Value) -> &Map<String, Value> {
    raw.as_object().unwrap_or(&VAZIO)
}

/// Descreve uma chamada de ferramenta do Claude Code.
pub fn describe_tool(name: &str, raw_input: &Value) -> ActivityDescription {
    use ActivityKind as K;
    let input = objeto(raw_input);
    let s = |k: &str| txt(input, k);
    let file = ou(ou(s("file_path"), s("notebook_path")), s("path"));
    let arquivo = Some(file);

    match name {
        "Read" => {
            if IMAGE_EXT.is_match(file) {
                return make(K::Read, "🖼️", &trf!("Olhando {arquivo}", arquivo = basename(file)), arquivo);
            }
            if PDF_EXT.is_match(file) {
                return make(K::Read, "📕", &trf!("Lendo {arquivo}", arquivo = basename(file)), arquivo);
            }
            let t = if file.is_empty() { tr!("Lendo arquivo").into() } else { trf!("Lendo {arquivo}", arquivo = basename(file)) };
            make(K::Read, "📖", &t, arquivo)
        }
        "Edit" | "MultiEdit" => {
            let t = if file.is_empty() { tr!("Editando arquivo").into() } else { trf!("Editando {arquivo}", arquivo = basename(file)) };
            make(K::Edit, "✏️", &t, arquivo)
        }
        "Write" => {
            let t = if file.is_empty() { tr!("Escrevendo arquivo").into() } else { trf!("Escrevendo {arquivo}", arquivo = basename(file)) };
            make(K::Write, "📝", &t, arquivo)
        }
        "NotebookEdit" => make(K::Edit, "📓", &trf!("Editando notebook {arquivo}", arquivo = basename(file)), arquivo),
        "Glob" => {
            let padrao = truncate(ou(s("pattern"), tr!("arquivos")), 30);
            make(K::Search, "🔎", &trf!("Procurando {padrao}", padrao), Some(s("pattern")))
        }
        "Grep" => {
            let pat = s("pattern");
            let t = if pat.is_empty() { tr!("Buscando no código").into() } else { trf!("Buscando “{texto}”", texto = truncate(pat, 26)) };
            make(K::Search, "🔎", &t, Some(pat))
        }
        "LS" => {
            let b = basename(file);
            let pasta = ou(&b, tr!("pasta"));
            make(K::Read, "📂", &trf!("Listando {pasta}", pasta), arquivo)
        }
        "Bash" | "PowerShell" => describe_command(s("command"), Some(s("description"))),
        "BashOutput" | "TaskOutput" => make(K::Run, "📟", tr!("Conferindo saída do terminal"), None),
        "Monitor" => make(K::Run, "📟", tr!("Monitorando um processo"), Some(ou(s("description"), s("command")))),
        "KillShell" | "KillBash" | "TaskStop" => make(K::Run, "🛑", tr!("Parando um processo"), None),
        "WebSearch" => {
            let q = s("query");
            let t = if q.is_empty() { tr!("Pesquisando na web").into() } else { trf!("Pesquisando “{texto}”", texto = truncate(q, 28)) };
            make(K::Web, "🌐", &t, Some(q))
        }
        "WebFetch" => {
            let url = s("url");
            let t = if url.is_empty() { tr!("Lendo uma página").into() } else { trf!("Lendo {arquivo}", arquivo = domain_of(url)) };
            make(K::Web, "🌐", &t, Some(url))
        }
        "TodoWrite" => {
            let todos: Vec<&Value> = input.get("todos").and_then(Value::as_array).map(|a| a.iter().filter(|t| js::e_objeto(Some(t))).collect()).unwrap_or_default();
            let done = todos.iter().filter(|t| js::campo(Some(t), "status").and_then(Value::as_str) == Some("completed")).count();
            let detalhe = (!todos.is_empty()).then(|| trf!("{feitas}/{total} concluídas", feitas = done, total = todos.len()));
            make(K::Plan, "🗒️", tr!("Atualizando a lista de tarefas"), detalhe.as_deref())
        }
        "TaskCreate" => {
            let titulo = ou(s("subject"), tr!("sem título"));
            make(K::Plan, "🗒️", &trf!("Nova tarefa: {titulo}", titulo), Some(s("description")))
        }
        "TaskUpdate" => match s("status") {
            "completed" => make(K::Plan, "✅", &trf!("Concluiu a tarefa #{id}", id = s("taskId")), None),
            "in_progress" => make(K::Plan, "🗒️", &trf!("Começou a tarefa #{id}", id = s("taskId")), None),
            _ => make(K::Plan, "🗒️", &trf!("Atualizando a tarefa #{id}", id = s("taskId")), None),
        },
        "TaskList" | "TaskGet" => make(K::Plan, "🗒️", tr!("Revisando as tarefas"), None),
        "EnterPlanMode" => make(K::Plan, "🧭", tr!("Entrando no modo de planejamento"), None),
        "ExitPlanMode" => make(K::Plan, "🧭", tr!("Apresentando o plano"), None),
        "Agent" | "Task" => {
            let d = s("description");
            let t = if d.is_empty() { tr!("Chamando um subagente").into() } else { trf!("Delegando: {tarefa}", tarefa = d) };
            let detalhe: Vec<&str> = [s("subagent_type"), s("prompt")].into_iter().filter(|x| !x.is_empty()).collect();
            make(K::Delegate, "👥", &t, Some(&detalhe.join(" — ")))
        }
        "Workflow" => make(K::Delegate, "🕸️", tr!("Orquestrando um workflow"), None),
        "StructuredOutput" => make(K::Communicate, "📤", tr!("Entregando o resultado"), None),
        "ListAgents" => make(K::Communicate, "👥", tr!("Conferindo a equipe"), None),
        "SendMessage" => {
            let destino = ou(s("to"), tr!("outro agente"));
            make(K::Communicate, "💬", &trf!("Mensagem para {destino}", destino), Some(s("message")))
        }
        "AskUserQuestion" => {
            let qs = input.get("questions").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
            let questions = ask_questions(qs);
            let primeira = js::campo(qs.first(), "question").and_then(Value::as_str);
            let mut d = make(K::Ask, "❓", tr!("Fazendo uma pergunta a você"), primeira);
            d.questions = questions;
            d
        }
        "Skill" => make(K::Skill, "🧩", &trf!("Usando a skill {skill}", skill = ou(s("skill"), s("command"))), None),
        "SlashCommand" => make(K::Skill, "⌨️", &trf!("Rodando {programa}", programa = s("command")), None),
        "ToolSearch" => make(K::Other, "🧰", tr!("Procurando ferramentas"), None),
        "ListMcpResourcesTool" | "ReadMcpResourceTool" => make(K::Mcp, "🔌", tr!("Lendo recursos MCP"), None),
        "Artifact" => make(K::Other, "🖼️", tr!("Publicando uma página"), None),
        "ArtifactData" | "ArtifactComments" => make(K::Other, "🖼️", tr!("Atualizando uma página publicada"), None),
        "CronCreate" | "CronDelete" | "CronList" | "ScheduleWakeup" | "RemoteTrigger" => make(K::Plan, "⏰", tr!("Agendando uma tarefa"), None),
        "EnterWorktree" | "ExitWorktree" => make(K::Git, "🌿", tr!("Trocando de worktree"), None),
        "PushNotification" | "SendUserFile" => make(K::Communicate, "📣", tr!("Enviando algo para você"), None),
        _ if name.starts_with("mcp__") => describe_mcp(name, input),
        _ => make(K::Other, "🛠️", &trf!("Usando {ferramenta}", ferramenta = name), None),
    }
}

/// Atividade para um prompt do usuário.
pub fn describe_prompt(text: &str) -> ActivityDescription {
    make(ActivityKind::Prompt, "📨", &trf!("Nova tarefa: “{texto}”", texto = truncate(text, 30)), Some(text))
}

pub fn format_duration(ms: f64) -> String {
    let s = js::round(ms / 1000.0) as i64;
    if s < 60 {
        return format!("{s}s");
    }
    let m = s / 60;
    if m < 60 {
        return if s % 60 != 0 { trf!("{m}min {s}s", m, s = s % 60) } else { trf!("{m}min", m) };
    }
    if m % 60 != 0 { trf!("{h}h {m}min", h = m / 60, m = m % 60) } else { format!("{}h", m / 60) }
}

// ------------------------------------------------------------------ shells (espera por comandos)

/// Rótulo (≤ 46 caracteres) e comando (≤ 300) de um Bash/Monitor que o agente vai esperar, já mascarados.
/// O rótulo é o `description` da ferramenta; sem ele, o resumo do comando ("Rodando testes").
pub fn describe_shell_job(name: &str, raw_input: &Value) -> ShellJobDescription {
    let input = objeto(raw_input);
    let kind = if name == "Monitor" { ShellKind::Monitor } else { ShellKind::Shell };
    let ws = input.get("ws").and_then(Value::as_object).map_or("", |w| txt(w, "url"));
    let command = ou(js::trim(txt(input, "command")), js::trim(ws));
    let description = js::trim(txt(input, "description"));
    let label = if !description.is_empty() {
        truncate(&mask_secrets(js::corta16(description, MAX_TEXT * 8)), MAX_TEXT)
    } else if kind == ShellKind::Monitor {
        if ws.is_empty() { tr!("Monitorando um processo").into() } else { trf!("Escutando {site}", site = domain_of(ws)) }
    } else if !command.is_empty() {
        describe_command(command, None).text
    } else {
        tr!("Comando no terminal").into()
    };
    let command = (!command.is_empty()).then(|| truncate(&mask_secrets(js::corta16(command, MAX_DETAIL * 4)), MAX_DETAIL));
    ShellJobDescription { label, command, kind }
}

static DOIS_PONTOS_FIM: LazyLock<Regex> = LazyLock::new(|| re(r":\s*$", ""));

/// "<prefixo><rótulo><sufixo>" cabendo em MAX_TEXT: só o rótulo é cortado (a duração nunca some).
fn fit_label(prefix: &str, label: Option<&str>, suffix: &str) -> String {
    match vazio_e_none(label) {
        None => format!("{}{suffix}", DOIS_PONTOS_FIM.replace(prefix, "")),
        Some(l) => {
            let room = (MAX_TEXT as i64 - js::len16(prefix) as i64 - js::len16(suffix) as i64).max(8) as usize;
            format!("{prefix}{}{suffix}", truncate(l, room))
        }
    }
}

/// Atividades especiais (o `SPECIAL` do TS).
pub mod special {
    use super::*;

    pub fn think() -> ActivityDescription {
        make(ActivityKind::Think, "💭", tr!("Pensando…"), None)
    }
    pub fn respond(text: Option<&str>) -> ActivityDescription {
        make(ActivityKind::Respond, "💬", tr!("Escrevendo a resposta"), text)
    }
    pub fn turn_done(ms: Option<f64>) -> ActivityDescription {
        match ms.filter(|m| *m != 0.0 && !m.is_nan()) {
            Some(m) => make(ActivityKind::Done, "✅", &trf!("Concluiu em {tempo}", tempo = format_duration(m)), None),
            None => make(ActivityKind::Done, "✅", tr!("Concluiu"), None),
        }
    }
    pub fn error(tool: Option<&str>, detail: Option<&str>) -> ActivityDescription {
        let t = vazio_e_none(tool).map_or(tr!("Algo deu errado").into(), |t| trf!("Erro em {ferramenta}", ferramenta = t));
        make(ActivityKind::Error, "⚠️", &t, detail)
    }
    pub fn interrupted() -> ActivityDescription {
        make(ActivityKind::Wait, "✋", tr!("Interrompido por você"), None)
    }
    pub fn compact() -> ActivityDescription {
        make(ActivityKind::Compact, "🧹", tr!("Organizando a memória (compactando)"), None)
    }
    pub fn waiting(reason: Option<&str>) -> ActivityDescription {
        let t = vazio_e_none(reason).map_or(tr!("Precisa de você").into(), |r| trf!("Precisa de você: {motivo}", motivo = r));
        make(ActivityKind::Wait, "✋", &t, None)
    }
    pub fn background_result(summary: Option<&str>) -> ActivityDescription {
        make(ActivityKind::Other, "📬", tr!("Recebeu resultado em segundo plano"), summary)
    }
    pub fn api_retry() -> ActivityDescription {
        make(ActivityKind::Wait, "🔁", tr!("Instabilidade na API, tentando de novo"), None)
    }
    pub fn rejected(tool: Option<&str>) -> ActivityDescription {
        let t = vazio_e_none(tool).map_or(tr!("Você recusou a ação").into(), |t| trf!("Você recusou: {ferramenta}", ferramenta = t));
        make(ActivityKind::Wait, "🚫", &t, None)
    }
    pub fn cleared() -> ActivityDescription {
        make(ActivityKind::Compact, "🧽", tr!("Começou uma conversa nova (/clear)"), None)
    }
    pub fn supervising() -> ActivityDescription {
        make(ActivityKind::Delegate, "👥", tr!("Acompanhando os subagentes"), None)
    }
    pub fn answered(question: Option<&str>) -> ActivityDescription {
        make(ActivityKind::Ask, "💬", tr!("Recebeu a sua resposta"), question)
    }
    /// Balão do status 'shell': "Esperando o shell: <rótulo>" (ou "Esperando 2 shells: ..."). `n` padrão do TS: 1.
    pub fn waiting_shell(label: Option<&str>, n: u32, detail: Option<&str>) -> MarkedDescription {
        let prefixo = if n > 1 { trf!("Esperando {n} shells: ", n) } else { tr!("Esperando o shell: ").into() };
        MarkedDescription { desc: make(ActivityKind::Wait, "⏳", &fit_label(&prefixo, label, ""), detail), tool: SHELL_WAIT_TOOL, error: false }
    }
    /// Fim de um shell em segundo plano (marcador 'ShellDone'): sucesso "Shell terminou: <rótulo> (<duração>)",
    /// falha "Shell falhou: <rótulo>" e morto "Shell interrompido: <rótulo>" (os dois com `error`).
    pub fn shell_done(label: Option<&str>, outcome: ShellOutcome, ms: Option<f64>, detail: Option<&str>) -> MarkedDescription {
        match outcome {
            ShellOutcome::Failed => {
                MarkedDescription { desc: make(ActivityKind::Run, "❌", &fit_label(tr!("Shell falhou: "), label, ""), detail), tool: SHELL_DONE_TOOL, error: true }
            }
            ShellOutcome::Killed => MarkedDescription {
                desc: make(ActivityKind::Run, "🛑", &fit_label(tr!("Shell interrompido: "), label, ""), detail),
                tool: SHELL_DONE_TOOL,
                error: true,
            },
            ShellOutcome::Ok => {
                let took = ms.filter(|m| *m >= 1_000.0).map(|m| format!(" ({})", format_duration(m))).unwrap_or_default();
                MarkedDescription { desc: make(ActivityKind::Run, "✅", &fit_label(tr!("Shell terminou: "), label, &took), detail), tool: SHELL_DONE_TOOL, error: false }
            }
        }
    }
}

/// Traduz o `waitingFor` do registro de sessões do Claude Code.
pub fn describe_waiting_for(raw: Option<&str>) -> String {
    let Some(raw) = vazio_e_none(raw) else { return tr!("responder no terminal").into() };
    let r = raw.to_lowercase();
    match r.as_str() {
        "input needed" => return tr!("responder uma pergunta").into(),
        "worker request" => return tr!("aprovar o pedido de um worker").into(),
        "sandbox request" => return tr!("aprovar acesso do sandbox").into(),
        "dialog open" => return tr!("fechar um diálogo aberto").into(),
        _ => {}
    }
    if r.contains("permission") || r.contains("approve") || r.contains("allow") {
        return tr!("aprovar uma permissão").into();
    }
    if r.contains("trust") {
        return tr!("confiar nesta pasta").into();
    }
    truncate(raw, 40)
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn t(cmd: &str) -> String {
        describe_command(cmd, None).text
    }
    fn td(cmd: &str, desc: &str) -> String {
        describe_command(cmd, Some(desc)).text
    }
    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    // describeCommand
    #[test]
    fn so_a_primeira_linha_decide_heredoc_nao_confunde() {
        assert_eq!(t("cat > /tmp/x/notas.md <<'EOF'\nrodar vitest depois\nEOF"), "Escrevendo notas.md");
        assert_eq!(t("cat <<'EOF' > server/README.md\n# x\nEOF"), "Escrevendo README.md");
        assert_eq!(t("python3 - <<'EOF'\nimport os\nEOF"), "Executando um script Python");
        assert_eq!(t("node -e 'console.log(1)'"), "Executando um script Node");
    }

    #[test]
    fn comandos_comuns() {
        assert_eq!(t("npx vitest run server"), "Rodando testes");
        assert_eq!(t("cd /x && git commit -m \"feat\""), "Fazendo commit");
        assert_eq!(t("node scripts/shot.mjs http://x out.png"), "Executando shot.mjs");
        assert_eq!(t("tail -n 20 server.log"), "Lendo server.log");
        assert_eq!(t("tee -a log.txt"), "Escrevendo log.txt");
    }

    /// PowerShell: o `Set-Location` (e as variáveis) antes do comando é preparação, como o `cd` do Bash.
    #[test]
    fn powershell_entrar_na_pasta_nao_e_o_comando() {
        assert_eq!(t("Set-Location C:\\novo\\jogo; git commit -m \"feat\""), "Fazendo commit");
        assert_eq!(t("set-location C:\\novo; npx vitest run"), "Rodando testes");
        assert_eq!(t("$env:PATH = \"C:\\bin;$env:PATH\"; Set-Location C:\\x; git commit -m x"), "Fazendo commit");
        assert_eq!(t("Set-Location C:\\novo\\jogo"), "Mudando de pasta");
        assert_ne!(describe_shell_job("PowerShell", &json!({ "command": "Set-Location C:\\x; cargo build" })).label, "Rodando Set-Location");
    }

    // describeCommand em português (casos reais que caíam no inglês)
    #[test]
    fn primeira_linha_com_comando_de_verdade_prefixos_e_atribuicoes_nao_contam() {
        assert_eq!(td("S=/tmp/x\nnode scripts/shot.mjs x $S/a.png", "Screenshot real-data UI on port 4763"), "Executando shot.mjs");
        assert_eq!(td("ESCRITORIO_PORT=1 nohup npx tsx server/index.ts --dev > /tmp/s.log 2>&1 &", "Start real-data server"), "Executando index.ts");
        assert_eq!(t("set -e\nexport A=1\n# comentário\nnpm test"), "Rodando testes");
        assert_eq!(t("sleep 5 && curl -s localhost:4771/"), "Testando o servidor local (:4771/)");
        assert_eq!(t("(cd client && npm test)"), "Rodando testes");
        assert_eq!(t("bash -c \"npm run build\""), "Compilando o projeto");
        // Substituição de comando é parte da atribuição, não um comando.
        assert_eq!(
            t(r#"S=/tmp/x; NOW=$(date +%s); echo "{\"a\":$((NOW+1))}" | HOME=$S node scripts/statusline-tap.mjs; ls $S"#),
            "Executando statusline-tap.mjs"
        );
    }

    #[test]
    fn leitores_cortados_no_primeiro_pipe_ponto_e_virgula_ou_e() {
        assert_eq!(td("sed -n 1,80p rug.ts", "Read art rug implementation"), "Lendo rug.ts");
        assert_eq!(t("sed -n '140,700p' server/sources/transcript.ts"), "Lendo transcript.ts");
        assert_eq!(t("cat a.ts b.ts | head -700"), "Lendo a.ts e b.ts");
        assert_eq!(t("cat a.ts b.ts c.ts"), "Lendo a.ts e mais 2");
        assert_eq!(t("head -30 x.ts; ls | head"), "Lendo x.ts");
        assert_eq!(t("awk '{print $1}' data.csv"), "Lendo data.csv");
        assert_eq!(t("tail -f /tmp/server.log"), "Acompanhando server.log");
        assert_eq!(t("wc -l server/*.ts shared/*.ts scripts/*"), "Contando linhas de 3 arquivos");
        assert_eq!(t("echo \"---\"; tail -n 20 server.log"), "Lendo server.log");
    }

    #[test]
    fn processos_rede_busca_e_edicao() {
        assert_eq!(td("pkill -f \"vite.*4771\"", "Stop preview"), "Parando um processo");
        assert_eq!(t("ps aux | grep vite"), "Conferindo processos");
        assert_eq!(t("lsof -i :4771"), "Conferindo quem usa a porta 4771");
        assert_eq!(t("curl -s localhost:4763/api/snapshot | jq .rev"), "Testando a API local (:4763/api/snapshot)");
        assert_eq!(t("curl http://127.0.0.1:4747/api/health"), "Testando a API local (:4747/api/health)");
        assert_eq!(t("curl -o out.png -sS https://www.example.com/x.png"), "Chamando example.com");
        assert_eq!(t(r#"grep "a\|b" file.ts"#), "Buscando “a | b”");
        assert_eq!(t(r#"sed -i "" "s/a/b/" src/x.ts"#), "Editando x.ts");
        assert_eq!(t("echo \"oi\" > saida.txt"), "Escrevendo saida.txt");
        assert_eq!(t("npx tsc --noEmit -p server/tsconfig.json"), "Conferindo os tipos (TypeScript)");
        assert_eq!(t("VITE_PORT=4771 nohup npx vite --config vite.config.ts --strictPort > x.log 2>&1 &"), "Subindo o servidor de dev");
        assert_eq!(t("git -C /x status --short"), "Conferindo o git status");
        assert_eq!(t("npm run docker:up -- --no-build"), "Rodando o script docker:up");
    }

    #[test]
    fn lacos_o_corpo_decide() {
        assert_eq!(t("for f in a.ts b.ts; do wc -l $f; done"), "Contando linhas");
        assert_eq!(t("for f in *.ts\ndo\n  cat $f\ndone"), "Lendo arquivo");
    }

    #[test]
    fn description_so_vira_texto_em_portugues() {
        assert_eq!(td("ffmpeg -i a.mp4 b.gif", "Converte o vídeo para gif"), "Converte o vídeo para gif");
        let en = describe_command("ffmpeg -i a.mp4 b.gif", Some("Convert video to gif"));
        assert_eq!(en.text, "Rodando ffmpeg");
        assert_eq!(en.detail.as_deref(), Some("Convert video to gif — ffmpeg -i a.mp4 b.gif"));
        assert_eq!(t("$(weird) | x"), "Rodando um comando no terminal");
        assert!(!looks_portuguese("Count transcripts containing cost-state lines"));
        assert!(looks_portuguese("Roda os testes do servidor"));
    }

    // segredos mascarados
    #[test]
    fn comandos_com_tokens_senhas_e_chaves() {
        let d = describe_command(r#"curl -sS -H "Authorization: Bearer FAKE_TOKEN_123" https://api.example.com/v1"#, None);
        assert_eq!(d.text, "Chamando api.example.com");
        assert_eq!(d.detail.as_deref(), Some(r#"curl -sS -H "Authorization: ***" https://api.example.com/v1"#));
        assert_eq!(describe_command("curl -u admin:s3cr3t https://x.com/api", None).detail.as_deref(), Some("curl -u admin:*** https://x.com/api"));
        assert_eq!(
            describe_command("GITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz123456 gh pr list", None).detail.as_deref(),
            Some("GITHUB_TOKEN=*** gh pr list")
        );
        assert_eq!(
            describe_command(r#"psql "postgres://user:pa55word@db.host:5432/app""#, None).detail.as_deref(),
            Some(r#"psql "postgres://user:***@db.host:5432/app""#)
        );
        assert_eq!(mask_secrets("x sk-ant-api03-abcdefghijklmnop y"), "x sk-*** y");
        assert_eq!(mask_secrets("Bearer abcdef123456"), "Bearer ***");
        assert_eq!(mask_secrets(r#"curl "https://x.com/?token=abc&x=1" --password hunter2"#), r#"curl "https://x.com/?token=***&x=1" --password ***"#);
        assert_eq!(mask_secrets(r#"{"password": "x", "max_tokens": 100}"#), r#"{"password": "***", "max_tokens": 100}"#);
        assert_eq!(mask_secrets("AKIAABCDEFGHIJKLMNOP eyJhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4f"), "AKIA*** eyJ***");
        // Prompt do usuário com um token colado.
        assert_eq!(describe_prompt("usa a chave sk-proj-0123456789abcdef pra testar").detail.as_deref(), Some("usa a chave sk-*** pra testar"));
    }

    #[test]
    fn webhooks_e_tokens_npm_hf_o_segredo_some_o_host_fica() {
        // Montado em partes, como no TS.
        let slack = ["https://hooks.slack.com/services", "T00000000", "B00000000", &"X".repeat(24)].join("/");
        assert_eq!(mask_secrets(&format!("curl -X POST {slack}")), "curl -X POST https://hooks.slack.com/services/***");
        assert_eq!(
            mask_secrets("https://discord.com/api/webhooks/123456789012345678/AbCdEfGhIjKlMnOpQrStUvWxYz-_0123456789"),
            "https://discord.com/api/webhooks/***"
        );
        assert_eq!(
            mask_secrets("https://discordapp.com/api/webhooks/123456789012345678/AbCdEfGhIjKlMnOpQrStUvWxYz-_0123456789"),
            "https://discordapp.com/api/webhooks/***"
        );
        assert_eq!(
            mask_secrets("curl https://api.telegram.org/bot123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsawX/sendMessage"),
            "curl https://api.telegram.org/bot***/sendMessage"
        );
        assert_eq!(mask_secrets("usa npm_1234567890abcdef1234567890abcdef1234 no ci"), "usa npm_*** no ci");
        assert_eq!(mask_secrets("chave hf_abcdefghijklmnopqrstuvwxyz01234567 solta"), "chave hf_*** solta");
    }

    #[test]
    fn texto_comum_com_npm_ou_hf_nao_e_segredo() {
        let s = "rode npm test e npm run build; o modelo hf da huggingface usa npm_config_cache";
        assert_eq!(mask_secrets(s), s);
    }

    #[test]
    fn shell_palavras_e_segmentos() {
        assert_eq!(shell_words(r#"a 'b c' "d \"e\"" f\ g ''"#), strs(&["a", "b c", "d \"e\"", "f g", ""]));
        assert_eq!(split_shell(r#"a && b | c; d & e 2>&1 || f "x|y" $(g; h)"#), strs(&["a", "b", "c", "d", "e 2>&1", r#"f "x|y" $(g; h)"#]));
        assert_eq!(shell_words("X=$(date +%s) y `a b` z"), strs(&["X=$(date +%s)", "y", "`a b`", "z"]));
    }

    // atividades
    #[test]
    fn todowrite_ignora_itens_que_nao_sao_objetos_e_tolera_tarefas_sem_status() {
        assert_eq!(
            describe_tool("TodoWrite", &json!({ "todos": [null] })),
            ActivityDescription { kind: ActivityKind::Plan, icon: "🗒️", text: "Atualizando a lista de tarefas".into(), detail: None, questions: vec![] }
        );
        let d = describe_tool(
            "TodoWrite",
            &json!({ "todos": [null, null, "inválido", 42, false, { "content": "Sem status" }, { "content": "Pronta", "status": "completed" }, { "content": "Pendente", "status": "pending" }] }),
        );
        assert_eq!(d.detail.as_deref(), Some("1/3 concluídas"));
    }

    #[test]
    fn ferramentas_e_especiais_em_pt_br() {
        let d = describe_tool("Agent", &json!({ "description": "Revisar código", "subagent_type": "Explore" }));
        assert_eq!((d.kind, d.text.as_str()), (ActivityKind::Delegate, "Delegando: Revisar código"));
        assert_eq!(special::rejected(Some("Write")).text, "Você recusou: Write");
        assert_eq!(special::cleared().kind, ActivityKind::Compact);
        assert_eq!(describe_waiting_for(Some("worker request")), "aprovar o pedido de um worker");
        assert_eq!(describe_waiting_for(None), "responder no terminal");
        let ia = describe_tool("mcp__office__pedir_ao_gemini", &json!({ "prompt": "Resuma o log" }));
        assert_eq!((ia.kind, ia.text.as_str(), ia.detail.as_deref()), (ActivityKind::Mcp, "Perguntando ao Gemini", Some("Resuma o log")));
        assert_eq!(describe_tool("mcp__office__pedir_ao_chatgpt", &json!({})).text, "Perguntando ao ChatGPT");
        assert_eq!(describe_tool("mcp__office__pedir_ao_nemotron", &json!({})).text, "Perguntando ao Nemotron");
        // uma IA cadastrada: o nome que a pessoa deu (o app o passa ao núcleo) ou, sem ele, o id com maiúsculas
        crate::conversa::definir_nomes_das_ias(vec![("exemplo_atividade".into(), "Exemplo IA".into())]);
        assert_eq!(describe_tool("mcp__office__pedir_ao_exemplo_atividade", &json!({ "prompt": "Traduza" })).text, "Perguntando ao Exemplo IA");
        assert_eq!(describe_tool("mcp__office__pedir_ao_sem_nome_x", &json!({})).text, "Perguntando ao Sem Nome X");
        // o que não é um id de IA não vira IA
        assert_ne!(describe_tool("mcp__office__pedir_ao_Maiuscula", &json!({})).text, "Perguntando ao Maiuscula");
        assert_eq!(crate::conversa::outra_ia("mcp__outro__pedir_ao_exemplo_atividade"), None);
        let gi = describe_tool("mcp__office__gerar_imagem", &json!({ "prompt": "Um gato" }));
        assert_eq!((gi.text.as_str(), gi.detail.as_deref()), ("Gerando imagem", Some("Um gato")));
        assert_eq!(describe_tool("mcp__office__pixelizar_imagem", &json!({ "input": "a.png" })).text, "Pixelizando imagem");
        assert_eq!(describe_tool("mcp__office__comparar_imagens", &json!({ "a": "a.png" })).text, "Comparando imagens");
    }

    // shells
    #[test]
    fn rotulo_do_job_description_mascarada_ou_resumo_do_comando() {
        assert_eq!(
            describe_shell_job("Bash", &json!({ "command": "vendor/bin/phpunit", "description": "Rodar a suíte completa em grupos com phpunit" })),
            ShellJobDescription { label: "Rodar a suíte completa em grupos com phpunit".into(), command: Some("vendor/bin/phpunit".into()), kind: ShellKind::Shell }
        );
        assert_eq!(
            describe_shell_job("Bash", &json!({ "command": "GITHUB_TOKEN=ghp_0123456789abcdefghij npm run build" })),
            ShellJobDescription { label: "Compilando o projeto".into(), command: Some("GITHUB_TOKEN=*** npm run build".into()), kind: ShellKind::Shell }
        );
        assert_eq!(
            describe_shell_job("Bash", &json!({ "command": "x", "description": "Deploy com --token abc123def456 em produção de um serviço muito importante" })).label,
            "Deploy com --token *** em produção de um serv…"
        );
        let m = describe_shell_job("Monitor", &json!({ "description": "erros no deploy.log", "command": "tail -f deploy.log" }));
        assert_eq!((m.label.as_str(), m.kind), ("erros no deploy.log", ShellKind::Monitor));
        assert_eq!(
            describe_shell_job("Monitor", &json!({ "ws": { "url": "wss://events.example.com/stream" } })),
            ShellJobDescription { label: "Escutando events.example.com".into(), command: Some("wss://events.example.com/stream".into()), kind: ShellKind::Monitor }
        );
    }

    #[test]
    fn balao_de_espera_e_fim_do_shell_sempre_em_ate_46_caracteres() {
        let w = special::waiting_shell(Some("Rodar a suíte"), 1, None);
        assert_eq!((w.desc.kind, w.desc.icon, w.desc.text.as_str(), w.tool), (ActivityKind::Wait, "⏳", "Esperando o shell: Rodar a suíte", "ShellWait"));
        assert_eq!(special::waiting_shell(Some("Build"), 3, None).desc.text, "Esperando 3 shells: Build");
        assert_eq!(special::waiting_shell(None, 1, None).desc.text, "Esperando o shell");
        let ok = special::shell_done(Some("Rodar a suíte completa em grupos com phpunit"), ShellOutcome::Ok, Some(482_000.0), Some("vendor/bin/phpunit"));
        assert_eq!(
            ok,
            MarkedDescription {
                desc: ActivityDescription {
                    kind: ActivityKind::Run,
                    icon: "✅",
                    text: "Shell terminou: Rodar a suíte compl… (8min 2s)".into(),
                    detail: Some("vendor/bin/phpunit".into()),
                    questions: vec![],
                },
                tool: "ShellDone",
                error: false,
            }
        );
        assert!(js::len16(&ok.desc.text) <= 46);
        assert_eq!(
            special::shell_done(Some("Migração"), ShellOutcome::Failed, None, None),
            MarkedDescription {
                desc: ActivityDescription { kind: ActivityKind::Run, icon: "❌", text: "Shell falhou: Migração".into(), detail: None, questions: vec![] },
                tool: "ShellDone",
                error: true,
            }
        );
        let k = special::shell_done(Some("Migração"), ShellOutcome::Killed, None, None);
        assert_eq!((k.desc.icon, k.desc.text.as_str(), k.error), ("🛑", "Shell interrompido: Migração", true));
    }

    // AskUserQuestion no escritório
    #[test]
    fn leva_as_perguntas_completas_com_opcoes() {
        let d = describe_tool(
            "AskUserQuestion",
            &json!({
                "questions": [
                    {
                        "question": "Qual banco usar?",
                        "header": "Banco",
                        "multiSelect": false,
                        "options": [{ "label": "Postgres", "description": "Relacional, já usado no projeto" }, { "label": "SQLite" }],
                    },
                    { "question": "Quais testes rodar?", "multiSelect": true, "options": [{ "label": "Unidade" }, { "label": "E2E" }] },
                ],
            }),
        );
        assert_eq!((d.kind, d.text.as_str(), d.detail.as_deref()), (ActivityKind::Ask, "Fazendo uma pergunta a você", Some("Qual banco usar?")));
        let opt = |index, label: &str, description: Option<&str>| AskOption { index, label: label.into(), description: description.map(Into::into) };
        assert_eq!(
            d.questions,
            vec![
                AskQuestion {
                    index: 0,
                    question: "Qual banco usar?".into(),
                    header: Some("Banco".into()),
                    multi_select: false,
                    options: vec![opt(0, "Postgres", Some("Relacional, já usado no projeto")), opt(1, "SQLite", None)],
                },
                AskQuestion {
                    index: 1,
                    question: "Quais testes rodar?".into(),
                    header: None,
                    multi_select: true,
                    options: vec![opt(0, "Unidade", None), opt(1, "E2E", None)],
                },
            ]
        );
    }

    #[test]
    fn mascara_segredos_e_ignora_entradas_invalidas() {
        let d = describe_tool(
            "AskUserQuestion",
            &json!({ "questions": [null, { "question": "" }, { "question": "Usar a chave sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789?", "options": [{ "label": "" }, { "label": "Sim" }] }] }),
        );
        assert_eq!(d.questions.len(), 1);
        assert!(!d.questions[0].question.contains("abcdefghijklmnop"));
        // As posições são as do original (a resposta pelo escritório volta por elas), com as inválidas contadas.
        assert_eq!(d.questions[0].index, 2);
        assert_eq!(d.questions[0].options, vec![AskOption { index: 1, label: "Sim".into(), description: None }]);
    }

    #[test]
    fn sem_perguntas_validas_nao_cria_o_campo() {
        assert!(describe_tool("AskUserQuestion", &json!({})).questions.is_empty());
    }
}
