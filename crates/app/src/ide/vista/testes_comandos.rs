//! Os comandos de edição do VS Code no editor da IDE, pelas teclas de verdade (o keymap dos atalhos) e pelo mouse de
//! verdade (o botão do meio): Ctrl+/, Alt+↓, Shift+Alt+↓, Ctrl+D, Ctrl+L, Ctrl+G e a seleção em coluna.

use super::testes_arrasto::{abrir, janela_com_ide, preparar, redesenhar};
use super::*;
use crate::atalhos::{self, Atalhos};
use gpui::{Modifiers, MouseButton, Point, TestAppContext, VisualTestContext};
use gpui_kit::component::input::InputHitArea;

const TEXTO: &str = "fn a() {\n    x();\n    y();\n}\n";

fn editor(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Entity<EditorState> {
    ide.read_with(vcx, |i, _| match &i.abas[0].vista {
        Vista::Editor(e) => e.clone(),
        _ => panic!("a aba não é um editor"),
    })
}

fn texto(ed: &Entity<EditorState>, vcx: &mut VisualTestContext) -> String {
    ed.read_with(vcx, |e, _| e.text().to_string())
}

fn cursor_em(ed: &Entity<EditorState>, vcx: &mut VisualTestContext, o: usize) {
    ed.update_in(vcx, |e, window, cx| {
        e.focus(window, cx);
        e.set_selected_range(o..o, cx);
    });
    redesenhar(vcx);
}

/// O ponto da janela onde o editor põe o cursor no `offset` (procurando na tela desenhada).
fn ponto_do(ed: &Entity<EditorState>, vcx: &mut VisualTestContext, offset: usize) -> Point<gpui::Pixels> {
    ed.read_with(vcx, |e, _| {
        for y in (0..900).step_by(2) {
            for x in (0..1400).step_by(2) {
                let p = gpui::point(gpui::px(x as f32), gpui::px(y as f32));
                if let Some(InputHitArea::Text { offset: o, .. }) = e.hit_test(p).map(|h| h.area)
                    && o == offset
                {
                    return p;
                }
            }
        }
        panic!("o offset {offset} não está na tela");
    })
}

fn janela<'a>(cx: &'a mut TestAppContext, pasta: &std::path::Path) -> (Entity<Ide>, &'a mut VisualTestContext) {
    std::fs::write(pasta.join("a.rs"), TEXTO).unwrap();
    preparar(cx);
    let (ide, vcx) = janela_com_ide(cx, pasta);
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    let arquivo = pasta.join("atalhos.json");
    vcx.update(|_, cx| atalhos::iniciar_com(Atalhos::do_arquivo(arquivo), cx));
    abrir(&ide, vcx, "a.rs");
    redesenhar(vcx);
    (ide, vcx)
}

#[gpui::test]
fn comentar_mover_copiar_e_desfazer_pelas_teclas(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let (ide, vcx) = janela(cx, pasta.path());
    let ed = editor(&ide, vcx);
    cursor_em(&ed, vcx, TEXTO.find("x()").unwrap());
    vcx.simulate_keystrokes("ctrl-/");
    assert_eq!(texto(&ed, vcx), "fn a() {\n    // x();\n    y();\n}\n");
    vcx.simulate_keystrokes("ctrl-/");
    assert_eq!(texto(&ed, vcx), TEXTO);
    // Alt+↓ troca a linha com a de baixo; o desfazer volta de uma vez
    vcx.simulate_keystrokes("alt-down");
    assert_eq!(texto(&ed, vcx), "fn a() {\n    y();\n    x();\n}\n");
    vcx.simulate_keystrokes("ctrl-z");
    assert_eq!(texto(&ed, vcx), TEXTO);
    // Shift+Alt+↓ copia a linha para baixo (no lugar do "mais um cursor" do gpui-kit); o desfazer deixa as linhas
    // que mudaram selecionadas, então o cursor volta para o x antes
    cursor_em(&ed, vcx, TEXTO.find("x()").unwrap());
    vcx.simulate_keystrokes("alt-shift-down");
    assert_eq!(texto(&ed, vcx), "fn a() {\n    x();\n    x();\n    y();\n}\n");
    vcx.simulate_keystrokes("ctrl-z");
    // Ctrl+L: a linha inteira
    cursor_em(&ed, vcx, TEXTO.find("x()").unwrap());
    vcx.simulate_keystrokes("ctrl-l");
    let sel = ed.read_with(vcx, |e, _| e.selected_range());
    assert_eq!(&TEXTO[sel], "    x();\n");
    // Ctrl+Enter: uma linha nova abaixo, com o recuo
    cursor_em(&ed, vcx, TEXTO.find("x()").unwrap());
    vcx.simulate_keystrokes("ctrl-enter");
    assert_eq!(texto(&ed, vcx), "fn a() {\n    x();\n    \n    y();\n}\n");
    // e marcou a aba como alterada, como qualquer edição
    assert!(ide.read_with(vcx, |i, _| i.abas[0].sujo));
}

#[gpui::test]
fn ctrl_d_poe_um_cursor_em_cada_ocorrencia(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let (ide, vcx) = janela(cx, pasta.path());
    let ed = editor(&ide, vcx);
    // o cursor no "a" do nome: Ctrl+D pega a palavra; mais um Ctrl+D, a próxima ("a" sozinho não está em "x();")
    cursor_em(&ed, vcx, 3);
    vcx.simulate_keystrokes("ctrl-d");
    assert_eq!(ed.read_with(vcx, |e, _| e.selected_range()), 3..4);
    // o "x" e o "y" viram "z" juntos: Ctrl+D no x pega só ele (não há outro x); Ctrl+Shift+L em ";" pega os dois
    let ponto_e_virgula = TEXTO.find(';').unwrap();
    ed.update_in(vcx, |e, _, cx| e.set_selected_range(ponto_e_virgula..ponto_e_virgula + 1, cx));
    vcx.simulate_keystrokes("ctrl-shift-l");
    vcx.simulate_input("!");
    assert_eq!(texto(&ed, vcx), "fn a() {\n    x()!\n    y()!\n}\n");
}

#[gpui::test]
fn botao_do_meio_seleciona_em_coluna(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let (ide, vcx) = janela(cx, pasta.path());
    let ed = editor(&ide, vcx);
    cursor_em(&ed, vcx, 0);
    // do começo do "x" ao começo do "(" da linha de baixo: um cursor por linha, com a letra selecionada
    let de = ponto_do(&ed, vcx, TEXTO.find("x()").unwrap());
    let ate = ponto_do(&ed, vcx, TEXTO.find("y()").unwrap() + 1);
    let nada = Modifiers::none();
    vcx.simulate_mouse_move(de, None, nada);
    vcx.simulate_mouse_down(de, MouseButton::Middle, nada);
    vcx.run_until_parked();
    let passos = 6;
    for k in 1..=passos {
        let p = de + (ate - de) * (k as f32 / passos as f32);
        vcx.simulate_mouse_move(p, Some(MouseButton::Middle), nada);
        vcx.run_until_parked();
    }
    vcx.simulate_mouse_up(ate, MouseButton::Middle, nada);
    redesenhar(vcx);
    vcx.simulate_input("z");
    assert_eq!(texto(&ed, vcx), "fn a() {\n    z();\n    z();\n}\n");
    assert!(ide.read_with(vcx, |i, _| i.coluna.is_none()));
}

#[gpui::test]
fn ctrl_g_vai_para_a_linha(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let (ide, vcx) = janela(cx, pasta.path());
    let ed = editor(&ide, vcx);
    cursor_em(&ed, vcx, 0);
    vcx.simulate_keystrokes("ctrl-g");
    redesenhar(vcx);
    let campo = ide.read_with(vcx, |i, _| i.busca.as_ref().map(|b| b.campo.clone())).expect("a busca abriu");
    assert_eq!(campo.read_with(vcx, |c, _| c.value().to_string()), ":");
    vcx.simulate_input("3");
    vcx.simulate_keystrokes("enter");
    redesenhar(vcx);
    assert!(ide.read_with(vcx, |i, _| i.busca.is_none()));
    let c = ed.read_with(vcx, |e, _| e.cursor());
    assert_eq!(c, TEXTO.find("    y").unwrap());
}
