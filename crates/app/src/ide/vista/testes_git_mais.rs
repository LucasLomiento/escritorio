//! O git do dia a dia que entrou depois do painel, com o mouse simulado e repositórios de verdade em
//! `target/teste/git-mais` (autor falso, sem assinatura nem hooks, só no repositório) e um "remoto" bare numa pasta ao
//! lado, sem rede: push forçado (com a segunda confirmação na branch padrão e a proteção do `--force-with-lease`),
//! apagar a branch do remoto, os remotos, as tags, a seleção de vários arquivos e os ícones das abas do lado.

use super::testes_arrasto::{caixa, janela_com_ide, preparar, redesenhar};
use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::path::{Path, PathBuf};

fn g(dir: &Path, args: &[&str]) -> String {
    let o = git::comando().args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", ":").output().expect("git");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn pasta(nome: &str) -> PathBuf {
    let d = git::pasta_de_testes().join("git-mais").join(format!("{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn configurar(d: &Path) {
    for (k, v) in [("user.name", "Teste"), ("user.email", "teste@exemplo.invalid"), ("commit.gpgsign", "false"), ("tag.gpgsign", "false"), ("core.hooksPath", "sem-hooks"), ("core.autocrlf", "false"), ("pull.rebase", "false")] {
        g(d, &["config", "--local", k, v]);
    }
}

fn escrever(d: &Path, a: &str, t: &str) {
    std::fs::write(d.join(a), t).unwrap();
}

/// Um repositório com um commit e um remoto bare ao lado (`origin`), com a main já publicada.
fn repo_com_remoto(nome: &str) -> (PathBuf, PathBuf) {
    let d = pasta(nome);
    g(&d, &["init", "-q", "-b", "main"]);
    configurar(&d);
    escrever(&d, "a.txt", "a\n");
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Início"]);
    let remoto = pasta(&format!("{nome}-remoto.git"));
    g(&remoto, &["init", "-q", "--bare", "-b", "main"]);
    g(&d, &["remote", "add", "origin", &remoto.to_string_lossy()]);
    g(&d, &["push", "-q", "-u", "origin", "main"]);
    (d, remoto)
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    clicar_com(vcx, seletor, Modifiers::none());
}

fn clicar_com(vcx: &mut VisualTestContext, seletor: &str, m: Modifiers) {
    let p = caixa(vcx, seletor.to_string()).center();
    vcx.simulate_click(p, m);
    redesenhar(vcx);
}

fn clicar_direito(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.to_string()).center();
    vcx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    vcx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    redesenhar(vcx);
}

fn tem(vcx: &mut VisualTestContext, seletor: &str) -> bool {
    let s: &'static str = Box::leak(seletor.to_string().into_boxed_str());
    vcx.debug_bounds(s).is_some()
}

fn abrir_painel<'a>(cx: &'a mut TestAppContext, d: &Path) -> (Entity<Ide>, &'a mut VisualTestContext) {
    preparar(cx);
    let (ide, vcx) = janela_com_ide(cx, d);
    redesenhar(vcx);
    clicar(vcx, "ide-p-alteracoes");
    redesenhar(vcx);
    (ide, vcx)
}

fn erro(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Option<String> {
    ide.read_with(vcx, |i, _| i.gp.erro.as_ref().map(|e| format!("{}\n{}", e.titulo, e.saida)))
}

fn titulo_da_confirmacao(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Option<String> {
    ide.read_with(vcx, |i, _| i.confirmacao.as_ref().map(|c| c.titulo.clone()))
}

/// Relê tudo (depois de mexer no repositório pelo git da preparação).
fn reler(ide: &Entity<Ide>, vcx: &mut VisualTestContext) {
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
}

/// Escreve num campo do formulário (o valor inteiro, como colar por cima do que havia).
fn preencher(ide: &Entity<Ide>, vcx: &mut VisualTestContext, campo: usize, valor: &str) {
    let c = ide.read_with(vcx, |i, _| i.gp.extra.formulario.as_ref().map(|f| f.campos[campo].campo.clone())).expect("o formulário está aberto");
    let v = valor.to_string();
    vcx.update(|w, cx| c.update(cx, |c, cx| c.set_value(v, w, cx)));
    redesenhar(vcx);
}

#[test]
fn push_forcado_com_lease_e_a_branch_padrao() {
    let (d, remoto) = repo_com_remoto("forcar");
    g(&d, &["switch", "-q", "-c", "recurso"]);
    escrever(&d, "b.txt", "b\n");
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Recurso"]);
    g(&d, &["push", "-q", "-u", "origin", "recurso"]);
    // o commit enviado é refeito aqui (amend): os dois lados andaram
    g(&d, &["commit", "-q", "--amend", "-m", "Recurso refeito"]);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    assert_eq!(ide.read_with(vcx, |i, _| i.git.as_ref().map(|g| (g.a_frente, g.atras))), Some((Some(1), Some(1))));
    // o "…" do topo: Push forçado… pergunta antes (e Cancelar não faz nada)
    clicar(vcx, "git-mais-topo");
    clicar(vcx, "menu:Push forçado (--force-with-lease)…");
    assert_eq!(titulo_da_confirmacao(&ide, vcx), Some("Push forçado para origin/recurso?".into()));
    clicar(vcx, "conf-nao");
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "recurso"]), "Recurso");
    clicar(vcx, "git-mais-topo");
    clicar(vcx, "menu:Push forçado (--force-with-lease)…");
    clicar(vcx, "conf-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "recurso"]), "Recurso refeito");
    assert_eq!(ide.read_with(vcx, |i, _| i.git.as_ref().map(|g| (g.a_frente, g.atras))), Some((Some(0), Some(0))));
    // a lease: outro clone enviou depois da última busca daqui; o forçado é recusado e nada se perde
    let outro = pasta("forcar-outro");
    g(&outro, &["clone", "-q", "-b", "recurso", &remoto.to_string_lossy(), "."]);
    configurar(&outro);
    escrever(&outro, "c.txt", "c\n");
    g(&outro, &["add", "-A"]);
    g(&outro, &["commit", "-q", "-m", "De fora"]);
    g(&outro, &["push", "-q"]);
    g(&d, &["commit", "-q", "--amend", "-m", "Recurso refeito de novo"]);
    reler(&ide, vcx);
    clicar(vcx, "git-mais-topo");
    clicar(vcx, "menu:Push forçado (--force-with-lease)…");
    clicar(vcx, "conf-sim");
    assert!(erro(&ide, vcx).is_some_and(|e| e.contains("stale info") || e.contains("rejected")), "{:?}", erro(&ide, vcx));
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "recurso"]), "De fora");
    // na branch padrão, uma segunda confirmação
    g(&d, &["switch", "-q", "main"]);
    g(&d, &["commit", "-q", "--amend", "-m", "Início refeito"]);
    reler(&ide, vcx);
    clicar(vcx, "git-mais-topo");
    clicar(vcx, "menu:Push forçado (--force-with-lease)…");
    clicar(vcx, "conf-sim");
    assert_eq!(titulo_da_confirmacao(&ide, vcx), Some("main é a branch padrão do repositório. Forçar o push mesmo assim?".into()));
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "main"]), "Início", "nada foi enviado antes da segunda resposta");
    clicar(vcx, "conf-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "main"]), "Início refeito");
}

#[test]
fn push_recusado_por_divergencia_oferece_o_forcado() {
    let (d, remoto) = repo_com_remoto("divergiu");
    // outro clone envia um commit; o objeto dele chega aqui sem mexer no origin/main (buscado pelo caminho, para outra
    // ref): o push comum é recusado como non-fast-forward
    let outro = pasta("divergiu-outro");
    g(&outro, &["clone", "-q", &remoto.to_string_lossy(), "."]);
    configurar(&outro);
    escrever(&outro, "x.txt", "x
");
    g(&outro, &["add", "-A"]);
    g(&outro, &["commit", "-q", "-m", "De fora"]);
    g(&outro, &["push", "-q"]);
    g(&d, &["fetch", "-q", &remoto.to_string_lossy(), "main:refs/teste/de-fora"]);
    escrever(&d, "a.txt", "daqui
");
    g(&d, &["commit", "-q", "-am", "Daqui"]);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    assert_eq!(ide.read_with(vcx, |i, _| i.sincronia()), Some(git_painel::Sincronia::Push(1)));
    clicar(vcx, "git-sinc");
    let e = erro(&ide, vcx).unwrap_or_default();
    assert!(e.contains("non-fast-forward"), "{e}");
    // o erro oferece o pull e o push forçado; o forçado pergunta (e, na main, de novo)
    assert!(tem(vcx, "git-erro-acao") && tem(vcx, "git-erro-outra"));
    clicar(vcx, "git-erro-outra");
    assert_eq!(titulo_da_confirmacao(&ide, vcx), Some("Push forçado para origin/main?".into()));
    clicar(vcx, "conf-sim");
    clicar(vcx, "conf-sim");
    // a lease protege: a última busca daqui não viu o commit de fora, então nada é sobrescrito
    let e = erro(&ide, vcx).unwrap_or_default();
    assert!(e.contains("stale info"), "{e}");
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "main"]), "De fora");
    // depois de buscar (os dois lados andaram: ↑1 ↓1), o forçado pelo "…" do topo vai
    g(&d, &["fetch", "-q"]);
    reler(&ide, vcx);
    clicar(vcx, "git-mais-topo");
    clicar(vcx, "menu:Push forçado (--force-with-lease)…");
    assert!(ide.read_with(vcx, |i, _| i.confirmacao.as_ref().is_some_and(|c| c.texto.contains("1 commit do remoto"))));
    ide.update(vcx, |i, _| assert!(i.divergiu("")));
    clicar(vcx, "conf-sim");
    clicar(vcx, "conf-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&remoto, &["log", "-1", "--format=%s", "main"]), "Daqui");
}

#[test]
fn apagar_a_branch_do_remoto_pelo_seletor() {
    let (d, remoto) = repo_com_remoto("apagar-remota");
    g(&d, &["switch", "-q", "-c", "recurso"]);
    g(&d, &["push", "-q", "-u", "origin", "recurso"]);
    g(&d, &["switch", "-q", "-c", "outra"]);
    g(&d, &["push", "-q", "-u", "origin", "outra"]);
    g(&d, &["switch", "-q", "main"]);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // pela branch do remoto
    clicar(vcx, "git-branch-botao");
    clicar_direito(vcx, "git-branch:origin/recurso");
    clicar(vcx, "menu:Apagar do remoto…");
    assert_eq!(titulo_da_confirmacao(&ide, vcx), Some("Apagar recurso do remoto origin?".into()));
    clicar(vcx, "conf-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&remoto, &["branch", "--list", "recurso"]), "");
    assert!(g(&d, &["branch", "--list", "recurso"]).contains("recurso"), "a local fica");
    // pela local que acompanha a do remoto
    clicar(vcx, "git-branch-botao");
    clicar_direito(vcx, "git-branch:outra");
    clicar(vcx, "menu:Apagar a do remoto (origin/outra)…");
    clicar(vcx, "conf-sim");
    assert_eq!(g(&remoto, &["branch", "--list", "outra"]), "");
}

#[test]
fn remotos_adicionar_editar_e_remover() {
    let d = pasta("remotos");
    g(&d, &["init", "-q", "-b", "main"]);
    configurar(&d);
    escrever(&d, "a.txt", "a\n");
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Início"]);
    let servidor = pasta("remotos-servidor.git");
    g(&servidor, &["init", "-q", "--bare", "-b", "main"]);
    let outro = pasta("remotos-outro.git");
    g(&outro, &["init", "-q", "--bare", "-b", "main"]);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // sem remoto, o botão de sincronizar ("Sem remoto") abre a caixa dos remotos
    assert_eq!(ide.read_with(vcx, |i, _| i.sincronia()), Some(git_painel::Sincronia::SemRemoto));
    clicar(vcx, "git-sinc");
    assert!(tem(vcx, "git-remotos"));
    // sem nenhum: o nome sugerido é origin
    clicar(vcx, "remoto-adicionar");
    assert_eq!(ide.read_with(vcx, |i, cx| i.gp.extra.formulario.as_ref().map(|f| f.campos[0].campo.read(cx).value().to_string())), Some("origin".into()));
    clicar(vcx, "form-git-campo:1");
    vcx.simulate_input(&servidor.to_string_lossy());
    redesenhar(vcx);
    clicar(vcx, "form-git-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["remote", "get-url", "origin"]), servidor.to_string_lossy());
    assert!(tem(vcx, "remoto-editar:origin"), "a lista relida mostra o novo");
    // nome que o git não aceita: o erro e nada muda
    clicar(vcx, "remoto-adicionar");
    preencher(&ide, vcx, 0, "nome ruim");
    preencher(&ide, vcx, 1, "x");
    clicar(vcx, "form-git-sim");
    assert!(erro(&ide, vcx).is_some_and(|e| e.contains("nome ruim")));
    assert_eq!(g(&d, &["remote"]), "origin");
    // editar: renomear e mudar o endereço de uma vez
    clicar(vcx, "git-mais-topo");
    clicar(vcx, "menu:Remotos…");
    clicar(vcx, "remoto-editar:origin");
    preencher(&ide, vcx, 0, "upstream");
    preencher(&ide, vcx, 1, &outro.to_string_lossy());
    clicar(vcx, "form-git-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["remote"]), "upstream");
    assert_eq!(g(&d, &["remote", "get-url", "upstream"]), outro.to_string_lossy());
    // remover pergunta antes
    clicar(vcx, "remoto-remover:upstream");
    assert_eq!(titulo_da_confirmacao(&ide, vcx), Some("Remover o remoto upstream?".into()));
    clicar(vcx, "conf-sim");
    assert_eq!(g(&d, &["remote"]), "");
    // Esc fecha a caixa
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert!(!tem(vcx, "git-remotos"));
}

#[test]
fn tags_criar_enviar_e_apagar() {
    let (d, remoto) = repo_com_remoto("tags");
    let primeiro = g(&d, &["rev-parse", "HEAD"]);
    escrever(&d, "a.txt", "a2\n");
    g(&d, &["commit", "-q", "-am", "Segundo"]);
    let segundo = g(&d, &["rev-parse", "HEAD"]);
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    clicar(vcx, "ide-p-historico");
    // leve: sem mensagem
    clicar_direito(vcx, &format!("commit:{primeiro}"));
    clicar(vcx, "menu:Criar tag neste commit…");
    vcx.simulate_input("v1");
    redesenhar(vcx);
    clicar(vcx, "form-git-sim");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["cat-file", "-t", "v1"]), "commit");
    assert_eq!(g(&d, &["rev-parse", "v1^{commit}"]), primeiro);
    // anotada: com mensagem
    clicar_direito(vcx, &format!("commit:{segundo}"));
    clicar(vcx, "menu:Criar tag neste commit…");
    vcx.simulate_input("v2");
    clicar(vcx, "form-git-campo:1");
    vcx.simulate_input("Versão 2");
    redesenhar(vcx);
    clicar(vcx, "form-git-sim");
    assert_eq!(g(&d, &["cat-file", "-t", "v2"]), "tag");
    assert_eq!(g(&d, &["tag", "-l", "--format=%(contents:subject)", "v2"]), "Versão 2");
    // nome inválido: o erro
    clicar_direito(vcx, &format!("commit:{segundo}"));
    clicar(vcx, "menu:Criar tag neste commit…");
    vcx.simulate_input("ruim..");
    redesenhar(vcx);
    clicar(vcx, "form-git-sim");
    assert!(erro(&ide, vcx).is_some_and(|e| e.contains("ruim..")));
    // a seção Tags (2) mostra as duas
    redesenhar(vcx);
    assert!(tem(vcx, "tag:v1") && tem(vcx, "tag:v2"), "a seção abriu com a tag criada");
    assert_eq!(ide.read_with(vcx, |i, _| i.gp.extra.tags.as_ref().map(|t| t.len())), Some(2));
    // enviar
    clicar_direito(vcx, "tag:v1");
    clicar(vcx, "menu:Enviar para origin");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&remoto, &["tag", "-l"]), "v1");
    // apagar daqui e do remoto
    clicar_direito(vcx, "tag:v1");
    clicar(vcx, "menu:Apagar…");
    assert_eq!(titulo_da_confirmacao(&ide, vcx), Some("Apagar a tag v1?".into()));
    clicar(vcx, "conf-outra");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&remoto, &["tag", "-l"]), "");
    assert_eq!(g(&d, &["tag", "-l"]), "v2");
    // só daqui
    clicar_direito(vcx, "tag:v2");
    clicar(vcx, "menu:Apagar…");
    clicar(vcx, "conf-sim");
    assert_eq!(g(&d, &["tag", "-l"]), "");
    redesenhar(vcx);
    assert!(!tem(vcx, "tag:v2"));
}

#[test]
fn selecionar_varios_arquivos_na_lista() {
    let d = pasta("selecao");
    g(&d, &["init", "-q", "-b", "main"]);
    configurar(&d);
    for a in ["a.txt", "b.txt", "c.txt"] {
        escrever(&d, a, "original\n");
    }
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Início"]);
    for a in ["a.txt", "b.txt", "c.txt"] {
        escrever(&d, a, "mudado\n");
    }
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    let selecao = |ide: &Entity<Ide>, vcx: &mut VisualTestContext| {
        let mut v: Vec<String> = ide.read_with(vcx, |i, _| i.gp.extra.selecao.iter().cloned().collect());
        v.sort();
        v
    };
    // clique, Shift até o c (o intervalo), Ctrl no b (sai)
    clicar(vcx, "git-mud:a.txt");
    assert_eq!(selecao(&ide, vcx), ["a.txt"]);
    clicar_com(vcx, "git-mud:c.txt", Modifiers::shift());
    assert_eq!(selecao(&ide, vcx), ["a.txt", "b.txt", "c.txt"]);
    clicar_com(vcx, "git-mud:b.txt", Modifiers::control());
    assert_eq!(selecao(&ide, vcx), ["a.txt", "c.txt"]);
    // o botão direito num da seleção vale para os dois (ao abrir a aba, os três entraram no commit)
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt\nb.txt\nc.txt");
    clicar_direito(vcx, "git-mud:c.txt");
    clicar(vcx, "menu:Tirar 2 arquivos do commit");
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "b.txt");
    clicar_direito(vcx, "git-mud:a.txt");
    clicar(vcx, "menu:Incluir 2 arquivos no commit");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "a.txt\nb.txt\nc.txt");
    clicar(vcx, "git-caixa:b.txt");
    clicar_direito(vcx, "git-mud:a.txt");
    clicar(vcx, "menu:Tirar 2 arquivos do commit");
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "");
    clicar_direito(vcx, "git-mud:a.txt");
    clicar(vcx, "menu:Descartar alterações em 2 arquivos…");
    assert_eq!(titulo_da_confirmacao(&ide, vcx), Some("Descartar as alterações em 2 arquivos?".into()));
    clicar(vcx, "conf-sim");
    assert_eq!(g(&d, &["status", "--porcelain"]), "M b.txt");
    // fora da seleção, o botão direito é só daquele arquivo
    escrever(&d, "x.log", "x\n");
    escrever(&d, "y.tmp", "y\n");
    reler(&ide, vcx);
    clicar(vcx, "git-mud:x.log");
    clicar_com(vcx, "git-mud:y.tmp", Modifiers::control());
    clicar_direito(vcx, "git-mud:b.txt");
    assert_eq!(selecao(&ide, vcx), ["b.txt"]);
    assert!(ide.read_with(vcx, |i, _| i.menu.as_ref().is_some_and(|m| m.itens.iter().any(|x| matches!(x, ItemMenu::Item { rotulo, .. } if rotulo == "Descartar alterações…")))));
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    // ignorar vários
    clicar(vcx, "git-mud:x.log");
    clicar_com(vcx, "git-mud:y.tmp", Modifiers::control());
    clicar_direito(vcx, "git-mud:y.tmp");
    clicar(vcx, "menu:Ignorar 2 arquivos (.gitignore)");
    assert_eq!(std::fs::read_to_string(d.join(".gitignore")).unwrap(), "x.log\ny.tmp\n");
}

#[test]
fn abas_do_lado_sao_icones_com_o_numero() {
    let d = pasta("icones");
    g(&d, &["init", "-q", "-b", "main"]);
    configurar(&d);
    escrever(&d, "a.txt", "a\n");
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "Início"]);
    escrever(&d, "a.txt", "b\n");
    escrever(&d, "n.txt", "n\n");
    let mut cx = TestAppContext::single();
    let (ide, vcx) = abrir_painel(&mut cx, &d);
    // as abas são botões pequenos, só com o ícone (as palavras foram para a dica), lado a lado; o das alterações leva o
    // número ao lado do ícone (não por cima dele)
    for id in ["ide-p-arquivos", "ide-p-buscar", "ide-p-alteracoes", "ide-p-historico", "ide-p-tarefas"] {
        let c = caixa(vcx, id.to_string());
        let largura = if id == "ide-p-alteracoes" { 56. } else { 32. };
        assert!(f32::from(c.size.width) <= largura && f32::from(c.size.height) <= 32., "{id}: {c:?}");
    }
    assert!(caixa(vcx, "ide-p-alteracoes".into()).size.width > caixa(vcx, "ide-p-arquivos".into()).size.width, "o número fica ao lado");
    let (a, b) = (caixa(vcx, "ide-p-arquivos".into()), caixa(vcx, "ide-p-alteracoes".into()));
    assert!(a.right() < b.left());
    // clicar troca o painel, como antes
    clicar(vcx, "ide-p-historico");
    assert_eq!(ide.read_with(vcx, |i, _| i.painel), Painel::Historico);
    clicar(vcx, "ide-p-arquivos");
    assert_eq!(ide.read_with(vcx, |i, _| i.painel), Painel::Arquivos);
}
