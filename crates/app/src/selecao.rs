//! O texto da conversa entra na seleção da janela (a do gpui_base, montada pelo Root): arrastar seleciona de um trecho a
//! outro, na ordem de leitura, e Ctrl+C copia. O elemento envolve o texto de sempre (com os links clicáveis e o
//! sublinhado sob o mouse) e só se registra na seleção; quem desenha o texto continua sendo ele.
//!
//! Quem monta a conversa chama [`com`] em volta de cada linha: cada texto montado lá dentro vira um participante da
//! seleção (com o próprio handle, guardado no estado do elemento), no lugar seguinte da ordem de leitura; a seleção da
//! janela atravessa os participantes nessa ordem. (Um handle guarda um registro só: dividido entre vários textos, só o
//! último responderia ao mouse.) Fora de [`com`], o texto fica como sempre (não selecionável).

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId, PaintQuad, Pixels,
    Point, SharedString, TextLayout, Window,
};
use gpui_kit::base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};
use std::cell::RefCell;

thread_local! {
    static ATUAL: RefCell<Option<u64>> = const { RefCell::new(None) };
}

/// Monta `f` com os textos selecionáveis, a partir do lugar `inicio` da ordem de leitura.
pub fn com<R>(inicio: u64, f: impl FnOnce() -> R) -> R {
    let antes = ATUAL.with(|a| a.replace(Some(inicio)));
    let r = f();
    ATUAL.with(|a| *a.borrow_mut() = antes);
    r
}

fn proximo() -> Option<u64> {
    ATUAL.with(|a| {
        a.borrow_mut().as_mut().map(|n| {
            let ordem = *n;
            *n += 1;
            ordem
        })
    })
}

/// Dentro de [`com`], `filho` (um `StyledText` ou um `InteractiveText` feito com o layout `layout` e o texto `texto`) passa
/// a ser selecionável; fora, volta como está.
pub fn envolver(filho: AnyElement, texto: SharedString, layout: TextLayout) -> AnyElement {
    match proximo() {
        Some(ordem) => Selecionavel { ordem, texto, layout, filho }.into_any_element(),
        None => filho,
    }
}

struct Selecionavel {
    ordem: u64,
    texto: SharedString,
    layout: TextLayout,
    filho: AnyElement,
}

/// O participante de um texto, entre um quadro e outro (a seleção guarda os pontos dele pelo id do handle).
struct Participante {
    handle: TextSelectionHandle,
    // arrastar muda a seleção sem quadro próprio: redesenha
    _redesenhar: gpui::Subscription,
}

impl Element for Selecionavel {
    type RequestLayoutState = TextSelectionHandle;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name(SharedString::from(format!("selecionavel:{}", self.ordem))))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, TextSelectionHandle) {
        let texto = self.texto.clone();
        let handle = window.with_element_state(id.expect("o elemento tem id"), |guardado: Option<Participante>, window| {
            let p = guardado.unwrap_or_else(|| {
                let handle = TextSelectionHandle::new(texto, cx);
                let _redesenhar = handle.refresh_window_on_change(window, cx);
                Participante { handle, _redesenhar }
            });
            (p.handle.clone(), p)
        });
        (self.filho.request_layout(window, cx), handle)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, handle: &mut TextSelectionHandle, window: &mut Window, cx: &mut App) {
        self.filho.prepaint(window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registro = TextSelectionRegistration::new(hitbox, bounds)
            .with_document_order(self.ordem)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx);
        handle.register(registro, window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, handle: &mut TextSelectionHandle, _: &mut (), window: &mut Window, cx: &mut App) {
        let projecao = handle.update_runs(&[TextSelectionRun::new(self.texto.clone(), self.layout.clone(), bounds)], cx);
        let cor = gpui_kit::base::Theme::global(cx).tokens.colors.selection;
        for faixa in projecao.ranges().iter().flatten() {
            pintar_faixa(&self.layout, faixa.start, faixa.end, cor, window);
        }
        self.filho.paint(window, cx);
    }
}

/// O fundo da seleção de `ini` a `fim` (bytes) no texto: a primeira linha do ponto de partida até a borda, as do meio
/// inteiras e a última até o fim.
fn pintar_faixa(layout: &TextLayout, ini: usize, fim: usize, cor: Hsla, window: &mut Window) {
    let (Some(a), Some(b)) = (layout.position_for_index(ini), layout.position_for_index(fim)) else { return };
    for caixa in caixas(a, b, layout.bounds(), layout.line_height()) {
        window.paint_quad(PaintQuad {
            bounds: caixa,
            background: cor.into(),
            corner_radii: Default::default(),
            border_widths: Default::default(),
            border_color: gpui::transparent_black(),
            border_style: Default::default(),
        });
    }
}

fn caixas(a: Point<Pixels>, b: Point<Pixels>, area: Bounds<Pixels>, linha: Pixels) -> Vec<Bounds<Pixels>> {
    if a.y == b.y {
        return vec![Bounds::from_corners(a, Point::new(b.x, b.y + linha))];
    }
    let mut v = vec![Bounds::from_corners(a, Point::new(area.right(), a.y + linha))];
    if b.y > a.y + linha {
        v.push(Bounds::from_corners(Point::new(area.left(), a.y + linha), Point::new(area.right(), b.y)));
    }
    v.push(Bounds::from_corners(Point::new(area.left(), b.y), Point::new(b.x, b.y + linha)));
    v
}

#[cfg(test)]
mod testes {
    use super::*;
    use gpui::px;

    #[test]
    fn faixa_de_varias_linhas_vira_tres_caixas() {
        let area = Bounds::new(Point::new(px(0.), px(0.)), gpui::size(px(100.), px(60.)));
        let uma = caixas(Point::new(px(10.), px(0.)), Point::new(px(40.), px(0.)), area, px(20.));
        assert_eq!(uma.len(), 1);
        let tres = caixas(Point::new(px(10.), px(0.)), Point::new(px(40.), px(40.)), area, px(20.));
        assert_eq!(tres.len(), 3);
        assert_eq!(tres[1], Bounds::from_corners(Point::new(px(0.), px(20.)), Point::new(px(100.), px(40.))));
    }
}
