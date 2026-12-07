//! As larguras puxadas pela borda (`larguras.rs`, `ide/vista/lado.rs`) com o mouse de verdade na janela de teste da
//! GPUI: o painel da esquerda da IDE e a barra lateral aumentam e diminuem, param nos limites, voltam à padrão com o
//! clique duplo e ficam guardadas (num `interface.json` numa pasta temporária, não no dos outros testes).

use super::larguras::{LATERAL_MIN, LATERAL_PADRAO};
use super::testes_arrasto::{ide_de, janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{arrastar, caixa, grupo_de, pasta_com, redesenhar};
use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext};

const LADO_PADRAO: f32 = 280.;
const LADO_MIN: f32 = 160.;

fn clique_duplo(vcx: &mut VisualTestContext, p: Point<Pixels>) {
    let m = Modifiers::none();
    vcx.simulate_mouse_move(p, None, m);
    for n in 1..=2 {
        vcx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position: p, modifiers: m, click_count: n, first_mouse: false });
        vcx.simulate_event(gpui::MouseUpEvent { button: MouseButton::Left, position: p, modifiers: m, click_count: n });
    }
    redesenhar(vcx);
}

/// Puxa a alça `alca` por `dx` px na horizontal.
fn puxar(vcx: &mut VisualTestContext, alca: &str, dx: f32) {
    let de = caixa(vcx, alca.into()).center();
    arrastar(vcx, de, Point { x: de.x + gpui::px(dx), y: de.y });
    redesenhar(vcx);
}

fn largura(vcx: &mut VisualTestContext, seletor: &str) -> f32 {
    f32::from(caixa(vcx, seletor.into()).size.width)
}

fn perto(a: f32, b: f32) -> bool {
    (a - b).abs() < 2.
}

/// A janela de 1400×900 com a IDE da sala, as larguras padrão e a interface guardada em `arq`.
fn com_ide<'a>(cx: &'a mut TestAppContext, raiz: &std::path::Path, arq: &std::path::Path) -> (Entity<Principal>, &'a mut VisualTestContext) {
    let (p, vcx) = janela(cx, snapshot(raiz, &["ag1"]), Lugar::Embaixo);
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    let ide = ide_de(&p, vcx);
    p.update(vcx, |p, _| {
        p.arquivo_interface = arq.to_path_buf();
        p.largura_lateral = LATERAL_PADRAO;
        p.largura_arvore = None;
    });
    ide.update(vcx, |i, _| i.definir_largura_lado(LADO_PADRAO));
    redesenhar(vcx);
    (p, vcx)
}

fn guardada(arq: &std::path::Path) -> Interface {
    Principal::ler_interface(arq)
}

#[test]
fn puxar_a_borda_do_painel_da_esquerda_da_ide() {
    let pasta = pasta_com(&["a.txt"]);
    let dados = tempfile::tempdir().unwrap();
    let arq = dados.path().join("interface.json");
    let mut cx = TestAppContext::single();
    let (p, vcx) = com_ide(&mut cx, pasta.path(), &arq);
    let ide = ide_de(&p, vcx);
    assert!(perto(largura(vcx, "ide-lado"), LADO_PADRAO), "{}", largura(vcx, "ide-lado"));
    let alca = caixa(vcx, "ide-lado:alca".into());
    let lado = caixa(vcx, "ide-lado".into());
    assert!((alca.right() - lado.right()).abs() < gpui::px(1.), "a alça fica na borda direita");

    // para a direita aumenta, e o editor encolhe
    let editor = largura(vcx, "ide-grupo:0");
    puxar(vcx, "ide-lado:alca", 100.);
    assert!(perto(largura(vcx, "ide-lado"), LADO_PADRAO + 100.), "{}", largura(vcx, "ide-lado"));
    assert!(perto(largura(vcx, "ide-grupo:0"), editor - 100.));
    // fica guardada ao soltar (a principal grava o interface.json)
    let l = p.read_with(vcx, |p, _| p.largura_arvore).expect("a largura guardada");
    assert!(perto(l, LADO_PADRAO + 100.), "{l}");
    assert!(guardada(&arq).largura_arvore.is_some_and(|x| perto(x, l)));

    // para a esquerda diminui
    puxar(vcx, "ide-lado:alca", -150.);
    assert!(perto(largura(vcx, "ide-lado"), LADO_PADRAO - 50.), "{}", largura(vcx, "ide-lado"));
    assert!(guardada(&arq).largura_arvore.is_some_and(|x| perto(x, LADO_PADRAO - 50.)));

    // os limites: o mínimo e metade da área da IDE (o editor fica com a outra metade)
    puxar(vcx, "ide-lado:alca", -2000.);
    assert!(perto(largura(vcx, "ide-lado"), LADO_MIN), "{}", largura(vcx, "ide-lado"));
    puxar(vcx, "ide-lado:alca", 3000.);
    let (l, e) = (largura(vcx, "ide-lado"), largura(vcx, "ide-grupo:0"));
    assert!(perto(l, e), "metade a metade: {l} {e}");
    assert!(guardada(&arq).largura_arvore.is_some_and(|x| perto(x, l)));

    // a janela estreita: o painel encolhe junto (até a metade), sem perder a largura escolhida
    vcx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(900.)));
    redesenhar(vcx);
    let (l2, e2) = (largura(vcx, "ide-lado"), largura(vcx, "ide-grupo:0"));
    assert!(l2 < l && perto(l2, e2), "{l2} {e2}");
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    redesenhar(vcx);
    assert!(perto(largura(vcx, "ide-lado"), l));

    // a IDE de outra sala (ou do app reaberto) vem com a largura guardada
    puxar(vcx, "ide-lado:alca", -2000.);
    puxar(vcx, "ide-lado:alca", 70.);
    let lida = guardada(&arq).largura_arvore;
    assert!(lida.is_some_and(|x| perto(x, LADO_MIN + 70.)), "{lida:?}");
    p.update(vcx, |p, cx| {
        p.largura_arvore = lida;
        p.ide = None;
        p.selecionado = Some("ag1".into());
        p.abrir_ide_do_selecionado(cx);
        p.selecionado = None;
    });
    redesenhar(vcx);
    let nova = ide_de(&p, vcx);
    assert!(nova != ide, "outra IDE");
    assert!(perto(largura(vcx, "ide-lado"), LADO_MIN + 70.), "{}", largura(vcx, "ide-lado"));

    // clique duplo na borda: a padrão de novo (e guardada)
    let alca = caixa(vcx, "ide-lado:alca".into()).center();
    clique_duplo(vcx, alca);
    assert!(perto(largura(vcx, "ide-lado"), LADO_PADRAO), "{}", largura(vcx, "ide-lado"));
    assert_eq!(p.read_with(vcx, |p, _| p.largura_arvore), Some(LADO_PADRAO));
    assert_eq!(guardada(&arq).largura_arvore, Some(LADO_PADRAO));
}

#[test]
fn clicar_na_borda_do_painel_nao_chega_a_arvore() {
    let pasta = pasta_com(&["a.txt"]);
    let dados = tempfile::tempdir().unwrap();
    let mut cx = TestAppContext::single();
    let (p, vcx) = com_ide(&mut cx, pasta.path(), &dados.path().join("interface.json"));
    let ide = ide_de(&p, vcx);
    // a linha do arquivo vai até a borda: clicar na alça em cima dela não abre o arquivo
    let item = caixa(vcx, "arv:a.txt".into());
    let alca = caixa(vcx, "ide-lado:alca".into());
    let ponto = Point { x: alca.center().x, y: item.center().y };
    vcx.simulate_mouse_move(ponto, None, Modifiers::none());
    vcx.simulate_click(ponto, Modifiers::none());
    redesenhar(vcx);
    assert!(grupo_de(&ide, vcx, "arquivo:a.txt").is_empty(), "nenhuma aba aberta");
    assert!(perto(largura(vcx, "ide-lado"), LADO_PADRAO));
    assert_eq!(p.read_with(vcx, |p, _| p.largura_arvore), None, "um clique só não muda nada");
    // fora da alça, o mesmo clique abre
    let ponto = Point { x: alca.left() - gpui::px(20.), y: item.center().y };
    vcx.simulate_mouse_move(ponto, None, Modifiers::none());
    vcx.simulate_click(ponto, Modifiers::none());
    redesenhar(vcx);
    assert_eq!(grupo_de(&ide, vcx, "arquivo:a.txt"), vec![0]);
}

#[test]
fn puxar_a_borda_da_barra_lateral() {
    let pasta = pasta_com(&["a.txt"]);
    let dados = tempfile::tempdir().unwrap();
    let arq = dados.path().join("interface.json");
    let mut cx = TestAppContext::single();
    let (p, vcx) = com_ide(&mut cx, pasta.path(), &arq);
    assert!(perto(largura(vcx, "lateral"), LATERAL_PADRAO), "{}", largura(vcx, "lateral"));

    // para a direita aumenta, e a IDE anda junto
    puxar(vcx, "lateral:alca", 100.);
    assert!(perto(largura(vcx, "lateral"), LATERAL_PADRAO + 100.), "{}", largura(vcx, "lateral"));
    assert!(perto(f32::from(caixa(vcx, "ide-lado".into()).left()), LATERAL_PADRAO + 100.));
    assert!(perto(p.read_with(vcx, |p, _| p.largura_lateral), LATERAL_PADRAO + 100.));
    assert!(guardada(&arq).largura_lateral.is_some_and(|x| perto(x, LATERAL_PADRAO + 100.)));

    // para a esquerda diminui
    puxar(vcx, "lateral:alca", -150.);
    assert!(perto(largura(vcx, "lateral"), LATERAL_PADRAO - 50.), "{}", largura(vcx, "lateral"));

    // os limites: o mínimo e metade da janela
    puxar(vcx, "lateral:alca", -2000.);
    assert!(perto(largura(vcx, "lateral"), LATERAL_MIN), "{}", largura(vcx, "lateral"));
    puxar(vcx, "lateral:alca", 3000.);
    assert!(perto(largura(vcx, "lateral"), 700.), "{}", largura(vcx, "lateral"));
    assert!(guardada(&arq).largura_lateral.is_some_and(|x| perto(x, 700.)));

    // clique duplo: a padrão de novo (e guardada)
    let alca = caixa(vcx, "lateral:alca".into()).center();
    clique_duplo(vcx, alca);
    assert!(perto(largura(vcx, "lateral"), LATERAL_PADRAO), "{}", largura(vcx, "lateral"));
    assert_eq!(guardada(&arq).largura_lateral, Some(LATERAL_PADRAO));
    // o painel da IDE não mudou com a barra
    assert!(perto(largura(vcx, "ide-lado"), LADO_PADRAO));
}

#[test]
fn interface_sem_as_larguras_ou_estragada() {
    let dados = tempfile::tempdir().unwrap();
    let arq = dados.path().join("interface.json");
    std::fs::write(&arq, r#"{ "alturaPainel": 300 }"#).unwrap();
    let i = Principal::ler_interface(&arq);
    assert_eq!((i.largura_lateral, i.largura_arvore), (None, None));
    std::fs::write(&arq, r#"{ "larguraLateral": "larga", "larguraArvore": null }"#).unwrap();
    let i = Principal::ler_interface(&arq);
    assert_eq!((i.largura_lateral, i.largura_arvore), (None, None));
    std::fs::write(&arq, r#"{ "larguraLateral": 410.5, "larguraArvore": 333 }"#).unwrap();
    let i = Principal::ler_interface(&arq);
    assert_eq!((i.largura_lateral, i.largura_arvore), (Some(410.5), Some(333.)));
}
