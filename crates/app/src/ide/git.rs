//! O git de um projeto (port de `server/ide/git.ts`): só comandos de leitura (os que mudam algo ficam em
//! `git_acoes.rs`), sempre com GIT_OPTIONAL_LOCKS=0 (o status
//! não pega o lock do índice, então não briga com o git que o Claude estiver rodando), sem prompt e sem fsmonitor.
//! Caminhos sempre depois de "--" e relativos à pasta da sala ("./caminho" no git show). Tudo bloqueia: rodar fora da
//! thread da interface.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Arquivos na busca rápida (Ctrl+P).
pub const MAX_ARQUIVOS_BUSCA: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tipo {
    Modificado,
    Adicionado,
    Apagado,
    Renomeado,
    Novo,
    Conflito,
    /// Mudou de tipo (arquivo comum ↔ link simbólico): o `T` do git.
    Transformado,
}

impl Tipo {
    /// A letra da árvore e das alterações.
    pub fn letra(self) -> &'static str {
        match self {
            Tipo::Modificado => "M",
            Tipo::Adicionado => "A",
            Tipo::Apagado => "D",
            Tipo::Renomeado => "R",
            Tipo::Novo => "U",
            Tipo::Conflito => "!",
            Tipo::Transformado => "T",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mudanca {
    pub caminho: String,
    /// Caminho antigo (renomeado).
    pub orig: Option<String>,
    pub tipo: Tipo,
    pub mais: Option<u32>,
    pub menos: Option<u32>,
    /// Há mudança no índice (entra no próximo commit: a caixa marcada do painel do git).
    pub indice: bool,
    /// Há mudança fora do índice (no disco, ainda não preparada). Com as duas, o arquivo está preparado em parte.
    pub disco: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub branch: Option<String>,
    /// Commit atual (curto); None antes do primeiro commit.
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub a_frente: Option<u32>,
    pub atras: Option<u32>,
    pub mudancas: Vec<Mudanca>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub nome: String,
    pub upstream: Option<String>,
    pub em: i64,
    pub assunto: String,
    pub atual: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub sha: String,
    pub curto: String,
    pub autor: String,
    pub em: i64,
    pub assunto: String,
}

/// As duas versões de um arquivo para o diff.
#[derive(Clone, Debug, PartialEq)]
pub enum Lados {
    Texto { antes: String, depois: String, rotulo_antes: String, rotulo_depois: String },
    Binario,
    Grande,
}

/// O `git` do sistema, sem janela. Nos testes, a busca do repositório para em `target/teste` (o
/// `GIT_CEILING_DIRECTORIES`): uma pasta de teste sem `.git` nunca cai no repositório do próprio código.
pub(crate) fn comando() -> Command {
    let mut c = Command::new("git");
    sessoes::sem_janela(&mut c);
    #[cfg(test)]
    c.env("GIT_CEILING_DIRECTORIES", pasta_de_testes());
    c
}

/// `target/teste`, onde ficam os repositórios dos testes.
#[cfg(test)]
pub(crate) fn pasta_de_testes() -> std::path::PathBuf {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).expect("raiz do workspace");
    raiz.join("target").join("teste")
}

fn git(cwd: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let o = comando()
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotepath=false", "-c", "color.ui=false"])
        .args(args)
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    o.status.success().then_some(o.stdout)
}

fn texto(b: Vec<u8>) -> String {
    String::from_utf8_lossy(&b).into_owned()
}

pub fn eh_repo(cwd: &Path) -> bool {
    git(cwd, &["rev-parse", "--is-inside-work-tree"]).is_some_and(|o| texto(o).trim() == "true")
}

fn tipo_de(x: char, y: char) -> Tipo {
    if x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D') {
        return Tipo::Conflito;
    }
    let s = if x != '.' { x } else { y };
    match s {
        'A' => Tipo::Adicionado,
        'D' => Tipo::Apagado,
        _ if y == 'D' => Tipo::Apagado,
        'R' | 'C' => Tipo::Renomeado,
        'T' => Tipo::Transformado,
        _ => Tipo::Modificado,
    }
}

/// Interpreta `git status --porcelain=v2 -z --branch`.
pub fn ler_status_v2(out: &str) -> Status {
    let mut st = Status::default();
    let campos: Vec<&str> = out.split('\0').collect();
    let mut i = 0;
    while i < campos.len() {
        let linha = campos[i];
        i += 1;
        if linha.is_empty() {
            continue;
        }
        if let Some(oid) = linha.strip_prefix("# branch.oid ") {
            st.head = (oid != "(initial)").then(|| oid.chars().take(8).collect());
        } else if let Some(b) = linha.strip_prefix("# branch.head ") {
            st.branch = (b != "(detached)").then(|| b.to_string());
        } else if let Some(u) = linha.strip_prefix("# branch.upstream ") {
            st.upstream = Some(u.to_string());
        } else if let Some(ab) = linha.strip_prefix("# branch.ab ") {
            let mut p = ab.split(' ');
            if let (Some(a), Some(b)) = (p.next().and_then(|x| x.strip_prefix('+')), p.next().and_then(|x| x.strip_prefix('-'))) {
                st.a_frente = a.parse().ok();
                st.atras = b.parse().ok();
            }
        } else if linha.starts_with("1 ") || linha.starts_with("u ") {
            // 1 XY sub mH mI mW hH hI caminho | u XY sub m1 m2 m3 mW h1 h2 h3 caminho
            let partes: Vec<&str> = linha.split(' ').collect();
            let xy: Vec<char> = partes.get(1).unwrap_or(&"..").chars().collect();
            let pula = if linha.starts_with('1') { 8 } else { 10 };
            let caminho = partes.get(pula..).map(|p| p.join(" ")).unwrap_or_default();
            let conflito = linha.starts_with('u');
            let tipo = if conflito { Tipo::Conflito } else { tipo_de(xy[0], xy[1]) };
            let (indice, disco) = if conflito { (false, true) } else { (xy[0] != '.', xy[1] != '.') };
            st.mudancas.push(Mudanca { caminho, orig: None, tipo, mais: None, menos: None, indice, disco });
        } else if linha.starts_with("2 ") {
            // 2 XY sub mH mI mW hH hI Xscore caminho \0 caminhoAntigo
            let partes: Vec<&str> = linha.split(' ').collect();
            let xy: Vec<char> = partes.get(1).unwrap_or(&"..").chars().collect();
            let caminho = partes.get(9..).map(|p| p.join(" ")).unwrap_or_default();
            let orig = campos.get(i).map(|s| s.to_string());
            i += 1;
            st.mudancas.push(Mudanca { caminho, orig, tipo: Tipo::Renomeado, mais: None, menos: None, indice: xy[0] != '.', disco: xy[1] != '.' });
        } else if let Some(c) = linha.strip_prefix("? ") {
            st.mudancas.push(Mudanca { caminho: c.to_string(), orig: None, tipo: Tipo::Novo, mais: None, menos: None, indice: false, disco: true });
        }
    }
    st
}

/// Linhas +/− por arquivo de `git diff --numstat -z` (binário fica sem números).
pub fn ler_numstat(out: &str) -> HashMap<String, (u32, u32)> {
    let mut m = HashMap::new();
    let campos: Vec<&str> = out.split('\0').collect();
    let mut i = 0;
    while i < campos.len() {
        let c = campos[i];
        i += 1;
        if c.is_empty() {
            continue;
        }
        let mut p = c.splitn(3, '\t');
        let (Some(a), Some(r), Some(caminho)) = (p.next(), p.next(), p.next()) else { continue };
        let mut caminho = caminho.trim_start_matches('\n').to_string();
        // renomeado: "add\tdel\t" seguido de \0antigo\0novo
        if caminho.is_empty() {
            i += 1;
            caminho = campos.get(i).unwrap_or(&"").to_string();
            i += 1;
        }
        if let (Ok(a), Ok(r)) = (a.trim_start_matches('\n').parse(), r.parse()) {
            m.insert(caminho, (a, r));
        }
    }
    m
}

pub fn status(cwd: &Path) -> Option<Status> {
    if !eh_repo(cwd) {
        return None;
    }
    let out = texto(git(cwd, &["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all", "--", "."])?);
    let mut st = ler_status_v2(&out);
    // +/− em relação ao último commit (o que mudou desde ele, no índice ou não)
    if st.head.is_some()
        && let Some(n) = git(cwd, &["diff", "--numstat", "-z", "-M", "HEAD", "--", "."]) {
            let num = ler_numstat(&texto(n));
            for c in &mut st.mudancas {
                if let Some((a, r)) = num.get(&c.caminho) {
                    c.mais = Some(*a);
                    c.menos = Some(*r);
                }
            }
        }
    // os caminhos do git são relativos à raiz do repositório; a sala pode ser uma subpasta dele
    let prefixo = git(cwd, &["rev-parse", "--show-prefix"]).map(texto).unwrap_or_default().trim().to_string();
    if !prefixo.is_empty() {
        for c in &mut st.mudancas {
            if let Some(r) = c.caminho.strip_prefix(&prefixo) {
                c.caminho = r.to_string();
            }
            if let Some(o) = c.orig.as_ref().and_then(|o| o.strip_prefix(&prefixo)) {
                c.orig = Some(o.to_string());
            }
        }
    }
    st.mudancas.sort_by(|a, b| a.caminho.cmp(&b.caminho));
    Some(st)
}

/// Arquivos para a busca rápida: os do git (rastreados e novos que não estão no .gitignore); fora de um repositório,
/// uma caminhada pela pasta sem as pesadas.
pub fn arquivos(cwd: &Path) -> (Vec<String>, bool) {
    if let Some(out) = git(cwd, &["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "."]) {
        let apagados: HashSet<String> = git(cwd, &["ls-files", "-z", "--deleted", "--", "."]).map(texto).unwrap_or_default().split('\0').filter(|s| !s.is_empty()).map(String::from).collect();
        let mut vistos = HashSet::new();
        let todos: Vec<String> = texto(out).split('\0').filter(|f| !f.is_empty() && !apagados.contains(*f) && vistos.insert(f.to_string())).map(String::from).collect();
        let truncado = todos.len() > MAX_ARQUIVOS_BUSCA;
        return (todos.into_iter().take(MAX_ARQUIVOS_BUSCA).collect(), truncado);
    }
    let mut out = Vec::new();
    let mut pilha = vec![String::new()];
    while let Some(dir) = pilha.pop() {
        let Ok(rd) = std::fs::read_dir(cwd.join(&dir)) else { continue };
        for e in rd.flatten() {
            let nome = e.file_name().to_string_lossy().to_string();
            let rel = if dir.is_empty() { nome.clone() } else { format!("{dir}/{nome}") };
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !nome.starts_with('.') && !super::HEAVY_DIRS.contains(&nome.as_str()) {
                        pilha.push(rel);
                    }
                }
                Ok(t) if t.is_file() => out.push(rel),
                _ => {}
            }
            if out.len() > MAX_ARQUIVOS_BUSCA {
                return (out, true);
            }
        }
    }
    out.sort();
    (out, false)
}

fn ref_valida(r: &str) -> bool {
    (4..=64).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Conteúdo de um arquivo numa revisão (`HEAD` ou um commit). None se não existe nela.
fn mostrar(cwd: &Path, rev: &str, rel: &str) -> Option<Vec<u8>> {
    git(cwd, &["show", &format!("{rev}:./{rel}")])
}

/// As duas versões de um arquivo: sem `ref`, o último commit x o disco; com `ref`, o pai dele x ele.
pub fn lados(cwd: &Path, rel: &str, orig: Option<&str>, r: Option<&str>) -> Option<Lados> {
    let rel = super::relativo_seguro(rel)?;
    let orig = match orig.filter(|o| !o.is_empty()) {
        Some(o) => super::relativo_seguro(o)?,
        None => rel.clone(),
    };
    let (antes, depois, ra, rd) = match r.filter(|r| !r.is_empty()) {
        Some(r) => {
            if !ref_valida(r) {
                return None;
            }
            let curto: String = r.chars().take(8).collect();
            (mostrar(cwd, &format!("{r}^"), &orig), mostrar(cwd, r, &rel), format!("{curto}^"), curto)
        }
        None => {
            let disco = match super::ler(cwd, &rel) {
                Some(super::Conteudo::Texto(t)) => Some(t.into_bytes()),
                Some(super::Conteudo::Grande(_)) => return Some(Lados::Grande),
                Some(_) => return Some(Lados::Binario),
                None => None,
            };
            (mostrar(cwd, "HEAD", &orig), disco, "HEAD".to_string(), tr!("no disco").to_string())
        }
    };
    let grande = |b: &Option<Vec<u8>>| b.as_ref().is_some_and(|b| b.len() as u64 > super::MAX_TEXT_BYTES);
    if grande(&antes) || grande(&depois) {
        return Some(Lados::Grande);
    }
    let binario = |b: &Option<Vec<u8>>| b.as_ref().is_some_and(|b| super::parece_binario(b));
    if binario(&antes) || binario(&depois) {
        return Some(Lados::Binario);
    }
    let t = |b: Option<Vec<u8>>| b.map(texto).unwrap_or_default();
    Some(Lados::Texto { antes: t(antes), depois: t(depois), rotulo_antes: ra, rotulo_depois: rd })
}

/// Branches locais (as mais recentes primeiro) e os últimos commits do branch atual.
pub fn historico(cwd: &Path) -> (Vec<Branch>, Vec<Commit>) {
    let atual = git(cwd, &["branch", "--show-current"]).map(texto).unwrap_or_default().trim().to_string();
    let refs = git(cwd, &["for-each-ref", "--sort=-committerdate", "--count=60", "--format=%(refname:short)%00%(upstream:short)%00%(committerdate:unix)%00%(subject)%00", "refs/heads"]).map(texto).unwrap_or_default();
    let c: Vec<&str> = refs.split('\0').collect();
    let mut branches = Vec::new();
    let mut i = 0;
    while i + 3 < c.len() {
        let nome = c[i].trim_start_matches('\n').to_string();
        if !nome.is_empty() {
            branches.push(Branch {
                atual: nome == atual,
                upstream: (!c[i + 1].is_empty()).then(|| c[i + 1].to_string()),
                em: c[i + 2].parse::<i64>().unwrap_or(0) * 1000,
                assunto: c[i + 3].to_string(),
                nome,
            });
        }
        i += 4;
    }
    let log = git(cwd, &["log", "-n", "50", "--format=%H%x00%h%x00%an%x00%at%x00%s%x00", "--", "."]).map(texto).unwrap_or_default();
    let c: Vec<&str> = log.split('\0').collect();
    let mut commits = Vec::new();
    let mut i = 0;
    while i + 4 < c.len() {
        let sha = c[i].trim_start_matches('\n').to_string();
        if !sha.is_empty() {
            commits.push(Commit { sha, curto: c[i + 1].into(), autor: c[i + 2].into(), em: c[i + 3].parse::<i64>().unwrap_or(0) * 1000, assunto: c[i + 4].into() });
        }
        i += 5;
    }
    (branches, commits)
}

/// Arquivos mudados num commit (relativos à pasta da sala).
pub fn arquivos_do_commit(cwd: &Path, r: &str) -> Option<Vec<Mudanca>> {
    if !ref_valida(r) {
        return None;
    }
    let out = texto(git(cwd, &["show", "--format=", "--name-status", "-z", "-M", "--relative", r, "--", "."])?);
    Some(ler_name_status(&out))
}

pub fn ler_name_status(out: &str) -> Vec<Mudanca> {
    let campos: Vec<&str> = out.split('\0').collect();
    let mut files = Vec::new();
    let mut i = 0;
    while i < campos.len() {
        let s = campos[i].trim();
        i += 1;
        if s.is_empty() {
            continue;
        }
        let letra = s.chars().next().unwrap_or('M');
        if letra == 'R' || letra == 'C' {
            let orig = campos.get(i).map(|x| x.to_string());
            let caminho = campos.get(i + 1).unwrap_or(&"").to_string();
            i += 2;
            files.push(Mudanca { caminho, orig, tipo: Tipo::Renomeado, mais: None, menos: None, indice: false, disco: false });
        } else {
            let caminho = campos.get(i).unwrap_or(&"").to_string();
            i += 1;
            files.push(Mudanca { caminho, orig: None, tipo: tipo_de(letra, '.'), mais: None, menos: None, indice: false, disco: false });
        }
    }
    files
}

/// Quais destes caminhos o .gitignore ignora (a árvore mostra esmaecidos, como o Zed).
pub fn ignorados(cwd: &Path, caminhos: &[String]) -> HashSet<String> {
    if caminhos.is_empty() {
        return HashSet::new();
    }
    let Ok(mut filho) = comando()
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotepath=false", "check-ignore", "-z", "--stdin"])
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return HashSet::new();
    };
    if let Some(mut e) = filho.stdin.take() {
        let mut dados = caminhos.join("\0");
        dados.push('\0');
        let _ = e.write_all(dados.as_bytes());
    }
    let Ok(o) = filho.wait_with_output() else { return HashSet::new() };
    texto(o.stdout).split('\0').filter(|s| !s.is_empty()).map(String::from).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn status_v2_com_branch_renomeado_e_novo() {
        let out = "# branch.oid 1234567890abcdef\x00# branch.head main\x00# branch.upstream origin/main\x00# branch.ab +2 -1\x001 .M N... 100644 100644 100644 aaa bbb src/a.rs\x002 R. N... 100644 100644 100644 aaa bbb R100 novo nome.rs\x00velho.rs\x00? solto.txt\x00u UU N... 1 2 3 4 h1 h2 h3 briga.rs\x00";
        let st = ler_status_v2(out);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.head.as_deref(), Some("12345678"));
        assert_eq!((st.a_frente, st.atras), (Some(2), Some(1)));
        assert_eq!(st.mudancas.len(), 4);
        assert_eq!(st.mudancas[0].tipo, Tipo::Modificado);
        assert_eq!(st.mudancas[1].caminho, "novo nome.rs");
        assert_eq!(st.mudancas[1].orig.as_deref(), Some("velho.rs"));
        assert_eq!(st.mudancas[2].tipo, Tipo::Novo);
        assert_eq!(st.mudancas[3].tipo, Tipo::Conflito);
    }

    #[test]
    fn numstat_com_renomeado_e_binario() {
        let out = "3\t1\tsrc/a.rs\x00-\t-\timg.png\x005\t0\t\x00velho.rs\x00novo.rs\x00";
        let m = ler_numstat(out);
        assert_eq!(m.get("src/a.rs"), Some(&(3, 1)));
        assert!(!m.contains_key("img.png"));
        assert_eq!(m.get("novo.rs"), Some(&(5, 0)));
    }

    #[test]
    fn name_status_do_commit() {
        let f = ler_name_status("M\0a.rs\0R100\0b.rs\0c.rs\0A\0d.rs\0");
        assert_eq!(f.len(), 3);
        assert_eq!(f[1].caminho, "c.rs");
        assert_eq!(f[1].orig.as_deref(), Some("b.rs"));
        assert_eq!(f[2].tipo, Tipo::Adicionado);
    }
}
