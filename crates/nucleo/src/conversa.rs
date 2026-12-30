//! A conversa da sessão reconstruída do transcript JSONL do Claude Code: prompts, respostas, ferramentas e os
//! resultados delas, com segredos mascarados e textos truncados. Port de `server/sources/terminal.ts` (o parser) e da
//! leitura de `server/http/terminal.ts` ([`LeitorDeConversa`]: o fim do arquivo, ≈4 MB / últimas 500 entradas, e
//! depois só o que for novo).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use serde_json::{Map, Value};

use crate::atividade::{format_duration, mask_secrets, truncate};
use crate::cauda::FileTail;
use crate::js::{self, re};
use crate::tipos::{InputKind, Ms, OpcaoDaPergunta, PerguntaDaConversa, SystemLevel, TerminalEntry};
use crate::transcript::{fork_directive, parse_task_notification};

/// Mensagens na fila lembradas.
const FILA_MAX: usize = 20;

// ------------------------------------------------------------------ limites (caracteres)

/// Prompts do usuário e respostas do agente.
pub const TEXT_MAX: usize = 20_000;
pub const THINKING_MAX: usize = 8_000;
/// Argumentos de uma ferramenta (comando, diff, JSON...).
pub const INPUT_MAX: usize = 2_000;
/// Resultado de uma ferramenta: caracteres e linhas (o que passar disso vem com `truncated`).
pub const RESULT_MAX: usize = 4_000;
pub const RESULT_MAX_LINES: usize = 120;
/// Detalhe de uma entrada 'system'.
pub const DETAIL_MAX: usize = 4_000;
/// Argumento exibido no título de uma ferramenta: "Bash(…)".
pub const TITLE_ARG_MAX: usize = 100;
const SYSTEM_TEXT_MAX: usize = 200;
/// Ao recortar antes de mascarar, os últimos caracteres do recorte (onde poderia haver meio segredo) são descartados.
const TAIL_GUARD: usize = 256;
const SEEN_MAX: usize = 20_000;
const MSG_BLOCKS_MAX: usize = 64;

fn rec(v: Option<&Value>) -> Option<&Map<String, Value>> {
    v?.as_object()
}

/// Texto com algo além de espaços (sem aparar).
fn s(v: Option<&Value>) -> Option<&str> {
    v?.as_str().filter(|x| !js::trim(x).is_empty())
}

fn to_ms(v: Option<&Value>) -> Option<Ms> {
    match v? {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()).map(|f| f as Ms),
        Value::String(x) => js::data_para_ms(x),
        _ => None,
    }
}

// ------------------------------------------------------------------ texto: limpeza, máscara e corte

static REMINDER: LazyLock<Regex> = LazyLock::new(|| re(r"<system-reminder>[\s\S]*?(?:<\/system-reminder>|$)", "g"));
static ANSI: LazyLock<Regex> = LazyLock::new(|| re(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?|\x1b[@-_]", "g"));
static CONTROL: LazyLock<Regex> = LazyLock::new(|| re(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]", "g"));
static CR_NL: LazyLock<Regex> = LazyLock::new(|| re(r"\r+\n", "g"));
static LINHAS_VAZIAS_INICIO: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:[ \t]*\n)+", ""));

/// Tira lembretes de sistema (opcional), cores ANSI e o que o \r de barras de progresso sobrescreveu.
fn clean(s: &str, reminders: bool) -> String {
    let mut out = if reminders && s.contains("<system-reminder>") { REMINDER.replace_all(s, "").into_owned() } else { s.to_string() };
    if out.contains('\x1b') {
        out = ANSI.replace_all(&out, "").into_owned();
    }
    if out.contains('\r') {
        out = CR_NL
            .replace_all(&out, "\n")
            .split('\n')
            .map(|l| {
                let sem = l.trim_end_matches('\r');
                match sem.rfind('\r') {
                    Some(i) => &l[i + 1..],
                    None => sem,
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    CONTROL.replace_all(&out, "").into_owned()
}

/// Limpa e mascara no máximo `window` unidades UTF-16 de `raw`. `cut` = o original era maior.
fn safe_text(raw: &str, window: usize, reminders: bool) -> (String, bool) {
    if js::len16(raw) <= window {
        return (mask_secrets(&clean(raw, reminders)), false);
    }
    let masked = mask_secrets(&clean(js::corta16(raw, window), reminders));
    let n = js::len16(&masked).saturating_sub(TAIL_GUARD);
    (js::corta16(&masked, n).to_string(), true)
}

/// Corta um texto já mascarado em `max` unidades e `max_lines` linhas, preservando as quebras.
fn clip(s: &str, max: usize, max_lines: Option<usize>) -> (String, bool) {
    let len = js::len16(s);
    let mut end = len.min(max);
    if let Some(max_lines) = max_lines {
        // Posição (UTF-16) da n-ésima quebra de linha.
        let mut nls = s.chars().scan(0usize, |pos, c| {
            let at = *pos;
            *pos += c.len_utf16();
            Some((at, c))
        });
        let mut nl: Option<usize> = None;
        for _ in 0..max_lines {
            nl = nls.by_ref().find(|(_, c)| *c == '\n').map(|(at, _)| at);
            match nl {
                Some(p) if p < end => {}
                _ => break,
            }
        }
        if let Some(p) = nl
            && p < end
        {
            end = p;
        }
    }
    if end >= len {
        return (s.to_string(), false);
    }
    // corta16 nunca parte um emoji ao meio (o TS recua uma unidade nesse caso).
    (js::trim_end(js::corta16(s, end)).to_string(), true)
}

/// Texto multilinha pronto para exibir: limpo, mascarado, sem linhas vazias nas pontas e cortado.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub text: String,
    pub truncated: bool,
}

pub fn prepare(raw: &str, max: usize, max_lines: Option<usize>, reminders: bool) -> Prepared {
    let (texto, cut) = safe_text(raw, max * 2 + 1_024, reminders);
    let sem_inicio = LINHAS_VAZIAS_INICIO.replace(&texto, "");
    let (text, truncated) = clip(js::trim_end(&sem_inicio), max, max_lines);
    Prepared { text, truncated: truncated || cut }
}

/// Para entradas sem o campo `truncated`: o corte vira uma última linha "…".
pub fn marked(p: &Prepared) -> String {
    if p.truncated && !p.text.is_empty() { format!("{}\n…", p.text) } else { p.text.clone() }
}

/// Primeira linha não vazia, mascarada e cortada em `max` (com " …" se havia mais linhas).
pub fn one_line(raw: &str, max: usize, reminders: bool) -> String {
    let (text, cut) = safe_text(raw, max * 4 + TAIL_GUARD * 2, reminders);
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(i) = lines.iter().position(|l| !js::trim(l).is_empty()) else { return String::new() };
    let line = truncate(lines[i], max);
    let more = cut || lines[i + 1..].iter().any(|l| !js::trim(l).is_empty());
    if more && !line.ends_with('…') { format!("{line} …") } else { line }
}

/// Uma linha para o `text` de uma entrada 'system' e, se ela perdeu informação, o texto todo no `detail`.
fn line_and_detail(raw: &str, max: usize) -> (String, Option<String>) {
    let line = one_line(raw, max, true);
    if line.ends_with('…') { (line, Some(raw.to_string())) } else { (line, None) }
}

/// `<tag>conteúdo</tag>` (o primeiro).
fn inner<'t>(text: &'t str, tag: &str) -> Option<&'t str> {
    let abre = format!("<{tag}>");
    let fecha = format!("</{tag}>");
    let ini = text.find(&abre)? + abre.len();
    let fim = text[ini..].find(&fecha)? + ini;
    Some(&text[ini..fim])
}

// ------------------------------------------------------------------ ferramentas

/// Título e argumentos de uma chamada de ferramenta, no estilo do Claude Code: "Bash(npm test)".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolView {
    pub title: String,
    pub input: Option<String>,
    pub input_kind: Option<InputKind>,
    /// AskUserQuestion: as perguntas (o texto continua em `input`).
    pub perguntas: Vec<PerguntaDaConversa>,
}

fn perguntas_de(raw: Option<&Value>) -> Vec<PerguntaDaConversa> {
    let qs: Vec<&Map<String, Value>> = raw.and_then(Value::as_array).map(|a| a.iter().filter_map(|q| rec(Some(q))).filter(|q| s(q.get("question")).is_some()).collect()).unwrap_or_default();
    qs.into_iter()
        .take(6)
        .map(|q| PerguntaDaConversa {
            pergunta: truncate(&mask_secrets(s(q.get("question")).unwrap_or("")), 400),
            tag: s(q.get("header")).map(|h| truncate(h, 40)),
            varias: q.get("multiSelect") == Some(&Value::Bool(true)),
            opcoes: q
                .get("options")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|o| rec(Some(o))).filter(|o| s(o.get("label")).is_some()).take(12).collect::<Vec<_>>())
                .unwrap_or_default()
                .into_iter()
                .map(|o| OpcaoDaPergunta {
                    rotulo: truncate(&mask_secrets(s(o.get("label")).unwrap_or("")), 200),
                    descricao: s(o.get("description")).map(|d| truncate(&mask_secrets(d), 300)),
                })
                .collect(),
        })
        .collect()
}

fn rel_path(p: &str, cwd: Option<&str>) -> String {
    let Some(cwd) = cwd else { return p.to_string() };
    if !js::e_absoluto(p) {
        return p.to_string();
    }
    let base = cwd.trim_end_matches(js::SEPARADORES);
    if base.is_empty() || p == base {
        return if base.is_empty() { p.to_string() } else { ".".into() };
    }
    match p.strip_prefix(base).filter(|r| r.starts_with(js::SEPARADORES)) {
        Some(r) => r[1..].to_string(),
        None => p.to_string(),
    }
}

fn titled(label: &str, arg: Option<&str>) -> String {
    let shown = arg.map(|a| one_line(a, TITLE_ARG_MAX, false)).unwrap_or_default();
    if shown.is_empty() { label.to_string() } else { format!("{label}({shown})") }
}

/// O argumento cabe inteiro no título (então não precisa se repetir no JSON).
fn fits_title(v: &str) -> bool {
    !v.contains('\n') && js::len16(js::trim(v)) <= TITLE_ARG_MAX
}

fn text_input(raw: Option<&str>, kind: InputKind) -> (Option<String>, Option<InputKind>) {
    let Some(raw) = raw.filter(|r| !js::trim(r).is_empty()) else { return (None, None) };
    let input = marked(&prepare(raw, INPUT_MAX, None, false));
    if input.is_empty() { (None, None) } else { (Some(input), Some(kind)) }
}

/// JSON indentado dos argumentos, sem as chaves já mostradas no título; nada se não sobrar nada.
fn json_input(input: &Map<String, Value>, omit: &[&str], cwd: Option<&str>) -> (Option<String>, Option<InputKind>) {
    let mut rest = Map::new();
    for (k, v) in input {
        if omit.contains(&k.as_str()) || v.is_null() || v.as_str() == Some("") {
            continue;
        }
        let v = match (k.as_str(), v) {
            ("path", Value::String(p)) => Value::String(rel_path(p, cwd)),
            _ => v.clone(),
        };
        rest.insert(k.clone(), v);
    }
    if rest.is_empty() {
        return (None, None);
    }
    let json = crate::modelo::json_recuado(&Value::Object(rest), 2);
    text_input(Some(&json), InputKind::Json)
}

/// Prefixa cada linha ("- " / "+ ") até `budget` unidades; o corte vira uma linha "<prefixo>…".
fn prefix_lines(text: &str, prefix: &str, budget: f64, source_cut: bool) -> String {
    let src = text.strip_suffix('\n').unwrap_or(text);
    let mut out: Vec<String> = Vec::new();
    let mut used = 0f64;
    for l in src.split('\n') {
        let line = format!("{prefix}{l}");
        let len = js::len16(&line) as f64;
        if used + len > budget {
            // Linha que não cabe (ex.: conteúdo minificado): mostra o começo dela.
            let room = (budget - used).floor();
            if room > (js::len16(prefix) + 20) as f64 {
                out.push(format!("{}…", js::trim_end(js::corta16(&line, room as usize))));
            } else {
                out.push(format!("{prefix}…"));
            }
            return out.join("\n");
        }
        out.push(line);
        used += len + 1.0;
    }
    if source_cut {
        out.push(format!("{prefix}…"));
    }
    out.join("\n")
}

/// Linhas "- antiga" / "+ nova" (mascaradas antes de qualquer corte).
fn diff_text(old_raw: &str, new_raw: &str, budget: usize) -> String {
    let (o, o_cut) = if old_raw.is_empty() { (String::new(), false) } else { safe_text(old_raw, budget * 2, false) };
    let (n, n_cut) = if new_raw.is_empty() { (String::new(), false) } else { safe_text(new_raw, budget * 2, false) };
    let b = budget as f64;
    let new_cost = b.min((js::len16(&n) as f64 * 1.1).ceil() + 8.0);
    let old_part = if o.is_empty() { String::new() } else { prefix_lines(&o, "- ", if n.is_empty() { b } else { (b / 2.0).max(b - new_cost) }, o_cut) };
    let new_part = if n.is_empty() { String::new() } else { prefix_lines(&n, "+ ", (b / 4.0).max(b - js::len16(&old_part) as f64), n_cut) };
    [old_part, new_part].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n")
}

fn diff_input(old_raw: &str, new_raw: &str) -> (Option<String>, Option<InputKind>) {
    let text = diff_text(old_raw, new_raw, INPUT_MAX);
    if text.is_empty() { (None, None) } else { (Some(text), Some(InputKind::Diff)) }
}

fn todo_list(raw: Option<&Value>) -> (String, usize, usize) {
    let items: Vec<&Map<String, Value>> = raw.and_then(Value::as_array).map(|a| a.iter().filter_map(|t| rec(Some(t))).collect()).unwrap_or_default();
    let mark = |st: Option<&Value>| match st.and_then(Value::as_str) {
        Some("completed") => "☒",
        Some("in_progress") => "◐",
        _ => "☐",
    };
    let lines: Vec<String> = items
        .iter()
        .map(|t| format!("{} {}", mark(t.get("status")), s(t.get("content")).or(s(t.get("subject"))).or(s(t.get("title"))).unwrap_or(tr!("(sem título)"))))
        .collect();
    let done = items.iter().filter(|t| t.get("status").and_then(Value::as_str) == Some("completed")).count();
    (lines.join("\n"), done, items.len())
}

fn questions_text(raw: Option<&Value>) -> String {
    let qs: Vec<&Map<String, Value>> = raw.and_then(Value::as_array).map(|a| a.iter().filter_map(|q| rec(Some(q))).collect()).unwrap_or_default();
    qs.iter()
        .map(|q| {
            let opts: Vec<&Map<String, Value>> = q.get("options").and_then(Value::as_array).map(|a| a.iter().filter_map(|o| rec(Some(o))).collect()).unwrap_or_default();
            let mut linhas = vec![s(q.get("question")).unwrap_or("").to_string()];
            for o in opts {
                let desc = s(o.get("description")).map(|d| format!(": {d}")).unwrap_or_default();
                linhas.push(format!("  - {}{desc}", s(o.get("label")).unwrap_or("")));
            }
            linhas.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn task_status(st: &str) -> &str {
    match st {
        "completed" => tr!("concluída"),
        "in_progress" => tr!("em andamento"),
        "pending" => tr!("pendente"),
        "deleted" => tr!("removida"),
        x => x,
    }
}

/// Os nomes das IAs que a pessoa cadastrou nas Configurações (o id → o nome), postos pelo app a cada mudança
/// ([`definir_nomes_das_ias`]): o núcleo não lê as Configurações.
static NOMES_DAS_IAS: std::sync::RwLock<Vec<(String, String)>> = std::sync::RwLock::new(Vec::new());

/// Guarda os nomes das IAs cadastradas (o id e o nome), para os cartões, a atividade e as permissões.
pub fn definir_nomes_das_ias(nomes: Vec<(String, String)>) {
    *NOMES_DAS_IAS.write().unwrap_or_else(|e| e.into_inner()) = nomes;
}

/// O nome amigável das ferramentas das outras IAs do app (o servidor MCP `office` do crate `ponte-ias`):
/// `mcp__office__pedir_ao_gemini` → "Gemini", `mcp__office__pedir_ao_chatgpt` → "ChatGPT",
/// `mcp__office__pedir_ao_nemotron` → "Nemotron"; uma IA cadastrada (`mcp__office__pedir_ao_<id>`) → o nome que a
/// pessoa deu ([`definir_nomes_das_ias`]) ou, sem ele (cadastrada numa sessão e removida depois), o id com
/// maiúsculas (`deep_seek` → "Deep Seek").
pub fn outra_ia(name: &str) -> Option<String> {
    let ferramenta = name.strip_prefix("mcp__office__")?;
    match ferramenta {
        "pedir_ao_gemini" => return Some("Gemini".into()),
        "pedir_ao_chatgpt" => return Some("ChatGPT".into()),
        "pedir_ao_nemotron" => return Some("Nemotron".into()),
        _ => {}
    }
    let id = ferramenta.strip_prefix("pedir_ao_")?;
    let valido = id.len() <= 24 && id.starts_with(|c: char| c.is_ascii_lowercase()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valido {
        return None;
    }
    let nomes = NOMES_DAS_IAS.read().unwrap_or_else(|e| e.into_inner());
    if let Some((_, nome)) = nomes.iter().find(|(i, n)| i == id && !n.trim().is_empty()) {
        return Some(nome.trim().to_string());
    }
    let titulo: Vec<String> = id
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next().map(|x| x.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect();
    Some(titulo.join(" "))
}

/// As ferramentas de imagem do app (o servidor MCP `office`): o nome amigável e o argumento que vai no título.
/// `mcp__office__gerar_imagem` → ("Gerar imagem", "prompt"), `mcp__office__pixelizar_imagem` → ("Pixelizar",
/// "input"), `mcp__office__comparar_imagens` → ("Comparar imagens", "a").
pub fn ferramenta_de_imagem(name: &str) -> Option<(&'static str, &'static str)> {
    match name.strip_prefix("mcp__office__")? {
        "gerar_imagem" => Some((tr!("Gerar imagem"), "prompt")),
        "pixelizar_imagem" => Some((tr!("Pixelizar"), "input")),
        "comparar_imagens" => Some((tr!("Comparar imagens"), "a")),
        _ => None,
    }
}

/// O texto de uma chamada às outras IAs: o pedido e, embaixo, os caminhos dados de contexto.
pub fn pedido_a_outra_ia(input: &Map<String, Value>) -> String {
    let prompt = input.get("prompt").and_then(Value::as_str).unwrap_or("");
    let caminhos: Vec<&str> = match input.get("paths") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        Some(Value::String(c)) => vec![c.as_str()],
        _ => Vec::new(),
    };
    if caminhos.is_empty() { prompt.to_string() } else { format!("{prompt}\n\n{}", caminhos.join("\n")) }
}

/// Título e argumentos de uma chamada de ferramenta, no estilo do Claude Code: "Bash(npm test)".
pub fn tool_view(name: &str, input: &Map<String, Value>, cwd: Option<&str>) -> ToolView {
    let g = |k: &str| s(input.get(k));
    let path = g("file_path").or(g("notebook_path")).or(g("path"));
    let rel = path.map(|p| rel_path(p, cwd));
    let rel = rel.as_deref();
    let txt = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    let v = |title: String, (input, input_kind): (Option<String>, Option<InputKind>)| ToolView { title, input, input_kind, perguntas: Vec::new() };
    match name {
        "Bash" | "PowerShell" => return v(titled(name, g("command")), text_input(g("command"), InputKind::Command)),
        "Monitor" => return v(titled("Monitor", g("description").or(g("command"))), text_input(g("command"), InputKind::Command)),
        "Read" | "LS" => return v(titled(name, rel), json_input(input, &["file_path", "path"], cwd)),
        "Edit" => return v(titled("Edit", rel), diff_input(txt("old_string"), txt("new_string"))),
        "MultiEdit" => {
            let edits: Vec<&Map<String, Value>> = input.get("edits").and_then(Value::as_array).map(|a| a.iter().filter_map(|e| rec(Some(e))).collect()).unwrap_or_default();
            let per = 200.max(INPUT_MAX / edits.len().max(1));
            let text = edits
                .iter()
                .take(12)
                .map(|e| diff_text(e.get("old_string").and_then(Value::as_str).unwrap_or(""), e.get("new_string").and_then(Value::as_str).unwrap_or(""), per))
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n@@\n");
            let (t, cut) = clip(&text, INPUT_MAX, None);
            let input = (!text.is_empty()).then(|| marked(&Prepared { text: t, truncated: cut }));
            let kind = input.as_ref().map(|_| InputKind::Diff);
            return v(titled("MultiEdit", rel), (input, kind));
        }
        "Write" => return v(titled("Write", rel), diff_input("", txt("content"))),
        "NotebookEdit" => return v(titled("NotebookEdit", rel), diff_input("", txt("new_source"))),
        "Grep" | "Glob" => return v(titled(name, g("pattern")), json_input(input, &["pattern"], cwd)),
        "WebFetch" => return v(titled("WebFetch", g("url")), text_input(g("prompt"), InputKind::Text)),
        "WebSearch" => return v(titled("WebSearch", g("query")), json_input(input, &["query"], cwd)),
        "Agent" | "Task" => {
            let arg = match (g("subagent_type"), g("description")) {
                (Some(t), Some(d)) => Some(format!("{t}: {d}")),
                (t, d) => d.or(t).map(String::from),
            };
            return v(titled(name, arg.as_deref()), text_input(g("prompt"), InputKind::Text));
        }
        "TodoWrite" => {
            let (list, done, total) = todo_list(input.get("todos"));
            let title = if total > 0 { trf!("TodoWrite({feitas}/{total} concluídas)", feitas = done, total) } else { "TodoWrite".into() };
            return v(title, text_input(Some(&list), InputKind::Text));
        }
        "TaskCreate" => return v(titled("TaskCreate", g("subject")), text_input(g("description"), InputKind::Text)),
        "TaskUpdate" => {
            let id = match input.get("taskId") {
                Some(Value::Number(n)) => Some(js::numero(n)),
                x => s(x).map(String::from),
            };
            let st = g("status");
            let arg = match id {
                Some(id) => Some(format!("#{id}{}", st.map(|st| format!(" → {}", task_status(st))).unwrap_or_default())),
                None => st.map(String::from),
            };
            return v(titled("TaskUpdate", arg.as_deref()), json_input(input, &["taskId", "status"], cwd));
        }
        "Skill" => return v(titled("Skill", g("skill").or(g("command"))), text_input(g("args"), InputKind::Text)),
        "SendMessage" => return v(titled("SendMessage", g("to")), text_input(g("message").or(g("content")), InputKind::Text)),
        "AskUserQuestion" => {
            let first = input.get("questions").and_then(Value::as_array).and_then(|a| s(rec(a.first()).and_then(|q| q.get("question"))));
            let mut tv = v(titled("AskUserQuestion", first), text_input(Some(&questions_text(input.get("questions"))), InputKind::Text));
            tv.perguntas = perguntas_de(input.get("questions"));
            return tv;
        }
        "ExitPlanMode" => return v("ExitPlanMode".into(), text_input(g("plan"), InputKind::Text)),
        "SubagentHandback" | "StructuredOutput" => {
            let corpo = if g("message").is_some() { text_input(g("message"), InputKind::Text) } else { json_input(input, &[], cwd) };
            return v(name.into(), corpo);
        }
        _ => {}
    }
    if let Some(ia) = outra_ia(name) {
        return v(titled(&ia, g("prompt")), text_input(Some(&pedido_a_outra_ia(input)), InputKind::Text));
    }
    if let Some((nome, chave)) = ferramenta_de_imagem(name) {
        let omit: &[&str] = if g(chave).is_some_and(fits_title) { &[chave] } else { &[] };
        return v(titled(nome, g(chave)), json_input(input, omit, cwd));
    }
    if name.starts_with("mcp__") {
        let partes: Vec<&str> = name.split("__").collect();
        let server = partes.get(1).copied().unwrap_or("");
        let srv = server.strip_prefix("claude_ai_").unwrap_or(server).replace('_', " ");
        let resto = partes.get(2..).map(|r| r.join("__")).unwrap_or_default();
        let resto = if resto.is_empty() { "?".to_string() } else { resto };
        return v(format!("{srv} - {resto} (MCP)"), json_input(input, &[], cwd));
    }
    // Padrão: Nome(primeiro argumento de texto) + os demais argumentos em JSON.
    let first = input.iter().find(|(_, v)| v.as_str().is_some_and(|t| !js::trim(t).is_empty())).map(|(k, v)| (k.as_str(), v.as_str().unwrap_or("")));
    let omit: Vec<&str> = first.filter(|(_, v)| fits_title(v)).map(|(k, _)| vec![k]).unwrap_or_default();
    v(titled(name, first.map(|(_, v)| v)), json_input(input, &omit, cwd))
}

/// Texto de um tool_result: string ou blocos (texto; imagem → "[imagem]"; referência de ferramenta → nome).
fn result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Array(blocos)) => {
            let mut parts: Vec<String> = Vec::new();
            for b in blocos.iter().filter_map(|b| rec(Some(b))) {
                match b.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(t) = b.get("text").and_then(Value::as_str) {
                            parts.push(t.to_string());
                        }
                    }
                    Some("image") => parts.push(tr!("[imagem]").into()),
                    Some("document") => parts.push(tr!("[documento]").into()),
                    Some("tool_reference") => {
                        if let Some(t) = b.get("tool_name").and_then(Value::as_str) {
                            parts.push(t.to_string());
                        }
                    }
                    _ => {}
                }
            }
            parts.join("\n")
        }
        _ => String::new(),
    }
}

// ------------------------------------------------------------------ parser

static INTERRUPTED: LazyLock<Regex> = LazyLock::new(|| re(r"^\[Request interrupted by user", ""));
static REJECTED: LazyLock<Regex> = LazyLock::new(|| re(r"doesn't want to proceed|tool use was rejected|user rejected", "i"));
static NO_RESPONSE: LazyLock<Regex> = LazyLock::new(|| re(r"^No response requested\.?$", ""));
static TAG_INICIAL: LazyLock<Regex> = LazyLock::new(|| re(r"^<([a-z][\w-]*)", ""));
static IMAGE_MARK: LazyLock<Regex> = LazyLock::new(|| re(r"\[Image\b", ""));
static SCHEDULED_ABRE: LazyLock<Regex> = LazyLock::new(|| re(r"^<scheduled-task\b[^>]*>", ""));
static SCHEDULED_FECHA: LazyLock<Regex> = LazyLock::new(|| re(r"<\/scheduled-task>\s*$", ""));
static TOOL_USE_ERROR: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*<tool_use_error>", ""));
static USER_SAID: LazyLock<Regex> = LazyLock::new(|| re(r"the user said:\s*([\s\S]*)$", "i"));
const OUTPUT_TAGS: [&str; 4] = ["local-command-stdout", "local-command-stderr", "command-stdout", "command-stderr"];

struct Ctx<'a> {
    j: &'a Map<String, Value>,
    at: Ms,
    uuid: String,
    cwd: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fork {
    ExpectSpawn,
    ExpectResult,
}

/// Parser com estado: um por leitura de arquivo, alimentado linha a linha, na ordem do arquivo.
#[derive(Default)]
pub struct TerminalParser {
    out: Vec<TerminalEntry>,
    last_at: Option<Ms>,
    seq: u64,
    seen: IndexSet<String>,
    /// Blocos de texto/thinking já vistos por mensagem (uma mensagem repetida não duplica entradas).
    msg_blocks: IndexMap<String, HashSet<String>>,
    /// Último comando de barra (para rotular a saída que vem na linha seguinte).
    last_command: Option<String>,
    fork: Option<Fork>,
    inherited_spawn: Option<String>,
    /// Fila de mensagens (texto cru, como o Claude Code grava).
    fila_crua: Vec<String>,
}

impl TerminalParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Interpreta uma linha do JSONL. Linhas inválidas ou irrelevantes devolvem [].
    pub fn push(&mut self, line: &str) -> Vec<TerminalEntry> {
        self.out.clear();
        self.line(line);
        std::mem::take(&mut self.out)
    }

    /// Mensagens digitadas com o agente ocupado que ainda esperam na fila, da mais antiga para a mais nova, mascaradas.
    pub fn fila(&self) -> Vec<String> {
        self.fila_crua.iter().map(|raw| marked(&prepare(raw, TEXT_MAX, None, true))).filter(|t| !t.is_empty()).collect()
    }

    fn emit(&mut self, e: TerminalEntry) {
        let id = e.id().to_string();
        if self.seen.contains(&id) {
            return;
        }
        self.seen.insert(id);
        if self.seen.len() > SEEN_MAX {
            self.seen.shift_remove_index(0);
        }
        self.out.push(e);
    }

    fn line(&mut self, raw: &str) {
        if js::len16(raw) < 2 {
            return;
        }
        let parsed: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(_) => match crate::transcript::sem_substitutos_soltos(raw).and_then(|r| serde_json::from_str(&r).ok()) {
                Some(v) => v,
                None => return,
            },
        };
        let Some(j) = parsed.as_object() else { return };
        let ts = to_ms(j.get("timestamp")).or_else(|| to_ms(rec(j.get("attachment")).and_then(|a| a.get("timestamp"))));
        if ts.is_some() {
            self.last_at = ts;
        }
        let uuid = match s(j.get("uuid")) {
            Some(u) => u.to_string(),
            None => {
                self.seq += 1;
                format!("x{}", self.seq)
            }
        };
        let c = Ctx { j, at: ts.or(self.last_at).unwrap_or_else(js::agora_ms), uuid, cwd: s(j.get("cwd")).map(String::from) };
        match j.get("type").and_then(Value::as_str) {
            Some("user") => self.user(&c),
            Some("assistant") => self.assistant(&c),
            Some("system") => self.system(&c),
            Some("attachment") => self.attachment(&c),
            Some("fork-context-ref") => self.fork = Some(Fork::ExpectSpawn),
            Some("queue-operation") => self.fila_op(j),
            _ => {}
        }
    }

    /// Fila de mensagens do Claude Code: `enqueue`, `dequeue`, `remove` e `popAll`. Avisos de tarefas em segundo plano
    /// também passam pela fila; não são mensagens do usuário.
    fn fila_op(&mut self, j: &Map<String, Value>) {
        let content = j.get("content").and_then(Value::as_str);
        match j.get("operation").and_then(Value::as_str) {
            Some("enqueue") => {
                let Some(content) = content.filter(|c| !js::trim(c).is_empty() && !js::trim_start(c).starts_with("<task-notification>")) else { return };
                self.fila_crua.push(content.to_string());
                if self.fila_crua.len() > FILA_MAX {
                    self.fila_crua.remove(0);
                }
            }
            Some("dequeue") => {
                if !self.fila_crua.is_empty() {
                    self.fila_crua.remove(0);
                }
            }
            Some("remove") => {
                if let Some(c) = content
                    && let Some(i) = self.fila_crua.iter().position(|x| x == c)
                {
                    self.fila_crua.remove(i);
                }
            }
            Some("popAll") => self.fila_crua.clear(),
            _ => {}
        }
    }

    // ---------------------------------------------------------------- entradas

    fn user_entry(&mut self, c: &Ctx, raw: &str) {
        let text = marked(&prepare(raw, TEXT_MAX, None, true));
        if !text.is_empty() {
            self.emit(TerminalEntry::User { id: format!("{}:u", c.uuid), at: c.at, text });
        }
    }

    /// `text` deve vir numa linha só ou ser fixo; a máscara aqui é a última garantia.
    fn sys(&mut self, c: &Ctx, text: &str, level: SystemLevel, detail: Option<&str>, suffix: Option<&str>) {
        if text.is_empty() {
            return;
        }
        let detail = detail.filter(|d| !js::trim(d).is_empty()).map(|d| marked(&prepare(d, DETAIL_MAX, None, true))).filter(|d| !d.is_empty());
        self.emit(TerminalEntry::System { id: format!("{}{}", c.uuid, suffix.unwrap_or(":s")), at: c.at, text: mask_secrets(text), detail, level: Some(level) });
    }

    /// Conteúdo livre de uma linha system: primeira linha no texto (com prefixo opcional), o resto no detalhe.
    fn sys_content(&mut self, c: &Ctx, content: &str, level: SystemLevel, label: Option<&str>, suffix: Option<&str>) {
        if js::trim(content).is_empty() {
            return;
        }
        let (line, detail) = line_and_detail(content, if label.is_some() { 160 } else { SYSTEM_TEXT_MAX });
        let text = match label {
            Some(l) => format!("{l}: {line}"),
            None => line,
        };
        self.sys(c, &text, level, detail.as_deref(), suffix);
    }

    // ---------------------------------------------------------------- user

    fn user(&mut self, c: &Ctx) {
        let j = c.j;
        if j.get("isMeta") == Some(&Value::Bool(true)) {
            return;
        }
        let content = rec(j.get("message")).and_then(|m| m.get("content"));
        if j.get("isCompactSummary") == Some(&Value::Bool(true)) {
            let text = match content {
                Some(Value::String(x)) => x.clone(),
                other => result_text(other),
            };
            self.sys(c, tr!("Resumo da conversa compactada"), SystemLevel::Info, Some(&text), None);
            return;
        }
        let blocos = match content {
            Some(Value::String(x)) => return self.user_text(c, x, 0),
            Some(Value::Array(b)) => b,
            _ => return,
        };
        let mut texts: Vec<&str> = Vec::new();
        let (mut images, mut results) = (0usize, 0usize);
        let mut fork_result = false;
        for b in blocos.iter().filter_map(|b| rec(Some(b))) {
            match b.get("type").and_then(Value::as_str) {
                Some("tool_result") => {
                    results += 1;
                    if self.fork == Some(Fork::ExpectResult) && s(b.get("tool_use_id")) == self.inherited_spawn.as_deref() {
                        fork_result = true;
                    } else {
                        self.tool_result(c, b);
                    }
                }
                Some("text") => {
                    if let Some(t) = b.get("text").and_then(Value::as_str) {
                        texts.push(t);
                    }
                }
                Some("image") => images += 1,
                _ => {}
            }
        }
        if fork_result {
            // Resultado da chamada herdada ("Fork started…"): a instrução do fork vem no texto. É o prompt dele.
            self.fork = None;
            let directive = fork_directive(&texts.join("\n"));
            if !directive.is_empty() {
                self.user_entry(c, &directive);
            }
            return;
        }
        // Imagem ao lado de um tool_result pertence ao resultado; sozinha (ou com texto), é do prompt.
        if !texts.is_empty() || (images > 0 && results == 0) {
            self.user_text(c, &texts.join("\n"), if results > 0 { 0 } else { images });
        }
    }

    fn user_text(&mut self, c: &Ctx, raw: &str, images: usize) {
        let sem = if raw.contains("<system-reminder>") { REMINDER.replace_all(raw, "").into_owned() } else { raw.to_string() };
        let text = js::trim(&sem);
        let pics = if images > 0 { vec![tr!("[imagem]"); images.min(10)].join(" ") } else { String::new() };
        if text.is_empty() {
            if !pics.is_empty() {
                self.user_entry(c, &pics);
            }
            return;
        }
        if text.starts_with("<task-notification>") {
            return self.notification(c, text);
        }
        if INTERRUPTED.is_match(text) {
            return self.sys(c, tr!("Interrompido pelo usuário"), SystemLevel::Warn, None, None);
        }
        if text.starts_with("Caveat:") {
            return;
        }
        let tag = TAG_INICIAL.captures(text).map(|m| m[1].to_string());
        match tag.as_deref() {
            Some("command-name" | "command-message" | "command-args") => {
                let msg = inner(text, "command-message").map(js::trim).filter(|m| !m.is_empty());
                let name = inner(text, "command-name").map(js::trim).filter(|n| !n.is_empty()).map(String::from).or_else(|| msg.map(|m| format!("/{m}")));
                let Some(name) = name else { return };
                let cmd = if name.starts_with('/') { name } else { format!("/{name}") };
                self.last_command = Some(cmd.clone());
                let args = inner(text, "command-args").map(js::trim).unwrap_or("");
                self.user_entry(c, js::trim(&format!("{cmd} {args}")));
            }
            Some("local-command-stdout" | "local-command-stderr" | "command-stdout" | "command-stderr") => {
                let out: Vec<&str> = OUTPUT_TAGS.iter().filter_map(|t| inner(text, t).map(js::trim)).filter(|x| !x.is_empty()).collect();
                if !out.is_empty() {
                    let label = self.last_command.as_ref().map_or(tr!("Saída do comando").to_string(), |c| trf!("Saída de {comando}", comando = c));
                    self.sys(c, &label, SystemLevel::Info, Some(&out.join("\n")), None);
                }
            }
            Some("bash-input") => {
                // Modo bash do usuário ("! comando"): a saída vem na linha seguinte.
                if let Some(cmd) = inner(text, "bash-input").map(js::trim).filter(|x| !x.is_empty()) {
                    self.user_entry(c, &format!("! {cmd}"));
                }
            }
            Some("bash-stdout" | "bash-stderr") => {
                let out: Vec<&str> = [inner(text, "bash-stdout"), inner(text, "bash-stderr")].into_iter().flatten().map(js::trim).filter(|x| !x.is_empty()).collect();
                let detail = if out.is_empty() { tr!("(sem saída)").to_string() } else { out.join("\n") };
                self.sys(c, tr!("Saída do comando"), SystemLevel::Info, Some(&detail), None);
            }
            Some("scheduled-task") => {
                let body = SCHEDULED_ABRE.replace(text, "");
                let body = SCHEDULED_FECHA.replace(&body, "").into_owned();
                if !js::trim(&body).is_empty() {
                    self.user_entry(c, &body);
                }
            }
            Some("fork-boilerplate") => {
                let directive = fork_directive(text);
                if !directive.is_empty() {
                    self.user_entry(c, &directive);
                }
            }
            Some("user-memory-input") => {
                if let Some(memory) = inner(text, "user-memory-input").map(js::trim).filter(|m| !m.is_empty()) {
                    self.user_entry(c, &format!("# {memory}"));
                }
            }
            Some("local-command-caveat" | "user-prompt-submit-hook") => {}
            _ => {
                // Imagens coladas já aparecem no texto como "[Image #1]"; sem essa marca, o marcador vai no fim.
                let final_text = if !pics.is_empty() && !IMAGE_MARK.is_match(text) { format!("{text}\n{pics}") } else { text.to_string() };
                self.user_entry(c, &final_text);
            }
        }
    }

    fn notification(&mut self, c: &Ctx, text: &str) {
        let n = parse_task_notification(text);
        let status = n.status.as_deref().map(str::to_lowercase);
        let result = inner(text, "result").map(js::trim).filter(|x| !x.is_empty());
        let event = inner(text, "event").map(js::trim).filter(|x| !x.is_empty());
        let (label, level) = match status.as_deref() {
            Some("completed") => (tr!("Tarefa em segundo plano concluída"), SystemLevel::Info),
            Some("failed" | "error") => (tr!("Tarefa em segundo plano falhou"), SystemLevel::Warn),
            Some("killed" | "stopped" | "cancelled") => (tr!("Tarefa em segundo plano interrompida"), SystemLevel::Warn),
            _ if event.is_some() => (tr!("Evento de tarefa em segundo plano"), SystemLevel::Info),
            _ => (tr!("Notificação de tarefa em segundo plano"), SystemLevel::Info),
        };
        let summary = n.summary.as_deref().map(|x| one_line(x, 160, true)).unwrap_or_default();
        let detail: Vec<&str> = [if summary.ends_with('…') { n.summary.as_deref() } else { None }, event, result].into_iter().flatten().filter(|x| !x.is_empty()).collect();
        let text = if summary.is_empty() { label.to_string() } else { format!("{label}: {summary}") };
        self.sys(c, &text, level, Some(&detail.join("\n\n")), None);
    }

    fn tool_result(&mut self, c: &Ctx, b: &Map<String, Value>) {
        let Some(id) = s(b.get("tool_use_id")).map(String::from) else { return };
        let error = b.get("is_error") == Some(&Value::Bool(true));
        let mut raw = result_text(b.get("content"));
        if TOOL_USE_ERROR.is_match(&raw)
            && let Some(w) = inner(&raw, "tool_use_error")
        {
            raw = w.to_string();
        }
        if error && REJECTED.is_match(js::corta16(&raw, 300)) {
            let feedback = USER_SAID.captures(&raw).map(|m| js::trim(&m[1]).to_string()).filter(|f| !f.is_empty());
            raw = match feedback {
                Some(f) => trf!("Recusado pelo usuário: {motivo}", motivo = f),
                None => tr!("Recusado pelo usuário").into(),
            };
        }
        let p = prepare(&raw, RESULT_MAX, Some(RESULT_MAX_LINES), true);
        let text = if p.text.is_empty() { tr!("(sem saída)").to_string() } else { p.text };
        self.emit(TerminalEntry::Result { id: format!("{id}:r"), at: c.at, tool_use_id: id, text, error, truncated: p.truncated });
    }

    // ---------------------------------------------------------------- assistant

    /// A mensagem já trouxe este bloco (linhas repetidas ou cumulativas da mesma mensagem).
    fn repeated(&mut self, msg_id: &str, key: String) -> bool {
        if !self.msg_blocks.contains_key(msg_id) {
            self.msg_blocks.insert(msg_id.to_string(), HashSet::new());
            if self.msg_blocks.len() > MSG_BLOCKS_MAX {
                self.msg_blocks.shift_remove_index(0);
            }
        }
        let Some(set) = self.msg_blocks.get_mut(msg_id) else { return false };
        !set.insert(key)
    }

    fn assistant(&mut self, c: &Ctx) {
        let Some(m) = rec(c.j.get("message")) else { return };
        let texto_solto;
        let blocks: &[Value] = match m.get("content") {
            Some(Value::Array(b)) => b,
            Some(Value::String(t)) => {
                texto_solto = [serde_json::json!({ "type": "text", "text": t })];
                &texto_solto
            }
            _ => &[],
        };
        if self.fork == Some(Fork::ExpectSpawn) {
            let spawn = blocks
                .iter()
                .filter_map(|b| rec(Some(b)))
                .find(|b| b.get("type").and_then(Value::as_str) == Some("tool_use") && matches!(b.get("name").and_then(Value::as_str), Some("Agent" | "Task")));
            let id = spawn.and_then(|b| s(b.get("id"))).map(String::from);
            self.fork = id.as_ref().map(|_| Fork::ExpectResult);
            if let Some(id) = id {
                self.inherited_spawn = Some(id);
                return;
            }
        }
        let synthetic = m.get("model").and_then(Value::as_str) == Some("<synthetic>");
        if c.j.get("isApiErrorMessage") == Some(&Value::Bool(true)) || (synthetic && s(c.j.get("error")).is_some()) {
            let text = blocks.iter().filter_map(|b| rec(Some(b)).and_then(|b| b.get("text")).and_then(Value::as_str)).collect::<Vec<_>>().join("\n");
            let text = if text.is_empty() { tr!("Erro da API").to_string() } else { text };
            return self.sys_content(c, &text, SystemLevel::Error, None, None);
        }
        let msg_id = s(m.get("id")).map_or(c.uuid.clone(), String::from);
        for (i, raw) in blocks.iter().enumerate() {
            let Some(b) = rec(Some(raw)) else { continue };
            let id = format!("{}:{i}", c.uuid);
            match b.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let t = b.get("text").and_then(Value::as_str).unwrap_or("");
                    if js::trim(t).is_empty() || self.repeated(&msg_id, format!("t{}:{}", js::len16(t), js::corta16(t, 64))) {
                        continue;
                    }
                    if synthetic {
                        if !NO_RESPONSE.is_match(js::trim(t)) {
                            self.sys_content(c, t, SystemLevel::Info, None, Some(&format!(":{i}")));
                        }
                        continue;
                    }
                    let text = marked(&prepare(t, TEXT_MAX, None, true));
                    if !text.is_empty() {
                        self.emit(TerminalEntry::Assistant { id, at: c.at, text });
                    }
                }
                Some(tipo @ ("thinking" | "redacted_thinking")) => {
                    let t = b.get("thinking").and_then(Value::as_str).unwrap_or("");
                    let sig = b.get("signature").and_then(Value::as_str).or_else(|| b.get("data").and_then(Value::as_str)).unwrap_or("");
                    let ultimos = ultimos16(sig, 24);
                    if self.repeated(&msg_id, format!("k{}:{}:{}:{ultimos}", js::len16(t), js::corta16(t, 64), js::len16(sig))) {
                        continue;
                    }
                    let text = (tipo == "thinking" && !js::trim(t).is_empty()).then(|| marked(&prepare(t, THINKING_MAX, None, true))).filter(|x| !x.is_empty());
                    self.emit(TerminalEntry::Thinking { id, at: c.at, text });
                }
                Some("tool_use" | "server_tool_use") => {
                    let name = s(b.get("name")).unwrap_or("ferramenta").to_string();
                    let vazio = Map::new();
                    let view = tool_view(&name, rec(b.get("input")).unwrap_or(&vazio), c.cwd.as_deref());
                    self.emit(TerminalEntry::Tool {
                        id: s(b.get("id")).map_or(id, String::from),
                        at: c.at,
                        tool: name,
                        title: mask_secrets(&view.title),
                        input: view.input,
                        input_kind: view.input_kind,
                        perguntas: view.perguntas,
                    });
                }
                _ => {}
            }
        }
    }

    // ---------------------------------------------------------------- system e attachment

    fn system(&mut self, c: &Ctx) {
        let j = c.j;
        let content = j.get("content").and_then(Value::as_str).unwrap_or("");
        match j.get("subtype").and_then(Value::as_str) {
            Some("compact_boundary") => {
                let texto = match rec(j.get("compactMetadata")).and_then(|m| m.get("trigger")).and_then(Value::as_str) {
                    Some("manual") => tr!("Conversa compactada (/compact)"),
                    Some("auto") => tr!("Conversa compactada automaticamente"),
                    _ => tr!("Conversa compactada"),
                };
                self.sys(c, texto, SystemLevel::Info, None, None);
            }
            Some("api_error") => {
                // Uma linha por tentativa: só a primeira de cada sequência vira entrada.
                let attempt = j.get("retryAttempt").and_then(Value::as_f64);
                if attempt.is_some_and(|a| a > 1.0) {
                    return;
                }
                let err = rec(j.get("error"));
                let why = err.and_then(|e| s(e.get("formatted"))).or_else(|| err.and_then(|e| s(e.get("message")))).or_else(|| s(j.get("error")));
                let max = match j.get("maxRetries") {
                    Some(Value::Number(n)) if n.as_f64().is_some_and(|f| f != 0.0) => Some(js::numero(n)),
                    _ => None,
                };
                let retry = match (attempt, max) {
                    (Some(_), Some(m)) => trf!(" — tentando de novo (até {m} vezes)", m),
                    (Some(_), None) => tr!(" — tentando de novo").to_string(),
                    _ => String::new(),
                };
                let why = why.map(|w| format!(": {}", one_line(w, 140, true))).unwrap_or_default();
                self.sys(c, &trf!("Erro da API{motivo}{retry}", motivo = why, retry), SystemLevel::Error, None, None);
            }
            Some("local_command") => self.user_text(c, content, 0),
            Some("turn_duration") => {
                if let Some(ms) = j.get("durationMs").and_then(Value::as_f64).filter(|m| *m >= 0.0) {
                    self.sys(c, &trf!("Turno concluído em {tempo}", tempo = format_duration(ms)), SystemLevel::Info, None, None);
                }
            }
            Some("informational") => {
                let level = match j.get("level").and_then(Value::as_str) {
                    Some("warning") => SystemLevel::Warn,
                    Some("error") => SystemLevel::Error,
                    _ => SystemLevel::Info,
                };
                self.sys_content(c, content, level, None, None);
            }
            Some("model_refusal_fallback") => self.sys_content(c, content, SystemLevel::Warn, None, None),
            Some("away_summary") => self.sys_content(c, content, SystemLevel::Info, Some(tr!("Recapitulação")), None),
            _ => {
                // stop_hook_summary, bridge_status... só erros passam.
                if j.get("level").and_then(Value::as_str) == Some("error") {
                    self.sys_content(c, content, SystemLevel::Error, None, None);
                }
            }
        }
    }

    fn attachment(&mut self, c: &Ctx) {
        let Some(a) = rec(c.j.get("attachment")) else { return };
        // Só os comandos enfileirados interessam; os de outros agentes (peer/coordinator) são meta.
        if a.get("type").and_then(Value::as_str) != Some("queued_command") || a.get("isMeta") == Some(&Value::Bool(true)) || c.j.get("isMeta") == Some(&Value::Bool(true)) {
            return;
        }
        let mut text = String::new();
        let mut images = 0;
        match a.get("prompt") {
            Some(Value::String(p)) => text = p.clone(),
            Some(Value::Array(blocos)) => {
                let mut texts: Vec<&str> = Vec::new();
                for b in blocos.iter().filter_map(|b| rec(Some(b))) {
                    match b.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(t) = b.get("text").and_then(Value::as_str) {
                                texts.push(t);
                            }
                        }
                        Some("image") => images += 1,
                        _ => {}
                    }
                }
                text = texts.join("\n");
            }
            _ => {}
        }
        if js::trim_start(&text).starts_with("<task-notification>") {
            return self.notification(c, js::trim(&text));
        }
        if a.get("commandMode").is_some_and(|m| m.as_str() != Some("prompt")) {
            return;
        }
        self.user_text(c, &text, images);
    }
}

/// `s.slice(-n)` do JS (as últimas `n` unidades UTF-16, sem partir um emoji).
fn ultimos16(s: &str, n: usize) -> &str {
    let total = js::len16(s);
    if total <= n {
        return s;
    }
    let mut pular = total - n;
    for (i, c) in s.char_indices() {
        if pular == 0 {
            return &s[i..];
        }
        pular = pular.saturating_sub(c.len_utf16());
    }
    ""
}

// ------------------------------------------------------------------ leitura do arquivo (server/http/terminal.ts)

/// Quanto do fim do transcript é lido ao abrir.
pub const INIT_TAIL_BYTES: u64 = 4 * 1024 * 1024;
/// Entradas guardadas ao abrir (as mais recentes).
pub const INIT_ENTRIES: usize = 500;
/// Leituras (de até 8 MB cada) por ciclo: o resto fica para o próximo.
const READS_PER_POLL: usize = 4;
const MAX_INIT_READS: usize = 64;

/// A conversa recente, ao abrir (ou ao recomeçar).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversaInicial {
    pub entries: Vec<TerminalEntry>,
    /// O começo do arquivo ficou de fora (lido só o fim) ou sobraram mais de 500 entradas.
    pub truncated: bool,
    /// Mensagens na fila do agente.
    pub fila: Vec<String>,
}

/// O que mudou desde o último [`LeitorDeConversa::poll`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Novidades {
    /// O arquivo foi truncado/substituído (ou o agente trocou de transcript): a conversa inteira foi relida.
    pub recomecou: Option<ConversaInicial>,
    /// Entradas novas (vazio quando `recomecou`).
    pub novas: Vec<TerminalEntry>,
    /// A fila de mensagens mudou (lista nova, talvez vazia).
    pub fila: Option<Vec<String>>,
}

/// Lê a conversa de um transcript: o fim ao abrir e, a cada `poll`, só o que for novo.
pub struct LeitorDeConversa {
    tail: FileTail,
    parser: TerminalParser,
    fila_enviada: Vec<String>,
    init_tail_bytes: u64,
    init_entries: usize,
}

impl LeitorDeConversa {
    /// Abre o transcript e devolve a conversa recente (≈4 MB do fim, últimas 500 entradas).
    pub fn abrir(caminho: impl Into<PathBuf>) -> (Self, ConversaInicial) {
        Self::abrir_com(caminho, INIT_TAIL_BYTES, INIT_ENTRIES)
    }

    /// Como [`LeitorDeConversa::abrir`], com outros limites (testes).
    pub fn abrir_com(caminho: impl Into<PathBuf>, init_tail_bytes: u64, init_entries: usize) -> (Self, ConversaInicial) {
        let mut l = Self { tail: FileTail::new(caminho), parser: TerminalParser::new(), fila_enviada: Vec::new(), init_tail_bytes, init_entries };
        let init = l.carregar();
        (l, init)
    }

    pub fn caminho(&self) -> &Path {
        &self.tail.path
    }

    fn carregar(&mut self) -> ConversaInicial {
        self.parser = TerminalParser::new();
        let offset = self.tail.seek_tail(self.init_tail_bytes);
        let keep = self.init_entries;
        let mut entries: Vec<TerminalEntry> = Vec::new();
        let mut dropped = false;
        for _ in 0..MAX_INIT_READS {
            let Ok(r) = self.tail.read() else { break };
            for line in &r.lines {
                entries.extend(self.parser.push(line));
            }
            // Descarta o excesso pelo caminho (transcript com muitas entradas pequenas).
            if entries.len() > keep * 2 {
                entries.drain(..entries.len() - keep);
                dropped = true;
            }
            if !r.more {
                break;
            }
        }
        if entries.len() > keep {
            entries.drain(..entries.len() - keep);
            dropped = true;
        }
        let fila = self.parser.fila();
        self.fila_enviada = fila.clone();
        ConversaInicial { entries, truncated: offset > 0 || dropped, fila }
    }

    /// O que há de novo. `caminho_atual` = o transcript de agora do agente (depois de /clear ou /resume no mesmo
    /// processo ele muda, e a conversa recomeça do arquivo novo); None = continua no mesmo.
    pub fn poll(&mut self, caminho_atual: Option<&Path>) -> Novidades {
        if let Some(p) = caminho_atual
            && p != self.tail.path
        {
            self.tail = FileTail::new(p);
            return Novidades { recomecou: Some(self.carregar()), ..Novidades::default() };
        }
        let mut novas = Vec::new();
        for _ in 0..READS_PER_POLL {
            // Arquivo sumido: `missing`, sem linhas; continua tentando nos próximos ciclos.
            let Ok(r) = self.tail.read() else { break };
            if r.reset {
                return Novidades { recomecou: Some(self.carregar()), ..Novidades::default() };
            }
            for line in &r.lines {
                novas.extend(self.parser.push(line));
            }
            if !r.more {
                break;
            }
        }
        let fila = self.parser.fila();
        let mudou = fila != self.fila_enviada;
        if mudou {
            self.fila_enviada = fila.clone();
        }
        Novidades { recomecou: None, novas, fila: mudou.then_some(fila) }
    }
}

#[cfg(test)]
mod testes;
