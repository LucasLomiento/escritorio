//! O terminal comum do painel de baixo (`conversa/shells.rs`), pela janela de teste da GPUI com o mouse: a aba dele ao
//! lado das sessões do Claude, trocar de uma para outra, o "+" e o "×" que o encerra; a pasta em que ele abre.

use super::testes_arrasto::{abas_do_painel, abrir_agente, janela, onde, por_terminal, snapshot};
use super::*;
use crate::ide::testes_arrasto::{caixa, pasta_com, redesenhar};
use crate::painel::Aba;
use gpui::{TestAppContext, VisualTestContext};

/// Um terminal comum (sem processo) no painel, à vista.
fn por_shell(c: &Entity<crate::conversa::Conversa>, vcx: &mut VisualTestContext, id: &str) {
    let id = id.to_string();
    vcx.update(|_, cx| {
        let t = cx.new(|cx| {
            let mut v = terminal::TerminalView::new(cx, crate::terminal_ui::cores(crate::tema::Tema::global(cx)));
            v.alimentar(b"PS C:\\projeto> ", cx);
            v
        });
        c.update(cx, |c, cx| c.por_shell_de_teste(id, t, cx));
    });
    redesenhar(vcx);
}

fn clicar(vcx: &mut VisualTestContext, seletor: &'static str) {
    let b = caixa(vcx, seletor.into()).center();
    vcx.simulate_click(b, gpui::Modifiers::none());
    redesenhar(vcx);
}

fn ativa(c: &Entity<crate::conversa::Conversa>, vcx: &mut VisualTestContext) -> Option<Aba> {
    c.read_with(vcx, |c, _| c.aba_ativa())
}

#[test]
fn terminal_comum_ao_lado_da_sessao_no_painel() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Embaixo);
    abrir_agente(&p, vcx, "ag1", None);
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    por_terminal(&painel, vcx, "p-ag1");
    // o "+" fica na barra do painel
    assert!(vcx.debug_bounds("painel-novo-terminal").is_some());
    por_shell(&painel, vcx, "s1");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag1".into()), Aba::Shell("s1".into())]);
    assert_eq!(ativa(&painel, vcx), Some(Aba::Shell("s1".into())));
    assert!(vcx.debug_bounds("painel-shell").is_some(), "o terminal comum à vista");
    // a aba da sessão traz o Claude de volta; a do terminal, o terminal
    clicar(vcx, "painel-aba:conversa:ag1");
    assert_eq!(ativa(&painel, vcx), Some(Aba::Claude("ag1".into())));
    assert!(vcx.debug_bounds("painel-shell").is_none());
    clicar(vcx, "painel-aba:shell:s1");
    assert_eq!(ativa(&painel, vcx), Some(Aba::Shell("s1".into())));
    // o "×" encerra o terminal: a aba sai e a sessão do Claude volta à vista, no painel
    clicar(vcx, "fechar-shell:s1");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag1".into())]);
    assert_eq!(ativa(&painel, vcx), Some(Aba::Claude("ag1".into())));
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Embaixo));
    assert!(p.read_with(vcx, |p, _| p.painel_aberto));
}

#[test]
fn so_o_terminal_comum_fechar_fecha_o_painel_e_ctrl_j_reabre_com_ele() {
    let pasta = pasta_com(&[]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &[]), Lugar::Editor);
    p.update_in(vcx, |p, window, cx| p.alternar_painel(window, cx));
    redesenhar(vcx);
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    por_shell(&painel, vcx, "s1");
    // Ctrl+J fecha e reabre com o mesmo terminal (não abre outro)
    p.update_in(vcx, |p, window, cx| p.alternar_painel(window, cx));
    p.update_in(vcx, |p, window, cx| p.alternar_painel(window, cx));
    redesenhar(vcx);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("s1".into())]);
    assert!(vcx.debug_bounds("painel-shell").is_some());
    // o último terminal fechado fecha o painel
    clicar(vcx, "fechar-shell:s1");
    assert!(abas_do_painel(&p, vcx).is_empty());
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
}

#[test]
fn o_terminal_novo_abre_na_pasta_do_projeto_aberto_na_ide() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Embaixo);
    let (cwd, _) = p.read_with(vcx, |p, cx| p.pasta_do_projeto(cx));
    assert_eq!(std::path::Path::new(&cwd), pasta.path());
    // sem IDE nem agente escolhido: a pasta pessoal
    p.update(vcx, |p, _| {
        p.ide = None;
        p.selecionado = None;
    });
    let (cwd, conta) = p.read_with(vcx, |p, cx| p.pasta_do_projeto(cx));
    assert_eq!(cwd, nucleo::caminhos::casa());
    assert_eq!(conta, None);
}
