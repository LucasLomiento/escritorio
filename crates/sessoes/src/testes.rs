//! Sessões de ponta a ponta no gerente, com processos falsos (port de `nativo/sessao.test.ts` e de partes de
//! `pty/manager.test.ts`): abre no modo estruturado (argumentos, ambiente, initialize, pedido do Novo agente), recusa o
//! que é de terminal, liga os pedidos de permissão ao registro (aparece sem janela aberta, aprovar com a sugestão,
//! responder perguntas, recusar, cancelar, sem "responder no terminal"), troca de modo, volta depois de o app reabrir
//! pelo diário do guardião, o shell, o limite, retomar e copiar. Dados sintéticos.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use nucleo::tipos::{PermissionSuggestionInfo, PtyInfo};
use serde_json::{Value, json};

use crate::comum::Spec;
use crate::gerente::{Abrir, AgenteRef, Config, Conta, ModoSessao, NovaSessao, Saida, Sessoes};
use crate::nativo::diario::Diario;
use crate::nativo::perguntas::Pergunta;
use crate::nativo::protocolo::{ID_INICIO, Imagem, VAR_NATIVO, mensagem_do_usuario};
use crate::permissoes::{Decisao, Resposta, ResultadoDecisao};
use crate::processo::{DoProcesso, Processo};
use crate::{Evento, Erro};

const SID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

type Destino = Arc<Mutex<Option<Box<dyn FnMut(DoProcesso) + Send>>>>;

/// Processo falso. PIDs acima do maior PID possível no Linux: nenhum sinal acha um processo de verdade.
struct Falso {
    pid: u32,
    escrito: Mutex<Vec<String>>,
    destino: Destino,
    primeiro: Option<String>,
    morto: AtomicBool,
    redims: Mutex<Vec<(u16, u16)>>,
}

impl Falso {
    fn novo(pid: u32, primeiro: Option<String>) -> Arc<Falso> {
        Arc::new(Falso { pid, escrito: Mutex::new(Vec::new()), destino: Arc::default(), primeiro, morto: AtomicBool::new(false), redims: Mutex::default() })
    }

    fn entregar(&self, m: DoProcesso) {
        if let Some(f) = self.destino.lock().unwrap().as_mut() {
            f(m);
        }
    }

    /// O Claude escreve uma linha.
    fn out(&self, v: Value) {
        self.entregar(DoProcesso::Dados(format!("{v}\n")));
    }

    fn bruto(&self, d: &str) {
        self.entregar(DoProcesso::Dados(d.to_string()));
    }

    fn sair(&self, code: i32) {
        self.entregar(DoProcesso::Fim(code));
    }

    /// O que foi mandado ao Claude, já lido.
    fn msgs(&self) -> Vec<Value> {
        self.escrito.lock().unwrap().iter().flat_map(|w| w.split('\n').filter(|l| !l.is_empty()).map(|l| serde_json::from_str(l).unwrap()).collect::<Vec<Value>>()).collect()
    }
}

impl Processo for Falso {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn escrever(&self, dados: &str) {
        self.escrito.lock().unwrap().push(dados.to_string());
    }
    fn redimensionar(&self, cols: u16, rows: u16) {
        self.redims.lock().unwrap().push((cols, rows));
    }
    fn matar(&self) {
        // como o guardião: o fim chega depois, por outra thread
        self.morto.store(true, Ordering::SeqCst);
        let d = self.destino.clone();
        thread::spawn(move || {
            if let Some(f) = d.lock().unwrap().as_mut() {
                f(DoProcesso::Fim(0));
            }
        });
    }
    fn ligar(&self, mut destino: Box<dyn FnMut(DoProcesso) + Send>) {
        if let Some(p) = &self.primeiro {
            destino(DoProcesso::Dados(p.clone()));
        }
        *self.destino.lock().unwrap() = Some(destino);
    }
}

struct Banco {
    sessoes: Sessoes,
    procs: Arc<Mutex<Vec<Arc<Falso>>>>,
    specs: Arc<Mutex<Vec<Spec>>>,
    agentes: Arc<Mutex<HashMap<String, AgenteRef>>>,
    vivas: Arc<Mutex<HashSet<String>>>,
    relogio: Arc<AtomicI64>,
    tmp: tempfile::TempDir,
}

impl Banco {
    fn proc(&self, i: usize) -> Arc<Falso> {
        self.procs.lock().unwrap()[i].clone()
    }
    fn spec(&self, i: usize) -> Spec {
        self.specs.lock().unwrap()[i].clone()
    }
    fn cwd(&self) -> String {
        self.tmp.path().to_string_lossy().into_owned()
    }
    fn conta_dir(&self) -> PathBuf {
        self.tmp.path().join("conta")
    }
    /// A conversa tem mensagens: o transcript dela existe na conta.
    fn gravar(&self, sessao: &str) {
        let pasta = self.conta_dir().join("projects").join("-gravadas");
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::write(pasta.join(format!("{sessao}.jsonl")), "{}\n").unwrap();
    }
    fn agente(&self, p: &Falso) {
        let id = format!("acc:{}", p.pid);
        self.agentes.lock().unwrap().insert(id.clone(), AgenteRef { id, principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(self.cwd()), pai: None });
    }
}

fn banco(com: impl FnOnce(&mut Config)) -> Banco {
    let tmp = tempfile::tempdir().unwrap();
    let procs: Arc<Mutex<Vec<Arc<Falso>>>> = Arc::default();
    let specs: Arc<Mutex<Vec<Spec>>> = Arc::default();
    let agentes: Arc<Mutex<HashMap<String, AgenteRef>>> = Arc::default();
    let vivas: Arc<Mutex<HashSet<String>>> = Arc::default();
    let relogio = Arc::new(AtomicI64::new(1_000_000));
    let proximo = Arc::new(AtomicU32::new(900_000_000));
    let conta = tmp.path().join("conta");
    std::fs::create_dir_all(&conta).unwrap();
    let mut cfg = Config::novo(executavel(), vec![Conta { id: "acc".into(), dir: conta, padrao: false }]);
    cfg.pasta = tmp.path().join("g");
    cfg.env = Some(BTreeMap::from([
        ("PATH".to_string(), std::env::var("PATH").unwrap_or_default()),
        (VAR_NATIVO.to_string(), "1".to_string()),
        ("CLAUDECODE".to_string(), "1".to_string()),
        ("SHELL".to_string(), "/nao/existe".to_string()),
    ]));
    let (p2, s2) = (procs.clone(), specs.clone());
    cfg.abridor = Some(Arc::new(move |spec: &Spec| {
        s2.lock().unwrap().push(spec.clone());
        let f = Falso::novo(proximo.fetch_add(1, Ordering::SeqCst) + 1, None);
        p2.lock().unwrap().push(f.clone());
        Ok(f as Arc<dyn Processo>)
    }));
    let a2 = agentes.clone();
    cfg.agente = Some(Arc::new(move |id: &str| a2.lock().unwrap().get(id).cloned()));
    let v2 = vivas.clone();
    cfg.sessoes_vivas = Some(Arc::new(move || v2.lock().unwrap().clone()));
    let r2 = relogio.clone();
    cfg.agora = Some(Arc::new(move || r2.load(Ordering::SeqCst)));
    com(&mut cfg);
    Banco { sessoes: Sessoes::novo(cfg), procs, specs, agentes, vivas, relogio, tmp }
}

/// Um executável que existe, para o "Claude" dos testes (os processos são falsos: nunca roda).
fn executavel() -> PathBuf {
    if cfg!(windows) { std::env::current_exe().unwrap() } else { PathBuf::from("/bin/sh") }
}

fn nova(b: &Banco) -> NovaSessao {
    NovaSessao { cwd: b.cwd(), ..Default::default() }
}

fn init() -> Value {
    json!({"type": "system", "subtype": "init", "session_id": SID, "model": "claude-opus-5-5", "permissionMode": "default"})
}

fn esperar(ms: u64, cond: impl Fn() -> bool) -> bool {
    let limite = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < limite {
        if cond() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    cond()
}

fn tipo(m: &Value) -> String {
    if m["type"] == "user" { "user".into() } else { m["request"]["subtype"].as_str().unwrap_or("?").to_string() }
}

// as sessões de outras IAs (o programa da IA no lugar do Claude Code)
mod outras_ias;

// ---------------------------------------------------------------- abrir

#[test]
fn sessoes_pode_ir_para_outras_threads() {
    fn usar<T: Send + Sync + Clone>() {}
    usar::<Sessoes>();
}

#[test]
fn abre_no_modo_estruturado_com_o_hook_de_lado_e_manda_o_pedido() {
    let b = banco(|_| {});
    let info = b.sessoes.criar(NovaSessao { prompt: Some("Arrume o README".into()), nome: Some("arrume".into()), ..nova(&b) }).unwrap();
    let p = b.proc(0);
    assert!(info.nativo);
    assert_eq!(info.agent_id, format!("acc:{}", p.pid));
    assert_eq!(info.id, format!("p1-{}", p.pid));
    let s = b.spec(0);
    assert_eq!(s.modo.as_deref(), Some("tubo"));
    for a in ["-p", "--input-format", "stream-json", "--permission-prompt-tool", "stdio", "-n", "arrume"] {
        assert!(s.args.iter().any(|x| x == a), "{a}");
    }
    assert!(!s.args.iter().any(|x| x == "Arrume o README"));
    assert_eq!(s.env.get(VAR_NATIVO).map(String::as_str), Some("1"));
    assert!(!s.env.contains_key("CLAUDECODE"));
    assert_eq!(s.env.get("CLAUDE_CONFIG_DIR"), Some(&b.conta_dir().to_string_lossy().into_owned()));
    assert_eq!(s.env.get("TERM").map(String::as_str), Some("xterm-256color"));
    let msgs = p.msgs();
    assert_eq!(msgs[0]["type"], "control_request");
    assert_eq!(msgs[0]["request_id"], ID_INICIO);
    assert_eq!(msgs[0]["request"]["subtype"], "initialize");
    // com o uuid que volta no replay
    let mut esperada = mensagem_do_usuario("Arrume o README", &[]);
    esperada["uuid"] = msgs[1]["uuid"].clone();
    assert_eq!(msgs[1], esperada);
    assert_eq!(msgs[1]["uuid"].as_str().map(str::len), Some(36));
    let e = b.sessoes.estado(&info.id).unwrap();
    assert!(e.ocupado);
    assert_eq!(e.fila[0].texto, "Arrume o README");
}

#[test]
fn terminal_de_verdade_quando_pedido_com_o_nome_e_o_pedido_depois_de_dois_tracos() {
    let b = banco(|_| {});
    let info = b.sessoes.criar(NovaSessao { prompt: Some("doctor".into()), nome: Some("x".into()), modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert!(!info.nativo);
    let s = b.spec(0);
    assert!(s.modo.is_none());
    assert_eq!(s.args, ["-n", "x", "--", "doctor"]);
    assert!(!s.env.contains_key(VAR_NATIVO));
    assert_eq!(b.sessoes.estado(&info.id).unwrap_err().status, 409);
    // o PtyInfo foi para o guardião (para reconectar com o mesmo id): no falso, nada a conferir; a tela, sim
    b.proc(0).bruto("\x1b[?2004hpronto> ");
    let a = b.sessoes.assinar(&info.id).unwrap();
    assert!(a.tela.contains("pronto>"), "{:?}", a.tela);
    assert!(a.tela.contains("\x1b[?2004h"));
    b.proc(0).bruto("mais");
    assert_eq!(a.saida.recv_timeout(Duration::from_secs(1)).unwrap(), Saida::Dados("mais".into()));
    b.sessoes.entrada(&info.id, "abc\r").unwrap();
    assert_eq!(b.proc(0).escrito.lock().unwrap().last().unwrap(), "abc\r");
    b.sessoes.redimensionar(&info.id, 1000, 1).unwrap();
    assert_eq!(*b.proc(0).redims.lock().unwrap(), [(400, 5)]);
}

#[test]
fn o_que_e_de_terminal_nao_vale_na_nativa() {
    let b = banco(|_| {});
    let info = b.sessoes.criar(nova(&b)).unwrap();
    let s = &b.sessoes;
    assert!(s.entrada(&info.id, "x").unwrap_err().mensagem.contains("caixa de mensagem"));
    assert_eq!(s.assinar(&info.id).err().map(|e| e.status), Some(409));
    s.nativo_enviar(&info.id, "olá", vec![Imagem { media_type: "image/png".into(), data: "iVBORw0KGgo=".into() }]).unwrap();
    s.interromper(&info.id).unwrap();
    s.mudar_modo(&info.id, "acceptEdits").unwrap();
    s.mudar_modelo(&info.id, "haiku").unwrap();
    assert!(s.mudar_modo(&info.id, "bypassPermissions").is_err());
    assert!(s.mudar_modelo(&info.id, "um modelo; rm").is_err());
    assert!(s.nativo_enviar(&info.id, "   ", vec![]).is_err());
    assert!(s.nativo_enviar(&info.id, "x", vec![Imagem { media_type: "image/svg+xml".into(), data: "AAAA".into() }]).is_err());
    let tipos: Vec<String> = b.proc(0).msgs()[1..].iter().map(tipo).collect();
    assert_eq!(tipos, ["user", "interrupt", "set_permission_mode", "set_model"]);
    let e = s.estado(&info.id).unwrap();
    assert_eq!(e.modo, "acceptEdits");
    assert_eq!(e.modelo.as_deref(), Some("haiku"));
    assert_eq!(e.fila[0].imagens, 1);
}

#[test]
fn o_processo_saiu_estado_encerrado_e_nao_aceita_mais_mensagens() {
    let b = banco(|_| {});
    let eventos = b.sessoes.eventos();
    let info = b.sessoes.criar(nova(&b)).unwrap();
    b.proc(0).sair(0);
    assert_eq!(b.sessoes.estado(&info.id).unwrap().encerrado, Some(0));
    assert!(b.sessoes.nativo_enviar(&info.id, "oi", vec![]).unwrap_err().mensagem.contains("encerrada"));
    assert!(eventos.try_iter().any(|e| e == Evento::Lista));
    assert_eq!(b.sessoes.listar()[0].exit_code, Some(0));
}

// ---------------------------------------------------------------- pedidos de permissão

#[test]
fn pedido_aparece_sem_janela_sem_prazo_e_aprovar_com_a_sugestao_responde_ao_claude() {
    let b = banco(|_| {});
    let eventos = b.sessoes.eventos();
    let info = b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    p.out(init());
    p.out(json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "tool_name": "Write", "input": {"file_path": "/p/a.txt", "content": "oi"}, "tool_use_id": "tu1", "permission_suggestions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}]}}));
    let por = b.sessoes.pedidos_por_agente();
    assert_eq!(por.len(), 1);
    let (agente, perm) = &por[0];
    assert_eq!(agente, &info.agent_id);
    assert_eq!(perm.tool, "Write");
    assert!(perm.nativo);
    assert!(perm.input.is_none());
    assert_eq!(perm.suggestions, vec![PermissionSuggestionInfo { index: 0, rules: vec![], mode: Some("acceptEdits".into()), destination: "session".into() }]);
    assert_eq!(b.sessoes.pedido(&perm.id).unwrap().input.as_deref(), Some("+ oi"));
    let ev: Vec<Evento> = eventos.try_iter().collect();
    assert!(ev.iter().any(|e| matches!(e, Evento::Aviso { pergunta: false, .. })));
    assert!(ev.iter().any(|e| matches!(e, Evento::Atividade { atividade, .. } if atividade.icon == "🔐")));
    // horas depois continua lá (não há terminal para onde devolver)
    b.relogio.fetch_add(3 * 3_600_000, Ordering::SeqCst);
    assert_eq!(b.sessoes.pedidos().len(), 1);
    assert_eq!(b.sessoes.responder(&perm.id, Decisao::Terminal), ResultadoDecisao::NaoSuportado);
    assert_eq!(b.sessoes.responder(&perm.id, Decisao::Aprovar { sugestao: Some(3) }), ResultadoDecisao::Invalido);
    assert_eq!(b.sessoes.responder(&perm.id, Decisao::Aprovar { sugestao: Some(0) }), ResultadoDecisao::Ok);
    assert_eq!(
        p.msgs().last().unwrap(),
        &json!({"type": "control_response", "response": {"subtype": "success", "request_id": "r1", "response": {"behavior": "allow", "updatedInput": {"file_path": "/p/a.txt", "content": "oi"}, "updatedPermissions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}]}}})
    );
    assert!(b.sessoes.pedidos().is_empty());
    assert_eq!(b.sessoes.responder(&perm.id, Decisao::Aprovar { sugestao: None }), ResultadoDecisao::NaoAchado);
    assert!(eventos.try_iter().any(|e| matches!(e, Evento::Atividade { atividade, .. } if atividade.text == "Aprovado no Office (sempre permitir)")));
}

#[test]
fn plano_aprovado_vai_com_o_modo_e_pedido_desconhecido_tem_resposta() {
    let b = banco(|_| {});
    let info = b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    p.out(init());
    p.out(json!({"type": "control_request", "request_id": "x1", "request": {"subtype": "hook_callback", "callback_id": "h"}}));
    assert_eq!(p.msgs().last().unwrap()["response"], json!({"subtype": "error", "request_id": "x1", "error": "unsupported control request in Office: hook_callback"}));
    p.out(json!({"type": "control_request", "request_id": "pl1", "request": {"subtype": "can_use_tool", "tool_name": "ExitPlanMode", "input": {"plan": "1. fazer"}}}));
    let plano = b.sessoes.pedidos()[0].clone();
    // só no plano, e nunca para o próprio plan nem para o bypass
    assert_eq!(b.sessoes.responder(&plano.id, Decisao::AprovarPlano { modo: "bypassPermissions".into() }), ResultadoDecisao::RespostaInvalida);
    assert_eq!(b.sessoes.responder(&plano.id, Decisao::AprovarPlano { modo: "plan".into() }), ResultadoDecisao::RespostaInvalida);
    let antes = p.msgs().len();
    assert_eq!(b.sessoes.responder(&plano.id, Decisao::AprovarPlano { modo: "acceptEdits".into() }), ResultadoDecisao::Ok);
    // uma resposta só, com o modo junto (nada de set_permission_mode separado)
    let msgs = p.msgs();
    assert_eq!(msgs.len(), antes + 1);
    assert_eq!(msgs[antes]["response"]["response"], json!({"behavior": "allow", "updatedInput": {"plan": "1. fazer"}, "updatedPermissions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}]}));
    assert_eq!(b.sessoes.estado(&info.id).unwrap().modo, "acceptEdits");
    // a fila cheia: a mensagem não sai
    for i in 0..sessoes_fila_max() {
        b.sessoes.nativo_enviar(&info.id, &format!("m{i}"), Vec::new()).unwrap();
    }
    let n = p.msgs().len();
    assert_eq!(b.sessoes.nativo_enviar(&info.id, "mais uma", Vec::new()).unwrap_err().status, 429);
    assert_eq!(p.msgs().len(), n);
}

fn sessoes_fila_max() -> usize {
    crate::nativo::protocolo::FILA_MAX
}

#[test]
fn pergunta_respondida_por_posicao_recusa_com_motivo_e_o_claude_cancela() {
    let b = banco(|_| {});
    b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    p.out(init());
    let questions = json!([{"question": "Cor?", "header": "Cor", "multiSelect": false, "options": [{"label": "Azul", "description": "a"}, {"label": "Verde", "description": "v"}]}]);
    p.out(json!({"type": "control_request", "request_id": "q1", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": {"questions": questions}}}));
    let ask = b.sessoes.pedidos()[0].clone();
    assert_eq!(ask.questions.len(), 1);
    // pergunta não se aprova sem as respostas; resposta que não bate é recusada
    assert_eq!(b.sessoes.responder(&ask.id, Decisao::Aprovar { sugestao: None }), ResultadoDecisao::RespostaInvalida);
    assert_eq!(b.sessoes.responder(&ask.id, Decisao::Responder(vec![Resposta { pergunta: 0, opcoes: vec![0, 1], outro: None }])), ResultadoDecisao::RespostaInvalida);
    assert_eq!(b.sessoes.responder(&ask.id, Decisao::Responder(vec![Resposta { pergunta: 0, opcoes: vec![1], outro: None }])), ResultadoDecisao::Ok);
    let r = p.msgs().last().unwrap().clone();
    assert_eq!(r["response"]["request_id"], "q1");
    assert_eq!(r["response"]["response"]["behavior"], "allow");
    assert_eq!(r["response"]["response"]["updatedInput"], json!({"questions": questions, "answers": {"Cor?": "Verde"}}));

    p.out(json!({"type": "control_request", "request_id": "b1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "rm -rf dist"}}}));
    let bash = b.sessoes.pedidos()[0].clone();
    assert_eq!(bash.title, "Bash(rm -rf dist)");
    assert_eq!(b.sessoes.responder(&bash.id, Decisao::Responder(vec![Resposta::default()])), ResultadoDecisao::RespostaInvalida);
    assert_eq!(b.sessoes.responder(&bash.id, Decisao::Recusar { motivo: Some("não apague".into()), interromper: true }), ResultadoDecisao::Ok);
    let r = p.msgs().last().unwrap().clone();
    assert_eq!(r["response"]["request_id"], "b1");
    assert_eq!(r["response"]["response"], json!({"behavior": "deny", "message": "Recusado pelo usuário no Office: não apague", "interrupt": true}));

    p.out(json!({"type": "control_request", "request_id": "b2", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "ls"}}}));
    assert_eq!(b.sessoes.pedidos().len(), 1);
    p.out(json!({"type": "control_cancel_request", "request_id": "b2"}));
    assert!(b.sessoes.pedidos().is_empty());
}

#[test]
fn pergunta_que_nao_da_para_mostrar_inteira_e_recusada_com_pedido_de_texto() {
    let b = banco(|_| {});
    b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    p.out(init());
    // cinco perguntas: o Escritório mostra só quatro, então não dá para responder todas por aqui
    let qs: Vec<Value> = (0..5).map(|i| json!({"question": format!("P{i}?"), "options": [{"label": "x"}]})).collect();
    p.out(json!({"type": "control_request", "request_id": "q9", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": {"questions": qs}}}));
    assert!(b.sessoes.pedidos().is_empty());
    let r = p.msgs().last().unwrap().clone();
    assert_eq!(r["response"]["request_id"], "q9");
    assert_eq!(r["response"]["response"], json!({"behavior": "deny", "message": "O Office não conseguiu mostrar esta pergunta. Pergunte de outro jeito, em texto."}));
}

#[test]
fn pedido_antes_do_id_da_sessao_entra_quando_ele_chega() {
    let b = banco(|_| {});
    b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    p.out(json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "make"}}}));
    assert!(b.sessoes.pedidos().is_empty());
    p.out(init());
    assert_eq!(b.sessoes.pedidos().len(), 1);
}

#[test]
fn a_sessao_saiu_os_pedidos_dela_somem() {
    let b = banco(|_| {});
    b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    p.out(init());
    p.out(json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "make"}}}));
    assert_eq!(b.sessoes.pedidos().len(), 1);
    p.sair(0);
    assert!(b.sessoes.pedidos().is_empty());
}

#[test]
fn subagente_visivel_recebe_o_proprio_pedido() {
    let b = banco(|c| c.subagente_visivel = Some(Arc::new(|id: &str| id == format!("{SID}:sub-a"))));
    let info = b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    p.out(init());
    p.out(json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "make"}, "agent_id": "sub-a"}}));
    p.out(json!({"type": "control_request", "request_id": "r2", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "make"}, "agent_id": "sub-b"}}));
    p.out(json!({"type": "control_request", "request_id": "r3", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "ls"}}}));
    let por = b.sessoes.pedidos_por_agente();
    assert_eq!(por.len(), 2);
    assert_eq!(por[0].0, format!("{SID}:sub-a"));
    assert!(por[0].1.subagent.is_none());
    assert_eq!(por[1].0, info.agent_id);
    assert_eq!(por[1].1.subagent.as_deref(), Some("subagente"));
    assert_eq!(por[1].1.queued, 1);
}

// ---------------------------------------------------------------- trocar de modo e reabrir

#[test]
fn trocar_de_modo_antes_da_primeira_mensagem_abre_uma_sessao_nova() {
    let b = banco(|_| {});
    let a = b.sessoes.criar(nova(&b)).unwrap();
    // o Claude já disse o id da sessão, mas sem mensagem não há transcript: o `--resume` não acharia nada
    b.agente(&b.proc(0));
    let t = b.sessoes.trocar_modo(&a.id, Abrir::default()).unwrap();
    assert!(b.proc(0).morto.load(Ordering::SeqCst));
    assert!(!t.nativo);
    assert_eq!(t.resumed, None);
    assert_eq!(t.from_agent.as_deref(), Some(a.agent_id.as_str()));
    assert!(!b.spec(1).args.iter().any(|x| x == "--resume"), "{:?}", b.spec(1).args);
}

#[test]
fn da_nativa_para_o_terminal_e_de_volta_continuando_a_conversa() {
    let b = banco(|_| {});
    let proj = b.conta_dir().join("projects").join("-x");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), "{}\n").unwrap();
    let a = b.sessoes.criar(nova(&b)).unwrap();
    b.proc(0).out(init());
    let bb = b.sessoes.trocar_modo(&a.id, Abrir::default()).unwrap();
    assert!(b.proc(0).morto.load(Ordering::SeqCst));
    assert_eq!(bb.resumed.as_deref(), Some(SID));
    assert_eq!(bb.from_agent.as_deref(), Some(a.agent_id.as_str()));
    assert!(!bb.nativo);
    // no modo que a conversa tinha (o init da nativa disse "default")
    assert_eq!(b.spec(1).args, ["--permission-mode", "default", "--resume", SID]);
    // de volta: o id da sessão vem do agente do terminal
    b.agente(&b.proc(1));
    let c = b.sessoes.trocar_modo(&bb.id, Abrir::default()).unwrap();
    assert!(c.nativo);
    assert_eq!(c.resumed.as_deref(), Some(SID));
    assert_eq!(c.from_agent.as_deref(), Some(bb.agent_id.as_str()));
    let args = b.spec(2).args;
    let i = args.iter().position(|x| x == "--resume").unwrap();
    assert_eq!(args[i + 1], SID);
    assert!(args.iter().any(|x| x == "--input-format"));
}

fn com_transcript(b: &Banco, linhas: &[Value]) {
    let proj = b.conta_dir().join("projects").join("-x");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), linhas.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
}

#[test]
fn voltar_a_uma_mensagem_abre_outra_conversa_ate_antes_dela() {
    let b = banco(|_| {});
    com_transcript(
        &b,
        &[
            json!({"type": "user", "uuid": "m1", "parentUuid": null}),
            json!({"type": "assistant", "uuid": "r1", "parentUuid": "m1"}),
            json!({"type": "assistant", "uuid": "lateral", "parentUuid": null, "isSidechain": true}),
            json!({"type": "system", "subtype": "turn_duration", "uuid": "s1", "parentUuid": "r1"}),
            json!({"type": "user", "uuid": "m2", "parentUuid": "s1"}),
        ],
    );
    let a = b.sessoes.criar(nova(&b)).unwrap();
    // cada arquivo é guardado antes de mudar, para dar para voltar
    assert_eq!(b.spec(0).env.get("CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING").map(String::as_str), Some("true"));
    b.proc(0).out(init());
    let v = b.sessoes.voltar_conversa(&a.id, "m2").unwrap();
    let args = b.spec(1).args.join(" ");
    assert!(args.contains(&format!("--resume {SID} --fork-session")), "{args}");
    assert!(args.contains("--resume-session-at r1"), "{args}");
    assert!(v.nativo && v.forked_from.as_deref() == Some(SID));
    // a de agora continua
    assert!(!b.proc(0).morto.load(Ordering::SeqCst));
    // antes da primeira mensagem não há nada: uma conversa nova
    b.sessoes.voltar_conversa(&a.id, "m1").unwrap();
    assert!(!b.spec(2).args.iter().any(|x| x.starts_with("--resume")), "{:?}", b.spec(2).args);
    assert_eq!(b.sessoes.voltar_conversa(&a.id, "nao-existe").unwrap_err().status, 404);
    com_transcript(&b, &[json!({"type": "user", "uuid": "m1"}), json!({"type": "system", "subtype": "compact_boundary", "uuid": "c"}), json!({"type": "user", "uuid": "m2", "parentUuid": "c"})]);
    assert_eq!(b.sessoes.voltar_conversa(&a.id, "m1").unwrap_err().status, 409);
}

#[test]
fn mais_uma_pasta_reabre_no_mesmo_modo_e_fica_lembrada() {
    let b = banco(|_| {});
    com_transcript(&b, &[json!({})]);
    let a = b.sessoes.criar(nova(&b)).unwrap();
    b.proc(0).out(init());
    let pasta = b.conta_dir().to_string_lossy().into_owned();
    assert!(b.sessoes.mudar_pastas(&a.id, Some("nao/absoluta"), None).is_err());
    assert!(!b.proc(0).morto.load(Ordering::SeqCst));
    let n = b.sessoes.mudar_pastas(&a.id, Some(&pasta), None).unwrap();
    assert!(b.proc(0).morto.load(Ordering::SeqCst));
    assert!(n.nativo && n.resumed.as_deref() == Some(SID));
    assert!(b.spec(1).args.contains(&format!("--add-dir={pasta}")));
    assert_eq!(b.sessoes.pastas_a_mais(&n.id), std::slice::from_ref(&pasta));
    // tirar
    let n = b.sessoes.mudar_pastas(&n.id, None, Some(&pasta)).unwrap();
    assert!(!b.spec(2).args.iter().any(|x| x.starts_with("--add-dir")));
    assert!(b.sessoes.pastas_a_mais(&n.id).is_empty());
}

#[test]
fn app_reaberto_o_diario_remonta_o_estado_e_o_pedido_em_aberto_volta() {
    let b = banco(|_| {});
    let mut d = Diario::novo();
    d.saida(&init().to_string());
    d.saida(&json!({"type": "system", "subtype": "status", "status": "requesting", "session_id": SID}).to_string());
    d.saida(&json!({"type": "control_request", "request_id": "r9", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "npm publish"}}}).to_string());
    d.entrada(&mensagem_do_usuario("e depois rode os testes", &[]).to_string());
    let proc = Falso::novo(900_008_123, Some(format!("{}\n", d.linhas().join("\n"))));
    let info = PtyInfo {
        id: "p3-900008123".into(),
        pid: 900_008_123,
        cwd: b.cwd(),
        account: "acc".into(),
        agent_id: "acc:900008123".into(),
        resumed: None,
        from_agent: None,
        forked_from: None,
        nativo: true,
        shell: false,
        started_at: 1,
        exited_at: Some(5),
        exit_code: Some(1),
        outra_ia: None,
    };
    assert_eq!(b.sessoes.adotar_processos(vec![(info.clone(), proc.clone() as Arc<dyn Processo>, 100, 30)]), 1);
    let e = b.sessoes.estado(&info.id).unwrap();
    assert!(e.ocupado);
    assert_eq!(e.fila.iter().map(|f| f.texto.as_str()).collect::<Vec<_>>(), ["e depois rode os testes"]);
    let p = &b.sessoes.pedidos()[0];
    assert_eq!(p.tool, "Bash");
    assert!(p.nativo);
    assert!(proc.escrito.lock().unwrap().is_empty());
    let l = b.sessoes.listar();
    assert!(l[0].exited_at.is_none());
    // o mesmo de novo não entra duas vezes; o próximo id continua a contagem
    assert_eq!(b.sessoes.adotar_processos(vec![(info, proc as Arc<dyn Processo>, 100, 30)]), 0);
    let nova_info = b.sessoes.criar(nova(&b)).unwrap();
    assert!(nova_info.id.starts_with("p4-"), "{}", nova_info.id);
}

// ---------------------------------------------------------------- shell, limite, validação, retomar, copiar

#[test]
fn shell_na_pasta_pedida_sem_argumentos_e_sem_as_variaveis_de_sessao() {
    let b = banco(|_| {});
    let info = b.sessoes.criar_shell(&b.cwd(), None, Some(120), Some(40)).unwrap();
    let s = b.spec(0);
    // $SHELL inválido: cai no /bin/bash (ou /bin/sh); no Windows, no PowerShell (ou no cmd.exe)
    #[cfg(unix)]
    assert!(s.file == "/bin/bash" || s.file == "/bin/sh", "{}", s.file);
    #[cfg(windows)]
    assert!(["pwsh.exe", "powershell.exe", "cmd.exe"].iter().any(|n| s.file.to_ascii_lowercase().ends_with(n)), "{}", s.file);
    assert!(s.args.is_empty());
    assert_eq!(s.cwd, b.cwd());
    assert_eq!((s.cols, s.rows), (120, 40));
    assert!(!s.env.contains_key("CLAUDECODE"));
    assert!(!s.env.contains_key(VAR_NATIVO));
    assert!(info.shell);
    assert!(!info.nativo);
    assert_eq!(info.agent_id, format!("shell:{}", info.pid));
    let b2 = banco(|c| c.shell = Some(executavel()));
    b2.sessoes.criar_shell(&b2.cwd(), Some("acc"), None, None).unwrap();
    assert_eq!(PathBuf::from(&b2.spec(0).file), executavel());
    assert_eq!((b2.spec(0).cols, b2.spec(0).rows), (100, 30));
}

#[test]
fn limite_de_terminais_e_validacao() {
    let b = banco(|_| {});
    for _ in 0..12 {
        b.sessoes.criar_shell(&b.cwd(), None, None, None).unwrap();
    }
    assert_eq!(b.sessoes.criar(nova(&b)).unwrap_err().status, 429);
    // um encerrado libera a vaga
    let primeiro = b.sessoes.listar()[0].id.clone();
    b.sessoes.fechar(&primeiro).unwrap();
    assert!(esperar(2_000, || b.sessoes.listar()[0].exited_at.is_some()));
    b.sessoes.criar(nova(&b)).unwrap();
    // fechar um encerrado tira da lista
    b.sessoes.fechar(&primeiro).unwrap();
    assert!(b.sessoes.listar().iter().all(|i| i.id != primeiro));
    assert_eq!(b.sessoes.entrada(&primeiro, "x").unwrap_err().status, 404);

    let b = banco(|_| {});
    let erro = |p: NovaSessao| -> Erro { b.sessoes.criar(p).unwrap_err() };
    assert_eq!(erro(NovaSessao { cwd: "relativo".into(), ..Default::default() }).status, 400);
    assert!(erro(NovaSessao { cwd: format!("{}/nao/existe", b.cwd()), ..Default::default() }).mensagem.starts_with("pasta não encontrada"));
    assert_eq!(erro(NovaSessao { conta: Some("outra".into()), ..nova(&b) }).mensagem, "conta desconhecida");
    assert_eq!(erro(NovaSessao { nome: Some("a\nb".into()), ..nova(&b) }).mensagem, "nome inválido");
    assert_eq!(erro(NovaSessao { prompt: Some("a\0".into()), ..nova(&b) }).mensagem, "pedido inválido");
    let b = banco(|c| c.claude_bin = "/nao/existe/claude".into());
    assert_eq!(b.sessoes.criar(nova(&b)).unwrap_err().status, 503);
    assert!(b.specs.lock().unwrap().is_empty());
}

/// O Claude Code saiu de onde estava (reinstalado pelo npm, por exemplo): a sessão seguinte procura de novo e abre com o
/// novo, sem reiniciar o app; sem achar, o mesmo erro de antes.
#[test]
fn o_claude_que_mudou_de_lugar_e_achado_de_novo() {
    let b = banco(|c| {
        c.claude_bin = "/nao/existe/claude".into();
        c.achar_claude = Some(Arc::new(executavel));
    });
    b.sessoes.criar(nova(&b)).unwrap();
    assert_eq!(PathBuf::from(&b.spec(0).file), executavel());
    // a seguinte já usa o novo
    b.sessoes.criar(nova(&b)).unwrap();
    assert_eq!(PathBuf::from(&b.spec(1).file), executavel());
    // a procura que não acha nada: o erro de sempre
    let b = banco(|c| {
        c.claude_bin = "/nao/existe/claude".into();
        c.achar_claude = Some(Arc::new(|| PathBuf::from("/nao/existe/outro")));
    });
    assert_eq!(b.sessoes.criar(nova(&b)).unwrap_err().status, 503);
}

#[test]
fn retomar_sessao_que_acabou_antes_da_primeira_mensagem_abre_uma_nova() {
    let b = banco(|c| c.nativo = false);
    b.agentes.lock().unwrap().insert("acc:1".into(), AgenteRef { id: "acc:1".into(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    // sem <SID>.jsonl: o `--resume` não acharia a conversa
    let r = b.sessoes.retomar("acc:1", Abrir::default()).unwrap();
    assert!(r.resumed.is_none());
    assert!(!b.spec(0).args.iter().any(|x| x == "--resume"));
    assert_eq!(r.cwd, b.cwd());
}

#[test]
fn retomar_copiar_e_continuar_a_ultima_conversa() {
    let b = banco(|c| c.nativo = false);
    b.agentes.lock().unwrap().insert("acc:1".into(), AgenteRef { id: "acc:1".into(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    b.agentes.lock().unwrap().insert(format!("{SID}:sub"), AgenteRef { id: format!("{SID}:sub"), principal: false, conta: "acc".into(), session_id: SID.into(), cwd: None, pai: Some("acc:1".into()) });
    // a conversa gravada (o Claude Code pode tê-la guardado sob outra pasta de projects/)
    b.gravar(SID);
    let f = b.sessoes.bifurcar("acc:1", Abrir::default()).unwrap();
    assert_eq!(b.spec(0).args, ["--resume", SID, "--fork-session"]);
    assert_eq!(f.forked_from.as_deref(), Some(SID));
    assert!(f.resumed.is_none());
    // num subagente (fork do /btw), copia a conversa principal dele
    b.sessoes.bifurcar(&format!("{SID}:sub"), Abrir { modo: Some(ModoSessao::Nativo), ..Default::default() }).unwrap();
    assert!(b.spec(1).args.windows(3).any(|w| w == ["--resume", SID, "--fork-session"]));
    let r = b.sessoes.retomar("acc:1", Abrir::default()).unwrap();
    assert_eq!(r.resumed.as_deref(), Some(SID));
    // já aberta: a mesma
    assert_eq!(b.sessoes.retomar("acc:1", Abrir::default()).unwrap().id, r.id);
    assert_eq!(b.specs.lock().unwrap().len(), 3);
    assert_eq!(b.sessoes.retomar("nao-existe", Abrir::default()).unwrap_err().status, 404);

    // continuar: a conversa mais recente da pasta, fora as abertas
    assert_eq!(b.sessoes.continuar_ultima(&b.cwd(), None, Abrir::default()).unwrap_err().status, 404);
    let proj = b.conta_dir().join("projects").join(crate::ultima::pasta_do_projeto(&b.cwd()));
    std::fs::create_dir_all(&proj).unwrap();
    let outra = "11111111-2222-4333-8444-555555555555";
    std::fs::write(proj.join(format!("{outra}.jsonl")), "{}\n").unwrap();
    assert_eq!(b.sessoes.ultima_conversa(&b.cwd(), None).unwrap().unwrap().0, outra);
    let c = b.sessoes.continuar_ultima(&b.cwd(), None, Abrir::default()).unwrap();
    assert_eq!(c.resumed.as_deref(), Some(outra));
    b.vivas.lock().unwrap().insert(outra.into());
    assert!(b.sessoes.ultima_conversa(&b.cwd(), None).unwrap().is_none());
}

#[test]
fn bifurcar_a_bifurcada_ainda_sem_mensagens_copia_a_de_origem() {
    let b = banco(|c| c.nativo = false);
    let agente = |id: &str, sessao: &str| {
        b.agentes.lock().unwrap().insert(id.into(), AgenteRef { id: id.into(), principal: true, conta: "acc".into(), session_id: sessao.into(), cwd: Some(b.cwd()), pai: None });
    };
    agente("acc:1", SID);
    // nada gravado, e não saiu de outra: o `--resume` sairia com erro na hora
    assert_eq!(b.sessoes.bifurcar("acc:1", Abrir::default()).unwrap_err().status, 409);
    assert!(b.specs.lock().unwrap().is_empty());
    b.gravar(SID);
    let f = b.sessoes.bifurcar("acc:1", Abrir::default()).unwrap();
    // a bifurcada tem id próprio, mas o Claude Code só a grava na primeira mensagem
    agente(&f.agent_id, OUTRA);
    let g = b.sessoes.bifurcar(&f.agent_id, Abrir::default()).unwrap();
    assert_eq!(b.spec(1).args, ["--resume", SID, "--fork-session"]);
    assert_eq!(g.forked_from.as_deref(), Some(SID));
    // trocada de modo, continua com o contexto (e não vira uma conversa em branco)
    let c = b.sessoes.trocar_modo(&f.id, Abrir::default()).unwrap();
    assert!(b.spec(2).args.windows(3).any(|w| w == ["--resume", SID, "--fork-session"]), "{:?}", b.spec(2).args);
    assert_eq!((c.nativo, c.forked_from.as_deref()), (true, Some(SID)));
    // com mensagens, vale ela mesma
    b.gravar(OUTRA);
    agente(&g.agent_id, OUTRA);
    b.sessoes.bifurcar(&g.agent_id, Abrir::default()).unwrap();
    assert_eq!(b.spec(3).args, ["--resume", OUTRA, "--fork-session"]);
    let r = b.sessoes.trocar_modo(&g.id, Abrir::default()).unwrap();
    assert_eq!((r.resumed.as_deref(), r.forked_from), (Some(OUTRA), None));
}

#[test]
fn a_conversa_que_sai_de_outra_avisa_de_qual() {
    let avisos: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let a2 = avisos.clone();
    let b = banco(|c| {
        c.nativo = false;
        c.ao_derivar = Some(Arc::new(move |p, origem| a2.lock().unwrap().push((p.agent_id.clone(), origem.to_string()))));
    });
    let tomar = || std::mem::take(&mut *avisos.lock().unwrap());
    let agente = |id: &str, sessao: &str| {
        b.agentes.lock().unwrap().insert(id.into(), AgenteRef { id: id.into(), principal: true, conta: "acc".into(), session_id: sessao.into(), cwd: Some(b.cwd()), pai: None });
    };
    agente("acc:1", SID);
    // a nova não sai de nenhuma
    b.sessoes.criar(nova(&b)).unwrap();
    assert!(tomar().is_empty());
    // sem mensagens, continuar abre outra conversa no lugar dela
    let r = b.sessoes.retomar("acc:1", Abrir::default()).unwrap();
    assert_eq!(tomar(), [(r.agent_id, SID.to_string())]);
    b.gravar(SID);
    let f = b.sessoes.bifurcar("acc:1", Abrir::default()).unwrap();
    assert_eq!(tomar(), [(f.agent_id.clone(), SID.to_string())]);
    let n = b.sessoes.bifurcar("acc:1", Abrir { modo: Some(ModoSessao::Nativo), ..Default::default() }).unwrap();
    assert_eq!(tomar(), [(n.agent_id, SID.to_string())]);
    let h = b.sessoes.bifurcar_sessao(&b.cwd(), None, SID, Abrir::default()).unwrap();
    assert_eq!(tomar(), [(h.agent_id, SID.to_string())]);
    // da bifurcada ainda sem mensagens: o lugar é o dela, mesmo com o contexto vindo da primeira
    agente(&f.agent_id, OUTRA);
    let g = b.sessoes.bifurcar(&f.agent_id, Abrir::default()).unwrap();
    assert_eq!(tomar(), [(g.agent_id, OUTRA.to_string())]);
    // a mesma conversa retomada é ela mesma
    b.sessoes.retomar("acc:1", Abrir::default()).unwrap();
    assert!(tomar().is_empty());
}

#[test]
fn retomar_e_bifurcar_uma_conversa_do_historico_da_pasta() {
    // o histórico da pasta: uma conversa fechada qualquer, que não é de nenhum agente do escritório
    let b = banco(|c| c.nativo = false);
    let outra = "11111111-2222-4333-8444-555555555555";
    assert_eq!(b.sessoes.retomar_sessao(&b.cwd(), None, outra, Abrir::default()).unwrap_err().status, 404);
    assert_eq!(b.sessoes.retomar_sessao(&b.cwd(), None, "../x", Abrir::default()).unwrap_err().status, 400);
    let proj = b.conta_dir().join("projects").join(crate::ultima::pasta_do_projeto(&b.cwd()));
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{outra}.jsonl")), "{}\n").unwrap();
    let r = b.sessoes.retomar_sessao(&b.cwd(), Some("acc"), outra, Abrir::default()).unwrap();
    assert_eq!(b.spec(0).args, ["--resume", outra]);
    assert_eq!(r.resumed.as_deref(), Some(outra));
    assert_eq!(r.cwd, b.cwd());
    // já aberta aqui: a mesma, sem abrir outra
    assert_eq!(b.sessoes.retomar_sessao(&b.cwd(), None, outra, Abrir::default()).unwrap().id, r.id);
    assert_eq!(b.specs.lock().unwrap().len(), 1);
    // na conversa nativa, pedido pelo menu
    b.proc(0).sair(0);
    b.sessoes.retomar_sessao(&b.cwd(), None, outra, Abrir { modo: Some(ModoSessao::Nativo), ..Default::default() }).unwrap();
    assert!(b.spec(1).args.windows(2).any(|w| w == ["--resume", outra]));
    assert!(b.spec(1).args.iter().any(|a| a == "stream-json"));
    // bifurcar: uma cópia, a original fica
    let f = b.sessoes.bifurcar_sessao(&b.cwd(), None, outra, Abrir::default()).unwrap();
    assert_eq!(b.spec(2).args, ["--resume", outra, "--fork-session"]);
    assert_eq!(f.forked_from.as_deref(), Some(outra));
    // conta desconhecida
    assert_eq!(b.sessoes.bifurcar_sessao(&b.cwd(), Some("nao-existe"), outra, Abrir::default()).unwrap_err().status, 400);
}

#[test]
fn assumir_e_encerrar_recusam_o_que_nao_da_para_conferir() {
    let b = banco(|_| {});
    // sem registro de sessão: não encerra ninguém
    b.agentes.lock().unwrap().insert("acc:900000777".into(), AgenteRef { id: "acc:900000777".into(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    assert_eq!(b.sessoes.assumir("acc:900000777", Abrir::default()).unwrap_err().mensagem, "a sessão não está mais aberta");
    assert_eq!(b.sessoes.encerrar_agente("acc:900000777").unwrap_err().status, 409);
    // registro de outra sessão
    std::fs::create_dir_all(b.conta_dir().join("sessions")).unwrap();
    std::fs::write(b.conta_dir().join("sessions/900000777.json"), json!({"sessionId": "outra", "startedAt": 1}).to_string()).unwrap();
    assert_eq!(b.sessoes.assumir("acc:900000777", Abrir::default()).unwrap_err().mensagem, "o processo não é mais desta sessão");
    // a pasta não existe: recusa antes de encerrar lá
    b.agentes.lock().unwrap().get_mut("acc:900000777").unwrap().cwd = Some("/nao/existe".into());
    assert_eq!(b.sessoes.assumir("acc:900000777", Abrir::default()).unwrap_err().status, 400);
    assert!(b.specs.lock().unwrap().is_empty());
    // subagente não se assume
    b.agentes.lock().unwrap().insert("s:a".into(), AgenteRef { id: "s:a".into(), principal: false, conta: "acc".into(), session_id: SID.into(), cwd: None, pai: None });
    assert_eq!(b.sessoes.assumir("s:a", Abrir::default()).unwrap_err().status, 400);
}

#[test]
fn sessao_daqui_que_ja_acabou_nao_vira_sessao_de_fora() {
    // Ctrl+C duas vezes no Claude do terminal: o processo sai. Até o escritório ver, o agente ainda parece vivo; encerrar
    // não tem o que encerrar (nem vai atrás do registro da conta) e assumir não abre nada.
    let b = banco(|_| {});
    let info = b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    let p = b.proc(0);
    b.agente(&p);
    b.proc(0).sair(0);
    assert!(b.sessoes.listar()[0].exited_at.is_some());
    b.sessoes.encerrar_agente(&info.agent_id).unwrap();
    assert!(!p.morto.load(Ordering::SeqCst));
    let e = b.sessoes.assumir(&info.agent_id, Abrir::default()).unwrap_err();
    assert_eq!(e.status, 409);
    assert!(e.mensagem.contains("Continuar conversa"), "{}", e.mensagem);
    assert_eq!(b.specs.lock().unwrap().len(), 1);
    // continuar segue valendo: abre o Claude de novo aqui
    let r = b.sessoes.retomar(&info.agent_id, Abrir::default()).unwrap();
    assert_ne!(r.id, info.id);
    assert_eq!(b.specs.lock().unwrap().len(), 2);
}

#[test]
fn remote_control_so_com_o_nome_dado_pelo_usuario_e_o_projeto_no_nome_provisorio() {
    use crate::gerente::VAR_PREFIXO_REMOTO;
    let padrao = Arc::new(AtomicBool::new(false));
    let p2 = padrao.clone();
    let b = banco(move |c| {
        c.nativo = false;
        c.controle_remoto = Some(Arc::new(move || p2.load(Ordering::SeqCst)));
        // o app só dá nome ao agente renomeado nele; numa sessão nova, nenhum (o Claude Code dá o título)
        c.nome_remoto = Some(Arc::new(|_cwd: &str, agente: Option<&str>| agente.map(|a| format!("Ana ({a})"))));
        c.prefixo_remoto = Some(Arc::new(|_cwd: &str| Some("Loja do João".to_string())));
    });
    b.agentes.lock().unwrap().insert("acc:1".into(), AgenteRef { id: "acc:1".into(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    // desligado por padrão: nada muda (o começo do nome provisório vai no ambiente mesmo assim: o /remote-control
    // digitado no terminal também o usa)
    b.sessoes.criar(NovaSessao { prompt: Some("oi".into()), ..nova(&b) }).unwrap();
    assert_eq!(b.spec(0).args, ["--", "oi"]);
    assert_eq!(b.spec(0).env.get(VAR_PREFIXO_REMOTO).map(String::as_str), Some("Loja-do-Joao"));
    // ligado no pedido (o interruptor do Novo agente): sem nome, antes do pedido; o Claude Code dá o título pela mensagem
    b.sessoes.criar(NovaSessao { prompt: Some("-x".into()), controle_remoto: Some(true), ..nova(&b) }).unwrap();
    assert_eq!(b.spec(1).args, ["--remote-control", "--", "-x"]);
    // com nome de sessão (`-n`), o mesmo nome
    b.sessoes.criar(NovaSessao { nome: Some("Carrinho".into()), controle_remoto: Some(true), ..nova(&b) }).unwrap();
    assert_eq!(b.spec(2).args, ["--remote-control=Carrinho", "-n", "Carrinho"]);
    // ligado nas Configurações: retomar, bifurcar e continuar levam, com o nome do agente; o pedido pode desligar
    padrao.store(true, Ordering::SeqCst);
    b.gravar(SID);
    b.sessoes.bifurcar("acc:1", Abrir::default()).unwrap();
    assert_eq!(b.spec(3).args, ["--remote-control=Ana (acc:1)", "--resume", SID, "--fork-session"]);
    b.sessoes.retomar("acc:1", Abrir::default()).unwrap();
    assert_eq!(b.spec(4).args, ["--remote-control=Ana (acc:1)", "--resume", SID]);
    b.sessoes.criar(NovaSessao { controle_remoto: Some(false), ..nova(&b) }).unwrap();
    assert!(b.spec(5).args.is_empty());
    // a conversa nativa (`-p`, stream-json): sem o argumento, pelo pedido `remote_control` logo depois do initialize;
    // sessão nova, sem nome
    let n = b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), controle_remoto: Some(true), ..nova(&b) }).unwrap();
    assert!(!b.spec(6).args.iter().any(|a| a.starts_with("--remote-control")));
    assert_eq!(b.spec(6).env.get(VAR_PREFIXO_REMOTO).map(String::as_str), Some("Loja-do-Joao"));
    let msgs = b.proc(6).msgs();
    assert_eq!(msgs[0]["request"]["subtype"], "initialize");
    assert_eq!(msgs[1]["request"], json!({"subtype": "remote_control", "enabled": true}));
    assert!(b.sessoes.estado(&n.id).unwrap().remoto.is_some_and(|r| r.conectando));
    // renomeado no app com o Remote Control ligado: o nome vai ao Claude Code (rename_session, como o renameSession
    // do SDK); vazio não vai; outro agente não recebe
    assert_eq!(b.sessoes.renomear_remoto(&n.agent_id, " Arrumar
o carrinho "), 1);
    assert_eq!(b.proc(6).msgs()[2]["request"], json!({"subtype": "rename_session", "title": "Arrumar o carrinho", "source": "host"}));
    assert_eq!(b.sessoes.renomear_remoto(&n.agent_id, "  "), 0);
    assert_eq!(b.sessoes.renomear_remoto("acc:999", "Outro"), 0);
    assert_eq!(b.proc(6).msgs().len(), 3);
    // desligar pelo botão da conversa
    b.sessoes.controle_remoto(&n.id, false).unwrap();
    assert_eq!(b.proc(6).msgs()[3]["request"], json!({"subtype": "remote_control", "enabled": false}));
    assert!(b.sessoes.estado(&n.id).unwrap().remoto.is_none());
    // desligado, renomear no app não manda nada (o nome vai quando ligar de novo)
    assert_eq!(b.sessoes.renomear_remoto(&n.agent_id, "Carrinho"), 0);
    assert_eq!(b.proc(6).msgs().len(), 4);
    // desligado na sessão nova: nenhum pedido
    padrao.store(false, Ordering::SeqCst);
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), ..nova(&b) }).unwrap();
    assert!(!b.proc(7).msgs().iter().any(|m| m["request"]["subtype"] == "remote_control"));
}

#[test]
fn sugestoes_de_proximo_pedido_so_na_conversa_nativa_e_com_a_preferencia_ligada() {
    let ligado = Arc::new(AtomicBool::new(true));
    let l2 = ligado.clone();
    let b = banco(move |c| c.sugestoes = Some(Arc::new(move || l2.load(Ordering::SeqCst))));
    let tem = |k: usize| b.spec(k).args.iter().any(|a| a == "--prompt-suggestions");
    // ligado: a conversa nativa leva o argumento; o terminal (o Claude Code inteiro) não
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), ..nova(&b) }).unwrap();
    assert!(tem(0));
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert!(!tem(1));
    // desligado nas Configurações: as sessões abertas depois vão sem
    ligado.store(false, Ordering::SeqCst);
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), ..nova(&b) }).unwrap();
    assert!(!tem(2));
    // sem a função (os testes, outro uso do crate): desligado
    let sem = banco(|_| {});
    sem.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), ..nova(&sem) }).unwrap();
    assert!(!sem.spec(0).args.iter().any(|a| a == "--prompt-suggestions"));
}

#[test]
fn prefixo_do_remote_control_do_usuario_fica_e_o_do_projeto_sem_acentos() {
    use crate::gerente::{VAR_PREFIXO_REMOTO, prefixo_limpo};
    assert_eq!(prefixo_limpo("Escritório"), "Escritorio");
    assert_eq!(prefixo_limpo("  Loja / Ação #2  "), "Loja-Acao-2");
    assert_eq!(prefixo_limpo("日本"), "");
    assert_eq!(prefixo_limpo(&"a".repeat(50)), "a".repeat(40));
    // o que o usuário pôs no ambiente vale; prefixo vazio não entra
    let b = banco(|c| {
        c.nativo = false;
        c.env.as_mut().unwrap().insert(VAR_PREFIXO_REMOTO.into(), "meu".into());
        c.prefixo_remoto = Some(Arc::new(|_cwd: &str| Some("Loja".to_string())));
    });
    b.sessoes.criar(nova(&b)).unwrap();
    assert_eq!(b.spec(0).env.get(VAR_PREFIXO_REMOTO).map(String::as_str), Some("meu"));
    let b = banco(|c| {
        c.nativo = false;
        c.prefixo_remoto = Some(Arc::new(|_cwd: &str| Some("日本".to_string())));
    });
    b.sessoes.criar(nova(&b)).unwrap();
    assert_eq!(b.spec(0).env.get(VAR_PREFIXO_REMOTO), None);
}

#[test]
fn nome_do_remote_control_numa_linha_so() {
    use crate::gerente::arg_remoto;
    assert_eq!(arg_remoto(None), "--remote-control");
    assert_eq!(arg_remoto(Some("  \n ")), "--remote-control");
    assert_eq!(arg_remoto(Some(" Sala\tdo\nJoão ")), "--remote-control=Sala do João");
    assert_eq!(arg_remoto(Some("-n")), "--remote-control=-n");
    assert_eq!(arg_remoto(Some(&"a".repeat(80))), format!("--remote-control={}", "a".repeat(60)));
}

#[test]
fn shell_escolhido_nas_configuracoes_com_os_argumentos_dele() {
    let b = banco(|c| c.escolha_de_shell = Some(Arc::new(|| Some((executavel(), vec!["--login".to_string(), "-i".to_string()])))));
    b.sessoes.criar_shell(&b.cwd(), None, None, None).unwrap();
    assert_eq!((PathBuf::from(&b.spec(0).file), b.spec(0).args.clone()), (executavel(), vec!["--login".to_string(), "-i".to_string()]));
    // o escolhido sumiu (desinstalado): o automático
    let b = banco(|c| c.escolha_de_shell = Some(Arc::new(|| Some((PathBuf::from("/nao/existe/bash"), vec!["-i".to_string()])))));
    b.sessoes.criar_shell(&b.cwd(), None, None, None).unwrap();
    assert!(b.spec(0).args.is_empty());
    assert_ne!(b.spec(0).file, "/nao/existe/bash");
}

#[test]
fn shell_pedido_pela_setinha_do_mais_vale_so_para_aquele_terminal() {
    let b = banco(|c| c.escolha_de_shell = Some(Arc::new(|| Some((PathBuf::from("/nao/existe/bash"), vec!["-i".to_string()])))));
    b.sessoes.criar_shell_com(&b.cwd(), None, None, None, Some((executavel(), vec!["-x".to_string()]))).unwrap();
    assert_eq!((PathBuf::from(&b.spec(0).file), b.spec(0).args.clone()), (executavel(), vec!["-x".to_string()]));
    // o pedido que não existe mais: o das Configurações (aqui também sumido: o automático)
    let b = banco(|c| c.escolha_de_shell = Some(Arc::new(|| Some((executavel(), vec!["--login".to_string()])))));
    b.sessoes.criar_shell_com(&b.cwd(), None, None, None, Some((PathBuf::from("/nao/existe/zsh"), Vec::new()))).unwrap();
    assert_eq!(b.spec(0).args, vec!["--login".to_string()]);
}

#[test]
fn shell_novo_diz_com_que_programa_abriu_para_reabrir_igual() {
    // o das Configurações, com os argumentos
    let b = banco(|c| c.escolha_de_shell = Some(Arc::new(|| Some((executavel(), vec!["--login".to_string()])))));
    let (_, programa) = b.sessoes.criar_shell_dizendo(&b.cwd(), None, None, None, None).unwrap();
    assert_eq!(programa, (executavel(), vec!["--login".to_string()]));
    // o pedido (a setinha do "+") ganha
    let (_, programa) = b.sessoes.criar_shell_dizendo(&b.cwd(), None, None, None, Some((executavel(), vec!["-x".to_string()]))).unwrap();
    assert_eq!(programa, (executavel(), vec!["-x".to_string()]));
    // o automático: o mesmo programa que o guardião recebeu
    let b = banco(|_| {});
    let (_, (arq, args)) = b.sessoes.criar_shell_dizendo(&b.cwd(), None, None, None, None).unwrap();
    assert_eq!((arq.to_string_lossy().into_owned(), args), (b.spec(0).file.clone(), Vec::new()));
}

// ---------------------------------------------------------------- modo, Remote Control, modelo e esforço por conversa

const OUTRA: &str = "11111111-2222-4333-8444-555555555555";

fn agente_info(id: &str, sessao: &str, modo: Option<&str>, modelo: Option<&str>) -> nucleo::tipos::AgentInfo {
    let mut a: nucleo::tipos::AgentInfo = serde_json::from_value(json!({"id": id, "kind": "main", "roomId": "/sala", "name": "Ana", "status": "idle", "sessionId": sessao, "account": "acc"})).unwrap();
    a.permission_mode = modo.map(String::from);
    a.model = modelo.map(String::from);
    a
}

fn ajustes(modo: Option<&str>, remoto: Option<bool>, modelo: Option<&str>, esforco: Option<&str>) -> crate::AjustesDaConversa {
    crate::AjustesDaConversa { modo: modo.map(String::from), remoto, modelo: modelo.map(String::from), esforco: esforco.map(String::from), em: 0, pastas: None }
}

fn sem_data(a: Option<crate::AjustesDaConversa>) -> Option<crate::AjustesDaConversa> {
    a.map(|a| crate::AjustesDaConversa { em: 0, ..a })
}

/// O Claude Code responde ao último pedido deste tipo (`set_model`, `apply_flag_settings`): aceito ou com erro.
fn responder_ultimo(p: &Falso, subtipo: &str, erro: Option<&str>) {
    let id = p.msgs().iter().rev().find(|m| m["request"]["subtype"] == subtipo).unwrap()["request_id"].as_str().unwrap().to_string();
    match erro {
        None => p.out(json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": {}}})),
        Some(e) => p.out(json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": e}})),
    }
}

#[test]
fn modelo_e_esforco_iniciais_das_configuracoes_so_nas_conversas_novas() {
    let pref = Arc::new(Mutex::new((String::new(), String::new())));
    let (p1, p2) = (pref.clone(), pref.clone());
    let b = banco(move |c| {
        c.modelo_inicial = Some(Arc::new(move || p1.lock().unwrap().0.clone()));
        c.esforco_inicial = Some(Arc::new(move || p2.lock().unwrap().1.clone()));
    });
    // vazio: o padrão do Claude Code (nenhum argumento)
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert!(b.spec(0).args.is_empty());
    // no terminal e na conversa nativa
    *pref.lock().unwrap() = ("sonnet[1m]".into(), "xhigh".into());
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert_eq!(b.spec(1).args, ["--model", "sonnet[1m]", "--effort", "xhigh"]);
    b.sessoes.criar(nova(&b)).unwrap();
    let args = b.spec(2).args.clone();
    assert!(args.windows(2).any(|w| w == ["--model", "sonnet[1m]"]) && args.windows(2).any(|w| w == ["--effort", "xhigh"]), "{args:?}");
    // o que não presta não vai
    *pref.lock().unwrap() = ("x --y".into(), "ultra".into());
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert!(b.spec(3).args.is_empty());
    // retomar não usa a preferência
    *pref.lock().unwrap() = ("opus".into(), "max".into());
    b.agentes.lock().unwrap().insert("acc:1".into(), AgenteRef { id: "acc:1".into(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    let proj = b.conta_dir().join("projects").join("-x");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), "{}
").unwrap();
    b.sessoes.retomar("acc:1", Abrir { modo: Some(ModoSessao::Terminal), ..Default::default() }).unwrap();
    assert_eq!(b.spec(4).args, ["--resume", SID]);
}

#[test]
fn modo_inicial_das_configuracoes_so_nas_conversas_novas() {
    let modo = Arc::new(Mutex::new(String::new()));
    let m2 = modo.clone();
    let b = banco(move |c| c.modo_inicial = Some(Arc::new(move || m2.lock().unwrap().clone())));
    // vazio: o padrão do Claude Code (nenhum argumento)
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert!(b.spec(0).args.is_empty());
    // Auto: no terminal e na conversa nativa
    *modo.lock().unwrap() = "auto".into();
    b.sessoes.criar(NovaSessao { prompt: Some("oi".into()), modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert_eq!(b.spec(1).args, ["--permission-mode", "auto", "--", "oi"]);
    b.sessoes.criar(nova(&b)).unwrap();
    assert!(b.spec(2).args.windows(2).any(|w| w == ["--permission-mode", "auto"]));
    // o que não presta (ou o bypass) não vai
    *modo.lock().unwrap() = "bypassPermissions".into();
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert!(b.spec(3).args.is_empty());
    // retomar não usa a preferência: a conversa volta como estava (aqui, sem nada lembrado nem no transcript)
    *modo.lock().unwrap() = "plan".into();
    b.agentes.lock().unwrap().insert("acc:1".into(), AgenteRef { id: "acc:1".into(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    let proj = b.conta_dir().join("projects").join("-x");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), "{}\n").unwrap();
    b.sessoes.retomar("acc:1", Abrir { modo: Some(ModoSessao::Terminal), ..Default::default() }).unwrap();
    assert_eq!(b.spec(4).args, ["--resume", SID]);
}

#[test]
fn a_conversa_nativa_lembra_modo_remote_control_modelo_e_esforco_e_volta_com_eles() {
    let b = banco(|c| c.nome_remoto = Some(Arc::new(|_: &str, _: Option<&str>| Some("Loja".to_string()))));
    let a = b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    // antes do id da sessão e do modo de verdade, nada é lembrado
    assert!(b.sessoes.ajustes_da_conversa(SID).is_none());
    p.out(init());
    assert_eq!(sem_data(b.sessoes.ajustes_da_conversa(SID)), Some(ajustes(Some("default"), Some(false), None, None)));
    b.sessoes.mudar_modo(&a.id, "auto").unwrap();
    b.sessoes.mudar_modelo(&a.id, "sonnet").unwrap();
    b.sessoes.mudar_esforco(&a.id, "low").unwrap();
    // o modelo e o esforço só são lembrados quando o Claude Code aceita
    assert_eq!(sem_data(b.sessoes.ajustes_da_conversa(SID)), Some(ajustes(Some("auto"), Some(false), None, None)));
    responder_ultimo(&p, "set_model", None);
    responder_ultimo(&p, "apply_flag_settings", None);
    // recusado: a tela volta e nada muda na memória
    b.sessoes.mudar_modelo(&a.id, "opus").unwrap();
    b.sessoes.mudar_esforco(&a.id, "max").unwrap();
    responder_ultimo(&p, "set_model", Some("não"));
    responder_ultimo(&p, "apply_flag_settings", Some("não"));
    let e = b.sessoes.estado(&a.id).unwrap();
    assert_eq!((e.modelo.as_deref(), e.esforco.as_deref()), (Some("sonnet"), Some("low")));
    b.sessoes.controle_remoto(&a.id, true).unwrap();
    // conectando: ainda não
    assert_eq!(sem_data(b.sessoes.ajustes_da_conversa(SID)), Some(ajustes(Some("auto"), Some(false), Some("sonnet"), Some("low"))));
    let id_remoto = p.msgs().iter().rev().find(|m| m["request"]["subtype"] == "remote_control").unwrap()["request_id"].as_str().unwrap().to_string();
    p.out(json!({"type": "control_response", "response": {"subtype": "success", "request_id": id_remoto, "response": {"session_url": "https://claude.ai/code/session_teste", "bridge_epoch": 1}}}));
    assert_eq!(sem_data(b.sessoes.ajustes_da_conversa(SID)), Some(ajustes(Some("auto"), Some(true), Some("sonnet"), Some("low"))));
    // recusado pelo Claude Code: a tela e a memória voltam ao modo de antes
    b.sessoes.mudar_modo(&a.id, "plan").unwrap();
    let id_modo = p.msgs().iter().rev().find(|m| m["request"]["subtype"] == "set_permission_mode").unwrap()["request_id"].as_str().unwrap().to_string();
    assert_eq!(b.sessoes.estado(&a.id).unwrap().modo, "plan");
    p.out(json!({"type": "control_response", "response": {"subtype": "error", "request_id": id_modo, "error": "não"}}));
    assert_eq!(b.sessoes.estado(&a.id).unwrap().modo, "auto");
    assert_eq!(b.sessoes.ajustes_da_conversa(SID).unwrap().modo.as_deref(), Some("auto"));
    // o processo sair não é a conversa mudar
    p.sair(0);
    assert_eq!(sem_data(b.sessoes.ajustes_da_conversa(SID)), Some(ajustes(Some("auto"), Some(true), Some("sonnet"), Some("low"))));
    // continuar no terminal: com tudo de volta
    b.agentes.lock().unwrap().insert(a.agent_id.clone(), AgenteRef { id: a.agent_id.clone(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    let proj = b.conta_dir().join("projects").join("-x");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), "{}\n").unwrap();
    b.sessoes.retomar(&a.agent_id, Abrir { modo: Some(ModoSessao::Terminal), ..Default::default() }).unwrap();
    assert_eq!(b.spec(1).args, ["--remote-control=Loja", "--permission-mode", "auto", "--model", "sonnet", "--effort", "low", "--resume", SID]);
    // e na conversa nativa: os argumentos e o pedido do Remote Control logo depois do initialize
    b.sessoes.fechar(&b.sessoes.listar()[1].id).unwrap();
    assert!(esperar(2000, || b.sessoes.listar()[1].exited_at.is_some()));
    b.sessoes.retomar(&a.agent_id, Abrir { modo: Some(ModoSessao::Nativo), ..Default::default() }).unwrap();
    let args = b.spec(2).args;
    assert!(args.windows(8).any(|w| w == ["--resume", SID, "--permission-mode", "auto", "--model", "sonnet", "--effort", "low"]), "{args:?}");
    assert_eq!(b.proc(2).msgs()[1]["request"], json!({"subtype": "remote_control", "enabled": true, "name": "Loja"}));
}

#[test]
fn remote_control_desligado_na_conversa_ganha_da_preferencia_e_o_modelo_padrao_apaga() {
    let b = banco(|c| {
        c.nativo = false;
        c.controle_remoto = Some(Arc::new(|| true));
    });
    let a = b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), ..nova(&b) }).unwrap();
    let p = b.proc(0);
    p.out(init());
    b.sessoes.mudar_modelo(&a.id, "haiku").unwrap();
    responder_ultimo(&p, "set_model", None);
    assert_eq!(b.sessoes.ajustes_da_conversa(SID).unwrap().modelo.as_deref(), Some("haiku"));
    // o "default" do seletor (ou o /model default digitado) volta ao padrão do Claude Code
    b.sessoes.nativo_enviar(&a.id, "/model default", Vec::new()).unwrap();
    assert!(b.sessoes.ajustes_da_conversa(SID).unwrap().modelo.is_none());
    b.sessoes.nativo_enviar(&a.id, "/effort max", Vec::new()).unwrap();
    assert_eq!(b.sessoes.ajustes_da_conversa(SID).unwrap().esforco.as_deref(), Some("max"));
    b.sessoes.controle_remoto(&a.id, false).unwrap();
    assert_eq!(b.sessoes.ajustes_da_conversa(SID).unwrap().remoto, Some(false));
    // continuar a conversa: sem o Remote Control, mesmo ligado nas Configurações
    b.agentes.lock().unwrap().insert(a.agent_id.clone(), AgenteRef { id: a.agent_id.clone(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    let proj = b.conta_dir().join("projects").join("-x");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), "{}
").unwrap();
    b.proc(0).sair(0);
    b.sessoes.retomar(&a.agent_id, Abrir::default()).unwrap();
    assert_eq!(b.spec(1).args, ["--permission-mode", "default", "--effort", "max", "--resume", SID]);
    // uma conversa nova segue a preferência
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Terminal), ..nova(&b) }).unwrap();
    assert_eq!(b.spec(2).args, ["--remote-control"]);
}

#[test]
fn bifurcar_herda_da_conversa_de_origem() {
    let b = banco(|c| c.nativo = false);
    b.agentes.lock().unwrap().insert("acc:1".into(), AgenteRef { id: "acc:1".into(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    b.gravar(SID);
    // a origem lembrada (pela conversa nativa dela)
    let a = b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), ..nova(&b) }).unwrap();
    b.proc(0).out(init());
    b.sessoes.mudar_modo(&a.id, "acceptEdits").unwrap();
    b.sessoes.mudar_esforco(&a.id, "high").unwrap();
    responder_ultimo(&b.proc(0), "apply_flag_settings", None);
    // copiar no terminal: a cópia abre igual
    b.sessoes.bifurcar("acc:1", Abrir::default()).unwrap();
    assert_eq!(b.spec(1).args, ["--permission-mode", "acceptEdits", "--effort", "high", "--resume", SID, "--fork-session"]);
    // quando o id da cópia aparece no transcript, ela passa a ter os mesmos ajustes (e o que mudar depois)
    let copia = b.sessoes.listar()[1].clone();
    b.sessoes.anotar_terminais(&[agente_info(&copia.agent_id, OUTRA, Some("acceptEdits"), Some("claude-opus-5-5"))]);
    assert_eq!(sem_data(b.sessoes.ajustes_da_conversa(OUTRA)), Some(ajustes(Some("acceptEdits"), Some(false), None, Some("high"))));
    // a mesma leitura de novo não muda nada; o Shift+Tab e o /model no Claude Code mudam
    b.sessoes.anotar_terminais(&[agente_info(&copia.agent_id, OUTRA, Some("acceptEdits"), Some("claude-opus-5-5"))]);
    b.sessoes.anotar_terminais(&[agente_info(&copia.agent_id, OUTRA, Some("plan"), Some("claude-sonnet-5-5"))]);
    assert_eq!(sem_data(b.sessoes.ajustes_da_conversa(OUTRA)), Some(ajustes(Some("plan"), Some(false), Some("claude-sonnet-5-5"), Some("high"))));
    // a origem continua como estava
    assert_eq!(b.sessoes.ajustes_da_conversa(SID).unwrap().modo.as_deref(), Some("acceptEdits"));
    // na conversa nativa, a cópia herda também, e anota quando o id novo chega
    b.sessoes.bifurcar("acc:1", Abrir { modo: Some(ModoSessao::Nativo), ..Default::default() }).unwrap();
    assert!(b.spec(2).args.windows(4).any(|w| w == ["--permission-mode", "acceptEdits", "--effort", "high"]));
    let terceira = "22222222-3333-4444-8555-666666666666";
    b.proc(2).out(json!({"type": "system", "subtype": "init", "session_id": terceira, "model": "claude-opus-5-5", "permissionMode": "acceptEdits"}));
    assert_eq!(sem_data(b.sessoes.ajustes_da_conversa(terceira)), Some(ajustes(Some("acceptEdits"), Some(false), None, Some("high"))));
}

#[test]
fn sem_nada_lembrado_vale_o_modo_do_transcript() {
    // uma conversa aberta noutro terminal com `claude --permission-mode auto` (ou de antes desta versão)
    let b = banco(|c| c.nativo = false);
    let proj = b.conta_dir().join("projects").join(crate::ultima::pasta_do_projeto(&b.cwd()));
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), "{\"type\":\"permission-mode\",\"permissionMode\":\"auto\",\"sessionId\":\"x\"}\n{}\n").unwrap();
    b.sessoes.continuar_ultima(&b.cwd(), None, Abrir::default()).unwrap();
    assert_eq!(b.spec(0).args, ["--permission-mode", "auto", "--resume", SID]);
    // o que o app lembra ganha do transcript
    let t = b.sessoes.listar()[0].clone();
    b.sessoes.anotar_terminais(&[agente_info(&t.agent_id, SID, Some("auto"), None)]);
    b.sessoes.anotar_terminais(&[agente_info(&t.agent_id, SID, Some("default"), None)]);
    b.sessoes.fechar(&t.id).unwrap();
    assert!(esperar(2000, || b.sessoes.listar()[0].exited_at.is_some()));
    b.sessoes.continuar_ultima(&b.cwd(), None, Abrir::default()).unwrap();
    assert_eq!(b.spec(1).args, ["--permission-mode", "default", "--resume", SID]);
}

// ---------------------------------------------------------------- outras IAs

/// Os argumentos das outras IAs aparecem uma vez só, em qualquer ordem relativa ao resto.
fn tem_outras_ias(args: &[String], guia: &str) -> bool {
    args.iter().filter(|a| a.starts_with("--mcp-config=")).count() == 1
        && args.iter().any(|a| a == "--mcp-config=/dados/outras-ias/mcp.json")
        && args.iter().filter(|a| *a == "--append-system-prompt").count() == 1
        && args.windows(2).any(|w| w[0] == "--append-system-prompt" && w[1] == guia)
}

#[test]
fn outras_ias_em_toda_abertura_no_terminal_e_na_nativa() {
    let ligadas = Arc::new(AtomicBool::new(true));
    let l2 = ligadas.clone();
    let b = banco(move |c| {
        c.nativo = false;
        // o contexto das tarefas também usa o --append-system-prompt: o guia se junta a ele
        c.args_claude = Some(Arc::new(|_cwd: &str| vec!["--add-dir".into(), "/tarefas".into(), "--append-system-prompt".into(), "tarefas".into()]));
        c.outras_ias = Some(Arc::new(move |_cwd: &str| {
            if l2.load(Ordering::SeqCst) { vec!["--mcp-config=/dados/outras-ias/mcp.json".into(), "--append-system-prompt".into(), "guia".into()] } else { Vec::new() }
        }));
    });
    b.agentes.lock().unwrap().insert("acc:1".into(), AgenteRef { id: "acc:1".into(), principal: true, conta: "acc".into(), session_id: SID.into(), cwd: Some(b.cwd()), pai: None });
    let proj = b.conta_dir().join("projects").join(crate::ultima::pasta_do_projeto(&b.cwd()));
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), "{}\n").unwrap();

    // conversa nova no terminal: o pedido continua no fim, depois do `--`
    b.sessoes.criar(NovaSessao { prompt: Some("oi".into()), ..nova(&b) }).unwrap();
    assert_eq!(b.spec(0).args, ["--add-dir", "/tarefas", "--append-system-prompt", "tarefas\n\nguia", "--mcp-config=/dados/outras-ias/mcp.json", "--", "oi"]);
    // conversa nova na nativa (sem o contexto das tarefas): o guia sozinho
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), ..nova(&b) }).unwrap();
    assert!(tem_outras_ias(&b.spec(1).args, "guia"), "{:?}", b.spec(1).args);
    // continuar, retomar, bifurcar e retomar o agente, nos dois modos
    let mut n = 2;
    for modo in [ModoSessao::Terminal, ModoSessao::Nativo] {
        let guia = if modo == ModoSessao::Terminal { "tarefas\n\nguia" } else { "guia" };
        let abrir = || Abrir { modo: Some(modo), ..Default::default() };
        let c = b.sessoes.continuar_ultima(&b.cwd(), None, abrir()).unwrap();
        assert!(tem_outras_ias(&b.spec(n).args, guia), "{:?}", b.spec(n).args);
        assert!(b.spec(n).args.windows(2).any(|w| w == ["--resume", SID]));
        b.sessoes.fechar(&c.id).unwrap();
        assert!(esperar(2000, || b.sessoes.listar().iter().find(|p| p.id == c.id).unwrap().exited_at.is_some()));
        n += 1;
        let f = b.sessoes.bifurcar_sessao(&b.cwd(), None, SID, abrir()).unwrap();
        assert!(tem_outras_ias(&b.spec(n).args, guia), "{:?}", b.spec(n).args);
        assert!(b.spec(n).args.iter().any(|a| a == "--fork-session"));
        b.sessoes.fechar(&f.id).unwrap();
        n += 1;
        let r = b.sessoes.retomar("acc:1", abrir()).unwrap();
        assert!(tem_outras_ias(&b.spec(n).args, guia), "{:?}", b.spec(n).args);
        b.sessoes.fechar(&r.id).unwrap();
        assert!(esperar(2000, || b.sessoes.listar().iter().find(|p| p.id == r.id).unwrap().exited_at.is_some()));
        n += 1;
    }
    // trocar uma sessão aberta de modo (abrir no terminal / na conversa) também leva
    let t = b.sessoes.retomar_sessao(&b.cwd(), None, SID, Abrir { modo: Some(ModoSessao::Terminal), ..Default::default() }).unwrap();
    assert!(tem_outras_ias(&b.spec(n).args, "tarefas\n\nguia"));
    n += 1;
    b.sessoes.trocar_modo(&t.id, Abrir::default()).unwrap();
    assert!(b.spec(n).args.iter().any(|a| a == "stream-json"));
    assert!(tem_outras_ias(&b.spec(n).args, "guia"), "{:?}", b.spec(n).args);
    n += 1;

    // sem nenhuma IA ligada: exatamente como antes
    ligadas.store(false, Ordering::SeqCst);
    b.sessoes.criar(NovaSessao { prompt: Some("oi".into()), ..nova(&b) }).unwrap();
    assert_eq!(b.spec(n).args, ["--add-dir", "/tarefas", "--append-system-prompt", "tarefas", "--", "oi"]);
    b.sessoes.criar(NovaSessao { modo: Some(ModoSessao::Nativo), ..nova(&b) }).unwrap();
    assert!(!b.spec(n + 1).args.iter().any(|a| a.starts_with("--mcp-config") || a == "--append-system-prompt"));
}

#[test]
fn juntar_args_soma_o_append_system_prompt() {
    use crate::gerente::juntar_args;
    let mut a: Vec<String> = vec!["--add-dir".into(), "/t".into()];
    juntar_args(&mut a, vec!["--append-system-prompt".into(), "um".into(), "--mcp-config=/m.json".into()]);
    assert_eq!(a, ["--add-dir", "/t", "--append-system-prompt", "um", "--mcp-config=/m.json"]);
    juntar_args(&mut a, vec!["--append-system-prompt".into(), "dois".into()]);
    assert_eq!(a, ["--add-dir", "/t", "--append-system-prompt", "um\n\ndois", "--mcp-config=/m.json"]);
    juntar_args(&mut a, Vec::new());
    assert_eq!(a.len(), 5);
}

// ---------------------------------------------------------------- perguntas do app ao Claude Code (/mcp, /status…)

/// Pergunta noutra thread (o app nunca espera na janela) e devolve o pedido que chegou ao Claude Code.
fn perguntar(b: &Banco, id: &str, p: Pergunta) -> (thread::JoinHandle<Result<Value, crate::Erro>>, Value) {
    let antes = b.proc(0).msgs().len();
    let (s, id) = (b.sessoes.clone(), id.to_string());
    let h = thread::spawn(move || s.perguntar(&id, p));
    assert!(esperar(2_000, || b.proc(0).msgs().len() > antes));
    (h, b.proc(0).msgs().last().unwrap().clone())
}

#[test]
fn pergunta_ao_claude_code_volta_so_para_quem_perguntou() {
    let b = banco(|_| {});
    let info = b.sessoes.criar(nova(&b)).unwrap();
    let p = b.proc(0);
    p.out(init());
    let (h, m) = perguntar(&b, &info.id, Pergunta::McpLigar { servidor: "docs".into(), ligado: false });
    assert_eq!(m["request"], json!({"subtype": "mcp_toggle", "serverName": "docs", "enabled": false}));
    let (h2, m2) = perguntar(&b, &info.id, Pergunta::Mcp);
    assert_ne!(m["request_id"], m2["request_id"]);
    // as respostas fora de ordem: cada uma vai para a sua pergunta
    p.out(json!({"type": "control_response", "response": {"subtype": "success", "request_id": m2["request_id"], "response": {"mcpServers": []}}}));
    p.out(json!({"type": "control_response", "response": {"subtype": "error", "request_id": m["request_id"], "error": "Server not found: docs"}}));
    assert_eq!(h2.join().unwrap().unwrap(), json!({"mcpServers": []}));
    assert_eq!(h.join().unwrap().unwrap_err().mensagem, "Server not found: docs");
    // o erro é de quem perguntou: a conversa não mostra
    assert_eq!(b.sessoes.estado(&info.id).unwrap().erro, None);
    // uma resposta que ninguém espera não faz nada
    p.out(json!({"type": "control_response", "response": {"subtype": "error", "request_id": "escritorio-pergunta-velha", "error": "x"}}));
    assert_eq!(b.sessoes.estado(&info.id).unwrap().erro, None);
}

#[test]
fn pergunta_com_a_sessao_encerrando_nao_fica_esperando() {
    let b = banco(|_| {});
    let info = b.sessoes.criar(nova(&b)).unwrap();
    b.proc(0).out(init());
    let (h, _) = perguntar(&b, &info.id, Pergunta::Situacao);
    b.proc(0).sair(0);
    assert_eq!(h.join().unwrap().unwrap_err().status, 409);
    assert!(b.sessoes.perguntar(&info.id, Pergunta::Situacao).is_err());
}

#[test]
fn resposta_de_pergunta_nao_entra_no_diario() {
    let mut d = Diario::novo();
    d.saida(&init().to_string());
    let antes = d.linhas();
    d.saida(&json!({"type": "control_response", "response": {"subtype": "success", "request_id": "escritorio-pergunta-1", "response": {"mcpServers": [{"name": "x", "config": {"headers": {"Authorization": "segredo"}}}]}}}).to_string());
    assert_eq!(d.linhas(), antes);
}

/// O Claude Code atualizado depois que a sessão abriu: a data do executável é de depois da abertura (com 2 s de folga);
/// sem o arquivo, nada a dizer.
#[test]
fn o_claude_mudou_depois_da_sessao_pela_data_do_executavel() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("claude.exe");
    std::fs::write(&bin, b"x").unwrap();
    let agora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    assert!(crate::gerente::claude_mudou(&bin, agora - 60_000), "atualizado um minuto depois da sessão");
    assert!(!crate::gerente::claude_mudou(&bin, agora), "a sessão abriu junto (dentro da folga)");
    assert!(!crate::gerente::claude_mudou(&bin, agora + 60_000), "a sessão abriu depois");
    assert!(!crate::gerente::claude_mudou(&tmp.path().join("nao-existe.exe"), 0));
    let s = Sessoes::novo(Config::novo(bin.clone(), Vec::new()));
    assert!(s.claude_mudou_depois(agora - 60_000));
}
