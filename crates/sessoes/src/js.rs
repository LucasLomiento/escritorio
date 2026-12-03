//! Equivalências pequenas com o JavaScript do app original: comprimento e recorte em unidades UTF-16, os espaços do
//! `trim()`, `Math.round`, `Date.parse` dos horários ISO e o "texto não vazio" (`str()`) dos ports.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use nucleo::tipos::Ms;

/// Os espaços do `\s` e do `trim()` do JS.
pub(crate) fn e_espaco(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(e_espaco)
}

pub(crate) fn trim_end(s: &str) -> &str {
    s.trim_end_matches(e_espaco)
}

/// `s.length` do JS (unidades UTF-16).
pub(crate) fn len16(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `s.slice(0, n)` do JS: o começo com até `n` unidades UTF-16 (um par substituto nunca é partido).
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

/// `Math.round` do JS (meio para cima).
pub(crate) fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `typeof v === 'string' && v.trim() ? v : undefined`.
pub(crate) fn texto(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str).filter(|s| !trim(s).is_empty())
}

/// `typeof v === 'number' && Number.isFinite(v) ? v : undefined`.
pub(crate) fn numero(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

/// `v && typeof v === 'object' && !Array.isArray(v)`.
pub(crate) fn objeto(v: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
    v.and_then(Value::as_object)
}

/// Agora, em ms desde a época Unix (`Date.now()`).
pub fn agora_ms() -> Ms {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as Ms).unwrap_or(0)
}

/// `Date.parse` para os horários ISO 8601 que o Claude Code escreve ("2026-11-26T20:01:08.689Z", com ou sem fuso).
/// Sem fuso, vale UTC.
pub(crate) fn data_iso_ms(s: &str) -> Option<Ms> {
    let b = s.trim().as_bytes();
    let num = |a: usize, n: usize| -> Option<i64> {
        let parte = b.get(a..a + n)?;
        if !parte.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(parte).ok()?.parse().ok()
    };
    let ano = num(0, 4)?;
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let mes = num(5, 2)?;
    let dia = num(8, 2)?;
    if !(1..=12).contains(&mes) || !(1..=31).contains(&dia) {
        return None;
    }
    let (mut h, mut mi, mut se, mut ms) = (0, 0, 0, 0);
    let mut i = 10;
    let mut fuso = 0i64;
    if matches!(b.get(10), Some(b'T') | Some(b't') | Some(b' ')) {
        h = num(11, 2)?;
        if b.get(13) != Some(&b':') {
            return None;
        }
        mi = num(14, 2)?;
        i = 16;
        if b.get(16) == Some(&b':') {
            se = num(17, 2)?;
            i = 19;
            if b.get(19) == Some(&b'.') {
                let mut j = 20;
                let mut frac = String::new();
                while let Some(c) = b.get(j).filter(|c| c.is_ascii_digit()) {
                    frac.push(*c as char);
                    j += 1;
                }
                if frac.is_empty() {
                    return None;
                }
                frac.truncate(3);
                while frac.len() < 3 {
                    frac.push('0');
                }
                ms = frac.parse().ok()?;
                i = j;
            }
        }
        match b.get(i) {
            None => {}
            Some(b'Z') | Some(b'z') if i + 1 == b.len() => {}
            Some(s @ (b'+' | b'-')) => {
                let fh = num(i + 1, 2)?;
                let fm = if b.get(i + 3) == Some(&b':') { num(i + 4, 2)? } else { num(i + 3, 2)? };
                fuso = (fh * 60 + fm) * if *s == b'-' { -1 } else { 1 };
            }
            _ => return None,
        }
    } else if i != b.len() {
        return None;
    }
    if h > 24 || mi > 59 || se > 59 {
        return None;
    }
    let dias = dias_desde_1970(ano, mes, dia);
    Some(((dias * 24 + h) * 60 + mi - fuso) * 60_000 + se * 1000 + ms)
}

/// Dias desde 1970-01-01 (calendário gregoriano proléptico).
fn dias_desde_1970(ano: i64, mes: i64, dia: i64) -> i64 {
    let y = if mes <= 2 { ano - 1 } else { ano };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (mes + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dia - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Bytes aleatórios do sistema.
#[cfg(windows)]
pub(crate) fn aleatorio(n: usize) -> Vec<u8> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut v = vec![0u8; n];
    for pedaco in v.chunks_mut(u32::MAX as usize) {
        // SAFETY: o gerador do sistema escreve só no pedaço dado.
        let r = unsafe { BCryptGenRandom(std::ptr::null_mut(), pedaco.as_mut_ptr(), pedaco.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if r < 0 {
            // sem o gerador: o relógio e o PID (só nomes de arquivo e ids; nada de segurança depende disto)
            let t = agora_ms() as u64 ^ (std::process::id() as u64).rotate_left(32);
            for (i, b) in pedaco.iter_mut().enumerate() {
                *b = (t >> ((i % 8) * 8)) as u8 ^ (i as u8).wrapping_mul(31);
            }
        }
    }
    v
}

/// Bytes aleatórios do sistema.
#[cfg(unix)]
pub(crate) fn aleatorio(n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    let mut feito = 0;
    while feito < n {
        match rustix::rand::getrandom(&mut v[feito..], rustix::rand::GetRandomFlags::empty()) {
            Ok(k) => feito += k,
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => {
                // sem getrandom: o relógio e o PID (só nomes de arquivo e ids; nada de segurança depende disto)
                let t = agora_ms() as u64 ^ (std::process::id() as u64).rotate_left(32);
                for (i, b) in v.iter_mut().enumerate().skip(feito) {
                    *b = (t >> ((i % 8) * 8)) as u8 ^ (i as u8).wrapping_mul(31);
                }
                break;
            }
        }
    }
    v
}

/// `Buffer.toString('base64url')`.
pub(crate) fn base64url(bytes: &[u8]) -> String {
    const ALFA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for bloco in bytes.chunks(3) {
        let n = (bloco[0] as u32) << 16 | (*bloco.get(1).unwrap_or(&0) as u32) << 8 | *bloco.get(2).unwrap_or(&0) as u32;
        let k = bloco.len() + 1;
        for i in 0..k {
            out.push(ALFA[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// `n.toString(36)`.
pub(crate) fn base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut v = Vec::new();
    while n > 0 {
        let d = (n % 36) as u8;
        v.push(if d < 10 { b'0' + d } else { b'a' + d - 10 });
        n /= 36;
    }
    v.reverse();
    String::from_utf8(v).unwrap_or_default()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn datas_iso() {
        assert_eq!(data_iso_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(data_iso_ms("2026-11-26T20:01:08.689Z"), Some(1_795_723_268_689));
        assert_eq!(data_iso_ms("2026-11-26T17:01:08.689-03:00"), Some(1_795_723_268_689));
        assert_eq!(data_iso_ms("ontem"), None);
        assert_eq!(data_iso_ms(""), None);
    }

    #[test]
    fn utf16_e_base() {
        assert_eq!(len16("a😀"), 3);
        assert_eq!(corta16("a😀b", 2), "a");
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base64url(b"\xff\xfe\xfd\x01"), "__79AQ");
    }
}
