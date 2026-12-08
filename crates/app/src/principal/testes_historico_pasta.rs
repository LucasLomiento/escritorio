//! O histórico de conversas da pasta (`crate::historico_pasta`) na janela de teste da GPUI, com o mouse e o teclado:
//! o relógio do painel do projeto e o da barra da conversa abrem o popover; a lista vem de um `~/.claude` falso (duas
//! contas numa pasta temporária, transcripts com ids e textos inventados), com a subpasta marcada, na ordem; a busca sem
//! acento; ↑ ↓ e Esc; o botão direito; e retomar, bifurcar e ver chamam o gerente (com processos falsos) com o id certo.

use super::testes_arrasto::{janela, snapshot};
use super::*;
use crate::historico_pasta::HistoricoPasta;
use crate::ide::testes_arrasto::{caixa, pasta_com, redesenhar};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use std::sync::{Arc, Mutex};

const A: &str = "0a1f2a3b-4c5d-4e7f-8091-a2b3c4d5e6f7";
const B: &str = "0b1f2a3b-4c5d-4e7f-8091-a2b3c4d5e6f7";
const C: &str = "0c1f2a3b-4c5d-4e7f-8091-a2b3c4d5e6f7";

/// Um transcript falso na conta: os pedidos (o primeiro às `hora`, os outros um minuto depois cada) e o título.
fn transcript(conta: &std::path::Path, cwd: &std::path::Path, sessao: &str, pedidos: &[&str], hora: &str, titulo: Option<&str>) {
    let cwd = cwd.to_string_lossy().to_string();
    let dir = conta.join("projects").join(nucleo::watcher::encode_cwd(&cwd));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = String::new();
    for (i, p) in pedidos.iter().enumerate() {
        let u = serde_json::json!({"type":"user","message":{"role":"user","content":p},"uuid":format!("u{i}-{sessao}"),"timestamp":format!("2026-11-30T{hora}:0{i}.000Z"),"cwd":cwd,"sessionId":sessao});
        s.push_str(&format!("{u}\n"));
    }
    if let Some(t) = titulo {
        s.push_str(&format!("{}\n", serde_json::json!({"type":"ai-title","aiTitle":t})));
    }
    std::fs::write(dir.join(format!("{sessao}.jsonl")), s).unwrap();
}

fn conta(id: &str, dir: &std::path::Path) -> nucleo::tipos::AccountInfo {
    serde_json::from_value(serde_json::json!({
        "id": id, "provider": null, "short": id.to_uppercase(), "name": format!("Conta {id}"), "email": null, "organization": null, "plan": null,
        "color": "#3f7fd8", "configDir": dir.to_string_lossy(), "sessions": 0, "usage": null, "usageStatus": "ok"
    }))
    .unwrap()
}

/// Processo falso: nunca roda nada (o PID é maior que qualquer PID de verdade).
struct Falso(u32);

impl sessoes::Processo for Falso {
    fn pid(&self) -> u32 {
        self.0
    }
    fn escrever(&self, _: &str) {}
    fn redimensionar(&self, _: u16, _: u16) {}
    fn matar(&self) {}
    fn ligar(&self, _: Box<dyn FnMut(sessoes::DoProcesso) + Send>) {}
}

/// Um gerente de sessões com as contas falsas e processos falsos; guarda o que pediram para abrir.
fn gerente(contas: Vec<sessoes::Conta>, guardioes: &std::path::Path) -> (sessoes::Sessoes, Arc<Mutex<Vec<sessoes::comum::Spec>>>) {
    let exe = if cfg!(windows) { std::env::current_exe().unwrap() } else { std::path::PathBuf::from("/bin/sh") };
    let mut cfg = sessoes::Config::novo(exe, contas);
    cfg.pasta = guardioes.to_path_buf();
    cfg.nativo = false;
    cfg.env = Some(Default::default());
    let specs: Arc<Mutex<Vec<sessoes::comum::Spec>>> = Arc::default();
    let s2 = specs.clone();
    let proximo = Arc::new(std::sync::atomic::AtomicU32::new(900_000_100));
    cfg.abridor = Some(Arc::new(move |spec: &sessoes::comum::Spec| {
        s2.lock().unwrap().push(spec.clone());
        Ok(Arc::new(Falso(proximo.fetch_add(1, std::sync::atomic::Ordering::SeqCst))) as Arc<dyn sessoes::Processo>)
    }));
    (sessoes::Sessoes::novo(cfg), specs)
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn clique_direito(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    vcx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    redesenhar(vcx);
}

fn popover(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> Entity<HistoricoPasta> {
    p.read_with(vcx, |p, _| p.historico_pasta.as_ref().map(|(h, _)| h.clone())).expect("o popover do painel do projeto aberto")
}

fn mostrados(h: &Entity<HistoricoPasta>, vcx: &mut VisualTestContext) -> Vec<String> {
    h.read_with(vcx, |h, _| h.ids_mostrados())
}

#[test]
fn historico_da_pasta_lista_busca_retoma_bifurca_e_ve() {
    // a pasta do projeto (com a subpasta "web") e o ~/.claude falso de duas contas
    let pasta = pasta_com(&["a.txt"]);
    let web = pasta.path().join("web");
    std::fs::create_dir_all(&web).unwrap();
    let falso = tempfile::tempdir().unwrap();
    let (c1, c2) = (falso.path().join("conta-a"), falso.path().join("conta-b"));
    transcript(&c1, pasta.path(), A, &["arrumar o login", "e o deploy na sexta"], "10:00", Some("Arrumar o login"));
    transcript(&c1, &web, B, &["trocar a cor do botão"], "12:00", None);
    transcript(&c2, pasta.path(), C, &["escrever os testes"], "11:00", None);
    // uma pasta irmã com o mesmo começo de nome fica de fora
    transcript(&c1, &pasta.path().with_extension("irma"), "0d1f2a3b-4c5d-4e7f-8091-a2b3c4d5e6f7", &["outra coisa"], "13:00", None);

    let mut s = snapshot(pasta.path(), &["ag1"]);
    s.accounts = vec![conta("acc", &c1), conta("acc2", &c2)];
    // o agente ag1 é a conversa A, aberta
    s.agents[0].session_id = A.into();
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, s, Lugar::Embaixo);

    // o painel do projeto: o relógio abre o popover, com a lista lida em segundo plano
    p.update(vcx, |p, cx| p.abrir_sala("sala", cx));
    redesenhar(vcx);
    clicar(vcx, "sala-historico");
    vcx.run_until_parked();
    redesenhar(vcx);
    let h = popover(&p, vcx);
    assert!(!h.read_with(vcx, |h, _| h.lendo_de_teste()));
    assert!(vcx.debug_bounds("hist-pasta").is_some());
    // a mais recente primeiro (a da subpasta), as duas contas, a irmã fora
    assert_eq!(mostrados(&h, vcx), vec![B.to_string(), C.to_string(), A.to_string()]);
    for id in [A, B, C] {
        assert!(vcx.debug_bounds(Box::leak(format!("hist-pasta-item:{id}").into_boxed_str())).is_some(), "a linha de {id} na tela");
    }
    // a aberta (ag1) tem a bolinha
    assert!(vcx.debug_bounds(Box::leak(format!("hist-pasta-viva:{A}").into_boxed_str())).is_some());
    assert!(vcx.debug_bounds(Box::leak(format!("hist-pasta-viva:{C}").into_boxed_str())).is_none());
    // vindo do painel do projeto, nenhuma é a atual
    assert!(vcx.debug_bounds(Box::leak(format!("hist-pasta-atual:{A}").into_boxed_str())).is_none());

    // a busca: sem acento, pelo título e pelos pedidos de dentro da conversa
    vcx.simulate_input("botao");
    redesenhar(vcx);
    assert_eq!(mostrados(&h, vcx), vec![B.to_string()]);
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert_eq!(mostrados(&h, vcx).len(), 3, "o primeiro Esc limpa a busca");
    vcx.simulate_input("SEXTA");
    redesenhar(vcx);
    assert_eq!(mostrados(&h, vcx), vec![A.to_string()]);
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);

    // ↑ ↓ andam pela lista
    vcx.simulate_keystrokes("down");
    assert_eq!(h.read_with(vcx, |h, _| h.escolhido_de_teste()), Some(C.to_string()));
    vcx.simulate_keystrokes("down down down up");
    assert_eq!(h.read_with(vcx, |h, _| h.escolhido_de_teste()), Some(C.to_string()));

    // o botão direito: retomar no terminal ou na conversa, bifurcar, ver, copiar o id, renomear (a de um agente)
    clique_direito(vcx, &format!("hist-pasta-item:{C}"));
    let menu = h.read_with(vcx, |h, _| h.rotulos_do_menu()).expect("o menu abre");
    assert_eq!(menu, vec!["Retomar no terminal", "Retomar na conversa", "Bifurcar", "Ver (só leitura)", "Copiar o id"]);
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert!(h.read_with(vcx, |h, _| h.rotulos_do_menu()).is_none(), "Esc fecha o menu");
    clique_direito(vcx, &format!("hist-pasta-item:{A}"));
    let menu = h.read_with(vcx, |h, _| h.rotulos_do_menu()).unwrap();
    assert_eq!(menu[0], "Ir para a conversa aberta");
    assert!(menu.iter().any(|m| m == "Renomear…"), "{menu:?}");
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);

    // o gerente com processos falsos, nas mesmas contas
    let guardioes = tempfile::tempdir().unwrap();
    let (ger, specs) = gerente(vec![sessoes::Conta { id: "acc".into(), dir: c1.clone(), padrao: true }, sessoes::Conta { id: "acc2".into(), dir: c2.clone(), padrao: false }], guardioes.path());
    h.update(vcx, |h, _| h.sessoes = Some(ger.clone()));

    // clique numa fechada: retoma (`--resume` com o id dela, na conta dela) e mostra a sessão nova
    clicar(vcx, &format!("hist-pasta-item:{C}"));
    vcx.run_until_parked();
    redesenhar(vcx);
    {
        let v = specs.lock().unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].args, ["--resume", C]);
        assert_eq!(std::path::Path::new(&v[0].cwd), pasta.path());
    }
    let aberta = ger.listar().into_iter().find(|i| i.resumed.as_deref() == Some(C)).expect("a sessão retomada");
    assert_eq!(aberta.account, "acc2");
    assert_eq!(p.read_with(vcx, |p, _| p.selecionado.clone()), Some(aberta.agent_id.clone()));
    assert!(p.read_with(vcx, |p, _| p.historico_pasta.is_none()), "o popover fecha");

    // de novo: a da subpasta, bifurcada pelo menu (na pasta dela)
    p.update(vcx, |p, cx| p.abrir_sala("sala", cx));
    redesenhar(vcx);
    clicar(vcx, "sala-historico");
    vcx.run_until_parked();
    redesenhar(vcx);
    let h = popover(&p, vcx);
    h.update(vcx, |h, _| h.sessoes = Some(ger.clone()));
    clique_direito(vcx, &format!("hist-pasta-item:{B}"));
    clicar(vcx, "menu:Bifurcar");
    vcx.run_until_parked();
    redesenhar(vcx);
    {
        let v = specs.lock().unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].args, ["--resume", B, "--fork-session"]);
        assert_eq!(std::path::Path::new(&v[1].cwd), web.as_path());
    }

    // Ver: a conversa só de leitura, no painel de baixo (onde as sessões abrem)
    p.update(vcx, |p, cx| p.abrir_sala("sala", cx));
    redesenhar(vcx);
    clicar(vcx, "sala-historico");
    vcx.run_until_parked();
    redesenhar(vcx);
    clique_direito(vcx, &format!("hist-pasta-item:{C}"));
    clicar(vcx, "menu:Ver (só leitura)");
    vcx.run_until_parked();
    redesenhar(vcx);
    let lida = p.read_with(vcx, |p, cx| p.painel.read(cx).sessao_historico.as_ref().map(|s| s.caminho.clone()));
    assert_eq!(lida, Some(c2.join("projects").join(nucleo::watcher::encode_cwd(&pasta.path().to_string_lossy())).join(format!("{C}.jsonl"))));
    assert_eq!(specs.lock().unwrap().len(), 2, "ver não abre sessão");
}

#[test]
fn relogio_da_conversa_destaca_a_atual_e_leva_ate_a_aberta() {
    let pasta = pasta_com(&["a.txt"]);
    let falso = tempfile::tempdir().unwrap();
    let c1 = falso.path().join("conta-a");
    transcript(&c1, pasta.path(), A, &["arrumar o login"], "10:00", None);
    transcript(&c1, pasta.path(), B, &["outra conversa fechada"], "09:00", None);
    let mut s = snapshot(pasta.path(), &["ag1"]);
    s.accounts = vec![conta("acc", &c1)];
    s.agents[0].session_id = A.into();
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, s, Lugar::Embaixo);
    p.update(vcx, |p, cx| p.abrir_agente("ag1".into(), None, cx));
    redesenhar(vcx);

    // o relógio na barra da conversa: a lista da pasta, a atual (a deste agente) destacada
    clicar(vcx, "conversa-historico-pasta");
    vcx.run_until_parked();
    redesenhar(vcx);
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    let h = painel.read_with(vcx, |c, _| c.historico_pasta_de_teste()).expect("o popover da conversa aberto");
    assert_eq!(mostrados(&h, vcx), vec![A.to_string(), B.to_string()]);
    assert!(vcx.debug_bounds(Box::leak(format!("hist-pasta-atual:{A}").into_boxed_str())).is_some(), "a atual destacada");
    assert!(vcx.debug_bounds(Box::leak(format!("hist-pasta-atual:{B}").into_boxed_str())).is_none());

    // Enter na aberta: leva até ela (sem abrir outra) e fecha
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    redesenhar(vcx);
    assert!(painel.read_with(vcx, |c, _| c.historico_pasta_de_teste()).is_none(), "o popover fecha");
    assert_eq!(p.read_with(vcx, |p, cx| p.onde_esta("ag1", cx)), Some(Lugar::Embaixo));

    // reabre e fecha com Esc
    clicar(vcx, "conversa-historico-pasta");
    vcx.run_until_parked();
    assert!(painel.read_with(vcx, |c, _| c.historico_pasta_de_teste()).is_some());
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert!(painel.read_with(vcx, |c, _| c.historico_pasta_de_teste()).is_none(), "Esc fecha");
}
