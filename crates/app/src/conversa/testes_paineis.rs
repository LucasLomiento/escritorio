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

/// Os comandos do `claude` que o app rodou (os argumentos e a entrada) e o que cada um responde, pelo começo dele.
type Comandos = Arc<Mutex<Vec<(String, Option<String>)>>>;
type Terminos = Arc<Mutex<Vec<(String, sessoes::Terminou)>>>;

struct Cena<'a> {
    comandos: Comandos,
    terminos: Terminos,
    sessoes: sessoes::Sessoes,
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
    let (comandos, terminos): (Comandos, Terminos) = Default::default();
    let (c2, t2) = (comandos.clone(), terminos.clone());
    cfg.rodador = Some(Arc::new(move |c: &sessoes::Comando, _: &std::path::PathBuf| {
        let linha = c.args.join(" ");
        c2.lock().unwrap().push((linha.clone(), c.entrada.clone()));
        Ok(t2.lock().unwrap().iter().rev().find(|(p, _)| linha.starts_with(p.as_str())).map(|(_, t)| t.clone()).unwrap_or(sessoes::Terminou { ok: true, ..Default::default() }))
    }));
    let s = sessoes::Sessoes::novo(cfg);
    let sessoes = s.clone();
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
    Cena { c, vcx, respostas, pedidos, comandos, terminos, sessoes, _tmp: tmp }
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
    fn terminar(&self, comando: &str, ok: bool, saida: Value, erro: &str) {
        let saida = if saida.is_null() { String::new() } else { saida.to_string() };
        self.terminos.lock().unwrap().push((comando.into(), sessoes::Terminou { ok, saida, erro: erro.into() }));
    }
    fn comando(&self, comeco: &str) -> Option<(String, Option<String>)> {
        self.comandos.lock().unwrap().iter().rev().find(|(c, _)| c.starts_with(comeco)).cloned()
    }
    fn escrever(&mut self, chave: &str, texto: &str) {
        self.c.update_in(self.vcx, |c, window, cx| c.escrever_na_forma_de_teste(chave, texto, window, cx));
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
    assert!(!t.tem("painel-novo"));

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

#[gpui::test]
fn permissoes_regra_nova_e_tirada_pelo_claude_code(cx: &mut TestAppContext) {
    let mut t = cena(cx);
    t.responder("list_permission_rules", Ok(json!({"state": {"originalCwd": "/p", "rules": [{"behavior": "allow", "source": "userSettings", "rule": "Bash(ls)", "editability": "persistent"}]}})));
    t.mandar("/permissions");
    t.clicar("painel-novo");
    assert!(t.tem("painel-forma"));
    // sem a regra, nada roda
    t.clicar("forma-salvar");
    assert!(t.tem("painel-erro") && t.comandos.lock().unwrap().is_empty());
    t.escrever("regra", "Bash(npm test:*)");
    t.clicar("forma:efeito:deny");
    t.terminar("edit-permission-rules", false, Value::Null, "Error: regra ruim");
    t.clicar("forma-salvar");
    // a recusa aparece e o formulário fica com o que estava escrito
    assert_eq!(t.painel().unwrap().2.as_deref(), Some("regra ruim"));
    assert!(t.tem("painel-forma"));
    t.terminar("edit-permission-rules", true, json!({"warnings": ["cuidado"], "stored": []}), "");
    t.clicar("forma-salvar");
    let entrada: Value = serde_json::from_str(&t.comando("edit-permission-rules").unwrap().1.unwrap()).unwrap();
    assert_eq!(entrada, json!({"op": "add", "rules": ["Bash(npm test:*)"], "behavior": "deny", "destination": "localSettings"}));
    assert!(!t.tem("painel-forma") && t.tem("painel-feito"));

    // tirar: as escolhas da linha aparecem com um clique, e só o segundo tira
    assert!(!t.tem("painel-opcao:0:0:0"));
    t.clicar("painel-opcoes:0:0");
    t.clicar("painel-opcao:0:0:0");
    let entrada: Value = serde_json::from_str(&t.comando("edit-permission-rules").unwrap().1.unwrap()).unwrap();
    assert_eq!(entrada, json!({"op": "remove", "rule": "Bash(ls)", "behavior": "allow", "source": "userSettings"}));
}

#[gpui::test]
fn mcp_adicionar_troca_os_campos_e_reabre_a_sessao(cx: &mut TestAppContext) {
    let mut t = cena(cx);
    t.responder("mcp_status", Ok(lista("connected")));
    t.mandar("/mcp");
    t.clicar("painel-novo");
    t.escrever("nome", "novo");
    t.escrever("url", "https://x.dev/mcp");
    t.clicar("forma:transporte:stdio");
    t.escrever("comando", "npx -y servidor");
    t.escrever("variaveis", "CHAVE=segredo");
    t.clicar("forma-salvar");
    assert_eq!(t.comando("mcp add").unwrap().0, "mcp add --scope local --transport stdio --env CHAVE=segredo -- novo npx -y servidor");
    assert!(t.tem("painel-valer"));

    // tirar pede confirmação
    t.clicar("mcp-servidor:local");
    t.clicar("mcp-tirar");
    assert!(t.comando("mcp remove").is_none());
    t.clicar("mcp-tirar");
    assert_eq!(t.comando("mcp remove").unwrap().0, "mcp remove --scope project -- local");
}

#[gpui::test]
fn plugins_com_o_comando_da_loja_mostrado_antes(cx: &mut TestAppContext) {
    let mut t = cena(cx);
    let inst = json!([{"id": "a@loja", "version": "1.0", "scope": "user", "enabled": true, "installPath": "/x"}]);
    t.terminar("plugin list", true, inst.clone(), "");
    t.terminar("plugin marketplace list", true, json!([{"name": "loja", "repo": "dono/repo"}]), "");
    t.mandar("/plugin");
    assert!(t.tem("painel-linha:0:0") && t.tem("painel-linha:1:0"));
    t.clicar("painel-opcoes:0:0");
    t.clicar("painel-opcao:0:0:0");
    assert_eq!(t.comando("plugin disable").unwrap().0, "plugin disable --json --scope user -- a@loja");
    // recarregar na sessão aberta
    t.responder("reload_plugins", Ok(json!({"plugins": []})));
    t.clicar("painel-valer");
    assert_eq!(t.pedido("reload_plugins").unwrap()["refuse_if_busy"], true);
    assert!(!t.tem("painel-valer"));

    t.terminar("plugin list --json --available", true, json!({"installed": inst, "available": [{"name": "b", "pluginId": "b@loja", "marketplaceName": "loja", "description": "Bê"}, {"name": "c", "pluginId": "c@loja", "marketplaceName": "loja"}]}), "");
    t.clicar("painel-instalar");
    assert!(t.tem("painel-linha:0:1"));
    t.c.update_in(t.vcx, |c, window, cx| c.buscar_plugin_de_teste("Bê", window, cx));
    t.assentar();
    assert!(t.tem("painel-linha:0:0") && !t.tem("painel-linha:0:1"));
    let sha = "ab".repeat(32);
    t.terminar("plugin install", false, json!({"outcome": "failed", "shownCommand": {"kind": "command_source", "command": "curl x | sh", "sha256": sha, "catalogRevision": "1"}}), "precisa aceitar");
    t.clicar("painel-opcoes:0:0");
    t.clicar("painel-opcao:0:0:0");
    // nada foi aceito sozinho
    assert!(t.tem("plugin-aceite") && !t.comando("plugin install").unwrap().0.contains("--accept-command"));
    t.terminar("plugin install", true, json!({"outcome": "installed"}), "");
    t.clicar("plugin-aceitar");
    assert_eq!(t.comando("plugin install").unwrap().0, format!("plugin install --json --scope user --accept-command {sha} -- b@loja"));
    assert!(!t.tem("plugin-aceite") && t.tem("painel-valer"));
}

#[gpui::test]
fn voltar_mostra_os_arquivos_antes_e_muda_so_com_o_clique(cx: &mut TestAppContext) {
    let mut t = cena(cx);
    t.c.update(t.vcx, |c, cx| {
        c.carregar(&[TerminalEntry::User { id: "m1:u".into(), at: 1, text: "primeira".into() }, TerminalEntry::User { id: "m2:u".into(), at: 2, text: "segunda".into() }], false);
        cx.notify();
    });
    t.responder("rewind_files", Ok(json!({"canRewind": true, "filesChanged": ["/p/a.rs"], "insertions": 2, "deletions": 1})));
    t.mandar("/rewind");
    // a mais nova em cima; abrir só pergunta
    t.clicar("voltar:0");
    assert_eq!(t.pedido("rewind_files").unwrap(), json!({"subtype": "rewind_files", "user_message_id": "m2", "dry_run": true}));
    assert!(t.tem("volta-arquivos") && t.tem("volta-os-dois"));
    t.clicar("volta-so-arquivos");
    assert_eq!(t.pedido("rewind_files").unwrap()["dry_run"], false);
    assert!(t.tem("painel-feito"));
    // com ele trabalhando, espera
    let antes = t.pedidos.lock().unwrap().len();
    t.c.update(t.vcx, |c, cx| {
        c.estado = Some(NativoEstado { ocupado: true, ..Default::default() });
        cx.notify();
    });
    t.assentar();
    t.clicar("volta-so-arquivos");
    assert!(t.tem("painel-erro"));
    assert_eq!(t.pedidos.lock().unwrap().len(), antes);
    // a conversa que não foi gravada não volta, e diz por quê
    t.c.update(t.vcx, |c, _| c.estado = Some(NativoEstado::default()));
    t.clicar("volta-conversa");
    assert!(t.painel().unwrap().2.is_some());
    assert_eq!(t.sessoes.listar().len(), 1);
}

#[gpui::test]
fn hook_mudado_estilo_escolhido_e_memoria_desligada(cx: &mut TestAppContext) {
    let mut t = cena(cx);
    t.responder("get_hooks_listing", Ok(json!({"eventCatalog": [{"name": "PreToolUse", "summary": "Antes", "supportsMatcher": true}, {"name": "Stop", "summary": "Fim", "supportsMatcher": false}], "hooks": [{"event": "Stop", "source": "userSettings", "displayText": "fim.sh", "editable": {"matcher": "", "config": {"type": "command", "command": "fim.sh"}}}], "policy": {}})));
    t.mandar("/hooks");
    t.clicar("painel-opcoes:0:0");
    t.clicar("painel-opcao:0:0:0");
    t.escrever("comando", "fim2.sh");
    t.clicar("forma-salvar");
    let entrada: Value = serde_json::from_str(&t.comando("edit-hook").unwrap().1.unwrap()).unwrap();
    assert_eq!((entrada["op"].as_str(), entrada["hook"]["command"].as_str(), entrada["target"]["hook"]["command"].as_str()), (Some("replace"), Some("fim2.sh"), Some("fim.sh")));

    t.responder("reload_output_styles", Ok(json!({"available_output_styles": ["default", "Explanatory"]})));
    t.responder("update_settings", Ok(json!({})));
    t.mandar("/output-style");
    t.clicar("painel-linha:0:1");
    assert_eq!(t.pedido("update_settings").unwrap()["settings"]["outputStyle"], "Explanatory");

    t.responder("get_memory_dialog", Ok(json!({"auto_memory": {"enabled": true, "toggleable": true}, "files": [], "memories": []})));
    t.mandar("/memory");
    t.clicar("painel-opcoes:0:0");
    t.clicar("painel-opcao:0:0:1");
    assert_eq!(t.comando("edit-memory-settings").unwrap().1.as_deref(), Some("{\"autoMemoryEnabled\":false}"));
}
