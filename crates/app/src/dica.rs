//! A dica que aparece com o mouse parado num botão (o `title` dos botões do app original).

use crate::tema::Tema;
use gpui::{div, px, AnyView, App, AppContext, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window};

pub struct Dica(SharedString);

impl Render for Dica {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tema>();
        div().px(px(8.)).py(px(4.)).rounded(px(6.)).bg(t.elevado).border_1().border_color(t.linha_forte).text_size(px(12.)).text_color(t.texto).child(self.0.clone())
    }
}

/// Para `.tooltip(dica("…"))`.
pub fn dica(texto: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let texto = texto.into();
    move |_, cx| cx.new(|_| Dica(texto.clone())).into()
}
