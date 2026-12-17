//! Os painéis dos comandos na janela de teste, com um "Claude Code" falso que responde aos pedidos pelo canal da sessão
//! (nenhum processo roda): o `/mcp` do começo ao fim (lista, entrar na conta pelo navegador, desligar, o erro), o Esc, os
//! de só ver e a resposta de um painel que já fechou.

use super::*;
use crate::ide::testes_arrasto::{caixa, preparar, redesenhar};
use crate::nativo_paineis::Painel;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

type Destino = Arc<Mutex<Option<Box<dyn FnMut(sessoes::DoProcesso) + Send>>>>;
type Respostas = Arc<Mutex<HashMap<String, Result<Value, String>>>>;

/// O Claude Code de mentira: guarda os pedidos e responde (por outra thread, como o de verdade) o que o teste combinou.
struct Falso {
    destino: Destino,
    respostas: Respostas,
    pedidos: Arc<Mutex<Vec<Value>>>,
}

impl sessoes::Processo for Falso {
    fn pid(&self) -> u32 {
        900_000_777
    }
    fn escrever(&self, dados: &str) {
        for l in dados.lines() {
            let m: Value = serde_json::from_str(l).unwrap();
            let sub = m["request"]["subtype"].as_str().unwrap_or("").to_string();
            self.pedidos.lock().unwrap().push(m["request"].clone());
            let Some(r) = self.respostas.lock().unwrap().get(&sub).cloned() else { continue };
            let corpo = match r {
                Ok(v) => json!({"subtype": "success", "request_id": m["request_id"], "response": v}),
                Err(e) => json!({"subtype": "error", "request_id": m["request_id"], "error": e}),
            };
            let d = self.destino.clone();
            std::thread::spawn(move || {
                if let Some(f) = d.lock().unwrap().as_mut() {
                    f(sessoes::DoProcesso::Dados(format!("{}\n", json!({"type": "control_response", "response": corpo}))));
                }
            });
        }
    }
    fn redimensionar(&self, _: u16, _: u16) {}
    fn matar(&self) {}
    fn ligar(&self, d: Box<dyn FnMut(sessoes::DoProcesso) + Send>) {
        *self.destino.lock().unwrap() = Some(d);
    }
}

struct Cena<'a> {
    c: Entity<Conversa>,
    vcx: &'a mut VisualTestContext,
    respostas: Respostas,
    pedidos: Arc<Mutex<Vec<Value>>>,
    _tmp: tempfile::TempDir,
}

fn cena(cx: &mut TestAppContext) -> Cena<'_> {
    preparar(cx);
    // as respostas vêm de outra thread
    cx.executor().allow_parking();
    let tmp = tempfile::tempdir().unwrap();
    let (respostas, pedidos): (Respostas, Arc<Mutex<Vec<Value>>>) = Default::default();
    let exe = if cfg!(windows) { std::env::current_exe().unwrap() } else { "/bin/sh".into() };
    let mut cfg = sessoes::Config::novo(exe, vec![sessoes::Conta { id: "acc".into(), dir: tmp.path().to_path_buf(), padrao: true }]);
    cfg.pasta = tmp.path().join("g");
    cfg.env = Some(Default::default());
    let (r2, p2) = (respostas.clone(), pedidos.clone());
    cfg.abridor = Some(Arc::new(move |_| Ok(Arc::new(Falso { destino: Default::default(), respostas: r2.clone(), pedidos: p2.clone() }) as Arc<dyn sessoes::Processo>)));
    let s = sessoes::Sessoes::novo(cfg);
    let pty = s.criar(sessoes::NovaSessao { cwd: tmp.path().to_string_lossy().into_owned(), modo: Some(sessoes::ModoSessao::Nativo), ..Default::default() }).unwrap();
    let guarda: Rc<RefCell<Option<Entity<Conversa>>>> = Default::default();
    let g2 = guarda.clone();
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let c = cx.new(|_| {
            let mut c = Conversa::nova();
            c.agente_id = Some(pty.agent_id.clone());
            c.ligar_nativo(Some(pty), Some(NativoEstado::default()), Some(s));
            c
        });
        *g2.borrow_mut() = Some(c.clone());
        gpui_kit::base::Root::new(c, window, cx)
    });
    let c = guarda.borrow().clone().unwrap();
    vcx.simulate_resize(gpui::size(px(1000.), px(800.)));
    redesenhar(vcx);
    redesenhar(vcx);
    Cena { c, vcx, respostas, pedidos, _tmp: tmp }
}

impl Cena<'_> {
    fn responder(&self, sub: &str, r: Result<Value, &str>) {
        self.respostas.lock().unwrap().insert(sub.into(), r.map_err(String::from));
    }
    fn mandar(&mut self, texto: &str) {
        let caixa = self.c.read_with(self.vcx, |c, _| c.caixa.clone().unwrap());
        caixa.update_in(self.vcx, |t, window, cx| {
            t.focus(window, cx);
            t.set_value(texto, window, cx);
        });
        self.c.update_in(self.vcx, |c, window, cx| c.enviar(window, cx));
        self.assentar();
    }
    /// Espera as respostas (sem avançar o relógio das releituras).
    fn assentar(&mut self) {
        self.vcx.run_until_parked();
        redesenhar(self.vcx);
    }
    fn tem(&mut self, s: &str) -> bool {
        self.vcx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).is_some()
    }
    fn clicar(&mut self, s: &str) {
        let b = caixa(self.vcx, s.to_string());
        self.vcx.simulate_click(b.center(), Modifiers::none());
        self.assentar();
    }
    fn painel(&mut self) -> Option<(Painel, bool, Option<String>)> {
        self.c.read_with(self.vcx, |c, _| c.painel_de_teste())
    }
    fn pedido(&self, sub: &str) -> Option<Value> {
        self.pedidos.lock().unwrap().iter().rev().find(|p| p["subtype"] == sub).cloned()
    }
}

fn lista(docs: &str) -> Value {
    json!({"mcpServers": [
        {"name": "docs", "status": docs, "scope": "user", "config": {"type": "http", "url": "https://docs.dev/mcp"}, "tools": [{"name": "buscar", "description": "Busca nos documentos"}]},
        {"name": "local", "status": "connected", "scope": "project", "config": {"type": "stdio", "command": "node"}}
    ]})
}

#[gpui::test]
fn mcp_na_conversa_do_comeco_ao_fim(cx: &mut TestAppContext) {
    let mut t = cena(cx);
    t.responder("mcp_status", Ok(lista("needs-auth")));
    t.mandar("/mcp");
    assert_eq!(t.painel(), Some((Painel::Mcp, false, None)));
    assert!(t.tem("mcp-servidor:docs") && t.tem("mcp-servidor:local"));
    // a caixa ficou vazia, e nada foi mandado como mensagem
    assert!(t.c.read_with(t.vcx, |c, cx| c.caixa.as_ref().unwrap().read(cx).value().is_empty()));

    // o servidor que precisa de conta: o endereço abre no navegador e o painel espera
    t.responder("mcp_authenticate", Ok(json!({"authUrl": "https://docs.dev/authorize?x=1", "requiresUserAction": true})));
    t.clicar("mcp-servidor:docs");
    assert!(t.tem("mcp-entrar") && !t.tem("mcp-sair"));
    t.clicar("mcp-entrar");
    assert_eq!(t.pedido("mcp_authenticate").unwrap()["serverName"], "docs");
    assert_eq!(crate::links_ui::ABERTOS_NO_TESTE.with(|a| a.borrow().last().cloned()).as_deref(), Some("https://docs.dev/authorize?x=1"));
    assert!(t.tem("mcp-entrando") && t.tem("mcp-colar"));

    // a página não voltou: o endereço colado vai ao Claude Code
    t.responder("mcp_oauth_callback_url", Ok(json!({})));
    t.responder("mcp_reconnect", Ok(json!({})));
    t.clicar("mcp-colar");
    let campo = t.c.read_with(t.vcx, |c, _| c.campo_do_painel_de_teste()).unwrap();
    campo.update_in(t.vcx, |c, window, cx| c.set_value(" http://localhost:1/callback?code=a&state=b ", window, cx));
    t.clicar("mcp-mandar");
    assert_eq!(t.pedido("mcp_oauth_callback_url").unwrap()["callbackUrl"], "http://localhost:1/callback?code=a&state=b");
    assert_eq!(t.pedido("mcp_reconnect").unwrap()["serverName"], "docs");

    // entrou: a releitura mostra sozinha
    t.responder("mcp_status", Ok(lista("connected")));
    t.vcx.executor().advance_clock(std::time::Duration::from_secs(3));
    t.assentar();
    assert!(!t.tem("mcp-entrando") && t.tem("painel-feito") && t.tem("mcp-sair"));

    // desligar, e a recusa do Claude Code aparece no painel (não na conversa)
    t.responder("mcp_toggle", Err("não pode"));
    t.clicar("mcp-ligar");
    assert_eq!(t.pedido("mcp_toggle").unwrap(), json!({"subtype": "mcp_toggle", "serverName": "docs", "enabled": false}));
    assert_eq!(t.painel(), Some((Painel::Mcp, false, Some("não pode".into()))));
    assert!(t.c.read_with(t.vcx, |c, _| c.erro.is_none()));

    // Esc na caixa: da tela do servidor para a lista, e da lista fecha
    let caixa_texto = t.c.read_with(t.vcx, |c, _| c.caixa.clone().unwrap());
    caixa_texto.update_in(t.vcx, |c, window, cx| c.focus(window, cx));
    t.vcx.simulate_keystrokes("escape");
    t.assentar();
    assert!(t.tem("mcp-servidor:docs"));
    t.vcx.simulate_keystrokes("escape");
    t.assentar();
    assert_eq!(t.painel(), None);
}

#[gpui::test]
fn paineis_de_ver_e_o_claude_code_que_nao_conhece_o_pedido(cx: &mut TestAppContext) {
    let mut t = cena(cx);
    t.responder("get_status", Ok(json!({"sections": [{"title": "Sessão", "rows": [{"label": "Version", "value": "2.1.345"}]}]})));
    t.mandar("/status");
    assert!(t.tem("painel-linha:0:0") && !t.tem("painel-terminal"));

    t.responder("get_skills_dialog", Ok(json!({"skills": [{"name": "revisar", "state": "on"}]})));
    t.mandar("/skills");
    // clicar numa skill põe o comando na caixa e fecha o painel
    t.clicar("painel-linha:0:0");
    assert_eq!(t.c.read_with(t.vcx, |c, cx| c.caixa.as_ref().unwrap().read(cx).value().to_string()), "/revisar ");
    assert_eq!(t.painel(), None);

    // uma versão sem o pedido: o erro e a saída pelo terminal
    t.responder("get_hooks_listing", Err("Unknown control request subtype"));
    t.mandar("/hooks");
    assert!(t.tem("painel-erro") && t.tem("painel-terminal"));

    // a pergunta de lado
    t.responder("side_question", Ok(json!({"response": "É a porta **8080**.", "synthetic": false})));
    t.mandar("/btw qual é a porta?");
    assert_eq!(t.pedido("side_question").unwrap()["question"], "qual é a porta?");
    assert_eq!(t.painel(), Some((Painel::DeLado, false, None)));
    t.clicar("painel-fechar");
    assert!(!t.tem("painel-comando"));

    // exportar: copiar leva o texto
    t.responder("export_conversation", Ok(json!({"text": "oi\ntchau", "default_filename": "c.txt"})));
    t.mandar("/export");
    t.clicar("exportar-copiar");
    assert_eq!(t.vcx.read_from_clipboard().and_then(|i| i.text()).as_deref(), Some("oi\ntchau"));
}
