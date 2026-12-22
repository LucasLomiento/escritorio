//! Os Guardados no fim da barra lateral, com o mouse de verdade: arrastar um projeto para lá o esconde (os Guardados
//! nascem recolhidos e não abrem ao receber), o clique mostra o que está guardado, o menu (só abrir ou recolher),
//! "Mover para Guardados" e "Tirar de Guardados" no menu do projeto; e a barra de rolagem da lista de projetos.

use super::testes_arrasto::{agente, janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{arrastar, caixa, redesenhar};
use crate::menu::ItemMenu;
use crate::vazios::GUARDADOS;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};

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

fn tem(vcx: &mut VisualTestContext, seletor: &str) -> bool {
    let s: &'static str = Box::leak(seletor.to_string().into_boxed_str());
    vcx.debug_bounds(s).is_some()
}

fn rotulos(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Vec<String> {
    p.read_with(vcx, |p, _| p.menu.as_ref().map(|m| m.itens.iter().filter_map(|i| if let ItemMenu::Item { rotulo, .. } = i { Some(rotulo.clone()) } else { None }).collect()))
        .unwrap_or_default()
}

fn sala(id: &str, path: &std::path::Path, slot: u32) -> nucleo::tipos::RoomInfo {
    let nome = path.file_name().unwrap().to_string_lossy().to_string();
    serde_json::from_value(serde_json::json!({ "id": id, "name": nome, "path": path.to_string_lossy(), "slot": slot, "pinned": true, "account": null })).unwrap()
}

/// A janela com o interface.json e o arquivo dos vazios numa pasta só deste teste.
fn limpar(p: &Entity<Principal>, vcx: &mut VisualTestContext, dados: &std::path::Path) {
    let dados = dados.to_path_buf();
    p.update(vcx, |p, cx| {
        p.arquivo_interface = dados.join("interface.json");
        p.vazios.clear();
        p.recolhidas.clear();
        p.soltas.clear();
        p.dentro.clear();
        cx.notify();
    });
    redesenhar(vcx);
}

fn guardadas(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Vec<String> {
    p.read_with(vcx, |p, _| crate::vazios::ler(&p.arquivo_vazios())).into_iter().find(|v| v.id == GUARDADOS).map(|v| v.salas).unwrap_or_default()
}

#[gpui::test]
fn arrastar_para_os_guardados_esconde_o_projeto(cx: &mut TestAppContext) {
    let base = tempfile::tempdir().unwrap();
    for d in ["Principal", "a/Loja", "b/Site"] {
        std::fs::create_dir_all(base.path().join(d)).unwrap();
    }
    let mut s = snapshot(&base.path().join("Principal"), &["ag1"]);
    s.rooms[0].name = "Principal".into();
    s.rooms.push(sala("loja", &base.path().join("a/Loja"), 1));
    s.rooms.push(sala("site", &base.path().join("b/Site"), 2));
    let mut ag2 = agente("ag2", "site");
    ag2.status = AgentStatus::Waiting;
    s.agents.push(ag2);
    let (p, vcx) = janela(cx, s, Lugar::Embaixo);
    let dados = tempfile::tempdir().unwrap();
    limpar(&p, vcx, dados.path());

    // os Guardados estão embaixo de todos, mesmo sem nada dentro (é onde se solta)
    let g = format!("vazio:{GUARDADOS}");
    for s in ["sala:sala", "sala:loja", "sala:site"] {
        assert!(caixa(vcx, s.into()).bottom() <= caixa(vcx, g.clone()).top(), "{s} fica em cima dos Guardados");
    }
    assert!(!tem(vcx, "guardados-quantos"));
    // fixos no pé da barra lateral, como as seções do VS Code, mesmo com poucos projetos
    let (gb, lat) = (caixa(vcx, "guardados".into()), caixa(vcx, "lateral".into()));
    assert!((gb.bottom() - lat.bottom()).abs() < px(2.), "os Guardados ficam no pé: {gb:?} em {lat:?}");
    assert!(caixa(vcx, "lista-de-salas".into()).bottom() <= gb.top());
    // vazios e abertos: o aviso de arrastar
    clicar(vcx, &g);
    assert!(tem(vcx, &format!("vazio-sem:{GUARDADOS}")));
    clicar(vcx, &g);
    assert!(!tem(vcx, &format!("vazio-sem:{GUARDADOS}")));

    // arrastar a Loja para lá: some da lista, os Guardados ficam recolhidos com 1 e o arquivo guarda
    let (de, ate) = (caixa(vcx, "sala:loja".into()).center(), caixa(vcx, g.clone()).center());
    arrastar(vcx, de, ate);
    redesenhar(vcx);
    assert!(!tem(vcx, "sala:loja"), "a Loja ficou escondida");
    assert!(tem(vcx, "sala:site") && tem(vcx, "guardados-quantos"));
    assert_eq!(guardadas(&p, vcx), ["loja"]);

    // o menu dos Guardados: só abrir ou recolher (não se renomeia nem se remove)
    clique_direito(vcx, &g);
    assert_eq!(rotulos(&p, vcx), ["Mostrar os projetos"]);
    clicar(vcx, "menu:Mostrar os projetos");
    assert!(tem(vcx, "sala:loja"), "o clique mostra o que está guardado");
    let (l, d) = (caixa(vcx, "sala:loja".into()), caixa(vcx, format!("vazio-dentro:{GUARDADOS}")));
    assert!(l.top() >= d.top() && l.bottom() <= d.bottom());

    // pelo menu do projeto: Mover para Guardados (abertos, continuam abertos)
    clique_direito(vcx, "sala:site");
    assert!(rotulos(&p, vcx).iter().any(|r| r == "Mover para Guardados"), "{:?}", rotulos(&p, vcx));
    clicar(vcx, "menu:Mover para Guardados");
    assert_eq!(guardadas(&p, vcx), ["loja", "site"]);
    assert!(tem(vcx, "sala:site"));

    // recolhidos, quem espera você lá dentro ainda aparece (o ponto piscando)
    clicar(vcx, &g);
    assert!(!tem(vcx, "sala:site") && tem(vcx, &format!("vazio-espera:{GUARDADOS}")));
    clicar(vcx, &g);

    // Tirar de Guardados: volta ao primeiro nível, em cima dos Guardados
    clique_direito(vcx, "sala:loja");
    assert!(!rotulos(&p, vcx).iter().any(|r| r == "Mover para Guardados"));
    clicar(vcx, "menu:Tirar de Guardados");
    assert_eq!(guardadas(&p, vcx), ["site"]);
    assert!(caixa(vcx, "sala:loja".into()).bottom() <= caixa(vcx, g.clone()).top());
}

#[gpui::test]
fn muitos_guardados_abertos_ocupam_ate_metade_e_rolam_a_parte(cx: &mut TestAppContext) {
    let base = tempfile::tempdir().unwrap();
    let mut s = snapshot(base.path(), &["ag1"]);
    for i in 0..40 {
        let d = base.path().join(format!("p{i:02}"));
        std::fs::create_dir_all(&d).unwrap();
        s.rooms.push(sala(&format!("p{i:02}"), &d, i + 1));
    }
    let (p, vcx) = janela(cx, s, Lugar::Embaixo);
    let dados = tempfile::tempdir().unwrap();
    limpar(&p, vcx, dados.path());
    p.update(vcx, |p, cx| {
        for i in 0..40 {
            p.mover_sala_para_vazio(format!("p{i:02}"), Some(GUARDADOS.into()), cx);
        }
        p.alternar_sala(GUARDADOS);
    });
    redesenhar(vcx);
    let (gb, lat) = (caixa(vcx, "guardados".into()), caixa(vcx, "lateral".into()));
    assert!(gb.size.height <= lat.size.height / 2. + px(1.), "no máximo metade: {gb:?} em {lat:?}");
    assert!((gb.bottom() - lat.bottom()).abs() < px(2.));
    assert!(tem(vcx, "sala:sala"), "a lista de cima continua à vista");
    // a lista dos Guardados rola sozinha (a de cima fica onde estava)
    let lista = caixa(vcx, "guardados-lista".into());
    let (antes, cima) = (caixa(vcx, "sala:p00".into()), caixa(vcx, "sala:sala".into()));
    vcx.simulate_event(gpui::ScrollEvent {
        position: lista.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-300.))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    redesenhar(vcx);
    assert!(caixa(vcx, "sala:p00".into()).top() < antes.top() - px(150.), "os Guardados não rolaram");
    assert_eq!(caixa(vcx, "sala:sala".into()).top(), cima.top());
}

#[gpui::test]
fn a_lista_de_projetos_tem_a_barra_de_rolagem(cx: &mut TestAppContext) {
    let base = tempfile::tempdir().unwrap();
    let mut s = snapshot(base.path(), &["ag1"]);
    for i in 0..40 {
        let d = base.path().join(format!("p{i:02}"));
        std::fs::create_dir_all(&d).unwrap();
        s.rooms.push(sala(&format!("p{i:02}"), &d, i + 1));
    }
    let (p, vcx) = janela(cx, s, Lugar::Embaixo);
    let dados = tempfile::tempdir().unwrap();
    limpar(&p, vcx, dados.path());
    let lista = caixa(vcx, "lista-de-salas".into());
    let antes = caixa(vcx, "sala:sala".into());
    // o polegar da barra, no alto da borda direita da lista
    let de = point(lista.right() - px(8.), lista.top() + px(16.));
    vcx.simulate_mouse_move(de, None, Modifiers::none());
    redesenhar(vcx);
    arrastar(vcx, de, point(de.x, de.y + px(150.)));
    redesenhar(vcx);
    let depois = caixa(vcx, "sala:sala".into());
    assert!(depois.top() < antes.top() - px(200.), "arrastar a barra não rolou a lista: {antes:?} → {depois:?}");
}
