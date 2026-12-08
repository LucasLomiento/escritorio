//! ↑/↓ na caixa da conversa nativa na janela de teste da GPUI, com o teclado simulado: os prompts desta conversa (do
//! transcript) e depois os do projeto (de um `history.jsonl` falso numa pasta temporária), o rascunho voltando, o
//! cursor no fim, a caixa com várias linhas e o menu de "/" aberto ficando com as setas. Nada do computador é lido.

use super::*;
use crate::ide::testes_arrasto::{preparar, redesenhar};
use gpui::{TestAppContext, VisualTestContext};
use nucleo::tipos::NativoComando;
use std::cell::RefCell;

fn agente() -> AgentInfo {
    serde_json::from_value(serde_json::json!({
        "id": "eu", "kind": "main", "parentId": null, "roomId": "sala", "name": "Agente eu", "look": "f", "role": "Explorar",
        "sessionId": "sessao-eu", "account": "acc", "status": "idle", "statusSince": 0, "startedAt": 1, "lastEventAt": 0,
        "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
    }))
    .unwrap()
}

fn pty_nativo() -> PtyInfo {
    serde_json::from_value(serde_json::json!({
        "id": "p1-1", "agentId": "eu", "shell": false, "nativo": true, "resumed": null, "fromAgent": null, "forkedFrom": null, "exitedAt": null, "exitCode": null
    }))
    .unwrap()
}

/// Uma pasta de conta falsa com o `history.jsonl`: um prompt do projeto (de outra sessão), um desta sessão (já vem do
/// transcript) e um de outro projeto.
fn conta_falsa(nome: &str, projeto: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("escritorio-rs-setas-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let linha = |display: &str, at: i64, proj: &str, sessao: &str| serde_json::json!({ "display": display, "pastedContents": {}, "timestamp": at, "project": proj, "sessionId": sessao }).to_string();
    let linhas = [linha("do projeto", 1, projeto, "outra"), linha("primeiro da conversa", 2, projeto, "sessao-eu"), linha("de outro projeto", 3, "/outro/lugar", "outra")];
    std::fs::write(d.join(nucleo::prompts::ARQUIVO), linhas.join("\n") + "\n").unwrap();
    d
}

fn usuario(id: &str, at: i64, text: &str) -> TerminalEntry {
    TerminalEntry::User { id: id.into(), at, text: text.into() }
}

fn janela(cx: &mut TestAppContext, conta: std::path::PathBuf, projeto: String) -> (Entity<Conversa>, &mut VisualTestContext) {
    preparar(cx);
    let fora: Rc<RefCell<Option<Entity<Conversa>>>> = Default::default();
    let guarda = fora.clone();
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let c = cx.new(|_| {
            let mut c = Conversa::nova();
            c.agente_id = Some("eu".into());
            c.agente = Some(agente());
            c.agentes = vec![agente()];
            c.cwd = Some(projeto);
            c.pastas_claude_de_teste = Some(vec![conta]);
            let est = NativoEstado {
                modo: "default".into(),
                comandos: vec![NativoComando { name: "clear".into(), description: "limpa".into(), argument_hint: None, aliases: Vec::new() }, NativoComando { name: "compact".into(), description: "resume".into(), argument_hint: None, aliases: Vec::new() }],
                ..Default::default()
            };
            let sessoes = sessoes::Sessoes::novo(sessoes::Config::novo("claude-de-teste", Vec::new()));
            c.ligar_nativo(Some(pty_nativo()), Some(est), Some(sessoes));
            // o transcript: dois prompts seus, a resposta e um aviso do sistema no meio
            c.carregar(
                &[
                    usuario("u1", 10, "primeiro da conversa"),
                    TerminalEntry::Assistant { id: "a1".into(), at: 11, text: "feito".into() },
                    TerminalEntry::System { id: "s1".into(), at: 12, text: "Saída de /context".into(), detail: None, level: None },
                    usuario("u2", 13, "segundo\nem duas linhas"),
                ],
                false,
            );
            c
        });
        *guarda.borrow_mut() = Some(c.clone());
        gpui_kit::base::Root::new(c, window, cx)
    });
    let c = fora.borrow().clone().unwrap();
    vcx.simulate_resize(gpui::size(px(1000.), px(700.)));
    redesenhar(vcx);
    redesenhar(vcx);
    (c, vcx)
}

/// O texto da caixa e o cursor.
fn caixa_agora(c: &Entity<Conversa>, vcx: &mut VisualTestContext) -> (String, usize) {
    let caixa = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa.read_with(vcx, |t, _| (t.value().to_string(), t.cursor()))
}

fn tecla(vcx: &mut VisualTestContext, k: &str) {
    vcx.simulate_keystrokes(k);
    redesenhar(vcx);
}

#[gpui::test]
fn setas_passeiam_pelos_prompts_da_conversa_e_do_projeto(cx: &mut TestAppContext) {
    let projeto = if cfg!(windows) { r"C:\projetos\loja".to_string() } else { "/projetos/loja".to_string() };
    let conta = conta_falsa("passeio", &projeto);
    let (c, vcx) = janela(cx, conta.clone(), projeto);
    let caixa = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa.update_in(vcx, |t, window, cx| {
        t.focus(window, cx);
        t.set_value("meu rascunho", window, cx);
        t.set_selected_range(0..0, cx);
    });
    redesenhar(vcx);
    let fim = |s: &str| (s.to_string(), s.len());
    // ↑↑: o mais novo da conversa, depois o anterior (o cursor no fim de cada um)
    tecla(vcx, "up");
    assert_eq!(caixa_agora(&c, vcx), fim("segundo\nem duas linhas"));
    // com o cursor na última linha de um texto de duas, o ↑ sobe dentro dele; na primeira, vai ao anterior
    tecla(vcx, "up");
    assert_eq!(caixa_agora(&c, vcx).0, "segundo\nem duas linhas");
    tecla(vcx, "up");
    assert_eq!(caixa_agora(&c, vcx), fim("primeiro da conversa"));
    // depois da conversa, os do projeto (o desta sessão no history.jsonl não repete; o de outro projeto não entra)
    tecla(vcx, "up");
    assert_eq!(caixa_agora(&c, vcx), fim("do projeto"));
    tecla(vcx, "up");
    assert_eq!(caixa_agora(&c, vcx), fim("do projeto"));
    // ↓↓: de volta, até o rascunho, que volta como estava
    tecla(vcx, "down");
    assert_eq!(caixa_agora(&c, vcx), fim("primeiro da conversa"));
    tecla(vcx, "down");
    assert_eq!(caixa_agora(&c, vcx).0, "segundo\nem duas linhas");
    tecla(vcx, "down");
    assert_eq!(caixa_agora(&c, vcx), fim("meu rascunho"));
    // além do rascunho, o ↓ não apaga nada
    tecla(vcx, "down");
    assert_eq!(caixa_agora(&c, vcx).0, "meu rascunho");
    // a caixa vazia: ↑ começa de novo do mais novo, e o rascunho agora é vazio
    caixa.update_in(vcx, |t, window, cx| t.set_value("", window, cx));
    tecla(vcx, "up");
    assert_eq!(caixa_agora(&c, vcx).0, "segundo\nem duas linhas");
    tecla(vcx, "down");
    assert_eq!(caixa_agora(&c, vcx), fim(""));
    let _ = std::fs::remove_dir_all(conta);
}

#[gpui::test]
fn com_o_menu_de_barra_aberto_as_setas_sao_do_menu(cx: &mut TestAppContext) {
    let projeto = if cfg!(windows) { r"C:\projetos\menu".to_string() } else { "/projetos/menu".to_string() };
    let conta = conta_falsa("menu", &projeto);
    let (c, vcx) = janela(cx, conta.clone(), projeto);
    let caixa = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa.update_in(vcx, |t, window, cx| t.focus(window, cx));
    redesenhar(vcx);
    vcx.simulate_input("/");
    redesenhar(vcx);
    assert!(c.read_with(vcx, |c, _| c.sug.as_ref().is_some_and(|s| s.itens.len() >= 2 && s.i == 0)));
    tecla(vcx, "down");
    assert_eq!(c.read_with(vcx, |c, _| c.sug.as_ref().map(|s| s.i)), Some(1));
    tecla(vcx, "up");
    assert_eq!(c.read_with(vcx, |c, _| c.sug.as_ref().map(|s| s.i)), Some(0));
    // a caixa continua com o "/" (nada do histórico entrou)
    assert_eq!(caixa_agora(&c, vcx).0, "/");
    let _ = std::fs::remove_dir_all(conta);
}
