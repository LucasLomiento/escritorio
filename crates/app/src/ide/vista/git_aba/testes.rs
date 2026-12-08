//! A aba Git com o mouse simulado (a janela de teste da GPUI), em repositórios de verdade criados em
//! `target/teste/git-aba` (`git_grafo::testes::repo`: autor falso, sem assinatura nem hooks; a busca do repositório para
//! em `target/teste`). O "remoto" é outro repositório (bare) numa pasta ao lado: nada sai do computador.

use super::*;
use crate::ide::git_grafo::testes::{commit, g, repo};
use crate::ide::vista::testes_arrasto::{abrir, arrastar, caixa, janela_com_ide, preparar, redesenhar};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::path::Path;

/// Um repositório de teste em que a memória das abas da janela de teste (dentro da pasta) fica fora do git.
fn repo_da_aba(nome: &str) -> std::path::PathBuf {
    let d = repo(nome);
    std::fs::write(d.join(".git").join("info").join("exclude"), "ide-abas-teste.json\n").unwrap();
    d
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

/// Os itens do menu aberto: o rótulo, se está desativado e a dica.
fn menu(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Vec<(String, bool, Option<String>)> {
    ide.read_with(vcx, |i, _| {
        i.menu
            .as_ref()
            .map(|m| {
                m.itens
                    .iter()
                    .filter_map(|it| match it {
                        ItemMenu::Item { rotulo, desativado, dica, .. } => Some((rotulo.clone(), *desativado, dica.clone())),
                        ItemMenu::Sep => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    })
}

fn erro(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Option<String> {
    ide.read_with(vcx, |i, _| i.gp.erro.as_ref().map(|e| format!("{}\n{}", e.titulo, e.saida)))
}

fn assuntos(d: &Path, r: &str) -> Vec<String> {
    g(d, &["log", "--format=%s", r]).lines().map(String::from).collect()
}

/// Abre a aba Git (como o atalho) e espera o grafo.
fn abrir_aba(ide: &Entity<Ide>, vcx: &mut VisualTestContext) {
    ide.update(vcx, |i, cx| i.abrir_aba_git(cx));
    redesenhar(vcx);
    redesenhar(vcx);
}

/// Relê o git como depois de uma operação do painel (o teste mexeu no repositório por fora).
fn reler(ide: &Entity<Ide>, vcx: &mut VisualTestContext) {
    ide.update(vcx, |i, cx| i.depois_de_operar(cx));
    redesenhar(vcx);
    redesenhar(vcx);
}

#[test]
fn abre_pelo_painel_mostra_o_grafo_o_commit_a_busca_e_volta_lembrada() {
    let d = repo_da_aba("aba-abrir");
    let c1 = commit(&d, "a.txt", "1\n", "Base");
    commit(&d, "a.txt", "2\n", "Dois");
    g(&d, &["switch", "-q", "-c", "recurso", &c1]);
    let c3 = commit(&d, "c.txt", "c\n", "Recurso novo");
    g(&d, &["switch", "-q", "main"]);
    let c4 = commit(&d, "a.txt", "4\n", "Quatro");
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    {
        let (ide, vcx) = janela_com_ide(&mut cx, &d);
        redesenhar(vcx);
        // o botão no topo do painel do git
        clicar(vcx, "ide-p-alteracoes");
        clicar(vcx, "git-abrir-aba");
        redesenhar(vcx);
        let (ids, n) = ide.read_with(vcx, |i, _| (i.abas.iter().filter(|a| matches!(a.vista, Vista::Git)).map(|a| a.id.clone()).collect::<Vec<_>>(), i.ga.commits.len()));
        assert_eq!(ids, vec![ID_ABA.to_string()]);
        assert_eq!(n, 4, "todas as branches");
        caixa(vcx, format!("ga-commit:{c4}"));
        caixa(vcx, "ga-chip:recurso".into());
        // abrir de novo não cria outra
        abrir_aba(&ide, vcx);
        assert_eq!(ide.read_with(vcx, |i, _| i.abas.iter().filter(|a| matches!(a.vista, Vista::Git)).count()), 1);
        // o clique no commit mostra os arquivos e o diff à direita
        clicar(vcx, &format!("ga-commit:{c3}"));
        redesenhar(vcx);
        let (sha, arquivos, pronto) = ide.read_with(vcx, |i, _| {
            let (d, diff) = i.ga.detalhe.as_ref().expect("o commit aberto");
            (d.sha.clone(), d.arquivos.iter().map(|m| m.caminho.clone()).collect::<Vec<_>>(), matches!(diff, DiffAberto::Pronto(_)))
        });
        assert_eq!((sha, arquivos, pronto), (c3.clone(), vec!["c.txt".to_string()], true));
        caixa(vcx, "ga-detalhe".into());
        // só a branch atual: o commit da recurso sai
        clicar(vcx, "ga-so-atual");
        redesenhar(vcx);
        assert_eq!(ide.read_with(vcx, |i, _| i.ga.commits.len()), 3);
        clicar(vcx, "ga-so-atual");
        redesenhar(vcx);
        // a busca (por mensagem, sem diferença de maiúsculas)
        let campo = ide.read_with(vcx, |i, _| i.ga.campo_busca.clone()).expect("o campo da busca");
        campo.update_in(vcx, |c, w, cx| c.set_value("recurso", w, cx));
        ide.update(vcx, |i, cx| i.ga_buscar_agora(cx));
        redesenhar(vcx);
        let achados = ide.read_with(vcx, |i, _| i.ga.achados.clone().unwrap_or_default().into_iter().map(|c| c.sha).collect::<Vec<_>>());
        assert_eq!(achados, vec![c3.clone()]);
        // o atalho e o "Git" da aba: a aba fica guardada com a sala
        ide.update(vcx, |i, cx| i.guardar_abas(cx));
    }
    let texto = std::fs::read_to_string(d.join("ide-abas-teste.json")).unwrap();
    assert!(texto.contains("\"git\": true"), "{texto}");
    // a sala abre de novo: a aba volta e lê o grafo
    let (ide, vcx) = janela_com_ide(&mut cx, &d);
    redesenhar(vcx);
    redesenhar(vcx);
    let (ids, n) = ide.read_with(vcx, |i, _| (i.abas.iter().map(|a| a.id.clone()).collect::<Vec<_>>(), i.ga.commits.len()));
    assert_eq!(ids, vec![ID_ABA.to_string()]);
    assert_eq!(n, 4);
}

#[test]
fn cherry_pick_arrastando_para_a_branch_e_pelo_menu() {
    let d = repo_da_aba("aba-cherry");
    let c1 = commit(&d, "a.txt", "1\n", "Base");
    commit(&d, "b.txt", "b\n", "Dois");
    let c3 = commit(&d, "c.txt", "c\n", "Três");
    g(&d, &["branch", "outra", &c1]);
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let (ide, vcx) = janela_com_ide(&mut cx, &d);
    redesenhar(vcx);
    abrir_aba(&ide, vcx);
    // arrastar o Três até a branch "outra": pergunta e aplica lá (trocando para ela)
    let de = caixa(vcx, format!("ga-commit:{c3}")).center();
    let ate = caixa(vcx, "ga-chip:outra".into()).center();
    arrastar(vcx, de, ate);
    redesenhar(vcx);
    let titulo = ide.read_with(vcx, |i, _| i.confirmacao.as_ref().map(|c| c.titulo.clone())).expect("a confirmação");
    assert!(titulo.contains("outra"), "{titulo}");
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["branch", "--show-current"]), "outra");
    assert_eq!(assuntos(&d, "outra"), vec!["Três", "Base"]);
    // botão direito num commit: "Cherry-pick em <atual>"
    g(&d, &["switch", "-q", "main"]);
    g(&d, &["switch", "-q", "-c", "terceira", &c1]);
    reler(&ide, vcx);
    let c2 = g(&d, &["rev-parse", "main~1"]);
    clicar_direito(vcx, &format!("ga-commit:{c2}"));
    let itens = menu(&ide, vcx);
    assert!(itens.iter().any(|(r, des, _)| r == "Cherry-pick em terceira…" && !des), "{itens:?}");
    clicar(vcx, "menu:Cherry-pick em terceira…");
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(assuntos(&d, "terceira"), vec!["Dois", "Base"]);
}

#[test]
fn reescrever_pelo_menu_com_desfazer_e_os_enviados_travados() {
    let d = repo_da_aba("aba-reescrever");
    commit(&d, "a.txt", "1\n", "Base");
    let c2 = commit(&d, "b.txt", "b\n", "Dois");
    let c3 = commit(&d, "c.txt", "c\n", "Três");
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let (ide, vcx) = janela_com_ide(&mut cx, &d);
    redesenhar(vcx);
    abrir_aba(&ide, vcx);
    // editar a mensagem do Dois: a caixa vem com a mensagem de agora
    clicar_direito(vcx, &format!("ga-commit:{c2}"));
    clicar(vcx, "menu:Editar a mensagem…");
    redesenhar(vcx);
    let resumo = ide.read_with(vcx, |i, _| i.ga.reword.as_ref().map(|r| r.resumo.clone())).expect("a caixa da mensagem");
    assert_eq!(resumo.read_with(vcx, |c, _| c.value().to_string()), "Dois");
    resumo.update_in(vcx, |c, w, cx| c.set_value("Dois, com outra mensagem", w, cx));
    clicar(vcx, "reword-sim");
    redesenhar(vcx);
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(assuntos(&d, "main"), vec!["Três", "Dois, com outra mensagem", "Base"]);
    // o "Desfazer" volta ao de antes (com a confirmação)
    reler(&ide, vcx);
    clicar(vcx, "ga-desfazer");
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["rev-parse", "HEAD"]), c3);
    // reordenar arrastando: o Três até o Dois (desce para baixo dele)
    reler(&ide, vcx);
    let de = caixa(vcx, format!("ga-commit:{c3}")).center();
    let ate = caixa(vcx, format!("ga-commit:{c2}")).center();
    arrastar(vcx, de, ate);
    redesenhar(vcx);
    assert!(ide.read_with(vcx, |i, _| i.confirmacao.is_some()), "pergunta antes de reordenar");
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    assert_eq!(assuntos(&d, "main"), vec!["Dois", "Três", "Base"]);
    // juntar com o de baixo (squash)
    reler(&ide, vcx);
    let topo = g(&d, &["rev-parse", "HEAD"]);
    clicar_direito(vcx, &format!("ga-commit:{topo}"));
    clicar(vcx, "menu:Juntar com o de baixo (squash)…");
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    assert_eq!(assuntos(&d, "main"), vec!["Três", "Base"]);
    // o enviado fica travado, com o motivo na dica
    let remoto = d.with_file_name(format!("{}-remoto.git", d.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&remoto);
    std::fs::create_dir_all(&remoto).unwrap();
    g(&remoto, &["init", "-q", "--bare", "-b", "main"]);
    g(&d, &["remote", "add", "origin", &remoto.to_string_lossy()]);
    g(&d, &["push", "-q", "origin", "main"]);
    let topo = commit(&d, "d.txt", "d\n", "Local");
    reler(&ide, vcx);
    let enviado = g(&d, &["rev-parse", "main~1"]);
    clicar_direito(vcx, &format!("ga-commit:{enviado}"));
    let itens = menu(&ide, vcx);
    let apagar = itens.iter().find(|(r, _, _)| r == "Apagar o commit…").cloned().expect("o item");
    assert!(apagar.1, "travado: {itens:?}");
    assert!(apagar.2.unwrap_or_default().contains("enviado"));
    // o de cima (ainda local) não junta com o enviado, mas pode ser apagado
    ide.update(vcx, |i, cx| i.fechar_menu(cx));
    clicar_direito(vcx, &format!("ga-commit:{topo}"));
    let itens = menu(&ide, vcx);
    assert!(itens.iter().any(|(r, des, _)| r == "Juntar com o de baixo (squash)…" && *des), "{itens:?}");
    assert!(itens.iter().any(|(r, des, _)| r == "Apagar o commit…" && !des), "{itens:?}");
}

#[test]
fn merge_squash_e_comparar_pelo_menu_da_branch() {
    let d = repo_da_aba("aba-juntar");
    let c1 = commit(&d, "a.txt", "1\n", "Base");
    g(&d, &["switch", "-q", "-c", "recurso"]);
    let r1 = commit(&d, "b.txt", "b\n", "Recurso 1");
    let r2 = commit(&d, "c.txt", "c\n", "Recurso 2");
    g(&d, &["switch", "-q", "main"]);
    let m2 = commit(&d, "a.txt", "2\n", "Main 2");
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let (ide, vcx) = janela_com_ide(&mut cx, &d);
    redesenhar(vcx);
    abrir_aba(&ide, vcx);
    // comparar: o que só cada uma tem e o diff total
    clicar_direito(vcx, "ga-chip:recurso");
    clicar(vcx, "menu:Comparar com main");
    redesenhar(vcx);
    let (so_a, so_b, arquivos) = ide.read_with(vcx, |i, _| match &i.ga.comparacao {
        Some(Ok(c)) => (c.dados.so_a.iter().map(|x| x.sha.clone()).collect::<Vec<_>>(), c.dados.so_b.iter().map(|x| x.sha.clone()).collect::<Vec<_>>(), c.dados.arquivos.len()),
        _ => panic!("sem comparação"),
    });
    assert_eq!((so_a, so_b, arquivos), (vec![m2.clone()], vec![r2.clone(), r1.clone()], 2));
    caixa(vcx, "ga-cmp-commits".into());
    // merge com commit (--no-ff)
    clicar(vcx, "ga-modo-grafo");
    clicar_direito(vcx, "ga-chip:recurso");
    clicar(vcx, "menu:Merge em main…");
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["rev-list", "--parents", "-1", "HEAD"]).split(' ').count(), 3);
    // squash e merge: as mudanças preparadas e a mensagem na caixa de commit do painel
    g(&d, &["reset", "-q", "--hard", &m2]);
    reler(&ide, vcx);
    clicar_direito(vcx, "ga-chip:recurso");
    clicar(vcx, "menu:Squash e merge em main…");
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    redesenhar(vcx);
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(g(&d, &["diff", "--cached", "--name-only"]), "b.txt\nc.txt");
    let (resumo, descricao) = ide.read_with(vcx, |i, cx| i.texto_do_commit(cx));
    assert_eq!(resumo, "Squash da branch recurso");
    assert_eq!(descricao, "- Recurso 2\n- Recurso 1");
    // rebase da main sobre a recurso
    g(&d, &["reset", "-q", "--hard", &m2]);
    reler(&ide, vcx);
    clicar(vcx, "ga-modo-grafo");
    clicar_direito(vcx, "ga-chip:recurso");
    clicar(vcx, "menu:Rebase de main sobre recurso…");
    clicar(vcx, "conf-sim");
    redesenhar(vcx);
    assert_eq!(erro(&ide, vcx), None);
    assert_eq!(assuntos(&d, "main"), vec!["Main 2", "Recurso 2", "Recurso 1", "Base"]);
    assert_eq!(g(&d, &["merge-base", "main", "recurso"]), r2);
    let _ = c1;
}

#[test]
fn historico_do_arquivo_blame_e_o_autor_das_linhas_no_editor() {
    let d = repo_da_aba("aba-arquivo");
    let c1 = commit(&d, "a.txt", "um\n", "Um");
    let c2 = commit(&d, "a.txt", "um\ndois\n", "Dois");
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let (ide, vcx) = janela_com_ide(&mut cx, &d);
    redesenhar(vcx);
    // o menu da árvore: "Histórico do arquivo"
    ide.update(vcx, |i, cx| i.menu_arquivos(vec!["a.txt".into()], 40., 40., true, cx));
    redesenhar(vcx);
    clicar(vcx, "menu:Histórico do arquivo");
    redesenhar(vcx);
    let (modo, versoes, diff) = ide.read_with(vcx, |i, _| {
        let v = i.ga.versoes.clone().and_then(|r| r.ok()).unwrap_or_default().into_iter().map(|v| v.commit.sha).collect::<Vec<_>>();
        (i.ga.modo, v, matches!(i.ga.versao_diff, Some((DiffAberto::Pronto(_), _, _))))
    });
    assert_eq!((modo, versoes, diff), (Modo::Arquivo, vec![c2.clone(), c1.clone()], true));
    clicar(vcx, "ga-versao:1");
    assert_eq!(ide.read_with(vcx, |i, _| i.ga.versao), Some(1));
    // o blame do arquivo; o clique numa linha leva ao commit no grafo
    clicar(vcx, "ga-arq-blame");
    redesenhar(vcx);
    let shas = ide.read_with(vcx, |i, _| i.ga.blame.clone().and_then(|r| r.ok()).unwrap_or_default().into_iter().map(|l| l.sha).collect::<Vec<_>>());
    assert_eq!(shas, vec![c1.clone(), c2.clone()]);
    clicar(vcx, "ga-blame:1");
    redesenhar(vcx);
    assert_eq!(ide.read_with(vcx, |i, _| (i.ga.modo, i.ga.sel.clone())), (Modo::Grafo, Some(c2.clone())));
    // no editor: o autor da linha do cursor (o blame lido meio segundo depois)
    abrir(&ide, vcx, "a.txt");
    ide.update(vcx, |i, cx| i.alternar_autor_das_linhas(cx));
    redesenhar(vcx);
    vcx.executor().advance_clock(Duration::from_millis(blame_espera() + 100));
    redesenhar(vcx);
    let (linhas, el) = ide.update(vcx, |i, cx| {
        let t = Tema::global(cx).clone();
        let ed = i.abas.iter().find_map(|a| match &a.vista {
            Vista::Editor(e) if a.caminho == "a.txt" => Some(e.clone()),
            _ => None,
        });
        let ed = ed.expect("o editor");
        let linhas = i.ga.blame_editor.get("a.txt").map(|b| b.linhas.iter().map(|l| l.sha.clone()).collect::<Vec<_>>()).unwrap_or_default();
        (linhas, i.autor_da_linha_el("a.txt", &ed, &t, cx).is_some())
    });
    assert_eq!(linhas, vec![c1.clone(), c2.clone()]);
    assert!(el, "a camada com o autor");
    // uma linha nova ainda não salva: "Você, sem commit"
    let ed = ide.read_with(vcx, |i, _| i.abas.iter().find_map(|a| match &a.vista {
        Vista::Editor(e) if a.caminho == "a.txt" => Some(e.clone()),
        _ => None,
    }));
    ed.expect("o editor").update_in(vcx, |e, w, cx| e.set_value("novo\num\ndois\n", w, cx));
    // (como a tecla digitada: a aba fica com mudança não salva)
    ide.update(vcx, |i, _| i.abas.iter_mut().filter(|a| a.caminho == "a.txt").for_each(|a| a.sujo = true));
    redesenhar(vcx);
    vcx.executor().advance_clock(Duration::from_millis(blame_espera() + 100));
    redesenhar(vcx);
    let primeira = ide.read_with(vcx, |i, _| i.ga.blame_editor.get("a.txt").and_then(|b| b.linhas.first().cloned()));
    let primeira = primeira.expect("o blame do texto do editor");
    assert!(primeira.sem_commit());
    assert_eq!(blame::texto_da_linha(&primeira), "Você, sem commit");
    // desligado, nada
    ide.update(vcx, |i, cx| i.alternar_autor_das_linhas(cx));
    assert!(ide.read_with(vcx, |i, _| i.ga.blame_editor.is_empty()));
}

/// A espera do blame do editor.
fn blame_espera() -> u64 {
    blame::ESPERA_MS
}
