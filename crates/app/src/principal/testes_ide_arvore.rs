//! A árvore de arquivos da IDE na janela inteira (com a lateral, o topo e o painel de baixo): rola quando não cabe.

use super::testes_arrasto::{abrir_agente, janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{caixa, redesenhar};
use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px};

fn sala_grande(n: usize) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for i in 0..n {
        std::fs::write(d.path().join(format!("a{i:03}.txt")), "x\n").unwrap();
    }
    d
}

fn rolar(vcx: &mut VisualTestContext, dy: f32) {
    let lado = caixa(vcx, "ide-lado".into());
    vcx.simulate_event(ScrollEvent {
        position: point(lado.center().x, lado.center().y),
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers: Modifiers::default(),
        ..Default::default()
    });
    redesenhar(vcx);
}

#[test]
fn a_arvore_rola_na_janela_inteira_com_o_painel_aberto() {
    let pasta = sala_grande(150);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Embaixo);
    abrir_agente(&p, vcx, "ag1", None);
    let antes = caixa(vcx, "arv:a010.txt".into());
    rolar(vcx, -600.);
    let depois = caixa(vcx, "arv:a010.txt".into());
    assert!(depois.origin.y < antes.origin.y - px(300.), "a árvore não rolou: {antes:?} → {depois:?}");
}
