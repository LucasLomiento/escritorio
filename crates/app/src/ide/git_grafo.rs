//! As leituras da aba Git (`vista/git_aba`): o histórico em grafo (os commits de todas as branches, ou só da atual, em
//! lotes, com os trilhos calculados aqui a partir dos pais, como o `git log --graph`), a busca por mensagem, autor ou
//! SHA, os detalhes de um commit (os arquivos e o patch), a comparação de duas branches (o que só uma tem e o
//! `git diff a...b`), o histórico de um arquivo (`git log --follow`) e o blame.
//!
//! Sempre o `git` do usuário pelo `git_acoes::rodar_ambiente` (argumentos numa lista, sem shell, com tempo máximo e
//! encerrado pelo PID), sem lock opcional (`GIT_OPTIONAL_LOCKS=0`: não briga com o git que o Claude estiver rodando).
//! Tudo bloqueia: rodar fora da thread da interface.

use super::git::{self, Mudanca, Tipo};
use super::git_acoes::{self as ga, Falha, TipoFalha};
use std::collections::HashSet;
use std::path::Path;

/// Quantos commits cada lote do grafo traz (a lista pede o seguinte quando chega perto do fim).
pub const LOTE: usize = 400;
/// Quantos commits a busca mostra.
pub const MAX_ACHADOS: usize = 300;
/// Quantas versões o histórico de um arquivo mostra.
pub const MAX_VERSOES: usize = 1_000;
/// O patch maior que isto não é mostrado (só a lista de arquivos).
pub const MAX_PATCH: usize = 6 * 1024 * 1024;

const SEP_CAMPO: char = '\u{1f}';
const SEP_REGISTRO: char = '\u{1e}';
/// Os campos de cada commit: sha, pais, autor, e-mail, data, assunto e as referências.
const FORMATO: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%s%x1f%D%x1e";

/// O git só de leitura (sem lock opcional; as mensagens em inglês, que o app compara).
fn ler(cwd: &Path, args: &[&str], entrada: Option<&str>) -> Result<String, Falha> {
    let mut todos = vec!["-c", "core.fsmonitor=false", "-c", "log.showSignature=false"];
    todos.extend_from_slice(args);
    ga::rodar_ambiente(cwd, &todos, entrada, false, &[("GIT_OPTIONAL_LOCKS", "0")])
}

fn falha(texto: impl Into<String>) -> Falha {
    Falha { tipo: TipoFalha::Outro, saida: texto.into() }
}

/// É um SHA (inteiro ou abreviado)?
pub fn parece_sha(s: &str) -> bool {
    (4..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

// ---------------------------------------------------------------- os commits

/// Uma referência que aparece no commit.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Rotulo {
    /// O HEAD destacado (com uma branch, ela vem marcada como a atual).
    Head,
    /// Uma branch local; `true`: é a atual (o HEAD aponta para ela).
    Local(String, bool),
    Remota(String),
    Tag(String),
}

impl Rotulo {
    pub fn nome(&self) -> &str {
        match self {
            Rotulo::Head => "HEAD",
            Rotulo::Local(n, _) | Rotulo::Remota(n) | Rotulo::Tag(n) => n,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommitG {
    pub sha: String,
    pub pais: Vec<String>,
    pub autor: String,
    pub email: String,
    /// Em ms.
    pub em: i64,
    pub assunto: String,
    pub rotulos: Vec<Rotulo>,
}

impl CommitG {
    pub fn curto(&self) -> String {
        self.sha.chars().take(8).collect()
    }

    pub fn eh_merge(&self) -> bool {
        self.pais.len() > 1
    }

    /// Para o menu do commit do painel (`git_painel::menu_commit`).
    pub fn como_commit(&self) -> git::Commit {
        git::Commit { sha: self.sha.clone(), curto: self.curto(), autor: self.autor.clone(), em: self.em, assunto: self.assunto.clone() }
    }
}

/// As referências do `%D` com `--decorate=full` ("HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1").
/// As que o app não mostra (o stash, as do próprio app) ficam de fora.
pub fn ler_decoracao(d: &str) -> Vec<Rotulo> {
    let mut v = Vec::new();
    for parte in d.split(", ").map(str::trim).filter(|p| !p.is_empty()) {
        if let Some(b) = parte.strip_prefix("HEAD -> ") {
            if let Some(n) = b.strip_prefix("refs/heads/") {
                v.push(Rotulo::Local(n.to_string(), true));
            }
        } else if parte == "HEAD" {
            v.push(Rotulo::Head);
        } else if let Some(t) = parte.strip_prefix("tag: ") {
            v.push(Rotulo::Tag(t.strip_prefix("refs/tags/").unwrap_or(t).to_string()));
        } else if let Some(n) = parte.strip_prefix("refs/heads/") {
            v.push(Rotulo::Local(n.to_string(), false));
        } else if let Some(n) = parte.strip_prefix("refs/remotes/") {
            // o `origin/HEAD` é só um apelido
            if !n.ends_with("/HEAD") {
                v.push(Rotulo::Remota(n.to_string()));
            }
        }
    }
    v
}

/// Lê a saída do `git log` com o `FORMATO`.
pub fn ler_log(out: &str) -> Vec<CommitG> {
    out.split(SEP_REGISTRO)
        .filter_map(|r| {
            let r = r.trim_start_matches(['\n', '\r']);
            if r.is_empty() {
                return None;
            }
            let c: Vec<&str> = r.splitn(7, SEP_CAMPO).collect();
            let sha = c.first()?.trim().to_string();
            if !parece_sha(&sha) {
                return None;
            }
            Some(CommitG {
                sha,
                pais: c.get(1).map(|p| p.split_whitespace().map(String::from).collect()).unwrap_or_default(),
                autor: c.get(2).unwrap_or(&"").to_string(),
                email: c.get(3).unwrap_or(&"").to_string(),
                em: c.get(4).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0) * 1000,
                assunto: c.get(5).unwrap_or(&"").to_string(),
                rotulos: ler_decoracao(c.get(6).unwrap_or(&"").trim_end()),
            })
        })
        .collect()
}

/// As pontas de onde o grafo parte: com `todas`, as branches locais, as do remoto, as tags e o HEAD; senão, só o HEAD.
/// Guardadas no começo da leitura, para os lotes seguintes andarem pelo mesmo histórico mesmo que chegue um commit novo.
pub fn pontas(cwd: &Path, todas: bool) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Ok(h) = ler(cwd, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"], None) {
        let h = h.trim().to_string();
        if parece_sha(&h) {
            v.push(h);
        }
    }
    if todas {
        let refs = ler(cwd, &["for-each-ref", "--format=%(objectname)", "refs/heads", "refs/remotes", "refs/tags"], None).unwrap_or_default();
        for r in refs.lines().map(str::trim).filter(|r| parece_sha(r)) {
            if !v.iter().any(|x| x == r) {
                v.push(r.to_string());
            }
        }
    }
    v
}

/// Um lote do grafo: `quantos` commits depois dos `pular` primeiros, na ordem do `git log --date-order` (nenhum pai antes
/// dos filhos). As pontas vão pela entrada padrão (`--stdin`: sem limite de linha de comando).
pub fn lote(cwd: &Path, pontas: &[String], pular: usize, quantos: usize) -> Result<Vec<CommitG>, Falha> {
    if pontas.is_empty() {
        return Ok(Vec::new());
    }
    let (skip, n) = (format!("--skip={pular}"), format!("--max-count={quantos}"));
    let entrada = format!("{}\n", pontas.join("\n"));
    let out = ler(cwd, &["log", "--date-order", "--decorate=full", "--no-color", FORMATO, &skip, &n, "--stdin"], Some(&entrada))?;
    Ok(ler_log(&out))
}

/// Busca por mensagem, autor (sem diferença de maiúsculas, o texto como está, sem regex) ou SHA, nas mesmas pontas do
/// grafo. Os mais novos primeiro.
pub fn buscar(cwd: &Path, pontas: &[String], q: &str) -> Result<Vec<CommitG>, Falha> {
    let q = q.trim();
    if q.is_empty() || pontas.is_empty() {
        return Ok(Vec::new());
    }
    let entrada = format!("{}\n", pontas.join("\n"));
    let n = format!("--max-count={MAX_ACHADOS}");
    let mut achados: Vec<CommitG> = Vec::new();
    let mut vistos: HashSet<String> = HashSet::new();
    let mut juntar = |v: Vec<CommitG>, achados: &mut Vec<CommitG>| {
        for c in v {
            if vistos.insert(c.sha.clone()) {
                achados.push(c);
            }
        }
    };
    if parece_sha(q)
        && let Ok(s) = ler(cwd, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{q}^{{commit}}")], None)
    {
        let s = s.trim().to_string();
        if parece_sha(&s) {
            juntar(ler_log(&ler(cwd, &["log", "-1", "--decorate=full", "--no-color", FORMATO, "--end-of-options", &s], None)?), &mut achados);
        }
    }
    for filtro in [format!("--grep={q}"), format!("--author={q}")] {
        let out = ler(cwd, &["log", "--date-order", "--decorate=full", "--no-color", FORMATO, "--regexp-ignore-case", "--fixed-strings", &filtro, &n, "--stdin"], Some(&entrada))?;
        juntar(ler_log(&out), &mut achados);
    }
    achados.sort_by_key(|c| std::cmp::Reverse(c.em));
    achados.truncate(MAX_ACHADOS);
    Ok(achados)
}

// ---------------------------------------------------------------- os trilhos (as linhas das branches)

/// Um pedaço de linha numa metade da linha do grafo: da coluna `de` (em cima) à `para` (embaixo), na cor `cor`.
pub type Traco = (usize, usize, usize);

/// O desenho de uma linha do grafo: a coluna da bolinha do commit e a cor dela, os traços da metade de cima (que chegam
/// do commit de cima até o meio) e os da metade de baixo (do meio até o de baixo).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinhaGrafo {
    pub no: usize,
    pub cor: usize,
    pub cima: Vec<Traco>,
    pub baixo: Vec<Traco>,
    /// Quantas colunas a linha usa.
    pub largura: usize,
}

/// O estado dos trilhos entre uma linha e a seguinte (e entre um lote e o seguinte): cada coluna espera um commit (o
/// pai de quem passou por ela) e tem uma cor.
#[derive(Clone, Debug, Default)]
pub struct Trilhos {
    colunas: Vec<Option<(String, usize)>>,
    proxima_cor: usize,
}

impl Trilhos {
    fn livre(&mut self) -> usize {
        match self.colunas.iter().position(Option::is_none) {
            Some(k) => k,
            None => {
                self.colunas.push(None);
                self.colunas.len() - 1
            }
        }
    }

    fn nova_cor(&mut self) -> usize {
        let c = self.proxima_cor;
        self.proxima_cor += 1;
        c
    }

    /// A linha do commit `sha` (com os pais `pais`), na ordem em que o `git log` os entrega.
    pub fn linha(&mut self, sha: &str, pais: &[String]) -> LinhaGrafo {
        let antes = self.colunas.clone();
        // as colunas que esperavam este commit (mais de uma: as branches que nasceram dele se juntam aqui)
        let chegam: Vec<usize> = antes.iter().enumerate().filter(|(_, c)| c.as_ref().is_some_and(|(s, _)| s == sha)).map(|(k, _)| k).collect();
        let (no, cor) = match chegam.first() {
            Some(&k) => (k, antes[k].as_ref().map(|(_, c)| *c).unwrap_or(0)),
            // uma ponta (ninguém esperava): uma coluna nova
            None => {
                let k = self.livre();
                (k, self.nova_cor())
            }
        };
        let mut cima = Vec::new();
        for (k, c) in antes.iter().enumerate() {
            if let Some((s, ck)) = c {
                cima.push(if s == sha { (k, no, *ck) } else { (k, k, *ck) });
            }
        }
        for &k in &chegam {
            self.colunas[k] = None;
        }
        if self.colunas.len() <= no {
            self.colunas.resize(no + 1, None);
        }
        let mut baixo = Vec::new();
        // as que só passam por aqui continuam
        for (k, c) in antes.iter().enumerate() {
            if let Some((s, ck)) = c
                && s != sha
            {
                baixo.push((k, k, *ck));
            }
        }
        // o primeiro pai continua na coluna do commit; os outros (o merge) vão para a coluna que já espera por ele ou
        // para uma nova
        match pais.first() {
            Some(p) => {
                self.colunas[no] = Some((p.clone(), cor));
                baixo.push((no, no, cor));
            }
            None => self.colunas[no] = None,
        }
        for p in pais.iter().skip(1) {
            match self.colunas.iter().position(|c| c.as_ref().is_some_and(|(s, _)| s == p)) {
                Some(k) => {
                    let ck = self.colunas[k].as_ref().map(|(_, c)| *c).unwrap_or(cor);
                    baixo.push((no, k, ck));
                }
                None => {
                    let k = self.livre();
                    let ck = self.nova_cor();
                    self.colunas[k] = Some((p.clone(), ck));
                    baixo.push((no, k, ck));
                }
            }
        }
        while self.colunas.last().is_some_and(Option::is_none) {
            self.colunas.pop();
        }
        let largura = antes.len().max(self.colunas.len()).max(no + 1);
        LinhaGrafo { no, cor, cima, baixo, largura }
    }
}

// ---------------------------------------------------------------- um commit

#[derive(Clone, Debug, PartialEq)]
pub struct Detalhe {
    pub sha: String,
    pub pais: Vec<String>,
    pub autor: String,
    pub email: String,
    pub em: i64,
    pub mensagem: String,
    /// Os arquivos (em relação ao primeiro pai; o primeiro commit, em relação a nada).
    pub arquivos: Vec<Mudanca>,
    /// O patch inteiro (vazio quando passou de `MAX_PATCH`: `grande`).
    pub patch: String,
    pub grande: bool,
}

/// Os argumentos comuns dos diffs mostrados (o prefixo a/ b/ que o componente de diff entende, sem programa externo).
const DIFF: [&str; 6] = ["--no-color", "--no-ext-diff", "-M", "--relative", "--src-prefix=a/", "--dst-prefix=b/"];

fn patch_limitado(p: String) -> (String, bool) {
    if p.len() > MAX_PATCH { (String::new(), true) } else { (p, false) }
}

/// O que mudou num commit (os arquivos e o patch; o merge, em relação ao primeiro pai).
pub fn detalhe(cwd: &Path, sha: &str) -> Result<Detalhe, Falha> {
    if !parece_sha(sha) {
        return Err(falha(sha));
    }
    let cab = ler(cwd, &["show", "-s", "--no-color", "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%B", "--end-of-options", sha], None)?;
    let c: Vec<&str> = cab.splitn(6, SEP_CAMPO).collect();
    let sha = c.first().map(|s| s.trim().to_string()).unwrap_or_default();
    let pais: Vec<String> = c.get(1).map(|p| p.split_whitespace().map(String::from).collect()).unwrap_or_default();
    let (lista, patch) = match pais.first() {
        Some(p) => {
            let mut a = vec!["diff", "--name-status", "-z"];
            a.extend_from_slice(&DIFF);
            a.extend_from_slice(&[p.as_str(), &sha, "--", "."]);
            let mut b = vec!["diff"];
            b.extend_from_slice(&DIFF);
            b.extend_from_slice(&[p.as_str(), &sha, "--", "."]);
            (ler(cwd, &a, None)?, ler(cwd, &b, None)?)
        }
        None => {
            let mut a = vec!["show", "--format=", "--name-status", "-z"];
            a.extend_from_slice(&DIFF);
            a.extend_from_slice(&[&sha, "--", "."]);
            let mut b = vec!["show", "--format="];
            b.extend_from_slice(&DIFF);
            b.extend_from_slice(&[&sha, "--", "."]);
            (ler(cwd, &a, None)?, ler(cwd, &b, None)?)
        }
    };
    let (patch, grande) = patch_limitado(patch);
    Ok(Detalhe {
        sha,
        pais,
        autor: c.get(2).unwrap_or(&"").to_string(),
        email: c.get(3).unwrap_or(&"").to_string(),
        em: c.get(4).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0) * 1000,
        mensagem: c.get(5).unwrap_or(&"").trim().to_string(),
        arquivos: git::ler_name_status(&lista),
        patch,
        grande,
    })
}

/// A mensagem inteira de um commit (para editar).
pub fn mensagem(cwd: &Path, sha: &str) -> Result<String, Falha> {
    if !parece_sha(sha) {
        return Err(falha(sha));
    }
    Ok(ler(cwd, &["show", "-s", "--no-color", "--format=%B", "--end-of-options", sha], None)?.trim().to_string())
}

// ---------------------------------------------------------------- comparar branches

#[derive(Clone, Debug, PartialEq)]
pub struct Comparacao {
    /// Os commits que só `a` tem (o que `b` ainda não tem) e os que só `b` tem.
    pub so_a: Vec<CommitG>,
    pub so_b: Vec<CommitG>,
    /// O que `b` mudou desde o ponto em que saiu de `a` (`git diff a...b`).
    pub arquivos: Vec<Mudanca>,
    pub patch: String,
    pub grande: bool,
}

/// Compara as branches `a` e `b` (os nomes como o `for-each-ref` dá).
pub fn comparar(cwd: &Path, a: &str, b: &str) -> Result<Comparacao, Falha> {
    let n = format!("--max-count={MAX_ACHADOS}");
    let log = |faixa: String| -> Result<Vec<CommitG>, Falha> { Ok(ler_log(&ler(cwd, &["log", "--date-order", "--decorate=full", "--no-color", FORMATO, &n, "--end-of-options", &faixa], None)?)) };
    let so_a = log(format!("{b}..{a}"))?;
    let so_b = log(format!("{a}..{b}"))?;
    let tres = format!("{a}...{b}");
    let mut x = vec!["diff", "--name-status", "-z"];
    x.extend_from_slice(&DIFF);
    x.extend_from_slice(&["--end-of-options", &tres, "--", "."]);
    let mut y = vec!["diff"];
    y.extend_from_slice(&DIFF);
    y.extend_from_slice(&["--end-of-options", &tres, "--", "."]);
    let arquivos = git::ler_name_status(&ler(cwd, &x, None)?);
    let (patch, grande) = patch_limitado(ler(cwd, &y, None)?);
    Ok(Comparacao { so_a, so_b, arquivos, patch, grande })
}

// ---------------------------------------------------------------- o histórico de um arquivo

/// Uma versão de um arquivo: o commit, o caminho que ele tinha ali (o `--follow` segue os renomeados), o nome de antes
/// (quando foi renomeado nesse commit) e o que aconteceu com ele.
#[derive(Clone, Debug, PartialEq)]
pub struct VersaoArquivo {
    pub commit: CommitG,
    pub caminho: String,
    pub orig: Option<String>,
    pub tipo: Tipo,
}

/// Um caminho da saída do git sem `-z`: os com caracteres especiais vêm entre aspas, escapados como em C.
fn caminho_da_saida(s: &str) -> String {
    let Some(dentro) = s.strip_prefix('"').and_then(|x| x.strip_suffix('"')) else { return s.to_string() };
    let mut bytes = Vec::new();
    let mut it = dentro.bytes().peekable();
    while let Some(b) = it.next() {
        if b != b'\\' {
            bytes.push(b);
            continue;
        }
        match it.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(d @ b'0'..=b'7') => {
                let mut v = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(&e @ b'0'..=b'7') = it.peek() {
                        v = v * 8 + u32::from(e - b'0');
                        it.next();
                    }
                }
                bytes.push(v as u8);
            }
            Some(o) => bytes.push(o),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn ler_historico_arquivo(out: &str) -> Vec<VersaoArquivo> {
    let mut v = Vec::new();
    for r in out.split(SEP_REGISTRO) {
        let r = r.trim_start_matches(['\n', '\r']);
        if r.is_empty() {
            continue;
        }
        let c: Vec<&str> = r.splitn(7, SEP_CAMPO).collect();
        let Some(commit) = ler_log(&format!("{}{SEP_REGISTRO}", c[..c.len().min(6)].join(&SEP_CAMPO.to_string()))).pop() else { continue };
        let resto = c.get(6).copied().unwrap_or("");
        let Some(l) = resto.lines().map(str::trim_end).find(|l| !l.trim().is_empty()) else { continue };
        let partes: Vec<&str> = l.split('\t').collect();
        let letra = partes.first().and_then(|s| s.chars().next()).unwrap_or('M');
        let (caminho, orig, tipo) = match letra {
            'R' | 'C' if partes.len() >= 3 => (caminho_da_saida(partes[2]), Some(caminho_da_saida(partes[1])), Tipo::Renomeado),
            'A' => (caminho_da_saida(partes.get(1).unwrap_or(&"")), None, Tipo::Adicionado),
            'D' => (caminho_da_saida(partes.get(1).unwrap_or(&"")), None, Tipo::Apagado),
            _ => (caminho_da_saida(partes.get(1).unwrap_or(&"")), None, Tipo::Modificado),
        };
        v.push(VersaoArquivo { commit, caminho, orig, tipo });
    }
    v
}

/// As versões do arquivo `rel` (relativo à pasta da sala), dos commits mais novos aos mais antigos, seguindo os
/// renomeados.
pub fn historico_arquivo(cwd: &Path, rel: &str) -> Result<Vec<VersaoArquivo>, Falha> {
    let rel = super::relativo_seguro(rel).ok_or_else(|| falha(rel))?;
    let n = format!("--max-count={MAX_VERSOES}");
    let out = ler(cwd, &["log", "--follow", "--no-color", "--decorate=full", "--name-status", "-M", "--relative", "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%s%x1f", &n, "--", &rel], None)?;
    Ok(ler_historico_arquivo(&out))
}

// ---------------------------------------------------------------- blame

#[derive(Clone, Debug, PartialEq)]
pub struct LinhaBlame {
    pub sha: String,
    pub autor: String,
    /// Em ms.
    pub em: i64,
    pub assunto: String,
    /// O número da linha no commit que a mudou (a partir de 1).
    pub linha_original: usize,
    pub texto: String,
}

impl LinhaBlame {
    /// A linha ainda não está em nenhum commit (mudada no disco ou no editor): o blame dá a ela o SHA só de zeros.
    pub fn sem_commit(&self) -> bool {
        self.sha.bytes().all(|b| b == b'0')
    }
}

/// Lê o `git blame --porcelain`: o cabeçalho de cada commit vem só na primeira linha dele.
pub fn ler_blame(out: &str) -> Vec<LinhaBlame> {
    #[derive(Default, Clone)]
    struct Info {
        autor: String,
        em: i64,
        assunto: String,
    }
    let mut infos: std::collections::HashMap<String, Info> = std::collections::HashMap::new();
    let mut v = Vec::new();
    let mut atual: Option<(String, usize)> = None;
    for l in out.split('\n') {
        if let Some(texto) = l.strip_prefix('\t') {
            if let Some((sha, orig)) = atual.take() {
                let i = infos.get(&sha).cloned().unwrap_or_default();
                v.push(LinhaBlame { sha, autor: i.autor, em: i.em, assunto: i.assunto, linha_original: orig, texto: texto.trim_end_matches('\r').to_string() });
            }
            continue;
        }
        let mut p = l.splitn(2, ' ');
        let (chave, valor) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
        if chave.len() == 40 || chave.len() == 64 {
            if parece_sha(chave) {
                let orig = valor.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0);
                infos.entry(chave.to_string()).or_default();
                atual = Some((chave.to_string(), orig));
            }
            continue;
        }
        let Some((sha, _)) = &atual else { continue };
        let info = infos.entry(sha.clone()).or_default();
        match chave {
            "author" => info.autor = valor.to_string(),
            "author-time" => info.em = valor.trim().parse::<i64>().unwrap_or(0) * 1000,
            "summary" => info.assunto = valor.to_string(),
            _ => {}
        }
    }
    v
}

/// O blame do arquivo `rel`. Com `conteudo`, o do texto dado (o do editor, com mudanças ainda não salvas: as linhas
/// novas ficam `sem_commit`).
pub fn blame(cwd: &Path, rel: &str, conteudo: Option<&str>) -> Result<Vec<LinhaBlame>, Falha> {
    let rel = super::relativo_seguro(rel).ok_or_else(|| falha(rel))?;
    let mut args = vec!["blame", "--porcelain"];
    if conteudo.is_some() {
        args.extend_from_slice(&["--contents", "-"]);
    }
    args.extend_from_slice(&["--", &rel]);
    Ok(ler_blame(&ler(cwd, &args, conteudo)?))
}

#[cfg(test)]
pub(crate) mod testes;
