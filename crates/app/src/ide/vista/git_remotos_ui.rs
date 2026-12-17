//! "Remotos…" (no "…" do topo do painel do git): a lista dos remotos com o endereço, adicionar, editar (renomear e
//! mudar o endereço, no mesmo formulário) e remover (com confirmação). Tudo pelo `git remote …`: o app nunca escreve o
//! config à mão.

use super::git_extra::PedidoCampo;
use super::*;
use crate::ide::git_remotos::{self as gr, Remoto};

/// A caixa dos remotos aberta (a lista: None enquanto lê).
pub(super) struct Remotos {
    pub lista: Option<Vec<Remoto>>,
}

impl Ide {
    pub(super) fn abrir_remotos(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.gp.extra.remotos = Some(Remotos { lista: None });
        self.ler_remotos(cx);
        cx.notify();
    }

    fn ler_remotos(&mut self, cx: &mut Context<Self>) {
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let lista = cx.background_executor().spawn(async move { gr::remotos(&raiz) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if let Some(r) = ide.gp.extra.remotos.as_mut() {
                    r.lista = Some(lista);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Roda uma mudança nos remotos e relê a lista (e o painel, pelo `operar`).
    fn mudar_remotos(&mut self, rotulo: String, f: impl FnOnce(&Path) -> Result<(), crate::ide::git_acoes::Falha> + Send + 'static, cx: &mut Context<Self>) {
        self.operar(
            rotulo,
            f,
            |ide, r, cx| {
                if let Err(e) = r {
                    ide.mostrar_falha(e);
                    // o erro aparece no painel: a caixa fecha para ele ficar à vista
                    ide.gp.extra.remotos = None;
                } else if ide.gp.extra.remotos.is_some() {
                    ide.ler_remotos(cx);
                }
            },
            cx,
        );
    }

    /// Adicionar (sem `remoto`) ou editar um remoto: o nome e o endereço.
    pub(super) fn pedir_remoto(&mut self, remoto: Option<Remoto>, window: &mut Window, cx: &mut Context<Self>) {
        let sem_nenhum = self.gp.extra.remotos.as_ref().and_then(|r| r.lista.as_ref()).is_none_or(|l| l.is_empty());
        let (titulo, nome, url, botao) = match &remoto {
            Some(r) => (trf!("Editar o remoto {nome}", nome = r.nome), r.nome.clone(), r.url.clone(), tr!("Salvar")),
            None => (tr!("Adicionar remoto").into(), if sem_nenhum { "origin".into() } else { String::new() }, String::new(), tr!("Adicionar")),
        };
        let campos = vec![
            PedidoCampo { rotulo: tr!("Nome").into(), valor: nome, dica: "origin".into(), obrigatorio: true },
            PedidoCampo { rotulo: tr!("Endereço (https ou ssh)").into(), valor: url, dica: "https://exemplo.com/eu/repo.git".into(), obrigatorio: true },
        ];
        self.abrir_formulario(
            titulo,
            None,
            campos,
            botao.into(),
            Rc::new(move |ide, v, cx| {
                let (nome, url) = (v[0].clone(), v[1].clone());
                match remoto.clone() {
                    None => ide.mudar_remotos(trf!("Adicionando {nome}…", nome = nome.clone()), move |raiz| gr::adicionar_remoto(raiz, &nome, &url), cx),
                    Some(r) => {
                        if r.nome == nome && r.url == url {
                            return;
                        }
                        ide.mudar_remotos(
                            tr!("Mudando o remoto…").into(),
                            move |raiz| {
                                if r.nome != nome {
                                    gr::renomear_remoto(raiz, &r.nome, &nome)?;
                                }
                                if r.url != url {
                                    gr::mudar_url_remoto(raiz, &nome, &url)?;
                                }
                                Ok(())
                            },
                            cx,
                        );
                    }
                }
            }),
            window,
            cx,
        );
    }

    pub(super) fn pedir_remover_remoto(&mut self, nome: String, cx: &mut Context<Self>) {
        let n2 = nome.clone();
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Remover o remoto {nome}?", nome),
            texto: tr!("Sai só a ligação deste repositório com ele (e as branches dele que estão aqui); nada é apagado no servidor.").into(),
            botao: tr!("Remover").into(),
            acao: Rc::new(move |ide, cx| {
                let n = n2.clone();
                ide.mudar_remotos(trf!("Removendo {nome}…", nome = n.clone()), move |raiz| gr::remover_remoto(raiz, &n), cx);
            }),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    /// A caixa dos remotos, por cima da IDE.
    pub(super) fn remotos_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.gp.extra.remotos.as_ref()?;
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let ocupado = self.gp.ocupado.is_some();
        let linhas: Vec<AnyElement> = match &r.lista {
            None => vec![div().py(px(8.)).text_color(t.apagado).child("…").into_any_element()],
            Some(l) if l.is_empty() => vec![div().py(px(8.)).text_color(t.apagado).child(tr!("Nenhum remoto. Adicione um para publicar a branch e enviar commits.")).into_any_element()],
            Some(l) => l
                .iter()
                .map(|rm| {
                    let (r1, n2) = (rm.clone(), rm.nome.clone());
                    let (sel_e, sel_r) = (format!("remoto-editar:{}", rm.nome), format!("remoto-remover:{}", rm.nome));
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .py(px(6.))
                        .border_b_1()
                        .border_color(t.linha)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(rm.nome.clone()))
                                .child(div().truncate().text_size(pequeno).text_color(t.apagado).child(rm.url.clone()))
                                .children(rm.push.clone().map(|p| div().truncate().text_size(pequeno).text_color(t.apagado).child(trf!("envio: {url}", url = p)))),
                        )
                        .child(
                            div()
                                .id(SharedString::from(sel_e.clone()))
                                .debug_selector(move || sel_e.clone())
                                .flex_none()
                                .p(px(4.))
                                .rounded(px(4.))
                                .hover(|d| d.bg(t.hover))
                                .tooltip(crate::dica::dica(tr!("Renomear ou mudar o endereço")))
                                .when(!ocupado, |d| d.on_click(cx.listener(move |this, _, window, cx| this.pedir_remoto(Some(r1.clone()), window, cx))))
                                .child(svg().path("icons/pencil.svg").size(px(13.)).text_color(t.apagado)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(sel_r.clone()))
                                .debug_selector(move || sel_r.clone())
                                .flex_none()
                                .p(px(4.))
                                .rounded(px(4.))
                                .hover(|d| d.bg(t.hover))
                                .tooltip(crate::dica::dica(tr!("Remover")))
                                .when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.pedir_remover_remoto(n2.clone(), cx))))
                                .child(svg().path("icons/trash.svg").size(px(13.)).text_color(t.erro)),
                        )
                        .into_any_element()
                })
                .collect(),
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.))
                .bg(gpui::rgba(0x00000033))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.gp.extra.remotos = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("git-remotos")
                        .debug_selector(|| "git-remotos".into())
                        .w(px(460.))
                        .max_h(px(480.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .p(px(16.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(tr!("Remotos")))
                        .children(self.gp.ocupado.clone().filter(|o| !o.is_empty()).map(|o| div().text_size(pequeno).text_color(t.apagado).child(o)))
                        .children(linhas)
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .mt(px(4.))
                                .child(
                                    div()
                                        .id("remoto-adicionar")
                                        .debug_selector(|| "remoto-adicionar".into())
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .px(px(12.))
                                        .py(px(4.))
                                        .rounded(px(6.))
                                        .bg(t.el_fundo)
                                        .text_color(t.texto)
                                        .hover(|d| d.bg(t.el_hover))
                                        .when(!ocupado, |d| d.on_click(cx.listener(|this, _, window, cx| this.pedir_remoto(None, window, cx))))
                                        .child(svg().path("icons/plus.svg").size(px(13.)).text_color(t.texto))
                                        .child(tr!("Adicionar remoto…")),
                                )
                                .child(
                                    div()
                                        .id("remotos-fechar")
                                        .debug_selector(|| "remotos-fechar".into())
                                        .px(px(12.))
                                        .py(px(4.))
                                        .rounded(px(6.))
                                        .bg(t.el_fundo)
                                        .hover(|d| d.bg(t.el_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.gp.extra.remotos = None;
                                            cx.notify();
                                        }))
                                        .child(tr!("Fechar")),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
