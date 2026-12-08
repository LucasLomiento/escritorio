//! O git que a aba Git (`vista/git_aba`) roda para juntar branches e reescrever o histórico local: merge (com commit ou
//! fast-forward), squash e merge, rebase da branch atual sobre outra, cherry-pick (também levando a outra branch) e
//! reescrever os commits que ainda não foram enviados (juntar com o de baixo, editar a mensagem, apagar, reordenar),
//! com o "Desfazer".
//!
//! Reescrever é um `git rebase -i` sem ninguém editando: o app escreve antes a lista de passos (`pick`, `squash`,
//! `fixup`, `reword`, `drop`, na ordem nova) num arquivo dentro da pasta do git (`.git/escritorio-rebase-lista`) e o
//! "editor" da lista é `cp "$ESCRITORIO_LISTA"`: o git o roda (pelo sh dele, também no Windows, onde o Git for Windows
//! traz o `cp`) com o arquivo da lista dele como argumento, e o `cp` troca o conteúdo pelo do app. O caminho do arquivo
//! vai numa variável de ambiente, nunca no texto do comando, e nada que o usuário escreveu passa por um shell: a
//! mensagem nova de um `reword` vai do mesmo jeito (`GIT_EDITOR='cp "$ESCRITORIO_MENSAGEM"'`). O próprio executável do
//! app com um argumento escondido daria no mesmo, mas nos testes o executável é o dos testes, e o `cp` é um programa
//! que o git do usuário já tem. Antes de começar, o HEAD fica guardado em `refs/escritorio/antes-de-reescrever`
//! (o "Desfazer": `git reset --hard` para ele, só com a árvore limpa). Conflito deixa o rebase parado, como no
//! terminal: o painel do git mostra e oferece continuar ou abortar.

use super::git_acoes::{self as ga, Falha, TipoFalha};
use std::path::{Path, PathBuf};

/// Onde o HEAD de antes de reescrever fica guardado.
pub const REF_SEGURANCA: &str = "refs/escritorio/antes-de-reescrever";
/// Onde fica (dentro da pasta do git) o nome da branch reescrita por último.
const ARQUIVO_BRANCH: &str = "escritorio-reescrita-branch";
/// Quantos commits a partir do HEAD podem ser reescritos.
pub const MAX_LIVRES: usize = 500;

fn rodar(cwd: &Path, args: &[&str]) -> Result<String, Falha> {
    ga::rodar_ambiente(cwd, args, None, false, &[])
}

fn falha(texto: impl Into<String>) -> Falha {
    Falha { tipo: TipoFalha::Outro, saida: texto.into() }
}

fn caminho_git(cwd: &Path, nome: &str) -> Result<PathBuf, Falha> {
    let p = rodar(cwd, &["rev-parse", "--git-path", nome])?;
    Ok(cwd.join(p.trim()))
}

// ---------------------------------------------------------------- o que pode ser reescrito

/// Por que a lista dos commits que se reescrevem parou ali (os de baixo ficam travados).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parada {
    /// O commit de baixo já está numa branch do remoto (reescrever exigiria um push forçado).
    Enviado,
    /// Há um merge: o rebase o desfaria.
    Merge,
    /// Passou de `MAX_LIVRES`.
    Limite,
    /// Chegou ao primeiro commit do repositório.
    Raiz,
}

/// Os commits da branch atual que podem ser reescritos: do HEAD para baixo (pelo primeiro pai), até o primeiro que já foi
/// enviado ou que é um merge. Cada um com os pais.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Livres {
    pub commits: Vec<(String, Vec<String>)>,
    pub parada: Option<Parada>,
    /// O HEAD está numa branch (destacado não se reescreve daqui).
    pub branch: Option<String>,
}

impl Livres {
    pub fn contem(&self, sha: &str) -> bool {
        self.commits.iter().any(|(s, _)| s == sha)
    }

    fn indice(&self, sha: &str) -> Option<usize> {
        self.commits.iter().position(|(s, _)| s == sha)
    }
}

/// Lê o `git rev-list --first-parent --parents HEAD --not --remotes` (do HEAD para baixo) e para no primeiro merge ou
/// onde a corrente se quebra (o commit seguinte já está no remoto). `chegou_ao_limite`: a lista veio cortada.
pub fn ler_livres(out: &str, chegou_ao_limite: bool) -> Livres {
    let mut l = Livres::default();
    let mut esperado: Option<String> = None;
    for linha in out.lines().map(str::trim).filter(|x| !x.is_empty()) {
        let mut p = linha.split_whitespace();
        let Some(sha) = p.next() else { break };
        let pais: Vec<String> = p.map(String::from).collect();
        if esperado.as_deref().is_some_and(|e| e != sha) {
            l.parada = Some(Parada::Enviado);
            return l;
        }
        if pais.len() > 1 {
            l.parada = Some(Parada::Merge);
            return l;
        }
        esperado = pais.first().cloned();
        l.commits.push((sha.to_string(), pais));
        if esperado.is_none() {
            l.parada = Some(Parada::Raiz);
            return l;
        }
    }
    l.parada = Some(if chegou_ao_limite { Parada::Limite } else { Parada::Enviado });
    l
}

pub fn livres(cwd: &Path) -> Livres {
    let branch = rodar(cwd, &["branch", "--show-current"]).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let n = format!("--max-count={MAX_LIVRES}");
    let out = match rodar(cwd, &["rev-list", "--first-parent", "--parents", &n, "HEAD", "--not", "--remotes"]) {
        Ok(o) => o,
        Err(_) => return Livres { branch, ..Default::default() },
    };
    let mut l = ler_livres(&out, out.lines().count() >= MAX_LIVRES);
    l.branch = branch;
    l
}

// ---------------------------------------------------------------- o plano do rebase

/// Juntar com o commit de baixo: guardando as duas mensagens (squash) ou só a do de baixo (fixup).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Juntar {
    Squash,
    Fixup,
}

/// Uma reescrita pedida.
#[derive(Clone, Debug, PartialEq)]
pub enum Reescrita {
    /// O commit entra no de baixo (o mais antigo, logo antes dele).
    Juntar { sha: String, como: Juntar },
    /// A mensagem nova do commit.
    Mensagem { sha: String, mensagem: String },
    Apagar { sha: String },
    /// O commit `sha` vai para o lugar de `alvo` (arrastado até ele no grafo, onde os mais novos ficam em cima: descendo,
    /// fica logo abaixo dele; subindo, logo acima).
    Mover { sha: String, alvo: String },
}

impl Reescrita {
    pub fn sha(&self) -> &str {
        match self {
            Reescrita::Juntar { sha, .. } | Reescrita::Mensagem { sha, .. } | Reescrita::Apagar { sha } | Reescrita::Mover { sha, .. } => sha,
        }
    }
}

/// O rebase a fazer: a base (`None`: `--root`, desde o primeiro commit) e os passos, do mais antigo ao mais novo.
#[derive(Clone, Debug, PartialEq)]
pub struct Plano {
    pub base: Option<String>,
    pub passos: Vec<(&'static str, String)>,
}

impl Plano {
    /// O texto da lista do `git rebase -i`.
    pub fn lista(&self) -> String {
        self.passos.iter().map(|(a, s)| format!("{a} {s}\n")).collect()
    }
}

/// Monta o plano da reescrita sobre os commits livres (do HEAD para baixo). `Err`: o motivo de não dar.
pub fn planejar(l: &Livres, r: &Reescrita) -> Result<Plano, String> {
    let i = l.indice(r.sha()).ok_or_else(|| tr!("Este commit não pode ser reescrito daqui.").to_string())?;
    // o mais antigo que muda (o índice maior: a lista vem do HEAD para baixo)
    let mais_antigo = match r {
        Reescrita::Juntar { .. } => {
            if i + 1 >= l.commits.len() {
                return Err(tr!("O commit de baixo não pode ser reescrito (já foi enviado, é um merge ou não existe).").into());
            }
            i + 1
        }
        Reescrita::Mover { alvo, .. } => {
            let j = l.indice(alvo).ok_or_else(|| tr!("Este commit não pode ser reescrito daqui.").to_string())?;
            if j == i {
                return Err(tr!("O commit já está nesse lugar.").into());
            }
            i.max(j)
        }
        _ => i,
    };
    let base = l.commits[mais_antigo].1.first().cloned();
    // do HEAD (0) até o mais antigo, na ordem do grafo (os mais novos primeiro)
    let mut ordem: Vec<String> = l.commits[..=mais_antigo].iter().map(|(s, _)| s.clone()).collect();
    if let Reescrita::Mover { sha, alvo } = r {
        let de = ordem.iter().position(|s| s == sha).unwrap_or(0);
        let para = ordem.iter().position(|s| s == alvo).unwrap_or(0);
        let x = ordem.remove(de);
        ordem.insert(para, x);
    }
    ordem.reverse();
    let passos = ordem
        .into_iter()
        .map(|s| {
            let acao = match r {
                Reescrita::Juntar { sha, como } if *sha == s => match como {
                    Juntar::Squash => "squash",
                    Juntar::Fixup => "fixup",
                },
                Reescrita::Mensagem { sha, .. } if *sha == s => "reword",
                Reescrita::Apagar { sha } if *sha == s => "drop",
                _ => "pick",
            };
            (acao, s)
        })
        .collect();
    Ok(Plano { base, passos })
}

/// A árvore está limpa (sem mudança nos arquivos que o git acompanha; os arquivos novos não atrapalham)?
pub fn arvore_limpa(cwd: &Path) -> Result<bool, Falha> {
    Ok(rodar(cwd, &["status", "--porcelain", "--untracked-files=no"])?.trim().is_empty())
}

/// Há um merge, rebase, cherry-pick ou revert parado?
fn operacao_parada(cwd: &Path) -> bool {
    ga::info(cwd, None).operacao.is_some()
}

/// Faz a reescrita: confere a árvore limpa, guarda o HEAD em `REF_SEGURANCA` e roda o rebase com a lista do app.
/// Devolve o SHA de antes (para o "Desfazer").
pub fn reescrever(cwd: &Path, r: &Reescrita) -> Result<String, Falha> {
    if operacao_parada(cwd) {
        return Err(falha(tr!("Há uma operação do git parada no meio: conclua ou aborte no painel do git antes.")));
    }
    if !arvore_limpa(cwd)? {
        return Err(Falha { tipo: TipoFalha::AlteracoesImpedem, saida: tr!("Faça commit ou guarde as alterações (stash) antes de reescrever o histórico.").into() });
    }
    let l = livres(cwd);
    if l.branch.is_none() {
        return Err(falha(tr!("O HEAD está destacado: troque para uma branch antes de reescrever.")));
    }
    let plano = planejar(&l, r).map_err(falha)?;
    let antes = rodar(cwd, &["rev-parse", "--verify", "HEAD"])?.trim().to_string();
    rodar(cwd, &["update-ref", "-m", "escritorio: antes de reescrever", REF_SEGURANCA, &antes])?;
    // a branch reescrita: o "Desfazer" só volta nela (noutra, levaria a branch errada para o commit guardado)
    if let (Some(b), Ok(arq)) = (&l.branch, caminho_git(cwd, ARQUIVO_BRANCH)) {
        let _ = std::fs::write(arq, b);
    }
    let lista = caminho_git(cwd, "escritorio-rebase-lista")?;
    let mensagem = caminho_git(cwd, "escritorio-rebase-mensagem")?;
    std::fs::write(&lista, plano.lista()).map_err(|e| falha(e.to_string()))?;
    let (lista_s, mensagem_s) = (lista.to_string_lossy().to_string(), mensagem.to_string_lossy().to_string());
    let mut ambiente: Vec<(&str, &str)> = vec![("ESCRITORIO_LISTA", &lista_s), ("GIT_SEQUENCE_EDITOR", "cp \"$ESCRITORIO_LISTA\"")];
    if let Reescrita::Mensagem { mensagem: m, .. } = r {
        let m = m.trim();
        if m.is_empty() {
            let _ = std::fs::remove_file(&lista);
            return Err(falha(tr!("A mensagem não pode ficar vazia.")));
        }
        std::fs::write(&mensagem, format!("{m}\n")).map_err(|e| falha(e.to_string()))?;
        ambiente.push(("ESCRITORIO_MENSAGEM", &mensagem_s));
        ambiente.push(("GIT_EDITOR", "cp \"$ESCRITORIO_MENSAGEM\""));
    }
    let mut args = vec!["rebase", "-i", "--no-autosquash"];
    match &plano.base {
        Some(b) => args.push(b),
        None => args.push("--root"),
    }
    let r = ga::rodar_ambiente(cwd, &args, None, false, &ambiente);
    let _ = std::fs::remove_file(&lista);
    let _ = std::fs::remove_file(&mensagem);
    r.map(|_| antes)
}

/// A branch da última reescrita (`None`: não se sabe, a de uma versão anterior).
pub fn branch_da_reescrita(cwd: &Path) -> Option<String> {
    let arq = caminho_git(cwd, ARQUIVO_BRANCH).ok()?;
    std::fs::read_to_string(arq).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// O SHA guardado antes da última reescrita, se ainda houver.
pub fn ref_de_seguranca(cwd: &Path) -> Option<String> {
    rodar(cwd, &["rev-parse", "--verify", "--quiet", REF_SEGURANCA]).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// "Desfazer" a reescrita: a branch volta ao HEAD guardado (`git reset --hard`), só com a árvore limpa e sem nada parado.
pub fn desfazer(cwd: &Path) -> Result<(), Falha> {
    let Some(sha) = ref_de_seguranca(cwd) else { return Err(falha(tr!("Não há reescrita para desfazer."))) };
    if operacao_parada(cwd) {
        return Err(falha(tr!("Há uma operação do git parada no meio: conclua ou aborte no painel do git antes.")));
    }
    if let Some(b) = branch_da_reescrita(cwd) {
        let atual = rodar(cwd, &["branch", "--show-current"]).map(|s| s.trim().to_string()).unwrap_or_default();
        if atual != b {
            return Err(falha(trf!("A reescrita foi na branch {b}: troque para ela para desfazer.", b)));
        }
    }
    if !arvore_limpa(cwd)? {
        return Err(Falha { tipo: TipoFalha::AlteracoesImpedem, saida: tr!("Faça commit ou guarde as alterações (stash) antes de desfazer.").into() });
    }
    rodar(cwd, &["reset", "--hard", &sha])?;
    rodar(cwd, &["update-ref", "-d", REF_SEGURANCA])?;
    if let Ok(arq) = caminho_git(cwd, ARQUIVO_BRANCH) {
        let _ = std::fs::remove_file(arq);
    }
    Ok(())
}

// ---------------------------------------------------------------- juntar branches e cherry-pick

/// `git merge` da branch na atual: com `ff`, avança sem commit quando dá; sem, sempre com o commit do merge (`--no-ff`).
pub fn merge(cwd: &Path, branch: &str, ff: bool) -> Result<(), Falha> {
    rodar(cwd, &["merge", "--no-edit", if ff { "--ff" } else { "--no-ff" }, "--end-of-options", branch]).map(|_| ())
}

/// A mensagem sugerida para o squash: o resumo e a lista dos commits que entram.
pub fn mensagem_do_squash(cwd: &Path, branch: &str) -> (String, String) {
    let lista = rodar(cwd, &["log", "--no-color", "--format=- %s", "--max-count=200", "--end-of-options", &format!("HEAD..{branch}")]).unwrap_or_default();
    (trf!("Squash da branch {branch}", branch), lista.trim().to_string())
}

/// `git merge --squash`: as mudanças da branch ficam no índice, para um commit só (a mensagem vai para a caixa de
/// commit do painel). Devolve a mensagem sugerida.
pub fn merge_squash(cwd: &Path, branch: &str) -> Result<(String, String), Falha> {
    let msg = mensagem_do_squash(cwd, branch);
    rodar(cwd, &["merge", "--squash", "--end-of-options", branch])?;
    Ok(msg)
}

/// Rebase da branch atual sobre outra.
pub fn rebase_sobre(cwd: &Path, branch: &str) -> Result<(), Falha> {
    rodar(cwd, &["rebase", "--end-of-options", branch]).map(|_| ())
}

/// Aplica o commit na branch atual.
pub fn cherry_pick(cwd: &Path, sha: &str) -> Result<(), Falha> {
    if !super::git_grafo::parece_sha(sha) {
        return Err(falha(sha));
    }
    rodar(cwd, &["cherry-pick", sha]).map(|_| ())
}

/// Troca para `branch` (guardando antes as alterações num stash, com `guardar`) e aplica o commit lá.
pub fn cherry_pick_em(cwd: &Path, branch: &str, sha: &str, guardar: bool) -> Result<(), Falha> {
    if guardar {
        ga::guardar(cwd, &format!("escritorio: antes do cherry-pick em {branch}"))?;
    }
    rodar(cwd, &["switch", "--end-of-options", branch])?;
    cherry_pick(cwd, sha)
}

#[cfg(test)]
mod testes;
