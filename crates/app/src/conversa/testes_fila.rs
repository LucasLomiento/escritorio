//! A fila do app e a tecla de enviar na janela de teste da GPUI: com o Claude trabalhando, o Enter segura a mensagem
//! no app (a caixa esvazia), os botões editam (o texto volta para a caixa) e tiram da fila, e a entrega que não deu
//! certo devolve a mensagem com o erro. Com "Enviar com Ctrl+Enter", o Enter quebra a linha. As sessões não abrem
//! processo nenhum.

use super::*;
use crate::ide::testes_arrasto::{caixa, preparar, redesenhar};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::cell::RefCell;

fn agente() -> AgentInfo {
    serde_json::from_value(serde_json::json!({
        "id": "eu", "kind": "main", "parentId": null, "roomId": "sala", "name": "Agente eu", "look": "f", "role": "Explorar",
        "sessionId": "eu", "account": "acc", "status": "working", "statusSince": 0, "startedAt": 1, "lastEventAt": 0,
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
            c.ligar_nativo(Some(pty_nativo()), Some(NativoEstado { ocupado, modo: "default".into(), ..Default::default() }), Some(sessoes));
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

fn escrever(c: &Entity<Conversa>, vcx: &mut VisualTestContext, texto: &str) {
    let caixa_texto = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.update_in(vcx, |t, window, cx| {
        t.focus(window, cx);
        t.set_value(texto, window, cx);
    });
    redesenhar(vcx);
}

fn na_caixa(c: &Entity<Conversa>, vcx: &mut VisualTestContext) -> String {
    let caixa_texto = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.read_with(vcx, |t, _| t.value().to_string())
}

fn na_fila(c: &Entity<Conversa>, vcx: &mut VisualTestContext) -> Vec<String> {
    c.read_with(vcx, |_, cx| super::fila::textos(cx))
}

/// O Enter da caixa como a caixa avisa (`ctrl`: com o Ctrl). O `simulate_keystrokes` da janela de teste também
/// escreve a quebra de linha na caixa, o que a janela de verdade não faz.
fn enter(c: &Entity<Conversa>, vcx: &mut VisualTestContext, ctrl: bool) {
    let caixa_texto = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.update_in(vcx, |_, _, cx| cx.emit(InputEvent::PressEnter { shift: false, secondary: ctrl }));
    redesenhar(vcx);
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let b = caixa(vcx, seletor.to_string());
    vcx.simulate_click(b.center(), Modifiers::none());
    redesenhar(vcx);
}

#[gpui::test]
fn trabalhando_o_enter_segura_e_os_botoes_editam_e_tiram(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, true);
    escrever(&c, vcx, "primeira");
    enter(&c, vcx, false);
    assert_eq!(na_fila(&c, vcx), ["primeira"]);
    assert_eq!(na_caixa(&c, vcx), "");
    for s in ["fila-mandar:1", "fila-editar:1", "fila-tirar:1"] {
        assert!(vcx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).is_some(), "falta {s}");
    }
    // editar: volta para a caixa, antes do rascunho, e sai da fila
    escrever(&c, vcx, "rascunho");
    clicar(vcx, "fila-editar:1");
    assert!(na_fila(&c, vcx).is_empty());
    assert_eq!(na_caixa(&c, vcx), "primeira\nrascunho");
    // tirar da fila
    escrever(&c, vcx, "segunda");
    enter(&c, vcx, false);
    assert_eq!(na_fila(&c, vcx), ["segunda"]);
    clicar(vcx, "fila-tirar:2");
    assert!(na_fila(&c, vcx).is_empty());
    assert!(vcx.debug_bounds("fila-tirar:2").is_none());
}

#[gpui::test]
fn mandar_agora_que_nao_vai_volta_para_a_fila_com_o_erro(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, true);
    escrever(&c, vcx, "urgente");
    enter(&c, vcx, false);
    // a sessão de teste não existe no gerente: a entrega falha e a mensagem volta, com o erro embaixo
    clicar(vcx, "fila-mandar:1");
    redesenhar(vcx);
    assert_eq!(na_fila(&c, vcx), ["urgente"]);
    assert!(c.read_with(vcx, |c, _| c.erro.is_some()));
}

#[gpui::test]
fn parado_o_enter_nao_segura(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, false);
    escrever(&c, vcx, "oi");
    enter(&c, vcx, false);
    vcx.run_until_parked();
    redesenhar(vcx);
    // foi direto para o Claude Code, sem passar pela fila do app; a sessão de teste não existe no gerente, então o
    // envio falha e o texto fica na caixa, com o erro (a caixa só se limpa quando a mensagem sai)
    assert!(na_fila(&c, vcx).is_empty());
    assert_eq!(na_caixa(&c, vcx), "oi");
    assert!(c.read_with(vcx, |c, _| c.erro.is_some()));
}

#[gpui::test]
fn com_ctrl_enter_o_enter_quebra_a_linha(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, true);
    vcx.update(|_, cx| cx.set_global(crate::preferencias::Preferencias { enviar_com_ctrl_enter: true, ..Default::default() }));
    escrever(&c, vcx, "linha um");
    caixa_fim(vcx);
    enter(&c, vcx, false);
    assert_eq!(na_caixa(&c, vcx), "linha um\n");
    assert!(na_fila(&c, vcx).is_empty());
    // o Ctrl+Enter (a tecla de verdade) envia: com ele trabalhando, para a fila do app
    vcx.simulate_keystrokes("ctrl-enter");
    redesenhar(vcx);
    assert_eq!(na_fila(&c, vcx), ["linha um\n"]);
    assert_eq!(na_caixa(&c, vcx), "");
}

/// O cursor no fim do texto da caixa.
fn caixa_fim(vcx: &mut VisualTestContext) {
    vcx.simulate_keystrokes("ctrl-end");
    redesenhar(vcx);
}

/// Trocar de projeto desmonta a aba da conversa: a mensagem que esperava fica na fila do app e aparece, com os botões,
/// na conversa que volta para a mesma sessão.
#[gpui::test]
fn a_mensagem_na_fila_sobrevive_a_conversa_desmontada(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, true);
    escrever(&c, vcx, "espera por mim");
    enter(&c, vcx, false);
    assert_eq!(na_fila(&c, vcx), ["espera por mim"]);
    // a aba some (a janela fecha e a conversa é largada)
    vcx.update(|window, _| window.remove_window());
    drop(c);
    cx.run_until_parked();
    // a conversa nova da mesma sessão mostra a mensagem, com os botões
    let (c2, vcx2) = janela(cx, true);
    assert_eq!(na_fila(&c2, vcx2), ["espera por mim"]);
    assert!(vcx2.debug_bounds("fila-tirar:1").is_some());
    clicar(vcx2, "fila-tirar:1");
    assert!(na_fila(&c2, vcx2).is_empty());
}

/// O texto escrito na caixa e ainda não mandado volta na conversa nova da mesma sessão.
#[gpui::test]
fn o_rascunho_volta_na_conversa_nova_da_mesma_sessao(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, false);
    // digitado de verdade (a caixa avisa a mudança)
    escrever(&c, vcx, "");
    vcx.simulate_input("ainda pensando");
    redesenhar(vcx);
    vcx.update(|window, _| window.remove_window());
    drop(c);
    cx.run_until_parked();
    let (c2, vcx2) = janela(cx, false);
    assert_eq!(na_caixa(&c2, vcx2), "ainda pensando");
}

/// A mensagem que saiu (para a fila do app) não volta como rascunho.
#[gpui::test]
fn o_que_foi_mandado_nao_volta_como_rascunho(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, true);
    escrever(&c, vcx, "");
    vcx.simulate_input("vai");
    redesenhar(vcx);
    enter(&c, vcx, false);
    assert_eq!(na_fila(&c, vcx), ["vai"]);
    vcx.update(|window, _| window.remove_window());
    drop(c);
    cx.run_until_parked();
    let (c2, vcx2) = janela(cx, true);
    assert_eq!(na_caixa(&c2, vcx2), "");
    assert_eq!(na_fila(&c2, vcx2), ["vai"]);
}

/// Um passo sem o estado da sessão (o escritório relê o de todas a cada segundo; a conversa pode estar mostrando outro
/// agente) não desliga o vigia: com ele livre de novo, a mensagem vai. Antes ela ficava na fila com o rodapé já em
/// "Aguardando o próximo prompt". A sessão de teste não existe no gerente: a entrega tentada falha e volta com o erro.
#[gpui::test]
fn sem_o_estado_por_um_passo_o_vigia_continua(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, true);
    escrever(&c, vcx, "vai depois");
    enter(&c, vcx, false);
    assert_eq!(na_fila(&c, vcx), ["vai depois"]);
    c.update(vcx, |c, _| c.estado = None);
    vcx.executor().advance_clock(std::time::Duration::from_secs(2));
    vcx.run_until_parked();
    assert!(c.read_with(vcx, |c, _| c.erro.is_none()), "sem estado, nada é mandado");
    c.update(vcx, |c, _| c.estado = Some(NativoEstado { ocupado: false, modo: "default".into(), ..Default::default() }));
    vcx.executor().advance_clock(std::time::Duration::from_secs(1));
    vcx.run_until_parked();
    assert!(c.read_with(vcx, |c, _| c.erro.is_some()), "livre de novo, a entrega foi tentada");
    assert_eq!(na_fila(&c, vcx), ["vai depois"]);
}
