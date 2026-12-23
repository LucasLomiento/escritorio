//! Trecho por trecho no commit, como o "Stage Selected Ranges" do VS Code: as diferenças de um arquivo em trechos (os
//! `@@` do `git diff`), cada um posto no índice (`git apply --cached`), tirado dele (`--cached --reverse`) ou
//! descartado no disco (`--reverse`), sem mexer no resto do arquivo. Os do disco vêm do `git diff` (índice x disco);
//! os preparados, do `git diff --cached` (último commit x índice). Ler roda o git só de leitura; mudar, só com o clique.

use super::git_acoes::{rodar, rodar_com, Falha};
use std::path::Path;

/// Um trecho de um `git diff` de um arquivo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trecho {
    /// A linha `@@ -a,b +c,d @@ ...`.
    pub cabecalho: String,
    /// As linhas do trecho, com a marca (` `, `+`, `-`, `\`), sem o fim de linha.
    pub linhas: Vec<String>,
    /// Onde começa no arquivo novo (de 1) e quantas linhas tem lá.
    pub inicio: u32,
    pub mais: u32,
    pub menos: u32,
}

impl Trecho {
    /// A primeira linha mudada (para mostrar): a primeira com `+` ou `-`, sem a marca.
    pub fn amostra(&self) -> String {
        self.linhas.iter().find(|l| l.starts_with('+') || l.starts_with('-')).map(|l| l[1..].trim().to_string()).unwrap_or_default()
    }
}

/// As diferenças de um arquivo: o começo do patch (até antes do primeiro `@@`) e os trechos.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diferencas {
    pub comeco: String,
    pub trechos: Vec<Trecho>,
}

/// O `+c,d` de um cabeçalho `@@ -a,b +c,d @@`.
fn novo_de(cabecalho: &str) -> u32 {
    cabecalho.split_whitespace().find(|p| p.starts_with('+')).and_then(|p| p[1..].split(',').next()).and_then(|n| n.parse().ok()).unwrap_or(1)
}

/// Lê o `git diff` de um arquivo só.
pub fn ler(diff: &str) -> Diferencas {
    let mut d = Diferencas::default();
    let mut atual: Option<Trecho> = None;
    for l in diff.split_inclusive('\n') {
        let sem = l.trim_end_matches(['\n', '\r']);
        if sem.starts_with("@@") {
            if let Some(t) = atual.take() {
                d.trechos.push(t);
            }
            atual = Some(Trecho { cabecalho: sem.to_string(), linhas: Vec::new(), inicio: novo_de(sem), mais: 0, menos: 0 });
        } else if let Some(t) = atual.as_mut() {
            if sem.starts_with('+') {
                t.mais += 1;
            } else if sem.starts_with('-') {
                t.menos += 1;
            }
            // o fim de linha do arquivo fica como veio (\r\n num arquivo do Windows)
            t.linhas.push(l.strip_suffix('\n').unwrap_or(l).to_string());
        } else {
            d.comeco.push_str(l);
        }
    }
    if let Some(t) = atual {
        d.trechos.push(t);
    }
    d
}

/// O patch de um trecho só (o `--recount` do `git apply` acerta os números).
pub fn patch_do_trecho(d: &Diferencas, t: &Trecho) -> String {
    let mut p = d.comeco.clone();
    if !p.ends_with('\n') && !p.is_empty() {
        p.push('\n');
    }
    p.push_str(&t.cabecalho);
    p.push('\n');
    for l in &t.linhas {
        p.push_str(l);
        p.push('\n');
    }
    p
}

/// Os trechos de um arquivo: os do disco (ainda não preparados) e os do índice (preparados).
pub fn do_arquivo(cwd: &Path, rel: &str) -> (Diferencas, Diferencas) {
    let ler_diff = |cached: bool| {
        let mut args = vec!["diff", "--no-ext-diff", "--no-color", "-U3"];
        if cached {
            args.push("--cached");
        }
        args.extend(["--", rel]);
        rodar(cwd, &args).map(|s| ler(&s)).unwrap_or_default()
    };
    (ler_diff(false), ler_diff(true))
}

/// O que fazer com o trecho.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acao {
    /// Pôr no índice (um trecho do disco).
    Incluir,
    /// Tirar do índice (um trecho preparado).
    Tirar,
    /// Desfazer no disco (um trecho do disco).
    Descartar,
}

/// Aplica o trecho (um trecho do disco para Incluir e Descartar; um preparado para Tirar).
pub fn aplicar(cwd: &Path, d: &Diferencas, t: &Trecho, acao: Acao) -> Result<(), Falha> {
    let patch = patch_do_trecho(d, t);
    let mut args = vec!["apply", "--recount", "--whitespace=nowarn"];
    match acao {
        Acao::Incluir => args.push("--cached"),
        Acao::Tirar => args.extend(["--cached", "--reverse"]),
        Acao::Descartar => args.push("--reverse"),
    }
    args.push("-");
    rodar_com(cwd, &args, Some(&patch), false).map(|_| ())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ide::git_grafo::testes::{commit, g, repo};

    #[test]
    fn le_os_trechos() {
        let diff = "diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n-um\n+UM\n dois\n três\n@@ -10,2 +10,3 @@ fn x()\n dez\n+onze\n doze\n";
        let d = ler(diff);
        assert!(d.comeco.starts_with("diff --git") && d.comeco.ends_with("+++ b/a.txt\n"));
        assert_eq!(d.trechos.len(), 2);
        assert_eq!((d.trechos[0].inicio, d.trechos[0].mais, d.trechos[0].menos), (1, 1, 1));
        assert_eq!((d.trechos[1].inicio, d.trechos[1].mais, d.trechos[1].menos), (10, 1, 0));
        assert_eq!(d.trechos[1].amostra(), "onze");
        assert_eq!(patch_do_trecho(&d, &d.trechos[1]), format!("{}@@ -10,2 +10,3 @@ fn x()\n dez\n+onze\n doze\n", d.comeco));
    }

    #[test]
    fn incluir_tirar_e_descartar_um_trecho_so() {
        let r = repo("trechos");
        let base: String = (1..=30).map(|i| format!("linha {i}\n")).collect();
        commit(&r, "a.txt", &base, "base");
        // duas mudanças longe uma da outra: dois trechos
        let novo = base.replace("linha 2\n", "linha DOIS\n").replace("linha 28\n", "linha VINTE E OITO\n");
        std::fs::write(r.join("a.txt"), &novo).unwrap();
        let (disco, indice) = do_arquivo(&r, "a.txt");
        assert_eq!(disco.trechos.len(), 2);
        assert!(indice.trechos.is_empty());
        // inclui só o segundo
        aplicar(&r, &disco, &disco.trechos[1], Acao::Incluir).unwrap();
        let no_indice = g(&r, &["show", ":a.txt"]);
        assert!(no_indice.contains("linha VINTE E OITO") && no_indice.contains("linha 2\n"));
        let (disco, indice) = do_arquivo(&r, "a.txt");
        assert_eq!((disco.trechos.len(), indice.trechos.len()), (1, 1));
        assert_eq!(disco.trechos[0].amostra(), "linha 2");
        // tira de novo
        aplicar(&r, &indice, &indice.trechos[0], Acao::Tirar).unwrap();
        let (disco, indice) = do_arquivo(&r, "a.txt");
        assert_eq!((disco.trechos.len(), indice.trechos.len()), (2, 0));
        // descarta o primeiro no disco: o segundo fica
        aplicar(&r, &disco, &disco.trechos[0], Acao::Descartar).unwrap();
        let agora = std::fs::read_to_string(r.join("a.txt")).unwrap();
        assert!(agora.contains("linha 2\n") && agora.contains("linha VINTE E OITO"));
    }
}
