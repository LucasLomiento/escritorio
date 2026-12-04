//! As edições em vários arquivos que o servidor manda (`WorkspaceEdit`: das ações de código, do renomear e do
//! `workspace/applyEdit`): a lista de operações na ordem em que valem (editar, criar, renomear e apagar arquivo) e a
//! aplicação de um lote de edições num texto. As colunas aqui já contam caracteres (o ator converte o que o servidor
//! manda); quem decide onde cada edição vai (o editor aberto ou o arquivo no disco) é o app.

use crate::uri::{normalizar, uri_para_caminho};
use lsp_types::{DocumentChangeOperation, DocumentChanges, OneOf, Position, ResourceOp, TextEdit, Uri, WorkspaceEdit};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Operacao {
    /// Edições num arquivo, todas contadas no texto de antes delas.
    Editar { caminho: PathBuf, edicoes: Vec<TextEdit> },
    Criar { caminho: PathBuf, sobrescrever: bool, ignorar_se_existe: bool },
    Renomear { de: PathBuf, para: PathBuf, sobrescrever: bool, ignorar_se_existe: bool },
    Apagar { caminho: PathBuf, recursivo: bool, ignorar_se_nao_existe: bool },
}

fn caminho(u: &Uri) -> Result<PathBuf, String> {
    uri_para_caminho(u).map(|c| normalizar(&c)).ok_or_else(|| trf!("endereço fora do disco: {uri}", uri = u.as_str()))
}

fn texto_da_edicao(e: &OneOf<TextEdit, lsp_types::AnnotatedTextEdit>) -> TextEdit {
    match e {
        OneOf::Left(e) => e.clone(),
        OneOf::Right(e) => e.text_edit.clone(),
    }
}

/// As operações de uma `WorkspaceEdit`, na ordem: com `documentChanges`, a ordem dele (e o `changes` é ignorado,
/// como manda o protocolo); só com `changes`, um arquivo por vez, em ordem de caminho.
pub fn operacoes(e: &WorkspaceEdit) -> Result<Vec<Operacao>, String> {
    let mut out = Vec::new();
    match &e.document_changes {
        Some(DocumentChanges::Edits(v)) => {
            for de in v {
                out.push(Operacao::Editar { caminho: caminho(&de.text_document.uri)?, edicoes: de.edits.iter().map(texto_da_edicao).collect() });
            }
        }
        Some(DocumentChanges::Operations(v)) => {
            for op in v {
                out.push(match op {
                    DocumentChangeOperation::Edit(de) => Operacao::Editar { caminho: caminho(&de.text_document.uri)?, edicoes: de.edits.iter().map(texto_da_edicao).collect() },
                    DocumentChangeOperation::Op(ResourceOp::Create(c)) => {
                        let o = c.options.as_ref();
                        Operacao::Criar {
                            caminho: caminho(&c.uri)?,
                            sobrescrever: o.and_then(|o| o.overwrite).unwrap_or(false),
                            ignorar_se_existe: o.and_then(|o| o.ignore_if_exists).unwrap_or(false),
                        }
                    }
                    DocumentChangeOperation::Op(ResourceOp::Rename(r)) => {
                        let o = r.options.as_ref();
                        Operacao::Renomear {
                            de: caminho(&r.old_uri)?,
                            para: caminho(&r.new_uri)?,
                            sobrescrever: o.and_then(|o| o.overwrite).unwrap_or(false),
                            ignorar_se_existe: o.and_then(|o| o.ignore_if_exists).unwrap_or(false),
                        }
                    }
                    DocumentChangeOperation::Op(ResourceOp::Delete(d)) => {
                        let o = d.options.as_ref();
                        Operacao::Apagar {
                            caminho: caminho(&d.uri)?,
                            recursivo: o.and_then(|o| o.recursive).unwrap_or(false),
                            ignorar_se_nao_existe: o.and_then(|o| o.ignore_if_not_exists).unwrap_or(false),
                        }
                    }
                });
            }
        }
        None => {
            let mut v: Vec<(PathBuf, Vec<TextEdit>)> = Vec::new();
            for (u, edicoes) in e.changes.iter().flatten() {
                v.push((caminho(u)?, edicoes.clone()));
            }
            v.sort_by(|a, b| a.0.cmp(&b.0));
            out.extend(v.into_iter().map(|(caminho, edicoes)| Operacao::Editar { caminho, edicoes }));
        }
    }
    Ok(out)
}

/// Quantos arquivos diferentes a edição toca (para o aviso "renomeado em 3 arquivos").
pub fn arquivos_tocados(ops: &[Operacao]) -> usize {
    let mut v: Vec<&PathBuf> = ops
        .iter()
        .map(|o| match o {
            Operacao::Editar { caminho, .. } | Operacao::Criar { caminho, .. } | Operacao::Apagar { caminho, .. } => caminho,
            Operacao::Renomear { para, .. } => para,
        })
        .collect();
    v.sort();
    v.dedup();
    v.len()
}

/// O fim de linha do texto: CRLF se ele já usa, senão LF.
pub fn fim_de_linha(texto: &str) -> &'static str {
    if texto.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// O texto novo com o fim de linha do arquivo (o servidor costuma mandar só `\n`).
pub fn com_fim_de_linha(novo: &str, fim: &str) -> String {
    let lf = novo.replace("\r\n", "\n");
    if fim == "\r\n" {
        lf.replace('\n', "\r\n")
    } else {
        lf
    }
}

/// O byte de uma posição (coluna em caracteres). Coluna além do fim da linha vai para o fim dela (antes do `\r` de
/// um CRLF); linha além da última vai para o fim do texto.
pub fn byte_de(texto: &str, p: Position) -> usize {
    let mut ini = 0;
    for _ in 0..p.line {
        match texto[ini..].find('\n') {
            Some(i) => ini += i + 1,
            None => return texto.len(),
        }
    }
    let fim = texto[ini..].find('\n').map(|i| ini + i).unwrap_or(texto.len());
    let fim = if fim > ini && texto.as_bytes()[fim - 1] == b'\r' && fim < texto.len() { fim - 1 } else { fim };
    texto[ini..fim].char_indices().nth(p.character as usize).map(|(i, _)| ini + i).unwrap_or(fim)
}

/// Aplica um lote de edições (todas contadas no texto de antes, como manda o protocolo) e devolve o texto novo. O
/// texto inserido ganha o fim de linha do arquivo. `marcas`: deslocamentos em bytes (o cursor, a seleção) que andam
/// junto com as edições. Edições que se sobrepõem são recusadas; duas inserções no mesmo lugar ficam na ordem dada.
pub fn aplicar_em_texto(texto: &str, edicoes: &[TextEdit], marcas: &mut [usize]) -> Result<String, String> {
    let fim = fim_de_linha(texto);
    let mut v: Vec<(usize, usize, String)> = edicoes
        .iter()
        .map(|e| {
            let (a, b) = (byte_de(texto, e.range.start), byte_de(texto, e.range.end));
            (a.min(b), a.max(b), com_fim_de_linha(&e.new_text, fim))
        })
        .collect();
    // estável: as inserções no mesmo ponto mantêm a ordem
    v.sort_by_key(|(a, b, _)| (*a, *b));
    for par in v.windows(2) {
        if par[1].0 < par[0].1 {
            return Err(tr!("o servidor mandou edições sobrepostas").into());
        }
    }
    let mut out = String::with_capacity(texto.len());
    let mut pos = 0;
    for (a, b, novo) in &v {
        out.push_str(&texto[pos..*a]);
        out.push_str(novo);
        pos = *b;
    }
    out.push_str(&texto[pos..]);
    for m in marcas.iter_mut() {
        *m = mapear(*m, &v);
    }
    Ok(out)
}

/// Onde um byte do texto de antes fica no texto de depois: depois de uma edição (ou no fim dela), anda com a
/// diferença; dentro de um trecho trocado, fica no mesmo deslocamento dentro do texto novo (até o fim dele).
fn mapear(m: usize, v: &[(usize, usize, String)]) -> usize {
    let mut delta: isize = 0;
    for (a, b, novo) in v {
        if *b <= m {
            delta += novo.len() as isize - (*b - *a) as isize;
            continue;
        }
        if *a < m {
            let mut k = (m - a).min(novo.len());
            while !novo.is_char_boundary(k) {
                k -= 1;
            }
            return (*a as isize + delta) as usize + k;
        }
        break;
    }
    (m as isize + delta).max(0) as usize
}

#[cfg(test)]
mod testes {
    use super::*;
    use lsp_types::{CreateFile, OptionalVersionedTextDocumentIdentifier, Range, RenameFile, TextDocumentEdit};
    use std::collections::HashMap;

    fn ed(l1: u32, c1: u32, l2: u32, c2: u32, t: &str) -> TextEdit {
        TextEdit { range: Range::new(Position::new(l1, c1), Position::new(l2, c2)), new_text: t.into() }
    }

    #[test]
    fn varias_edicoes_contadas_no_texto_de_antes() {
        let t = "import x;\nfoo(a, b);\nbar();\n";
        let edicoes = [ed(1, 4, 1, 5, "alfa"), ed(0, 0, 0, 0, "import y;\n"), ed(2, 0, 2, 3, "baz"), ed(1, 7, 1, 8, "beta")];
        let r = aplicar_em_texto(t, &edicoes, &mut []).unwrap();
        assert_eq!(r, "import y;\nimport x;\nfoo(alfa, beta);\nbaz();\n");
    }

    #[test]
    fn caracteres_nao_bytes_e_fim_de_linha() {
        // a coluna conta caracteres: "ção" tem 3
        let t = "let ação = 1;\r\nação + 1\r\n";
        let r = aplicar_em_texto(t, &[ed(0, 4, 0, 8, "acao"), ed(1, 0, 1, 4, "acao"), ed(2, 0, 2, 0, "// fim\nnova\n")], &mut []).unwrap();
        // o texto inserido ganha o CRLF do arquivo
        assert_eq!(r, "let acao = 1;\r\nacao + 1\r\n// fim\r\nnova\r\n");
        // coluna além do fim da linha: o fim (antes do \r)
        let r = aplicar_em_texto("ab\r\ncd", &[ed(0, 99, 0, 99, "!")], &mut []).unwrap();
        assert_eq!(r, "ab!\r\ncd");
        // linha além da última: o fim do texto
        let r = aplicar_em_texto("ab", &[ed(5, 0, 5, 0, "\nfim")], &mut []).unwrap();
        assert_eq!(r, "ab\nfim");
    }

    #[test]
    fn insercoes_no_mesmo_lugar_ficam_na_ordem_e_sobreposicao_falha() {
        let r = aplicar_em_texto("x", &[ed(0, 0, 0, 0, "a"), ed(0, 0, 0, 0, "b")], &mut []).unwrap();
        assert_eq!(r, "abx");
        assert!(aplicar_em_texto("abcdef", &[ed(0, 0, 0, 3, "x"), ed(0, 2, 0, 4, "y")], &mut []).is_err());
    }

    #[test]
    fn o_cursor_anda_com_as_edicoes() {
        let t = "foo(x);\nfoo(y);\n";
        // cursor no "y" (byte 12) e outro no meio do primeiro "foo" (byte 1)
        let mut marcas = [12, 1];
        let r = aplicar_em_texto(t, &[ed(0, 0, 0, 0, "use a;\n"), ed(0, 0, 0, 3, "barra"), ed(1, 0, 1, 3, "barra")], &mut marcas).unwrap();
        assert_eq!(r, "use a;\nbarra(x);\nbarra(y);\n");
        assert_eq!(&r[marcas[0]..marcas[0] + 1], "y");
        // dentro do trecho trocado: fica no mesmo deslocamento dentro do texto novo
        assert_eq!(&r[marcas[1]..marcas[1] + 4], "arra");
    }

    #[test]
    #[allow(clippy::mutable_key_type)] // o `Uri` do lsp-types é a chave do `changes`
    fn operacoes_na_ordem_com_uris_do_windows() {
        let u = |s: &str| s.parse::<Uri>().unwrap();
        let (a, b) = if cfg!(windows) { ("file:///c%3A/proj/a.ts", "file:///C:/proj/b.ts") } else { ("file:///proj/a.ts", "file:///proj/b.ts") };
        let e = WorkspaceEdit {
            document_changes: Some(DocumentChanges::Operations(vec![
                DocumentChangeOperation::Op(ResourceOp::Create(CreateFile { uri: u(b), options: None, annotation_id: None })),
                DocumentChangeOperation::Edit(TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier { uri: u(b), version: None },
                    edits: vec![OneOf::Left(ed(0, 0, 0, 0, "x"))],
                }),
                DocumentChangeOperation::Op(ResourceOp::Rename(RenameFile { old_uri: u(a), new_uri: u(b), options: None, annotation_id: None })),
            ])),
            ..Default::default()
        };
        let ops = operacoes(&e).unwrap();
        let pa = if cfg!(windows) { PathBuf::from(r"C:\proj\a.ts") } else { PathBuf::from("/proj/a.ts") };
        let pb = if cfg!(windows) { PathBuf::from(r"C:\proj\b.ts") } else { PathBuf::from("/proj/b.ts") };
        assert_eq!(ops[0], Operacao::Criar { caminho: pb.clone(), sobrescrever: false, ignorar_se_existe: false });
        assert!(matches!(&ops[1], Operacao::Editar { caminho, edicoes } if *caminho == pb && edicoes.len() == 1));
        assert_eq!(ops[2], Operacao::Renomear { de: pa.clone(), para: pb.clone(), sobrescrever: false, ignorar_se_existe: false });
        assert_eq!(arquivos_tocados(&ops), 1);

        // só `changes`: em ordem de caminho
        let mut ch = HashMap::new();
        ch.insert(u(b), vec![ed(0, 0, 0, 0, "b")]);
        ch.insert(u(a), vec![ed(0, 0, 0, 0, "a")]);
        let ops = operacoes(&WorkspaceEdit { changes: Some(ch), ..Default::default() }).unwrap();
        assert!(matches!(&ops[0], Operacao::Editar { caminho, .. } if *caminho == pa));
        assert!(matches!(&ops[1], Operacao::Editar { caminho, .. } if *caminho == pb));
        assert_eq!(arquivos_tocados(&ops), 2);

        // um esquema que não é arquivo
        let mut ch = HashMap::new();
        ch.insert(u("untitled:Sem-titulo-1"), vec![ed(0, 0, 0, 0, "b")]);
        assert!(operacoes(&WorkspaceEdit { changes: Some(ch), ..Default::default() }).is_err());
    }
}
