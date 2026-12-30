//! Integração: registro + transcript + subagentes numa pasta de conta temporária (port de
//! `server/sources/watcher.test.ts`).

use super::*;
use crate::contas::Contas;
use crate::modelo::office::OfficeDeps;
use crate::testes::l::{self, Via};
use crate::testes::{LineOpts, PastaTemp, at};
use crate::tipos::{ActivityKind, AgentInfo, AgentKind, FeedItem, Notice, NoticeLevel};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::sync::Mutex;

const CWD: &str = "/projetos/loja";

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn write_lines(path: &Path, lines: &[String]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
}

fn append_lines(path: &Path, lines: &[String]) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(lines.iter().map(|l| format!("{l}\n")).collect::<String>().as_bytes()).unwrap();
}

/// `utimesSync(path, t, t)` com t em ms.
fn set_mtime(path: &Path, ms: Ms) {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms as u64);
    fs::File::options().write(true).open(path).unwrap().set_times(fs::FileTimes::new().set_accessed(t).set_modified(t)).unwrap();
}

struct Ctx {
    _tmp: PastaTemp,
    dir: PathBuf,
    office: Office,
    watcher: ClaudeWatcher,
    contas: Contas,
    clock: Ms,
    alive: Arc<Mutex<HashSet<i64>>>,
    notices: Vec<Notice>,
}

impl Ctx {
    fn new(tail_bytes: Option<u64>) -> Self {
        let tmp = PastaTemp::nova();
        let home = tmp.dir.to_string_lossy().into_owned();
        let dir = tmp.dir.join(".claude");
        fs::create_dir_all(dir.join("sessions")).unwrap();
        fs::create_dir_all(dir.join("projects")).unwrap();
        let clock = js::agora_ms();
        let contas = Contas::new(vec![dir.to_string_lossy().into_owned()], home, Default::default());
        let mut office = Office::new(OfficeDeps::simples(clock));
        office.set_contas(contas.list());
        let alive: Arc<Mutex<HashSet<i64>>> = Arc::default();
        let a = alive.clone();
        let watcher = ClaudeWatcher::new(WatcherOptions {
            in_docker: false,
            tail_bytes: tail_bytes.unwrap_or(1024 * 1024),
            is_alive: Some(Arc::new(move |pid| a.lock().unwrap().contains(&pid))),
        });
        Self { _tmp: tmp, dir, office, watcher, contas, clock, alive, notices: Vec::new() }
    }

    fn now(&self) -> Ms {
        self.clock
    }

    fn advance(&mut self, ms: Ms) {
        self.clock += ms;
    }

    fn open_session(&mut self, pid: i64, sid: &str, extra: Value) {
        self.alive.lock().unwrap().insert(pid);
        let mut j = json!({ "pid": pid, "sessionId": sid, "cwd": CWD, "startedAt": self.clock - 60_000, "kind": "interactive", "status": "busy" });
        for (k, v) in extra.as_object().unwrap() {
            j[k] = v.clone();
        }
        fs::write(self.dir.join("sessions").join(format!("{pid}.json")), j.to_string()).unwrap();
    }

    fn close_session(&mut self, pid: i64) {
        self.alive.lock().unwrap().remove(&pid);
        fs::remove_file(self.dir.join("sessions").join(format!("{pid}.json"))).unwrap();
    }

    fn transcript(&self, sid: &str) -> PathBuf {
        self.dir.join("projects").join(encode_cwd(CWD)).join(format!("{sid}.jsonl"))
    }

    fn sub_file(&self, sid: &str, agent: &str, meta: Value, lines: &[String], run: Option<&str>) -> PathBuf {
        let mut base = self.dir.join("projects").join(encode_cwd(CWD)).join(sid).join("subagents");
        if let Some(r) = run {
            base = base.join("workflows").join(r);
        }
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join(format!("agent-{agent}.meta.json")), meta.to_string()).unwrap();
        let path = base.join(format!("agent-{agent}.jsonl"));
        write_lines(&path, lines);
        path
    }

    fn boot(&mut self) {
        self.watcher.boot(&mut self.office, &self.contas, self.clock);
        let r = self.office.commit();
        self.notices.extend(r.notices);
    }

    fn poll(&mut self) {
        self.watcher.poll(&mut self.office, &self.contas, self.clock);
        self.office.tick();
        let r = self.office.commit();
        self.notices.extend(r.notices);
    }

    /// O `await watcher.idle()` do TS: lê o começo dos transcripts longos.
    fn idle(&mut self) {
        self.watcher.idle(&mut self.office);
    }

    fn agents(&mut self) -> Vec<AgentInfo> {
        self.office.commit();
        self.office.snapshot().agents.clone()
    }

    fn agent(&mut self, id: &str) -> Option<AgentInfo> {
        self.agents().into_iter().find(|a| a.id == id)
    }

    fn feed(&self, n: usize) -> Vec<FeedItem> {
        self.office.recent_feed(n)
    }

    fn boot_with_session(&mut self, pid: i64, sid: &str) -> String {
        let now = self.now();
        write_lines(
            &self.transcript(sid),
            &[
                l::raw("ai-title", json!({ "aiTitle": "Carrinho de compras" })),
                l::prompt("Arruma o total do carrinho", at(now - 5000)),
                l::assistant(vec![l::tool("r1", "Read", json!({ "file_path": format!("{CWD}/src/Cart.tsx") }))], at(now - 4000)),
            ],
        );
        self.open_session(pid, sid, json!({}));
        self.boot();
        format!(".claude:{pid}")
    }
}

fn o() -> LineOpts {
    LineOpts::default()
}

fn ag(agent: &'static str) -> LineOpts {
    LineOpts { agent_id: Some(agent), ..o() }
}

fn texto(a: &AgentInfo) -> String {
    a.activity.as_ref().map(|x| x.text.clone()).unwrap_or_default()
}

// ---------------------------------------------------------------- ClaudeWatcher

#[test]
fn boot_sessao_aberta_vira_agente_principal_com_sala_titulo_e_atividade_sem_avisos() {
    let mut c = Ctx::new(None);
    let id = c.boot_with_session(100, "sess-a");
    c.office.commit();
    let snap = c.office.snapshot().clone();
    assert_eq!(snap.rooms.len(), 1);
    assert_eq!((snap.rooms[0].id.as_str(), snap.rooms[0].name.as_str(), snap.rooms[0].slot), (CWD, "loja", 0));
    let a = c.agent(&id).unwrap();
    assert_eq!(
        (a.kind, a.status, a.title.as_deref(), a.role.as_str(), a.account.as_str(), a.room_id.as_str()),
        (AgentKind::Main, AgentStatus::Working, Some("Carrinho de compras"), "Agente principal", ".claude", CWD)
    );
    assert_eq!(texto(&a), "Lendo Cart.tsx");
    assert_eq!((snap.accounts[0].id.as_str(), snap.accounts[0].short.as_str(), snap.accounts[0].sessions), (".claude", "A", 1));
    assert!(c.notices.is_empty());
    assert_eq!(c.feed(10).iter().map(|f| f.activity.kind).collect::<Vec<_>>(), [ActivityKind::Prompt, ActivityKind::Read]);
}

#[test]
fn acompanha_appends_do_transcript_e_o_status_do_registro() {
    let mut c = Ctx::new(None);
    let id = c.boot_with_session(100, "sess-a");
    append_lines(&c.transcript("sess-a"), &[l::assistant(vec![l::tool("e1", "Edit", json!({ "file_path": format!("{CWD}/src/Cart.tsx") }))], o())]);
    c.poll();
    assert_eq!(texto(&c.agent(&id).unwrap()), "Editando Cart.tsx");
    c.open_session(100, "sess-a", json!({ "status": "waiting", "waitingFor": "permission" }));
    c.poll();
    let a = c.agent(&id).unwrap();
    assert_eq!((a.status, a.waiting_for.as_deref()), (AgentStatus::Waiting, Some("aprovar uma permissão")));
    let ultimo = c.notices.last().unwrap().text.clone();
    assert!(ultimo.starts_with("✋ ") && ultimo.ends_with(" precisa de você em loja: aprovar uma permissão"), "{ultimo}");
    c.open_session(100, "sess-a", json!({ "status": "busy" }));
    c.poll();
    c.open_session(100, "sess-a", json!({ "status": "idle" }));
    c.poll();
    let a = c.agent(&id).unwrap();
    assert_eq!(a.status, AgentStatus::Idle);
    assert_eq!(a.activity.as_ref().map(|x| x.kind), Some(ActivityKind::Done));
    let n = c.notices.last().unwrap();
    assert_eq!((n.level, n.text.clone()), (NoticeLevel::Success, format!("✅ {} concluiu em loja", a.name)));
}

#[test]
fn publica_os_prompts_antes_e_depois_de_um_todowrite_malformado_no_mesmo_lote() {
    let mut c = Ctx::new(None);
    let id = c.boot_with_session(100, "sess-a");
    append_lines(
        &c.transcript("sess-a"),
        &[l::prompt("Prompt anterior", o()), l::assistant(vec![l::tool("todo-malformado", "TodoWrite", json!({ "todos": [null] }))], o()), l::prompt("Prompt posterior", o())],
    );
    c.poll();
    let prompts: Vec<String> = c.feed(10).iter().filter(|f| f.activity.kind == ActivityKind::Prompt).filter_map(|f| f.activity.detail.clone()).collect();
    assert_eq!(prompts, ["Arruma o total do carrinho", "Prompt anterior", "Prompt posterior"]);
    assert_eq!(c.agent(&id).unwrap().activity.and_then(|a| a.detail).as_deref(), Some("Prompt posterior"));
    c.poll();
    assert_eq!(c.feed(10).iter().filter(|f| f.activity.detail.as_deref() == Some("Prompt posterior")).count(), 1);
}

fn sub_malformado(append: bool) {
    let mut c = Ctx::new(None);
    c.boot_with_session(100, "sess-a");
    let path = c.sub_file("sess-a", "malformado", json!({ "agentType": "Explore", "description": "Revisar tarefas" }), &[l::prompt("Início", ag("malformado"))], None);
    if append {
        c.poll();
    }
    append_lines(
        &path,
        &[
            l::prompt("Prompt anterior", ag("malformado")),
            l::assistant(vec![l::tool("todo-malformado", "TodoWrite", json!({ "todos": [null] }))], ag("malformado")),
            l::prompt("Prompt posterior", ag("malformado")),
        ],
    );
    c.poll();
    assert_eq!(c.agent("sess-a:malformado").and_then(|a| a.activity).and_then(|a| a.detail).as_deref(), Some("Prompt posterior"));
    let prompts: Vec<String> =
        c.feed(10).iter().filter(|f| f.activity.kind == ActivityKind::Prompt && f.agent_id == "sess-a:malformado").filter_map(|f| f.activity.detail.clone()).collect();
    assert_eq!(prompts, ["Início", "Prompt anterior", "Prompt posterior"]);
}

#[test]
fn preserva_as_linhas_validas_do_subagente_com_todowrite_malformado_abertura() {
    sub_malformado(false);
}

#[test]
fn preserva_as_linhas_validas_do_subagente_com_todowrite_malformado_append() {
    sub_malformado(true);
}

/// O TS confere também o aviso da exceção que o detector do GitHub lança nessa linha; aqui não há detector (nem
/// exceção): fica só a parte de publicar as demais linhas do lote.
fn publica_as_demais_linhas(modo: &str) {
    let mut c = Ctx::new(None);
    let main_id = c.boot_with_session(100, "sess-a");
    let agent_id = leak(format!("erro-{modo}"));
    let id = if modo == "principal" { main_id } else { format!("sess-a:{agent_id}") };
    let path = if modo == "principal" {
        c.transcript("sess-a")
    } else {
        c.sub_file("sess-a", agent_id, json!({ "agentType": "Explore", "description": "Revisar CI" }), &[l::prompt("Início", ag(agent_id))], None)
    };
    if modo == "append" {
        c.poll();
    }
    append_lines(
        &path,
        &[
            l::prompt("Prompt anterior", o()),
            l::assistant(vec![l::tool("checks-malformado", "Bash", json!({ "command": "gh pr checks --json name,bucket" }))], o()),
            l::result("checks-malformado", "[{\"bucket\":{\"toString\":null}}]", o()),
            l::assistant(vec![l::tool("checks-outro", "Bash", json!({ "command": "gh pr checks --json name,bucket" }))], o()),
            l::result("checks-outro", "[{\"bucket\":{\"toString\":null}}]", o()),
            l::prompt("Prompt posterior", o()),
        ],
    );
    c.poll();
    let prompts: Vec<String> = c.feed(10).iter().filter(|f| f.agent_id == id && f.activity.kind == ActivityKind::Prompt).filter_map(|f| f.activity.detail.clone()).collect();
    assert_eq!(prompts[prompts.len() - 2..], ["Prompt anterior".to_string(), "Prompt posterior".to_string()]);
    assert_eq!(c.agent(&id).unwrap().activity.and_then(|a| a.detail).as_deref(), Some("Prompt posterior"));
}

#[test]
fn publica_as_demais_linhas_do_lote_principal() {
    publica_as_demais_linhas("principal");
}

#[test]
fn publica_as_demais_linhas_do_lote_abertura() {
    publica_as_demais_linhas("abertura");
}

#[test]
fn publica_as_demais_linhas_do_lote_append() {
    publica_as_demais_linhas("append");
}

#[test]
fn subagente_em_primeiro_plano_entra_trabalha_e_entrega_ao_concluir() {
    let mut c = Ctx::new(None);
    let main_id = c.boot_with_session(100, "sess-a");
    append_lines(&c.transcript("sess-a"), &[l::assistant(vec![l::tool("toolu_f", "Agent", json!({ "description": "Mapear arquivos", "subagent_type": "Explore", "prompt": "x" }))], o())]);
    c.sub_file(
        "sess-a",
        "f1",
        json!({ "agentType": "Explore", "description": "Mapear arquivos", "toolUseId": "toolu_f", "spawnDepth": 1, "requestShape": "foreground" }),
        &[l::prompt("Mapeie os arquivos do carrinho", ag("f1")), l::assistant(vec![l::tool("g1", "Grep", json!({ "pattern": "useCart" }))], ag("f1"))],
        None,
    );
    c.poll();
    let sub = c.agent("sess-a:f1").unwrap();
    let main = c.agent(&main_id).unwrap();
    assert_eq!(
        (sub.kind, sub.parent_id.as_deref(), sub.role.as_str(), sub.title.as_deref(), sub.status, sub.account.as_str(), sub.room_id.as_str()),
        (AgentKind::Sub, Some(main_id.as_str()), "Explore", Some("Mapear arquivos"), AgentStatus::Working, ".claude", CWD)
    );
    assert!(!sub.background);
    assert_ne!(sub.personagem, main.personagem);
    assert_eq!(texto(&sub), "Buscando “useCart”");
    assert_eq!(main.stats.subagents, 1);
    append_lines(&c.transcript("sess-a"), &[l::result("toolu_f", "achei", LineOpts { tool_use_result: Some(json!({ "status": "completed", "agentId": "f1" })), ..o() })]);
    c.poll();
    assert_eq!(c.agent("sess-a:f1").unwrap().status, AgentStatus::Done);
    assert_eq!(c.notices.last().unwrap().text, format!("📦 {} entregou “Mapear arquivos” para {}", sub.name, main.name));
    c.advance(26_000);
    c.poll();
    assert!(c.agent("sess-a:f1").is_none());
}

#[test]
fn subagente_em_segundo_plano_o_lancamento_nao_conclui_a_notificacao_sim() {
    let mut c = Ctx::new(None);
    c.boot_with_session(100, "sess-a");
    append_lines(
        &c.transcript("sess-a"),
        &[
            l::assistant(vec![l::tool("toolu_b", "Agent", json!({ "description": "Pesquisar API", "subagent_type": "general-purpose", "run_in_background": true }))], o()),
            l::result("toolu_b", "lançado", LineOpts { tool_use_result: Some(json!({ "isAsync": true, "status": "async_launched", "agentId": "b1" })), ..o() }),
        ],
    );
    c.sub_file(
        "sess-a",
        "b1",
        json!({ "agentType": "general-purpose", "description": "Pesquisar API", "toolUseId": "toolu_b", "requestShape": "background" }),
        &[l::prompt("Pesquise a API", ag("b1")), l::assistant(vec![l::tool("w1", "WebSearch", json!({ "query": "api pix" }))], ag("b1"))],
        None,
    );
    c.poll();
    c.advance(2_000);
    c.poll();
    let b = c.agent("sess-a:b1").unwrap();
    assert_eq!((b.status, b.background), (AgentStatus::Working, true));
    append_lines(&c.transcript("sess-a"), &[l::notification("toolu_b", "completed", "Achei a documentação", o())]);
    c.poll();
    assert_eq!(c.agent("sess-a:b1").unwrap().status, AgentStatus::Done);
}

#[test]
fn fork_em_segundo_plano_entra_e_trabalha_e_a_notificacao_conclui() {
    let mut c = Ctx::new(None);
    let main_id = c.boot_with_session(100, "sess-a");
    append_lines(
        &c.transcript("sess-a"),
        &[
            l::assistant(vec![l::tool("toolu_fk", "Agent", json!({ "description": "Arte nova", "subagent_type": "fork", "run_in_background": true }))], o()),
            l::result("toolu_fk", "lançado", LineOpts { tool_use_result: Some(json!({ "isAsync": true, "status": "async_launched", "agentId": "fk1" })), ..o() }),
        ],
    );
    let mut lines = l::fork_start("fk1", "toolu_fk", "Desenhe as poses", ag("fk1"));
    lines.push(l::assistant(vec![l::tool("r1", "Read", json!({ "file_path": format!("{CWD}/src/art.ts") }))], ag("fk1")));
    c.sub_file(
        "sess-a",
        "fk1",
        json!({ "agentType": "fork", "isFork": true, "description": "Arte nova", "toolUseId": "toolu_fk", "spawnDepth": 1, "requestShape": "background" }),
        &lines,
        None,
    );
    c.poll();
    c.advance(2_000);
    c.poll();
    let f = c.agent("sess-a:fk1").unwrap();
    assert_eq!(
        (f.kind, f.parent_id.as_deref(), f.role.as_str(), f.title.as_deref(), f.status, f.background),
        (AgentKind::Sub, Some(main_id.as_str()), "fork", Some("Arte nova"), AgentStatus::Working, true)
    );
    assert_eq!(texto(&f), "Lendo art.ts");
    assert_eq!(c.agent(&main_id).unwrap().stats.subagents, 1);
    append_lines(&c.transcript("sess-a"), &[l::notification("toolu_fk", "completed", "Poses prontas", o())]);
    c.poll();
    assert_eq!(c.agent("sess-a:fk1").unwrap().status, AgentStatus::Done);
}

#[test]
fn fork_com_transcript_grande_lido_pelo_fim_o_comeco_herdado_tambem_nao_o_conclui() {
    let mut c = Ctx::new(Some(600));
    c.boot_with_session(100, "sess-a");
    append_lines(
        &c.transcript("sess-a"),
        &[
            l::assistant(vec![l::tool("toolu_fg", "Agent", json!({ "description": "Arte grande", "subagent_type": "fork", "run_in_background": true }))], o()),
            l::result("toolu_fg", "lançado", LineOpts { tool_use_result: Some(json!({ "isAsync": true, "status": "async_launched", "agentId": "fk2" })), ..o() }),
        ],
    );
    let mut lines = l::fork_start("fk2", "toolu_fg", "Desenhe tudo", ag("fk2"));
    for i in 0..12 {
        lines.push(l::assistant(vec![l::tool(&format!("g{i}"), "Grep", json!({ "pattern": format!("padrao{i}") }))], ag("fk2")));
    }
    c.sub_file("sess-a", "fk2", json!({ "agentType": "fork", "description": "Arte grande", "toolUseId": "toolu_fg", "requestShape": "background" }), &lines, None);
    c.poll();
    c.advance(2_000);
    c.poll();
    assert_eq!(c.agent("sess-a:fk2").unwrap().status, AgentStatus::Working);
}

#[test]
fn fork_do_btw_fica_na_lista_volta_ao_receber_outra_mensagem_e_sai_com_a_conversa() {
    let mut c = Ctx::new(None);
    let main_id = c.boot_with_session(100, "sess-a");
    let aviso = |c: &Ctx, agent_id: &str| {
        json!({
            "type": "user",
            "uuid": format!("aviso-{}-{}", c.now(), js::proximo()),
            "timestamp": js::ms_para_iso(c.now()),
            "sessionId": "sess-a",
            "isSidechain": false,
            "origin": { "kind": "task-notification" },
            "message": { "role": "user", "content": format!("<task-notification>\n<task-id>{agent_id}</task-id>\n<status>completed</status>\n<summary>Agent \"Outra tarefa\" finished</summary>\n</task-notification>") },
        })
        .to_string()
    };
    let arquivo = c.sub_file(
        "sess-a",
        "bt1",
        json!({ "agentType": "fork", "isFork": true, "description": "Outra tarefa", "spawnDepth": 1, "requestShape": "background" }),
        &[l::prompt("Faça outra coisa", ag("bt1")), l::assistant(vec![l::text("Feito.")], LineOpts { stop: Some("end_turn"), ..ag("bt1") })],
        None,
    );
    c.poll();
    let b = c.agent("sess-a:bt1").unwrap();
    assert_eq!((b.kind, b.parent_id.as_deref(), b.fork, b.status), (AgentKind::Sub, Some(main_id.as_str()), true, AgentStatus::Working));
    append_lines(&c.transcript("sess-a"), &[aviso(&c, "bt1")]);
    c.poll();
    c.poll();
    assert_eq!(c.agent("sess-a:bt1").unwrap().status, AgentStatus::Done);
    // bem depois do tempo em que um subagente concluído sai do escritório
    c.advance(120_000);
    c.poll();
    let b = c.agent("sess-a:bt1").unwrap();
    assert_eq!((b.status, b.fork), (AgentStatus::Done, true));
    // outra mensagem para o fork
    append_lines(&arquivo, &[l::prompt("E agora isto", ag("bt1")), l::assistant(vec![l::tool("r9", "Read", json!({ "file_path": format!("{CWD}/src/b.ts") }))], ag("bt1"))]);
    c.poll();
    c.poll();
    assert_eq!(c.agent("sess-a:bt1").unwrap().status, AgentStatus::Working);
    c.advance(10_000);
    c.poll();
    assert_eq!(c.agent("sess-a:bt1").unwrap().status, AgentStatus::Working);
    append_lines(&arquivo, &[l::result("r9", "ok", ag("bt1")), l::assistant(vec![l::text("Pronto.")], LineOpts { stop: Some("end_turn"), ..ag("bt1") })]);
    append_lines(&c.transcript("sess-a"), &[aviso(&c, "bt1")]);
    c.poll();
    c.poll();
    assert_eq!(c.agent("sess-a:bt1").unwrap().status, AgentStatus::Done);
    // a conversa principal encerra: o fork sai junto
    c.close_session(100);
    c.poll();
    c.advance(2_000);
    c.poll();
    c.advance(21_000);
    c.poll();
    assert!(c.agent("sess-a:bt1").is_none());
}

#[test]
fn app_reiniciado_depois_de_um_btw_o_fork_de_agora_entra_parado_o_de_antes_do_processo_nao() {
    let mut c = Ctx::new(None);
    let now = c.now();
    write_lines(&c.transcript("sess-a"), &[l::prompt("Arruma o total do carrinho", at(now - 5000))]);
    let fim = |a: &'static str| LineOpts { stop: Some("end_turn"), ..ag(a) };
    let velho = c.sub_file("sess-a", "old1", json!({ "agentType": "fork", "isFork": true, "description": "De ontem" }), &[l::prompt("x", ag("old1")), l::assistant(vec![l::text("y")], fim("old1"))], None);
    let novo = c.sub_file("sess-a", "new1", json!({ "agentType": "fork", "isFork": true, "description": "De agora" }), &[l::prompt("x", ag("new1")), l::assistant(vec![l::text("y")], fim("new1"))], None);
    set_mtime(&novo, now - 30_000);
    set_mtime(&velho, now - 86_400_000);
    set_mtime(&velho.with_file_name("agent-old1.meta.json"), now - 86_400_000);
    c.advance(100_000);
    let inicio = c.now() - 200_000;
    c.open_session(100, "sess-a", json!({ "startedAt": inicio }));
    c.boot();
    c.poll();
    let n = c.agent("sess-a:new1").unwrap();
    assert_eq!((n.fork, n.status), (true, AgentStatus::Done));
    assert!(c.agent("sess-a:old1").is_none());
}

#[test]
fn subagente_conclui_por_end_turn_mais_5_s_de_silencio() {
    let mut c = Ctx::new(None);
    c.boot_with_session(100, "sess-a");
    c.sub_file(
        "sess-a",
        "e1",
        json!({ "agentType": "Plan", "description": "Planejar", "toolUseId": "toolu_x" }),
        &[l::prompt("Planeje", ag("e1")), l::assistant(vec![l::text("Plano pronto.")], LineOpts { stop: Some("end_turn"), ..ag("e1") })],
        None,
    );
    c.poll();
    assert_eq!(c.agent("sess-a:e1").unwrap().status, AgentStatus::Working);
    c.advance(6_000);
    c.poll();
    assert_eq!(c.agent("sess-a:e1").unwrap().status, AgentStatus::Done);
}

#[test]
fn agentes_de_workflow_entram_pela_pasta_workflows_e_saem_com_a_notificacao() {
    let mut c = Ctx::new(None);
    c.boot_with_session(100, "sess-a");
    append_lines(
        &c.transcript("sess-a"),
        &[
            l::assistant(vec![l::tool("toolu_wf", "Workflow", json!({ "scriptPath": "/x.js" }))], o()),
            l::result("toolu_wf", "ok", LineOpts { tool_use_result: Some(json!({ "status": "async_launched", "taskId": "wt1", "runId": "wf_1" })), ..o() }),
        ],
    );
    for (agent, label) in [("w1", "backend"), ("w2", "ui")] {
        c.sub_file(
            "sess-a",
            agent,
            json!({ "agentType": "workflow-subagent", "description": label, "workflowPhase": "Construção", "spawnDepth": 1, "requestShape": "foreground" }),
            &[l::prompt("Tarefa", ag(agent))],
            Some("wf_1"),
        );
    }
    c.poll();
    let subs: Vec<(String, Option<String>, AgentStatus)> = c.agents().into_iter().filter(|a| a.kind == AgentKind::Sub).map(|s| (s.role, s.title, s.status)).collect();
    assert_eq!(subs, [("Workflow".into(), Some("backend".into()), AgentStatus::Working), ("Workflow".into(), Some("ui".into()), AgentStatus::Working)]);
    assert_eq!(c.agent(".claude:100").unwrap().stats.subagents, 2);
    write_lines(
        &c.dir.join("projects").join(encode_cwd(CWD)).join("sess-a/subagents/workflows/wf_1/journal.jsonl"),
        &[json!({ "type": "started", "agentId": "w1", "label": "backend" }).to_string(), json!({ "type": "result", "agentId": "w1", "result": {} }).to_string()],
    );
    c.poll();
    assert_eq!(c.agent("sess-a:w1").unwrap().status, AgentStatus::Done);
    assert_eq!(c.agent("sess-a:w2").unwrap().status, AgentStatus::Working);
    append_lines(&c.transcript("sess-a"), &[l::notification("toolu_wf", "completed", "Workflow concluído", o())]);
    c.poll();
    assert_eq!(c.agents().into_iter().filter(|a| a.kind == AgentKind::Sub).map(|s| s.status).collect::<Vec<_>>(), [AgentStatus::Done, AgentStatus::Done]);
}

#[test]
fn no_boot_so_entram_subagentes_escritos_nos_ultimos_90_s_e_nao_concluidos() {
    let mut c = Ctx::new(None);
    write_lines(&c.transcript("sess-b"), &[l::prompt("oi", o())]);
    let old = c.sub_file("sess-b", "old", json!({ "agentType": "Explore", "toolUseId": "t-old" }), &[l::prompt("antigo", ag("old"))], None);
    set_mtime(&old, c.now() - 10 * 60_000);
    c.sub_file("sess-b", "new", json!({ "agentType": "Explore", "toolUseId": "t-new" }), &[l::prompt("novo", ag("new"))], None);
    c.open_session(200, "sess-b", json!({}));
    c.boot();
    assert_eq!(c.agents().into_iter().filter(|a| a.kind == AgentKind::Sub).map(|s| s.id).collect::<Vec<_>>(), ["sess-b:new"]);
    // O antigo só volta se for escrito de novo.
    append_lines(&old, &[l::assistant(vec![l::tool("z", "Read", json!({ "file_path": "/a/b.ts" }))], ag("old"))]);
    c.poll();
    assert_eq!(c.agent("sess-b:old").map(|a| a.status), Some(AgentStatus::Working));
}

#[test]
fn no_boot_volta_quem_esta_no_meio_de_um_comando_longo_mesmo_quieto_ha_minutos() {
    let mut c = Ctx::new(None);
    let now = c.now();
    write_lines(&c.transcript("sess-r"), &[l::prompt("oi", o())]);
    let busy = c.sub_file(
        "sess-r",
        "busy",
        json!({ "agentType": "Explore", "toolUseId": "t-busy" }),
        &[
            l::prompt("roda a bateria", LineOpts { at: Some(now - 200_000), ..ag("busy") }),
            l::assistant(vec![l::tool("b1", "Bash", json!({ "command": "npm test" }))], LineOpts { at: Some(now - 180_000), stop: Some("tool_use"), ..ag("busy") }),
        ],
        None,
    );
    set_mtime(&busy, now - 180_000);
    let ended = c.sub_file(
        "sess-r",
        "ended",
        json!({ "agentType": "Explore", "toolUseId": "t-ended" }),
        &[l::assistant(vec![l::text("pronto")], LineOpts { at: Some(now - 180_000), stop: Some("end_turn"), ..ag("ended") })],
        None,
    );
    set_mtime(&ended, now - 180_000);
    let stuck = c.sub_file(
        "sess-r",
        "stuck",
        json!({ "agentType": "Explore", "toolUseId": "t-stuck" }),
        &[l::assistant(vec![l::tool("s1", "Bash", json!({ "command": "sleep 999" }))], LineOpts { at: Some(now - 720_000), stop: Some("tool_use"), ..ag("stuck") })],
        None,
    );
    set_mtime(&stuck, now - 720_000);
    let wf = c.sub_file("sess-r", "wf1", json!({ "agentType": "workflow-subagent" }), &[l::prompt("tarefa", LineOpts { at: Some(now - 100_000), ..ag("wf1") })], Some("run-1"));
    fs::write(wf.with_file_name("journal.jsonl"), format!("{}\n", json!({ "type": "started", "agentId": "wf1", "label": "Revisor" }))).unwrap();
    set_mtime(&wf, now - 100_000);
    c.open_session(400, "sess-r", json!({}));
    c.boot();
    let mut subs: Vec<String> = c.agents().into_iter().filter(|a| a.kind == AgentKind::Sub).map(|s| s.id).collect();
    subs.sort();
    assert_eq!(subs, ["sess-r:busy", "sess-r:wf1"]);
    let b = c.agent("sess-r:busy").unwrap();
    assert_eq!((b.status, b.activity.map(|a| a.kind)), (AgentStatus::Working, Some(ActivityKind::Test)));
}

#[test]
fn pergunta_que_ja_chega_respondida_vira_recebeu_a_sua_resposta_aberta_continua_pergunta() {
    let mut c = Ctx::new(None);
    let id = c.boot_with_session(500, "sess-q");
    let q = json!({ "questions": [{ "question": "Qual banco usar?", "options": [] }] });
    let now = c.now();
    append_lines(
        &c.transcript("sess-q"),
        &[l::assistant(vec![l::tool("q1", "AskUserQuestion", q.clone())], LineOpts { at: Some(now - 2_000), stop: Some("tool_use"), ..o() }), l::result("q1", "Postgres", at(now - 1_000))],
    );
    c.poll();
    let a = c.agent(&id).unwrap().activity.unwrap();
    assert_eq!((a.kind, a.text.as_str(), a.detail.as_deref()), (ActivityKind::Ask, "Recebeu a sua resposta", Some("Qual banco usar?")));
    append_lines(&c.transcript("sess-q"), &[l::assistant(vec![l::tool("q2", "AskUserQuestion", q)], LineOpts { stop: Some("tool_use"), ..o() })]);
    c.poll();
    let a = c.agent(&id).unwrap().activity.unwrap();
    assert_eq!((a.kind, a.text.as_str()), (ActivityKind::Ask, "Fazendo uma pergunta a você"));
}

#[test]
fn sessao_fechada_principal_vai_embora_subagentes_saem_junto_sala_some() {
    let mut c = Ctx::new(None);
    let id = c.boot_with_session(100, "sess-a");
    c.sub_file("sess-a", "s1", json!({ "agentType": "Explore", "toolUseId": "t1" }), &[l::prompt("x", ag("s1"))], None);
    c.poll();
    // Um sumiço instantâneo do registro (arquivo sendo regravado, processo vivo) não fecha a sessão...
    fs::remove_file(c.dir.join("sessions/100.json")).unwrap();
    c.poll();
    assert_eq!(c.agent(&id).unwrap().status, AgentStatus::Working);
    c.advance(2_000);
    c.poll();
    // ...mas um sumiço que persiste, sim.
    assert_eq!(c.agent(&id).unwrap().status, AgentStatus::Offline);
    assert_eq!(c.agent("sess-a:s1").unwrap().status, AgentStatus::Done);
    let t = c.notices.last().unwrap().text.clone();
    assert!(t.starts_with("🚪 ") && t.ends_with(" encerrou a sessão"), "{t}");
    c.advance(21_000);
    c.poll();
    c.office.commit();
    assert!(c.office.snapshot().agents.is_empty());
    assert!(c.office.snapshot().rooms.is_empty());
}

#[test]
fn processo_que_saiu_fecha_a_sessao_no_mesmo_ciclo() {
    // Ctrl+C duas vezes no Claude: o processo sai e o registro some juntos; sem esperar o sumiço "persistir", senão a
    // sessão que acabou parece viva por uns segundos (e a conversa oferece "Assumir daqui" e "Encerrar")
    let mut c = Ctx::new(None);
    let id = c.boot_with_session(100, "sess-a");
    c.poll();
    c.close_session(100);
    c.poll();
    assert_eq!(c.agent(&id).unwrap().status, AgentStatus::Offline);
}

#[test]
fn pid_morto_com_o_arquivo_ainda_la_e_sessao_encerrada() {
    let mut c = Ctx::new(None);
    let id = c.boot_with_session(100, "sess-a");
    c.close_session(100);
    fs::write(c.dir.join("sessions/100.json"), json!({ "pid": 100, "sessionId": "sess-a", "cwd": CWD, "status": "idle" }).to_string()).unwrap();
    c.poll();
    c.advance(2_000);
    c.poll();
    assert_eq!(c.agent(&id).unwrap().status, AgentStatus::Offline);
}

#[test]
fn clear_mesmo_processo_sessao_nova_mesmo_personagem_tarefas_zeradas() {
    let mut c = Ctx::new(None);
    write_lines(&c.transcript("sess-a"), &[l::assistant(vec![l::tool("t", "TodoWrite", json!({ "todos": [{ "content": "A", "status": "pending" }] }))], o())]);
    c.open_session(100, "sess-a", json!({}));
    c.boot();
    let before = c.agent(".claude:100").unwrap();
    assert_eq!(before.tasks.len(), 1);
    write_lines(&c.transcript("sess-c"), &[l::prompt("Começando de novo", o())]);
    c.open_session(100, "sess-c", json!({}));
    c.poll();
    let after = c.agent(".claude:100").unwrap();
    assert_eq!((after.personagem.clone(), after.session_id.as_str(), after.tasks.len()), (before.personagem.clone(), "sess-c", 0));
    assert!(after.recent.iter().any(|r| r.kind == ActivityKind::Compact));
    assert_eq!(after.activity.map(|a| a.kind), Some(ActivityKind::Prompt));
}

#[test]
fn sessao_nova_depois_do_boot_gera_aviso_de_chegada_e_de_sala_nova() {
    let mut c = Ctx::new(None);
    c.boot();
    write_lines(&c.transcript("sess-n"), &[l::prompt("Olá", o())]);
    c.open_session(300, "sess-n", json!({ "agent": "frinus" }));
    c.poll();
    let a = c.agent(".claude:300").unwrap();
    assert_eq!(a.role, "Agente frinus");
    let texts: Vec<String> = c.notices.iter().map(|n| n.text.clone()).collect();
    assert!(texts.contains(&"🏗️ Novo projeto: loja".to_string()));
    // a sessão nova ainda não tem título na hora em que chega
    assert!(texts.iter().any(|t| *t == format!("👋 {} chegou em loja (Conta A)", a.name) || t == "👋 Sessão nova em loja (Conta A)"));
}

// ---------------------------------------------------------------- transcript maior que a janela do boot

#[test]
fn a_linha_do_tempo_longa_recebe_as_atividades_do_comeco_do_arquivo_sem_ir_para_o_feed() {
    let mut c = Ctx::new(Some(1_500));
    let t0 = c.now() - 600_000;
    let lines: Vec<String> =
        (0..30).map(|i| l::assistant(vec![l::tool(&format!("r{i}"), "Read", json!({ "file_path": format!("{CWD}/src/arquivo{i}.ts") }))], at(t0 + i * 1_000))).collect();
    write_lines(&c.transcript("sess-h"), &lines);
    c.open_session(600, "sess-h", json!({}));
    c.boot();
    let before = c.office.detail(".claude:600").unwrap().history.len();
    assert!(before < 30);
    c.idle();
    let history = c.office.detail(".claude:600").unwrap().history;
    assert_eq!(history.len(), 30);
    assert_eq!(history.iter().map(|a| a.text.clone()).collect::<Vec<_>>(), (0..30).map(|i| format!("Lendo arquivo{i}.ts")).collect::<Vec<_>>());
    assert_eq!(c.feed(100).iter().filter(|f| f.agent_id == ".claude:600").count(), before);
}

// ---------------------------------------------------------------- esperando o shell

fn suite() -> Value {
    json!({ "command": "vendor/bin/phpunit --group cms", "description": "Rodar a suíte completa", "run_in_background": true })
}

/// Turno que deixa um Bash em segundo plano rodando e termina.
fn background_turn(at_: Ms, id: &str, task_id: &str, input: Value) -> Vec<String> {
    vec![
        l::prompt("Roda a suíte inteira", at(at_ - 2_000)),
        l::assistant(vec![l::tool(id, "Bash", input)], LineOpts { at: Some(at_), stop: Some("tool_use"), ..o() }),
        l::bg_launched(id, task_id, at(at_ + 500)),
        l::assistant(vec![l::text("Deixei a suíte rodando; aviso quando terminar.")], LineOpts { at: Some(at_ + 1_000), stop: Some("end_turn"), ..o() }),
        l::system("turn_duration", json!({ "durationMs": 3_000 }), at(at_ + 1_100)),
    ]
}

fn sj(id: &str, label: &str, command: &str, started_at: Ms, background: bool) -> ShellJob {
    ShellJob { id: id.into(), label: label.into(), command: Some(command.into()), started_at, background, kind: ShellKind::Shell, output: None }
}

#[test]
fn registro_shell_fica_esperando_com_o_job_balao_e_aviso_a_fila_encerra_com_shell_done() {
    let mut c = Ctx::new(None);
    let t0 = c.now();
    write_lines(&c.transcript("sess-s"), &background_turn(t0 - 10_000, "toolu_bg", "bo0ov3q3l", suite()));
    c.open_session(700, "sess-s", json!({ "status": "busy" }));
    c.boot();
    let id = ".claude:700";
    let com_saida = ShellJob { output: Some("/tmp/tasks/bo0ov3q3l.output".into()), ..sj("bo0ov3q3l", "Rodar a suíte completa", "vendor/bin/phpunit --group cms", t0 - 9_500, true) };
    assert_eq!(c.agent(id).unwrap().shells, [com_saida]);

    c.open_session(700, "sess-s", json!({ "status": "shell" }));
    c.poll();
    let a = c.agent(id).unwrap();
    assert_eq!(a.status, AgentStatus::Shell);
    let act = a.activity.clone().unwrap();
    assert_eq!((act.kind, act.icon.as_str(), act.text.as_str(), act.tool.as_deref()), (ActivityKind::Wait, "⏳", "Esperando o shell: Rodar a suíte completa", Some("ShellWait")));
    assert_eq!(c.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>(), [format!("⏳ {} está esperando o shell em loja: Rodar a suíte completa", a.name)]);
    assert_eq!(c.feed(1)[0].activity.tool.as_deref(), Some("ShellWait"));

    // Passa o tempo; nada muda (sem novos avisos, sem novo balão).
    c.advance(60_000);
    c.poll();
    assert_eq!(c.notices.len(), 1);

    // O shell termina: a fila grava a notificação; o agente acorda e recebe a mensagem.
    let now = c.now();
    append_lines(
        &c.transcript("sess-s"),
        &[
            l::shell_notification(Via::Queue, "bo0ov3q3l", Some("toolu_bg"), "completed", Some("Background command \"Rodar a suíte completa\" completed (exit code 0)"), at(now)),
            l::shell_notification(Via::Message, "bo0ov3q3l", Some("toolu_bg"), "completed", None, at(now + 10)),
        ],
    );
    c.open_session(700, "sess-s", json!({ "status": "busy" }));
    c.poll();
    let a = c.agent(id).unwrap();
    assert_eq!(a.status, AgentStatus::Working);
    assert!(a.shells.is_empty());
    let act = a.activity.clone().unwrap();
    assert_eq!(
        (act.tool.as_deref(), act.icon.as_str(), act.text.as_str(), act.duration_ms, act.error),
        (Some("ShellDone"), "✅", "Shell terminou: Rodar a suíte comp… (1min 10s)", Some(69_500), false)
    );
    let n = c.notices.last().unwrap();
    assert_eq!((n.level, n.text.clone()), (NoticeLevel::Success, format!("✅ {}: shell terminou em loja — Rodar a suíte completa", a.name)));
    assert_eq!(c.feed(2).iter().map(|f| f.activity.text.clone()).collect::<Vec<_>>(), ["Shell terminou: Rodar a suíte comp… (1min 10s)", "Recebeu resultado em segundo plano"]);
    // Nenhum "concluiu" no caminho: o fim do turno virou espera pelo shell.
    assert!(!c.notices.iter().any(|n| n.text.contains("concluiu")));
}

#[test]
fn boot_em_shell_balao_sem_aviso_so_a_mensagem_encerra_falha_vira_error_e_aviso_amarelo() {
    let mut c = Ctx::new(None);
    let t0 = c.now();
    write_lines(
        &c.transcript("sess-f"),
        &background_turn(t0 - 30_000, "toolu_m", "bmig1", json!({ "command": "php artisan migrate", "description": "Migração do banco", "run_in_background": true })),
    );
    c.open_session(710, "sess-f", json!({ "status": "shell" }));
    c.boot();
    let id = ".claude:710";
    let a = c.agent(id).unwrap();
    assert_eq!((a.status, texto(&a)), (AgentStatus::Shell, "Esperando o shell: Migração do banco".to_string()));
    assert!(c.notices.is_empty());
    let now = c.now();
    append_lines(
        &c.transcript("sess-f"),
        &[l::shell_notification(Via::Message, "bmig1", None, "failed", Some("Background command \"Migração do banco\" failed with exit code 1"), at(now))],
    );
    c.open_session(710, "sess-f", json!({ "status": "busy" }));
    c.poll();
    let a = c.agent(id).unwrap();
    let act = a.activity.clone().unwrap();
    assert_eq!((act.tool.as_deref(), act.icon.as_str(), act.text.as_str(), act.error), (Some("ShellDone"), "❌", "Shell falhou: Migração do banco", true));
    assert_eq!(act.detail.as_deref(), Some("Código de saída 1 — php artisan migrate"));
    let n = c.notices.last().unwrap();
    assert_eq!((n.level, n.text.clone()), (NoticeLevel::Warn, format!("❌ {}: shell falhou em loja — Migração do banco", a.name)));
}

#[test]
fn cli_antiga_idle_mais_bash_em_segundo_plano_e_shell_killshell_encerra_como_interrompido() {
    let mut c = Ctx::new(None);
    let t0 = c.now();
    write_lines(&c.transcript("sess-o"), &background_turn(t0 - 5_000, "toolu_o", "bold1", suite()));
    c.open_session(720, "sess-o", json!({ "status": "idle" }));
    c.boot();
    let id = ".claude:720";
    let a = c.agent(id).unwrap();
    assert_eq!((a.status, a.activity.and_then(|x| x.tool)), (AgentStatus::Shell, Some("ShellWait".to_string())));
    let now = c.now();
    append_lines(
        &c.transcript("sess-o"),
        &[
            l::prompt("Para esse teste", at(now)),
            l::assistant(vec![l::tool("k1", "KillShell", json!({ "shell_id": "bold1" }))], at(now + 1_000)),
            l::result("k1", "Shell bold1 killed", at(now + 1_200)),
        ],
    );
    c.poll();
    let a = c.agent(id).unwrap();
    assert_eq!(a.status, AgentStatus::Idle);
    assert!(a.shells.is_empty());
    let done = a.recent.iter().find(|x| x.tool.as_deref() == Some("ShellDone")).unwrap();
    assert_eq!((done.icon.as_str(), done.text.as_str(), done.error), ("🛑", "Shell interrompido: Rodar a suíte completa", true));
    assert!(!c.notices.iter().any(|n| n.text.contains("shell")));
}

#[test]
fn idle_com_bash_em_segundo_plano_sem_termino_e_esperando_o_shell_em_qualquer_versao() {
    // a 2.1.355 grava "idle" com a tarefa rodando (a 2.1.292 gravava "shell"): vale o transcript
    let mut c = Ctx::new(None);
    let t0 = c.now();
    write_lines(&c.transcript("sess-v"), &background_turn(t0 - 5_000, "toolu_v", "bregen", suite()));
    write_lines(&c.transcript("sess-w"), &background_turn(t0 - 5_000, "w2", "bw2", suite()));
    c.open_session(725, "sess-v", json!({ "status": "idle", "version": "2.1.355" }));
    c.open_session(727, "sess-w", json!({ "status": "idle", "version": "2.1.292" }));
    c.boot();
    let id = ".claude:725";
    assert_eq!(c.agent(id).unwrap().status, AgentStatus::Shell);
    assert_eq!(c.agent(".claude:727").unwrap().status, AgentStatus::Shell);
    // continua esperando enquanto a tarefa roda (o "idle" não a apaga)
    c.advance(5 * 60_000);
    c.poll();
    assert_eq!(c.agent(id).unwrap().status, AgentStatus::Shell);
    assert_eq!(c.agent(id).unwrap().shells.len(), 1);
    // a notificação encerra
    let now = c.now();
    append_lines(&c.transcript("sess-v"), &[l::shell_notification(Via::Queue, "bregen", Some("toolu_v"), "completed", Some("x (exit code 0)"), at(now))]);
    c.poll();
    assert!(c.agent(id).unwrap().shells.is_empty());
    assert_eq!(c.agent(id).unwrap().status, AgentStatus::Idle);
}

#[test]
fn o_fallback_ignora_shell_antigo_e_shell_de_antes_do_processo_atual() {
    let mut c = Ctx::new(None);
    let t0 = c.now();
    let mut lines = background_turn(t0 - 13 * 3_600_000, "velho", "bvelho", suite());
    lines.extend(background_turn(t0 - 120_000, "anterior", "bant", suite()));
    write_lines(&c.transcript("sess-r"), &lines);
    c.open_session(730, "sess-r", json!({ "status": "idle", "startedAt": t0 - 60_000 }));
    c.boot();
    let a = c.agent(".claude:730").unwrap();
    assert_eq!(a.status, AgentStatus::Idle);
    assert!(a.shells.is_empty());
}

#[test]
fn primeiro_plano_entra_em_shells_e_sai_no_resultado_aprovacao_pendente_esconde_o_comando() {
    let mut c = Ctx::new(None);
    let t0 = c.now();
    write_lines(
        &c.transcript("sess-p"),
        &[
            l::prompt("Instala tudo", at(t0 - 40_000)),
            l::assistant(vec![l::tool("fg1", "Bash", json!({ "command": "npm ci", "description": "Instalar as dependências" }))], LineOpts { at: Some(t0 - 30_000), stop: Some("tool_use"), ..o() }),
        ],
    );
    c.open_session(740, "sess-p", json!({ "status": "waiting", "waitingFor": "permission" }));
    c.boot();
    let id = ".claude:740";
    assert!(c.agent(id).unwrap().shells.is_empty());
    c.advance(5_000);
    c.open_session(740, "sess-p", json!({ "status": "busy" }));
    c.poll();
    // O relógio do comando começa quando a aprovação termina.
    assert_eq!(c.agent(id).unwrap().shells, [sj("fg1", "Instalar as dependências", "npm ci", t0, false)]);
    c.advance(30_000);
    c.poll();
    let a = c.agent(id).unwrap();
    let act = a.activity.clone().unwrap();
    assert_eq!((a.status, act.kind, act.text.as_str()), (AgentStatus::Working, ActivityKind::Run, "Instalando dependências"));
    let now = c.now();
    append_lines(&c.transcript("sess-p"), &[l::result("fg1", "added 812 packages", at(now))]);
    c.poll();
    assert!(c.agent(id).unwrap().shells.is_empty());
    assert!(!c.agent(id).unwrap().recent.iter().any(|x| x.tool.as_deref() == Some("ShellDone")));
}

#[test]
fn boot_o_fim_do_arquivo_reconstroi_o_que_roda_e_mostra_o_que_ja_terminou() {
    let mut c = Ctx::new(None);
    let t0 = c.now();
    let mut lines = background_turn(t0 - 40_000, "b1", "bfeito", suite());
    lines.push(l::shell_notification(Via::Queue, "bfeito", Some("b1"), "completed", Some("x (exit code 0)"), at(t0 - 20_000)));
    lines.push(l::shell_notification(Via::Message, "bfeito", Some("b1"), "completed", None, at(t0 - 20_000)));
    lines.extend(background_turn(t0 - 15_000, "b2", "brodando", json!({ "command": "npm run build", "description": "Build de produção", "run_in_background": true })));
    write_lines(&c.transcript("sess-b"), &lines);
    c.open_session(750, "sess-b", json!({ "status": "shell" }));
    c.boot();
    let a = c.agent(".claude:750").unwrap();
    assert_eq!(a.shells.iter().map(|j| (j.id.as_str(), j.label.as_str())).collect::<Vec<_>>(), [("brodando", "Build de produção")]);
    assert_eq!(texto(&a), "Esperando o shell: Build de produção");
    assert_eq!(
        c.feed(50).iter().filter(|f| f.activity.tool.as_deref() == Some("ShellDone")).map(|f| f.activity.text.clone()).collect::<Vec<_>>(),
        ["Shell terminou: Rodar a suíte completa (20s)"]
    );
    assert!(c.notices.is_empty());
}

#[test]
fn subagente_bash_dele_em_segundo_plano_notificado_no_transcript_do_principal() {
    let mut c = Ctx::new(None);
    let t0 = c.now();
    write_lines(&c.transcript("sess-u"), &[l::prompt("Delegando", at(t0 - 5_000))]);
    c.open_session(760, "sess-u", json!({ "status": "busy" }));
    c.boot();
    c.sub_file(
        "sess-u",
        "sub1",
        json!({ "agentType": "general-purpose", "toolUseId": "toolu_sub" }),
        &[
            l::prompt("Roda os testes", LineOpts { at: Some(t0 - 1_000), ..ag("sub1") }),
            l::assistant(vec![l::tool("toolu_sb", "Bash", json!({ "command": "pytest -q", "description": "Rodar os testes", "run_in_background": true }))], LineOpts { at: Some(t0), ..ag("sub1") }),
            l::bg_launched("toolu_sb", "bsub1", LineOpts { at: Some(t0 + 100), ..ag("sub1") }),
        ],
        None,
    );
    c.poll();
    assert_eq!(c.agent("sess-u:sub1").unwrap().shells.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["bsub1"]);
    assert!(c.agent(".claude:760").unwrap().shells.is_empty());
    let now = c.now();
    append_lines(&c.transcript("sess-u"), &[l::shell_notification(Via::Queue, "bsub1", Some("toolu_sb"), "completed", None, at(now + 5_000))]);
    c.poll();
    let sub = c.agent("sess-u:sub1").unwrap();
    assert!(sub.shells.is_empty());
    let act = sub.activity.unwrap();
    assert_eq!((act.tool.as_deref(), act.text.as_str()), (Some("ShellDone"), "Shell terminou: Rodar os testes (5s)"));
}

#[test]
fn clear_e_sessao_encerrada_limpam_os_shells() {
    let mut c = Ctx::new(None);
    let t0 = c.now();
    write_lines(&c.transcript("sess-c1"), &background_turn(t0 - 5_000, "toolu_bg", "bo0ov3q3l", suite()));
    c.open_session(770, "sess-c1", json!({ "status": "shell" }));
    c.boot();
    assert_eq!(c.agent(".claude:770").unwrap().shells.len(), 1);
    write_lines(&c.transcript("sess-c2"), &[l::prompt("Começando de novo", o())]);
    c.open_session(770, "sess-c2", json!({ "status": "idle" }));
    c.poll();
    assert!(c.agent(".claude:770").unwrap().shells.is_empty());
    let now = c.now();
    write_lines(&c.transcript("sess-c3"), &background_turn(now - 1_000, "b3", "b3x", suite()));
    c.open_session(770, "sess-c3", json!({ "status": "shell" }));
    c.poll();
    assert_eq!(c.agent(".claude:770").unwrap().shells.len(), 1);
    c.close_session(770);
    c.poll();
    c.advance(2_000);
    c.poll();
    let a = c.agent(".claude:770").unwrap();
    assert_eq!(a.status, AgentStatus::Offline);
    assert!(a.shells.is_empty());
}

#[test]
fn shell_lancado_no_comeco_de_um_transcript_maior_que_a_janela_entra_quando_o_comeco_e_lido() {
    let mut c = Ctx::new(Some(3_000));
    let t0 = c.now() - 600_000;
    let mut lines = vec![
        l::assistant(vec![l::tool("cedo", "Bash", json!({ "command": "npm run e2e", "description": "Testes de ponta a ponta", "run_in_background": true }))], at(t0)),
        l::bg_launched("cedo", "bcedo", at(t0 + 100)),
        l::assistant(vec![l::tool("fim", "Bash", json!({ "command": "npm run build", "description": "Build", "run_in_background": true }))], at(t0 + 200)),
        l::bg_launched("fim", "bfim", at(t0 + 300)),
    ];
    for i in 0..30 {
        lines.push(l::assistant(vec![l::tool(&format!("r{i}"), "Read", json!({ "file_path": format!("{CWD}/src/arquivo{i}.ts") }))], at(t0 + 1_000 + i * 1_000)));
    }
    lines.push(l::shell_notification(Via::Queue, "bfim", Some("fim"), "completed", None, at(t0 + 50_000)));
    lines.push(l::assistant(vec![l::text("Pronto.")], LineOpts { at: Some(t0 + 51_000), stop: Some("end_turn"), ..o() }));
    write_lines(&c.transcript("sess-g"), &lines);
    c.open_session(800, "sess-g", json!({ "status": "shell", "startedAt": t0 - 60_000 }));
    c.boot();
    assert!(c.agent(".claude:800").unwrap().shells.is_empty());
    c.idle();
    c.poll();
    let a = c.agent(".claude:800").unwrap();
    assert_eq!(a.shells.iter().map(|j| (j.id.as_str(), j.label.as_str(), j.started_at)).collect::<Vec<_>>(), [("bcedo", "Testes de ponta a ponta", t0 + 100)]);
    assert_eq!(texto(&a), "Esperando o shell: Testes de ponta a ponta");
}

/// O subagente em segundo plano lançado como na 2.1.355 (o `toolUseResult` com `async_launched`).
fn lancar_em_segundo_plano(c: &mut Ctx, agente: &str, tool: &str, titulo: &str) {
    append_lines(
        &c.transcript("sess-a"),
        &[
            l::assistant(vec![l::tool(tool, "Agent", json!({ "description": titulo, "subagent_type": "general-purpose", "run_in_background": true }))], o()),
            l::result(
                tool,
                "Async agent launched successfully. The agent is working in the background.",
                LineOpts { tool_use_result: Some(json!({ "isAsync": true, "status": "async_launched", "agentId": agente })), ..o() },
            ),
        ],
    );
}

/// Claude Code 2.1.3xx: o subagente em segundo plano termina o turno esperando uma tarefa dele ("Aguardando a
/// compilação"), o "completed" chega ao principal e ele volta quando a tarefa acaba. Fica esperando o shell (não
/// concluído), volta a trabalhar e só conclui de verdade sem tarefa dele rodando.
#[test]
fn subagente_em_segundo_plano_espera_a_tarefa_dele_e_volta_quando_ela_acaba() {
    let mut c = Ctx::new(None);
    c.boot_with_session(100, "sess-a");
    lancar_em_segundo_plano(&mut c, "b1", "toolu_b", "Efeitos novos");
    c.sub_file(
        "sess-a",
        "b1",
        json!({ "agentType": "general-purpose", "description": "Efeitos novos", "toolUseId": "toolu_b", "requestShape": "background" }),
        &[
            l::prompt("Faça os efeitos", ag("b1")),
            l::assistant(vec![l::tool("w1", "Bash", json!({ "command": "cargo build", "description": "Compila", "run_in_background": true }))], LineOpts { stop: Some("tool_use"), ..ag("b1") }),
            l::bg_launched("w1", "bw1", ag("b1")),
            l::assistant(vec![l::text("Aguardando a compilação.")], LineOpts { stop: Some("end_turn"), ..ag("b1") }),
        ],
        None,
    );
    c.poll();
    append_lines(&c.transcript("sess-a"), &[l::notification("toolu_b", "completed", "Aguardando a compilação.", o())]);
    c.advance(6_000);
    c.poll();
    let b = c.agent("sess-a:b1").unwrap();
    assert_eq!(b.status, AgentStatus::Shell, "esperando a tarefa dele, não concluído");
    assert_eq!(b.shells.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["bw1"]);
    // a tarefa acaba e o Claude Code acorda o subagente
    let sub = c.transcript("sess-a").with_extension("").join("subagents").join("agent-b1.jsonl");
    append_lines(
        &sub,
        &[
            l::shell_notification(Via::Message, "bw1", Some("w1"), "completed", None, ag("b1")),
            l::assistant(vec![l::tool("r1", "Read", json!({ "file_path": "/proj/saida.txt" }))], LineOpts { stop: Some("tool_use"), ..ag("b1") }),
        ],
    );
    c.advance(1_000);
    c.poll();
    let b = c.agent("sess-a:b1").unwrap();
    assert_eq!(b.status, AgentStatus::Working);
    assert!(b.shells.is_empty());
    // termina de verdade: sem tarefa dele rodando, conclui
    append_lines(&sub, &[l::result("r1", "ok", ag("b1")), l::assistant(vec![l::text("Pronto.")], LineOpts { stop: Some("end_turn"), ..ag("b1") })]);
    append_lines(&c.transcript("sess-a"), &[l::notification("toolu_b", "completed", "Pronto.", o())]);
    c.advance(1_000);
    c.poll();
    c.advance(6_000);
    c.poll();
    assert_eq!(c.agent("sess-a:b1").unwrap().status, AgentStatus::Done);
}

/// O subagente em segundo plano que já saiu do escritório (concluído e passado o tempo de graça) volta quando recebe
/// outra mensagem (SendMessage) e escreve de novo: o "completed" do turno anterior não o deixa de fora.
#[test]
fn subagente_em_segundo_plano_que_saiu_volta_ao_receber_outra_mensagem() {
    let mut c = Ctx::new(None);
    c.boot_with_session(100, "sess-a");
    lancar_em_segundo_plano(&mut c, "b2", "toolu_c", "Regras do servidor");
    let sub = c.sub_file(
        "sess-a",
        "b2",
        json!({ "agentType": "general-purpose", "description": "Regras do servidor", "toolUseId": "toolu_c", "requestShape": "background" }),
        &[l::prompt("Leia as regras", ag("b2")), l::assistant(vec![l::text("Li tudo.")], LineOpts { stop: Some("end_turn"), ..ag("b2") })],
        None,
    );
    c.poll();
    assert!(c.agent("sess-a:b2").is_some());
    append_lines(&c.transcript("sess-a"), &[l::notification("toolu_c", "completed", "Li tudo.", o())]);
    c.advance(1_000);
    c.poll();
    assert_eq!(c.agent("sess-a:b2").unwrap().status, AgentStatus::Done);
    c.advance(crate::modelo::office::DONE_GRACE_MS + 5_000);
    c.poll();
    assert!(c.agent("sess-a:b2").is_none(), "saiu do escritório");
    // outra mensagem: ele volta a trabalhar
    append_lines(&sub, &[l::prompt("Agora confira o servidor", ag("b2")), l::assistant(vec![l::tool("g1", "Grep", json!({ "pattern": "regra" }))], LineOpts { stop: Some("tool_use"), ..ag("b2") })]);
    c.advance(6_000);
    set_mtime(&sub, c.now() - 500);
    c.poll();
    // um ciclo depois de sair da lista, a volta aparece
    c.advance(1_000);
    c.poll();
    assert_eq!(c.agent("sess-a:b2").map(|a| a.status), Some(AgentStatus::Working));
}
