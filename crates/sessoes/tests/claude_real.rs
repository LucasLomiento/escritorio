//! A conversa nativa com o Claude Code de verdade (não o falso): só roda com `ESCRITORIO_CLAUDE_REAL` apontando para o
//! executável do `claude` (ex.: `...\npm\node_modules\@anthropic-ai\claude-code\bin\claude.exe`); sem ela, o teste
//! passa sem fazer nada. Usa a conta padrão do computador (o Claude Code grava o transcript dele, como sempre) e uma
//! pasta temporária própria como projeto; gasta pouco (o Haiku e mensagens curtas). O Remote Control só liga com
//! `ESCRITORIO_CLAUDE_REAL_RC=1`, e desliga logo. Processo só se encerra pelo PID que o próprio teste abriu.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use sessoes::comum::ler_registro;
use sessoes::{Abrir, Config, Conta, Decisao, ModoSessao, NovaSessao, ResultadoDecisao, Sessoes};

const GUARDIAO: &str = env!("CARGO_BIN_EXE_sessoes-guardiao");

struct Ambiente {
    tmp: tempfile::TempDir,
    claude: PathBuf,
}

impl Ambiente {
    fn novo(claude: PathBuf) -> Ambiente {
        let tmp = tempfile::Builder::new().prefix("esrs-real").tempdir().unwrap();
        for p in ["g", "projeto"] {
            fs::create_dir_all(tmp.path().join(p)).unwrap();
        }
        Ambiente { tmp, claude }
    }

    fn p(&self, s: &str) -> PathBuf {
        self.tmp.path().join(s)
    }

    fn projeto(&self) -> String {
        self.p("projeto").to_string_lossy().into_owned()
    }

    fn sessoes(&self) -> Sessoes {
        let casa = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap();
        let mut cfg = Config::novo(&self.claude, vec![Conta { id: "padrao".into(), dir: casa.join(".claude"), padrao: true }]);
        cfg.pasta = self.p("g");
        cfg.guardiao = vec![GUARDIAO.into()];
        cfg.nativo = true;
        // o ambiente deste processo, sem as variáveis de uma sessão do Claude Code (este teste pode rodar de dentro de uma)
        cfg.env = Some(std::env::vars().filter(|(k, _)| !k.starts_with("CLAUDE") && k != "AI_AGENT").collect::<BTreeMap<_, _>>());
        Sessoes::novo(cfg)
    }

    /// O transcript da conversa no projeto do teste (a pasta é nova: só as conversas deste teste).
    fn transcripts(&self) -> String {
        let casa = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap();
        let nome: String = self.projeto().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let dir = casa.join(".claude").join("projects").join(nome);
        let Ok(d) = fs::read_dir(&dir) else { return String::new() };
        d.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "jsonl")).filter_map(|e| fs::read_to_string(e.path()).ok()).collect()
    }
}

impl Drop for Ambiente {
    /// Sobrou processo deste teste (falhou no meio)? Encerra pelo PID do registro do guardião, que o teste abriu.
    fn drop(&mut self) {
        let Ok(d) = fs::read_dir(self.p("g")) else { return };
        for pid in d.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".json").and_then(|n| n.parse::<u32>().ok())) {
            if let Some(r) = ler_registro(&self.p("g"), pid) {
                for pid in [r.pid, r.guardiao] {
                    let mata = if cfg!(windows) { Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status() } else { Command::new("kill").arg(pid.to_string()).status() };
                    let _ = mata;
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
        thread::sleep(Duration::from_millis(100));
    }
    cond()
}

fn parado(s: &Sessoes, id: &str, ms: u64) -> bool {
    esperar(ms, || s.estado(id).is_ok_and(|e| !e.ocupado && e.fila.is_empty()))
}

#[test]
fn conversa_nativa_com_o_claude_code_de_verdade() {
    let Some(claude) = std::env::var_os("ESCRITORIO_CLAUDE_REAL").map(PathBuf::from).filter(|p| Path::new(p).is_file()) else {
        eprintln!("sem ESCRITORIO_CLAUDE_REAL: pulando o teste com o Claude Code de verdade");
        return;
    };
    let amb = Ambiente::novo(claude);
    let s = amb.sessoes();
    let info = s.criar_nativa(NovaSessao { cwd: amb.projeto(), ..Default::default() }).unwrap();
    assert!(info.nativo);
    // o initialize: comandos (com descrição) e modelos, antes de qualquer mensagem
    assert!(esperar(60_000, || s.estado(&info.id).is_ok_and(|e| !e.comandos.is_empty() && !e.modelos.is_empty())), "{:?}", s.estado(&info.id));
    let e = s.estado(&info.id).unwrap();
    assert!(e.comandos.iter().any(|c| c.name == "compact" && !c.description.is_empty()), "{:?}", e.comandos);
    assert!(e.remoto_disponivel, "o Claude Code diz que o Remote Control não está disponível");
    s.mudar_modelo(&info.id, "haiku").unwrap();

    // mensagem e resposta em streaming
    s.nativo_enviar(&info.id, "Responda só: oi", vec![]).unwrap();
    assert!(s.estado(&info.id).unwrap().ocupado);
    assert!(parado(&s, &info.id, 90_000), "{:?}", s.estado(&info.id));
    let e = s.estado(&info.id).unwrap();
    assert!(e.erro.is_none(), "{:?}", e.erro);
    assert!(e.contexto_usados.is_some_and(|n| n > 0), "{e:?}");
    assert!(amb.transcripts().contains("Responda só: oi"));

    // ferramenta com permissão: aprovar
    s.nativo_enviar(&info.id, "Use a ferramenta Write para criar o arquivo oi.txt com o texto oi. Depois diga ok.", vec![]).unwrap();
    assert!(esperar(90_000, || !s.pedidos().is_empty()), "{:?}", s.estado(&info.id));
    let p = s.pedidos()[0].clone();
    assert_eq!(p.tool, "Write");
    assert!(p.nativo);
    assert_eq!(s.responder(&p.id, Decisao::Aprovar { sugestao: None }), ResultadoDecisao::Ok);
    assert!(parado(&s, &info.id, 90_000), "{:?}", s.estado(&info.id));
    assert_eq!(fs::read_to_string(amb.p("projeto/oi.txt")).unwrap_or_default().trim(), "oi");

    // comando local (não gasta modelo): sai da fila no fim do turno
    s.nativo_enviar(&info.id, "/context", vec![]).unwrap();
    assert!(parado(&s, &info.id, 30_000), "{:?}", s.estado(&info.id));

    // interromper uma resposta longa
    s.nativo_enviar(&info.id, "Escreva os números de 1 a 400, um por linha, sem mais nada.", vec![]).unwrap();
    assert!(esperar(60_000, || s.estado(&info.id).is_ok_and(|e| e.ao_vivo.is_some() || e.tokens.is_some())));
    s.interromper(&info.id).unwrap();
    assert!(parado(&s, &info.id, 20_000), "{:?}", s.estado(&info.id));
    assert!(amb.transcripts().contains("[Request interrupted by user]"));

    // Remote Control: liga, mostra o link e desliga (só com ESCRITORIO_CLAUDE_REAL_RC=1)
    if std::env::var("ESCRITORIO_CLAUDE_REAL_RC").as_deref() == Ok("1") {
        s.controle_remoto(&info.id, true).unwrap();
        assert!(esperar(60_000, || s.estado(&info.id).is_ok_and(|e| e.remoto.as_ref().is_some_and(|r| r.url.is_some()))), "{:?}", s.estado(&info.id).map(|e| e.remoto));
        s.controle_remoto(&info.id, false).unwrap();
        assert!(esperar(30_000, || s.estado(&info.id).is_ok_and(|e| e.remoto.is_none())), "{:?}", s.estado(&info.id).map(|e| e.remoto));
    }

    // retomar: a mesma conversa no terminal e de volta na conversa nativa (`--resume`)
    let t = s.trocar_modo(&info.id, Abrir { modo: Some(ModoSessao::Terminal), ..Default::default() }).unwrap();
    assert!(!t.nativo);
    let sessao = t.resumed.clone().expect("retomada");
    assert!(esperar(30_000, || s.listar().iter().any(|p| p.id == t.id && p.exited_at.is_none())));
    thread::sleep(Duration::from_secs(5));
    let n = s.trocar_modo(&t.id, Abrir { modo: Some(ModoSessao::Nativo), ..Default::default() }).unwrap();
    assert!(n.nativo);
    assert_eq!(n.resumed.as_deref(), Some(sessao.as_str()));
    assert!(esperar(60_000, || s.estado(&n.id).is_ok_and(|e| !e.comandos.is_empty())));
    s.nativo_enviar(&n.id, "/context", vec![]).unwrap();
    assert!(parado(&s, &n.id, 30_000), "{:?}", s.estado(&n.id));
    assert!(s.estado(&n.id).unwrap().erro.is_none());

    s.fechar(&n.id).unwrap();
    assert!(esperar(20_000, || s.estado(&n.id).is_ok_and(|e| e.encerrado.is_some())));
}
