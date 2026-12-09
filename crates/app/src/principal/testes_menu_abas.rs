//! As abas do painel na barra cheia e o botão direito nas abas (do painel e do editor), com o mouse e o teclado de verdade: os eventos
//! entram na janela de teste da GPUI como entrariam do sistema.

use super::testes_arrasto::{abas_do_painel, abrir_agente, ide_de, janela, onde, por_terminal, snapshot};
use super::*;
use crate::ide::testes_arrasto::{abrir, caixa, grupo_de, pasta_com, redesenhar};
use crate::painel::Aba;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

fn clique_direito(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    let nada = Modifiers::none();
    vcx.simulate_mouse_move(p, None, nada);
    vcx.simulate_mouse_down(p, MouseButton::Right, nada);
    vcx.simulate_mouse_up(p, MouseButton::Right, nada);
    redesenhar(vcx);
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn rotulos(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Option<Vec<String>> {
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.read_with(vcx, |c, _| c.rotulos_do_menu())
}

#[test]
fn abas_do_painel_cabem_na_barra_cheia() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let agentes = ["ag1", "ag2", "ag3", "ag4", "ag5"];
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &agentes), Lugar::Embaixo);
    vcx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(760.)));
    for a in agentes {
        abrir_agente(&p, vcx, a, None);
    }
    // a sessão à vista com a tela do Claude: a barra ganha Bifurcar, Abrir na conversa e Encerrar
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    por_terminal(&painel, vcx, "p-ag5");
    redesenhar(vcx);
    let alca = caixa(vcx, "alca".into());
    let faixa = caixa(vcx, "painel-faixa".into());
    assert!(faixa.left() >= alca.left() && faixa.right() <= alca.right(), "a faixa sai da barra: {faixa:?} fora de {alca:?}");
    // a aba à vista aparece na faixa, mesmo com as outras cortadas
    let ativa = caixa(vcx, "painel-aba:conversa:ag5".into());
    assert!(ativa.left() >= faixa.left() && ativa.left() < faixa.right(), "a aba à vista fora da faixa: {ativa:?} em {faixa:?}");
}

#[test]
fn botao_direito_na_aba_da_sessao_do_painel() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Embaixo);
    abrir_agente(&p, vcx, "ag1", None);
    abrir_agente(&p, vcx, "ag2", None);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag1".into()), Aba::Claude("ag2".into())]);

    // a aba de uma sessão do Claude no painel: as opções da sessão
    clique_direito(vcx, "painel-aba:conversa:ag1");
    let v = rotulos(&p, vcx).unwrap();
    for o in ["Mover para: Aba do editor", "Mover para: Janela solta", "Abrir na conversa", "Bifurcar conversa", "Encerrar sessão", "Copiar id da sessão", "Revelar no escritório", "Fechar aba", "Fechar as outras abas"] {
        assert!(v.iter().any(|x| x == o), "sem {o} em {v:?}");
    }
    assert!(!v.iter().any(|x| x == "Continuar conversa"), "rodando: sem Continuar");
    // Esc fecha o menu
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert_eq!(rotulos(&p, vcx), None);
    // Encerrar pede o segundo clique, no mesmo menu
    clique_direito(vcx, "painel-aba:conversa:ag1");
    clicar(vcx, "menu:Encerrar sessão");
    assert!(rotulos(&p, vcx).unwrap().iter().any(|x| x == "Confirmar: encerrar a sessão"));
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);

    // Revelar no escritório: o agente selecionado, com o painel dele
    clique_direito(vcx, "painel-aba:conversa:ag1");
    clicar(vcx, "menu:Revelar no escritório");
    assert!(p.read_with(vcx, |p, _| p.selecionado.as_deref() == Some("ag1") && p.gaveta.as_deref() == Some("ag1") && p.lateral_aberta));

    // Fechar as outras abas: a outra sessão sai do painel (continua rodando)
    clique_direito(vcx, "painel-aba:conversa:ag2");
    clicar(vcx, "menu:Fechar as outras abas");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag2".into())]);
    assert!(p.read_with(vcx, |p, cx| p.escritorio.read(cx).snapshot.agents.len()) == 2);
}

#[test]
fn botao_direito_na_aba_da_conversa_do_editor() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir_agente(&p, vcx, "ag1", None);
    abrir_agente(&p, vcx, "ag2", None);
    clique_direito(vcx, "aba:conversa:ag1:0");
    let v = ide.read_with(vcx, |i, _| i.rotulos_do_menu()).expect("o menu abre");
    assert_eq!(
        v,
        [
            "Mover para: Painel de baixo",
            "Mover para: Janela solta",
            "Abrir na conversa",
            "Renomear sessão…",
            "Bifurcar conversa",
            "Encerrar sessão",
            "Copiar id da sessão",
            "Revelar no escritório",
            "Fechar aba",
            "Fechar as outras abas",
        ]
    );
    // Encerrar: o menu volta pedindo a confirmação
    clicar(vcx, "menu:Encerrar sessão");
    assert!(ide.read_with(vcx, |i, _| i.rotulos_do_menu()).is_some_and(|v| v.iter().any(|x| x == "Confirmar: encerrar a sessão")));
    // Renomear sessão…: o campo de renomear da barra lateral
    clique_direito(vcx, "aba:conversa:ag1:0");
    clicar(vcx, "menu:Renomear sessão…");
    assert!(p.read_with(vcx, |p, _| p.form.is_some()));
    p.update(vcx, |p, cx| {
        p.form = None;
        cx.notify();
    });
    redesenhar(vcx);
    // Fechar as outras abas: o arquivo e a outra conversa saem do grupo (a sessão dela continua)
    clique_direito(vcx, "aba:conversa:ag1:0");
    clicar(vcx, "menu:Fechar as outras abas");
    assert!(grupo_de(&ide, vcx, "arquivo:a.txt").is_empty() && grupo_de(&ide, vcx, "conversa:ag2").is_empty());
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![0]);
    assert_eq!(onde(&p, vcx, "ag2"), None);
    // Mover para: Painel de baixo
    clique_direito(vcx, "aba:conversa:ag1:0");
    clicar(vcx, "menu:Mover para: Painel de baixo");
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Embaixo));
    assert!(grupo_de(&ide, vcx, "conversa:ag1").is_empty());
}

#[test]
fn mais_da_barra_tem_as_acoes_da_sessao_e_o_terminal_fica_ao_lado() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Embaixo);
    abrir_agente(&p, vcx, "ag1", None);
    // na barra, o terminal do sistema e o "⋯"; Bifurcar e Encerrar foram para o menu
    assert!(vcx.debug_bounds("barra-terminal-externo").is_some(), "o botão do terminal do sistema");
    clicar(vcx, "barra-mais");
    let v = rotulos(&p, vcx).unwrap();
    for o in ["Mover para: Aba do editor", "Mover para: Janela solta", "Bifurcar conversa", "Encerrar sessão", "Revelar no escritório"] {
        assert!(v.iter().any(|x| x == o), "sem {o} em {v:?}");
    }
    assert!(!v.iter().any(|x| x.starts_with("Fechar")), "as de fechar abas ficam no botão direito da aba: {v:?}");
    // Encerrar pede o segundo clique, no mesmo menu
    clicar(vcx, "menu:Encerrar sessão");
    assert!(rotulos(&p, vcx).unwrap().iter().any(|x| x == "Confirmar: encerrar a sessão"));
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert_eq!(rotulos(&p, vcx), None);
}
