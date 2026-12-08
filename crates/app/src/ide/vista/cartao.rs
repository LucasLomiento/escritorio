//! A caixa que aparece ao repousar o mouse no código (ou com Ctrl+K Ctrl+I): os diagnósticos daquele ponto (o ícone da
//! severidade na cor dela, a mensagem e, em cinza, a fonte com o código: `pyright(reportCallIssue)`) e, depois de um
//! separador, o hover do servidor de linguagem, como o VS Code mostra.
//!
//! É desenhada pelo app, no lugar da caixa do erro do gpui-kit (que pintava o fundo com o vermelho translúcido do
//! diagnóstico, ficava por cima do hover e não dizia a fonte nem o código): opaca, com as cores do tema
//! (`editorHoverWidget.*` no VS Code), a largura do texto até um máximo, embaixo da linha (ou em cima, se não couber),
//! sem cobrir a própria linha. Fecha quando o mouse sai da linha e da caixa, num clique fora, numa tecla, ao rolar ou
//! ao editar.

use super::Ide;
use crate::tema::{CoresCaixa, Tema};
use gpui::{
    deferred, div, point, px, size, AnyElement, App, AvailableSpace, Bounds, Context, DispatchPhase, Element, ElementId, EntityId, Font,
    GlobalElementId, HighlightStyle, InspectorElementId, InteractiveElement, IntoElement, KeyDownEvent, LayoutId, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, ScrollEvent, SharedString, StatefulInteractiveElement, Styled, StyledText, Task, TextRun, WeakEntity, Window,
};
use gpui::{prelude::FluentBuilder, Global};
use gpui_kit::component::input::{EditorState, Rope, RopeExt};
use gpui_kit::component::text::{TextView, TextViewStyle};
use linguagens::lsp_types::{Diagnostic, DiagnosticSeverity, Hover, HoverContents, MarkedString, NumberOrString};
use std::ops::Range;

/// A largura máxima da caixa (a do hover do VS Code).
const LARGURA_MAX: f32 = 500.;
/// A altura máxima (passou, rola).
const ALTURA_MAX: f32 = 360.;
/// O respiro em volta do texto.
const RESPIRO_X: f32 = 10.;
const RESPIRO_Y: f32 = 7.;
/// O ícone da severidade e o espaço depois dele.
const ICONE: f32 = 14.;
const VAO_ICONE: f32 = 7.;
/// A distância da caixa à linha e às bordas da janela.
const AFASTAMENTO: f32 = 2.;
const MARGEM: f32 = 6.;
/// O tamanho do texto da caixa.
const TAMANHO: f32 = 13.;

/// Um diagnóstico como a caixa mostra.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Diag {
    pub severidade: DiagnosticSeverity,
    pub mensagem: String,
    /// `fonte(código)`, como o VS Code: `pyright(reportCallIssue)`.
    pub fonte: Option<String>,
    /// Onde começa (a partir de 1), para o "Corrigir com o Claude".
    pub linha: u32,
    pub coluna: u32,
}

impl Diag {
    pub fn do_lsp(d: &Diagnostic) -> Diag {
        let codigo = d.code.as_ref().map(|c| match c {
            NumberOrString::Number(n) => n.to_string(),
            NumberOrString::String(s) => s.clone(),
        });
        let fonte = match (d.source.as_deref().filter(|s| !s.is_empty()), codigo.filter(|c| !c.is_empty())) {
            (Some(s), Some(c)) => Some(format!("{s}({c})")),
            (Some(s), None) => Some(s.to_string()),
            (None, Some(c)) => Some(format!("({c})")),
            (None, None) => None,
        };
        Diag { severidade: d.severity.unwrap_or(DiagnosticSeverity::ERROR), mensagem: d.message.trim_end().to_string(), fonte, linha: d.range.start.line + 1, coluna: d.range.start.character + 1 }
    }

    /// O texto da linha (a mensagem e, depois de dois espaços, a fonte) e onde começa a fonte.
    fn texto(&self) -> (String, Option<usize>) {
        match &self.fonte {
            Some(f) => {
                let ini = self.mensagem.len() + 2;
                (format!("{}  {f}", self.mensagem), Some(ini))
            }
            None => (self.mensagem.clone(), None),
        }
    }
}

/// Da mais grave para a menos (a ordem da caixa).
fn ordem(s: DiagnosticSeverity) -> u8 {
    match s {
        DiagnosticSeverity::ERROR => 0,
        DiagnosticSeverity::WARNING => 1,
        DiagnosticSeverity::INFORMATION => 2,
        _ => 3,
    }
}

/// O conteúdo do hover em markdown (as partes separadas por uma linha em branco).
pub(super) fn markdown_do_hover(h: &Hover) -> String {
    let marcado = |m: &MarkedString| match m {
        MarkedString::String(s) => s.clone(),
        MarkedString::LanguageString(ls) => format!("```{}\n{}\n```", ls.language, ls.value),
    };
    match &h.contents {
        HoverContents::Scalar(m) => marcado(m),
        HoverContents::Array(v) => v.iter().map(marcado).collect::<Vec<_>>().join("\n\n"),
        HoverContents::Markup(m) => m.value.clone(),
    }
    .trim()
    .to_string()
}

struct Cartao {
    ide: EntityId,
    editor: WeakEntity<EditorState>,
    /// O trecho que abriu a caixa, numa linha só (bytes): a caixa fica junto dele e o mouse pode andar por ele.
    gatilho: Range<usize>,
    /// O trecho inteiro (bytes): repousar o mouse dentro dele não pede de novo.
    faixa: Range<usize>,
    diags: Vec<Diag>,
    hover: Option<SharedString>,
    /// O arquivo do editor (absoluto), para o "Corrigir com o Claude".
    arquivo: std::path::PathBuf,
}

#[derive(Default)]
struct Cartoes {
    atual: Option<Cartao>,
    /// O hover pedido ao servidor (trocar ou fechar a caixa cancela).
    pedido: Option<Task<()>>,
}

impl Global for Cartoes {}

/// A caixa aberta é deste editor e cobre este ponto (repousar de novo nele não muda nada).
pub(super) fn cobre(editor: EntityId, offset: usize, cx: &App) -> bool {
    cx.try_global::<Cartoes>().and_then(|c| c.atual.as_ref()).is_some_and(|c| c.editor.entity_id() == editor && c.faixa.start <= offset && offset <= c.faixa.end)
}

/// Fecha a caixa (de um editor só, ou de qualquer um).
pub(super) fn fechar(editor: Option<EntityId>, cx: &mut App) {
    let Some(c) = cx.try_global::<Cartoes>() else { return };
    let deste = c.atual.as_ref().is_some_and(|a| editor.is_none_or(|e| a.editor.entity_id() == e));
    if !deste && (editor.is_some() || c.pedido.is_none()) {
        return;
    }
    let c = cx.global_mut::<Cartoes>();
    let tinha = c.atual.take().is_some();
    c.pedido = None;
    if tinha {
        cx.refresh_windows();
    }
}

/// O trecho `faixa` só na linha de `offset`.
fn na_linha(texto: &Rope, faixa: &Range<usize>, offset: usize) -> Range<usize> {
    let linha = texto.offset_to_position(offset).line as usize;
    let (ini, fim) = (texto.line_start_offset(linha), texto.line_end_offset(linha));
    let s = faixa.start.clamp(ini, fim);
    let e = faixa.end.clamp(s, fim);
    if s == e {
        // um trecho vazio (o fim da linha): o caractere de antes, para a caixa ter onde se apoiar
        return s.saturating_sub(1).max(ini)..e;
    }
    s..e
}

/// Abre a caixa no ponto `offset` do editor: os diagnósticos dali (com as faixas em caracteres, como o app guarda) já,
/// e o hover quando o servidor responder (`pedido`). Sem diagnóstico e sem hover, não abre. `texto` é o do editor (que
/// pode estar no meio de uma atualização: não dá para lê-lo aqui).
#[allow(clippy::too_many_arguments)]
pub(super) fn abrir(
    ide: EntityId,
    editor: &gpui::Entity<EditorState>,
    texto: &Rope,
    offset: usize,
    diags: &[Diagnostic],
    pedido: Option<linguagens::Recebe<Option<Hover>>>,
    arquivo: &std::path::Path,
    cx: &mut App,
) {
    let arquivo = arquivo.to_path_buf();
    if !cx.has_global::<Cartoes>() {
        cx.set_global(Cartoes::default());
    }
    let texto = texto.clone();
    let mut ds: Vec<&Diagnostic> = diags.iter().collect();
    ds.sort_by_key(|d| (ordem(d.severity.unwrap_or(DiagnosticSeverity::ERROR)), d.range.start.line, d.range.start.character));
    let faixa_diags = ds.iter().fold(None::<Range<usize>>, |f, d| {
        let r = texto.position_to_offset(&d.range.start)..texto.position_to_offset(&d.range.end);
        Some(match f {
            Some(f) => f.start.min(r.start)..f.end.max(r.end),
            None => r,
        })
    });
    let diags: Vec<Diag> = ds.iter().map(|d| Diag::do_lsp(d)).collect();
    let fraco = editor.downgrade();
    let c = cx.global_mut::<Cartoes>();
    c.pedido = None;
    c.atual = faixa_diags.as_ref().map(|f| Cartao { ide, editor: fraco.clone(), gatilho: na_linha(&texto, f, offset), faixa: f.clone(), diags: diags.clone(), hover: None, arquivo: arquivo.clone() });
    if c.atual.is_some() {
        cx.refresh_windows();
    }
    let Some(rx) = pedido else { return };
    let tarefa = cx.spawn(async move |cx| {
        let Some(h) = rx.await.ok().and_then(Result::ok).flatten() else { return };
        let md = markdown_do_hover(&h);
        if md.is_empty() {
            return;
        }
        cx.update(|cx| {
            let Some(ed) = fraco.upgrade() else { return };
            let texto = ed.read(cx).text().clone();
            let c = cx.global_mut::<Cartoes>();
            match c.atual.as_mut() {
                Some(a) => a.hover = Some(md.into()),
                // sem diagnóstico: a caixa só do hover, no trecho que o servidor disse (ou na palavra)
                None if faixa_diags.is_none() => {
                    let faixa = h
                        .range
                        .map(|r| texto.position_to_offset(&r.start)..texto.position_to_offset(&r.end))
                        .filter(|r| r.start < r.end)
                        .or_else(|| texto.word_range(offset))
                        .unwrap_or(offset..(offset + 1).min(texto.len()));
                    c.atual = Some(Cartao { ide, editor: fraco.clone(), gatilho: na_linha(&texto, &faixa, offset), faixa, diags: Vec::new(), hover: Some(md.into()), arquivo: arquivo.clone() });
                }
                // a caixa do diagnóstico já fechou: o hover que chegou depois não abre outra
                None => return,
            }
            cx.refresh_windows();
        });
    });
    cx.global_mut::<Cartoes>().pedido = Some(tarefa);
}

/// A largura de uma linha de texto nesta fonte.
fn largura(window: &Window, texto: &str, fonte: &Font, tamanho: Pixels) -> Pixels {
    if texto.is_empty() {
        return px(0.);
    }
    let run = TextRun { len: texto.len(), font: fonte.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(SharedString::from(texto.to_string()), tamanho, &[run], None).width
}

fn icone_da_severidade(s: DiagnosticSeverity, c: &CoresCaixa) -> (&'static str, gpui::Hsla) {
    match s {
        DiagnosticSeverity::ERROR => ("icons/circle-x.svg", c.erro),
        DiagnosticSeverity::WARNING => ("icons/triangle-alert.svg", c.aviso),
        DiagnosticSeverity::INFORMATION => ("icons/info.svg", c.info),
        _ => ("icons/lightbulb.svg", c.dica),
    }
}

/// A caixa aberta, se for desta IDE e o trecho dela estiver na tela.
pub(super) fn el(t: &Tema, window: &mut Window, cx: &mut Context<Ide>) -> Option<AnyElement> {
    let c = cx.try_global::<Cartoes>()?.atual.as_ref().filter(|c| c.ide == cx.entity_id())?;
    let editor = c.editor.upgrade()?;
    let gatilho = editor.read(cx).range_to_bounds(&c.gatilho)?;
    let (diags, hover, arquivo) = (c.diags.clone(), c.hover.clone(), c.arquivo.clone());
    if diags.is_empty() && hover.is_none() {
        return None;
    }
    let k = &t.caixa;
    let tamanho = px(TAMANHO);
    let ui = Font { family: SharedString::from(t.fontes.ui.clone()), ..gpui::font("") };
    let mono = Font { family: SharedString::from(t.fontes.editor.clone()), ..gpui::font("") };
    // a largura: a do texto mais longo (a caixa encolhe com mensagem curta), até o máximo
    let viewport = window.viewport_size();
    let maxima = px(LARGURA_MAX).min(viewport.width - px(MARGEM * 2.)).max(px(120.));
    let mut natural = px(0.);
    for d in &diags {
        let (texto, _) = d.texto();
        for l in texto.lines() {
            natural = natural.max(largura(window, l, &ui, tamanho) + px(ICONE + VAO_ICONE));
        }
    }
    if let Some(h) = &hover {
        for l in h.lines().filter(|l| !l.trim_start().starts_with("```") && !l.trim().chars().all(|c| c == '-' || c == '*' || c == '_')) {
            natural = natural.max(largura(window, l, &mono, tamanho));
        }
    }
    let w = (natural + px(RESPIRO_X * 2. + 4.)).min(maxima).max(px(120.));
    let cabe = (viewport.height - gatilho.bottom()).max(gatilho.top()) - px(MARGEM + AFASTAMENTO);
    let altura_max = px(ALTURA_MAX).min(cabe).max(px(40.));

    let linhas = diags.iter().enumerate().map(|(i, d)| {
        let (icone, cor) = icone_da_severidade(d.severidade, k);
        let (texto, ini_fonte) = d.texto();
        let realces: Vec<(Range<usize>, HighlightStyle)> = ini_fonte.map(|i| (i..texto.len(), HighlightStyle { color: Some(k.fraco), ..Default::default() })).into_iter().collect();
        div()
            .flex()
            .items_start()
            .gap(px(VAO_ICONE))
            .px(px(RESPIRO_X))
            .py(px(RESPIRO_Y))
            .when(i > 0, |d| d.border_t_1().border_color(k.borda))
            .child(div().flex_none().h(px(TAMANHO * 1.4)).flex().items_center().child(gpui::svg().path(icone).size(px(ICONE)).text_color(cor)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().line_height(gpui::relative(1.4)).child(StyledText::new(texto).with_highlights(realces)))
                    .children(corrigir_el(i, d, &arquivo, k, cx)),
            )
    }).collect::<Vec<_>>();
    let corpo_hover = hover.map(|md| {
        let estilo = TextViewStyle::default()
            .paragraph_gap(gpui::rems(0.5))
            .heading_font_size(|nivel, rem| match nivel {
                1..=3 => rem,
                4 => rem * 0.9,
                _ => rem * 0.8,
            })
            .code_block(gpui::StyleRefinement::default().bg(gpui::transparent_black()).p_0().border_0().rounded_none().text_size(px(TAMANHO)));
        div()
            .px(px(RESPIRO_X))
            .py(px(RESPIRO_Y))
            .when(!diags.is_empty(), |d| d.border_t_1().border_color(k.borda))
            .child(TextView::markdown("lsp-cartao-hover", md).style(estilo).code_block_actions(|_, _, _| gpui::Empty).selectable(false))
    });
    let conteudo = div()
        .id("lsp-cartao")
        .occlude()
        .w(w)
        .max_h(altura_max)
        .overflow_y_scroll()
        .bg(k.fundo)
        .border_1()
        .border_color(k.borda)
        .rounded(px(3.))
        .shadow_md()
        .font_family(SharedString::from(t.fontes.ui.clone()))
        .text_size(tamanho)
        .text_color(k.texto)
        .flex()
        .flex_col()
        .children(linhas)
        .children(corpo_hover)
        .into_any_element();
    Some(deferred(Flutuante { gatilho, conteudo: Some(conteudo) }).with_priority(1).into_any_element())
}

/// "Corrigir com o Claude" embaixo de um erro ou aviso (como o "Fix with Claude" da extensão do VS Code): manda à
/// conversa nativa da pasta o arquivo, a linha e a mensagem (`pedir_ao_claude`).
fn corrigir_el(i: usize, d: &Diag, arquivo: &std::path::Path, k: &CoresCaixa, cx: &mut Context<Ide>) -> Option<AnyElement> {
    if !matches!(d.severidade, DiagnosticSeverity::ERROR | DiagnosticSeverity::WARNING) || arquivo.as_os_str().is_empty() {
        return None;
    }
    let pedido = crate::pedir_ao_claude::Pedido::Diagnostico {
        arquivo: arquivo.to_path_buf(),
        linha: d.linha,
        coluna: d.coluna,
        mensagem: d.mensagem.clone(),
        fonte: d.fonte.clone(),
        erro: d.severidade == DiagnosticSeverity::ERROR,
    };
    let id = format!("lsp-corrigir:{i}");
    let sel = id.clone();
    Some(
        div()
            .id(SharedString::from(id))
            .debug_selector(move || sel.clone())
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(TAMANHO - 1.))
            .text_color(k.fraco)
            .hover(|d| d.text_color(k.texto))
            .child(gpui::svg().path("icons/sparkles.svg").size(px(12.)).text_color(k.fraco))
            .child(tr!("Corrigir com o Claude"))
            .on_click(cx.listener(move |ide: &mut Ide, _, _, cx| {
                match crate::pedir_ao_claude::pedir(pedido.clone(), cx) {
                    Ok(()) => {
                        fechar(None, cx);
                        ide.nota(tr!("Pedido mandado para a conversa do Claude.").into());
                    }
                    Err(e) => ide.aviso(e),
                }
                cx.notify();
            }))
            .into_any_element(),
    )
}

/// A caixa posta junto do trecho (em coordenadas da janela): embaixo, ou em cima se não couber.
struct Flutuante {
    gatilho: Bounds<Pixels>,
    conteudo: Option<AnyElement>,
}

/// Onde a caixa de tamanho `tam` fica, junto de `gatilho`, numa janela de tamanho `janela`.
fn posicao(gatilho: Bounds<Pixels>, tam: gpui::Size<Pixels>, janela: gpui::Size<Pixels>) -> gpui::Point<Pixels> {
    let (m, a) = (px(MARGEM), px(AFASTAMENTO));
    let embaixo = janela.height - gatilho.bottom() - a - m;
    let em_cima = gatilho.top() - a - m;
    let y = if tam.height <= embaixo || embaixo >= em_cima { gatilho.bottom() + a } else { (gatilho.top() - a - tam.height).max(m) };
    let x = gatilho.left().min(janela.width - m - tam.width).max(m);
    point(x, y)
}

impl Element for Flutuante {
    type RequestLayoutState = Bounds<Pixels>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Bounds<Pixels>) {
        let mut caixa = Bounds::default();
        if let Some(el) = self.conteudo.as_mut() {
            let tam = el.layout_as_root(size(AvailableSpace::MinContent, AvailableSpace::MinContent), window, cx);
            caixa = Bounds { origin: posicao(self.gatilho, tam, window.viewport_size()), size: tam };
        }
        let id = window.request_layout(gpui::Style::default(), [], cx);
        (id, caixa)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, caixa: &mut Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if let Some(el) = self.conteudo.as_mut() {
            window.with_absolute_element_offset(caixa.origin, |window| el.prepaint(window, cx));
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, caixa: &mut Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let Some(el) = self.conteudo.as_mut() else { return };
        el.paint(window, cx);
        let caixa = *caixa;
        // o mouse pode andar pelo trecho, pela caixa e pelo vão entre os dois
        let area = self.gatilho.union(&caixa);
        window.on_mouse_event(move |e: &MouseMoveEvent, fase, _, cx| {
            if fase == DispatchPhase::Bubble && !area.contains(&e.position) {
                fechar(None, cx);
            }
        });
        window.on_mouse_event(move |e: &MouseDownEvent, fase, _, cx| {
            if fase == DispatchPhase::Capture && !caixa.contains(&e.position) {
                fechar(None, cx);
            }
        });
        window.on_mouse_event(move |e: &ScrollEvent, fase, _, cx| {
            if fase == DispatchPhase::Capture && !caixa.contains(&e.position) {
                fechar(None, cx);
            }
        });
        window.on_key_event(move |_: &KeyDownEvent, fase, _, cx| {
            if fase == DispatchPhase::Capture {
                fechar(None, cx);
            }
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use linguagens::lsp_types::{self, MarkupContent, MarkupKind, Position, Range as Faixa};

    #[test]
    fn fonte_e_codigo_como_o_vscode() {
        let mut d = Diagnostic::new_simple(Faixa::new(Position::new(0, 0), Position::new(0, 3)), "Nenhuma sobrecarga".into());
        d.source = Some("Pyright".into());
        d.code = Some(NumberOrString::String("reportCallIssue".into()));
        d.severity = Some(DiagnosticSeverity::ERROR);
        let x = Diag::do_lsp(&d);
        assert_eq!(x.fonte.as_deref(), Some("Pyright(reportCallIssue)"));
        let (texto, ini) = x.texto();
        assert_eq!(texto, "Nenhuma sobrecarga  Pyright(reportCallIssue)");
        assert_eq!(&texto[ini.unwrap()..], "Pyright(reportCallIssue)");
        d.code = Some(NumberOrString::Number(2304));
        d.source = None;
        assert_eq!(Diag::do_lsp(&d).fonte.as_deref(), Some("(2304)"));
        d.code = None;
        assert_eq!(Diag::do_lsp(&d).fonte, None);
        assert_eq!(Diag::do_lsp(&d).texto().1, None);
    }

    #[test]
    fn markdown_das_partes_do_hover() {
        let h = Hover { contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: "```python\nx: int\n```\n".into() }), range: None };
        assert_eq!(markdown_do_hover(&h), "```python\nx: int\n```");
        let h = Hover {
            contents: HoverContents::Array(vec![MarkedString::LanguageString(lsp_types::LanguageString { language: "rust".into(), value: "fn f()".into() }), MarkedString::String("doc".into())]),
            range: None,
        };
        assert_eq!(markdown_do_hover(&h), "```rust\nfn f()\n```\n\ndoc");
    }

    #[test]
    fn embaixo_da_linha_ou_em_cima_se_nao_couber() {
        let janela = size(px(800.), px(600.));
        let linha = Bounds { origin: point(px(100.), px(200.)), size: size(px(80.), px(20.)) };
        let p = posicao(linha, size(px(300.), px(100.)), janela);
        assert_eq!(p, point(px(100.), px(222.)));
        // perto do pé da janela: em cima, sem cobrir a linha
        let baixa = Bounds { origin: point(px(100.), px(540.)), size: size(px(80.), px(20.)) };
        let p = posicao(baixa, size(px(300.), px(100.)), janela);
        assert_eq!(p.y, px(540. - 2. - 100.));
        // perto da borda direita: encosta na margem
        let direita = Bounds { origin: point(px(700.), px(200.)), size: size(px(80.), px(20.)) };
        assert_eq!(posicao(direita, size(px(300.), px(100.)), janela).x, px(800. - 6. - 300.));
    }

    #[test]
    fn o_trecho_fica_na_linha_do_mouse() {
        let t = Rope::from("abc\ndef ghi\nxyz");
        // um diagnóstico de duas linhas: só a parte da linha do mouse
        assert_eq!(na_linha(&t, &(1..9), 5), 4..9);
        assert_eq!(na_linha(&t, &(1..9), 1), 1..3);
        // trecho vazio no fim da linha: o caractere de antes
        assert_eq!(na_linha(&t, &(3..3), 3), 2..3);
    }
}
