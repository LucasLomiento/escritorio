//! O que a conversa do app muda nas configurações do Claude Code (permissões, hooks, skills, memória, sandbox, servidores
//! MCP, plugins): cada mudança é um comando do próprio `claude`, rodado na pasta e na conta da sessão, com um clique seu,
//! como a extensão do VS Code faz. Quem lê, confere e grava os arquivos é o Claude Code; o app não escreve no `~/.claude`.
//! Chaves (variáveis e cabeçalhos de um servidor) passam direto para o comando: não ficam no diário nem nos erros.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// As mudanças locais são rápidas; as que baixam alguma coisa (plugins), não.
const PRAZO: Duration = Duration::from_secs(30);
const PRAZO_REDE: Duration = Duration::from_secs(180);
/// O mais que se lê da saída (a lista dos plugins das lojas é longa).
const SAIDA_MAX: u64 = 16 * 1024 * 1024;

/// Um servidor MCP novo.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NovoMcp {
    pub nome: String,
    /// `local`, `user` ou `project`.
    pub escopo: String,
    /// `stdio`, `http` ou `sse`.
    pub transporte: String,
    /// O programa e os argumentos, ou só o endereço.
    pub alvo: Vec<String>,
    /// `NOME=valor`.
    pub variaveis: Vec<String>,
    /// `Nome: valor`.
    pub cabecalhos: Vec<String>,
}

/// Sem os valores: podem ser chaves.
impl std::fmt::Debug for NovoMcp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NovoMcp({}, {}, {})", self.nome, self.escopo, self.transporte)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Edicao {
    /// `efeito`: `allow`, `ask` ou `deny`; `destino`: `userSettings`, `projectSettings` ou `localSettings`.
    Regra { regra: String, efeito: String, destino: String },
    TirarRegra { regra: String, efeito: String, origem: String },
    /// O pedido inteiro do `edit-hook` (`op`, `source`, `event`, `matcher`, `hook`, `target`).
    Hook(Value),
    /// `autoMemoryEnabled` ou `autoDreamEnabled`.
    Memoria { chave: &'static str, ligada: bool },
    /// `estado`: `on`, `name-only`, `user-invocable-only` ou `off`; `nomes`: o `handles` da linha da skill.
    Skill { nome: String, estado: String, nomes: Value },
    /// Uma mudança do sandbox (`mode`, `allowUnsandboxedCommands` ou `excludeCommand`).
    Sandbox(Value),
    McpAdicionar(NovoMcp),
    McpTirar { nome: String, escopo: String },
    /// Os plugins instalados (e, com `lojas`, também os que dá para instalar).
    Plugins { lojas: bool },
    /// `aceito`: o sha256 do comando que a loja pede para rodar, depois de mostrado a você.
    PluginInstalar { id: String, escopo: String, aceito: Option<String> },
    PluginAtualizar { id: String, escopo: Option<String>, aceito: Option<String> },
    PluginTirar { id: String, escopo: Option<String> },
    PluginLigar { id: String, escopo: Option<String>, ligado: bool },
    Lojas,
    LojaAdicionar { origem: String },
    LojaAtualizar { nome: String },
    LojaTirar { nome: String },
}

/// O comando pronto para rodar.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Comando {
    pub args: Vec<String>,
    /// O que vai pela entrada (JSON).
    pub entrada: Option<String>,
    pub prazo: Duration,
    /// O que não pode aparecer num erro.
    segredos: Vec<String>,
}

/// Como o comando terminou.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Terminou {
    pub ok: bool,
    pub saida: String,
    pub erro: String,
}

/// Quem roda os comandos (nos testes, um de mentira).
pub type Rodador = std::sync::Arc<dyn Fn(&Comando, &PathBuf) -> io::Result<Terminou> + Send + Sync>;

fn v(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

impl Edicao {
    pub fn comando(&self) -> Comando {
        let local = |args: Vec<String>, entrada: Option<Value>| Comando { args, entrada: entrada.map(|e| e.to_string()), prazo: PRAZO, segredos: Vec::new() };
        let rede = |args: Vec<String>| Comando { args, prazo: PRAZO_REDE, ..Default::default() };
        // depois do "--", um nome que comece com "-" não vira opção
        let alvo = |mut a: Vec<String>, nome: &str| {
            a.extend(["--".to_string(), nome.to_string()]);
            a
        };
        let plugin = |verbo: &str, id: &str, escopo: Option<&str>, aceito: Option<&str>| {
            let mut a = v(&["plugin", verbo, "--json"]);
            if let Some(e) = escopo {
                a.extend(v(&["--scope", e]));
            }
            if let Some(s) = aceito {
                a.extend(v(&["--accept-command", s]));
            }
            alvo(a, id)
        };
        match self {
            Edicao::Regra { regra, efeito, destino } => local(v(&["edit-permission-rules", "--json"]), Some(json!({"op": "add", "rules": [regra], "behavior": efeito, "destination": destino}))),
            Edicao::TirarRegra { regra, efeito, origem } => local(v(&["edit-permission-rules", "--json"]), Some(json!({"op": "remove", "rule": regra, "behavior": efeito, "source": origem}))),
            Edicao::Hook(p) => local(v(&["edit-hook", "--json"]), Some(p.clone())),
            Edicao::Memoria { chave, ligada } => local(v(&["edit-memory-settings", "--json"]), Some(json!({*chave: ligada}))),
            Edicao::Skill { nome, estado, nomes } => {
                let mut p = json!({"name": nome, "state": estado});
                if nomes.is_object() {
                    p["handles"] = nomes.clone();
                }
                local(v(&["edit-skill-overrides", "--json"]), Some(p))
            }
            Edicao::Sandbox(p) => local(v(&["edit-sandbox-settings", "--json"]), Some(p.clone())),
            Edicao::McpAdicionar(m) => {
                let mut a = v(&["mcp", "add", "--scope", &m.escopo, "--transport", &m.transporte]);
                for x in &m.variaveis {
                    a.extend(v(&["--env", x]));
                }
                for x in &m.cabecalhos {
                    a.extend(v(&["--header", x]));
                }
                let mut a = alvo(a, &m.nome);
                a.extend(m.alvo.iter().cloned());
                let valor = |x: &String, sep: char| x.split_once(sep).map(|(_, v)| v.trim().to_string());
                let mut segredos: Vec<String> = m.variaveis.iter().filter_map(|x| valor(x, '=')).chain(m.cabecalhos.iter().filter_map(|x| valor(x, ':'))).collect();
                // os argumentos de um programa e o que vem depois do "?" num endereço também podem ser chaves
                if m.transporte == "stdio" {
                    segredos.extend(m.alvo.iter().skip(1).cloned());
                } else {
                    segredos.extend(m.alvo.iter().filter_map(|u| valor(u, '?')));
                }
                segredos.retain(|s| s.chars().count() >= 4);
                segredos.sort_by_key(|s| std::cmp::Reverse(s.len()));
                Comando { args: a, prazo: PRAZO, segredos, entrada: None }
            }
            Edicao::McpTirar { nome, escopo } => local(alvo(v(&["mcp", "remove", "--scope", escopo]), nome), None),
            Edicao::Plugins { lojas: false } => local(v(&["plugin", "list", "--json"]), None),
            Edicao::Plugins { lojas: true } => rede(v(&["plugin", "list", "--json", "--available"])),
            Edicao::PluginInstalar { id, escopo, aceito } => rede(plugin("install", id, Some(escopo), aceito.as_deref())),
            Edicao::PluginAtualizar { id, escopo, aceito } => rede(plugin("update", id, escopo.as_deref(), aceito.as_deref())),
            Edicao::PluginTirar { id, escopo } => local(plugin("uninstall", id, escopo.as_deref(), None), None),
            Edicao::PluginLigar { id, escopo, ligado } => local(plugin(if *ligado { "enable" } else { "disable" }, id, escopo.as_deref(), None), None),
            Edicao::Lojas => local(v(&["plugin", "marketplace", "list", "--json"]), None),
            Edicao::LojaAdicionar { origem } => rede(alvo(v(&["plugin", "marketplace", "add", "--json"]), origem)),
            Edicao::LojaAtualizar { nome } => rede(alvo(v(&["plugin", "marketplace", "update", "--json"]), nome)),
            Edicao::LojaTirar { nome } => local(alvo(v(&["plugin", "marketplace", "remove", "--json"]), nome), None),
        }
    }

    /// O que é só para ler: a resposta tem de ser JSON.
    fn lista(&self) -> bool {
        matches!(self, Edicao::Plugins { .. } | Edicao::Lojas)
    }
}

/// Sem as cores do terminal.
fn sem_cores(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for c in it.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
        } else if c == '\n' || !c.is_control() {
            r.push(c);
        }
    }
    r
}

fn json_de(saida: &str) -> Option<Value> {
    let s = saida.trim();
    serde_json::from_str(s).ok().or_else(|| s.lines().rev().find(|l| !l.trim().is_empty()).and_then(|l| serde_json::from_str(l.trim()).ok()))
}

/// O que o comando respondeu. Um plugin que a loja instala rodando um comando volta como `{"pedeAceite": {…}}`: o comando
/// tem de aparecer para você antes.
pub fn ler(e: &Edicao, c: &Comando, t: &Terminou) -> Result<Value, String> {
    let resposta = json_de(&t.saida);
    if t.ok {
        return match resposta {
            Some(r) => Ok(r),
            None if e.lista() => Err(tr!("não entendi a resposta do Claude Code").into()),
            None => Ok(Value::Null),
        };
    }
    if let Some(mostrado) = resposta.as_ref().and_then(|r| r.get("shownCommand")).filter(|m| m.is_object()) {
        return Ok(json!({"pedeAceite": mostrado}));
    }
    let mut erro = sem_cores(&t.erro).trim().trim_start_matches("Error: ").to_string();
    for s in &c.segredos {
        erro = erro.replace(s.as_str(), "•••");
    }
    if erro.chars().count() > 1_000 {
        erro = erro.chars().take(1_000).chain(['…']).collect();
    }
    Err(if erro.is_empty() { tr!("o Claude Code recusou a mudança").into() } else { erro })
}

/// Roda o `claude` com o comando e espera (até o prazo): chame fora da janela.
pub fn rodar(programa: &Path, c: &Comando, pasta: &Path, env: &BTreeMap<String, String>) -> io::Result<Terminou> {
    let mut filho = crate::sem_janela(&mut Command::new(programa))
        .args(&c.args)
        .current_dir(pasta)
        .env_clear()
        .envs(env)
        .stdin(if c.entrada.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let (Some(mut e), Some(texto)) = (filho.stdin.take(), c.entrada.clone()) {
        // quem saiu antes de ler já diz o erro no fim
        thread::spawn(move || {
            let _ = e.write_all(texto.as_bytes());
        });
    }
    fn leitor(r: Option<impl Read + Send + 'static>) -> mpsc::Receiver<String> {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut r) = r {
                let _ = r.by_ref().take(SAIDA_MAX).read_to_end(&mut b);
                let _ = io::copy(&mut r, &mut io::sink());
            }
            let _ = tx.send(String::from_utf8_lossy(&b).into_owned());
        });
        rx
    }
    let (saida, erro) = (leitor(filho.stdout.take()), leitor(filho.stderr.take()));
    let limite = Instant::now() + c.prazo;
    let status = loop {
        if let Some(s) = filho.try_wait()? {
            break s;
        }
        if Instant::now() >= limite {
            // o processo que este app abriu agora, pelo PID dele
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, tr!("o Claude Code não respondeu a tempo")));
        }
        thread::sleep(Duration::from_millis(30));
    };
    // um filho dele pode segurar a saída: não espera para sempre
    let resto = |rx: mpsc::Receiver<String>| rx.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    Ok(Terminou { ok: status.success(), saida: resto(saida), erro: resto(erro) })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn comandos_como_os_da_extensao() {
        let c = Edicao::Regra { regra: "Bash(npm test:*)".into(), efeito: "allow".into(), destino: "localSettings".into() }.comando();
        assert_eq!(c.args, ["edit-permission-rules", "--json"]);
        assert_eq!(serde_json::from_str::<Value>(&c.entrada.unwrap()).unwrap(), json!({"op": "add", "rules": ["Bash(npm test:*)"], "behavior": "allow", "destination": "localSettings"}));
        let c = Edicao::Memoria { chave: "autoMemoryEnabled", ligada: false }.comando();
        assert_eq!(c.entrada.as_deref(), Some(r#"{"autoMemoryEnabled":false}"#));
        let c = Edicao::Skill { nome: "x".into(), estado: "off".into(), nomes: Value::Null }.comando();
        assert!(!c.entrada.unwrap().contains("handles"));
        let c = Edicao::PluginInstalar { id: "-a@loja".into(), escopo: "user".into(), aceito: Some("ab".into()) }.comando();
        assert_eq!(c.args, ["plugin", "install", "--json", "--scope", "user", "--accept-command", "ab", "--", "-a@loja"]);
        assert!(c.prazo > PRAZO);
    }

    #[test]
    fn mcp_com_chaves_que_nao_aparecem_no_erro() {
        let e = Edicao::McpAdicionar(NovoMcp {
            nome: "docs".into(),
            escopo: "user".into(),
            transporte: "stdio".into(),
            alvo: v(&["npx", "-y", "--token=abcd1234"]),
            variaveis: v(&["CHAVE=segredo=1"]),
            cabecalhos: vec![],
        });
        assert!(!format!("{e:?}").contains("segredo"));
        let c = e.comando();
        assert_eq!(c.args, ["mcp", "add", "--scope", "user", "--transport", "stdio", "--env", "CHAVE=segredo=1", "--", "docs", "npx", "-y", "--token=abcd1234"]);
        let r = ler(&e, &c, &Terminou { ok: false, saida: String::new(), erro: "\u{1b}[31mError: \u{1b}[0mruim: segredo=1 --token=abcd1234\n".into() });
        assert_eq!(r, Err("ruim: ••• •••".into()));
        let e = Edicao::McpAdicionar(NovoMcp { transporte: "http".into(), alvo: v(&["https://x.dev/mcp?key=muitosecreta"]), cabecalhos: v(&["Authorization: Bearer zzzz"]), ..Default::default() });
        let r = ler(&e, &e.comando(), &Terminou { erro: "https://x.dev/mcp?key=muitosecreta Bearer zzzz".into(), ..Default::default() });
        assert_eq!(r, Err("https://x.dev/mcp?••• •••".into()));
    }

    #[test]
    fn respostas() {
        let lista = Edicao::Plugins { lojas: false };
        let c = lista.comando();
        let ok = |s: &str| Terminou { ok: true, saida: s.into(), erro: String::new() };
        assert_eq!(ler(&lista, &c, &ok("[\n {\"id\": \"a@b\"}\n]\n")), Ok(json!([{"id": "a@b"}])));
        assert!(ler(&lista, &c, &ok("nada")).is_err());
        let i = Edicao::PluginInstalar { id: "a@b".into(), escopo: "user".into(), aceito: None };
        assert_eq!(ler(&i, &c, &ok("Instalado")), Ok(Value::Null));
        let pede = Terminou { ok: false, saida: "Run: x\n{\"outcome\":\"failed\",\"shownCommand\":{\"command\":\"x\",\"sha256\":\"aa\"}}\n".into(), erro: "recusado".into() };
        assert_eq!(ler(&i, &c, &pede), Ok(json!({"pedeAceite": {"command": "x", "sha256": "aa"}})));
        assert!(ler(&i, &c, &Terminou::default()).is_err());
    }

    /// Um programa de verdade (o shell do sistema): entrada, saída, erro e prazo.
    #[test]
    fn roda_e_para_no_prazo() {
        let env: BTreeMap<String, String> = std::env::vars().collect();
        let pasta = std::env::temp_dir();
        let cmd = |linha: &str, entrada: Option<&str>, ms: u64| {
            let (p, a) = if cfg!(windows) { ("cmd.exe", ["/c", linha]) } else { ("/bin/sh", ["-c", linha]) };
            rodar(Path::new(p), &Comando { args: v(&a), entrada: entrada.map(String::from), prazo: Duration::from_millis(ms), segredos: vec![] }, &pasta, &env)
        };
        let t = cmd(if cfg!(windows) { "more" } else { "cat" }, Some("{\"a\":1}"), 20_000).unwrap();
        assert!(t.ok && t.saida.contains("{\"a\":1}"));
        let t = cmd("echo ruim 1>&2 && exit 3", None, 20_000).unwrap();
        assert!(!t.ok && t.erro.contains("ruim"));
        let t = cmd(if cfg!(windows) { "ping -n 20 127.0.0.1" } else { "exec sleep 20" }, None, 300);
        assert_eq!(t.unwrap_err().kind(), io::ErrorKind::TimedOut);
    }
}
