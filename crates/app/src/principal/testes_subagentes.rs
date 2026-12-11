//! Os subagentes na barra lateral: recolhidos sozinhos quando nenhum trabalha nem precisa de você, abertos e fechados
//! com um clique na legenda, e sempre abertos na busca.

use super::testes_arrasto::{janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{pasta_com, redesenhar};
use gpui::{Modifiers, TestAppContext, VisualTestContext};

fn tem(vcx: &mut VisualTestContext, id: &str) -> bool {
    vcx.debug_bounds(Box::leak(id.to_string().into_boxed_str())).is_some()
}

fn clicar(vcx: &mut VisualTestContext, id: &str) {
    let p = vcx.debug_bounds(Box::leak(id.to_string().into_boxed_str())).unwrap().center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

/// O escritório com o agente `ag1` e três subagentes dele, entregues.
fn com_subs(raiz: &std::path::Path) -> OfficeSnapshot {
    let mut s = snapshot(raiz, &["ag1", "s1", "s2", "s3"]);
    for a in s.agents.iter_mut().skip(1) {
        a.kind = AgentKind::Sub;
        a.parent_id = Some("ag1".into());
        a.status = AgentStatus::Done;
    }
    s
}

#[test]
fn subagentes_entregues_recolhidos_e_a_legenda_abre_e_fecha() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, com_subs(pasta.path()), Lugar::Embaixo);
    redesenhar(vcx);
    // todos entregues: só a legenda
    assert!(tem(vcx, "subs:ag1") && !tem(vcx, "agente:s1"));
    clicar(vcx, "subs:ag1");
    assert!(tem(vcx, "agente:s1") && tem(vcx, "agente:s3"));
    clicar(vcx, "subs:ag1");
    assert!(!tem(vcx, "agente:s1"));
    // a busca mostra mesmo recolhidos
    p.update(vcx, |p, cx| {
        p.consulta = "s2".into();
        cx.notify();
    });
    redesenhar(vcx);
    assert!(tem(vcx, "agente:s2"));
}

#[test]
fn subagente_trabalhando_ou_esperando_abre_sozinho() {
    let pasta = pasta_com(&["a.txt"]);
    let mut s = com_subs(pasta.path());
    s.agents[2].status = AgentStatus::Working;
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, s, Lugar::Embaixo);
    redesenhar(vcx);
    assert!(tem(vcx, "agente:s1") && tem(vcx, "agente:s2"));
    // fechado pela pessoa: fica fechado mesmo com alguém trabalhando
    clicar(vcx, "subs:ag1");
    assert!(!tem(vcx, "agente:s2"));
    assert!(p.read_with(vcx, |p, _| p.subs_escolhidos.get("ag1") == Some(&false)));
}
