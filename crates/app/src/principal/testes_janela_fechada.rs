//! A janela principal fechada com o app na bandeja: ela sai de cena, os avisos passam a ser do app (o som e a
//! notificação do sistema) e o clique numa notificação ou a bandeja a abrem de novo, como estava, sem abrir uma
//! segunda.

use super::testes_arrasto::{agente, janela, snapshot};
use super::*;
use gpui::TestAppContext;
use nucleo::tipos::{Notice, NoticeLevel};
use std::time::Instant;

#[gpui::test]
fn com_a_janela_fechada_o_clique_numa_notificacao_e_a_bandeja_abrem_de_novo(cx: &mut TestAppContext) {
    let pasta = tempfile::tempdir().unwrap();
    let (p, vcx) = janela(cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Embaixo);
    let esc = p.read_with(vcx, |p, _| p.escritorio.clone());
    let primeira = vcx.update(|_, cx| crate::janela_principal::aberta(cx)).map(|(j, _)| j.window_id()).expect("a janela se registra ao abrir");
    // aberta, a bandeja traz a mesma
    let mesma = vcx.update(|_, cx| crate::janela_principal::trazer(&esc, cx)).and_then(|v| v.upgrade()).map(|v| v.entity_id());
    assert_eq!(mesma, Some(p.entity_id()));
    // a sala aberta na IDE e o painel de baixo aberto, com a sessão do agente 1 à vista
    p.update(vcx, |p, cx| p.receber_no_painel("ag1".into(), None, cx));
    p.update(vcx, |p, _| p.selecionado = None);
    assert_eq!(p.read_with(vcx, |p, _| p.ide.as_ref().map(|(id, _)| id.clone())).as_deref(), Some("sala"));
    // fechada (o X ou o Super+W): sai de cena
    vcx.update(|w, _| w.remove_window());
    drop(p);
    cx.run_until_parked();
    assert!(cx.update(|cx| crate::janela_principal::aberta(cx)).is_none());
    assert_eq!(cx.update(|cx| cx.windows().len()), 0);
    // o clique na notificação do agente 2 abre de novo, com ele selecionado (por um canal só deste teste: o do app é
    // de todos os testes)
    let (clicar, cliques) = futures::channel::mpsc::unbounded();
    cx.update(|cx| crate::janela_principal::atender_cliques(esc.clone(), cliques, cx));
    clicar.unbounded_send(crate::notificacoes::Clique { etiqueta: "ag2".into(), conta: "acc".into(), sessao: "ag2".into() }).unwrap();
    cx.run_until_parked();
    let (segunda, vista) = cx.update(|cx| crate::janela_principal::aberta(cx)).expect("abriu de novo");
    assert_ne!(segunda.window_id(), primeira);
    let nova = vista.upgrade().unwrap();
    assert_eq!(nova.read_with(cx, |p, _| p.selecionado.clone()).as_deref(), Some("ag2"));
    // e volta como estava: a sala na IDE e o painel de baixo aberto, com a sessão de antes
    assert_eq!(nova.read_with(cx, |p, _| p.ide.as_ref().map(|(id, _)| id.clone())).as_deref(), Some("sala"));
    assert!(nova.read_with(cx, |p, _| p.painel_aberto));
    assert_eq!(nova.read_with(cx, |p, cx| p.painel.read(cx).agente_id.clone()).as_deref(), Some("ag1"));
    // e a bandeja traz essa, sem abrir outra
    let trazida = cx.update(|cx| crate::janela_principal::trazer(&esc, cx)).and_then(|v| v.upgrade()).map(|v| v.entity_id());
    assert_eq!(trazida, Some(nova.entity_id()));
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
}

#[test]
fn com_a_janela_fechada_o_aviso_vira_notificacao_do_sistema() {
    let agentes = vec![agente("ag1", "sala")];
    let aviso = Notice {
        id: "n1".into(),
        level: NoticeLevel::Alert,
        text: "✋ Conversa ag1 precisa de você em sala: aprovar Bash".into(),
        agent_id: Some("ag1".into()),
        room_id: None,
        at: 0,
    };
    let prefs = crate::preferencias::Preferencias::default();
    let soar = |notificar| crate::janela_principal::soar_e_notificar(std::slice::from_ref(&aviso), &agentes, &prefs, &mut Default::default(), &mut Default::default(), notificar, Instant::now());
    let mostradas = soar(true);
    assert_eq!(mostradas.len(), 1);
    assert_eq!(mostradas[0].titulo, "Conversa ag1");
    assert_eq!(mostradas[0].tipo, crate::notificacoes::Tipo::Precisa);
    // com a janela em foco, só o som (os cartões são dela)
    assert!(soar(false).is_empty());
}
