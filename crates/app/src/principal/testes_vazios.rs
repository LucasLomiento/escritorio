//! Os projetos vazios na barra lateral, com o mouse e o teclado de verdade: criar pelo "+" (o campo do nome), pôr um
//! projeto dentro pelo menu e arrastando o cabeçalho, o subprojeto por pasta que vai junto, recolher com a soma e o
//! ponto de quem espera você, "Adicionar projeto aqui…" com o seletor de pastas fingido, a busca, renomear, tirar e
//! remover o vazio (os de dentro voltam ao primeiro nível e nada mais muda). O arquivo vai para uma pasta temporária.

use super::testes_arrasto::{agente, janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{arrastar, caixa, redesenhar};
use crate::menu::ItemMenu;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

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

fn dentro(vcx: &mut VisualTestContext, de: &str, em: &str) -> bool {
    if !tem(vcx, em) {
        return false;
    }
    let (a, b) = (caixa(vcx, de.into()), caixa(vcx, em.into()));
    a.left() >= b.left() && a.right() <= b.right() && a.top() >= b.top() && a.bottom() <= b.bottom()
}

fn rotulos(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Vec<String> {
    p.read_with(vcx, |p, _| p.menu.as_ref().map(|m| m.itens.iter().filter_map(|i| if let ItemMenu::Item { rotulo, .. } = i { Some(rotulo.clone()) } else { None }).collect()))
        .unwrap_or_default()
}

fn sala(id: &str, path: &std::path::Path, slot: u32) -> nucleo::tipos::RoomInfo {
    let nome = path.file_name().unwrap().to_string_lossy().to_string();
    serde_json::from_value(serde_json::json!({ "id": id, "name": nome, "path": path.to_string_lossy(), "slot": slot, "pinned": true, "account": null })).unwrap()
}

fn guardados(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Vec<crate::vazios::Vazio> {
    p.read_with(vcx, |p, _| crate::vazios::ler(&p.arquivo_vazios()))
}

#[gpui::test]
fn projeto_vazio_criar_por_dentro_recolher_renomear_e_remover(cx: &mut TestAppContext) {
    // "sala" (com uma conversa), Loja (com Loja/api dentro, pela pasta), Site (com alguém esperando você) e Novo, que
    // entra pelo seletor; pastas longe uma da outra
    let base = tempfile::tempdir().unwrap();
    // a Loja é um repositório git: a api fica dentro dela sem ninguém pedir
    for d in ["Principal", "a/Loja/api", "a/Loja/.git", "b/Site", "c/Novo"] {
        std::fs::create_dir_all(base.path().join(d)).unwrap();
    }
    let mut s = snapshot(&base.path().join("Principal"), &["ag1"]);
    s.rooms[0].name = "Principal".into();
    s.rooms.push(sala("loja", &base.path().join("a/Loja"), 1));
    s.rooms.push(sala("api", &base.path().join("a/Loja/api"), 2));
    s.rooms.push(sala("site", &base.path().join("b/Site"), 3));
    let mut ag2 = agente("ag2", "site");
    ag2.status = AgentStatus::Waiting;
    s.agents.push(ag2);
    let (p, vcx) = janela(cx, s, Lugar::Embaixo);
    // o interface.json e o arquivo dos vazios numa pasta só deste teste (a de dados é de todos os testes)
    let dados = tempfile::tempdir().unwrap();
    p.update(vcx, |p, cx| {
        p.arquivo_interface = dados.path().join("interface.json");
        p.vazios.clear();
        p.recolhidas.clear();
        p.soltas.clear();
        p.dentro.clear();
        cx.notify();
    });
    redesenhar(vcx);
    assert!(dentro(vcx, "sala:api", "subprojetos:loja"));

    // o "+" ao lado da busca abre o menu com as duas opções; o botão direito no espaço vazio também
    clicar(vcx, "adicionar-sala");
    assert_eq!(rotulos(&p, vcx), ["Adicionar projeto…", "Adicionar projeto vazio…", "Clonar repositório…"]);
    clicar(vcx, "menu:Adicionar projeto vazio…");
    assert!(p.read_with(vcx, |p, _| matches!(p.form, Some(menus::Form::Renomear(_)))), "o campo do nome abre");
    vcx.simulate_input("Clientes");
    vcx.simulate_keystrokes("enter");
    redesenhar(vcx);
    assert!(p.read_with(vcx, |p, _| p.form.is_none()));
    let id = p.read_with(vcx, |p, _| p.vazios.first().map(|v| v.id.clone())).expect("o projeto vazio foi criado");
    assert_eq!(p.read_with(vcx, |p, _| p.vazios[0].nome.clone()), "Clientes");
    assert_eq!(guardados(&p, vcx), p.read_with(vcx, |p, _| p.vazios.clone()), "guardado e lido de volta");
    // em cima de tudo, sem nada dentro: o aviso apagado
    let (vz, primeira) = (caixa(vcx, format!("vazio:{id}")), caixa(vcx, "sala:sala".into()));
    assert!(vz.bottom() <= primeira.top(), "os projetos vazios ficam em cima");
    assert!(tem(vcx, &format!("vazio-sem:{id}")));

    // Mover para Clientes, no menu do projeto: a Loja vai para dentro com o subprojeto api por pasta
    clique_direito(vcx, "sala:loja");
    assert!(rotulos(&p, vcx).iter().any(|r| r == "Mover para Clientes"), "{:?}", rotulos(&p, vcx));
    assert!(!rotulos(&p, vcx).iter().any(|r| r == "Tirar do projeto vazio"));
    clicar(vcx, "menu:Mover para Clientes");
    let dentro_dele = format!("vazio-dentro:{id}");
    assert!(dentro(vcx, "sala:loja", &dentro_dele) && dentro(vcx, "sala:api", "subprojetos:loja"));
    assert!(!dentro(vcx, "sala:sala", &dentro_dele) && !tem(vcx, &format!("vazio-sem:{id}")));
    assert_eq!(guardados(&p, vcx)[0].salas, ["loja"]);

    // arrastar o cabeçalho do Site para o do vazio o põe dentro
    let (de, ate) = (caixa(vcx, "sala:site".into()).center(), caixa(vcx, format!("vazio:{id}")).center());
    arrastar(vcx, de, ate);
    redesenhar(vcx);
    assert!(dentro(vcx, "sala:site", &dentro_dele), "o Site foi arrastado para dentro");
    assert_eq!(guardados(&p, vcx)[0].salas, ["loja", "site"]);

    // o clique no vazio recolhe: os de dentro somem e aparece o ponto de quem espera você (no Site); guardado
    clicar(vcx, &format!("vazio:{id}"));
    assert!(!tem(vcx, "sala:loja") && !tem(vcx, "sala:site") && !tem(vcx, "agente:ag2"));
    assert!(tem(vcx, &format!("vazio-espera:{id}")));
    let interface: serde_json::Value = p.read_with(vcx, |p, _| serde_json::from_str(&std::fs::read_to_string(&p.arquivo_interface).unwrap()).unwrap());
    assert!(interface["salasRecolhidas"].as_array().unwrap().iter().any(|x| *x == serde_json::json!(id)));
    clicar(vcx, &format!("vazio:{id}"));
    assert!(tem(vcx, "sala:loja") && !tem(vcx, &format!("vazio-espera:{id}")));

    // Adicionar projeto aqui… (recolhido antes: abre): qualquer pasta vira projeto fixo, dentro do vazio
    p.update(vcx, |p, _| {
        p.recolhidas.insert(id.clone());
    });
    redesenhar(vcx);
    clique_direito(vcx, &format!("vazio:{id}"));
    assert_eq!(rotulos(&p, vcx), ["Adicionar projeto aqui…", "Clonar repositório aqui…", "Mostrar os projetos", "Renomear…", "Remover projeto vazio"]);
    clicar(vcx, "menu:Adicionar projeto aqui…");
    assert!(vcx.did_prompt_for_paths());
    let novo = base.path().join("c/Novo");
    vcx.simulate_path_prompt_response(|o| {
        assert!(o.directories && !o.files && !o.multiple);
        Some(vec![novo.clone()])
    });
    redesenhar(vcx);
    assert_eq!(p.read_with(vcx, |p, _| p.fixadas_no_teste.clone()), [novo.to_string_lossy().to_string()]);
    let id_novo = nucleo::modelo::salas::normalize_cwd(&novo.to_string_lossy());
    assert_eq!(guardados(&p, vcx)[0].salas, ["loja".to_string(), "site".to_string(), id_novo.clone()]);
    assert!(!p.read_with(vcx, |p, _| p.recolhidas.contains(&id)), "o vazio abre");
    // o núcleo devolve o snapshot com a sala fixa nova: ela aparece dentro do vazio
    p.update(vcx, |p, cx| {
        p.escritorio.update(cx, |e, cx| {
            e.snapshot.rooms.push(sala(&id_novo, &novo, 4));
            cx.notify();
        })
    });
    redesenhar(vcx);
    assert!(dentro(vcx, &format!("sala:{id_novo}"), &dentro_dele));

    // a busca: a lista plana, com o caminho a partir do vazio
    p.update(vcx, |p, cx| {
        p.consulta = "api".into();
        cx.notify();
    });
    redesenhar(vcx);
    assert!(tem(vcx, "sala:api") && tem(vcx, "sala-caminho:api") && !tem(vcx, &format!("vazio:{id}")));
    let caminho = p.update(vcx, |p, cx| {
        let snap = p.escritorio.read(cx).snapshot.clone();
        let filtro = modelo::Filtro { consulta: p.consulta.clone(), ..Default::default() };
        p.itens_da_lateral(&snap, &filtro).into_iter().find_map(|i| match i {
            crate::vazios::ItemLateral::Sala(s) if s.grupo.sala.id == "api" => Some(s.acima),
            _ => None,
        })
    });
    assert_eq!(caminho, Some(vec!["Clientes".to_string(), "Loja".to_string()]));
    p.update(vcx, |p, cx| {
        p.consulta.clear();
        cx.notify();
    });
    redesenhar(vcx);

    // Renomear… (o mesmo campo, com o nome selecionado)
    clique_direito(vcx, &format!("vazio:{id}"));
    clicar(vcx, "menu:Renomear…");
    vcx.simulate_input("Arquivo");
    vcx.simulate_keystrokes("enter");
    redesenhar(vcx);
    assert_eq!(guardados(&p, vcx)[0].nome, "Arquivo");

    // Tirar do projeto vazio: o Site volta ao primeiro nível
    clique_direito(vcx, "sala:site");
    assert!(rotulos(&p, vcx).iter().any(|r| r == "Tirar do projeto vazio"));
    assert!(!rotulos(&p, vcx).iter().any(|r| r == "Mover para Arquivo"), "já está nele");
    clicar(vcx, "menu:Tirar do projeto vazio");
    assert!(tem(vcx, "sala:site") && !dentro(vcx, "sala:site", &dentro_dele));

    // Remover o vazio: os de dentro voltam ao primeiro nível (a Loja com o api dentro); nada mais muda
    let salas_antes = p.read_with(vcx, |p, cx| p.escritorio.read(cx).snapshot.rooms.len());
    clique_direito(vcx, &format!("vazio:{id}"));
    clicar(vcx, "menu:Remover projeto vazio");
    assert!(!tem(vcx, &format!("vazio:{id}")));
    assert!(tem(vcx, "sala:loja") && tem(vcx, &format!("sala:{id_novo}")) && dentro(vcx, "sala:api", "subprojetos:loja"));
    assert!(guardados(&p, vcx).is_empty());
    assert_eq!(p.read_with(vcx, |p, cx| p.escritorio.read(cx).snapshot.rooms.len()), salas_antes);
    assert_eq!(p.read_with(vcx, |p, _| p.fixadas_no_teste.len()), 1, "nada mais foi fixado nem desafixado");
    assert!(novo.is_dir(), "nada é apagado do disco");
}
