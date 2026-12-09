//! O clique no caminho de uma edição ou leitura da conversa nativa, na janela de teste da GPUI: a edição pede o diff
//! (com a linha do trecho novo), a leitura abre o arquivo na linha do `offset`, e o detalhe da ferramenta não abre nem
//! fecha com esse clique. Quem abriria na IDE é trocado por um registro; nenhuma sessão abre processo.

use super::*;
use crate::ide::testes_arrasto::{caixa, preparar, redesenhar};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::PathBuf;

type Pedidos = Rc<RefCell<Vec<(&'static str, PathBuf, Option<(u32, u32)>)>>>;

fn agente() -> AgentInfo {
    serde_json::from_value(serde_json::json!({
        "id": "eu", "kind": "main", "parentId": null, "roomId": "sala", "name": "Agente eu", "look": "f", "role": "Explorar",
        "sessionId": "eu", "account": "acc", "status": "idle", "statusSince": 0, "startedAt": 1, "lastEventAt": 0,
        "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
    }))
    .unwrap()
}

fn pty_nativo() -> PtyInfo {
    serde_json::from_value(serde_json::json!({
        "id": "p1-1", "agentId": "eu", "shell": false, "nativo": true, "resumed": null, "fromAgent": null, "forkedFrom": null, "exitedAt": null, "exitCode": null
    }))
    .unwrap()
}

fn ferramenta(id: &str, nome: &str, titulo: &str, entrada: &str, tipo: InputKind) -> TerminalEntry {
    TerminalEntry::Tool { id: id.into(), at: 10, tool: nome.into(), title: titulo.into(), input: Some(entrada.into()), input_kind: Some(tipo), perguntas: vec![] }
}

fn janela(cx: &mut TestAppContext, projeto: String) -> (Entity<Conversa>, &mut VisualTestContext) {
    preparar(cx);
    let fora: Rc<RefCell<Option<Entity<Conversa>>>> = Default::default();
    let guarda = fora.clone();
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let c = cx.new(|_| {
            let mut c = Conversa::nova();
            c.agente_id = Some("eu".into());
            c.agente = Some(agente());
            c.agentes = vec![agente()];
            c.cwd = Some(projeto);
            let sessoes = sessoes::Sessoes::novo(sessoes::Config::novo("claude-de-teste", Vec::new()));
            c.ligar_nativo(Some(pty_nativo()), Some(NativoEstado { modo: "default".into(), ..Default::default() }), Some(sessoes));
            c.carregar(
                &[
                    ferramenta("e1", "Edit", "Edit(src/a.rs)", "- linha 2\n+ linha dois", InputKind::Diff),
                    ferramenta("r1", "Read", "Read(src/a.rs)", "{\n  \"offset\": 3\n}", InputKind::Json),
                    ferramenta("b1", "Bash", "Bash(src/a.rs)", "src/a.rs", InputKind::Command),
                ],
                false,
            );
            c
        });
        *guarda.borrow_mut() = Some(c.clone());
        gpui_kit::base::Root::new(c, window, cx)
    });
    let c = fora.borrow().clone().unwrap();
    vcx.simulate_resize(gpui::size(px(1000.), px(700.)));
    redesenhar(vcx);
    redesenhar(vcx);
    (c, vcx)
}

fn registrar(vcx: &mut VisualTestContext) -> Pedidos {
    let pedidos: Pedidos = Default::default();
    let (p1, p2) = (pedidos.clone(), pedidos.clone());
    vcx.update(|_, cx| {
        cx.set_global(crate::links_ui::AbrirDiffNaIde(Rc::new(move |abs, pos, _| {
            p1.borrow_mut().push(("diff", abs, pos));
            true
        })));
        cx.set_global(crate::links_ui::AbrirNaIde(Rc::new(move |abs, pos, _| {
            p2.borrow_mut().push(("arquivo", abs, pos));
            true
        })));
    });
    pedidos
}

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let b = caixa(vcx, seletor.to_string());
    vcx.simulate_click(b.center(), Modifiers::none());
    redesenhar(vcx);
}

fn tem(vcx: &mut VisualTestContext, seletor: &str) -> bool {
    vcx.debug_bounds(Box::leak(seletor.to_string().into_boxed_str())).is_some()
}

#[gpui::test]
fn caminho_da_edicao_e_da_leitura_abre_na_ide(cx: &mut TestAppContext) {
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf();
    let projeto = raiz.join("target").join("teste").join("abrir-ferramenta-janela").join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&projeto);
    std::fs::create_dir_all(projeto.join("src")).unwrap();
    std::fs::write(projeto.join("src/a.rs"), "linha um\nlinha dois\nlinha três\n").unwrap();
    let (c, vcx) = janela(cx, projeto.to_string_lossy().to_string());
    let pedidos = registrar(vcx);
    let abertos_antes = c.read_with(vcx, |c, _| c.abertos.clone());
    // a edição: o diff, com a linha do trecho novo
    clicar(vcx, "abrir-arquivo:tool:e1");
    // a leitura: o arquivo, na linha do offset
    clicar(vcx, "abrir-arquivo:tool:r1");
    let p = pedidos.borrow().clone();
    assert_eq!(p.len(), 2, "{p:?}");
    assert_eq!((p[0].0, p[0].1.file_name().and_then(|n| n.to_str()), p[0].2), ("diff", Some("a.rs"), Some((2, 1))));
    assert_eq!((p[1].0, p[1].1.file_name().and_then(|n| n.to_str()), p[1].2), ("arquivo", Some("a.rs"), Some((3, 1))));
    assert!(p[0].1.starts_with(&projeto));
    // o clique no caminho não abre nem fecha o detalhe da ferramenta
    assert_eq!(c.read_with(vcx, |c, _| c.abertos.clone()), abertos_antes);
    // o Bash não vira link
    assert!(!tem(vcx, "abrir-arquivo:tool:b1"));
    let _ = std::fs::remove_dir_all(&projeto);
}
