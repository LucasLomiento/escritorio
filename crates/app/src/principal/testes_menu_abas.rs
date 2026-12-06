//! O "+" do painel e o botão direito nas abas (do painel e do editor), com o mouse e o teclado de verdade: os eventos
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

/// O escritório com os agentes e um terminal comum (`sh1`, vivo, na mesma pasta), sem processo nenhum.
fn com_shell(raiz: &std::path::Path, agentes: &[&str]) -> OfficeSnapshot {
    let mut s = snapshot(raiz, agentes);
    s.ptys.push(
        serde_json::from_value(serde_json::json!({
            "id": "sh1", "agentId": "shell:1", "shell": true, "cwd": raiz.to_string_lossy(), "resumed": null, "fromAgent": null,
            "forkedFrom": null, "exitedAt": null, "exitCode": null
        }))
        .unwrap(),
    );
    s
}

fn rotulos(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Option<Vec<String>> {
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.read_with(vcx, |c, _| c.rotulos_do_menu())
}

#[test]
fn mais_do_painel_fica_a_vista_com_muitas_abas_e_a_barra_cheia() {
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
    for b in ["painel-novo-shell", "painel-escolher-shell"] {
        let c = caixa(vcx, b.into());
        assert!(c.left() >= alca.left() && c.right() <= alca.right(), "{b} cortado: {c:?} fora de {alca:?}");
        assert!(c.size.width >= gpui::px(16.), "{b} estreito demais: {c:?}");
    }
    // logo à direita das abas (que encolhem e cortam o que não cabe, sem cobrir o "+")
    let faixa = caixa(vcx, "painel-faixa".into());
    let mais = caixa(vcx, "painel-novo-shell".into());
    assert!(mais.left() >= faixa.right() && faixa.right() > caixa(vcx, "painel-aba:conversa:ag1".into()).right(), "o + fica à direita das abas");
    // a setinha abre o menu dos shells deste computador (o que houver; sem nenhum, o aviso)
    clicar(vcx, "painel-escolher-shell");
    assert!(rotulos(&p, vcx).is_some_and(|v| !v.is_empty()));
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert_eq!(rotulos(&p, vcx), None);
}

#[test]
fn botao_direito_na_aba_do_terminal_renomeia_e_fecha_as_outras() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, com_shell(pasta.path(), &["ag1", "ag2"]), Lugar::Embaixo);
    abrir_agente(&p, vcx, "ag1", None);
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.update(vcx, |c, _| c.painel.push(Aba::Shell("sh1".into())));
    abrir_agente(&p, vcx, "ag2", None);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag1".into()), Aba::Shell("sh1".into()), Aba::Claude("ag2".into())]);

    // o terminal no meio: os de fechar todos (sem a tela dele aqui, sem "Limpar terminal")
    clique_direito(vcx, "painel-aba:shell:sh1");
    assert_eq!(
        rotulos(&p, vcx).unwrap(),
        ["Renomear…", "Mudar cor…", "Mudar ícone…", "Copiar caminho da pasta", "Fechar", "Fechar as outras", "Fechar as da direita", "Fechar todos os terminais"]
    );
    // Esc fecha o menu
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert_eq!(rotulos(&p, vcx), None);

    // Renomear…: o nome vira um campo; Enter guarda (e fica guardado com as abas do painel)
    clique_direito(vcx, "painel-aba:shell:sh1");
    clicar(vcx, "menu:Renomear…");
    assert!(vcx.debug_bounds("painel-renomear").is_some(), "o campo aparece na aba");
    vcx.simulate_input("servidor");
    vcx.simulate_keystrokes("enter");
    redesenhar(vcx);
    assert!(vcx.debug_bounds("painel-renomear").is_none());
    assert_eq!(painel.read_with(vcx, |c, _| c.nomes_shell.get("sh1").cloned()), Some("servidor".into()));
    assert_eq!(p.read_with(vcx, |p, _| p.nomes_salvos.get("sh1").cloned()), Some("servidor".into()));
    // Esc no campo desiste
    clique_direito(vcx, "painel-aba:shell:sh1");
    clicar(vcx, "menu:Renomear…");
    vcx.simulate_input("outro");
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert_eq!(painel.read_with(vcx, |c, _| c.nomes_shell.get("sh1").cloned()), Some("servidor".into()));

    // a aba de uma sessão do Claude no painel: as opções da sessão
    clique_direito(vcx, "painel-aba:conversa:ag1");
    let v = rotulos(&p, vcx).unwrap();
    for o in ["Mover para: Aba do editor", "Mover para: Janela solta", "Abrir na conversa", "Bifurcar conversa", "Encerrar sessão", "Copiar id da sessão", "Revelar no escritório", "Fechar aba", "Fechar as outras abas"] {
        assert!(v.iter().any(|x| x == o), "sem {o} em {v:?}");
    }
    assert!(!v.iter().any(|x| x == "Continuar conversa"), "rodando: sem Continuar");
    // Encerrar pede o segundo clique, no mesmo menu
    clicar(vcx, "menu:Encerrar sessão");
    assert!(rotulos(&p, vcx).unwrap().iter().any(|x| x == "Confirmar: encerrar a sessão"));
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);

    // Revelar no escritório: o agente selecionado, com o painel dele
    clique_direito(vcx, "painel-aba:conversa:ag1");
    clicar(vcx, "menu:Revelar no escritório");
    assert!(p.read_with(vcx, |p, _| p.selecionado.as_deref() == Some("ag1") && p.gaveta.as_deref() == Some("ag1") && p.lateral_aberta));

    // Fechar as outras (no terminal): as sessões saem do painel (continuam rodando), o terminal fica à vista
    clique_direito(vcx, "painel-aba:shell:sh1");
    clicar(vcx, "menu:Fechar as outras");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("sh1".into())]);
    // (sem processo no teste, o terminal não tem tela para aparecer; a sessão à vista é que saiu)
    assert_eq!(painel.read_with(vcx, |c, _| c.agente_id.clone()), None);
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
