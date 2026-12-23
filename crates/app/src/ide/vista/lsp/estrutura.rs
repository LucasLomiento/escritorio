//! O que vem do servidor de linguagem além do autocompletar e do hover: formatar o documento (Shift+Alt+F, e ao
//! salvar, se ligado), os símbolos do arquivo (a estrutura: o Ctrl+Shift+O, a trilha em cima do editor e as linhas
//! presas no alto ao rolar) e a ajuda da assinatura (os parâmetros da função enquanto se digita a chamada, como no VS
//! Code).
//!
//! Os símbolos são pedidos ao abrir o arquivo, quando o servidor fica pronto e depois de uma pausa na digitação; a IDE
//! lê o último resultado guardado (sem esperar). A assinatura abre ao digitar um caractere de gatilho do servidor (`(`,
//! `,`) ou com Ctrl+Shift+Espaço, acompanha a digitação e fecha com Esc, quando o servidor diz que o cursor saiu da
//! chamada, quando o cursor muda de linha ou quando o editor perde o foco.

use super::*;
use gpui::{anchored, deferred, point, Anchor, StatefulInteractiveElement};
use linguagens::lsp_types::{DocumentSymbol, FormattingOptions, ParameterLabel, SignatureHelp, SymbolKind};

/// Os símbolos são pedidos de novo depois desta pausa na digitação.
const PAUSA_SIMBOLOS: Duration = Duration::from_millis(500);
/// Tentativas seguidas quando o servidor recusa (ainda indexando).
const TENTATIVAS_SIMBOLOS: u32 = 8;

gpui::actions!(escritorio_lsp_estrutura, [MostrarAssinatura]);

/// Os símbolos de um editor.
#[derive(Default)]
pub(super) struct EstadoSimbolos {
    tarefa: Option<Task<()>>,
    pub lista: Option<Rc<Vec<DocumentSymbol>>>,
    falhas: u32,
}

/// O recuo do texto (para as opções de formatar): tabulação se as linhas recuadas começam assim; senão espaços, com o
/// menor degrau entre 2, 4 e 8 que divide os recuos (4 sem pistas, o padrão do VS Code).
pub(crate) fn recuo_de(texto: &str) -> (u32, bool) {
    let (mut tabs, mut espacos) = (0usize, 0usize);
    let mut degraus = [0usize; 9];
    for l in texto.lines() {
        if l.trim().is_empty() {
            continue;
        }
        if l.starts_with('\t') {
            tabs += 1;
        } else if l.starts_with(' ') {
            espacos += 1;
            let n = l.len() - l.trim_start_matches(' ').len();
            for d in [2, 4, 8] {
                if n % d == 0 {
                    degraus[d] += 1;
                }
            }
        }
    }
    if tabs > espacos {
        return (4, false);
    }
    if espacos == 0 {
        return (4, true);
    }
    // o maior degrau que todas (quase todas: 90%) as linhas recuadas respeitam
    let tam = [8, 4, 2].into_iter().find(|d| degraus[*d] * 10 >= espacos * 9).unwrap_or(4);
    (tam as u32, true)
}

fn provedor(ed: &Entity<EditorState>, cx: &App) -> Option<Rc<Provedor>> {
    cx.try_global::<Linguagens>()?.por_editor.get(&ed.entity_id())?.provedor.upgrade()
}

/// O servidor deste editor formata documentos.
pub(in crate::ide::vista) fn formata(ed: &Entity<EditorState>, cx: &App) -> bool {
    provedor(ed, cx).is_some_and(|p| p.doc.capacidades().formatar)
}

/// O que deu ao formatar: `Ok(true)` mudou o texto; `Ok(false)` já estava formatado; `Err` com o motivo.
pub(in crate::ide::vista) type Formatado = Result<bool, String>;

/// Pede ao servidor a formatação do documento inteiro e aplica no editor (um Ctrl+Z desfaz); `depois` recebe o que
/// deu. Devolve `false` (e não chama `depois`) se o servidor não formata.
pub(in crate::ide::vista) fn formatar(ed: &Entity<EditorState>, window: &mut Window, cx: &mut App, depois: impl FnOnce(Formatado, &mut Window, &mut App) + 'static) -> bool {
    let Some(p) = provedor(ed, cx) else { return false };
    if !p.doc.capacidades().formatar {
        return false;
    }
    let texto = ed.read(cx).text().clone();
    p.enviar(&texto);
    let (tab_size, insert_spaces) = recuo_de(&texto.to_string());
    let rx = p.doc.formatar(FormattingOptions { tab_size, insert_spaces, ..Default::default() });
    let janela = window.window_handle();
    let fraco = ed.downgrade();
    cx.spawn(async move |cx| {
        let r = rx.await;
        cx.update(|cx| {
            let _ = janela.update(cx, move |_, window, cx| {
                let Some(ed) = fraco.upgrade() else { return };
                let r = match r {
                    // o texto mudou enquanto o servidor formatava: as faixas não valem mais
                    Ok(Ok(_)) if ed.read(cx).text() != &texto => Err(tr!("O texto mudou enquanto formatava.").to_string()),
                    Ok(Ok(edicoes)) if edicoes.is_empty() => Ok(false),
                    Ok(Ok(edicoes)) => aplicar_no_editor(&ed, &edicoes, window, cx).map(|_| ed.read(cx).text() != &texto),
                    Ok(Err(e)) => Err(e),
                    Err(_) => Err(tr!("O servidor de linguagem não respondeu.").to_string()),
                };
                depois(r, window, cx);
            });
        });
    })
    .detach();
    true
}

// ---------------------------------------------------------------- os símbolos

/// O servidor deste editor dá os símbolos do arquivo.
pub(in crate::ide::vista) fn da_simbolos(ed: &Entity<EditorState>, cx: &App) -> bool {
    provedor(ed, cx).is_some_and(|p| p.doc.capacidades().simbolos)
}

/// Os últimos símbolos do arquivo do editor (em árvore, com as faixas em caracteres), sem esperar.
pub(in crate::ide::vista) fn simbolos(ed: &Entity<EditorState>, cx: &App) -> Option<Rc<Vec<DocumentSymbol>>> {
    provedor(ed, cx)?.simbolos.borrow().lista.clone()
}

/// Pede os símbolos agora (o Ctrl+Shift+O, antes de mostrar a lista).
pub(in crate::ide::vista) fn pedir_simbolos(ed: &Entity<EditorState>, cx: &mut App) {
    if let Some(p) = provedor(ed, cx) {
        p.pedir_simbolos(Duration::ZERO, true, cx);
    }
}

impl Provedor {
    /// Pede os símbolos depois de `atraso` (o pedido anterior é largado). Sem suporte no servidor, nada.
    pub(super) fn pedir_simbolos(&self, atraso: Duration, novo: bool, cx: &mut App) {
        if !self.doc.capacidades().simbolos {
            // o servidor ainda não iniciou: as capacidades chegam no `initialize` (pede de novo quando ficar pronto)
            return;
        }
        let (eu, ed) = (self.eu.clone(), self.editor.clone());
        let tarefa = cx.spawn(async move |cx| {
            if !atraso.is_zero() {
                cx.background_executor().timer(atraso).await;
            }
            let pedido = cx.update(|cx| {
                let (p, ed) = (eu.upgrade()?, ed.upgrade()?);
                let texto = ed.read(cx).text().clone();
                p.enviar(&texto);
                Some((p.doc.simbolos(), texto))
            });
            let Some((rx, texto)) = pedido else { return };
            let r = rx.await;
            cx.update(|cx| {
                let (Some(p), Some(ed)) = (eu.upgrade(), ed.upgrade()) else { return };
                match r {
                    Ok(Ok(lista)) => {
                        // o texto mudou: o pedido da mudança já vem
                        if ed.read(cx).text() != &texto {
                            return;
                        }
                        {
                            let mut e = p.simbolos.borrow_mut();
                            e.lista = Some(Rc::new(lista));
                            e.falhas = 0;
                        }
                        if let Some(ide) = p.ide.upgrade() {
                            ide.update(cx, |_, cx| cx.notify());
                        }
                    }
                    Ok(Err(_)) | Err(_) => {
                        let n = {
                            let mut e = p.simbolos.borrow_mut();
                            e.falhas += 1;
                            e.falhas
                        };
                        if n <= TENTATIVAS_SIMBOLOS {
                            p.pedir_simbolos(Duration::from_millis(700 * n as u64), false, cx);
                        }
                    }
                }
            });
        });
        let mut e = self.simbolos.borrow_mut();
        if novo {
            e.falhas = 0;
        }
        e.tarefa = Some(tarefa);
    }

    /// O texto mudou: os símbolos (e a assinatura aberta) acompanham.
    pub(super) fn mudou_estrutura(&self, cx: &mut App) {
        self.pedir_simbolos(PAUSA_SIMBOLOS, true, cx);
    }
}

/// O ícone e a cor de um tipo de símbolo (como os ícones do VS Code: função roxa, classe laranja, variável azul).
pub(crate) fn icone_do_simbolo(k: SymbolKind) -> (&'static str, u32) {
    match k {
        SymbolKind::FUNCTION | SymbolKind::METHOD | SymbolKind::CONSTRUCTOR | SymbolKind::OPERATOR => ("icons/square-function.svg", 0xb180d7),
        SymbolKind::CLASS | SymbolKind::STRUCT | SymbolKind::OBJECT => ("icons/box.svg", 0xee9d28),
        SymbolKind::INTERFACE => ("icons/component.svg", 0x75beff),
        SymbolKind::ENUM | SymbolKind::ENUM_MEMBER => ("icons/list.svg", 0xee9d28),
        SymbolKind::VARIABLE | SymbolKind::FIELD | SymbolKind::PROPERTY | SymbolKind::KEY | SymbolKind::EVENT => ("icons/variable.svg", 0x75beff),
        SymbolKind::CONSTANT | SymbolKind::NUMBER | SymbolKind::BOOLEAN | SymbolKind::STRING | SymbolKind::NULL => ("icons/hash.svg", 0x75beff),
        SymbolKind::MODULE | SymbolKind::NAMESPACE | SymbolKind::PACKAGE | SymbolKind::FILE => ("icons/braces.svg", 0xcccccc),
        SymbolKind::TYPE_PARAMETER => ("icons/type.svg", 0x75beff),
        _ => ("icons/code.svg", 0xcccccc),
    }
}

// ---------------------------------------------------------------- a ajuda da assinatura

/// A ajuda da assinatura aberta (uma só no app: a do editor com o foco).
#[derive(Default)]
struct Assinaturas {
    atual: Option<Assinatura>,
    tarefa: Option<Task<()>>,
}

impl Global for Assinaturas {}

struct Assinatura {
    ide: EntityId,
    editor: WeakEntity<EditorState>,
    ajuda: SignatureHelp,
    /// A linha do cursor quando abriu: mudar de linha fecha.
    linha: u32,
}

/// Liga a ajuda da assinatura no editor: o caractere de gatilho abre; com ela aberta, cada mudança pergunta de novo.
pub(super) fn ligar_assinatura(ed: &Entity<EditorState>, prov: &Rc<Provedor>, cx: &mut App) {
    let fraco = Rc::downgrade(prov);
    App::subscribe(cx, ed, move |ed, ev: &InputEvent, cx| match ev {
        InputEvent::Change => {
            let Some(p) = fraco.upgrade() else { return };
            p.mudou_estrutura(cx);
            let caps = p.doc.capacidades();
            if !caps.assinatura {
                return;
            }
            let (texto, cursor) = {
                let e = ed.read(cx);
                (e.text().clone(), e.cursor())
            };
            let antes: Option<char> = texto.chars_at(cursor).reversed().next();
            let gatilho = antes.map(|c| c.to_string()).filter(|c| caps.gatilhos_assinatura.contains(c));
            let aberta = aberta_em(&ed, cx);
            if gatilho.is_some() || aberta {
                pedir_assinatura(&p, &ed, gatilho, cx);
            }
        }
        InputEvent::Blur => fechar_assinatura_de(ed.entity_id(), cx),
        _ => {}
    })
    .detach();
    // o cursor mudou de linha: fecha
    App::observe(cx, ed, move |ed, cx| {
        let Some(a) = cx.try_global::<Assinaturas>().and_then(|a| a.atual.as_ref()) else { return };
        if a.editor.entity_id() == ed.entity_id() && ed.read(cx).cursor_position().line != a.linha {
            fechar_assinatura(cx);
        }
    })
    .detach();
}

fn aberta_em(ed: &Entity<EditorState>, cx: &App) -> bool {
    cx.try_global::<Assinaturas>().and_then(|a| a.atual.as_ref()).is_some_and(|a| a.editor.entity_id() == ed.entity_id())
}

fn pedir_assinatura(p: &Rc<Provedor>, ed: &Entity<EditorState>, gatilho: Option<String>, cx: &mut App) {
    let (texto, cursor, linha) = {
        let e = ed.read(cx);
        (e.text().clone(), e.cursor(), e.cursor_position().line)
    };
    p.enviar_ja(&texto);
    let rx = p.doc.assinatura(texto.offset_to_position(cursor), gatilho);
    let (ide, fraco) = (p.ide.entity_id(), ed.downgrade());
    let tarefa = cx.spawn(async move |cx| {
        let r = rx.await;
        cx.update(|cx| {
            let ajuda = r.ok().and_then(Result::ok).flatten().filter(|a| !a.signatures.is_empty());
            let a = cx.global_mut::<Assinaturas>();
            a.atual = ajuda.map(|ajuda| Assinatura { ide, editor: fraco, ajuda, linha });
            cx.refresh_windows();
        });
    });
    if !cx.has_global::<Assinaturas>() {
        cx.set_global(Assinaturas::default());
    }
    cx.global_mut::<Assinaturas>().tarefa = Some(tarefa);
}

/// Ctrl+Shift+Espaço: abre a ajuda da assinatura no editor com o foco (fora de uma chamada, nada aparece).
pub(super) fn mostrar_assinatura(cx: &mut App) {
    let Some(janela) = cx.active_window() else { return };
    cx.defer(move |cx| {
        let _ = janela.update(cx, |_, window, cx| {
            let Some(l) = cx.try_global::<Linguagens>() else { return };
            let achado = l.por_editor.values().filter_map(|d| Some((d.editor.upgrade()?, d.provedor.upgrade()?))).find(|(e, _)| e.read(cx).focus_handle(cx).is_focused(window));
            if let Some((ed, p)) = achado {
                pedir_assinatura(&p, &ed, None, cx);
            }
        });
    });
}

/// Fecha a ajuda da assinatura (Esc, a tecla seguiu para o editor).
pub(super) fn fechar_assinatura(cx: &mut App) {
    if let Some(a) = cx.try_global::<Assinaturas>().is_some().then(|| cx.global_mut::<Assinaturas>()) {
        a.tarefa = None;
        if a.atual.take().is_some() {
            cx.refresh_windows();
        }
    }
}

fn fechar_assinatura_de(editor: EntityId, cx: &mut App) {
    if cx.try_global::<Assinaturas>().and_then(|a| a.atual.as_ref()).is_some_and(|a| a.editor.entity_id() == editor) {
        fechar_assinatura(cx);
    }
}

/// Está aberta (o Esc fecha antes de seguir).
pub(super) fn assinatura_aberta(cx: &App) -> bool {
    cx.try_global::<Assinaturas>().is_some_and(|a| a.atual.is_some())
}

/// O rótulo da assinatura ativa e a faixa (em bytes) do parâmetro ativo dentro dele.
pub(crate) fn rotulo_e_parametro(a: &SignatureHelp) -> Option<(String, Option<Range<usize>>, Option<String>)> {
    let i = a.active_signature.unwrap_or(0) as usize;
    let s = a.signatures.get(i).or(a.signatures.first())?;
    let ativo = s.active_parameter.or(a.active_parameter).unwrap_or(0) as usize;
    let rotulo = s.label.clone();
    let p = s.parameters.as_ref().and_then(|ps| ps.get(ativo));
    let faixa = p.and_then(|p| match &p.label {
        ParameterLabel::Simple(nome) => rotulo.find(nome.as_str()).map(|i| i..i + nome.len()),
        ParameterLabel::LabelOffsets([i, f]) => {
            // em caracteres (o servidor converteu): para bytes
            let b = |c: u32| rotulo.char_indices().nth(c as usize).map(|(b, _)| b).unwrap_or(rotulo.len());
            let (i, f) = (b(*i), b(*f));
            (i <= f).then_some(i..f)
        }
    });
    let doc = |d: &lsp_types::Documentation| match d {
        lsp_types::Documentation::String(s) => s.clone(),
        lsp_types::Documentation::MarkupContent(m) => m.value.clone(),
    };
    // a documentação do parâmetro ativo, senão a da função
    let documentacao = p.and_then(|p| p.documentation.as_ref()).or(s.documentation.as_ref()).map(doc).filter(|d| !d.trim().is_empty());
    Some((rotulo, faixa, documentacao))
}

/// A caixa da assinatura em cima do cursor, se for desta IDE.
pub(in crate::ide::vista) fn assinatura_el(t: &crate::tema::Tema, cx: &mut Context<Ide>) -> Option<AnyElement> {
    let a = cx.try_global::<Assinaturas>()?.atual.as_ref().filter(|a| a.ide == cx.entity_id())?;
    let ed = a.editor.upgrade()?;
    let (rotulo, faixa, documentacao) = rotulo_e_parametro(&a.ajuda)?;
    let n = a.ajuda.signatures.len();
    let indice = a.ajuda.active_signature.unwrap_or(0) as usize;
    let cursor = ed.read(cx).cursor();
    let b = ed.read(cx).range_to_bounds(&(cursor..cursor))?;
    let k = &t.caixa;
    let mut destaques = Vec::new();
    if let Some(f) = faixa.filter(|f| f.end <= rotulo.len() && f.start < f.end) {
        destaques.push((f, gpui::HighlightStyle { color: Some(t.destaque), font_weight: Some(gpui::FontWeight::BOLD), ..Default::default() }));
    }
    let texto = gpui::StyledText::new(rotulo.clone()).with_highlights(destaques);
    let caixa = div()
        .id("lsp-assinatura")
        .debug_selector(|| "lsp-assinatura".into())
        .max_w(px(560.))
        .max_h(px(220.))
        .overflow_y_scroll()
        .bg(k.fundo)
        .border_1()
        .border_color(k.borda)
        .rounded(px(3.))
        .shadow_md()
        .px(px(8.))
        .py(px(5.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(px(13.))
        .text_color(k.texto)
        .child(
            div()
                .flex()
                .gap(px(8.))
                .when(n > 1, |d| d.child(div().flex_none().text_color(k.fraco).font_family(SharedString::from(t.fontes.ui.clone())).child(format!("{}/{}", indice + 1, n))))
                .child(div().font_family(SharedString::from(t.fontes.editor.clone())).child(texto)),
        )
        .children(documentacao.map(|d| div().font_family(SharedString::from(t.fontes.ui.clone())).text_color(k.fraco).child(d)))
        // um clique na caixa não tira o foco do editor
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
    Some(deferred(anchored().position(point(b.left(), b.top() - px(2.))).anchor(Anchor::BottomLeft).snap_to_window_with_margin(px(6.)).child(caixa)).with_priority(1).into_any_element())
}

#[cfg(test)]
mod testes {
    use super::*;
    use lsp_types::{ParameterInformation, SignatureInformation};

    #[test]
    fn recuo_pelo_texto() {
        assert_eq!(recuo_de("fn a() {\n\tx();\n\t\ty();\n}\n"), (4, false));
        assert_eq!(recuo_de("a:\n  b:\n    c: 1\n"), (2, true));
        assert_eq!(recuo_de("def a():\n    x = 1\n        y\n"), (4, true));
        assert_eq!(recuo_de("sem recuo\n"), (4, true));
    }

    #[test]
    fn parametro_ativo_pelo_nome_e_pela_posicao() {
        let s = |label: ParameterLabel| SignatureInformation {
            label: "f(a: i32, b: i32)".into(),
            documentation: None,
            parameters: Some(vec![ParameterInformation { label: ParameterLabel::Simple("a: i32".into()), documentation: None }, ParameterInformation { label, documentation: None }]),
            active_parameter: None,
        };
        let a = SignatureHelp { signatures: vec![s(ParameterLabel::Simple("b: i32".into()))], active_signature: Some(0), active_parameter: Some(1) };
        let (r, f, _) = rotulo_e_parametro(&a).unwrap();
        assert_eq!(&r[f.unwrap()], "b: i32");
        let a = SignatureHelp { signatures: vec![s(ParameterLabel::LabelOffsets([10, 16]))], active_signature: None, active_parameter: Some(1) };
        let (r, f, _) = rotulo_e_parametro(&a).unwrap();
        assert_eq!(&r[f.unwrap()], "b: i32");
    }
}
