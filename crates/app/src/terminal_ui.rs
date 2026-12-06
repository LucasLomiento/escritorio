//! Liga o componente de terminal (crate `terminal`) a uma sessão viva (crate `sessoes`): a tela atual e a saída ao
//! vivo entram na vista; as teclas e o tamanho voltam para o processo. Usado pelo terminal comum (shell) e pelo
//! Claude no modo terminal.

use crate::tema::Tema;
use gpui::{App, AppContext, Entity};
use std::sync::{Arc, Mutex};
use terminal::{Cores, EventoTerminal, TerminalView};

/// As cores do terminal: as do tema quando ele traz as dele (o VS Code: as 16 cores ANSI, o texto, o cursor e a
/// seleção do terminal integrado); senão as do foot, com o texto, o cursor e a seleção do tema do Zed (como o app
/// original).
pub fn cores(t: &Tema) -> Cores {
    if let Some(c) = &t.terminal {
        return c.clone();
    }
    let selecao = gpui::Hsla { a: 0.2, ..t.destaque };
    Cores::do_foot().com_tema(t.texto, t.destaque, selecao).com_barra(gpui::Hsla { a: 0.18, ..t.texto }, gpui::Hsla { a: 0.25, ..t.texto })
}

/// Cria a vista e a liga à sessão `id`. A vista some sozinha quando ninguém mais a segura (o acompanhamento para).
pub fn abrir(sessoes: sessoes::Sessoes, id: String, cwd: Option<String>, cx: &mut App) -> Entity<TerminalView> {
    abrir_com(sessoes, id, cwd, None, cx)
}

/// Como [`abrir`], com `antes` escrito só na vista antes da tela do processo (nada vai para o shell): as últimas linhas
/// do terminal que não voltou, num terminal novo que tomou o lugar dele (`conversa/restaurar.rs`). A tela do processo
/// vem inteira depois, então elas ficam no histórico, logo acima dela.
pub fn abrir_com(sessoes: sessoes::Sessoes, id: String, cwd: Option<String>, antes: Option<String>, cx: &mut App) -> Entity<TerminalView> {
    let t = Tema::global(cx).clone();
    let pasta = cwd.map(std::path::PathBuf::from);
    let p2 = pasta.clone();
    let vista = cx.new(|cx| {
        let mut v = TerminalView::new(cx, cores(&t));
        // o tema trocou (nas Configurações ou no editor seguido): as cores novas
        cx.observe_global::<Tema>(|v: &mut TerminalView, cx| {
            let c = cores(Tema::global(cx));
            v.definir_cores(c, cx);
        })
        .detach();
        // print colado (Ctrl+V com imagem e sem texto): vai para <dados>/colagens e o caminho é colado
        v.gravar_imagem = Some(std::rc::Rc::new(|img: &gpui::Image, _: &mut App| crate::colagem::gravar_do_terminal(img)));
        // caminhos que o programa escreveu viram link se existirem (relativos à pasta da sessão)
        if let Some(p) = p2 {
            v.validar_caminho = Some(std::rc::Rc::new(move |texto: &str| crate::links_ui::caminho_valido(texto, &p).is_some()));
        }
        v
    });
    // teclas e tamanho → processo; clique num link → navegador ou IDE
    {
        let (s, id) = (sessoes.clone(), id.clone());
        cx.subscribe(&vista, move |_, ev: &EventoTerminal, cx| match ev {
            EventoTerminal::Entrada(texto) => {
                let _ = s.entrada(&id, texto);
            }
            EventoTerminal::Tamanho { cols, rows } => {
                let _ = s.redimensionar(&id, *cols, *rows);
            }
            EventoTerminal::Link { texto, web } => crate::links_ui::abrir(texto, *web, pasta.as_deref(), cx),
            _ => {}
        })
        .detach();
    }
    // tela atual e saída ao vivo → vista
    let fraca = vista.downgrade();
    cx.spawn(async move |cx| {
        let s = sessoes.clone();
        let id2 = id.clone();
        let Ok(a) = cx.background_executor().spawn(async move { s.assinar(&id2) }).await else { return };
        let _ = fraca.update(cx, |v: &mut TerminalView, cx| {
            v.limpar(cx);
            v.redimensionar_para(a.cols, a.rows, cx);
            if let Some(antes) = &antes {
                v.alimentar(antes.as_bytes(), cx);
            }
            v.alimentar(a.tela.as_bytes(), cx);
        });
        let saida = Arc::new(Mutex::new(a.saida));
        loop {
            let rx = saida.clone();
            // espera o primeiro pedaço e junta o que mais tiver chegado (um desenho só para uma rajada de saída)
            let lote = cx
                .background_executor()
                .spawn(async move {
                    let rx = rx.lock().ok()?;
                    let mut dados = String::new();
                    let mut fim = None;
                    match rx.recv().ok()? {
                        sessoes::Saida::Dados(d) => dados.push_str(&d),
                        sessoes::Saida::Fim(c) => fim = Some(c),
                    }
                    while fim.is_none() {
                        match rx.try_recv() {
                            Ok(sessoes::Saida::Dados(d)) => dados.push_str(&d),
                            Ok(sessoes::Saida::Fim(c)) => fim = Some(c),
                            Err(_) => break,
                        }
                    }
                    Some((dados, fim))
                })
                .await;
            let Some((dados, fim)) = lote else { break };
            let vivo = fraca
                .update(cx, |v: &mut TerminalView, cx| {
                    if !dados.is_empty() {
                        v.alimentar(dados.as_bytes(), cx);
                    }
                    if fim.is_some() {
                        v.alimentar(format!("\r\n\x1b[2m[{}]\x1b[0m\r\n", tr!("Terminal encerrado")).as_bytes(), cx);
                    }
                })
                .is_ok();
            if !vivo || fim.is_some() {
                break;
            }
        }
    })
    .detach();
    vista
}
