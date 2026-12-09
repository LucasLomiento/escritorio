//! O git do dia a dia que faltava no painel (como no GitHub Desktop): trocar de branch levando as alterações ou
//! deixando-as na branch de antes (num stash marcado), push forçado com `--force-with-lease`, apagar a branch do remoto,
//! os remotos (`git remote …`; o app nunca escreve o config à mão) e as tags (criar, enviar, apagar, listar).
//!
//! Tudo pelo `ga::rodar` (argumentos numa lista, sem prompt, com tempo máximo, encerrado pelo PID). O que fala com o
//! remoto (push forçado, apagar a branch ou a tag de lá, enviar a tag) só roda pelo clique do usuário. Tudo bloqueia:
//! rodar fora da thread da interface.

use super::git_acoes::{self as ga, BranchRef, Falha, Info, Stash, TipoFalha};
use std::path::Path;

fn falha(saida: impl Into<String>) -> Falha {
    Falha { tipo: TipoFalha::Outro, saida: saida.into() }
}

// ---------------------------------------------------------------- trocar de branch com alterações

/// O começo da mensagem do stash das alterações deixadas numa branch (o app compara: fica fora da tradução).
pub const MARCA_DEIXADAS: &str = "escritorio: deixadas em ";

/// O topo da pilha de stashes (para saber se o `stash push` guardou algo: sem alteração ele não cria nada).
fn topo_do_stash(cwd: &Path) -> Option<String> {
    ga::linha(cwd, &["rev-parse", "-q", "--verify", "refs/stash"])
}

/// Guarda as alterações num stash com esta mensagem; `true` se guardou alguma coisa.
fn guardar_marcado(cwd: &Path, mensagem: &str) -> Result<bool, Falha> {
    let antes = topo_do_stash(cwd);
    ga::guardar(cwd, mensagem)?;
    let depois = topo_do_stash(cwd);
    Ok(depois.is_some() && depois != antes)
}

/// Aplica o stash e o tira da lista, tentando primeiro manter o que estava no índice.
fn devolver(cwd: &Path, nome: &str) -> Result<(), Falha> {
    if ga::rodar(cwd, &["stash", "pop", "--index", nome]).is_ok() {
        return Ok(());
    }
    ga::rodar(cwd, &["stash", "pop", nome]).map(|_| ())
}

/// "Levar as alterações para <branch>": stash, troca, stash pop. Se a troca falha, as alterações voltam para onde
/// estavam. `Ok(Some(saida))`: trocou, mas devolver as alterações deu conflito (o stash continua na lista).
pub fn levar_alteracoes(cwd: &Path, b: &BranchRef, locais: &[String]) -> Result<Option<String>, Falha> {
    let guardou = guardar_marcado(cwd, &format!("escritorio: levando para {}", b.nome))?;
    if let Err(e) = ga::trocar_branch(cwd, b, locais) {
        if guardou {
            let _ = devolver(cwd, "stash@{0}");
        }
        return Err(e);
    }
    if !guardou {
        return Ok(None);
    }
    match devolver(cwd, "stash@{0}") {
        Ok(()) => Ok(None),
        Err(e) => Ok(Some(e.saida)),
    }
}

/// "Deixar em <branch atual>": as alterações vão para um stash marcado com a branch, e a troca acontece. Se a troca
/// falha, elas voltam.
pub fn deixar_alteracoes(cwd: &Path, atual: &str, b: &BranchRef, locais: &[String]) -> Result<(), Falha> {
    let guardou = guardar_marcado(cwd, &format!("{MARCA_DEIXADAS}{atual}"))?;
    if let Err(e) = ga::trocar_branch(cwd, b, locais) {
        if guardou {
            let _ = devolver(cwd, "stash@{0}");
        }
        return Err(e);
    }
    Ok(())
}

/// O stash das alterações deixadas nesta branch (o mais recente), se houver. A mensagem na lista é
/// `On <branch>: escritorio: deixadas em <branch>`.
pub fn stash_deixado<'a>(stashes: &'a [Stash], branch: &str) -> Option<&'a Stash> {
    let marca = format!("{MARCA_DEIXADAS}{branch}");
    stashes.iter().find(|s| s.mensagem.split_once(": ").is_some_and(|(_, m)| m == marca))
}

/// "Restaurar as alterações deixadas aqui": aplica o stash e o tira da lista.
pub fn restaurar_deixadas(cwd: &Path, nome: &str) -> Result<(), Falha> {
    devolver(cwd, nome)
}

// ---------------------------------------------------------------- push forçado, apagar a branch do remoto

/// A branch é a padrão do repositório? `main`, `master` ou a que o `<remoto>/HEAD` aponta.
pub fn eh_branch_padrao(cwd: &Path, remoto: Option<&str>, branch: &str) -> bool {
    if branch == "main" || branch == "master" {
        return true;
    }
    remoto.and_then(|r| ga::linha(cwd, &["symbolic-ref", "-q", "--short", &format!("refs/remotes/{r}/HEAD")]).map(|h| h == format!("{r}/{branch}"))).unwrap_or(false)
}

/// O nome da branch no remoto (de `refs/heads/x`).
pub fn nome_no_remoto(merge: &str) -> &str {
    merge.strip_prefix("refs/heads/").unwrap_or(merge)
}

/// Push forçado para a branch do remoto que ela acompanha, com `--force-with-lease`: só sobrescreve se o remoto ainda
/// está onde a última busca o viu (commits novos de outra pessoa não se perdem sem você ver).
pub fn push_forcado(cwd: &Path, info: &Info) -> Result<(), Falha> {
    match &info.remoto_da_branch {
        Some((r, m)) if r != "." => ga::rodar_com(cwd, &["push", "--force-with-lease", r, &format!("HEAD:{m}")], None, true).map(|_| ()),
        _ => Err(falha(tr!("a branch não acompanha nenhuma branch do remoto"))),
    }
}

/// Separa `origin/feat` em remoto e branch, pelos remotos que existem (o mais longo que bate primeiro).
pub fn separar_remota(nome: &str, remotos: &[String]) -> Option<(String, String)> {
    let mut rs: Vec<&String> = remotos.iter().collect();
    rs.sort_by_key(|r| std::cmp::Reverse(r.len()));
    rs.into_iter().find_map(|r| nome.strip_prefix(r.as_str()).and_then(|x| x.strip_prefix('/')).filter(|b| !b.is_empty()).map(|b| (r.clone(), b.to_string())))
}

/// Apaga a branch do remoto: `git push <remoto> --delete refs/heads/<branch>`.
pub fn apagar_branch_remota(cwd: &Path, remoto: &str, branch: &str) -> Result<(), Falha> {
    ga::rodar_com(cwd, &["push", remoto, "--delete", &format!("refs/heads/{branch}")], None, true).map(|_| ())
}

// ---------------------------------------------------------------- remotos

#[derive(Clone, Debug, PartialEq)]
pub struct Remoto {
    pub nome: String,
    /// O endereço de busca.
    pub url: String,
    /// O de envio, quando é outro.
    pub push: Option<String>,
}

/// Lê a saída de `git remote -v` (`origin\t<url> (fetch)`).
pub fn ler_remotos(out: &str) -> Vec<Remoto> {
    let mut v: Vec<Remoto> = Vec::new();
    for l in out.lines() {
        let Some((nome, resto)) = l.split_once('\t') else { continue };
        let (url, push) = if let Some(u) = resto.strip_suffix(" (fetch)") {
            (u, false)
        } else if let Some(u) = resto.strip_suffix(" (push)") {
            (u, true)
        } else {
            (resto, false)
        };
        match v.iter_mut().find(|r| r.nome == nome) {
            Some(r) if push => {
                if r.url != url {
                    r.push = Some(url.to_string());
                }
            }
            Some(_) => {}
            None => v.push(Remoto { nome: nome.to_string(), url: url.to_string(), push: None }),
        }
    }
    v
}

pub fn remotos(cwd: &Path) -> Vec<Remoto> {
    ler_remotos(&ga::rodar(cwd, &["remote", "-v"]).unwrap_or_default())
}

/// O nome vale para um remoto? (como o git confere: `refs/remotes/<nome>/x` tem que ser um ref válido)
pub fn nome_de_remoto_valido(cwd: &Path, nome: &str) -> bool {
    !nome.is_empty() && !nome.starts_with('-') && !nome.chars().any(char::is_whitespace) && ga::rodar(cwd, &["check-ref-format", &format!("refs/remotes/{nome}/x")]).is_ok()
}

/// O endereço vale? (não vazio, sem quebra de linha e sem começar com `-`, que o git leria como opção)
pub fn url_valida(url: &str) -> bool {
    let u = url.trim();
    !u.is_empty() && !u.starts_with('-') && !u.contains(['\n', '\r', '\0'])
}

fn conferir_remoto(cwd: &Path, nome: &str, url: Option<&str>) -> Result<(), Falha> {
    if !nome_de_remoto_valido(cwd, nome) {
        return Err(falha(trf!("“{nome}” não vale como nome de remoto.", nome)));
    }
    if let Some(u) = url
        && !url_valida(u)
    {
        return Err(falha(trf!("“{url}” não vale como endereço.", url = u)));
    }
    Ok(())
}

pub fn adicionar_remoto(cwd: &Path, nome: &str, url: &str) -> Result<(), Falha> {
    conferir_remoto(cwd, nome, Some(url))?;
    ga::rodar(cwd, &["remote", "add", nome, url.trim()]).map(|_| ())
}

pub fn renomear_remoto(cwd: &Path, de: &str, para: &str) -> Result<(), Falha> {
    conferir_remoto(cwd, para, None)?;
    ga::rodar(cwd, &["remote", "rename", de, para]).map(|_| ())
}

pub fn mudar_url_remoto(cwd: &Path, nome: &str, url: &str) -> Result<(), Falha> {
    conferir_remoto(cwd, nome, Some(url))?;
    ga::rodar(cwd, &["remote", "set-url", nome, url.trim()]).map(|_| ())
}

pub fn remover_remoto(cwd: &Path, nome: &str) -> Result<(), Falha> {
    ga::rodar(cwd, &["remote", "remove", nome]).map(|_| ())
}

// ---------------------------------------------------------------- tags

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub nome: String,
    /// O commit para onde ela aponta.
    pub alvo: String,
    /// Anotada (com mensagem e autor) ou leve.
    pub anotada: bool,
    pub em: i64,
    pub assunto: String,
}

/// Lê a saída do `for-each-ref` das tags (seis campos separados por NUL em cada uma).
pub fn ler_tags(out: &str) -> Vec<Tag> {
    let c: Vec<&str> = out.split('\0').collect();
    let mut v = Vec::new();
    let mut i = 0;
    while i + 5 < c.len() {
        let nome = c[i].trim_start_matches(['\n', '\r']).to_string();
        let anotada = c[i + 1] == "tag";
        let alvo = if anotada && !c[i + 2].is_empty() { c[i + 2] } else { c[i + 3] };
        if !nome.is_empty() {
            v.push(Tag { nome, alvo: alvo.to_string(), anotada, em: c[i + 4].trim().parse::<i64>().unwrap_or(0) * 1000, assunto: if anotada { c[i + 5].to_string() } else { String::new() } });
        }
        i += 6;
    }
    v
}

/// As tags (as mais novas primeiro).
pub fn tags(cwd: &Path) -> Vec<Tag> {
    let out = ga::rodar(cwd, &["for-each-ref", "--sort=-creatordate", "--format=%(refname:short)%00%(objecttype)%00%(*objectname)%00%(objectname)%00%(creatordate:unix)%00%(contents:subject)%00", "refs/tags"]).unwrap_or_default();
    ler_tags(&out)
}

pub fn nome_de_tag_valido(cwd: &Path, nome: &str) -> bool {
    !nome.is_empty() && !nome.starts_with('-') && !nome.chars().any(char::is_whitespace) && ga::rodar(cwd, &["check-ref-format", &format!("refs/tags/{nome}")]).is_ok()
}

/// Cria a tag no commit: leve sem mensagem; anotada com ela (a mensagem vai pela entrada padrão).
pub fn criar_tag(cwd: &Path, nome: &str, sha: &str, mensagem: &str) -> Result<(), Falha> {
    if !nome_de_tag_valido(cwd, nome) {
        return Err(falha(trf!("“{nome}” não vale como nome de tag.", nome)));
    }
    if mensagem.trim().is_empty() {
        return ga::rodar(cwd, &["tag", nome, sha]).map(|_| ());
    }
    let mut msg = mensagem.trim().to_string();
    msg.push('\n');
    ga::rodar_com(cwd, &["tag", "-a", "-F", "-", nome, sha], Some(&msg), false).map(|_| ())
}

/// Envia a tag: `git push <remoto> refs/tags/<tag>`.
pub fn enviar_tag(cwd: &Path, remoto: &str, nome: &str) -> Result<(), Falha> {
    ga::rodar_com(cwd, &["push", remoto, &format!("refs/tags/{nome}")], None, true).map(|_| ())
}

pub fn apagar_tag(cwd: &Path, nome: &str) -> Result<(), Falha> {
    ga::rodar(cwd, &["tag", "-d", nome]).map(|_| ())
}

/// Apaga a tag do remoto: `git push <remoto> --delete refs/tags/<tag>`.
pub fn apagar_tag_remota(cwd: &Path, remoto: &str, nome: &str) -> Result<(), Falha> {
    ga::rodar_com(cwd, &["push", remoto, "--delete", &format!("refs/tags/{nome}")], None, true).map(|_| ())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_remotos_e_tags() {
        let r = ler_remotos("origin\tC:/a b/x.git (fetch)\norigin\tC:/a b/x.git (push)\nup\thttps://exemplo.invalid/r.git (fetch)\nup\tssh://outro.invalid/r.git (push)\n");
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].nome.as_str(), r[0].url.as_str(), r[0].push.as_deref()), ("origin", "C:/a b/x.git", None));
        assert_eq!(r[1].push.as_deref(), Some("ssh://outro.invalid/r.git"));
        let t = ler_tags("v1\x00tag\x00aaa\x00ttt\x001700000000\x00Versão 1\x00\nv0\x00commit\x00\x00bbb\x001600000000\x00assunto do commit\x00\n");
        assert_eq!(t.len(), 2);
        assert!(t[0].anotada && t[0].alvo == "aaa" && t[0].assunto == "Versão 1" && t[0].em == 1_700_000_000_000);
        assert!(!t[1].anotada && t[1].alvo == "bbb" && t[1].assunto.is_empty());
    }

    #[test]
    fn remota_e_stash_deixado() {
        let rs = vec!["origin".to_string(), "origin/x".to_string()];
        assert_eq!(separar_remota("origin/feat", &rs), Some(("origin".into(), "feat".into())));
        assert_eq!(separar_remota("origin/x/y", &rs), Some(("origin/x".into(), "y".into())));
        assert_eq!(separar_remota("outro/y", &rs), None);
        assert_eq!(nome_no_remoto("refs/heads/a/b"), "a/b");
        let s = |n: &str, m: &str| Stash { nome: n.into(), mensagem: m.into(), em: 0 };
        let lista = [s("stash@{0}", "On x-feat: escritorio: deixadas em x-feat"), s("stash@{1}", "On feat: escritorio: deixadas em feat"), s("stash@{2}", "On feat: outra coisa")];
        assert_eq!(stash_deixado(&lista, "feat").map(|s| s.nome.as_str()), Some("stash@{1}"));
        assert!(stash_deixado(&lista, "main").is_none());
        assert!(url_valida(" https://exemplo.invalid/r.git ") && !url_valida("-u") && !url_valida(""));
    }
}
