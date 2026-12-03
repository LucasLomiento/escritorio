//! As Configurações (port de `client/src/ui/settings.ts` e `settings-sound.ts`): um painel ancorado no canto de cima,
//! à direita, com as seções Barra de cima, Barra lateral, Editor, Avisos, Sons, Idioma e Sobre.

use crate::preferencias::Preferencias;
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, px, svg, AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::slider::SliderState;

/// O interruptor (como os do app original: trilho 36×20, bolinha à direita quando ligado).
pub fn interruptor(id: &str, ligado: bool, t: &Tema, ao: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("sw:{id}")))
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .p(px(2.))
        .rounded(px(6.))
        .border_1()
        .border_color(if ligado { t.destaque } else { t.linha_forte })
        .bg(if ligado { gpui::Hsla { a: 0.55, ..t.destaque } } else { t.el_fundo })
        .flex()
        .when(ligado, |d| d.justify_end())
        .on_click(move |_, w, cx| ao(w, cx))
        .child(div().size(px(14.)).rounded(px(4.)).bg(if ligado { t.texto } else { t.apagado }))
}

fn linha(id: &str, titulo: &str, texto: &str, ligado: bool, t: &Tema, ao: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(titulo.to_string()))
                .child(div().text_size(px(11.5)).text_color(t.apagado).child(texto.to_string())),
        )
        .child(interruptor(id, ligado, t, ao))
}

fn secao(t: &Tema, nome: &str, primeira: bool) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(16.))
        .py(px(14.))
        .when(!primeira, |d| d.border_t_1().border_color(t.linha))
        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(nome.to_string()))
}

/// O painel. `mostrar_todas` = as sessões de fora entram sozinhas (fica no núcleo; `ao_mostrar_todas` muda lá).
#[allow(clippy::too_many_arguments)]
pub fn render(
    t: &Tema,
    p: &Preferencias,
    mostrar_todas: Option<bool>,
    volume: &Entity<SliderState>,
    ao_fechar: impl Fn(&mut Window, &mut App) + 'static,
    ao_mostrar_todas: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let idiomas = [("auto", "Automático"), ("pt", "Português"), ("en", "English"), ("es", "Español"), ("fr", "Français")];
    div()
        .id("configuracoes")
        .absolute()
        .top(px(46.))
        .right(px(34.))
        .w(px(330.))
        .max_h(px(880.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .rounded(px(8.))
        .border_1()
        .border_color(t.linha_forte)
        .bg(t.elevado)
        .shadow_lg()
        .text_size(px(12.5))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .px(px(16.))
                .pt(px(14.))
                .child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::BOLD).child("Configurações"))
                .child(
                    div()
                        .id("config-fechar")
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .hover(|d| d.bg(t.hover))
                        .on_click(move |_, w, cx| ao_fechar(w, cx))
                        .child(svg().path("icons/x.svg").size(px(14.)).text_color(t.fraco)),
                ),
        )
        .child(secao(t, "Barra de cima", true).child(linha(
            "uso",
            "Mostrar uso das contas",
            "Cartões com o uso de 5 horas e da semana de cada conta, na barra de cima.",
            p.mostrar_uso,
            t,
            |_, cx| Preferencias::mudar(cx, |p| p.mostrar_uso = !p.mostrar_uso),
        )))
        .when_some(mostrar_todas, |d, todas| {
            d.child(secao(t, "Barra lateral", false).child(linha(
                "fora",
                "Mostrar sempre as sessões de fora",
                "Sessões do Claude abertas fora do Escritório (num terminal do sistema) entram sozinhas na barra lateral. Desligado, elas esperam no ícone do canto de cima, que pergunta se importa.",
                todas,
                t,
                ao_mostrar_todas,
            )))
        })
        .child(secao(t, "Editor", false).child(linha(
            "quebra",
            "Quebra de linha automática",
            "Linhas compridas continuam embaixo, no mesmo recuo, em vez de rolar para o lado. Alt+Z liga e desliga.",
            p.quebra_de_linha,
            t,
            |_, cx| Preferencias::mudar(cx, |p| p.quebra_de_linha = !p.quebra_de_linha),
        )))
        .child(secao(t, "Terminal", false).child(linha(
            "terminal-embaixo",
            "Terminal encaixado embaixo da IDE",
            "Como no VS Code: um painel embaixo do editor, com uma aba para cada terminal. Desligado, o terminal abre numa janela flutuante por cima da IDE. Ctrl+` abre e fecha.",
            p.terminal_embaixo,
            t,
            |_, cx| Preferencias::mudar(cx, |p| p.terminal_embaixo = !p.terminal_embaixo),
        )))
        .child(secao(t, "Avisos", false).child(linha(
            "notif",
            "Notificações do sistema",
            "Avisa quando alguém precisa de você e a janela do Escritório está em segundo plano.",
            p.notificacoes,
            t,
            |_, cx| Preferencias::mudar(cx, |p| p.notificacoes = !p.notificacoes),
        )))
        .child(
            secao(t, "Sons", false)
                .child(linha("sons", "Sons de aviso", "Um sino quando alguém precisa de você e um estalo quando uma tarefa termina.", p.sons, t, |_, cx| {
                    Preferencias::mudar(cx, |p| p.sons = !p.sons)
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .when(!p.sons, |d| d.opacity(0.5))
                        .child(div().text_color(t.apagado).child("Volume"))
                        .child(div().flex_1().child(Slider::new(volume)))
                        .child(div().w(px(34.)).text_color(t.apagado).child(format!("{}%", p.volume))),
                ),
        )
        .child(
            secao(t, "Idioma", false)
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Idioma da interface"))
                .child(div().flex().flex_wrap().gap(px(2.)).p(px(2.)).rounded(px(6.)).border_1().border_color(t.linha).children(idiomas.iter().map(|(k, nome)| {
                    let ativo = p.idioma == *k;
                    let k2 = k.to_string();
                    div()
                        .id(SharedString::from(format!("idioma:{k}")))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(4.))
                        .when(ativo, |d| d.bg(t.selecionado).font_weight(FontWeight::SEMIBOLD))
                        .hover(|d| d.bg(t.hover))
                        .text_color(if ativo { t.texto } else { t.apagado })
                        .on_click(move |_, _, cx| {
                            let k = k2.clone();
                            Preferencias::mudar(cx, move |p| p.idioma = k);
                        })
                        .child(nome.to_string())
                })))
                .child(div().text_size(px(11.5)).text_color(t.apagado).child("Vale para os menus e botões.")),
        )
        .child(
            secao(t, "Sobre", false)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Escritório v{}", env!("CARGO_PKG_VERSION"))))
                .child(div().text_size(px(11.5)).text_color(t.apagado).child("Uso pessoal: roda só neste computador e não fala com nenhum serviço de fora.")),
        )
        .into_any_element()
}
