//! A IDE falando com os servidores de linguagem (o crate `linguagens`): cada editor de um arquivo com servidor ganha
//! os provedores do editor do gpui-kit (autocompletar, hover, ir para a definição, ações de código com Ctrl+.) e os
//! diagnósticos sublinhados (com a mensagem ao passar o mouse). A barra de baixo mostra o estado do servidor e os
//! erros e avisos do arquivo aberto. Sem servidor instalado, o editor fica como sempre foi.
//!
//! Tudo o que fala com o servidor roda fora da thread da interface: os provedores devolvem tarefas que só esperam a
//! resposta, e os eventos (diagnósticos, estado) chegam por um canal lido numa tarefa da GPUI.

use super::Ide;
use crate::tema::Tema;
use gpui::{div, prelude::FluentBuilder, AnyElement, App, AppContext, Entity, EntityId, Global, IntoElement, KeyBinding, ParentElement, SharedString, Styled, Task, WeakEntity, Window};
use gpui_kit::component::input::{
    CodeActionProvider, CompletionProvider, DefinitionProvider, EditorState, GoToDefinition, HoverProvider, InputEvent, Rope, RopeExt, ShowCompletions, ShowHover,
};
use linguagens::lsp_types::{
    self, CodeAction, CompletionContext, CompletionItem, CompletionResponse, CompletionTextEdit, Diagnostic, DiagnosticSeverity, DocumentChanges, Hover,
    InsertTextFormat, LocationLink, Position, TextEdit,
};
use linguagens::{Chave, Documento, Estado, Evento, Gerente};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

/// O texto digitado vai ao servidor depois desta pausa (ou antes de qualquer pedido).
const PAUSA_ENVIO: Duration = Duration::from_millis(150);
/// Um servidor sem nenhum arquivo aberto fecha depois disto.
const OCIOSO: Duration = Duration::from_secs(5 * 60);
/// Itens no menu do autocompletar.
const MAX_ITENS: usize = 100;

struct DoEditor {
    caminho: PathBuf,
    chave: Chave,
    provedor: Weak<Provedor>,
}

pub struct Linguagens {
    gerente: Arc<Gerente>,
    /// O estado de cada servidor e o nome do programa dele.
    estados: HashMap<Chave, (String, Estado)>,
    /// Os últimos diagnósticos de cada arquivo aberto.
    diags: HashMap<PathBuf, Vec<Diagnostic>>,
    editores: HashMap<PathBuf, Vec<WeakEntity<EditorState>>>,
    por_editor: HashMap<EntityId, DoEditor>,
}

impl Global for Linguagens {}

/// Liga os servidores de linguagem (no começo do app): a tabela dos servidores, o canal dos eventos, o fechamento na
/// saída e as teclas (F12 vai para a definição; Ctrl+Espaço abre o autocompletar; Ctrl+K Ctrl+I mostra o hover).
pub fn iniciar(cx: &mut App) {
    let arquivo = nucleo::Config::padrao().dados.join("linguagens.json");
    let (defs, erro) = linguagens::servidores::carregar(&arquivo);
    if let Some(e) = erro {
        log::warn!("linguagens.json com erro (ficam só os servidores conhecidos): {e}");
    }
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    let gerente = Arc::new(Gerente::novo(defs, tx));
    cx.set_global(Linguagens { gerente: gerente.clone(), estados: HashMap::new(), diags: HashMap::new(), editores: HashMap::new(), por_editor: HashMap::new() });
    cx.spawn(async move |cx| {
        use futures::StreamExt;
        while let Some(ev) = rx.next().await {
            cx.update(|cx| tratar(ev, cx));
        }
    })
    .detach();
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(Duration::from_secs(60)).await;
        let g = cx.update(|cx| cx.try_global::<Linguagens>().map(|l| l.gerente.clone()));
        if let Some(g) = g {
            cx.background_spawn(async move { g.limpar_ociosos(OCIOSO) }).await;
        }
    })
    .detach();
    // na saída: shutdown/exit em todos (o que não sair a tempo é encerrado pelo processo; no Windows, pelo job)
    cx.on_app_quit(move |_| {
        gerente.encerrar_todos(Duration::from_millis(1500));
        async {}
    })
    .detach();
    let ctx = Some("Input && mode == editor");
    cx.bind_keys([
        KeyBinding::new("f12", GoToDefinition, ctx),
        KeyBinding::new("ctrl-space", ShowCompletions, ctx),
        KeyBinding::new("ctrl-k ctrl-i", ShowHover, ctx),
    ]);
}

fn tratar(ev: Evento, cx: &mut App) {
    let Some(l) = cx.try_global::<Linguagens>() else { return };
    match ev {
        Evento::Estado { chave, programa, estado } => {
            let mudou = l.estados.get(&chave) != Some(&(programa.clone(), estado.clone()));
            if mudou {
                cx.global_mut::<Linguagens>().estados.insert(chave, (programa, estado));
                cx.refresh_windows();
            }
        }
        Evento::Diagnosticos { arquivo, diagnosticos } => {
            let eds: Vec<Entity<EditorState>> = l.editores.get(&arquivo).map(|v| v.iter().filter_map(|w| w.upgrade()).collect()).unwrap_or_default();
            for ed in &eds {
                aplicar_diagnosticos(ed, &diagnosticos, cx);
            }
            let l = cx.global_mut::<Linguagens>();
            if diagnosticos.is_empty() {
                l.diags.remove(&arquivo);
            } else {
                l.diags.insert(arquivo, diagnosticos);
            }
            cx.refresh_windows();
        }
    }
}

fn aplicar_diagnosticos(ed: &Entity<EditorState>, diags: &[Diagnostic], cx: &mut App) {
    ed.update(cx, |e, cx| {
        let texto = e.text().clone();
        let linhas = texto.lines_len() as u32;
        // a ordem importa para a árvore de diagnósticos do editor; linhas que já não existem (o texto mudou desde o
        // envio) ficam de fora até a próxima leva
        let mut v: Vec<Diagnostic> = diags.iter().filter(|d| d.range.start.line < linhas).cloned().collect();
        v.sort_by_key(|d| (d.range.start.line, d.range.start.character));
        if let Some(set) = e.diagnostics_mut() {
            set.reset(&texto);
            set.extend(v);
        }
        cx.notify();
    });
}

/// Liga o editor de um arquivo da sala ao servidor da linguagem dele (se houver um para a extensão). Os avulsos, de
/// fora da sala, ficam sem.
pub(super) fn ligar(raiz: &Path, rel: &str, ed: &Entity<EditorState>, texto: &str, ide: WeakEntity<Ide>, cx: &mut App) {
    let Some(gerente) = cx.try_global::<Linguagens>().map(|l| l.gerente.clone()) else { return };
    if nucleo::caminhos::e_absoluto(rel) {
        return;
    }
    let Some(abs) = super::resolver_dentro(raiz, rel) else { return };
    if gerente.definicao_de(&abs).is_none() {
        return;
    }
    let Ok(sala) = std::fs::canonicalize(raiz) else { return };
    let Some(doc) = gerente.abrir(&abs, &sala, texto.to_string()) else { return };
    let caminho = doc.caminho().to_path_buf();
    let chave = doc.chave.clone();
    let prov = Rc::new(Provedor { doc, caminho: caminho.clone(), sujo: Cell::new(false), envio: RefCell::new(None) });

    // ir para a definição em outro arquivo: abre na IDE (fora da sala, só avisa)
    let sala2 = linguagens::uri::normalizar(&sala);
    let atual = caminho.clone();
    let mostrar: gpui_kit::component::input::ShowDocumentHandler = Rc::new(move |p: &lsp_types::ShowDocumentParams, _: &mut Window, cx: &mut App| {
        let Some(destino) = linguagens::uri::uri_para_caminho(&p.uri).map(|c| linguagens::uri::normalizar(&c)) else { return false };
        if destino == atual {
            return false;
        }
        let pos = p.selection.map(|r| (r.start.line + 1, r.start.character + 1));
        let rel = destino.strip_prefix(&sala2).ok().map(|r| r.to_string_lossy().replace('\\', "/"));
        let _ = ide.update(cx, |ide, cx| {
            match rel {
                Some(rel) => ide.abrir_caminho(&rel, pos, cx),
                None => {
                    ide.aviso(format!("A definição fica fora do projeto: {}", destino.display()));
                    cx.notify();
                }
            }
        });
        true
    });

    ed.update(cx, |e, _| {
        let l = e.lsp_mut();
        l.completion_provider = Some(prov.clone() as Rc<dyn CompletionProvider>);
        l.hover_provider = Some(prov.clone() as Rc<dyn HoverProvider>);
        l.definition_provider = Some(prov.clone() as Rc<dyn DefinitionProvider>);
        l.code_action_providers.push(prov.clone() as Rc<dyn CodeActionProvider>);
        l.show_document = Some(mostrar);
    });

    // o que se digita vai ao servidor depois de uma pausa (e antes de qualquer pedido, se ainda não foi)
    let fraco = Rc::downgrade(&prov);
    App::subscribe(cx, ed, move |ed, ev: &InputEvent, cx| {
        if !matches!(ev, InputEvent::Change) {
            return;
        }
        let Some(p) = fraco.upgrade() else { return };
        p.sujo.set(true);
        let (f2, ed2) = (fraco.clone(), ed.downgrade());
        *p.envio.borrow_mut() = Some(cx.spawn(async move |cx| {
            cx.background_executor().timer(PAUSA_ENVIO).await;
            cx.update(|cx| {
                if let (Some(p), Some(ed)) = (f2.upgrade(), ed2.upgrade()) {
                    let t = ed.read(cx).text().clone();
                    p.enviar(&t);
                }
            });
        }));
    })
    .detach();

    // editor fechado: sai dos registros (o documento fecha no servidor quando o provedor cai junto com o editor)
    let id = ed.entity_id();
    let c2 = caminho.clone();
    App::observe_release(cx, ed, move |_, cx| {
        if let Some(l) = cx.try_global::<Linguagens>().is_some().then(|| cx.global_mut::<Linguagens>()) {
            l.por_editor.remove(&id);
            if let Some(v) = l.editores.get_mut(&c2) {
                v.retain(|w| w.entity_id() != id && w.upgrade().is_some());
                if v.is_empty() {
                    l.editores.remove(&c2);
                }
            }
        }
    })
    .detach();

    let l = cx.global_mut::<Linguagens>();
    l.editores.entry(caminho.clone()).or_default().push(ed.downgrade());
    l.por_editor.insert(id, DoEditor { caminho: caminho.clone(), chave, provedor: Rc::downgrade(&prov) });
    if let Some(d) = l.diags.get(&caminho).cloned() {
        aplicar_diagnosticos(ed, &d, cx);
    }
}

/// O arquivo do editor foi salvo: o servidor fica sabendo (o rust-analyzer roda o `cargo check` nessa hora).
pub(super) fn salvo(ed: &Entity<EditorState>, cx: &App) {
    let Some(p) = cx.try_global::<Linguagens>().and_then(|l| l.por_editor.get(&ed.entity_id())).and_then(|d| d.provedor.upgrade()) else { return };
    p.enviar(ed.read(cx).text());
    p.doc.salvo();
}

// ---------------------------------------------------------------- a barra de baixo

#[derive(Clone, Debug, PartialEq)]
pub enum TipoStatus {
    Pronto,
    Ocupado,
    Indisponivel,
}

/// O servidor do arquivo aberto, para a barra de baixo.
#[derive(Clone, Debug)]
pub struct StatusLsp {
    pub texto: String,
    pub tipo: TipoStatus,
    pub erros: usize,
    pub avisos: usize,
}

pub(super) fn status(ed: &Entity<EditorState>, cx: &App) -> Option<StatusLsp> {
    let l = cx.try_global::<Linguagens>()?;
    let d = l.por_editor.get(&ed.entity_id())?;
    let (programa, estado) = l.estados.get(&d.chave).cloned().unwrap_or_else(|| (d.chave.servidor.clone(), Estado::Iniciando));
    let (texto, tipo) = match estado {
        Estado::Iniciando => (format!("{programa}: iniciando…"), TipoStatus::Ocupado),
        Estado::Trabalhando(t) => (format!("{programa}: {t}"), TipoStatus::Ocupado),
        Estado::Pronto => (programa, TipoStatus::Pronto),
        Estado::Indisponivel(m) => (m, TipoStatus::Indisponivel),
        Estado::Parado => return None,
    };
    let diags = l.diags.get(&d.caminho);
    let conta = |s: DiagnosticSeverity| diags.map(|v| v.iter().filter(|x| x.severity == Some(s)).count()).unwrap_or(0);
    Some(StatusLsp { texto, tipo, erros: conta(DiagnosticSeverity::ERROR), avisos: conta(DiagnosticSeverity::WARNING) })
}

impl StatusLsp {
    pub fn desenhar(self, t: &Tema) -> AnyElement {
        let plural = |n: usize, um: &str, varios: &str| format!("{n} {}", if n == 1 { um } else { varios });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(gpui::px(8.))
            .max_w(gpui::px(420.))
            .child(div().truncate().text_color(t.apagado).child(SharedString::from(self.texto)))
            .when(self.tipo == TipoStatus::Pronto && self.erros == 0 && self.avisos == 0, |d| d.child(div().text_color(t.apagado).child("sem problemas")))
            .when(self.erros > 0, |d| d.child(div().text_color(t.erro).child(plural(self.erros, "erro", "erros"))))
            .when(self.avisos > 0, |d| d.child(div().text_color(t.aviso).child(plural(self.avisos, "aviso", "avisos"))))
            .into_any_element()
    }
}

// ---------------------------------------------------------------- os provedores do editor

struct Provedor {
    doc: Documento,
    caminho: PathBuf,
    /// Mudou desde o último envio ao servidor.
    sujo: Cell<bool>,
    envio: RefCell<Option<Task<()>>>,
}

impl Provedor {
    /// Manda o texto ao servidor se mudou (o pedido que vem depois precisa dele em dia).
    fn enviar(&self, texto: &Rope) {
        if self.sujo.replace(false) {
            self.envio.borrow_mut().take();
            self.doc.mudar(texto.to_string());
        }
    }
}

/// A palavra antes do cursor: (byte onde começa, texto).
fn palavra_antes(texto: &Rope, offset: usize) -> (usize, String) {
    let n: usize = texto.chars_at(offset).reversed().take_while(|c| c.is_alphanumeric() || *c == '_').map(char::len_utf8).sum();
    (offset - n, texto.slice(offset - n..offset).to_string())
}

impl CompletionProvider for Provedor {
    fn completions(&self, text: &Rope, offset: usize, _: CompletionContext, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<CompletionResponse>> {
        self.enviar(text);
        let (inicio, prefixo) = palavra_antes(text, offset);
        // logo depois de um caractere de gatilho (`.`, `::`), o servidor fica sabendo qual foi
        let gatilho = if prefixo.is_empty() {
            let antes: String = text.chars_at(offset).reversed().take(3).collect::<Vec<_>>().into_iter().rev().collect();
            self.doc.capacidades().gatilhos.into_iter().find(|g| antes.ends_with(g.as_str()))
        } else {
            None
        };
        let (ini, fim) = (text.offset_to_position(inicio), text.offset_to_position(offset));
        let rx = self.doc.completar(fim, gatilho);
        cx.background_spawn(async move {
            let lista = rx.await.map_err(|_| anyhow::anyhow!("pedido largado"))?.map_err(anyhow::Error::msg)?;
            Ok(CompletionResponse::Array(filtrar(lista, &prefixo, ini, fim)))
        })
    }

    fn is_completion_trigger(&self, _: usize, novo: &str, _: &mut App) -> bool {
        let mut cs = novo.chars();
        let (Some(c), None) = (cs.next(), cs.next()) else { return false };
        c.is_alphanumeric() || c == '_' || self.doc.capacidades().gatilhos.iter().any(|g| g.ends_with(c))
    }
}

/// Os itens que casam com o que foi digitado (as letras na ordem), os melhores primeiro. O editor insere o texto da
/// edição do item: quem não tem uma ganha, trocando a palavra digitada.
fn filtrar(lista: CompletionResponse, prefixo: &str, ini: Position, fim: Position) -> Vec<CompletionItem> {
    let itens = match lista {
        CompletionResponse::Array(v) => v,
        CompletionResponse::List(l) => l.items,
    };
    let q = prefixo.to_lowercase();
    let mut v: Vec<(i64, CompletionItem)> = itens
        .into_iter()
        .filter_map(|mut it| {
            let alvo = it.filter_text.clone().unwrap_or_else(|| it.label.clone());
            let nota = nota_do_item(&alvo, prefixo, &q)?;
            ajeitar_item(&mut it, ini, fim);
            Some((nota, it))
        })
        .collect();
    v.sort_by(|(na, a), (nb, b)| nb.cmp(na).then_with(|| a.sort_text.as_ref().unwrap_or(&a.label).cmp(b.sort_text.as_ref().unwrap_or(&b.label))));
    v.into_iter().take(MAX_ITENS).map(|(_, it)| it).collect()
}

/// None: não casa. Começo igual vale mais que letras soltas; o servidor desempata pela ordem dele.
fn nota_do_item(alvo: &str, prefixo: &str, q: &str) -> Option<i64> {
    if q.is_empty() {
        return Some(0);
    }
    let a = alvo.to_lowercase();
    let mut letras = a.chars();
    if !q.chars().all(|c| letras.any(|x| x == c)) {
        return None;
    }
    Some(if alvo.starts_with(prefixo) {
        300
    } else if a.starts_with(q) {
        200
    } else if a.contains(q) {
        100
    } else {
        0
    })
}

fn ajeitar_item(it: &mut CompletionItem, ini: Position, fim: Position) {
    if it.insert_text_format == Some(InsertTextFormat::SNIPPET) {
        it.insert_text = it.insert_text.take().map(|t| sem_snippet(&t));
        match &mut it.text_edit {
            Some(CompletionTextEdit::Edit(e)) => e.new_text = sem_snippet(&e.new_text),
            Some(CompletionTextEdit::InsertAndReplace(e)) => e.new_text = sem_snippet(&e.new_text),
            None => {}
        }
        it.insert_text_format = Some(InsertTextFormat::PLAIN_TEXT);
    }
    if it.text_edit.is_none() {
        let novo = it.insert_text.clone().unwrap_or_else(|| it.label.clone());
        it.text_edit = Some(CompletionTextEdit::Edit(TextEdit { range: lsp_types::Range::new(ini, fim), new_text: novo }));
    }
}

/// O texto de um snippet sem as marcas (`${1:x}` vira `x`; `$0` e `$1` somem; `${1|a,b|}` vira `a`).
fn sem_snippet(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' if i + 1 < c.len() && "$}\\".contains(c[i + 1]) => {
                out.push(c[i + 1]);
                i += 2;
            }
            '$' if i + 1 < c.len() && c[i + 1].is_ascii_digit() => {
                i += 1;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            '$' if i + 1 < c.len() && c[i + 1] == '{' => {
                // ${N:padrão} / ${N|a,b|} / ${N}: fica o padrão (que pode ter outros dentro)
                let mut j = i + 2;
                while j < c.len() && c[j].is_ascii_digit() {
                    j += 1;
                }
                let (mut nivel, mut k) = (1, j);
                while k < c.len() && nivel > 0 {
                    match c[k] {
                        '{' => nivel += 1,
                        '}' => nivel -= 1,
                        _ => {}
                    }
                    k += 1;
                }
                let dentro: String = c[j..k.saturating_sub(1).max(j)].iter().collect();
                if let Some(p) = dentro.strip_prefix(':') {
                    out.push_str(&sem_snippet(p));
                } else if let Some(o) = dentro.strip_prefix('|') {
                    out.push_str(o.trim_end_matches('|').split(',').next().unwrap_or(""));
                }
                i = k;
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

impl HoverProvider for Provedor {
    fn hover(&self, text: &Rope, offset: usize, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<Option<Hover>>> {
        if !self.doc.capacidades().hover {
            return Task::ready(Ok(None));
        }
        // sobre um erro, a mensagem dele (que o editor já mostra) basta: as duas caixas se sobreporiam
        let pos = text.offset_to_position(offset);
        let antes = |a: Position, b: Position| (a.line, a.character) <= (b.line, b.character);
        let sobre_erro = cx
            .try_global::<Linguagens>()
            .and_then(|l| l.diags.get(&self.caminho))
            .is_some_and(|v| v.iter().any(|d| antes(d.range.start, pos) && antes(pos, d.range.end) && d.range.start != d.range.end));
        if sobre_erro {
            return Task::ready(Ok(None));
        }
        self.enviar(text);
        let rx = self.doc.hover(text.offset_to_position(offset));
        cx.background_spawn(async move { Ok(rx.await.ok().and_then(Result::ok).flatten()) })
    }
}

impl DefinitionProvider for Provedor {
    fn definitions(&self, text: &Rope, offset: usize, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<Vec<LocationLink>>> {
        self.enviar(text);
        let rx = self.doc.definicao(text.offset_to_position(offset));
        cx.background_spawn(async move { Ok(rx.await.ok().and_then(Result::ok).unwrap_or_default()) })
    }
}

impl CodeActionProvider for Provedor {
    fn id(&self) -> SharedString {
        "lsp".into()
    }

    fn code_actions(&self, state: Entity<EditorState>, range: std::ops::Range<usize>, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<Vec<CodeAction>>> {
        let text = state.read(cx).text().clone();
        self.enviar(&text);
        let faixa = lsp_types::Range::new(text.offset_to_position(range.start), text.offset_to_position(range.end));
        let rx = self.doc.acoes(faixa);
        cx.background_spawn(async move { Ok(rx.await.ok().and_then(Result::ok).unwrap_or_default()) })
    }

    fn perform_code_action(&self, state: Entity<EditorState>, action: CodeAction, _: bool, window: &mut Window, cx: &mut App) -> Task<anyhow::Result<()>> {
        if let Some(e) = &action.edit {
            // só as edições deste arquivo (as de outros ficam de fora por enquanto), de trás para a frente
            let mut edits = edicoes_do_arquivo(e, &self.caminho);
            edits.sort_by_key(|e| std::cmp::Reverse((e.range.start.line, e.range.start.character)));
            if !edits.is_empty() {
                state.update(cx, |s, cx| s.apply_lsp_edits(&edits, window, cx));
            }
        }
        match action.command {
            Some(c) => {
                let rx = self.doc.executar(c);
                cx.background_spawn(async move {
                    let _ = rx.await;
                    Ok(())
                })
            }
            None => Task::ready(Ok(())),
        }
    }
}

fn edicoes_do_arquivo(e: &lsp_types::WorkspaceEdit, caminho: &Path) -> Vec<TextEdit> {
    let deste = |u: &lsp_types::Uri| linguagens::uri::uri_para_caminho(u).is_some_and(|c| linguagens::uri::normalizar(&c) == caminho);
    let mut out = Vec::new();
    if let Some(ch) = &e.changes {
        for (u, v) in ch {
            if deste(u) {
                out.extend(v.iter().cloned());
            }
        }
    }
    if let Some(DocumentChanges::Edits(v)) = &e.document_changes {
        for de in v.iter().filter(|d| deste(&d.text_document.uri)) {
            out.extend(de.edits.iter().map(|x| match x {
                lsp_types::OneOf::Left(e) => e.clone(),
                lsp_types::OneOf::Right(e) => e.text_edit.clone(),
            }));
        }
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn snippets_viram_texto() {
        assert_eq!(sem_snippet("println!(\"$1\")$0"), "println!(\"\")");
        assert_eq!(sem_snippet("fn ${1:nome}(${2:args}) {\n\t$0\n}"), "fn nome(args) {\n\t\n}");
        assert_eq!(sem_snippet("${1|um,dois|}"), "um");
        assert_eq!(sem_snippet("${1:a${2:b}c}"), "abc");
        assert_eq!(sem_snippet("custa \\$5"), "custa $5");
        assert_eq!(sem_snippet("texto sem marcas"), "texto sem marcas");
    }

    #[test]
    fn filtra_e_ordena_o_autocompletar() {
        let item = |l: &str| CompletionItem { label: l.into(), ..Default::default() };
        let lista = CompletionResponse::Array(vec![item("to_string"), item("push_str"), item("Stringify"), item("len"), item("as_str")]);
        let (ini, fim) = (Position::new(3, 4), Position::new(3, 6));
        let v = filtrar(lista, "st", ini, fim);
        let nomes: Vec<&str> = v.iter().map(|i| i.label.as_str()).collect();
        // começo igual primeiro; "len" não tem as letras
        assert_eq!(nomes[0], "Stringify");
        assert!(!nomes.contains(&"len"));
        assert!(nomes.contains(&"to_string") && nomes.contains(&"as_str"));
        // todo item ganha a edição que troca a palavra digitada
        assert!(v.iter().all(|i| matches!(&i.text_edit, Some(CompletionTextEdit::Edit(e)) if e.range == lsp_types::Range::new(ini, fim) && e.new_text == i.label)));
    }

    #[test]
    fn palavra_antes_do_cursor() {
        let r = Rope::from("let ação = x.pri");
        assert_eq!(palavra_antes(&r, r.len()), (r.len() - 3, "pri".into()));
        let r = Rope::from("x.");
        assert_eq!(palavra_antes(&r, 2), (2, String::new()));
    }
}
