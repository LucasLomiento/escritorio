//! Testes da conversa (port de `server/sources/terminal.test.ts`, mais a leitura do arquivo).

use super::*;
use crate::testes::l::{self, Via};
use crate::testes::{LineOpts, PastaTemp, at};
use serde_json::json;

fn t0() -> Ms {
    js::data_para_ms("2026-10-06T10:00:00Z").unwrap()
}

/// Token falso montado em partes (nada de segredo literal no repositório).
fn token() -> String {
    ["sk", "ant", "api03", "testeFALSO0123456789abcdefXYZ"].join("-")
}

fn run(lines: &[String]) -> Vec<TerminalEntry> {
    let mut p = TerminalParser::new();
    lines.iter().flat_map(|l| p.push(l)).collect()
}

fn o() -> LineOpts {
    LineOpts::default()
}

fn kind(e: &TerminalEntry) -> &'static str {
    match e {
        TerminalEntry::User { .. } => "user",
        TerminalEntry::Assistant { .. } => "assistant",
        TerminalEntry::Thinking { .. } => "thinking",
        TerminalEntry::Tool { .. } => "tool",
        TerminalEntry::Result { .. } => "result",
        TerminalEntry::System { .. } => "system",
    }
}

fn kinds(e: &[TerminalEntry]) -> Vec<&'static str> {
    e.iter().map(kind).collect()
}

fn user_texts(e: &[TerminalEntry]) -> Vec<String> {
    e.iter().filter_map(|x| if let TerminalEntry::User { text, .. } = x { Some(text.clone()) } else { None }).collect()
}

/// (texto, nível, detalhe) das entradas 'system'.
fn systems(e: &[TerminalEntry]) -> Vec<(String, Option<SystemLevel>, Option<String>)> {
    e.iter().filter_map(|x| if let TerminalEntry::System { text, level, detail, .. } = x { Some((text.clone(), *level, detail.clone())) } else { None }).collect()
}

fn att(prompt: Value, extra: Value) -> String {
    let mut a = json!({ "type": "queued_command", "prompt": prompt });
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    json!({ "type": "attachment", "uuid": format!("att-{}", js::proximo()), "timestamp": js::ms_para_iso(t0()), "sessionId": "sess-teste", "cwd": "/projetos/demo", "attachment": a }).to_string()
}

fn user_blocks(blocks: Value) -> String {
    json!({ "type": "user", "uuid": format!("u-{}", js::proximo()), "timestamp": js::ms_para_iso(t0()), "cwd": "/projetos/demo", "message": { "role": "user", "content": blocks } }).to_string()
}

// terminal — prompts do usuário
#[test]
fn prompt_vira_user_meta_e_lembretes_somem_at_vem_do_timestamp() {
    let e = run(&[
        l::meta("Caveat: mensagens locais", o()),
        l::prompt("<system-reminder>contexto interno</system-reminder>\nArruma o bug do carrinho\n\ncom calma", at(t0())),
        l::prompt("<system-reminder>só isso</system-reminder>", o()),
    ]);
    assert_eq!(e.len(), 1);
    assert!(matches!(&e[0], TerminalEntry::User { at, text, .. } if *at == t0() && text == "Arruma o bug do carrinho\n\ncom calma"));
}

#[test]
fn imagens_viram_imagem_sem_repetir_quando_o_texto_ja_traz_image() {
    let img = json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "AAAA" } });
    let e = run(&[
        user_blocks(json!([{ "type": "text", "text": "olha isso" }, img, img])),
        user_blocks(json!([{ "type": "text", "text": "[Image #1] quero assim" }, img])),
        user_blocks(json!([img])),
    ]);
    assert_eq!(user_texts(&e), ["olha isso\n[imagem] [imagem]", "[Image #1] quero assim", "[imagem]"]);
}

#[test]
fn comandos_de_barra_e_a_saida_local_vira_system() {
    let e = run(&[
        l::prompt("<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>123</command-args>", o()),
        l::prompt("<local-command-stdout>\x1b[1mRevisão pronta\x1b[22m</local-command-stdout>", o()),
        l::system("local_command", json!({ "content": "<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args></command-args>", "level": "info" }), o()),
        l::system("local_command", json!({ "content": "<local-command-stdout>Modelo mantido</local-command-stdout>", "level": "info" }), o()),
        l::system("local_command", json!({ "content": "<local-command-stdout></local-command-stdout>", "level": "info" }), o()),
    ]);
    let v: Vec<(&str, String)> = e
        .iter()
        .map(|x| match x {
            TerminalEntry::System { text, detail, .. } => ("system", format!("{text} | {}", detail.clone().unwrap_or_default())),
            TerminalEntry::User { text, .. } => ("user", text.clone()),
            _ => ("?", String::new()),
        })
        .collect();
    assert_eq!(
        v,
        [
            ("user", "/review 123".to_string()),
            ("system", "Saída de /review | Revisão pronta".to_string()),
            ("user", "/model".to_string()),
            ("system", "Saída de /model | Modelo mantido".to_string()),
        ]
    );
}

#[test]
fn modo_bash_do_usuario_cmd_e_a_saida_como_system() {
    let e = run(&[l::prompt("<bash-input>ls -la</bash-input>", o()), l::prompt("<bash-stdout>a.txt\nb.txt</bash-stdout><bash-stderr></bash-stderr>", o())]);
    assert_eq!(user_texts(&e), ["! ls -la"]);
    assert_eq!(systems(&e), [("Saída do comando".to_string(), Some(SystemLevel::Info), Some("a.txt\nb.txt".to_string()))]);
}

#[test]
fn prompt_digitado_com_o_agente_ocupado_vira_user_mensagens_de_outros_agentes_nao() {
    let e = run(&[
        att(json!("e também o rodapé"), json!({ "commandMode": "prompt", "origin": { "kind": "human" } })),
        att(json!([{ "type": "text", "text": "olha a tela" }, { "type": "image", "source": { "type": "base64", "data": "AA" } }]), json!({ "commandMode": "prompt" })),
        att(json!("mensagem de outro agente"), json!({ "commandMode": "prompt", "isMeta": true, "origin": { "kind": "peer" } })),
    ]);
    assert_eq!(user_texts(&e), ["e também o rodapé", "olha a tela\n[imagem]"]);
    assert_eq!(e.len(), 2);
}

#[test]
fn tarefa_agendada_vira_o_prompt_de_dentro() {
    let e = run(&[l::prompt("<scheduled-task name=\"x\" file=\"/tmp/x.md\">\nConfere os PRs abertos\n</scheduled-task>", o())]);
    assert_eq!(kinds(&e), ["user"]);
    assert_eq!(user_texts(&e), ["Confere os PRs abertos"]);
}

// terminal — eventos da sessão
#[test]
fn interrupcao_com_e_sem_ferramenta_vira_aviso() {
    let e = run(&[l::prompt("[Request interrupted by user]", o()), user_blocks(json!([{ "type": "text", "text": "[Request interrupted by user for tool use]" }]))]);
    assert_eq!(
        systems(&e).into_iter().map(|(t, l, _)| (t, l)).collect::<Vec<_>>(),
        [("Interrompido pelo usuário".to_string(), Some(SystemLevel::Warn)), ("Interrompido pelo usuário".to_string(), Some(SystemLevel::Warn))]
    );
}

#[test]
fn notificacao_de_tarefa_em_segundo_plano_com_resultado_no_detalhe() {
    let with_result =
        "<task-notification>\n<task-id>a1</task-id>\n<status>completed</status>\n<summary>Agent \"Mapear arquivos\" completed</summary>\n<result>Encontrei 3 arquivos.</result>\n</task-notification>";
    let e = run(&[
        l::notification("toolu_bg", "completed", "Background command \"Rodar testes\" completed (exit code 0)", o()),
        l::shell_notification(Via::Message, "b2", None, "failed", Some("Background command \"build\" failed"), o()),
        att(json!(with_result), json!({ "commandMode": "task-notification" })),
        // A fila (queue-operation) não é a entrega: ignorada.
        l::shell_notification(Via::Queue, "b3", None, "completed", None, o()),
    ]);
    let s = systems(&e);
    assert_eq!(
        s.iter().map(|(t, l, _)| (t.as_str(), *l)).collect::<Vec<_>>(),
        [
            ("Tarefa em segundo plano concluída: Background command \"Rodar testes\" completed (exit code 0)", Some(SystemLevel::Info)),
            ("Tarefa em segundo plano falhou: Background command \"build\" failed", Some(SystemLevel::Warn)),
            ("Tarefa em segundo plano concluída: Agent \"Mapear arquivos\" completed", Some(SystemLevel::Info)),
        ]
    );
    assert_eq!(s[0].2, None);
    assert_eq!(s[2].2.as_deref(), Some("Encontrei 3 arquivos."));
    assert_eq!(e.len(), 3);
}

#[test]
fn compactacao_fronteira_e_resumo_truncado_no_detalhe() {
    let summary = format!("Resumo da conversa anterior.\n{}", "linha de resumo\n".repeat(1_000));
    let mut resumo: Value = serde_json::from_str(&l::prompt(&summary, o())).unwrap();
    resumo["isCompactSummary"] = json!(true);
    resumo["isVisibleInTranscriptOnly"] = json!(true);
    let e = run(&[
        l::system("compact_boundary", json!({ "content": "Conversation compacted", "compactMetadata": { "trigger": "auto" } }), o()),
        resumo.to_string(),
        l::system("compact_boundary", json!({ "compactMetadata": { "trigger": "manual" } }), o()),
    ]);
    let s = systems(&e);
    assert_eq!(s.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Conversa compactada automaticamente", "Resumo da conversa compactada", "Conversa compactada (/compact)"]);
    let d = s[1].2.clone().unwrap();
    assert!(d.starts_with("Resumo da conversa anterior."));
    assert!(js::len16(&d) <= DETAIL_MAX + 2);
    assert!(d.ends_with("\n…"));
    assert!(!kinds(&e).contains(&"user"));
}

#[test]
fn erros_da_api_uma_entrada_por_sequencia_de_tentativas_e_a_mensagem_sintetica() {
    let err = json!({ "message": "529 overloaded", "formatted": "Servidor sobrecarregado (529)" });
    let mut sint: Value =
        serde_json::from_str(&l::assistant(vec![l::text("API Error: 529 Overloaded. Try again.")], LineOpts { model: Some("<synthetic>"), ..o() })).unwrap();
    sint["isApiErrorMessage"] = json!(true);
    sint["error"] = json!("server_error");
    let e = run(&[
        l::system("api_error", json!({ "level": "error", "error": err, "retryAttempt": 1, "maxRetries": 10, "retryInMs": 500 }), o()),
        l::system("api_error", json!({ "level": "error", "error": err, "retryAttempt": 2, "maxRetries": 10, "retryInMs": 1000 }), o()),
        l::system("api_error", json!({ "level": "error", "error": err, "retryAttempt": 3, "maxRetries": 10, "retryInMs": 2000 }), o()),
        sint.to_string(),
        l::assistant(vec![l::text("No response requested.")], LineOpts { model: Some("<synthetic>"), ..o() }),
    ]);
    assert_eq!(kinds(&e), ["system", "system"]);
    assert_eq!(
        systems(&e).into_iter().map(|(t, l, _)| (t, l)).collect::<Vec<_>>(),
        [
            ("Erro da API: Servidor sobrecarregado (529) — tentando de novo (até 10 vezes)".to_string(), Some(SystemLevel::Error)),
            ("API Error: 529 Overloaded. Try again.".to_string(), Some(SystemLevel::Error)),
        ]
    );
}

#[test]
fn fim_de_turno_avisos_informativos_e_recapitulacao() {
    let e = run(&[
        l::system("turn_duration", json!({ "durationMs": 65_000 }), o()),
        l::system("informational", json!({ "content": "Unknown command: /xyz", "level": "warning" }), o()),
        l::system("away_summary", json!({ "content": "Você pediu X e está pronto." }), o()),
        l::system("stop_hook_summary", json!({ "level": "suggestion", "hookCount": 1 }), o()),
        l::system("bridge_status", json!({ "content": "/remote-control is active · https://exemplo.invalid/sessao" }), o()),
    ]);
    assert_eq!(
        systems(&e).into_iter().map(|(t, l, _)| (t, l)).collect::<Vec<_>>(),
        [
            ("Turno concluído em 1min 5s".to_string(), Some(SystemLevel::Info)),
            ("Unknown command: /xyz".to_string(), Some(SystemLevel::Warn)),
            ("Recapitulação: Você pediu X e está pronto.".to_string(), Some(SystemLevel::Info)),
        ]
    );
}

#[test]
fn ignora_o_resto_sem_lancar() {
    let mut p = TerminalParser::new();
    let junk = [
        l::raw("summary", json!({ "summary": "x", "leafUuid": "y" })),
        l::raw("file-history-snapshot", json!({ "snapshot": {} })),
        l::raw("custom-title", json!({ "customTitle": "Loja" })),
        l::raw("progress", json!({ "data": { "type": "hook_progress" } })),
        l::raw("last-prompt", json!({ "lastPrompt": "oi" })),
        json!({ "type": "queue-operation", "operation": "enqueue", "content": "oi" }).to_string(),
        att(json!("x"), json!({ "commandMode": "bash" })),
        json!({ "type": "attachment", "attachment": { "type": "hook_success", "content": "ok" } }).to_string(),
        l::raw("tipo-do-futuro", json!({ "x": 1 })),
        json!({ "type": "assistant", "message": { "content": [null, 42, { "type": "tool_use" }, { "type": "text", "text": 7 }] } }).to_string(),
        json!({ "type": "user", "message": { "content": [{ "type": "tool_result" }] } }).to_string(),
        json!({ "type": "user", "message": null }).to_string(),
        "isto não é json".into(),
        "{\"type\":\"user\",\"message\":{\"content\":\"corta".into(),
        "[]".into(),
        "null".into(),
        "\"texto\"".into(),
        String::new(),
    ];
    let out: Vec<TerminalEntry> = junk.iter().flat_map(|l| p.push(l)).collect();
    // A única entrada aproveitável: o tool_use sem nome nem id ainda aparece.
    assert_eq!(kinds(&out), ["tool"]);
}

// terminal — respostas e ferramentas
#[test]
fn texto_markdown_cru_e_thinking_com_e_sem_texto() {
    let m1 = |stop: Option<&'static str>| LineOpts { msg_id: Some("m1"), stop, ..o() };
    let e = run(&[
        l::assistant(vec![json!({ "type": "thinking", "thinking": "Vou olhar o carrinho primeiro.", "signature": "sig1" })], m1(None)),
        l::assistant(vec![json!({ "type": "thinking", "thinking": "", "signature": "sig2" })], m1(None)),
        l::assistant(vec![json!({ "type": "redacted_thinking", "data": "opaco" })], m1(None)),
        l::assistant(vec![l::text("## Pronto\n\n- corrigi o **total**\n- `npm test` passa")], m1(Some("end_turn"))),
        l::assistant(vec![l::text("   \n")], m1(None)),
    ]);
    assert_eq!(kinds(&e), ["thinking", "thinking", "thinking", "assistant"]);
    assert!(matches!(&e[0], TerminalEntry::Thinking { text: Some(t), .. } if t == "Vou olhar o carrinho primeiro."));
    assert!(matches!(&e[1], TerminalEntry::Thinking { text: None, .. }));
    assert!(matches!(&e[2], TerminalEntry::Thinking { text: None, .. }));
    assert!(matches!(&e[3], TerminalEntry::Assistant { text, .. } if text == "## Pronto\n\n- corrigi o **total**\n- `npm test` passa"));
}

#[test]
fn titulos_no_estilo_do_claude_code_caminhos_relativos_ao_cwd_e_argumentos() {
    let tools = vec![
        l::tool("t1", "Bash", json!({ "command": "npm test -- --run\necho fim", "description": "Roda os testes" })),
        l::tool("t2", "Read", json!({ "file_path": "/projetos/demo/src/Cart.tsx" })),
        l::tool("t3", "Read", json!({ "file_path": "/outro/lugar/x.ts", "offset": 10, "limit": 20 })),
        l::tool("t4", "Edit", json!({ "file_path": "/projetos/demo/src/a.ts", "old_string": "const a = 1;\nconst b = 2;", "new_string": "const a = 3;" })),
        l::tool("t5", "Write", json!({ "file_path": "/projetos/demo/README.md", "content": "# Demo\n\nOlá\n" })),
        l::tool("t6", "Grep", json!({ "pattern": "useCart", "path": "/projetos/demo/src", "output_mode": "content" })),
        l::tool("t7", "Glob", json!({ "pattern": "**/*.ts" })),
        l::tool("t8", "WebFetch", json!({ "url": "https://exemplo.invalid/docs", "prompt": "Resuma a API" })),
        l::tool("t9", "WebSearch", json!({ "query": "pix devolução api" })),
        l::tool("t10", "Agent", json!({ "description": "Mapear arquivos", "subagent_type": "Explore", "prompt": "Liste os arquivos do checkout" })),
        l::tool("t11", "mcp__claude_ai_Exemplo__buscar_itens", json!({ "termo": "x", "limite": 3 })),
        l::tool("t12", "TodoWrite", json!({ "todos": [{ "content": "Ler código", "status": "completed" }, { "content": "Corrigir", "status": "in_progress" }, { "content": "Testar", "status": "pending" }] })),
        l::tool("t13", "TaskUpdate", json!({ "taskId": "3", "status": "completed" })),
        l::tool("t14", "FerramentaNova", json!({ "alvo": "servidor", "vezes": 2 })),
        l::tool("t15", "mcp__srv__ping", json!({})),
        l::tool("t16", "MultiEdit", json!({ "file_path": "/projetos/demo/b.ts", "edits": [{ "old_string": "x", "new_string": "y" }, { "old_string": "p", "new_string": "q" }] })),
    ];
    let nomes: Vec<String> = tools.iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    let e = run(&[l::assistant(tools, LineOpts { msg_id: Some("m1"), ..o() })]);
    type Ferramenta = (String, String, String, Option<String>, Option<InputKind>);
    let tool_entries: Vec<Ferramenta> = e
        .iter()
        .filter_map(|x| if let TerminalEntry::Tool { id, tool, title, input, input_kind, .. } = x { Some((id.clone(), tool.clone(), title.clone(), input.clone(), *input_kind)) } else { None })
        .collect();
    assert_eq!(tool_entries.iter().map(|t| t.1.clone()).collect::<Vec<_>>(), nomes);
    let view = |id: &str| {
        let t = tool_entries.iter().find(|t| t.0 == id).unwrap();
        (t.2.clone(), t.3.clone(), t.4)
    };
    let v = |title: &str, input: Option<&str>, kind: Option<InputKind>| (title.to_string(), input.map(String::from), kind);
    assert_eq!(view("t1"), v("Bash(npm test -- --run …)", Some("npm test -- --run\necho fim"), Some(InputKind::Command)));
    assert_eq!(view("t2"), v("Read(src/Cart.tsx)", None, None));
    assert_eq!(view("t3"), v("Read(/outro/lugar/x.ts)", Some("{\n  \"offset\": 10,\n  \"limit\": 20\n}"), Some(InputKind::Json)));
    assert_eq!(view("t4"), v("Edit(src/a.ts)", Some("- const a = 1;\n- const b = 2;\n+ const a = 3;"), Some(InputKind::Diff)));
    assert_eq!(view("t5"), v("Write(README.md)", Some("+ # Demo\n+ \n+ Olá"), Some(InputKind::Diff)));
    assert_eq!(view("t6"), v("Grep(useCart)", Some("{\n  \"path\": \"src\",\n  \"output_mode\": \"content\"\n}"), Some(InputKind::Json)));
    assert_eq!(view("t7"), v("Glob(**/*.ts)", None, None));
    assert_eq!(view("t8"), v("WebFetch(https://exemplo.invalid/docs)", Some("Resuma a API"), Some(InputKind::Text)));
    assert_eq!(view("t9"), v("WebSearch(pix devolução api)", None, None));
    assert_eq!(view("t10"), v("Agent(Explore: Mapear arquivos)", Some("Liste os arquivos do checkout"), Some(InputKind::Text)));
    assert_eq!(view("t11"), v("Exemplo - buscar_itens (MCP)", Some("{\n  \"termo\": \"x\",\n  \"limite\": 3\n}"), Some(InputKind::Json)));
    assert_eq!(view("t12"), v("TodoWrite(1/3 concluídas)", Some("☒ Ler código\n◐ Corrigir\n☐ Testar"), Some(InputKind::Text)));
    assert_eq!(view("t13").0, "TaskUpdate(#3 → concluída)");
    assert_eq!(view("t14"), v("FerramentaNova(servidor)", Some("{\n  \"vezes\": 2\n}"), Some(InputKind::Json)));
    assert_eq!(view("t15"), v("srv - ping (MCP)", None, None));
    assert_eq!(view("t16"), v("MultiEdit(b.ts)", Some("- x\n+ y\n@@\n- p\n+ q"), Some(InputKind::Diff)));
}

#[test]
fn resultados_texto_blocos_imagem_erro_recusa_e_id_proprio() {
    let t0 = t0();
    let e = run(&[
        l::assistant(vec![l::tool("a", "Bash", json!({ "command": "npm test" })), l::tool("b", "Read", json!({ "file_path": "/projetos/demo/logo.png" }))], at(t0)),
        l::result("a", "\x1b[32m✓ 42 testes passaram\x1b[0m\n", at(t0 + 2_000)),
        user_blocks(json!([{ "type": "tool_result", "tool_use_id": "b", "content": [{ "type": "text", "text": "Imagem lida" }, { "type": "image", "source": { "type": "base64", "data": "AA" } }] }])),
        l::result("c", "<tool_use_error>Arquivo inexistente</tool_use_error>", LineOpts { error: true, ..o() }),
        l::result(
            "d",
            "The user doesn't want to proceed with this tool use. The tool use was rejected. To tell you how to proceed, the user said:\nusa a outra pasta",
            LineOpts { error: true, ..o() },
        ),
        l::result("e", "", o()),
    ]);
    let r: Vec<(String, String, String, bool, bool, Ms)> = e
        .iter()
        .filter_map(|x| if let TerminalEntry::Result { id, tool_use_id, text, error, truncated, at } = x { Some((id.clone(), tool_use_id.clone(), text.clone(), *error, *truncated, *at)) } else { None })
        .collect();
    assert_eq!(
        r.iter().map(|x| (x.0.as_str(), x.1.as_str(), x.2.as_str(), x.3)).collect::<Vec<_>>(),
        [
            ("a:r", "a", "✓ 42 testes passaram", false),
            ("b:r", "b", "Imagem lida\n[imagem]", false),
            ("c:r", "c", "Arquivo inexistente", true),
            ("d:r", "d", "Recusado pelo usuário: usa a outra pasta", true),
            ("e:r", "e", "(sem saída)", false),
        ]
    );
    assert_eq!(r[0].5, t0 + 2_000);
    assert!(r.iter().all(|x| !x.4));
}

#[test]
fn fork_a_copia_da_chamada_do_pai_nao_aparece_a_instrucao_vira_o_prompt() {
    let mut lines = l::fork_start("afork1", "toolu_pai", "Revisa o checkout", o());
    lines.push(l::assistant(vec![l::tool("f1", "Read", json!({ "file_path": "/projetos/demo/a.ts" }))], o()));
    let e = run(&lines);
    let v: Vec<(&str, String)> = e.iter().map(|x| (kind(x), if let TerminalEntry::User { text, .. } = x { text.clone() } else { x.id().to_string() })).collect();
    assert_eq!(v, [("user", "Revisa o checkout".to_string()), ("tool", "f1".to_string())]);
}

// terminal — segurança, limites e duplicatas
#[test]
fn mascara_segredos_em_todo_texto_exposto() {
    let t = token();
    let e = run(&[
        l::prompt(&format!("usa a chave {t} pra testar"), o()),
        l::assistant(vec![json!({ "type": "thinking", "thinking": format!("a chave é {t}"), "signature": "s" })], o()),
        l::assistant(vec![l::text(&format!("Configurei {t}."))], o()),
        l::assistant(vec![l::tool("t1", "Bash", json!({ "command": format!("ANTHROPIC_API_KEY={t} npm start") }))], o()),
        l::assistant(vec![l::tool("t2", "WebFetch", json!({ "url": format!("https://api.exemplo.invalid/?k={t}"), "prompt": format!("token {t}") }))], o()),
        l::assistant(vec![l::tool("t3", "mcp__x__y", json!({ "header": format!("Authorization: Bearer {t}") }))], o()),
        l::assistant(vec![l::tool("t4", "Edit", json!({ "file_path": "/projetos/demo/.env", "old_string": "KEY=antiga", "new_string": format!("KEY={t}") }))], o()),
        l::result("t1", &format!("iniciado com {t}"), o()),
        l::prompt(&format!("<local-command-stdout>{t}</local-command-stdout>"), o()),
        l::notification("toolu_bg", "completed", &format!("resumo {t}"), o()),
        l::system("informational", json!({ "content": format!("aviso {t}"), "level": "notice" }), o()),
    ]);
    assert!(e.len() >= 11);
    let json = serde_json::to_string(&e).unwrap();
    assert!(!json.contains("testeFALSO"));
    assert!(json.contains("sk-***"));
}

#[test]
fn resultado_longo_corta_em_linhas_e_caracteres_e_marca_truncated() {
    let many: String = (1..=500).map(|i| format!("linha {i}")).collect::<Vec<_>>().join("\n");
    let wide = "x".repeat(RESULT_MAX * 5);
    let e = run(&[l::result("a", &many, o()), l::result("b", &wide, o()), l::result("c", "curto", o())]);
    let r: Vec<(String, bool)> = e.iter().filter_map(|x| if let TerminalEntry::Result { text, truncated, .. } = x { Some((text.clone(), *truncated)) } else { None }).collect();
    assert_eq!(r[0].0.split('\n').count(), RESULT_MAX_LINES);
    assert!(r[0].0.ends_with(&format!("linha {RESULT_MAX_LINES}")));
    assert!(r[0].1);
    assert!(js::len16(&r[1].0) <= RESULT_MAX);
    assert!(r[1].1);
    assert!(!r[2].1);
}

#[test]
fn textos_longos_ficam_nos_limites() {
    let huge = "palavra ".repeat(10_000);
    let e = run(&[
        l::prompt(&huge, o()),
        l::assistant(vec![l::text(&huge)], o()),
        l::assistant(vec![json!({ "type": "thinking", "thinking": huge, "signature": "s" })], o()),
        l::assistant(vec![l::tool("t1", "Bash", json!({ "command": huge }))], o()),
        l::assistant(vec![l::tool("t2", "Write", json!({ "file_path": "/projetos/demo/a.txt", "content": "linha\n".repeat(5_000) }))], o()),
    ]);
    let len = |x: &TerminalEntry| match x {
        TerminalEntry::User { text, .. } | TerminalEntry::Assistant { text, .. } => js::len16(text),
        TerminalEntry::Thinking { text, .. } => text.as_deref().map_or(0, js::len16),
        _ => 0,
    };
    assert!(len(&e[0]) <= TEXT_MAX + 2);
    assert!(len(&e[1]) <= TEXT_MAX + 2);
    assert!(len(&e[2]) <= THINKING_MAX + 2);
    assert!(matches!(&e[0], TerminalEntry::User { text, .. } if text.ends_with("\n…")));
    let tools: Vec<(String, String)> = e.iter().filter_map(|x| if let TerminalEntry::Tool { title, input, .. } = x { Some((title.clone(), input.clone().unwrap())) } else { None }).collect();
    for (title, input) in &tools {
        assert!(js::len16(input) <= INPUT_MAX + 8);
        assert!(js::len16(title) <= 120);
    }
    assert!(tools[1].1.ends_with("+ …"));
}

#[test]
fn mascara_antes_de_cortar_um_segredo_na_fronteira_nao_vaza_pela_metade() {
    let t = token();
    let vazou = |s: &str| s.contains("sk-ant") || s.contains("testeF");
    for pad in [RESULT_MAX - 10, RESULT_MAX * 2 + 1_024 - 12, RESULT_MAX * 2 + 1_024 - 30] {
        let e = run(&[l::result("a", &format!("{} {t} fim", "a".repeat(pad)), o())]);
        let TerminalEntry::Result { text, .. } = &e[0] else { panic!() };
        assert!(!vazou(text), "{pad}");
    }
    let e = run(&[l::assistant(vec![l::tool("t", "Bash", json!({ "command": format!("{} {t}", "b".repeat(INPUT_MAX - 6)) }))], o())]);
    let TerminalEntry::Tool { input, .. } = &e[0] else { panic!() };
    let input = input.clone().unwrap();
    assert!(!input.contains("sk-ant") && !input.contains("teste"));
    // Muitos segredos encolhem o texto ao mascarar: o fim do recorte prévio ficaria visível se não fosse descartado.
    let window = RESULT_MAX * 2 + 1_024;
    let step = t.len() + 1;
    let lead = window - 9 - step * 200 - 1;
    let e = run(&[l::result("b", &format!("{} {}", "z".repeat(lead), format!("{t} ").repeat(400)), o())]);
    let TerminalEntry::Result { text, truncated, .. } = &e[0] else { panic!() };
    assert!(*truncated);
    assert!(text.contains("sk-***"));
    assert!(!vazou(text));
}

#[test]
fn sem_duplicatas_linha_repetida_mensagem_em_varias_linhas_e_bloco_repetido() {
    let m1 = || LineOpts { msg_id: Some("m1"), ..o() };
    let think = l::assistant(vec![json!({ "type": "thinking", "thinking": "", "signature": "abc" })], m1());
    let lines = vec![
        l::prompt("oi", at(t0())),
        think.clone(),
        think,
        l::assistant(vec![l::text("Primeiro")], m1()),
        l::assistant(vec![l::tool("t1", "Bash", json!({ "command": "ls" }))], m1()),
        // Linha cumulativa (outra uuid, repetindo os blocos anteriores da mesma mensagem).
        l::assistant(vec![l::text("Primeiro"), l::tool("t1", "Bash", json!({ "command": "ls" })), l::text("Segundo")], m1()),
        l::result("t1", "ok", o()),
    ];
    let mut todas = lines.clone();
    todas.push(lines[6].clone());
    let e = run(&todas);
    assert_eq!(kinds(&e), ["user", "thinking", "assistant", "tool", "assistant", "result"]);
    let textos: Vec<&str> = e.iter().filter_map(|x| if let TerminalEntry::Assistant { text, .. } = x { Some(text.as_str()) } else { None }).collect();
    assert_eq!(textos, ["Primeiro", "Segundo"]);
    assert_eq!(e.iter().map(|x| x.id()).collect::<HashSet<_>>().len(), e.len());
}

#[test]
fn linha_sem_timestamp_usa_o_ultimo_visto() {
    let mut sem: Value = serde_json::from_str(&l::prompt("sem hora", o())).unwrap();
    sem.as_object_mut().unwrap().remove("timestamp");
    let e = run(&[l::prompt("com hora", at(t0() + 5_000)), sem.to_string()]);
    let ats: Vec<Ms> = e.iter().map(|x| if let TerminalEntry::User { at, .. } = x { *at } else { 0 }).collect();
    assert_eq!(ats, [t0() + 5_000, t0() + 5_000]);
}

#[test]
fn aguenta_4_mb_de_jsonl_rapidamente() {
    let t0 = t0();
    let mut lines: Vec<String> = Vec::new();
    let mut bytes = 0;
    let mut i = 0;
    while bytes < 4 * 1024 * 1024 {
        let batch = [
            l::assistant(vec![l::tool(&format!("t{i}"), "Bash", json!({ "command": format!("npm run build -- --step {i}") }))], at(t0 + i)),
            l::result(&format!("t{i}"), &format!("saída {i}\n").repeat(200), at(t0 + i)),
            l::assistant(vec![l::text(&format!("Passo {i} pronto. {}", "texto ".repeat(50)))], at(t0 + i)),
        ];
        for l in batch {
            bytes += l.len() + 1;
            lines.push(l);
        }
        i += 1;
    }
    let inicio = std::time::Instant::now();
    let e = run(&lines);
    let ms = inicio.elapsed().as_millis();
    assert_eq!(e.len(), lines.len());
    assert!(ms < 3_000, "{ms} ms");
}

// terminal — fila de mensagens
fn op(p: &mut TerminalParser, operation: &str, content: Option<&str>) -> Vec<TerminalEntry> {
    let mut j = json!({ "type": "queue-operation", "operation": operation, "timestamp": "2026-11-25T23:57:09.375Z", "sessionId": "s" });
    if let Some(c) = content {
        j["content"] = json!(c);
    }
    p.push(&j.to_string())
}

#[test]
fn acompanha_a_fila_do_claude_code() {
    let mut p = TerminalParser::new();
    assert!(op(&mut p, "enqueue", Some("primeira")).is_empty());
    op(&mut p, "enqueue", Some("segunda com token sk-ant-api03-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    op(&mut p, "enqueue", Some("<task-notification>tarefa</task-notification>"));
    let f = p.fila();
    assert_eq!(f[0], "primeira");
    assert!(!f[1].contains("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    assert_eq!(f.len(), 2);
    op(&mut p, "remove", Some("primeira"));
    assert_eq!(p.fila().len(), 1);
    op(&mut p, "enqueue", Some("terceira"));
    op(&mut p, "dequeue", None);
    assert_eq!(p.fila(), ["terceira"]);
    op(&mut p, "popAll", None);
    assert!(p.fila().is_empty());
}

// Leitura do arquivo (server/http/terminal.ts): o corte, o que é novo e o recomeço.
#[test]
fn leitor_abre_pelo_fim_corta_em_500_entradas_e_depois_so_o_novo() {
    let tmp = PastaTemp::nova();
    let file = tmp.dir.join("s.jsonl");
    let lines: Vec<String> = (0..600).map(|i| l::prompt(&format!("pedido {i}"), at(t0() + i))).collect();
    std::fs::write(&file, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    let (mut leitor, ini) = LeitorDeConversa::abrir(&file);
    assert_eq!(ini.entries.len(), INIT_ENTRIES);
    assert!(ini.truncated);
    assert_eq!(user_texts(&ini.entries).last().map(String::as_str), Some("pedido 599"));
    assert!(leitor.poll(None).novas.is_empty());
    let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
    use std::io::Write;
    writeln!(f, "{}", l::prompt("mais um", o())).unwrap();
    writeln!(f, "{}", json!({ "type": "queue-operation", "operation": "enqueue", "content": "na fila" })).unwrap();
    let n = leitor.poll(None);
    assert_eq!(user_texts(&n.novas), ["mais um"]);
    assert_eq!(n.fila, Some(vec!["na fila".to_string()]));
    assert_eq!(leitor.poll(None).fila, None);
    // Arquivo regravado: recomeça.
    std::fs::write(&file, format!("{}\n", l::prompt("do zero", o()))).unwrap();
    let r = leitor.poll(None);
    assert_eq!(r.recomecou.map(|c| user_texts(&c.entries)), Some(vec!["do zero".to_string()]));
    // Outro transcript (/clear): recomeça nele.
    let outro = tmp.dir.join("t.jsonl");
    std::fs::write(&outro, format!("{}\n", l::prompt("sessão nova", o()))).unwrap();
    let r = leitor.poll(Some(&outro));
    assert_eq!(r.recomecou.map(|c| (user_texts(&c.entries), c.truncated)), Some((vec!["sessão nova".to_string()], false)));
    assert_eq!(leitor.caminho(), outro);
}

#[test]
fn leitor_de_arquivo_grande_marca_truncated_pelo_offset() {
    let tmp = PastaTemp::nova();
    let file = tmp.dir.join("g.jsonl");
    let lines: Vec<String> = (0..50).map(|i| l::prompt(&format!("pedido {i} {}", "x".repeat(200)), o())).collect();
    std::fs::write(&file, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    let (_, ini) = LeitorDeConversa::abrir_com(&file, 2_000, 500);
    assert!(ini.truncated);
    assert!(!ini.entries.is_empty() && ini.entries.len() < 50);
}
