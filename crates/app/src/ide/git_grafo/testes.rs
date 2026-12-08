//! O grafo (os trilhos com merges, octopus e branches que somem; os lotes seguidos), a leitura do `git log`, a busca, os
//! detalhes de um commit, a comparação de branches, o histórico de um arquivo e o blame, com repositórios de verdade em
//! `target/teste/git-aba` (autor falso, sem assinatura nem hooks; a busca do repositório para em `target/teste`).

use super::*;
use std::path::PathBuf;

/// Roda o git na pasta (a preparação do teste); falha o teste se o git falhar.
pub(crate) fn g(dir: &Path, args: &[&str]) -> String {
    let o = git::comando().args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", ":").output().expect("git");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// Um repositório vazio de teste (recriado), com autor falso, sem assinatura nem hooks.
pub(crate) fn repo(nome: &str) -> PathBuf {
    let d = git::pasta_de_testes().join("git-aba").join(format!("{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    g(&d, &["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "Teste"), ("user.email", "teste@exemplo.invalid"), ("commit.gpgsign", "false"), ("tag.gpgsign", "false"), ("core.hooksPath", "sem-hooks"), ("core.autocrlf", "false")] {
        g(&d, &["config", "--local", k, v]);
    }
    d
}

/// Escreve o arquivo e faz um commit com ele (a data fixa e crescente, para a ordem não depender do relógio).
pub(crate) fn commit(d: &Path, arquivo: &str, texto: &str, msg: &str) -> String {
    std::fs::write(d.join(arquivo), texto).unwrap();
    g(d, &["add", "-A"]);
    let n: i64 = g(d, &["rev-list", "--all", "--count"]).parse().unwrap_or(0);
    let data = format!("{} +0000", 1_700_000_000 + n * 60);
    let o = git::comando()
        .args(["commit", "-q", "-m", msg])
        .current_dir(d)
        .env("GIT_AUTHOR_DATE", &data)
        .env("GIT_COMMITTER_DATE", &data)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    g(d, &["rev-parse", "HEAD"])
}

fn s(x: &str) -> String {
    x.to_string()
}

fn pais(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn trilhos_de_um_historico_reto() {
    let mut t = Trilhos::default();
    let a = t.linha("c", &pais(&["b"]));
    let b = t.linha("b", &pais(&["a"]));
    let c = t.linha("a", &[]);
    assert_eq!((a.no, b.no, c.no), (0, 0, 0));
    assert!(a.cima.is_empty(), "a ponta não tem nada em cima");
    assert_eq!(a.baixo, vec![(0, 0, a.cor)]);
    assert_eq!(b.cima, vec![(0, 0, a.cor)]);
    // o primeiro commit: a linha acaba nele
    assert!(c.baixo.is_empty());
    assert_eq!(c.largura, 1);
}

#[test]
fn trilhos_com_merge_e_branch_que_some() {
    // M = merge(A, B); A e B saem de O
    let mut t = Trilhos::default();
    let m = t.linha("M", &pais(&["A", "B"]));
    assert_eq!(m.no, 0);
    // o segundo pai abre a coluna 1
    assert_eq!(m.baixo.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), vec![(0, 0), (0, 1)]);
    let b = t.linha("B", &pais(&["O"]));
    assert_eq!(b.no, 1);
    // a coluna 0 passa reta por ele
    assert!(b.cima.contains(&(0, 0, m.cor)) && b.baixo.iter().any(|x| (x.0, x.1) == (0, 0)));
    let a = t.linha("A", &pais(&["O"]));
    assert_eq!(a.no, 0);
    // as duas esperam O: em O, a coluna 1 vem para a 0 e some
    let o = t.linha("O", &[]);
    assert_eq!(o.no, 0);
    assert_eq!(o.cima.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), vec![(0, 0), (1, 0)]);
    assert!(o.baixo.is_empty());
    // depois dele não sobra nenhuma coluna
    let x = t.linha("X", &[]);
    assert_eq!((x.no, x.largura), (0, 1));
}

#[test]
fn trilhos_com_octopus_e_cores() {
    let mut t = Trilhos::default();
    let m = t.linha("M", &pais(&["A", "B", "C"]));
    let colunas: Vec<usize> = m.baixo.iter().map(|x| x.1).collect();
    assert_eq!(colunas, vec![0, 1, 2]);
    // cada branch nova com a sua cor
    let cores: std::collections::HashSet<usize> = m.baixo.iter().map(|x| x.2).collect();
    assert_eq!(cores.len(), 3);
    assert_eq!(m.largura, 3);
    let c = t.linha("C", &pais(&["A"]));
    assert_eq!(c.no, 2);
    let b = t.linha("B", &pais(&["A"]));
    assert_eq!(b.no, 1);
    // as três chegam em A
    let a = t.linha("A", &[]);
    assert_eq!(a.cima.iter().filter(|x| x.1 == 0).count(), 3);
    // o merge que entra numa coluna que já espera o mesmo pai: vai até ela, sem abrir outra
    let mut t = Trilhos::default();
    t.linha("X", &pais(&["P"]));
    let y = t.linha("Y", &pais(&["Q", "P"]));
    assert_eq!(y.no, 1);
    assert!(y.baixo.contains(&(1, 0, 0)), "{:?}", y.baixo);
    assert_eq!(y.largura, 2);
}

#[test]
fn trilhos_seguem_de_um_lote_para_o_outro() {
    // a mesma lista de uma vez ou em dois pedaços dá as mesmas linhas (o estado fica entre os lotes)
    let lista = [("M", vec!["A", "B"]), ("B", vec!["O"]), ("A", vec!["O"]), ("O", vec![])];
    let mut t1 = Trilhos::default();
    let todas: Vec<LinhaGrafo> = lista.iter().map(|(sha, p)| t1.linha(sha, &pais(p))).collect();
    let mut t2 = Trilhos::default();
    let mut partes: Vec<LinhaGrafo> = lista[..2].iter().map(|(sha, p)| t2.linha(sha, &pais(p))).collect();
    let continua = t2.clone();
    let mut t3 = continua;
    partes.extend(lista[2..].iter().map(|(sha, p)| t3.linha(sha, &pais(p))));
    assert_eq!(todas, partes);
}

#[test]
fn le_o_log_e_as_referencias() {
    let out = "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111\x1fbbbb2222bbbb2222bbbb2222bbbb2222bbbb2222 cccc3333cccc3333cccc3333cccc3333cccc3333\x1fAna\x1fana@exemplo.invalid\x1f1700000000\x1fJunta a x\x1fHEAD -> refs/heads/main, refs/remotes/origin/main, refs/remotes/origin/HEAD, tag: refs/tags/v1, refs/stash\x1e\nbbbb2222bbbb2222bbbb2222bbbb2222bbbb2222\x1f\x1fBia\x1fbia@exemplo.invalid\x1f1600000000\x1fInício\x1f\x1e\n";
    let v = ler_log(out);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].pais.len(), 2);
    assert!(v[0].eh_merge());
    assert_eq!(v[0].em, 1_700_000_000_000);
    assert_eq!(v[0].rotulos, vec![Rotulo::Local(s("main"), true), Rotulo::Remota(s("origin/main")), Rotulo::Tag(s("v1"))]);
    assert_eq!(v[1].pais, Vec::<String>::new());
    assert_eq!((v[1].autor.as_str(), v[1].assunto.as_str(), v[1].curto().as_str()), ("Bia", "Início", "bbbb2222"));
    assert_eq!(ler_decoracao("HEAD, refs/heads/x"), vec![Rotulo::Head, Rotulo::Local(s("x"), false)]);
    assert!(parece_sha("abc123") && !parece_sha("abc") && !parece_sha("xyz123"));
}

#[test]
fn grafo_de_um_repositorio_em_lotes_e_a_busca() {
    let d = repo("grafo");
    let c1 = commit(&d, "a.txt", "1\n", "Primeiro");
    g(&d, &["switch", "-q", "-c", "recurso"]);
    let r1 = commit(&d, "b.txt", "b\n", "Recurso novo");
    g(&d, &["switch", "-q", "main"]);
    let c2 = commit(&d, "a.txt", "2\n", "Segundo na main");
    g(&d, &["tag", "v1"]);
    let o = git::comando().args(["merge", "-q", "--no-ff", "--no-edit", "recurso"]).current_dir(&d).env("GIT_AUTHOR_DATE", "1800000000 +0000").env("GIT_COMMITTER_DATE", "1800000000 +0000").output().unwrap();
    assert!(o.status.success());
    let m = g(&d, &["rev-parse", "HEAD"]);
    // uma branch que não entrou em nada
    g(&d, &["branch", "solta", &c1]);
    // só a atual: o merge, os dois lados e o primeiro
    let so_atual = pontas(&d, false);
    assert_eq!(so_atual, vec![m.clone()]);
    let todos = lote(&d, &so_atual, 0, 10).unwrap();
    assert_eq!(todos.iter().map(|c| c.sha.clone()).collect::<Vec<_>>(), vec![m.clone(), c2.clone(), r1.clone(), c1.clone()]);
    assert!(todos[0].rotulos.contains(&Rotulo::Local(s("main"), true)));
    assert!(todos[1].rotulos.contains(&Rotulo::Tag(s("v1"))));
    assert!(todos[2].rotulos.contains(&Rotulo::Local(s("recurso"), false)));
    // em lotes de 2: os mesmos, na mesma ordem
    let a = lote(&d, &so_atual, 0, 2).unwrap();
    let b = lote(&d, &so_atual, 2, 2).unwrap();
    assert_eq!(a.into_iter().chain(b).map(|c| c.sha).collect::<Vec<_>>(), todos.iter().map(|c| c.sha.clone()).collect::<Vec<_>>());
    // todas as branches: a "solta" está no c1
    let todas = pontas(&d, true);
    assert!(todas.contains(&m));
    let com_todas = lote(&d, &todas, 0, 50).unwrap();
    assert!(com_todas.iter().find(|c| c.sha == c1).unwrap().rotulos.contains(&Rotulo::Local(s("solta"), false)));
    // a busca: pela mensagem (sem diferença de maiúsculas), pelo autor e pelo SHA
    let achou = |q: &str| buscar(&d, &todas, q).unwrap().into_iter().map(|c| c.sha).collect::<Vec<_>>();
    assert_eq!(achou("recurso NOVO"), vec![r1.clone()]);
    assert_eq!(achou("teste@exemplo").len(), 4);
    assert_eq!(achou(&c2[..10]), vec![c2.clone()]);
    assert!(achou("nada disso [").is_empty());
    // os detalhes do merge (em relação ao primeiro pai) e do primeiro commit
    let det = detalhe(&d, &m).unwrap();
    assert_eq!(det.pais, vec![c2.clone(), r1.clone()]);
    assert_eq!(det.arquivos.iter().map(|x| x.caminho.as_str()).collect::<Vec<_>>(), vec!["b.txt"]);
    assert!(det.patch.contains("+++ b/b.txt"), "{}", det.patch);
    let raiz = detalhe(&d, &c1).unwrap();
    assert_eq!(raiz.arquivos[0].tipo, Tipo::Adicionado);
    assert!(raiz.mensagem == "Primeiro" && !raiz.grande);
}

#[test]
fn comparar_branches() {
    let d = repo("comparar");
    commit(&d, "a.txt", "1\n", "Base");
    g(&d, &["switch", "-q", "-c", "outra"]);
    let o1 = commit(&d, "b.txt", "b\n", "Só na outra");
    g(&d, &["switch", "-q", "main"]);
    let m1 = commit(&d, "a.txt", "2\n", "Só na main");
    let c = comparar(&d, "main", "outra").unwrap();
    assert_eq!(c.so_a.iter().map(|x| x.sha.clone()).collect::<Vec<_>>(), vec![m1]);
    assert_eq!(c.so_b.iter().map(|x| x.sha.clone()).collect::<Vec<_>>(), vec![o1]);
    // o diff de três pontos: só o que a outra mudou desde a base
    assert_eq!(c.arquivos.iter().map(|x| x.caminho.as_str()).collect::<Vec<_>>(), vec!["b.txt"]);
    assert!(c.patch.contains("+b"));
    assert!(comparar(&d, "main", "não-existe").is_err());
}

#[test]
fn historico_de_um_arquivo_renomeado() {
    let d = repo("historico");
    let a = commit(&d, "velho.txt", "um\ndois\ntrês\nquatro\n", "Cria");
    let b = commit(&d, "velho.txt", "um\ndois\ntrês\nquatro\ncinco\n", "Muda");
    g(&d, &["mv", "velho.txt", "novo.txt"]);
    let c = commit(&d, "outro.txt", "x\n", "Renomeia");
    let v = historico_arquivo(&d, "novo.txt").unwrap();
    assert_eq!(v.iter().map(|x| x.commit.sha.clone()).collect::<Vec<_>>(), vec![c, b, a]);
    assert_eq!(v[0].tipo, Tipo::Renomeado);
    assert_eq!((v[0].caminho.as_str(), v[0].orig.as_deref()), ("novo.txt", Some("velho.txt")));
    assert_eq!(v[1].caminho, "velho.txt");
    assert_eq!(v[2].tipo, Tipo::Adicionado);
    // o caminho com caracteres especiais vem entre aspas
    assert_eq!(caminho_da_saida("\"a\\tb\\303\\251.txt\""), "a\tbé.txt");
    assert_eq!(caminho_da_saida("simples.txt"), "simples.txt");
}

#[test]
fn blame_do_disco_e_do_editor() {
    let d = repo("blame");
    let a = commit(&d, "f.txt", "um\ndois\n", "Cria");
    let b = commit(&d, "f.txt", "um\nDOIS\ntrês\n", "Muda");
    let v = blame(&d, "f.txt", None).unwrap();
    assert_eq!(v.iter().map(|l| (l.sha.clone(), l.texto.clone())).collect::<Vec<_>>(), vec![(a.clone(), s("um")), (b.clone(), s("DOIS")), (b.clone(), s("três"))]);
    assert_eq!((v[1].autor.as_str(), v[1].assunto.as_str()), ("Teste", "Muda"));
    assert!(v[0].em > 0 && !v[0].sem_commit());
    // o texto do editor (não salvo): a linha nova fica sem commit
    let e = blame(&d, "f.txt", Some("um\nnova\nDOIS\ntrês\n")).unwrap();
    assert_eq!(e.len(), 4);
    assert!(e[1].sem_commit() && e[1].texto == "nova");
    assert_eq!(e[2].sha, b);
    // fora do git
    std::fs::write(d.join("solto.txt"), "x\n").unwrap();
    assert!(blame(&d, "solto.txt", None).is_err());
    assert!(blame(&d, "../fora.txt", None).is_err());
}
