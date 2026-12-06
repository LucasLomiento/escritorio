//! Arrastar abas com o mouse, pelo mesmo caminho do mouse de verdade: os eventos entram na janela (de teste) da GPUI
//! como entrariam do sistema, com um quadro desenhado entre um e outro. E as abas das sessões lembradas por sala.

use super::*;
use gpui::{AppContext, Bounds, Modifiers, Pixels, Point, TestAppContext, VisualTestContext};

pub(crate) fn preparar(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(crate::preferencias::Preferencias::default());
        cx.set_global(crate::tema::montar(None, true, crate::tema::Fontes::default()));
    });
}

pub(crate) fn caixa(vcx: &mut VisualTestContext, seletor: String) -> Bounds<Pixels> {
    let s: &'static str = Box::leak(seletor.clone().into_boxed_str());
    vcx.debug_bounds(s).unwrap_or_else(|| panic!("sem {seletor} na tela"))
}

/// Aperta em `de`, arrasta em passos até `ate` e solta (com um quadro entre cada evento, como o mouse de verdade).
pub(crate) fn arrastar(vcx: &mut VisualTestContext, de: Point<Pixels>, ate: Point<Pixels>) {
    arrastar_vendo(vcx, de, ate, |_| {});
}

/// Como `arrastar`, olhando a tela (`antes_de_soltar`) com o mouse já parado em cima do destino.
pub(crate) fn arrastar_vendo(vcx: &mut VisualTestContext, de: Point<Pixels>, ate: Point<Pixels>, antes_de_soltar: impl FnOnce(&mut VisualTestContext)) {
    let nada = Modifiers::none();
    vcx.simulate_mouse_move(de, None, nada);
    vcx.run_until_parked();
    vcx.simulate_mouse_down(de, MouseButton::Left, nada);
    vcx.run_until_parked();
    for k in 1..=8 {
        let f = k as f32 / 8.;
        let p = Point { x: de.x + (ate.x - de.x) * f, y: de.y + (ate.y - de.y) * f };
        vcx.simulate_mouse_move(p, MouseButton::Left, nada);
        vcx.run_until_parked();
    }
    // mais um quadro parado em cima (o destino marcado aparece no desenho depois do movimento)
    vcx.simulate_mouse_move(ate, MouseButton::Left, nada);
    vcx.run_until_parked();
    antes_de_soltar(vcx);
    vcx.simulate_mouse_up(ate, MouseButton::Left, nada);
    vcx.run_until_parked();
}

pub(crate) fn pasta_com(arquivos: &[&str]) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for a in arquivos {
        std::fs::write(d.path().join(a), format!("{a}\n")).unwrap();
    }
    d
}

/// Uma IDE numa janela (com a raiz do gpui-kit em volta, como no app), com as abas lembradas em `memoria` e as
/// conversas das abas guardadas criadas por `nova`.
fn janela_com_ide_lembrando<'a>(cx: &'a mut TestAppContext, raiz: &std::path::Path, memoria: &std::path::Path, nova: Option<NovaConversa>) -> (Entity<Ide>, &'a mut VisualTestContext) {
    janela_com_ide_e_terminais(cx, raiz, memoria, nova, None)
}

/// A mesma, com os terminais das abas guardadas criados por `novo`.
fn janela_com_ide_e_terminais<'a>(cx: &'a mut TestAppContext, raiz: &std::path::Path, memoria: &std::path::Path, nova: Option<NovaConversa>, novo: Option<NovoTerminal>) -> (Entity<Ide>, &'a mut VisualTestContext) {
    let ide_fora: std::rc::Rc<std::cell::RefCell<Option<Entity<Ide>>>> = Default::default();
    let guarda = ide_fora.clone();
    let (raiz, memoria) = (raiz.to_path_buf(), memoria.to_path_buf());
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let ide = cx.new(|cx| {
            let mut i = Ide::nova(raiz.clone(), "teste".into(), "teste".into(), cx);
            i.lembrar = lembrar::Lembrar::em(memoria.clone(), &raiz);
            i.nova_conversa = nova.clone();
            i.novo_terminal = novo.clone();
            i
        });
        *guarda.borrow_mut() = Some(ide.clone());
        gpui_kit::base::Root::new(ide, window, cx)
    });
    let ide = ide_fora.borrow().clone().unwrap();
    vcx.run_until_parked();
    (ide, vcx)
}

/// Uma IDE numa janela, com a memória das abas num arquivo à parte (dentro de `raiz`).
pub(crate) fn janela_com_ide<'a>(cx: &'a mut TestAppContext, raiz: &std::path::Path) -> (Entity<Ide>, &'a mut VisualTestContext) {
    let memoria = raiz.join("ide-abas-teste.json");
    janela_com_ide_lembrando(cx, raiz, &memoria, None)
}

pub(crate) fn abrir(ide: &Entity<Ide>, vcx: &mut VisualTestContext, rel: &str) {
    ide.update(vcx, |i, cx| i.abrir_caminho(rel, None, cx));
    vcx.run_until_parked();
    // o arquivo pedido abre no desenho seguinte
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    // fixa a aba (a provisória seria trocada pela próxima)
    ide.update(vcx, |i, _| i.abas.iter_mut().for_each(|a| a.provisoria = false));
}

pub(crate) fn grupo_de(ide: &Entity<Ide>, vcx: &mut VisualTestContext, id: &str) -> Vec<usize> {
    ide.read_with(vcx, |i, _| i.abas.iter().filter(|a| a.id == id).map(|a| a.grupo).collect())
}

pub(crate) fn dividir(ide: &Entity<Ide>, vcx: &mut VisualTestContext) {
    ide.update_in(vcx, |i, window, cx| i.dividir(window, cx));
    vcx.run_until_parked();
}

pub(crate) fn focar_grupo(ide: &Entity<Ide>, vcx: &mut VisualTestContext, g: usize) {
    ide.update(vcx, |i, cx| i.focar_grupo(g, cx));
    vcx.run_until_parked();
}

pub(crate) fn redesenhar(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
}

/// A conversa de um agente (sem escritório: só o nome) para uma aba do editor.
fn conversa_de_teste(cx: &mut App, agente: &str) -> Entity<crate::conversa::Conversa> {
    let agente = agente.to_string();
    cx.new(|cx| {
        let mut c = crate::conversa::Conversa::nova();
        c.lugar = crate::lugar_conversa::Lugar::Editor;
        c.seguir(agente, cx);
        c
    })
}

/// A aba do editor de um terminal comum (sem processo) na pasta `/projeto`.
fn terminal_de_teste(cx: &mut App, pty: &str) -> Entity<crate::conversa::Conversa> {
    cx.new(|cx| {
        let mut c = crate::conversa::Conversa::nova();
        let vista = cx.new(|cx| terminal::TerminalView::new(cx, crate::terminal_ui::cores(crate::tema::Tema::global(cx))));
        c.terminal_do_editor_de_teste(pty, "/projeto", vista);
        c
    })
}

fn abrir_conversa_de_teste(ide: &Entity<Ide>, vcx: &mut VisualTestContext, agente: &str) {
    let c = vcx.update(|_, cx| conversa_de_teste(cx, agente));
    ide.update(vcx, |i, cx| i.abrir_conversa(agente, c, None, cx));
    redesenhar(vcx);
}

#[test]
fn aba_de_arquivo_vai_para_o_outro_grupo() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let pasta = pasta_com(&["a.txt", "b.txt"]);
    let (ide, vcx) = janela_com_ide(&mut cx, pasta.path());
    abrir(&ide, vcx, "a.txt");
    abrir(&ide, vcx, "b.txt");
    dividir(&ide, vcx);
    assert_eq!(grupo_de(&ide, vcx, "arquivo:a.txt"), vec![0]);
    let de = caixa(vcx, "aba:arquivo:a.txt:0".into()).center();
    let ate = caixa(vcx, "abas-fim:1".into()).center();
    arrastar_vendo(vcx, de, ate, |vcx| {
        // o fim da barra do outro grupo fica marcado
        let alvo = ide.read_with(vcx, |i, _| i.alvo);
        assert_eq!(alvo, Some(Alvo { grupo: 1, antes: None }));
    });
    assert_eq!(grupo_de(&ide, vcx, "arquivo:a.txt"), vec![1]);
}

#[test]
fn aba_da_conversa_vai_para_o_outro_grupo() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let pasta = pasta_com(&["a.txt", "b.txt"]);
    let (ide, vcx) = janela_com_ide(&mut cx, pasta.path());
    abrir(&ide, vcx, "a.txt");
    abrir(&ide, vcx, "b.txt");
    dividir(&ide, vcx);
    focar_grupo(&ide, vcx, 0);
    abrir_conversa_de_teste(&ide, vcx, "ag1");
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![0]);
    let de = caixa(vcx, "aba:conversa:ag1:0".into()).center();
    let ate = caixa(vcx, "abas-fim:1".into()).center();
    arrastar(vcx, de, ate);
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![1]);
    // não ficou cópia no grupo de onde saiu
    assert_eq!(ide.read_with(vcx, |i, _| i.abas.iter().filter(|a| a.eh_conversa()).count()), 1);
}

#[test]
fn aba_da_conversa_divide_o_editor() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let pasta = pasta_com(&["a.txt"]);
    let (ide, vcx) = janela_com_ide(&mut cx, pasta.path());
    abrir(&ide, vcx, "a.txt");
    abrir_conversa_de_teste(&ide, vcx, "ag1");
    let de = caixa(vcx, "aba:conversa:ag1:0".into()).center();
    let g = caixa(vcx, "ide-grupo:0".into());
    // a metade da direita do grupo, no conteúdo
    let ate = Point { x: g.right() - gpui::px(40.), y: g.center().y };
    arrastar_vendo(vcx, de, ate, |vcx| {
        let alvo = ide.read_with(vcx, |i, _| i.alvo);
        assert_eq!(alvo, Some(Alvo { grupo: 1, antes: None }), "a metade da direita marcada para dividir");
    });
    assert_eq!(ide.read_with(vcx, |i, _| i.grupos), 2);
    assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![1]);
    assert_eq!(grupo_de(&ide, vcx, "arquivo:a.txt"), vec![0]);
}

#[test]
fn varias_sessoes_cada_uma_na_sua_aba() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let pasta = pasta_com(&["a.txt"]);
    let (ide, vcx) = janela_com_ide(&mut cx, pasta.path());
    abrir(&ide, vcx, "a.txt");
    abrir_conversa_de_teste(&ide, vcx, "ag1");
    abrir_conversa_de_teste(&ide, vcx, "ag2");
    abrir(&ide, vcx, "a.txt");
    // abrir de novo a que já tem aba só a traz para a frente
    abrir_conversa_de_teste(&ide, vcx, "ag1");
    let ids: Vec<String> = ide.read_with(vcx, |i, _| i.abas.iter().map(|a| a.id.clone()).collect());
    assert_eq!(ids, vec!["arquivo:a.txt", "conversa:ag1", "conversa:ag2"]);
    assert!(ide.read_with(vcx, |i, _| i.conversa_a_vista("ag1")));
    // Ctrl+W (fechar a ativa) fecha só a aba da ag1
    ide.update(vcx, |i, cx| {
        let k = i.ativa().unwrap();
        i.fechar_aba(k, false, 0., 0., cx)
    });
    redesenhar(vcx);
    let ids: Vec<String> = ide.read_with(vcx, |i, _| i.abas.iter().map(|a| a.id.clone()).collect());
    assert_eq!(ids, vec!["arquivo:a.txt", "conversa:ag2"]);
}

#[test]
fn abas_das_sessoes_voltam_com_a_sala() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let pasta = pasta_com(&["a.txt"]);
    let memoria = pasta.path().join("memoria.json");
    {
        let (ide, vcx) = janela_com_ide_lembrando(&mut cx, pasta.path(), &memoria, None);
        abrir(&ide, vcx, "a.txt");
        abrir_conversa_de_teste(&ide, vcx, "ag1");
        dividir(&ide, vcx);
        abrir_conversa_de_teste(&ide, vcx, "ag2");
        assert_eq!(grupo_de(&ide, vcx, "conversa:ag1"), vec![1]);
        assert_eq!(grupo_de(&ide, vcx, "conversa:ag2"), vec![1]);
        ide.update(vcx, |i, cx| i.guardar_abas(cx));
    }
    let texto = std::fs::read_to_string(&memoria).unwrap();
    assert!(texto.contains("\"agente\": \"ag1\"") && texto.contains("\"agente\": \"ag2\""), "{texto}");
    // a sala abre de novo: a ag1 volta no lugar dela; a ag2 foi para o painel de baixo (a principal não a cria)
    let pedidos: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    let p2 = pedidos.clone();
    let nova: NovaConversa = std::rc::Rc::new(move |ag, cx| {
        p2.borrow_mut().push(ag.clone());
        (ag == "ag1").then(|| conversa_de_teste(cx, &ag))
    });
    let (ide, vcx) = janela_com_ide_lembrando(&mut cx, pasta.path(), &memoria, Some(nova));
    redesenhar(vcx);
    assert_eq!(*pedidos.borrow(), vec!["ag1".to_string(), "ag2".to_string()]);
    let ids: Vec<(String, usize)> = ide.read_with(vcx, |i, _| i.abas.iter().map(|a| (a.id.clone(), a.grupo)).collect());
    assert_eq!(ids, vec![("arquivo:a.txt".into(), 0), ("conversa:ag1".into(), 1)]);
    assert!(ide.read_with(vcx, |i, _| i.conversa_de("ag1").is_some() && i.conversa_de("ag2").is_none()));
}

#[test]
fn aba_unica_da_versao_anterior_nao_quebra_a_sala() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let pasta = pasta_com(&["a.txt"]);
    let memoria = pasta.path().join("memoria.json");
    let raiz = lembrar::chave(pasta.path());
    // o que a versão anterior gravava: a aba da conversa sem o agente, sozinha no grupo da direita
    let antigo = serde_json::json!({ "versao": 1, "projetos": [{
        "raiz": raiz, "em": 1, "grupos": 2, "grupo_foco": 1,
        "abas": [{ "caminho": "a.txt", "grupo": 0 }, { "caminho": "", "grupo": 1, "conversa": true }],
        "ativas": ["arquivo:a.txt", "conversa"]
    }]});
    std::fs::write(&memoria, antigo.to_string()).unwrap();
    let nova: NovaConversa = std::rc::Rc::new(|_, _| panic!("a aba antiga não tem agente para criar"));
    let (ide, vcx) = janela_com_ide_lembrando(&mut cx, pasta.path(), &memoria, Some(nova));
    redesenhar(vcx);
    let ids: Vec<(String, usize)> = ide.read_with(vcx, |i, _| i.abas.iter().map(|a| (a.id.clone(), a.grupo)).collect());
    assert_eq!(ids, vec![("arquivo:a.txt".into(), 0)]);
    assert_eq!(ide.read_with(vcx, |i, _| i.grupos), 1);
}

#[test]
fn abas_dos_terminais_voltam_com_a_sala_com_o_nome() {
    let mut cx = TestAppContext::single();
    preparar(&mut cx);
    let pasta = pasta_com(&["a.txt"]);
    let memoria = pasta.path().join("memoria.json");
    {
        let (ide, vcx) = janela_com_ide_lembrando(&mut cx, pasta.path(), &memoria, None);
        abrir(&ide, vcx, "a.txt");
        dividir(&ide, vcx);
        let c = vcx.update(|_, cx| terminal_de_teste(cx, "p1"));
        ide.update(vcx, |i, cx| i.abrir_terminal(c.clone(), None, cx));
        c.update(vcx, |c, cx| c.dar_nome("p1", Some("servidor".into()), cx));
        let c2 = vcx.update(|_, cx| terminal_de_teste(cx, "p2"));
        ide.update(vcx, |i, cx| i.abrir_terminal(c2, Some((0, usize::MAX)), cx));
        redesenhar(vcx);
        assert_eq!(grupo_de(&ide, vcx, "shell:p1"), vec![1]);
        assert_eq!(grupo_de(&ide, vcx, "shell:p2"), vec![0]);
        ide.update(vcx, |i, cx| i.guardar_abas(cx));
    }
    let texto = std::fs::read_to_string(&memoria).unwrap();
    assert!(texto.contains("\"terminal\": \"p1\"") && texto.contains("\"nome\": \"servidor\"") && texto.contains("\"terminal\": \"p2\""), "{texto}");
    // a sala abre de novo: o p1 ainda existe e volta no lugar dele, com o nome; o p2 fechou (a principal não o cria)
    let pedidos: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    let p2 = pedidos.clone();
    // (como a principal: a aba volta com o que se guardou dela, o nome aqui)
    let novo: NovoTerminal = std::rc::Rc::new(move |pty, g, cx| {
        p2.borrow_mut().push(pty.clone());
        (pty == "p1").then(|| {
            let c = terminal_de_teste(cx, &pty);
            c.update(cx, |c, cx| c.dar_nome(&pty, g.nome.clone(), cx));
            c
        })
    });
    let (ide, vcx) = janela_com_ide_e_terminais(&mut cx, pasta.path(), &memoria, None, Some(novo));
    redesenhar(vcx);
    let mut pedidos = pedidos.borrow().clone();
    pedidos.sort();
    assert_eq!(pedidos, vec!["p1".to_string(), "p2".to_string()]);
    let ids: Vec<(String, usize)> = ide.read_with(vcx, |i, _| i.abas.iter().map(|a| (a.id.clone(), a.grupo)).collect());
    // (o dividir copiou a a.txt para o grupo 1)
    assert_eq!(ids, vec![("arquivo:a.txt".into(), 0), ("arquivo:a.txt".into(), 1), ("shell:p1".into(), 1)]);
    let c = ide.read_with(vcx, |i, _| i.conversa_do_terminal("p1")).expect("o terminal voltou");
    assert_eq!(c.read_with(vcx, |c, _| c.titulo_da_aba()), ("servidor".to_string(), true));
    assert!(ide.read_with(vcx, |i, _| i.conversa_do_terminal("p2").is_none() && i.conversas().is_empty()));
}
