//! As janelas de conversa (uma para cada sessão): o sino e o clique numa notificação levam à janela da conversa que
//! chamou (a que já a mostra ou a que a tem numa aba), sem pôr um projeto no lugar de outro; e o terminal comum numa aba
//! ao lado da sessão, na própria janela.

use super::testes_arrasto::{abrir_agente, janela, onde, por_terminal, snapshot};
use super::*;
use crate::conversa::Conversa;
use crate::ide::testes_arrasto::{pasta_com, redesenhar};
use crate::painel::Aba;
use gpui::{AnyWindowHandle, TestAppContext, VisualTestContext};
use nucleo::tipos::AgentStatus;

type Janela = (AnyWindowHandle, Entity<Conversa>);

fn janelas(cx: &mut TestAppContext) -> Vec<Janela> {
    cx.update(|cx| crate::janela_conversa::abertas(cx))
}

/// Em que agente está cada janela de conversa, na ordem em que abriram.
fn mostram(cx: &mut TestAppContext) -> Vec<String> {
    janelas(cx).iter().map(|(_, c)| c.read_with(cx, |c, _| c.agente_id.clone()).unwrap_or_default()).collect()
}

fn na_frente(cx: &mut TestAppContext) -> Option<gpui::WindowId> {
    cx.update(|cx| cx.active_window()).map(|w| w.window_id())
}

/// O agente fica esperando você (o sino das outras janelas acende).
fn esperar(esc: &Entity<Escritorio>, cx: &mut TestAppContext, id: &str) {
    esc.update(cx, |e, cx| {
        e.snapshot.agents.iter_mut().find(|a| a.id == id).unwrap().status = AgentStatus::Waiting;
        cx.notify();
    });
    cx.run_until_parked();
}

/// O agente passa para um projeto só dele (as abas de uma janela são as sessões da mesma sala).
fn em_outro_projeto(esc: &Entity<Escritorio>, cx: &mut TestAppContext, id: &str) {
    esc.update(cx, |e, cx| {
        let mut sala = e.snapshot.rooms[0].clone();
        sala.id = format!("sala-{id}");
        sala.name = sala.id.clone();
        e.snapshot.agents.iter_mut().find(|a| a.id == id).unwrap().room_id = sala.id.clone();
        e.snapshot.rooms.push(sala);
        cx.notify();
    });
    cx.run_until_parked();
}

fn clicar(j: &Janela, cx: &mut TestAppContext, seletor: &'static str) {
    let mut v = VisualTestContext::from_window(j.0, cx);
    redesenhar(&mut v);
    let b = v.debug_bounds(seletor).unwrap_or_else(|| panic!("sem {seletor} na janela"));
    v.simulate_click(b.center(), gpui::Modifiers::none());
    redesenhar(&mut v);
}

fn tem(j: &Janela, cx: &mut TestAppContext, seletor: &'static str) -> bool {
    let mut v = VisualTestContext::from_window(j.0, cx);
    redesenhar(&mut v);
    v.debug_bounds(seletor).is_some()
}

/// Um clique na notificação do agente, pelo caminho do app (por um canal só deste teste).
fn clicar_na_notificacao(esc: &Entity<Escritorio>, cx: &mut TestAppContext, id: &str) {
    let (clicar, cliques) = futures::channel::mpsc::unbounded();
    cx.update(|cx| crate::janela_principal::atender_cliques(esc.clone(), cliques, cx));
    clicar.unbounded_send(crate::notificacoes::Clique { etiqueta: id.into(), conta: "acc".into(), sessao: id.into() }).unwrap();
    cx.run_until_parked();
}

/// A principal com o terminal separado ligado e uma janela em cada agente de `abertos` (a primeira é a separada).
fn no_modo_janelas(cx: &mut TestAppContext, pasta: &std::path::Path, agentes: &[&str], abertos: &[&str]) -> (Entity<Principal>, Entity<Escritorio>) {
    let (p, vcx) = janela(cx, snapshot(pasta, agentes), Lugar::Embaixo);
    let esc = p.read_with(vcx, |p, _| p.escritorio.clone());
    p.update(vcx, |p, cx| {
        p.terminal_separado = true;
        for (i, id) in abertos.iter().enumerate() {
            if i == 0 {
                p.abrir_agente(id.to_string(), None, cx);
            } else {
                p.abrir_outra_janela(id.to_string(), cx);
            }
        }
    });
    vcx.run_until_parked();
    (p, esc)
}

/// O clique num agente da barra lateral da principal.
fn escolher(p: &Entity<Principal>, cx: &mut TestAppContext, id: &str) {
    p.update(cx, |p, cx| p.abrir_agente(id.into(), None, cx));
    cx.run_until_parked();
}

/// Um clique no meio da janela (na conversa).
fn clicar_no_meio(j: &Janela, cx: &mut TestAppContext) {
    let mut v = VisualTestContext::from_window(j.0, cx);
    redesenhar(&mut v);
    let meio = v.update(|w, _| w.viewport_size());
    v.simulate_click(gpui::point(meio.width / 2., meio.height / 2.), gpui::Modifiers::none());
    v.run_until_parked();
}

/// O foco fica na janela por este tempo (com o foco seguindo o mouse, é passar por cima dela).
fn focar_por(j: &Janela, cx: &mut TestAppContext, ms: u64) {
    j.0.update(cx, |_, w, _| w.activate_window()).unwrap();
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_millis(ms));
    cx.run_until_parked();
}

fn focar_a_principal(cx: &mut TestAppContext) {
    let principal = cx.update(|cx| crate::janela_principal::aberta(cx)).unwrap().0;
    principal.update(cx, |_, w, _| w.activate_window()).unwrap();
    cx.run_until_parked();
}

const CINCO: [&str; 5] = ["ag1", "ag2", "ag3", "ag4", "ag5"];

#[gpui::test]
fn o_agente_escolhido_vai_para_a_ultima_janela_usada(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, _esc) = no_modo_janelas(cx, pasta.path(), &CINCO, &["ag1", "ag2", "ag3"]);
    let abertas = janelas(cx);
    // o clique na segunda, e a volta à principal passando por cima da primeira
    clicar_no_meio(&abertas[1], cx);
    focar_por(&abertas[0], cx, 300);
    focar_a_principal(cx);
    cx.executor().advance_clock(std::time::Duration::from_secs(5));
    escolher(&p, cx, "ag4");
    assert_eq!(mostram(cx), ["ag1", "ag4", "ag3"]);
    // continua nela enquanto nenhuma outra for usada
    focar_a_principal(cx);
    escolher(&p, cx, "ag5");
    assert_eq!(mostram(cx), ["ag1", "ag5", "ag3"]);
    // digitar também conta
    let mut v = VisualTestContext::from_window(abertas[2].0, cx);
    redesenhar(&mut v);
    v.simulate_keystrokes("a");
    focar_a_principal(cx);
    escolher(&p, cx, "ag2");
    assert_eq!(mostram(cx), ["ag1", "ag5", "ag2"]);
    // e o foco parado nela, sem clique
    focar_por(&abertas[0], cx, 1100);
    focar_a_principal(cx);
    escolher(&p, cx, "ag4");
    assert_eq!(mostram(cx), ["ag4", "ag5", "ag2"]);
}

#[gpui::test]
fn a_janela_recem_aberta_e_a_ultima_usada(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, _esc) = no_modo_janelas(cx, pasta.path(), &CINCO, &["ag1", "ag2"]);
    focar_a_principal(cx);
    escolher(&p, cx, "ag3");
    assert_eq!(mostram(cx), ["ag1", "ag3"]);
}

#[gpui::test]
fn o_agente_que_ja_tem_janela_nao_toma_o_lugar_de_outro(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, _esc) = no_modo_janelas(cx, pasta.path(), &CINCO, &["ag1", "ag2", "ag3"]);
    let abertas = janelas(cx);
    clicar_no_meio(&abertas[1], cx);
    focar_a_principal(cx);
    for (id, i) in [("ag3", 2), ("ag1", 0)] {
        escolher(&p, cx, id);
        assert_eq!(mostram(cx), ["ag1", "ag2", "ag3"]);
        assert_eq!(na_frente(cx), Some(abertas[i].0.window_id()));
    }
}

#[gpui::test]
fn fechada_a_ultima_usada_vale_a_de_antes(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, _esc) = no_modo_janelas(cx, pasta.path(), &CINCO, &["ag1", "ag2", "ag3"]);
    let abertas = janelas(cx);
    clicar_no_meio(&abertas[1], cx);
    clicar_no_meio(&abertas[0], cx);
    // só a primeira tem o botão de voltar para dentro
    assert!(!tem(&abertas[1], cx, "separar"));
    abertas[0].0.update(cx, |_, w, _| w.remove_window()).unwrap();
    cx.run_until_parked();
    escolher(&p, cx, "ag4");
    assert_eq!(mostram(cx), ["ag4", "ag3"]);
    // sem a separada, a que recebeu a conversa fica no lugar dela
    assert_eq!(abertas[1].1.read_with(cx, |c, _| c.fora), Some(crate::conversa::Fora::Separada));
    assert_eq!(abertas[2].1.read_with(cx, |c, _| c.fora), Some(crate::conversa::Fora::Extra));
    // com todas fechadas, abre uma
    for j in &abertas[1..] {
        j.0.update(cx, |_, w, _| w.remove_window()).unwrap();
    }
    cx.run_until_parked();
    escolher(&p, cx, "ag5");
    assert_eq!(mostram(cx), ["ag5"]);
    assert_eq!(janelas(cx)[0].1.read_with(cx, |c, _| c.fora), Some(crate::conversa::Fora::Separada));
}

#[gpui::test]
fn levar_para_uma_janela_separada_nao_mexe_nas_avulsas(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, vcx) = janela(cx, snapshot(pasta.path(), &CINCO), Lugar::Embaixo);
    abrir_agente(&p, vcx, "ag2", Some(Lugar::Embaixo));
    p.update(vcx, |p, cx| p.abrir_outra_janela("ag1".into(), cx));
    vcx.run_until_parked();
    p.update(vcx, |p, cx| p.separar_conversa(Some("ag2".into()), cx));
    vcx.run_until_parked();
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    // voltar para dentro continua fechando só a separada, e a conversa aparece na principal
    let separada = janelas(cx)[1].clone();
    separada.0.update(cx, |_, w, cx| {
        let f = separada.1.read(cx).ao_separar.clone().unwrap();
        f(Some("ag2".into()), w, cx);
    }).unwrap();
    cx.run_until_parked();
    assert_eq!(mostram(cx), ["ag1"]);
    assert!(!p.read_with(cx, |p, _| p.terminal_separado));
    assert_eq!(onde(&p, &mut VisualTestContext::from_window(janelas(cx)[0].0, cx), "ag2"), Some(Lugar::Embaixo));
}

#[gpui::test]
fn o_sino_leva_a_janela_da_conversa_e_a_dele_nao_muda(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (_p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2"], &["ag1", "ag2"]);
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    let abertas = janelas(cx);
    esperar(&esc, cx, "ag2");
    abertas[0].0.update(cx, |_, w, _| w.activate_window()).unwrap();
    clicar(&abertas[0], cx, "sino");
    // cada janela continua na conversa dela, nenhuma a mais, e a do agente 2 veio para a frente
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    assert_eq!(na_frente(cx), Some(abertas[1].0.window_id()));
    // e na volta (da outra janela, que não é a separada)
    esperar(&esc, cx, "ag1");
    clicar(&abertas[1], cx, "sino");
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    assert_eq!(na_frente(cx), Some(abertas[0].0.window_id()));
}

#[gpui::test]
fn o_sino_de_uma_conversa_sem_janela_abre_mais_uma(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (_p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2", "ag3"], &["ag1"]);
    em_outro_projeto(&esc, cx, "ag2");
    em_outro_projeto(&esc, cx, "ag3");
    let abertas = janelas(cx);
    esperar(&esc, cx, "ag2");
    clicar(&abertas[0], cx, "sino");
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    // com vários esperando, a lista do sino faz o mesmo
    esperar(&esc, cx, "ag3");
    clicar(&abertas[0], cx, "sino");
    clicar(&abertas[0], cx, "sino:ag3");
    assert_eq!(mostram(cx), ["ag1", "ag2", "ag3"]);
    clicar(&abertas[0], cx, "sino");
    clicar(&abertas[0], cx, "sino:ag2");
    assert_eq!(mostram(cx), ["ag1", "ag2", "ag3"]);
    assert_eq!(na_frente(cx), Some(janelas(cx)[1].0.window_id()));
}

#[gpui::test]
fn o_sino_de_uma_aba_da_propria_janela_so_troca_de_aba(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2"], &["ag1"]);
    // nem a aba esquecida no painel da principal (fechado) tira a pessoa da janela em que ela está
    p.update(cx, |p, cx| p.painel.update(cx, |c, _| c.painel.push(Aba::Claude("ag2".into()))));
    let abertas = janelas(cx);
    assert!(tem(&abertas[0], cx, "janela-aba:ag2"));
    por_shell(&abertas[0], cx, "s1");
    abertas[0].0.update(cx, |_, w, _| w.activate_window()).unwrap();
    esperar(&esc, cx, "ag2");
    clicar(&abertas[0], cx, "sino");
    assert_eq!(mostram(cx), ["ag2"]);
    assert_eq!(na_frente(cx), Some(abertas[0].0.window_id()));
    // a sessão fica à vista, e o terminal comum continua na aba dele
    assert_eq!(ativa(&abertas[0], cx), Some(Aba::Claude("ag2".into())));
    assert!(tem(&abertas[0], cx, "janela-aba:shell:s1"));
    // e de volta
    esperar(&esc, cx, "ag1");
    clicar(&abertas[0], cx, "sino");
    assert_eq!(mostram(cx), ["ag1"]);
}

#[gpui::test]
fn o_sino_de_outro_projeto_leva_a_janela_que_tem_a_aba(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2", "ag3"], &["ag1", "ag2"]);
    em_outro_projeto(&esc, cx, "ag1");
    let abertas = janelas(cx);
    esperar(&esc, cx, "ag3");
    abertas[0].0.update(cx, |_, w, _| w.activate_window()).unwrap();
    clicar(&abertas[0], cx, "sino");
    // a janela do sino continua no projeto dela; a do projeto do agente 3 veio para a frente, na aba dele
    assert_eq!(mostram(cx), ["ag1", "ag3"]);
    assert_eq!(na_frente(cx), Some(abertas[1].0.window_id()));
    // a notificação e o próximo pedido, na principal, também só trocam de aba
    clicar_na_notificacao(&esc, cx, "ag2");
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    p.update(cx, |p, cx| p.atender("ag3".into(), None, cx));
    cx.run_until_parked();
    assert_eq!(mostram(cx), ["ag1", "ag3"]);
    // o subagente de uma aba: a de quem o chamou
    esc.update(cx, |e, cx| {
        let mut s = super::testes_arrasto::agente("sub", "sala");
        s.kind = nucleo::tipos::AgentKind::Sub;
        s.parent_id = Some("ag2".into());
        e.snapshot.agents.push(s);
        cx.notify();
    });
    clicar_na_notificacao(&esc, cx, "sub");
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
}

#[gpui::test]
fn sem_o_modo_janelas_a_notificacao_nao_troca_a_aba_da_outra_janela(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2"], &["ag1"]);
    p.update(cx, |p, _| p.terminal_separado = false);
    clicar_na_notificacao(&esc, cx, "ag2");
    assert_eq!(mostram(cx), ["ag1"]);
    assert_eq!(p.read_with(cx, |p, _| p.selecionado.clone()).as_deref(), Some("ag2"));
}

#[gpui::test]
fn o_sino_mostra_na_principal_a_sessao_que_esta_nela(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, vcx) = janela(cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Embaixo);
    let esc = p.read_with(vcx, |p, _| p.escritorio.clone());
    abrir_agente(&p, vcx, "ag2", Some(Lugar::Embaixo));
    p.update(vcx, |p, cx| {
        p.painel_aberto = false;
        p.abrir_outra_janela("ag1".into(), cx);
    });
    vcx.run_until_parked();
    assert_eq!(onde(&p, vcx, "ag2"), Some(Lugar::Embaixo));
    let principal = cx.update(|cx| crate::janela_principal::aberta(cx)).unwrap().0.window_id();
    let abertas = janelas(cx);
    em_outro_projeto(&esc, cx, "ag2");
    esperar(&esc, cx, "ag2");
    clicar(&abertas[0], cx, "sino");
    assert_eq!(mostram(cx), ["ag1"]);
    assert_eq!(na_frente(cx), Some(principal));
    assert!(p.read_with(cx, |p, _| p.painel_aberto));
    assert_eq!(p.read_with(cx, |p, cx| p.painel.read(cx).agente_id.clone()).as_deref(), Some("ag2"));
}

#[gpui::test]
fn com_a_principal_fechada_o_sino_continua_levando_a_janela(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2", "ag3"], &["ag1"]);
    em_outro_projeto(&esc, cx, "ag2");
    let principal = cx.update(|cx| crate::janela_principal::aberta(cx)).unwrap().0;
    principal.update(cx, |_, w, _| w.remove_window()).unwrap();
    drop(p);
    cx.run_until_parked();
    let abertas = janelas(cx);
    esperar(&esc, cx, "ag2");
    clicar(&abertas[0], cx, "sino");
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    clicar(&abertas[0], cx, "sino");
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    assert_eq!(na_frente(cx), Some(janelas(cx)[1].0.window_id()));
    // a notificação também: a janela da conversa já basta, a principal continua fechada
    clicar_na_notificacao(&esc, cx, "ag1");
    assert_eq!(na_frente(cx), Some(abertas[0].0.window_id()));
    assert!(cx.update(|cx| crate::janela_principal::aberta(cx)).is_none());
    // e a que é uma aba de uma janela aberta também
    let segunda = janelas(cx)[1].0;
    segunda.update(cx, |_, w, _| w.activate_window()).unwrap();
    clicar_na_notificacao(&esc, cx, "ag3");
    assert_eq!(mostram(cx), ["ag3", "ag2"]);
    assert_eq!(na_frente(cx), Some(abertas[0].0.window_id()));
    assert!(cx.update(|cx| crate::janela_principal::aberta(cx)).is_none());
}

#[gpui::test]
fn a_notificacao_leva_a_janela_da_conversa(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2", "ag3"], &["ag1", "ag2"]);
    em_outro_projeto(&esc, cx, "ag3");
    let abertas = janelas(cx);
    let selecionado = p.read_with(cx, |p, _| p.selecionado.clone());
    clicar_na_notificacao(&esc, cx, "ag2");
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    assert_eq!(na_frente(cx), Some(abertas[1].0.window_id()));
    // a principal nem se mexe
    assert_eq!(p.read_with(cx, |p, _| p.selecionado.clone()), selecionado);
    // a conversa sem janela ganha a dela
    clicar_na_notificacao(&esc, cx, "ag3");
    assert_eq!(mostram(cx), ["ag1", "ag2", "ag3"]);
}

#[gpui::test]
fn sem_o_modo_janelas_a_notificacao_mostra_o_agente_na_principal(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, vcx) = janela(cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Embaixo);
    let esc = p.read_with(vcx, |p, _| p.escritorio.clone());
    clicar_na_notificacao(&esc, cx, "ag2");
    assert!(janelas(cx).is_empty());
    assert_eq!(p.read_with(cx, |p, _| p.selecionado.clone()).as_deref(), Some("ag2"));
}

#[gpui::test]
fn o_subagente_que_chama_leva_a_janela_de_quem_o_chamou(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (_p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2"], &["ag1", "ag2"]);
    let abertas = janelas(cx);
    esc.update(cx, |e, cx| {
        let mut s = super::testes_arrasto::agente("sub", "sala");
        s.kind = nucleo::tipos::AgentKind::Sub;
        s.parent_id = Some("ag2".into());
        e.snapshot.agents.push(s);
        cx.notify();
    });
    clicar_na_notificacao(&esc, cx, "sub");
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
    assert_eq!(na_frente(cx), Some(abertas[1].0.window_id()));
}

/// Um terminal comum (sem processo) na janela, à vista.
fn por_shell(j: &Janela, cx: &mut TestAppContext, id: &str) {
    let id = id.to_string();
    let c = j.1.clone();
    j.0.update(cx, |_, _, cx| {
        let t = cx.new(|cx| terminal::TerminalView::new(cx, crate::terminal_ui::cores(crate::tema::Tema::global(cx))));
        c.update(cx, |c, cx| c.por_shell_de_teste(id, t, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

fn ativa(j: &Janela, cx: &mut TestAppContext) -> Option<Aba> {
    j.1.read_with(cx, |c, _| c.aba_ativa())
}

#[gpui::test]
fn o_terminal_comum_fica_numa_aba_ao_lado_da_sessao(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (_p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1", "ag2"], &["ag1", "ag2"]);
    // uma sessão só na sala da janela: a barra mostra o nome, sem abas
    esc.update(cx, |e, cx| {
        e.snapshot.agents[1].room_id = "outra".into();
        cx.notify();
    });
    let abertas = janelas(cx);
    let j = &abertas[0];
    por_terminal(&j.1, &mut VisualTestContext::from_window(j.0, cx), "p-ag1");
    // na janela, o botão do terminal é o da aba (e não o do sistema)
    assert!(tem(j, cx, "barra-terminal-na-aba"));
    assert!(!tem(j, cx, "barra-terminal-externo"));
    assert!(!tem(j, cx, "janela-aba:ag1"));
    por_shell(j, cx, "s1");
    assert_eq!(ativa(j, cx), Some(Aba::Shell("s1".into())));
    assert!(tem(j, cx, "painel-shell"));
    assert!(tem(j, cx, "janela-aba:shell:s1"));
    // só nesta janela
    assert!(!tem(&abertas[1], cx, "janela-aba:shell:s1"));
    // a aba da sessão traz o Claude de volta; a do terminal, o terminal; o botão continua ali para abrir outro
    clicar(j, cx, "janela-aba:ag1");
    assert_eq!(ativa(j, cx), Some(Aba::Claude("ag1".into())));
    assert!(!tem(j, cx, "painel-shell"));
    clicar(j, cx, "janela-aba:shell:s1");
    assert!(tem(j, cx, "painel-shell"));
    assert!(tem(j, cx, "barra-terminal-na-aba"));
    // o sino e a notificação chamam a sessão: ela volta à frente do terminal
    clicar_na_notificacao(&esc, cx, "ag1");
    assert_eq!(ativa(j, cx), Some(Aba::Claude("ag1".into())));
    // o "×" do terminal que está atrás não mexe no que está à vista; o do à vista mostra a sessão
    por_shell(j, cx, "s2");
    clicar(j, cx, "fechar-shell:s1");
    assert_eq!(ativa(j, cx), Some(Aba::Shell("s2".into())));
    clicar(j, cx, "fechar-shell:s2");
    assert_eq!(ativa(j, cx), Some(Aba::Claude("ag1".into())));
    // sem terminal, a barra volta a mostrar só o nome
    assert!(!tem(j, cx, "janela-aba:ag1"));
    assert_eq!(mostram(cx), ["ag1", "ag2"]);
}

#[gpui::test]
fn o_exit_fecha_a_aba_do_terminal_da_janela(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (_p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1"], &["ag1"]);
    let abertas = janelas(cx);
    let j = &abertas[0];
    por_shell(j, cx, "s1");
    let shell = |saiu: bool| -> nucleo::tipos::PtyInfo {
        serde_json::from_value(serde_json::json!({ "id": "s1", "shell": true, "resumed": null, "fromAgent": null, "forkedFrom": null, "exitedAt": saiu.then_some(1), "exitCode": null })).unwrap()
    };
    esc.update(cx, |e, cx| {
        e.snapshot.ptys.push(shell(false));
        cx.notify();
    });
    assert!(tem(j, cx, "painel-shell"));
    esc.update(cx, |e, cx| {
        *e.snapshot.ptys.last_mut().unwrap() = shell(true);
        cx.notify();
    });
    assert!(!tem(j, cx, "painel-shell"));
    assert_eq!(ativa(j, cx), Some(Aba::Claude("ag1".into())));
}

#[gpui::test]
fn a_janela_fechada_encerra_os_terminais_dela(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (_p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1"], &["ag1"]);
    let da_conversa = esc.read_with(cx, |e, _| crate::modelo::pasta_do_agente(&e.snapshot.agents[0]));
    let livres = |cx: &mut TestAppContext| cx.update(|cx| crate::janela_conversa::shells_sem_janela(&da_conversa, cx));
    let j = janelas(cx).remove(0);
    por_shell(&j, cx, "s1");
    // enquanto está numa janela, nenhuma outra o pega
    assert!(livres(cx).is_empty());
    let janela = j.0;
    drop(j);
    janela.update(cx, |_, w, _| w.remove_window()).unwrap();
    cx.run_until_parked();
    assert!(janelas(cx).is_empty());
    assert!(livres(cx).is_empty(), "o terminal acabou com a janela");
    // um que ficou guardado (o app fechou com ele aberto) espera a próxima janela da pasta, e só dela
    cx.update(|cx| crate::janela_conversa::guardar_shell("s2", &da_conversa, gpui::WeakEntity::new_invalid(), cx));
    assert_eq!(livres(cx), ["s2"]);
    assert!(cx.update(|cx| crate::janela_conversa::shells_sem_janela("/outra/pasta", cx)).is_empty());
}

#[gpui::test]
fn o_app_fechando_com_a_janela_aberta_nao_encerra_o_terminal_dela(cx: &mut TestAppContext) {
    let pasta = pasta_com(&[]);
    let (p, esc) = no_modo_janelas(cx, pasta.path(), &["ag1"], &["ag1"]);
    let da_conversa = esc.read_with(cx, |e, _| crate::modelo::pasta_do_agente(&e.snapshot.agents[0]));
    let j = janelas(cx).remove(0);
    por_shell(&j, cx, "s1");
    drop((j, p));
    cx.update(|cx| cx.shutdown());
    assert_eq!(cx.update(|cx| crate::janela_conversa::shells_sem_janela(&da_conversa, cx)), ["s1"]);
}
