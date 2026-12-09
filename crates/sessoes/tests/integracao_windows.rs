//! Sessões de verdade no Windows: o guardião (o binário `sessoes-guardiao` deste crate), o `cmd.exe` num pseudoconsole
//! (ConPTY), o socket AF_UNIX e o Node fazendo o papel do Claude Code (o executável é o `node.exe`; o script vai nos
//! argumentos do Claude). Os mesmos caminhos de `integracao.rs`, que usa o shell do Unix. Tudo numa pasta temporária
//! própria; processo só se encerra pelo PID que o próprio teste criou.

#![cfg(windows)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use sessoes::comum::{Registro, ler_registro};
use sessoes::{Abrir, AgenteRef, Config, Conta, NovaSessao, Saida, Sessoes};

const GUARDIAO: &str = env!("CARGO_BIN_EXE_sessoes-guardiao");

struct Ambiente {
    tmp: tempfile::TempDir,
}

/// O `node.exe` do PATH (os testes com o Claude falso pulam sem ele).
fn node() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join("node.exe")).find(|f| f.is_file())
}

fn cmd_exe() -> PathBuf {
    PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\cmd.exe")
}

impl Ambiente {
    fn novo() -> Ambiente {
        let tmp = tempfile::Builder::new().prefix("esrs").tempdir().unwrap();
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

    fn falso() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("claude-falso.mjs")
    }

    /// O "Claude" é o Node com `script` antes dos argumentos do Claude; as sessões abrem no terminal.
    fn config_com(&self, script: Option<PathBuf>) -> Config {
        let mut cfg = Config::novo(node().unwrap_or_else(cmd_exe), vec![Conta { id: "teste".into(), dir: self.p("conta"), padrao: false }]);
        cfg.pasta = self.p("g");
        cfg.guardiao = vec![GUARDIAO.into()];
        cfg.shell = Some(cmd_exe());
        cfg.nativo = false;
        if let Some(s) = script {
            cfg.args_claude = Some(Arc::new(move |_cwd: &str| vec![s.to_string_lossy().into_owned()]));
        }
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        cfg.env = Some(BTreeMap::from([
            ("PATH".to_string(), var("PATH")),
            ("SystemRoot".to_string(), var("SystemRoot")),
            ("TEMP".to_string(), var("TEMP")),
            ("USERPROFILE".to_string(), self.p("home").to_string_lossy().into_owned()),
            ("HOME".to_string(), self.p("home").to_string_lossy().into_owned()),
            ("PROMPT".to_string(), "$G ".to_string()),
        ]));
        cfg
    }

    fn sessoes(&self) -> Sessoes {
        Sessoes::novo(self.config_com(None))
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
}

impl Drop for Ambiente {
    /// Sobrou guardião deste teste (falhou no meio)? Encerra pelo PID do registro, que é de um processo que o teste abriu.
    fn drop(&mut self) {
        for r in self.registros() {
            for pid in [r.pid, r.guardiao] {
                let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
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
    let limite = Instant::now() + Duration::from_secs(15);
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
    let limite = Instant::now() + Duration::from_secs(15);
    loop {
        match rx.recv_timeout(limite.saturating_duration_since(Instant::now())) {
            Ok(Saida::Fim(c)) => return Some(c),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

// ---------------------------------------------------------------- terminal (ConPTY)

/// O guardião roda de uma cópia do programa na pasta das sessões: o programa em si continua livre para ser trocado
/// (atualizar ou recompilar com sessões abertas), e a segunda sessão usa a mesma cópia.
#[test]
fn guardiao_roda_de_uma_copia_e_o_programa_fica_livre() {
    let amb = Ambiente::novo();
    let s = amb.sessoes();
    let a = s.criar_shell(&amb.projeto(), None, Some(80), Some(24)).unwrap();
    let b = s.criar_shell(&amb.projeto(), None, Some(80), Some(24)).unwrap();
    let copias: Vec<String> = fs::read_dir(amb.p("g"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("guardiao-") && n.ends_with(".exe"))
        .collect();
    assert_eq!(copias.len(), 1, "{copias:?}");
    // um executável em uso não abre para escrita no Windows
    assert!(fs::OpenOptions::new().write(true).open(GUARDIAO).is_ok(), "o programa do guardião ficou preso");
    for id in [&a.id, &b.id] {
        s.fechar(id).unwrap();
    }
    assert!(esperar(10_000, || amb.registros().is_empty()), "{:?}", amb.registros());
}

#[test]
fn shell_no_pseudoconsole_entrada_saida_tela_tamanho_e_fechar() {
    let amb = Ambiente::novo();
    let s = amb.sessoes();
    let info = s.criar_shell(&amb.projeto(), None, Some(80), Some(24)).unwrap();
    assert!(info.shell);
    let a = s.assinar(&info.id).unwrap();
    assert_eq!((a.cols, a.rows), (80, 24));
    let mut saida = String::new();
    // (o texto procurado só aparece na saída, não no que foi digitado)
    s.entrada(&info.id, "set /a 1000+42\r").unwrap();
    assert!(ler_ate(&a.saida, "1042", &mut saida), "{saida:?}");
    s.entrada(&info.id, "cd\r").unwrap();
    assert!(ler_ate(&a.saida, &amb.projeto(), &mut saida), "{saida:?}");
    // quem assina depois recebe a tela montada
    let b = s.assinar(&info.id).unwrap();
    assert!(b.tela.contains("1042"), "{:?}", b.tela);
    // redimensionar chega no pseudoconsole (o `mode con` mostra as colunas)
    s.redimensionar(&info.id, 100, 30).unwrap();
    s.entrada(&info.id, "mode con\r").unwrap();
    assert!(ler_ate(&a.saida, "100", &mut saida), "{saida:?}");
    // o registro do guardião tem o PtyInfo (para reconectar com o mesmo id)
    let r = ler_registro(&amb.p("g"), info.pid).unwrap();
    assert_eq!(r.info.unwrap().id, info.id);
    // fechar: o processo sai (o job encerra), o fim chega e o guardião some
    s.fechar(&info.id).unwrap();
    assert!(fim(&a.saida).is_some());
    assert!(esperar(5_000, || amb.sockets() == 0));
    let l = s.listar();
    assert!(l[0].exited_at.is_some());
    s.fechar(&info.id).unwrap();
    assert!(s.listar().is_empty());
}

#[test]
fn claude_no_terminal_com_nome_e_pedido_e_o_ambiente_da_conta() {
    if node().is_none() {
        eprintln!("sem node: pulando");
        return;
    }
    let amb = Ambiente::novo();
    let script = amb.p("claude-pty.cjs");
    fs::write(
        &script,
        r#"console.log(`args:[${process.argv.slice(2).join(' ')}]`);
console.log(`cfg:${process.env.CLAUDE_CONFIG_DIR} nat:${process.env.ESCRITORIO_NATIVO || 'nao'} term:${process.env.TERM}`);
process.stdin.once('data', (d) => { console.log(`lido:${String(d).trim()}`); setTimeout(() => {}, 30000); });
"#,
    )
    .unwrap();
    let mut cfg = amb.config_com(Some(script));
    cfg.env.as_mut().unwrap().insert("ESCRITORIO_NATIVO".into(), "1".into());
    cfg.env.as_mut().unwrap().insert("CLAUDECODE".into(), "1".into());
    let s = Sessoes::novo(cfg);
    let info = s.criar_terminal(NovaSessao { cwd: amb.projeto(), prompt: Some("faça \"X\" já".into()), nome: Some("teste".into()), ..Default::default() }).unwrap();
    assert!(!info.nativo);
    assert_eq!(info.agent_id, format!("teste:{}", info.pid));
    let a = s.assinar(&info.id).unwrap();
    let mut saida = a.tela.clone();
    assert!(ler_ate(&a.saida, "nat:nao term:xterm-256color", &mut saida), "{saida:?}");
    // os argumentos chegam inteiros (espaço, aspas e acento)
    assert!(saida.contains("args:[-n teste -- faça \"X\" já]"), "{saida:?}");
    assert!(saida.contains(&format!("cfg:{}", amb.p("conta").display())), "{saida:?}");
    s.entrada(&info.id, "abc\r").unwrap();
    assert!(ler_ate(&a.saida, "lido:abc", &mut saida), "{saida:?}");
    s.fechar(&info.id).unwrap();
    assert!(fim(&a.saida).is_some());
    assert!(esperar(5_000, || amb.sockets() == 0));
}

/// Um "Claude" no Node como o de verdade no terminal: teclado cru, um processo filho (o papel de um servidor MCP, que ele
/// não encerra ao sair: quem leva é o job do guardião), Ctrl+C pede confirmação e o segundo sai.
const CLAUDE_CTRL_C: &str = r#"const { spawn } = require('child_process');
const neto = spawn(process.execPath, ['-e', 'setTimeout(() => {}, 120000)'], { stdio: 'ignore' });
process.stdin.setRawMode(true);
process.stdin.resume();
console.log(`neto:${neto.pid}:`);
let antes = 0;
process.stdin.on('data', (d) => {
  for (const c of String(d)) {
    if (c !== '\x03') continue;
    if (Date.now() - antes < 2000) { console.log('saindo'); process.exit(0); }
    antes = Date.now();
    console.log('Press Ctrl-C again to exit');
  }
});
"#;

fn neto(saida: &str) -> u32 {
    saida.split("neto:").nth(1).and_then(|r| r.split(':').next()).and_then(|n| n.trim().parse().ok()).expect("o pid do neto")
}

#[test]
fn ctrl_c_duas_vezes_no_claude_encerra_a_sessao_daqui() {
    if node().is_none() {
        eprintln!("sem node: pulando");
        return;
    }
    let amb = Ambiente::novo();
    let script = amb.p("claude-ctrl-c.cjs");
    fs::write(&script, CLAUDE_CTRL_C).unwrap();
    let s = Sessoes::novo(amb.config_com(Some(script)));
    let info = s.criar_terminal(NovaSessao { cwd: amb.projeto(), ..Default::default() }).unwrap();
    let a = s.assinar(&info.id).unwrap();
    let mut saida = a.tela.clone();
    assert!(ler_ate(&a.saida, "neto:", &mut saida), "{saida:?}");
    let filho = neto(&saida);
    // o primeiro Ctrl+C chega como tecla (\x03 no pseudoconsole), não derruba ninguém
    s.entrada(&info.id, "\x03").unwrap();
    assert!(ler_ate(&a.saida, "again to exit", &mut saida), "{saida:?}");
    assert!(s.listar()[0].exited_at.is_none());
    assert!(sessoes::procinfo::pid_alive(info.pid));
    // o segundo sai: o fim chega, a sessão fica encerrada e o guardião some
    s.entrada(&info.id, "\x03").unwrap();
    assert!(fim(&a.saida).is_some(), "{saida:?}");
    assert!(s.listar()[0].exited_at.is_some());
    assert!(esperar(5_000, || !sessoes::procinfo::pid_alive(info.pid)));
    // até o escritório ver, o agente ainda parece vivo: encerrar não tem o que encerrar, assumir não abre nada
    s.encerrar_agente(&info.agent_id).unwrap();
    assert_eq!(s.assumir(&info.agent_id, Abrir::default()).unwrap_err().status, 409);
    assert!(esperar(10_000, || amb.sockets() == 0));
    assert!(esperar(10_000, || !sessoes::procinfo::pid_alive(filho)), "o processo filho do Claude ficou vivo");
}

#[test]
fn encerrar_leva_o_claude_e_o_que_ele_abriu() {
    if node().is_none() {
        eprintln!("sem node: pulando");
        return;
    }
    let amb = Ambiente::novo();
    let script = amb.p("claude-ctrl-c.cjs");
    fs::write(&script, CLAUDE_CTRL_C).unwrap();
    let s = Sessoes::novo(amb.config_com(Some(script)));
    let info = s.criar_terminal(NovaSessao { cwd: amb.projeto(), ..Default::default() }).unwrap();
    let a = s.assinar(&info.id).unwrap();
    let mut saida = a.tela.clone();
    assert!(ler_ate(&a.saida, "neto:", &mut saida), "{saida:?}");
    let filho = neto(&saida);
    assert!(sessoes::procinfo::pid_alive(filho));
    // o botão Encerrar: o pseudoconsole fecha e, sem sair a tempo, o job leva o Claude e o filho dele
    s.encerrar_agente(&info.agent_id).unwrap();
    assert!(fim(&a.saida).is_some());
    assert!(esperar(10_000, || !sessoes::procinfo::pid_alive(info.pid)));
    assert!(esperar(10_000, || !sessoes::procinfo::pid_alive(filho)), "o processo filho do Claude ficou vivo");
    assert!(esperar(10_000, || amb.sockets() == 0));
}

#[test]
fn o_app_fecha_e_o_guardiao_volta_com_a_tela() {
    let amb = Ambiente::novo();
    let s = amb.sessoes();
    let info = s.criar_shell(&amb.projeto(), None, None, None).unwrap();
    let a = s.assinar(&info.id).unwrap();
    let mut saida = String::new();
    s.entrada(&info.id, "set /a 2000+2\r").unwrap();
    assert!(ler_ate(&a.saida, "2002", &mut saida), "{saida:?}");
    // o app cai: larga o guardião sem encerrar
    s.soltar();
    drop(s);
    thread::sleep(Duration::from_millis(200));
    assert_eq!(amb.sockets(), 1);
    assert!(sessoes::procinfo::pid_alive(info.pid));

    // o app novo acha o guardião, com o mesmo PtyInfo e a tela de antes
    let s2 = amb.sessoes();
    assert_eq!(s2.adotar(), 1);
    let l = s2.listar();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].id, info.id);
    assert!(l[0].exited_at.is_none());
    assert!(esperar(5_000, || s2.assinar(&info.id).is_ok_and(|a| a.tela.contains("2002"))));
    let b = s2.assinar(&info.id).unwrap();
    let mut saida = String::new();
    s2.entrada(&info.id, "set /a 3000+3\r").unwrap();
    assert!(ler_ate(&b.saida, "3003", &mut saida), "{saida:?}");
    // um app novo com o anterior ainda ligado: o guardião passa a falar com o novo
    let s3 = amb.sessoes();
    assert_eq!(s3.adotar(), 1);
    let c = s3.assinar(&info.id).unwrap();
    assert!(esperar(5_000, || s3.assinar(&info.id).is_ok_and(|a| a.tela.contains("3003"))));
    s3.fechar(&info.id).unwrap();
    assert!(fim(&c.saida).is_some());
    assert!(esperar(5_000, || amb.sockets() == 0));
    assert!(esperar(5_000, || !sessoes::procinfo::pid_alive(info.pid)));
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

#[test]
fn le_o_proprio_processo() {
    let eu = sessoes::procinfo::read_proc_info(std::process::id()).unwrap();
    let agora = sessoes::agora_ms();
    assert!(eu.start_ms <= agora + 2_000 && eu.start_ms > agora - 3_600_000, "{eu:?}");
    assert!(eu.name.to_ascii_lowercase().ends_with(".exe"), "{eu:?}");
    assert!(sessoes::procinfo::pid_alive(std::process::id()));
    assert!(sessoes::procinfo::read_proc_info(0).is_none());
}

// ---------------------------------------------------------------- sessões de fora (Claude falso no Node)

/// Uma sessão "de fora" (aberta noutro terminal): o Claude falso parado, registrado na conta do teste.
fn sessao_de_fora(amb: &Ambiente) -> (Child, String) {
    let filho = Command::new(node().unwrap())
        .arg(Ambiente::falso())
        .current_dir(amb.p("projeto"))
        .env("USERPROFILE", amb.p("home"))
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
    let mut cfg = amb.config_com(Some(Ambiente::falso()));
    let cwd = amb.projeto();
    cfg.agente = Some(Arc::new(move |pedido: &str| (pedido == id).then(|| AgenteRef { id: id.clone(), principal: true, conta: "teste".into(), session_id: sessao.clone(), cwd: Some(cwd.clone()), pai: None })));
    Sessoes::novo(cfg)
}

fn saiu(filho: &mut Child) -> bool {
    esperar(10_000, || filho.try_wait().is_ok_and(|s| s.is_some()))
}

#[test]
fn assumir_uma_sessao_de_fora_encerra_la_e_continua_aqui() {
    if node().is_none() {
        eprintln!("sem node: pulando");
        return;
    }
    let amb = Ambiente::novo();
    let (mut filho, sessao) = sessao_de_fora(&amb);
    let agente = format!("teste:{}", filho.id());
    let s = com_agente(&amb, agente.clone(), sessao.clone());
    let info = s.assumir(&agente, Abrir::default()).unwrap();
    assert!(saiu(&mut filho));
    assert!(!info.nativo);
    assert_eq!(info.resumed.as_deref(), Some(sessao.as_str()));
    assert_eq!(info.from_agent.as_deref(), Some(agente.as_str()));
    s.fechar(&info.id).unwrap();
    assert!(esperar(5_000, || amb.sockets() == 0));
}

#[test]
fn encerrar_uma_sessao_de_fora_so_quando_o_registro_confere() {
    if node().is_none() {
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
