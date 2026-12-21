//! A sugestão de próximo pedido na janela de teste da GPUI: com a caixa vazia e ele parado, o Tab põe a sugestão na
//! caixa (com o cursor no fim, sem mandar); com algo digitado, com o menu de "/" aberto, com ele trabalhando, com a
//! preferência desligada ou no Shift+Tab, o Tab faz o de sempre. Mandar outra coisa a dispensa. As sessões não abrem
//! processo nenhum.

use super::*;
use crate::ide::testes_arrasto::{preparar, redesenhar};
use gpui::{TestAppContext, VisualTestContext};
use nucleo::tipos::NativoComando;
use std::cell::RefCell;

const SUGESTAO: &str = "rode os testes";

fn agente() -> AgentInfo {
    serde_json::from_value(serde_json::json!({
        "id": "eu", "kind": "main", "parentId": null, "roomId": "sala", "name": "Agente eu", "look": "f", "role": "Explorar",
        "sessionId": "eu", "account": "acc", "status": "idle", "statusSince": 0, "startedAt": 1, "lastEventAt": 0,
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

fn estado(ocupado: bool) -> NativoEstado {
    NativoEstado {
        ocupado,
        modo: "default".into(),
        comandos: vec![NativoComando { name: "compact".into(), description: "resume".into(), argument_hint: Some("<instruções>".into()), aliases: Vec::new() }],
        sugestao: Some(SUGESTAO.into()),
        ..Default::default()
    }
}

fn janela(cx: &mut TestAppContext, ocupado: bool) -> (Entity<Conversa>, &mut VisualTestContext) {
    preparar(cx);
    let fora: Rc<RefCell<Option<Entity<Conversa>>>> = Default::default();
    let guarda = fora.clone();
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let c = cx.new(|_| {
            let mut c = Conversa::nova();
            c.agente_id = Some("eu".into());
            c.agente = Some(agente());
            c.agentes = vec![agente()];
            let sessoes = sessoes::Sessoes::novo(sessoes::Config::novo("claude-de-teste", Vec::new()));
            c.ligar_nativo(Some(pty_nativo()), Some(estado(ocupado)), Some(sessoes));
            c
        });
        *guarda.borrow_mut() = Some(c.clone());
        gpui_kit::base::Root::new(c, window, cx)
    });
    let c = fora.borrow().clone().unwrap();
    vcx.simulate_resize(gpui::size(px(1000.), px(700.)));
    redesenhar(vcx);
    redesenhar(vcx);
    let caixa = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa.update_in(vcx, |t, window, cx| t.focus(window, cx));
    redesenhar(vcx);
    (c, vcx)
}

/// O texto da caixa e o cursor.
fn caixa_agora(c: &Entity<Conversa>, vcx: &mut VisualTestContext) -> (String, usize) {
    let caixa = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa.read_with(vcx, |t, _| (t.value().to_string(), t.cursor()))
}

fn mostrada(c: &Entity<Conversa>, vcx: &mut VisualTestContext) -> Option<String> {
    c.read_with(vcx, |c, cx| c.proximo_pedido(cx))
}

fn tecla(vcx: &mut VisualTestContext, k: &str) {
    vcx.simulate_keystrokes(k);
    redesenhar(vcx);
}

#[gpui::test]
fn tab_com_a_caixa_vazia_poe_a_sugestao_sem_mandar(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, false);
    assert_eq!(mostrada(&c, vcx).as_deref(), Some(SUGESTAO));
    tecla(vcx, "tab");
    assert_eq!(caixa_agora(&c, vcx), (SUGESTAO.to_string(), SUGESTAO.len()));
    // não mandou nada (nem para a fila do app, nem erro de envio)
    assert!(c.read_with(vcx, |c, cx| super::fila::textos(cx).is_empty() && c.erro.is_none()));
    // com a caixa cheia, ela some; o Tab de novo não a repete
    assert_eq!(mostrada(&c, vcx), None);
    tecla(vcx, "tab");
    assert!(caixa_agora(&c, vcx).0.starts_with(SUGESTAO));
    assert_ne!(caixa_agora(&c, vcx).0, format!("{SUGESTAO}{SUGESTAO}"));
}

#[gpui::test]
fn com_algo_digitado_o_tab_nao_poe_a_sugestao(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, false);
    vcx.simulate_input("oi");
    redesenhar(vcx);
    assert_eq!(mostrada(&c, vcx), None);
    tecla(vcx, "tab");
    assert!(caixa_agora(&c, vcx).0.contains("oi"));
    assert!(!caixa_agora(&c, vcx).0.contains(SUGESTAO));
}

#[gpui::test]
fn com_o_menu_de_barra_aberto_o_tab_completa_o_comando(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, false);
    vcx.simulate_input("/");
    redesenhar(vcx);
    assert!(c.read_with(vcx, |c, _| c.sug.is_some()));
    assert_eq!(mostrada(&c, vcx), None);
    tecla(vcx, "tab");
    assert_eq!(caixa_agora(&c, vcx).0, "/compact ");
}

#[gpui::test]
fn trabalhando_desligada_ou_shift_tab_nao_poe(cx: &mut TestAppContext) {
    // ele trabalhando
    let (c, vcx) = janela(cx, true);
    assert_eq!(mostrada(&c, vcx), None);
    tecla(vcx, "tab");
    assert!(!caixa_agora(&c, vcx).0.contains(SUGESTAO));
    // parado, com a preferência desligada
    c.update(vcx, |c, _| c.estado = Some(estado(false)));
    vcx.update(|_, cx| cx.set_global(crate::preferencias::Preferencias { sugestoes_de_pedido: false, ..Default::default() }));
    let caixa = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa.update_in(vcx, |t, window, cx| t.set_value("", window, cx));
    redesenhar(vcx);
    assert_eq!(mostrada(&c, vcx), None);
    tecla(vcx, "tab");
    assert!(!caixa_agora(&c, vcx).0.contains(SUGESTAO));
    // ligada de novo: o Shift+Tab continua sendo o do modo
    vcx.update(|_, cx| cx.set_global(crate::preferencias::Preferencias::default()));
    caixa.update_in(vcx, |t, window, cx| t.set_value("", window, cx));
    redesenhar(vcx);
    assert_eq!(mostrada(&c, vcx).as_deref(), Some(SUGESTAO));
    tecla(vcx, "shift-tab");
    assert!(!caixa_agora(&c, vcx).0.contains(SUGESTAO));
}

#[gpui::test]
fn mandar_outra_coisa_dispensa_ate_vir_outra(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, false);
    // (posto direto: digitado em rajada, o Enter seria o de um ditado e só quebraria a linha)
    let caixa = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa.update_in(vcx, |t, window, cx| t.set_value("outra coisa", window, cx));
    redesenhar(vcx);
    caixa.update_in(vcx, |_, _, cx| cx.emit(InputEvent::PressEnter { shift: false, secondary: false }));
    vcx.run_until_parked();
    redesenhar(vcx);
    // a sessão de teste não existe no gerente: o envio falha e o texto fica; esvaziada, a caixa não mostra a de antes
    assert!(c.read_with(vcx, |c, _| c.erro.is_some()));
    caixa.update_in(vcx, |t, window, cx| t.set_value("", window, cx));
    redesenhar(vcx);
    assert_eq!(mostrada(&c, vcx), None);
    // o estado novo sem sugestão (um turno começou) e depois com outra: aparece
    c.update(vcx, |c, _| {
        let s = c.sessoes.clone();
        c.ligar_nativo(Some(pty_nativo()), Some(NativoEstado { sugestao: None, ..estado(false) }), s.clone());
        c.ligar_nativo(Some(pty_nativo()), Some(estado(false)), s);
    });
    redesenhar(vcx);
    assert_eq!(mostrada(&c, vcx).as_deref(), Some(SUGESTAO));
}
