//! Menu de contexto (port do `abrirMenu` de `client/src/ide/fora.ts`): itens com atalho opcional, desativados e
//! separadores; abre no ponto do clique e, sem espaço, para a esquerda/para cima. Clique fora ou Esc fecha; ↑ ↓ marcam
//! um item e Enter escolhe (quem abre o menu repassa as teclas: [`Menu::mover`], [`Menu::acao_ativa`]).

use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, BoxShadow, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use std::rc::Rc;

pub type Acao = Rc<dyn Fn(&mut Window, &mut App)>;

/// Uma ação de botão com um dono só (os painéis guardam e chamam no clique).
pub type AoClicar = Box<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub enum ItemMenu {
    Item { rotulo: String, atalho: Option<String>, desativado: bool, dica: Option<String>, simbolo: Option<Simbolo>, acao: Acao },
    Sep,
}

/// O que aparece antes do texto de um item: uma bolinha de cor (a IA de cada "Nova sessão com"), um ícone (`icons/…`
/// do gpui-kit, na cor dada) ou o espaço vazio de um (alinhado com os outros).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Simbolo {
    Cor(gpui::Hsla),
    Icone(&'static str, gpui::Hsla),
    Vazio,
}

impl ItemMenu {
    pub fn novo(rotulo: impl Into<String>, acao: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        ItemMenu::Item { rotulo: rotulo.into(), atalho: None, desativado: false, dica: None, simbolo: None, acao: Rc::new(acao) }
    }

    pub fn desativado(mut self, sim: bool) -> Self {
        if let ItemMenu::Item { desativado, .. } = &mut self {
            *desativado = sim;
        }
        self
    }

    /// A tecla mostrada à direita (vazia: nenhuma, como a ação cujo atalho foi removido).
    pub fn atalho(mut self, a: impl Into<String>) -> Self {
        if let ItemMenu::Item { atalho, .. } = &mut self {
            *atalho = Some(a.into()).filter(|a: &String| !a.is_empty());
        }
        self
    }

    pub fn simbolo(mut self, s: Simbolo) -> Self {
        if let ItemMenu::Item { simbolo, .. } = &mut self {
            *simbolo = Some(s);
        }
        self
    }

    pub fn dica(mut self, d: Option<String>) -> Self {
        if let ItemMenu::Item { dica, .. } = &mut self {
            *dica = d;
        }
        self
    }
}

#[derive(Clone)]
pub struct Menu {
    /// Onde abriu (px da janela).
    pub x: f32,
    pub y: f32,
    pub itens: Vec<ItemMenu>,
    /// O item marcado pelo teclado.
    pub ativo: Option<usize>,
}

impl Menu {
    pub fn novo(x: f32, y: f32, itens: Vec<ItemMenu>) -> Self {
        Menu { x, y, itens, ativo: None }
    }

    /// ↑ (`passo` -1) ou ↓ (+1): marca o item ativo anterior ou seguinte, dando a volta; sem nenhum marcado, o primeiro
    /// (ou o último, subindo). Pula separadores e desativados.
    pub fn mover(&mut self, passo: isize) {
        let ativos: Vec<usize> = self.itens.iter().enumerate().filter(|(_, it)| matches!(it, ItemMenu::Item { desativado: false, .. })).map(|(i, _)| i).collect();
        if ativos.is_empty() {
            return;
        }
        let n = ativos.len() as isize;
        let prox = match self.ativo.and_then(|a| ativos.iter().position(|&i| i == a)) {
            None if passo < 0 => n - 1,
            None => 0,
            Some(p) => (p as isize + passo).rem_euclid(n),
        };
        self.ativo = Some(ativos[prox as usize]);
    }

    /// A ação do item marcado pelo teclado (Enter).
    pub fn acao_ativa(&self) -> Option<Acao> {
        match self.itens.get(self.ativo?)? {
            ItemMenu::Item { desativado: false, acao, .. } => Some(acao.clone()),
            _ => None,
        }
    }

    /// Tamanho aproximado (para caber na tela): 28 px por item, 9 por separador, largura pelo texto mais comprido.
    fn tamanho(&self) -> (f32, f32) {
        let mut h = 10.;
        let mut w: f32 = 220.;
        for it in &self.itens {
            match it {
                ItemMenu::Sep => h += 9.,
                ItemMenu::Item { rotulo, atalho, simbolo, .. } => {
                    h += 28.;
                    let extra = atalho.as_ref().map(|a| 24. + a.chars().count() as f32 * 7.).unwrap_or(0.) + if simbolo.is_some() { 22. } else { 0. };
                    w = w.max(rotulo.chars().count() as f32 * 7.4 + 26. + extra);
                }
            }
        }
        (w, h)
    }
}

/// A bolinha de cor ou o ícone antes do texto (14 px).
fn desenhar_simbolo(s: Simbolo, t: &Tema) -> AnyElement {
    let caixa = div().flex_none().size(px(14.)).flex().items_center().justify_center();
    match s {
        Simbolo::Cor(c) => caixa.child(div().size(px(10.)).rounded_full().bg(c)).into_any_element(),
        Simbolo::Icone(caminho, c) => caixa.child(gpui::svg().path(caminho).size(px(14.)).text_color(c)).into_any_element(),
        Simbolo::Vazio => caixa.child(div().size(px(10.)).rounded_full().border_1().border_color(t.linha_forte)).into_any_element(),
    }
}

/// Desenha o menu na janela (`largura`×`altura`); `fechar` roda antes de cada ação e no clique fora.
pub fn render(m: &Menu, t: &Tema, largura: f32, altura: f32, fechar: impl Fn(&mut Window, &mut App) + Clone + 'static) -> AnyElement {
    let (w, h) = m.tamanho();
    let x = if m.x + w > largura - 4. { (m.x - w).max(4.) } else { m.x };
    let y = if m.y + h > altura - 4. { (m.y - h).max(4.) } else { m.y };
    let f_fora = fechar.clone();
    div()
        .id("menu-contexto")
        .absolute()
        .left(px(x))
        .top(px(y))
        .min_w(px(220.))
        .p(px(4.))
        .flex()
        .flex_col()
        .rounded(px(8.))
        .border_1()
        .border_color(t.linha_forte)
        .bg(t.elevado)
        .shadow(vec![
            BoxShadow { color: gpui::hsla(0., 0., 0., 0.42), offset: gpui::point(px(0.), px(12.)), blur_radius: px(32.), spread_radius: px(0.), inset: false },
            BoxShadow { color: gpui::hsla(0., 0., 0., 0.3), offset: gpui::point(px(0.), px(2.)), blur_radius: px(6.), spread_radius: px(0.), inset: false },
        ])
        .text_size(px(13.))
        .occlude()
        .on_mouse_down_out(move |_, w, cx| f_fora(w, cx))
        .children(m.itens.iter().enumerate().map(|(i, it)| match it {
            ItemMenu::Sep => div().h(px(1.)).mx(px(2.)).my(px(4.)).bg(t.linha).into_any_element(),
            ItemMenu::Item { rotulo, atalho, desativado, dica, simbolo, acao } => {
                let (acao, f) = (acao.clone(), fechar.clone());
                let des = *desativado;
                let seletor = format!("menu:{rotulo}");
                div()
                    .id(SharedString::from(format!("menu-item:{i}")))
                    // os testes acham o item pelo texto
                    .debug_selector(move || seletor)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(24.))
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .whitespace_nowrap()
                    .text_color(if des { t.apagado } else { t.texto })
                    .when(m.ativo == Some(i), |d| d.bg(t.hover))
                    // o porquê do item desativado (ou um detalhe do item), com o mouse em cima
                    .when_some(dica.clone(), |d, x| d.tooltip(crate::dica::dica(x)))
                    .when(!des, |d| {
                        d.hover(|d| d.bg(t.hover)).on_click(move |_, w, cx| {
                            f(w, cx);
                            acao(w, cx);
                        })
                    })
                    .child(div().flex().items_center().gap(px(8.)).children(simbolo.map(|s| desenhar_simbolo(s, t))).child(rotulo.clone()))
                    .children(atalho.clone().map(|a| div().text_size(px(12.)).text_color(t.apagado).child(a)))
                    .into_any_element()
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn menu() -> Menu {
        let nada = |_: &mut Window, _: &mut App| {};
        Menu::novo(0., 0., vec![ItemMenu::novo("a", nada), ItemMenu::Sep, ItemMenu::novo("b", nada).desativado(true), ItemMenu::novo("c", nada)])
    }

    #[test]
    fn setas_pulam_separador_e_desativado_e_dao_a_volta() {
        let mut m = menu();
        assert!(m.acao_ativa().is_none());
        m.mover(1);
        assert_eq!(m.ativo, Some(0));
        m.mover(1);
        assert_eq!(m.ativo, Some(3));
        m.mover(1);
        assert_eq!(m.ativo, Some(0));
        m.mover(-1);
        assert_eq!(m.ativo, Some(3));
        assert!(m.acao_ativa().is_some());
        let mut m = menu();
        m.mover(-1);
        assert_eq!(m.ativo, Some(3));
    }
}
