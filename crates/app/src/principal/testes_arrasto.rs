//! A janela inteira (a principal, com a IDE, o painel de baixo e a janela solta) com o mouse de verdade: os eventos
//! entram na janela de teste da GPUI pelo mesmo caminho dos do sistema, com um quadro entre um e outro. E onde fica
//! cada sessão (`lugares.rs`).

use super::*;
use crate::ide::testes_arrasto::{abrir, arrastar, arrastar_vendo, caixa, dividir, focar_grupo, grupo_de, pasta_com, preparar, redesenhar};
use crate::painel::Aba;
use gpui::{Point, TestAppContext, VisualTestContext};

pub(crate) fn agente(id: &str, sala: &str) -> nucleo::tipos::AgentInfo {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": "main", "roomId": sala, "name": format!("Conversa {id}"), "look": "f", "role": "Agente principal",
        "sessionId": id, "account": "acc", "status": "idle", "statusSince": 0, "startedAt": 1, "lastEventAt": 0,
        "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
    }))
    .unwrap()
}

/// O escritório com uma sala (na pasta `raiz`) e os agentes dados, cada um com o Claude num terminal daqui.
pub(crate) fn snapshot(raiz: &std::path::Path, agentes: &[&str]) -> OfficeSnapshot {
    let mut s: OfficeSnapshot = serde_json::from_value(serde_json::json!({ "meta": {} })).unwrap();
    s.rooms.push(serde_json::from_value(serde_json::json!({ "id": "sala", "name": "sala", "path": raiz.to_string_lossy(), "account": null })).unwrap());
    for a in agentes {
        s.agents.push(agente(a, "sala"));
        s.ptys.push(serde_json::from_value(serde_json::json!({
            "id": format!("p-{a}"), "agentId": a, "shell": false, "cwd": raiz.to_string_lossy(), "resumed": null, "fromAgent": null,
            "forkedFrom": null, "exitedAt": null, "exitCode": null
        })).unwrap());
    }
    s
}

/// A janela principal com o escritório dado, a IDE da sala aberta e as sessões abrindo em `lugar` (as abas do
/// painel guardadas por outro teste não entram).
pub(super) fn janela(cx: &mut TestAppContext, snap: OfficeSnapshot, lugar: Lugar) -> (Entity<Principal>, &mut VisualTestContext) {
    preparar(cx);
    cx.update(|cx| crate::preferencias::Preferencias::mudar(cx, |p| p.mudar_lugar(lugar)));
    let fora: std::rc::Rc<std::cell::RefCell<Option<Entity<Principal>>>> = Default::default();
    let guarda = fora.clone();
    let primeiro = snap.agents.first().map(|a| a.id.clone());
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let esc = crate::escritorio::Escritorio::de_teste(snap, cx);
        let p = cx.new(|cx| Principal::novo(esc, window, cx));
        *guarda.borrow_mut() = Some(p.clone());
        gpui_kit::base::Root::new(p, window, cx)
    });
    let p = fora.borrow().clone().unwrap();
    p.update(vcx, |p, cx| {
        // o interface.json da pasta de dados é de todos os testes (rodam juntos): nada do painel guardado vale aqui
        p.painel.update(cx, |c, _| {
            c.painel.clear();
        });
        p.terminal_separado = false;
        p.selecionado = primeiro;
        p.abrir_ide_do_selecionado(cx);
        p.selecionado = None;
    });
    redesenhar(vcx);
    (p, vcx)
}

pub(super) fn ide_de(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Entity<crate::ide::Ide> {
    p.read_with(vcx, |p, _| p.ide.as_ref().map(|(_, i)| i.clone())).expect("a IDE da sala aberta")
}

pub(super) fn abrir_agente(p: &Entity<Principal>, vcx: &mut VisualTestContext, id: &str, lugar: Option<Lugar>) {
    p.update(vcx, |p, cx| p.abrir_agente(id.into(), lugar, cx));
    redesenhar(vcx);
}

pub(super) fn onde(p: &Entity<Principal>, vcx: &mut VisualTestContext, id: &str) -> Option<Lugar> {
    p.read_with(vcx, |p, cx| p.onde_esta(id, cx))
}

pub(super) fn abas_do_painel(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Vec<Aba> {
    p.read_with(vcx, |p, cx| p.painel.read(cx).painel.clone())
}

/// O que o Claude Code escreve: pede o mouse (cliques, arrasto e o formato SGR) e mostra texto.
const MOUSE_E_TEXTO: &[u8] = b"\x1b[?1000h\x1b[?1002h\x1b[?1006hClaude Code\r\n> ";

/// A tela do Claude (um terminal com texto e o mouse pedido pelo programa, como o Claude Code faz) na conversa.
pub(super) fn por_terminal(c: &Entity<crate::conversa::Conversa>, vcx: &mut VisualTestContext, pty: &str) {
    let pty = pty.to_string();
    vcx.update(|_, cx| {
        let t = cx.new(|cx| {
            let mut v = terminal::TerminalView::new(cx, crate::terminal_ui::cores(crate::tema::Tema::global(cx)));
            v.alimentar(MOUSE_E_TEXTO, cx);
            v
        });
        c.update(cx, |c, _| c.por_terminal_de_teste(pty, t));
    });
    redesenhar(vcx);
}

#[test]
fn aba_do_claude_do_painel_para_o_editor() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Embaixo);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir_agente(&p, vcx, "ag1", None);
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Embaixo));
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    por_terminal(&painel, vcx, "p-ag1");
    let de = caixa(vcx, "painel-aba:conversa:ag1".into()).center();
    let g = caixa(vcx, "ide-grupo:0".into());
    let ate = Point { x: g.left() + g.size.width * 0.3, y: g.center().y };
    arrastar_vendo(vcx, de, ate, |vcx| {
        // o grupo do editor fica marcado para receber a sessão
        assert_eq!(ide.read_with(vcx, |i, _| i.alvo_de_teste().0), Some((0, None)));
    });
    redesenhar(vcx);
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![0]);
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Editor));
    // saiu do painel, que ficou sem aba nenhuma e fechou
    assert!(abas_do_painel(&p, vcx).is_empty());
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
}

#[test]
fn aba_da_conversa_do_editor_para_o_painel() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir_agente(&p, vcx, "ag1", None);
    abrir_agente(&p, vcx, "ag2", Some(Lugar::Embaixo));
    assert_eq!((onde(&p, vcx, "ag1"), onde(&p, vcx, "ag2")), (Some(Lugar::Editor), Some(Lugar::Embaixo)));
    let c = ide.read_with(vcx, |i, _| i.conversa_de("ag1")).unwrap();
    por_terminal(&c, vcx, "p-ag1");
    let de = caixa(vcx, "aba:conversa:ag1:0".into()).center();
    let ate = caixa(vcx, "conversa:embaixo".into()).center();
    arrastar_vendo(vcx, de, ate, |vcx| {
        // o painel fica marcado para receber a sessão
        let painel = p.read_with(vcx, |p, _| p.painel.clone());
        assert!(painel.read_with(vcx, |c, _| c.recebendo()));
    });
    redesenhar(vcx);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag2".into()), Aba::Claude("ag1".into())]);
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Embaixo));
    assert!(grupo_de(&ide, vcx, "conversa:ag1").is_empty());
    // à vista no painel
    assert!(p.read_with(vcx, |p, cx| p.a_vista("ag1", cx)));
}

#[test]
fn aba_da_conversa_para_a_barra_do_painel_antes_de_outra() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir_agente(&p, vcx, "ag1", None);
    abrir_agente(&p, vcx, "ag2", Some(Lugar::Embaixo));
    let de = caixa(vcx, "aba:conversa:ag1:0".into()).center();
    let b = caixa(vcx, "painel-aba:conversa:ag2".into());
    // a metade da esquerda da aba da ag2: entra antes dela
    let ate = Point { x: b.left() + b.size.width * 0.25, y: b.center().y };
    arrastar(vcx, de, ate);
    redesenhar(vcx);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag1".into()), Aba::Claude("ag2".into())]);
    assert!(grupo_de(&ide, vcx, "conversa:ag1").is_empty());
}

#[test]
fn aba_da_conversa_para_a_faixa_com_o_painel_fechado() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir_agente(&p, vcx, "ag1", None);
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
    let de = caixa(vcx, "aba:conversa:ag1:0".into()).center();
    let g = caixa(vcx, "ide-grupo:0".into());
    // a faixa "Painel de baixo" aparece embaixo da área dos editores quando o arrasto começa
    let ate = Point { x: g.center().x, y: g.bottom() - gpui::px(20.) };
    arrastar_vendo(vcx, de, ate, |vcx| {
        assert!(vcx.debug_bounds("ide-soltar-embaixo").is_some(), "a faixa aparece");
        assert!(ide.read_with(vcx, |i, _| i.alvo_de_teste().1), "a faixa fica acesa com o mouse em cima");
    });
    redesenhar(vcx);
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Embaixo));
    assert!(p.read_with(vcx, |p, _| p.painel_aberto));
    assert!(grupo_de(&ide, vcx, "conversa:ag1").is_empty());
}

#[test]
fn aba_da_conversa_entre_grupos_na_janela_inteira() {
    let pasta = pasta_com(&["a.txt", "b.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir(&ide, vcx, "b.txt");
    dividir(&ide, vcx);
    focar_grupo(&ide, vcx, 0);
    abrir_agente(&p, vcx, "ag1", None);
    let c = ide.read_with(vcx, |i, _| i.conversa_de("ag1")).unwrap();
    por_terminal(&c, vcx, "p-ag1");
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![0]);
    let de = caixa(vcx, "aba:conversa:ag1:0".into()).center();
    let ate = caixa(vcx, "abas-fim:1".into()).center();
    arrastar(vcx, de, ate);
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![1]);
}

#[test]
fn icone_da_janela_solta_para_o_editor() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1"]), Lugar::Janela);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir_agente(&p, vcx, "ag1", None);
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Janela));
    let de = caixa(vcx, "pegador".into()).center();
    // a janela solta fica por cima do meio: solta no grupo, à esquerda dela
    let g = caixa(vcx, "ide-grupo:0".into());
    let ate = Point { x: g.left() + gpui::px(12.), y: g.center().y };
    arrastar(vcx, de, ate);
    redesenhar(vcx);
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![0]);
    assert!(!p.read_with(vcx, |p, _| p.solta_aberta));
}

#[test]
fn abas_do_painel_mudam_de_ordem() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Embaixo);
    abrir_agente(&p, vcx, "ag1", None);
    abrir_agente(&p, vcx, "ag2", None);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag1".into()), Aba::Claude("ag2".into())]);
    let de = caixa(vcx, "painel-aba:conversa:ag2".into()).center();
    let b = caixa(vcx, "painel-aba:conversa:ag1".into());
    let ate = Point { x: b.left() + b.size.width * 0.25, y: b.center().y };
    arrastar(vcx, de, ate);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Claude("ag2".into()), Aba::Claude("ag1".into())]);
}

#[test]
fn cada_sessao_num_lugar_e_ctrl_j_so_mexe_no_painel() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1", "ag2", "ag3"]), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    // as três abrem no editor (as Configurações dizem); "Mover para" leva a ag2 ao painel e a ag3 à janela solta
    for a in ["ag1", "ag2", "ag3"] {
        abrir_agente(&p, vcx, a, None);
    }
    p.update(vcx, |p, cx| {
        p.mover_agente("ag2".into(), Lugar::Embaixo, cx);
        p.mover_agente("ag3".into(), Lugar::Janela, cx);
    });
    redesenhar(vcx);
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Editor));
    assert_eq!(onde(&p, vcx, "ag2"), Some(Lugar::Embaixo));
    assert_eq!(onde(&p, vcx, "ag3"), Some(Lugar::Janela));
    let conversas = ide.read_with(vcx, |i, _| i.conversas().into_iter().map(|(a, _)| a).collect::<Vec<_>>());
    assert_eq!(conversas, vec!["ag1".to_string()]);
    // Ctrl+J fecha só o painel: a aba do editor e a janela solta ficam
    p.update_in(vcx, |p, window, cx| p.alternar_painel(window, cx));
    redesenhar(vcx);
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![0]);
    assert!(p.read_with(vcx, |p, _| p.solta_aberta));
    // e reabre como estava (a ag2 continua no painel, à vista)
    p.update_in(vcx, |p, window, cx| p.alternar_painel(window, cx));
    redesenhar(vcx);
    assert!(p.read_with(vcx, |p, cx| p.painel_aberto && p.a_vista("ag2", cx)));
    // abrir a ag1 de novo (atrás do arquivo) só traz a aba dela para a frente
    abrir(&ide, vcx, "a.txt");
    assert!(!p.read_with(vcx, |p, cx| p.a_vista("ag1", cx)));
    abrir_agente(&p, vcx, "ag1", None);
    assert!(p.read_with(vcx, |p, cx| p.a_vista("ag1", cx)));
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![0]);
    // e a ag2, aberta de novo, aparece no painel (onde está), não no editor
    abrir_agente(&p, vcx, "ag2", None);
    assert_eq!(onde(&p, vcx, "ag2"), Some(Lugar::Embaixo));
    // "Mover para: Aba do editor" leva só a ag2; a janela solta continua com a ag3
    p.update(vcx, |p, cx| p.mover_agente("ag2".into(), Lugar::Editor, cx));
    redesenhar(vcx);
    assert_eq!(onde(&p, vcx, "ag2"), Some(Lugar::Editor));
    assert_eq!(onde(&p, vcx, "ag3"), Some(Lugar::Janela));
    assert!(abas_do_painel(&p, vcx).is_empty());
}

#[test]
fn botao_da_barra_lateral_e_t_mostram_e_escondem_o_lugar_da_sessao() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1", "ag2"]), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    abrir_agente(&p, vcx, "ag1", None);
    abrir_agente(&p, vcx, "ag2", Some(Lugar::Embaixo));
    // a ag2 à vista no painel: o botão fecha o painel (a aba da ag1 fica)
    p.update(vcx, |p, cx| p.alternar_agente("ag2".into(), cx));
    redesenhar(vcx);
    assert!(!p.read_with(vcx, |p, _| p.painel_aberto));
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![0]);
    // de novo: o painel abre com ela
    p.update(vcx, |p, cx| p.alternar_agente("ag2".into(), cx));
    redesenhar(vcx);
    assert!(p.read_with(vcx, |p, cx| p.a_vista("ag2", cx)));
    // a ag1 à vista no editor: a aba dela fecha (a sessão continua)
    p.update(vcx, |p, cx| p.alternar_agente("ag1".into(), cx));
    redesenhar(vcx);
    assert_eq!(onde(&p, vcx, "ag1"), None);
    assert!(p.read_with(vcx, |p, _| p.painel_aberto));
}

#[test]
fn abas_guardadas_da_sala_voltam_com_a_conversa_da_principal() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &["ag1", "ag2", "ag3"]), Lugar::Editor);
    // a ag2 está no painel; a ag3 não existe mais no escritório
    abrir_agente(&p, vcx, "ag2", Some(Lugar::Embaixo));
    p.update(vcx, |p, cx| p.escritorio.update(cx, |e, _| e.snapshot.agents.retain(|a| a.id != "ag3")));
    let memoria = pasta.path().join("memoria.json");
    let ide = ide_de(&p, vcx);
    let raiz = ide.read_with(vcx, |i, _| i.chave_da_sala());
    let guardado = serde_json::json!({ "versao": 1, "projetos": [{
        "raiz": raiz, "em": 1, "grupos": 2, "grupo_foco": 0,
        "abas": [
            { "caminho": "a.txt", "grupo": 0 },
            { "caminho": "", "grupo": 1, "conversa": true, "agente": "ag1" },
            { "caminho": "", "grupo": 1, "conversa": true, "agente": "ag2" },
            { "caminho": "", "grupo": 0, "conversa": true, "agente": "ag3" }
        ],
        "ativas": ["arquivo:a.txt", "conversa:ag2"]
    }]});
    std::fs::write(&memoria, guardado.to_string()).unwrap();
    // a sala abre de novo: as abas voltam no desenho da IDE, com as conversas criadas pela principal
    ide.update(vcx, |i, _| i.lembrar_de_novo(memoria.clone()));
    assert_eq!(onde(&p, vcx, "ag1"), Some(Lugar::Editor), "guardada na sala, antes de voltar");
    redesenhar(vcx);
    assert_eq!(grupo_de(&ide, vcx, "arquivo:a.txt"), vec![0]);
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![1]);
    assert!(grupo_de(&ide, vcx, "conversa:ag2").is_empty(), "a do painel fica no painel");
    assert!(grupo_de(&ide, vcx, "conversa:ag3").is_empty(), "a do agente que não existe mais não volta");
    assert_eq!(onde(&p, vcx, "ag2"), Some(Lugar::Embaixo));
    // a conversa da aba é a da principal (abre outro agente, muda de lugar...)
    let c = ide.read_with(vcx, |i, _| i.conversa_de("ag1")).unwrap();
    assert!(c.read_with(vcx, |c, _| c.ao_mover.is_some() && c.agente_id.as_deref() == Some("ag1")));
}

/// A sessão nova abre na IDE do projeto dela, mesmo com a de outro no centro e antes de o agente aparecer no
/// escritório; voltar para o outro projeto e de novo para este não a perde.
#[test]
fn sessao_nova_abre_na_ide_do_projeto_dela() {
    let (pasta, vazia) = (pasta_com(&["a.txt"]), pasta_com(&[]));
    let mut cx = TestAppContext::single();
    let mut snap = snapshot(pasta.path(), &["ag1"]);
    snap.rooms.push(serde_json::from_value(serde_json::json!({ "id": "vazia", "name": "vazia", "path": vazia.path().to_string_lossy(), "account": null })).unwrap());
    let (p, vcx) = janela(&mut cx, snap, Lugar::Editor);
    let sala = |p: &Entity<Principal>, vcx: &mut VisualTestContext| p.read_with(vcx, |p, _| p.ide.as_ref().map(|(id, _)| id.clone()));
    assert_eq!(sala(&p, vcx).as_deref(), Some("sala"));
    p.update(vcx, |p, cx| p.mostrar_sessao_nova("novo".into(), "vazia", None, cx));
    redesenhar(vcx);
    assert_eq!(sala(&p, vcx).as_deref(), Some("vazia"));
    assert_eq!(onde(&p, vcx, "novo"), Some(Lugar::Editor));
    assert_eq!(grupo_de(&ide_de(&p, vcx), vcx, "conversa:novo"), vec![0]);
    // sem IDE nenhuma no centro, também na do projeto (e não no painel)
    p.update(vcx, |p, cx| {
        p.ide = None;
        p.mostrar_sessao_nova("outro".into(), "vazia", None, cx);
    });
    redesenhar(vcx);
    assert_eq!(onde(&p, vcx, "outro"), Some(Lugar::Editor));
}

/// O painel de baixo sem sessão nenhuma oferece abrir uma no terminal, que fica nele.
#[test]
fn painel_vazio_oferece_uma_sessao_no_terminal() {
    let pasta = pasta_com(&[]);
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, snapshot(pasta.path(), &[]), Lugar::Editor);
    p.update(vcx, |p, cx| p.abrir_sala("sala", cx));
    p.update_in(vcx, |p, window, cx| p.alternar_painel(window, cx));
    redesenhar(vcx);
    let b = caixa(vcx, "painel-nova-no-terminal".into()).center();
    vcx.simulate_click(b, gpui::Modifiers::none());
    redesenhar(vcx);
    // nos testes não há sessões de verdade: o pedido chegou à sala (o aviso dela), sem abrir nada
    assert!(p.read_with(vcx, |p, _| p.erro_sala.is_some()));
    p.update(vcx, |p, cx| p.mostrar_sessao_nova("novo".into(), "sala", Some(Lugar::Embaixo), cx));
    redesenhar(vcx);
    assert_eq!(onde(&p, vcx, "novo"), Some(Lugar::Embaixo));
    assert!(vcx.debug_bounds("painel-nova-no-terminal").is_none());
}
