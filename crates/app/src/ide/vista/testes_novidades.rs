//! O que veio do VS Code na 0.2.19, na janela de teste da GPUI: o salvar sozinho (depois da pausa e ao sair do
//! editor), o Ctrl+S com o histórico local (comparar e restaurar uma versão), o Ctrl+Shift+O (os títulos do Markdown,
//! sem servidor de linguagem), a trilha em cima do editor, as linhas presas ao rolar e o minimapa.

use super::testes_arrasto::{abrir, caixa, janela_com_ide, preparar, redesenhar};
use super::*;
use crate::atalhos::{self, Atalhos};
use crate::preferencias::Preferencias;
use gpui::{Modifiers, TestAppContext, VisualTestContext};

fn janela<'a>(cx: &'a mut TestAppContext, pasta: &std::path::Path, prefs: Preferencias) -> (Entity<Ide>, &'a mut VisualTestContext) {
    preparar(cx);
    cx.update(|cx| cx.set_global(prefs));
    let (ide, vcx) = janela_com_ide(cx, pasta);
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    let arquivo = pasta.join("atalhos.json");
    vcx.update(|_, cx| atalhos::iniciar_com(Atalhos::do_arquivo(arquivo), cx));
    redesenhar(vcx);
    (ide, vcx)
}

/// O editor da aba do arquivo `rel`.
fn editor_de(ide: &Entity<Ide>, vcx: &mut VisualTestContext, rel: &str) -> Entity<EditorState> {
    ide.read_with(vcx, |i, _| {
        i.abas
            .iter()
            .find_map(|a| match &a.vista {
                Vista::Editor(e) if a.diff.is_none() && a.caminho == rel => Some(e.clone()),
                _ => None,
            })
            .expect("a aba do arquivo é um editor")
    })
}

/// Digita `s` no começo do editor, como o teclado.
fn digitar(ed: &Entity<EditorState>, vcx: &mut VisualTestContext, s: &str) {
    ed.update_in(vcx, |e, window, cx| {
        e.focus(window, cx);
        e.set_selected_range(0..0, cx);
    });
    vcx.simulate_input(s);
    redesenhar(vcx);
}

fn sujo(ide: &Entity<Ide>, vcx: &mut VisualTestContext, rel: &str) -> bool {
    ide.read_with(vcx, |i, _| i.abas.iter().any(|a| a.caminho == rel && a.diff.is_none() && a.sujo))
}

fn no_disco(pasta: &std::path::Path, rel: &str) -> String {
    std::fs::read_to_string(pasta.join(rel)).unwrap()
}

fn tem(vcx: &mut VisualTestContext, seletor: &str) -> bool {
    vcx.debug_bounds(Box::leak(seletor.to_string().into_boxed_str())).is_some()
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.to_string()).center();
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

#[gpui::test]
fn salvar_sozinho_depois_da_pausa(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    std::fs::write(pasta.path().join("a.txt"), "um\n").unwrap();
    let (ide, vcx) = janela(cx, pasta.path(), Preferencias { salvar_sozinho: "pausa".into(), ..Default::default() });
    abrir(&ide, vcx, "a.txt");
    let ed = editor_de(&ide, vcx, "a.txt");
    digitar(&ed, vcx, "x");
    assert!(sujo(&ide, vcx, "a.txt"));
    // logo depois da tecla, ainda não
    ide.update(vcx, |i, cx| i.salvar_sozinho_na_pausa(cx));
    redesenhar(vcx);
    assert!(sujo(&ide, vcx, "a.txt"));
    assert_eq!(no_disco(pasta.path(), "a.txt"), "um\n");
    // parado há mais que a pausa: grava
    ide.update(vcx, |i, _| i.abas.iter_mut().for_each(|a| a.mudou = Instant::now().checked_sub(Duration::from_secs(2))));
    ide.update(vcx, |i, cx| i.salvar_sozinho_na_pausa(cx));
    redesenhar(vcx);
    assert!(!sujo(&ide, vcx, "a.txt"));
    assert_eq!(no_disco(pasta.path(), "a.txt"), "xum\n");
}

#[gpui::test]
fn salvar_sozinho_ao_sair_do_editor(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    std::fs::write(pasta.path().join("a.txt"), "um\n").unwrap();
    std::fs::write(pasta.path().join("b.txt"), "dois\n").unwrap();
    let (ide, vcx) = janela(cx, pasta.path(), Preferencias { salvar_sozinho: "foco".into(), ..Default::default() });
    abrir(&ide, vcx, "a.txt");
    let ed = editor_de(&ide, vcx, "a.txt");
    digitar(&ed, vcx, "x");
    assert!(sujo(&ide, vcx, "a.txt"));
    // a pausa não conta neste modo
    ide.update(vcx, |i, _| i.abas.iter_mut().for_each(|a| a.mudou = Instant::now().checked_sub(Duration::from_secs(2))));
    ide.update(vcx, |i, cx| i.salvar_sozinho_na_pausa(cx));
    redesenhar(vcx);
    assert_eq!(no_disco(pasta.path(), "a.txt"), "um\n");
    // trocar de aba grava a que saiu
    abrir(&ide, vcx, "b.txt");
    redesenhar(vcx);
    assert!(!sujo(&ide, vcx, "a.txt"));
    assert_eq!(no_disco(pasta.path(), "a.txt"), "xum\n");
}

#[gpui::test]
fn desligado_nao_salva_sozinho(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    std::fs::write(pasta.path().join("a.txt"), "um\n").unwrap();
    std::fs::write(pasta.path().join("b.txt"), "dois\n").unwrap();
    let (ide, vcx) = janela(cx, pasta.path(), Preferencias::default());
    abrir(&ide, vcx, "a.txt");
    let ed = editor_de(&ide, vcx, "a.txt");
    digitar(&ed, vcx, "x");
    ide.update(vcx, |i, _| i.abas.iter_mut().for_each(|a| a.mudou = Instant::now().checked_sub(Duration::from_secs(2))));
    ide.update(vcx, |i, cx| i.salvar_sozinho_na_pausa(cx));
    abrir(&ide, vcx, "b.txt");
    redesenhar(vcx);
    assert!(sujo(&ide, vcx, "a.txt"));
    assert_eq!(no_disco(pasta.path(), "a.txt"), "um\n");
}

#[gpui::test]
fn historico_local_guarda_compara_e_restaura(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    std::fs::write(pasta.path().join("a.txt"), "um\n").unwrap();
    let (ide, vcx) = janela(cx, pasta.path(), Preferencias::default());
    abrir(&ide, vcx, "a.txt");
    let ed = editor_de(&ide, vcx, "a.txt");
    digitar(&ed, vcx, "x");
    // o Ctrl+S (sem formatar ao salvar)
    ide.update_in(vcx, |i, window, cx| i.salvar_com_formatar(window, cx));
    redesenhar(vcx);
    assert_eq!(no_disco(pasta.path(), "a.txt"), "xum\n");
    // a lista: a versão salva e a de antes (a do disco quando abriu), da mais nova para a mais velha
    ide.update(vcx, |i, cx| i.abrir_historico_local("a.txt", cx));
    redesenhar(vcx);
    assert!(tem(vcx, "ide-historico-local"));
    let origens = ide.read_with(vcx, |i, _| i.historico_aberto.as_ref().unwrap().entradas.iter().map(|e| e.origem).collect::<Vec<_>>());
    assert_eq!(origens, [crate::ide::historico_local::Origem::Salvo, crate::ide::historico_local::Origem::Antes]);
    assert!(tem(vcx, "versao:1") && !tem(vcx, "versao:2"));
    // clicar compara com o de agora, numa aba de diferença
    clicar(vcx, "versao:1");
    let ativa = ide.read_with(vcx, |i, _| i.ativas[0].clone()).unwrap_or_default();
    assert!(ativa.starts_with("historico:") && ativa.ends_with(":a.txt"), "{ativa}");
    assert!(ide.read_with(vcx, |i, _| i.historico_aberto.is_none()));
    // restaurar a de antes: o editor volta a ela e o arquivo é salvo
    ide.update(vcx, |i, cx| i.abrir_historico_local("a.txt", cx));
    redesenhar(vcx);
    clicar(vcx, "restaurar:1");
    redesenhar(vcx);
    assert_eq!(ed.read_with(vcx, |e, _| e.value().to_string()), "um\n");
    assert_eq!(no_disco(pasta.path(), "a.txt"), "um\n");
    assert!(!sujo(&ide, vcx, "a.txt"));
    // e a restaurada entra no histórico
    ide.update(vcx, |i, cx| i.abrir_historico_local("a.txt", cx));
    let primeira = ide.read_with(vcx, |i, _| i.historico_aberto.as_ref().unwrap().entradas.first().map(|e| e.origem));
    assert_eq!(primeira, Some(crate::ide::historico_local::Origem::Restaurado));
    // Esc fecha a lista
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert!(!tem(vcx, "ide-historico-local"));
}

const MARKDOWN: &str = "# Um\ntexto\n## Dois\nmais\n# Três\nfim\n";

#[gpui::test]
fn ctrl_shift_o_vai_aos_titulos_do_markdown(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    std::fs::write(pasta.path().join("notas.md"), MARKDOWN).unwrap();
    let (ide, vcx) = janela(cx, pasta.path(), Preferencias::default());
    abrir(&ide, vcx, "notas.md");
    let ed = editor_de(&ide, vcx, "notas.md");
    ed.update_in(vcx, |e, window, cx| e.focus(window, cx));
    vcx.simulate_keystrokes("ctrl-shift-o");
    redesenhar(vcx);
    // a busca rápida abre com "@" e os três títulos, na ordem do arquivo
    assert!(tem(vcx, "simbolo:0") && tem(vcx, "simbolo:2") && !tem(vcx, "simbolo:3"));
    let campo = ide.read_with(vcx, |i, _| i.busca.as_ref().map(|b| b.campo.clone())).expect("a busca rápida abriu");
    assert_eq!(campo.read_with(vcx, |c, _| c.value().to_string()), "@");
    // filtra pelo nome
    campo.update_in(vcx, |c, window, cx| c.set_value("@dois", window, cx));
    redesenhar(vcx);
    assert!(tem(vcx, "simbolo:0") && !tem(vcx, "simbolo:1"));
    // Enter leva o cursor ao título
    campo.update_in(vcx, |_, _, cx| cx.emit(InputEvent::PressEnter { shift: false, secondary: false }));
    redesenhar(vcx);
    assert!(ide.read_with(vcx, |i, _| i.busca.is_none()));
    let ini = MARKDOWN.find("## Dois").unwrap();
    let cursor = ed.read_with(vcx, |e, _| e.selected_range().start);
    assert!((ini..ini + "## Dois".len()).contains(&cursor), "o cursor em {cursor}");
    // a trilha mostra o arquivo e os títulos em volta do cursor (Um › Dois)
    redesenhar(vcx);
    assert!(tem(vcx, "ide-trilha") && tem(vcx, "trilha:0"));
    assert!(tem(vcx, "trilha-simbolo:0") && tem(vcx, "trilha-simbolo:1") && !tem(vcx, "trilha-simbolo:2"));
}

#[gpui::test]
fn minimapa_e_linhas_presas(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let longo: String = std::iter::once("# Começo\n".to_string()).chain((1..=300).map(|n| format!("linha {n}\n"))).collect();
    std::fs::write(pasta.path().join("longo.md"), &longo).unwrap();
    let (ide, vcx) = janela(cx, pasta.path(), Preferencias::default());
    abrir(&ide, vcx, "longo.md");
    redesenhar(vcx);
    assert!(tem(vcx, "ide-minimapa"));
    // no alto, nada preso
    assert!(!tem(vcx, "ide-linhas-presas"));
    // rolado para o meio da seção: o título fica preso no alto
    let ed = editor_de(&ide, vcx, "longo.md");
    ide.update_in(vcx, |i, window, cx| i.levar_a_linha(&ed, 200, 1, window, cx));
    redesenhar(vcx);
    redesenhar(vcx);
    assert!(tem(vcx, "ide-linhas-presas") && tem(vcx, "presa:0"));
    // clicar na linha presa leva a ela
    clicar(vcx, "presa:0");
    let cursor = ed.read_with(vcx, |e, _| e.selected_range().start);
    assert!(cursor < "# Começo\n".len(), "o cursor em {cursor}");
}

#[gpui::test]
fn minimapa_e_linhas_presas_desligados(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let longo: String = std::iter::once("# Começo\n".to_string()).chain((1..=300).map(|n| format!("linha {n}\n"))).collect();
    std::fs::write(pasta.path().join("longo.md"), &longo).unwrap();
    let (ide, vcx) = janela(cx, pasta.path(), Preferencias { minimapa: false, linhas_presas: false, ..Default::default() });
    abrir(&ide, vcx, "longo.md");
    let ed = editor_de(&ide, vcx, "longo.md");
    ide.update_in(vcx, |i, window, cx| i.levar_a_linha(&ed, 200, 1, window, cx));
    redesenhar(vcx);
    redesenhar(vcx);
    assert!(!tem(vcx, "ide-minimapa") && !tem(vcx, "ide-linhas-presas"));
}
