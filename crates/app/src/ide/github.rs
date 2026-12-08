//! O GitHub pelo `gh` do usuário (o programa e a conta dele, se estiver instalado): pull requests, issues e os checks
//! do CI. E o "Abrir no GitHub", que só monta a URL a partir do remoto (local, sem rede e sem o `gh`).
//!
//! Como o git do painel (`git_acoes.rs`): o executável com os argumentos numa lista (nunca por um shell), `--json`
//! quando o comando tem, sem pergunta pendurada (`GH_PROMPT_DISABLED`), sem cor (`NO_COLOR`), sem aviso de versão
//! nova (`GH_NO_UPDATE_NOTIFIER`), com tempo máximo e encerrado pelo PID do filho. O texto longo (descrição,
//! comentário) vai pela entrada padrão (`--body-file -`). O app não guarda token nem faz login: sem autenticação, o
//! erro diz para rodar `gh auth login` no terminal. Nada aqui roda sozinho: só quando o usuário clica (abrir a aba,
//! "Atualizar", "Criar PR"...). O repositório vai sempre explícito (`-R dono/nome`, achado no remoto), para o `gh` não
//! ter de perguntar qual é. Tudo bloqueia: rodar fora da thread da interface. Nada vai para o disco.

mod dados;
#[cfg(test)]
pub(crate) mod testes;

pub use dados::*;

use super::git_acoes;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Quanto um comando do `gh` pode levar antes de ser encerrado (fala com o GitHub; o `pr checkout` busca commits).
pub const LIMITE: Duration = Duration::from_secs(300);
/// Onde se instala o GitHub CLI (aberto no navegador pelo link do aviso).
pub const PAGINA_DO_GH: &str = "https://cli.github.com/";
/// Quantos itens as listas pedem.
const LIMITE_LISTA: &str = "50";

// ---------------------------------------------------------------- o repositório a partir do remoto (local)

/// Um repositório do github.com.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Repo {
    pub dono: String,
    pub nome: String,
}

impl Repo {
    /// `dono/nome` (o `-R` do `gh`).
    pub fn completo(&self) -> String {
        format!("{}/{}", self.dono, self.nome)
    }

    pub fn url(&self) -> String {
        format!("https://github.com/{}/{}", self.dono, self.nome)
    }

    pub fn url_branch(&self, branch: &str) -> String {
        format!("{}/tree/{}", self.url(), codificar(branch, true))
    }

    pub fn url_commit(&self, sha: &str) -> String {
        format!("{}/commit/{}", self.url(), codificar(sha, false))
    }

    /// O arquivo (caminho a partir da raiz do repositório) numa branch ou commit, com as linhas (1 em diante).
    pub fn url_arquivo(&self, referencia: &str, caminho: &str, linhas: Option<(usize, usize)>) -> String {
        let ancora = match linhas {
            Some((a, b)) if a == b || b == 0 => format!("#L{a}"),
            Some((a, b)) => format!("#L{a}-L{b}"),
            None => String::new(),
        };
        format!("{}/blob/{}/{}{ancora}", self.url(), codificar(referencia, true), codificar(caminho.trim_start_matches('/'), true))
    }

    /// "Comparar e criar pull request" no site.
    pub fn url_comparar(&self, base: &str, branch: &str) -> String {
        format!("{}/compare/{}...{}?expand=1", self.url(), codificar(base, true), codificar(branch, true))
    }

    pub fn url_pr(&self, n: u64) -> String {
        format!("{}/pull/{n}", self.url())
    }

    pub fn url_issue(&self, n: u64) -> String {
        format!("{}/issues/{n}", self.url())
    }
}

/// Codifica para um pedaço do caminho da URL (`barra`: a `/` fica, como nos caminhos e nas branches `a/b`).
pub fn codificar(s: &str, barra: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let livre = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') || (barra && b == b'/');
        if livre {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// O repositório do github.com de uma URL de remoto (https, ssh, `git@github.com:dono/nome.git`, com ou sem `.git`).
/// Outro host (GitLab, um GitHub Enterprise) dá `None`: a opção não aparece.
pub fn repo_da_url(url: &str) -> Option<Repo> {
    let u = url.trim();
    let (host, caminho) = if let Some((esquema, resto)) = u.split_once("://") {
        if !matches!(esquema.to_ascii_lowercase().as_str(), "https" | "http" | "ssh" | "git" | "git+ssh" | "ssh+git") {
            return None;
        }
        let (autoridade, caminho) = resto.split_once('/')?;
        // usuário (e senha) antes do @, porta depois do :
        let host = autoridade.rsplit_once('@').map(|(_, h)| h).unwrap_or(autoridade);
        let host = host.split_once(':').map(|(h, _)| h).unwrap_or(host);
        (host.to_string(), caminho.to_string())
    } else {
        // o jeito do scp: [usuario@]host:dono/nome
        let (antes, caminho) = u.split_once(':')?;
        if antes.contains('/') || caminho.starts_with("//") {
            return None;
        }
        let host = antes.rsplit_once('@').map(|(_, h)| h).unwrap_or(antes);
        (host.to_string(), caminho.to_string())
    };
    let host = host.to_ascii_lowercase();
    if host != "github.com" && host != "www.github.com" {
        return None;
    }
    let caminho = caminho.trim_matches('/');
    let caminho = caminho.strip_suffix(".git").unwrap_or(caminho);
    let mut partes = caminho.split('/');
    let (dono, nome) = (partes.next()?, partes.next()?);
    if partes.next().is_some() || dono.is_empty() || nome.is_empty() {
        return None;
    }
    let valido = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (valido(dono) && valido(nome)).then(|| Repo { dono: dono.to_string(), nome: nome.to_string() })
}

/// O que o painel e os menus precisam saber do repositório local para falar do GitHub (tudo lido do git, sem rede).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RepoLocal {
    /// O remoto (o da branch, senão `origin`, senão o primeiro) e o repositório dele.
    pub remoto: String,
    pub repo: Option<Repo>,
    /// A pasta da sala dentro do repositório (`git rev-parse --show-prefix`: "" ou "sub/pasta/").
    pub prefixo: String,
    /// A branch atual (None: HEAD destacado).
    pub branch: Option<String>,
    /// A branch do remoto que a atual acompanha (sem `refs/heads/`).
    pub branch_remota: Option<String>,
    /// A branch padrão do remoto (`refs/remotes/<remoto>/HEAD`, senão main ou master que existam lá).
    pub padrao: Option<String>,
    /// Commits da branch atual que a padrão do remoto não tem.
    pub a_frente_da_base: u32,
    /// O commit atual (inteiro).
    pub head: Option<String>,
}

impl RepoLocal {
    /// A referência para os links de arquivo: a branch publicada, senão o commit.
    pub fn referencia(&self) -> Option<String> {
        self.branch_remota.clone().or_else(|| self.head.clone())
    }

    /// O caminho (relativo à pasta da sala) a partir da raiz do repositório.
    pub fn caminho_no_repo(&self, rel: &str) -> String {
        format!("{}{}", self.prefixo, rel.trim_start_matches('/'))
    }

    /// A branch está publicada?
    pub fn publicada(&self) -> bool {
        self.branch_remota.is_some()
    }

    /// Mostra "Criar pull request": numa branch que não é a padrão, publicada ou à frente da base.
    pub fn pode_criar_pr(&self) -> bool {
        let Some(b) = &self.branch else { return false };
        self.padrao.as_ref().is_none_or(|p| p != b) && (self.publicada() || self.a_frente_da_base > 0)
    }
}

/// O git local (leitura rápida, sem rede); `None` se falhou ou não escreveu nada.
fn git_linha(cwd: &Path, args: &[&str]) -> Option<String> {
    let o = super::git::comando()
        .args(["-c", "core.quotepath=false", "-c", "color.ui=false"])
        .args(args)
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&o.stdout).trim_end_matches(['\r', '\n']).to_string();
    (!s.is_empty()).then_some(s)
}

/// Lê o repositório local: o remoto, o GitHub dele, a branch e a base (sem rede). `None` fora de um repositório.
pub fn ler_repo_local(cwd: &Path) -> Option<RepoLocal> {
    git_linha(cwd, &["rev-parse", "--git-dir"])?;
    let mut r = RepoLocal { prefixo: git_linha(cwd, &["rev-parse", "--show-prefix"]).unwrap_or_default(), ..Default::default() };
    r.branch = git_linha(cwd, &["symbolic-ref", "--short", "-q", "HEAD"]);
    r.head = git_linha(cwd, &["rev-parse", "-q", "--verify", "HEAD"]);
    let remotos: Vec<String> = git_linha(cwd, &["remote"]).unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let da_branch = r.branch.as_ref().and_then(|b| git_linha(cwd, &["config", "--get", &format!("branch.{b}.remote")])).filter(|x| x != "." && remotos.contains(x));
    let remoto = da_branch.clone().or_else(|| remotos.iter().find(|x| *x == "origin").cloned()).or_else(|| remotos.first().cloned());
    let Some(remoto) = remoto else { return Some(r) };
    r.repo = git_linha(cwd, &["remote", "get-url", &remoto]).and_then(|u| repo_da_url(&u));
    if let (Some(b), Some(_)) = (&r.branch, &da_branch) {
        r.branch_remota = git_linha(cwd, &["config", "--get", &format!("branch.{b}.merge")]).map(|m| m.strip_prefix("refs/heads/").unwrap_or(&m).to_string());
    }
    let prefixo = format!("{remoto}/");
    r.padrao = git_linha(cwd, &["symbolic-ref", "-q", "--short", &format!("refs/remotes/{remoto}/HEAD")])
        .map(|p| p.strip_prefix(&prefixo).unwrap_or(&p).to_string())
        .or_else(|| ["main", "master"].into_iter().find(|b| git_linha(cwd, &["rev-parse", "-q", "--verify", &format!("refs/remotes/{remoto}/{b}")]).is_some()).map(String::from));
    if let (Some(p), Some(_)) = (&r.padrao, &r.head) {
        r.a_frente_da_base = git_linha(cwd, &["rev-list", "--count", &format!("refs/remotes/{remoto}/{p}..HEAD")]).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    }
    r.remoto = remoto;
    Some(r)
}

/// As branches do remoto (para a base do pull request), pelas referências locais (sem rede).
pub fn branches_do_remoto(cwd: &Path, remoto: &str) -> Vec<String> {
    let prefixo = format!("refs/remotes/{remoto}/");
    let out = git_linha(cwd, &["for-each-ref", "--sort=-committerdate", "--format=%(refname)", &prefixo]).unwrap_or_default();
    out.lines().filter_map(|l| l.trim().strip_prefix(&prefixo)).filter(|b| *b != "HEAD").map(String::from).collect()
}

/// Os commits da branch atual que a base não tem (o resumo e a descrição de cada um, do mais antigo ao mais novo).
pub fn commits_para_pr(cwd: &Path, base: &str) -> Vec<(String, String)> {
    let out = git_linha(cwd, &["log", "--reverse", "--format=%s%x00%b%x1e", &format!("{base}..HEAD")]).unwrap_or_default();
    out.split('\x1e').filter_map(|c| {
        let c = c.trim_start_matches(['\r', '\n']);
        let (s, b) = c.split_once('\0')?;
        (!s.trim().is_empty()).then(|| (s.trim().to_string(), b.trim().to_string()))
    }).collect()
}

/// O título e a descrição sugeridos para o pull request, como o GitHub: um commit dá a mensagem dele; vários, o nome
/// da branch como título e a lista dos commits na descrição.
pub fn sugestao_de_pr(branch: &str, commits: &[(String, String)]) -> (String, String) {
    match commits {
        [(s, b)] => (s.clone(), b.clone()),
        [] => (titulo_da_branch(branch), String::new()),
        v => (titulo_da_branch(branch), v.iter().map(|(s, _)| format!("- {s}")).collect::<Vec<_>>().join("\n")),
    }
}

/// `feature/novo-login` → "Novo login".
fn titulo_da_branch(branch: &str) -> String {
    let nome = branch.rsplit('/').next().unwrap_or(branch);
    let t: String = nome.chars().map(|c| if c == '-' || c == '_' { ' ' } else { c }).collect();
    let t = t.trim();
    let mut cs = t.chars();
    match cs.next() {
        Some(p) => p.to_uppercase().chain(cs).collect(),
        None => branch.to_string(),
    }
}

/// O nome da branch para trabalhar numa issue: o número e o título (`42-corrige-o-login`), sem acento e curto.
pub fn branch_da_issue(n: u64, titulo: &str) -> String {
    let mut s = String::new();
    for c in titulo.chars().flat_map(sem_acento).flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let mut s: String = s.trim_matches('-').chars().take(40).collect();
    while s.ends_with('-') {
        s.pop();
    }
    if s.is_empty() { n.to_string() } else { format!("{n}-{s}") }
}

fn sem_acento(c: char) -> Option<char> {
    let tabela = [("áàâãäå", 'a'), ("éèêë", 'e'), ("íìîï", 'i'), ("óòôõö", 'o'), ("úùûü", 'u'), ("ç", 'c'), ("ñ", 'n'), ("ÁÀÂÃÄÅ", 'A'), ("ÉÈÊË", 'E'), ("ÍÌÎÏ", 'I'), ("ÓÒÔÕÖ", 'O'), ("ÚÙÛÜ", 'U'), ("Ç", 'C'), ("Ñ", 'N')];
    Some(tabela.iter().find(|(de, _)| de.contains(c)).map(|(_, para)| *para).unwrap_or(c))
}

// ---------------------------------------------------------------- o executor

/// O que deu errado, para o título do erro (a saída do `gh` vai junto).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoFalhaGh {
    /// O `gh` não está instalado (ou não abriu).
    NaoInstalado,
    /// Sem `gh auth login`.
    SemLogin,
    /// Sem conexão com o GitHub.
    Rede,
    /// Passou do tempo e foi encerrado.
    Tempo,
    /// A branch não tem pull request (os checks vão para o `gh run list`).
    SemPr,
    /// O comando não existe nesta versão do `gh` (o `issue develop` antigo).
    ComandoDesconhecido,
    Outro,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FalhaGh {
    pub tipo: TipoFalhaGh,
    /// O que o `gh` escreveu.
    pub saida: String,
}

impl FalhaGh {
    pub fn outra(saida: impl Into<String>) -> FalhaGh {
        FalhaGh { tipo: TipoFalhaGh::Outro, saida: saida.into() }
    }

    /// O título legível.
    pub fn titulo(&self) -> String {
        match self.tipo {
            TipoFalhaGh::NaoInstalado => tr!("Instale o GitHub CLI (gh) para ver pull requests e issues").into(),
            TipoFalhaGh::SemLogin => tr!("O gh não está autenticado. Rode `gh auth login` no terminal e tente de novo.").into(),
            TipoFalhaGh::Rede => tr!("Não deu para falar com o GitHub (sem conexão?).").into(),
            TipoFalhaGh::Tempo => tr!("O gh demorou demais e foi encerrado.").into(),
            TipoFalhaGh::SemPr => tr!("Esta branch não tem pull request.").into(),
            TipoFalhaGh::ComandoDesconhecido => tr!("Esta versão do gh não tem esse comando. Atualize o gh.").into(),
            TipoFalhaGh::Outro => tr!("O gh não fez a operação.").into(),
        }
    }
}

impl From<git_acoes::Falha> for FalhaGh {
    fn from(f: git_acoes::Falha) -> FalhaGh {
        FalhaGh { tipo: TipoFalhaGh::Outro, saida: format!("{}\n{}", f.titulo(), f.saida).trim().to_string() }
    }
}

/// Classifica a saída de um `gh` que falhou.
pub fn classificar(saida: &str) -> TipoFalhaGh {
    let s = saida.to_lowercase();
    let tem = |x: &[&str]| x.iter().any(|p| s.contains(p));
    if tem(&["gh auth login", "not logged in", "authentication required", "bad credentials", "http 401", "requires authentication", "gh_token"]) {
        TipoFalhaGh::SemLogin
    } else if tem(&["no pull requests found", "no open pull requests", "could not find pull request"]) {
        TipoFalhaGh::SemPr
    } else if tem(&["unknown command", "unknown flag", "unknown shorthand flag"]) {
        TipoFalhaGh::ComandoDesconhecido
    } else if tem(&["dial tcp", "no such host", "could not resolve host", "connection refused", "network is unreachable", "i/o timeout", "error connecting to", "tls handshake"]) {
        TipoFalhaGh::Rede
    } else {
        TipoFalhaGh::Outro
    }
}

/// O `gh` de um caminho, com o tempo máximo.
#[derive(Clone, Debug, PartialEq)]
pub struct Gh {
    pub programa: PathBuf,
    pub limite: Duration,
}

impl Gh {
    pub fn em(programa: impl Into<PathBuf>) -> Gh {
        Gh { programa: programa.into(), limite: LIMITE }
    }

    /// O `gh` do PATH. Nos testes nunca acha o de verdade (ele falaria com a conta do usuário): o teste dá o falso.
    pub fn achar() -> Option<Gh> {
        if cfg!(test) {
            return None;
        }
        achar_no_path(&std::env::var_os("PATH")?).map(Gh::em)
    }

    /// Roda o `gh` (sem shell), com a saída padrão; `entrada` vai pela entrada padrão (o `--body-file -`).
    pub fn rodar(&self, cwd: &Path, args: &[&str], entrada: Option<&str>) -> Result<String, FalhaGh> {
        self.rodar_aceitando(cwd, args, entrada, &[])
    }

    /// Como `rodar`; os códigos de saída de `aceitos` (o 8 do `pr checks` com checks pendentes) valem como sucesso.
    pub fn rodar_aceitando(&self, cwd: &Path, args: &[&str], entrada: Option<&str>, aceitos: &[i32]) -> Result<String, FalhaGh> {
        let mut c = Command::new(&self.programa);
        sessoes::sem_janela(&mut c);
        c.args(args)
            .current_dir(cwd)
            .env("GH_PROMPT_DISABLED", "1")
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_SPINNER_DISABLED", "1")
            .env("GH_PAGER", "")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .stdin(if entrada.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(test)]
        c.env("GIT_CEILING_DIRECTORIES", super::git::pasta_de_testes());
        let mut filho = c.spawn().map_err(|e| FalhaGh { tipo: if e.kind() == std::io::ErrorKind::NotFound { TipoFalhaGh::NaoInstalado } else { TipoFalhaGh::Outro }, saida: e.to_string() })?;
        if let Some(mut e) = filho.stdin.take() {
            let t = entrada.unwrap_or_default().to_string();
            // numa thread: um texto grande encheria o pipe antes de o gh começar a ler
            std::thread::spawn(move || {
                let _ = e.write_all(t.as_bytes());
            });
        }
        // as saídas são lidas em threads (um pipe cheio travaria o gh); se o gh for encerrado e um filho dele ainda
        // segurar o pipe, a espera tem limite
        let ler = |p: Option<Box<dyn Read + Send>>| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut b = Vec::new();
                if let Some(mut p) = p {
                    let _ = p.read_to_end(&mut b);
                }
                let _ = tx.send(b);
            });
            rx
        };
        let out = ler(filho.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let err = ler(filho.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let inicio = Instant::now();
        let status = loop {
            match filho.try_wait() {
                Ok(Some(s)) => break Some(s),
                Ok(None) if inicio.elapsed() > self.limite => {
                    // encerrado pelo PID do próprio filho, nunca por nome
                    let _ = filho.kill();
                    let _ = filho.wait();
                    break None;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(15)),
                Err(e) => return Err(FalhaGh::outra(e.to_string())),
            }
        };
        let espera = if status.is_some() { Duration::from_secs(30) } else { Duration::from_secs(2) };
        let so = String::from_utf8_lossy(&out.recv_timeout(espera).unwrap_or_default()).into_owned();
        let se = String::from_utf8_lossy(&err.recv_timeout(espera).unwrap_or_default()).into_owned();
        let tudo = [se.trim_end(), so.trim_end()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("\n");
        match status {
            None => Err(FalhaGh { tipo: TipoFalhaGh::Tempo, saida: tudo }),
            Some(s) if s.success() => Ok(so),
            // um código aceito só vale com a resposta escrita (sem ela é um erro de verdade)
            Some(s) if s.code().is_some_and(|c| aceitos.contains(&c)) && !so.trim().is_empty() => Ok(so),
            Some(_) => Err(FalhaGh { tipo: classificar(&tudo), saida: tudo }),
        }
    }

    /// Roda e lê o JSON da saída.
    fn json<T: serde::de::DeserializeOwned>(&self, cwd: &Path, args: &[&str]) -> Result<T, FalhaGh> {
        let s = self.rodar(cwd, args, None)?;
        ler_json(&s)
    }
}

/// O executável `gh` (no Windows, `gh.exe`) numa das pastas do PATH.
pub fn achar_no_path(path: &std::ffi::OsStr) -> Option<PathBuf> {
    let nome = if cfg!(windows) { "gh.exe" } else { "gh" };
    std::env::split_paths(path).map(|d| d.join(nome)).find(|p| p.is_file())
}

/// O JSON do `gh`, ou o erro com o texto que veio.
pub fn ler_json<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, FalhaGh> {
    serde_json::from_str(s.trim()).map_err(|e| FalhaGh::outra(format!("{e}\n{}", s.chars().take(2000).collect::<String>())))
}

// ---------------------------------------------------------------- os comandos (só pelo clique)

const CAMPOS_PR_LISTA: &str = "number,title,author,headRefName,baseRefName,isDraft,state,updatedAt,url,reviewDecision";
const CAMPOS_PR: &str = "number,title,author,headRefName,baseRefName,isDraft,state,body,url,createdAt,updatedAt,comments,reviews,reviewDecision,mergeable,additions,deletions,changedFiles,labels";
const CAMPOS_ISSUE_LISTA: &str = "number,title,author,state,updatedAt,url,labels";
const CAMPOS_ISSUE: &str = "number,title,author,state,body,url,createdAt,updatedAt,labels,comments,assignees";
const CAMPOS_CHECKS: &str = "name,state,bucket,link,workflow,description";
const CAMPOS_RUNS: &str = "databaseId,name,workflowName,displayTitle,status,conclusion,url,headSha,createdAt";

/// Os pull requests de um filtro.
pub fn listar_prs(gh: &Gh, cwd: &Path, repo: &Repo, filtro: FiltroPr) -> Result<Vec<Pr>, FalhaGh> {
    let r = repo.completo();
    let mut args = vec!["pr", "list", "-R", &r, "--limit", LIMITE_LISTA, "--json", CAMPOS_PR_LISTA];
    args.extend(filtro.args());
    gh.json(cwd, &args)
}

pub fn ver_pr(gh: &Gh, cwd: &Path, repo: &Repo, n: u64) -> Result<Pr, FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    gh.json(cwd, &["pr", "view", &n, "-R", &r, "--json", CAMPOS_PR])
}

/// Os checks de um pull request (o número ou a branch). Com checks pendentes ou falhando o `gh` sai com 8 ou 1, mas o
/// JSON vem: vale.
pub fn checks_do_pr(gh: &Gh, cwd: &Path, repo: &Repo, alvo: &str) -> Result<Vec<Check>, FalhaGh> {
    let r = repo.completo();
    let args = ["pr", "checks", alvo, "-R", &r, "--json", CAMPOS_CHECKS];
    match gh.rodar_aceitando(cwd, &args, None, &[1, 8]) {
        Ok(s) if s.trim().is_empty() => Ok(Vec::new()),
        Ok(s) => ler_json::<Vec<CheckDoPr>>(&s).map(|v| v.into_iter().map(CheckDoPr::check).collect()),
        // sem checks no pull request: a lista vazia
        Err(e) if e.saida.to_lowercase().contains("no checks reported") => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Os checks da branch: os do pull request dela; sem pull request, as últimas execuções do Actions na branch.
pub fn checks_da_branch(gh: &Gh, cwd: &Path, repo: &Repo, branch: &str) -> Result<ChecksDaBranch, FalhaGh> {
    match checks_do_pr(gh, cwd, repo, branch) {
        Ok(v) => Ok(ChecksDaBranch { checks: v, do_pr: true }),
        Err(e) if e.tipo == TipoFalhaGh::SemPr => {
            let r = repo.completo();
            let runs: Vec<Run> = gh.json(cwd, &["run", "list", "-R", &r, "--branch", branch, "--limit", "20", "--json", CAMPOS_RUNS])?;
            Ok(ChecksDaBranch { checks: ultimas_por_workflow(runs), do_pr: false })
        }
        Err(e) => Err(e),
    }
}

pub fn diff_do_pr(gh: &Gh, cwd: &Path, repo: &Repo, n: u64) -> Result<String, FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    gh.rodar(cwd, &["pr", "diff", &n, "-R", &r, "--color", "never"], None)
}

/// "Trocar para esta branch".
pub fn checkout_do_pr(gh: &Gh, cwd: &Path, repo: &Repo, n: u64) -> Result<(), FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    gh.rodar(cwd, &["pr", "checkout", &n, "-R", &r], None).map(|_| ())
}

pub fn comentar(gh: &Gh, cwd: &Path, repo: &Repo, tipo: TipoItem, n: u64, texto: &str) -> Result<(), FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    gh.rodar(cwd, &[tipo.comando(), "comment", &n, "-R", &r, "--body-file", "-"], Some(texto)).map(|_| ())
}

pub fn revisar(gh: &Gh, cwd: &Path, repo: &Repo, n: u64, revisao: TipoRevisao, texto: &str) -> Result<(), FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    let flag = match revisao {
        TipoRevisao::Aprovar => "--approve",
        TipoRevisao::PedirMudancas => "--request-changes",
    };
    gh.rodar(cwd, &["pr", "review", &n, "-R", &r, flag, "--body-file", "-"], Some(texto)).map(|_| ())
}

pub fn merge(gh: &Gh, cwd: &Path, repo: &Repo, n: u64, jeito: JeitoMerge) -> Result<(), FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    let flag = match jeito {
        JeitoMerge::Merge => "--merge",
        JeitoMerge::Squash => "--squash",
        JeitoMerge::Rebase => "--rebase",
    };
    gh.rodar(cwd, &["pr", "merge", &n, "-R", &r, flag], None).map(|_| ())
}

/// Fechar ou reabrir um pull request ou uma issue.
pub fn fechar_ou_reabrir(gh: &Gh, cwd: &Path, repo: &Repo, tipo: TipoItem, n: u64, fechar: bool) -> Result<(), FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    gh.rodar(cwd, &[tipo.comando(), if fechar { "close" } else { "reopen" }, &n, "-R", &r], None).map(|_| ())
}

/// Tira o pull request do rascunho.
pub fn marcar_pronto(gh: &Gh, cwd: &Path, repo: &Repo, n: u64) -> Result<(), FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    gh.rodar(cwd, &["pr", "ready", &n, "-R", &r], None).map(|_| ())
}

/// O pedido de um pull request novo.
#[derive(Clone, Debug, PartialEq)]
pub struct NovoPr {
    pub titulo: String,
    pub corpo: String,
    pub base: String,
    pub branch: String,
    pub rascunho: bool,
}

/// Cria o pull request; devolve o endereço dele (a última linha que o `gh` escreve).
pub fn criar_pr(gh: &Gh, cwd: &Path, repo: &Repo, p: &NovoPr) -> Result<String, FalhaGh> {
    let r = repo.completo();
    let mut args = vec!["pr", "create", "-R", &r, "--title", &p.titulo, "--body-file", "-", "--base", &p.base, "--head", &p.branch];
    if p.rascunho {
        args.push("--draft");
    }
    gh.rodar(cwd, &args, Some(&p.corpo)).map(|s| ultima_url(&s))
}

/// A branch padrão do repositório no GitHub (quando o remoto local não diz).
pub fn branch_padrao(gh: &Gh, cwd: &Path, repo: &Repo) -> Result<String, FalhaGh> {
    let r = repo.completo();
    let v: serde_json::Value = gh.json(cwd, &["repo", "view", &r, "--json", "defaultBranchRef"])?;
    v.pointer("/defaultBranchRef/name").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| FalhaGh::outra(v.to_string()))
}

pub fn listar_issues(gh: &Gh, cwd: &Path, repo: &Repo, filtro: FiltroIssue) -> Result<Vec<Issue>, FalhaGh> {
    let r = repo.completo();
    let mut args = vec!["issue", "list", "-R", &r, "--limit", LIMITE_LISTA, "--json", CAMPOS_ISSUE_LISTA];
    args.extend(filtro.args());
    gh.json(cwd, &args)
}

pub fn ver_issue(gh: &Gh, cwd: &Path, repo: &Repo, n: u64) -> Result<Issue, FalhaGh> {
    let (r, n) = (repo.completo(), n.to_string());
    gh.json(cwd, &["issue", "view", &n, "-R", &r, "--json", CAMPOS_ISSUE])
}

/// Cria a issue; devolve o endereço dela.
pub fn criar_issue(gh: &Gh, cwd: &Path, repo: &Repo, titulo: &str, corpo: &str, rotulos: &[String]) -> Result<String, FalhaGh> {
    let r = repo.completo();
    let mut args = vec!["issue", "create", "-R", &r, "--title", titulo, "--body-file", "-"];
    for l in rotulos {
        args.push("--label");
        args.push(l);
    }
    gh.rodar(cwd, &args, Some(corpo)).map(|s| ultima_url(&s))
}

/// "Trabalhar nesta issue": a branch ligada à issue (`gh issue develop --checkout`); sem esse comando no `gh`, uma
/// branch local (`git switch -c`). Devolve se foi pelo `gh`.
pub fn trabalhar_na_issue(gh: &Gh, cwd: &Path, repo: &Repo, n: u64, nome: &str) -> Result<bool, FalhaGh> {
    let (r, num) = (repo.completo(), n.to_string());
    match gh.rodar(cwd, &["issue", "develop", &num, "-R", &r, "--name", nome, "--checkout"], None) {
        Ok(_) => Ok(true),
        Err(e) if e.tipo == TipoFalhaGh::ComandoDesconhecido => {
            git_acoes::criar_branch(cwd, nome, None)?;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

/// O log dos passos que falharam numa execução do Actions.
pub fn log_da_falha(gh: &Gh, cwd: &Path, repo: &Repo, run: u64) -> Result<String, FalhaGh> {
    let (r, id) = (repo.completo(), run.to_string());
    gh.rodar(cwd, &["run", "view", &id, "-R", &r, "--log-failed"], None)
}

/// Roda de novo (`so_falhas`: só os jobs que falharam).
pub fn rodar_de_novo(gh: &Gh, cwd: &Path, repo: &Repo, run: u64, so_falhas: bool) -> Result<(), FalhaGh> {
    let (r, id) = (repo.completo(), run.to_string());
    let mut args = vec!["run", "rerun", &id, "-R", &r];
    if so_falhas {
        args.push("--failed");
    }
    gh.rodar(cwd, &args, None).map(|_| ())
}

/// O endereço que o `gh` escreve no fim do `create`.
fn ultima_url(s: &str) -> String {
    s.lines().rev().map(str::trim).find(|l| l.starts_with("https://")).unwrap_or_else(|| s.trim()).to_string()
}
