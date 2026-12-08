//! O GitHub sem o GitHub: as URLs montadas a partir do remoto, os JSONs do `gh` e o executor com um `gh` falso (um
//! script em `target/teste/gh-falso` que responde o JSON guardado para cada comando, anota os argumentos e a entrada
//! padrão e falha de propósito). O `gh` de verdade nunca roda aqui (`Gh::achar` não acha nada nos testes).

use super::*;
use std::path::{Path, PathBuf};

/// Um `gh` falso numa pasta só dele: para cada `<cmd>-<sub>` (os dois primeiros argumentos, `pr-list`), responde o
/// `.out`, falha com o `.err`, sai com o código do `.code` ou fica rodando (`.lento`). Anota os argumentos em
/// `args.log` e a entrada padrão em `stdin-<cmd>-<sub>.txt`.
pub(crate) struct GhFalso {
    pub dir: PathBuf,
    pub gh: Gh,
}

impl GhFalso {
    pub fn novo(nome: &str) -> GhFalso {
        let dir = crate::ide::git::pasta_de_testes().join("gh-falso").join(format!("{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(windows)]
        let programa = {
            let p = dir.join("gh.cmd");
            let script = [
                "@echo off",
                "setlocal EnableExtensions",
                "set \"D=%~dp0\"",
                ">>\"%D%args.log\" echo(%*",
                "set \"K=%~1-%~2\"",
                "if exist \"%D%%K%.lento\" goto lento",
                "findstr \"^\" > \"%D%stdin-%K%.txt\" 2>nul",
                "set C=0",
                "if exist \"%D%%K%.err\" set C=1",
                "if exist \"%D%%K%.code\" set /p C=<\"%D%%K%.code\"",
                "if exist \"%D%%K%.err\" type \"%D%%K%.err\" 1>&2",
                "if exist \"%D%%K%.out\" type \"%D%%K%.out\"",
                "exit /b %C%",
                ":lento",
                "for /l %%i in (0,1,2000000000) do @rem",
                "exit /b 0",
            ]
            .join("\r\n");
            std::fs::write(&p, script).unwrap();
            p
        };
        #[cfg(unix)]
        let programa = {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.join("gh");
            let script = r#"#!/bin/sh
D="$(dirname "$0")/"
printf '%s\n' "$*" >> "${D}args.log"
K="$1-$2"
if [ -e "${D}$K.lento" ]; then exec sleep 120; fi
cat > "${D}stdin-$K.txt"
C=0
[ -e "${D}$K.err" ] && C=1
[ -e "${D}$K.code" ] && C=$(cat "${D}$K.code")
[ -e "${D}$K.err" ] && cat "${D}$K.err" >&2
[ -e "${D}$K.out" ] && cat "${D}$K.out"
exit $C
"#;
            std::fs::write(&p, script).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        GhFalso { gh: Gh { programa, limite: Duration::from_secs(60) }, dir }
    }

    pub fn responder(&self, cmd: &str, saida: &str) {
        std::fs::write(self.dir.join(format!("{cmd}.out")), saida).unwrap();
    }

    pub fn falhar(&self, cmd: &str, erro: &str) {
        std::fs::write(self.dir.join(format!("{cmd}.err")), erro).unwrap();
    }

    pub fn codigo(&self, cmd: &str, c: i32) {
        std::fs::write(self.dir.join(format!("{cmd}.code")), c.to_string()).unwrap();
    }

    pub fn lento(&self, cmd: &str) {
        std::fs::write(self.dir.join(format!("{cmd}.lento")), "").unwrap();
    }

    /// Cada chamada (os argumentos numa linha).
    pub fn chamadas(&self) -> Vec<String> {
        // sem as aspas que o Windows põe nos argumentos com vírgula ou espaço
        String::from_utf8_lossy(&std::fs::read(self.dir.join("args.log")).unwrap_or_default()).lines().map(|l| l.replace('"', "").trim().to_string()).filter(|l| !l.is_empty()).collect()
    }

    /// O que a última chamada de `cmd` recebeu pela entrada padrão.
    pub fn entrada(&self, cmd: &str) -> String {
        std::fs::read_to_string(self.dir.join(format!("stdin-{cmd}.txt"))).unwrap_or_default().replace("\r\n", "\n")
    }
}

fn r() -> Repo {
    Repo { dono: "exemplo".into(), nome: "projeto".into() }
}

fn cwd() -> PathBuf {
    let d = crate::ide::git::pasta_de_testes().join("gh-falso").join("cwd");
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ---------------------------------------------------------------- URLs

#[test]
fn repo_das_urls_do_github() {
    let esperado = Some(r());
    for u in [
        "https://github.com/exemplo/projeto.git",
        "https://github.com/exemplo/projeto",
        "https://github.com/exemplo/projeto/",
        "http://github.com/exemplo/projeto.git",
        "https://alguem@github.com/exemplo/projeto.git",
        "https://GitHub.com/exemplo/projeto",
        "git@github.com:exemplo/projeto.git",
        "git@github.com:exemplo/projeto",
        "github.com:exemplo/projeto.git",
        "ssh://git@github.com/exemplo/projeto.git",
        "ssh://git@github.com:22/exemplo/projeto",
        "git://github.com/exemplo/projeto.git",
        "  https://www.github.com/exemplo/projeto.git\n",
    ] {
        assert_eq!(repo_da_url(u), esperado, "{u}");
    }
    assert_eq!(repo_da_url("https://github.com/exemplo/meu.projeto.git"), Some(Repo { dono: "exemplo".into(), nome: "meu.projeto".into() }));
}

#[test]
fn outros_hosts_nao_sao_github() {
    for u in [
        "https://gitlab.com/exemplo/projeto.git",
        "git@gitlab.com:exemplo/projeto.git",
        "https://github.empresa.example/exemplo/projeto.git",
        "https://github.com.example.org/exemplo/projeto",
        "https://github.com/exemplo",
        "https://github.com/exemplo/projeto/tree/main",
        "C:/repos/projeto",
        "/srv/git/projeto.git",
        "../outro",
        "",
    ] {
        assert_eq!(repo_da_url(u), None, "{u}");
    }
}

#[test]
fn urls_montadas() {
    let r = r();
    assert_eq!(r.url(), "https://github.com/exemplo/projeto");
    assert_eq!(r.url_branch("feature/novo login"), "https://github.com/exemplo/projeto/tree/feature/novo%20login");
    assert_eq!(r.url_commit("abc123"), "https://github.com/exemplo/projeto/commit/abc123");
    assert_eq!(r.url_arquivo("main", "src/a b.rs", Some((10, 10))), "https://github.com/exemplo/projeto/blob/main/src/a%20b.rs#L10");
    assert_eq!(r.url_arquivo("main", "/src/lib.rs", Some((3, 7))), "https://github.com/exemplo/projeto/blob/main/src/lib.rs#L3-L7");
    assert_eq!(r.url_arquivo("main", "docs/#1?.md", None), "https://github.com/exemplo/projeto/blob/main/docs/%231%3F.md");
    assert_eq!(r.url_arquivo("main", "ção.txt", None), "https://github.com/exemplo/projeto/blob/main/%C3%A7%C3%A3o.txt");
    assert_eq!(r.url_comparar("main", "feature/x"), "https://github.com/exemplo/projeto/compare/main...feature/x?expand=1");
    assert_eq!(r.url_pr(12), "https://github.com/exemplo/projeto/pull/12");
    assert_eq!(r.url_issue(7), "https://github.com/exemplo/projeto/issues/7");
}

#[test]
fn repo_local_e_criar_pr() {
    let mut l = RepoLocal { remoto: "origin".into(), repo: Some(r()), prefixo: "app/".into(), branch: Some("feature".into()), padrao: Some("main".into()), head: Some("abc".into()), ..Default::default() };
    assert_eq!(l.caminho_no_repo("src/a.rs"), "app/src/a.rs");
    assert_eq!(l.referencia().as_deref(), Some("abc"));
    // sem publicar e sem commits à frente: nada a pedir
    assert!(!l.pode_criar_pr());
    l.a_frente_da_base = 2;
    assert!(l.pode_criar_pr());
    l.a_frente_da_base = 0;
    l.branch_remota = Some("feature".into());
    assert!(l.pode_criar_pr());
    assert_eq!(l.referencia().as_deref(), Some("feature"));
    // na branch padrão, não
    l.branch = Some("main".into());
    assert!(!l.pode_criar_pr());
}

#[test]
fn sugestoes() {
    assert_eq!(sugestao_de_pr("feature/novo-login", &[("Arruma o login".into(), "Detalhe".into())]), ("Arruma o login".into(), "Detalhe".into()));
    assert_eq!(sugestao_de_pr("feature/novo-login", &[("Um".into(), String::new()), ("Dois".into(), String::new())]), ("Novo login".into(), "- Um\n- Dois".into()));
    assert_eq!(sugestao_de_pr("conserta_bug", &[]).0, "Conserta bug");
    assert_eq!(branch_da_issue(42, "Corrige o login: ação inválida!"), "42-corrige-o-login-acao-invalida");
    assert_eq!(branch_da_issue(7, "???"), "7");
    assert!(branch_da_issue(1, &"palavra ".repeat(30)).len() <= 43);
}

// ---------------------------------------------------------------- JSON

#[test]
fn json_dos_prs() {
    let lista = r#"[
      {"number":12,"title":"Novo login","author":{"login":"ana-teste","is_bot":false},"headRefName":"feature/login","baseRefName":"main","isDraft":true,"state":"OPEN","updatedAt":"2026-12-01T10:00:00Z","url":"https://github.com/exemplo/projeto/pull/12","reviewDecision":null},
      {"number":9,"title":"Arruma o build","author":null,"headRefName":"fix","baseRefName":"main","isDraft":false,"state":"MERGED","updatedAt":"2026-11-01T10:00:00Z","url":"u","reviewDecision":"APPROVED"}
    ]"#;
    let v: Vec<Pr> = ler_json(lista).unwrap();
    assert_eq!(v.len(), 2);
    assert_eq!((v[0].numero, v[0].titulo.as_str(), v[0].autor.login.as_str(), v[0].rascunho, v[0].aberto()), (12, "Novo login", "ana-teste", true, true));
    assert_eq!(v[0].decisao, "");
    assert!(v[1].mesclado() && v[1].autor.login.is_empty());
    let detalhe = r###"{"number":12,"title":"Novo login","body":"## O que muda\n\n- **login**","state":"OPEN","author":{"login":"ana-teste"},
      "comments":[{"author":{"login":"bruno-teste"},"body":"Bom!","createdAt":"2026-12-02T10:00:00Z"}],
      "reviews":[{"author":{"login":"bruno-teste"},"body":"","state":"APPROVED","submittedAt":"2026-12-02T11:00:00Z"}],
      "labels":[{"name":"melhoria","color":"aaa"}],"additions":10,"deletions":2,"changedFiles":3,"mergeable":"MERGEABLE"}"###;
    let p: Pr = ler_json(detalhe).unwrap();
    assert_eq!(p.comentarios[0].autor.login, "bruno-teste");
    assert_eq!(p.revisoes[0].estado, "APPROVED");
    assert_eq!((p.mais, p.menos, p.arquivos, p.rotulos[0].name.as_str()), (10, 2, 3, "melhoria"));
    assert!(ler_json::<Vec<Pr>>("não é json").is_err());
}

#[test]
fn json_das_issues() {
    let v: Vec<Issue> = ler_json(r#"[{"number":3,"title":"Falha ao abrir","author":{"login":"ana-teste"},"state":"OPEN","labels":[{"name":"bug"}],"url":"u","updatedAt":"x"}]"#).unwrap();
    assert_eq!((v[0].numero, v[0].aberta(), v[0].rotulos[0].name.as_str()), (3, true, "bug"));
    let i: Issue = ler_json(r#"{"number":3,"title":"t","state":"CLOSED","body":null,"comments":[{"author":{"login":"bruno-teste"},"body":"ok"}],"assignees":[{"login":"ana-teste"}]}"#).unwrap();
    assert!(!i.aberta() && i.corpo.is_empty());
    assert_eq!((i.comentarios.len(), i.responsaveis[0].login.as_str()), (1, "ana-teste"));
}

#[test]
fn json_dos_checks_e_runs() {
    let v: Vec<CheckDoPr> = ler_json(
        r#"[{"name":"build","state":"SUCCESS","bucket":"pass","link":"https://github.com/exemplo/projeto/actions/runs/111/job/222","workflow":"CI","description":""},
            {"name":"testes","state":"FAILURE","bucket":"fail","link":"https://github.com/exemplo/projeto/actions/runs/333/job/444","workflow":"CI","description":"2 falharam"},
            {"name":"ci/externo","state":"PENDING","bucket":"pending","link":"https://ci.example/x","workflow":"","description":""}]"#,
    )
    .unwrap();
    let c: Vec<Check> = v.into_iter().map(CheckDoPr::check).collect();
    assert_eq!(c[0].nome, "CI / build");
    assert_eq!((c[0].estado, c[0].run), (EstadoCheck::Passou, Some(111)));
    assert_eq!((c[1].estado, c[1].run), (EstadoCheck::Falhou, Some(333)));
    assert_eq!((c[2].estado, c[2].run, c[2].nome.as_str()), (EstadoCheck::Pendente, None, "ci/externo"));
    assert_eq!(resumo_checks(&c), Some(EstadoCheck::Falhou));
    assert_eq!(resumo_checks(&c[2..]), Some(EstadoCheck::Pendente));
    assert_eq!(resumo_checks(&c[..1]), Some(EstadoCheck::Passou));
    assert_eq!(resumo_checks(&[]), None);
    let runs: Vec<Run> = ler_json(
        r#"[{"databaseId":5,"workflowName":"CI","name":"CI","status":"in_progress","conclusion":"","url":"u5","displayTitle":"t"},
            {"databaseId":4,"workflowName":"CI","name":"CI","status":"completed","conclusion":"failure","url":"u4"},
            {"databaseId":3,"workflowName":"Docs","name":"Docs","status":"completed","conclusion":"success","url":"u3"}]"#,
    )
    .unwrap();
    let c = ultimas_por_workflow(runs);
    assert_eq!(c.len(), 2);
    assert_eq!((c[0].nome.as_str(), c[0].estado, c[0].run), ("CI", EstadoCheck::Pendente, Some(5)));
    assert_eq!((c[1].nome.as_str(), c[1].estado), ("Docs", EstadoCheck::Passou));
    assert_eq!(run_do_link("https://github.com/o/r/actions/runs/987?pr=1"), Some(987));
    assert_eq!(run_do_link("https://ci.example/x"), None);
}

#[test]
fn falhas_legiveis() {
    assert_eq!(classificar("To get started with GitHub CLI, please run:  gh auth login"), TipoFalhaGh::SemLogin);
    assert_eq!(classificar("HTTP 401: Bad credentials (https://api.github.com/graphql)"), TipoFalhaGh::SemLogin);
    assert_eq!(classificar("no pull requests found for branch \"x\""), TipoFalhaGh::SemPr);
    assert_eq!(classificar("unknown command \"develop\" for \"gh issue\""), TipoFalhaGh::ComandoDesconhecido);
    assert_eq!(classificar("error connecting to api.github.com"), TipoFalhaGh::Rede);
    assert_eq!(classificar("GraphQL: Pull request is not mergeable"), TipoFalhaGh::Outro);
    assert!(FalhaGh { tipo: TipoFalhaGh::SemLogin, saida: String::new() }.titulo().contains("gh auth login"));
}

// ---------------------------------------------------------------- o executor com o gh falso

#[test]
fn lista_com_o_gh_falso() {
    let f = GhFalso::novo("lista");
    f.responder("pr-list", r#"[{"number":1,"title":"Um","author":{"login":"ana-teste"},"state":"OPEN"}]"#);
    let v = listar_prs(&f.gh, &cwd(), &r(), FiltroPr::RevisaoPedida).unwrap();
    assert_eq!(v[0].titulo, "Um");
    let ch = f.chamadas();
    assert_eq!(ch.len(), 1);
    assert!(ch[0].starts_with("pr list -R exemplo/projeto --limit 50 --json number,title"), "{}", ch[0]);
    assert!(ch[0].contains("--search review-requested:@me"), "{}", ch[0]);
}

#[test]
fn texto_vai_pela_entrada() {
    let f = GhFalso::novo("entrada");
    f.responder("pr-create", "Creating pull request\nhttps://github.com/exemplo/projeto/pull/3\n");
    let p = NovoPr { titulo: "Novo login".into(), corpo: "Linha 1\nLinha 2 com \"aspas\" & 100%".into(), base: "main".into(), branch: "feature/login".into(), rascunho: true };
    let url = criar_pr(&f.gh, &cwd(), &r(), &p).unwrap();
    assert_eq!(url, "https://github.com/exemplo/projeto/pull/3");
    assert_eq!(f.entrada("pr-create").trim_end(), "Linha 1\nLinha 2 com \"aspas\" & 100%");
    let c = &f.chamadas()[0];
    assert!(c.contains("--title Novo login"), "{c}");
    assert!(c.contains("--body-file - --base main --head feature/login --draft"), "{c}");
}

#[test]
fn sem_login_diz_para_autenticar() {
    let f = GhFalso::novo("sem-login");
    f.falhar("pr-list", "To get started with GitHub CLI, please run:  gh auth login\nAlternatively, populate the GH_TOKEN environment variable");
    f.codigo("pr-list", 4);
    let e = listar_prs(&f.gh, &cwd(), &r(), FiltroPr::Abertos).unwrap_err();
    assert_eq!(e.tipo, TipoFalhaGh::SemLogin);
    assert!(e.titulo().contains("gh auth login"));
    assert!(e.saida.contains("GH_TOKEN"));
}

#[test]
fn nao_instalado() {
    let gh = Gh::em(cwd().join("nao-existe").join(if cfg!(windows) { "gh.exe" } else { "gh" }));
    let e = listar_prs(&gh, &cwd(), &r(), FiltroPr::Abertos).unwrap_err();
    assert_eq!(e.tipo, TipoFalhaGh::NaoInstalado);
    assert!(Gh::achar().is_none(), "nos testes o gh de verdade nunca é achado");
    // a busca no PATH: só um executável chamado gh
    let d = cwd().join("path-falso");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("vazia")).unwrap();
    std::fs::create_dir_all(d.join("com")).unwrap();
    let nome = if cfg!(windows) { "gh.exe" } else { "gh" };
    std::fs::write(d.join("com").join(nome), "").unwrap();
    let path = std::env::join_paths([d.join("vazia"), d.join("com")]).unwrap();
    assert_eq!(achar_no_path(&path), Some(d.join("com").join(nome)));
    assert_eq!(achar_no_path(&std::env::join_paths([d.join("vazia")]).unwrap()), None);
}

#[test]
fn tempo_esgotado_encerra_pelo_pid() {
    let mut f = GhFalso::novo("tempo");
    f.lento("pr-list");
    f.gh.limite = Duration::from_millis(600);
    let inicio = Instant::now();
    let e = listar_prs(&f.gh, &cwd(), &r(), FiltroPr::Abertos).unwrap_err();
    assert_eq!(e.tipo, TipoFalhaGh::Tempo);
    assert!(inicio.elapsed() < Duration::from_secs(20), "{:?}", inicio.elapsed());
}

#[test]
fn checks_pendentes_valem_e_sem_pr_vao_para_os_runs() {
    let f = GhFalso::novo("checks");
    // pendente: o gh sai com 8 e o JSON vem
    f.responder("pr-checks", r#"[{"name":"build","bucket":"pending","link":"https://github.com/exemplo/projeto/actions/runs/7/job/8","workflow":"CI"}]"#);
    f.codigo("pr-checks", 8);
    let c = checks_da_branch(&f.gh, &cwd(), &r(), "feature").unwrap();
    assert!(c.do_pr);
    assert_eq!(c.resumo(), Some(EstadoCheck::Pendente));
    // sem pull request: as execuções da branch
    let f = GhFalso::novo("checks-sem-pr");
    f.falhar("pr-checks", "no pull requests found for branch \"feature\"");
    f.responder("run-list", r#"[{"databaseId":9,"workflowName":"CI","status":"completed","conclusion":"failure","url":"u"}]"#);
    let c = checks_da_branch(&f.gh, &cwd(), &r(), "feature").unwrap();
    assert!(!c.do_pr);
    assert_eq!((c.resumo(), c.checks[0].run), (Some(EstadoCheck::Falhou), Some(9)));
    assert!(f.chamadas()[1].starts_with("run list -R exemplo/projeto --branch feature"), "{:?}", f.chamadas());
}

#[test]
fn develop_antigo_cai_no_git_switch() {
    let d = crate::ide::git::pasta_de_testes().join("gh-falso").join(format!("repo-develop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let g = |args: &[&str]| {
        let o = crate::ide::git::comando().args(args).current_dir(&d).output().unwrap();
        assert!(o.status.success(), "{args:?} {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    g(&["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "Teste"), ("user.email", "teste@exemplo.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "sem-hooks")] {
        g(&["config", "--local", k, v]);
    }
    std::fs::write(d.join("a.txt"), "a").unwrap();
    g(&["add", "-A"]);
    g(&["commit", "-q", "-m", "Início"]);
    let f = GhFalso::novo("develop");
    f.falhar("issue-develop", "unknown command \"develop\" for \"gh issue\"");
    let pelo_gh = trabalhar_na_issue(&f.gh, &d, &r(), 42, "42-corrige-o-login").unwrap();
    assert!(!pelo_gh);
    assert_eq!(g(&["branch", "--show-current"]), "42-corrige-o-login");
    // com o develop: o gh é quem cria (e troca)
    let f = GhFalso::novo("develop-ok");
    assert!(trabalhar_na_issue(&f.gh, &d, &r(), 43, "43-x").unwrap());
    assert!(f.chamadas()[0].starts_with("issue develop 43 -R exemplo/projeto --name 43-x --checkout"), "{:?}", f.chamadas());
}

#[test]
fn le_o_repo_local() {
    let base = crate::ide::git::pasta_de_testes().join("gh-falso").join(format!("repo-local-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (d, remoto) = (base.join("trabalho"), base.join("remoto.git"));
    std::fs::create_dir_all(d.join("sub")).unwrap();
    let g = |cwd: &Path, args: &[&str]| {
        let o = crate::ide::git::comando().args(args).current_dir(cwd).output().unwrap();
        assert!(o.status.success(), "{args:?} {}", String::from_utf8_lossy(&o.stderr));
    };
    g(&base, &["init", "-q", "--bare", "-b", "main", "remoto.git"]);
    g(&d, &["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "Teste"), ("user.email", "teste@exemplo.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "sem-hooks")] {
        g(&d, &["config", "--local", k, v]);
    }
    std::fs::write(d.join("sub").join("a.txt"), "a").unwrap();
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Início"]);
    // o remoto é uma pasta (o push funciona), mas a URL de busca diz github.com: o "Abrir no GitHub" usa ela
    g(&d, &["remote", "add", "origin", &remoto.to_string_lossy()]);
    g(&d, &["push", "-q", "-u", "origin", "main"]);
    g(&d, &["remote", "set-head", "origin", "main"]);
    g(&d, &["config", "remote.origin.url", "git@github.com:exemplo/projeto.git"]);
    g(&d, &["config", "remote.origin.pushurl", &remoto.to_string_lossy()]);
    g(&d, &["switch", "-q", "-c", "feature"]);
    std::fs::write(d.join("sub").join("b.txt"), "b").unwrap();
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Muda o b", "-m", "Porque sim"]);
    let l = ler_repo_local(&d.join("sub")).unwrap();
    assert_eq!(l.repo, Some(r()));
    assert_eq!((l.remoto.as_str(), l.prefixo.as_str(), l.branch.as_deref(), l.padrao.as_deref()), ("origin", "sub/", Some("feature"), Some("main")));
    assert_eq!((l.a_frente_da_base, l.branch_remota.clone()), (1, None));
    assert!(l.pode_criar_pr());
    assert_eq!(branches_do_remoto(&d, "origin"), vec!["main".to_string()]);
    assert_eq!(commits_para_pr(&d, "origin/main"), vec![("Muda o b".to_string(), "Porque sim".to_string())]);
    // fora de um repositório
    let fora = base.join("fora");
    std::fs::create_dir_all(&fora).unwrap();
    assert_eq!(ler_repo_local(&fora), None);
}
