//! Equivalências pequenas com o JavaScript, para os ports darem o mesmo resultado que o app original:
//! espaços do `\s`/`trim()`, comprimento e recorte em unidades UTF-16 (`length`/`slice`), expressões regulares
//! escritas como no JS (`\w`, `\b` e `\d` em ASCII, `.` sem quebras de linha), `Math.round`, `String(número)` e
//! `Date.parse` dos horários ISO.

use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde_json::{Number, Value};

/// Os espaços do `\s` e do `trim()` do JS (o `char::is_whitespace` do Rust inclui U+0085 e deixa U+FEFF de fora).
pub(crate) fn e_espaco(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(e_espaco)
}

pub(crate) fn trim_start(s: &str) -> &str {
    s.trim_start_matches(e_espaco)
}

pub(crate) fn trim_end(s: &str) -> &str {
    s.trim_end_matches(e_espaco)
}

/// `s.length` do JS (unidades UTF-16).
pub(crate) fn len16(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `s.slice(0, n)` do JS: o começo com até `n` unidades UTF-16. Um par substituto nunca é partido (o JS deixaria
/// meio caractere solto; aqui ele sai inteiro).
pub(crate) fn corta16(s: &str, n: usize) -> &str {
    let mut usadas = 0;
    for (i, c) in s.char_indices() {
        usadas += c.len_utf16();
        if usadas > n {
            return &s[..i];
        }
    }
    s
}

/// Conteúdo das classes de espaço do JS, para dentro de `[...]` do crate `regex`.
const ESPACOS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// Traduz uma expressão regular escrita como no JS (sem a flag `u`) para o crate `regex`, com o mesmo significado:
/// `\s` com os espaços do JS, `\w`/`\d`/`\b` só em ASCII, `.` sem `\n\r\u2028\u2029` (a não ser com a flag `s`) e
/// `[`, `&` e `~` literais dentro de classes. `flags`: `i`, `s` e `m` (a `g` é o `replace_all`). Lookaround e
/// referência a grupo não existem no crate: quem precisa deles reescreve a lógica à mão.
pub(crate) fn re(fonte: &str, flags: &str) -> Regex {
    let mut out = String::with_capacity(fonte.len() + 16);
    if flags.contains('i') {
        out.push_str("(?i)");
    }
    if flags.contains('m') {
        out.push_str("(?m)");
    }
    let dotall = flags.contains('s');
    let mut classe = false;
    let mut it = fonte.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' {
            let Some(n) = it.next() else {
                out.push_str(r"\\");
                break;
            };
            match (n, classe) {
                ('s', false) => {
                    out.push('[');
                    out.push_str(ESPACOS);
                    out.push(']');
                }
                ('s', true) => out.push_str(ESPACOS),
                ('S', _) => {
                    out.push_str("[^");
                    out.push_str(ESPACOS);
                    out.push(']');
                }
                ('w', false) => out.push_str("[A-Za-z0-9_]"),
                ('w', true) => out.push_str("A-Za-z0-9_"),
                ('W', _) => out.push_str("[^A-Za-z0-9_]"),
                ('d', false) => out.push_str("[0-9]"),
                ('d', true) => out.push_str("0-9"),
                ('D', _) => out.push_str("[^0-9]"),
                ('b', false) => out.push_str(r"(?-u:\b)"),
                ('B', false) => out.push_str(r"(?-u:\B)"),
                // Dentro de uma classe, `\b` do JS é o backspace.
                ('b', true) => out.push_str(r"\x08"),
                ('/', _) => out.push('/'),
                _ => {
                    out.push('\\');
                    out.push(n);
                }
            }
            continue;
        }
        if classe {
            match c {
                ']' => {
                    classe = false;
                    out.push(']');
                }
                '[' | '&' | '~' => {
                    out.push('\\');
                    out.push(c);
                }
                _ => out.push(c),
            }
        } else {
            match c {
                '[' => {
                    classe = true;
                    out.push('[');
                    if it.peek() == Some(&'^') {
                        out.push('^');
                        it.next();
                    }
                }
                '.' if dotall => out.push_str("(?s:.)"),
                '.' => out.push_str(r"[^\n\r\x{2028}\x{2029}]"),
                _ => out.push(c),
            }
        }
    }
    Regex::new(&out).unwrap_or_else(|e| panic!("expressão inválida /{fonte}/{flags} -> {out}: {e}"))
}

/// `Math.round` do JS: o inteiro mais próximo, com o empate indo para +∞.
pub(crate) fn round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// `String(n)` do JS para um número vindo do JSON (o JSON.parse lê tudo como double).
pub(crate) fn numero(n: &Number) -> String {
    const SEGURO: i64 = 1 << 53;
    if let Some(i) = n.as_i64()
        && (-SEGURO..=SEGURO).contains(&i)
    {
        return i.to_string();
    }
    double(n.as_f64().unwrap_or(f64::NAN))
}

fn double(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if f == 0.0 {
        return "0".into();
    }
    let a = f.abs();
    if (1e-6..1e21).contains(&a) {
        // O Display do Rust já dá a menor forma que volta ao mesmo número, sem expoente.
        return format!("{f}");
    }
    // Expoente: o JS escreve "1e+21" e "1.5e-7".
    let s = format!("{f:e}");
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

/// `typeof v === 'object'` sem `null` (objeto ou lista).
pub(crate) fn e_objeto(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Object(_) | Value::Array(_)))
}

/// `v[chave]` do JS para chaves de texto: só objetos têm (lista, texto e número dão `undefined`).
pub(crate) fn campo<'v>(v: Option<&'v Value>, chave: &str) -> Option<&'v Value> {
    v?.as_object()?.get(chave)
}

/// `parseInt(s, 10)` do JS (espaços no começo, sinal, dígitos); `None` = NaN.
pub(crate) fn parse_int(s: &str) -> Option<i64> {
    let s = trim_start(s);
    let (neg, resto) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let digitos: &str = &resto[..resto.bytes().take_while(u8::is_ascii_digit).count()];
    if digitos.is_empty() {
        return None;
    }
    let mut v: i64 = 0;
    for b in digitos.bytes() {
        v = v.saturating_mul(10).saturating_add(i64::from(b - b'0'));
    }
    Some(if neg { -v } else { v })
}

/// Ordem parecida com a do `localeCompare` (ICU) para textos ASCII: sem diferença de caixa primeiro (pontuação antes
/// de dígitos, dígitos antes de letras) e, no empate, minúscula antes de maiúscula.
pub(crate) fn compara_como_locale(a: &str, b: &str) -> std::cmp::Ordering {
    let classe = |c: char| -> (u8, char) {
        if c.is_alphabetic() {
            (2, c.to_lowercase().next().unwrap_or(c))
        } else if c.is_numeric() {
            (1, c)
        } else {
            (0, c)
        }
    };
    let primaria = a.chars().map(classe).cmp(b.chars().map(classe));
    primaria.then_with(|| a.chars().map(|c| c.is_uppercase()).cmp(b.chars().map(|c| c.is_uppercase()))).then_with(|| a.cmp(b))
}

/// O separador de caminho do sistema (o `path.sep` do Node): `\` no Windows.
pub const SEP: char = if cfg!(windows) { '\\' } else { '/' };

/// É separador de caminho? No Windows, `/` e `\` (como o `path.win32` do Node).
pub fn e_separador(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// Os separadores de caminho do sistema (para `split`, `trim_end_matches`...).
pub const SEPARADORES: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };

/// A raiz de um caminho do Windows: `C:\` (3), `\\servidor\pasta\` (até depois da pasta) ou `\` (1); `C:` sem barra é
/// relativo ao disco (2, não absoluto). Devolve (tamanho, absoluto).
#[cfg_attr(not(windows), allow(dead_code))]
fn raiz_windows(p: &str) -> (usize, bool) {
    let sep = |c: u8| c == b'/' || c == b'\\';
    let b = p.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return if b.len() >= 3 && sep(b[2]) { (3, true) } else { (2, false) };
    }
    if b.len() >= 2 && sep(b[0]) && sep(b[1]) {
        // \\servidor\pasta\...
        let resto = &p[2..];
        let mut partes = resto.splitn(3, ['/', '\\']);
        let servidor = partes.next().unwrap_or("");
        let pasta = partes.next();
        if !servidor.is_empty()
            && let Some(pasta) = pasta.filter(|x| !x.is_empty())
        {
            let fim = 2 + servidor.len() + 1 + pasta.len();
            return ((fim + 1).min(p.len()), true);
        }
    }
    if !b.is_empty() && sep(b[0]) {
        return (1, true);
    }
    (0, false)
}

/// `path.isAbsolute(p)` do Node: começa na raiz (no Windows, `C:\`, `\\servidor\pasta` ou `\`).
pub fn e_absoluto(p: &str) -> bool {
    if cfg!(windows) { raiz_windows(p).1 } else { p.starts_with('/') }
}

/// `path.resolve(p)` do Node: absoluto a partir da pasta atual, `.` e `..` resolvidos sem seguir links, sem barra
/// final. No Windows, como o `path.win32`: barras invertidas, a letra do disco em maiúscula.
pub fn resolve(p: &str) -> String {
    if cfg!(windows) {
        return resolve_windows(p);
    }
    let base = if p.starts_with('/') { String::new() } else { std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default() };
    let mut partes: Vec<&str> = Vec::new();
    for seg in base.split('/').chain(p.split('/')) {
        match seg {
            "" | "." => {}
            ".." => {
                partes.pop();
            }
            s => partes.push(s),
        }
    }
    format!("/{}", partes.join("/"))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn resolve_windows(p: &str) -> String {
    let atual = || std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let (n, absoluto) = raiz_windows(p);
    // relativo (ou só `\`, a raiz do disco atual): parte da pasta atual
    let completo = if absoluto && n > 1 {
        p.to_string()
    } else if absoluto {
        let a = atual();
        let (na, _) = raiz_windows(&a);
        format!("{}{}", &a[..na], &p[1..])
    } else {
        format!("{}\\{}", atual(), &p[n..])
    };
    let (n, _) = raiz_windows(&completo);
    let mut raiz: String = completo[..n].replace('/', "\\");
    if raiz.as_bytes().get(1) == Some(&b':') {
        raiz = raiz[..1].to_ascii_uppercase() + &raiz[1..];
    }
    if !raiz.ends_with('\\') {
        raiz.push('\\');
    }
    let mut partes: Vec<&str> = Vec::new();
    for seg in completo[n..].split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                partes.pop();
            }
            s => partes.push(s),
        }
    }
    let mut out = raiz;
    out.push_str(&partes.join("\\"));
    // `C:\` fica com a barra; `\\servidor\pasta\` sem a do fim
    if !partes.is_empty() || out.len() > 3 {
        while out.ends_with('\\') && out.len() > 3 {
            out.pop();
        }
    }
    out
}

/// `path.basename(p)` do Node (no Windows, as duas barras separam).
pub fn basename(p: &str) -> &str {
    let sem = p.trim_end_matches(SEPARADORES);
    match sem.rfind(SEPARADORES) {
        Some(i) => &sem[i + 1..],
        None => sem,
    }
}

/// `n.toString(36)` do JS (inteiros).
pub(crate) fn base36(n: i64) -> String {
    if n == 0 {
        return "0".into();
    }
    let neg = n < 0;
    let mut v = n.unsigned_abs();
    let mut out = Vec::new();
    while v > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(v % 36) as usize]);
        v /= 36;
    }
    if neg {
        out.push(b'-');
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// `Date.now()`.
pub(crate) fn agora_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Dias desde 1970-01-01 (calendário gregoriano proléptico).
fn dias_desde_epoca(ano: i64, mes: i64, dia: i64) -> i64 {
    let a = if mes <= 2 { ano - 1 } else { ano };
    let era = if a >= 0 { a } else { a - 399 } / 400;
    let yoe = a - era * 400;
    let mp = (mes + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dia - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `Date.parse` para os horários ISO 8601 que o Claude Code grava (`2026-10-06T10:00:00.000Z`), também com fuso
/// (`+03:00`), sem segundos, ou só a data. Hora sem fuso é lida como UTC (o JS usaria o fuso local). Os formatos
/// livres que o V8 aceita fora do ISO dão `None`.
pub(crate) fn data_para_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let mut i = 0usize;
    let num = |i: &mut usize, n: usize| -> Option<i64> {
        let pedaco = b.get(*i..*i + n)?;
        if !pedaco.iter().all(u8::is_ascii_digit) {
            return None;
        }
        *i += n;
        Some(pedaco.iter().fold(0i64, |v, d| v * 10 + i64::from(d - b'0')))
    };
    let ano = match b.first() {
        Some(&s @ (b'+' | b'-')) => {
            i = 1;
            let a = num(&mut i, 6)?;
            if s == b'-' {
                if a == 0 {
                    return None;
                }
                -a
            } else {
                a
            }
        }
        _ => num(&mut i, 4)?,
    };
    let (mut mes, mut dia) = (1, 1);
    if b.get(i) == Some(&b'-') {
        i += 1;
        mes = num(&mut i, 2)?;
        if b.get(i) == Some(&b'-') {
            i += 1;
            dia = num(&mut i, 2)?;
        }
    }
    let (mut h, mut min, mut seg, mut ms, mut fuso) = (0, 0, 0, 0, 0i64);
    if i < b.len() {
        if b[i] != b'T' {
            return None;
        }
        i += 1;
        h = num(&mut i, 2)?;
        if b.get(i) != Some(&b':') {
            return None;
        }
        i += 1;
        min = num(&mut i, 2)?;
        if b.get(i) == Some(&b':') {
            i += 1;
            seg = num(&mut i, 2)?;
            if b.get(i) == Some(&b'.') {
                i += 1;
                let ini = i;
                while b.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                if i == ini {
                    return None;
                }
                let frac = &b[ini..i];
                ms = (0..3).fold(0i64, |v, k| v * 10 + frac.get(k).map_or(0, |d| i64::from(d - b'0')));
            }
        }
        match b.get(i) {
            None => {}
            Some(b'Z') => i += 1,
            Some(&sinal @ (b'+' | b'-')) => {
                i += 1;
                let fh = num(&mut i, 2)?;
                if b.get(i) != Some(&b':') {
                    return None;
                }
                i += 1;
                let fm = num(&mut i, 2)?;
                if fh > 23 || fm > 59 {
                    return None;
                }
                fuso = (fh * 60 + fm) * if sinal == b'-' { -1 } else { 1 };
            }
            Some(_) => return None,
        }
    }
    if i != b.len() {
        return None;
    }
    if !(1..=12).contains(&mes) || !(1..=31).contains(&dia) || min > 59 || seg > 59 || h > 24 || (h == 24 && (min, seg, ms) != (0, 0, 0)) {
        return None;
    }
    let dias = dias_desde_epoca(ano, mes, dia);
    Some((((dias * 24 + h) * 60 + min) * 60 + seg) * 1000 + ms - fuso * 60_000)
}

/// `new Date(ms).toISOString()` (para os testes montarem linhas de transcript).
#[cfg(test)]
pub(crate) fn ms_para_iso(ms: i64) -> String {
    let dias = ms.div_euclid(86_400_000);
    let resto = ms.rem_euclid(86_400_000);
    // civil_from_days
    let z = dias + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = yoe + era * 400 + i64::from(mes <= 2);
    format!(
        "{ano:04}-{mes:02}-{dia:02}T{:02}:{:02}:{:02}.{:03}Z",
        resto / 3_600_000,
        resto / 60_000 % 60,
        resto / 1000 % 60,
        resto % 1000
    )
}

/// Contador para ids únicos no processo (testes).
#[cfg(test)]
pub(crate) fn proximo() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed) + 1
}

#[cfg(test)]
mod testes {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn caminhos_do_windows() {
        assert!(e_absoluto(r"C:\x") && e_absoluto("c:/x") && e_absoluto(r"\\srv\pasta\x") && e_absoluto(r"\x"));
        assert!(!e_absoluto("C:x") && !e_absoluto(r"x\y") && !e_absoluto(""));
        assert_eq!(resolve(r"c:\a\.\b\..\c\"), r"C:\a\c");
        assert_eq!(resolve("C:/Users/eu/.claude"), r"C:\Users\eu\.claude");
        assert_eq!(resolve(r"C:\"), r"C:\");
        assert_eq!(resolve(r"C:\a\..\.."), r"C:\");
        assert_eq!(resolve(r"\\srv\pasta\x\..\y"), r"\\srv\pasta\y");
        assert_eq!(basename(r"C:\a\b\"), "b");
        assert_eq!(basename("C:/a/b.txt"), "b.txt");
    }

    #[test]
    fn datas_iso() {
        assert_eq!(data_para_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(data_para_ms("2026-10-06T10:00:00Z"), Some(1_791_280_800_000));
        assert_eq!(data_para_ms("2026-10-06T13:00:00+03:00"), data_para_ms("2026-10-06T10:00:00Z"));
        assert_eq!(data_para_ms("2026-10-06"), data_para_ms("2026-10-06T00:00Z"));
        assert_eq!(data_para_ms("2026-10-06T10:00:00.5Z"), Some(1_791_280_800_500));
        assert_eq!(data_para_ms("ontem"), None);
        assert_eq!(data_para_ms("2026-13-01"), None);
        assert_eq!(ms_para_iso(1_791_280_800_123), "2026-10-06T10:00:00.123Z");
        assert_eq!(ms_para_iso(0), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn numeros_e_recortes() {
        assert_eq!(numero(&Number::from(7)), "7");
        assert_eq!(numero(&Number::from_f64(7.0).unwrap()), "7");
        assert_eq!(numero(&Number::from_f64(7.5).unwrap()), "7.5");
        assert_eq!(numero(&Number::from_f64(1e21).unwrap()), "1e+21");
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(0.499_999_999_999_999_94), 0.0);
        assert_eq!(len16("a😀"), 3);
        assert_eq!(corta16("a😀b", 2), "a");
        assert_eq!(corta16("a😀b", 3), "a😀");
        assert_eq!(trim("\u{FEFF} x \u{A0}"), "x");
        assert_eq!(parse_int("2a"), Some(2));
        assert_eq!(parse_int("beta"), None);
    }

    #[test]
    fn expressoes_como_no_js() {
        // \b em ASCII: o "o" depois de "ã" é uma palavra solta para o JS.
        assert_eq!(re(r"\bo\b", "g").find_iter("ação").count(), 1);
        assert!(!re(r"^\w+$", "").is_match("ação"));
        assert!(re(r"[.()[\]{}]", "").is_match("["));
        assert!(!re(r"^a.b$", "").is_match("a\nb"));
        assert!(re(r"^a.b$", "s").is_match("a\nb"));
        assert!(re(r"^\s$", "").is_match("\u{FEFF}"));
        assert!(!re(r"^\s$", "").is_match("\u{85}"));
    }
}
