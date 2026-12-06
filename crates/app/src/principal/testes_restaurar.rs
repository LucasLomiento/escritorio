//! Os terminais que voltam ao reabrir o app (o guardado cujo shell não existe mais volta novo, no mesmo lugar) e a cor
//! e o ícone das abas deles, com o mouse e o teclado de verdade na janela de teste da GPUI. Os terminais nascem sem
//! processo (`Conversa::shells_de_teste`) e nenhum dos guardados existe na lista dos terminais do escritório de teste.

use super::testes_arrasto::{abas_do_painel, ide_de, janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{abrir, caixa, grupo_de, pasta_com, redesenhar};
use crate::painel::{Aba, CorTerminal, Divisao, IconeTerminal, Marca, TerminalGuardado};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn clique_direito(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    let nada = Modifiers::none();
    vcx.simulate_mouse_move(p, None, nada);
    vcx.simulate_mouse_down(p, MouseButton::Right, nada);
    vcx.simulate_mouse_up(p, MouseButton::Right, nada);
    redesenhar(vcx);
}

fn teclas(vcx: &mut VisualTestContext, k: &str) {
    vcx.simulate_keystrokes(k);
    redesenhar(vcx);
}

fn tem(vcx: &mut VisualTestContext, seletor: &str) -> bool {
    let s: &'static str = Box::leak(seletor.to_string().into_boxed_str());
    vcx.debug_bounds(s).is_some()
}

fn rotulos_do_painel(painel: &Entity<crate::conversa::Conversa>, vcx: &mut VisualTestContext) -> Vec<String> {
    painel.read_with(vcx, |c, _| c.rotulos_do_menu()).expect("o menu abre")
}

/// A janela com a IDE da sala e o painel de baixo fechado, que abre os terminais sem processo (`teste-N`).
fn com_painel_fechado<'a>(cx: &'a mut TestAppContext, raiz: &std::path::Path, lugar: Lugar) -> (Entity<Principal>, Entity<crate::conversa::Conversa>, &'a mut VisualTestContext) {
    let (p, vcx) = janela(cx, snapshot(raiz, &["ag1"]), lugar);
    vcx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.update(vcx, |c, _| c.shells_de_teste = Some(0));
    (p, painel, vcx)
}

/// O que o app leu do `interface.json` ao abrir, como a principal põe no painel (os nomes e as marcas saem dele).
fn guardar_no_painel(painel: &Entity<crate::conversa::Conversa>, vcx: &mut VisualTestContext, abas: Vec<Aba>, divisoes: Vec<Divisao>, guardados: Vec<(&str, TerminalGuardado)>) {
    painel.update(vcx, |c, _| {
        c.painel = abas;
        c.divisoes = divisoes;
        c.guardados = guardados.into_iter().map(|(id, g)| (id.to_string(), g)).collect();
        c.nomes_shell = c.guardados.iter().filter_map(|(id, g)| Some((id.clone(), g.nome.clone()?))).collect();
        c.marcas_shell = c.guardados.iter().map(|(id, g)| (id.clone(), g.marca())).filter(|(_, m)| !m.vazia()).collect();
    });
}

fn restaurar_terminais(vcx: &mut VisualTestContext, sim: bool) {
    // só a global desta janela (gravar as preferências mexeria nas dos outros testes, que rodam juntos)
    vcx.update(|_, cx| {
        let mut p = crate::preferencias::Preferencias::global(cx).clone();
        p.restaurar_terminais = sim;
        cx.set_global(p);
    });
}

#[test]
fn cor_e_icone_pelo_menu_no_painel_e_no_editor() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel_fechado(&mut cx, pasta.path(), Lugar::Embaixo);
    teclas(vcx, "ctrl-j");
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into())]);
    assert!(!tem(vcx, "painel-cor:teste-1"), "sem cor, sem a risca");

    // "Mudar cor…" troca o menu pelo das cores (com "Sem cor", marcado agora)
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Mudar cor…");
    let v = rotulos_do_painel(&painel, vcx);
    assert_eq!(v, ["Vermelho", "Verde", "Amarelo", "Azul", "Roxo", "Ciano", "Sem cor"]);
    clicar(vcx, "menu:Verde");
    assert!(painel.read_with(vcx, |c, _| c.rotulos_do_menu()).is_none(), "o menu fecha");
    assert_eq!(painel.read_with(vcx, |c, _| c.marca_do_shell("teste-1")), Marca { cor: Some(CorTerminal::Verde), icone: None });
    assert!(tem(vcx, "painel-cor:teste-1"), "a risca da cor na aba");

    // "Mudar ícone…": os do app (o de sempre por último)
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Mudar ícone…");
    let v = rotulos_do_painel(&painel, vcx);
    assert_eq!(v.len(), IconeTerminal::TODOS.len() + 1);
    assert_eq!(v.last().map(String::as_str), Some("Ícone padrão"));
    clicar(vcx, "menu:Servidor");
    assert_eq!(painel.read_with(vcx, |c, _| c.marca_do_shell("teste-1")), Marca { cor: Some(CorTerminal::Verde), icone: Some(IconeTerminal::Servidor) });
    // fica guardado com o resto (o interface.json, para voltar ao reabrir o app)
    let salvo = p.read_with(vcx, |p, _| p.terminais_salvos.get("teste-1").cloned()).expect("o terminal guardado");
    assert_eq!((salvo.cor, salvo.icone), (Some(CorTerminal::Verde), Some(IconeTerminal::Servidor)));
    assert_eq!(salvo.cwd, p.read_with(vcx, |p, cx| p.pasta_do_projeto(cx).0));

    // vai para o editor com a cor e o ícone: a risca na aba de lá
    let ide = ide_de(&p, vcx);
    abrir(&ide, vcx, "a.txt");
    clique_direito(vcx, "painel-aba:shell:teste-1");
    clicar(vcx, "menu:Mover para o editor");
    assert_eq!(grupo_de(&ide, vcx, "shell:teste-1"), vec![0]);
    let c = ide.read_with(vcx, |i, _| i.conversa_do_terminal("teste-1")).expect("a aba do terminal");
    assert_eq!(c.read_with(vcx, |c, _| c.marca_do_shell("teste-1")), Marca { cor: Some(CorTerminal::Verde), icone: Some(IconeTerminal::Servidor) });
    assert!(painel.read_with(vcx, |c, _| c.marcas_shell.is_empty()), "saiu do painel com o terminal");
    assert!(tem(vcx, "aba-cor:shell:teste-1:0"));

    // no menu da aba do editor: a cor muda ali também ("Sem cor" tira a risca; o ícone fica)
    clique_direito(vcx, "aba:shell:teste-1:0");
    clicar(vcx, "menu:Mudar cor…");
    assert_eq!(ide.read_with(vcx, |i, _| i.rotulos_do_menu()).expect("o menu das cores").len(), 7);
    clicar(vcx, "menu:Sem cor");
    assert_eq!(c.read_with(vcx, |c, _| c.marca_do_shell("teste-1")), Marca { cor: None, icone: Some(IconeTerminal::Servidor) });
    assert!(!tem(vcx, "aba-cor:shell:teste-1:0"));
    clique_direito(vcx, "aba:shell:teste-1:0");
    clicar(vcx, "menu:Mudar cor…");
    clicar(vcx, "menu:Roxo");
    assert!(tem(vcx, "aba-cor:shell:teste-1:0"));
    // a aba guarda o que voltar com a sala
    let g = ide.read_with(vcx, |i, cx| i.guardado_do_terminal("teste-1", cx)).expect("o guardado da aba");
    assert_eq!((g.cor, g.icone), (Some(CorTerminal::Roxo), Some(IconeTerminal::Servidor)));

    // fecha e Ctrl+Shift+T: o terminal novo vem com a cor e o ícone do fechado
    clicar(vcx, "aba:shell:teste-1:0");
    ide.update_in(vcx, |i, w, cx| i.focar_de_teste(w, cx));
    redesenhar(vcx);
    teclas(vcx, "ctrl-w");
    assert!(ide.read_with(vcx, |i, _| i.terminais()).is_empty());
    teclas(vcx, "ctrl-shift-t");
    let terminais = ide.read_with(vcx, |i, _| i.terminais());
    assert_eq!(terminais.len(), 1);
    let (pty, c) = terminais[0].clone();
    assert_ne!(pty, "teste-1");
    assert_eq!(c.read_with(vcx, |c, _| c.marca_do_shell(&pty)), Marca { cor: Some(CorTerminal::Roxo), icone: Some(IconeTerminal::Servidor) });
    assert!(tem(vcx, &format!("aba-cor:shell:{pty}:0")));
}

#[test]
fn terminais_guardados_sem_shell_voltam_novos_no_mesmo_lugar() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel_fechado(&mut cx, pasta.path(), Lugar::Embaixo);
    let cwd = pasta.path().to_string_lossy().to_string();
    let bash = Some((std::path::PathBuf::from("/bin/bash"), vec!["-l".to_string()]));
    // o computador reiniciou: nenhum dos três existe mais. O "a" numa aba; o "b" e o "c" num grupo dividido (o "c" ativo,
    // mais largo). O "b" é das versões anteriores (só o nome: sem a pasta, volta na do projeto).
    guardar_no_painel(
        &painel,
        vcx,
        vec![Aba::Shell("velho-a".into()), Aba::Shell("velho-b".into())],
        vec![Divisao { terminais: vec!["velho-b".into(), "velho-c".into()], larguras: vec![0.3, 0.7], ativo: "velho-c".into() }],
        vec![
            ("velho-a", TerminalGuardado { cwd: cwd.clone(), nome: Some("servidor".into()), shell: bash.clone(), cor: Some(CorTerminal::Verde), icone: Some(IconeTerminal::Servidor), ..Default::default() }),
            ("velho-b", TerminalGuardado { nome: Some("build".into()), ..Default::default() }),
            ("velho-c", TerminalGuardado { cwd: cwd.clone(), ..Default::default() }),
        ],
    );
    // Ctrl+J: o painel abre com eles (nenhum terminal "+" a mais)
    teclas(vcx, "ctrl-j");
    redesenhar(vcx);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into()), Aba::Shell("teste-2".into())]);
    assert_eq!(painel.read_with(vcx, |c, _| c.shells_de_teste), Some(3), "um novo para cada guardado, nenhum a mais");
    let divs = painel.read_with(vcx, |c, _| c.divisoes.clone());
    assert_eq!(divs, vec![Divisao { terminais: vec!["teste-2".into(), "teste-3".into()], larguras: vec![0.3, 0.7], ativo: "teste-3".into() }]);
    // com o nome, a cor, o ícone e o shell de antes, na pasta de antes (a do projeto, para o que não a guardou)
    painel.read_with(vcx, |c, cx| {
        assert_eq!(c.nomes_shell.get("teste-1").map(String::as_str), Some("servidor"));
        assert_eq!(c.nomes_shell.get("teste-2").map(String::as_str), Some("build"));
        assert_eq!(c.marca_do_shell("teste-1"), Marca { cor: Some(CorTerminal::Verde), icone: Some(IconeTerminal::Servidor) });
        let g = c.guardado_de("teste-1", cx);
        assert_eq!((g.cwd.as_str(), g.shell.clone()), (cwd.as_str(), bash.clone()));
        assert!(c.guardados.is_empty() && c.nomes_shell.keys().all(|k| k.starts_with("teste-")), "os velhos foram esquecidos");
    });
    let do_projeto = p.read_with(vcx, |p, cx| p.pasta_do_projeto(cx).0);
    assert_eq!(painel.read_with(vcx, |c, cx| c.guardado_de("teste-2", cx).cwd), do_projeto);
    // à vista o primeiro, com a linha "Sessão restaurada" (só na tela do app); o × a esconde
    assert_eq!(painel.read_with(vcx, |c, _| c.shell_ativo()).as_deref(), Some("teste-1"));
    assert!(tem(vcx, "painel-cor:teste-1"));
    assert!(tem(vcx, "terminal-restaurado:teste-1"));
    assert!(painel.read_with(vcx, |c, _| c.restaurado("teste-2") && c.restaurado("teste-3")));
    clicar(vcx, "restaurado-fechar:teste-1");
    assert!(!tem(vcx, "terminal-restaurado:teste-1"));
    assert!(!painel.read_with(vcx, |c, _| c.restaurado("teste-1")));
    // o lugar novo fica guardado (o interface.json)
    let salvos = p.read_with(vcx, |p, _| p.terminais_salvos.clone());
    let mut ids: Vec<&String> = salvos.keys().collect();
    ids.sort();
    assert_eq!(ids, ["teste-1", "teste-2", "teste-3"]);
    assert_eq!(salvos["teste-1"].nome.as_deref(), Some("servidor"));
}

#[test]
fn com_a_preferencia_desligada_os_guardados_sem_shell_saem() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, painel, vcx) = com_painel_fechado(&mut cx, pasta.path(), Lugar::Embaixo);
    restaurar_terminais(vcx, false);
    let cwd = pasta.path().to_string_lossy().to_string();
    guardar_no_painel(&painel, vcx, vec![Aba::Shell("velho-a".into())], vec![], vec![("velho-a", TerminalGuardado { cwd, nome: Some("servidor".into()), ..Default::default() })]);
    // nada para mostrar: o Ctrl+J abre um terminal comum, e o guardado sai das abas (e do que se guarda)
    teclas(vcx, "ctrl-j");
    redesenhar(vcx);
    assert_eq!(abas_do_painel(&p, vcx), vec![Aba::Shell("teste-1".into())]);
    assert_eq!(painel.read_with(vcx, |c, _| c.shells_de_teste), Some(1));
    assert!(painel.read_with(vcx, |c, _| c.guardados.is_empty() && !c.nomes_shell.contains_key("velho-a") && !c.restaurado("teste-1")));
    assert!(!tem(vcx, "terminal-restaurado:teste-1"));
}

/// A aba de terminal guardada com a sala (no `ide-abas.json`) cujo shell não existe mais.
fn sala_com_terminal_guardado(ide: &Entity<crate::ide::Ide>, vcx: &mut VisualTestContext, pasta: &std::path::Path) -> std::path::PathBuf {
    let memoria = pasta.join("memoria.json");
    let raiz = ide.read_with(vcx, |i, _| i.chave_da_sala());
    let guardado = serde_json::json!({ "versao": 1, "projetos": [{
        "raiz": raiz, "em": 1, "grupos": 2, "grupo_foco": 0,
        "abas": [
            { "caminho": "a.txt", "grupo": 0 },
            { "caminho": "", "grupo": 1, "terminal": "velho-e", "nome": "servidor",
              "guardado": { "cwd": pasta.to_string_lossy(), "nome": "servidor", "cor": "azul", "icone": "banco" } }
        ],
        "ativas": ["arquivo:a.txt", "shell:velho-e"]
    }]});
    std::fs::write(&memoria, guardado.to_string()).unwrap();
    memoria
}

#[test]
fn terminal_guardado_do_editor_volta_novo_na_aba_dele() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, _painel, vcx) = com_painel_fechado(&mut cx, pasta.path(), Lugar::Editor);
    let ide = ide_de(&p, vcx);
    let memoria = sala_com_terminal_guardado(&ide, vcx, pasta.path());
    ide.update(vcx, |i, _| i.lembrar_de_novo(memoria));
    redesenhar(vcx);
    redesenhar(vcx);
    let terminais = ide.read_with(vcx, |i, _| i.terminais());
    assert_eq!(terminais.len(), 1, "a aba do terminal voltou");
    let (pty, c) = terminais[0].clone();
    assert_eq!(pty, "teste-1", "um terminal novo no lugar do que não existe mais");
    assert_eq!(grupo_de(&ide, vcx, "shell:teste-1"), vec![1]);
    assert_eq!(c.read_with(vcx, |c, _| c.titulo_da_aba()), ("servidor".to_string(), true));
    assert_eq!(c.read_with(vcx, |c, _| c.marca_do_shell("teste-1")), Marca { cor: Some(CorTerminal::Azul), icone: Some(IconeTerminal::Banco) });
    assert_eq!(c.read_with(vcx, |c, _| c.cwd.clone()), Some(pasta.path().to_string_lossy().to_string()));
    assert!(c.read_with(vcx, |c, _| c.restaurado("teste-1")));
    assert!(tem(vcx, "aba-cor:shell:teste-1:1"));
    assert!(tem(vcx, "terminal-restaurado:teste-1"));
}

#[test]
fn terminal_guardado_do_editor_sai_com_a_preferencia_desligada() {
    let pasta = pasta_com(&["a.txt"]);
    let mut cx = TestAppContext::single();
    let (p, _painel, vcx) = com_painel_fechado(&mut cx, pasta.path(), Lugar::Editor);
    restaurar_terminais(vcx, false);
    let ide = ide_de(&p, vcx);
    let memoria = sala_com_terminal_guardado(&ide, vcx, pasta.path());
    ide.update(vcx, |i, _| i.lembrar_de_novo(memoria));
    redesenhar(vcx);
    redesenhar(vcx);
    assert!(ide.read_with(vcx, |i, _| i.terminais()).is_empty());
    // a aba sai, e o grupo que só tinha ela fecha
    assert_eq!(ide.read_with(vcx, |i, _| i.ids_das_abas()), ["arquivo:a.txt"]);
    assert_eq!(grupo_de(&ide, vcx, "arquivo:a.txt"), vec![0]);
}
