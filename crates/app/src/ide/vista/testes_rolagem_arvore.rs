//! A árvore de arquivos rola quando não cabe (com a roda e pela barra à vista), e o arquivo aberto por um link aparece
//! nela (as pastas até ele abertas, ele selecionado e a árvore rolada até ele, como o "revelar" do VS Code).

use super::testes_arrasto::{arrastar, caixa, janela_com_ide, preparar, redesenhar};
use super::*;
use gpui::{Bounds, Modifiers, Pixels, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px};

/// Uma pasta temporária com `n` pastas (`p000`…), cada uma com um arquivo, e um arquivo fundo na última.
fn sala_grande(n: usize) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for i in 0..n {
        std::fs::create_dir_all(d.path().join(format!("p{i:03}"))).unwrap();
        std::fs::write(d.path().join(format!("p{i:03}/a.txt")), "x\n").unwrap();
    }
    let ultima = format!("p{:03}/q", n - 1);
    std::fs::create_dir_all(d.path().join(&ultima)).unwrap();
    std::fs::write(d.path().join(format!("{ultima}/fundo.txt")), "fundo\n").unwrap();
    d
}

fn dentro(linha: Bounds<Pixels>, lado: Bounds<Pixels>) -> bool {
    linha.top() >= lado.top() && linha.bottom() <= lado.bottom()
}

fn assentar(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        redesenhar(vcx);
    }
}

#[gpui::test]
fn a_arvore_grande_rola_com_a_roda(cx: &mut TestAppContext) {
    preparar(cx);
    let d = sala_grande(150);
    let (_ide, vcx) = janela_com_ide(cx, d.path());
    assentar(vcx);
    let lado = caixa(vcx, "ide-lado".into());
    let antes = caixa(vcx, "arv:p010".into());
    vcx.simulate_event(ScrollEvent {
        position: lado.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-600.))),
        modifiers: Modifiers::default(),
        ..Default::default()
    });
    redesenhar(vcx);
    let depois = caixa(vcx, "arv:p010".into());
    assert!(depois.origin.y < antes.origin.y - px(300.), "a árvore não rolou: {antes:?} → {depois:?}");
}

#[gpui::test]
fn a_barra_da_arvore_se_arrasta_com_o_mouse(cx: &mut TestAppContext) {
    preparar(cx);
    let d = sala_grande(150);
    let (_ide, vcx) = janela_com_ide(cx, d.path());
    assentar(vcx);
    let lado = caixa(vcx, "ide-lado".into());
    let antes = caixa(vcx, "arv:p010".into());
    // o polegar da barra, no alto da borda direita
    let de = point(lado.right() - px(9.), lado.top() + px(16.));
    vcx.simulate_mouse_move(de, None, Modifiers::default());
    redesenhar(vcx);
    arrastar(vcx, de, point(de.x, de.y + px(200.)));
    redesenhar(vcx);
    let depois = caixa(vcx, "arv:p010".into());
    assert!(depois.origin.y < antes.origin.y - px(300.), "arrastar a barra não rolou a árvore: {antes:?} → {depois:?}");
}

#[gpui::test]
fn o_arquivo_aberto_por_link_aparece_na_arvore(cx: &mut TestAppContext) {
    preparar(cx);
    let d = sala_grande(150);
    let (ide, vcx) = janela_com_ide(cx, d.path());
    assentar(vcx);
    // como o clique num caminho da conversa ou do terminal (`Principal::abrir_na_ide`)
    ide.update(vcx, |i, cx| i.abrir_caminho("p149/q/fundo.txt", Some((1, 1)), cx));
    assentar(vcx);
    let lado = caixa(vcx, "ide-lado".into());
    let linha = caixa(vcx, "arv:p149/q/fundo.txt".into());
    assert!(dentro(linha, lado), "o arquivo ficou fora da vista: {linha:?} em {lado:?}");
    ide.read_with(vcx, |i, _| {
        assert!(i.abertas.contains("p149") && i.abertas.contains("p149/q"));
        assert_eq!(i.selecao, HashSet::from(["p149/q/fundo.txt".to_string()]));
        assert!(i.revelar.is_none(), "o pedido de revelar continua pendente");
    });
    // a árvore não volta a pular para ele depois que o usuário rola
    vcx.simulate_event(ScrollEvent {
        position: lado.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(2000.))),
        modifiers: Modifiers::default(),
        ..Default::default()
    });
    assentar(vcx);
    let linha = caixa(vcx, "arv:p149/q/fundo.txt".into());
    assert!(!dentro(linha, lado), "a árvore voltou para o arquivo sozinha");
}
