//! A barra da caixa da conversa nativa e o microfone na janela de teste da GPUI: os chips na ordem da extensão, o
//! botão de enviar (desligado, enviar, parar), o seletor de modelo com o esforço, a barra apertando com a caixa estreita
//! e o microfone sem o Whisper abrindo o cartão do que falta (pelo clique e pelo Ctrl+D). A procura do Whisper é fixa
//! aqui: o teste não olha o computador nem grava áudio.

use super::*;
use crate::ditado::{Falta, Whisper};
use crate::ide::testes_arrasto::{caixa, preparar, redesenhar};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use nucleo::tipos::{NativoCache, NativoModelo};
use std::cell::RefCell;

fn agente(id: &str, kind: &str, pai: Option<&str>, status: &str, inicio: i64) -> AgentInfo {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": kind, "parentId": pai, "roomId": "sala", "name": format!("Agente {id}"), "look": "f", "role": "Explorar",
        "sessionId": id, "account": "acc", "status": status, "statusSince": 0, "startedAt": inicio, "lastEventAt": 0,
        "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
    }))
    .unwrap()
}

fn pty_nativo() -> PtyInfo {
    serde_json::from_value(serde_json::json!({
        "id": "p1-1", "agentId": "eu", "shell": false, "nativo": true, "resumed": null, "fromAgent": null, "forkedFrom": null, "exitedAt": null, "exitCode": null
    }))
    .unwrap()
}

fn estado() -> NativoEstado {
    let todos = ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec();
    NativoEstado {
        modo: "auto".into(),
        modelo: Some("claude-opus-5-5".into()),
        modelos: vec![
            NativoModelo { value: "default".into(), display_name: "Default (recommended)".into(), description: Some("Opus 5.5".into()), resolved_model: Some("claude-opus-5-5".into()), esforcos: todos },
            NativoModelo { value: "haiku".into(), display_name: "Haiku".into(), description: None, resolved_model: Some("claude-haiku-5-5".into()), esforcos: Vec::new() },
        ],
        esforco: Some("high".into()),
        contexto_usados: Some(70_000),
        contexto_janela: Some(200_000),
        cache: Some(NativoCache { ancora: Some(crate::escritorio::agora_ms()), ttl_ms: Some(3_600_000), tokens: Some(70_000), compactado_em: None }),
        remoto_disponivel: true,
        ..Default::default()
    }
}

/// A conversa nativa do agente "eu" numa janela, com um subagente trabalhando. As sessões não abrem processo nenhum.
fn janela(cx: &mut TestAppContext, est: NativoEstado) -> (Entity<Conversa>, &mut VisualTestContext) {
    preparar(cx);
    let fora: Rc<RefCell<Option<Entity<Conversa>>>> = Default::default();
    let guarda = fora.clone();
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let c = cx.new(|_| {
            let mut c = Conversa::nova();
            let agentes = vec![agente("eu", "main", None, "working", 1), agente("sub1", "sub", Some("eu"), "working", 2), agente("sub2", "sub", Some("eu"), "done", 3)];
            c.agente_id = Some("eu".into());
            c.agente = agentes.first().cloned();
            c.agentes = agentes;
            let sessoes = sessoes::Sessoes::novo(sessoes::Config::novo("claude-de-teste", Vec::new()));
            c.ligar_nativo(Some(pty_nativo()), Some(est), Some(sessoes));
            c.barra.procurar_de_teste(|| Err(vec![Falta::Whisper, Falta::Ffmpeg, Falta::Modelo]));
            c
        });
        *guarda.borrow_mut() = Some(c.clone());
        gpui_kit::base::Root::new(c, window, cx)
    });
    let c = fora.borrow().clone().unwrap();
    vcx.simulate_resize(gpui::size(px(1000.), px(700.)));
    redesenhar(vcx);
    redesenhar(vcx);
    (c, vcx)
}

fn tem(vcx: &mut VisualTestContext, seletor: &'static str) -> bool {
    vcx.debug_bounds(seletor).is_some()
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let b = caixa(vcx, seletor.to_string());
    vcx.simulate_click(b.center(), Modifiers::none());
    redesenhar(vcx);
}

#[gpui::test]
fn barra_como_a_da_extensao_e_o_botao_de_enviar(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    // a esquerda: +, /, o anel, o relógio, os agentes e o modelo; a direita: Remote Control, terminal, modo e enviar
    for s in ["nat-anexar", "nat-barra", "nat-contexto", "nat-cache", "nat-agentes", "nat-modelo", "nat-remoto", "nat-terminal", "nat-modo", "nat-microfone", "nat-barra-aperto:0"] {
        assert!(tem(vcx, s), "falta {s}");
    }
    // na ordem da extensão
    let x = |vcx: &mut VisualTestContext, s: &str| caixa(vcx, s.to_string()).origin.x;
    let ordem: Vec<_> = ["nat-anexar", "nat-barra", "nat-contexto", "nat-cache", "nat-agentes", "nat-modelo", "nat-remoto", "nat-modo", "nat-enviar:Desligado"].iter().map(|s| x(vcx, s)).collect();
    assert!(ordem.windows(2).all(|w| w[0] < w[1]), "fora de ordem: {ordem:?}");
    // o microfone no canto de cima à direita da caixa, acima da barra
    assert!(caixa(vcx, "nat-microfone".into()).origin.y < caixa(vcx, "nat-modo".into()).origin.y);
    // sem texto, o enviar fica desligado; com texto, envia
    let caixa_texto = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.update_in(vcx, |t, window, cx| {
        t.focus(window, cx);
        t.set_value("oi", window, cx);
    });
    redesenhar(vcx);
    assert!(tem(vcx, "nat-enviar:Enviar"));
    // trabalhando e sem texto: vira parar; com texto, põe na fila
    c.update(vcx, |c, _| c.estado.as_mut().unwrap().ocupado = true);
    redesenhar(vcx);
    assert!(tem(vcx, "nat-enviar:NaFila"));
    caixa_texto.update_in(vcx, |t, window, cx| t.set_value("", window, cx));
    redesenhar(vcx);
    assert!(tem(vcx, "nat-enviar:Parar"));
    // sem subagente rodando, o chip some
    c.update(vcx, |c, _| c.agentes.retain(|a| a.id != "sub1"));
    redesenhar(vcx);
    assert!(!tem(vcx, "nat-agentes"));
}

#[gpui::test]
fn seletor_de_modelo_com_o_esforco(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    clicar(vcx, "nat-modelo");
    assert!(tem(vcx, "nat-menu:modelo"));
    for n in ["low", "medium", "high", "xhigh", "max"] {
        let s: &'static str = Box::leak(format!("nat-esforco:{n}").into_boxed_str());
        assert!(tem(vcx, s), "falta o esforço {n}");
    }
    // um modelo sem esforço: a linha some
    c.update(vcx, |c, _| c.estado.as_mut().unwrap().modelo = Some("haiku".into()));
    redesenhar(vcx);
    assert!(!tem(vcx, "nat-esforco:high"));
    // o chip dos agentes abre a lista
    c.update(vcx, |c, _| c.menu = None);
    redesenhar(vcx);
    clicar(vcx, "nat-agentes");
    assert!(tem(vcx, "nat-menu:agentes"));
}

#[gpui::test]
fn caixa_estreita_aperta_a_barra(cx: &mut TestAppContext) {
    let (_c, vcx) = janela(cx, estado());
    vcx.simulate_resize(gpui::size(px(400.), px(700.)));
    redesenhar(vcx);
    redesenhar(vcx);
    assert!(tem(vcx, "nat-barra-aperto:2"));
    // o relógio sai antes; o modelo, o anel, o modo e o enviar ficam
    assert!(!tem(vcx, "nat-cache"));
    for s in ["nat-modelo", "nat-contexto", "nat-modo", "nat-enviar:Desligado", "nat-microfone"] {
        assert!(tem(vcx, s), "falta {s}");
    }
    vcx.simulate_resize(gpui::size(px(300.), px(700.)));
    redesenhar(vcx);
    redesenhar(vcx);
    assert!(tem(vcx, "nat-barra-aperto:3"));
    assert!(!tem(vcx, "nat-modelo") && !tem(vcx, "nat-contexto"));
    assert!(tem(vcx, "nat-enviar:Desligado") && tem(vcx, "nat-modo"));
}

#[gpui::test]
fn microfone_sem_whisper_abre_o_cartao_do_que_falta(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    assert!(!tem(vcx, "ditado-cartao"));
    // o clique (apertar e soltar) sem o Whisper: o cartão, sem gravar
    let b = caixa(vcx, "nat-microfone".into());
    vcx.simulate_mouse_down(b.center(), MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_up(b.center(), MouseButton::Left, Modifiers::none());
    redesenhar(vcx);
    assert!(tem(vcx, "ditado-cartao"));
    assert!(!tem(vcx, "nat-gravando"));
    // procurar de novo, ainda faltando: avisa no cartão
    clicar(vcx, "ditado-procurar");
    assert!(tem(vcx, "ditado-cartao"));
    assert!(c.read_with(vcx, |c, _| c.barra.cartao_aberto()));
    clicar(vcx, "ditado-fechar-cartao");
    assert!(!tem(vcx, "ditado-cartao"));
    // o Ctrl+D com o foco na caixa faz o mesmo
    let caixa_texto = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.update_in(vcx, |t, window, cx| t.focus(window, cx));
    redesenhar(vcx);
    vcx.simulate_keystrokes("ctrl-d");
    redesenhar(vcx);
    assert!(tem(vcx, "ditado-cartao"));
    // instalou: "Procurar de novo" acha, fecha o cartão e avisa (sem começar a gravar)
    c.update(vcx, |c, _| c.barra.procurar_de_teste(|| Ok(Whisper { bin: "w".into(), ffmpeg: "f".into(), modelo: "m".into(), idiomas: vec!["pt".into()] })));
    clicar(vcx, "ditado-procurar");
    assert!(!tem(vcx, "ditado-cartao"));
    assert!(!tem(vcx, "nat-gravando"));
    assert!(c.read_with(vcx, |c, _| c.barra.msg_de_teste()).is_some_and(|(m, erro)| m.contains("Whisper") && !erro));
}

#[gpui::test]
fn remote_control_ligado_e_a_pilula_e_o_link_fica_no_menu(cx: &mut TestAppContext) {
    let url = "https://claude.ai/code/session_teste";
    let est = NativoEstado { remoto: Some(nucleo::tipos::NativoRemoto { conectando: false, url: Some(url.into()), erro: None }), ..estado() };
    let (c, vcx) = janela(cx, est);
    // nenhuma linha com o link acima da caixa: só a pílula
    assert!(tem(vcx, "nat-remoto"));
    assert!(!tem(vcx, "nat-menu:remoto"));
    // o clique abre o menu com o link: copiar leva o link e fecha o menu
    clicar(vcx, "nat-remoto");
    assert!(tem(vcx, "nat-menu:remoto"));
    assert!(tem(vcx, "nat-remoto-desligar"));
    clicar(vcx, "nat-remoto-copiar");
    assert!(!tem(vcx, "nat-menu:remoto"));
    assert_eq!(vcx.read_from_clipboard().and_then(|i| i.text()).as_deref(), Some(url));
    // com erro, a linha do erro continua e o clique tenta de novo (sem menu)
    c.update(vcx, |c, _| c.estado.as_mut().unwrap().remoto = Some(nucleo::tipos::NativoRemoto { conectando: false, url: None, erro: Some("caiu".into()) }));
    redesenhar(vcx);
    clicar(vcx, "nat-remoto");
    assert!(!tem(vcx, "nat-menu:remoto"));
}

#[gpui::test]
fn enviar_que_falha_mantem_o_texto_e_os_anexos(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    let caixa_texto = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.update_in(vcx, |t, window, cx| t.set_value("oi", window, cx));
    c.update(vcx, |c, _| {
        let png = vec![0u8; 4];
        c.anexos.push((sessoes::Imagem { media_type: "image/png".into(), data: "AAAA".into() }, std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png))));
    });
    // a sessão de teste não existe no gerente: o envio falha
    c.update_in(vcx, |c, window, cx| c.enviar(window, cx));
    vcx.run_until_parked();
    redesenhar(vcx);
    let (texto, anexos, erro, enviando) = c.read_with(vcx, |c, cx| (c.caixa.as_ref().unwrap().read(cx).value().to_string(), c.anexos.len(), c.erro.clone(), c.enviando));
    assert_eq!(texto, "oi");
    assert_eq!(anexos, 1);
    assert!(erro.is_some());
    assert!(!enviando);
}

#[gpui::test]
fn mencoes_coladas_antes_da_caixa_entram_todas(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    c.update(vcx, |c, cx| {
        assert!(c.colar("@a.rs ".into(), cx));
        assert!(c.colar("@b.rs ".into(), cx));
    });
    redesenhar(vcx);
    let texto = c.read_with(vcx, |c, cx| c.caixa.as_ref().unwrap().read(cx).value().to_string());
    assert_eq!(texto, "@a.rs @b.rs ");
}

fn pedido(id: &str, tool: &str) -> nucleo::tipos::PermissionRequestInfo {
    serde_json::from_value(serde_json::json!({"id": id, "tool": tool, "title": tool, "text": "quer usar", "input": "1. fazer", "nativo": true})).unwrap()
}

#[gpui::test]
fn plano_continuar_planejando_e_recusar_com_motivo_abrem_o_campo(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    c.update(vcx, |c, _| c.agente.as_mut().unwrap().permission = Some(pedido("plano1", "ExitPlanMode")));
    redesenhar(vcx);
    assert!(tem(vcx, "p1:plano1") && tem(vcx, "p3:plano1"));
    // "Continuar planejando…" abre o campo do que mudar (no lugar dos botões)
    clicar(vcx, "p3:plano1");
    assert!(tem(vcx, "mot-ok:plano1"));
    assert!(!tem(vcx, "p1:plano1"));
    assert!(c.read_with(vcx, |c, _| c.recusa.as_ref().is_some_and(|(i, _, _)| i == "plano1")));
    // Esc desiste: os botões voltam
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert!(c.read_with(vcx, |c, _| c.recusa.is_none()));
    assert!(tem(vcx, "p3:plano1"));
    // um pedido de permissão comum: "Recusar com motivo…"; "Cancelar" fecha
    c.update(vcx, |c, _| c.agente.as_mut().unwrap().permission = Some(pedido("perm2", "Write")));
    redesenhar(vcx);
    clicar(vcx, "recm:perm2");
    assert!(tem(vcx, "mot-ok:perm2") && !tem(vcx, "ok:perm2"));
    clicar(vcx, "mot-x:perm2");
    assert!(tem(vcx, "ok:perm2"));
    // o pedido saiu (respondido noutro lugar): o campo aberto some junto
    clicar(vcx, "recm:perm2");
    c.update(vcx, |c, _| c.agente.as_mut().unwrap().permission = None);
    redesenhar(vcx);
    assert!(c.read_with(vcx, |c, _| c.recusa.is_none()));
}

fn perguntas(id: &str, multi: bool) -> nucleo::tipos::PermissionRequestInfo {
    let q = |i: usize, texto: &str, multi: bool| {
        serde_json::json!({"index": i, "question": texto, "header": "Tema", "multiSelect": multi,
            "options": [{"index": 0, "label": "Claro", "description": "fundo branco"}, {"index": 1, "label": "Escuro"}]})
    };
    serde_json::from_value(serde_json::json!({"id": id, "tool": "AskUserQuestion", "title": "AskUserQuestion", "nativo": true,
        "questions": [q(0, "Qual tema?", false), q(1, "Quais telas?", multi)]}))
    .unwrap()
}

#[gpui::test]
fn cartao_de_perguntas_com_numeros_outro_e_varias_escolhas(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    c.update(vcx, |c, _| c.agente.as_mut().unwrap().permission = Some(perguntas("q1", true)));
    redesenhar(vcx);
    // uma pergunta por vez, com as abas em cima: só a primeira à vista, sem Voltar
    assert!(tem(vcx, "opc:q1:0:1") && tem(vcx, "outro:q1:0") && tem(vcx, "resp:q1"));
    assert!(tem(vcx, "aba-perg:q1:0") && tem(vcx, "aba-perg:q1:1") && tem(vcx, "proxima:q1"));
    assert!(!tem(vcx, "opc:q1:1:0") && !tem(vcx, "voltar:q1"));
    // Próxima e Voltar andam entre as perguntas; a aba leva direto
    clicar(vcx, "proxima:q1");
    assert!(tem(vcx, "opc:q1:1:0") && !tem(vcx, "opc:q1:0:0") && tem(vcx, "voltar:q1") && !tem(vcx, "proxima:q1"));
    clicar(vcx, "voltar:q1");
    assert!(tem(vcx, "opc:q1:0:0"));
    clicar(vcx, "aba-perg:q1:1");
    assert!(tem(vcx, "opc:q1:1:0"));
    clicar(vcx, "aba-perg:q1:0");
    let marcadas = |vcx: &mut VisualTestContext| c.read_with(vcx, |c, _| c.marcadas.1.clone());
    // com a caixa vazia, o número escolhe na pergunta à vista; escolher (uma escolha só) passa para a seguinte
    let caixa_texto = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.update_in(vcx, |t, window, cx| t.focus(window, cx));
    vcx.simulate_keystrokes("2");
    redesenhar(vcx);
    assert_eq!(marcadas(vcx).get(&0).map(|r| r.opcoes.clone()), Some(vec![1]));
    assert!(tem(vcx, "opc:q1:1:0") && !tem(vcx, "opc:q1:0:0"), "foi para a segunda pergunta");
    // a segunda é de várias escolhas: os números ligam e desligam
    vcx.simulate_keystrokes("1");
    redesenhar(vcx);
    clicar(vcx, "opc:q1:1:1");
    assert_eq!(marcadas(vcx).get(&1).map(|r| r.opcoes.clone()), Some(vec![0, 1]));
    clicar(vcx, "opc:q1:1:0");
    assert_eq!(marcadas(vcx).get(&1).map(|r| r.opcoes.clone()), Some(vec![1]));
    // a caixa ficou vazia o tempo todo (os números não viraram texto)
    assert_eq!(caixa_texto.read_with(vcx, |t, _| t.value().to_string()), "");
    // com texto na caixa, o número é texto
    caixa_texto.update_in(vcx, |t, window, cx| t.set_value("a", window, cx));
    vcx.simulate_keystrokes("1");
    redesenhar(vcx);
    assert_eq!(marcadas(vcx).get(&0).map(|r| r.opcoes.clone()), Some(vec![1]));
    caixa_texto.update_in(vcx, |t, window, cx| t.set_value("", window, cx));
    // de volta à primeira pergunta pela aba
    clicar(vcx, "aba-perg:q1:0");
    // "Outro…": o campo no lugar dele; Enter usa o texto, que vale no lugar da opção (uma escolha só)
    clicar(vcx, "outro:q1:0");
    assert!(tem(vcx, "outro-ok:q1:0") && !tem(vcx, "outro:q1:0"));
    let campo = c.read_with(vcx, |c, _| c.campo_outro.as_ref().map(|(_, q, campo, _)| (*q, campo.clone()))).unwrap();
    assert_eq!(campo.0, 0);
    campo.1.update_in(vcx, |t, window, cx| t.set_value("Sépia", window, cx));
    clicar(vcx, "outro-ok:q1:0");
    let r = marcadas(vcx).get(&0).cloned().unwrap();
    assert_eq!((r.opcoes, r.outro.as_deref()), (vec![], Some("Sépia")));
    assert!(c.read_with(vcx, |c, _| c.campo_outro.is_none()));
    // todas respondidas: o cartão fica na pergunta
    assert!(tem(vcx, "outro:q1:0"));
    // Esc no campo desiste sem mudar a resposta
    clicar(vcx, "outro:q1:0");
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert!(c.read_with(vcx, |c, _| c.campo_outro.is_none()));
    assert_eq!(marcadas(vcx).get(&0).and_then(|r| r.outro.clone()).as_deref(), Some("Sépia"));
}

#[gpui::test]
fn cartao_de_permissao_numerado(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    c.update(vcx, |c, _| c.agente.as_mut().unwrap().permission = Some(pedido("perm3", "Bash")));
    redesenhar(vcx);
    // Sim, Não e "Não, e dizer o que fazer diferente…", de cima para baixo
    let y = |vcx: &mut VisualTestContext, s: &str| caixa(vcx, s.to_string()).origin.y;
    let ordem: Vec<_> = ["ok:perm3", "rec:perm3", "recm:perm3"].iter().map(|s| y(vcx, s)).collect();
    assert!(ordem.windows(2).all(|w| w[0] < w[1]), "fora de ordem: {ordem:?}");
    // o 3 abre o campo do motivo
    let caixa_texto = c.read_with(vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.update_in(vcx, |t, window, cx| t.focus(window, cx));
    vcx.simulate_keystrokes("3");
    redesenhar(vcx);
    assert!(tem(vcx, "mot-ok:perm3"));
    assert!(c.read_with(vcx, |c, _| c.recusa.is_some()));
}

#[gpui::test]
fn cartao_de_muitas_perguntas_rola_e_cabe_na_tela(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    // 4 perguntas de 12 opções: uma pergunta à vista e as opções rolando dentro de uma altura máxima
    let q = |i: usize| {
        let opcoes: Vec<_> = (0..12).map(|o| serde_json::json!({"index": o, "label": format!("Opção {o}"), "description": "uma explicação"})).collect();
        serde_json::json!({"index": i, "question": format!("Pergunta {i}?"), "header": format!("P{i}"), "options": opcoes})
    };
    let p: nucleo::tipos::PermissionRequestInfo = serde_json::from_value(serde_json::json!({"id": "mq", "tool": "AskUserQuestion", "title": "AskUserQuestion", "nativo": true, "questions": [q(0), q(1), q(2), q(3)]})).unwrap();
    c.update(vcx, |c, _| c.agente.as_mut().unwrap().permission = Some(p));
    redesenhar(vcx);
    let lista = caixa(vcx, "opcoes:mq:0".to_string());
    assert!(f32::from(lista.size.height) <= 361., "a lista de opções tem altura máxima: {:?}", lista.size.height);
    // os botões do rodapé aparecem (não ficam para fora do cartão)
    assert!(tem(vcx, "resp:mq") && tem(vcx, "proxima:mq") && tem(vcx, "rec:mq"));
    assert!(caixa(vcx, "proxima:mq".to_string()).origin.y > lista.origin.y + lista.size.height);
    // escolher em cada uma anda até a última; o Responder manda as quatro
    for i in 0..4 {
        clicar(vcx, &format!("opc:mq:{i}:0"));
    }
    assert_eq!(c.read_with(vcx, |c, _| c.marcadas.1.len()), 4);
}

fn tarefa(id: &str, rotulo: &str, comando: Option<&str>, background: bool, kind: nucleo::tipos::ShellKind) -> nucleo::tipos::ShellJob {
    nucleo::tipos::ShellJob { id: id.into(), label: rotulo.into(), command: comando.map(String::from), started_at: crate::escritorio::agora_ms() - 125_000, background, kind, output: None }
}

#[gpui::test]
fn chip_das_tarefas_em_segundo_plano(cx: &mut TestAppContext) {
    use nucleo::tipos::ShellKind;
    let (c, vcx) = janela(cx, estado());
    assert!(!tem(vcx, "nat-tarefas"), "sem tarefa, sem chip");
    // a dele em segundo plano (a em primeiro plano não conta), o Monitor de um subagente, a que um subagente já
    // concluído deixou rodando e a mesma tarefa vista nos dois (conta uma vez)
    c.update(vcx, |c, _| {
        for a in &mut c.agentes {
            match a.id.as_str() {
                "eu" => a.shells = vec![tarefa("t1", "npm test", Some("npm test -- --watch"), true, ShellKind::Shell), tarefa("t0", "ls", Some("ls"), false, ShellKind::Shell)],
                "sub1" => a.shells = vec![tarefa("m1", "log do servidor", None, true, ShellKind::Monitor), tarefa("t1", "npm test", None, true, ShellKind::Shell)],
                _ => a.shells = vec![tarefa("t2", "cargo build", None, true, ShellKind::Shell)],
            }
        }
    });
    redesenhar(vcx);
    let ids: Vec<String> = c.read_with(vcx, |c, _| crate::nativo_ui::tarefas_rodando("eu", &c.agentes).into_iter().map(|j| j.id).collect());
    assert_eq!(ids.len(), 3, "{ids:?}");
    assert!(ids.contains(&"t1".into()) && ids.contains(&"m1".into()) && ids.contains(&"t2".into()));
    assert_eq!(crate::nativo_ui::rotulo_tarefas(3), "3 tarefas");
    assert_eq!(crate::nativo_ui::rotulo_tarefas(1), "1 tarefa");
    assert_eq!(crate::nativo_ui::tempo_da_tarefa(40_000), "40s");
    // ao lado do dos agentes, antes do modelo
    assert!(tem(vcx, "nat-tarefas"));
    let x = |vcx: &mut VisualTestContext, s: &str| caixa(vcx, s.into()).left();
    assert!(x(vcx, "nat-agentes") < x(vcx, "nat-tarefas") && x(vcx, "nat-tarefas") < x(vcx, "nat-modelo"));
    // o clique mostra a lista, com cada uma
    clicar(vcx, "nat-tarefas");
    assert!(tem(vcx, "nat-menu:tarefas"));
    for s in ["nat-tarefa:t1", "nat-tarefa:m1", "nat-tarefa:t2"] {
        assert!(tem(vcx, s), "falta {s}");
    }
    assert!(!tem(vcx, "nat-tarefa:t0"));
    // acabaram todas: o chip e a lista somem
    c.update(vcx, |c, _| c.agentes.iter_mut().for_each(|a| a.shells.clear()));
    redesenhar(vcx);
    assert!(!tem(vcx, "nat-tarefas") && !tem(vcx, "nat-menu:tarefas"));
}

/// Clicar numa tarefa da lista abre o detalhe: o comando inteiro (com copiar) e o fim da saída, lido do arquivo
/// `.output` que o Claude Code grava; a seta volta à lista, e a tarefa que acaba devolve à lista.
#[gpui::test]
fn tarefa_da_lista_abre_o_detalhe_com_o_comando_e_a_saida(cx: &mut TestAppContext) {
    use nucleo::tipos::ShellKind;
    let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/detalhe-da-tarefa");
    std::fs::create_dir_all(&pasta).unwrap();
    let arq = pasta.join("b9.output");
    std::fs::write(&arq, "compilando\n\x1b[32mok\x1b[0m: 12 testes\n").unwrap();
    let (c, vcx) = janela(cx, estado());
    let longo = "Migração, tela e ensaio da versão seguinte com todos os testes de tela do grupo, terceira vez";
    let cmd = "powershell -ExecutionPolicy Bypass -File C:\\novo\\testes\\rodar-pela-fila.ps1 -Grupo tela -Repetir 3";
    c.update(vcx, |c, _| {
        for a in &mut c.agentes {
            if a.id == "sub1" {
                a.shells = vec![nucleo::tipos::ShellJob { output: Some(arq.to_string_lossy().into()), ..tarefa("b9", longo, Some(cmd), true, ShellKind::Shell) }];
            }
        }
    });
    redesenhar(vcx);
    clicar(vcx, "nat-tarefas");
    clicar(vcx, "nat-tarefa:b9");
    assert!(tem(vcx, "nat-tarefa-saida") && !tem(vcx, "nat-tarefa:b9"), "abre o detalhe no lugar da lista");
    let saida = c.read_with(vcx, |c, _| c.barra.saida.borrow().as_ref().and_then(|(_, _, s)| s.clone()));
    assert_eq!(saida.as_deref(), Some("compilando\nok: 12 testes"));
    clicar(vcx, "nat-tarefa-copiar");
    assert_eq!(vcx.read_from_clipboard().and_then(|i| i.text()).as_deref(), Some(cmd));
    // a seta volta à lista
    clicar(vcx, "nat-tarefa-voltar");
    assert!(tem(vcx, "nat-tarefa:b9") && !tem(vcx, "nat-tarefa-saida"));
    // aberta de novo, a tarefa acaba: volta à lista (e o chip some com ela)
    clicar(vcx, "nat-tarefa:b9");
    assert!(tem(vcx, "nat-tarefa-saida"));
    c.update(vcx, |c, _| c.agentes.iter_mut().for_each(|a| a.shells.clear()));
    redesenhar(vcx);
    assert!(!tem(vcx, "nat-tarefa-saida"));
}

#[gpui::test]
fn pedido_com_texto_enorme_nao_empurra_a_caixa_para_fora(cx: &mut TestAppContext) {
    let (c, vcx) = janela(cx, estado());
    // um comando de 300 linhas (um heredoc), no texto do pedido e na entrada
    let grande: String = (0..300).map(|i| format!("  \"linha {i}\": [{i}, {i}, {i}],\n")).collect();
    let p: nucleo::tipos::PermissionRequestInfo = serde_json::from_value(serde_json::json!({"id": "big", "tool": "Bash", "title": "Bash", "text": grande, "input": grande, "nativo": true})).unwrap();
    c.update(vcx, |c, _| c.agente.as_mut().unwrap().permission = Some(p));
    redesenhar(vcx);
    let fundo = 700.;
    for s in ["ok:big", "rec:big", "recm:big", "nat-modo", "nat-enviar:Desligado"] {
        let b = caixa(vcx, s.to_string());
        assert!(f32::from(b.origin.y + b.size.height) <= fundo, "{s} saiu da janela: {b:?}");
    }
}
