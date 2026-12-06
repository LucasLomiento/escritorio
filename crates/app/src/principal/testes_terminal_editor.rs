//! O terminal comum na área dos editores e "Reabrir aba fechada" (Ctrl+Shift+T), com o mouse e o teclado de verdade
//! (os eventos entram na janela de teste da GPUI como entrariam do sistema). Os terminais nascem sem processo
//! (`Conversa::shells_de_teste`).

use super::testes_arrasto::{abas_do_painel, abrir_agente, ide_de, janela, onde, snapshot};
use super::*;
use crate::ide::testes_arrasto::{abrir, arrastar, arrastar_vendo, caixa, grupo_de, pasta_com, redesenhar};
use crate::painel::Aba;
use gpui::{Modifiers, MouseButton, Point, TestAppContext, VisualTestContext};

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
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

fn teclas(vcx: &mut VisualTestContext, k: &str) {
    vcx.simulate_keystrokes(k);
    redesenhar(vcx);
}

/// A janela com a IDE da sala (`a.txt` e `b.txt` na pasta), as conversas abrindo em `lugar`, e o painel aberto pelo
/// Ctrl+J com um terminal comum (`teste-1`) na pasta do projeto, com o teclado nele.
fn com_painel<'a>(cx: &'a mut TestAppContext, raiz: &std::path::Path, lugar: Lugar) -> (Entity<Principal>, Entity<crate::conversa::Conversa>, &'a mut VisualTestContext) {
    let (p, vcx) = janela(cx, snapshot(raiz, &["ag1"]), lugar);
    vcx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.update(vcx, |c, _| c.shells_de_teste = Some(0));
    teclas(vcx, "ctrl-j");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into())]);
    (p, painel, vcx)
}

fn rotulos_da_ide(ide: &Entity<crate::ide::Ide>, vcx: &mut VisualTestContext) -> Vec<String> {
    ide.read_with(vcx, |i, _| i.rotulos_do_menu()).expect("o menu abre")
}

fn rotulos_do_painel(painel: &Entity<crate::conversa::Conversa>, vcx: &mut VisualTestContext) -> Vec<String> {
    painel.read_with(vcx, |c, _| c.rotulos_do_menu()).expect("o menu abre")
}

/// O teclado na IDE (fora do editor e dos terminais).
fn focar_ide(ide: &Entity<crate::ide::Ide>, vcx: &mut VisualTestContext) {
    ide.update_in(vcx, |i, w, cx| i.focar_de_teste(w, cx));
    redesenhar(vcx);
}

#[test]
fn terminal_do_painel_para_o_editor_e_de_volta_arrastando() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel(&mut cx, pasta.path(), Lugar::Embaixo);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    let vista = painel.read_with(vcx, |c, _| c.vista_do_shell("teste-1")).expect("a tela do terminal");

    // a aba do painel para o grupo do editor: vira uma aba lá, com o realce do grupo durante o arrasto
    let de = caixa(vcx, "painel-aba:shell:teste-1".into()).center();
    let g = caixa(vcx, "ide-grupo:0".into());
    let ate = Point { x: g.left() + g.size.width * 0.3, y: g.center().y };
    arrastar_vendo(vcx, de, ate, |vcx| {
        assert_eq!(ide.read_with(vcx, |i, _| i.alvo_de_teste().0), Some((0, None)));
    });
    redesenhar(vcx);
    assert_eq!(grupo_de(&ide, vcx, "shell:teste-1"), vec![0]);
    // saiu do painel, que ficou sem aba nenhuma e fechou
    assert!(abas_do_painel(&p, vcx).is_empty());
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
    // o mesmo terminal (a vista, com o histórico e o processo), à vista na aba, sem a barra da conversa
    let c = ide.read_with(vcx, |i, _| i.conversa_do_terminal("teste-1")).expect("a aba do terminal");
    assert_eq!(c.read_with(vcx, |c, _| c.vista_do_shell("teste-1")).map(|v| v.entity_id()), Some(vista.entity_id()));
    assert_eq!(c.read_with(vcx, |c, _| c.shell_ativo()).as_deref(), Some("teste-1"));
    assert!(vcx.debug_bounds("alca").is_none(), "a aba do terminal não tem a barra da conversa");

    // de volta: com o painel fechado, a faixa "Painel de baixo" aparece embaixo dos editores
    let de = caixa(vcx, "aba:shell:teste-1:0".into()).center();
    let g = caixa(vcx, "ide-grupo:0".into());
    let ate = Point { x: g.center().x, y: g.bottom() - gpui::px(20.) };
    arrastar_vendo(vcx, de, ate, |vcx| {
        assert!(vcx.debug_bounds("ide-soltar-embaixo").is_some(), "a faixa aparece para o terminal também");
    });
    redesenhar(vcx);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into())]);
    assert!(p.read_with(vcx, |p, _| p.painel_aberto));
    assert!(grupo_de(&ide, vcx, "shell:teste-1").is_empty());
    assert_eq!(painel.read_with(vcx, |c, _| c.shell_ativo()).as_deref(), Some("teste-1"));
    assert_eq!(painel.read_with(vcx, |c, _| c.vista_do_shell("teste-1")).map(|v| v.entity_id()), Some(vista.entity_id()));
}

#[test]
fn terminal_do_editor_para_a_barra_do_painel_aberto() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel(&mut cx, pasta.path(), Lugar::Embaixo);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    // outro terminal no painel (o "+"), e o primeiro vai para o editor pelo menu
    clicar(vcx, "painel-novo-shell");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into()), Aba::Shell("teste-2".into())]);
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Mover para o editor");
    assert_eq!(grupo_de(&ide, vcx, "shell:teste-1"), vec![0]);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-2".into())]);
    assert!(p.read_with(vcx, |p, _| p.painel_aberto), "com outra aba, o painel fica aberto");
    // a aba do editor para a metade da esquerda da aba do teste-2: entra antes dela, à vista
    let de = caixa(vcx, "aba:shell:teste-1:0".into()).center();
    let b = caixa(vcx, "painel-aba:shell:teste-2".into());
    let ate = Point { x: b.left() + b.size.width * 0.25, y: b.center().y };
    arrastar(vcx, de, ate);
    redesenhar(vcx);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into()), Aba::Shell("teste-2".into())]);
    assert!(grupo_de(&ide, vcx, "shell:teste-1").is_empty());
    assert_eq!(painel.read_with(vcx, |c, _| c.shell_ativo()).as_deref(), Some("teste-1"));
}

#[test]
fn terminal_pelo_menu_com_o_nome_e_so_o_ativo_do_grupo() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel(&mut cx, pasta.path(), Lugar::Embaixo);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    // dividido: teste-1 e teste-2 (o ativo)
    clicar(vcx, "painel-dividir");
    assert_eq!(painel.read_with(vcx, |c, _| c.shell_ativo()).as_deref(), Some("teste-2"));
    clique_direito(vcx, "painel-aba:shell:teste-1");
    let v = rotulos_do_painel(&painel, vcx);
    assert!(v.iter().any(|x| x == "Mover para o editor"), "{v:?}");
    clicar(vcx, "menu:Mover para o editor");
    // só o ativo do grupo vai; o outro fica no painel, numa aba comum
    assert_eq!(grupo_de(&ide, vcx, "shell:teste-2"), vec![0]);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into())]);
    assert!(painel.read_with(vcx, |c, _| c.divisoes.is_empty()));
    assert_eq!(painel.read_with(vcx, |c, _| c.shell_ativo()).as_deref(), Some("teste-1"));

    // o botão direito na aba do editor: as opções do terminal que valem ali
    clique_direito(vcx, "aba:shell:teste-2:0");
    assert_eq!(rotulos_da_ide(&ide, vcx), ["Renomear…", "Mudar cor…", "Mudar ícone…", "Limpar terminal", "Copiar caminho da pasta", "Mover para o painel", "Fechar", "Fechar as outras abas"]);
    // Renomear…: o campo flutuante da principal; o nome aparece na aba
    clicar(vcx, "menu:Renomear…");
    assert!(p.read_with(vcx, |p, _| p.form.is_some()));
    vcx.simulate_input("servidor");
    teclas(vcx, "enter");
    assert!(p.read_with(vcx, |p, _| p.form.is_none()));
    let c = ide.read_with(vcx, |i, _| i.conversa_do_terminal("teste-2")).unwrap();
    assert_eq!(c.read_with(vcx, |c, _| c.nome_dado("teste-2")), Some("servidor".into()));
    assert_eq!(c.read_with(vcx, |c, _| c.titulo_da_aba()), ("servidor".to_string(), true));

    // Mover para o painel: volta com o nome, à vista
    clique_direito(vcx, "aba:shell:teste-2:0");
    clicar(vcx, "menu:Mover para o painel");
    assert!(grupo_de(&ide, vcx, "shell:teste-2").is_empty());
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into()), Aba::Shell("teste-2".into())]);
    assert_eq!(painel.read_with(vcx, |c, _| c.nomes_shell.get("teste-2").cloned()), Some("servidor".into()));
    assert_eq!(painel.read_with(vcx, |c, _| c.shell_ativo()).as_deref(), Some("teste-2"));
}

#[test]
fn ctrl_w_fecha_o_terminal_do_editor_e_ctrl_j_nao() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, _painel, vcx) = com_painel(&mut cx, pasta.path(), Lugar::Embaixo);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Mover para o editor");
    assert_eq!(grupo_de(&ide, vcx, "shell:teste-1"), vec![0]);
    // Ctrl+J abre e fecha só o painel (um terminal novo lá): o do editor fica
    teclas(vcx, "ctrl-j");
    assert!(p.read_with(vcx, |p, _| p.painel_aberto));
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-2".into())]);
    teclas(vcx, "ctrl-j");
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
    assert_eq!(grupo_de(&ide, vcx, "shell:teste-1"), vec![0]);
    // Ctrl+W com o teclado fora do terminal: a aba fecha (o shell é encerrado) e fica para reabrir
    clicar(vcx, "aba:shell:teste-1:0");
    focar_ide(&ide, vcx);
    assert!(!ide.read_with(vcx, |i, _| i.tem_fechada()));
    teclas(vcx, "ctrl-w");
    assert!(grupo_de(&ide, vcx, "shell:teste-1").is_empty());
    assert!(ide.read_with(vcx, |i, _| i.conversa_do_terminal("teste-1")).is_none());
    assert!(ide.read_with(vcx, |i, _| i.tem_fechada()));
    // o painel continua com o dele
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-2".into())]);
}

#[test]
fn ctrl_shift_t_reabre_o_arquivo_a_conversa_e_o_terminal() {
    let pasta = pasta_com(&["a.txt", "b.txt"]);
    let mut cx = TestAppContext::single();
    let (p, _painel, vcx) = com_painel(&mut cx, pasta.path(), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir(&ide, vcx, "b.txt");
    let ids = |ide: &Entity<crate::ide::Ide>, vcx: &mut VisualTestContext| ide.read_with(vcx, |i, _| i.ids_das_abas());

    // o arquivo: fecha a.txt (Ctrl+W com a aba à frente) e volta no mesmo lugar, à frente
    clicar(vcx, "aba:arquivo:a.txt:0");
    focar_ide(&ide, vcx);
    teclas(vcx, "ctrl-w");
    assert_eq!(ids(&ide, vcx), ["arquivo:b.txt"]);
    teclas(vcx, "ctrl-shift-t");
    assert_eq!(ids(&ide, vcx), ["arquivo:a.txt", "arquivo:b.txt"]);
    assert_eq!(grupo_de(&ide, vcx, "arquivo:a.txt"), vec![0]);

    // a conversa: "Fechar aba" no botão direito (a sessão continua); Ctrl+Shift+T a traz de volta ao editor
    abrir_agente(&p, vcx, "ag1", None);
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Editor));
    clique_direito(vcx, "aba:conversa:ag1:0");
    clicar(vcx, "menu:Fechar aba");
    assert_eq!(onde(&p, vcx, "ag1"), None);
    focar_ide(&ide, vcx);
    teclas(vcx, "ctrl-shift-t");
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Editor));
    assert_eq!(ids(&ide, vcx), ["arquivo:a.txt", "arquivo:b.txt", "conversa:ag1"]);

    // o terminal: vai para o editor com um nome, fecha (encerra) e volta novo, na mesma pasta e com o mesmo nome
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Mover para o editor");
    let c = ide.read_with(vcx, |i, _| i.conversa_do_terminal("teste-1")).unwrap();
    c.update(vcx, |c, cx| c.dar_nome("teste-1", Some("servidor".into()), cx));
    redesenhar(vcx);
    clicar(vcx, "aba:shell:teste-1:0");
    focar_ide(&ide, vcx);
    teclas(vcx, "ctrl-w");
    assert!(ide.read_with(vcx, |i, _| i.terminais()).is_empty());
    teclas(vcx, "ctrl-shift-t");
    let terminais = ide.read_with(vcx, |i, _| i.terminais());
    assert_eq!(terminais.len(), 1, "um terminal novo no editor");
    let (pty, c) = terminais[0].clone();
    assert_ne!(pty, "teste-1", "o shell fechado não volta: é outro");
    assert_eq!(grupo_de(&ide, vcx, &format!("shell:{pty}")), vec![0]);
    assert_eq!(c.read_with(vcx, |c, _| c.titulo_da_aba()), ("servidor".to_string(), true));
    let pasta_dele = p.read_with(vcx, |p, cx| p.pasta_do_projeto(cx).0);
    assert_eq!(c.read_with(vcx, |c, _| c.cwd.clone()), Some(pasta_dele));
    // não sobrou nada para reabrir: a tecla não faz nada
    assert!(!ide.read_with(vcx, |i, _| i.tem_fechada()));
    teclas(vcx, "ctrl-shift-t");
    assert_eq!(ids(&ide, vcx).len(), 4);
}

#[test]
fn ctrl_shift_t_no_painel_reabre_o_terminal_do_painel() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel(&mut cx, pasta.path(), Lugar::Embaixo);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    clicar(vcx, "painel-novo-shell");
    painel.update(vcx, |c, cx| c.dar_nome("teste-2", Some("build".into()), cx));
    // "Fechar" no menu da aba encerra o teste-2; o teclado volta ao terminal que ficou
    clique_direito(vcx, "painel-aba:shell:teste-2");
    clicar(vcx, "menu:Fechar");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into())]);
    assert_eq!(painel.read_with(vcx, |c, _| c.fechados.len()), 1);
    // "Reabrir aba fechada" aparece no menu
    clique_direito(vcx, "painel-aba:shell:teste-1");
    assert!(rotulos_do_painel(&painel, vcx).iter().any(|x| x == "Reabrir aba fechada"));
    teclas(vcx, "escape");
    assert!(vcx.update(|w, cx| painel.read(cx).terminal_em_foco(w, cx)), "o teclado no terminal do painel");
    // Ctrl+Shift+T com o teclado no painel: um terminal novo no painel, com o nome do fechado (o editor não muda)
    teclas(vcx, "ctrl-shift-t");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into()), Aba::Shell("teste-3".into())]);
    assert_eq!(painel.read_with(vcx, |c, _| c.nomes_shell.get("teste-3").cloned()), Some("build".into()));
    assert_eq!(painel.read_with(vcx, |c, _| c.shell_ativo()).as_deref(), Some("teste-3"));
    assert!(ide.read_with(vcx, |i, _| i.terminais()).is_empty());
    // o reaberto saiu da pilha
    assert!(painel.read_with(vcx, |c, _| c.fechados.is_empty()));
}
