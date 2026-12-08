//! Roda o programa de uma IA: o `codex exec` (o sandbox read-only do Codex) ou o `gemini -p` (o modo de aprovação
//! padrão, que fora do modo interativo não deixa editar nem rodar comandos), na pasta da sessão. O pedido vai pela
//! entrada padrão (o `.cmd` do npm passa pelo cmd.exe, que não aceita quebra de linha num argumento); os argumentos vão
//! numa lista, sem shell. No tempo máximo (ou cancelado pelo Claude Code), o programa e os filhos dele são encerrados
//! pelo PID: o grupo do processo no Linux e no macOS, o Job Object em que ele entrou no Windows.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::Ia;

/// O tamanho máximo da resposta devolvida ao Claude, em caracteres (passando, vai cortada e com aviso).
pub const MAX_RESPOSTA: usize = 40_000;

/// O máximo guardado de cada saída do programa (o resto é lido e jogado fora).
const MAX_SAIDA: usize = 8 * 1024 * 1024;

/// O que o Claude pediu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pedido {
    pub prompt: String,
    /// Arquivos ou pastas para dar de contexto (absolutos ou relativos à pasta da sessão).
    pub caminhos: Vec<String>,
}

/// O programa a rodar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comando {
    pub programa: PathBuf,
    pub args: Vec<String>,
    /// O que vai na entrada padrão (o pedido inteiro).
    pub entrada: String,
    pub pasta: PathBuf,
    pub env: Vec<(String, String)>,
    /// O arquivo onde o programa deixa a resposta final (o `--output-last-message` do Codex).
    pub saida_em: Option<PathBuf>,
}

/// Como terminou.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fim {
    Resposta(String),
    /// O programa está instalado, mas sem login.
    SemLogin,
    Erro(String),
    TempoEsgotado,
    Cancelado,
}

/// O começo do que vai ao outro programa (em inglês: é para a outra IA).
const PREAMBULO: &str = "You are helping another AI assistant (Claude Code) that is working in this folder. Answer its request below in plain text. Read whatever you need, but do not modify any files and do not run commands that change anything.";

/// O texto do `-p` do Gemini: ele junta o que veio pela entrada padrão antes deste texto.
pub const PROMPT_GEMINI: &str = "Answer the request given above.";

/// Monta o comando de uma chamada. Os caminhos que não existem são recusados (o Claude pode corrigir).
pub fn montar(ia: Ia, programa: &Path, pedido: &Pedido, pasta: &Path, tmp: &Path) -> Result<Comando, String> {
    let prompt = pedido.prompt.trim();
    if prompt.is_empty() {
        return Err(tr!("o pedido (prompt) está vazio").into());
    }
    let mut caminhos: Vec<PathBuf> = Vec::new();
    for c in pedido.caminhos.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
        let p = Path::new(c);
        let abs = if p.is_absolute() { p.to_path_buf() } else { pasta.join(p) };
        if !abs.exists() {
            return Err(trf!("não achei o caminho {caminho}", caminho = abs.display()));
        }
        if !caminhos.contains(&abs) {
            caminhos.push(abs);
        }
    }
    let mut entrada = format!("{PREAMBULO}\n\n{prompt}\n");
    if !caminhos.is_empty() {
        entrada.push_str("\nFiles and folders to read for context:\n");
        for c in &caminhos {
            entrada.push_str(&format!("- {}{}\n", c.display(), if c.is_dir() { " (folder)" } else { "" }));
        }
    }
    let texto = |p: &Path| p.to_string_lossy().into_owned();
    let (args, env, saida_em) = match ia {
        Ia::Chatgpt => {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let _ = std::fs::create_dir_all(tmp);
            let saida = tmp.join(format!("codex-{}-{}.txt", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
            let mut a = vec!["exec".to_string()];
            // as imagens vão anexadas; o --image aceita vários valores, então vem antes das outras opções
            for c in caminhos.iter().filter(|c| eh_imagem(c)) {
                a.extend(["--image".to_string(), texto(c)]);
            }
            a.extend(["--sandbox", "read-only", "--skip-git-repo-check"].map(String::from));
            a.extend(["--cd".to_string(), texto(pasta), "--output-last-message".to_string(), texto(&saida), "-".to_string()]);
            (a, Vec::new(), Some(saida))
        }
        Ia::Gemini => {
            // o Gemini só lê dentro da pasta e das incluídas: as de fora entram com --include-directories
            let dentro = |c: &Path| {
                let base = std::fs::canonicalize(pasta).unwrap_or_else(|_| pasta.to_path_buf());
                std::fs::canonicalize(c).unwrap_or_else(|_| c.to_path_buf()).starts_with(base)
            };
            let mut a = Vec::new();
            let mut incluidas: Vec<PathBuf> = Vec::new();
            for c in caminhos.iter().filter(|c| !dentro(c)) {
                let d = if c.is_dir() { c.clone() } else { c.parent().map(Path::to_path_buf).unwrap_or_else(|| c.clone()) };
                if !incluidas.contains(&d) {
                    a.extend(["--include-directories".to_string(), texto(&d)]);
                    incluidas.push(d);
                }
            }
            a.extend(["--approval-mode", "default", "-p", PROMPT_GEMINI].map(String::from));
            // sem login, o Gemini CLI abriria o navegador sozinho: assim ele só falha (e a ferramenta avisa)
            (a, vec![("NO_BROWSER".to_string(), "true".to_string())], None)
        }
    };
    Ok(Comando { programa: programa.to_path_buf(), args, entrada, pasta: pasta.to_path_buf(), env, saida_em })
}

fn eh_imagem(p: &Path) -> bool {
    p.is_file() && p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"))
}

/// O processo do sistema para o programa: o `.ps1` do npm pelo Windows PowerShell; o resto direto (o `.cmd` e o `.bat`,
/// o Rust passa pelo cmd.exe com os argumentos escapados).
fn processo(programa: &Path, args: &[String]) -> Command {
    let ps1 = programa.extension().is_some_and(|e| e.eq_ignore_ascii_case("ps1"));
    if cfg!(windows) && ps1 {
        let raiz = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let mut c = Command::new(raiz.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        c.args(["-NoProfile", "-NonInteractive", "-File"]).arg(programa).args(args);
        c
    } else {
        let mut c = Command::new(programa);
        c.args(args);
        c
    }
}

/// Lê uma saída numa thread (sem travar o programa com o tubo cheio); o resultado chega pelo canal.
fn ler_em_fundo(r: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut guardado = Vec::new();
        if let Some(mut r) = r {
            let mut buf = [0u8; 16 * 1024];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let cabe = MAX_SAIDA.saturating_sub(guardado.len()).min(n);
                guardado.extend_from_slice(&buf[..cabe]);
            }
        }
        let _ = tx.send(guardado);
    });
    rx
}

/// Roda o comando até o fim, o tempo máximo ou o cancelamento.
pub fn rodar(c: &Comando, ia: Ia, limite: Duration, cancelado: &AtomicBool) -> Fim {
    let inicio = Instant::now();
    let mut cmd = processo(&c.programa, &c.args);
    cmd.current_dir(&c.pasta).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in &c.env {
        cmd.env(k, v);
    }
    grupo::preparar(&mut cmd);
    let mut filho = match cmd.spawn() {
        Ok(f) => f,
        Err(e) => return Fim::Erro(trf!("não consegui abrir o {programa}: {e}", programa = c.programa.display(), e)),
    };
    let g = grupo::Grupo::novo(&filho);
    if let Some(mut si) = filho.stdin.take() {
        let entrada = c.entrada.clone();
        // fechar a entrada (o fim da thread) é o que diz ao programa que o pedido acabou
        thread::spawn(move || {
            let _ = si.write_all(entrada.as_bytes());
        });
    }
    let (out, err) = (ler_em_fundo(filho.stdout.take()), ler_em_fundo(filho.stderr.take()));
    let receber = |rx: &mpsc::Receiver<Vec<u8>>| rx.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    let parar = |filho: &mut Child, fim: Fim| {
        g.encerrar(filho);
        let _ = filho.wait();
        let _ = (receber(&out), receber(&err));
        if let Some(s) = &c.saida_em {
            let _ = std::fs::remove_file(s);
        }
        fim
    };
    let status = loop {
        match filho.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if cancelado.load(Ordering::SeqCst) {
            return parar(&mut filho, Fim::Cancelado);
        }
        if inicio.elapsed() >= limite {
            return parar(&mut filho, Fim::TempoEsgotado);
        }
        thread::sleep(Duration::from_millis(40));
    };
    // o programa saiu: o que ficou dele (um filho esquecido) sai também, e os tubos fecham
    g.encerrar_restos();
    let (stdout, stderr) = (limpar(&String::from_utf8_lossy(&receber(&out))), limpar(&String::from_utf8_lossy(&receber(&err))));
    let do_arquivo = c.saida_em.as_ref().and_then(|s| {
        let t = std::fs::read_to_string(s).ok();
        let _ = std::fs::remove_file(s);
        t
    });
    let resposta = do_arquivo.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| stdout.trim().to_string());
    let ok = status.is_some_and(|s| s.success());
    if ok && !resposta.is_empty() {
        return Fim::Resposta(resposta);
    }
    if parece_sem_login(ia, &format!("{stdout}\n{stderr}")) {
        return Fim::SemLogin;
    }
    let detalhe = cauda(if stderr.trim().is_empty() { &stdout } else { &stderr });
    if ok {
        return Fim::Erro(if detalhe.is_empty() { tr!("o programa terminou sem resposta").to_string() } else { trf!("o programa terminou sem resposta: {detalhe}", detalhe) });
    }
    let codigo = status.and_then(|s| s.code()).map(|c| c.to_string()).unwrap_or_else(|| "?".into());
    Fim::Erro(trf!("o {cli} saiu com erro ({codigo}): {detalhe}", cli = ia.nome_do_cli(), codigo, detalhe))
}

/// O fim de uma saída (o erro costuma estar nas últimas linhas).
fn cauda(s: &str) -> String {
    let s = s.trim();
    let n = s.chars().count();
    if n <= 1500 { s.to_string() } else { format!("…{}", s.chars().skip(n - 1500).collect::<String>()) }
}

/// Tira as sequências de cor do terminal (ESC [ … letra) e o retorno de carro.
pub fn limpar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if ('@'..='~').contains(&d) {
                        break;
                    }
                }
            }
            continue;
        }
        if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// A saída diz que falta o login? (Só olhada quando o programa falhou ou não respondeu.)
pub fn parece_sem_login(ia: Ia, texto: &str) -> bool {
    let t = texto.to_lowercase();
    let comuns = [
        "not logged in",
        "please log in",
        "please login",
        "log in again",
        "login required",
        "not authenticated",
        "unauthenticated",
        "401 unauthorized",
        "authentication required",
        "re-authenticate",
        "reauthenticate",
    ];
    let proprios: &[&str] = match ia {
        Ia::Chatgpt => &["codex login", "openai_api_key"],
        Ia::Gemini => &["auth method", "gemini_api_key", "google_genai_use", "authorization code", "authorize this app"],
    };
    comuns.iter().chain(proprios).any(|a| t.contains(a))
}

/// A resposta cortada no [`MAX_RESPOSTA`], com aviso quando cortada.
pub fn cortar_resposta(s: &str) -> String {
    let total = s.chars().count();
    if total <= MAX_RESPOSTA {
        return s.to_string();
    }
    format!("{}\n\n{}", crate::cortar(s, MAX_RESPOSTA), trf!("[resposta cortada: tinha {total} caracteres; aqui estão os primeiros {limite}]", total, limite = MAX_RESPOSTA))
}

#[cfg(unix)]
mod grupo {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    /// O programa abre num grupo de processos próprio (o id do grupo é o PID dele): encerrar o grupo leva os filhos.
    pub fn preparar(cmd: &mut Command) {
        cmd.process_group(0);
    }

    pub struct Grupo(i32);

    impl Grupo {
        pub fn novo(f: &Child) -> Grupo {
            Grupo(f.id() as i32)
        }

        pub fn encerrar(&self, f: &mut Child) {
            // SAFETY: kill com o PID do grupo que este processo abriu
            if self.0 <= 0 || unsafe { libc::kill(-self.0, libc::SIGKILL) } != 0 {
                let _ = f.kill();
            }
        }

        pub fn encerrar_restos(&self) {
            if self.0 > 0 {
                // SAFETY: o grupo que este processo abriu; vazio, o kill só falha
                unsafe { libc::kill(-self.0, libc::SIGKILL) };
            }
        }
    }
}

#[cfg(windows)]
mod grupo {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    /// Sem janela de console piscando.
    pub fn preparar(cmd: &mut Command) {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    /// O Job Object do programa (os processos que ele abrir entram junto). Fechado, encerra o que sobrou.
    pub struct Grupo(Option<HANDLE>);

    impl Grupo {
        pub fn novo(f: &Child) -> Grupo {
            // SAFETY: chamadas da API com ponteiros válidos; o handle do processo é do Child, vivo aqui
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Grupo(None);
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const core::ffi::c_void, std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
                if AssignProcessToJobObject(job, f.as_raw_handle() as HANDLE) == 0 {
                    CloseHandle(job);
                    return Grupo(None);
                }
                Grupo(Some(job))
            }
        }

        pub fn encerrar(&self, f: &mut Child) {
            match self.0 {
                // SAFETY: o job criado em `novo`, ainda aberto
                Some(job) if unsafe { TerminateJobObject(job, 1) } != 0 => {}
                _ => {
                    let _ = f.kill();
                }
            }
        }

        pub fn encerrar_restos(&self) {
            if let Some(job) = self.0 {
                // SAFETY: o job criado em `novo`, ainda aberto
                unsafe { TerminateJobObject(job, 0) };
            }
        }
    }

    impl Drop for Grupo {
        fn drop(&mut self) {
            if let Some(job) = self.0.take() {
                // SAFETY: fechado uma vez só
                unsafe { CloseHandle(job) };
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn monta_o_codex_so_leitura_com_o_pedido_na_entrada() {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        std::fs::create_dir_all(pasta.join("src")).unwrap();
        std::fs::write(pasta.join("tela.png"), "x").unwrap();
        let p = Pedido { prompt: "  Revise o diff  ".into(), caminhos: vec!["src".into(), "tela.png".into(), "src".into(), " ".into()] };
        let c = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, &pasta, &dir.path().join("tmp")).unwrap();
        let img = pasta.join("tela.png").to_string_lossy().into_owned();
        let saida = c.saida_em.clone().unwrap().to_string_lossy().into_owned();
        let pasta_s = pasta.to_string_lossy().into_owned();
        assert_eq!(c.args, ["exec", "--image", &img, "--sandbox", "read-only", "--skip-git-repo-check", "--cd", &pasta_s, "--output-last-message", &saida, "-"]);
        assert!(c.entrada.contains("\n\nRevise o diff\n"));
        assert!(c.entrada.contains(&format!("- {} (folder)\n", pasta.join("src").display())));
        assert_eq!(c.entrada.matches("(folder)").count(), 1);
        assert!(c.env.is_empty());
        // dois comandos, dois arquivos de saída
        let d = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, &pasta, &dir.path().join("tmp")).unwrap();
        assert_ne!(c.saida_em, d.saida_em);
    }

    #[test]
    fn monta_o_gemini_sem_editar_e_inclui_as_pastas_de_fora() {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        let fora = dir.path().join("logs");
        std::fs::create_dir_all(pasta.join("docs")).unwrap();
        std::fs::create_dir_all(&fora).unwrap();
        std::fs::write(fora.join("a.log"), "x").unwrap();
        std::fs::write(fora.join("b.log"), "x").unwrap();
        let p = Pedido { prompt: "Resuma".into(), caminhos: vec!["docs".into(), fora.join("a.log").to_string_lossy().into(), fora.join("b.log").to_string_lossy().into()] };
        let c = montar(Ia::Gemini, Path::new("gemini"), &p, &pasta, dir.path()).unwrap();
        let fora_s = fora.to_string_lossy().into_owned();
        assert_eq!(c.args, ["--include-directories", &fora_s, "--approval-mode", "default", "-p", PROMPT_GEMINI]);
        assert_eq!(c.env, [("NO_BROWSER".to_string(), "true".to_string())]);
        assert!(c.saida_em.is_none());
        assert!(!c.args.iter().any(|a| a == "-y" || a == "--yolo" || a == "yolo" || a == "auto_edit"));
    }

    #[test]
    fn recusa_pedido_vazio_e_caminho_que_nao_existe() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(montar(Ia::Gemini, Path::new("g"), &Pedido { prompt: " \n".into(), caminhos: vec![] }, dir.path(), dir.path()).unwrap_err(), "o pedido (prompt) está vazio");
        let e = montar(Ia::Gemini, Path::new("g"), &Pedido { prompt: "x".into(), caminhos: vec!["nao-existe.pdf".into()] }, dir.path(), dir.path()).unwrap_err();
        assert!(e.starts_with("não achei o caminho ") && e.ends_with("nao-existe.pdf"), "{e}");
    }

    #[test]
    fn corta_a_resposta_com_aviso_e_limpa_as_cores() {
        assert_eq!(cortar_resposta("curta"), "curta");
        let longa = "á".repeat(MAX_RESPOSTA + 10);
        let c = cortar_resposta(&longa);
        assert!(c.starts_with(&"á".repeat(MAX_RESPOSTA)));
        assert!(c.ends_with(&format!("[resposta cortada: tinha {} caracteres; aqui estão os primeiros {}]", MAX_RESPOSTA + 10, MAX_RESPOSTA)));
        assert_eq!(limpar("\u{1b}[1;32mok\u{1b}[0m\r\nfim"), "ok\nfim");
    }

    #[test]
    fn reconhece_a_falta_de_login() {
        assert!(parece_sem_login(Ia::Gemini, "Please set an Auth method in your settings.json or specify GEMINI_API_KEY"));
        assert!(parece_sem_login(Ia::Chatgpt, "Error: Not logged in. Run `codex login`."));
        assert!(parece_sem_login(Ia::Chatgpt, "unexpected status 401 Unauthorized"));
        assert!(!parece_sem_login(Ia::Gemini, "Error: quota exceeded"));
    }
}
