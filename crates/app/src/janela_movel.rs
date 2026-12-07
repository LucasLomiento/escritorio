//! Janelas móveis dentro do app (port de `client/src/ui/movable.ts`): arrastar pela barra solta a janela do lugar
//! padrão; puxar uma borda ou quina redimensiona (e também solta); clique duplo na barra devolve ao lugar. A caixa
//! solta fica guardada (no app original, no localStorage; aqui, no `interface.json`).

use gpui::{div, px, AnyElement, App, Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, Render, SharedString, StatefulInteractiveElement, Styled, Window};
use serde::{Deserialize, Serialize};

/// Quanto da janela precisa continuar visível na tela.
pub const KEEP_VISIBLE: f32 = 80.;
pub const MIN_W: f32 = 300.;
pub const MIN_H: f32 = 160.;

/// Posição e tamanho (px lógicos, na janela do app).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caixa {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Borda {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

impl Borda {
    pub const TODAS: [Borda; 8] = [Borda::N, Borda::S, Borda::E, Borda::W, Borda::NE, Borda::NW, Borda::SE, Borda::SW];

    fn tem(self, lado: char) -> bool {
        let s = match self {
            Borda::N => "n",
            Borda::S => "s",
            Borda::E => "e",
            Borda::W => "w",
            Borda::NE => "ne",
            Borda::NW => "nw",
            Borda::SE => "se",
            Borda::SW => "sw",
        };
        s.contains(lado)
    }
}

/// O valor do arrasto do GPUI (mover pela barra ou puxar uma borda: o que se puxa fica na `Pegada`).
#[derive(Clone, Copy, Debug)]
pub struct Arrasto;

/// Começo do arrasto: onde estava o mouse, a caixa naquele momento e o que se puxa (`None` = a barra).
#[derive(Clone, Copy, Debug)]
pub struct Pegada {
    pub mouse: Point<Pixels>,
    pub caixa: Caixa,
    pub borda: Option<Borda>,
}

/// Vista vazia que acompanha o mouse durante o arrasto (quem se mexe é a janela).
pub struct Nada;

impl Render for Nada {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Aplica a caixa mantendo um pedaço da janela (e a barra) dentro da tela; `topo` = limite de cima (logo abaixo da
/// barra de cima do app: por cima dela não haveria por onde arrastar de volta).
pub fn limitar(b: Caixa, largura: f32, altura: f32, topo: f32) -> Caixa {
    let w = b.w.min(largura).max(MIN_W);
    let x = b.x.max(KEEP_VISIBLE - w).min(largura - KEEP_VISIBLE);
    // o limite de cima vence o de baixo: numa janela baixa demais, a barra continua alcançável
    let y = b.y.min(altura - MIN_H).max(topo);
    // a altura encolhe para a janela não passar da borda de baixo
    let h = b.h.min(altura - y - 8.).max(MIN_H);
    Caixa { x, y, w, h }
}

/// A caixa nova ao puxar uma borda `dx`/`dy` desde o começo.
pub fn redimensionar(borda: Borda, inicio: Caixa, dx: f32, dy: f32, topo: f32) -> Caixa {
    let mut b = inicio;
    if borda.tem('e') {
        b.w = (inicio.w + dx).max(MIN_W);
    }
    if borda.tem('s') {
        b.h = (inicio.h + dy).max(MIN_H);
    }
    if borda.tem('w') {
        b.w = (inicio.w - dx).max(MIN_W);
        b.x = inicio.x + inicio.w - b.w;
    }
    if borda.tem('n') {
        // para no limite de cima: passando dele, a borda de baixo desceria
        b.h = (inicio.h - dy).min(inicio.y + inicio.h - topo).max(MIN_H);
        b.y = inicio.y + inicio.h - b.h;
    }
    b
}

/// A caixa durante o arrasto (mover ou redimensionar), já limitada à janela.
pub fn arrastar(p: &Pegada, mouse: Point<Pixels>, largura: f32, altura: f32, topo: f32) -> Caixa {
    let dx = f32::from(mouse.x - p.mouse.x);
    let dy = f32::from(mouse.y - p.mouse.y);
    let b = match p.borda {
        None => Caixa { x: p.caixa.x + dx, y: p.caixa.y + dy, ..p.caixa },
        Some(borda) => redimensionar(borda, p.caixa, dx, dy, topo),
    };
    limitar(b, largura, altura, topo)
}

/// As alças invisíveis nas bordas e quinas (`ao_pegar` recebe a borda e o mouse no começo).
pub fn alcas(chave: &str, ao_pegar: impl Fn(Borda, Point<Pixels>, &mut Window, &mut App) + Clone + 'static) -> Vec<AnyElement> {
    Borda::TODAS
        .iter()
        .map(|&b| {
            let ao = ao_pegar.clone();
            let d = div().id(SharedString::from(format!("{chave}:alca:{b:?}"))).absolute();
            let d = match b {
                Borda::N => d.left(px(10.)).right(px(10.)).h(px(6.)).top(px(-2.)).cursor(CursorStyle::ResizeUpDown),
                Borda::S => d.left(px(10.)).right(px(10.)).h(px(6.)).bottom(px(-2.)).cursor(CursorStyle::ResizeUpDown),
                Borda::E => d.top(px(10.)).bottom(px(10.)).w(px(6.)).right(px(-2.)).cursor(CursorStyle::ResizeLeftRight),
                Borda::W => d.top(px(10.)).bottom(px(10.)).w(px(6.)).left(px(-2.)).cursor(CursorStyle::ResizeLeftRight),
                Borda::NE => d.size(px(14.)).top(px(-2.)).right(px(-2.)).cursor(CursorStyle::ResizeUpRightDownLeft),
                Borda::SW => d.size(px(14.)).bottom(px(-2.)).left(px(-2.)).cursor(CursorStyle::ResizeUpRightDownLeft),
                Borda::NW => d.size(px(14.)).top(px(-2.)).left(px(-2.)).cursor(CursorStyle::ResizeUpLeftDownRight),
                Borda::SE => d.size(px(14.)).bottom(px(-2.)).right(px(-2.)).cursor(CursorStyle::ResizeUpLeftDownRight),
            };
            d.on_mouse_down(MouseButton::Left, move |e, w, cx| {
                ao(b, e.position, w, cx);
                cx.stop_propagation();
            })
            .on_drag(Arrasto, |_, _, _, cx| cx.new(|_| Nada))
            .into_any_element()
        })
        .collect()
}

/// A largura de um painel puxado pela borda direita (a barra lateral, o painel da esquerda da IDE), entre `min` e
/// metade de `area` (a área onde ele fica; nunca menos que `min`); um valor estragado vira o `padrao`.
pub fn limitar_largura(largura: f32, min: f32, padrao: f32, area: f32) -> f32 {
    let max = if area.is_finite() { (area / 2.).max(min) } else { min.max(padrao) };
    if largura.is_finite() { largura.clamp(min, max) } else { padrao.clamp(min, max) }
}

/// A alça na borda direita de um painel que muda de largura (a barra lateral, o painel da esquerda da IDE), como a do
/// VS Code: uma faixa de 6 px com o cursor de redimensionar, que mostra uma linha na cor do foco com o mouse em cima e
/// enquanto é arrastada. Fica por cima do painel (o clique nela não chega ao que está embaixo); o aperto, o arrasto e o
/// clique duplo ficam com quem a usa. O painel precisa ser `relative`.
pub fn alca_de_largura(id: &'static str, arrastando: bool, foco: gpui::Hsla) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(6.))
        .flex()
        .justify_end()
        .cursor(CursorStyle::ResizeLeftRight)
        .occlude()
        .group(id)
        .child(div().w(px(2.)).h_full().when(arrastando, |d| d.bg(foco)).group_hover(id, move |d| d.bg(foco.opacity(0.8))))
}

use gpui::prelude::FluentBuilder as _;
use gpui::AppContext as _;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn limitar_mantem_um_pedaco_a_vista_e_a_barra_abaixo_do_topo() {
        let b = limitar(Caixa { x: -2000., y: -50., w: 500., h: 400. }, 1600., 1000., 40.);
        assert_eq!(b, Caixa { x: KEEP_VISIBLE - 500., y: 40., w: 500., h: 400. });
        let b = limitar(Caixa { x: 5000., y: 5000., w: 200., h: 100. }, 1600., 1000., 40.);
        assert_eq!(b.x, 1600. - KEEP_VISIBLE);
        assert_eq!(b.y, 1000. - MIN_H);
        assert_eq!(b.w, MIN_W);
        assert_eq!(b.h, MIN_H);
    }

    #[test]
    fn puxar_a_borda_de_cima_para_no_topo() {
        let ini = Caixa { x: 100., y: 100., w: 600., h: 400. };
        let b = redimensionar(Borda::N, ini, 0., -500., 40.);
        assert_eq!(b.y, 40.);
        assert_eq!(b.h, 460.);
        let b = redimensionar(Borda::SW, ini, 50., 30., 40.);
        assert_eq!((b.x, b.w, b.h), (150., 550., 430.));
    }

    #[test]
    fn largura_entre_o_minimo_e_metade_da_area() {
        assert_eq!(limitar_largura(300., 160., 280., 1200.), 300.);
        assert_eq!(limitar_largura(50., 160., 280., 1200.), 160.);
        assert_eq!(limitar_largura(900., 160., 280., 1200.), 600.);
        // área estreita: o mínimo vale mais que a metade
        assert_eq!(limitar_largura(300., 160., 280., 200.), 160.);
        // estragado: o padrão (limitado também)
        assert_eq!(limitar_largura(f32::NAN, 160., 280., 1200.), 280.);
        assert_eq!(limitar_largura(f32::INFINITY, 160., 280., 400.), 200.);
        assert_eq!(limitar_largura(300., 160., 280., f32::NAN), 280.);
    }
}
