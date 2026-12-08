//! O registro dos atalhos: as teclas padrão sem conflito, ler e escrever as teclas, o casamento com o evento (como cada
//! tecla chegava antes), os conflitos, as reservadas e o arquivo.

use super::*;
use gpui::Modifiers;

/// Um evento de tecla: `mods` com c (Ctrl), a (Alt), s (Shift), p (Win).
fn ev(key: &str, mods: &str, key_char: Option<&str>) -> Keystroke {
    Keystroke {
        modifiers: Modifiers { control: mods.contains('c'), alt: mods.contains('a'), shift: mods.contains('s'), platform: mods.contains('p'), function: false },
        key: key.into(),
        key_char: key_char.map(Into::into),
    }
}

fn padrao() -> Atalhos {
    Atalhos::default()
}

#[test]
fn ids_unicos_e_todas_as_acoes_definidas() {
    let ids: std::collections::HashSet<_> = DEFS.iter().map(|d| d.id).collect();
    assert_eq!(ids.len(), DEFS.len(), "ids repetidos");
    let acoes: std::collections::HashSet<_> = DEFS.iter().map(|d| d.acao).collect();
    assert_eq!(acoes.len(), DEFS.len(), "ação definida duas vezes");
    for d in DEFS {
        assert!(d.id.is_ascii() && !d.id.contains(' '), "id sem acento nem espaço: {}", d.id);
        assert_eq!(Acao::do_id(d.id), Some(d.acao));
        assert!(!d.nome.is_empty());
        // toda tecla padrão se lê, e volta igual ao texto
        for p in d.padrao {
            let t = Tecla::ler(p.tecla).unwrap_or_else(|| panic!("{} não lê {}", d.id, p.tecla));
            assert_eq!(t.texto(), p.tecla, "{}: a tecla padrão já na forma de guardar", d.id);
        }
        assert!(!d.padrao.is_empty(), "{} sem tecla padrão", d.id);
    }
}

#[test]
fn as_teclas_padrao_nao_tem_conflito() {
    let a = padrao();
    for d in DEFS {
        for t in Atalhos::padrao(d.acao) {
            let c = a.conflitos(d.acao, &t);
            assert!(c.is_empty(), "{} ({}) em conflito com {:?}", d.id, t.texto(), c);
        }
    }
}

#[test]
fn ler_e_escrever_teclas() {
    let c = Combinacao::ler("ctrl-shift-5").unwrap();
    assert!(c.ctrl && c.shift && !c.alt && c.tecla == "5");
    assert_eq!(c.texto(), "ctrl-shift-5");
    assert_eq!(c.mostrar(), "Ctrl+Shift+5");
    // os modificadores em qualquer ordem e maiúsculas
    assert_eq!(Combinacao::ler("Shift-CTRL-j").unwrap().texto(), "ctrl-shift-j");
    // a letra maiúscula sozinha é Shift + a letra
    assert_eq!(Combinacao::ler("D").unwrap().texto(), "shift-d");
    // o hífen como tecla
    assert_eq!(Combinacao::ler("ctrl--").unwrap().tecla, "-");
    assert_eq!(Combinacao::ler("alt-z").unwrap().mostrar(), "Alt+Z");
    assert_eq!(Combinacao::ler("f12").unwrap().mostrar(), "F12");
    assert_eq!(Combinacao::ler("escape").unwrap().mostrar(), "Esc");
    assert_eq!(Combinacao::ler("ctrl-`").unwrap().mostrar(), "Ctrl+`");
    assert_eq!(Combinacao::ler("?").unwrap().mostrar(), "?");
    // o que não é tecla
    for ruim in ["", "ctrl-", "ctrl-shift", "hyper-j", "ctrl-nada", "f25", "ctrl-a b"] {
        assert!(Combinacao::ler(ruim).is_none(), "{ruim:?} não devia ler");
    }
    // a sequência do editor
    let s = Tecla::ler("ctrl-k ctrl-i").unwrap();
    assert_eq!(s.0.len(), 2);
    assert_eq!(s.texto(), "ctrl-k ctrl-i");
    assert_eq!(s.mostrar(), "Ctrl+K Ctrl+I");
    // o símbolo com Ctrl fica guardado como Shift + a tecla (Ctrl+% é Ctrl+Shift+5); sozinho, o símbolo
    assert_eq!(Tecla::ler("ctrl-%").unwrap().texto(), "ctrl-shift-5");
    assert_eq!(Tecla::ler("shift-/").unwrap().texto(), "?");
    assert_eq!(Combinacao::do_evento(&ev("%", "c", None)).texto(), "ctrl-shift-5");
    assert_eq!(Combinacao::do_evento(&ev(">", "c", None)).texto(), "ctrl-shift-.");
    assert_eq!(Combinacao::do_evento(&ev("j", "cs", None)).texto(), "ctrl-shift-j");
}

#[test]
fn o_padrao_pega_as_mesmas_teclas_de_antes() {
    let a = padrao();
    let sim = |acao: Acao, k: Keystroke| assert!(a.bate(acao, &k), "{acao:?} devia pegar {k:?}");
    let nao = |acao: Acao, k: Keystroke| assert!(!a.bate(acao, &k), "{acao:?} não devia pegar {k:?}");
    // a janela: a letra digitada, com ou sem Shift; nunca com Ctrl ou Alt
    sim(Acao::MeuDia, ev("d", "", Some("d")));
    sim(Acao::MeuDia, ev("d", "s", Some("D")));
    nao(Acao::MeuDia, ev("d", "c", None));
    nao(Acao::MeuDia, ev("d", "a", None));
    sim(Acao::Ajuda, ev("/", "s", Some("?")));
    sim(Acao::Ajuda, ev("?", "", Some("?")));
    nao(Acao::BuscarAgente, ev("/", "s", Some("?")));
    sim(Acao::BuscarAgente, ev("/", "", Some("/")));
    // o "[" do ABNT2 chega como outra tecla com o caractere certo
    sim(Acao::AlternarLateral, ev("]", "", Some("[")));
    // o painel: Ctrl+`, Ctrl+' (ABNT2) e Ctrl+J; Ctrl+Shift+J não
    sim(Acao::AlternarPainel, ev("`", "c", None));
    sim(Acao::AlternarPainel, ev("'", "c", None));
    sim(Acao::AlternarPainel, ev("`", "cs", None));
    sim(Acao::AlternarPainel, ev("j", "c", None));
    nao(Acao::AlternarPainel, ev("j", "cs", None));
    nao(Acao::AlternarPainel, ev("j", "ca", None));
    // Ctrl+Shift+5: com o 5 e Shift (Linux, testes) ou o % sem Shift (Windows)
    sim(Acao::DividirTerminal, ev("5", "cs", None));
    sim(Acao::DividirTerminal, ev("%", "c", None));
    nao(Acao::DividirTerminal, ev("5", "c", None));
    sim(Acao::ReabrirAba, ev("t", "cs", None));
    nao(Acao::ReabrirAba, ev("t", "c", None));
    // Ctrl+> com o ponto e Shift, ou o > (e o Alt tolerado, como antes)
    sim(Acao::MencionarSelecao, ev(".", "cs", None));
    sim(Acao::MencionarSelecao, ev(">", "c", None));
    sim(Acao::MencionarSelecao, ev(">", "ca", None));
    nao(Acao::MencionarSelecao, ev(".", "c", None));
    // a árvore: F2 também com Shift (como antes), nunca com Ctrl
    sim(Acao::ArvoreRenomear, ev("f2", "", None));
    sim(Acao::ArvoreRenomear, ev("f2", "s", None));
    nao(Acao::ArvoreRenomear, ev("f2", "c", None));
    sim(Acao::ArvoreCopiar, ev("c", "c", None));
    nao(Acao::ArvoreCopiar, ev("c", "ca", None));
    sim(Acao::ArvoreCopiarCaminho, ev("c", "ca", None));
    sim(Acao::ArvoreCopiarRelativo, ev("c", "cas", None));
    // as abas: Ctrl+Tab e Ctrl+Shift+Tab
    sim(Acao::ProximaAba, ev("tab", "c", None));
    nao(Acao::ProximaAba, ev("tab", "cs", None));
    sim(Acao::AbaAnterior, ev("tab", "cs", None));
    sim(Acao::DividirEditor, ev("\\", "c", None));
    sim(Acao::QuebraDeLinha, ev("z", "a", None));
    nao(Acao::QuebraDeLinha, ev("z", "ac", None));
    // a conversa
    sim(Acao::TrocarModo, ev("tab", "s", None));
    nao(Acao::TrocarModo, ev("tab", "", None));
    sim(Acao::Microfone, ev("d", "c", None));
    nao(Acao::Microfone, ev("d", "cs", None));
    sim(Acao::Interromper, ev("escape", "", None));
    nao(Acao::Interromper, ev("escape", "c", None));
    // o terminal
    sim(Acao::TerminalBuscar, ev("f", "c", None));
    nao(Acao::TerminalBuscar, ev("f", "ca", None));
    sim(Acao::TerminalCopiar, ev("c", "cs", None));
    sim(Acao::TerminalCopiar, ev("insert", "c", None));
    nao(Acao::TerminalCopiar, ev("c", "c", None));
    sim(Acao::TerminalColar, ev("v", "cs", None));
    sim(Acao::TerminalColar, ev("insert", "s", None));
    assert_eq!(a.bate(Acao::TerminalColar, &ev("v", "c", None)), cfg!(windows), "Ctrl+V cola só no Windows");
    sim(Acao::TerminalPaginaAcima, ev("pageup", "s", None));
    sim(Acao::TerminalPaginaAcima, ev("pageup", "cs", None));
    // o commit
    sim(Acao::Commit, ev("enter", "c", None));
    nao(Acao::Commit, ev("enter", "", None));
}

#[test]
fn trocar_tirar_e_voltar_ao_padrao() {
    let mut a = padrao();
    let nova = Tecla::ler("ctrl-shift-j").unwrap();
    a.definir(Acao::AlternarPainel, vec![nova.clone()]);
    assert!(a.mudou(Acao::AlternarPainel));
    assert!(a.bate(Acao::AlternarPainel, &ev("j", "cs", None)));
    assert!(!a.bate(Acao::AlternarPainel, &ev("j", "c", None)), "a tecla antiga deixa de valer");
    // a trocada não tolera mais nada
    assert!(!a.bate(Acao::AlternarPainel, &ev("j", "cas", None)));
    assert_eq!(a.rotulo(Acao::AlternarPainel), "Ctrl+Shift+J");
    // sem tecla
    a.definir(Acao::AlternarPainel, vec![]);
    assert!(a.mudou(Acao::AlternarPainel));
    assert_eq!(a.rotulo(Acao::AlternarPainel), "");
    assert!(!a.bate(Acao::AlternarPainel, &ev("j", "c", None)));
    // igual ao padrão: deixa de estar mudada
    a.definir(Acao::AlternarPainel, Atalhos::padrao(Acao::AlternarPainel));
    assert!(!a.mudou(Acao::AlternarPainel));
    // o rótulo esconde a variante do ABNT2
    assert_eq!(a.rotulo(Acao::AlternarPainel), "Ctrl+` ou Ctrl+J");
    a.definir(Acao::Salvar, vec![Tecla::ler("ctrl-alt-s").unwrap()]);
    a.voltar_ao_padrao(Acao::Salvar);
    assert!(!a.mudou(Acao::Salvar));
    a.definir(Acao::Salvar, vec![Tecla::ler("ctrl-alt-s").unwrap()]);
    a.voltar_todos();
    assert!(!a.alguma_mudou());
    // a captura desliga todos os atalhos
    a.capturando = true;
    assert!(!a.bate(Acao::Salvar, &ev("s", "c", None)));
}

#[test]
fn atalhos_da_conversa_como_os_da_extensao() {
    let mut a = padrao();
    // Ctrl+Alt+↑/↓: os seus prompts, na conversa
    assert!(a.bate(Acao::PromptAnterior, &ev("up", "ca", None)));
    assert!(a.bate(Acao::ProximoPrompt, &ev("down", "ca", None)));
    assert!(!a.bate(Acao::PromptAnterior, &ev("up", "", None)), "a seta sozinha é do histórico da caixa");
    assert_eq!(Acao::PromptAnterior.def().contexto, Contexto::Conversa);
    // a caixa e a sessão nova valem em qualquer lugar (até num terminal)
    assert!(a.bate(Acao::FocarCaixa, &ev("k", "cs", None)));
    assert!(a.bate(Acao::NovaSessao, &ev("n", "cs", None)));
    assert_eq!((Acao::FocarCaixa.def().contexto, Acao::NovaSessao.def().contexto), (Contexto::Global, Contexto::Global));
    assert_eq!(Acao::do_id("conversation.focus_input"), Some(Acao::FocarCaixa));
    assert_eq!(Acao::do_id("session.new"), Some(Acao::NovaSessao));
    // aparecem nas Configurações (categoria Conversa e Geral) e trocam como as outras
    assert_eq!(Acao::ProximoPrompt.def().categoria, Categoria::Conversa);
    a.definir(Acao::ProximoPrompt, vec![Tecla::ler("alt-pagedown").unwrap()]);
    assert!(a.bate(Acao::ProximoPrompt, &ev("pagedown", "a", None)));
    assert!(!a.bate(Acao::ProximoPrompt, &ev("down", "ca", None)));
    assert_eq!(a.rotulo(Acao::PromptAnterior), "Ctrl+Alt+↑");
}

#[test]
fn conflitos_no_mesmo_lugar() {
    let mut a = padrao();
    // Ctrl+J no lugar do Ctrl+S: o painel (em qualquer lugar) já usa
    let j = Tecla::ler("ctrl-j").unwrap();
    assert_eq!(a.conflitos(Acao::Salvar, &j), vec![Acao::AlternarPainel]);
    // Ctrl+F na IDE: só o editor e a conversa usam, e a IDE vale com o editor em foco
    let f = Tecla::ler("ctrl-f").unwrap();
    assert_eq!(a.conflitos(Acao::Salvar, &f), vec![Acao::BuscarNoArquivo]);
    // o F2 da árvore e o do editor não se cruzam
    assert!(a.conflitos(Acao::ArvoreRenomear, &Tecla::ler("f2").unwrap()).is_empty());
    // o "d" da janela pega o "D"
    assert_eq!(a.conflitos(Acao::AlternarFeed, &Tecla::ler("shift-d").unwrap()), vec![Acao::MeuDia]);
    // Ctrl+% é o Ctrl+Shift+5
    assert_eq!(a.conflitos(Acao::ReabrirAba, &Tecla::ler("ctrl-%").unwrap()), vec![Acao::DividirTerminal]);
    // trocar mesmo assim: sai da outra
    a.tirar_tecla(Acao::AlternarPainel, &j);
    a.definir(Acao::Salvar, vec![j.clone()]);
    assert_eq!(a.teclas(Acao::AlternarPainel).iter().map(|t| t.texto()).collect::<Vec<_>>(), vec!["ctrl-`", "ctrl-'"]);
    assert!(a.conflitos(Acao::Salvar, &j).is_empty());
}

#[test]
fn reservadas() {
    let t = |s: &str| Tecla::ler(s).unwrap();
    assert!(reservada(&t("alt-f4"), Acao::Salvar).is_some());
    assert!(reservada(&t("alt-tab"), Acao::Salvar).is_some());
    assert!(reservada(&t("cmd-e"), Acao::Salvar).is_some());
    assert!(reservada(&t("ctrl-c"), Acao::AlternarPainel).is_some(), "o Ctrl+C do terminal");
    assert!(reservada(&t("ctrl-c"), Acao::ArvoreCopiar).is_none());
    // sem Ctrl nem Alt, só na janela
    assert!(reservada(&t("j"), Acao::AlternarPainel).is_some());
    assert!(reservada(&t("j"), Acao::MeuDia).is_none());
    assert!(reservada(&t("f5"), Acao::AlternarPainel).is_none());
    assert!(reservada(&t("ctrl-shift-j"), Acao::AlternarPainel).is_none());
    // as padrão nunca são reservadas
    for d in DEFS {
        for p in d.padrao {
            assert!(reservada(&Tecla::ler(p.tecla).unwrap(), d.acao).is_none(), "{} {}", d.id, p.tecla);
        }
    }
    assert!(tira_do_terminal(&t("ctrl-shift-j"), Acao::AlternarPainel));
    assert!(!tira_do_terminal(&t("ctrl-shift-j"), Acao::Salvar));
}

#[test]
fn gravar_e_ler_o_arquivo() {
    let pasta = tempfile::tempdir().unwrap();
    let arq = pasta.path().join("atalhos.json");
    let mut a = Atalhos::do_arquivo(arq.clone());
    assert!(!a.alguma_mudou() && a.aviso.is_none(), "sem arquivo: o padrão, sem aviso");
    a.definir(Acao::AlternarPainel, vec![Tecla::ler("ctrl-shift-j").unwrap()]);
    a.definir(Acao::AlternarFeed, vec![]);
    a.definir(Acao::MostrarHover, vec![Tecla::ler("ctrl-k ctrl-h").unwrap(), Tecla::ler("f9").unwrap()]);
    a.gravar().unwrap();
    let texto = std::fs::read_to_string(&arq).unwrap();
    // legível, só as diferenças, na ordem da lista
    let v: serde_json::Value = serde_json::from_str(&texto).unwrap();
    assert_eq!(
        v,
        serde_json::json!([
            { "acao": "app.toggle_feed", "tecla": "" },
            { "acao": "panel.toggle", "tecla": "ctrl-shift-j" },
            { "acao": "editor.show_hover", "tecla": "ctrl-k ctrl-h" },
            { "acao": "editor.show_hover", "tecla": "f9" },
        ])
    );
    assert!(!pasta.path().join("atalhos.json.tmp").exists(), "o temporário vira o arquivo");
    let b = Atalhos::do_arquivo(arq.clone());
    assert!(b.aviso.is_none());
    assert_eq!(b.teclas(Acao::AlternarPainel), vec![Tecla::ler("ctrl-shift-j").unwrap()]);
    assert!(b.teclas(Acao::AlternarFeed).is_empty() && b.mudou(Acao::AlternarFeed));
    assert_eq!(b.teclas(Acao::MostrarHover).len(), 2);
    assert!(!b.mudou(Acao::Salvar));
    // tudo de volta ao padrão: o arquivo some
    let mut c = b.clone();
    c.voltar_todos();
    c.gravar().unwrap();
    assert!(!arq.exists());
}

#[test]
fn arquivo_invalido_vale_o_padrao_com_aviso() {
    let pasta = tempfile::tempdir().unwrap();
    let arq = pasta.path().join("atalhos.json");
    std::fs::write(&arq, "{ isto não é json").unwrap();
    let a = Atalhos::do_arquivo(arq.clone());
    assert!(!a.alguma_mudou());
    assert!(a.aviso.as_deref().is_some_and(|x| x.contains("atalhos.json")), "{:?}", a.aviso);
    // um objeto no lugar da lista também
    std::fs::write(&arq, r#"{"acao": "panel.toggle", "tecla": "ctrl-shift-j"}"#).unwrap();
    assert!(Atalhos::do_arquivo(arq.clone()).aviso.is_some());
    // as entradas ruins ficam de fora; as boas valem
    std::fs::write(
        &arq,
        r#"[{"acao": "nao.existe", "tecla": "ctrl-q"}, {"acao": "panel.toggle", "tecla": "ctrl-nada"}, {"acao": "ide.save", "tecla": "ctrl-k ctrl-s"}, {"acao": "app.toggle_feed", "tecla": "f6"}]"#,
    )
    .unwrap();
    let a = Atalhos::do_arquivo(arq);
    let aviso = a.aviso.clone().unwrap();
    assert!(aviso.contains("nao.existe") && aviso.contains("ctrl-nada") && aviso.contains("ctrl-k ctrl-s"), "{aviso}");
    assert_eq!(a.teclas(Acao::AlternarFeed), vec![Tecla::ler("f6").unwrap()]);
    // a ação com a tecla ruim fica sem tecla nenhuma? Não: só a entrada sai (sem outra, fica mudada e vazia)
    assert!(a.teclas(Acao::AlternarPainel).is_empty());
}

#[test]
fn marcadores_no_texto() {
    let app = padrao();
    let _ = app;
    // a troca dos {id} usa o mesmo rótulo; sem App aqui, confere o nome do marcador
    let d = Acao::BuscarArquivo.def();
    assert_eq!(format!("{{{}}}", d.id.replace('.', "_")), "{ide_quick_open}");
}

#[test]
fn busca_da_lista_pela_tecla() {
    let a = padrao();
    let achados = super::editor::linhas(&a, "ctrl+j");
    assert_eq!(achados, vec![(Acao::AlternarPainel, Some(2))]);
    assert!(super::editor::linhas(&a, "Ctrl + J").contains(&(Acao::AlternarPainel, Some(2))));
    // pelo nome, sem acento, e pela categoria
    assert!(super::editor::linhas(&a, "arvore lixeira").contains(&(Acao::ArvoreLixeira, Some(0))));
    assert!(super::editor::linhas(&a, "panel.toggle").iter().all(|(x, _)| *x == Acao::AlternarPainel));
    assert_eq!(super::editor::linhas(&a, "").len(), DEFS.iter().map(|d| d.padrao.len()).sum::<usize>());
}
