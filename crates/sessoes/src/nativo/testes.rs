//! Leitor da sessão nativa com mensagens no formato real do Claude Code 2.1.332 (dados sintéticos; port de
//! `nativo/protocolo.test.ts`): início, comandos e modelos, resposta ao vivo, fases, fila (mandada parada, no meio do
//! turno, comando local), pedidos de permissão e a resposta a eles, e o diário do guardião remontando tudo.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use nucleo::tipos::{AoVivo, NativoComando};
use serde_json::{Value, json};

use super::diario::Diario;
use super::protocolo::*;
use crate::permissoes::Resposta;

const SID: &str = "98ab9b6c-886a-40f0-bbd5-bd3070ee1fca";

fn j(v: Value) -> String {
    v.to_string()
}

fn init() -> String {
    j(json!({"type": "system", "subtype": "init", "session_id": SID, "model": "claude-haiku-5-5", "permissionMode": "default", "slash_commands": ["compact", "context", "doctor"], "terminal_slash_commands": ["doctor"]}))
}

fn inicio() -> String {
    j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": ID_INICIO, "response": {
        "commands": [{"name": "compact", "description": "Compacta a conversa", "argumentHint": "<instruções>"}, {"name": "review", "description": "Revisa"}],
        "models": [{"value": "default", "displayName": "Default (recommended)", "description": "Opus"}, {"value": "haiku", "displayName": "Haiku"}],
        "current_permission_mode": "acceptEdits"}}}))
}

fn requesting() -> String {
    j(json!({"type": "system", "subtype": "status", "status": "requesting", "session_id": SID}))
}

fn se(event: Value) -> String {
    j(json!({"type": "stream_event", "event": event, "session_id": SID}))
}

fn assistant(uuid: &str, content: Value, id: &str) -> String {
    j(json!({"type": "assistant", "uuid": uuid, "session_id": SID, "parent_tool_use_id": null, "message": {"id": id, "model": "claude-haiku-5-5", "role": "assistant", "content": content}}))
}

fn replay(text: &str) -> String {
    j(json!({"type": "user", "isReplay": true, "session_id": SID, "parent_tool_use_id": null, "timestamp": "2026-11-26T20:01:08.689Z", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}))
}

fn tool_result(id: &str) -> String {
    j(json!({"type": "user", "session_id": SID, "parent_tool_use_id": null, "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]}}))
}

fn result(extra: Value) -> String {
    let mut r = json!({
        "type": "result", "subtype": "success", "is_error": false, "session_id": SID,
        "usage": {"input_tokens": 6, "cache_read_input_tokens": 70000, "cache_creation_input_tokens": 17000, "iterations": [{"input_tokens": 2, "cache_read_input_tokens": 30392, "cache_creation_input_tokens": 264}]},
        "modelUsage": {"claude-haiku-5-5": {"contextWindow": 1000000}}
    });
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    j(r)
}

fn can_use(id: &str, tool: &str, input: Value, extra: Value) -> String {
    let mut req = json!({"subtype": "can_use_tool", "tool_name": tool, "input": input, "tool_use_id": format!("toolu_{id}")});
    for (k, v) in extra.as_object().unwrap() {
        req[k] = v.clone();
    }
    j(json!({"type": "control_request", "request_id": id, "request": req}))
}

fn leitor() -> Leitor {
    let t = Arc::new(AtomicI64::new(1_000));
    Leitor::novo(Box::new(move || t.fetch_add(10, Ordering::SeqCst) + 10))
}

#[test]
fn argumentos_do_modo_estruturado() {
    let nada = crate::memoria::AjustesDaConversa::default();
    let a = args_nativos(None, false, None, &nada, false);
    for x in ["-p", "--input-format", "stream-json", "--permission-prompt-tool", "stdio", "--include-partial-messages", "--replay-user-messages"] {
        assert!(a.iter().any(|y| y == x), "{x}");
    }
    let b = args_nativos(Some(SID), true, Some("x"), &nada, false);
    assert_eq!(&b[b.len() - 5..], ["--resume", SID, "--fork-session", "-n", "x"]);
    assert!(!args_nativos(Some(SID), false, None, &nada, false).iter().any(|x| x == "--fork-session"));
    assert!(!a.iter().any(|x| x == "--permission-mode" || x == "--model" || x == "--effort"));
    // a conversa volta com o modo, o modelo e o esforço que tinha (o Remote Control vai pelo pedido remote_control)
    let lembrado = crate::memoria::AjustesDaConversa { modo: Some("auto".into()), remoto: Some(true), modelo: Some("sonnet".into()), esforco: Some("low".into()), em: 1, pastas: None };
    let c = args_nativos(Some(SID), false, None, &lembrado, false);
    assert_eq!(&c[c.len() - 8..], ["--resume", SID, "--permission-mode", "auto", "--model", "sonnet", "--effort", "low"]);
    assert!(!c.iter().any(|x| x.starts_with("--remote-control")));
    // as sugestões de próximo pedido: só com a preferência ligada, no fim
    assert!(!a.iter().chain(&b).chain(&c).any(|x| x == "--prompt-suggestions"));
    let d = args_nativos(Some(SID), false, None, &lembrado, true);
    assert_eq!(d.last().map(String::as_str), Some("--prompt-suggestions"));
    assert_eq!(&d[..d.len() - 1], &c[..]);
    assert_eq!(args_nativos(None, false, None, &nada, true).iter().filter(|x| *x == "--prompt-suggestions").count(), 1);
}

#[test]
fn sugestao_de_proximo_pedido_nao_abre_nem_fecha_turno() {
    let mut l = leitor();
    l.linha(&init());
    // sem sugestão no começo
    assert_eq!(l.estado().sugestao, None);
    // chega depois do fim do turno, aparada; não vira efeito (nem fim de turno), não mexe em ocupado nem na fila
    let e = l.linha(&j(json!({"type": "prompt_suggestion", "suggestion": "  rode os testes 
", "session_id": SID, "uuid": "u-1"})));
    assert!(e.is_empty());
    let est = l.estado();
    assert_eq!(est.sugestao.as_deref(), Some("rode os testes"));
    assert!(!est.ocupado && est.desde.is_none() && est.fila.is_empty() && est.ao_vivo.is_none());
    // vazia, só espaços, sem texto, com outro tipo ou JSON quebrado: ignoradas (a de antes fica)
    for ruim in [
        j(json!({"type": "prompt_suggestion", "suggestion": ""})),
        j(json!({"type": "prompt_suggestion", "suggestion": "   
 "})),
        j(json!({"type": "prompt_suggestion"})),
        j(json!({"type": "prompt_suggestion", "suggestion": 42})),
        j(json!({"type": "prompt_suggestion", "suggestion": null})),
        "{\"type\": \"prompt_suggestion\", \"suggestion\": ".to_string(),
    ] {
        assert!(l.linha(&ruim).is_empty(), "{ruim}");
        assert_eq!(l.estado().sugestao.as_deref(), Some("rode os testes"), "{ruim}");
        assert!(!l.estado().ocupado);
    }
    // uma nova troca a de antes; muito comprida, cortada
    l.linha(&j(json!({"type": "prompt_suggestion", "suggestion": "x".repeat(SUGESTAO_MAX + 50)})));
    assert_eq!(l.estado().sugestao.map(|s| s.len()), Some(SUGESTAO_MAX));
}

#[test]
fn sugestao_sai_ao_mandar_ao_comecar_turno_e_ao_sair() {
    let sugerir = |l: &mut Leitor| {
        l.linha(&j(json!({"type": "prompt_suggestion", "suggestion": "faça o commit"})));
        assert!(l.estado().sugestao.is_some());
    };
    // mandar uma mensagem (a sugestão aceita ou outra)
    let mut l = leitor();
    l.linha(&init());
    sugerir(&mut l);
    l.enviada("faça o commit", 0);
    assert_eq!(l.estado().sugestao, None);
    // um turno começando sem mensagem daqui (outro cliente, o Remote Control)
    l.linha(&j(json!({"type": "result", "subtype": "success", "session_id": SID})));
    sugerir(&mut l);
    l.linha(&se(json!({"type": "message_start", "message": {"id": "msg_9"}})));
    assert_eq!(l.estado().sugestao, None);
    // mandada com ele trabalhando (fica na fila dele): também sai
    sugerir(&mut l);
    l.enviada("e mais isto", 0);
    assert_eq!(l.estado().sugestao, None);
    // com "e mais isto" ainda na fila dele, o fim do turno já começa o próximo: a sugestão sai
    sugerir(&mut l);
    let e = l.linha(&j(json!({"type": "result", "subtype": "success", "session_id": SID})));
    assert_eq!(e, vec![Efeito::FimDoTurno]);
    assert!(l.estado().ocupado);
    assert_eq!(l.estado().sugestao, None);
    // sem nada na fila, a que chegou antes do `result` fica para depois dele
    l.linha(&replay("e mais isto"));
    sugerir(&mut l);
    l.linha(&j(json!({"type": "result", "subtype": "success", "session_id": SID})));
    assert!(!l.estado().ocupado);
    assert_eq!(l.estado().sugestao.as_deref(), Some("faça o commit"));
    // o processo saiu
    let mut l = leitor();
    l.linha(&init());
    sugerir(&mut l);
    l.saiu(0);
    assert_eq!(l.estado().sugestao, None);
}

#[test]
fn mensagem_do_usuario_com_imagens_antes_do_texto() {
    let m = mensagem_do_usuario("olha", &[Imagem { media_type: "image/png".into(), data: "AAAA".into() }]);
    let tipos: Vec<&str> = m["message"]["content"].as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap()).collect();
    assert_eq!(tipos, ["image", "text"]);
    assert_eq!(mensagem_do_usuario("/context", &[])["message"]["content"], json!([{"type": "text", "text": "/context"}]));
    assert_eq!(m["type"], "user");
    assert_eq!(m["parent_tool_use_id"], Value::Null);
}

#[test]
fn inicio_sessao_modelo_comandos_e_initialize() {
    let mut l = leitor();
    l.linha(&init());
    assert_eq!(l.session_id.as_deref(), Some(SID));
    let e = l.estado();
    assert!(!e.ocupado);
    assert_eq!(e.modo, "default");
    assert_eq!(e.modelo.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(l.comandos.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["compact", "context"]);
    l.linha(&inicio());
    assert_eq!(
        l.comandos,
        vec![
            NativoComando { name: "compact".into(), description: "Compacta a conversa".into(), argument_hint: Some("<instruções>".into()), aliases: Vec::new() },
            NativoComando { name: "review".into(), description: "Revisa".into(), argument_hint: None, aliases: Vec::new() },
        ]
    );
    assert_eq!(l.modelos.iter().map(|m| m.value.as_str()).collect::<Vec<_>>(), ["default", "haiku"]);
    assert_eq!(l.modelos[0].description.as_deref(), Some("Opus"));
    assert_eq!(l.modo, "acceptEdits");
}

#[test]
fn modo_pedido_confirmado_ou_recusado_volta_ao_de_verdade() {
    // como o Claude Code 2.1.332 responde ao set_permission_mode: {mode} (o "manual" vira "default") ou o erro
    let mut l = leitor();
    l.linha(&init());
    assert!(l.iniciado);
    l.modo_pedido("escritorio-modo-1", "auto");
    assert_eq!(l.modo, "auto");
    l.linha(&resposta_a("escritorio-modo-1", json!({"mode": "auto"})));
    assert_eq!(l.modo, "auto");
    assert!(l.erro.is_none());
    l.modo_pedido("escritorio-modo-2", "manual");
    l.linha(&resposta_a("escritorio-modo-2", json!({"mode": "default"})));
    assert_eq!(l.modo, "default");
    // recusado: volta ao de antes e diz por quê
    l.modo_pedido("escritorio-modo-3", "plan");
    l.linha(&erro_a("escritorio-modo-3", "Cannot set permission mode: must be one of acceptEdits, auto, bypassPermissions, default, dontAsk, plan"));
    assert_eq!(l.modo, "default");
    assert!(l.erro.as_deref().is_some_and(|e| e.starts_with("Não deu para mudar o modo: Cannot set")), "{:?}", l.erro);
    // um pedido recusado depois de outro pedido não desfaz o mais novo
    l.modo_pedido("escritorio-modo-4", "acceptEdits");
    l.modo_pedido("escritorio-modo-5", "auto");
    l.linha(&erro_a("escritorio-modo-4", "não"));
    assert_eq!(l.modo, "auto");
    // o status do Claude Code manda sempre
    l.linha(&j(json!({"type": "system", "subtype": "status", "status": null, "permissionMode": "plan", "session_id": SID})));
    assert_eq!(l.modo, "plan");
    // antes do initialize ou do init, o modo é só o padrão
    assert!(!leitor().iniciado);
}

#[test]
fn turno_ao_vivo_fase_e_fim() {
    let mut l = leitor();
    l.linha(&init());
    l.enviada("oi", 0);
    let e = l.estado();
    assert!(e.ocupado);
    assert_eq!(e.fila.len(), 1);
    assert_eq!(e.fila[0].texto, "oi");
    l.linha(&replay("oi"));
    assert!(l.fila.is_empty());
    l.linha(&requesting());
    l.linha(&se(json!({"type": "message_start", "message": {"id": "msg_1"}})));
    l.linha(&se(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking"}})));
    assert!(l.estado().ao_vivo.unwrap().pensando);
    l.linha(&j(json!({"type": "system", "subtype": "thinking_tokens", "estimated_tokens": 172})));
    l.linha(&se(json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text"}})));
    l.linha(&se(json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "Olá, "}})));
    l.linha(&se(json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "tudo bem?"}})));
    let meio = l.estado();
    assert_eq!(meio.ao_vivo, Some(AoVivo { id: "msg_1".into(), texto: "Olá, tudo bem?".into(), pensando: false, uuid: None }));
    assert_eq!(meio.fase.as_deref(), Some("Escrevendo"));
    assert!(meio.tokens.unwrap() > 172);
    l.linha(&assistant("uuid-texto", json!([{"type": "text", "text": "Olá, tudo bem?"}]), "msg_1"));
    assert_eq!(l.estado().ao_vivo, Some(AoVivo { id: "msg_1".into(), texto: "Olá, tudo bem?".into(), pensando: false, uuid: Some("uuid-texto".into()) }));
    l.linha(&assistant("uuid-tool", json!([{"type": "tool_use", "id": "tu1", "name": "Bash", "input": {"command": "npm test"}}]), "msg_2"));
    assert!(l.estado().fase.unwrap().to_lowercase().contains("teste"));
    l.linha(&tool_result("tu1"));
    assert_eq!(l.estado().fase.as_deref(), Some("Pensando"));
    l.linha(&result(json!({})));
    let fim = l.estado();
    assert!(!fim.ocupado);
    assert_eq!(fim.contexto_usados, Some(30658));
    assert_eq!(fim.contexto_janela, Some(1_000_000));
    assert!(fim.ao_vivo.is_none());
    assert!(fim.desde.is_none());
    assert!(fim.tokens.is_none());
}

#[test]
fn fila_mandada_no_meio_e_comando_local() {
    let mut l = leitor();
    l.linha(&init());
    l.enviada("/context", 0);
    l.linha(&result(json!({"num_turns": 0})));
    let e = l.estado();
    assert!(!e.ocupado);
    assert!(e.fila.is_empty());

    l.enviada("primeira", 0);
    l.linha(&replay("primeira"));
    l.enviada("do meio", 0);
    l.linha(&result(json!({})));
    // a do meio vira o próximo turno: continua na fila e ele segue trabalhando
    let e = l.estado();
    assert!(e.ocupado);
    assert_eq!(e.fila.iter().map(|f| f.texto.as_str()).collect::<Vec<_>>(), ["do meio"]);
    l.linha(&replay("do meio"));
    assert!(l.fila.is_empty());
}

#[test]
fn usuario_que_nao_e_voce_nao_mexe_na_fila() {
    let mut l = leitor();
    l.enviada("a", 0);
    l.linha(&j(json!({"type": "user", "session_id": SID, "parent_tool_use_id": null, "message": {"role": "user", "content": "<task-notification>x</task-notification>"}})));
    assert_eq!(l.fila.iter().map(|f| f.texto.as_str()).collect::<Vec<_>>(), ["a"]);
}

#[test]
fn pedidos_de_permissao_cancelamento_e_erro_no_fim_do_turno() {
    let mut l = leitor();
    l.linha(&init());
    let ef = l.linha(&can_use("r1", "Write", json!({"file_path": "/p/a.txt", "content": "oi"}), json!({"permission_suggestions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}]})));
    assert_eq!(ef.len(), 1);
    let Efeito::Pedido(p) = &ef[0] else { panic!("{ef:?}") };
    let p = &**p;
    assert_eq!((p.request_id.as_str(), p.tool.as_str(), p.tool_use_id.as_deref()), ("r1", "Write", Some("toolu_r1")));
    assert_eq!(l.pedidos.len(), 1);
    assert_eq!(l.linha(&j(json!({"type": "control_cancel_request", "request_id": "r1"}))), vec![Efeito::Cancelado("r1".into())]);
    assert!(l.pedidos.is_empty());
    l.linha(&result(json!({"is_error": true, "subtype": "error_during_execution", "errors": ["falhou"]})));
    assert_eq!(l.estado().erro.as_deref(), Some("falhou"));
    l.enviada("de novo", 0);
    assert!(l.estado().erro.is_none());
    l.linha(&result(json!({"is_error": true, "subtype": "error_max_turns", "errors": []})));
    assert_eq!(l.estado().erro.as_deref(), Some("o turno terminou com erro (error_max_turns)"));
}

#[test]
fn modo_pelo_status_e_o_processo_saiu() {
    let mut l = leitor();
    l.linha(&j(json!({"type": "system", "subtype": "status", "status": null, "permissionMode": "plan"})));
    assert_eq!(l.modo, "plan");
    l.enviada("x", 0);
    l.saiu(1);
    let e = l.estado();
    assert!(!e.ocupado);
    assert!(e.fila.is_empty());
    assert_eq!(e.encerrado, Some(1));
}

#[test]
fn compactando_e_tarefa() {
    let mut l = leitor();
    l.linha(&j(json!({"type": "system", "subtype": "status", "status": "compacting"})));
    assert_eq!(l.estado().fase.as_deref(), Some("Compactando a conversa"));
    l.linha(&j(json!({"type": "system", "subtype": "compact_boundary"})));
    assert_eq!(l.estado().fase.as_deref(), Some("Pensando"));
    l.linha(&j(json!({"type": "system", "subtype": "task_started", "description": "Explorando o código"})));
    assert_eq!(l.estado().fase.as_deref(), Some("Explorando o código"));
    l.linha(&j(json!({"type": "control_response", "response": {"subtype": "error", "request_id": "escritorio-modelo-1", "error": "modelo desconhecido"}})));
    assert_eq!(l.estado().erro.as_deref(), Some("Não deu para trocar o modelo: modelo desconhecido"));
}

fn ask() -> serde_json::Map<String, Value> {
    json!({"questions": [
        {"question": "Cor?", "header": "Cor", "multiSelect": false, "options": [{"label": "Azul"}, {"label": "Verde"}]},
        {"question": "Quais?", "multiSelect": true, "options": [{"label": "A"}, {"label": "B"}, {"label": "C"}]}
    ]})
    .as_object()
    .unwrap()
    .clone()
}

fn r(pergunta: usize, opcoes: &[usize], outro: Option<&str>) -> Resposta {
    Resposta { pergunta, opcoes: opcoes.to_vec(), outro: outro.map(str::to_string) }
}

#[test]
fn respostas_por_posicao_viram_os_textos_originais() {
    let a = respostas_do_ask(&[r(0, &[1], None), r(1, &[0, 2], Some("D"))], &ask()).unwrap();
    assert_eq!(Value::Object(a), json!({"Cor?": "Verde", "Quais?": "A, C, D"}));
    assert!(respostas_do_ask(&[r(0, &[0, 1], None)], &ask()).is_none());
    assert!(respostas_do_ask(&[r(0, &[9], None)], &ask()).is_none());
}

#[test]
fn aprovar_responder_e_recusar() {
    let sug = json!([{"type": "setMode", "mode": "acceptEdits", "destination": "session"}]);
    let write = PedidoNativo { request_id: "r".into(), tool: "Write".into(), input: json!({"file_path": "a", "content": "b"}).as_object().unwrap().clone(), suggestions: sug.clone(), tool_use_id: None, agent_id: None };
    assert_eq!(resposta_da_decisao(&DecisaoTomada::Aprovar { sugestao: None }, &write), json!({"behavior": "allow", "updatedInput": {"file_path": "a", "content": "b"}}));
    assert_eq!(
        resposta_da_decisao(&DecisaoTomada::Aprovar { sugestao: Some(0) }, &write),
        json!({"behavior": "allow", "updatedInput": {"file_path": "a", "content": "b"}, "updatedPermissions": [sug[0]]})
    );
    let pergunta = PedidoNativo { request_id: "q".into(), tool: "AskUserQuestion".into(), input: ask(), suggestions: Value::Null, tool_use_id: None, agent_id: None };
    let mut esperado = Value::Object(ask());
    esperado["answers"] = json!({"Cor?": "Azul", "Quais?": "B"});
    assert_eq!(resposta_da_decisao(&DecisaoTomada::Responder(vec![r(0, &[0], None), r(1, &[1], None)]), &pergunta), json!({"behavior": "allow", "updatedInput": esperado}));
    assert_eq!(
        resposta_da_decisao(&DecisaoTomada::Recusar { motivo: Some(" use pnpm ".into()), interromper: true }, &write),
        json!({"behavior": "deny", "message": "Recusado pelo usuário no Office: use pnpm", "interrupt": true})
    );
    assert_eq!(resposta_da_decisao(&DecisaoTomada::Recusar { motivo: None, interromper: false }, &write), json!({"behavior": "deny", "message": "Recusado pelo usuário no Office."}));
}

#[test]
fn diario_guarda_inicio_modo_turno_e_o_que_nao_foi_lido() {
    let mut d = Diario::novo();
    d.saida(&init());
    d.saida(&inicio());
    d.saida(&j(json!({"type": "system", "subtype": "status", "status": null, "permissionMode": "plan"})));
    d.entrada(&j(mensagem_do_usuario("oi", &[])));
    d.saida(&replay("oi"));
    d.saida(&requesting());
    d.saida(&se(json!({"type": "message_start", "message": {"id": "m"}})));
    d.saida(&can_use("r1", "Bash", json!({"command": "rm -rf build"}), json!({})));
    d.saida(&can_use("r2", "Write", json!({"file_path": "x", "content": ""}), json!({})));
    d.entrada(&j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": "r2", "response": {"behavior": "allow"}}})));
    d.entrada(&j(mensagem_do_usuario("do meio", &[])));

    // o app reabre: um leitor novo remonta o estado pelo diário
    let mut l = leitor();
    let efeitos: Vec<Efeito> = d.linhas().iter().flat_map(|x| l.linha(x)).collect();
    let e = l.estado();
    assert!(e.ocupado);
    assert_eq!(e.modo, "plan");
    assert_eq!(e.modelo.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(e.fila.iter().map(|f| f.texto.as_str()).collect::<Vec<_>>(), ["do meio"]);
    assert_eq!(l.comandos.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["compact", "review"]);
    let pedidos: Vec<&str> = efeitos
        .iter()
        .filter_map(|e| match e {
            Efeito::Pedido(p) => Some(p.request_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(pedidos, ["r1"]);
    assert!(!d.linhas().iter().any(|x| x.contains("stream_event")));

    d.saida(&result(json!({})));
    assert!(!d.linhas().iter().any(|x| x.contains("\"r1\"")));
    // a do meio continua (é o próximo turno); depois do replay, some
    assert_eq!(d.linhas().iter().filter(|x| x.contains("escritorio_in")).count(), 1);
    d.saida(&replay("do meio"));
    d.saida(&result(json!({})));
    assert_eq!(d.linhas().iter().filter(|x| x.contains("escritorio_in")).count(), 0);
    let linhas = d.linhas();
    assert_eq!(linhas.len(), 4);
    assert_eq!(linhas[0], init());
    assert_eq!(linhas[1], inicio());
    assert!(linhas[2].contains("\"plan\""));
    // o fim do último turno fica só com o uso do contexto
    assert!(linhas[3].contains("\"usage\"") && !linhas[3].contains(SID));
}

#[test]
fn diario_comando_local_que_abriu_o_turno_sai_no_fim_dele() {
    let mut d = Diario::novo();
    d.entrada(&j(mensagem_do_usuario("/context", &[])));
    d.saida(&result(json!({"num_turns": 0})));
    assert!(!d.linhas().iter().any(|x| x.contains("escritorio_in")));
}

/// A saída de um comando local como o Claude Code 2.1.332 manda (sem replay da mensagem).
fn saida_local(texto: &str) -> String {
    j(json!({"type": "assistant", "parent_tool_use_id": null, "session_id": SID, "uuid": "c0be929e-f03d-4f38-89ce-7ebfc57811db",
        "local_command_source": format!("<local-command-stdout>{texto}</local-command-stdout>"),
        "message": {"id": "f07eef36-7c45-4396-b684-8f06c1b2501a", "model": "<synthetic>", "role": "assistant", "content": [{"type": "text", "text": texto}]}}))
}

#[test]
fn comandos_do_initialize_com_apelidos_e_a_lista_nova_no_meio_da_sessao() {
    let mut l = leitor();
    l.linha(&init());
    // os de tela cheia do terminal ficam marcados (e fora da lista provisória do init)
    assert_eq!(l.estado().comandos_terminal, ["doctor"]);
    l.linha(&j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": ID_INICIO, "response": {
        "commands": [
            {"name": "clear", "description": "Start a new session with empty context", "argumentHint": "[name]", "aliases": ["reset", "new"], "builtin": true},
            {"name": "context", "description": "Show current context usage", "argumentHint": "", "builtin": true}
        ]}}})));
    let e = l.estado();
    assert_eq!(e.comandos[0].aliases, ["reset", "new"]);
    assert_eq!(e.comandos[0].argument_hint.as_deref(), Some("[name]"));
    assert!(e.comandos[1].aliases.is_empty());
    // uma skill nova: a lista inteira vem de novo
    l.linha(&j(json!({"type": "system", "subtype": "commands_changed", "session_id": SID, "commands": [
        {"name": "clear", "description": "Start a new session with empty context", "argumentHint": "[name]", "aliases": ["reset", "new"]},
        {"name": "minha-skill", "description": "Faz algo (project)", "argumentHint": ""}
    ]})));
    assert_eq!(l.estado().comandos.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["clear", "minha-skill"]);
    assert_eq!(l.estado().comandos[1].description, "Faz algo (project)");
    // o init de cada turno não troca a lista boa pela provisória
    l.linha(&init());
    assert_eq!(l.estado().comandos.len(), 2);
}

#[test]
fn comando_local_mandado_com_ele_trabalhando_sai_da_fila_na_saida_dele() {
    let mut l = leitor();
    l.linha(&init());
    l.enviada("escreva um poema", 0);
    l.linha(&replay("escreva um poema"));
    // com ele trabalhando: o /context fica na fila (o Claude roda depois do turno, sem replay)
    l.enviada("/context", 0);
    assert_eq!(l.estado().fila.len(), 1);
    l.linha(&result(json!({})));
    // sobrou na fila: vira o próximo turno
    assert!(l.estado().ocupado);
    l.linha(&init());
    l.linha(&saida_local("## Context Usage"));
    assert!(l.estado().fila.is_empty());
    // a saída do comando não é resposta ao vivo (a conversa mostra pelo transcript)
    assert!(l.estado().ao_vivo.is_none());
    l.linha(&result(json!({"num_turns": 0})));
    assert!(!l.estado().ocupado);
}

#[test]
fn clear_troca_o_id_da_sessao() {
    let mut l = leitor();
    l.linha(&init());
    l.enviada("/clear", 0);
    l.linha(&j(json!({"type": "conversation_reset", "new_conversation_id": "88684254-5b26-445e-a495-8659fbabe514", "trigger": "clear", "session_id": SID})));
    let novo = "f07aaf7b-c896-45dc-90f4-67ce284bc15c";
    l.linha(&j(json!({"type": "system", "subtype": "session_title_changed", "title": "x", "session_id": novo})));
    l.linha(&j(json!({"type": "result", "subtype": "success", "is_error": false, "num_turns": 0, "session_id": novo})));
    assert_eq!(l.session_id.as_deref(), Some(novo));
    assert!(l.estado().fila.is_empty());
    assert!(!l.estado().ocupado);
}

#[test]
fn diario_guarda_a_lista_nova_de_comandos_depois_do_fim_do_turno() {
    let mut d = Diario::novo();
    d.saida(&init());
    d.saida(&inicio());
    d.saida(&j(json!({"type": "system", "subtype": "commands_changed", "session_id": SID, "commands": [{"name": "nova", "description": "Nova"}]})));
    d.saida(&result(json!({})));
    let mut l = leitor();
    for x in d.linhas() {
        l.linha(&x);
    }
    assert_eq!(l.estado().comandos.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["nova"]);
}

#[test]
fn diario_guarda_o_contexto_do_ultimo_turno_sem_o_erro() {
    let mut d = Diario::novo();
    d.saida(&init());
    d.saida(&inicio());
    d.saida(&result(json!({"is_error": true, "subtype": "error_during_execution", "result": "falhou"})));
    let mut l = leitor();
    for x in d.linhas() {
        l.linha(&x);
    }
    let e = l.estado();
    assert_eq!(e.contexto_usados, Some(30658));
    assert_eq!(e.contexto_janela, Some(1_000_000));
    assert!(e.erro.is_none() && !e.ocupado, "{e:?}");
}

#[test]
fn pedido_do_remote_control_ligar_com_nome_e_desligar() {
    assert_eq!(pedido_remoto("escritorio-remoto-on-3", true, Some(" Loja ")), json!({"type": "control_request", "request_id": "escritorio-remoto-on-3", "request": {"subtype": "remote_control", "enabled": true, "name": "Loja"}}));
    assert_eq!(pedido_remoto("escritorio-remoto-on-4", true, Some("  ")), json!({"type": "control_request", "request_id": "escritorio-remoto-on-4", "request": {"subtype": "remote_control", "enabled": true}}));
    // desligar não leva nome
    assert_eq!(pedido_remoto("escritorio-remoto-off-5", false, Some("Loja"))["request"], json!({"subtype": "remote_control", "enabled": false}));
}

#[test]
fn pedido_de_renomear_a_conversa_e_a_resposta() {
    // o rename_session do Claude Code 2.1.332 (o renameSession do SDK): source "host" grava o nome e leva ao Remote Control
    assert_eq!(
        pedido_renomear("escritorio-renomear-7", " Arrumar	o
carrinho "),
        json!({"type": "control_request", "request_id": "escritorio-renomear-7", "request": {"subtype": "rename_session", "title": "Arrumar o carrinho", "source": "host"}})
    );
    assert_eq!(pedido_renomear("x", &"a".repeat(200))["request"]["title"].as_str().unwrap().len(), 120);
    let mut l = leitor();
    // aceito (o Claude Code também emite um system/session_title_changed): nada muda na tela
    l.linha(&j(json!({"type": "system", "subtype": "session_title_changed", "title": "Arrumar o carrinho", "session_id": SID})));
    l.linha(&j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": "escritorio-renomear-7"}})));
    assert!(l.estado().erro.is_none());
    // recusado: o erro diz que o nome não mudou no Remote Control
    l.linha(&j(json!({"type": "control_response", "response": {"subtype": "error", "request_id": "escritorio-renomear-8", "error": "title must be non-empty"}})));
    assert!(l.estado().erro.is_some_and(|e| e.contains("Remote Control") && e.contains("title must be non-empty")));
}

/// A resposta do Claude Code 2.1.332 ao `remote_control` ligado.
fn remoto_ligado(id: &str) -> String {
    j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": {
        "session_url": "https://claude.ai/code/session_01TesteFalso000000000000", "connect_url": "https://claude.ai/code?environment=",
        "environment_id": "", "bridge_epoch": 1, "bridge_session_id": "cse_01TesteFalso000000000000"}}}))
}

#[test]
fn remote_control_conectando_ligado_com_o_link_queda_e_desligado() {
    let mut l = leitor();
    l.linha(&j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": ID_INICIO, "response": {"commands": [], "remote_control_available": true}}})));
    assert!(l.estado().remoto_disponivel);
    l.remoto_pedido(true);
    assert_eq!(l.estado().remoto, Some(nucleo::tipos::NativoRemoto { conectando: true, url: None, erro: None }));
    l.linha(&j(json!({"type": "system", "subtype": "bridge_state", "state": "ready", "session_id": SID})));
    assert!(l.estado().remoto.unwrap().conectando);
    l.linha(&remoto_ligado("escritorio-remoto-on-2"));
    let r = l.estado().remoto.unwrap();
    assert!(!r.conectando);
    assert_eq!(r.url.as_deref(), Some("https://claude.ai/code/session_01TesteFalso000000000000"));
    l.linha(&j(json!({"type": "system", "subtype": "bridge_state", "state": "connected", "bridge_epoch": 1, "session_id": SID})));
    assert!(l.estado().remoto.unwrap().url.is_some());
    // a queda de uma conexão anterior (outra época) não derruba esta
    l.linha(&j(json!({"type": "system", "subtype": "bridge_state", "state": "failed", "bridge_epoch": 0, "session_id": SID})));
    assert!(l.estado().remoto.unwrap().url.is_some());
    // a desta, sim: fica o erro (não é erro do turno)
    l.linha(&j(json!({"type": "system", "subtype": "bridge_state", "state": "failed", "bridge_epoch": 1, "session_id": SID})));
    let r = l.estado().remoto.unwrap();
    assert!(r.url.is_none() && r.erro.is_some());
    assert!(l.estado().erro.is_none());
    // desligar: some na hora, e a resposta confirma
    l.remoto_pedido(false);
    assert!(l.estado().remoto.is_none());
    l.linha(&j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": "escritorio-remoto-off-3"}})));
    assert!(l.estado().remoto.is_none());
    // o Claude recusou ligar: o erro vai no Remote Control, não na conversa
    l.remoto_pedido(true);
    l.linha(&j(json!({"type": "control_response", "response": {"subtype": "error", "request_id": "escritorio-remoto-on-4", "error": "Remote Control is not available for this account"}})));
    assert_eq!(l.estado().remoto.unwrap().erro.as_deref(), Some("Remote Control is not available for this account"));
    assert!(l.estado().erro.is_none());
    // o processo saiu
    l.saiu(0);
    assert!(l.estado().remoto.is_none());
}

#[test]
fn diario_guarda_o_remote_control_ligado_e_o_desligado() {
    let mut d = Diario::novo();
    d.saida(&init());
    d.saida(&inicio());
    d.saida(&remoto_ligado("escritorio-remoto-on-1"));
    d.saida(&j(json!({"type": "system", "subtype": "bridge_state", "state": "connected", "bridge_epoch": 1, "session_id": SID})));
    d.saida(&result(json!({})));
    let mut l = leitor();
    for x in d.linhas() {
        l.linha(&x);
    }
    assert!(l.estado().remoto.is_some_and(|r| r.url.is_some()));
    d.saida(&j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": "escritorio-remoto-off-2"}})));
    let mut l = leitor();
    for x in d.linhas() {
        l.linha(&x);
    }
    assert!(l.estado().remoto.is_none());
}

fn resposta_a(id: &str, response: Value) -> String {
    j(json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}}))
}

fn erro_a(id: &str, erro: &str) -> String {
    j(json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": erro}}))
}

#[test]
fn esforco_pelo_get_settings_modelo_servido_e_pedidos() {
    let mut l = leitor();
    let ini = resposta_a(
        ID_INICIO,
        json!({"models": [
            {"value": "default", "displayName": "Default (recommended)", "resolvedModel": "claude-opus-5-5", "supportsEffort": true, "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
            {"value": "haiku", "displayName": "Haiku", "resolvedModel": "claude-haiku-5-5", "supportedEffortLevels": ["low"]},
            {"value": "sonnet", "displayName": "Sonnet", "supportsEffort": true, "supportedEffortLevels": ["low", "ultra", "high"]}
        ]}),
    );
    // o initialize pede as configurações em uso (o esforço)
    assert_eq!(l.linha(&ini), vec![Efeito::PedirAjustes]);
    assert_eq!(l.modelos[0].esforcos, ["low", "medium", "high", "xhigh", "max"]);
    assert_eq!(l.modelos[0].resolved_model.as_deref(), Some("claude-opus-5-5"));
    // sem supportsEffort não tem esforço; um nível desconhecido fica de fora
    assert!(l.modelos[1].esforcos.is_empty());
    assert_eq!(l.modelos[2].esforcos, ["low", "high"]);
    assert_eq!(l.estado().esforco, None);
    l.linha(&resposta_a("escritorio-ajustes-1", json!({"applied": {"model": "claude-opus-5-5", "effort": "high"}})));
    assert_eq!(l.estado().esforco.as_deref(), Some("high"));
    l.linha(&resposta_a("escritorio-ajustes-2", json!({"applied": {"model": "claude-haiku-5-5", "effort": null}})));
    assert_eq!(l.estado().esforco, None);
    // um Claude Code sem o get_settings: sem esforço e sem erro na tela
    assert!(l.linha(&erro_a("escritorio-ajustes-3", "unsupported")).is_empty());
    assert_eq!(l.estado().erro, None);
    // mudar o esforço: já mostra o novo; aceito, dá para lembrar (e pede o que vale de verdade); com erro, o chip
    // volta ao de antes, avisa e pede o que vale de verdade
    l.esforco_pedido("escritorio-esforco-4", "max");
    assert_eq!(l.estado().esforco.as_deref(), Some("max"));
    assert_eq!(l.linha(&resposta_a("escritorio-esforco-4", json!({}))), vec![Efeito::AjusteAceito("escritorio-esforco-4".into())]);
    l.esforco_pedido("escritorio-esforco-5", "low");
    assert_eq!(l.estado().esforco.as_deref(), Some("low"));
    assert_eq!(l.linha(&erro_a("escritorio-esforco-5", "nope")), vec![Efeito::PedirAjustes]);
    assert_eq!(l.estado().esforco.as_deref(), Some("max"));
    assert!(l.estado().erro.unwrap().contains("nope"));
    // trocar o modelo pede o esforço de novo (cada modelo tem o seu)
    assert_eq!(l.linha(&resposta_a("escritorio-modelo-6", json!({}))), vec![Efeito::AjusteAceito("escritorio-modelo-6".into())]);
    // o modelo que respondeu de verdade; a saída de um comando local não conta
    l.linha(&assistant("u1", json!([{"type": "text", "text": "oi"}]), "msg_1"));
    assert_eq!(l.estado().modelo_servido.as_deref(), Some("claude-haiku-5-5"));
    l.linha(&saida_local("Set model to opus"));
    assert_eq!(l.estado().modelo_servido.as_deref(), Some("claude-haiku-5-5"));
    l.modelo_pedido("escritorio-modelo-7", "opus");
    let e = l.estado();
    assert_eq!((e.modelo.as_deref(), e.modelo_servido), (Some("opus"), None));
    // os pedidos que o Escritório manda
    assert_eq!(pedido_esforco("x", "high")["request"], json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": "high"}}));
    assert_eq!(pedido_ajustes("y")["request"], json!({"subtype": "get_settings"}));
}

fn com_uso(id: &str, usage: Value) -> String {
    j(json!({"type": "assistant", "uuid": format!("u-{id}"), "session_id": SID, "parent_tool_use_id": null, "message": {"id": id, "model": "claude-opus-5-5", "role": "assistant", "content": [{"type": "text", "text": "ok"}], "usage": usage}}))
}

#[test]
fn cache_do_prompt_ancora_no_pedido_validade_e_compactacao() {
    let t = Arc::new(AtomicI64::new(1_000));
    let relogio = t.clone();
    let mut l = Leitor::novo(Box::new(move || relogio.load(Ordering::SeqCst)));
    assert_eq!(l.estado().cache, None);
    // a mensagem sai em 1000; a resposta começa em 5000 e escreve o cache de 1 h
    l.enviada("oi", 0);
    t.store(5_000, Ordering::SeqCst);
    let uso_1h = json!({"input_tokens": 5, "cache_read_input_tokens": 100, "cache_creation_input_tokens": 50, "cache_creation": {"ephemeral_1h_input_tokens": 50, "ephemeral_5m_input_tokens": 0}});
    l.linha(&se(json!({"type": "message_start", "message": {"id": "msg_1", "usage": uso_1h}})));
    let c = l.estado().cache.unwrap();
    assert_eq!((c.ancora, c.ttl_ms, c.tokens, c.compactado_em), (Some(1_000), Some(3_600_000), Some(155), None));
    // a mesma resposta, completa, depois: a âncora fica
    t.store(9_000, Ordering::SeqCst);
    l.linha(&com_uso("msg_1", uso_1h.clone()));
    assert_eq!(l.estado().cache.unwrap().ancora, Some(1_000));
    // o resultado de uma ferramenta volta num pedido novo (10000); a resposta só lê o cache: a validade continua 1 h
    t.store(10_000, Ordering::SeqCst);
    l.linha(&tool_result("t1"));
    t.store(12_000, Ordering::SeqCst);
    l.linha(&com_uso("msg_2", json!({"input_tokens": 3, "cache_read_input_tokens": 150, "cache_creation_input_tokens": 0})));
    let c = l.estado().cache.unwrap();
    assert_eq!((c.ancora, c.ttl_ms, c.tokens), (Some(10_000), Some(3_600_000), Some(153)));
    // o de 5 min
    l.linha(&com_uso("msg_3", json!({"input_tokens": 3, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 20, "cache_creation": {"ephemeral_5m_input_tokens": 20}})));
    assert_eq!(l.estado().cache.unwrap().ttl_ms, Some(300_000));
    // sem cache nenhum: validade desconhecida
    l.linha(&com_uso("msg_4", json!({"input_tokens": 30})));
    assert_eq!(l.estado().cache.unwrap().ttl_ms, None);
    // compactou: o cache não cobre a conversa nova até a próxima resposta
    t.store(20_000, Ordering::SeqCst);
    l.linha(&j(json!({"type": "system", "subtype": "compact_boundary", "session_id": SID})));
    assert_eq!(l.estado().cache.unwrap().compactado_em, Some(20_000));
    l.linha(&com_uso("msg_5", uso_1h));
    assert_eq!(l.estado().cache.unwrap().compactado_em, None);
}

#[test]
fn todo_pedido_do_claude_tem_resposta() {
    let mut l = leitor();
    // o MCP pedindo dados (elicitation): recusado na hora
    let ef = l.linha(&j(json!({"type": "control_request", "request_id": "e1", "request": {"subtype": "elicitation", "mcp_server_name": "x", "message": "Seu nome?"}})));
    assert_eq!(ef, vec![Efeito::Mandar(json!({"type": "control_response", "response": {"subtype": "success", "request_id": "e1", "response": {"action": "decline"}}}))]);
    // o resto que o Escritório não atende: erro (o CLI não fica esperando)
    for (id, sub) in [("d1", "request_user_dialog"), ("h1", "hook_callback"), ("m1", "mcp_message"), ("x1", "algo_novo")] {
        let ef = l.linha(&j(json!({"type": "control_request", "request_id": id, "request": {"subtype": sub}})));
        let [Efeito::Mandar(r)] = ef.as_slice() else { panic!("{sub}: {ef:?}") };
        assert_eq!(r["type"], "control_response");
        assert_eq!(r["response"]["subtype"], "error", "{sub}");
        assert_eq!(r["response"]["request_id"], id);
        assert!(r["response"]["error"].as_str().unwrap().contains(sub));
    }
    // um can_use_tool sem ferramenta: recusado
    let ef = l.linha(&j(json!({"type": "control_request", "request_id": "c1", "request": {"subtype": "can_use_tool"}})));
    let [Efeito::Mandar(r)] = ef.as_slice() else { panic!("{ef:?}") };
    assert_eq!(r["response"]["response"]["behavior"], "deny");
    assert!(l.pedidos.is_empty());
}

#[test]
fn pedacos_de_subagente_nao_entram_na_resposta_ao_vivo() {
    let mut l = leitor();
    l.linha(&init());
    l.linha(&se(json!({"type": "message_start", "message": {"id": "msg_1"}})));
    l.linha(&se(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text"}})));
    l.linha(&se(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "principal"}})));
    // o subagente (Task) escrevendo ao mesmo tempo
    let sub = |e: Value| j(json!({"type": "stream_event", "event": e, "session_id": SID, "parent_tool_use_id": "toolu_task"}));
    l.linha(&sub(json!({"type": "message_start", "message": {"id": "msg_sub"}})));
    l.linha(&sub(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text"}})));
    l.linha(&sub(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": " do subagente"}})));
    assert_eq!(l.estado().ao_vivo, Some(AoVivo { id: "msg_1".into(), texto: "principal".into(), pensando: false, uuid: None }));
    // parent_tool_use_id nulo é o principal
    l.linha(&j(json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "!"}}, "session_id": SID, "parent_tool_use_id": null})));
    assert_eq!(l.estado().ao_vivo.unwrap().texto, "principal!");
}

#[test]
fn modelo_recusado_volta_ao_de_antes() {
    let mut l = leitor();
    l.linha(&init());
    l.linha(&assistant("u1", json!([{"type": "text", "text": "oi"}]), "msg_1"));
    l.modelo_pedido("escritorio-modelo-1", "opus");
    assert_eq!(l.estado().modelo.as_deref(), Some("opus"));
    assert_eq!(l.linha(&erro_a("escritorio-modelo-1", "model not available")), Vec::<Efeito>::new());
    let e = l.estado();
    assert_eq!((e.modelo.as_deref(), e.modelo_servido.as_deref()), (Some("claude-haiku-5-5"), Some("claude-haiku-5-5")));
    assert_eq!(e.erro.as_deref(), Some("Não deu para trocar o modelo: model not available"));
    // um recusado depois de outro pedido não desfaz o mais novo
    l.modelo_pedido("escritorio-modelo-2", "opus");
    l.modelo_pedido("escritorio-modelo-3", "sonnet");
    l.linha(&erro_a("escritorio-modelo-2", "não"));
    assert_eq!(l.estado().modelo.as_deref(), Some("sonnet"));
}

#[test]
fn plano_aprovado_leva_o_modo_na_mesma_resposta() {
    let plano = PedidoNativo { request_id: "p".into(), tool: "ExitPlanMode".into(), input: json!({"plan": "1. fazer"}).as_object().unwrap().clone(), suggestions: Value::Null, tool_use_id: None, agent_id: None };
    assert_eq!(
        resposta_da_decisao(&DecisaoTomada::AprovarPlano { modo: "acceptEdits".into() }, &plano),
        json!({"behavior": "allow", "updatedInput": {"plan": "1. fazer"}, "updatedPermissions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}]})
    );
    // continuar planejando com o que mudar: o texto vai para o Claude
    assert_eq!(
        resposta_da_decisao(&DecisaoTomada::Recusar { motivo: Some("faltou o teste".into()), interromper: false }, &plano),
        json!({"behavior": "deny", "message": "Recusado pelo usuário no Office: faltou o teste"})
    );
}

#[test]
fn remote_control_que_falha_conectando_mostra_o_erro() {
    let mut l = leitor();
    l.remoto_pedido(true);
    l.linha(&j(json!({"type": "system", "subtype": "bridge_state", "state": "failed", "error": "network unreachable", "session_id": SID})));
    let r = l.estado().remoto.unwrap();
    assert!(!r.conectando && r.url.is_none());
    assert_eq!(r.erro.as_deref(), Some("não conectou com claude.ai/code (network unreachable)"));
    // sem o Remote Control pedido, uma falha não aparece
    let mut l = leitor();
    l.linha(&j(json!({"type": "system", "subtype": "bridge_state", "state": "failed", "session_id": SID})));
    assert!(l.estado().remoto.is_none());
}

#[test]
fn erro_do_initialize_aparece_na_conversa() {
    let mut l = leitor();
    assert!(l.linha(&erro_a(ID_INICIO, "bad hooks")).is_empty());
    assert!(l.estado().erro.is_some_and(|e| e.contains("bad hooks")));
}

/// Um replay com uuid (o Claude Code devolve o uuid com que a mensagem foi mandada).
fn replay_uuid(text: &str, uuid: &str) -> String {
    j(json!({"type": "user", "isReplay": true, "uuid": uuid, "session_id": SID, "parent_tool_use_id": null, "message": {"role": "user", "content": [{"type": "text", "text": text}]}}))
}

#[test]
fn fila_casa_o_replay_pelo_uuid_e_avisa_quando_transborda() {
    let mut l = leitor();
    l.linha(&init());
    l.enviada_com_uuid("a", 0, Some("u-a"));
    l.linha(&replay_uuid("a", "u-a"));
    let primeira = l.enviada_com_uuid("ok", 0, Some("u-1")).id;
    l.enviada_com_uuid("ok", 0, Some("u-2"));
    // uma mensagem do Remote Control (outro uuid, mesmo texto): não é nenhuma da fila
    l.linha(&replay_uuid("ok", "u-remoto"));
    assert_eq!(l.fila.len(), 2);
    // a segunda lida antes (pelo uuid, não pela posição)
    l.linha(&replay_uuid("ok", "u-2"));
    assert_eq!(l.fila.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), [primeira.as_str()]);
    l.linha(&replay_uuid("ok", "u-1"));
    assert!(l.fila.is_empty());
    // transbordar: a mais antiga sai da lista e o erro avisa
    for i in 0..FILA_MAX {
        l.enviada(&format!("m{i}"), 0);
    }
    assert!(l.estado().erro.is_none());
    l.enviada("mais uma", 0);
    assert_eq!(l.fila.len(), FILA_MAX);
    assert_eq!(l.fila[0].texto, "m1");
    assert!(l.estado().erro.is_some_and(|e| e.contains(&FILA_MAX.to_string())));
}

#[test]
fn diario_reaberto_depois_do_fim_do_turno_fica_ocioso() {
    // o turno terminou sem uso (como o /clear): a linha do modo era a de "requesting"
    let mut d = Diario::novo();
    d.saida(&init());
    d.saida(&j(json!({"type": "system", "subtype": "status", "status": "requesting", "permissionMode": "acceptEdits", "session_id": SID})));
    d.saida(&j(json!({"type": "result", "subtype": "success", "is_error": false, "num_turns": 0, "session_id": SID})));
    let mut l = leitor();
    for x in d.linhas() {
        l.linha(&x);
    }
    let e = l.estado();
    assert!(!e.ocupado && e.fase.is_none(), "{e:?}");
    assert_eq!(e.modo, "acceptEdits");
}

#[test]
fn diario_comando_local_mandado_no_meio_sai_na_saida_dele() {
    let mut d = Diario::novo();
    d.saida(&init());
    d.entrada(&j(mensagem_do_usuario("escreva", &[])));
    d.saida(&replay("escreva"));
    d.saida(&requesting());
    d.entrada(&j(mensagem_do_usuario("/context", &[])));
    d.saida(&result(json!({})));
    // o Claude roda o /context depois do turno, sem replay
    d.saida(&saida_local("## Context Usage"));
    d.saida(&result(json!({"num_turns": 0})));
    assert!(!d.linhas().iter().any(|x| x.contains("escritorio_in")));
    let mut l = leitor();
    for x in d.linhas() {
        l.linha(&x);
    }
    let e = l.estado();
    assert!(!e.ocupado && e.fila.is_empty(), "{e:?}");
}

#[test]
fn diario_casa_o_replay_pelo_uuid() {
    let mut d = Diario::novo();
    let com_uuid = |t: &str, u: &str| {
        let mut m = mensagem_do_usuario(t, &[]);
        m["uuid"] = json!(u);
        j(m)
    };
    d.entrada(&com_uuid("ok", "u-1"));
    d.entrada(&com_uuid("ok", "u-2"));
    d.saida(&replay_uuid("ok", "u-remoto"));
    assert_eq!(d.linhas().iter().filter(|x| x.contains("escritorio_in")).count(), 2);
    d.saida(&replay_uuid("ok", "u-2"));
    let sobrou: Vec<String> = d.linhas().into_iter().filter(|x| x.contains("escritorio_in")).collect();
    assert_eq!(sobrou.len(), 1);
    assert!(sobrou[0].contains("u-1"));
    // o leitor reaberto tira da fila pelo mesmo uuid
    let mut l = leitor();
    for x in d.linhas() {
        l.linha(&x);
    }
    assert_eq!(l.fila.len(), 1);
    l.linha(&replay_uuid("ok", "u-1"));
    assert!(l.fila.is_empty());
}

#[test]
fn uuid_novo_no_formato_v4() {
    let a = uuid_novo();
    assert_eq!(a.len(), 36);
    assert_eq!(&a[14..15], "4");
    assert!(matches!(&a[19..20], "8" | "9" | "a" | "b"));
    assert_ne!(a, uuid_novo());
}
