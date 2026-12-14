//! A aba GitHub e o GitHub do painel do git com o mouse simulado, num repositório de verdade em `target/teste` cujo
//! `origin` diz github.com (só a URL de busca: o push vai para um repositório bare numa pasta ao lado) e com o `gh`
//! falso (`ide/github/testes.rs`): nada chega à rede nem à conta do usuário. Os endereços "abertos no navegador"
//! ficam anotados (`links_ui::ABERTOS_NO_TESTE`).

use super::super::testes_arrasto::{abrir, caixa, janela_com_ide, preparar, redesenhar};
use super::*;
use crate::ide::github::testes::GhFalso;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::path::{Path, PathBuf};

fn g(dir: &Path, args: &[&str]) -> String {
    let o = git::comando().args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", ":").output().expect("git");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// Um repositório com um commit, publicado num bare ao lado; o `origin` diz github.com/exemplo/projeto (com `url`).
fn repo(nome: &str, url: &str) -> (PathBuf, PathBuf) {
    let base = git::pasta_de_testes().join("github-aba").join(format!("{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (d, bare) = (base.join("trabalho"), base.join("remoto.git"));
    std::fs::create_dir_all(&d).unwrap();
    g(&base, &["init", "-q", "--bare", "-b", "main", "remoto.git"]);
    g(&d, &["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "Teste"), ("user.email", "teste@exemplo.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "sem-hooks"), ("core.autocrlf", "false")] {
        g(&d, &["config", "--local", k, v]);
    }
    std::fs::write(d.join("a.txt"), "um\ndois\ntrês\n").unwrap();
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Início"]);
    let b = bare.to_string_lossy().to_string();
    g(&d, &["remote", "add", "origin", &b]);
    g(&d, &["push", "-q", "-u", "origin", "main"]);
    g(&d, &["remote", "set-head", "origin", "main"]);
    // a busca diria github.com (nunca usada aqui); o push vai para o bare
    g(&d, &["config", "remote.origin.url", url]);
    g(&d, &["config", "remote.origin.pushurl", &b]);
    (d, bare)
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.to_string()).center();
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

/// O botão que abre um menu no apertar (o menu do merge, o "Abrir no GitHub").
fn apertar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.to_string()).center();
    vcx.simulate_mouse_down(p, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
    redesenhar(vcx);
}

fn existe(vcx: &mut VisualTestContext, seletor: &'static str) -> bool {
    vcx.debug_bounds(seletor).is_some()
}

fn escrever(vcx: &mut VisualTestContext, seletor: &str, texto: &str) {
    clicar(vcx, seletor);
    vcx.simulate_input(texto);
    redesenhar(vcx);
}

fn abertos() -> Vec<String> {
    crate::links_ui::ABERTOS_NO_TESTE.with(|a| a.borrow().clone())
}

/// A IDE no painel do git, com o `gh` falso.
fn abrir_painel<'a>(cx: &'a mut TestAppContext, d: &Path, f: Option<&GhFalso>) -> (Entity<Ide>, &'a mut VisualTestContext) {
    preparar(cx);
    let (ide, vcx) = janela_com_ide(cx, d);
    let gh = f.map(|f| f.gh.clone());
    ide.update(vcx, |i, _| i.usar_gh_de_teste(gh));
    redesenhar(vcx);
    clicar(vcx, "ide-p-alteracoes");
    redesenhar(vcx);
    (ide, vcx)
}

const PRS: &str = r#"[{"number":12,"title":"Novo login","author":{"login":"ana-teste"},"headRefName":"feature/login","baseRefName":"main","isDraft":true,"state":"OPEN","updatedAt":"2026-12-01T10:00:00Z","url":"https://github.com/exemplo/projeto/pull/12"},
 {"number":9,"title":"Arruma o build","author":{"login":"bruno-teste"},"headRefName":"fix","baseRefName":"main","isDraft":false,"state":"OPEN","updatedAt":"2026-11-01T10:00:00Z","url":"https://github.com/exemplo/projeto/pull/9"}]"#;

const PR: &str = r#"{"number":12,"title":"Novo login","author":{"login":"ana-teste"},"headRefName":"feature/login","baseRefName":"main","isDraft":true,"state":"OPEN",
 "body":"Troca o **login**.\n\n- um\n- dois","url":"https://github.com/exemplo/projeto/pull/12","createdAt":"2026-12-01T10:00:00Z",
 "comments":[{"author":{"login":"bruno-teste"},"body":"Bom!","createdAt":"2026-12-02T10:00:00Z"}],
 "reviews":[{"author":{"login":"bruno-teste"},"body":"","state":"APPROVED","submittedAt":"2026-12-02T11:00:00Z"}],
 "additions":3,"deletions":1,"changedFiles":2,"mergeable":"MERGEABLE","reviewDecision":"APPROVED"}"#;

const CHECKS: &str = r#"[{"name":"build","bucket":"pass","link":"https://github.com/exemplo/projeto/actions/runs/111/job/1","workflow":"CI"},
 {"name":"testes","bucket":"fail","link":"https://github.com/exemplo/projeto/actions/runs/333/job/2","workflow":"CI","description":"2 falharam"}]"#;

const DIFF: &str = "diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n um\n-dois\n+DOIS\ndiff --git a/b.rs b/b.rs\nnew file mode 100644\n--- /dev/null\n+++ b/b.rs\n@@ -0,0 +1,2 @@\n+fn main() {}\n+// novo\n";

fn com_prs(f: &GhFalso) {
    f.responder("pr-list", PRS);
    f.responder("pr-view", PR);
    f.responder("pr-checks", CHECKS);
    f.codigo("pr-checks", 1);
    f.responder("pr-diff", DIFF);
}

fn chamadas_de(f: &GhFalso, prefixo: &str) -> Vec<String> {
    f.chamadas().into_iter().filter(|c| c.starts_with(prefixo)).collect()
}

#[test]
fn nada_roda_sozinho_e_a_aba_lista_os_prs() {
    let (d, _) = repo("lista", "https://github.com/exemplo/projeto.git");
    let f = GhFalso::novo("aba-lista");
    com_prs(&f);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d, Some(&f));
    // o painel do git mostra o GitHub (o remoto é do github.com), mas nada foi pedido ao gh
    for _ in 0..3 {
        redesenhar(vcx);
    }
    assert!(existe(vcx, "gh-abrir") && existe(vcx, "gh-checks"));
    assert_eq!(f.chamadas(), Vec::<String>::new(), "o gh não roda sem um clique");
    assert_eq!(ide.read_with(vcx, |i, _| i.repo_github().map(|r| r.completo())), Some("exemplo/projeto".into()));
    // o botão GitHub abre a aba e busca os abertos
    clicar(vcx, "gh-abrir");
    assert!(ide.read_with(vcx, |i, _| i.abas.iter().any(|a| a.id == ID_ABA)));
    assert_eq!(chamadas_de(&f, "pr list").len(), 1);
    assert!(f.chamadas()[0].contains("--state open"), "{:?}", f.chamadas());
    assert!(existe(vcx, "gh-pr:12") && existe(vcx, "gh-pr:9"));
    // outro filtro busca; voltar ao de antes usa o que já veio; Atualizar busca de novo
    clicar(vcx, "gh-filtro:revisao");
    assert!(f.chamadas().last().unwrap().contains("--search review-requested:@me"));
    clicar(vcx, "gh-filtro:abertos");
    assert_eq!(chamadas_de(&f, "pr list").len(), 2);
    clicar(vcx, "gh-atualizar");
    assert_eq!(chamadas_de(&f, "pr list").len(), 3);
    // o detalhe: a descrição, as revisões, os comentários e os checks
    clicar(vcx, "gh-pr:12");
    assert!(f.chamadas().iter().any(|c| c.starts_with("pr view 12 -R exemplo/projeto --json")));
    assert!(f.chamadas().iter().any(|c| c.starts_with("pr checks 12 -R exemplo/projeto --json")));
    let (titulo, comentarios, checks) = ide.read_with(vcx, |i, _| {
        let p = i.gh.pr.get(&12).and_then(Carga::pronto).cloned().unwrap();
        let c = i.gh.checks_pr.get(&12).and_then(Carga::pronto).cloned().unwrap();
        (p.titulo, p.comentarios.len(), c.len())
    });
    assert_eq!((titulo.as_str(), comentarios, checks), ("Novo login", 1, 2));
    assert!(existe(vcx, "gh-comentario") && existe(vcx, "gh-pronto") && existe(vcx, "gh-merge"));
    // os arquivos mudados no componente de diff (só ao clicar)
    assert!(chamadas_de(&f, "pr diff").is_empty());
    clicar(vcx, "gh-parte:arquivos");
    assert_eq!(chamadas_de(&f, "pr diff"), vec!["pr diff 12 -R exemplo/projeto --color never".to_string()]);
    assert!(existe(vcx, "gh-diff"));
    clicar(vcx, "gh-parte:checks");
    assert!(existe(vcx, "gh-check-log:pr:1"));
    clicar(vcx, "gh-parte:conversa");
    // trocar para a branch e abrir no site
    clicar(vcx, "gh-checkout");
    assert_eq!(chamadas_de(&f, "pr checkout"), vec!["pr checkout 12 -R exemplo/projeto".to_string()]);
    clicar(vcx, "gh-abrir-site");
    assert_eq!(abertos().last().map(String::as_str), Some("https://github.com/exemplo/projeto/pull/12"));
}

#[test]
fn comentar_aprovar_merge_fechar_e_pronto() {
    let (d, _) = repo("acoes", "git@github.com:exemplo/projeto.git");
    let f = GhFalso::novo("aba-acoes");
    com_prs(&f);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d, Some(&f));
    clicar(vcx, "gh-abrir");
    clicar(vcx, "gh-pr:12");
    // sem texto, pedir mudanças e comentar não fazem nada
    clicar(vcx, "gh-comentar");
    clicar(vcx, "gh-pedir-mudancas");
    assert!(chamadas_de(&f, "pr comment").is_empty() && chamadas_de(&f, "pr review").is_empty());
    escrever(vcx, "gh-comentario", "Ficou bom, só um detalhe");
    clicar(vcx, "gh-comentar");
    assert_eq!(chamadas_de(&f, "pr comment"), vec!["pr comment 12 -R exemplo/projeto --body-file -".to_string()]);
    assert_eq!(f.entrada("pr-comment").trim_end(), "Ficou bom, só um detalhe");
    // a caixa esvaziou e o detalhe foi relido
    assert_eq!(ide.read_with(vcx, |i, cx| i.texto_do_comentario(cx)), "");
    assert_eq!(chamadas_de(&f, "pr view").len(), 2);
    clicar(vcx, "gh-aprovar");
    assert_eq!(chamadas_de(&f, "pr review"), vec!["pr review 12 -R exemplo/projeto --approve --body-file -".to_string()]);
    escrever(vcx, "gh-comentario", "Falta o teste");
    clicar(vcx, "gh-pedir-mudancas");
    assert_eq!(chamadas_de(&f, "pr review").last().map(String::as_str), Some("pr review 12 -R exemplo/projeto --request-changes --body-file -"));
    assert_eq!(f.entrada("pr-review").trim_end(), "Falta o teste");
    // merge: o jeito no menu e a confirmação antes
    apertar(vcx, "gh-merge");
    clicar(vcx, "menu:Squash e merge");
    assert!(chamadas_de(&f, "pr merge").is_empty(), "pergunta antes");
    clicar(vcx, "conf-sim");
    assert_eq!(chamadas_de(&f, "pr merge"), vec!["pr merge 12 -R exemplo/projeto --squash".to_string()]);
    // desistir da confirmação não faz o merge
    apertar(vcx, "gh-merge");
    clicar(vcx, "menu:Rebase e merge");
    clicar(vcx, "conf-nao");
    assert_eq!(chamadas_de(&f, "pr merge").len(), 1);
    clicar(vcx, "gh-pronto");
    assert_eq!(chamadas_de(&f, "pr ready"), vec!["pr ready 12 -R exemplo/projeto".to_string()]);
    clicar(vcx, "gh-fechar");
    assert_eq!(chamadas_de(&f, "pr close"), vec!["pr close 12 -R exemplo/projeto".to_string()]);
    // um erro do gh aparece com o título e a saída
    f.falhar("pr-merge", "GraphQL: Pull request is not mergeable");
    apertar(vcx, "gh-merge");
    clicar(vcx, "menu:Merge commit");
    clicar(vcx, "conf-sim");
    assert!(existe(vcx, "gh-erro"));
    assert!(ide.read_with(vcx, |i, _| i.gh.erro.as_ref().is_some_and(|e| e.saida.contains("not mergeable"))));
}

#[test]
fn sem_gh_so_o_link_para_instalar() {
    let (d, _) = repo("sem-gh", "https://github.com/exemplo/projeto");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d, None);
    clicar(vcx, "gh-abrir");
    assert!(existe(vcx, "gh-instalar"));
    assert!(!existe(vcx, "gh-secao-prs"));
    assert!(ide.read_with(vcx, |i, _| i.gh.prs.is_empty()));
    clicar(vcx, "gh-instalar");
    assert_eq!(abertos().last().map(String::as_str), Some(gh::PAGINA_DO_GH));
    // os checks também só mostram o aviso
    clicar(vcx, "gh-checks");
    assert!(ide.read_with(vcx, |i, _| i.gh.checks.is_none()));
}

#[test]
fn sem_login_diz_para_rodar_gh_auth_login() {
    let (d, _) = repo("sem-login", "https://github.com/exemplo/projeto.git");
    let f = GhFalso::novo("aba-sem-login");
    f.falhar("pr-list", "To get started with GitHub CLI, please run:  gh auth login");
    f.codigo("pr-list", 4);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d, Some(&f));
    clicar(vcx, "gh-abrir");
    assert!(existe(vcx, "gh-lista-erro"));
    let tipo = ide.read_with(vcx, |i, _| match i.gh.prs.get(&FiltroPr::Abertos) {
        Some(Carga::Erro(e)) => Some(e.tipo),
        _ => None,
    });
    assert_eq!(tipo, Some(TipoFalhaGh::SemLogin));
}

#[test]
fn issues_criar_comentar_fechar_e_trabalhar() {
    let (d, _) = repo("issues", "https://github.com/exemplo/projeto.git");
    let f = GhFalso::novo("aba-issues");
    f.responder("issue-list", r#"[{"number":3,"title":"Falha ao abrir","author":{"login":"ana-teste"},"state":"OPEN","labels":[{"name":"bug"}]}]"#);
    f.responder("issue-view", r#"{"number":3,"title":"Falha ao abrir","author":{"login":"ana-teste"},"state":"OPEN","body":"Ao abrir, **falha**.","comments":[{"author":{"login":"bruno-teste"},"body":"Vejo aqui também"}]}"#);
    f.responder("issue-create", "https://github.com/exemplo/projeto/issues/4\n");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d, Some(&f));
    clicar(vcx, "gh-abrir");
    clicar(vcx, "gh-secao-issues");
    assert_eq!(chamadas_de(&f, "issue list").len(), 1);
    clicar(vcx, "gh-filtro:atribuidas");
    assert!(f.chamadas().last().unwrap().contains("--assignee @me"));
    clicar(vcx, "gh-filtro:abertas");
    clicar(vcx, "gh-issue:3");
    assert!(f.chamadas().iter().any(|c| c.starts_with("issue view 3 -R exemplo/projeto --json")));
    escrever(vcx, "gh-comentario", "Consegui repetir");
    clicar(vcx, "gh-comentar");
    assert_eq!(chamadas_de(&f, "issue comment"), vec!["issue comment 3 -R exemplo/projeto --body-file -".to_string()]);
    assert_eq!(f.entrada("issue-comment").trim_end(), "Consegui repetir");
    clicar(vcx, "gh-fechar");
    assert_eq!(chamadas_de(&f, "issue close"), vec!["issue close 3 -R exemplo/projeto".to_string()]);
    // trabalhar: a branch com o número e o título, pelo gh issue develop
    clicar(vcx, "gh-trabalhar");
    assert_eq!(chamadas_de(&f, "issue develop"), vec!["issue develop 3 -R exemplo/projeto --name 3-falha-ao-abrir --checkout".to_string()]);
    // criar: o título, a descrição pela entrada e os rótulos
    clicar(vcx, "gh-nova-issue");
    // (o gh falso anota os argumentos na página de código do console: o título fica em ASCII)
    escrever(vcx, "gh-issue-titulo", "Botao some");
    escrever(vcx, "gh-issue-corpo", "Some ao clicar (ação)");
    escrever(vcx, "gh-issue-rotulos", "bug, interface");
    clicar(vcx, "gh-criar-issue");
    assert_eq!(chamadas_de(&f, "issue create"), vec!["issue create -R exemplo/projeto --title Botao some --body-file - --label bug --label interface".to_string()]);
    assert_eq!(f.entrada("issue-create").trim_end(), "Some ao clicar (ação)");
    assert!(ide.read_with(vcx, |i, _| i.gh.aberto.is_none() && i.gh.nova_issue.is_none()));
}

#[test]
fn checks_da_branch_log_e_rodar_de_novo() {
    let (d, _) = repo("checks", "https://github.com/exemplo/projeto.git");
    let f = GhFalso::novo("aba-checks");
    f.responder("pr-checks", CHECKS);
    f.codigo("pr-checks", 1);
    f.responder("run-view", "testes\tRodar\t2026-12-01 erro: 2 testes falharam\n");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d, Some(&f));
    assert!(f.chamadas().is_empty());
    clicar(vcx, "gh-checks-atualizar");
    assert_eq!(chamadas_de(&f, "pr checks"), vec!["pr checks main -R exemplo/projeto --json name,state,bucket,link,workflow,description".to_string()]);
    assert_eq!(ide.read_with(vcx, |i, _| i.gh.checks.as_ref().and_then(Carga::pronto).and_then(|c| c.resumo())), Some(gh::EstadoCheck::Falhou));
    assert!(existe(vcx, "gh-checks-lista"));
    // o clique no indicador fecha e abre a lista, sem buscar de novo
    clicar(vcx, "gh-checks");
    assert!(!existe(vcx, "gh-checks-lista"));
    clicar(vcx, "gh-checks");
    assert_eq!(chamadas_de(&f, "pr checks").len(), 1);
    // o log da falha numa aba de texto
    clicar(vcx, "gh-check-log:lado:1");
    assert_eq!(chamadas_de(&f, "run view"), vec!["run view 333 -R exemplo/projeto --log-failed".to_string()]);
    let log = ide.read_with(vcx, |i, cx| {
        i.abas.iter().find(|a| a.id == "github-log:333").and_then(|a| match &a.vista {
            Vista::GitHub(ConteudoGitHub::Log(ed)) => Some(ed.read(cx).value().to_string()),
            _ => None,
        })
    });
    assert!(log.is_some_and(|l| l.contains("2 testes falharam")));
    assert!(existe(vcx, "gh-log"));
    // rodar de novo pergunta antes (só os que falharam)
    clicar(vcx, "ide-p-alteracoes");
    clicar(vcx, "gh-check-rodar:lado:1");
    assert!(chamadas_de(&f, "run rerun").is_empty());
    clicar(vcx, "conf-sim");
    assert_eq!(chamadas_de(&f, "run rerun"), vec!["run rerun 333 -R exemplo/projeto --failed".to_string()]);
    // abrir no navegador
    clicar(vcx, "gh-check-abrir:lado:0");
    assert_eq!(abertos().last().map(String::as_str), Some("https://github.com/exemplo/projeto/actions/runs/111/job/1"));
    // a aba de log fecha sem ir para "reabrir aba fechada" e nenhuma aba do GitHub é guardada
    ide.update(vcx, |i, cx| {
        let k = i.abas.iter().position(|a| a.id == "github-log:333").unwrap();
        i.fechar_aba(k, false, 0., 0., cx);
    });
    assert!(ide.read_with(vcx, |i, _| i.fechadas.is_empty() && !i.abas.iter().any(|a| a.id.starts_with("github-log:"))));
}

#[test]
fn criar_pull_request_publicando_a_branch() {
    let (d, bare) = repo("criar-pr", "https://github.com/exemplo/projeto.git");
    g(&d, &["switch", "-q", "-c", "feature/login"]);
    std::fs::write(d.join("b.txt"), "b\n").unwrap();
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Arruma o login", "-m", "Usa o novo formulário."]);
    let f = GhFalso::novo("aba-criar-pr");
    f.responder("pr-create", "https://github.com/exemplo/projeto/pull/13\n");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d, Some(&f));
    // a branch está à frente da base: o botão aparece
    assert!(existe(vcx, "gh-criar-pr"));
    clicar(vcx, "gh-criar-pr");
    redesenhar(vcx);
    // a base padrão já escolhida e o título e a descrição do commit (tudo local: o gh não foi chamado)
    assert!(f.chamadas().is_empty(), "{:?}", f.chamadas());
    let (base, titulo, corpo) = ide.read_with(vcx, |i, cx| {
        let fp = i.gh.form_pr.as_ref().unwrap();
        (fp.base.clone(), fp.titulo.as_ref().unwrap().read(cx).value().to_string(), fp.corpo.as_ref().unwrap().read(cx).value().to_string())
    });
    assert_eq!((base.as_deref(), titulo.as_str(), corpo.as_str()), (Some("main"), "Arruma o login", "Usa o novo formulário."));
    clicar(vcx, "gh-pr-rascunho");
    clicar(vcx, "gh-pr-enviar");
    // publicou antes e criou
    assert!(!g(&bare, &["rev-parse", "refs/heads/feature/login"]).is_empty());
    assert_eq!(chamadas_de(&f, "pr create"), vec!["pr create -R exemplo/projeto --title Arruma o login --body-file - --base main --head feature/login --draft".to_string()]);
    assert_eq!(f.entrada("pr-create").trim_end(), "Usa o novo formulário.");
    assert!(ide.read_with(vcx, |i, _| i.gh.form_pr.is_none()));
    // publicada, o upstream existe (o git foi relido)
    assert_eq!(g(&d, &["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/feature/login");
}

#[test]
fn abrir_no_github_pelos_menus() {
    let (d, _) = repo("abrir", "git@github.com:exemplo/projeto.git");
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("src").join("lib.rs"), "fn a() {}\nfn b() {}\n").unwrap();
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Lib"]);
    g(&d, &["push", "-q", "origin", "main"]);
    let sha = g(&d, &["rev-parse", "HEAD"]);
    let mut cx = TestAppContext::single();
    // sem o gh: só montar a URL
    let (ide, vcx) = abrir_painel(&mut cx, &d, None);
    redesenhar(vcx);
    // o botão GitHub é dividido: o "abrir no GitHub" colado à direita dele, antes dos checks
    let (gh, seta, checks) = (vcx.debug_bounds("gh-abrir").unwrap(), vcx.debug_bounds("gh-abrir-no-github").unwrap(), vcx.debug_bounds("gh-checks").unwrap());
    assert!((f32::from(seta.origin.x) - f32::from(gh.origin.x + gh.size.width)).abs() < 1.5, "{gh:?} {seta:?}");
    assert_eq!((seta.origin.y, seta.size.height), (gh.origin.y, gh.size.height));
    assert!(seta.origin.x + seta.size.width < checks.origin.x);
    // o painel: o repositório e a branch
    apertar(vcx, "gh-abrir-no-github");
    clicar(vcx, "menu:O repositório");
    assert_eq!(abertos().last().map(String::as_str), Some("https://github.com/exemplo/projeto"));
    apertar(vcx, "gh-abrir-no-github");
    clicar(vcx, "menu:A branch main");
    assert_eq!(abertos().last().map(String::as_str), Some("https://github.com/exemplo/projeto/tree/main"));
    // um commit do Histórico
    let commit = git::historico(&d).1.into_iter().find(|c| c.sha == sha).unwrap();
    ide.update(vcx, |i, cx| i.menu_commit(commit, 10., 10., cx));
    redesenhar(vcx);
    clicar(vcx, "menu:Abrir no GitHub");
    assert_eq!(abertos().last().cloned(), Some(format!("https://github.com/exemplo/projeto/commit/{sha}")));
    // o arquivo na árvore e no editor (na linha do cursor)
    ide.update(vcx, |i, cx| i.menu_arquivos(vec!["src/lib.rs".into()], 10., 10., true, cx));
    redesenhar(vcx);
    clicar(vcx, "menu:Abrir no GitHub");
    assert_eq!(abertos().last().map(String::as_str), Some("https://github.com/exemplo/projeto/blob/main/src/lib.rs"));
    abrir(&ide, vcx, "src/lib.rs");
    redesenhar(vcx);
    ide.update(vcx, |i, cx| i.menu_editor(10., 10., cx));
    redesenhar(vcx);
    clicar(vcx, "menu:Abrir no GitHub");
    assert_eq!(abertos().last().map(String::as_str), Some("https://github.com/exemplo/projeto/blob/main/src/lib.rs#L1"));
}

#[test]
fn outro_host_nao_mostra_o_github() {
    let (d, _) = repo("outro-host", "https://gitlab.com/exemplo/projeto.git");
    let f = GhFalso::novo("aba-outro-host");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d, Some(&f));
    redesenhar(vcx);
    assert!(!existe(vcx, "gh-abrir") && !existe(vcx, "gh-criar-pr"));
    let sha = g(&d, &["rev-parse", "HEAD"]);
    let commit = git::historico(&d).1.into_iter().find(|c| c.sha == sha).unwrap();
    ide.update(vcx, |i, cx| i.menu_commit(commit, 10., 10., cx));
    redesenhar(vcx);
    assert!(!existe(vcx, "menu:Abrir no GitHub"));
    assert!(f.chamadas().is_empty());
}
