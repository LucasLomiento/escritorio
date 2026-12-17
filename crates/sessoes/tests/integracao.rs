//! Sessões de verdade: o guardião (o binário `sessoes-guardiao` deste crate), o shell num pty e um Claude Code falso
//! (`tests/claude-falso.mjs`, que fala stream-json e nunca chama modelo). Tudo numa pasta temporária própria (sockets,
//! conta do Claude, projeto); processo só se encerra pelo PID que o próprio teste criou. (No Windows:
//! `integracao_windows.rs`.)

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use sessoes::comum::{Registro, ler_registro};
use sessoes::{Abrir, AgenteRef, Config, Conta, Decisao, Evento, NovaSessao, Resposta, ResultadoDecisao, Saida, Sessoes};

const GUARDIAO: &str = env!("CARGO_BIN_EXE_sessoes-guardiao");

/// Pasta temporária curta (o caminho do socket tem limite de ~100 caracteres) com tudo do teste.
struct Ambiente {
    tmp: tempfile::TempDir,
}

impl Ambiente {
    fn novo() -> Ambiente {
        let tmp = tempfile::Builder::new().prefix("esrs").tempdir_in("/tmp").unwrap();
        for p in ["g", "conta", "projeto", "home"] {
            fs::create_dir_all(tmp.path().join(p)).unwrap();
        }
        Ambiente { tmp }
    }

    fn p(&self, s: &str) -> PathBuf {
        self.tmp.path().join(s)
    }

    fn projeto(&self) -> String {
        self.p("projeto").to_string_lossy().into_owned()
    }

    /// O Claude falso, direto do crate (uma cópia recém-escrita pode dar ETXTBSY se outra thread fizer fork no meio).
    fn claude(&self) -> PathBuf {
        let falso = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/claude-falso.mjs");
        assert!(fs::metadata(&falso).unwrap().permissions().mode() & 0o111 != 0, "tests/claude-falso.mjs precisa ser executável");
        falso
    }

    fn config(&self) -> Config {
        let mut cfg = Config::novo(self.claude(), vec![Conta { id: "teste".into(), dir: self.p("conta"), padrao: false }]);
        cfg.pasta = self.p("g");
        cfg.guardiao = vec![GUARDIAO.into()];
        cfg.shell = Some("/bin/sh".into());
        cfg.env = Some(BTreeMap::from([
            ("PATH".to_string(), std::env::var("PATH").unwrap_or_default()),
            ("HOME".to_string(), self.p("home").to_string_lossy().into_owned()),
            ("LANG".to_string(), "C.UTF-8".to_string()),
            ("PS1".to_string(), "$ ".to_string()),
        ]));
        cfg
    }

    fn sessoes(&self) -> Sessoes {
        Sessoes::novo(self.config())
    }

    fn registros(&self) -> Vec<Registro> {
        let Ok(d) = fs::read_dir(self.p("g")) else { return Vec::new() };
        d.flatten()
            .filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".json").and_then(|n| n.parse::<u32>().ok()))
            .filter_map(|pid| ler_registro(&self.p("g"), pid))
            .collect()
    }

    fn sockets(&self) -> usize {
        fs::read_dir(self.p("g")).map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".sock")).count()).unwrap_or(0)
    }

    /// Tudo o que o Claude falso escreveu nos transcripts desta conta.
    fn transcripts(&self) -> String {
        let mut out = String::new();
        let Ok(d) = fs::read_dir(self.p("conta/projects")) else { return out };
        for proj in d.flatten() {
            for f in fs::read_dir(proj.path()).into_iter().flatten().flatten() {
                out.push_str(&fs::read_to_string(f.path()).unwrap_or_default());
            }
        }
        out
    }
}

impl Drop for Ambiente {
    /// Sobrou guardião deste teste (falhou no meio)? Encerra pelo PID do registro, que é de um processo que o teste abriu.
    fn drop(&mut self) {
        for r in self.registros() {
            for pid in [r.pid, r.guardiao] {
                // SAFETY: sinal para um PID que este teste criou (o guardião e o processo dele), conferido pelo registro.
                unsafe {
                    libc::kill(pid as i32, libc::SIGKILL);
                }
            }
        }
    }
}

fn esperar(ms: u64, mut cond: impl FnMut() -> bool) -> bool {
    let limite = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < limite {
        if cond() {
            return true;
        }
        thread::sleep(Duration::from_millis(25));
    }
    cond()
}

/// Lê a saída até aparecer `texto` (devolve tudo o que leu).
fn ler_ate(rx: &Receiver<Saida>, texto: &str, acumulado: &mut String) -> bool {
    let limite = Instant::now() + Duration::from_secs(10);
    while !acumulado.contains(texto) {
        let falta = limite.saturating_duration_since(Instant::now());
        match rx.recv_timeout(falta) {
            Ok(Saida::Dados(d)) => acumulado.push_str(&d),
            Ok(Saida::Fim(c)) => {
                acumulado.push_str(&format!("[fim {c}]"));
                return acumulado.contains(texto);
            }
            Err(_) => return false,
        }
    }
    true
}

fn fim(rx: &Receiver<Saida>) -> Option<i32> {
    let limite = Instant::now() + Duration::from_secs(10);
    loop {
        match rx.recv_timeout(limite.saturating_duration_since(Instant::now())) {
            Ok(Saida::Fim(c)) => return Some(c),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

fn tem_node() -> bool {
    Command::new("node").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Espera a vez dele terminar (sem nada na fila nem trabalhando).
fn parado(s: &Sessoes, id: &str, ms: u64) -> bool {
    esperar(ms, || s.estado(id).is_ok_and(|e| !e.ocupado && e.fila.is_empty()))
}

// ---------------------------------------------------------------- terminal (pty)

#[test]
fn shell_num_pty_entrada_saida_tela_tamanho_e_fechar() {
    let amb = Ambiente::novo();
    let s = amb.sessoes();
    let info = s.criar_shell(&amb.projeto(), None, Some(80), Some(24)).unwrap();
    assert!(info.shell);
    assert_eq!(info.agent_id, format!("shell:{}", info.pid));
    let a = s.assinar(&info.id).unwrap();
    assert_eq!((a.cols, a.rows), (80, 24));
    let mut saida = String::new();
    s.entrada(&info.id, "echo oi-$((40+2)); pwd\n").unwrap();
    assert!(ler_ate(&a.saida, "oi-42", &mut saida), "{saida:?}");
    assert!(ler_ate(&a.saida, &amb.projeto(), &mut saida), "{saida:?}");
    // quem assina depois recebe a tela montada
    let b = s.assinar(&info.id).unwrap();
    assert!(b.tela.contains("oi-42"), "{:?}", b.tela);
    // redimensionar chega no pty
    s.redimensionar(&info.id, 100, 30).unwrap();
    s.entrada(&info.id, "stty size\n").unwrap();
    // fecha logo em seguida, sem esperar o prompt (o bash pode estar entre o comando e o readline)
    assert!(ler_ate(&a.saida, "30 100", &mut saida), "{saida:?}");
    // o registro do guardião tem o PtyInfo (para reconectar com o mesmo id)
    let r = ler_registro(&amb.p("g"), info.pid).unwrap();
    assert_eq!(r.info.unwrap().id, info.id);
    // fechar: o processo sai, o fim chega e o guardião some
    s.fechar(&info.id).unwrap();
    // o bash pode anotar o SIGHUP e só sair no segundo (o guardião repete o sinal depois de 2 s)
    assert!(fim(&a.saida).is_some());
    assert!(esperar(5_000, || amb.sockets() == 0));
    let l = s.listar();
    assert!(l[0].exited_at.is_some());
    s.fechar(&info.id).unwrap();
    assert!(s.listar().is_empty());
}

#[test]
fn claude_no_terminal_com_nome_e_pedido_e_o_ambiente_da_conta() {
    let amb = Ambiente::novo();
    let script = amb.p("claude-pty");
    fs::write(&script, "#!/bin/sh\necho \"args:[$*]\"\necho \"cfg:$CLAUDE_CONFIG_DIR nat:${ESCRITORIO_NATIVO:-nao} term:$TERM\"\nread x\necho \"lido:$x\"\nsleep 30\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let mut cfg = amb.config();
    cfg.claude_bin = script;
    cfg.env.as_mut().unwrap().insert("ESCRITORIO_NATIVO".into(), "1".into());
    cfg.env.as_mut().unwrap().insert("CLAUDECODE".into(), "1".into());
    let s = Sessoes::novo(cfg);
    let info = s.criar_terminal(NovaSessao { cwd: amb.projeto(), prompt: Some("faça X".into()), nome: Some("teste".into()), ..Default::default() }).unwrap();
    assert!(!info.nativo);
    assert_eq!(info.agent_id, format!("teste:{}", info.pid));
    let a = s.assinar(&info.id).unwrap();
    let mut saida = a.tela.clone();
    assert!(ler_ate(&a.saida, "nat:nao term:xterm-256color", &mut saida), "{saida:?}");
    assert!(saida.contains("args:[-n teste -- faça X]"), "{saida:?}");
    assert!(saida.contains(&format!("cfg:{}", amb.p("conta").display())), "{saida:?}");
    s.entrada(&info.id, "abc\r").unwrap();
    assert!(ler_ate(&a.saida, "lido:abc", &mut saida), "{saida:?}");
    s.fechar(&info.id).unwrap();
    assert!(fim(&a.saida).is_some());
    assert!(esperar(5_000, || amb.sockets() == 0));
}

#[test]
fn o_app_fecha_e_o_guardiao_volta_com_a_tela() {
    let amb = Ambiente::novo();
    let s = amb.sessoes();
    let info = s.criar_shell(&amb.projeto(), None, None, None).unwrap();
    let a = s.assinar(&info.id).unwrap();
    let mut saida = String::new();
    s.entrada(&info.id, "printf '\\033[?2004h'; echo antes-$((1+1))\n").unwrap();
    assert!(ler_ate(&a.saida, "antes-2", &mut saida));
    // o app cai: larga o guardião sem encerrar
    s.soltar();
    drop(s);
    thread::sleep(Duration::from_millis(200));
    assert_eq!(amb.sockets(), 1);
    assert!(rustix::process::test_kill_process(rustix::process::Pid::from_raw(info.pid as i32).unwrap()).is_ok());

    // o app novo acha o guardião, com o mesmo PtyInfo e a tela de antes (com o modo de colagem)
    let s2 = amb.sessoes();
    assert_eq!(s2.adotar(), 1);
    let l = s2.listar();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].id, info.id);
    assert!(l[0].exited_at.is_none());
    assert!(esperar(5_000, || s2.assinar(&info.id).is_ok_and(|a| a.tela.contains("antes-2"))));
    let b = s2.assinar(&info.id).unwrap();
    assert!(b.tela.contains("\x1b[?2004h"), "{:?}", b.tela);
    let mut saida = String::new();
    s2.entrada(&info.id, "echo depois-$((2+1))\n").unwrap();
    assert!(ler_ate(&b.saida, "depois-3", &mut saida));
    // um app novo com o anterior ainda ligado: o guardião passa a falar com o novo
    let s3 = amb.sessoes();
    assert_eq!(s3.adotar(), 1);
    let c = s3.assinar(&info.id).unwrap();
    assert!(esperar(5_000, || s3.assinar(&info.id).is_ok_and(|a| a.tela.contains("depois-3"))));
    // os ids continuam a contagem
    let outro = s3.criar_shell(&amb.projeto(), None, None, None).unwrap();
    let seq = |id: &str| id[1..].split('-').next().unwrap().parse::<u64>().unwrap();
    assert!(seq(&outro.id) > seq(&info.id));
    s3.fechar(&info.id).unwrap();
    s3.fechar(&outro.id).unwrap();
    assert!(fim(&c.saida).is_some());
    assert!(esperar(5_000, || amb.sockets() == 0));
}

#[test]
fn guardiao_morto_e_limpo() {
    let amb = Ambiente::novo();
    fs::write(amb.p("g/999999.sock"), "").unwrap();
    fs::write(amb.p("g/999999.json"), "{}").unwrap();
    let s = amb.sessoes();
    assert_eq!(s.adotar(), 0);
    assert!(!amb.p("g/999999.sock").exists());
    assert!(!amb.p("g/999999.json").exists());
}

// ---------------------------------------------------------------- conversa nativa (Claude falso)

#[test]
fn conversa_nativa_mensagem_resposta_permissao_pergunta_recusa_e_interrupcao() {
    if !tem_node() {
        eprintln!("sem node: pulando a conversa nativa");
        return;
    }
    let amb = Ambiente::novo();
    let s = amb.sessoes();
    let eventos = s.eventos();
    let info = s.criar_nativa(NovaSessao { cwd: amb.projeto(), prompt: Some("oi".into()), nome: Some("teste".into()), ..Default::default() }).unwrap();
    assert!(info.nativo);
    assert!(s.estado(&info.id).unwrap().ocupado);
    // a resposta: estado ao vivo, depois o fim do turno com o contexto
    assert!(esperar(10_000, || s.estado(&info.id).is_ok_and(|e| e.ao_vivo.is_some_and(|a| a.texto.contains("Recebi")))));
    assert!(parado(&s, &info.id, 10_000));
    let e = s.estado(&info.id).unwrap();
    assert_eq!(e.contexto_usados, Some(64_602));
    assert_eq!(e.contexto_janela, Some(200_000));
    assert_eq!(e.modelo.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(e.comandos.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["compact", "context"]);
    assert_eq!(e.modelos.len(), 3);
    assert!(amb.transcripts().contains("Recebi: “oi”"));
    assert!(eventos.try_iter().any(|e| e == Evento::Estado { id: info.id.clone() }));

    // pedido de permissão: aprovar com o "sempre permitir"
    s.nativo_enviar(&info.id, "rode os testes com permissão", vec![]).unwrap();
    assert!(esperar(10_000, || !s.pedidos().is_empty()));
    let p = s.pedidos()[0].clone();
    assert_eq!(p.tool, "Bash");
    assert_eq!(p.title, "Bash(npm test -- --run)");
    assert!(p.nativo);
    assert_eq!(p.suggestions[0].rules, ["Bash(npm test:*)"]);
    assert_eq!(p.suggestions[0].destination, "localSettings");
    assert_eq!(s.pedidos_por_agente()[0].0, info.agent_id);
    assert_eq!(s.responder(&p.id, Decisao::Aprovar { sugestao: Some(0) }), ResultadoDecisao::Ok);
    assert!(parado(&s, &info.id, 10_000));
    assert!(amb.transcripts().contains("42 testes"));
    assert!(eventos.try_iter().any(|e| matches!(e, Evento::Aviso { pergunta: false, .. })));

    // pergunta: respondida por posição, o Claude recebe os textos originais
    s.nativo_enviar(&info.id, "me faça uma pergunta", vec![]).unwrap();
    assert!(esperar(10_000, || !s.pedidos().is_empty()));
    let q = s.pedidos()[0].clone();
    assert_eq!(q.tool, "AskUserQuestion");
    assert_eq!(q.questions.len(), 2);
    let respostas = vec![Resposta { pergunta: 0, opcoes: vec![1], outro: None }, Resposta { pergunta: 1, opcoes: vec![0, 2], outro: None }];
    assert_eq!(s.responder(&q.id, Decisao::Responder(respostas)), ResultadoDecisao::Ok);
    assert!(parado(&s, &info.id, 10_000));
    let t = amb.transcripts();
    assert!(t.contains("**Quem vê as telas novas do CRM?** Só administradores"), "{t}");
    assert!(t.contains("**Quais seções entram no menu?** Negócios, Atividades"), "{t}");

    // recusar com motivo
    s.nativo_enviar(&info.id, "permissão de novo", vec![]).unwrap();
    assert!(esperar(10_000, || !s.pedidos().is_empty()));
    let p = s.pedidos()[0].clone();
    assert_eq!(s.responder(&p.id, Decisao::Recusar { motivo: Some("agora não".into()), interromper: false }), ResultadoDecisao::Ok);
    assert!(parado(&s, &info.id, 10_000));
    assert!(amb.transcripts().contains("Entendido, não rodei. (Recusado pelo usuário no Office: agora não)"));

    // interromper uma resposta longa
    s.nativo_enviar(&info.id, "um texto longo", vec![]).unwrap();
    assert!(esperar(10_000, || s.estado(&info.id).is_ok_and(|e| e.ao_vivo.is_some_and(|a| a.texto.contains("Linha 2")))));
    let antes = Instant::now();
    s.interromper(&info.id).unwrap();
    assert!(parado(&s, &info.id, 3_000));
    assert!(antes.elapsed() < Duration::from_secs(3));
    assert!(amb.transcripts().contains("[Request interrupted by user]"));
    assert!(!amb.transcripts().contains("Linha 30 de uma resposta"));

    // modo e modelo pelo canal
    s.mudar_modo(&info.id, "plan").unwrap();
    s.mudar_modelo(&info.id, "haiku").unwrap();
    assert_eq!(s.estado(&info.id).unwrap().modo, "plan");

    // encerrar
    s.fechar(&info.id).unwrap();
    assert!(esperar(10_000, || s.estado(&info.id).is_ok_and(|e| e.encerrado.is_some())));
    assert!(esperar(5_000, || amb.sockets() == 0));
}

#[test]
fn conversa_nativa_sobrevive_ao_app_com_o_pedido_em_aberto() {
    if !tem_node() {
        eprintln!("sem node: pulando a conversa nativa");
        return;
    }
    let amb = Ambiente::novo();
    let s = amb.sessoes();
    let info = s.criar_nativa(NovaSessao { cwd: amb.projeto(), ..Default::default() }).unwrap();
    assert!(esperar(10_000, || s.estado(&info.id).is_ok_and(|e| !e.comandos.is_empty())));
    s.nativo_enviar(&info.id, "rode com permissão", vec![]).unwrap();
    assert!(esperar(10_000, || !s.pedidos().is_empty()));
    // o app fecha no meio do turno, com o pedido em aberto
    s.soltar();
    drop(s);
    thread::sleep(Duration::from_millis(200));

    let s2 = amb.sessoes();
    assert_eq!(s2.adotar(), 1);
    assert!(esperar(5_000, || s2.estado(&info.id).is_ok_and(|e| e.ocupado && !e.comandos.is_empty())));
    assert!(esperar(5_000, || s2.pedidos().len() == 1));
    let e = s2.estado(&info.id).unwrap();
    assert!(e.fila.is_empty(), "a mensagem já lida antes de fechar não volta à fila");
    assert_eq!(e.modelo.as_deref(), Some("claude-opus-5-5"));
    let p = s2.pedidos()[0].clone();
    assert_eq!(p.tool, "Bash");
    assert_eq!(s2.responder(&p.id, Decisao::Aprovar { sugestao: None }), ResultadoDecisao::Ok);
    assert!(parado(&s2, &info.id, 10_000));
    assert!(amb.transcripts().contains("42 testes"));
    // e segue conversando
    s2.nativo_enviar(&info.id, "obrigado", vec![]).unwrap();
    assert!(esperar(10_000, || amb.transcripts().contains("Recebi: “obrigado”")));
    assert!(parado(&s2, &info.id, 10_000));
    s2.fechar(&info.id).unwrap();
    assert!(esperar(10_000, || s2.estado(&info.id).is_ok_and(|e| e.encerrado == Some(0))));
    assert!(esperar(5_000, || amb.sockets() == 0));
}

// ---------------------------------------------------------------- sessão de fora: assumir e encerrar

/// Uma sessão "de fora" (aberta noutro terminal): o Claude falso parado, registrado na conta do teste.
fn sessao_de_fora(amb: &Ambiente) -> (Child, String) {
    let filho = Command::new(amb.claude())
        .current_dir(amb.p("projeto"))
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", amb.p("home"))
        .env("CLAUDE_CONFIG_DIR", amb.p("conta"))
        .env("FAKE_EXTERNO", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let reg = amb.p(&format!("conta/sessions/{}.json", filho.id()));
    assert!(esperar(10_000, || fs::read_to_string(&reg).is_ok_and(|t| t.contains("sessionId"))));
    let v: Value = serde_json::from_str(&fs::read_to_string(&reg).unwrap()).unwrap();
    (filho, v["sessionId"].as_str().unwrap().to_string())
}

fn com_agente(amb: &Ambiente, id: String, sessao: String) -> Sessoes {
    let mut cfg = amb.config();
    let cwd = amb.projeto();
    cfg.agente = Some(Arc::new(move |pedido: &str| (pedido == id).then(|| AgenteRef { id: id.clone(), principal: true, conta: "teste".into(), session_id: sessao.clone(), cwd: Some(cwd.clone()), pai: None })));
    Sessoes::novo(cfg)
}

fn saiu(filho: &mut Child) -> bool {
    esperar(10_000, || filho.try_wait().is_ok_and(|s| s.is_some()))
}

#[test]
fn assumir_uma_sessao_de_fora_encerra_la_e_continua_aqui() {
    if !tem_node() {
        eprintln!("sem node: pulando");
        return;
    }
    let amb = Ambiente::novo();
    let (mut filho, sessao) = sessao_de_fora(&amb);
    let agente = format!("teste:{}", filho.id());
    let s = com_agente(&amb, agente.clone(), sessao.clone());
    let info = s.assumir(&agente, Abrir::default()).unwrap();
    assert!(saiu(&mut filho));
    assert!(info.nativo);
    assert_eq!(info.resumed.as_deref(), Some(sessao.as_str()));
    assert_eq!(info.from_agent.as_deref(), Some(agente.as_str()));
    // a mesma conversa continua aqui
    s.nativo_enviar(&info.id, "continuando", vec![]).unwrap();
    assert!(parado(&s, &info.id, 10_000));
    let t = fs::read_to_string(amb.p(&format!("conta/projects/{}/{sessao}.jsonl", sessoes::ultima::pasta_do_projeto(&amb.projeto())))).unwrap();
    assert!(t.contains("conserte o build") && t.contains("Recebi: “continuando”"), "{t}");
    s.fechar(&info.id).unwrap();
    assert!(esperar(5_000, || amb.sockets() == 0));
}

#[test]
fn encerrar_uma_sessao_de_fora_so_quando_o_registro_confere() {
    if !tem_node() {
        eprintln!("sem node: pulando");
        return;
    }
    let amb = Ambiente::novo();
    let (mut filho, sessao) = sessao_de_fora(&amb);
    let agente = format!("teste:{}", filho.id());
    // agente com outra sessão no registro: não encerra ninguém
    let errado = com_agente(&amb, agente.clone(), "11111111-2222-4333-8444-555555555555".into());
    assert_eq!(errado.encerrar_agente(&agente).unwrap_err().mensagem, "o processo não é mais desta sessão");
    assert!(filho.try_wait().unwrap().is_none());
    let s = com_agente(&amb, agente.clone(), sessao);
    s.encerrar_agente(&agente).unwrap();
    assert!(saiu(&mut filho));
    assert!(s.listar().is_empty());
}
