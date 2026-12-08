//! O git que muda algo (o painel do git da IDE, `vista/git_painel.rs`, no espírito do GitHub Desktop): preparar e tirar
//! do commit, commit (e amend), desfazer o último commit, descartar, ignorar, branches, push, pull, fetch, publicar,
//! stash, reverter, merge em andamento, `git init`. E as leituras que só o painel usa (`Info`, `branches`).
//!
//! Sempre o executável `git` do usuário com os argumentos numa lista (nunca por um shell), caminhos depois de `--` e
//! literais (`GIT_LITERAL_PATHSPECS`), sem editor (`GIT_EDITOR=:`, o git não abre nada) e sem pergunta pendurada:
//! `GIT_TERMINAL_PROMPT=0` e `GCM_INTERACTIVE=never` (o gerenciador de credenciais não abre janela; sem a credencial
//! guardada, o erro diz para autenticar no terminal). O que fala com o remoto (push, pull, fetch, publicar) só roda
//! quando o usuário clica: nada aqui é chamado sozinho. Tudo bloqueia: rodar fora da thread da interface.

use super::git::{self, Mudanca, Tipo};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Quanto um comando local (commit com hooks, stash...) pode levar antes de ser encerrado (pelo PID do filho).
const LIMITE_LOCAL: Duration = Duration::from_secs(600);
/// Quanto push, pull e fetch podem levar (sem prompt, só uma rede muito lenta chega perto disso).
const LIMITE_REDE: Duration = Duration::from_secs(300);

/// O que deu errado, para o título do erro no painel (a saída do git vai junto, inteira).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoFalha {
    /// Precisa de usuário e senha (ou chave) que não estão guardados.
    Autenticacao,
    /// O push foi recusado: o remoto tem commits que faltam aqui.
    Rejeitado,
    /// Merge ou pull parou em conflito.
    Conflito,
    /// As alterações locais seriam perdidas (trocar de branch, pull).
    AlteracoesImpedem,
    /// A branch tem commits que não estão em nenhuma outra (apagar pede para forçar).
    NaoMesclada,
    /// Sem conexão com o remoto.
    Rede,
    /// Os dois lados andaram (pull só com fast-forward).
    Divergiu,
    /// Passou do tempo e foi encerrado.
    Tempo,
    /// O `git` não está instalado (ou não abriu).
    SemGit,
    Outro,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Falha {
    pub tipo: TipoFalha,
    /// O que o git escreveu (stderr e stdout).
    pub saida: String,
}

impl Falha {
    fn outra(saida: impl Into<String>) -> Falha {
        Falha { tipo: TipoFalha::Outro, saida: saida.into() }
    }

    /// O título legível do erro.
    pub fn titulo(&self) -> String {
        match self.tipo {
            TipoFalha::Autenticacao => tr!("O git precisa de credenciais para falar com o remoto. Autentique uma vez no terminal (por exemplo, rode git push ali ou gh auth login) e tente de novo.").into(),
            TipoFalha::Rejeitado => tr!("O remoto tem commits que você ainda não tem. Faça Pull antes de enviar.").into(),
            TipoFalha::Conflito => tr!("Conflitos: resolva os arquivos marcados com ! e conclua o merge (ou aborte).").into(),
            TipoFalha::AlteracoesImpedem => tr!("Suas alterações locais seriam sobrescritas. Faça commit ou guarde-as (stash) antes.").into(),
            TipoFalha::NaoMesclada => tr!("A branch tem commits que não estão em nenhuma outra.").into(),
            TipoFalha::Rede => tr!("Não deu para falar com o remoto (sem conexão ou endereço errado).").into(),
            TipoFalha::Divergiu => tr!("A branch daqui e a do remoto andaram cada uma para um lado.").into(),
            TipoFalha::Tempo => tr!("O git demorou demais e foi encerrado.").into(),
            TipoFalha::SemGit => tr!("O git não foi encontrado. Instale o git e abra o app de novo.").into(),
            TipoFalha::Outro => tr!("O git não fez a operação.").into(),
        }
    }
}

/// Classifica a saída de um git que falhou.
pub fn classificar(saida: &str) -> TipoFalha {
    let s = saida.to_lowercase();
    let tem = |x: &[&str]| x.iter().any(|p| s.contains(p));
    if tem(&["could not read username", "could not read password", "authentication failed", "terminal prompts disabled", "permission denied (publickey", "invalid username or password", "host key verification failed", "the requested url returned error: 403", "the requested url returned error: 401"]) {
        TipoFalha::Autenticacao
    } else if tem(&["[rejected]", "non-fast-forward", "fetch first", "failed to push some refs"]) {
        TipoFalha::Rejeitado
    } else if tem(&["would be overwritten", "please commit your changes or stash them", "your local changes"]) {
        TipoFalha::AlteracoesImpedem
    } else if tem(&["conflict", "automatic merge failed", "fix conflicts", "unmerged files"]) {
        TipoFalha::Conflito
    } else if tem(&["not fully merged"]) {
        TipoFalha::NaoMesclada
    } else if tem(&["divergent branches", "not possible to fast-forward", "diverging branches"]) {
        TipoFalha::Divergiu
    } else if tem(&["could not resolve host", "unable to access", "connection timed out", "could not connect", "connection refused", "network is unreachable", "does not appear to be a git repository", "repository not found"]) {
        TipoFalha::Rede
    } else {
        TipoFalha::Outro
    }
}

/// Roda o git (sem shell), com a saída toda. `rede`: o limite de tempo de push, pull e fetch.
pub(crate) fn rodar_com(cwd: &Path, args: &[&str], entrada: Option<&str>, rede: bool) -> Result<String, Falha> {
    rodar_ambiente(cwd, args, entrada, rede, &[])
}

/// Como `rodar_com`, com variáveis de ambiente a mais (valem por cima das daqui; a aba Git passa o editor da lista do
/// rebase e as leituras sem lock).
pub(crate) fn rodar_ambiente(cwd: &Path, args: &[&str], entrada: Option<&str>, rede: bool, ambiente: &[(&str, &str)]) -> Result<String, Falha> {
    let mut c = git::comando();
    c.args(["-c", "core.quotepath=false", "-c", "color.ui=false", "-c", "advice.detachedHead=false"])
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_EDITOR", ":")
        .env("GIT_SEQUENCE_EDITOR", ":")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("LC_ALL", "C")
        .stdin(if entrada.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c.envs(ambiente.iter().copied());
    let mut filho = c.spawn().map_err(|e| Falha { tipo: TipoFalha::SemGit, saida: e.to_string() })?;
    if let (Some(t), Some(mut e)) = (entrada, filho.stdin.take()) {
        use std::io::Write;
        let _ = e.write_all(t.as_bytes());
    }
    // as duas saídas são lidas em threads (um pipe cheio travaria o git)
    let ler = |p: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut p) = p {
                let _ = p.read_to_end(&mut b);
            }
            b
        })
    };
    let out = ler(filho.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = ler(filho.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let limite = if rede { LIMITE_REDE } else { LIMITE_LOCAL };
    let inicio = Instant::now();
    let status = loop {
        match filho.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if inicio.elapsed() > limite => {
                // encerrado pelo PID do próprio filho, nunca por nome
                let _ = filho.kill();
                let _ = filho.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(Falha::outra(e.to_string())),
        }
    };
    let so = String::from_utf8_lossy(&out.join().unwrap_or_default()).into_owned();
    let se = String::from_utf8_lossy(&err.join().unwrap_or_default()).into_owned();
    let tudo = [se.trim_end(), so.trim_end()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("\n");
    match status {
        None => Err(Falha { tipo: TipoFalha::Tempo, saida: tudo }),
        Some(s) if s.success() => Ok(so),
        Some(_) => Err(Falha { tipo: classificar(&tudo), saida: tudo }),
    }
}

pub(crate) fn rodar(cwd: &Path, args: &[&str]) -> Result<String, Falha> {
    rodar_com(cwd, args, None, false)
}

/// Uma linha de saída (sem o fim de linha), ou None se o git falhou.
pub(crate) fn linha(cwd: &Path, args: &[&str]) -> Option<String> {
    rodar(cwd, args).ok().map(|s| s.trim_end_matches(['\r', '\n']).to_string()).filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------- leituras do painel

/// Uma operação parada no meio (merge, rebase, cherry-pick, revert).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operacao {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stash {
    /// `stash@{n}`.
    pub nome: String,
    pub mensagem: String,
    pub em: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UltimoCommit {
    pub sha: String,
    pub resumo: String,
    pub descricao: String,
    /// Já está numa branch do remoto (amend e desfazer ficam de fora).
    pub enviado: bool,
    /// É o primeiro commit do repositório (desfazer apaga a branch inteira, sem pai).
    pub raiz: bool,
}

/// O que o painel mostra além do status.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub operacao: Option<Operacao>,
    /// A mensagem preparada pelo git para o commit do merge (MERGE_MSG), para a caixa de commit.
    pub msg_merge: Option<String>,
    /// Quando foi o último fetch (a data do FETCH_HEAD), em ms.
    pub ultimo_fetch: Option<i64>,
    pub remotos: Vec<String>,
    /// O remoto e a branch de lá (refs/heads/x) da branch atual, pela configuração.
    pub remoto_da_branch: Option<(String, String)>,
    /// `user.name <user.email>` do git config (só para mostrar).
    pub autor: Option<String>,
    pub ultimo: Option<UltimoCommit>,
    pub stashes: Vec<Stash>,
}

fn caminhos_git(cwd: &Path, nomes: &[&str]) -> Vec<std::path::PathBuf> {
    let mut args = vec!["rev-parse"];
    for n in nomes {
        args.push("--git-path");
        args.push(n);
    }
    let out = rodar(cwd, &args).unwrap_or_default();
    out.lines().map(|l| cwd.join(l.trim())).collect()
}

pub fn ler_stashes(out: &str) -> Vec<Stash> {
    let c: Vec<&str> = out.split('\0').collect();
    let mut v = Vec::new();
    let mut i = 0;
    while i + 2 < c.len() {
        let nome = c[i].trim_start_matches(['\n', '\r']).to_string();
        if !nome.is_empty() {
            v.push(Stash { nome, mensagem: c[i + 1].to_string(), em: c[i + 2].trim().parse::<i64>().unwrap_or(0) * 1000 });
        }
        i += 3;
    }
    v
}

pub fn info(cwd: &Path, branch: Option<&str>) -> Info {
    let mut info = Info::default();
    let p = caminhos_git(cwd, &["MERGE_HEAD", "rebase-merge", "rebase-apply", "CHERRY_PICK_HEAD", "REVERT_HEAD", "FETCH_HEAD", "MERGE_MSG"]);
    let existe = |i: usize| p.get(i).is_some_and(|x| x.exists());
    info.operacao = if existe(1) || existe(2) {
        Some(Operacao::Rebase)
    } else if existe(0) {
        Some(Operacao::Merge)
    } else if existe(3) {
        Some(Operacao::CherryPick)
    } else if existe(4) {
        Some(Operacao::Revert)
    } else {
        None
    };
    if info.operacao.is_some() {
        info.msg_merge = p.get(6).and_then(|x| std::fs::read_to_string(x).ok()).map(|m| m.lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>().join("\n").trim().to_string()).filter(|m| !m.is_empty());
    }
    info.ultimo_fetch = p.get(5).and_then(|x| std::fs::metadata(x).ok()).and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
    info.remotos = rodar(cwd, &["remote"]).unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    if let Some(b) = branch {
        let remoto = linha(cwd, &["config", "--get", &format!("branch.{b}.remote")]);
        let merge = linha(cwd, &["config", "--get", &format!("branch.{b}.merge")]);
        if let (Some(r), Some(m)) = (remoto, merge) {
            info.remoto_da_branch = Some((r, m));
        }
    }
    let nome = linha(cwd, &["config", "--get", "user.name"]);
    let email = linha(cwd, &["config", "--get", "user.email"]);
    info.autor = match (nome, email) {
        (Some(n), Some(e)) => Some(format!("{n} <{e}>")),
        (Some(n), None) => Some(n),
        (None, Some(e)) => Some(format!("<{e}>")),
        _ => None,
    };
    if let Some(c) = rodar(cwd, &["log", "-1", "--format=%H%x00%P%x00%B"]).ok().filter(|s| !s.is_empty()) {
        let mut partes = c.splitn(3, '\0');
        let (sha, pais, corpo) = (partes.next().unwrap_or("").to_string(), partes.next().unwrap_or(""), partes.next().unwrap_or(""));
        let (resumo, descricao) = separar_mensagem(corpo);
        // está em alguma branch do remoto? (o que já foi enviado não se reescreve daqui)
        let enviado = rodar(cwd, &["for-each-ref", "--count=1", "--contains", &sha, "--format=%(refname)", "refs/remotes"]).is_ok_and(|s| !s.trim().is_empty());
        info.ultimo = Some(UltimoCommit { sha, resumo, descricao, enviado, raiz: pais.trim().is_empty() });
    }
    info.stashes = ler_stashes(&rodar(cwd, &["stash", "list", "-z", "--format=%gd%x00%s%x00%ct"]).unwrap_or_default());
    info
}

/// O resumo (a primeira linha) e a descrição (o resto, sem as linhas vazias das pontas).
pub fn separar_mensagem(m: &str) -> (String, String) {
    let m = m.trim();
    match m.split_once('\n') {
        Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
        None => (m.to_string(), String::new()),
    }
}

/// Uma branch do seletor: as locais e as do remoto.
#[derive(Clone, Debug, PartialEq)]
pub struct BranchRef {
    /// O nome curto (`main`, `origin/feature`).
    pub nome: String,
    pub remota: bool,
    pub upstream: Option<String>,
    pub em: i64,
    pub atual: bool,
}

pub fn ler_branches(out: &str) -> Vec<BranchRef> {
    let c: Vec<&str> = out.split('\0').collect();
    let mut v = Vec::new();
    let mut i = 0;
    while i + 3 < c.len() {
        let completo = c[i].trim_start_matches(['\n', '\r']);
        i += 4;
        let (nome, remota) = if let Some(n) = completo.strip_prefix("refs/heads/") {
            (n.to_string(), false)
        } else if let Some(n) = completo.strip_prefix("refs/remotes/") {
            // o `origin/HEAD` é só um apelido
            if n.ends_with("/HEAD") {
                continue;
            }
            (n.to_string(), true)
        } else {
            continue;
        };
        v.push(BranchRef { nome, remota, upstream: (!c[i - 3].is_empty()).then(|| c[i - 3].to_string()), em: c[i - 2].trim().parse::<i64>().unwrap_or(0) * 1000, atual: c[i - 1].trim() == "*" });
    }
    v
}

/// As branches locais e as do remoto (as mais recentes primeiro).
pub fn branches(cwd: &Path) -> Vec<BranchRef> {
    let out = rodar(cwd, &["for-each-ref", "--sort=-committerdate", "--format=%(refname)%00%(upstream:short)%00%(committerdate:unix)%00%(HEAD)%00", "refs/heads", "refs/remotes"]).unwrap_or_default();
    ler_branches(&out)
}

/// O nome vale para uma branch? (`git check-ref-format --branch`)
pub fn nome_de_branch_valido(cwd: &Path, nome: &str) -> bool {
    !nome.trim().is_empty() && !nome.starts_with('-') && rodar(cwd, &["check-ref-format", "--branch", nome]).is_ok()
}

// ---------------------------------------------------------------- alterações

/// Põe no índice (a caixa marcada): o arquivo novo, mudado ou apagado; no conflito, marca como resolvido.
pub fn preparar(cwd: &Path, caminhos: &[String]) -> Result<(), Falha> {
    if caminhos.is_empty() {
        return Ok(());
    }
    let mut args = vec!["add", "-A", "--"];
    args.extend(caminhos.iter().map(|s| s.as_str()));
    rodar(cwd, &args).map(|_| ())
}

/// Tira do índice (o disco fica como está). Antes do primeiro commit não há HEAD: sai do índice com `rm --cached`.
pub fn tirar(cwd: &Path, caminhos: &[String], tem_head: bool) -> Result<(), Falha> {
    if caminhos.is_empty() {
        return Ok(());
    }
    let mut args = if tem_head { vec!["restore", "--staged", "--"] } else { vec!["rm", "--cached", "-r", "-q", "--ignore-unmatch", "--"] };
    args.extend(caminhos.iter().map(|s| s.as_str()));
    rodar(cwd, &args).map(|_| ())
}

/// Os caminhos que um arquivo do status envolve no índice (o renomeado tem o antigo também).
pub fn caminhos_de(m: &Mudanca) -> Vec<String> {
    let mut v = vec![m.caminho.clone()];
    if let Some(o) = m.orig.as_ref().filter(|o| !o.is_empty() && **o != m.caminho) {
        v.push(o.clone());
    }
    v
}

/// Commit do que está no índice. Com `amend`, refaz o último (a mensagem nova no lugar).
pub fn commit(cwd: &Path, resumo: &str, descricao: &str, amend: bool) -> Result<(), Falha> {
    let mut msg = resumo.trim().to_string();
    if !descricao.trim().is_empty() {
        msg.push_str("\n\n");
        msg.push_str(descricao.trim());
    }
    msg.push('\n');
    // a mensagem pela entrada padrão (`-F -`): sem limite de tamanho de linha de comando
    let mut args = vec!["commit", "--cleanup=whitespace", "-F", "-"];
    if amend {
        args.push("--amend");
    }
    rodar_com(cwd, &args, Some(&msg), false).map(|_| ())
}

/// Desfaz o último commit (só o commit: as mudanças voltam ao índice, como o "Undo" do GitHub Desktop). Devolve o
/// resumo e a descrição dele, para a caixa de commit.
pub fn desfazer_commit(cwd: &Path, u: &UltimoCommit) -> Result<(String, String), Falha> {
    if u.enviado {
        return Err(Falha::outra(tr!("o commit já está no remoto")));
    }
    if u.raiz {
        // o primeiro commit: a branch volta a não ter commit (o índice fica)
        rodar(cwd, &["update-ref", "-d", "HEAD"])?;
    } else {
        rodar(cwd, &["reset", "--soft", "HEAD~1"])?;
    }
    Ok((u.resumo.clone(), u.descricao.clone()))
}

/// Descarta as mudanças: o que está no disco vai para a lixeira (como o GitHub Desktop: dá para recuperar) e o arquivo
/// volta a ser o do último commit; o arquivo novo só vai para a lixeira. Conflitos ficam de fora (abortar o merge).
pub fn descartar(raiz: &Path, mudancas: &[Mudanca], tem_head: bool) -> Result<(), Falha> {
    for m in mudancas.iter().filter(|m| m.tipo != Tipo::Conflito) {
        // no HEAD: o que estava no último commit volta (o renomeado volta ao nome antigo)
        let no_head = |c: &str| tem_head && rodar(raiz, &["cat-file", "-e", &format!("HEAD:./{c}")]).is_ok();
        let antigo = m.orig.clone().filter(|o| !o.is_empty() && *o != m.caminho);
        // sai do índice primeiro (o arquivo novo preparado, o renomeado)
        if m.indice {
            tirar(raiz, &caminhos_de(m), tem_head)?;
        }
        if raiz.join(&m.caminho).symlink_metadata().is_ok() {
            super::escrita::para_lixeira(raiz, std::slice::from_ref(&m.caminho)).map_err(Falha::outra)?;
        }
        for c in std::iter::once(m.caminho.clone()).chain(antigo) {
            if no_head(&c) {
                rodar(raiz, &["restore", "--source=HEAD", "--staged", "--worktree", "--", &c])?;
            }
        }
    }
    Ok(())
}

/// Escapa um caminho para uma linha do .gitignore.
pub fn padrao_do_gitignore(rel: &str) -> String {
    let mut s = String::new();
    for (i, ch) in rel.chars().enumerate() {
        if matches!(ch, '*' | '?' | '[' | '\\') || (i == 0 && matches!(ch, '#' | '!')) {
            s.push('\\');
        }
        s.push(ch);
    }
    // espaço no fim seria ignorado pelo git
    if s.ends_with(' ') {
        s.pop();
        s.push_str("\\ ");
    }
    s
}

/// Acrescenta uma linha ao .gitignore da pasta da sala (criado se não existe).
pub fn ignorar(raiz: &Path, padrao: &str) -> Result<(), Falha> {
    let arq = raiz.join(".gitignore");
    let atual = std::fs::read_to_string(&arq).unwrap_or_default();
    if atual.lines().any(|l| l.trim_end() == padrao) {
        return Ok(());
    }
    let mut novo = atual;
    if !novo.is_empty() && !novo.ends_with('\n') {
        novo.push('\n');
    }
    novo.push_str(padrao);
    novo.push('\n');
    std::fs::write(&arq, novo).map_err(|e| Falha::outra(e.to_string()))
}

// ---------------------------------------------------------------- branches

/// Troca de branch. A do remoto (`origin/x`) vira a local `x` acompanhando ela (ou a local `x`, se já existe).
pub fn trocar_branch(cwd: &Path, b: &BranchRef, locais: &[String]) -> Result<(), Falha> {
    if b.remota {
        let local = b.nome.split_once('/').map(|(_, n)| n).unwrap_or(&b.nome);
        if locais.iter().any(|l| l == local) {
            return rodar(cwd, &["switch", local]).map(|_| ());
        }
        return rodar(cwd, &["switch", "--track", &b.nome]).map(|_| ());
    }
    rodar(cwd, &["switch", &b.nome]).map(|_| ())
}

/// Cria uma branch (a partir da atual ou de um commit) e troca para ela.
pub fn criar_branch(cwd: &Path, nome: &str, de: Option<&str>) -> Result<(), Falha> {
    let mut args = vec!["switch", "-c", nome];
    if let Some(d) = de {
        args.push(d);
    }
    rodar(cwd, &args).map(|_| ())
}

pub fn renomear_branch(cwd: &Path, de: &str, para: &str) -> Result<(), Falha> {
    rodar(cwd, &["branch", "-m", de, para]).map(|_| ())
}

pub fn apagar_branch(cwd: &Path, nome: &str, forcar: bool) -> Result<(), Falha> {
    rodar(cwd, &["branch", if forcar { "-D" } else { "-d" }, nome]).map(|_| ())
}

/// Vai para um commit sem branch (HEAD destacado).
pub fn checkout_commit(cwd: &Path, sha: &str) -> Result<(), Falha> {
    rodar(cwd, &["switch", "--detach", sha]).map(|_| ())
}

/// Um commit novo que desfaz o commit `sha`.
pub fn reverter(cwd: &Path, sha: &str) -> Result<(), Falha> {
    rodar(cwd, &["revert", "--no-edit", sha]).map(|_| ())
}

// ---------------------------------------------------------------- remoto (só quando o usuário clica)

/// O remoto para buscar e publicar: o da branch, senão o `origin`, senão o primeiro.
pub fn remoto_padrao(info: &Info) -> Option<String> {
    if let Some((r, _)) = &info.remoto_da_branch
        && r != "."
    {
        return Some(r.clone());
    }
    info.remotos.iter().find(|r| *r == "origin").or_else(|| info.remotos.first()).cloned()
}

/// Publica a branch: `git push -u <remoto> <branch>`.
pub fn publicar(cwd: &Path, remoto: &str, branch: &str) -> Result<(), Falha> {
    rodar_com(cwd, &["push", "-u", remoto, &format!("refs/heads/{branch}:refs/heads/{branch}")], None, true).map(|_| ())
}

/// Envia os commits para a branch do remoto que ela acompanha.
pub fn push(cwd: &Path, info: &Info) -> Result<(), Falha> {
    match &info.remoto_da_branch {
        Some((r, m)) if r != "." => rodar_com(cwd, &["push", r, &format!("HEAD:{m}")], None, true).map(|_| ()),
        _ => rodar_com(cwd, &["push"], None, true).map(|_| ()),
    }
}

/// Traz os commits do remoto. Sem `pull.rebase` configurado, faz merge (como o GitHub Desktop); o git novo pararia
/// perguntando como juntar.
pub fn pull(cwd: &Path) -> Result<(), Falha> {
    let mut args = vec!["pull", "--no-edit"];
    if linha(cwd, &["config", "--get", "pull.rebase"]).is_none() {
        args.push("--no-rebase");
    }
    rodar_com(cwd, &args, None, true).map(|_| ())
}

pub fn fetch(cwd: &Path, remoto: &str) -> Result<(), Falha> {
    rodar_com(cwd, &["fetch", "--prune", remoto], None, true).map(|_| ())
}

// ---------------------------------------------------------------- stash, merge, init

/// Guarda as alterações (também os arquivos novos) num stash. Sem os caminhos literais: o `stash -u` limpa os arquivos
/// novos guardados com um `git clean` interno que, com `GIT_LITERAL_PATHSPECS`, não apagava nada (eles ficavam no disco).
pub fn guardar(cwd: &Path, mensagem: &str) -> Result<(), Falha> {
    let mut args = vec!["--no-literal-pathspecs", "stash", "push", "--include-untracked"];
    if !mensagem.trim().is_empty() {
        args.push("-m");
        args.push(mensagem.trim());
    }
    rodar(cwd, &args).map(|_| ())
}

/// Aplica um stash (`remover`: e o tira da lista, o `pop`).
pub fn aplicar_stash(cwd: &Path, nome: &str, remover: bool) -> Result<(), Falha> {
    rodar(cwd, &["stash", if remover { "pop" } else { "apply" }, nome]).map(|_| ())
}

pub fn descartar_stash(cwd: &Path, nome: &str) -> Result<(), Falha> {
    rodar(cwd, &["stash", "drop", nome]).map(|_| ())
}

pub fn abortar(cwd: &Path, op: Operacao) -> Result<(), Falha> {
    let cmd = match op {
        Operacao::Merge => "merge",
        Operacao::Rebase => "rebase",
        Operacao::CherryPick => "cherry-pick",
        Operacao::Revert => "revert",
    };
    rodar(cwd, &[cmd, "--abort"]).map(|_| ())
}

/// Continua o rebase, o cherry-pick ou o revert parado (o merge conclui com um commit).
pub fn continuar(cwd: &Path, op: Operacao) -> Result<(), Falha> {
    let cmd = match op {
        Operacao::Merge => return rodar(cwd, &["commit", "--no-edit"]).map(|_| ()),
        Operacao::Rebase => "rebase",
        Operacao::CherryPick => "cherry-pick",
        Operacao::Revert => "revert",
    };
    rodar(cwd, &[cmd, "--continue"]).map(|_| ())
}

/// `git init` na pasta.
pub fn iniciar(cwd: &Path) -> Result<(), Falha> {
    rodar(cwd, &["init"]).map(|_| ())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn falhas_legiveis() {
        assert_eq!(classificar("fatal: could not read Username for 'https://github.com': terminal prompts disabled"), TipoFalha::Autenticacao);
        assert_eq!(classificar(" ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs"), TipoFalha::Rejeitado);
        assert_eq!(classificar("CONFLICT (content): Merge conflict in a.txt\nAutomatic merge failed; fix conflicts"), TipoFalha::Conflito);
        assert_eq!(classificar("error: Your local changes to the following files would be overwritten by checkout:"), TipoFalha::AlteracoesImpedem);
        assert_eq!(classificar("error: the branch 'x' is not fully merged."), TipoFalha::NaoMesclada);
        assert_eq!(classificar("fatal: unable to access 'https://x/': Could not resolve host: x"), TipoFalha::Rede);
        assert_eq!(classificar("algo"), TipoFalha::Outro);
    }

    #[test]
    fn gitignore_escapa() {
        assert_eq!(padrao_do_gitignore("a/b.txt"), "a/b.txt");
        assert_eq!(padrao_do_gitignore("#x[1]*.log"), "\\#x\\[1]\\*.log");
        assert_eq!(padrao_do_gitignore("!fim "), "\\!fim\\ ");
    }

    #[test]
    fn mensagem_e_listas() {
        assert_eq!(separar_mensagem("Resumo\n\nLinha 1\nLinha 2\n"), ("Resumo".into(), "Linha 1\nLinha 2".into()));
        assert_eq!(separar_mensagem("Só\n"), ("Só".into(), String::new()));
        let s = ler_stashes("stash@{0}\x00On main: x\x001700000000\x00stash@{1}\x00WIP\x001700000001\x00");
        assert_eq!(s.len(), 2);
        assert_eq!((s[1].nome.as_str(), s[1].em), ("stash@{1}", 1_700_000_001_000));
        let b = ler_branches("refs/heads/main\x00origin/main\x001700000000\x00*\x00\nrefs/remotes/origin/HEAD\x00\x000\x00 \x00\nrefs/remotes/origin/feat\x00\x001700000001\x00 \x00");
        assert_eq!(b.len(), 2);
        assert!(b[0].atual && !b[0].remota && b[0].upstream.as_deref() == Some("origin/main"));
        assert!(b[1].remota && b[1].nome == "origin/feat");
    }
}
