//! A IDE falando com os servidores de linguagem (o crate `linguagens`): cada editor de um arquivo com servidor ganha
//! os provedores do editor do gpui-kit (autocompletar, hover, ir para a definição, ações de código com Ctrl+.) e os
//! diagnósticos sublinhados (com a mensagem ao passar o mouse). A barra de baixo mostra o estado do servidor e os
//! erros e avisos do arquivo aberto. Sem servidor instalado, o editor fica como sempre foi.
//!
//! As edições em vários arquivos (ações de código, renomear com F2, `workspace/applyEdit` depois de um comando) vão
//! para o editor aberto do arquivo, com desfazer (um Ctrl+Z desfaz a edição inteira daquele arquivo), ou, com o arquivo
//! fechado, direto para o disco (só dentro da sala; o servidor fica sabendo pelo `didChangeWatchedFiles`).
//!
//! O autocompletar: o editor do gpui-kit insere o texto do item e não diz qual foi; o item aceito é reconhecido pela
//! edição que chega (o lugar e o texto inseridos; itens com a mesma troca ganham uma faixa um pouco diferente para não
//! se confundirem). Aí entram as edições extras (o import automático, resolvido no servidor quando ele pede) e o
//! comando do item. Snippets entram sem as marcas, com o primeiro campo selecionado; o Tab vai para o campo seguinte e
//! o Shift+Tab volta (`snippet_ativo`: o editor não tem campos de snippet, então as teclas são pegas antes dele, só
//! enquanto há um snippet ativo no editor com o foco).
//!
//! O realce semântico (o servidor diz o que cada identificador é: parâmetro, propriedade, membro de enum…) é pedido ao
//! abrir e depois de uma pausa na digitação, e pintado com as cores do tema do VS Code (`tema_semantico`) numa coleção
//! de decorações do editor, por cima do realce do tree-sitter. As faixas acompanham as edições até a resposta nova
//! chegar (sem piscar); com o servidor fora do ar, sem suporte ou com o realce semântico desligado no tema, some.
//!
//! Tudo o que fala com o servidor roda fora da thread da interface: os provedores devolvem tarefas que só esperam a
//! resposta, e os eventos (diagnósticos, estado, edições pedidas) chegam por um canal lido numa tarefa da GPUI.

pub(crate) mod estrutura;

use super::snippet_ativo::SnippetAtivo;
use super::Ide;
use crate::tema::Tema;
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, AnyWindowHandle, App, AppContext, Context, Entity, EntityId, Focusable, Global, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, SharedString, Styled, Subscription, Task, WeakEntity, Window,
};
use gpui_kit::component::input::{
    CodeActionProvider, CompletionProvider, DefinitionProvider, EditorState, HoverProvider, Input, InputEditsEvent, InputEvent, InputState,
    Rope, RopeExt, TextDecoration, TextDecorationCollection,
};
use linguagens::edicao::{self, Operacao};
use linguagens::lsp_types::{
    self, CodeAction, CompletionContext, CompletionItem, CompletionResponse, CompletionTextEdit, Diagnostic, DiagnosticSeverity, Hover, InsertTextFormat,
    LocationLink, Position, TextEdit, WorkspaceEdit,
};
use linguagens::posicao::{Codificacao, Texto};
use linguagens::semantico::Semanticos;
use linguagens::snippet::Snippet;
use linguagens::{Chave, Documento, Estado, Evento, Gerente, MudancaArquivo, Renomeavel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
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
/// O realce semântico é pedido de novo depois desta pausa na digitação.
const PAUSA_SEMANTICO: Duration = Duration::from_millis(300);
/// Tentativas seguidas de pedir o realce semântico quando o servidor recusa (ainda indexando) ou cai.
const TENTATIVAS_SEMANTICO: u32 = 5;

gpui::actions!(escritorio_lsp, [RenomearSimbolo]);

struct DoEditor {
    caminho: PathBuf,
    chave: Chave,
    provedor: Weak<Provedor>,
    editor: WeakEntity<EditorState>,
    /// A pasta da sala (as edições do servidor não saem dela), a IDE e a janela do editor.
    sala: PathBuf,
    ide: WeakEntity<Ide>,
    janela: AnyWindowHandle,
}

/// O campo do nome novo do renomear (F2), por cima da IDE dona do editor.
struct Renomeacao {
    ide: EntityId,
    campo: Entity<InputState>,
    editor: WeakEntity<EditorState>,
    pos: Position,
    _sub: Subscription,
}

pub struct Linguagens {
    gerente: Arc<Gerente>,
    /// O estado de cada servidor e o nome do programa dele.
    estados: HashMap<Chave, (String, Estado)>,
    /// Os últimos diagnósticos de cada arquivo aberto.
    diags: HashMap<PathBuf, Vec<Diagnostic>>,
    editores: HashMap<PathBuf, Vec<WeakEntity<EditorState>>>,
    por_editor: HashMap<EntityId, DoEditor>,
    renomeacao: Option<Renomeacao>,
}

impl Global for Linguagens {}

/// Liga os servidores de linguagem (no começo do app): a tabela dos servidores, o canal dos eventos, o fechamento na
/// saída e as teclas (F12 vai para a definição; Ctrl+Espaço abre o autocompletar; Ctrl+K Ctrl+I mostra o hover; F2
/// renomeia o símbolo).
pub fn iniciar(cx: &mut App) {
    let arquivo = nucleo::Config::padrao().dados.join("linguagens.json");
    let (defs, erro) = linguagens::servidores::carregar(&arquivo);
    if let Some(e) = erro {
        log::warn!("linguagens.json com erro (ficam só os servidores conhecidos): {e}");
    }
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    // as respostas ao `workspace/configuration` seguem o settings.json do VS Code (e as escolhas do app)
    let settings_vscode = crate::tema_vscode::instalacoes().into_iter().next().map(|i| i.settings);
    if let Ok(mut r) = RIGOR_DO_APP.lock() {
        r.clone_from(&crate::preferencias::Preferencias::global(cx).rigor_python);
    }
    atualizar_rigor_do_vscode(settings_vscode.as_deref());
    let gerente = Arc::new(Gerente::novo(defs, tx).com_configuracao(camadas_de_configuracao(settings_vscode.clone())));
    cx.set_global(Linguagens {
        gerente: gerente.clone(),
        estados: HashMap::new(),
        diags: HashMap::new(),
        editores: HashMap::new(),
        por_editor: HashMap::new(),
        renomeacao: None,
    });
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
    // o settings.json do VS Code mudou: os servidores pedem a configuração de novo
    let g2 = gerente.clone();
    cx.spawn(async move |cx| {
        let data = |p: &Option<PathBuf>| p.as_ref().and_then(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        let mut antes = data(&settings_vscode);
        loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let agora = data(&settings_vscode);
            if agora != antes {
                antes = agora;
                atualizar_rigor_do_vscode(settings_vscode.as_deref());
                g2.configuracao_mudou();
                cx.update(|cx| cx.refresh_windows());
            }
        }
    })
    .detach();
    // na saída: shutdown/exit em todos (o que não sair a tempo é encerrado pelo processo; no Windows, pelo job)
    cx.on_app_quit(move |_| {
        gerente.encerrar_todos(Duration::from_millis(1500));
        async {}
    })
    .detach();
    // as teclas (F12, Ctrl+Space, Ctrl+K Ctrl+I, F2) ficam no registro dos atalhos (`crate::atalhos`), que as liga
    cx.on_action(|_: &RenomearSimbolo, cx| pedir_renomear(cx));
    // Ctrl+Shift+Espaço: a ajuda da assinatura (como no VS Code; a tecla fica no registro dos atalhos)
    cx.on_action(|_: &estrutura::MostrarAssinatura, cx| estrutura::mostrar_assinatura(cx));
    // Tab e Shift+Tab entre os campos do snippet (antes do recuo do editor), Esc sai do modo snippet
    cx.intercept_keystrokes(tecla_do_snippet).detach();
    // o tema mudou (ou o realce semântico foi ligado/desligado nele): pinta de novo com as cores novas
    cx.observe_global::<crate::tema::SemanticoDoTema>(|cx| semantico_em_todos(None, false, cx)).detach();
    // a lista dos servidores achados, para as Configurações
    crate::configuracoes::procurar_servidores(cx);
}

// ---------------------------------------------------------------- a configuração dos servidores

/// O rigor da checagem de tipos do Python escolhido nas Configurações (vazio = segue o VS Code); lido na thread de cada
/// servidor quando ele pede a configuração.
static RIGOR_DO_APP: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// O rigor que o settings.json do VS Code dá (para as Configurações mostrarem), relido quando o arquivo muda.
static RIGOR_DO_VSCODE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Um `settings.json` (JSON com comentários) como mapa; ausente ou ilegível, vazio. Só lê.
fn ler_settings(p: &Path) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(p).ok().and_then(|t| crate::tema::ler_jsonc(t.trim_start_matches('\u{feff}'))).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// As camadas da configuração de um projeto: o settings.json do usuário do VS Code, o `.vscode/settings.json` do
/// projeto e a escolha do app.
fn camadas_de_configuracao(settings_vscode: Option<PathBuf>) -> linguagens::configuracao::Camadas {
    Arc::new(move |raiz: &Path| {
        let mut v = Vec::new();
        if let Some(a) = &settings_vscode {
            v.push(ler_settings(a));
        }
        v.push(ler_settings(&raiz.join(".vscode").join("settings.json")));
        let r = RIGOR_DO_APP.lock().map(|r| r.clone()).unwrap_or_default();
        v.push(linguagens::configuracao::camada_do_app(&r));
        v
    })
}

fn atualizar_rigor_do_vscode(settings: Option<&Path>) {
    let camadas: Vec<_> = settings.map(ler_settings).into_iter().collect();
    if let Ok(mut r) = RIGOR_DO_VSCODE.lock() {
        *r = linguagens::configuracao::rigor(&camadas);
    }
}

/// O rigor da checagem de tipos do Python no VS Code ("off" sem a chave, como o Pylance).
pub fn rigor_python_do_vscode() -> String {
    RIGOR_DO_VSCODE.lock().map(|r| r.clone()).unwrap_or_default()
}

/// Troca o rigor da checagem de tipos do Python (vazio = segue o VS Code): grava, e os servidores abertos pedem a
/// configuração de novo.
pub fn mudar_rigor_python(valor: &str, cx: &mut App) {
    let valor = valor.to_string();
    if let Ok(mut r) = RIGOR_DO_APP.lock() {
        r.clone_from(&valor);
    }
    crate::preferencias::Preferencias::mudar(cx, move |p| p.rigor_python = valor);
    if let Some(l) = cx.try_global::<Linguagens>() {
        l.gerente.configuracao_mudou();
    }
    cx.refresh_windows();
}

fn tratar(ev: Evento, cx: &mut App) {
    let Some(l) = cx.try_global::<Linguagens>() else { return };
    match ev {
        Evento::Estado { chave, programa, estado } => {
            let antes = l.estados.get(&chave).map(|(_, e)| e.clone());
            let mudou = l.estados.get(&chave) != Some(&(programa.clone(), estado.clone()));
            if mudou {
                cx.global_mut::<Linguagens>().estados.insert(chave.clone(), (programa, estado.clone()));
                cx.refresh_windows();
            }
            match estado {
                // ficou pronto (iniciou, voltou depois de cair, terminou de indexar): pede o realce de novo
                Estado::Pronto if antes != Some(Estado::Pronto) => {
                    semantico_em_todos(Some(&chave), true, cx);
                    // e os símbolos (a trilha, o Ctrl+Shift+O)
                    for p in provedores_de(&chave, cx) {
                        p.pedir_simbolos(Duration::ZERO, true, cx);
                    }
                }
                // fora do ar: o realce dele some
                Estado::Indisponivel(_) | Estado::Parado => {
                    for p in provedores_de(&chave, cx) {
                        p.limpar_semantico(cx);
                    }
                }
                _ => {}
            }
        }
        Evento::SemanticoMudou { chave } => semantico_em_todos(Some(&chave), true, cx),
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
        Evento::AplicarEdicao { chave, rotulo, edicao, resposta } => {
            // a sala e a janela de um editor aberto do mesmo servidor
            let alvo = l.por_editor.values().find(|d| d.chave == chave).map(|d| (d.sala.clone(), d.ide.clone(), d.janela));
            let Some((sala, ide, janela)) = alvo else {
                resposta.responder(false, Some("nenhum arquivo do projeto aberto no editor".into()));
                return;
            };
            let r = janela.update(cx, |_, window, cx| aplicar_edicao(&edicao, &sala, window, cx)).unwrap_or_else(|_| Err(tr!("a janela fechou").into()));
            match r {
                Ok(res) => {
                    resposta.responder(true, None);
                    depois_de_aplicar(&ide, &res, cx);
                }
                Err(e) => {
                    let o_que = rotulo.map(|r| format!(" ({r})")).unwrap_or_default();
                    avisar(&ide, trf!("Não deu para aplicar a edição do servidor{o_que}: {e}", o_que, e), true, cx);
                    resposta.responder(false, Some(e));
                }
            }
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

/// Um aviso no canto da IDE (`erro`: com a borda vermelha).
fn avisar(ide: &WeakEntity<Ide>, texto: String, erro: bool, cx: &mut App) {
    let _ = ide.update(cx, |ide, cx| {
        if erro {
            ide.aviso(texto);
        } else {
            ide.nota(texto);
        }
        cx.notify();
    });
}

/// Liga o editor de um arquivo da sala ao servidor da linguagem dele (se houver um para a extensão). Os avulsos, de
/// fora da sala, ficam sem.
pub(super) fn ligar(raiz: &Path, rel: &str, ed: &Entity<EditorState>, texto: &str, ide: WeakEntity<Ide>, window: &mut Window, cx: &mut App) {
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
    let prov = Rc::new_cyclic(|eu| Provedor {
        eu: eu.clone(),
        doc,
        caminho: caminho.clone(),
        sala: sala.clone(),
        ide: ide.clone(),
        sujo: Cell::new(false),
        envio: RefCell::new(None),
        lista: RefCell::new(None),
        editor: ed.downgrade(),
        semantico: RefCell::new(EstadoSemantico::default()),
        snippet: RefCell::new(None),
        simbolos: RefCell::new(Default::default()),
    });

    // ir para a definição em outro arquivo: abre na IDE (fora da sala, só avisa)
    let sala2 = linguagens::uri::normalizar(&sala);
    let atual = caminho.clone();
    let ide2 = ide.clone();
    let mostrar: gpui_kit::component::input::ShowDocumentHandler = Rc::new(move |p: &lsp_types::ShowDocumentParams, _: &mut Window, cx: &mut App| {
        let Some(destino) = linguagens::uri::uri_para_caminho(&p.uri).map(|c| linguagens::uri::normalizar(&c)) else { return false };
        if destino == atual {
            return false;
        }
        let pos = p.selection.map(|r| (r.start.line + 1, r.start.character + 1));
        let rel = destino.strip_prefix(&sala2).ok().map(|r| r.to_string_lossy().replace('\\', "/"));
        let _ = ide2.update(cx, |ide, cx| {
            match rel {
                Some(rel) => ide.abrir_caminho(&rel, pos, cx),
                None => {
                    ide.aviso(trf!("A definição fica fora do projeto: {caminho}", caminho = destino.display()));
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
    // o realce semântico: uma coleção de decorações só dele (as faixas andam com as edições)
    let colecao = ed.update(cx, |e, cx| e.create_decorations_collection(Vec::new(), cx));
    prov.semantico.borrow_mut().colecao = Some(colecao);
    prov.pedir_semantico(Duration::ZERO, true, cx);
    // os símbolos do arquivo e a ajuda da assinatura (`estrutura`)
    prov.pedir_simbolos(Duration::ZERO, true, cx);
    estrutura::ligar_assinatura(ed, &prov, cx);

    // o que se digita vai ao servidor depois de uma pausa (e antes de qualquer pedido, se ainda não foi)
    let fraco = Rc::downgrade(&prov);
    let id = ed.entity_id();
    App::subscribe(cx, ed, move |ed, ev: &InputEvent, cx| {
        if !matches!(ev, InputEvent::Change) {
            return;
        }
        super::cartao::fechar(Some(ed.entity_id()), cx);
        let Some(p) = fraco.upgrade() else { return };
        p.sujo.set(true);
        p.pedir_semantico(PAUSA_SEMANTICO, true, cx);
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

    // a caixa do erro do gpui-kit (a mensagem com o fundo do diagnóstico, translúcido) dá lugar à do app (`cartao`),
    // que junta o erro e o hover: aberta pelo editor ao passar o mouse, é fechada antes de ser desenhada
    // e o cursor saiu dos campos do snippet ativo: o modo snippet termina
    let fraco = Rc::downgrade(&prov);
    App::observe(cx, ed, move |ed, cx| {
        if ed.read(cx).diagnostic_popover().is_some() {
            ed.update(cx, |e, cx| e.clear_diagnostic_popover(cx));
        }
        if let Some(p) = fraco.upgrade() {
            p.conferir_snippet(&ed, cx);
        }
    })
    .detach();

    // o item do autocompletar aceito: o editor só insere o texto; o resto (import, cursor do snippet, comando) é aqui
    let fraco = Rc::downgrade(&prov);
    window
        .subscribe(ed, cx, move |ed, ev: &InputEditsEvent, window, cx| {
            let Some(p) = fraco.upgrade() else { return };
            // os campos do snippet ativo acompanham a edição (antes de um snippet novo começar com ela)
            p.snippet_editado(ev);
            // qualquer edição invalida a lista (a próxima resposta traz outra)
            let Some(lista) = p.lista.borrow_mut().take() else { return };
            let [(e, depois)] = ev.edits() else { return };
            if e.new_end_byte > depois.len() || e.start_byte > e.new_end_byte {
                return;
            }
            let inserido = depois.slice(e.start_byte..e.new_end_byte).to_string();
            let Lista { antes, itens } = lista;
            if let Some(g) = itens.into_iter().find(|g| g.inicio == e.start_byte && g.fim == e.old_end_byte && g.texto == inserido) {
                p.aceito(&ed, &antes, g, window, cx);
            }
        })
        .detach();

    // editor fechado: sai dos registros (o documento fecha no servidor quando o provedor cai junto com o editor)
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
    let janela = window.window_handle();
    l.por_editor.insert(id, DoEditor { caminho: caminho.clone(), chave, provedor: Rc::downgrade(&prov), editor: ed.downgrade(), sala, ide, janela });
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

// ---------------------------------------------------------------- edições em vários arquivos

/// O que uma edição aplicada mexeu.
#[derive(Default)]
struct Resumo {
    arquivos: usize,
    trocas: usize,
    /// Algo mudou no disco (a árvore da IDE se relê).
    disco: bool,
}

fn depois_de_aplicar(ide: &WeakEntity<Ide>, r: &Resumo, cx: &mut App) {
    if r.disco {
        let _ = ide.update(cx, |ide, cx| {
            ide.recarregar(cx);
            cx.notify();
        });
    }
}

/// Arquivos que a IDE mudou no disco (o substituir do Buscar): os servidores ficam sabendo (`didChangeWatchedFiles`).
pub(super) fn avisar_mudados(caminhos: &[PathBuf], cx: &App) {
    let Some(g) = cx.try_global::<Linguagens>().map(|l| l.gerente.clone()) else { return };
    let v: Vec<(PathBuf, MudancaArquivo)> = caminhos.iter().filter_map(|p| std::fs::canonicalize(p).ok()).map(|p| (linguagens::uri::normalizar(&p), MudancaArquivo::Mudado)).collect();
    if !v.is_empty() {
        g.avisar_arquivos(&v);
    }
}

/// Itens que a árvore moveu ou copiou dentro da sala (`de` → `para`, relativos): os servidores ficam sabendo pelo
/// `didChangeWatchedFiles` (o caminho antigo apagado, se moveu; o novo criado).
pub(super) fn avisar_movidos(sala: &Path, pares: &[(String, String)], copiou: bool, cx: &App) {
    let Some(g) = cx.try_global::<Linguagens>().map(|l| l.gerente.clone()) else { return };
    let Ok(sala) = std::fs::canonicalize(sala) else { return };
    let mut v: Vec<(PathBuf, MudancaArquivo)> = Vec::new();
    for (de, para) in pares {
        if !copiou {
            v.push((linguagens::uri::normalizar(&sala.join(de)), MudancaArquivo::Apagado));
        }
        v.push((linguagens::uri::normalizar(&sala.join(para)), MudancaArquivo::Criado));
    }
    if !v.is_empty() {
        g.avisar_arquivos(&v);
    }
}

/// Os editores abertos de um arquivo (o caminho normalizado, como o gerente compara).
fn editores_de(caminho: &Path, cx: &App) -> Vec<Entity<EditorState>> {
    cx.try_global::<Linguagens>().and_then(|l| l.editores.get(caminho)).map(|v| v.iter().filter_map(|w| w.upgrade()).collect()).unwrap_or_default()
}

/// Aplica uma `WorkspaceEdit` (colunas em caracteres): cada arquivo aberto num editor muda lá (com desfazer); os
/// fechados mudam no disco. Tudo dentro de `sala`. Para no primeiro erro (o que já foi aplicado fica).
fn aplicar_edicao(e: &WorkspaceEdit, sala: &Path, window: &mut Window, cx: &mut App) -> Result<Resumo, String> {
    let ops = edicao::operacoes(e)?;
    let sala_real = std::fs::canonicalize(sala).map_err(|e| e.to_string())?;
    let base = linguagens::uri::normalizar(&sala_real);
    let mut mudados: Vec<(PathBuf, MudancaArquivo)> = Vec::new();
    let mut resumo = Resumo { arquivos: edicao::arquivos_tocados(&ops), ..Default::default() };
    let mut erro = None;
    for op in &ops {
        match aplicar_operacao(op, &sala_real, &base, &mut mudados, window, cx) {
            Ok(n) => resumo.trocas += n,
            Err(e) => {
                erro = Some(e);
                break;
            }
        }
    }
    resumo.disco = !mudados.is_empty();
    if let Some(g) = cx.try_global::<Linguagens>().map(|l| l.gerente.clone()).filter(|_| !mudados.is_empty()) {
        g.avisar_arquivos(&mudados);
    }
    match erro {
        Some(e) => Err(e),
        None => Ok(resumo),
    }
}

/// Uma operação de uma `WorkspaceEdit`; devolve quantas trocas de texto fez.
fn aplicar_operacao(op: &Operacao, sala: &Path, base: &Path, mudados: &mut Vec<(PathBuf, MudancaArquivo)>, window: &mut Window, cx: &mut App) -> Result<usize, String> {
    use crate::ide::escrita;
    let rel = |c: &Path| -> Result<String, String> {
        c.strip_prefix(base).ok().map(|r| r.to_string_lossy().replace('\\', "/")).filter(|r| !r.is_empty()).ok_or_else(|| trf!("fora do projeto: {caminho}", caminho = c.display()))
    };
    match op {
        Operacao::Editar { caminho, edicoes } => {
            let eds = editores_de(caminho, cx);
            if !eds.is_empty() {
                for ed in &eds {
                    aplicar_no_editor(ed, edicoes, window, cx)?;
                }
                return Ok(edicoes.len());
            }
            let r = rel(caminho)?;
            let full = crate::ide::resolver_dentro(sala, &r).ok_or_else(|| trf!("{r} não encontrado", r))?;
            let bytes = std::fs::read(&full).map_err(|e| format!("{r}: {e}"))?;
            let texto = String::from_utf8(bytes).map_err(|_| trf!("{r} não está em UTF-8", r))?;
            let novo = edicao::aplicar_em_texto(&texto, edicoes, &mut []).map_err(|e| format!("{r}: {e}"))?;
            if novo != texto {
                escrita::salvar(sala, &r, &novo, None, true).map_err(|e| format!("{r}: {e}"))?;
                mudados.push((caminho.clone(), MudancaArquivo::Mudado));
            }
            Ok(edicoes.len())
        }
        Operacao::Criar { caminho, sobrescrever, ignorar_se_existe } => {
            let r = rel(caminho)?;
            if caminho.exists() {
                if *sobrescrever {
                    escrita::salvar(sala, &r, "", None, true).map_err(|e| format!("{r}: {e}"))?;
                    mudados.push((caminho.clone(), MudancaArquivo::Mudado));
                } else if !ignorar_se_existe {
                    return Err(trf!("{r} já existe", r));
                }
                return Ok(0);
            }
            escrita::criar(sala, &r, false).map_err(|e| format!("{r}: {e}"))?;
            mudados.push((caminho.clone(), MudancaArquivo::Criado));
            Ok(0)
        }
        Operacao::Renomear { de, para, sobrescrever, ignorar_se_existe } => {
            let (rd, rp) = (rel(de)?, rel(para)?);
            if para.exists() {
                if *sobrescrever {
                    escrita::para_lixeira(sala, std::slice::from_ref(&rp)).map_err(|e| format!("{rp}: {e}"))?;
                } else if *ignorar_se_existe {
                    return Ok(0);
                } else {
                    return Err(trf!("{r} já existe", r = rp));
                }
            }
            escrita::renomear(sala, &rd, &rp).map_err(|e| format!("{rd}: {e}"))?;
            mudados.push((de.clone(), MudancaArquivo::Apagado));
            mudados.push((para.clone(), MudancaArquivo::Criado));
            Ok(0)
        }
        Operacao::Apagar { caminho, recursivo, ignorar_se_nao_existe } => {
            let r = rel(caminho)?;
            if !caminho.exists() {
                return if *ignorar_se_nao_existe { Ok(0) } else { Err(trf!("{r} não existe", r)) };
            }
            if caminho.is_dir() && !recursivo && std::fs::read_dir(caminho).is_ok_and(|mut d| d.next().is_some()) {
                return Err(trf!("a pasta {r} não está vazia", r));
            }
            // apagar manda para a lixeira, como na árvore
            escrita::para_lixeira(sala, std::slice::from_ref(&r)).map_err(|e| format!("{r}: {e}"))?;
            mudados.push((caminho.clone(), MudancaArquivo::Apagado));
            Ok(0)
        }
    }
}

/// Aplica edições (colunas em caracteres, contadas no texto atual) no editor numa troca só: um Ctrl+Z desfaz todas. O
/// cursor e a seleção andam junto.
fn aplicar_no_editor(ed: &Entity<EditorState>, edicoes: &[TextEdit], window: &mut Window, cx: &mut App) -> Result<(), String> {
    let (texto, sel) = {
        let e = ed.read(cx);
        (e.text().to_string(), e.selected_range())
    };
    let mut marcas = [sel.start, sel.end];
    let novo = edicao::aplicar_em_texto(&texto, edicoes, &mut marcas)?;
    let antes = Texto::novo(texto);
    let Some((faixa, trecho)) = linguagens::posicao::diferenca(&antes, &novo, Codificacao::Utf32) else { return Ok(()) };
    let (a, b) = (antes.byte_de(faixa.start, Codificacao::Utf32), antes.byte_de(faixa.end, Codificacao::Utf32));
    ed.update(cx, |e, cx| {
        e.set_selected_range(a..b, cx);
        e.replace(trecho, window, cx);
        e.set_selected_range(marcas[0].min(novo.len())..marcas[1].min(novo.len()), cx);
    });
    Ok(())
}

// ---------------------------------------------------------------- Tab entre os campos do snippet

/// Vê cada tecla antes dos atalhos (o Tab do editor é o recuo): no editor com o foco e um snippet ativo, o Tab vai ao
/// campo seguinte e o Shift+Tab ao anterior; com o menu do autocompletar aberto, o Tab aceita o item (como no VS
/// Code). O Esc sai do modo snippet (e segue para o editor: fecha o menu, tira os cursores extras). Sem snippet
/// ativo, nada muda.
fn tecla_do_snippet(ev: &gpui::KeystrokeEvent, window: &mut Window, cx: &mut App) {
    let (k, m) = (&ev.keystroke, &ev.keystroke.modifiers);
    // o Esc fecha a ajuda da assinatura (e segue para o editor)
    if k.key == "escape" && estrutura::assinatura_aberta(cx) {
        estrutura::fechar_assinatura(cx);
    }
    if m.control || m.alt || m.platform || m.function {
        return;
    }
    let passo: isize = match k.key.as_str() {
        "tab" if m.shift => -1,
        "tab" => 1,
        "escape" if !m.shift => 0,
        _ => return,
    };
    let Some(l) = cx.try_global::<Linguagens>() else { return };
    let alvo = l
        .por_editor
        .values()
        .filter_map(|d| Some((d.editor.upgrade()?, d.provedor.upgrade()?)))
        .find(|(e, p)| p.snippet.borrow().is_some() && e.read(cx).focus_handle(cx).is_focused(window));
    let Some((ed, p)) = alvo else { return };
    let menu = ed.read(cx).completion_menu_state().open;
    if passo == 0 {
        if !menu {
            p.snippet.borrow_mut().take();
        }
        return;
    }
    cx.stop_propagation();
    if menu && passo > 0 {
        ed.update(cx, |e, cx| e.route_overlay_action(Box::new(gpui_kit::component::input::Enter { secondary: false, shift: false }), window, cx));
        return;
    }
    if menu {
        ed.update(cx, |e, cx| e.dismiss_completion_overlay(cx));
    }
    p.pular(passo, &ed, cx);
}

// ---------------------------------------------------------------- renomear (F2)

/// F2 num editor com servidor: pergunta ao servidor se dá para renomear ali e abre o campo do nome novo.
fn pedir_renomear(cx: &mut App) {
    let Some(janela) = cx.active_window() else { return };
    // a janela está ocupada despachando a tecla: depois dela, o editor com servidor que tem o foco
    cx.defer(move |cx| {
        let _ = janela.update(cx, |_, window, cx| {
            let Some(l) = cx.try_global::<Linguagens>() else { return };
            let ed = l.por_editor.values().filter_map(|d| d.editor.upgrade()).find(|e| e.read(cx).focus_handle(cx).is_focused(window));
            if let Some(ed) = ed {
                abrir_renomear(ed.downgrade(), window, cx);
            }
        });
    });
}

/// A palavra (letras, números, `_`) em volta de `offset`.
fn palavra_em(texto: &Rope, offset: usize) -> String {
    let e = |c: &char| c.is_alphanumeric() || *c == '_';
    let antes: String = texto.chars_at(offset).reversed().take_while(e).collect::<Vec<_>>().into_iter().rev().collect();
    let depois: String = texto.chars_at(offset).take_while(e).collect();
    format!("{antes}{depois}")
}

fn abrir_renomear(ed: WeakEntity<EditorState>, window: &mut Window, cx: &mut App) {
    let Some(entidade) = ed.upgrade() else { return };
    let Some((p, ide)) = cx.try_global::<Linguagens>().and_then(|l| l.por_editor.get(&entidade.entity_id())).and_then(|d| Some((d.provedor.upgrade()?, d.ide.clone()))) else {
        return;
    };
    let caps = p.doc.capacidades();
    if !caps.renomear {
        avisar(&ide, tr!("O servidor de linguagem deste arquivo não renomeia.").into(), true, cx);
        return;
    }
    let texto = entidade.read(cx).text().clone();
    p.enviar(&texto);
    let offset = entidade.read(cx).cursor();
    let pos = texto.offset_to_position(offset);
    let palavra = palavra_em(&texto, offset);
    if !caps.preparar_renomear {
        if palavra.is_empty() {
            avisar(&ide, tr!("Não há nada para renomear aqui.").into(), true, cx);
        } else {
            mostrar_campo(ed, ide, pos, palavra, window, cx);
        }
        return;
    }
    let rx = p.doc.preparar_renomear(pos);
    let janela = window.window_handle();
    cx.spawn(async move |cx| {
        let r = rx.await;
        cx.update(|cx| {
            let _ = janela.update(cx, |_, window, cx| match r {
                Ok(Ok(Renomeavel::Sim { faixa, nome })) => {
                    let da_faixa = faixa.map(|f| texto.slice(texto.position_to_offset(&f.start)..texto.position_to_offset(&f.end)).to_string());
                    let nome = nome.or(da_faixa).filter(|n| !n.is_empty()).unwrap_or(palavra);
                    mostrar_campo(ed, ide, pos, nome, window, cx);
                }
                Ok(Ok(Renomeavel::Nao)) => avisar(&ide, tr!("Não há nada para renomear aqui.").into(), true, cx),
                Ok(Err(e)) => avisar(&ide, trf!("Não dá para renomear: {e}", e), true, cx),
                Err(_) => {}
            });
        });
    })
    .detach();
}

fn mostrar_campo(ed: WeakEntity<EditorState>, ide: WeakEntity<Ide>, pos: Position, nome: String, window: &mut Window, cx: &mut App) {
    let n = nome.len();
    let campo = cx.new(|cx| InputState::new(window, cx).default_value(nome));
    campo.update(cx, |c, cx| {
        c.focus(window, cx);
        c.set_selected_range(0..n, cx);
    });
    let sub = window.subscribe(&campo, cx, |_, ev: &InputEvent, window, cx| match ev {
        InputEvent::PressEnter { .. } => confirmar_renomear(window, cx),
        // clicou fora: desiste
        InputEvent::Blur => drop(fechar_renomear(false, window, cx)),
        _ => {}
    });
    let Some(l) = cx.try_global::<Linguagens>().is_some().then(|| cx.global_mut::<Linguagens>()) else { return };
    l.renomeacao = Some(Renomeacao { ide: ide.entity_id(), campo, editor: ed, pos, _sub: sub });
    cx.refresh_windows();
}

/// Fecha o campo; `voltar`: o foco volta ao editor.
fn fechar_renomear(voltar: bool, window: &mut Window, cx: &mut App) -> Option<Renomeacao> {
    let r = cx.try_global::<Linguagens>()?.renomeacao.is_some().then(|| cx.global_mut::<Linguagens>().renomeacao.take()).flatten()?;
    if voltar && let Some(ed) = r.editor.upgrade() {
        ed.update(cx, |e, cx| e.focus(window, cx));
    }
    cx.refresh_windows();
    Some(r)
}

fn confirmar_renomear(window: &mut Window, cx: &mut App) {
    let Some(r) = fechar_renomear(true, window, cx) else { return };
    let novo = r.campo.read(cx).value().trim().to_string();
    let Some(ed) = r.editor.upgrade() else { return };
    let Some((p, ide)) = cx.try_global::<Linguagens>().and_then(|l| l.por_editor.get(&ed.entity_id())).and_then(|d| Some((d.provedor.upgrade()?, d.ide.clone()))) else {
        return;
    };
    if novo.is_empty() {
        return;
    }
    p.enviar(&ed.read(cx).text().clone());
    let rx = p.doc.renomear(r.pos, novo.clone());
    let (janela, sala, ide2) = (window.window_handle(), p.sala.clone(), ide.clone());
    cx.spawn(async move |cx| {
        let resposta = rx.await;
        cx.update(|cx| {
            let r = janela.update(cx, |_, window, cx| match resposta {
                Ok(Ok(Some(e))) => aplicar_edicao(&e, &sala, window, cx).map(Some),
                Ok(Ok(None)) => Ok(None),
                Ok(Err(e)) => Err(e),
                Err(_) => Err(tr!("o servidor não respondeu").into()),
            });
            match r {
                Ok(Ok(Some(res))) => {
                    depois_de_aplicar(&ide2, &res, cx);
                    let arquivos = trn!(res.arquivos, "{n} arquivo", "{n} arquivos");
                    let trocas = trn!(res.trocas, "{n} troca", "{n} trocas");
                    avisar(&ide2, trf!("Renomeado para “{novo}”: {trocas} em {arquivos}.", novo, trocas, arquivos), false, cx);
                }
                Ok(Ok(None)) => avisar(&ide2, tr!("O servidor não mandou nada para renomear.").into(), true, cx),
                Ok(Err(e)) => avisar(&ide2, trf!("Não deu para renomear: {e}", e), true, cx),
                Err(_) => {}
            }
        });
    })
    .detach();
}

/// O campo do renomear por cima da IDE (só na IDE dona do editor).
pub(super) fn renomear_el(t: &Tema, cx: &mut Context<Ide>) -> Option<AnyElement> {
    let campo = cx.try_global::<Linguagens>()?.renomeacao.as_ref().filter(|r| r.ide == cx.entity_id())?.campo.clone();
    Some(
        div()
            .absolute()
            .top(px(56.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("lsp-renomear")
                    .w(px(440.))
                    .p(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.caixa.borda)
                    .bg(t.caixa.fundo)
                    .text_color(t.caixa.texto)
                    .shadow_lg()
                    .capture_key_down(|e: &KeyDownEvent, window, cx| {
                        if e.keystroke.key == "escape" {
                            fechar_renomear(true, window, cx);
                            cx.stop_propagation();
                        }
                    })
                    .child(div().text_size(px(12.)).text_color(t.apagado).child(tr!("Renomear símbolo (Enter confirma, Esc cancela)")))
                    .child(Input::new(&campo)),
            )
            .into_any_element(),
    )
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
        Estado::Iniciando => (trf!("{programa}: iniciando…", programa), TipoStatus::Ocupado),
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
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(gpui::px(8.))
            .max_w(gpui::px(420.))
            .child(div().truncate().text_color(t.apagado).child(SharedString::from(self.texto)))
            .when(self.tipo == TipoStatus::Pronto && self.erros == 0 && self.avisos == 0, |d| d.child(div().text_color(t.apagado).child(tr!("sem problemas"))))
            .when(self.erros > 0, |d| d.child(div().text_color(t.erro).child(trn!(self.erros, "{n} erro", "{n} erros"))))
            .when(self.avisos > 0, |d| d.child(div().text_color(t.aviso).child(trn!(self.avisos, "{n} aviso", "{n} avisos"))))
            .into_any_element()
    }
}

// ---------------------------------------------------------------- o realce semântico

fn realce_semantico_ligado(cx: &App) -> bool {
    cx.try_global::<crate::tema::SemanticoDoTema>().is_some_and(|g| g.0.is_some())
}

/// Os provedores vivos dos editores de um servidor.
fn provedores_de(chave: &Chave, cx: &App) -> Vec<Rc<Provedor>> {
    let Some(l) = cx.try_global::<Linguagens>() else { return Vec::new() };
    l.por_editor.values().filter(|d| &d.chave == chave).filter_map(|d| d.provedor.upgrade()).collect()
}

/// O realce semântico dos editores de um servidor (`None`: de todos): `pedir` de novo ao servidor, ou só pintar de novo
/// com o tema de agora (pedindo quem ainda não tem tokens).
fn semantico_em_todos(chave: Option<&Chave>, pedir: bool, cx: &mut App) {
    let Some(l) = cx.try_global::<Linguagens>() else { return };
    let provs: Vec<Rc<Provedor>> = l.por_editor.values().filter(|d| chave.is_none_or(|c| &d.chave == c)).filter_map(|d| d.provedor.upgrade()).collect();
    let ligado = realce_semantico_ligado(cx);
    for p in provs {
        let sem_tokens = p.semantico.borrow().ultimo.is_none();
        if !ligado {
            p.limpar_semantico(cx);
        } else if pedir || sem_tokens {
            p.pedir_semantico(Duration::ZERO, true, cx);
        } else {
            p.pintar_semantico(cx);
        }
    }
}

/// As decorações dos tokens: cada tipo com modificadores resolvido uma vez só.
fn decoracoes_semanticas(r: &crate::tema_semantico::RealceSemantico, s: &Semanticos) -> Vec<TextDecoration> {
    let mut estilos: HashMap<(u32, u32), Option<gpui::HighlightStyle>> = HashMap::new();
    s.tokens
        .iter()
        .filter_map(|t| {
            let estilo = *estilos.entry((t.tipo, t.modificadores)).or_insert_with(|| {
                let tipo = s.legenda.tipo(t)?;
                r.estilo(tipo, &s.legenda.modificadores_de(t.modificadores), &s.linguagem).para_o_editor()
            });
            Some(TextDecoration::new(t.inicio..t.fim, estilo?))
        })
        .collect()
}

// ---------------------------------------------------------------- os provedores do editor

struct Provedor {
    eu: Weak<Provedor>,
    doc: Documento,
    caminho: PathBuf,
    sala: PathBuf,
    ide: WeakEntity<Ide>,
    /// Mudou desde o último envio ao servidor.
    sujo: Cell<bool>,
    envio: RefCell<Option<Task<()>>>,
    /// A última lista do autocompletar entregue ao editor (para saber qual item ele inseriu).
    lista: RefCell<Option<Lista>>,
    editor: WeakEntity<EditorState>,
    semantico: RefCell<EstadoSemantico>,
    /// O snippet inserido pelo autocompletar enquanto o Tab anda pelos campos dele.
    snippet: RefCell<Option<SnippetAtivo>>,
    /// Os símbolos do arquivo (`estrutura`).
    simbolos: RefCell<estrutura::EstadoSimbolos>,
}

/// O realce semântico de um editor.
#[derive(Default)]
struct EstadoSemantico {
    /// As decorações no editor (por cima do tree-sitter).
    colecao: Option<TextDecorationCollection>,
    /// O pedido agendado ou em voo (trocar cancela).
    tarefa: Option<Task<()>>,
    /// Os últimos tokens (para pintar de novo quando o tema muda).
    ultimo: Option<Rc<Semanticos>>,
    /// Pedidos seguidos que falharam.
    falhas: u32,
}

struct Lista {
    /// O texto quando a lista foi pedida (o de antes da inserção).
    antes: Rope,
    itens: Vec<Guardado>,
}

/// Um item do autocompletar como o editor vai inseri-lo: a troca (bytes no texto de antes) e o texto.
struct Guardado {
    inicio: usize,
    fim: usize,
    texto: String,
    /// O item como veio do servidor (para o `completionItem/resolve` e as edições extras).
    original: CompletionItem,
    /// Snippet: os campos, em bytes dentro de `texto`.
    snippet: Option<Snippet>,
}

impl Provedor {
    /// Manda o texto ao servidor se mudou (o pedido que vem depois precisa dele em dia).
    fn enviar(&self, texto: &Rope) {
        if self.sujo.replace(false) {
            self.envio.borrow_mut().take();
            self.doc.mudar(texto.to_string());
        }
    }

    /// Manda o texto ao servidor mesmo sem o aviso de mudança: o editor pede o autocompletar (e insere o item) antes
    /// de avisar (`InputEvent::Change` vem depois), e o servidor responderia sobre o texto de antes (o rust-analyzer
    /// devolve uma faixa errada e o item entra fora do lugar). Texto igual ao último não vai de novo.
    fn enviar_ja(&self, texto: &Rope) {
        self.sujo.set(true);
        self.enviar(texto);
    }

    /// Pede o realce semântico depois de `atraso` (um pedido anterior, agendado ou em voo, é largado). `novo`: um
    /// pedido por causa de uma mudança (e não uma nova tentativa depois de uma falha). Com o realce semântico desligado
    /// no tema, só limpa.
    fn pedir_semantico(&self, atraso: Duration, novo: bool, cx: &mut App) {
        if !realce_semantico_ligado(cx) {
            self.limpar_semantico(cx);
            return;
        }
        let (eu, ed) = (self.eu.clone(), self.editor.clone());
        let tarefa = cx.spawn(async move |cx| {
            if !atraso.is_zero() {
                cx.background_executor().timer(atraso).await;
            }
            // o texto vai ao servidor antes do pedido: as faixas da resposta valem neste texto
            let pedido = cx.update(|cx| {
                let (p, ed) = (eu.upgrade()?, ed.upgrade()?);
                let texto = ed.read(cx).text().clone();
                p.enviar(&texto);
                Some((p.doc.semantico(), texto))
            });
            let Some((rx, texto)) = pedido else { return };
            let r = rx.await;
            cx.update(|cx| {
                let (Some(p), Some(ed)) = (eu.upgrade(), ed.upgrade()) else { return };
                match r {
                    Ok(Ok(Some(s))) => {
                        // o texto mudou enquanto isso: o pedido da mudança já vem (as faixas de agora seguem as edições)
                        if ed.read(cx).text() != &texto {
                            return;
                        }
                        {
                            let mut e = p.semantico.borrow_mut();
                            e.ultimo = Some(Rc::new(s));
                            e.falhas = 0;
                        }
                        p.pintar_semantico(cx);
                    }
                    // o servidor não faz realce semântico
                    Ok(Ok(None)) => p.limpar_semantico(cx),
                    // recusou (ainda indexando), o texto mudou no caminho ou o servidor caiu: fica o de antes e tenta de
                    // novo daqui a pouco
                    Ok(Err(_)) | Err(_) => {
                        let n = {
                            let mut e = p.semantico.borrow_mut();
                            e.falhas += 1;
                            e.falhas
                        };
                        if n <= TENTATIVAS_SEMANTICO {
                            p.pedir_semantico(Duration::from_millis(500 * n as u64), false, cx);
                        }
                    }
                }
            });
        });
        let mut e = self.semantico.borrow_mut();
        if novo {
            e.falhas = 0;
        }
        e.tarefa = Some(tarefa);
    }

    /// Pinta os últimos tokens com as cores do tema (sem tema do VS Code ou com o realce desligado: nada).
    fn pintar_semantico(&self, cx: &mut App) {
        let (colecao, decoracoes) = {
            let e = self.semantico.borrow();
            let Some(colecao) = e.colecao.clone() else { return };
            let realce = cx.try_global::<crate::tema::SemanticoDoTema>().and_then(|g| g.0.clone());
            let decoracoes = match (realce, &e.ultimo) {
                (Some(r), Some(s)) => decoracoes_semanticas(&r, s),
                _ => Vec::new(),
            };
            (colecao, decoracoes)
        };
        colecao.set(decoracoes, cx);
    }

    /// Tira o realce semântico (e larga o pedido em voo).
    fn limpar_semantico(&self, cx: &mut App) {
        let colecao = {
            let mut e = self.semantico.borrow_mut();
            e.tarefa = None;
            e.ultimo = None;
            e.colecao.clone()
        };
        if let Some(c) = colecao {
            c.clear(cx);
        }
    }

    /// O editor inseriu o item `g` da lista: o cursor no campo do snippet, as edições extras (o import), resolvidas
    /// no servidor se for o caso, e o comando do item.
    fn aceito(&self, ed: &Entity<EditorState>, antes: &Rope, g: Guardado, window: &mut Window, cx: &mut App) {
        if let Some(s) = &g.snippet {
            let c = s.cursor();
            ed.update(cx, |e, cx| e.set_selected_range(g.inicio + c.start..g.inicio + c.end, cx));
            // com campos numerados, o modo snippet: o primeiro campo (com os espelhos e as opções de uma escolha) é
            // mostrado depois das edições desta volta (as extras, logo abaixo, deslocam os campos)
            let ativo = SnippetAtivo::novo(g.inicio, s, ed.read(cx).text().len());
            let tem = ativo.is_some();
            *self.snippet.borrow_mut() = ativo;
            if tem {
                let (eu, ed2) = (self.eu.clone(), ed.downgrade());
                window.defer(cx, move |_, cx| {
                    if let (Some(p), Some(ed)) = (eu.upgrade(), ed2.upgrade()) {
                        p.mostrar_campo(&ed, cx);
                    }
                });
            }
        }
        let extras = g.original.additional_text_edits.clone().unwrap_or_default();
        if !extras.is_empty() {
            // contadas no texto de antes da inserção: passam para o de depois
            let depois = ed.read(cx).text().to_string();
            let (t_antes, t_depois) = (Texto::novo(antes.to_string()), Texto::novo(depois));
            let delta = g.texto.len() as isize - (g.fim - g.inicio) as isize;
            let mover = |p: Position| {
                let b = t_antes.byte_de(p, Codificacao::Utf32);
                let b = if b >= g.fim { (b as isize + delta) as usize } else { b.min(g.inicio) };
                t_depois.posicao_de_byte(b, Codificacao::Utf32)
            };
            let movidas: Vec<TextEdit> =
                extras.iter().map(|e| TextEdit { range: lsp_types::Range::new(mover(e.range.start), mover(e.range.end)), new_text: e.new_text.clone() }).collect();
            if let Err(e) = aplicar_no_editor(ed, &movidas, window, cx) {
                log::warn!("lsp: edições extras do autocompletar: {e}");
            }
        }
        if extras.is_empty() && g.original.data.is_some() && self.doc.capacidades().resolver {
            // o servidor completa o item agora (o TypeScript e o rust-analyzer mandam o import assim), já com o texto
            // inserido
            self.enviar_ja(&ed.read(cx).text().clone());
            let rx = self.doc.resolver(g.original.clone());
            let (ed2, eu, janela) = (ed.downgrade(), self.eu.clone(), window.window_handle());
            let comando = g.original.command.clone();
            cx.spawn(async move |cx| {
                let Ok(Ok(it)) = rx.await else { return };
                cx.update(|cx| {
                    let _ = janela.update(cx, |_, window, cx| {
                        let (Some(ed), Some(p)) = (ed2.upgrade(), eu.upgrade()) else { return };
                        if let Some(extras) = it.additional_text_edits.filter(|v| !v.is_empty()) {
                            if let Err(e) = aplicar_no_editor(&ed, &extras, window, cx) {
                                log::warn!("lsp: edições do item resolvido: {e}");
                            }
                            // a edição deixa um cursor só: os dos espelhos do campo voltam
                            let (eu, ed2) = (p.eu.clone(), ed.downgrade());
                            window.defer(cx, move |_, cx| {
                                if let (Some(p), Some(ed)) = (eu.upgrade(), ed2.upgrade()) {
                                    p.refazer_espelhos(&ed, cx);
                                }
                            });
                        }
                        p.executar_comando(it.command.or(comando), &ed, cx);
                    });
                });
            })
            .detach();
        } else {
            self.executar_comando(g.original.command.clone(), ed, cx);
        }
    }

    // ------------------------------------------------------------ modo snippet

    /// Os campos do snippet ativo acompanham as edições do editor (a que leva o snippet inteiro termina o modo).
    fn snippet_editado(&self, ev: &InputEditsEvent) {
        let mut s = self.snippet.borrow_mut();
        let Some(a) = s.as_mut() else { return };
        if !ev.edits().iter().all(|(e, _)| a.editar(e.start_byte, e.old_end_byte, e.new_end_byte)) {
            *s = None;
        }
    }

    /// O cursor saiu dos campos (clique, setas, Ctrl+Home…): o modo snippet termina, como no VS Code. Com edições
    /// ainda não vistas (o tamanho do texto não bate), espera por elas.
    fn conferir_snippet(&self, ed: &Entity<EditorState>, cx: &App) {
        let mut s = self.snippet.borrow_mut();
        let Some(a) = s.as_ref() else { return };
        let e = ed.read(cx);
        if e.text().len() == a.tamanho() && !a.contem(&e.selected_range()) {
            *s = None;
        }
    }

    /// Seleciona o campo atual: o texto dele, um cursor em cada espelho e, numa escolha, o menu com as opções. No
    /// `$0` (o último), o modo termina.
    fn mostrar_campo(&self, ed: &Entity<EditorState>, cx: &mut App) {
        let Some(d) = self.snippet.borrow().as_ref().map(SnippetAtivo::destino) else { return };
        if d.ultimo {
            self.snippet.borrow_mut().take();
        }
        let Some((principal, espelhos)) = d.faixas.split_first() else { return };
        let tamanho = ed.read(cx).text().len();
        if principal.end > tamanho {
            self.snippet.borrow_mut().take();
            return;
        }
        ed.update(cx, |e, cx| {
            // o principal por último: a seleção que vale (a que rola para a vista) é a última posta
            let mut ordem: Vec<Range<usize>> = espelhos.iter().filter(|f| f.end <= tamanho).cloned().collect();
            ordem.push(principal.clone());
            e.set_selected_range(ordem[0].clone(), cx);
            for f in &ordem[1..] {
                e.add_selection(f.clone(), cx);
            }
        });
        if let Some(opcoes) = d.escolhas.filter(|o| o.len() > 1) {
            let texto = ed.read(cx).text().clone();
            let faixa = lsp_types::Range::new(texto.offset_to_position(principal.start), texto.offset_to_position(principal.end));
            let itens: Vec<CompletionItem> = opcoes
                .into_iter()
                .map(|o| CompletionItem {
                    label: o.clone(),
                    kind: Some(lsp_types::CompletionItemKind::ENUM_MEMBER),
                    text_edit: Some(CompletionTextEdit::Edit(TextEdit { range: faixa, new_text: o })),
                    ..Default::default()
                })
                .collect();
            let ini = principal.start;
            ed.update(cx, |e, cx| e.present_completion_items(ini, "", itens, cx));
        }
    }

    /// Depois de uma edição de fora (o import resolvido), que deixa um cursor só: os cursores dos espelhos do campo
    /// atual voltam, na mesma posição relativa do principal.
    fn refazer_espelhos(&self, ed: &Entity<EditorState>, cx: &mut App) {
        let Some(d) = self.snippet.borrow().as_ref().map(SnippetAtivo::destino) else { return };
        let sel = ed.read(cx).selected_range();
        let Some(principal) = d.faixas.iter().find(|f| f.start <= sel.start && sel.end <= f.end) else { return };
        let (a, b) = (sel.start - principal.start, sel.end - principal.start);
        let tamanho = ed.read(cx).text().len();
        let outros: Vec<Range<usize>> = d.faixas.iter().filter(|f| *f != principal).map(|f| (f.start + a).min(f.end)..(f.start + b).min(f.end)).filter(|f| f.end <= tamanho).collect();
        if outros.is_empty() {
            return;
        }
        ed.update(cx, |e, cx| {
            let mut ordem = outros;
            ordem.push(sel.clone());
            e.set_selected_range(ordem[0].clone(), cx);
            for f in &ordem[1..] {
                e.add_selection(f.clone(), cx);
            }
        });
    }

    /// O Tab (1) ou o Shift+Tab (-1) no modo snippet: o campo seguinte ou o anterior (antes do primeiro: fica).
    fn pular(&self, passo: isize, ed: &Entity<EditorState>, cx: &mut App) {
        let andou = self.snippet.borrow_mut().as_mut().is_some_and(|a| a.ir(passo).is_some());
        if andou {
            self.mostrar_campo(ed, cx);
        }
    }

    /// O comando de um item do autocompletar, se é um que o servidor executa (os do VS Code, como abrir a dica de
    /// parâmetros, ficam de fora). O que ele mudar volta pelo `workspace/applyEdit`.
    fn executar_comando(&self, c: Option<lsp_types::Command>, ed: &Entity<EditorState>, cx: &App) {
        let Some(c) = c.filter(|c| self.doc.capacidades().comandos.contains(&c.command)) else { return };
        self.enviar_ja(&ed.read(cx).text().clone());
        // a resposta não importa (soltar o recibo não cancela o pedido)
        drop(self.doc.executar(c));
    }
}

/// A palavra antes do cursor: (byte onde começa, texto).
fn palavra_antes(texto: &Rope, offset: usize) -> (usize, String) {
    let n: usize = texto.chars_at(offset).reversed().take_while(|c| c.is_alphanumeric() || *c == '_').map(char::len_utf8).sum();
    (offset - n, texto.slice(offset - n..offset).to_string())
}

impl CompletionProvider for Provedor {
    fn completions(&self, text: &Rope, offset: usize, _: CompletionContext, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<CompletionResponse>> {
        self.enviar_ja(text);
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
        let (texto, eu) = (text.clone(), self.eu.clone());
        cx.spawn(async move |cx| {
            let lista = rx.await.map_err(|_| anyhow::anyhow!("pedido largado"))?.map_err(anyhow::Error::msg)?;
            let t2 = texto.clone();
            let (itens, guardados) = cx.background_spawn(async move { preparar(filtrar(lista, &prefixo, ini, fim), &t2) }).await;
            if let Some(p) = eu.upgrade() {
                *p.lista.borrow_mut() = Some(Lista { antes: texto, itens: guardados });
            }
            Ok(CompletionResponse::Array(itens))
        })
    }

    fn is_completion_trigger(&self, _: usize, novo: &str, _: &mut App) -> bool {
        let mut cs = novo.chars();
        let (Some(c), None) = (cs.next(), cs.next()) else { return false };
        c.is_alphanumeric() || c == '_' || self.doc.capacidades().gatilhos.iter().any(|g| g.ends_with(c))
    }
}

/// Um item filtrado: como vai ao editor, como veio do servidor e, se for snippet, os campos.
type Filtrado = (CompletionItem, CompletionItem, Option<Snippet>);

/// Os itens que casam com o que foi digitado (as letras na ordem), os melhores primeiro. O editor insere o texto da
/// edição do item: quem não tem uma ganha, trocando a palavra digitada.
fn filtrar(lista: CompletionResponse, prefixo: &str, ini: Position, fim: Position) -> Vec<Filtrado> {
    let itens = match lista {
        CompletionResponse::Array(v) => v,
        CompletionResponse::List(l) => l.items,
    };
    let q = prefixo.to_lowercase();
    let mut v: Vec<(i64, CompletionItem)> = itens
        .into_iter()
        .filter_map(|it| {
            let alvo = it.filter_text.clone().unwrap_or_else(|| it.label.clone());
            let nota = nota_do_item(&alvo, prefixo, &q)?;
            Some((nota, it))
        })
        .collect();
    v.sort_by(|(na, a), (nb, b)| nb.cmp(na).then_with(|| a.sort_text.as_ref().unwrap_or(&a.label).cmp(b.sort_text.as_ref().unwrap_or(&b.label))));
    v.into_iter()
        .take(MAX_ITENS)
        .map(|(_, original)| {
            let mut it = original.clone();
            let snippet = ajeitar_item(&mut it, ini, fim);
            (it, original, snippet)
        })
        .collect()
}

/// Os itens para o editor e o que é preciso para reconhecer qual ele inseriu: a troca em bytes no texto e o texto.
/// Dois itens com a mesma troca (o mesmo nome importado de módulos diferentes) não dariam para distinguir: o segundo
/// começa um caractere antes (reinserindo esse caractere), o terceiro dois, e assim por diante; o resultado é igual.
fn preparar(v: Vec<Filtrado>, texto: &Rope) -> (Vec<CompletionItem>, Vec<Guardado>) {
    let mut vistos: HashMap<(usize, usize, String), usize> = HashMap::new();
    let mut itens = Vec::with_capacity(v.len());
    let mut guardados = Vec::with_capacity(v.len());
    for (mut it, original, mut snippet) in v {
        let Some(CompletionTextEdit::Edit(e)) = &mut it.text_edit else { continue };
        let (mut a, b) = (texto.position_to_offset(&e.range.start), texto.position_to_offset(&e.range.end));
        let n = vistos.entry((a, b, e.new_text.clone())).or_insert(0);
        let k = *n;
        *n += 1;
        let mut extra = 0;
        if k > 0 {
            let antes: Vec<char> = texto.chars_at(a).reversed().take(k).collect();
            if antes.len() == k {
                extra = antes.iter().map(|c| c.len_utf8()).sum::<usize>();
                a -= extra;
                e.new_text = format!("{}{}", texto.slice(a..a + extra), e.new_text);
                e.range.start = texto.offset_to_position(a);
            }
        }
        if let Some(s) = snippet.as_mut().filter(|_| extra > 0) {
            // os campos contam no texto inserido, que ganhou os caracteres de antes
            for p in &mut s.paradas {
                p.faixa = p.faixa.start + extra..p.faixa.end + extra;
            }
            s.texto = e.new_text.clone();
        }
        guardados.push(Guardado { inicio: a, fim: b, texto: e.new_text.clone(), original, snippet });
        itens.push(it);
    }
    (itens, guardados)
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

/// O item como o editor insere: sempre uma edição simples (trocando a palavra digitada, se o servidor não mandou uma) e,
/// se for snippet, o texto sem as marcas. Devolve os campos do snippet (bytes no texto inserido), se tiver.
fn ajeitar_item(it: &mut CompletionItem, ini: Position, fim: Position) -> Option<Snippet> {
    // o insertReplaceSupport não é anunciado, mas se vier: fica a troca
    if let Some(CompletionTextEdit::InsertAndReplace(e)) = &it.text_edit {
        it.text_edit = Some(CompletionTextEdit::Edit(TextEdit { range: e.replace, new_text: e.new_text.clone() }));
    }
    if it.text_edit.is_none() {
        let novo = it.insert_text.clone().unwrap_or_else(|| it.label.clone());
        it.text_edit = Some(CompletionTextEdit::Edit(TextEdit { range: lsp_types::Range::new(ini, fim), new_text: novo }));
    }
    if it.insert_text_format != Some(InsertTextFormat::SNIPPET) {
        return None;
    }
    it.insert_text_format = Some(InsertTextFormat::PLAIN_TEXT);
    it.insert_text = it.insert_text.take().map(|t| linguagens::snippet::texto(&t));
    let Some(CompletionTextEdit::Edit(e)) = &mut it.text_edit else { return None };
    let s = linguagens::snippet::expandir(&e.new_text);
    e.new_text = s.texto.clone();
    // sem campos, o cursor fica no fim, como num item comum
    (!s.paradas.is_empty()).then_some(s)
}

/// O editor pede o hover ao repousar o mouse (e com Ctrl+K Ctrl+I); quem mostra é a caixa do app (`cartao`): os
/// diagnósticos daquele ponto e, embaixo, o hover do servidor. Ao editor volta nada (a caixa dele não aparece).
impl HoverProvider for Provedor {
    fn hover(&self, text: &Rope, offset: usize, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<Option<Hover>>> {
        let Some(ed) = self.editor.upgrade() else { return Task::ready(Ok(None)) };
        if super::cartao::cobre(ed.entity_id(), offset, cx) {
            return Task::ready(Ok(None));
        }
        let pos = text.offset_to_position(offset);
        let antes = |a: Position, b: Position| (a.line, a.character) <= (b.line, b.character);
        let diags: Vec<Diagnostic> = cx
            .try_global::<Linguagens>()
            .and_then(|l| l.diags.get(&self.caminho))
            .map(|v| v.iter().filter(|d| antes(d.range.start, pos) && antes(pos, d.range.end) && d.range.start != d.range.end).cloned().collect())
            .unwrap_or_default();
        let pedido = self.doc.capacidades().hover.then(|| {
            self.enviar(text);
            self.doc.hover(pos)
        });
        super::cartao::abrir(self.ide.entity_id(), &ed, text, offset, &diags, pedido, &self.caminho, cx);
        Task::ready(Ok(None))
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
            // em todos os arquivos que ela toca (os abertos no editor, os outros no disco)
            match aplicar_edicao(e, &self.sala, window, cx) {
                Ok(r) => depois_de_aplicar(&self.ide, &r, cx),
                Err(e) => avisar(&self.ide, trf!("Não deu para aplicar “{acao}”: {e}", acao = action.title, e), true, cx),
            }
        }
        match action.command {
            Some(c) => {
                self.enviar(&state.read(cx).text().clone());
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

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn filtra_e_ordena_o_autocompletar() {
        let item = |l: &str| CompletionItem { label: l.into(), ..Default::default() };
        let lista = CompletionResponse::Array(vec![item("to_string"), item("push_str"), item("Stringify"), item("len"), item("as_str")]);
        let (ini, fim) = (Position::new(3, 4), Position::new(3, 6));
        let v = filtrar(lista, "st", ini, fim);
        let nomes: Vec<&str> = v.iter().map(|(i, _, _)| i.label.as_str()).collect();
        // começo igual primeiro; "len" não tem as letras
        assert_eq!(nomes[0], "Stringify");
        assert!(!nomes.contains(&"len"));
        assert!(nomes.contains(&"to_string") && nomes.contains(&"as_str"));
        // todo item ganha a edição que troca a palavra digitada
        assert!(v.iter().all(|(i, _, _)| matches!(&i.text_edit, Some(CompletionTextEdit::Edit(e)) if e.range == lsp_types::Range::new(ini, fim) && e.new_text == i.label)));
    }

    #[test]
    fn snippet_entra_sem_marcas_e_com_o_cursor_no_primeiro_campo() {
        let it = CompletionItem { label: "soma".into(), insert_text: Some("soma(${1:a}, ${2:b})$0".into()), insert_text_format: Some(InsertTextFormat::SNIPPET), ..Default::default() };
        let v = filtrar(CompletionResponse::Array(vec![it]), "so", Position::new(0, 0), Position::new(0, 2));
        let (it, original, snippet) = &v[0];
        let Some(CompletionTextEdit::Edit(e)) = &it.text_edit else { panic!() };
        assert_eq!(e.new_text, "soma(a, b)");
        let s = snippet.as_ref().unwrap();
        assert_eq!(&e.new_text[s.cursor()], "a");
        assert_eq!(s.paradas.iter().map(|p| &e.new_text[p.faixa.clone()]).collect::<Vec<_>>(), ["a", "b", ""]);
        assert_eq!(it.insert_text_format, Some(InsertTextFormat::PLAIN_TEXT));
        // o original fica como veio (vai assim ao completionItem/resolve)
        assert_eq!(original.insert_text_format, Some(InsertTextFormat::SNIPPET));
    }

    #[test]
    fn snippets_com_a_mesma_troca_mantem_os_campos() {
        let texto = Rope::from("x = so");
        let (ini, fim) = (Position::new(0, 4), Position::new(0, 6));
        let item = |m: &str| CompletionItem { label: "soma".into(), detail: Some(m.into()), insert_text: Some("soma(${1:a})".into()), insert_text_format: Some(InsertTextFormat::SNIPPET), ..Default::default() };
        let (_, g) = preparar(filtrar(CompletionResponse::Array(vec![item("a"), item("b")]), "so", ini, fim), &texto);
        // o segundo começa um caractere antes: os campos andam junto
        assert_eq!(g[1].texto, " soma(a)");
        let s = g[1].snippet.as_ref().unwrap();
        assert_eq!(&g[1].texto[s.cursor()], "a");
        assert_eq!(&g[0].texto[g[0].snippet.as_ref().unwrap().cursor()], "a");
    }

    #[test]
    fn itens_com_a_mesma_troca_ficam_distinguiveis() {
        // dois "useState" de módulos diferentes: o segundo começa um caractere antes, com o mesmo resultado
        let texto = Rope::from("x = useS");
        let (ini, fim) = (Position::new(0, 4), Position::new(0, 8));
        let item = |m: &str| CompletionItem { label: "useState".into(), detail: Some(m.into()), ..Default::default() };
        let (itens, g) = preparar(filtrar(CompletionResponse::Array(vec![item("react"), item("preact")]), "useS", ini, fim), &texto);
        assert_eq!((g[0].inicio, g[0].fim, g[0].texto.as_str()), (4, 8, "useState"));
        assert_eq!((g[1].inicio, g[1].fim, g[1].texto.as_str()), (3, 8, " useState"));
        let Some(CompletionTextEdit::Edit(e)) = &itens[1].text_edit else { panic!() };
        assert_eq!(e.range.start, Position::new(0, 3));
        assert_eq!(g[1].original.detail.as_deref(), Some("preact"));
    }

    #[test]
    fn palavra_antes_do_cursor() {
        let r = Rope::from("let ação = x.pri");
        assert_eq!(palavra_antes(&r, r.len()), (r.len() - 3, "pri".into()));
        let r = Rope::from("x.");
        assert_eq!(palavra_antes(&r, 2), (2, String::new()));
        let r = Rope::from("a + valor_x;");
        assert_eq!(palavra_em(&r, 6), "valor_x");
        assert_eq!(palavra_em(&r, 11), "valor_x");
    }
}
