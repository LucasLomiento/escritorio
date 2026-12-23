//! O gerente conversando com servidores de verdade: um falso (o próprio executável dos testes, rodado no modo
//! servidor), que responde fora de ordem, conta colunas em UTF-16, aplica as mudanças incrementais e cai quando
//! pedido; e o rust-analyzer, se estiver instalado.

use super::*;
use crate::mensagem::{Mensagem, CANCELADA};
use crate::posicao::{Codificacao, Texto};
use crate::quadro::{enquadrar, Leitor};
use futures_channel::mpsc::{unbounded, UnboundedReceiver};
use lsp_types::{CompletionTextEdit, HoverContents, MarkupContent};
use serde_json::{json, Value};
use std::io::{Read, Write};

/// Argumento extra (um filtro de teste que não casa com nada) que liga o modo servidor.
const MODO_SERVIDOR: &str = "MODO_SERVIDOR_FALSO_LSP";

fn pasta(nome: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("target").join("teste").join("linguagens").join(nome);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

fn esperar<T>(rx: &mut UnboundedReceiver<Evento>, segundos: u64, mut f: impl FnMut(&Evento) -> Option<T>) -> T {
    let fim = Instant::now() + Duration::from_secs(segundos);
    let mut vistos = Vec::new();
    while Instant::now() < fim {
        match rx.try_recv() {
            Ok(ev) => {
                vistos.push(format!("{ev:?}"));
                if let Some(t) = f(&ev) {
                    return t;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    panic!("o evento esperado não veio em {segundos} s; vieram: {vistos:#?}");
}

fn resposta<T>(mut rx: Recebe<T>, segundos: u64) -> Option<Result<T, String>> {
    let fim = Instant::now() + Duration::from_secs(segundos);
    while Instant::now() < fim {
        match rx.try_recv() {
            Ok(Some(r)) => return Some(r),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            // o pedido foi largado (cancelado ou o servidor caiu)
            Err(_) => return None,
        }
    }
    panic!("a resposta não veio em {segundos} s");
}

// ---------------------------------------------------------------- o servidor falso

fn utf16_ate(t: &str, byte: usize) -> Position {
    Texto::novo(t.to_string()).posicao_de_byte(byte, Codificacao::Utf16)
}

fn diagnostico_do_erro(uri: &Value, texto: &str) -> Mensagem {
    let diags: Vec<Value> = texto
        .match_indices("ERRO")
        .map(|(i, _)| json!({ "range": { "start": utf16_ate(texto, i), "end": utf16_ate(texto, i + 4) }, "severity": 1, "message": "achei um ERRO" }))
        .collect();
    Mensagem::Notificacao { metodo: "textDocument/publishDiagnostics".into(), params: json!({ "uri": uri, "diagnostics": diags }) }
}

/// O realce semântico do servidor falso: "alvo" é variável e "ERRO" é função, em UTF-16 e relativo. `modificador`
/// vai em todos (o falso marca assim as respostas por diferença).
fn tokens_falsos(texto: &str, modificador: u32) -> Vec<u32> {
    let mut achados: Vec<(usize, u32)> = texto.match_indices("alvo").map(|(i, _)| (i, 0)).chain(texto.match_indices("ERRO").map(|(i, _)| (i, 1))).collect();
    achados.sort();
    let (mut linha, mut coluna) = (0, 0);
    let mut out = Vec::new();
    for (i, tipo) in achados {
        let p = utf16_ate(texto, i);
        let dl = p.line - linha;
        let dc = if dl == 0 { p.character - coluna } else { p.character };
        out.extend([dl, dc, 4, tipo, modificador]);
        (linha, coluna) = (p.line, p.character);
    }
    out
}

/// Roda só quando o executável é aberto como servidor (ver `MODO_SERVIDOR`).
#[test]
fn servidor_falso() {
    if !std::env::args().any(|a| a == MODO_SERVIDOR) {
        return;
    }
    let mut saida = std::io::stdout();
    let mut mandar = |m: Mensagem| {
        let _ = saida.write_all(&enquadrar(&m.para_json()));
        let _ = saida.flush();
    };
    let mut leitor = Leitor::default();
    let mut texto = String::new();
    let mut uri = Value::Null;
    // o hover espera a próxima requisição (para a resposta chegar fora de ordem); o completar espera o seguinte
    let mut hover_guardado: Option<(Value, Value)> = None;
    let mut completar_guardado: Option<Value> = None;
    let mut segurar_completar = true;
    // o executeCommand "aplicar" espera a resposta do applyEdit que ele manda
    let mut comando_pendente: Option<Value> = None;
    // o realce semântico: a última resposta (para a diferença) e o número dela
    let mut sem_ultima: Vec<u32> = Vec::new();
    let mut sem_id = 0u32;
    let faixa_do_alvo = |texto: &str| {
        let i = texto.find("alvo").unwrap_or(0);
        json!({ "start": utf16_ate(texto, i), "end": utf16_ate(texto, i + 4) })
    };
    let mut buf = [0u8; 4096];
    let mut entrada = std::io::stdin();
    loop {
        let n = entrada.read(&mut buf).unwrap_or(0);
        if n == 0 {
            std::process::exit(0);
        }
        leitor.empurrar(&buf[..n]);
        while let Ok(Some(corpo)) = leitor.proxima() {
            let Some(m) = Mensagem::ler(&corpo) else { continue };
            match m {
                Mensagem::Requisicao { id, metodo, params } => match metodo.as_str() {
                    "initialize" => mandar(Mensagem::Resposta {
                        id,
                        resultado: Ok(json!({ "capabilities": {
                            "positionEncoding": "utf-16",
                            "textDocumentSync": { "openClose": true, "change": 2 },
                            "completionProvider": { "triggerCharacters": ["."], "resolveProvider": true },
                            "hoverProvider": true,
                            "definitionProvider": true,
                            "renameProvider": { "prepareProvider": true },
                            "documentFormattingProvider": true,
                            "documentSymbolProvider": true,
                            "signatureHelpProvider": { "triggerCharacters": ["("], "retriggerCharacters": [","] },
                            "executeCommandProvider": { "commands": ["aplicar"] },
                            "semanticTokensProvider": {
                                "legend": { "tokenTypes": ["variable", "function"], "tokenModifiers": ["readonly"] },
                                "full": { "delta": true }
                            }
                        }})),
                    }),
                    "textDocument/hover" => hover_guardado = Some((id, params["position"].clone())),
                    "textDocument/definition" => {
                        mandar(Mensagem::Resposta { id, resultado: Ok(json!({ "uri": uri, "range": { "start": params["position"], "end": params["position"] } })) });
                        if let Some((id, pos)) = hover_guardado.take() {
                            mandar(Mensagem::Resposta { id, resultado: Ok(json!({ "contents": { "kind": "markdown", "value": format!("hover {}:{}", pos["line"], pos["character"]) } })) });
                        }
                    }
                    "textDocument/completion" => {
                        // o primeiro fica esperando (até o cliente cancelar); os outros respondem na hora
                        if segurar_completar {
                            segurar_completar = false;
                            completar_guardado = Some(id);
                        } else {
                            let resp = json!([{ "label": "item", "textEdit": { "range": { "start": params["position"], "end": params["position"] }, "newText": "item" } }]);
                            mandar(Mensagem::Resposta { id, resultado: Ok(resp) });
                        }
                    }
                    "workspace/executeCommand" => {
                        // troca o "alvo" por "FEITO" pelo applyEdit (coluna em UTF-16)
                        comando_pendente = Some(id);
                        let edit = json!({ "changes": { uri.as_str().unwrap_or(""): [{ "range": faixa_do_alvo(&texto), "newText": "FEITO" }] } });
                        mandar(Mensagem::Requisicao { id: json!("srv-1"), metodo: "workspace/applyEdit".into(), params: json!({ "label": "aplicar", "edit": edit }) });
                    }
                    "textDocument/prepareRename" => mandar(Mensagem::Resposta { id, resultado: Ok(json!({ "range": faixa_do_alvo(&texto), "placeholder": "alvo" })) }),
                    "textDocument/rename" => {
                        let edit = json!({ "documentChanges": [{ "textDocument": { "uri": uri, "version": null }, "edits": [{ "range": faixa_do_alvo(&texto), "newText": params["newName"] }] }] });
                        mandar(Mensagem::Resposta { id, resultado: Ok(edit) });
                    }
                    "textDocument/formatting" => {
                        // troca "alvo" por "ALVO" e diz o recuo pedido no fim (coluna em UTF-16)
                        let fim = utf16_ate(&texto, texto.len());
                        let nota = format!("// {} {}", params["options"]["tabSize"], params["options"]["insertSpaces"]);
                        let resp = json!([
                            { "range": faixa_do_alvo(&texto), "newText": "ALVO" },
                            { "range": { "start": fim, "end": fim }, "newText": nota }
                        ]);
                        mandar(Mensagem::Resposta { id, resultado: Ok(resp) });
                    }
                    "textDocument/documentSymbol" => {
                        // "alvo" é uma função com uma variável "x" dentro (a faixa dela vai até o fim)
                        let fim = utf16_ate(&texto, texto.len());
                        let resp = json!([{
                            "name": "alvo", "kind": 12, "detail": "fn()",
                            "range": { "start": { "line": 0, "character": 0 }, "end": fim },
                            "selectionRange": faixa_do_alvo(&texto),
                            "children": [{ "name": "x", "kind": 13, "range": faixa_do_alvo(&texto), "selectionRange": faixa_do_alvo(&texto) }]
                        }]);
                        mandar(Mensagem::Resposta { id, resultado: Ok(resp) });
                    }
                    "textDocument/signatureHelp" => {
                        // o segundo parâmetro marcado por posição em UTF-16 (depois de um emoji)
                        let resp = json!({ "signatures": [{ "label": "f(😀: i32, b: i32)", "parameters": [{ "label": [2, 9] }, { "label": [11, 17] }] }], "activeSignature": 0, "activeParameter": 1 });
                        mandar(Mensagem::Resposta { id, resultado: Ok(resp) });
                    }
                    "completionItem/resolve" => {
                        let mut item = params.clone();
                        item["additionalTextEdits"] = json!([{ "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } }, "newText": "import x;
" }]);
                        mandar(Mensagem::Resposta { id, resultado: Ok(item) });
                    }
                    "textDocument/semanticTokens/full" => {
                        sem_ultima = tokens_falsos(&texto, 0);
                        sem_id += 1;
                        mandar(Mensagem::Resposta { id, resultado: Ok(json!({ "resultId": sem_id.to_string(), "data": sem_ultima })) });
                    }
                    "textDocument/semanticTokens/full/delta" => {
                        if params["previousResultId"].as_str() != Some(sem_id.to_string().as_str()) {
                            mandar(Mensagem::Resposta { id, resultado: Err(crate::mensagem::ErroResposta { codigo: -32602, mensagem: "resultId desconhecido".into() }) });
                        } else {
                            // só o trecho que mudou (o começo e o fim iguais ficam)
                            let novo = tokens_falsos(&texto, 1);
                            let ini = sem_ultima.iter().zip(&novo).take_while(|(a, b)| a == b).count();
                            let fim = sem_ultima[ini..].iter().rev().zip(novo[ini..].iter().rev()).take_while(|(a, b)| a == b).count();
                            let edit = json!({ "start": ini, "deleteCount": sem_ultima.len() - ini - fim, "data": novo[ini..novo.len() - fim] });
                            sem_ultima = novo;
                            sem_id += 1;
                            mandar(Mensagem::Resposta { id, resultado: Ok(json!({ "resultId": sem_id.to_string(), "edits": [edit] })) });
                        }
                    }
                    "shutdown" => mandar(Mensagem::Resposta { id, resultado: Ok(Value::Null) }),
                    _ => mandar(Mensagem::Resposta { id, resultado: Err(crate::mensagem::ErroResposta { codigo: -32601, mensagem: metodo }) }),
                },
                Mensagem::Notificacao { metodo, params } => match metodo.as_str() {
                    "textDocument/didOpen" => {
                        uri = params["textDocument"]["uri"].clone();
                        texto = params["textDocument"]["text"].as_str().unwrap_or("").to_string();
                        mandar(diagnostico_do_erro(&uri, &texto));
                    }
                    "textDocument/didChange" => {
                        for m in params["contentChanges"].as_array().cloned().unwrap_or_default() {
                            let novo = m["text"].as_str().unwrap_or("");
                            match serde_json::from_value::<Range>(m["range"].clone()) {
                                Ok(r) => {
                                    let t = Texto::novo(texto.clone());
                                    let (i, f) = (t.byte_de(r.start, Codificacao::Utf16), t.byte_de(r.end, Codificacao::Utf16));
                                    texto = format!("{}{}{}", &texto[..i], novo, &texto[f..]);
                                }
                                Err(_) => texto = novo.to_string(),
                            }
                        }
                        if texto.contains("CAIA") {
                            std::process::exit(3);
                        }
                        if texto.contains("REFRESH") {
                            mandar(Mensagem::Requisicao { id: json!("srv-2"), metodo: "workspace/semanticTokens/refresh".into(), params: Value::Null });
                        }
                        mandar(diagnostico_do_erro(&uri, &texto));
                    }
                    "$/cancelRequest" => {
                        // responde a cancelada como manda o protocolo (o cliente ignora)
                        if completar_guardado.as_ref() == Some(&params["id"]) {
                            let id = completar_guardado.take().unwrap();
                            mandar(Mensagem::Resposta { id, resultado: Err(crate::mensagem::ErroResposta { codigo: CANCELADA, mensagem: "cancelada".into() }) });
                        }
                    }
                    "exit" => std::process::exit(0),
                    _ => {}
                },
                Mensagem::Resposta { id, resultado } => {
                    if id == json!("srv-1") {
                        let aplicada = resultado.as_ref().ok().and_then(|r| r["applied"].as_bool()).unwrap_or(false);
                        if let Some(id) = comando_pendente.take() {
                            let resultado = if aplicada { Ok(Value::Null) } else { Err(crate::mensagem::ErroResposta { codigo: -32603, mensagem: "não aplicou".into() }) };
                            mandar(Mensagem::Resposta { id, resultado });
                        }
                    }
                }
            }
        }
    }
}

fn definicao_falsa() -> Definicao {
    let exe = std::env::current_exe().unwrap().to_string_lossy().to_string();
    Definicao {
        nome: "falso".into(),
        extensoes: [("falso".to_string(), "falso".to_string())].into_iter().collect(),
        comandos: vec![vec![exe, "--exact".into(), "testes::servidor_falso".into(), "--nocapture".into(), "--test-threads=1".into(), MODO_SERVIDOR.into()]],
        marcadores: vec![],
        raiz_mais_alta: false,
        opcoes: None,
    }
}

fn coluna_do_erro(t: &str) -> u32 {
    t[..t.find("ERRO").unwrap()].chars().count() as u32
}

#[test]
fn conversa_completa_com_servidor_falso() {
    let dir = pasta("falso");
    let arq = dir.join("a.falso");
    let (tx, mut rx) = unbounded();
    let g = Gerente::novo(vec![definicao_falsa()], tx);
    let t1 = "let x = 'é😀😀'; ERRO\n".to_string();
    let doc = g.abrir(&arq, &dir, t1.clone()).expect("a extensão tem servidor");
    assert_eq!(doc.chave.raiz, uri::normalizar(&dir));
    esperar(&mut rx, 20, |e| matches!(e, Evento::Estado { estado: Estado::Pronto, .. }).then_some(()));
    // o diagnóstico vem em UTF-16 e chega aqui contando caracteres
    let d = esperar(&mut rx, 10, |e| match e {
        Evento::Diagnosticos { diagnosticos, .. } if !diagnosticos.is_empty() => Some(diagnosticos.clone()),
        _ => None,
    });
    assert_eq!(d[0].range.start, Position::new(0, coluna_do_erro(&t1)));
    assert_eq!(d[0].range.end, Position::new(0, coluna_do_erro(&t1) + 4));
    assert!(doc.capacidades().gatilhos.contains(&".".to_string()));

    // mudança no meio (incremental): o servidor refaz o texto dele e acha o ERRO no lugar novo
    let t2 = "let x = 'é😀😀';\n// 😀 ação ERRO\n".to_string();
    doc.mudar(t2.clone());
    let d = esperar(&mut rx, 10, |e| match e {
        Evento::Diagnosticos { diagnosticos, .. } if diagnosticos.first().is_some_and(|x| x.range.start.line == 1) => Some(diagnosticos.clone()),
        _ => None,
    });
    let linha2 = t2.lines().nth(1).unwrap();
    assert_eq!(d[0].range.start, Position::new(1, coluna_do_erro(linha2)));

    // hover e definição: as respostas chegam fora de ordem e cada uma vai para quem pediu
    let pos = Position::new(1, 5);
    let h = doc.hover(pos);
    let def = doc.definicao(pos);
    let def = resposta(def, 10).unwrap().unwrap();
    let h = resposta(h, 10).unwrap().unwrap().unwrap();
    // a coluna 5 (em caracteres) da linha 2 é a 6 em UTF-16 (o 😀 conta dois) e volta como 5
    assert!(matches!(h.contents, HoverContents::Markup(MarkupContent { ref value, .. }) if value == "hover 1:6"), "{:?}", h.contents);
    assert_eq!(def[0].target_selection_range.start, pos);

    // dois autocompletar seguidos: o primeiro é cancelado (e largado), o segundo responde
    let c1 = doc.completar(Position::new(0, 3), None);
    let c2 = doc.completar(Position::new(0, 4), Some(".".into()));
    assert!(resposta(c2, 10).unwrap().is_ok_and(|r| match r {
        CompletionResponse::Array(v) => v.len() == 1 && matches!(&v[0].text_edit, Some(CompletionTextEdit::Edit(e)) if e.range.start == Position::new(0, 4)),
        _ => false,
    }));
    assert!(resposta(c1, 1).is_none(), "o primeiro autocompletar devia ter sido largado");

    // o servidor cai: volta sozinho e recebe o documento de novo
    doc.mudar(format!("{t2}CAIA ERRO\n"));
    esperar(&mut rx, 20, |e| matches!(e, Evento::Estado { estado: Estado::Iniciando, .. }).then_some(()));
    esperar(&mut rx, 20, |e| matches!(e, Evento::Estado { estado: Estado::Pronto, .. }).then_some(()));
    let d = esperar(&mut rx, 10, |e| match e {
        Evento::Diagnosticos { diagnosticos, .. } if diagnosticos.len() == 2 => Some(diagnosticos.clone()),
        _ => None,
    });
    assert_eq!(d[1].range.start, Position::new(2, 5));

    // fechar o documento limpa os diagnósticos; fechar tudo encerra o servidor
    drop(doc);
    esperar(&mut rx, 10, |e| matches!(e, Evento::Diagnosticos { diagnosticos, .. } if diagnosticos.is_empty()).then_some(()));
    g.encerrar_todos(Duration::from_secs(5));
    esperar(&mut rx, 5, |e| matches!(e, Evento::Estado { estado: Estado::Parado, .. }).then_some(()));
}

#[test]
fn edicoes_e_renomear_com_servidor_falso() {
    let dir = pasta("falso-edicoes");
    let arq = dir.join("a.falso");
    let (tx, mut rx) = unbounded();
    let g = Gerente::novo(vec![definicao_falsa()], tx);
    let t = "let x = '😀😀'; alvo
";
    let doc = g.abrir(&arq, &dir, t.into()).unwrap();
    esperar(&mut rx, 20, |e| matches!(e, Evento::Estado { estado: Estado::Pronto, .. }).then_some(()));
    let caps = doc.capacidades();
    assert!(caps.renomear && caps.preparar_renomear && caps.resolver);
    assert_eq!(caps.comandos, vec!["aplicar".to_string()]);
    // "alvo" fica na coluna 15 em caracteres (17 em UTF-16)
    let col = t[..t.find("alvo").unwrap()].chars().count() as u32;
    let faixa = Range::new(Position::new(0, col), Position::new(0, col + 4));

    // o comando faz o servidor pedir um applyEdit: chega aqui em caracteres; a resposta destrava o comando
    let comando = lsp_types::Command { title: "aplicar".into(), command: "aplicar".into(), arguments: None };
    let exec = doc.executar(comando.clone());
    let (edicao, r) = esperar(&mut rx, 10, |e| match e {
        Evento::AplicarEdicao { edicao, resposta, rotulo, .. } if rotulo.as_deref() == Some("aplicar") => Some((edicao.clone(), resposta.clone())),
        _ => None,
    });
    let ops = edicao::operacoes(&edicao).unwrap();
    let edicao::Operacao::Editar { caminho, edicoes } = &ops[0] else { panic!("{ops:?}") };
    assert_eq!(caminho, doc.caminho());
    assert_eq!(edicoes[0].range, faixa);
    assert_eq!(edicao::aplicar_em_texto(t, edicoes, &mut []).unwrap(), "let x = '😀😀'; FEITO
");
    r.responder(true, None);
    assert!(resposta(exec, 10).unwrap().is_ok());
    // soltar sem responder conta como não aplicada (o servidor falso então falha o comando)
    let exec = doc.executar(comando);
    esperar(&mut rx, 10, |e| matches!(e, Evento::AplicarEdicao { .. }).then_some(()));
    assert!(resposta(exec, 10).unwrap().is_err());

    // renomear: o prepare dá a faixa e o nome; o rename volta como documentChanges, em caracteres
    let p = resposta(doc.preparar_renomear(Position::new(0, col + 1)), 10).unwrap().unwrap();
    assert_eq!(p, Renomeavel::Sim { faixa: Some(faixa), nome: Some("alvo".into()) });
    let e = resposta(doc.renomear(Position::new(0, col + 1), "novo".into()), 10).unwrap().unwrap().unwrap();
    let ops = edicao::operacoes(&e).unwrap();
    let edicao::Operacao::Editar { edicoes, .. } = &ops[0] else { panic!("{ops:?}") };
    assert_eq!(edicao::aplicar_em_texto(t, edicoes, &mut []).unwrap(), "let x = '😀😀'; novo
");

    // resolver um item do autocompletar traz o import
    let it = resposta(doc.resolver(CompletionItem { label: "item".into(), ..Default::default() }), 10).unwrap().unwrap();
    assert_eq!(it.additional_text_edits.unwrap()[0].new_text, "import x;
");

    // formatar: as edições em caracteres, com as opções de recuo pedidas
    assert!(caps.formatar && caps.simbolos && caps.assinatura);
    assert_eq!(caps.gatilhos_assinatura, vec!["(".to_string(), ",".to_string()]);
    let opcoes = lsp_types::FormattingOptions { tab_size: 2, insert_spaces: true, ..Default::default() };
    let edicoes = resposta(doc.formatar(opcoes), 10).unwrap().unwrap();
    assert_eq!(edicao::aplicar_em_texto(t, &edicoes, &mut []).unwrap(), format!("{}// 2 true", t.replace("alvo", "ALVO")));
    // os símbolos: em árvore, com as faixas em caracteres
    let s = resposta(doc.simbolos(), 10).unwrap().unwrap();
    assert_eq!((s[0].name.as_str(), s[0].selection_range), ("alvo", faixa));
    assert_eq!(s[0].children.as_ref().unwrap()[0].range, faixa);
    // a assinatura: as posições do parâmetro no rótulo passam a contar caracteres
    let a = resposta(doc.assinatura(Position::new(0, 2), Some("(".into())), 10).unwrap().unwrap().unwrap();
    let p = a.signatures[0].parameters.as_ref().unwrap();
    assert_eq!(p[0].label, lsp_types::ParameterLabel::LabelOffsets([2, 8]));
    assert_eq!(p[1].label, lsp_types::ParameterLabel::LabelOffsets([10, 16]));

    // arquivos mudados no disco vão ao servidor do projeto (e não travam nada)
    g.avisar_arquivos(&[(uri::normalizar(&dir.join("b.falso")), MudancaArquivo::Criado)]);
    drop(doc);
    g.encerrar_todos(Duration::from_secs(5));
}

#[test]
fn realce_semantico_com_servidor_falso() {
    let dir = pasta("falso-semantico");
    let arq = dir.join("a.falso");
    let (tx, mut rx) = unbounded();
    let g = Gerente::novo(vec![definicao_falsa()], tx);
    let t1 = "let x = 'é😀'; alvo\nERRO alvo\n";
    let doc = g.abrir(&arq, &dir, t1.into()).unwrap();
    // pedido antes de o servidor ficar pronto: espera e é atendido
    let r = doc.semantico();
    esperar(&mut rx, 20, |e| matches!(e, Evento::Estado { estado: Estado::Pronto, .. }).then_some(()));
    let leg = doc.capacidades().semantico.expect("o falso anuncia o realce semântico");
    assert!(leg.inteiro && leg.delta);
    let s = resposta(r, 10).unwrap().unwrap().unwrap();
    assert_eq!(s.linguagem, "falso");
    let ver = |t: &str, s: &semantico::Semanticos| -> Vec<(String, String, u32)> {
        s.tokens.iter().map(|k| (t[k.inicio..k.fim].to_string(), s.legenda.tipo(k).unwrap().to_string(), k.modificadores)).collect()
    };
    let esperado = |v: &[(&str, &str)], m: u32| -> Vec<(String, String, u32)> { v.iter().map(|(a, b)| (a.to_string(), b.to_string(), m)).collect() };
    assert_eq!(ver(t1, &s), esperado(&[("alvo", "variable"), ("ERRO", "function"), ("alvo", "variable")], 0));

    // depois de mudar: vem por diferença (o falso marca com o modificador) e aplicado sobre a anterior
    let t2 = "let x = 'é😀'; alvo\n// 😀😀 alvo\nERRO alvo\n";
    doc.mudar(t2.into());
    let s = resposta(doc.semantico(), 10).unwrap().unwrap().unwrap();
    assert_eq!(ver(t2, &s), esperado(&[("alvo", "variable"), ("alvo", "variable"), ("ERRO", "function"), ("alvo", "variable")], 1));
    assert_eq!(s.legenda.modificadores_de(1), vec!["readonly"]);

    // dois pedidos seguidos: o primeiro é largado
    let a = doc.semantico();
    let b = doc.semantico();
    assert!(resposta(b, 10).unwrap().is_ok());
    assert!(resposta(a, 1).is_none(), "o primeiro pedido devia ter sido largado");

    // o servidor pede para atualizar
    doc.mudar(format!("{t2}REFRESH\n"));
    let chave = esperar(&mut rx, 10, |e| match e {
        Evento::SemanticoMudou { chave } => Some(chave.clone()),
        _ => None,
    });
    assert_eq!(chave, doc.chave);
    drop(doc);
    g.encerrar_todos(Duration::from_secs(5));
}

#[test]
fn servidor_ausente_fica_indisponivel() {
    let dir = pasta("ausente");
    let (tx, mut rx) = unbounded();
    let mut def = definicao_falsa();
    def.nome = "nao-existe".into();
    def.comandos = vec![vec!["programa-que-nao-existe-de-jeito-nenhum".into()]];
    let g = Gerente::novo(vec![def], tx);
    let doc = g.abrir(&dir.join("x.falso"), &dir, "oi".into()).unwrap();
    let msg = esperar(&mut rx, 10, |e| match e {
        Evento::Estado { estado: Estado::Indisponivel(m), .. } => Some(m.clone()),
        _ => None,
    });
    assert_eq!(msg, "programa-que-nao-existe-de-jeito-nenhum não encontrado");
    // pedidos não ficam pendurados
    assert!(resposta(doc.hover(Position::new(0, 0)), 5).is_none());
    assert!(g.abrir(&dir.join("x.md"), &dir, String::new()).is_none());
}

/// O rust-analyzer de verdade num projetinho com um erro de tipo. Precisa dele instalado (`rustup component add
/// rust-analyzer`): sem ele, o teste diz e passa.
#[test]
#[ignore = "precisa do rust-analyzer instalado e leva alguns segundos; rode com --ignored"]
fn rust_analyzer_de_verdade() {
    let defs = servidores::conhecidos();
    let ra = defs.iter().find(|d| d.nome == "rust-analyzer").unwrap();
    if servidores::localizar(&ra.comandos[0]).is_none() {
        eprintln!("rust-analyzer não encontrado: instale com `rustup component add rust-analyzer` para rodar este teste");
        return;
    }
    let dir = pasta("rust-analyzer");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"teste_lsp\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
    let fonte = "fn dobro(x: i32) -> i32 {\n    x * 2\n}\n\nfn main() {\n    let s: String = dobro(2);\n    println!(\"{s}\");\n}\n";
    let arq = dir.join("src").join("main.rs");
    std::fs::write(&arq, fonte).unwrap();
    let (tx, mut rx) = unbounded();
    let g = Gerente::novo(defs, tx);
    let doc = g.abrir(&arq, &dir, fonte.into()).unwrap();
    assert_eq!(doc.chave.raiz, uri::normalizar(&dir));
    // o erro de tipo (E0308) na linha 6: vem dos diagnósticos nativos do rust-analyzer ou do cargo check
    let d = esperar(&mut rx, 180, |e| match e {
        Evento::Diagnosticos { diagnosticos, .. } => diagnosticos.iter().find(|x| x.range.start.line == 5 && x.severity == Some(lsp_types::DiagnosticSeverity::ERROR)).cloned(),
        _ => None,
    });
    eprintln!("diagnóstico: {:?} {}", d.range, d.message);
    // a definição de `dobro` (linha 6, coluna 20) é a linha 1
    let mut alvo = None;
    for _ in 0..30 {
        if let Some(Ok(v)) = resposta(doc.definicao(Position::new(5, 21)), 60)
            && let Some(l) = v.first()
        {
            alvo = Some(l.target_selection_range.start);
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(alvo, Some(Position::new(0, 3)));
    let h = resposta(doc.hover(Position::new(5, 21)), 60).unwrap().unwrap();
    assert!(h.is_some());
    // o realce semântico: `dobro` é função, `x` é parâmetro, `println` é macro; depois de mudar, vem por diferença
    assert!(doc.capacidades().semantico.is_some_and(|l| l.delta));
    let nomes = |s: &semantico::Semanticos, t: &str| -> Vec<(String, String)> {
        s.tokens.iter().map(|k| (t[k.inicio..k.fim].to_string(), s.legenda.tipo(k).unwrap_or("?").to_string())).collect()
    };
    let s = resposta(doc.semantico(), 60).unwrap().unwrap().unwrap();
    let v = nomes(&s, fonte);
    eprintln!("tokens: {v:?}");
    for (txt, tipo) in [("dobro", "function"), ("x", "parameter"), ("println", "macro"), ("i32", "builtinType")] {
        assert!(v.iter().any(|(a, b)| a == txt && b == tipo), "{txt} como {tipo}: {v:?}");
    }
    let novo = fonte.replace("let s", "let mut ç😀");
    let novo = novo.replace("{s}", "{ç😀}");
    doc.mudar(novo.clone());
    let s = resposta(doc.semantico(), 60).unwrap().unwrap().unwrap();
    let v = nomes(&s, &novo);
    assert!(v.iter().any(|(a, b)| a == "ç😀" && b == "variable"), "{v:?}");
    drop(doc);
    g.encerrar_todos(Duration::from_secs(5));
}
