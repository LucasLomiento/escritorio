//! As salas fixas na barra lateral, com o mouse de verdade: o "+" de Adicionar projeto…, o botão direito no espaço vazio,
//! Fixar/Desafixar no menu da sala e a sala fixa sem sessão (o aviso apagado que abre a sala).

use super::testes_arrasto::{janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{caixa, pasta_com, redesenhar};
use crate::menu::ItemMenu;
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
    p.read_with(vcx, |p, _| p.menu.as_ref().map(|m| m.itens.iter().filter_map(|i| if let ItemMenu::Item { rotulo, .. } = i { Some(rotulo.clone()) } else { None }).collect()))
}

fn fechar_menu(p: &Entity<Principal>, vcx: &mut VisualTestContext) {
    p.update(vcx, |p, cx| {
        p.menu = None;
        cx.notify();
    });
    redesenhar(vcx);
}

#[test]
fn sala_fixa_vazia_menu_fixar_desafixar_e_adicionar() {
    let (pasta, vazia) = (pasta_com(&["a.txt"]), pasta_com(&["b.txt"]));
    let mut s = snapshot(pasta.path(), &["ag1"]);
    // a sala fixa sem nenhuma sessão nem projeto, na vaga seguinte
    s.rooms.push(serde_json::from_value(serde_json::json!({ "id": "fixa", "name": "Writedocs", "path": vazia.path().to_string_lossy(), "slot": 1, "pinned": true, "account": null })).unwrap());
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, s, Lugar::Embaixo);

    // o "+" ao lado da busca; o alfinete só na fixa; o aviso apagado só na sala vazia
    assert!(vcx.debug_bounds("adicionar-sala").is_some());
    assert!(vcx.debug_bounds("sala-fixa:fixa").is_some() && vcx.debug_bounds("sala-fixa:sala").is_none());
    assert!(vcx.debug_bounds("sala-vazia:fixa").is_some() && vcx.debug_bounds("sala-vazia:sala").is_none());
    let (busca, mais) = (caixa(vcx, "adicionar-sala".into()), caixa(vcx, "lista-de-salas".into()));
    assert!(busca.bottom() <= mais.top(), "o + fica no topo, acima da lista");

    // o menu da sala com sessão: Fixar; o da fixa: Desafixar; o Remover continua nos dois
    clique_direito(vcx, "sala:sala");
    let v = rotulos(&p, vcx).expect("o menu abre");
    assert!(v.iter().any(|x| x == "Fixar projeto") && !v.iter().any(|x| x == "Desafixar projeto"), "{v:?}");
    assert!(v.iter().any(|x| x == "Remover projeto…"), "{v:?}");
    fechar_menu(&p, vcx);
    clique_direito(vcx, "sala:fixa");
    let v = rotulos(&p, vcx).expect("o menu abre");
    assert!(v.iter().any(|x| x == "Desafixar projeto") && !v.iter().any(|x| x == "Fixar projeto"), "{v:?}");
    assert!(v.iter().any(|x| x == "Remover projeto…"), "{v:?}");
    fechar_menu(&p, vcx);

    // o botão direito no espaço vazio da barra lateral: Adicionar projeto… (e Adicionar projeto vazio…)
    clique_direito(vcx, "lateral-vazio");
    assert_eq!(rotulos(&p, vcx), Some(vec!["Adicionar projeto…".to_string(), "Adicionar projeto vazio…".to_string(), "Clonar repositório…".to_string()]));
    fechar_menu(&p, vcx);

    // clicar no aviso da sala vazia abre a IDE na pasta dela e o painel da sala (com Nova sessão); a conversa
    // maximizada (que esconderia a IDE) volta ao tamanho dela
    p.update(vcx, |p, cx| {
        p.painel_aberto = true;
        p.painel.update(cx, |c, _| c.max = true);
        p.solta.update(cx, |c, _| c.max = true);
    });
    redesenhar(vcx);
    clicar(vcx, "sala-vazia:fixa");
    assert!(p.read_with(vcx, |p, cx| !p.painel.read(cx).max && !p.solta.read(cx).max));
    assert_eq!(p.read_with(vcx, |p, _| p.gaveta_sala.clone()), Some("fixa".to_string()));
    assert_eq!(p.read_with(vcx, |p, _| p.ide.as_ref().map(|(id, _)| id.clone())), Some("fixa".to_string()));
    assert!(vcx.debug_bounds("sala-nova").is_some() && vcx.debug_bounds("sala-continuar").is_some());
}

#[test]
fn remover_projeto_com_a_pasta_manda_ela_para_a_lixeira() {
    let (pasta, vazia) = (pasta_com(&["a.txt"]), pasta_com(&["b.txt"]));
    let mut s = snapshot(pasta.path(), &["ag1"]);
    s.rooms.push(serde_json::from_value(serde_json::json!({ "id": "fixa", "name": "Clonado", "path": vazia.path().to_string_lossy(), "slot": 1, "pinned": true, "account": null })).unwrap());
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, s, Lugar::Embaixo);
    // a IDE do projeto aberta (ela fecha antes da pasta sair)
    clicar(vcx, "sala-vazia:fixa");
    assert_eq!(p.read_with(vcx, |p, _| p.ide.as_ref().map(|(id, _)| id.clone())), Some("fixa".to_string()));

    clique_direito(vcx, "sala:fixa");
    clicar(vcx, "menu:Remover projeto…");
    // a caixa começa desmarcada: sem ela, o Remover não mexe na pasta
    assert!(vcx.debug_bounds("form-lixeira").is_some());
    clicar(vcx, "form-lixeira");
    clicar(vcx, "form-ok");
    vcx.run_until_parked();
    redesenhar(vcx);
    assert!(!vazia.path().exists(), "a pasta foi para a lixeira (nos testes, target/teste/lixeira)");
    assert_eq!(p.read_with(vcx, |p, _| p.lixeira_no_teste.clone()), vec![vazia.path().to_string_lossy().to_string()]);
    assert!(p.read_with(vcx, |p, _| p.ide.is_none() && p.form.is_none() && p.gaveta_sala.is_none()));
    // o outro projeto e a pasta dele ficam
    assert!(pasta.path().join("a.txt").is_file());
}

#[test]
fn remover_projeto_sem_marcar_nao_mexe_na_pasta() {
    let (pasta, vazia) = (pasta_com(&["a.txt"]), pasta_com(&["b.txt"]));
    let mut s = snapshot(pasta.path(), &["ag1"]);
    s.rooms.push(serde_json::from_value(serde_json::json!({ "id": "fixa", "name": "Clonado", "path": vazia.path().to_string_lossy(), "slot": 1, "pinned": true, "account": null })).unwrap());
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, s, Lugar::Embaixo);
    clique_direito(vcx, "sala:fixa");
    clicar(vcx, "menu:Remover projeto…");
    // marcar e desmarcar volta ao Remover comum
    clicar(vcx, "form-lixeira");
    clicar(vcx, "form-lixeira");
    clicar(vcx, "form-ok");
    vcx.run_until_parked();
    redesenhar(vcx);
    assert!(vazia.path().join("b.txt").is_file());
    assert!(p.read_with(vcx, |p, _| p.lixeira_no_teste.is_empty()));
}
