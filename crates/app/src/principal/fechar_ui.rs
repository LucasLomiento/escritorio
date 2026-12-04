//! Fechar a janela com texto não salvo na IDE. Com "Guardar alterações não salvas ao fechar" ligado (o padrão), a IDE
//! guarda o texto e a janela fecha (`ide/vista/nao_salvos.rs`); desligado, a janela pergunta antes: Salvar tudo · Não
//! salvar · Cancelar (uma caixa do app, por cima de tudo: a do Windows teria o título em inglês).

use super::*;

impl Principal {
    /// O fechar da janela (o "×", Alt+F4, o WM_CLOSE): `false` segura a janela e mostra a pergunta.
    pub(super) fn pode_fechar(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((_, ide)) = &self.ide else { return true };
        match ide.update(cx, |i, cx| i.ao_fechar_janela(cx)) {
            None => true,
            Some(nomes) => {
                self.pergunta_fechar = Some(nomes);
                cx.notify();
                false
            }
        }
    }

    /// A resposta: 0 salva tudo (e fecha se tudo foi salvo), 1 fecha sem salvar, o resto desiste.
    fn responder_fechar(&mut self, r: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.pergunta_fechar = None;
        cx.notify();
        let Some((_, ide)) = self.ide.clone() else { return };
        let fechar = match r {
            0 => ide.update(cx, |i, cx| i.salvar_todas(cx)),
            1 => {
                ide.update(cx, |i, _| i.descartar_ao_fechar());
                true
            }
            _ => false,
        };
        if fechar {
            window.remove_window();
        } else if r == 0 {
            ide.update(cx, |i, cx| {
                i.avisar(tr!("Nem tudo foi salvo (veja o aviso na aba): a janela continua aberta.").into());
                cx.notify();
            });
        }
    }

    pub(super) fn render_pergunta_fechar(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let nomes = self.pergunta_fechar.as_ref()?;
        let titulo = if nomes.len() == 1 { trf!("Salvar as alterações em {nome}?", nome = nomes[0]) } else { trf!("Salvar as alterações em {n} arquivos?", n = nomes.len()) };
        let mut lista: Vec<String> = nomes.iter().take(8).cloned().collect();
        if nomes.len() > 8 {
            lista.push(trf!("… e mais {n}", n = nomes.len() - 8));
        }
        let botao = |id: &'static str, rotulo: &'static str, r: usize, destaque: bool| {
            div()
                .id(id)
                .px(px(14.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(if destaque { t.foco } else { t.el_fundo })
                .when(destaque, |d| d.text_color(gpui::white()))
                .hover(|d| d.opacity(0.85))
                .on_click(cx.listener(move |this, _, window, cx| this.responder_fechar(r, window, cx)))
                .child(rotulo)
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(120.))
                .bg(gpui::rgba(0x00000066))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("pergunta-fechar")
                        .w(px(460.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .p(px(18.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .text_color(t.texto)
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(titulo))
                        .child(div().flex().flex_col().text_size(px(13.)).text_color(t.apagado).children(lista.into_iter().map(|n| div().truncate().child(n))))
                        .child(div().text_size(px(13.)).text_color(t.apagado).child(tr!("Sem salvar, o que foi digitado se perde.")))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .mt(px(4.))
                                .child(botao("fechar-cancelar", tr!("Cancelar"), 2, false))
                                .child(botao("fechar-nao-salvar", tr!("Não salvar"), 1, false))
                                .child(botao("fechar-salvar", tr!("Salvar tudo"), 0, true)),
                        ),
                )
                .into_any_element(),
        )
    }
}
