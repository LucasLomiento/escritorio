//! A largura do painel da esquerda da IDE (Arquivos, Alterações, Histórico, Buscar), como a do terminal encaixado
//! embaixo: a borda direita dele se puxa (cursor de redimensionar, a linha na cor do foco com o mouse em cima), entre
//! `LARGURA_MIN` e metade da área da IDE; o clique duplo nela volta à `LARGURA_PADRAO`. Uma só largura para todos os
//! projetos: a principal a passa a cada IDE nova e a guarda no `interface.json` quando muda (`ao_mudar_largura`).

use super::Ide;
use gpui::{div, px, relative, AnyElement, App, AppContext as _, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, StatefulInteractiveElement, Styled};
use std::rc::Rc;

pub const LARGURA_PADRAO: f32 = 280.;
pub const LARGURA_MIN: f32 = 160.;

/// A borda direita do painel da esquerda sendo puxada.
#[derive(Clone, Debug)]
pub struct ArrastoLado;

/// Avisa a largura nova do painel da esquerda (ao soltar a borda e no clique duplo).
pub type AoMudarLargura = Rc<dyn Fn(f32, &mut App)>;

/// A largura do painel numa IDE de `area` px de largura.
pub fn limitar(largura: f32, area: f32) -> f32 {
    crate::janela_movel::limitar_largura(largura, LARGURA_MIN, LARGURA_PADRAO, area)
}

/// O arrasto da borda: onde o botão desceu (x da janela) e a largura à vista no começo (no primeiro movimento).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pegada {
    x: f32,
    largura: Option<f32>,
}

impl Ide {
    /// A largura guardada (a principal, ao criar a IDE).
    pub fn definir_largura_lado(&mut self, largura: f32) {
        self.largura_lado = if largura.is_finite() { largura.max(LARGURA_MIN) } else { LARGURA_PADRAO };
    }

    /// Puxando a borda: a largura acompanha o mouse desde onde o botão desceu (`area` é a área da IDE abaixo do
    /// cabeçalho, onde ficam o painel e os editores).
    fn puxar_lado(&mut self, ev: &gpui::DragMoveEvent<ArrastoLado>, cx: &mut Context<Self>) {
        let Some(p) = self.pegada_lado.as_mut() else { return };
        let area = f32::from(ev.bounds.size.width);
        let inicio = *p.largura.get_or_insert_with(|| limitar(self.largura_lado, area));
        let nova = limitar(inicio + f32::from(ev.event.position.x) - p.x, area);
        if (nova - self.largura_lado).abs() > f32::EPSILON {
            self.largura_lado = nova;
            cx.notify();
        }
    }

    /// Antes de cada desenho: o arrasto da borda acabou (a largura nova vai para a principal guardar).
    pub(super) fn fim_do_arrasto_do_lado(&mut self, cx: &mut Context<Self>) {
        if !cx.has_active_drag() && self.pegada_lado.take().is_some_and(|p| p.largura.is_some()) {
            self.avisar_largura(cx);
        }
    }

    /// Clique duplo na borda: a largura padrão de novo.
    fn largura_padrao_lado(&mut self, cx: &mut Context<Self>) {
        self.largura_lado = LARGURA_PADRAO;
        self.avisar_largura(cx);
        cx.notify();
    }

    fn avisar_largura(&self, cx: &mut Context<Self>) {
        if let Some(f) = self.ao_mudar_largura.clone() {
            let l = self.largura_lado;
            cx.defer(move |cx| f(l, cx));
        }
    }

    /// O painel da esquerda (`conteudo`, que ocupa tudo) na largura escolhida, com a alça na borda direita.
    pub(super) fn lado_com_alca(&self, conteudo: impl IntoElement, t: &crate::tema::Tema, cx: &mut Context<Self>) -> AnyElement {
        let fraca = cx.entity().downgrade();
        div()
            .relative()
            .flex_none()
            .h_full()
            .w(px(self.largura_lado))
            .min_w(px(LARGURA_MIN))
            .max_w(relative(0.5))
            .child(conteudo)
            .child(
                crate::janela_movel::alca_de_largura("ide-lado:alca", self.pegada_lado.is_some_and(|p| p.largura.is_some()), t.foco)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                            this.x_apertou_lado = f32::from(e.position.x);
                            cx.stop_propagation();
                        }),
                    )
                    .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                        if ev.click_count() >= 2 {
                            this.largura_padrao_lado(cx);
                        }
                    }))
                    // o arrasto parte de onde o botão desceu
                    .on_drag(ArrastoLado, move |_, _, _, cx| {
                        let _ = fraca.update(cx, |i: &mut Ide, cx| {
                            i.pegada_lado = Some(Pegada { x: i.x_apertou_lado, largura: None });
                            cx.notify();
                        });
                        cx.new(|_| crate::janela_movel::Nada)
                    }),
            )
            .into_any_element()
    }

    /// A área do painel e dos editores ouve o arrasto da borda (o mouse pode sair dela).
    pub(super) fn ouvir_arrasto_do_lado(&self, area: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        area.on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<ArrastoLado>, _, cx| this.puxar_lado(ev, cx)))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn largura_do_lado_entre_o_minimo_e_metade_da_ide() {
        assert_eq!(limitar(300., 1000.), 300.);
        assert_eq!(limitar(10., 1000.), LARGURA_MIN);
        assert_eq!(limitar(900., 1000.), 500.);
        assert_eq!(limitar(f32::NAN, 1000.), LARGURA_PADRAO);
        assert_eq!(limitar(300., 250.), LARGURA_MIN);
    }
}
