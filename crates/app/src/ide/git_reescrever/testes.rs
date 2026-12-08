//! Reescrever sem ninguém editando (juntar com squash e fixup, a mensagem nova, apagar, reordenar, desfazer, os travados
//! e o conflito), o merge com e sem fast-forward, o squash e merge, o rebase sobre outra branch e o cherry-pick (na
//! atual e em outra, guardando as alterações), com repositórios de verdade em `target/teste/git-aba`.

use super::*;
use crate::ide::git_grafo::testes::{commit, g, repo};

/// Os assuntos do HEAD para baixo.
fn assuntos(d: &Path) -> Vec<String> {
    g(d, &["log", "--format=%s"]).lines().map(String::from).collect()
}

/// Quatro commits na main: Um, Dois, Três, Quatro (o HEAD).
fn quatro(nome: &str) -> (std::path::PathBuf, Vec<String>) {
    let d = repo(nome);
    let v = vec![commit(&d, "a.txt", "1\n", "Um"), commit(&d, "b.txt", "2\n", "Dois"), commit(&d, "c.txt", "3\n", "Três"), commit(&d, "d.txt", "4\n", "Quatro")];
    (d, v)
}

#[test]
fn le_os_livres_e_para_no_merge_e_no_enviado() {
    let out = "c4 c3\nc3 c2\nc2 m1\n";
    let l = ler_livres(out, false);
    assert_eq!(l.commits.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(), vec!["c4", "c3", "c2"]);
    // a lista acabou sem chegar à raiz: o seguinte está no remoto
    assert_eq!(l.parada, Some(Parada::Enviado));
    // um merge no caminho para ali (fica de fora)
    let l = ler_livres("c4 c3\nc3 m1 x\nm1 c0\n", false);
    assert_eq!((l.commits.len(), l.parada), (1, Some(Parada::Merge)));
    // a raiz
    let l = ler_livres("c2 c1\nc1\n", false);
    assert_eq!((l.commits.len(), l.parada), (2, Some(Parada::Raiz)));
    assert_eq!(ler_livres("c2 c1\n", true).parada, Some(Parada::Limite));
}

#[test]
fn o_plano_de_cada_reescrita() {
    let l = Livres { commits: vec![(s("d"), vec![s("c")]), (s("c"), vec![s("b")]), (s("b"), vec![s("a")]), (s("a"), vec![])], parada: Some(Parada::Raiz), branch: Some(s("main")) };
    let p = planejar(&l, &Reescrita::Juntar { sha: s("c"), como: Juntar::Squash }).unwrap();
    assert_eq!(p.base.as_deref(), Some("a"));
    assert_eq!(p.lista(), "pick b\nsquash c\npick d\n");
    let p = planejar(&l, &Reescrita::Juntar { sha: s("b"), como: Juntar::Fixup }).unwrap();
    // o de baixo é o primeiro commit: desde a raiz
    assert_eq!((p.base.clone(), p.lista()), (None, "pick a\nfixup b\npick c\npick d\n".to_string()));
    assert!(planejar(&l, &Reescrita::Juntar { sha: s("a"), como: Juntar::Squash }).is_err());
    assert_eq!(planejar(&l, &Reescrita::Apagar { sha: s("d") }).unwrap().lista(), "drop d\n");
    assert_eq!(planejar(&l, &Reescrita::Mensagem { sha: s("c"), mensagem: s("x") }).unwrap().lista(), "reword c\npick d\n");
    // reordenar: o d (em cima) arrastado até o b desce para logo abaixo dele
    let p = planejar(&l, &Reescrita::Mover { sha: s("d"), alvo: s("b") }).unwrap();
    assert_eq!((p.base.as_deref(), p.lista()), (Some("a"), "pick d\npick b\npick c\n".to_string()));
    // o b arrastado até o d sobe para o topo
    assert_eq!(planejar(&l, &Reescrita::Mover { sha: s("b"), alvo: s("d") }).unwrap().lista(), "pick c\npick d\npick b\n");
    assert!(planejar(&l, &Reescrita::Mover { sha: s("b"), alvo: s("b") }).is_err());
    assert!(planejar(&l, &Reescrita::Apagar { sha: s("fora") }).is_err());
}

fn s(x: &str) -> String {
    x.to_string()
}

#[test]
fn squash_fixup_mensagem_apagar_e_reordenar_sem_editor() {
    let (d, v) = quatro("reescrever");
    // juntar o Três com o Dois (squash): as duas mensagens
    let antes = reescrever(&d, &Reescrita::Juntar { sha: v[2].clone(), como: Juntar::Squash }).unwrap();
    assert_eq!(antes, v[3]);
    assert_eq!(assuntos(&d), vec!["Quatro", "Dois", "Um"]);
    assert_eq!(g(&d, &["log", "-1", "--skip=1", "--format=%B"]), "Dois\n\nTrês");
    assert_eq!(ref_de_seguranca(&d).as_deref(), Some(v[3].as_str()));
    // fixup: só a mensagem do de baixo
    let topo = g(&d, &["rev-parse", "HEAD"]);
    reescrever(&d, &Reescrita::Juntar { sha: topo, como: Juntar::Fixup }).unwrap();
    assert_eq!(assuntos(&d), vec!["Dois", "Um"]);
    assert!(d.join("d.txt").exists(), "as mudanças do commit juntado ficam");
    // a mensagem nova (com descrição e caracteres que um shell interpretaria)
    let topo = g(&d, &["rev-parse", "HEAD"]);
    reescrever(&d, &Reescrita::Mensagem { sha: topo.clone(), mensagem: s("Dois e mais \"$HOME\" `x` ; rm -rf\n\nCom corpo") }).unwrap();
    assert_eq!(g(&d, &["log", "-1", "--format=%B"]), "Dois e mais \"$HOME\" `x` ; rm -rf\n\nCom corpo");
    // mensagem vazia não vale
    let topo = g(&d, &["rev-parse", "HEAD"]);
    assert!(reescrever(&d, &Reescrita::Mensagem { sha: topo, mensagem: s("  ") }).is_err());
    // reordenar e apagar
    commit(&d, "e.txt", "5\n", "Cinco");
    let l = livres(&d);
    assert_eq!(l.commits.len(), 3);
    let (cinco, dois) = (l.commits[0].0.clone(), l.commits[1].0.clone());
    reescrever(&d, &Reescrita::Mover { sha: cinco, alvo: dois }).unwrap();
    assert_eq!(assuntos(&d), vec!["Dois e mais \"$HOME\" `x` ; rm -rf", "Cinco", "Um"]);
    let cinco = g(&d, &["rev-parse", "HEAD~1"]);
    reescrever(&d, &Reescrita::Apagar { sha: cinco }).unwrap();
    assert_eq!(assuntos(&d).len(), 2);
    assert!(!d.join("e.txt").exists());
    // a lista temporária não fica na pasta do git
    assert!(!d.join(".git").join("escritorio-rebase-lista").exists());
    assert!(!d.join(".git").join("escritorio-rebase-mensagem").exists());
}

#[test]
fn desfazer_volta_ao_de_antes_so_com_a_arvore_limpa() {
    let (d, v) = quatro("desfazer");
    reescrever(&d, &Reescrita::Apagar { sha: v[1].clone() }).unwrap();
    assert_eq!(assuntos(&d), vec!["Quatro", "Três", "Um"]);
    // com mudança na árvore: não desfaz
    std::fs::write(d.join("a.txt"), "mexido\n").unwrap();
    let e = desfazer(&d).unwrap_err();
    assert_eq!(e.tipo, TipoFalha::AlteracoesImpedem);
    g(&d, &["checkout", "--", "a.txt"]);
    // em outra branch: não leva a outra para o commit guardado
    assert_eq!(branch_da_reescrita(&d).as_deref(), Some("main"));
    g(&d, &["switch", "-q", "-c", "outra"]);
    assert!(desfazer(&d).unwrap_err().saida.contains("main"));
    g(&d, &["switch", "-q", "main"]);
    desfazer(&d).unwrap();
    assert_eq!(branch_da_reescrita(&d), None);
    assert_eq!(g(&d, &["rev-parse", "HEAD"]), v[3]);
    assert_eq!(ref_de_seguranca(&d), None);
    assert!(desfazer(&d).is_err());
    // reescrever também pede a árvore limpa
    std::fs::write(d.join("a.txt"), "mexido\n").unwrap();
    assert_eq!(reescrever(&d, &Reescrita::Apagar { sha: v[3].clone() }).unwrap_err().tipo, TipoFalha::AlteracoesImpedem);
}

#[test]
fn os_enviados_e_os_de_antes_do_merge_ficam_travados() {
    let (d, v) = quatro("travados");
    let remoto = d.with_file_name(format!("{}-remoto.git", d.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&remoto);
    std::fs::create_dir_all(&remoto).unwrap();
    g(&remoto, &["init", "-q", "--bare", "-b", "main"]);
    g(&d, &["remote", "add", "origin", &remoto.to_string_lossy()]);
    // o Dois foi enviado: só o Três e o Quatro se reescrevem
    g(&d, &["push", "-q", "origin", &format!("{}:refs/heads/main", v[1])]);
    g(&d, &["fetch", "-q", "origin"]);
    let l = livres(&d);
    assert_eq!(l.commits.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>(), vec![v[3].clone(), v[2].clone()]);
    assert_eq!(l.parada, Some(Parada::Enviado));
    // juntar o Três com o Dois (enviado) não dá
    assert!(reescrever(&d, &Reescrita::Juntar { sha: v[2].clone(), como: Juntar::Squash }).is_err());
    assert_eq!(g(&d, &["rev-parse", "HEAD"]), v[3]);
    // um merge para a lista
    g(&d, &["switch", "-q", "-c", "lado"]);
    commit(&d, "x.txt", "x\n", "Lado");
    g(&d, &["switch", "-q", "main"]);
    g(&d, &["merge", "-q", "--no-ff", "--no-edit", "lado"]);
    let topo = commit(&d, "y.txt", "y\n", "Depois do merge");
    let l = livres(&d);
    assert_eq!(l.commits.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>(), vec![topo]);
    assert_eq!(l.parada, Some(Parada::Merge));
}

#[test]
fn conflito_ao_reordenar_deixa_o_rebase_parado() {
    let d = repo("conflito-reordenar");
    commit(&d, "a.txt", "base\n", "Base");
    let a = commit(&d, "a.txt", "um\n", "A");
    let b = commit(&d, "a.txt", "dois\n", "B");
    let r = reescrever(&d, &Reescrita::Mover { sha: b, alvo: a.clone() });
    assert_eq!(r.unwrap_err().tipo, TipoFalha::Conflito);
    assert_eq!(ga::info(&d, None).operacao, Some(ga::Operacao::Rebase));
    // abortar volta ao de antes; a referência de segurança continua
    ga::abortar(&d, ga::Operacao::Rebase).unwrap();
    assert_eq!(assuntos(&d), vec!["B", "A", "Base"]);
    assert!(ref_de_seguranca(&d).is_some());
}

#[test]
fn merge_squash_rebase_e_cherry_pick() {
    let d = repo("juntar");
    commit(&d, "a.txt", "1\n", "Base");
    g(&d, &["switch", "-q", "-c", "recurso"]);
    commit(&d, "b.txt", "b\n", "Recurso 1");
    let r2 = commit(&d, "c.txt", "c\n", "Recurso 2");
    g(&d, &["switch", "-q", "main"]);
    // fast-forward: sem commit de merge
    merge(&d, "recurso", true).unwrap();
    assert_eq!(g(&d, &["rev-parse", "HEAD"]), r2);
    g(&d, &["reset", "-q", "--hard", "HEAD~2"]);
    // --no-ff: sempre com o commit do merge
    merge(&d, "recurso", false).unwrap();
    assert_eq!(g(&d, &["rev-list", "--parents", "-1", "HEAD"]).split(' ').count(), 3);
    g(&d, &["reset", "-q", "--hard", "HEAD~1"]);
    // squash: as mudanças no índice e a mensagem sugerida
    let (resumo, descricao) = merge_squash(&d, "recurso").unwrap();
    assert!(resumo.contains("recurso"));
    assert_eq!(descricao, "- Recurso 2\n- Recurso 1");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "b.txt\nc.txt");
    assert_eq!(assuntos(&d), vec!["Base"]);
    g(&d, &["reset", "-q", "--hard"]);
    // rebase da recurso sobre a main (que andou)
    let m2 = commit(&d, "a.txt", "2\n", "Main 2");
    g(&d, &["switch", "-q", "recurso"]);
    rebase_sobre(&d, "main").unwrap();
    assert_eq!(assuntos(&d), vec!["Recurso 2", "Recurso 1", "Main 2", "Base"]);
    // cherry-pick na atual
    g(&d, &["switch", "-q", "main"]);
    let r2 = g(&d, &["rev-parse", "recurso"]);
    cherry_pick(&d, &r2).unwrap();
    assert_eq!(assuntos(&d), vec!["Recurso 2", "Main 2", "Base"]);
    // em outra branch, guardando as alterações daqui antes
    g(&d, &["branch", "-q", "outra", &m2]);
    std::fs::write(d.join("a.txt"), "sem commit\n").unwrap();
    let r1 = g(&d, &["rev-parse", "recurso~1"]);
    cherry_pick_em(&d, "outra", &r1, true).unwrap();
    assert_eq!(g(&d, &["branch", "--show-current"]), "outra");
    assert_eq!(assuntos(&d), vec!["Recurso 1", "Main 2", "Base"]);
    assert_eq!(g(&d, &["stash", "list", "--format=%s"]), "On main: escritorio: antes do cherry-pick em outra");
    // cherry-pick que conflita fica parado
    g(&d, &["switch", "-q", "main"]);
    commit(&d, "b.txt", "outro b\n", "B diferente");
    let e = cherry_pick(&d, &r1).unwrap_err();
    assert_eq!(e.tipo, TipoFalha::Conflito);
    assert_eq!(ga::info(&d, None).operacao, Some(ga::Operacao::CherryPick));
    assert!(cherry_pick(&d, "--não-é-sha").is_err());
}
