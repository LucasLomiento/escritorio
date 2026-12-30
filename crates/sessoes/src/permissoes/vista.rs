//! Título e argumentos de uma chamada de ferramenta, no estilo do Claude Code ("Bash(npm test)"), para o pedido de
//! permissão. Port do `toolView` de `server/sources/terminal.ts` (e das funções de texto que ele usa); quando o núcleo
//! portar a conversa do terminal, este módulo pode passar a usar o de lá.

use std::sync::LazyLock;

use nucleo::atividade::{mask_secrets, truncate};
use nucleo::tipos::InputKind;
use regex::Regex;
use serde_json::{Map, Value};

use crate::js::{corta16, len16, texto, trim, trim_end};

/// Argumentos de uma ferramenta (comando, diff, JSON...).
pub const INPUT_MAX: usize = 2_000;
/// Argumento exibido no título de uma ferramenta: "Bash(…)".
pub const TITLE_ARG_MAX: usize = 100;
/// Ao recortar um texto ANTES de mascarar, o fim do recorte pode ter meio segredo: esses últimos caracteres saem.
const TAIL_GUARD: usize = 256;

static REMINDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<system-reminder>.*?(?:</system-reminder>|\z)").unwrap());
static ANSI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?|\x1b[@-_]").unwrap());
static CONTROL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]").unwrap());
static CR_LF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\r+\n").unwrap());
static LINHAS_VAZIAS_NO_COMECO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[ \t]*\n)+").unwrap());

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VistaDaFerramenta {
    pub title: String,
    pub input: Option<String>,
    pub input_kind: Option<InputKind>,
}

/// Tira lembretes de sistema (opcional), cores ANSI e o que o \r de barras de progresso sobrescreveu.
fn clean(s: &str, reminders: bool) -> String {
    let mut out = if reminders && s.contains("<system-reminder>") { REMINDER.replace_all(s, "").into_owned() } else { s.to_string() };
    if out.contains('\x1b') {
        out = ANSI.replace_all(&out, "").into_owned();
    }
    if out.contains('\r') {
        out = CR_LF
            .replace_all(&out, "\n")
            .split('\n')
            .map(|l| {
                let sem = l.trim_end_matches('\r');
                match sem.rfind('\r') {
                    Some(i) => l[i + 1..].to_string(),
                    None => sem.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    CONTROL.replace_all(&out, "").into_owned()
}

/// Limpa e mascara no máximo `window` unidades de `raw`. `cut` = o original era maior (e o fim do recorte foi descartado).
fn safe_text(raw: &str, window: usize, reminders: bool) -> (String, bool) {
    if len16(raw) <= window {
        return (mask_secrets(&clean(raw, reminders)), false);
    }
    let masked = mask_secrets(&clean(corta16(raw, window), reminders));
    let n = len16(&masked).saturating_sub(TAIL_GUARD);
    (corta16(&masked, n).to_string(), true)
}

/// Corta um texto já mascarado em `max` unidades, preservando as quebras.
fn clip(s: &str, max: usize) -> (String, bool) {
    if len16(s) <= max {
        return (s.to_string(), false);
    }
    (trim_end(corta16(s, max)).to_string(), true)
}

/// Texto multilinha pronto para exibir: limpo, mascarado, sem linhas vazias nas pontas e cortado.
fn prepare(raw: &str, max: usize, reminders: bool) -> (String, bool) {
    let (safe, cut) = safe_text(raw, max * 2 + 1_024, reminders);
    let sem_vazias = LINHAS_VAZIAS_NO_COMECO.replace(&safe, "");
    let (t, truncated) = clip(trim_end(&sem_vazias), max);
    (t, truncated || cut)
}

/// O corte vira uma última linha "…".
fn marked((text, truncated): (String, bool)) -> String {
    if truncated && !text.is_empty() { format!("{text}\n…") } else { text }
}

/// Primeira linha não vazia, mascarada e cortada em `max` (com " …" se havia mais linhas).
fn one_line(raw: &str, max: usize, reminders: bool) -> String {
    let (text, cut) = safe_text(raw, max * 4 + TAIL_GUARD * 2, reminders);
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(i) = lines.iter().position(|l| !trim(l).is_empty()) else { return String::new() };
    let line = truncate(lines[i], max);
    let more = cut || lines[i + 1..].iter().any(|l| !trim(l).is_empty());
    if more && !line.ends_with('…') { format!("{line} …") } else { line }
}

fn rel_path(p: &str, cwd: Option<&str>) -> String {
    let Some(cwd) = cwd.filter(|c| !c.is_empty()) else { return p.to_string() };
    if !p.starts_with('/') {
        return p.to_string();
    }
    let base = cwd.trim_end_matches('/');
    if base.is_empty() || p == base {
        return if base.is_empty() { p.to_string() } else { ".".into() };
    }
    match p.strip_prefix(&format!("{base}/")) {
        Some(r) => r.to_string(),
        None => p.to_string(),
    }
}

fn titled(label: &str, arg: Option<&str>) -> String {
    let shown = arg.map(|a| one_line(a, TITLE_ARG_MAX, false)).unwrap_or_default();
    if shown.is_empty() { label.to_string() } else { format!("{label}({shown})") }
}

/// O argumento cabe inteiro no título (então não precisa se repetir no JSON).
fn fits_title(v: &str) -> bool {
    !v.contains('\n') && len16(trim(v)) <= TITLE_ARG_MAX
}

type Entrada = (Option<String>, Option<InputKind>);

fn text_input(raw: Option<&str>, kind: InputKind) -> Entrada {
    let Some(raw) = raw.filter(|r| !trim(r).is_empty()) else { return (None, None) };
    let input = marked(prepare(raw, INPUT_MAX, false));
    if input.is_empty() { (None, None) } else { (Some(input), Some(kind)) }
}

/// JSON indentado dos argumentos, sem as chaves já mostradas no título; nada se não sobrar nada.
fn json_input(input: &Map<String, Value>, omit: &[&str], cwd: Option<&str>) -> Entrada {
    let mut rest = Map::new();
    for (k, v) in input {
        if omit.contains(&k.as_str()) || v.is_null() || v.as_str() == Some("") {
            continue;
        }
        let v = match (k.as_str(), v.as_str()) {
            ("path", Some(s)) => Value::String(rel_path(s, cwd)),
            _ => v.clone(),
        };
        rest.insert(k.clone(), v);
    }
    if rest.is_empty() {
        return (None, None);
    }
    match serde_json::to_string_pretty(&Value::Object(rest)) {
        Ok(json) => text_input(Some(&json), InputKind::Json),
        Err(_) => (None, None),
    }
}

/// Prefixa cada linha ("- " / "+ ") até `budget` unidades; o corte vira uma linha "<prefixo>…".
fn prefix_lines(text: &str, prefix: &str, budget: f64, source_cut: bool) -> String {
    let src = text.strip_suffix('\n').unwrap_or(text);
    let mut out: Vec<String> = Vec::new();
    let mut used = 0f64;
    for seg in src.split('\n') {
        let line = format!("{prefix}{seg}");
        let n = len16(&line) as f64;
        if used + n > budget {
            // Linha que não cabe (ex.: conteúdo minificado): mostra o começo dela.
            let room = (budget - used).floor();
            if room > (len16(prefix) + 20) as f64 {
                out.push(format!("{}…", trim_end(corta16(&line, room as usize))));
            } else {
                out.push(format!("{prefix}…"));
            }
            return out.join("\n");
        }
        out.push(line);
        used += n + 1.0;
    }
    if source_cut {
        out.push(format!("{prefix}…"));
    }
    out.join("\n")
}

/// Linhas "- antiga" / "+ nova" (mascaradas antes de qualquer corte).
fn diff_text(old_raw: &str, new_raw: &str, budget: usize) -> String {
    let b = budget as f64;
    let (o, o_cut) = if old_raw.is_empty() { (String::new(), false) } else { safe_text(old_raw, budget * 2, false) };
    let (n, n_cut) = if new_raw.is_empty() { (String::new(), false) } else { safe_text(new_raw, budget * 2, false) };
    let new_cost = b.min((len16(&n) as f64 * 1.1).ceil() + 8.0);
    let old_part = if o.is_empty() { String::new() } else { prefix_lines(&o, "- ", if n.is_empty() { b } else { (b / 2.0).max(b - new_cost) }, o_cut) };
    let new_part = if n.is_empty() { String::new() } else { prefix_lines(&n, "+ ", (b / 4.0).max(b - len16(&old_part) as f64), n_cut) };
    [old_part, new_part].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n")
}

fn diff_input(old_raw: &str, new_raw: &str) -> Entrada {
    let t = diff_text(old_raw, new_raw, INPUT_MAX);
    if t.is_empty() { (None, None) } else { (Some(t), Some(InputKind::Diff)) }
}

fn task_status(s: &str) -> &str {
    match s {
        "completed" => tr!("concluída"),
        "in_progress" => tr!("em andamento"),
        "pending" => tr!("pendente"),
        "deleted" => tr!("removida"),
        outro => outro,
    }
}

fn todo_list(raw: Option<&Value>) -> (String, usize, usize) {
    let items: Vec<&Map<String, Value>> = raw.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_object).collect()).unwrap_or_default();
    let lines: Vec<String> = items
        .iter()
        .map(|t| {
            let mark = match t.get("status").and_then(Value::as_str) {
                Some("completed") => "☒",
                Some("in_progress") => "◐",
                _ => "☐",
            };
            let titulo = texto(t.get("content")).or_else(|| texto(t.get("subject"))).or_else(|| texto(t.get("title"))).unwrap_or(tr!("(sem título)"));
            format!("{mark} {titulo}")
        })
        .collect();
    let done = items.iter().filter(|t| t.get("status").and_then(Value::as_str) == Some("completed")).count();
    (lines.join("\n"), done, items.len())
}

fn questions_text(raw: Option<&Value>) -> String {
    let qs: Vec<&Map<String, Value>> = raw.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_object).collect()).unwrap_or_default();
    qs.iter()
        .map(|q| {
            let mut linhas = vec![texto(q.get("question")).unwrap_or("").to_string()];
            for o in q.get("options").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object) {
                let label = texto(o.get("label")).unwrap_or("");
                let desc = match texto(o.get("description")) {
                    Some(d) => format!(": {d}"),
                    None => String::new(),
                };
                linhas.push(format!("  - {label}{desc}"));
            }
            linhas.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn com(title: String, (input, input_kind): Entrada) -> VistaDaFerramenta {
    VistaDaFerramenta { title, input, input_kind }
}

/// Título e argumentos de uma chamada de ferramenta, no estilo do Claude Code: "Bash(npm test)".
pub fn tool_view(name: &str, input: &Map<String, Value>, cwd: Option<&str>) -> VistaDaFerramenta {
    let s = |k: &str| texto(input.get(k));
    let path = s("file_path").or_else(|| s("notebook_path")).or_else(|| s("path"));
    let rel = path.map(|p| rel_path(p, cwd));
    let rel = rel.as_deref();
    let corda = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    match name {
        "Bash" | "PowerShell" => return com(titled(name, s("command")), text_input(s("command"), InputKind::Command)),
        "Monitor" => return com(titled("Monitor", s("description").or_else(|| s("command"))), text_input(s("command"), InputKind::Command)),
        "Read" | "LS" => return com(titled(name, rel), json_input(input, &["file_path", "path"], cwd)),
        "Edit" => return com(titled("Edit", rel), diff_input(corda("old_string"), corda("new_string"))),
        "MultiEdit" => {
            let edits: Vec<&Map<String, Value>> = input.get("edits").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_object).collect()).unwrap_or_default();
            let per = 200.max(INPUT_MAX / edits.len().max(1));
            let text = edits
                .iter()
                .take(12)
                .map(|e| diff_text(e.get("old_string").and_then(Value::as_str).unwrap_or(""), e.get("new_string").and_then(Value::as_str).unwrap_or(""), per))
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n@@\n");
            let entrada = if text.is_empty() { (None, None) } else { (Some(marked(clip(&text, INPUT_MAX))), Some(InputKind::Diff)) };
            return com(titled("MultiEdit", rel), entrada);
        }
        "Write" => return com(titled("Write", rel), diff_input("", corda("content"))),
        "NotebookEdit" => return com(titled("NotebookEdit", rel), diff_input("", corda("new_source"))),
        "Grep" | "Glob" => return com(titled(name, s("pattern")), json_input(input, &["pattern"], cwd)),
        "WebFetch" => return com(titled("WebFetch", s("url")), text_input(s("prompt"), InputKind::Text)),
        "WebSearch" => return com(titled("WebSearch", s("query")), json_input(input, &["query"], cwd)),
        "Agent" | "Task" => {
            let arg = match (s("subagent_type"), s("description")) {
                (Some(t), Some(d)) => Some(format!("{t}: {d}")),
                (t, d) => d.or(t).map(str::to_string),
            };
            return com(titled(name, arg.as_deref()), text_input(s("prompt"), InputKind::Text));
        }
        "TodoWrite" => {
            let (list, done, total) = todo_list(input.get("todos"));
            let title = if total > 0 { trf!("TodoWrite({done}/{total} concluídas)", done, total) } else { "TodoWrite".into() };
            return com(title, text_input(Some(&list), InputKind::Text));
        }
        "TaskCreate" => return com(titled("TaskCreate", s("subject")), text_input(s("description"), InputKind::Text)),
        "TaskUpdate" => {
            let id = s("taskId").map(str::to_string).or_else(|| input.get("taskId").filter(|v| v.is_number()).map(|v| v.to_string()));
            let st = s("status");
            let arg = match (id, st) {
                (Some(id), Some(st)) => Some(format!("#{id} → {}", task_status(st))),
                (Some(id), None) => Some(format!("#{id}")),
                (None, st) => st.map(str::to_string),
            };
            return com(titled("TaskUpdate", arg.as_deref()), json_input(input, &["taskId", "status"], cwd));
        }
        "Skill" => return com(titled("Skill", s("skill").or_else(|| s("command"))), text_input(s("args"), InputKind::Text)),
        "SendMessage" => return com(titled("SendMessage", s("to")), text_input(s("message").or_else(|| s("content")), InputKind::Text)),
        "AskUserQuestion" => {
            let first = texto(input.get("questions").and_then(Value::as_array).and_then(|a| a.first()).and_then(|q| q.get("question")));
            return com(titled("AskUserQuestion", first), text_input(Some(&questions_text(input.get("questions"))), InputKind::Text));
        }
        "ExitPlanMode" => return com("ExitPlanMode".into(), text_input(s("plan"), InputKind::Text)),
        "SubagentHandback" | "StructuredOutput" => {
            let entrada = if s("message").is_some() { text_input(s("message"), InputKind::Text) } else { json_input(input, &[], cwd) };
            return com(name.into(), entrada);
        }
        _ => {}
    }
    // as outras IAs do app: "Gemini(pedido)" em vez do nome cru da ferramenta
    if let Some(ia) = nucleo::conversa::outra_ia(name) {
        return com(titled(&ia, s("prompt")), text_input(Some(&nucleo::conversa::pedido_a_outra_ia(input)), InputKind::Text));
    }
    // as ferramentas de imagem do app: "Gerar imagem(pedido)", "Pixelizar(entrada)", "Comparar imagens(a)"
    if let Some((nome, chave)) = nucleo::conversa::ferramenta_de_imagem(name) {
        let omit: &[&str] = if s(chave).is_some_and(fits_title) { &[chave] } else { &[] };
        return com(titled(nome, s(chave)), json_input(input, omit, cwd));
    }
    if name.starts_with("mcp__") {
        let partes: Vec<&str> = name.split("__").collect();
        let server = partes.get(1).copied().unwrap_or("");
        let srv = server.strip_prefix("claude_ai_").unwrap_or(server).replace('_', " ");
        let rest = partes.get(2..).map(|r| r.join("__")).unwrap_or_default();
        let rest = if rest.is_empty() { "?".to_string() } else { rest };
        return com(format!("{srv} - {rest} (MCP)"), json_input(input, &[], cwd));
    }
    // Padrão: Nome(primeiro argumento de texto) + os demais argumentos em JSON.
    let first = input.iter().find_map(|(k, v)| v.as_str().filter(|s| !trim(s).is_empty()).map(|s| (k.as_str(), s)));
    let omit: Vec<&str> = match first {
        Some((k, v)) if fits_title(v) => vec![k],
        _ => vec![],
    };
    com(titled(name, first.map(|f| f.1)), json_input(input, &omit, cwd))
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn v(j: Value) -> Map<String, Value> {
        j.as_object().unwrap().clone()
    }

    #[test]
    fn titulos_e_argumentos() {
        let b = tool_view("Bash", &v(json!({"command": "npm test -- --run", "description": "x"})), None);
        assert_eq!(b.title, "Bash(npm test -- --run)");
        assert_eq!(b.input.as_deref(), Some("npm test -- --run"));
        assert_eq!(b.input_kind, Some(InputKind::Command));
        let w = tool_view("Write", &v(json!({"file_path": "/p/a.txt", "content": "oi\n"})), Some("/p"));
        assert_eq!(w.title, "Write(a.txt)");
        assert_eq!(w.input.as_deref(), Some("+ oi"));
        let e = tool_view("Edit", &v(json!({"file_path": "/p/a.txt", "old_string": "a", "new_string": "b"})), Some("/p/"));
        assert_eq!(e.input.as_deref(), Some("- a\n+ b"));
        let g = tool_view("Grep", &v(json!({"pattern": "fn", "path": "/p/src"})), Some("/p"));
        assert_eq!(g.title, "Grep(fn)");
        assert_eq!(g.input.as_deref(), Some("{\n  \"path\": \"src\"\n}"));
        let m = tool_view("mcp__claude_ai_Google_Drive__search_files", &v(json!({"q": "x"})), None);
        assert_eq!(m.title, "Google Drive - search_files (MCP)");
        let ia = tool_view("mcp__office__pedir_ao_gemini", &v(json!({"prompt": "Resuma o log", "paths": ["logs/a.log"]})), None);
        assert_eq!(ia.title, "Gemini(Resuma o log)");
        assert_eq!(ia.input.as_deref(), Some("Resuma o log\n\nlogs/a.log"));
        assert_eq!(tool_view("mcp__office__pedir_ao_chatgpt", &v(json!({"prompt": "Revise"})), None).title, "ChatGPT(Revise)");
        assert_eq!(tool_view("mcp__office__pedir_ao_nemotron", &v(json!({"prompt": "Resuma o build"})), None).title, "Nemotron(Resuma o build)");
        // uma IA cadastrada (sem o nome que o app passa: o id com maiúsculas)
        assert_eq!(tool_view("mcp__office__pedir_ao_outro_servico", &v(json!({"prompt": "Traduza"})), None).title, "Outro Servico(Traduza)");
        let gi = tool_view("mcp__office__gerar_imagem", &v(json!({"prompt": "Um gato", "output": "/p/gato.png"})), Some("/p"));
        assert_eq!(gi.title, "Gerar imagem(Um gato)");
        assert!(gi.input.as_deref().is_some_and(|i| i.contains("gato.png") && !i.contains("Um gato")), "{:?}", gi.input);
        assert_eq!(tool_view("mcp__office__pixelizar_imagem", &v(json!({"input": "a.png", "output": "b.png"})), None).title, "Pixelizar(a.png)");
        assert_eq!(tool_view("mcp__office__comparar_imagens", &v(json!({"a": "a.png", "b": "b.png"})), None).title, "Comparar imagens(a.png)");
        let p = tool_view("Qualquer", &v(json!({"alvo": "x", "n": 3})), None);
        assert_eq!(p.title, "Qualquer(x)");
        assert_eq!(p.input.as_deref(), Some("{\n  \"n\": 3\n}"));
    }

    #[test]
    fn textos_longos_e_cores() {
        let longo = "x".repeat(5_000);
        let b = tool_view("Bash", &v(json!({"command": longo})), None);
        assert!(b.title.ends_with("…)"), "{}", b.title);
        assert!(b.input.unwrap().ends_with("\n…"));
        let c = tool_view("Bash", &v(json!({"command": "\x1b[31mls\x1b[0m\nlinha 2"})), None);
        assert_eq!(c.title, "Bash(ls …)");
    }
}
