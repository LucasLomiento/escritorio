//! O aviso de Claude Code atualizado na janela de teste da GPUI: o executável com a data de depois da abertura da
//! sessão mostra o aviso com "Reabrir agora"; "Agora não" o esconde; a sessão aberta depois do executável não o mostra.

use super::*;
use crate::ide::testes_arrasto::{caixa, preparar, redesenhar};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::cell::RefCell;

fn agora_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

/// A conversa de uma sessão nativa aberta em `aberta_em`, com o executável do Claude Code em `bin`.
fn janela(cx: &mut TestAppContext, bin: std::path::PathBuf, aberta_em: i64) -> (Entity<Conversa>, &mut VisualTestContext) {
    preparar(cx);
    let fora: Rc<RefCell<Option<Entity<Conversa>>>> = Default::default();
    let guarda = fora.clone();
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let c = cx.new(|_| {
            let mut c = Conversa::nova();
            c.agente_id = Some("eu".into());
            let pty: PtyInfo = serde_json::from_value(serde_json::json!({
                "id": "p1-1", "agentId": "eu", "shell": false, "nativo": true, "startedAt": aberta_em, "resumed": null,
                "fromAgent": null, "forkedFrom": null, "exitedAt": null, "exitCode": null
            }))
            .unwrap();
            let sessoes = sessoes::Sessoes::novo(sessoes::Config::novo(bin, Vec::new()));
            c.ligar_nativo(Some(pty), Some(NativoEstado { modo: "default".into(), ..Default::default() }), Some(sessoes));
            c
        });
        *guarda.borrow_mut() = Some(c.clone());
        gpui_kit::base::Root::new(c, window, cx)
    });
    let c = fora.borrow().clone().unwrap();
    vcx.simulate_resize(gpui::size(px(1000.), px(700.)));
    redesenhar(vcx);
    (c, vcx)
}

#[gpui::test]
fn atualizado_depois_da_sessao_avisa_e_agora_nao_esconde(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("claude.exe");
    std::fs::write(&bin, b"x").unwrap();
    let (_c, vcx) = janela(cx, bin, agora_ms() - 60_000);
    assert!(vcx.debug_bounds("aviso-claude-novo").is_some(), "o aviso aparece");
    assert!(vcx.debug_bounds("nat-claude-novo").is_some(), "com Reabrir agora");
    let b = caixa(vcx, "nat-claude-novo-depois".into()).center();
    vcx.simulate_click(b, Modifiers::none());
    redesenhar(vcx);
    assert!(vcx.debug_bounds("aviso-claude-novo").is_none(), "Agora não esconde");
}

#[gpui::test]
fn sessao_aberta_depois_da_atualizacao_nao_avisa(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("claude.exe");
    std::fs::write(&bin, b"x").unwrap();
    let (_c, vcx) = janela(cx, bin, agora_ms() + 60_000);
    assert!(vcx.debug_bounds("aviso-claude-novo").is_none());
}
