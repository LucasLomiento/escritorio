//! Utilitários de cor (port de `client/src/art/core/color.ts`): parse, mistura e rampas de sombreado com
//! deslocamento de matiz. Sombras puxam para o azul (frio) e brilhos para o amarelo (quente).
//!
//! No TS as cores circulam como texto (`#rrggbb`, `#rrggbbaa`, `rgba(...)`) e cada operação devolve um hex que é
//! lido de novo depois. Aqui a cor já é o RGBA de 8 bits: como o hex só guarda inteiros de 0 a 255, ir e voltar
//! pelo texto não perde nada, e o resultado é o mesmo byte a byte. As contas em ponto flutuante seguem a ordem do
//! TS (f64, sem FMA) e os arredondamentos usam a regra do JavaScript (`js_round`).

/// Cor RGBA, 0–255 por canal.
pub type Cor = [u8; 4];

/// Cor que o TS devolve para um texto fora do formato.
pub const MAGENTA: Cor = [255, 0, 255, 255];

/// Cor opaca a partir de `0xRRGGBB` (para os literais `'#rrggbb'` do TS).
pub const fn hex(v: u32) -> Cor {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
}

/// `Math.round` do JavaScript: meio arredonda para +infinito.
pub(crate) fn js_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// Atribuição num `Uint8ClampedArray`: satura em 0–255 e arredonda meio para o par (ToUint8Clamp).
pub(crate) fn clamp_u8(v: f64) -> u8 {
    if v.is_nan() || v <= 0.0 {
        return 0;
    }
    if v >= 255.0 {
        return 255;
    }
    let f = v.floor();
    if f + 0.5 < v {
        return (f + 1.0) as u8;
    }
    if v < f + 0.5 {
        return f as u8;
    }
    if (f as u32) % 2 == 1 { (f + 1.0) as u8 } else { f as u8 }
}

pub(crate) fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// `Math.sign` (0 continua 0).
fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `hex2` do TS sem o texto: arredonda e satura um canal.
fn canal(n: f64) -> u8 {
    js_round(n.clamp(0.0, 255.0)) as u8
}

/// `toHex(r, g, b, a)` seguido de `parseColor`: o mesmo RGBA inteiro que o texto guardaria.
fn de_f64(r: f64, g: f64, b: f64, a: f64) -> Cor {
    [canal(r), canal(g), canal(b), canal(a)]
}

/// `parseFloat` do JavaScript (prefixo numérico; `NaN` se não houver número).
fn parse_float(s: &str) -> f64 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut fim = 0;
    let mut ok = None;
    if fim < b.len() && (b[fim] == b'+' || b[fim] == b'-') {
        fim += 1;
    }
    let mut digitos = false;
    while fim < b.len() && b[fim].is_ascii_digit() {
        fim += 1;
        digitos = true;
    }
    if fim < b.len() && b[fim] == b'.' {
        fim += 1;
        while fim < b.len() && b[fim].is_ascii_digit() {
            fim += 1;
            digitos = true;
        }
    }
    if digitos {
        ok = Some(fim);
        if fim < b.len() && (b[fim] == b'e' || b[fim] == b'E') {
            let mut e = fim + 1;
            if e < b.len() && (b[e] == b'+' || b[e] == b'-') {
                e += 1;
            }
            let ini = e;
            while e < b.len() && b[e].is_ascii_digit() {
                e += 1;
            }
            if e > ini {
                ok = Some(e);
            }
        }
    }
    match ok {
        Some(n) => s[..n].parse().unwrap_or(f64::NAN),
        None => f64::NAN,
    }
}

/// Converte `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()/rgba()` e `hsl()/hsla()` em RGBA, como `parseColor`.
/// Hex com dígito inválido vira 0 no canal (no TS seria `NaN`); fora disso, o mesmo resultado.
pub fn parse_color(c: &str) -> Cor {
    let s = c.trim().to_lowercase();
    if s == "transparent" {
        return [0, 0, 0, 0];
    }
    if let Some(hex) = s.strip_prefix('#') {
        let d: Vec<u8> = hex.bytes().collect();
        let nib = |ch: u8| (ch as char).to_digit(16).unwrap_or(0) as u8;
        if d.len() == 3 || d.len() == 4 {
            let n = |i: usize| nib(d[i]) * 17;
            return [n(0), n(1), n(2), if d.len() == 4 { n(3) } else { 255 }];
        }
        if d.len() == 6 || d.len() == 8 {
            let n = |i: usize| nib(d[i]) * 16 + nib(d[i + 1]);
            return [n(0), n(2), n(4), if d.len() == 8 { n(6) } else { 255 }];
        }
        return MAGENTA;
    }
    let (nome, resto) = match s.find('(') {
        Some(i) if s.ends_with(')') => (&s[..i], &s[i + 1..s.len() - 1]),
        _ => return MAGENTA,
    };
    if !matches!(nome, "rgb" | "rgba" | "hsl" | "hsla") || resto.contains(')') {
        return MAGENTA;
    }
    let partes: Vec<&str> = resto
        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == '/')
        .filter(|p| !p.is_empty())
        .collect();
    let num = |p: Option<&&str>, escala: f64| -> f64 {
        match p {
            None => 1.0,
            Some(p) if p.ends_with('%') => (parse_float(p) / 100.0) * escala,
            Some(p) => parse_float(p),
        }
    };
    let alfa = |p: Option<&&str>| -> u8 {
        match p {
            None => 255,
            Some(p) => {
                let a = if p.ends_with('%') {
                    parse_float(p) / 100.0
                } else {
                    parse_float(p)
                };
                js_round(clamp01(a) * 255.0) as u8
            }
        }
    };
    if nome.starts_with("rgb") {
        return [
            js_round(num(partes.first(), 255.0)) as u8,
            js_round(num(partes.get(1), 255.0)) as u8,
            js_round(num(partes.get(2), 255.0)) as u8,
            alfa(partes.get(3)),
        ];
    }
    let h = parse_float(partes.first().copied().unwrap_or("0"));
    let sat = num(partes.get(1), 1.0);
    let lig = num(partes.get(2), 1.0);
    let [r, g, b] = hsl_to_rgb(h, sat, lig);
    [r, g, b, alfa(partes.get(3))]
}

pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> [f64; 3] {
    let rn = r as f64 / 255.0;
    let gn = g as f64 / 255.0;
    let bn = b as f64 / 255.0;
    let max = rn.max(gn).max(bn);
    let min = rn.min(gn).min(bn);
    let l = (max + min) / 2.0;
    if max == min {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == rn {
        (gn - bn) / d + if gn < bn { 6.0 } else { 0.0 }
    } else if max == gn {
        (bn - rn) / d + 2.0
    } else {
        (rn - gn) / d + 4.0
    };
    [h * 60.0, s, l]
}

pub fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [u8; 3] {
    let hh = (((h % 360.0) + 360.0) % 360.0) / 360.0;
    if s == 0.0 {
        let v = js_round(l * 255.0) as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let ch = |t: f64| -> f64 {
        let mut x = t;
        if x < 0.0 {
            x += 1.0;
        }
        if x > 1.0 {
            x -= 1.0;
        }
        if x < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * x;
        }
        if x < 1.0 / 2.0 {
            return q;
        }
        if x < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - x) * 6.0;
        }
        p
    };
    [
        js_round(ch(hh + 1.0 / 3.0) * 255.0) as u8,
        js_round(ch(hh) * 255.0) as u8,
        js_round(ch(hh - 1.0 / 3.0) * 255.0) as u8,
    ]
}

/// Move a matiz `h` em direção a `target` por até `deg` graus (caminho mais curto).
fn toward_hue(h: f64, target: f64, deg: f64) -> f64 {
    let mut d = ((target - h + 540.0) % 360.0) - 180.0;
    if d.abs() < deg {
        return target;
    }
    d = js_sign(d) * deg;
    (h + d + 360.0) % 360.0
}

/// Clareia (k > 0) ou escurece (k < 0) em `k` de luminosidade HSL, puxando a matiz para o amarelo (luz) ou para o
/// azul-violeta (sombra). Mantém o alfa.
pub fn shade(c: Cor, k: f64) -> Cor {
    if k == 0.0 {
        return c;
    }
    let [r, g, b, a] = c;
    let [mut h, mut s, mut l] = rgb_to_hsl(r, g, b);
    let amt = k.abs();
    if k < 0.0 {
        h = toward_hue(h, 235.0, amt * 55.0 * (s * 2.0 + 0.2).min(1.0));
        s = clamp01(s + amt * 0.12);
    } else {
        h = toward_hue(h, 48.0, amt * 35.0 * (s * 2.0 + 0.2).min(1.0));
        s = clamp01(s - amt * 0.05);
    }
    l = clamp01(l + k);
    let [nr, ng, nb] = hsl_to_rgb(h, s, l);
    [nr, ng, nb, a]
}

/// Mistura linear entre duas cores (t = 0 → a, t = 1 → b).
pub fn mix(a: Cor, b: Cor, t: f64) -> Cor {
    let u = clamp01(t);
    let ch = |i: usize| a[i] as f64 + (b[i] as f64 - a[i] as f64) * u;
    de_f64(ch(0), ch(1), ch(2), ch(3))
}

/// Luminância relativa aproximada (0–1).
pub fn luminance(c: Cor) -> f64 {
    (0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64) / 255.0
}

/// Rampa de 5 tons de um material: brilho, claro, base, sombra, sombra profunda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ramp {
    pub hi: Cor,
    pub lt: Cor,
    pub base: Cor,
    pub dk: Cor,
    pub dd: Cor,
}

pub fn ramp(base: Cor, step: f64) -> Ramp {
    Ramp {
        hi: shade(base, step * 2.0),
        lt: shade(base, step),
        base,
        dk: shade(base, -step),
        dd: shade(base, -step * 2.0),
    }
}

/// Cor de contorno padrão (cinza-azulado escuro).
pub const OUTLINE: Cor = hex(0x272b3b);

/// Cor de contorno: versão bem escura da cor vizinha, puxada para o cinza-azulado padrão.
pub fn outline_for(r: u8, g: u8, b: u8) -> Cor {
    mix(shade([r, g, b, 255], -0.45), OUTLINE, 0.7)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn arredondamentos_do_javascript() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(0.49999999999999994), 0.0);
        assert_eq!(clamp_u8(2.5), 2);
        assert_eq!(clamp_u8(3.5), 4);
        assert_eq!(clamp_u8(254.6), 255);
        assert_eq!(clamp_u8(-3.0), 0);
    }

    #[test]
    fn parse_de_formatos() {
        assert_eq!(parse_color("#ABC"), [0xaa, 0xbb, 0xcc, 255]);
        assert_eq!(parse_color("#11223344"), [0x11, 0x22, 0x33, 0x44]);
        assert_eq!(parse_color("rgba(225,240,255,0.6)"), [225, 240, 255, 153]);
        assert_eq!(parse_color("rgb(10 20 30 / 50%)"), [10, 20, 30, 128]);
        assert_eq!(parse_color("hsl(0, 100%, 50%)"), [255, 0, 0, 255]);
        assert_eq!(parse_color("nada"), MAGENTA);
    }
}
