//! O painel do git (`git_painel.rs`) com o mouse simulado, em repositórios de verdade criados em `target/teste/git-painel`
//! (com `user.name`/`user.email` falsos só do repositório, sem assinatura nem hooks) e um "remoto" que é outro
//! repositório (bare) numa pasta ao lado: push, pull, fetch e publicar sem rede. A busca do repositório para em
//! `target/teste` (`git::comando`), então nada aqui chega ao repositório do código.

use super::testes_arrasto::{caixa, janela_com_ide, preparar, redesenhar};
use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::path::{Path, PathBuf};

/// Roda o git na pasta (a preparação do teste) e devolve a saída; falha o teste se o git falhar.
fn g(dir: &Path, args: &[&str]) -> String {
    let o = git::comando().args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", ":").output().expect("git");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// Uma pasta vazia de teste (recriada).
fn pasta(nome: &str) -> PathBuf {
    let d = git::pasta_de_testes().join("git-painel").join(format!("{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Configuração local do repositório de teste: autor falso, sem assinatura, sem hooks, sem conversão de fim de linha.
fn configurar(d: &Path) {
    for (k, v) in [("user.name", "Teste"), ("user.email", "teste@exemplo.invalid"), ("commit.gpgsign", "false"), ("tag.gpgsign", "false"), ("core.hooksPath", "sem-hooks"), ("core.autocrlf", "false"), ("pull.rebase", "false")] {
        g(d, &["config", "--local", k, v]);
    }
}

/// Um repositório com estes arquivos já no primeiro commit.
fn repo(nome: &str, arquivos: &[(&str, &str)]) -> PathBuf {
    let d = pasta(nome);
    g(&d, &["init", "-q", "-b", "main"]);
    assert!(d.join(".git").is_dir(), "o repositório de teste existe antes de qualquer comando");
    configurar(&d);
    for (a, t) in arquivos {
        std::fs::write(d.join(a), t).unwrap();
    }
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Início"]);
    d
}

fn escrever(d: &Path, a: &str, t: &str) {
    std::fs::write(d.join(a), t).unwrap();
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.to_string()).center();
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn clicar_direito(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.to_string()).center();
    vcx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    vcx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    redesenhar(vcx);
}

/// Abre a IDE na pasta, no painel do git, com tudo lido.
fn abrir_painel<'a>(cx: &'a mut TestAppContext, d: &Path) -> (Entity<Ide>, &'a mut VisualTestContext) {
    preparar(cx);
    let (ide, vcx) = janela_com_ide(cx, d);
    redesenhar(vcx);
    clicar(vcx, "ide-p-alteracoes");
    redesenhar(vcx);
    (ide, vcx)
}

/// Escreve no resumo do commit (clicando nele, como o usuário).
fn escrever_resumo(vcx: &mut VisualTestContext, texto: &str) {
    clicar(vcx, "git-resumo");
    vcx.simulate_input(texto);
    redesenhar(vcx);
}

fn resumo(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> String {
    ide.read_with(vcx, |i, cx| i.texto_do_commit(cx).0)
}

fn erro(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Option<String> {
    ide.read_with(vcx, |i, _| i.gp.erro.as_ref().map(|e| format!("{}\n{}", e.titulo, e.saida)))
}

#[test]
fn selecionar_commitar_e_desfazer() {
    let d = repo("commitar", &[("a.txt", "a\n")]);
    escrever(&d, "a.txt", "a mudado\n");
    escrever(&d, "b.txt", "novo\n");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // ao abrir a aba, com nada no commit, tudo entra (o "todos" vem marcado); o b sai pela caixa dele
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt\nb.txt");
    clicar(vcx, "git-caixa:b.txt");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt");
    let m = ide.read_with(vcx, |i, _| i.git.as_ref().unwrap().mudancas.iter().map(|m| (m.caminho.clone(), m.indice)).collect::<Vec<_>>());
    assert_eq!(m, vec![("a.txt".into(), true), ("b.txt".into(), false)]);
    // sem resumo, ainda não
    assert!(!ide.read_with(vcx, |i, cx| i.pode_commitar(cx)));
    escrever_resumo(vcx, "Muda o a");
    assert!(ide.read_with(vcx, |i, cx| i.pode_commitar(cx)));
    clicar(vcx, "git-commit");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["log", "-1", "--format=%s"]), "Muda o a");
    assert_eq!(g(&d, &["log", "-1", "--format=%an <%ae>"]), "Teste <teste@exemplo.invalid>");
    // o b.txt (fora do commit) continua novo; a caixa esvaziou
    assert_eq!(g(&d, &["status", "--porcelain"]), "?? b.txt");
    assert_eq!(resumo(&ide, vcx), "");
    // o autor aparece (só leitura) e o "Desfazer" do commit feito aqui
    assert_eq!(ide.read_with(vcx, |i, _| i.gp.info.as_ref().and_then(|x| x.autor.clone())), Some("Teste <teste@exemplo.invalid>".into()));
    clicar(vcx, "git-desfazer");
    assert_eq!(g(&d, &["log", "-1", "--format=%s"]), "Início");
    // a mudança volta ao índice e a mensagem volta à caixa
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt");
    assert_eq!(resumo(&ide, vcx), "Muda o a");
}

#[test]
fn ctrl_enter_faz_o_commit_de_todos() {
    let d = repo("ctrl-enter", &[("a.txt", "a\n")]);
    escrever(&d, "a.txt", "a2\n");
    escrever(&d, "novo.txt", "n\n");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // ao abrir a aba, tudo já entrou; o "todos" tira todos e põe de volta
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt\nnovo.txt");
    clicar(vcx, "git-todos");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "");
    clicar(vcx, "git-todos");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt\nnovo.txt");
    escrever_resumo(vcx, "Tudo");
    vcx.simulate_keystrokes("ctrl-enter");
    redesenhar(vcx);
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["log", "-1", "--format=%s"]), "Tudo");
    assert_eq!(g(&d, &["status", "--porcelain"]), "");
    // de novo "selecionar todos" sem nada: nada acontece
    clicar(vcx, "git-todos");
    assert_eq!(g(&d, &["log", "--format=%s"]), "Tudo\nInício");
}

#[test]
fn trocar_e_criar_branch() {
    let d = repo("branches", &[("a.txt", "a\n")]);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    clicar(vcx, "git-branch-botao");
    clicar(vcx, "git-nova-branch");
    assert!(ide.read_with(vcx, |i, _| i.gp.pedido.is_some()));
    vcx.simulate_input("recurso");
    clicar(vcx, "pedido-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["branch", "--show-current"]), "recurso");
    assert_eq!(ide.read_with(vcx, |i, _| i.git.as_ref().and_then(|g| g.branch.clone())), Some("recurso".into()));
    // nome que o git não aceita: o erro aparece e nada muda
    clicar(vcx, "git-branch-botao");
    clicar(vcx, "git-nova-branch");
    vcx.simulate_input("nome ruim..");
    clicar(vcx, "pedido-sim");
    assert!(erro(&ide, vcx).is_some_and(|e| e.contains("nome ruim..")));
    assert_eq!(g(&d, &["branch", "--show-current"]), "recurso");
    // de volta à main pelo seletor
    clicar(vcx, "git-branch-botao");
    clicar(vcx, "git-branch:main");
    assert_eq!(g(&d, &["branch", "--show-current"]), "main");
    // com alterações, a troca pergunta antes (`git_trocar.rs`): levar para a outra branch ou deixar nesta
    g(&d, &["switch", "-q", "recurso"]);
    escrever(&d, "a.txt", "na recurso
");
    g(&d, &["commit", "-q", "-am", "Na recurso"]);
    escrever(&d, "a.txt", "sem commit
");
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    clicar(vcx, "git-branch-botao");
    clicar(vcx, "git-branch:main");
    let pergunta = ide.read_with(vcx, |i, _| i.confirmacao.as_ref().map(|c| (c.botao.clone(), c.outra.as_ref().map(|o| o.0.clone()))));
    assert_eq!(pergunta, Some(("Levar as alterações para main".into(), Some("Deixar em recurso".into()))));
    assert_eq!(g(&d, &["branch", "--show-current"]), "recurso", "nada muda antes da resposta");
    // "Deixar em recurso": um stash marcado com a branch, e a troca
    clicar(vcx, "conf-outra");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["branch", "--show-current"]), "main");
    assert_eq!(g(&d, &["stash", "list", "--format=%s"]), "On recurso: escritorio: deixadas em recurso");
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "a
");
    assert!(vcx.debug_bounds("git-restaurar-deixadas").is_none(), "na main não há nada deixado");
    // de volta à recurso (sem alterações, sem pergunta): "Restaurar as alterações deixadas aqui"
    clicar(vcx, "git-branch-botao");
    clicar(vcx, "git-branch:recurso");
    assert_eq!(g(&d, &["branch", "--show-current"]), "recurso");
    clicar(vcx, "git-restaurar-deixadas");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "sem commit
");
    assert_eq!(g(&d, &["stash", "list"]), "");
    // "Levar": as alterações vão junto (um arquivo novo)
    g(&d, &["checkout", "--", "a.txt"]);
    escrever(&d, "novo.txt", "vai junto
");
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    clicar(vcx, "git-branch-botao");
    clicar(vcx, "git-branch:main");
    clicar(vcx, "conf-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["branch", "--show-current"]), "main");
    assert_eq!(std::fs::read_to_string(d.join("novo.txt")).unwrap(), "vai junto
");
    assert_eq!(g(&d, &["stash", "list"]), "");
    // levar o que bate com a outra branch: troca, e o conflito do pop é avisado (o stash fica na lista)
    escrever(&d, "a.txt", "mudado na main
");
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    clicar(vcx, "git-branch-botao");
    clicar(vcx, "git-branch:recurso");
    clicar(vcx, "conf-sim");
    assert_eq!(g(&d, &["branch", "--show-current"]), "recurso");
    assert!(erro(&ide, vcx).is_some_and(|e| e.contains("deram conflito")), "{:?}", erro(&ide, vcx));
    assert_eq!(g(&d, &["stash", "list", "--format=%s"]), "On main: escritorio: levando para recurso");
}

#[test]
fn publicar_push_buscar_e_pull_com_um_remoto_local() {
    let d = repo("remoto-aqui", &[("a.txt", "a\n")]);
    let remoto = pasta("remoto.git");
    g(&remoto, &["init", "-q", "--bare", "-b", "main"]);
    g(&d, &["remote", "add", "origin", &remoto.to_string_lossy()]);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // sem upstream: Publicar branch
    assert_eq!(ide.read_with(vcx, |i, _| i.sincronia()), Some(git_painel::Sincronia::Publicar("origin".into())));
    clicar(vcx, "git-sinc");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "main"]), "Início");
    assert_eq!(g(&d, &["rev-parse", "--abbrev-ref", "main@{u}"]), "origin/main");
    // um commit novo: Push ↑1 (e o amend avisa que o anterior já foi enviado, mas este não)
    escrever(&d, "a.txt", "a2\n");
    g(&d, &["commit", "-q", "-am", "Segundo"]);
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    assert_eq!(ide.read_with(vcx, |i, _| i.sincronia()), Some(git_painel::Sincronia::Push(1)));
    assert_eq!(ide.read_with(vcx, |i, _| i.gp.info.as_ref().and_then(|x| x.ultimo.as_ref().map(|u| u.enviado))), Some(false));
    clicar(vcx, "git-sinc");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "main"]), "Segundo");
    assert_eq!(ide.read_with(vcx, |i, _| i.gp.info.as_ref().and_then(|x| x.ultimo.as_ref().map(|u| u.enviado))), Some(true));
    // outro clone envia um commit: nada a fazer até buscar; Buscar origin, depois Pull ↓1
    let outro = pasta("outro-clone");
    g(&outro, &["clone", "-q", &remoto.to_string_lossy(), "."]);
    configurar(&outro);
    escrever(&outro, "c.txt", "c\n");
    g(&outro, &["add", "-A"]);
    g(&outro, &["commit", "-q", "-m", "De fora"]);
    g(&outro, &["push", "-q"]);
    assert_eq!(ide.read_with(vcx, |i, _| i.sincronia()), Some(git_painel::Sincronia::Buscar("origin".into())));
    clicar(vcx, "git-sinc");
    assert_eq!(erro(&ide, vcx), None);
    assert!(ide.read_with(vcx, |i, _| i.gp.info.as_ref().is_some_and(|x| x.ultimo_fetch.is_some())));
    assert_eq!(ide.read_with(vcx, |i, _| i.sincronia()), Some(git_painel::Sincronia::Pull(1)));
    clicar(vcx, "git-sinc");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["log", "-1", "--format=%s"]), "De fora");
    assert!(d.join("c.txt").is_file());
    // push recusado (o remoto andou): o erro é legível e oferece o pull
    escrever(&outro, "c.txt", "c2\n");
    g(&outro, &["commit", "-q", "-am", "De fora 2"]);
    g(&outro, &["push", "-q"]);
    escrever(&d, "d.txt", "d\n");
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Daqui"]);
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    clicar(vcx, "git-sinc");
    let e = erro(&ide, vcx).unwrap_or_default();
    assert!(e.contains("Faça Pull antes de enviar") && e.contains("rejected"), "{e}");
    clicar(vcx, "git-erro-acao");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(ide.read_with(vcx, |i, _| i.sincronia()), Some(git_painel::Sincronia::Push(2)));
}

#[test]
fn descartar_pergunta_e_manda_para_a_lixeira() {
    let d = repo("descartar", &[("a.txt", "original\n")]);
    escrever(&d, "a.txt", "estragado\n");
    escrever(&d, "lixo.txt", "lixo\n");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    clicar_direito(vcx, "git-mud:a.txt");
    clicar(vcx, "menu:Descartar alterações…");
    let t = ide.read_with(vcx, |i, _| i.confirmacao.as_ref().map(|c| c.titulo.clone()));
    assert_eq!(t, Some("Descartar as alterações em a.txt?".into()));
    // Cancelar: nada muda
    clicar(vcx, "conf-nao");
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "estragado\n");
    clicar_direito(vcx, "git-mud:a.txt");
    clicar(vcx, "menu:Descartar alterações…");
    clicar(vcx, "conf-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "original\n");
    // o arquivo novo (preparado no commit) vai para a lixeira (a de teste) e sai do índice
    g(&d, &["add", "lixo.txt"]);
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    clicar_direito(vcx, "git-mud:lixo.txt");
    clicar(vcx, "menu:Descartar alterações…");
    clicar(vcx, "conf-sim");
    assert!(!d.join("lixo.txt").exists());
    assert_eq!(g(&d, &["status", "--porcelain"]), "");
    // ignorar pelo menu: entra no .gitignore
    escrever(&d, "x.log", "log\n");
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    clicar_direito(vcx, "git-mud:x.log");
    clicar(vcx, "menu:Ignorar todos os .log");
    assert_eq!(std::fs::read_to_string(d.join(".gitignore")).unwrap(), "*.log\n");
    assert_eq!(g(&d, &["status", "--porcelain"]), "?? .gitignore");
}

#[test]
fn conflito_resolver_e_concluir_o_merge() {
    let d = repo("conflito", &[("a.txt", "base\n")]);
    g(&d, &["switch", "-q", "-c", "outra"]);
    escrever(&d, "a.txt", "outra\n");
    g(&d, &["commit", "-q", "-am", "Na outra"]);
    g(&d, &["switch", "-q", "main"]);
    escrever(&d, "a.txt", "main\n");
    g(&d, &["commit", "-q", "-am", "Na main"]);
    // o merge para em conflito (a preparação, pelo git)
    let o = git::comando().args(["merge", "outra"]).current_dir(&d).env("GIT_EDITOR", ":").output().unwrap();
    assert!(!o.status.success());
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    assert_eq!(ide.read_with(vcx, |i, _| i.gp.info.as_ref().and_then(|x| x.operacao)), Some(crate::ide::git_acoes::Operacao::Merge));
    // com conflito, não dá para concluir; a mensagem do merge já está na caixa
    assert!(!ide.read_with(vcx, |i, cx| i.pode_commitar(cx)));
    assert_eq!(resumo(&ide, vcx), "Merge branch 'outra'");
    // resolve no disco e marca como resolvido (a caixa)
    escrever(&d, "a.txt", "as duas\n");
    clicar(vcx, "git-caixa:a.txt");
    assert!(ide.read_with(vcx, |i, cx| i.pode_commitar(cx)));
    clicar(vcx, "git-commit");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["log", "-1", "--format=%P"]).split(' ').count(), 2, "commit de merge, com dois pais");
    assert_eq!(ide.read_with(vcx, |i, _| i.gp.info.as_ref().and_then(|x| x.operacao)), None);
}

#[test]
fn resolver_conflitos_com_o_claude_manda_a_lista() {
    let d = repo("conflito-claude", &[("a.txt", "base\n"), ("b.txt", "base\n")]);
    g(&d, &["switch", "-q", "-c", "outra"]);
    escrever(&d, "a.txt", "outra\n");
    escrever(&d, "b.txt", "outra\n");
    g(&d, &["commit", "-q", "-am", "Na outra"]);
    g(&d, &["switch", "-q", "main"]);
    escrever(&d, "a.txt", "main\n");
    escrever(&d, "b.txt", "main\n");
    g(&d, &["commit", "-q", "-am", "Na main"]);
    let _ = git::comando().args(["merge", "outra"]).current_dir(&d).env("GIT_EDITOR", ":").output().unwrap();
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // sem a janela principal (nenhuma conversa nativa), um aviso
    clicar(vcx, "git-conflitos-claude");
    assert!(ide.read_with(vcx, |i, _| i.nota.as_ref().is_some_and(|n| n.1)), "o aviso de sem conversa");
    // com ela, o pedido leva a raiz, os arquivos em conflito e a operação
    let pedidos: std::rc::Rc<std::cell::RefCell<Vec<crate::pedir_ao_claude::Pedido>>> = Default::default();
    let guarda = pedidos.clone();
    vcx.update(|_, cx| {
        cx.set_global(crate::pedir_ao_claude::PedirAoClaude(std::rc::Rc::new(move |p, _| {
            guarda.borrow_mut().push(p);
            Ok(())
        })))
    });
    clicar(vcx, "git-conflitos-claude");
    let mut arquivos = match pedidos.borrow().first() {
        Some(crate::pedir_ao_claude::Pedido::Conflitos { raiz, arquivos, operacao }) => {
            assert_eq!((raiz.as_path(), *operacao), (d.as_path(), "merge"));
            arquivos.clone()
        }
        outro => panic!("pedido errado: {outro:?}"),
    };
    arquivos.sort();
    assert_eq!(arquivos, ["a.txt", "b.txt"]);
    assert!(ide.read_with(vcx, |i, _| i.nota.as_ref().is_some_and(|n| !n.1)), "a nota de mandado");
}

#[test]
fn abortar_o_merge() {
    let d = repo("abortar", &[("a.txt", "base\n")]);
    g(&d, &["switch", "-q", "-c", "outra"]);
    escrever(&d, "a.txt", "outra\n");
    g(&d, &["commit", "-q", "-am", "Na outra"]);
    g(&d, &["switch", "-q", "main"]);
    escrever(&d, "a.txt", "main\n");
    g(&d, &["commit", "-q", "-am", "Na main"]);
    let _ = git::comando().args(["merge", "outra"]).current_dir(&d).env("GIT_EDITOR", ":").output().unwrap();
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    clicar(vcx, "git-abortar");
    clicar(vcx, "conf-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "main\n");
    assert_eq!(g(&d, &["status", "--porcelain"]), "");
    assert_eq!(ide.read_with(vcx, |i, _| i.gp.info.as_ref().and_then(|x| x.operacao)), None);
}

#[test]
fn reverter_e_stash_pelo_historico() {
    let d = repo("historico", &[("a.txt", "a\n")]);
    escrever(&d, "a.txt", "b\n");
    g(&d, &["commit", "-q", "-am", "Muda para b"]);
    let sha = g(&d, &["rev-parse", "HEAD"]);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    clicar(vcx, "ide-p-historico");
    clicar_direito(vcx, &format!("commit:{sha}"));
    clicar(vcx, "menu:Reverter este commit…");
    clicar(vcx, "conf-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "a\n");
    assert!(g(&d, &["log", "-1", "--format=%s"]).starts_with("Revert"));
    // guardar alterações (stash) com mensagem e aplicar de volta
    escrever(&d, "a.txt", "guardado\n");
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    clicar(vcx, "git-guardar");
    vcx.simulate_input("meu stash");
    clicar(vcx, "pedido-sim");
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "a\n");
    assert_eq!(g(&d, &["stash", "list", "--format=%s"]), "On main: meu stash");
    clicar(vcx, "git-stashes");
    let nome = ide.read_with(vcx, |i, _| i.gp.info.as_ref().map(|x| x.stashes[0].nome.clone())).unwrap();
    clicar(vcx, &format!("stash-aplicar:{nome}"));
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "guardado\n");
}

#[test]
fn pasta_sem_git_inicia_o_repositorio() {
    let d = pasta("sem-git");
    // a busca do repositório para em target/teste: esta pasta não é de nenhum repositório
    assert!(!git::eh_repo(&d));
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    clicar(vcx, "git-iniciar");
    assert!(d.join(".git").is_dir());
    redesenhar(vcx);
    assert!(ide.read_with(vcx, |i, _| i.git.is_some()));
}

#[test]
fn edicao_da_conversa_abre_o_diff_ou_o_arquivo() {
    let d = repo("diff-conversa", &[("a.txt", "um\n"), ("b.txt", "um\ndois\n")]);
    escrever(&d, "a.txt", "um\nmudou\n");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // com mudança no git: o diff
    ide.update(vcx, |i, cx| i.abrir_diff_ou_caminho("a.txt", Some((2, 1)), cx));
    redesenhar(vcx);
    assert_eq!(ide.read_with(vcx, |i, _| i.ativas[0].clone()).as_deref(), Some("diff::a.txt"));
    // sem mudança: o arquivo (na linha pedida)
    ide.update(vcx, |i, cx| i.abrir_diff_ou_caminho("b.txt", Some((2, 1)), cx));
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    redesenhar(vcx);
    assert_eq!(ide.read_with(vcx, |i, _| i.ativas[0].clone()).as_deref(), Some("arquivo:b.txt"));
}

#[test]
fn ao_abrir_a_aba_a_escolha_feita_fica_e_o_commit_vem_antes_da_lista() {
    let d = repo("escolha-feita", &[("a.txt", "a\n")]);
    escrever(&d, "a.txt", "a2\n");
    escrever(&d, "b.txt", "b\n");
    // só o a já estava no commit (escolha de antes): abrir a aba não muda nada
    g(&d, &["add", "a.txt"]);
    let mut cx = TestAppContext::single();
    let (_ide, vcx) = abrir_painel(&mut cx, &d);
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt");
    // a caixa de commit (resumo até o botão) fica entre o topo e a lista
    let botao = caixa(vcx, "git-commit".into());
    assert!(caixa(vcx, "git-resumo".into()).bottom() <= botao.top());
    assert!(botao.bottom() <= caixa(vcx, "git-todos".into()).top());
    // sair e voltar à aba, com tudo tirado: tudo entra de novo
    clicar(vcx, "git-todos");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt\nb.txt");
    clicar(vcx, "git-todos");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "");
    clicar(vcx, "ide-p-arquivos");
    clicar(vcx, "ide-p-alteracoes");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt\nb.txt");
}

#[test]
fn a_aba_do_arquivo_alterado_tem_a_cor_do_git() {
    let d = repo("aba-cor", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    escrever(&d, "a.txt", "a mudado\n");
    escrever(&d, "novo.txt", "n\n");
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let (ide, vcx) = janela_com_ide(&mut cx, &d);
    redesenhar(vcx);
    for a in ["a.txt", "b.txt", "novo.txt"] {
        super::testes_arrasto::abrir(&ide, vcx, a);
    }
    redesenhar(vcx);
    let tipos = ide.read_with(vcx, |i, _| i.abas.iter().map(|a| (a.caminho.clone(), i.tipo_git_da_aba(a))).collect::<Vec<_>>());
    assert_eq!(tipos, vec![("a.txt".into(), Some(TipoGit::Modificado)), ("b.txt".into(), None), ("novo.txt".into(), Some(TipoGit::Novo))]);
    // o nome está na aba (a cor vem desse estado)
    let id = ide.read_with(vcx, |i, _| i.abas[0].id.clone());
    assert!(vcx.debug_bounds(Box::leak(format!("aba-nome:{id}:0").into_boxed_str())).is_some());
    // depois do commit, a aba volta à cor de sempre
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Tudo"]);
    ide.update(vcx, |i, cx| i.reler_git(cx));
    redesenhar(vcx);
    assert!(ide.read_with(vcx, |i, _| i.abas.iter().all(|a| i.tipo_git_da_aba(a).is_none())));
}

/// Os trechos em cima do diff do arquivo: tirar um só do commit, incluir de volta e descartar um do disco (pergunta).
#[test]
fn trechos_tirar_incluir_e_descartar_um_so() {
    let linhas: String = (1..=30).map(|n| format!("linha {n}\n")).collect();
    let d = repo("trechos", &[("a.txt", &linhas)]);
    let mudado = linhas.replace("linha 2\n", "linha dois\n").replace("linha 28\n", "linha vinte e oito\n");
    escrever(&d, "a.txt", &mudado);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // ao abrir a aba do git, tudo entra no commit
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt");
    ide.update(vcx, |i, cx| i.abrir_diff_ou_caminho("a.txt", None, cx));
    redesenhar(vcx);
    redesenhar(vcx);
    assert!(vcx.debug_bounds("ide-trechos").is_some());
    assert!(vcx.debug_bounds("trecho-tirar:1").is_some() && vcx.debug_bounds("trecho-incluir:0").is_none());
    // tira só o primeiro
    clicar(vcx, "trecho-tirar:0");
    redesenhar(vcx);
    let preparado = g(&d, &["diff", "--cached"]);
    assert!(preparado.contains("linha vinte e oito") && !preparado.contains("linha dois"), "{preparado}");
    // o disco não muda
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), mudado);
    // agora um fora e um dentro
    assert!(vcx.debug_bounds("trecho-incluir:0").is_some() && vcx.debug_bounds("trecho-tirar:0").is_some() && vcx.debug_bounds("trecho-tirar:1").is_none());
    // descartar o de fora pergunta; o arquivo volta só nesse trecho
    clicar(vcx, "trecho-descartar:0");
    assert!(ide.read_with(vcx, |i, _| i.confirmacao.is_some()));
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    let agora = std::fs::read_to_string(d.join("a.txt")).unwrap();
    assert!(agora.contains("linha 2\n") && agora.contains("linha vinte e oito\n"), "{agora}");
    // incluir de volta: com o trecho descartado, só o outro, já no commit
    assert!(vcx.debug_bounds("trecho-incluir:0").is_none());
    assert_eq!(g(&d, &["diff", "--name-only"]), "");
}
