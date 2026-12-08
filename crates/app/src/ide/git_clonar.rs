//! Clonar um repositório (`git clone --progress`), com o progresso lido do stderr ("Receiving objects: 45%") e o
//! botão de cancelar: o git é encerrado pelo PID do filho e a pasta que o clone criou vai para a lixeira.
//!
//! Como o resto do git do app: o `git` do usuário com os argumentos numa lista (a URL depois de `--`), sem pergunta
//! pendurada (`GIT_TERMINAL_PROMPT=0`, `GCM_INTERACTIVE=never`: sem a credencial guardada, o erro diz para autenticar
//! no terminal), o protocolo `ext::` desligado e um tempo máximo sem nenhum sinal do git. Só roda pelo clique do
//! usuário. Bloqueia: rodar fora da thread da interface.

use super::git;
use super::git_acoes::{classificar, Falha, TipoFalha};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Quanto o clone pode ficar sem escrever nada antes de ser encerrado (um clone grande que anda não para).
const LIMITE_PARADO: Duration = Duration::from_secs(300);

/// A fase do clone, do que o git escreve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fase {
    Contando,
    Comprimindo,
    Recebendo,
    Resolvendo,
    Atualizando,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progresso {
    pub fase: Fase,
    pub pct: Option<u8>,
}

impl Progresso {
    /// "Recebendo objetos 45%".
    pub fn texto(&self) -> String {
        let fase = match self.fase {
            Fase::Contando => tr!("Contando objetos"),
            Fase::Comprimindo => tr!("Comprimindo objetos"),
            Fase::Recebendo => tr!("Recebendo objetos"),
            Fase::Resolvendo => tr!("Resolvendo deltas"),
            Fase::Atualizando => tr!("Atualizando arquivos"),
        };
        match self.pct {
            Some(p) => format!("{fase} {p}%"),
            None => fase.to_string(),
        }
    }
}

/// Lê uma linha do stderr do clone (com `LC_ALL=C`, em inglês): `remote: Counting objects:  50% (5/10)`,
/// `Receiving objects:  45% (45/100), 1.2 MiB | 1 MiB/s`, `Resolving deltas: 100% (10/10), done.`
pub fn ler_progresso(linha: &str) -> Option<Progresso> {
    let l = linha.trim().strip_prefix("remote:").map(str::trim).unwrap_or(linha.trim());
    let (rotulo, resto) = l.split_once(':')?;
    let fase = match rotulo.trim() {
        "Counting objects" | "Enumerating objects" => Fase::Contando,
        "Compressing objects" => Fase::Comprimindo,
        "Receiving objects" => Fase::Recebendo,
        "Resolving deltas" => Fase::Resolvendo,
        "Updating files" | "Checking out files" => Fase::Atualizando,
        _ => return None,
    };
    let pct = resto.split_once('%').and_then(|(n, _)| n.trim().parse::<u8>().ok()).filter(|p| *p <= 100);
    Some(Progresso { fase, pct })
}

/// O nome da pasta pelo endereço: `https://host/eu/repo.git` e `git@host:eu/repo.git` dão `repo`.
pub fn nome_da_url(url: &str) -> String {
    let u = url.trim().trim_end_matches(['/', '\\']);
    let u = u.strip_suffix(".git").unwrap_or(u).trim_end_matches(['/', '\\']);
    let ultimo = u.rsplit(['/', '\\', ':']).next().unwrap_or("");
    ultimo.chars().filter(|c| !matches!(c, '<' | '>' | '"' | '|' | '?' | '*' | '\0')).collect::<String>().trim().to_string()
}

/// O nome vale para a pasta do clone? (um nome só, sem barra)
pub fn nome_de_pasta_valido(nome: &str) -> bool {
    let n = nome.trim();
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*', '\0']) && !n.starts_with('-')
}

/// A pasta existe e tem alguma coisa dentro (o clone não entra nela).
pub fn pasta_ocupada(p: &Path) -> bool {
    match std::fs::read_dir(p) {
        Ok(mut d) => d.next().is_some(),
        Err(_) => p.exists(),
    }
}

/// Como o clone acabou sem erro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fim {
    Clonado,
    /// Cancelado pelo usuário: o git foi encerrado e a pasta criada foi para a lixeira.
    Cancelado,
}

/// O título legível de um clone que falhou.
pub fn titulo(f: &Falha) -> String {
    let s = f.saida.to_lowercase();
    if ["repository not found", "does not exist", "not found", "does not appear to be a git repository", "no such file or directory"].iter().any(|p| s.contains(p)) && f.tipo != TipoFalha::Autenticacao {
        return tr!("Repositório não encontrado: confira o endereço (e se a sua conta tem acesso a ele).").into();
    }
    match f.tipo {
        TipoFalha::Autenticacao => tr!("O git precisa de credenciais para clonar este repositório. Autentique uma vez no terminal (por exemplo, gh auth login, ou git clone ali) e tente de novo.").into(),
        TipoFalha::Rede => tr!("Não deu para falar com o servidor (sem conexão ou endereço errado).").into(),
        TipoFalha::Tempo | TipoFalha::SemGit => f.titulo(),
        _ => tr!("O git não conseguiu clonar o repositório.").into(),
    }
}

/// Manda para a lixeira o que o clone criou: a pasta inteira (se ela não existia) ou, se era uma pasta vazia, ela vai
/// para a lixeira e volta vazia. Tenta por alguns segundos (no Windows, um filho do git encerrado pode segurar a pasta
/// um pouco).
fn limpar(destino: &Path, existia: bool) -> Result<(), String> {
    let (Some(pai), Some(nome)) = (destino.parent(), destino.file_name()) else { return Ok(()) };
    if !destino.exists() {
        return Ok(());
    }
    let nome = nome.to_string_lossy().to_string();
    let mut erro = String::new();
    for _ in 0..25 {
        match super::escrita::para_lixeira(pai, std::slice::from_ref(&nome)) {
            Ok(_) => {
                if existia {
                    let _ = std::fs::create_dir(destino);
                }
                return Ok(());
            }
            Err(e) => erro = e,
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(erro)
}

/// Clona `url` em `destino` (que não existe ou está vazia; a pasta de cima é criada). `progresso` recebe o progresso do
/// git (o mais recente, chamado nesta thread); `cancelar` ligado encerra o git (pelo PID) e manda o que ele criou para a
/// lixeira.
pub fn clonar(url: &str, destino: &Path, progresso: impl Fn(Progresso), cancelar: &AtomicBool) -> Result<Fim, Falha> {
    let outra = |s: String| Falha { tipo: TipoFalha::Outro, saida: s };
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.contains(['\n', '\r', '\0']) {
        return Err(outra(trf!("“{url}” não vale como endereço.", url)));
    }
    if pasta_ocupada(destino) {
        return Err(outra(trf!("A pasta {pasta} já existe e não está vazia.", pasta = destino.display())));
    }
    let pai: PathBuf = destino.parent().map(Path::to_path_buf).unwrap_or_default();
    std::fs::create_dir_all(&pai).map_err(|e| outra(e.to_string()))?;
    let existia = destino.exists();
    let mut c = git::comando();
    c.args(["-c", "color.ui=false", "-c", "protocol.ext.allow=never", "clone", "--progress", "--", url])
        .arg(destino)
        .current_dir(&pai)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_EDITOR", ":")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut filho = c.spawn().map_err(|e| Falha { tipo: TipoFalha::SemGit, saida: e.to_string() })?;
    let inicio = Instant::now();
    // a última vez que o git escreveu algo (ms desde o início) e o que ele escreveu fora do progresso
    let sinal = Arc::new(AtomicU64::new(0));
    let texto = Arc::new(Mutex::new(String::new()));
    // o progresso mais recente lido pela thread do stderr (quem chama `progresso` é esta thread)
    let ultimo: Arc<Mutex<Option<Progresso>>> = Arc::default();
    let leitor = {
        let (sinal, texto, ultimo) = (sinal.clone(), texto.clone(), ultimo.clone());
        let err = filho.stderr.take();
        std::thread::spawn(move || {
            let Some(mut err) = err else { return };
            let mut buf = [0u8; 4096];
            let mut pedaco: Vec<u8> = Vec::new();
            let fechar = |pedaco: &mut Vec<u8>| {
                let l = String::from_utf8_lossy(pedaco).trim_end().to_string();
                pedaco.clear();
                if l.is_empty() {
                    return;
                }
                match ler_progresso(&l) {
                    Some(p) => {
                        if let Ok(mut u) = ultimo.lock() {
                            *u = Some(p);
                        }
                    }
                    None => {
                        if let Ok(mut t) = texto.lock() {
                            t.push_str(&l);
                            t.push('\n');
                        }
                    }
                }
            };
            loop {
                match err.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        sinal.store(inicio.elapsed().as_millis() as u64, Ordering::Relaxed);
                        for &b in &buf[..n] {
                            if b == b'\r' || b == b'\n' {
                                fechar(&mut pedaco);
                            } else {
                                pedaco.push(b);
                            }
                        }
                    }
                }
            }
            fechar(&mut pedaco);
        })
    };
    // a saída padrão do clone é vazia, mas é lida para o pipe não encher
    let saida_padrao = filho.stdout.take().map(|mut o| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = o.read_to_end(&mut b);
        })
    });
    enum Parou {
        Acabou(std::process::ExitStatus),
        Cancelado,
        Tempo,
    }
    let repassar = || {
        if let Some(p) = ultimo.lock().ok().and_then(|mut u| u.take()) {
            progresso(p);
        }
    };
    let parou = loop {
        repassar();
        match filho.try_wait() {
            Ok(Some(s)) => break Parou::Acabou(s),
            Ok(None) => {
                let parado = inicio.elapsed().saturating_sub(Duration::from_millis(sinal.load(Ordering::Relaxed)));
                let motivo = if cancelar.load(Ordering::Relaxed) {
                    Some(Parou::Cancelado)
                } else if parado > LIMITE_PARADO {
                    Some(Parou::Tempo)
                } else {
                    None
                };
                if let Some(m) = motivo {
                    // encerrado pelo PID do próprio filho, nunca por nome
                    let _ = filho.kill();
                    let _ = filho.wait();
                    break m;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => return Err(outra(e.to_string())),
        }
    };
    let _ = leitor.join();
    if let Some(t) = saida_padrao {
        let _ = t.join();
    }
    repassar();
    let tudo = texto.lock().map(|t| t.trim_end().to_string()).unwrap_or_default();
    match parou {
        Parou::Acabou(s) if s.success() => Ok(Fim::Clonado),
        Parou::Acabou(_) => {
            // o git apaga sozinho o que criou quando falha; se sobrou algo, vai para a lixeira
            if !existia {
                let _ = limpar(destino, false);
            }
            Err(Falha { tipo: classificar(&tudo), saida: tudo })
        }
        Parou::Cancelado => {
            limpar(destino, existia).map_err(|e| outra(trf!("O clone foi cancelado, mas a pasta {pasta} ficou: {erro}", pasta = destino.display(), erro = e)))?;
            Ok(Fim::Cancelado)
        }
        Parou::Tempo => {
            let _ = limpar(destino, existia);
            Err(Falha { tipo: TipoFalha::Tempo, saida: tudo })
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn progresso_do_stderr() {
        assert_eq!(ler_progresso("Receiving objects:  45% (45/100), 1.20 MiB | 1.00 MiB/s"), Some(Progresso { fase: Fase::Recebendo, pct: Some(45) }));
        assert_eq!(ler_progresso("remote: Counting objects: 100% (10/10), done."), Some(Progresso { fase: Fase::Contando, pct: Some(100) }));
        assert_eq!(ler_progresso("Resolving deltas:   3% (1/30)"), Some(Progresso { fase: Fase::Resolvendo, pct: Some(3) }));
        assert_eq!(ler_progresso("remote: Enumerating objects: 12, done."), Some(Progresso { fase: Fase::Contando, pct: None }));
        assert_eq!(ler_progresso("Cloning into 'x'..."), None);
        assert_eq!(ler_progresso("fatal: repository 'x' not found"), None);
        assert_eq!(Progresso { fase: Fase::Recebendo, pct: Some(45) }.texto(), "Recebendo objetos 45%");
    }

    #[test]
    fn nome_pela_url() {
        assert_eq!(nome_da_url("https://exemplo.invalid/eu/repo.git"), "repo");
        assert_eq!(nome_da_url("https://exemplo.invalid/eu/repo/"), "repo");
        assert_eq!(nome_da_url("git@exemplo.invalid:eu/outro.git"), "outro");
        assert_eq!(nome_da_url("ssh://git@exemplo.invalid:22/eu/x.y.git"), "x.y");
        assert_eq!(nome_da_url(r"C:\repos\bare.git"), "bare");
        assert_eq!(nome_da_url(""), "");
        assert!(nome_de_pasta_valido("repo") && !nome_de_pasta_valido("a/b") && !nome_de_pasta_valido("..") && !nome_de_pasta_valido(" "));
    }

    #[test]
    fn titulos_legiveis() {
        let f = |s: &str| Falha { tipo: classificar(s), saida: s.into() };
        assert!(titulo(&f("fatal: repository 'https://exemplo.invalid/x.git/' not found")).starts_with("Repositório não encontrado"));
        assert!(titulo(&f("fatal: could not read Username for 'https://exemplo.invalid': terminal prompts disabled")).contains("credenciais"));
        assert!(titulo(&f("fatal: unable to access 'https://exemplo.invalid/x/': Could not resolve host: exemplo.invalid")).contains("servidor"));
    }

    fn pasta(nome: &str) -> PathBuf {
        let d = git::pasta_de_testes().join("git-clonar").join(format!("{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn g(dir: &Path, args: &[&str]) {
        let o = git::comando().args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }

    /// Um repositório bare com um commit (o "servidor" dos testes, sem rede).
    fn bare(base: &Path) -> PathBuf {
        let fonte = base.join("fonte");
        std::fs::create_dir_all(&fonte).unwrap();
        g(&fonte, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "Teste"), ("user.email", "teste@exemplo.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "sem-hooks")] {
            g(&fonte, &["config", "--local", k, v]);
        }
        std::fs::write(fonte.join("a.txt"), "a\n").unwrap();
        g(&fonte, &["add", "-A"]);
        g(&fonte, &["commit", "-q", "-m", "Início"]);
        let bare = base.join("servidor.git");
        g(base, &["clone", "-q", "--bare", "fonte", "servidor.git"]);
        bare
    }

    #[test]
    fn clona_um_bare_local_e_cancela() {
        let base = pasta("clonar");
        let servidor = bare(&base);
        // por file:// o git usa o transporte de verdade (com o progresso), sem rede
        let url = format!("file:///{}", servidor.to_string_lossy().replace('\\', "/").trim_start_matches('/'));
        let destino = base.join("copias").join("repo");
        let vistos = Arc::new(Mutex::new(Vec::new()));
        let v2 = vistos.clone();
        let r = clonar(&url, &destino, move |p| v2.lock().unwrap().push(p), &AtomicBool::new(false));
        assert_eq!(r, Ok(Fim::Clonado));
        assert!(destino.join("a.txt").is_file() && destino.join(".git").is_dir());
        // o progresso lido do stderr chega (pelo menos o último)
        assert!(!vistos.lock().unwrap().is_empty(), "nenhum progresso");
        // a pasta agora está ocupada: outro clone nela não roda
        assert!(pasta_ocupada(&destino));
        assert!(clonar(&url, &destino, |_| {}, &AtomicBool::new(false)).is_err());
        // não existe: o erro legível
        let e = clonar(&base.join("nao-existe.git").to_string_lossy(), &base.join("copias").join("nada"), |_| {}, &AtomicBool::new(false)).unwrap_err();
        assert!(titulo(&e).starts_with("Repositório não encontrado"), "{e:?}");
        assert!(!base.join("copias").join("nada").exists());
        // cancelado antes de começar: o git é encerrado e nada fica
        let outro = base.join("copias").join("cancelado");
        assert_eq!(clonar(&url, &outro, |_| {}, &AtomicBool::new(true)), Ok(Fim::Cancelado));
        assert!(!outro.exists());
        // numa pasta vazia que já existia: ela continua lá, vazia
        let vazia = base.join("copias").join("vazia");
        std::fs::create_dir_all(&vazia).unwrap();
        assert_eq!(clonar(&url, &vazia, |_| {}, &AtomicBool::new(true)), Ok(Fim::Cancelado));
        assert!(vazia.is_dir() && !pasta_ocupada(&vazia));
    }
}
