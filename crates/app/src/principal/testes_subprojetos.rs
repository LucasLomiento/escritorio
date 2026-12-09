//! Os subprojetos na barra lateral, com o mouse de verdade: a sala cuja pasta fica dentro da de outra aparece dentro
//! dela (Modelos ▸ 3D, 2D; Modelos2 é irmã e fica de fora), recolher a mãe esconde os filhos e mostra o ponto de quem
//! espera você num deles, "Adicionar subpasta…" com o seletor de pastas fingido, "Mostrar como projeto separado" e a
//! busca, que acha o subprojeto e mostra o caminho da mãe.

use super::testes_arrasto::{agente, janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{caixa, redesenhar};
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
    let (a, b) = (caixa(vcx, de.into()), caixa(vcx, em.into()));
    a.left() >= b.left() && a.right() <= b.right() && a.top() >= b.top() && a.bottom() <= b.bottom()
}

fn sala(id: &str, path: &std::path::Path, slot: u32) -> nucleo::tipos::RoomInfo {
    let nome = path.file_name().unwrap().to_string_lossy().to_string();
    serde_json::from_value(serde_json::json!({ "id": id, "name": nome, "path": path.to_string_lossy(), "slot": slot, "pinned": true, "account": null })).unwrap()
}

fn avisos(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Vec<String> {
    p.read_with(vcx, |p, _| p.toasts.lista.iter().map(|t| t.aviso.text.clone()).collect())
}

#[gpui::test]
fn subprojetos_dentro_da_mae_recolher_ponto_de_espera_e_adicionar_subpasta(cx: &mut TestAppContext) {
    // Modelos (a sala "sala", com uma conversa), Modelos/3D (fixa, vazia), Modelos/2D (com alguém esperando você),
    // Modelos/3D/peças (dentro do 3D) e Modelos2, irmã com o nome parecido
    let base = tempfile::tempdir().unwrap();
    let modelos = base.path().join("Modelos");
    // o Modelos é um repositório git: as subpastas dele ficam dentro sem ninguém pedir
    for d in ["3D/peças", "2D", "Novo", ".git"] {
        std::fs::create_dir_all(modelos.join(d)).unwrap();
    }
    std::fs::create_dir_all(base.path().join("Modelos2")).unwrap();
    std::fs::create_dir_all(base.path().join("Fora")).unwrap();
    let mut s = snapshot(&modelos, &["ag1"]);
    s.rooms[0].name = "Modelos".into();
    s.rooms.push(sala("3d", &modelos.join("3D"), 1));
    s.rooms.push(sala("2d", &modelos.join("2D"), 2));
    s.rooms.push(sala("m2", &base.path().join("Modelos2"), 3));
    s.rooms.push(sala("pecas", &modelos.join("3D").join("peças"), 4));
    let mut ag2 = agente("ag2", "2d");
    ag2.status = AgentStatus::Waiting;
    s.agents.push(ag2);
    let (p, vcx) = janela(cx, s, Lugar::Embaixo);
    // o interface.json da pasta de dados é de todos os testes: nada recolhido nem separado de antes
    p.update(vcx, |p, cx| {
        p.recolhidas.clear();
        p.soltas.clear();
        p.dentro.clear();
        cx.notify();
    });
    redesenhar(vcx);

    // o 3D e o 2D ficam dentro do Modelos, um degrau para dentro; o peças dentro do 3D; o Modelos2 fora
    assert!(tem(vcx, "subprojetos:sala"));
    assert!(dentro(vcx, "sala:3d", "subprojetos:sala") && dentro(vcx, "sala:2d", "subprojetos:sala"));
    assert!(dentro(vcx, "sala:pecas", "subprojetos:3d"));
    assert!(!dentro(vcx, "sala:m2", "subprojetos:sala"), "Modelos2 não é subpasta de Modelos");
    assert!(caixa(vcx, "sala:3d".into()).left() > caixa(vcx, "sala:sala".into()).left());
    // as conversas do 2D ficam nele; o subprojeto vazio não mostra o aviso de sem sessão só por ter filho
    assert!(dentro(vcx, "agente:ag2", "subprojetos:sala") && !dentro(vcx, "agente:ag1", "subprojetos:sala"));
    assert!(!tem(vcx, "sala-vazia:3d") && tem(vcx, "sala-vazia:pecas"));
    // aberta, a mãe não mostra o ponto (o 2D mostra a conversa esperando)
    assert!(!tem(vcx, "sala-espera:sala"));

    // recolher a mãe: os filhos somem e o ponto de quem espera você no 2D aparece nela; guardado
    clicar(vcx, "sala-seta:sala");
    assert!(!tem(vcx, "subprojetos:sala") && !tem(vcx, "sala:3d") && !tem(vcx, "agente:ag2"));
    assert!(tem(vcx, "sala-espera:sala"), "o ponto de espera do filho aparece na mãe recolhida");
    assert!(p.read_with(vcx, |p, _| p.recolhidas.contains("sala")));
    let guardado: serde_json::Value = p.read_with(vcx, |p, _| serde_json::from_str(&std::fs::read_to_string(&p.arquivo_interface).unwrap()).unwrap());
    assert!(guardado["salasRecolhidas"].as_array().unwrap().iter().any(|x| x == "sala"));
    // recolher só o filho: a mãe aberta, o 3D sem o peças
    clicar(vcx, "sala-seta:sala");
    clicar(vcx, "sala-seta:3d");
    assert!(tem(vcx, "sala:3d") && !tem(vcx, "sala:pecas"));
    clicar(vcx, "sala-seta:3d");

    // o menu do projeto tem Adicionar subpasta…; o do subprojeto, Mostrar como projeto separado
    clique_direito(vcx, "sala:sala");
    assert!(tem(vcx, "menu:Adicionar subpasta…") && !tem(vcx, "menu:Mostrar como projeto separado"));
    // o seletor (fingido) de pastas: uma fora do projeto não vale
    clicar(vcx, "menu:Adicionar subpasta…");
    assert!(vcx.did_prompt_for_paths());
    vcx.simulate_path_prompt_response(|o| {
        assert!(o.directories && !o.files && !o.multiple, "uma pasta só");
        Some(vec![base.path().join("Fora")])
    });
    redesenhar(vcx);
    assert!(avisos(&p, vcx).iter().any(|a| a.contains("dentro do projeto")), "{:?}", avisos(&p, vcx));
    assert!(p.read_with(vcx, |p, _| p.fixadas_no_teste.is_empty()));
    // a de dentro vai para as fixas (pelo núcleo), com a mãe aberta
    p.update(vcx, |p, _| {
        p.recolhidas.insert("sala".into());
    });
    clique_direito(vcx, "sala:sala");
    clicar(vcx, "menu:Adicionar subpasta…");
    vcx.simulate_path_prompt_response(|_| Some(vec![modelos.join("Novo")]));
    redesenhar(vcx);
    let fixadas = p.read_with(vcx, |p, _| p.fixadas_no_teste.clone());
    assert_eq!(fixadas, [modelos.join("Novo").to_string_lossy().to_string()]);
    assert!(!p.read_with(vcx, |p, _| p.recolhidas.contains("sala")), "a mãe abre para o subprojeto novo aparecer");
    // o núcleo devolve o snapshot com a sala fixa nova: ela aparece dentro do Modelos
    p.update(vcx, |p, cx| {
        p.escritorio.update(cx, |e, cx| {
            e.snapshot.rooms.push(sala("novo", &modelos.join("Novo"), 5));
            cx.notify();
        })
    });
    redesenhar(vcx);
    assert!(dentro(vcx, "sala:novo", "subprojetos:sala"));

    // Mostrar como projeto separado: o 3D (com o peças dentro) vai para o primeiro nível; e volta
    clique_direito(vcx, "sala:3d");
    clicar(vcx, "menu:Mostrar como projeto separado");
    assert!(!dentro(vcx, "sala:3d", "subprojetos:sala") && dentro(vcx, "sala:pecas", "subprojetos:3d"));
    assert!(p.read_with(vcx, |p, _| p.soltas.contains("3d")));
    clique_direito(vcx, "sala:3d");
    assert!(tem(vcx, "menu:Mostrar dentro de Modelos"));
    clicar(vcx, "menu:Mostrar dentro de Modelos");
    assert!(dentro(vcx, "sala:3d", "subprojetos:sala"));

    // a busca acha o subprojeto (vazio, pelo nome) e mostra o caminho da mãe
    p.update(vcx, |p, cx| {
        p.consulta = "peças".into();
        cx.notify();
    });
    redesenhar(vcx);
    assert!(tem(vcx, "sala:pecas") && tem(vcx, "sala-caminho:pecas") && !tem(vcx, "sala:sala"));
    assert!(!tem(vcx, "subprojetos:sala"), "buscando, a lista fica plana");
}

#[gpui::test]
fn pasta_de_trabalho_sem_git_nao_engole_os_projetos_de_dentro(cx: &mut TestAppContext) {
    // Work (sem git, como o ~/Work) com a Loja (um repositório) e o Docs (pasta solta) dentro
    let base = tempfile::tempdir().unwrap();
    let work = base.path().join("Work");
    for d in ["Loja/.git", "Docs"] {
        std::fs::create_dir_all(work.join(d)).unwrap();
    }
    let mut s = snapshot(&work, &["ag1"]);
    s.rooms[0].name = "Work".into();
    s.rooms.push(sala("loja", &work.join("Loja"), 1));
    s.rooms.push(sala("docs", &work.join("Docs"), 2));
    let (p, vcx) = janela(cx, s, Lugar::Embaixo);
    p.update(vcx, |p, cx| {
        p.recolhidas.clear();
        p.soltas.clear();
        p.dentro.clear();
        cx.notify();
    });
    redesenhar(vcx);
    // nenhum dos dois fica dentro do Work: o repositório é outro projeto, e o Work não é um
    assert!(!tem(vcx, "subprojetos:sala"));
    assert!(caixa(vcx, "sala:loja".into()).left() == caixa(vcx, "sala:sala".into()).left());

    // "Mostrar dentro de Work" põe o Docs dentro, guardado; "Mostrar como projeto separado" tira de novo
    clique_direito(vcx, "sala:docs");
    assert!(!tem(vcx, "menu:Mostrar como projeto separado"));
    clicar(vcx, "menu:Mostrar dentro de Work");
    assert!(dentro(vcx, "sala:docs", "subprojetos:sala") && !dentro(vcx, "sala:loja", "subprojetos:sala"));
    let guardado: serde_json::Value = p.read_with(vcx, |p, _| serde_json::from_str(&std::fs::read_to_string(&p.arquivo_interface).unwrap()).unwrap());
    assert!(guardado["salasDentro"].as_array().unwrap().iter().any(|x| x == "docs"));
    clique_direito(vcx, "sala:docs");
    clicar(vcx, "menu:Mostrar como projeto separado");
    assert!(!tem(vcx, "subprojetos:sala"));
    assert!(p.read_with(vcx, |p, _| p.soltas.contains("docs") && !p.dentro.contains("docs")));
}
