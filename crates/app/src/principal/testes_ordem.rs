//! Reordenar na barra lateral arrastando, com o mouse de verdade: os projetos do mesmo nível e as conversas da mesma
//! sala trocam de lugar (descendo, ficam depois do alvo; subindo, antes), e a ordem fica guardada.

use super::testes_arrasto::{agente, janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{arrastar, caixa, redesenhar};
use gpui::{TestAppContext, VisualTestContext};

fn sala(id: &str, path: &std::path::Path, slot: u32) -> nucleo::tipos::RoomInfo {
    let nome = path.file_name().unwrap().to_string_lossy().to_string();
    serde_json::from_value(serde_json::json!({ "id": id, "name": nome, "path": path.to_string_lossy(), "slot": slot, "pinned": true, "account": null })).unwrap()
}

fn topo(vcx: &mut VisualTestContext, seletor: &str) -> f32 {
    f32::from(caixa(vcx, seletor.into()).top())
}

fn soltar_em(vcx: &mut VisualTestContext, de: &str, em: &str) {
    let (a, b) = (caixa(vcx, de.into()).center(), caixa(vcx, em.into()).center());
    arrastar(vcx, a, b);
    redesenhar(vcx);
}

#[gpui::test]
fn projetos_e_conversas_mudam_de_ordem_arrastando(cx: &mut TestAppContext) {
    let base = tempfile::tempdir().unwrap();
    // o Um é um repositório git: o sub1 e o sub2 ficam dentro dele (os subprojetos)
    for d in ["a/Um", "b/Dois", "c/Tres", "a/Um/sub1", "a/Um/sub2", "a/Um/.git"] {
        std::fs::create_dir_all(base.path().join(d)).unwrap();
    }
    let mut s = snapshot(&base.path().join("a/Um"), &["ag1", "ag2", "ag3"]);
    s.rooms[0].name = "Um".into();
    s.rooms.push(sala("dois", &base.path().join("b/Dois"), 1));
    s.rooms.push(sala("tres", &base.path().join("c/Tres"), 2));
    s.rooms.push(sala("sub1", &base.path().join("a/Um/sub1"), 3));
    s.rooms.push(sala("sub2", &base.path().join("a/Um/sub2"), 4));
    s.agents.push(agente("ag9", "dois"));
    let (p, vcx) = janela(cx, s, Lugar::Embaixo);
    let dados = tempfile::tempdir().unwrap();
    p.update(vcx, |p, cx| {
        p.arquivo_interface = dados.path().join("interface.json");
        p.vazios.clear();
        p.recolhidas.clear();
        p.ordem_salas.clear();
        p.ordem_agentes.clear();
        cx.notify();
    });
    redesenhar(vcx);
    assert!(topo(vcx, "sala:sala") < topo(vcx, "sala:dois") && topo(vcx, "sala:dois") < topo(vcx, "sala:tres"));

    // o Tres sobe para cima do Um (subindo, fica antes do alvo)
    soltar_em(vcx, "sala:tres", "sala:sala");
    assert!(topo(vcx, "sala:tres") < topo(vcx, "sala:sala") && topo(vcx, "sala:sala") < topo(vcx, "sala:dois"));
    // o Tres desce até o Dois (descendo, fica depois)
    soltar_em(vcx, "sala:tres", "sala:dois");
    assert!(topo(vcx, "sala:sala") < topo(vcx, "sala:dois") && topo(vcx, "sala:dois") < topo(vcx, "sala:tres"));

    // os subprojetos trocam entre si
    assert!(topo(vcx, "sala:sub1") < topo(vcx, "sala:sub2"));
    soltar_em(vcx, "sala:sub2", "sala:sub1");
    assert!(topo(vcx, "sala:sub2") < topo(vcx, "sala:sub1"));
    // um subprojeto solto num projeto de outro nível não muda nada
    let antes = p.read_with(vcx, |p, _| p.ordem_salas.clone());
    soltar_em(vcx, "sala:sub1", "sala:dois");
    assert_eq!(p.read_with(vcx, |p, _| p.ordem_salas.clone()), antes);

    // as conversas da mesma sala: a terceira sobe para o lugar da primeira
    assert!(topo(vcx, "agente:ag1") < topo(vcx, "agente:ag3"));
    soltar_em(vcx, "agente:ag3", "agente:ag1");
    assert!(topo(vcx, "agente:ag3") < topo(vcx, "agente:ag1") && topo(vcx, "agente:ag1") < topo(vcx, "agente:ag2"));
    // de outra sala, não
    let antes = p.read_with(vcx, |p, _| p.ordem_agentes.clone());
    soltar_em(vcx, "agente:ag9", "agente:ag1");
    assert_eq!(p.read_with(vcx, |p, _| p.ordem_agentes.clone()), antes);

    // guardado e lido de volta
    let i = p.read_with(vcx, |p, _| Principal::ler_interface(&p.arquivo_interface));
    assert_eq!(i.ordem_salas, p.read_with(vcx, |p, _| p.ordem_salas.clone()));
    assert_eq!(i.ordem_agentes, ["ag3", "ag1", "ag2"]);
}

#[gpui::test]
fn os_projetos_do_centro_vazio_abrem_no_clique(cx: &mut TestAppContext) {
    let base = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(base.path().join("a/Um")).unwrap();
    std::fs::create_dir_all(base.path().join("b/Dois")).unwrap();
    let mut s = snapshot(&base.path().join("a/Um"), &["ag1"]);
    s.rooms.push(sala("dois", &base.path().join("b/Dois"), 1));
    let (p, vcx) = janela(cx, s, Lugar::Embaixo);
    p.update(vcx, |p, cx| {
        p.ide = None;
        p.gaveta_sala = None;
        cx.notify();
    });
    redesenhar(vcx);
    let centro = caixa(vcx, "centro-sala:dois".into()).center();
    vcx.simulate_click(centro, gpui::Modifiers::none());
    redesenhar(vcx);
    assert_eq!(p.read_with(vcx, |p, _| p.gaveta_sala.clone()).as_deref(), Some("dois"));
    assert!(p.read_with(vcx, |p, _| p.ide.is_some()));
}
