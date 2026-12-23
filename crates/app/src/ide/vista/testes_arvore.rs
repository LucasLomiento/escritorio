//! Arrastar e soltar na árvore de arquivos (`arvore_arrasto.rs`) com o mouse simulado, pelo mesmo caminho do mouse de
//! verdade (como em `testes_arrasto.rs`). Cada teste numa pasta temporária; a lixeira, nos testes, é uma pasta em
//! `target/teste` (`escrita.rs`).

use super::arvore_arrasto::ABRIR_PASTA_MS;
use super::testes_arrasto::{abrir, caixa, janela_com_ide, preparar, redesenhar};
use super::*;
use gpui::{Modifiers, Pixels, Point, TestAppContext, VisualTestContext};

/// Uma pasta temporária com estes arquivos (caminho, conteúdo) e pastas.
fn sala(arquivos: &[(&str, &str)], pastas: &[&str]) -> tempfile::TempDir {
    // no mesmo disco da lixeira de teste (`target/teste/lixeira`): de um /tmp em tmpfs, mover para lá falharia
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/arvore");
    std::fs::create_dir_all(&base).unwrap();
    let d = tempfile::tempdir_in(&base).unwrap();
    for p in pastas {
        std::fs::create_dir_all(d.path().join(p)).unwrap();
    }
    for (a, texto) in arquivos {
        if let Some(pai) = d.path().join(a).parent() {
            std::fs::create_dir_all(pai).unwrap();
        }
        std::fs::write(d.path().join(a), texto).unwrap();
    }
    d
}

/// Sem a pergunta de mover (só na memória: nada é gravado nas preferências).
fn sem_perguntar(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let p = crate::preferencias::Preferencias { confirmar_arrastar: false, ..Default::default() };
        cx.set_global(p);
    });
}

/// Aperta em `de`, arrasta até `ate` com as teclas `m` apertadas e solta, olhando a tela antes de soltar.
fn arrastar_com(vcx: &mut VisualTestContext, de: Point<Pixels>, ate: Point<Pixels>, m: Modifiers, antes_de_soltar: impl FnOnce(&mut VisualTestContext)) {
    vcx.simulate_mouse_move(de, None, m);
    vcx.run_until_parked();
    vcx.simulate_mouse_down(de, MouseButton::Left, m);
    vcx.run_until_parked();
    for k in 1..=8 {
        let f = k as f32 / 8.;
        let p = Point { x: de.x + (ate.x - de.x) * f, y: de.y + (ate.y - de.y) * f };
        vcx.simulate_mouse_move(p, MouseButton::Left, m);
        vcx.run_until_parked();
    }
    vcx.simulate_mouse_move(ate, MouseButton::Left, m);
    vcx.run_until_parked();
    antes_de_soltar(vcx);
    vcx.simulate_mouse_up(ate, MouseButton::Left, m);
    vcx.run_until_parked();
    redesenhar(vcx);
}

fn arrastar_item(vcx: &mut VisualTestContext, de: &str, para: &str, m: Modifiers, antes_de_soltar: impl FnOnce(&mut VisualTestContext)) {
    let a = caixa(vcx, format!("arv:{de}")).center();
    let b = caixa(vcx, format!("arv:{para}")).center();
    arrastar_com(vcx, a, b, m, antes_de_soltar);
}

fn abrir_pasta(ide: &Entity<Ide>, vcx: &mut VisualTestContext, p: &str) {
    ide.update(vcx, |i, cx| i.alternar_pasta(p, cx));
    redesenhar(vcx);
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.to_string()).center();
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn ler(raiz: &std::path::Path, rel: &str) -> String {
    std::fs::read_to_string(raiz.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn mover_arquivo_para_pasta_perguntando() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let d = sala(&[("a.txt", "a\n")], &["pasta"]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    arrastar_item(vcx, "a.txt", "pasta", Modifiers::none(), |vcx| {
        // a pasta de destino fica realçada
        assert_eq!(ide.read_with(vcx, |i, _| i.zona_do_arrasto().map(str::to_string)), Some("pasta".into()));
    });
    // pergunta antes de mover, com "Não perguntar de novo"
    let titulo = ide.read_with(vcx, |i, _| i.confirmacao.as_ref().map(|c| (c.titulo.clone(), c.nao_perguntar.is_some())));
    assert_eq!(titulo, Some(("Mover a.txt para pasta?".into(), true)));
    assert!(d.path().join("a.txt").is_file(), "nada se move antes de responder");
    clicar(vcx, "conf-sim");
    assert_eq!(ler(d.path(), "pasta/a.txt"), "a\n");
    assert!(!d.path().join("a.txt").exists());
    assert!(ide.read_with(vcx, |i, _| i.selecao.contains("pasta/a.txt") && i.abertas.contains("pasta") && i.zona_do_arrasto().is_none()));
}

#[test]
fn mover_leva_a_aba_com_o_texto_nao_salvo() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    sem_perguntar(&mut cx);
    let d = sala(&[("a.txt", "do disco\n"), ("b.txt", "b\n")], &["pasta"]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    abrir(&ide, vcx, "a.txt");
    // texto digitado e não salvo
    let ed = ide.read_with(vcx, |i, _| match &i.abas[0].vista {
        Vista::Editor(e) => e.clone(),
        _ => panic!("sem editor"),
    });
    ed.update_in(vcx, |e, window, cx| e.set_value("não salvo\n", window, cx));
    ide.update(vcx, |i, _| i.abas[0].sujo = true);
    // a seleção (a.txt e b.txt) vai junto: arrasta-se um item dela
    ide.update(vcx, |i, _| i.selecao = HashSet::from(["a.txt".to_string(), "b.txt".to_string()]));
    redesenhar(vcx);
    arrastar_item(vcx, "b.txt", "pasta", Modifiers::none(), |_| {});
    assert!(d.path().join("pasta/a.txt").is_file() && d.path().join("pasta/b.txt").is_file());
    let (id, caminho, sujo, ativa) = ide.read_with(vcx, |i, _| (i.abas[0].id.clone(), i.abas[0].caminho.clone(), i.abas[0].sujo, i.ativas[0].clone()));
    assert_eq!((id.as_str(), caminho.as_str(), sujo), ("arquivo:pasta/a.txt", "pasta/a.txt", true));
    assert_eq!(ativa.as_deref(), Some("arquivo:pasta/a.txt"));
    assert_eq!(ed.read_with(vcx, |e, _| e.value().to_string()), "não salvo\n");
    // o disco continua com o que estava salvo
    assert_eq!(ler(d.path(), "pasta/a.txt"), "do disco\n");
}

#[test]
fn ctrl_ao_soltar_copia() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let d = sala(&[("a.txt", "a\n")], &["pasta/sub"]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    arrastar_item(vcx, "pasta", "a.txt", Modifiers::none(), |_| {});
    // a pasta já está na de cima (soltar num arquivo é soltar na pasta dele): não faz nada nem pergunta
    assert!(ide.read_with(vcx, |i, _| i.confirmacao.is_none()));
    arrastar_item(vcx, "a.txt", "pasta", Modifiers::control(), |_| {});
    // copiar não pergunta
    assert!(ide.read_with(vcx, |i, _| i.confirmacao.is_none()));
    assert_eq!(ler(d.path(), "a.txt"), "a\n");
    assert_eq!(ler(d.path(), "pasta/a.txt"), "a\n");
    // a pasta inteira, copiada para a própria pasta de cima: sai com outro nome
    arrastar_item(vcx, "pasta", "a.txt", Modifiers::control(), |_| {});
    assert!(d.path().join("pasta (1)/sub").is_dir() && d.path().join("pasta (1)/a.txt").is_file());
    assert!(d.path().join("pasta/a.txt").is_file());
}

#[test]
fn pasta_nao_entra_nela_mesma() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    sem_perguntar(&mut cx);
    let d = sala(&[("p/sub/x.txt", "x\n")], &[]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    abrir_pasta(&ide, vcx, "p");
    arrastar_item(vcx, "p", "p/sub", Modifiers::none(), |vcx| {
        // o destino é a subpasta, mas não vale: nada realçado
        let alvo = ide.read_with(vcx, |i, _| (i.alvo_do_arrasto(), i.zona_do_arrasto().map(str::to_string)));
        assert_eq!(alvo, (Some(("p/sub".into(), false)), None));
    });
    assert!(d.path().join("p/sub/x.txt").is_file());
    assert!(!d.path().join("p/sub/p").exists());
    let nota = ide.read_with(vcx, |i, _| i.nota_ativa());
    assert_eq!(nota, Some(("Não dá para mover uma pasta para dentro dela mesma.".into(), true)));
}

#[test]
fn nome_repetido_pergunta_o_que_fazer() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    sem_perguntar(&mut cx);
    let d = sala(&[("a.txt", "de fora\n"), ("pasta/a.txt", "de dentro\n")], &[]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    // Cancelar: nada muda
    arrastar_item(vcx, "a.txt", "pasta", Modifiers::none(), |_| {});
    let c = ide.read_with(vcx, |i, _| i.confirmacao.as_ref().map(|c| (c.titulo.clone(), c.botao.clone(), c.outra.as_ref().map(|o| o.0.clone()))));
    assert_eq!(c, Some(("Já existe a.txt em pasta. Substituir?".into(), "Substituir".into(), Some("Manter os dois".into()))));
    clicar(vcx, "conf-nao");
    assert_eq!((ler(d.path(), "a.txt"), ler(d.path(), "pasta/a.txt")), ("de fora\n".into(), "de dentro\n".into()));
    // Manter os dois: chega como "a (1).txt"
    arrastar_item(vcx, "a.txt", "pasta", Modifiers::none(), |_| {});
    clicar(vcx, "conf-outra");
    assert_eq!(ler(d.path(), "pasta/a (1).txt"), "de fora\n");
    assert_eq!(ler(d.path(), "pasta/a.txt"), "de dentro\n");
    assert!(!d.path().join("a.txt").exists());
    // Substituir: o que estava lá vai para a lixeira (a de teste) e a aba dele, sem mudança, fecha
    std::fs::write(d.path().join("b.txt"), "novo\n").unwrap();
    std::fs::write(d.path().join("pasta/b.txt"), "velho\n").unwrap();
    ide.update(vcx, |i, cx| i.recarregar(cx));
    abrir(&ide, vcx, "pasta/b.txt");
    redesenhar(vcx);
    arrastar_item(vcx, "b.txt", "pasta", Modifiers::none(), |_| {});
    clicar(vcx, "conf-sim");
    assert_eq!(ler(d.path(), "pasta/b.txt"), "novo\n");
    assert!(!d.path().join("b.txt").exists());
    assert!(ide.read_with(vcx, |i, _| i.abas.iter().all(|a| a.caminho != "pasta/b.txt")));
}

#[test]
fn soltar_no_vazio_vai_para_a_pasta_de_cima() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    sem_perguntar(&mut cx);
    let d = sala(&[("pasta/b.txt", "b\n")], &[]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    abrir_pasta(&ide, vcx, "pasta");
    let de = caixa(vcx, "arv:pasta/b.txt".into()).center();
    let lado = caixa(vcx, "ide-lado".into());
    let vazio = Point { x: lado.center().x, y: lado.bottom() - gpui::px(20.) };
    arrastar_com(vcx, de, vazio, Modifiers::none(), |vcx| {
        assert_eq!(ide.read_with(vcx, |i, _| i.zona_do_arrasto().map(str::to_string)), Some(String::new()));
    });
    assert_eq!(ler(d.path(), "b.txt"), "b\n");
    assert!(!d.path().join("pasta/b.txt").exists());
}

#[test]
fn pasta_fechada_abre_com_o_mouse_parado() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    sem_perguntar(&mut cx);
    let d = sala(&[("a.txt", "a\n"), ("pasta/dentro/c.txt", "c\n")], &[]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    arrastar_item(vcx, "a.txt", "pasta", Modifiers::none(), |vcx| {
        assert!(!ide.read_with(vcx, |i, _| i.abertas.contains("pasta")));
        vcx.executor().advance_clock(Duration::from_millis(ABRIR_PASTA_MS + 100));
        redesenhar(vcx);
        assert!(ide.read_with(vcx, |i, _| i.abertas.contains("pasta")), "a pasta abriu sozinha");
        // e o que está dentro dela aparece realçado junto
        assert!(vcx.debug_bounds("arv:pasta/dentro").is_some());
    });
    assert_eq!(ler(d.path(), "pasta/a.txt"), "a\n");
}

#[test]
fn arquivos_criados_por_fora_aparecem_sem_o_git_mudar() {
    // fora de um repositório o status do git nunca muda: a árvore tem que ver o disco mesmo assim
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let d = sala(&[("pasta/a.txt", "a\n")], &[]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    abrir_pasta(&ide, vcx, "pasta");
    // um agente cria uma pasta nova com arquivos na raiz e um arquivo na pasta aberta
    std::fs::create_dir_all(d.path().join("nova/sub")).unwrap();
    std::fs::write(d.path().join("nova/sub/x.txt"), "x\n").unwrap();
    std::fs::write(d.path().join("pasta/b.txt"), "b\n").unwrap();
    ide.update(vcx, |i, cx| i.reler_git(cx));
    vcx.run_until_parked();
    let nomes = |vcx: &mut VisualTestContext, p: &str| ide.read_with(vcx, |i, _| i.listas.get(p).map(|l| l.iter().map(|e| e.nome.clone()).collect::<Vec<_>>()).unwrap_or_default());
    let raiz = nomes(vcx, "");
    assert!(raiz.contains(&"nova".to_string()), "a pasta nova aparece na raiz: {raiz:?}");
    assert_eq!(nomes(vcx, "pasta"), vec!["a.txt".to_string(), "b.txt".to_string()]);
    // e some quando é apagada
    std::fs::remove_dir_all(d.path().join("nova")).unwrap();
    ide.update(vcx, |i, cx| i.reler_git(cx));
    vcx.run_until_parked();
    assert!(!nomes(vcx, "").contains(&"nova".to_string()));
}

/// Os rótulos do menu aberto agora.
fn rotulos_do_menu(ide: &Entity<Ide>, vcx: &mut VisualTestContext) -> Vec<String> {
    ide.read_with(vcx, |i, _| {
        i.menu.as_ref().map(|m| m.itens.iter().filter_map(|it| if let crate::menu::ItemMenu::Item { rotulo, .. } = it { Some(rotulo.clone()) } else { None }).collect()).unwrap_or_default()
    })
}

#[gpui::test]
fn abrir_no_bambu_studio_pelo_botao_direito(cx: &mut TestAppContext) {
    preparar(cx);
    let stl = "solid peca\nendsolid peca\n";
    let d = sala(&[("pecas/suporte.stl", stl), ("pecas/tampa.3mf", "x"), ("leia.md", "# oi")], &[]);
    let (ide, vcx) = janela_com_ide(cx, d.path());
    redesenhar(vcx);
    let bambu = "Abrir no Bambu Studio";
    // sem o Bambu Studio instalado: o item não aparece
    crate::fatiador::testes::fingir(None);
    ide.update(vcx, |i, cx| i.menu_arquivos(vec!["pecas/suporte.stl".into()], 10., 10., true, cx));
    assert!(!rotulos_do_menu(&ide, vcx).iter().any(|r| r == bambu));
    // instalado: aparece para um modelo e abre o arquivo (o caminho inteiro) no programa
    crate::fatiador::testes::fingir(Some("bambu-studio-falso"));
    ide.update(vcx, |i, cx| i.menu_arquivos(vec!["pecas/suporte.stl".into()], 10., 10., true, cx));
    redesenhar(vcx);
    assert!(rotulos_do_menu(&ide, vcx).iter().any(|r| r == bambu));
    let p = caixa(vcx, format!("menu:{bambu}")).center();
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
    let pedidos = crate::fatiador::testes::pedidos();
    assert_eq!(pedidos.len(), 1);
    assert_eq!(pedidos[0].0, std::path::PathBuf::from("bambu-studio-falso"));
    let esperado = d.path().join("pecas").join("suporte.stl");
    assert_eq!(pedidos[0].1.len(), 1);
    assert_eq!(std::fs::canonicalize(&pedidos[0].1[0]).unwrap(), std::fs::canonicalize(&esperado).unwrap());
    // vários modelos: todos de uma vez
    ide.update(vcx, |i, cx| i.menu_arquivos(vec!["pecas/suporte.stl".into(), "pecas/tampa.3mf".into()], 10., 10., true, cx));
    assert!(rotulos_do_menu(&ide, vcx).iter().any(|r| r == bambu));
    // um arquivo que não é modelo, sozinho ou no meio da seleção, e uma pasta: não
    for sel in [vec!["leia.md"], vec!["pecas/suporte.stl", "leia.md"], vec!["pecas"]] {
        ide.update(vcx, |i, cx| i.menu_arquivos(sel.iter().map(|s| s.to_string()).collect(), 10., 10., true, cx));
        assert!(!rotulos_do_menu(&ide, vcx).iter().any(|r| r == bambu), "{sel:?}");
    }
    // a aba do modelo também tem
    abrir(&ide, vcx, "pecas/suporte.stl");
    ide.update(vcx, |i, cx| i.menu_da_aba_de_arquivo("arquivo:pecas/suporte.stl".into(), 0, 10., 10., cx));
    assert!(rotulos_do_menu(&ide, vcx).iter().any(|r| r == bambu));
    crate::fatiador::testes::fingir(None);
}

/// Arrasta arquivos de fora da janela (como do Explorador) até `ate` e solta, olhando a tela antes de soltar.
fn arrastar_de_fora(vcx: &mut VisualTestContext, caminhos: &[std::path::PathBuf], ate: Point<Pixels>, antes_de_soltar: impl FnOnce(&mut VisualTestContext)) {
    let entrada = Point { x: ate.x, y: ate.y - gpui::px(60.) };
    vcx.simulate_event(gpui::FileDropEvent::Entered { position: entrada, paths: gpui::ExternalPaths(caminhos.iter().cloned().collect()) });
    vcx.run_until_parked();
    for k in 1..=4 {
        let f = k as f32 / 4.;
        vcx.simulate_event(gpui::FileDropEvent::Pending { position: Point { x: ate.x, y: entrada.y + (ate.y - entrada.y) * f } });
        vcx.run_until_parked();
    }
    redesenhar(vcx);
    antes_de_soltar(vcx);
    vcx.simulate_event(gpui::FileDropEvent::Submit { position: ate });
    vcx.run_until_parked();
    redesenhar(vcx);
}

#[test]
fn arquivos_de_fora_soltos_na_arvore_sao_copiados() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let d = sala(&[("a.txt", "a\n"), ("pasta/b.txt", "b\n")], &[]);
    // os de fora: um arquivo e uma pasta com um arquivo dentro, numa pasta que não é a do projeto
    let fora = sala(&[("novo.txt", "novo\n"), ("docs/leia.md", "# leia\n")], &[]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    let itens = [fora.path().join("novo.txt"), fora.path().join("docs")];

    // numa pasta: ela fica realçada e os dois vão para dentro dela (a pasta abre mostrando o que chegou)
    let pasta = caixa(vcx, "arv:pasta".into()).center();
    arrastar_de_fora(vcx, &itens, pasta, |vcx| {
        assert_eq!(ide.read_with(vcx, |i, _| i.zona_do_arrasto().map(str::to_string)), Some("pasta".into()));
    });
    assert!(ide.read_with(vcx, |i, _| i.confirmacao.is_none()), "copiar de fora não pergunta");
    assert_eq!(ler(d.path(), "pasta/novo.txt"), "novo\n");
    assert_eq!(ler(d.path(), "pasta/docs/leia.md"), "# leia\n");
    assert_eq!(ler(fora.path(), "novo.txt"), "novo\n", "o original fica onde estava");
    ide.read_with(vcx, |i, _| {
        assert!(i.abertas.contains("pasta"));
        assert!(i.selecao.contains("pasta/novo.txt") && i.selecao.contains("pasta/docs"));
    });
    assert!(ide.read_with(vcx, |i, _| i.zona_do_arrasto().is_none()), "nada fica realçado depois de soltar");

    // num arquivo: vai para a pasta dele; o nome repetido ganha um nome livre, como no Colar
    let b = caixa(vcx, "arv:pasta/b.txt".into()).center();
    arrastar_de_fora(vcx, &itens[..1], b, |_| {});
    assert_eq!(ler(d.path(), "pasta/novo-1.txt"), "novo\n");

    // no vazio: a pasta de cima
    let lado = caixa(vcx, "ide-lado".into());
    let vazio = Point { x: lado.center().x, y: lado.bottom() - gpui::px(20.) };
    arrastar_de_fora(vcx, &itens[..1], vazio, |vcx| {
        assert_eq!(ide.read_with(vcx, |i, _| i.zona_do_arrasto().map(str::to_string)), Some(String::new()));
    });
    assert_eq!(ler(d.path(), "novo.txt"), "novo\n");
}

/// Ctrl+Z com o foco na árvore desfaz o último mover (o item volta) e a cópia (ela vai para a lixeira), um de cada vez.
#[test]
fn ctrl_z_na_arvore_desfaz_o_mover_e_a_copia() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    sem_perguntar(&mut cx);
    let d = sala(&[("a.txt", "a\n"), ("b.txt", "b\n")], &["pasta"]);
    let (ide, vcx) = janela_com_ide(&mut cx, d.path());
    let atalhos = d.path().join("atalhos.json");
    vcx.update(|_, cx| crate::atalhos::iniciar_com(crate::atalhos::Atalhos::do_arquivo(atalhos), cx));
    // copia o b (Ctrl ao soltar) e move o a para a pasta
    arrastar_item(vcx, "b.txt", "pasta", Modifiers::control(), |_| {});
    arrastar_item(vcx, "a.txt", "pasta", Modifiers::none(), |_| {});
    assert!(d.path().join("pasta/a.txt").is_file() && d.path().join("pasta/b.txt").is_file() && !d.path().join("a.txt").exists());
    let ctrl_z = |vcx: &mut VisualTestContext| {
        ide.update_in(vcx, |i, window, cx| window.focus(&i.foco, cx));
        vcx.simulate_keystrokes("ctrl-z");
        redesenhar(vcx);
    };
    // o mover volta
    ctrl_z(vcx);
    assert_eq!(ler(d.path(), "a.txt"), "a\n");
    assert!(!d.path().join("pasta/a.txt").exists());
    // a cópia vai para a lixeira; o b de antes fica
    ctrl_z(vcx);
    assert!(!d.path().join("pasta/b.txt").exists());
    assert_eq!(ler(d.path(), "b.txt"), "b\n");
    // nada mais
    ctrl_z(vcx);
    assert!(ide.read_with(vcx, |i, _| i.feitos.is_empty()));
    assert_eq!(ler(d.path(), "a.txt"), "a\n");
}
