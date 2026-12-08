//! As traduções da interface, no estilo do gettext: o texto em português é a própria chave.
//!
//! - `tr!("Configurações")` devolve "Settings" em inglês e o próprio texto em português (um `&'static str`);
//! - `trf!("{n} sessões abertas", n = x)` troca os `{nome}` pelos valores (um `String`; `trf!("… {nome}", nome)` é o
//!   mesmo que `nome = nome`);
//! - `trn!(n, "{n} sessão aberta", "{n} sessões abertas")` escolhe o singular quando `n == 1` (vale para os dois
//!   idiomas) e põe o `{n}`;
//! - `tm!("Automático")` só marca o texto de uma tabela para o catálogo; a tradução vem na hora de mostrar, com
//!   [`traduzir`].
//!
//! O catálogo inglês fica em `en/*.toml` (`"português" = "English"`), embutido no binário e lido uma vez. Um texto que
//! falta no catálogo aparece em português. O teste `tests/catalogo.rs` varre o código-fonte e falha se um texto dos
//! macros não estiver no catálogo, se o catálogo tiver entrada que nenhum código usa ou se os `{nome}` não baterem.
//!
//! O idioma ativo é um global atômico (barato de ler no render); começa em português, e o app o define pela preferência
//! ao abrir e ao mudar (ver [`definir`] e [`da_preferencia`]).

use std::collections::HashMap;
use std::fmt::{Display, Write as _};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idioma {
    Portugues,
    Ingles,
}

impl Idioma {
    /// A etiqueta BCP 47: "pt-BR" ou "en".
    pub fn etiqueta(self) -> &'static str {
        match self {
            Idioma::Portugues => "pt-BR",
            Idioma::Ingles => "en",
        }
    }
}

static ATIVO: AtomicU8 = AtomicU8::new(0);

/// O idioma da interface agora.
pub fn idioma() -> Idioma {
    if ATIVO.load(Ordering::Relaxed) == 1 { Idioma::Ingles } else { Idioma::Portugues }
}

/// A interface está em inglês?
#[inline]
pub fn ingles() -> bool {
    ATIVO.load(Ordering::Relaxed) == 1
}

/// Troca o idioma (quem chama redesenha as janelas).
pub fn definir(i: Idioma) {
    ATIVO.store(matches!(i, Idioma::Ingles) as u8, Ordering::Relaxed);
}

/// O idioma da preferência gravada: "pt", "en"; "auto" (e o que sobrou de versões antigas, como "es" e "fr") segue o
/// sistema.
pub fn da_preferencia(pref: &str) -> Idioma {
    match pref {
        "pt" => Idioma::Portugues,
        "en" => Idioma::Ingles,
        _ => do_sistema(),
    }
}

/// O idioma da interface do sistema: português se for pt-*, senão inglês.
#[cfg(windows)]
pub fn do_sistema() -> Idioma {
    // o LANGID: os 10 bits de baixo são a língua (LANG_PORTUGUESE = 0x16), o resto é a região
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    if id & 0x3ff == 0x16 { Idioma::Portugues } else { Idioma::Ingles }
}

/// O idioma da interface do sistema: português se for pt-*, senão inglês.
#[cfg(not(windows))]
pub fn do_sistema() -> Idioma {
    let var = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find(|s| !s.is_empty());
    match var {
        Some(s) if s.starts_with("pt") => Idioma::Portugues,
        _ => Idioma::Ingles,
    }
}

/// Os arquivos do catálogo inglês (nome, conteúdo), embutidos no binário.
pub const CATALOGOS: &[(&str, &str)] = &[
    ("geral.toml", include_str!("../en/geral.toml")),
    ("nucleo.toml", include_str!("../en/nucleo.toml")),
    ("conversa.toml", include_str!("../en/conversa.toml")),
    ("ide.toml", include_str!("../en/ide.toml")),
    ("principal.toml", include_str!("../en/principal.toml")),
    ("avisos.toml", include_str!("../en/avisos.toml")),
    ("tarefas.toml", include_str!("../en/tarefas.toml")),
    ("terminal.toml", include_str!("../en/terminal.toml")),
    ("configuracoes.toml", include_str!("../en/configuracoes.toml")),
    ("git_aba.toml", include_str!("../en/git_aba.toml")),
    ("github.toml", include_str!("../en/github.toml")),
    ("outras_ias.toml", include_str!("../en/outras_ias.toml")),
];

fn catalogo() -> &'static HashMap<&'static str, &'static str> {
    static CATALOGO: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    CATALOGO.get_or_init(|| {
        let mut m = HashMap::new();
        for (_, texto) in CATALOGOS {
            // um erro no arquivo o teste pega; aqui, as entradas boas valem
            for (pt, en) in ler_catalogo(texto).unwrap_or_default() {
                let pt: &'static str = Box::leak(pt.into_boxed_str());
                let en: &'static str = Box::leak(en.into_boxed_str());
                m.insert(pt, en);
            }
        }
        m
    })
}

/// O texto em inglês (ou o próprio, se não estiver no catálogo), qualquer que seja o idioma ativo.
pub fn em_ingles(pt: &'static str) -> &'static str {
    catalogo().get(pt).copied().unwrap_or(pt)
}

/// O texto no idioma ativo: o de uma tabela marcada com `tm!`, ou um que veio de outro lugar (sem entrada no catálogo,
/// volta igual).
pub fn traduzir(pt: &str) -> &str {
    if ingles() { catalogo().get(pt).copied().unwrap_or(pt) } else { pt }
}

/// Troca os `{nome}` do modelo pelos valores; `{{` e `}}` viram chaves. Um nome sem valor fica como está.
pub fn formatar(modelo: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut s = String::with_capacity(modelo.len() + 16);
    let mut resto = modelo;
    while let Some(i) = resto.find(['{', '}']) {
        s.push_str(&resto[..i]);
        let r = &resto[i..];
        if r.starts_with("{{") || r.starts_with("}}") {
            s.push_str(&r[..1]);
            resto = &r[2..];
            continue;
        }
        if r.starts_with('{')
            && let Some(f) = r.find('}')
            && let Some((_, v)) = args.iter().find(|(n, _)| *n == &r[1..f])
        {
            let _ = write!(s, "{v}");
            resto = &r[f + 1..];
            continue;
        }
        s.push_str(&r[..1]);
        resto = &r[1..];
    }
    s.push_str(resto);
    s
}

/// Um número já formatado com ponto decimal (`format!("{:.1}", x)`) no idioma ativo: "1,5" em português, "1.5" em
/// inglês.
pub fn decimal(texto: String) -> String {
    if ingles() { texto } else { texto.replace('.', ",") }
}

/// Um inteiro com separador de milhar no idioma ativo: "12.345" em português, "12,345" em inglês.
pub fn milhar(n: u64) -> String {
    let d = n.to_string();
    let sep = if ingles() { ',' } else { '.' };
    let mut s = String::with_capacity(d.len() + d.len() / 3);
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            s.push(sep);
        }
        s.push(c);
    }
    s
}

/// O mês abreviado (1 a 12) no idioma ativo: "nov" em português, "Nov" em inglês.
pub fn mes_abreviado(mes: u32) -> &'static str {
    const PT: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let i = (mes.clamp(1, 12) - 1) as usize;
    if ingles() { EN[i] } else { PT[i] }
}

/// Dia e mês curtos no idioma ativo: "28/11" em português, "Nov 28" em inglês.
pub fn dia_mes(dia: u32, mes: u32) -> String {
    if ingles() { format!("{} {dia}", mes_abreviado(mes)) } else { format!("{dia:02}/{mes:02}") }
}

/// O dia da semana (0 = domingo) no idioma ativo, por extenso: "segunda-feira" / "Monday"; `curto`: "seg" / "Mon".
pub fn dia_da_semana(dia: u32, curto: bool) -> &'static str {
    const PT: [&str; 7] = ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"];
    const PT_CURTO: [&str; 7] = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"];
    const EN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const EN_CURTO: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let i = (dia % 7) as usize;
    match (ingles(), curto) {
        (false, false) => PT[i],
        (false, true) => PT_CURTO[i],
        (true, false) => EN[i],
        (true, true) => EN_CURTO[i],
    }
}

/// Lê um arquivo do catálogo: um subconjunto do TOML com linhas `"português" = "English"` (strings básicas, com os
/// escapes `\\ \" \n \t \r \uXXXX \UXXXXXXXX`, ou literais entre aspas simples), comentários `#` e cabeçalhos
/// `[seção]` (só para organizar: não mudam a chave).
pub fn ler_catalogo(texto: &str) -> Result<Vec<(String, String)>, String> {
    let mut v = Vec::new();
    for (n, linha) in texto.lines().enumerate() {
        let l = linha.trim();
        if l.is_empty() || l.starts_with('#') || (l.starts_with('[') && l.ends_with(']')) {
            continue;
        }
        let erro = |e: &str| format!("linha {}: {e}: {linha}", n + 1);
        let (chave, resto) = ler_string(l).map_err(|e| erro(&e))?;
        let resto = resto.trim_start().strip_prefix('=').ok_or_else(|| erro("falta o ="))?.trim_start();
        let (valor, resto) = ler_string(resto).map_err(|e| erro(&e))?;
        let resto = resto.trim();
        if !resto.is_empty() && !resto.starts_with('#') {
            return Err(erro("sobra texto depois do valor"));
        }
        v.push((chave, valor));
    }
    Ok(v)
}

/// Uma string TOML do começo de `s` (básica ou literal) e o que sobra depois dela.
fn ler_string(s: &str) -> Result<(String, &str), String> {
    if let Some(r) = s.strip_prefix('\'') {
        let f = r.find('\'').ok_or("string sem fim")?;
        return Ok((r[..f].to_string(), &r[f + 1..]));
    }
    let r = s.strip_prefix('"').ok_or("era para começar com aspas")?;
    let mut out = String::new();
    let mut cs = r.char_indices();
    while let Some((i, c)) = cs.next() {
        match c {
            '"' => return Ok((out, &r[i + 1..])),
            '\\' => {
                let (_, e) = cs.next().ok_or("escape no fim")?;
                match e {
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'u' | 'U' => {
                        let n = if e == 'u' { 4 } else { 8 };
                        let hex: String = (0..n).filter_map(|_| cs.next().map(|(_, c)| c)).collect();
                        let c = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).ok_or("\\u inválido")?;
                        out.push(c);
                    }
                    _ => return Err(format!("escape desconhecido \\{e}")),
                }
            }
            c => out.push(c),
        }
    }
    Err("string sem fim".into())
}

/// O texto no idioma ativo (`&'static str`). Só aceita literal: é o que o teste confere com o catálogo.
#[macro_export]
macro_rules! tr {
    ($t:literal) => {{
        static EN: ::std::sync::OnceLock<&'static str> = ::std::sync::OnceLock::new();
        if $crate::ingles() { *EN.get_or_init(|| $crate::em_ingles($t)) } else { $t }
    }};
}

/// O texto no idioma ativo com os `{nome}` trocados pelos valores: `trf!("{n} abertas", n = x)` ou `trf!("{nome}", nome)`.
#[macro_export]
macro_rules! trf {
    ($t:literal $(, $nome:ident $(= $v:expr)?)* $(,)?) => {
        $crate::formatar($crate::tr!($t), &[$((stringify!($nome), &$crate::__valor!($nome $(= $v)?) as &dyn ::std::fmt::Display)),*])
    };
}

/// Singular (`n == 1`) ou plural, no idioma ativo, com o `{n}` (e os outros `{nome}`) trocados:
/// `trn!(x, "{n} sessão", "{n} sessões")`.
#[macro_export]
macro_rules! trn {
    ($n:expr, $um:literal, $varios:literal $(, $nome:ident $(= $v:expr)?)* $(,)?) => {{
        let n = $n;
        let modelo = if n == 1 { $crate::tr!($um) } else { $crate::tr!($varios) };
        $crate::formatar(modelo, &[("n", &n as &dyn ::std::fmt::Display), $((stringify!($nome), &$crate::__valor!($nome $(= $v)?) as &dyn ::std::fmt::Display)),*])
    }};
}

/// Marca o texto de uma tabela para o catálogo, sem traduzir (a tradução vem com [`traduzir`] na hora de mostrar).
#[macro_export]
macro_rules! tm {
    ($t:literal) => {
        $t
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __valor {
    ($n:ident) => {
        $n
    };
    ($n:ident = $v:expr) => {
        $v
    };
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn formata_nomes_e_chaves() {
        let n = 3;
        assert_eq!(formatar("{n} de {total} {{x}}", &[("n", &n), ("total", &"10")]), "3 de 10 {x}");
        assert_eq!(formatar("{sem} fica", &[]), "{sem} fica");
        assert_eq!(formatar("só }", &[]), "só }");
    }

    #[test]
    fn le_o_catalogo() {
        let c = ler_catalogo("# comentário\n[seção]\n\"Olá \\\"x\\\"\\n\" = \"Hi \\u00e9\" # fim\n'a\\b' = 'c'\n").unwrap();
        assert_eq!(c, vec![("Olá \"x\"\n".to_string(), "Hi é".to_string()), ("a\\b".to_string(), "c".to_string())]);
        assert!(ler_catalogo("\"a\" \"b\"").is_err());
        assert!(ler_catalogo("\"a\" = \"b\" c").is_err());
    }

    #[test]
    fn numeros_e_datas_em_portugues() {
        // o idioma de saída (os testes não trocam o global: rodam em paralelo)
        assert_eq!(milhar(1_234_567), "1.234.567");
        assert_eq!(milhar(999), "999");
        assert_eq!(decimal("1.5".into()), "1,5");
        assert_eq!(dia_mes(3, 11), "03/11");
        assert_eq!(mes_abreviado(12), "dez");
        assert_eq!(dia_da_semana(1, true), "seg");
    }

    #[test]
    fn preferencia() {
        assert_eq!(da_preferencia("pt"), Idioma::Portugues);
        assert_eq!(da_preferencia("en"), Idioma::Ingles);
        assert_eq!(da_preferencia("fr"), do_sistema());
    }
}
