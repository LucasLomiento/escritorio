//! As larguras que se puxam pela borda, como a altura do terminal encaixado: a da barra lateral (os projetos e os
//! agentes), entre `LATERAL_MIN` e metade da janela, e a do painel da esquerda da IDE (`ide/vista/lado.rs`), que a
//! principal passa a cada IDE nova. O clique duplo na borda volta à padrão. As duas ficam no `interface.json`.

use super::Principal;
use crate::tema::Tema;
use gpui::{AnyElement, AppContext as _, Context, Entity, InteractiveElement, IntoElement, MouseButton, StatefulInteractiveElement};

pub const LATERAL_PADRAO: f32 = 300.;
pub const LATERAL_MIN: f32 = 220.;

/// A borda direita da barra lateral sendo puxada.
#[derive(Clone, Debug)]
pub struct ArrastoLateral;

/// A largura da barra lateral numa janela de `janela` px de largura.
pub fn limitar_lateral(largura: f32, janela: f32) -> f32 {
    crate::janela_movel::limitar_largura(largura, LATERAL_MIN, LATERAL_PADRAO, janela)
}

impl Principal {
    /// A largura da barra lateral à vista (a escolhida, limitada à janela).
    pub(super) fn lateral_px(&self) -> f32 {
        limitar_lateral(self.largura_lateral, self.largura_janela)
    }

    /// Puxando a borda: a largura acompanha o mouse desde onde o botão desceu.
    pub(super) fn puxar_lateral(&mut self, e: &gpui::DragMoveEvent<ArrastoLateral>, cx: &mut Context<Self>) {
        let Some((x0, l0)) = self.pegada_lateral else { return };
        let nova = limitar_lateral(l0 + f32::from(e.event.position.x) - x0, self.largura_janela);
        if (nova - self.largura_lateral).abs() > f32::EPSILON {
            self.largura_lateral = nova;
            cx.notify();
        }
    }

    /// No começo de cada desenho: o arrasto da borda acabou (a largura fica guardada).
    pub(super) fn fim_do_arrasto_lateral(&mut self, cx: &mut Context<Self>) {
        if !cx.has_active_drag() && self.pegada_lateral.take().is_some() {
            self.gravar_interface();
        }
    }

    /// A alça na borda direita da barra lateral.
    pub(super) fn alca_lateral(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let fraca = self.eu.clone();
        crate::janela_movel::alca_de_largura("lateral:alca", self.pegada_lateral.is_some(), t.foco)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    this.x_apertou_lateral = f32::from(e.position.x);
                    cx.stop_propagation();
                }),
            )
            // clique duplo: a largura padrão de novo
            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                if ev.click_count() >= 2 {
                    this.largura_lateral = LATERAL_PADRAO;
                    this.gravar_interface();
                    cx.notify();
                }
            }))
            // o arrasto parte de onde o botão desceu, com a largura à vista então
            .on_drag(ArrastoLateral, move |_, _, _, cx| {
                let _ = fraca.update(cx, |p: &mut Principal, cx| {
                    p.pegada_lateral = Some((p.x_apertou_lateral, p.lateral_px()));
                    cx.notify();
                });
                cx.new(|_| crate::janela_movel::Nada)
            })
            .into_any_element()
    }

    /// A IDE nova fica com a largura guardada do painel da esquerda, e a que mudar nela fica guardada aqui.
    pub(super) fn ligar_largura_da_ide(&self, ide: &Entity<crate::ide::Ide>, cx: &mut Context<Self>) {
        let (fraca, largura) = (self.eu.clone(), self.largura_arvore);
        ide.update(cx, |i, _| {
            if let Some(l) = largura {
                i.definir_largura_lado(l);
            }
            i.ao_mudar_largura = Some(std::rc::Rc::new(move |l, cx| {
                let _ = fraca.update(cx, |p: &mut Principal, _| {
                    if p.largura_arvore != Some(l) {
                        p.largura_arvore = Some(l);
                        p.gravar_interface();
                    }
                });
            }));
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn lateral_entre_o_minimo_e_metade_da_janela() {
        assert_eq!(limitar_lateral(350., 1200.), 350.);
        assert_eq!(limitar_lateral(100., 1200.), LATERAL_MIN);
        assert_eq!(limitar_lateral(1000., 1200.), 600.);
        assert_eq!(limitar_lateral(f32::NAN, 1200.), LATERAL_PADRAO);
        assert_eq!(limitar_lateral(350., 300.), LATERAL_MIN);
    }
}
