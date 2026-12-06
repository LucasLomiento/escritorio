//! Os terminais divididos lado a lado no painel, o painel maximizado e a faixa das abas que rola, com o mouse e o
//! teclado de verdade (os eventos entram na janela de teste da GPUI como entrariam do sistema). Os terminais nascem sem
//! processo (`Conversa::shells_de_teste`).

use super::testes_arrasto::{abas_do_painel, abrir_agente, janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{arrastar, caixa, pasta_com, redesenhar};
use crate::painel::Aba;
use gpui::{Modifiers, MouseButton, Point, TestAppContext, VisualTestContext};

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    clicar_em(vcx, p);
}

fn clicar_em(vcx: &mut VisualTestContext, p: Point<gpui::Pixels>) {
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn clique_direito(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    let nada = Modifiers::none();
    vcx.simulate_mouse_move(p, None, nada);
    vcx.simulate_mouse_down(p, MouseButton::Right, nada);
    vcx.simulate_mouse_up(p, MouseButton::Right, nada);
    redesenhar(vcx);
}

fn clique_duplo(vcx: &mut VisualTestContext, p: Point<gpui::Pixels>) {
    let m = Modifiers::none();
    vcx.simulate_mouse_move(p, None, m);
    for n in 1..=2 {
        vcx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position: p, modifiers: m, click_count: n, first_mouse: false });
        vcx.simulate_event(gpui::MouseUpEvent { button: MouseButton::Left, position: p, modifiers: m, click_count: n });
    }
    redesenhar(vcx);
}

/// A janela com o painel aberto pelo Ctrl+J: um terminal comum (`teste-1`) na pasta do projeto, com o teclado nele.
fn com_painel<'a>(cx: &'a mut TestAppContext, raiz: &std::path::Path) -> (Entity<Principal>, Entity<crate::conversa::Conversa>, &'a mut VisualTestContext) {
    let (p, vcx) = janela(cx, snapshot(raiz, &["ag1"]), Lugar::Embaixo);
    vcx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.update(vcx, |c, _| c.shells_de_teste = Some(0));
    vcx.simulate_keystrokes("ctrl-j");
    redesenhar(vcx);
    assert!(p.read_with(vcx, |p, _| p.painel_aberto));
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into())]);
    (p, painel, vcx)
}

fn grupos(c: &Entity<crate::conversa::Conversa>, vcx: &mut VisualTestContext) -> Vec<Vec<String>> {
    c.read_with(vcx, |c, _| c.divisoes.iter().map(|d| d.terminais.clone()).collect())
}

fn ativo(c: &Entity<crate::conversa::Conversa>, vcx: &mut VisualTestContext) -> Option<String> {
    c.read_with(vcx, |c, _| c.shell_ativo())
}

#[test]
fn dividir_pelo_botao_pelo_menu_e_pelo_atalho_e_fechar_um_de_cada_vez() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel(&mut cx, pasta.path());

    // o botão ao lado do "+": outro terminal ao lado, na mesma aba, ativo
    clicar(vcx, "painel-dividir");
    assert_eq!(grupos(&painel, vcx), vec![vec!["teste-1".to_string(), "teste-2".into()]]);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into())], "uma aba só, a do grupo");
    assert_eq!(ativo(&painel, vcx).as_deref(), Some("teste-2"));
    assert!(vcx.debug_bounds("painel-grupo:teste-1").is_some(), "a aba mostra que é um grupo");
    let (t1, t2) = (caixa(vcx, "painel-terminal:teste-1".into()), caixa(vcx, "painel-terminal:teste-2".into()));
    assert!(t1.right() <= t2.left() && (t1.size.width - t2.size.width).abs() < gpui::px(2.), "lado a lado, meio a meio: {t1:?} {t2:?}");
    assert!(vcx.debug_bounds("painel-divisoria:0").is_some());
    // a pasta do terminal novo é a do ativo
    assert_eq!(p.read_with(vcx, |p, _| p.divisoes_salvas.len()), 1, "o grupo fica guardado com as abas");

    // o clique num terminal o faz ativo (e o teclado vai para ele)
    clicar(vcx, "painel-terminal:teste-1");
    assert_eq!(ativo(&painel, vcx).as_deref(), Some("teste-1"));
    assert!(vcx.update(|w, cx| painel.read(cx).terminal_em_foco(w, cx)));

    // Ctrl+Shift+5 com o teclado no terminal: o novo entra logo à direita do ativo
    vcx.simulate_keystrokes("ctrl-shift-5");
    redesenhar(vcx);
    assert_eq!(grupos(&painel, vcx), vec![vec!["teste-1".to_string(), "teste-3".into(), "teste-2".into()]]);
    assert_eq!(ativo(&painel, vcx).as_deref(), Some("teste-3"));

    // "Dividir terminal" no botão direito da aba (vale para o ativo dela)
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Dividir terminal");
    assert_eq!(grupos(&painel, vcx), vec![vec!["teste-1".to_string(), "teste-3".into(), "teste-4".into(), "teste-2".into()]]);

    // "Fechar" no menu da aba dividida fecha só o ativo; o da esquerda fica ativo
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Fechar");
    assert_eq!(grupos(&painel, vcx), vec![vec!["teste-1".to_string(), "teste-3".into(), "teste-2".into()]]);
    assert_eq!(ativo(&painel, vcx).as_deref(), Some("teste-3"));
    // o primeiro fecha: a aba passa ao vizinho, no mesmo lugar
    clicar(vcx, "painel-terminal:teste-1");
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Fechar");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-3".into())]);
    assert_eq!(grupos(&painel, vcx), vec![vec!["teste-3".to_string(), "teste-2".into()]]);
    // sobra um: a aba volta a ser a de um terminal só
    clicar(vcx, "painel-terminal:teste-2");
    clique_direito(vcx, "painel-aba:shell:teste-3");
    clicar(vcx, "menu:Fechar");
    assert!(grupos(&painel, vcx).is_empty());
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-3".into())]);
    assert!(vcx.debug_bounds("painel-grupo:teste-3").is_none() && vcx.debug_bounds("painel-divisoria:0").is_none());
    // o último fechado fecha a aba (e o painel, sem nenhuma)
    clique_direito(vcx, "painel-aba:shell:teste-3");
    clicar(vcx, "menu:Fechar");
    assert!(abas_do_painel(&p, vcx).is_empty());
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
}

#[test]
fn a_sessao_do_claude_nao_se_divide() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel(&mut cx, pasta.path());
    abrir_agente(&p, vcx, "ag1", None);
    assert_eq!(painel.read_with(vcx, |c, _| c.shell_para_dividir()), None);
    clicar(vcx, "painel-dividir");
    assert!(grupos(&painel, vcx).is_empty());
    assert_eq!(abas_do_painel(&p, vcx).len(), 2);
}

#[test]
fn arrastar_a_divisoria_muda_a_largura_e_a_grade_dos_terminais() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel(&mut cx, pasta.path());
    clicar(vcx, "painel-dividir");
    let (w1, w2) = (caixa(vcx, "painel-terminal:teste-1".into()).size.width, caixa(vcx, "painel-terminal:teste-2".into()).size.width);
    let cols = |vcx: &mut VisualTestContext, id: &str| painel.read_with(vcx, |c, cx| c.grade_do_shell(id, cx)).map(|g| g.0).unwrap_or(0);
    let (c1, c2) = (cols(vcx, "teste-1"), cols(vcx, "teste-2"));
    assert!(c1 > 10 && c2 > 10, "as grades seguem a largura: {c1} {c2}");

    // 150 px para a direita: o da esquerda ganha o que o da direita perde
    let de = caixa(vcx, "painel-divisoria:0".into()).center();
    arrastar(vcx, de, Point { x: de.x + gpui::px(150.), y: de.y });
    redesenhar(vcx);
    let (n1, n2) = (caixa(vcx, "painel-terminal:teste-1".into()).size.width, caixa(vcx, "painel-terminal:teste-2".into()).size.width);
    assert!((n1 - w1 - gpui::px(150.)).abs() < gpui::px(3.), "{w1:?} → {n1:?}");
    assert!((w2 - n2 - gpui::px(150.)).abs() < gpui::px(3.), "{w2:?} → {n2:?}");
    // a grade de cada um acompanha (o pty recebe o tamanho novo da vista)
    assert!(cols(vcx, "teste-1") > c1 && cols(vcx, "teste-2") < c2);
    // as larguras ficam guardadas ao soltar
    let salvas = p.read_with(vcx, |p, _| p.divisoes_salvas.first().map(|d| d.larguras.clone())).unwrap();
    assert!(salvas[0] > 0.55 && (salvas.iter().sum::<f32>() - 1.).abs() < 1e-4, "{salvas:?}");

    // longe demais: o da direita fica com o mínimo
    let de = caixa(vcx, "painel-divisoria:0".into()).center();
    arrastar(vcx, de, Point { x: de.x + gpui::px(2000.), y: de.y });
    redesenhar(vcx);
    let n2 = caixa(vcx, "painel-terminal:teste-2".into()).size.width;
    assert!((n2 - gpui::px(crate::painel::LARGURA_MIN_TERMINAL)).abs() < gpui::px(2.), "{n2:?}");
}

#[test]
fn maximizar_e_restaurar_o_painel() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel(&mut cx, pasta.path());
    let h0 = caixa(vcx, "conversa:embaixo".into()).size.height;
    assert!(vcx.debug_bounds("ide-grupo:0").is_some(), "o editor em cima");

    // o botão: o painel ocupa a área central, por cima do editor
    clicar(vcx, "barra-maximizar");
    assert!(painel.read_with(vcx, |c, _| c.max));
    assert!(vcx.debug_bounds("ide-grupo:0").is_none());
    let hm = caixa(vcx, "conversa:embaixo".into()).size.height;
    assert!(hm > h0 + gpui::px(100.), "{h0:?} → {hm:?}");
    // o teclado continua no terminal
    assert!(vcx.update(|w, cx| painel.read(cx).terminal_em_foco(w, cx)));
    // de novo: volta à altura de antes
    clicar(vcx, "barra-maximizar");
    assert!(!painel.read_with(vcx, |c, _| c.max));
    assert!(vcx.debug_bounds("ide-grupo:0").is_some());
    assert!((caixa(vcx, "conversa:embaixo".into()).size.height - h0).abs() < gpui::px(1.));

    // clique duplo na barra (fora das abas) alterna também
    let alca = caixa(vcx, "alca".into());
    let vazio = Point { x: alca.right() - gpui::px(6.), y: alca.center().y };
    clique_duplo(vcx, vazio);
    assert!(painel.read_with(vcx, |c, _| c.max));
    // Ctrl+J fecha e reabre como estava (maximizado)
    vcx.simulate_keystrokes("ctrl-j");
    redesenhar(vcx);
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
    vcx.simulate_keystrokes("ctrl-j");
    redesenhar(vcx);
    assert!(p.read_with(vcx, |p, _| p.painel_aberto) && painel.read_with(vcx, |c, _| c.max));
    assert!(vcx.debug_bounds("ide-grupo:0").is_none());
    // (maximizado, a barra está mais acima)
    let alca = caixa(vcx, "alca".into());
    clique_duplo(vcx, Point { x: alca.right() - gpui::px(6.), y: alca.center().y });
    assert!(!painel.read_with(vcx, |c, _| c.max));
    assert!((caixa(vcx, "conversa:embaixo".into()).size.height - h0).abs() < gpui::px(1.));
}

#[test]
fn abas_do_painel_rolam_com_a_ativa_a_vista() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let agentes: Vec<String> = (1..=12).map(|i| format!("ag{i}")).collect();
    let nomes: Vec<&str> = agentes.iter().map(|a| a.as_str()).collect();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &nomes), Lugar::Embaixo);
    vcx.simulate_resize(gpui::size(gpui::px(1500.), gpui::px(760.)));
    for a in &nomes {
        abrir_agente(&p, vcx, a, None);
    }
    redesenhar(vcx);
    let faixa = caixa(vcx, "painel-faixa".into());
    let aba = |vcx: &mut VisualTestContext, a: &str| caixa(vcx, format!("painel-aba:conversa:{a}"));
    // as abas não encolhem até sumir o nome: cada uma com a largura dela
    let (primeira, ultima) = (aba(vcx, "ag1"), aba(vcx, "ag12"));
    assert!(primeira.size.width > gpui::px(90.) && ultima.size.width > gpui::px(90.), "{primeira:?} {ultima:?}");
    // a ativa (a última aberta) à vista, a primeira rolada para fora
    let dentro = |b: gpui::Bounds<gpui::Pixels>| b.left() >= faixa.left() - gpui::px(1.) && b.right() <= faixa.right() + gpui::px(1.);
    assert!(dentro(ultima), "a ativa à vista: {ultima:?} em {faixa:?}");
    assert!(primeira.right() <= faixa.left() + gpui::px(1.), "a primeira rolou para fora: {primeira:?}");

    // a roda do mouse (em pé) rola a faixa de lado, até o começo
    let m = Modifiers::none();
    vcx.simulate_mouse_move(faixa.center(), None, m);
    vcx.simulate_event(gpui::ScrollEvent { position: faixa.center(), delta: gpui::ScrollDelta::Pixels(Point { x: gpui::px(0.), y: gpui::px(5000.) }), modifiers: m, ..Default::default() });
    redesenhar(vcx);
    assert!(dentro(aba(vcx, "ag1")), "a roda leva ao começo: {:?}", aba(vcx, "ag1"));
    assert!(!dentro(aba(vcx, "ag12")));

    // escolher outra aba (pelo escritório) a traz para a vista
    abrir_agente(&p, vcx, "ag11", None);
    redesenhar(vcx);
    assert!(dentro(aba(vcx, "ag11")), "{:?}", aba(vcx, "ag11"));
    // o "+" e o dividir continuam à vista, à direita da faixa
    for b in ["painel-novo-shell", "painel-dividir"] {
        assert!(caixa(vcx, b.into()).left() >= faixa.right() - gpui::px(1.), "{b}");
    }
}

#[test]
fn cada_terminal_dividido_tem_a_sua_busca() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (_p, painel, vcx) = com_painel(&mut cx, pasta.path());
    clicar(vcx, "painel-dividir");
    let vista = |vcx: &mut VisualTestContext, id: &str| painel.read_with(vcx, |c, _| c.vista_do_shell(id)).unwrap();
    let (v1, v2) = (vista(vcx, "teste-1"), vista(vcx, "teste-2"));
    let aberta = |vcx: &mut VisualTestContext, v: &Entity<terminal::TerminalView>| v.read_with(vcx, |t, _| t.busca_aberta());
    // o Ctrl+F no terminal da esquerda abre a busca dele, só dele
    clicar(vcx, "painel-terminal:teste-1");
    vcx.simulate_keystrokes("ctrl-f");
    redesenhar(vcx);
    assert!(aberta(vcx, &v1) && !aberta(vcx, &v2));
    // no da direita, a dele (a da esquerda continua aberta)
    clicar(vcx, "painel-terminal:teste-2");
    vcx.simulate_keystrokes("ctrl-f");
    redesenhar(vcx);
    assert!(aberta(vcx, &v1) && aberta(vcx, &v2));
    assert_eq!(ativo(&painel, vcx).as_deref(), Some("teste-2"));
}
