//! Markdown pequeno para as respostas do agente na conversa (port de `client/src/ui/markdown.ts`): blocos ``` com
//! linguagem, `código`, **negrito**, *itálico*, títulos, listas (com aninhamento), citação, linha horizontal, tabelas
//! e links (viram texto; o endereço fica guardado). O tokenizador é puro e testado aqui; a montagem gera elementos GPUI.

use gpui::{div, prelude::FluentBuilder, px, AnyElement, FontStyle, FontWeight, HighlightStyle, Hsla, IntoElement, ParentElement, SharedString, Styled, StyledText, UnderlineStyle};
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

thread_local! {
    /// A fonte dos blocos de código quando o texto em volta não é monoespaçado (a conversa nativa); None: herda.
    static FONTE_CODIGO: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
}

/// Monta `f` com os blocos de código nesta fonte (e volta ao normal no fim).
pub fn com_fonte_de_codigo<R>(fonte: Option<SharedString>, f: impl FnOnce() -> R) -> R {
    let antes = FONTE_CODIGO.with(|c| c.replace(fonte));
    let r = f();
    FONTE_CODIGO.with(|c| *c.borrow_mut() = antes);
    r
}

#[derive(Clone, Debug, PartialEq)]
pub enum MdInline {
    Text(String),
    Code(String),
    Strong(Vec<MdInline>),
    Em(Vec<MdInline>),
    Link { text: String, href: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MdListItem {
    pub depth: usize,
    pub marker: String,
    pub ordered: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MdBlock {
    Paragraph(String),
    Heading { level: usize, text: String },
    Code { lang: String, text: String },
    List { ordered: bool, items: Vec<MdListItem> },
    Quote(String),
    Table(String),
    Rule,
}

const MAX_DEPTH: usize = 5;

static FENCE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^ {0,3}(`{3,}|~{3,})\s*([^\s`]*)").unwrap());
static FENCE_CLOSE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^ {0,3}(`{3,}|~{3,})\s*$").unwrap());
static HEADING_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^ {0,3}(#{1,6})(?:\s+(.*?))?\s*$").unwrap());
static HEADING_FIM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+#+$").unwrap());
static QUOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^ {0,3}>\s?(.*)$").unwrap());
static LIST_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$").unwrap());
static TABLE_SEP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)+\|?\s*$|^\s*\|\s*:?-+:?\s*\|\s*$").unwrap());

/// `^ {0,3}([-*_])(?:\s*\1){2,}\s*$` (o `regex` do Rust não tem referência de volta).
fn is_rule(line: &str) -> bool {
    let sem = line.trim_start_matches(' ');
    if line.len() - sem.len() > 3 {
        return false;
    }
    let mut chars = sem.chars().filter(|c| !c.is_whitespace());
    let Some(c) = chars.next() else { return false };
    if !matches!(c, '-' | '*' | '_') {
        return false;
    }
    let mut n = 1;
    for x in chars {
        if x != c {
            return false;
        }
        n += 1;
    }
    n >= 3
}

fn blank(l: &str) -> bool {
    l.trim().is_empty()
}

fn is_fence_close(line: &str, fence: &str) -> bool {
    FENCE_CLOSE_RE.captures(line).is_some_and(|m| {
        let f = &m[1];
        f.starts_with(&fence[..1]) && f.len() >= fence.len()
    })
}

fn is_table_start(lines: &[&str], i: usize) -> bool {
    let line = lines[i];
    if !line.contains('|') {
        return false;
    }
    if i + 1 < lines.len() && TABLE_SEP_RE.is_match(lines[i + 1]) {
        return true;
    }
    line.trim_start().starts_with('|') && i + 1 < lines.len() && lines[i + 1].trim_start().starts_with('|')
}

fn starts_block(lines: &[&str], i: usize) -> bool {
    let line = lines[i];
    if FENCE_RE.is_match(line) || HEADING_RE.is_match(line) || QUOTE_RE.is_match(line) || is_rule(line) {
        return true;
    }
    if let Some(li) = LIST_RE.captures(line) {
        let m = &li[2];
        let numero = m.starts_with(|c: char| c.is_ascii_digit());
        if !numero || m == "1." || m == "1)" {
            return true;
        }
    }
    is_table_start(lines, i)
}

/// Divide o texto em blocos. Puro.
pub fn tokenize_blocks(src: &str) -> Vec<MdBlock> {
    let normal = src.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normal.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if blank(line) {
            i += 1;
            continue;
        }
        if let Some(f) = FENCE_RE.captures(line) {
            let fence = f[1].to_string();
            let lang = f.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
            let indent = line.len() - line.trim_start().len();
            let re = Regex::new(&format!("^ {{0,{indent}}}")).unwrap();
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && !is_fence_close(lines[i], &fence) {
                body.push(re.replace(lines[i], "").into_owned());
                i += 1;
            }
            i += 1;
            out.push(MdBlock::Code { lang, text: body.join("\n") });
            continue;
        }
        if let Some(h) = HEADING_RE.captures(line) {
            let texto = h.get(2).map(|m| m.as_str()).unwrap_or("");
            out.push(MdBlock::Heading { level: h[1].len(), text: HEADING_FIM_RE.replace(texto, "").into_owned() });
            i += 1;
            continue;
        }
        if is_rule(line) {
            out.push(MdBlock::Rule);
            i += 1;
            continue;
        }
        if is_table_start(&lines, i) {
            let mut rows = Vec::new();
            while i < lines.len() && !blank(lines[i]) && lines[i].contains('|') {
                rows.push(lines[i]);
                i += 1;
            }
            out.push(MdBlock::Table(rows.join("\n")));
            continue;
        }
        if QUOTE_RE.is_match(line) {
            let mut body = Vec::new();
            while i < lines.len() {
                let Some(m) = QUOTE_RE.captures(lines[i]) else { break };
                body.push(m[1].to_string());
                i += 1;
            }
            out.push(MdBlock::Quote(body.join("\n")));
            continue;
        }
        if LIST_RE.is_match(line) {
            let mut items: Vec<MdListItem> = Vec::new();
            let mut indents: Vec<usize> = Vec::new();
            let indent_of = |m: &regex::Captures| m[1].replace('\t', "    ").len();
            let ordenado = |m: &regex::Captures| m[2].starts_with(|c: char| c.is_ascii_digit());
            while i < lines.len() {
                let cur = lines[i];
                if let Some(m) = LIST_RE.captures(cur) {
                    let same = items.is_empty() || indent_of(&m) > indents[0] || ordenado(&m) == items[0].ordered;
                    if same {
                        let ind = indent_of(&m);
                        while indents.last().is_some_and(|&l| ind < l) {
                            indents.pop();
                        }
                        if indents.last().is_none_or(|&l| ind > l) {
                            indents.push(ind);
                        }
                        items.push(MdListItem { depth: (indents.len() - 1).min(MAX_DEPTH), marker: m[2].to_string(), ordered: ordenado(&m), text: m[3].to_string() });
                        i += 1;
                        continue;
                    }
                }
                if blank(cur) {
                    let mut j = i;
                    while j < lines.len() && blank(lines[j]) {
                        j += 1;
                    }
                    let segue = j < lines.len()
                        && LIST_RE.captures(lines[j]).is_some_and(|m| items.is_empty() || indent_of(&m) > indents[0] || ordenado(&m) == items[0].ordered);
                    if segue {
                        i = j;
                        continue;
                    }
                    break;
                }
                let recuada = cur.len() - cur.trim_start().len() >= 2 && !cur.trim().is_empty();
                if recuada && !FENCE_RE.is_match(cur) {
                    if let Some(ult) = items.last_mut() {
                        ult.text.push('\n');
                        ult.text.push_str(cur.trim());
                    }
                    i += 1;
                    continue;
                }
                break;
            }
            let ordered = items[0].ordered;
            out.push(MdBlock::List { ordered, items });
            continue;
        }
        let mut para = vec![line];
        i += 1;
        while i < lines.len() && !blank(lines[i]) && !starts_block(&lines, i) {
            para.push(lines[i]);
            i += 1;
        }
        out.push(MdBlock::Paragraph(para.join("\n")));
    }
    out
}

fn is_punct(c: char) -> bool {
    matches!(c, '!'..='/' | ':'..='@' | '['..='`' | '{'..='~')
}

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric())
}

fn is_space(c: Option<char>) -> bool {
    c.is_none_or(char::is_whitespace)
}

fn push_text(out: &mut Vec<MdInline>, t: &str) {
    if t.is_empty() {
        return;
    }
    if let Some(MdInline::Text(s)) = out.last_mut() {
        s.push_str(t);
    } else {
        out.push(MdInline::Text(t.to_string()));
    }
}

fn find(src: &[char], pat: &[char], from: usize) -> Option<usize> {
    if pat.is_empty() || from > src.len() {
        return None;
    }
    (from..=src.len().saturating_sub(pat.len())).find(|&k| src[k..].starts_with(pat))
}

fn find_single_close(src: &[char], from: usize, ch: char) -> Option<usize> {
    let mut j = from;
    while j < src.len() {
        if src[j] == '\\' {
            j += 2;
            continue;
        }
        if src[j] == '`' {
            let end = find(src, &['`'], j + 1)?;
            j = end + 1;
            continue;
        }
        if src[j] == ch {
            if src.get(j + 1) == Some(&ch) {
                j += 2;
                continue;
            }
            let antes = if j == 0 { None } else { src.get(j - 1).copied() };
            if !is_space(Some(antes.unwrap_or(' '))) && (ch != '_' || !is_word(src.get(j + 1).copied())) {
                return Some(j);
            }
        }
        j += 1;
    }
    None
}

/// Trechos inline (código, negrito, itálico, links). Puro.
pub fn tokenize_inline(texto: &str) -> Vec<MdInline> {
    let src: Vec<char> = texto.chars().collect();
    tokenize_chars(&src)
}

fn tokenize_chars(src: &[char]) -> Vec<MdInline> {
    let mut out = Vec::new();
    let mut i = 0;
    let s = |a: usize, b: usize| src[a..b].iter().collect::<String>();
    while i < src.len() {
        let ch = src[i];
        if ch == '\\' && i + 1 < src.len() && is_punct(src[i + 1]) {
            push_text(&mut out, &src[i + 1].to_string());
            i += 2;
            continue;
        }
        if ch == '`' {
            let mut run = 1;
            while src.get(i + run) == Some(&'`') {
                run += 1;
            }
            let fence: Vec<char> = vec!['`'; run];
            let mut j = find(src, &fence, i + run);
            while let Some(jj) = j {
                if src.get(jj + run) != Some(&'`') {
                    break;
                }
                let mut k = jj;
                while src.get(k) == Some(&'`') {
                    k += 1;
                }
                j = find(src, &fence, k);
            }
            let Some(j) = j else {
                push_text(&mut out, &fence.iter().collect::<String>());
                i += run;
                continue;
            };
            let mut code = s(i + run, j).replace('\n', " ");
            if code.chars().count() > 2 && code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty() {
                code = code[1..code.len() - 1].to_string();
            }
            out.push(MdInline::Code(code));
            i = j + run;
            continue;
        }
        if ch == '['
            && let Some(close) = find(src, &[']'], i + 1)
                && close > i + 1 && src.get(close + 1) == Some(&'(')
                    && let Some(end) = find(src, &[')'], close + 2) {
                        let href_full = s(close + 2, end).trim().to_string();
                        let href = href_full.split(" \"").next().unwrap_or("").to_string();
                        if !href_full.is_empty() && !href.chars().any(char::is_whitespace) {
                            out.push(MdInline::Link { text: s(i + 1, close), href });
                            i = end + 1;
                            continue;
                        }
                    }
        if (ch == '*' || ch == '_') && src.get(i + 1) == Some(&ch) {
            let prev = if i == 0 { None } else { Some(src[i - 1]) };
            let abre = !is_space(src.get(i + 2).copied()) && (ch == '*' || !is_word(prev));
            let close = if abre { find(src, &[ch, ch], i + 2) } else { None };
            if let Some(c) = close
                && c > i + 2 && !src[c - 1].is_whitespace() && (ch == '*' || !is_word(src.get(c + 2).copied())) {
                    out.push(MdInline::Strong(tokenize_chars(&src[i + 2..c])));
                    i = c + 2;
                    continue;
                }
            push_text(&mut out, &format!("{ch}{ch}"));
            i += 2;
            continue;
        }
        if ch == '*' || ch == '_' {
            let prev = if i == 0 { None } else { Some(src[i - 1]) };
            let abre = !is_space(src.get(i + 1).copied()) && (ch == '*' || !is_word(prev));
            if abre
                && let Some(c) = find_single_close(src, i + 1, ch)
                    && c > i + 1 {
                        out.push(MdInline::Em(tokenize_chars(&src[i + 1..c])));
                        i = c + 1;
                        continue;
                    }
        }
        push_text(&mut out, &ch.to_string());
        i += 1;
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MdAlign {
    Left,
    Center,
    Right,
    None,
}

pub struct MdTable {
    pub head: Vec<String>,
    pub align: Vec<MdAlign>,
    pub rows: Vec<Vec<String>>,
}

/// Células de uma linha `| a | b |` (barra escapada e barra dentro de `código` não separam).
pub fn table_cells(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(r) = s.strip_prefix('|') {
        s = r;
    }
    if s.ends_with('|') && !s.ends_with("\\|") {
        s = &s[..s.len() - 1];
    }
    let cs: Vec<char> = s.chars().collect();
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut code = 0;
    let mut i = 0;
    while i < cs.len() {
        let ch = cs[i];
        if ch == '\\' && cs.get(i + 1) == Some(&'|') {
            cur.push('|');
            i += 2;
            continue;
        }
        if ch == '`' {
            let mut n = 1;
            while cs.get(i + n) == Some(&'`') {
                n += 1;
            }
            if code == 0 {
                code = n;
            } else if code == n {
                code = 0;
            }
            cur.extend(&cs[i..i + n]);
            i += n;
            continue;
        }
        if ch == '|' && code == 0 {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
        i += 1;
    }
    cells.push(cur.trim().to_string());
    cells
}

pub fn parse_table(text: &str) -> Option<MdTable> {
    let lines: Vec<&str> = text.split('\n').filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    let tem_sep = lines.len() > 1 && TABLE_SEP_RE.is_match(lines[1]);
    let head = if tem_sep { table_cells(lines[0]) } else { Vec::new() };
    let align: Vec<MdAlign> = if tem_sep {
        table_cells(lines[1])
            .iter()
            .map(|c| {
                let (a, b) = (c.starts_with(':'), c.ends_with(':') && c.len() > 1);
                match (a, b) {
                    (true, true) => MdAlign::Center,
                    (false, true) => MdAlign::Right,
                    (true, false) => MdAlign::Left,
                    _ => MdAlign::None,
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    let rows: Vec<Vec<String>> = lines[if tem_sep { 2 } else { 0 }..].iter().map(|l| table_cells(l)).collect();
    let cols = rows.iter().map(Vec::len).chain(std::iter::once(head.len())).max().unwrap_or(0);
    if cols < 2 && !tem_sep {
        return None;
    }
    let pad = |mut r: Vec<String>| {
        r.resize(cols, String::new());
        r
    };
    Some(MdTable {
        head: if head.is_empty() { Vec::new() } else { pad(head) },
        align: (0..cols).map(|i| align.get(i).copied().unwrap_or(MdAlign::None)).collect(),
        rows: rows.into_iter().map(pad).collect(),
    })
}

// ---------------------------------------------------------------- montagem (GPUI)

/// As cores do Markdown na conversa (fixas, como no CSS do app original).
#[derive(Clone, Copy)]
pub struct CoresMd {
    /// O fundo do bloco de código (mais escuro que o fundo no tema escuro; um véu leve no claro).
    pub codigo_fundo: Hsla,
    pub forte: Hsla,
    pub codigo: Hsla,
    pub link: Hsla,
    pub linha: Hsla,
    pub linha_forte: Hsla,
    pub apagado: Hsla,
    pub marca: Hsla,
    pub bloco_texto: Hsla,
    pub titulo2: Hsla,
}

/// Achata os trechos inline em texto + realces (para o StyledText).
fn achatar(nos: &[MdInline], cores: &CoresMd, out: &mut String, realces: &mut Vec<(Range<usize>, HighlightStyle)>, base: HighlightStyle, links: &mut Vec<(Range<usize>, String)>) {
    for n in nos {
        match n {
            MdInline::Text(t) => {
                let ini = out.len();
                out.push_str(t);
                if base != HighlightStyle::default() {
                    realces.push((ini..out.len(), base));
                }
            }
            MdInline::Code(t) => {
                let ini = out.len();
                out.push_str(t);
                realces.push((ini..out.len(), HighlightStyle { color: Some(cores.codigo), ..base }));
            }
            MdInline::Strong(f) => achatar(f, cores, out, realces, HighlightStyle { font_weight: Some(FontWeight::BOLD), color: Some(cores.forte), ..base }, links),
            MdInline::Em(f) => achatar(f, cores, out, realces, HighlightStyle { font_style: Some(FontStyle::Italic), ..base }, links),
            MdInline::Link { text, href } => {
                let ini = out.len();
                out.push_str(if text.is_empty() { href } else { text });
                links.push((ini..out.len(), href.clone()));
                realces.push((
                    ini..out.len(),
                    HighlightStyle { color: Some(cores.link), underline: Some(UnderlineStyle { thickness: px(1.), color: Some(cores.link), wavy: false }), ..base },
                ));
            }
        }
    }
}

/// A pasta para os caminhos relativos de um texto (None: só os endereços da web viram link).
pub type CtxLinks = Option<std::rc::Rc<std::path::PathBuf>>;

pub fn texto_inline(src: &str, cores: &CoresMd, base: HighlightStyle) -> AnyElement {
    texto_inline_com(src, cores, base, &None)
}

/// O texto com os links: os do Markdown e, no texto, endereços da web e caminhos que existem (abrem na IDE). O trecho
/// sob o mouse ganha o sublinhado.
pub fn texto_inline_com(src: &str, cores: &CoresMd, base: HighlightStyle, ctx: &CtxLinks) -> AnyElement {
    let mut s = String::new();
    let mut r = Vec::new();
    let mut md = Vec::new();
    achatar(&tokenize_inline(src), cores, &mut s, &mut r, base, &mut md);
    com_links(s, r, md, ctx)
}

/// Texto puro (resultado de ferramenta, prompt, código) com os endereços e caminhos clicáveis.
pub fn texto_com_links(texto: &str, ctx: &CtxLinks) -> AnyElement {
    com_links(texto.to_string(), Vec::new(), Vec::new(), ctx)
}

fn com_links(s: String, mut r: Vec<(Range<usize>, HighlightStyle)>, md: Vec<(Range<usize>, String)>, ctx: &CtxLinks) -> AnyElement {
    let mut links: Vec<(Range<usize>, String, bool)> = md.into_iter().map(|(rg, href)| (rg, href.clone(), !href.starts_with('/') && !href.starts_with('.') && href.contains("://"))).collect();
    for a in terminal::links::achados(&s) {
        if links.iter().any(|(rg, _, _)| a.ini < rg.end && rg.start < a.fim) {
            continue;
        }
        let ok = a.web || ctx.as_ref().is_some_and(|c| crate::links_ui::caminho_valido(&a.texto, c).is_some());
        if ok {
            links.push((a.ini..a.fim, a.texto, a.web));
        }
    }
    if links.is_empty() {
        let st = StyledText::new(SharedString::from(s.clone())).with_highlights(r);
        let layout = st.layout().clone();
        return crate::selecao::envolver(st.into_any_element(), s.into(), layout);
    }
    links.sort_by_key(|(rg, _, _)| rg.start);
    let id = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.hash(&mut h);
        h.finish()
    };
    if let Some((hid, ix)) = crate::links_ui::sob_mouse()
        && hid == id
            && let Some((rg, _, _)) = links.get(ix) {
                let sub = vec![(rg.clone(), HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }), ..Default::default() })];
                r = gpui::combine_highlights(r, sub).collect();
            }
    let faixas: Vec<Range<usize>> = links.iter().map(|(rg, _, _)| rg.clone()).collect();
    let faixas2 = faixas.clone();
    let cwd = ctx.clone();
    let st = StyledText::new(SharedString::from(s.clone())).with_highlights(r);
    let layout = st.layout().clone();
    let el = gpui::InteractiveText::new(gpui::ElementId::Name(SharedString::from(format!("md:{id:x}"))), st)
        .on_click(faixas, move |ix, _, cx| {
            if let Some((_, alvo, web)) = links.get(ix) {
                crate::links_ui::abrir(alvo, *web, cwd.as_deref().map(|p| p.as_path()), cx);
            }
        })
        .on_hover(move |i, _, window, _| {
            let sob = i.and_then(|i| faixas2.iter().position(|rg| rg.contains(&i))).map(|k| (id, k));
            if sob.is_some() || crate::links_ui::sob_mouse().is_some_and(|(h, _)| h == id) {
                crate::links_ui::definir_sob_mouse(sob, window);
            }
        })
        .into_any_element();
    crate::selecao::envolver(el, s.into(), layout)
}

const BULLETS: [&str; 4] = ["•", "◦", "▪", "▫"];

/// Monta o markdown como elementos (blocos com 8 px entre eles).
pub fn render(src: &str, cores: &CoresMd) -> AnyElement {
    render_com(src, cores, &None)
}

/// Como `render`, com os caminhos relativos a uma pasta virando links (a conversa de uma sessão).
pub fn render_com(src: &str, cores: &CoresMd, ctx: &CtxLinks) -> AnyElement {
    let texto_inline = |t: &str, c: &CoresMd, b: HighlightStyle| texto_inline_com(t, c, b, ctx);
    let mut blocos: Vec<AnyElement> = Vec::new();
    for b in tokenize_blocks(src) {
        let el: AnyElement = match b {
            MdBlock::Paragraph(t) => div().child(texto_inline(&t, cores, HighlightStyle::default())).into_any_element(),
            MdBlock::Heading { level, text } => {
                let cor = if level == 2 { cores.titulo2 } else { cores.forte };
                let base = HighlightStyle { font_weight: Some(FontWeight::BOLD), color: Some(cor), ..Default::default() };
                let base = if level == 1 { HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: Some(cor), wavy: false }), ..base } } else { base };
                div().text_color(cor).font_weight(FontWeight::BOLD).child(texto_inline(&text, cores, base)).into_any_element()
            }
            MdBlock::Code { lang, text } => div()
                .relative()
                .rounded(px(5.))
                .bg(cores.codigo_fundo)
                .border_1()
                .border_color(cores.linha)
                .px(px(10.))
                .pb(px(7.))
                .pt(px(if lang.is_empty() { 7. } else { 18. }))
                .text_color(cores.bloco_texto)
                .when_some_lang(lang, cores.apagado)
                .when_some_fonte(FONTE_CODIGO.with(|c| c.borrow().clone()))
                // a linha comprida quebra (como na tela do Claude), em vez de sumir na borda
                .child(div().min_w_0().child(texto_com_links(&text, ctx)))
                .into_any_element(),
            MdBlock::List { items, .. } => div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(items.into_iter().map(|it| {
                    // "- [ ] tarefa" e "- [x] feita": a caixinha no lugar do marcador
                    let (caixa, texto) = match tarefa(&it.text) {
                        Some((feita, resto)) => (Some(feita), resto.to_string()),
                        None => (None, it.text.clone()),
                    };
                    let (marca, cor_marca) = match caixa {
                        Some(true) => ("✓".to_string(), cores.titulo2),
                        Some(false) => ("○".to_string(), cores.marca),
                        None if it.ordered => (it.marker.clone(), cores.marca),
                        None => (BULLETS[it.depth % BULLETS.len()].to_string(), cores.marca),
                    };
                    let base = if caixa == Some(true) { HighlightStyle { color: Some(cores.apagado), ..Default::default() } } else { HighlightStyle::default() };
                    div()
                        .flex()
                        .gap(px(7.8))
                        .pl(px(15.6 * it.depth as f32))
                        .child(div().flex_none().min_w(px(7.8)).text_color(cor_marca).child(marca))
                        .child(div().flex_1().min_w_0().child(texto_inline(&texto, cores, base)))
                }))
                .into_any_element(),
            MdBlock::Quote(t) => div()
                .pl(px(9.4))
                .border_l_2()
                .border_color(cores.linha_forte)
                .text_color(cores.apagado)
                .italic()
                .child(texto_inline(&t, cores, HighlightStyle::default()))
                .into_any_element(),
            MdBlock::Table(t) => match parse_table(&t) {
                Some(tab) => tabela(&tab, cores),
                None => div().whitespace_nowrap().text_color(cores.forte).child(SharedString::from(t)).into_any_element(),
            },
            MdBlock::Rule => div().my(px(10.)).h(px(2.)).bg(cores.linha_forte).opacity(0.6).into_any_element(),
        };
        blocos.push(el);
    }
    div().flex().flex_col().gap(px(8.)).children(blocos).into_any_element()
}

trait ComLinguagem {
    fn when_some_lang(self, lang: String, cor: Hsla) -> Self;
    fn when_some_fonte(self, fonte: Option<SharedString>) -> Self;
}

impl ComLinguagem for gpui::Div {
    fn when_some_lang(self, lang: String, cor: Hsla) -> Self {
        if lang.is_empty() {
            return self;
        }
        self.child(div().absolute().top(px(3.)).right(px(8.)).text_size(px(10.5)).text_color(cor).child(SharedString::from(lang)))
    }

    fn when_some_fonte(self, fonte: Option<SharedString>) -> Self {
        match fonte {
            Some(f) => self.font_family(f).text_size(px(12.5)),
            None => self,
        }
    }
}

/// A largura de cada coluna, em fração da tabela: pelo texto mais comprido dela (com piso e teto, para a coluna curta
/// não sumir e a comprida não espremer as outras).
pub fn larguras_das_colunas(t: &MdTable) -> Vec<f32> {
    let cols = t.align.len().max(t.head.len());
    let pesos: Vec<f32> = (0..cols)
        .map(|i| {
            let maior = t.head.get(i).into_iter().chain(t.rows.iter().filter_map(|r| r.get(i))).map(|c| c.chars().count()).max().unwrap_or(0);
            (maior as f32).clamp(6., 48.)
        })
        .collect();
    let soma: f32 = pesos.iter().sum::<f32>().max(1.);
    pesos.iter().map(|p| p / soma).collect()
}

/// A tabela sem grade: o cabeçalho em negrito com uma linha embaixo, uma linha fina entre as fileiras e cada coluna na
/// largura do que ela tem.
fn tabela(t: &MdTable, cores: &CoresMd) -> AnyElement {
    let larguras = larguras_das_colunas(t);
    let linha = |cells: &[String], cab: bool, ultima: bool| {
        div()
            .flex()
            .w_full()
            .when(!ultima, |d| d.border_b_1().border_color(if cab { cores.linha_forte } else { cores.linha }))
            .children(cells.iter().enumerate().map(|(i, c)| {
                let base = if cab { HighlightStyle { font_weight: Some(FontWeight::BOLD), color: Some(cores.forte), ..Default::default() } } else { HighlightStyle::default() };
                let cel = div().flex_none().w(gpui::relative(larguras.get(i).copied().unwrap_or(0.))).min_w_0().pr(px(14.)).py(px(4.)).child(texto_inline(c, cores, base));
                match t.align.get(i) {
                    Some(MdAlign::Center) => cel.flex().justify_center(),
                    Some(MdAlign::Right) => cel.flex().justify_end(),
                    _ => cel,
                }
            }))
    };
    let n = t.rows.len();
    let mut el = div().flex().flex_col().w_full();
    if !t.head.is_empty() {
        el = el.child(linha(&t.head, true, n == 0));
    }
    el.children(t.rows.iter().enumerate().map(|(k, r)| linha(r, false, k + 1 == n))).into_any_element()
}

/// Um item de lista que é tarefa (`[ ] texto` ou `[x] texto`): feita? e o texto sem a caixinha.
pub fn tarefa(texto: &str) -> Option<(bool, &str)> {
    let feita = match texto.get(..3)? {
        "[ ]" => false,
        "[x]" | "[X]" => true,
        _ => return None,
    };
    let resto = &texto[3..];
    (resto.is_empty() || resto.starts_with(' ')).then(|| (feita, resto.trim_start()))
}

#[cfg(test)]
mod testes_links;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn blocos_basicos() {
        let b = tokenize_blocks("# Título\n\nUm parágrafo\ncontinua.\n\n- a\n  - b\n1. um\n\n```rust\nfn x() {}\n```\n---\n> citação");
        assert_eq!(b[0], MdBlock::Heading { level: 1, text: "Título".into() });
        assert_eq!(b[1], MdBlock::Paragraph("Um parágrafo\ncontinua.".into()));
        match &b[2] {
            MdBlock::List { ordered, items } => {
                assert!(!ordered);
                assert_eq!(items.len(), 2);
                assert_eq!(items[1].depth, 1);
            }
            x => panic!("esperava lista, veio {x:?}"),
        }
        assert!(matches!(&b[3], MdBlock::List { ordered: true, .. }));
        assert_eq!(b[4], MdBlock::Code { lang: "rust".into(), text: "fn x() {}".into() });
        assert_eq!(b[5], MdBlock::Rule);
        assert_eq!(b[6], MdBlock::Quote("citação".into()));
    }

    #[test]
    fn inline() {
        assert_eq!(
            tokenize_inline("a **b** `c` *d* [e](http://x)"),
            vec![
                MdInline::Text("a ".into()),
                MdInline::Strong(vec![MdInline::Text("b".into())]),
                MdInline::Text(" ".into()),
                MdInline::Code("c".into()),
                MdInline::Text(" ".into()),
                MdInline::Em(vec![MdInline::Text("d".into())]),
                MdInline::Text(" ".into()),
                MdInline::Link { text: "e".into(), href: "http://x".into() },
            ]
        );
        // sublinhado no meio da palavra não é itálico
        assert_eq!(tokenize_inline("snake_case_nome"), vec![MdInline::Text("snake_case_nome".into())]);
        assert_eq!(tokenize_inline("\\*literal\\*"), vec![MdInline::Text("*literal*".into())]);
    }

    #[test]
    fn tarefas_e_larguras() {
        assert_eq!(tarefa("[x] Ler o checkout"), Some((true, "Ler o checkout")));
        assert_eq!(tarefa("[ ] Escrever"), Some((false, "Escrever")));
        assert_eq!(tarefa("[link](x)"), None);
        let t = parse_table("| a | uma coluna bem mais comprida que a outra |\n|---|---|\n| 1 | 2 |").unwrap();
        let l = larguras_das_colunas(&t);
        assert!(l[1] > l[0] * 3., "{l:?}");
        assert!((l.iter().sum::<f32>() - 1.).abs() < 0.001);
    }

    #[test]
    fn tabela_com_alinhamento() {
        let t = parse_table("| a | b |\n|:--|--:|\n| 1 | `x|y` |").unwrap();
        assert_eq!(t.head, vec!["a", "b"]);
        assert_eq!(t.align, vec![MdAlign::Left, MdAlign::Right]);
        assert_eq!(t.rows[0], vec!["1", "`x|y`"]);
    }

    #[test]
    fn regua() {
        assert!(is_rule("---"));
        assert!(is_rule(" * * *"));
        assert!(!is_rule("--"));
        assert!(!is_rule("-*-"));
    }
}
