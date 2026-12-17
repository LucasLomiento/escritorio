//! A busca no terminal (Ctrl+F) na janela inteira (a principal, com a IDE e o painel de baixo): as teclas entram na janela de teste da GPUI pelo mesmo caminho das do sistema.

use super::testes_arrasto::snapshot;
use super::*;
use crate::ide::testes_arrasto::{pasta_com, preparar, redesenhar};
use gpui::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::rc::Rc;
use terminal::{EventoTerminal, TerminalView};

/// A janela principal com o escritório dado, a IDE da sala aberta e as sessões abrindo no painel de baixo.
fn janela(cx: &mut TestAppContext, snap: OfficeSnapshot) -> (Entity<Principal>, &mut VisualTestContext) {
    preparar(cx);
    cx.update(|cx| crate::preferencias::Preferencias::mudar(cx, |p| p.mudar_lugar(Lugar::Embaixo)));
    let fora: Rc<RefCell<Option<Entity<Principal>>>> = Default::default();
    let guarda = fora.clone();
    let primeiro = snap.agents.first().map(|a| a.id.clone());
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let esc = crate::escritorio::Escritorio::de_teste(snap, cx);
        let p = cx.new(|cx| Principal::novo(esc, window, cx));
        *guarda.borrow_mut() = Some(p.clone());
        gpui_kit::base::Root::new(p, window, cx)
    });
    let p = fora.borrow().clone().unwrap();
    p.update(vcx, |p, cx| {
        // o interface.json da pasta de dados é de todos os testes (rodam juntos): nada do painel guardado vale aqui
        p.painel.update(cx, |c, _| {
            c.painel.clear();
        });
        p.terminal_separado = false;
        p.selecionado = primeiro;
        p.abrir_ide_do_selecionado(cx);
        p.selecionado = None;
    });
    redesenhar(vcx);
    (p, vcx)
}

/// Um terminal sem processo com o texto dado na tela; o que ele mandaria ao programa fica guardado.
fn terminal(vcx: &mut VisualTestContext, tela: &[u8]) -> (Entity<TerminalView>, Rc<RefCell<Vec<String>>>) {
    vcx.update(|_, cx| {
        let enviado: Rc<RefCell<Vec<String>>> = Default::default();
        let t = cx.new(|cx| {
            let mut v = TerminalView::new(cx, crate::terminal_ui::cores(crate::tema::Tema::global(cx)));
            v.alimentar(tela, cx);
            v
        });
        let e = enviado.clone();
        cx.subscribe(&t, move |_, ev: &EventoTerminal, _| {
            if let EventoTerminal::Entrada(s) = ev {
                e.borrow_mut().push(s.clone());
            }
        })
        .detach();
        (t, enviado)
    })
}

fn focar(t: &Entity<TerminalView>, vcx: &mut VisualTestContext) {
    t.update_in(vcx, |t, window, cx| t.focar(window, cx));
    redesenhar(vcx);
}

fn focado(t: &Entity<TerminalView>, vcx: &mut VisualTestContext) -> bool {
    vcx.update(|window, cx| gpui::Focusable::focus_handle(t.read(cx), cx).is_focused(window))
}

fn teclas(vcx: &mut VisualTestContext, k: &str) {
    vcx.simulate_keystrokes(k);
    redesenhar(vcx);
}

#[gpui::test]
fn ctrl_f_busca_no_terminal_da_sessao(cx: &mut TestAppContext) {
    let pasta = pasta_com(&["a.txt"]);
    let (p, vcx) = janela(cx, snapshot(pasta.path(), &["a"]));
    p.update(vcx, |p, cx| p.abrir_agente("a".into(), Some(Lugar::Embaixo), cx));
    redesenhar(vcx);
    let (t, enviado) = terminal(vcx, b"erro 1\r\nok\r\nerro 2\r\n$ ");
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.update(vcx, |c, _| c.por_terminal_de_teste("p-a".into(), t.clone()));
    redesenhar(vcx);
    focar(&t, vcx);

    teclas(vcx, "ctrl-f");
    assert!(t.read_with(vcx, |t, _| t.busca_aberta()), "o Ctrl+F abre a caixa da busca do terminal");
    assert!(!focado(&t, vcx), "o foco vai para o campo da caixa");
    vcx.simulate_input("erro");
    redesenhar(vcx);
    // começa pelo mais recente (o de baixo); o Enter sobe, o Shift+Enter desce, e os dois dão a volta
    assert_eq!(t.read_with(vcx, |t, _| t.contagem_busca()), Some((1, 2, false)));
    teclas(vcx, "enter");
    assert_eq!(t.read_with(vcx, |t, _| t.contagem_busca()), Some((2, 2, false)));
    teclas(vcx, "enter");
    assert_eq!(t.read_with(vcx, |t, _| t.contagem_busca()), Some((1, 2, false)));
    teclas(vcx, "shift-enter");
    assert_eq!(t.read_with(vcx, |t, _| t.contagem_busca()), Some((2, 2, false)));
    // um texto que não está na tela: "Sem resultados"
    vcx.simulate_input("x");
    redesenhar(vcx);
    assert_eq!(t.read_with(vcx, |t, _| t.contagem_busca()), None);
    // nada foi para o programa: nem o ^F, nem o texto da caixa, nem os Enter
    assert!(enviado.borrow().is_empty(), "{:?}", enviado.borrow());

    teclas(vcx, "escape");
    assert!(!t.read_with(vcx, |t, _| t.busca_aberta()), "o Esc fecha a caixa");
    assert!(focado(&t, vcx), "e devolve o foco ao terminal");
    // com a caixa fechada, as teclas voltam ao programa
    teclas(vcx, "escape");
    assert_eq!(enviado.borrow().as_slice(), ["\x1b"]);
}

/// A tela do Claude Code com a caixa de digitar entre as duas réguas (a parte viva) e a conversa em cima.
fn tela_do_claude() -> Vec<u8> {
    let regua = "─".repeat(30);
    format!("\x1b[?1049h● Achei o erro.\r\n\r\n❯ conserte\r\n\r\n{regua}\r\n❯ \r\n{regua}\r\n  ⏵⏵ auto mode on").into_bytes()
}

#[gpui::test]
fn ctrl_f_na_tela_do_claude(cx: &mut TestAppContext) {
    let pasta = pasta_com(&["a.txt"]);
    let (p, vcx) = janela(cx, snapshot(pasta.path(), &["a"]));
    p.update(vcx, |p, cx| p.abrir_agente("a".into(), Some(Lugar::Embaixo), cx));
    redesenhar(vcx);
    let (claude, enviado) = terminal(vcx, &tela_do_claude());
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.update(vcx, |c, _| c.por_terminal_de_teste("p-a".into(), claude.clone()));
    redesenhar(vcx);
    focar(&claude, vcx);

    // "Tudo": a tela inteira do Claude, e o Ctrl+F busca nela
    teclas(vcx, "ctrl-f");
    assert!(claude.read_with(vcx, |t, _| t.busca_aberta()));
    vcx.simulate_input("erro");
    redesenhar(vcx);
    assert_eq!(claude.read_with(vcx, |t, _| t.contagem_busca()), Some((1, 1, false)));
    teclas(vcx, "escape");
    assert!(!claude.read_with(vcx, |t, _| t.busca_aberta()));

    // com um filtro, a tela mostra só a parte viva e a conversa filtrada fica por cima: o Ctrl+F busca na conversa
    painel.update(vcx, |c, cx| c.filtrar_de_teste(cx));
    redesenhar(vcx);
    focar(&claude, vcx);
    teclas(vcx, "ctrl-f");
    assert!(!claude.read_with(vcx, |t, _| t.busca_aberta()), "a busca do terminal não abre sobre a parte viva");
    assert!(painel.read_with(vcx, |c, _| c.busca_aberta_de_teste()), "a da conversa abre");
    teclas(vcx, "escape");
    assert!(!painel.read_with(vcx, |c, _| c.busca_aberta_de_teste()));
    assert!(focado(&claude, vcx), "o Esc devolve o foco ao Claude");
    // o Claude não recebeu o ^F
    assert!(!enviado.borrow().iter().any(|s| s.contains('\x06')), "{:?}", enviado.borrow());
}
