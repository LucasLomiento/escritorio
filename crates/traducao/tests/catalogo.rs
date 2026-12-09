//! Confere o catálogo inglês com o código: varre os `.rs` de `crates/*/src` atrás dos `tr!`, `trf!`, `trn!` e `tm!`
//! com literal e falha se algum texto não estiver no catálogo, se o catálogo tiver entrada que nenhum código usa, se os
//! `{nome}` do português e do inglês não baterem ou se um `{nome}` do `trf!`/`trn!` não tiver valor.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
enum Tok {
    Str(String),
    Ident(String),
    Punct(char),
}

/// Os tokens que importam de um arquivo Rust: strings (já sem os escapes), identificadores e pontuação; números,
/// comentários, caracteres e lifetimes ficam de fora.
fn tokens(src: &str) -> Vec<(Tok, usize)> {
    let cs: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut linha = 1;
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c == '\n' {
            linha += 1;
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if c == '/' && cs.get(i + 1) == Some(&'/') {
            while i < cs.len() && cs[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && cs.get(i + 1) == Some(&'*') {
            let mut nivel = 0;
            while i < cs.len() {
                if cs[i] == '/' && cs.get(i + 1) == Some(&'*') {
                    nivel += 1;
                    i += 2;
                } else if cs[i] == '*' && cs.get(i + 1) == Some(&'/') {
                    nivel -= 1;
                    i += 2;
                    if nivel == 0 {
                        break;
                    }
                } else {
                    if cs[i] == '\n' {
                        linha += 1;
                    }
                    i += 1;
                }
            }
        } else if c == '"' || ((c == 'b' || c == 'c') && cs.get(i + 1) == Some(&'"')) {
            let inicio = linha;
            i += if c == '"' { 1 } else { 2 };
            let mut s = String::new();
            while i < cs.len() && cs[i] != '"' {
                if cs[i] == '\\' {
                    i += 1;
                    match cs.get(i) {
                        Some('n') => s.push('\n'),
                        Some('t') => s.push('\t'),
                        Some('r') => s.push('\r'),
                        Some('0') => s.push('\0'),
                        Some('\\') => s.push('\\'),
                        Some('"') => s.push('"'),
                        Some('\'') => s.push('\''),
                        Some('x') => {
                            let h: String = cs[i + 1..i + 3].iter().collect();
                            s.push(u8::from_str_radix(&h, 16).unwrap() as char);
                            i += 2;
                        }
                        Some('u') => {
                            let f = i + cs[i..].iter().position(|&c| c == '}').unwrap();
                            let h: String = cs[i + 2..f].iter().collect();
                            s.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap());
                            i = f;
                        }
                        Some('\n') => {
                            // continuação de linha: pula o fim da linha e o espaço do começo da seguinte
                            linha += 1;
                            while cs.get(i + 1).is_some_and(|c| c.is_whitespace()) {
                                if cs[i + 1] == '\n' {
                                    linha += 1;
                                }
                                i += 1;
                            }
                        }
                        e => panic!("escape desconhecido {e:?} na linha {linha}"),
                    }
                } else {
                    if cs[i] == '\n' {
                        linha += 1;
                    }
                    s.push(cs[i]);
                }
                i += 1;
            }
            i += 1;
            out.push((Tok::Str(s), inicio));
        } else if (c == 'r' || (c == 'b' && cs.get(i + 1) == Some(&'r'))) && {
            let j = i + if c == 'r' { 1 } else { 2 };
            let k = j + cs[j..].iter().take_while(|&&c| c == '#').count();
            cs.get(k) == Some(&'"')
        } {
            let j = i + if c == 'r' { 1 } else { 2 };
            let hashes = cs[j..].iter().take_while(|&&c| c == '#').count();
            let inicio = linha;
            i = j + hashes + 1;
            let fim: String = std::iter::once('"').chain(std::iter::repeat_n('#', hashes)).collect();
            let resto: String = cs[i..].iter().collect();
            let f = resto.find(&fim).expect("string crua sem fim");
            let s = resto[..f].to_string();
            linha += s.matches('\n').count();
            i += s.chars().count() + fim.chars().count();
            out.push((Tok::Str(s), inicio));
        } else if c == '\'' {
            // caractere ('a', '\n', '\u{..}') ou lifetime ('a)
            if cs.get(i + 1) == Some(&'\\') {
                i += 2;
                while i < cs.len() && cs[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else if cs.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
                while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                    i += 1;
                }
            }
        } else if c.is_alphabetic() || c == '_' {
            let mut s = String::new();
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                s.push(cs[i]);
                i += 1;
            }
            out.push((Tok::Ident(s), linha));
        } else if c.is_ascii_digit() {
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_' || (cs[i] == '.' && cs.get(i + 1).is_some_and(|c| c.is_ascii_digit()))) {
                i += 1;
            }
        } else {
            out.push((Tok::Punct(c), linha));
            i += 1;
        }
    }
    out
}

/// Um texto achado num macro: o arquivo, a linha, o texto e os nomes com valor (`None` no `tr!`/`tm!`).
struct Uso {
    onde: String,
    texto: String,
    nomes: Option<BTreeSet<String>>,
}

/// Os textos dos macros de tradução num arquivo.
fn usos(arquivo: &Path, src: &str, erros: &mut Vec<String>) -> Vec<Uso> {
    let toks = tokens(&src.replace("\r\n", "\n"));
    let mut v = Vec::new();
    let mut i = 0;
    while i + 2 < toks.len() {
        let (Tok::Ident(nome), linha) = &toks[i] else {
            i += 1;
            continue;
        };
        let macro_ = matches!(nome.as_str(), "tr" | "trf" | "trn" | "tm") && toks[i + 1].0 == Tok::Punct('!') && matches!(toks[i + 2].0, Tok::Punct('(' | '[' | '{'));
        if !macro_ {
            i += 1;
            continue;
        }
        let onde = format!("{}:{linha}", arquivo.display());
        // os argumentos no nível de cima, separados por vírgula
        let mut args: Vec<Vec<&Tok>> = vec![Vec::new()];
        let mut nivel = 0;
        let mut j = i + 2;
        loop {
            j += 1;
            let Some((t, _)) = toks.get(j) else { break };
            match t {
                Tok::Punct('(' | '[' | '{') => nivel += 1,
                Tok::Punct(')' | ']' | '}') if nivel == 0 => break,
                Tok::Punct(')' | ']' | '}') => nivel -= 1,
                Tok::Punct(',') if nivel == 0 => {
                    args.push(Vec::new());
                    continue;
                }
                _ => {}
            }
            args.last_mut().unwrap().push(t);
        }
        args.retain(|a| !a.is_empty());
        let literal = |a: Option<&Vec<&Tok>>| match a.map(|a| a.as_slice()) {
            Some([Tok::Str(s)]) => Some(s.clone()),
            _ => None,
        };
        // os nomes com valor: `nome` ou `nome = …`
        let nomes = |resto: &[Vec<&Tok>]| -> BTreeSet<String> {
            resto
                .iter()
                .filter_map(|a| match a.as_slice() {
                    [Tok::Ident(n)] => Some(n.clone()),
                    [Tok::Ident(n), Tok::Punct('='), ..] => Some(n.clone()),
                    _ => None,
                })
                .collect()
        };
        match nome.as_str() {
            "tr" | "tm" => match literal(args.first()) {
                Some(s) => v.push(Uso { onde, texto: s, nomes: None }),
                None => erros.push(format!("{onde}: {nome}! sem um texto literal")),
            },
            "trf" => match literal(args.first()) {
                Some(s) => v.push(Uso { onde, texto: s, nomes: Some(nomes(&args[1..])) }),
                None => erros.push(format!("{onde}: trf! sem um texto literal")),
            },
            _ => match (literal(args.get(1)), literal(args.get(2))) {
                (Some(um), Some(varios)) => {
                    let mut n = nomes(args.get(3..).unwrap_or(&[]));
                    n.insert("n".into());
                    v.push(Uso { onde: onde.clone(), texto: um, nomes: Some(n.clone()) });
                    v.push(Uso { onde, texto: varios, nomes: Some(n) });
                }
                _ => erros.push(format!("{onde}: trn! sem os dois textos literais")),
            },
        }
        // segue dentro dos argumentos: um tr! pode estar dentro de outro macro
        i += 3;
    }
    v
}

/// Os `{nome}` de um texto (sem os `{{ }}`).
fn marcadores(s: &str) -> BTreeSet<String> {
    let s = s.replace("{{", "").replace("}}", "");
    let mut v = BTreeSet::new();
    let mut resto = s.as_str();
    while let Some(a) = resto.find('{') {
        let r = &resto[a + 1..];
        match r.find('}') {
            Some(f) if r[..f].chars().all(|c| c.is_alphanumeric() || c == '_') && !r[..f].is_empty() => {
                v.insert(r[..f].to_string());
                resto = &r[f + 1..];
            }
            _ => resto = r,
        }
    }
    v
}

fn arquivos_rs(pasta: &Path, v: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(pasta) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            arquivos_rs(&p, v);
        } else if p.extension().is_some_and(|x| x == "rs") {
            v.push(p);
        }
    }
}

#[test]
fn o_catalogo_ingles_cobre_o_codigo() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut erros = Vec::new();

    // o catálogo: chave -> (valor, arquivo)
    let mut catalogo: BTreeMap<String, (String, &str)> = BTreeMap::new();
    for (nome, texto) in traducao::CATALOGOS {
        match traducao::ler_catalogo(texto) {
            Err(e) => erros.push(format!("en/{nome}: {e}")),
            Ok(entradas) => {
                for (pt, en) in entradas {
                    if en.trim().is_empty() {
                        erros.push(format!("en/{nome}: \"{pt}\" sem tradução"));
                    }
                    if marcadores(&pt) != marcadores(&en) {
                        erros.push(format!("en/{nome}: os {{nome}} não batem: \"{pt}\" = \"{en}\""));
                    }
                    // cada texto num arquivo só (o que várias partes usam fica no geral.toml)
                    if let Some((outro, onde)) = catalogo.get(&pt) {
                        if *outro != en {
                            erros.push(format!("en/{nome}: \"{pt}\" já está em en/{onde} com outra tradução (\"{outro}\" e \"{en}\")"));
                        } else {
                            erros.push(format!("en/{nome}: \"{pt}\" repetido (já está em en/{onde}; o que várias partes usam fica no geral.toml)"));
                        }
                    } else {
                        catalogo.insert(pt, (en, nome));
                    }
                }
            }
        }
    }

    // os textos do código
    let mut fontes = Vec::new();
    for e in std::fs::read_dir(&crates).unwrap().flatten() {
        if e.file_name() != "traducao" {
            arquivos_rs(&e.path().join("src"), &mut fontes);
        }
    }
    fontes.sort();
    let mut usados = BTreeSet::new();
    for f in &fontes {
        let src = std::fs::read_to_string(f).unwrap();
        let rel = f.strip_prefix(&crates).unwrap_or(f);
        for u in usos(rel, &src, &mut erros) {
            if !catalogo.contains_key(&u.texto) {
                erros.push(format!("{}: falta no catálogo inglês (crates/traducao/en/*.toml): {:?}", u.onde, u.texto));
            }
            if let Some(nomes) = &u.nomes {
                for m in marcadores(&u.texto) {
                    if !nomes.contains(&m) {
                        erros.push(format!("{}: {{{m}}} sem valor em {:?}", u.onde, u.texto));
                    }
                }
            }
            usados.insert(u.texto);
        }
    }
    for (pt, (_, nome)) in &catalogo {
        if !usados.contains(pt) {
            erros.push(format!("en/{nome}: entrada que nenhum código usa (apague): {pt:?}"));
        }
    }

    assert!(erros.is_empty(), "{} problema(s) no catálogo inglês:\n{}", erros.len(), erros.join("\n"));
    assert!(fontes.len() > 50, "não achou o código-fonte em {}", crates.display());
}

#[test]
fn le_os_macros() {
    let src = r##"
        // tr!("comentário")
        let a = tr!("Olá, \"mundo\"\n");
        let b = traducao::trf!("{n} de {total}", n = x.len(), total);
        let c = trn!(v.len(), "{n} sessão", r#"{n} sessões {x}"#, x = 'a');
        const T: &[(&str, &str)] = &[("k", tm!("Automático"))];
        let d = trf!("{a}!", a = tr!("Dentro"));
    "##;
    let mut erros = Vec::new();
    let u = usos(Path::new("x.rs"), src, &mut erros);
    assert!(erros.is_empty(), "{erros:?}");
    let textos: Vec<&str> = u.iter().map(|u| u.texto.as_str()).collect();
    assert_eq!(textos, ["Olá, \"mundo\"\n", "{n} de {total}", "{n} sessão", "{n} sessões {x}", "Automático", "{a}!", "Dentro"]);
    assert_eq!(u[1].nomes.as_ref().unwrap().iter().collect::<Vec<_>>(), ["n", "total"]);
    assert_eq!(u[3].nomes.as_ref().unwrap().iter().collect::<Vec<_>>(), ["n", "x"]);
    assert_eq!(marcadores("{a} {{b}} {c:?} {}"), BTreeSet::from(["a".to_string()]));
}
