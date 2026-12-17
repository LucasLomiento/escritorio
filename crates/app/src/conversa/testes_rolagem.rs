//! A rolagem da conversa com o mouse simulado na janela de teste da GPUI: no fim, ela desce sozinha com o que chega; quem
//! rolou para cima para ler fica onde estava enquanto o agente escreve (com o botão "Ir para o fim" à vista), e um prompt
//! seu, o botão ou outra conversa voltam ao fim. As sessões não abrem processo nenhum.

use super::*;
use crate::ide::testes_arrasto::{caixa, preparar, redesenhar};
use gpui::{point, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};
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

fn texto(id: &str) -> TerminalEntry {
    TerminalEntry::Assistant { id: id.into(), at: 0, text: format!("Parágrafo {id}.\n\nUma segunda linha para ocupar a tela.\n\nE uma terceira.") }
}

fn ferramenta(id: &str) -> TerminalEntry {
    TerminalEntry::Tool { id: id.into(), at: 0, tool: "Bash".into(), title: "Bash(ls)".into(), input: Some("ls".into()), input_kind: Some(InputKind::Command), perguntas: vec![] }
}

fn resultado(id: &str) -> TerminalEntry {
    TerminalEntry::Result { id: format!("{id}:r"), at: 0, tool_use_id: id.into(), text: "ok".into(), error: false, truncated: false }
}

fn prompt(id: &str) -> TerminalEntry {
    TerminalEntry::User { id: id.into(), at: 0, text: "e agora?".into() }
}

fn janela(cx: &mut TestAppContext) -> (Entity<Conversa>, &mut VisualTestContext) {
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
            c.ligar_nativo(Some(pty_nativo()), Some(NativoEstado { ocupado: true, modo: "default".into(), ..Default::default() }), Some(sessoes));
            let mut entradas: Vec<TerminalEntry> = (0..40).map(|i| texto(&format!("a{i}"))).collect();
            entradas.insert(5, ferramenta("t1"));
            c.carregar(&entradas, false);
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

fn acrescentar(c: &Entity<Conversa>, vcx: &mut VisualTestContext, entradas: &[TerminalEntry]) {
    c.update(vcx, |c, cx| {
        c.acrescentar(entradas);
        cx.notify();
    });
    redesenhar(vcx);
}

fn rolar_para_cima(vcx: &mut VisualTestContext, quanto: f32) {
    vcx.simulate_event(ScrollEvent { position: point(px(500.), px(300.)), delta: ScrollDelta::Pixels(point(px(0.), px(quanto))), modifiers: Modifiers::none(), ..Default::default() });
    redesenhar(vcx);
}

fn seguindo(c: &Entity<Conversa>, vcx: &mut VisualTestContext) -> bool {
    c.read_with(vcx, |c, _| c.lista.is_following_tail())
}

fn topo(c: &Entity<Conversa>, vcx: &mut VisualTestContext) -> (usize, f32) {
    c.read_with(vcx, |c, _| {
        let t = c.lista.logical_scroll_top();
        (t.item_ix, f32::from(t.offset_in_item))
    })
}

fn tem(vcx: &mut VisualTestContext, seletor: &'static str) -> bool {
    vcx.debug_bounds(seletor).is_some()
}

#[gpui::test]
fn quem_rolou_para_cima_fica_onde_estava_enquanto_o_agente_escreve(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx);
    // no fim: segue, sem o botão
    assert!(seguindo(&c, vcx));
    assert!(!tem(vcx, "ir-ao-fim"));
    // texto novo no fim: continua no fim
    acrescentar(&c, vcx, &[texto("b0")]);
    assert!(seguindo(&c, vcx));
    // rolou para cima: para de seguir e o botão aparece
    rolar_para_cima(vcx, 900.);
    assert!(!seguindo(&c, vcx));
    assert!(tem(vcx, "ir-ao-fim"));
    let antes = topo(&c, vcx);
    assert!(antes.0 < 40, "{antes:?}");
    // o agente escreve: texto, uma ferramenta lá de cima recebe o resultado e a resposta ao vivo entra e sai; a tela
    // fica no mesmo lugar
    acrescentar(&c, vcx, &[texto("b1"), texto("b2"), resultado("t1")]);
    assert_eq!(topo(&c, vcx), antes);
    c.update(vcx, |c, cx| {
        let (pty, sessoes) = (c.pty.clone(), c.sessoes.clone());
        let mut e = NativoEstado { ocupado: true, modo: "default".into(), ..Default::default() };
        e.ao_vivo = Some(nucleo::tipos::AoVivo { id: "v".into(), texto: "escrevendo…".into(), pensando: false, uuid: None });
        c.ligar_nativo(pty.clone(), Some(e), sessoes.clone());
        cx.notify();
    });
    redesenhar(vcx);
    assert_eq!(topo(&c, vcx), antes);
    acrescentar(&c, vcx, &[texto("b3")]);
    assert_eq!(topo(&c, vcx), antes);
    assert!(!seguindo(&c, vcx));
    // o botão leva de volta ao fim, e daí ela segue de novo
    let b = caixa(vcx, "ir-ao-fim".into()).center();
    vcx.simulate_click(b, Modifiers::none());
    redesenhar(vcx);
    assert!(seguindo(&c, vcx));
    assert!(!tem(vcx, "ir-ao-fim"));
    // um prompt seu também: rolou para cima, mandou uma mensagem, a lista volta ao fim
    rolar_para_cima(vcx, 900.);
    assert!(!seguindo(&c, vcx));
    acrescentar(&c, vcx, &[prompt("u1")]);
    assert!(seguindo(&c, vcx));
}

#[test]
fn a_diferenca_entre_as_listas() {
    let item = |k: &str| Item::Entrada { key: k.into(), entry: texto(k) };
    let ferr = |k: &str, com: bool| Item::Ferramenta { key: k.into(), tool: ferramenta(k), result: com.then(|| resultado(k)) };
    // só entrou no fim
    assert_eq!(diferenca(&[item("a"), item("b")], &[item("a"), item("b"), item("c")]), (vec![], 2));
    // a ferramenta do meio recebeu o resultado: ela muda no lugar
    assert_eq!(diferenca(&[item("a"), ferr("t", false), item("b")], &[item("a"), ferr("t", true), item("b"), item("c")]), (vec![1], 3));
    // um item do meio saiu (o filtro): troca dali em diante
    assert_eq!(diferenca(&[item("a"), item("b"), item("c")], &[item("a"), item("c")]), (vec![], 1));
    assert_eq!(diferenca(&[], &[item("a")]), (vec![], 0));
}
