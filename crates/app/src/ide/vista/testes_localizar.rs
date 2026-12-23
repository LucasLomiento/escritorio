//! A busca no arquivo (Ctrl+F) e o substituir (Ctrl+H) do editor da IDE, pelas teclas de verdade: digitar já leva à
//! ocorrência, Enter e F3 andam, Aa/ab, Esc deixa a ocorrência selecionada, Substituir e Substituir tudo (um Ctrl+Z
//! desfaz), Alt+Enter põe um cursor em cada uma e o "Buscar na seleção".

use super::testes_arrasto::{abrir, janela_com_ide, preparar, redesenhar};
use super::*;
use crate::atalhos::{self, Atalhos};
use gpui::{TestAppContext, VisualTestContext};

// "foo" aparece em 0..3, 8..11 (dentro de "foobar"), 15..18 e 21..24
const TEXTO: &str = "foo bar\nfoobar foo\nx foo\n";

fn editor(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Entity<EditorState> {
    ide.read_with(vcx, |i, _| match &i.abas[0].vista {
        Vista::Editor(e) => e.clone(),
        _ => panic!("a aba não é um editor"),
    })
}

fn texto(ed: &Entity<EditorState>, vcx: &mut VisualTestContext) -> String {
    ed.read_with(vcx, |e, _| e.text().to_string())
}

fn selecao(ed: &Entity<EditorState>, vcx: &mut VisualTestContext) -> std::ops::Range<usize> {
    ed.read_with(vcx, |e, _| e.selected_range())
}

fn selecionar(ed: &Entity<EditorState>, vcx: &mut VisualTestContext, r: std::ops::Range<usize>) {
    ed.update_in(vcx, |e, window, cx| {
        e.focus(window, cx);
        e.set_selected_range(r, cx);
    });
    redesenhar(vcx);
}

fn teclas(vcx: &mut VisualTestContext, k: &str) {
    vcx.simulate_keystrokes(k);
    redesenhar(vcx);
}

fn digitar(vcx: &mut VisualTestContext, s: &str) {
    vcx.simulate_input(s);
    redesenhar(vcx);
}

/// (ocorrências, a atual, o texto buscado, o Substituir à mostra), com a busca aberta.
fn estado(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Option<(usize, Option<usize>, String, bool)> {
    vcx.update(|_, cx| ide.read(cx).estado_localizar(cx))
}

fn foco_na_busca(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> bool {
    vcx.update(|window, cx| ide.read(cx).foco_na_busca(window, cx))
}

fn janela<'a>(cx: &'a mut TestAppContext, pasta: &std::path::Path) -> (Entity<Ide>, &'a mut VisualTestContext) {
    std::fs::write(pasta.join("a.txt"), TEXTO).unwrap();
    preparar(cx);
    let (ide, vcx) = janela_com_ide(cx, pasta);
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    let arquivo = pasta.join("atalhos.json");
    vcx.update(|_, cx| {
        atalhos::iniciar_com(Atalhos::do_arquivo(arquivo), cx);
        super::localizar::ligar_teclas(cx);
    });
    abrir(&ide, vcx, "a.txt");
    redesenhar(vcx);
    (ide, vcx)
}

#[gpui::test]
fn digitar_leva_a_ocorrencia_e_enter_anda(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let (ide, vcx) = janela(cx, pasta.path());
    let ed = editor(&ide, vcx);
    // o cursor no começo da segunda linha
    selecionar(&ed, vcx, 8..8);
    // nada selecionado e o cursor numa palavra: o Ctrl+F começa por ela
    teclas(vcx, "ctrl-f");
    assert!(vcx.debug_bounds("localizar").is_some(), "o painel aparece no editor");
    assert!(foco_na_busca(&ide, vcx), "o foco vai para o campo");
    assert_eq!(estado(&ide, vcx).map(|e| e.2), Some("foobar".into()));
    assert_eq!(selecao(&ed, vcx), 8..14);

    // digitar troca o texto buscado (estava todo selecionado) e já vai à primeira a partir de onde a busca começou
    digitar(vcx, "foo");
    assert_eq!(estado(&ide, vcx), Some((4, Some(1), "foo".into(), false)));
    assert_eq!(selecao(&ed, vcx), 8..11, "a ocorrência fica selecionada no editor");
    assert!(foco_na_busca(&ide, vcx), "e o foco continua no campo");
    // Enter: a próxima; Shift+Enter: a anterior; F3 também; e dá a volta no fim
    teclas(vcx, "enter");
    assert_eq!(selecao(&ed, vcx), 15..18);
    teclas(vcx, "shift-enter");
    assert_eq!(selecao(&ed, vcx), 8..11);
    teclas(vcx, "f3 f3");
    assert_eq!(selecao(&ed, vcx), 21..24);
    teclas(vcx, "f3");
    assert_eq!(selecao(&ed, vcx), 0..3, "depois da última, a primeira");
    assert_eq!(estado(&ide, vcx).map(|e| e.1), Some(Some(0)));

    // Alt+W: só a palavra inteira (o "foo" de "foobar" sai)
    teclas(vcx, "alt-w");
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(3));
    teclas(vcx, "alt-w");
    // Aa: "FOO" não acha nada com maiúsculas diferenciadas
    teclas(vcx, "ctrl-a");
    digitar(vcx, "FOO");
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(4));
    teclas(vcx, "alt-c");
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(0));
    teclas(vcx, "alt-c");
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(4));

    // Esc fecha, devolve o foco ao editor e deixa a ocorrência selecionada
    teclas(vcx, "enter");
    let sel = selecao(&ed, vcx);
    teclas(vcx, "escape");
    assert!(estado(&ide, vcx).is_none());
    assert!(vcx.debug_bounds("localizar").is_none());
    assert!(vcx.update(|window, cx| gpui::Focusable::focus_handle(ed.read(cx), cx).is_focused(window)), "o foco volta ao editor");
    assert_eq!(selecao(&ed, vcx), sel);
    assert_eq!(texto(&ed, vcx), TEXTO, "nada mudou no texto");
}

#[gpui::test]
fn substituir_um_tudo_e_desfazer(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let (ide, vcx) = janela(cx, pasta.path());
    let ed = editor(&ide, vcx);
    // com "foo" selecionado, o Ctrl+H abre com ele e o foco no campo da troca
    selecionar(&ed, vcx, 0..3);
    teclas(vcx, "ctrl-h");
    assert_eq!(estado(&ide, vcx), Some((4, Some(0), "foo".into(), true)));
    digitar(vcx, "qux");
    // Enter no campo da troca: troca a selecionada e vai à próxima
    teclas(vcx, "enter");
    assert_eq!(texto(&ed, vcx), "qux bar\nfoobar foo\nx foo\n");
    assert_eq!(selecao(&ed, vcx), 8..11);
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(3));
    // Substituir tudo: as que sobraram, numa troca só (um Ctrl+Z desfaz as três)
    teclas(vcx, "ctrl-alt-enter");
    assert_eq!(texto(&ed, vcx), "qux bar\nquxbar qux\nx qux\n");
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(0));
    selecionar(&ed, vcx, 0..0);
    teclas(vcx, "ctrl-z");
    assert_eq!(texto(&ed, vcx), "qux bar\nfoobar foo\nx foo\n");
}

#[gpui::test]
fn regex_com_grupos_na_selecao_e_um_cursor_em_cada(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let (ide, vcx) = janela(cx, pasta.path());
    let ed = editor(&ide, vcx);
    // só a segunda linha: Alt+L liga o "Buscar na seleção" com o trecho que estava selecionado ao abrir
    selecionar(&ed, vcx, 8..18);
    teclas(vcx, "ctrl-h");
    // o Ctrl+H deixa o foco na troca; o Ctrl+F (com o painel aberto) volta ao campo da busca, todo selecionado
    teclas(vcx, "ctrl-f");
    assert!(foco_na_busca(&ide, vcx));
    digitar(vcx, "foo");
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(4));
    teclas(vcx, "alt-l");
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(2));
    // expressão regular com grupo na troca
    teclas(vcx, "alt-r");
    teclas(vcx, "ctrl-a");
    digitar(vcx, "f(o+)");
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(2));
    ide.update_in(vcx, |i, window, cx| {
        let l = i.localizar.as_ref().unwrap();
        l.troca_de_teste().update(cx, |c, cx| {
            c.focus(window, cx);
            c.set_value("[$1]", window, cx);
        });
    });
    teclas(vcx, "ctrl-alt-enter");
    assert_eq!(texto(&ed, vcx), "foo bar\n[oo]bar [oo]\nx foo\n", "só dentro do trecho");
    // expressão inválida: avisa e não acha nada
    ide.update_in(vcx, |i, window, cx| {
        let l = i.localizar.as_ref().unwrap();
        l.campo_de_teste().update(cx, |c, cx| {
            c.focus(window, cx);
            c.set_value("(", window, cx);
        });
    });
    ide.update(vcx, |i, cx| i.recalcular_localizar(true, cx));
    redesenhar(vcx);
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(0));

    // Alt+Enter: um cursor em cada ocorrência (no arquivo todo), e digitar troca todas
    teclas(vcx, "alt-l alt-r ctrl-a");
    ide.update_in(vcx, |i, window, cx| {
        let l = i.localizar.as_ref().unwrap();
        l.campo_de_teste().update(cx, |c, cx| c.set_value("foo", window, cx));
    });
    ide.update(vcx, |i, cx| i.recalcular_localizar(true, cx));
    redesenhar(vcx);
    assert_eq!(estado(&ide, vcx).map(|e| e.0), Some(2));
    teclas(vcx, "alt-enter");
    assert!(estado(&ide, vcx).is_none(), "a busca fecha");
    digitar(vcx, "Z");
    assert_eq!(texto(&ed, vcx), "Z bar\n[oo]bar [oo]\nx Z\n");
}
