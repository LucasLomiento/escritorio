//! O cabeçalho do projeto na barra lateral e as sessões de outras IAs, na janela de teste da GPUI com o mouse
//! simulado: o "+" e o "⋯" aparecem com o mouse em cima, o "+" pede a sessão do Claude na pasta do projeto, o menu (do
//! "⋯" e do botão direito) lista as IAs prontas (só elas) e o Git só num repositório, e o painel do projeto oferece as
//! prontas. As IAs prontas são de mentira (`PRONTAS_DE_TESTE`): nenhum programa é procurado nem aberto.

use super::testes_arrasto::{janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{caixa, pasta_com, redesenhar};
use crate::menu::ItemMenu;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use ponte_ias::Ia;

fn prontas(v: Option<Vec<Ia>>) {
    crate::outras_ias::PRONTAS_DE_TESTE.with(|p| *p.borrow_mut() = v);
}

fn passar_por_cima(vcx: &mut VisualTestContext, seletor: &str) {
    let b = caixa(vcx, seletor.into());
    // no começo da linha (os botões ficam à direita)
    let p = gpui::point(b.left() + px(40.), b.center().y);
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    redesenhar(vcx);
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn rotulos(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Vec<String> {
    p.read_with(vcx, |p, _| p.menu.as_ref().map(|m| m.itens.iter().filter_map(|i| if let ItemMenu::Item { rotulo, .. } = i { Some(rotulo.clone()) } else { None }).collect()).unwrap_or_default())
}

/// Clica no item do menu aberto com o rótulo dado (a ação dele, como o clique no menu).
fn escolher(p: &Entity<Principal>, vcx: &mut VisualTestContext, rotulo: &str) {
    let acao = p.read_with(vcx, |p, _| {
        p.menu.as_ref().and_then(|m| m.itens.iter().find_map(|i| match i {
            ItemMenu::Item { rotulo: r, acao, .. } if r == rotulo => Some(acao.clone()),
            _ => None,
        }))
    });
    let acao = acao.unwrap_or_else(|| panic!("sem {rotulo} no menu"));
    p.update(vcx, |p, cx| {
        p.menu = None;
        cx.notify();
    });
    vcx.update(|w, cx| acao(w, cx));
    redesenhar(vcx);
}

fn pedidos(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Vec<(String, Option<String>)> {
    p.read_with(vcx, |p, _| p.sessoes_pedidas_no_teste.iter().map(|x| (x.sala.clone(), x.ia.clone())).collect())
}

#[test]
fn cabecalho_do_projeto_mais_e_menu_com_as_ias_prontas() {
    prontas(Some(vec![Ia::Chatgpt, Ia::Nemotron]));
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Embaixo);

    // sem o mouse em cima, o "+" e o "⋯" não estão; com ele, aparecem dentro do cabeçalho, à direita
    assert!(vcx.debug_bounds("sala-nova-conversa:sala").is_none() && vcx.debug_bounds("sala-mais:sala").is_none());
    passar_por_cima(vcx, "sala:sala");
    let (linha, mais, novo) = (caixa(vcx, "sala:sala".into()), caixa(vcx, "sala-mais:sala".into()), caixa(vcx, "sala-nova-conversa:sala".into()));
    assert!(linha.contains(&mais.center()) && linha.contains(&novo.center()));
    assert!(novo.right() <= mais.left(), "o + fica à esquerda do ⋯");

    // o "+": a sessão do Claude Code na pasta do projeto (e nada de abrir a sala no lugar)
    clicar(vcx, "sala-nova-conversa:sala");
    assert_eq!(pedidos(&p, vcx), [("sala".to_string(), None)]);

    // o "⋯": as IAs prontas (o Gemini não está), sem o Git (a pasta não é repositório) e os itens de sempre
    passar_por_cima(vcx, "sala:sala");
    clicar(vcx, "sala-mais:sala");
    let v = rotulos(&p, vcx);
    assert_eq!(
        &v[..8],
        ["Nova conversa", "Nova sessão com ChatGPT", "Nova sessão com Nemotron", "Abrir na IDE", if cfg!(windows) { "Abrir pasta no Explorador de Arquivos" } else { "Abrir pasta no gerenciador de arquivos" }, "Abrir terminal na pasta", "Copiar caminho", "Recolher o projeto"]
    );
    assert!(!v.iter().any(|x| x == "Git" || x.contains("Gemini")), "{v:?}");
    assert!(v.iter().any(|x| x == "Renomear projeto"), "{v:?}");

    // a sessão com o ChatGPT, pela pasta do projeto
    escolher(&p, vcx, "Nova sessão com ChatGPT");
    assert_eq!(pedidos(&p, vcx)[1], ("sala".to_string(), Some("chatgpt".to_string())));

    // o botão direito dá o mesmo menu; com o projeto num repositório, o Git aparece
    std::fs::create_dir(pasta.path().join(".git")).unwrap();
    let b = caixa(vcx, "sala:sala".into()).center();
    vcx.simulate_mouse_down(b, MouseButton::Right, Modifiers::none());
    vcx.simulate_mouse_up(b, MouseButton::Right, Modifiers::none());
    redesenhar(vcx);
    let v2 = rotulos(&p, vcx);
    assert!(v2.iter().any(|x| x == "Git"), "{v2:?}");
    assert_eq!(v2.iter().filter(|x| *x != "Git").collect::<Vec<_>>(), v.iter().collect::<Vec<_>>());

    // "Git" leva à IDE do projeto (fechada antes: a janela de teste começa com ela aberta)
    p.update(vcx, |p, cx| {
        p.ide = None;
        cx.notify();
    });
    escolher(&p, vcx, "Git");
    assert_eq!(p.read_with(vcx, |p, _| p.ide.as_ref().map(|(id, _)| id.clone())), Some("sala".to_string()));

    // nenhuma IA pronta: só a Nova conversa
    prontas(Some(Vec::new()));
    passar_por_cima(vcx, "sala:sala");
    clicar(vcx, "sala-mais:sala");
    let v3 = rotulos(&p, vcx);
    assert!(!v3.iter().any(|x| x.starts_with("Nova sessão com")), "{v3:?}");
    assert_eq!(v3[0], "Nova conversa");
    escolher(&p, vcx, "Nova conversa");
    assert_eq!(pedidos(&p, vcx)[2], ("sala".to_string(), None));
    prontas(None);
}

#[test]
fn painel_do_projeto_nova_sessao_com_a_ia_escolhida_na_setinha() {
    prontas(Some(vec![Ia::Gemini]));
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Embaixo);
    p.update(vcx, |p, cx| p.abrir_sala("sala", cx));
    redesenhar(vcx);
    // por padrão, o Claude Code
    clicar(vcx, "sala-nova");
    assert_eq!(pedidos(&p, vcx), [("sala".to_string(), None)]);
    // a setinha só troca a escolhida (o Claude Code e as prontas): nada abre
    clicar(vcx, "sala-nova-escolher");
    assert_eq!(rotulos(&p, vcx), ["Claude Code", "Gemini"]);
    escolher(&p, vcx, "Gemini");
    assert_eq!(pedidos(&p, vcx).len(), 1);
    assert_eq!(p.read_with(vcx, |p, _| p.ia_escolhida()), Some(Ia::Gemini));
    clicar(vcx, "sala-nova");
    assert_eq!(pedidos(&p, vcx)[1], ("sala".to_string(), Some("gemini".to_string())));
    // sem sessões de verdade nos testes: o aviso no painel do projeto, nada aberto
    assert!(p.read_with(vcx, |p, _| p.erro_sala.is_some()));
    // a escolhida deixou de estar pronta: volta o Claude Code, e sem outras IAs a setinha some
    prontas(Some(Vec::new()));
    redesenhar(vcx);
    assert!(vcx.debug_bounds("sala-nova-escolher").is_none());
    clicar(vcx, "sala-nova");
    assert_eq!(pedidos(&p, vcx)[2], ("sala".to_string(), None));
    prontas(None);
}
