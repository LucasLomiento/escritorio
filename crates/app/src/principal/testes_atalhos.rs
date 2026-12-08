//! Configurações > Atalhos de teclado na janela inteira, com o mouse e o teclado de verdade (os eventos entram na
//! janela de teste da GPUI como entrariam do sistema): trocar a tecla do painel, a tecla nova abre e a velha não, a
//! combinação em uso por outra ação e a volta ao padrão. O atalhos.json fica numa pasta temporária.

use super::testes_arrasto::{janela, snapshot};
use super::*;
use crate::atalhos::{self, Acao, Atalhos};
use crate::ide::testes_arrasto::{caixa, pasta_com, redesenhar};
use gpui::{Modifiers, MouseButton, Point, TestAppContext, VisualTestContext};

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn clique_duplo(vcx: &mut VisualTestContext, seletor: &str) {
    let p: Point<gpui::Pixels> = caixa(vcx, seletor.into()).center();
    let m = Modifiers::none();
    vcx.simulate_mouse_move(p, None, m);
    for n in 1..=2 {
        vcx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position: p, modifiers: m, click_count: n, first_mouse: false });
        vcx.simulate_event(gpui::MouseUpEvent { button: MouseButton::Left, position: p, modifiers: m, click_count: n });
    }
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

fn painel_aberto(p: &Entity<Principal>, vcx: &mut VisualTestContext) -> bool {
    p.read_with(vcx, |p, _| p.painel_aberto)
}

fn teclas_de(vcx: &mut VisualTestContext, a: Acao) -> Vec<String> {
    vcx.update(|_, cx| atalhos::de(cx).teclas(a).iter().map(|t| t.texto()).collect())
}

/// Abre as Configurações (pelo botão da barra), na categoria Atalhos de teclado, com `busca` na busca delas.
fn abrir_atalhos(vcx: &mut VisualTestContext, busca: &str) {
    clicar(vcx, "configuracoes");
    clicar(vcx, "config-categoria:Atalhos");
    if !busca.is_empty() {
        vcx.simulate_input(busca);
        redesenhar(vcx);
    }
}

fn fechar_configuracoes(p: &Entity<Principal>, vcx: &mut VisualTestContext) {
    clicar(vcx, "configuracoes");
    assert!(!p.read_with(vcx, |p, _| p.config_aberta));
}

/// A janela com os atalhos lidos de `<pasta>/atalhos.json` (nunca o da pasta de dados) e o painel sem processo.
fn com_atalhos<'a>(cx: &'a mut TestAppContext, pasta: &std::path::Path) -> (Entity<Principal>, &'a mut VisualTestContext) {
    let (p, vcx) = janela(cx, snapshot(pasta, &["ag1"]), Lugar::Embaixo);
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(1000.)));
    let arquivo = pasta.join("atalhos.json");
    vcx.update(|_, cx| atalhos::iniciar_com(Atalhos::do_arquivo(arquivo), cx));
    let painel = p.read_with(vcx, |p, _| p.painel.clone());
    painel.update(vcx, |c, _| c.shells_de_teste = Some(0));
    redesenhar(vcx);
    (p, vcx)
}

#[gpui::test]
fn trocar_a_tecla_do_painel_nas_configuracoes(cx: &mut TestAppContext) {
    let pasta = pasta_com(&["a.txt"]);
    let arquivo = pasta.path().join("atalhos.json");
    let (p, vcx) = com_atalhos(cx, pasta.path());

    // a busca pela tecla acha a linha do Ctrl+J do painel
    abrir_atalhos(vcx, "ctrl+j");
    assert!(vcx.debug_bounds("atalho:panel.toggle:2").is_some(), "a linha do Ctrl+J");
    assert!(vcx.debug_bounds("atalho:tab.reopen_closed:0").is_none(), "só o que bate com a busca");

    // clique duplo: a captura; a combinação aparece enquanto se aperta, Enter grava
    clique_duplo(vcx, "atalho:panel.toggle:2");
    assert!(vcx.debug_bounds("atalho-captura").is_some());
    teclas(vcx, "ctrl-shift-j");
    assert!(vcx.debug_bounds("atalho-captura-tecla").is_some());
    // nada disparou com a tecla na captura (nem o Ctrl+Shift+J, nem nada)
    assert!(!painel_aberto(&p, vcx));
    teclas(vcx, "enter");
    assert!(vcx.debug_bounds("atalho-captura").is_none());
    assert_eq!(teclas_de(vcx, Acao::AlternarPainel), ["ctrl-`", "ctrl-'", "ctrl-shift-j"]);
    let gravado = std::fs::read_to_string(&arquivo).expect("o atalhos.json gravado");
    let json: serde_json::Value = serde_json::from_str(&gravado).unwrap();
    assert_eq!(json, serde_json::json!([
        { "acao": "panel.toggle", "tecla": "ctrl-`" },
        { "acao": "panel.toggle", "tecla": "ctrl-'" },
        { "acao": "panel.toggle", "tecla": "ctrl-shift-j" },
    ]));
    fechar_configuracoes(&p, vcx);

    // vale na hora: a tecla nova abre e fecha o painel, a velha não faz mais nada
    teclas(vcx, "ctrl-j");
    assert!(!painel_aberto(&p, vcx), "o Ctrl+J saiu do painel");
    teclas(vcx, "ctrl-shift-j");
    assert!(painel_aberto(&p, vcx), "o Ctrl+Shift+J abre");
    teclas(vcx, "ctrl-shift-j");
    assert!(!painel_aberto(&p, vcx), "e fecha");
    // a outra tecla do painel continua
    teclas(vcx, "ctrl-`");
    assert!(painel_aberto(&p, vcx));
    teclas(vcx, "ctrl-`");
    assert!(!painel_aberto(&p, vcx));

    // o botão direito na linha: Voltar ao padrão (a linha alterada tem a marca)
    // pelo id da ação
    abrir_atalhos(vcx, "panel.toggle");
    assert!(vcx.debug_bounds("atalho-alterado:panel.toggle").is_some());
    clique_direito(vcx, "atalho:panel.toggle:0");
    clicar(vcx, "menu:Voltar ao padrão");
    assert!(vcx.debug_bounds("atalho-alterado:panel.toggle").is_none());
    assert_eq!(teclas_de(vcx, Acao::AlternarPainel), ["ctrl-`", "ctrl-'", "ctrl-j"]);
    assert!(!arquivo.exists(), "sem nada trocado, o arquivo sai");
    fechar_configuracoes(&p, vcx);
    teclas(vcx, "ctrl-j");
    assert!(painel_aberto(&p, vcx), "o Ctrl+J voltou");
    teclas(vcx, "ctrl-shift-j");
    assert!(painel_aberto(&p, vcx), "o Ctrl+Shift+J não fecha mais");
    teclas(vcx, "ctrl-j");
    assert!(!painel_aberto(&p, vcx));
}

#[gpui::test]
fn combinacao_em_uso_troca_so_se_pedir(cx: &mut TestAppContext) {
    let pasta = pasta_com(&["a.txt"]);
    let arquivo = pasta.path().join("atalhos.json");
    let (p, vcx) = com_atalhos(cx, pasta.path());

    abrir_atalhos(vcx, "ctrl+j");
    clique_duplo(vcx, "atalho:panel.toggle:2");
    // o Ctrl+Shift+T é do Reabrir a aba fechada, que vale em qualquer lugar: o aviso, e o Enter não grava
    teclas(vcx, "ctrl-shift-t");
    assert!(vcx.debug_bounds("atalho-conflito").is_some(), "o aviso de tecla em uso");
    teclas(vcx, "enter");
    assert!(vcx.debug_bounds("atalho-captura").is_some(), "a captura continua");
    assert_eq!(teclas_de(vcx, Acao::AlternarPainel), ["ctrl-`", "ctrl-'", "ctrl-j"]);
    // Esc cancela sem mudar nada (e não fecha as Configurações)
    teclas(vcx, "escape");
    assert!(vcx.debug_bounds("atalho-captura").is_none());
    assert!(p.read_with(vcx, |p, _| p.config_aberta));
    assert!(!arquivo.exists());

    // de novo, agora com "Trocar mesmo assim": a tecla sai do Reabrir a aba e vai para o painel
    clique_duplo(vcx, "atalho:panel.toggle:2");
    teclas(vcx, "ctrl-shift-t");
    clicar(vcx, "atalho-captura-trocar");
    assert!(vcx.debug_bounds("atalho-captura").is_none());
    assert_eq!(teclas_de(vcx, Acao::AlternarPainel), ["ctrl-`", "ctrl-'", "ctrl-shift-t"]);
    assert!(teclas_de(vcx, Acao::ReabrirAba).is_empty());
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&arquivo).unwrap()).unwrap();
    assert!(json.as_array().unwrap().contains(&serde_json::json!({ "acao": "tab.reopen_closed", "tecla": "" })));
    fechar_configuracoes(&p, vcx);
    teclas(vcx, "ctrl-shift-t");
    assert!(painel_aberto(&p, vcx), "o Ctrl+Shift+T abre o painel");
    teclas(vcx, "ctrl-shift-t");
    assert!(!painel_aberto(&p, vcx));

    // "Voltar todos ao padrão", com a confirmação
    abrir_atalhos(vcx, "");
    clicar(vcx, "atalhos-voltar-todos");
    clicar(vcx, "atalhos-voltar-todos-sim");
    assert_eq!(teclas_de(vcx, Acao::AlternarPainel), ["ctrl-`", "ctrl-'", "ctrl-j"]);
    assert_eq!(teclas_de(vcx, Acao::ReabrirAba), ["ctrl-shift-t"]);
    assert!(!arquivo.exists());
    fechar_configuracoes(&p, vcx);
    teclas(vcx, "ctrl-j");
    assert!(painel_aberto(&p, vcx));
}
