//! As tags, como no GitHub Desktop: criar uma no commit pelo menu do Histórico (leve, ou anotada com uma mensagem),
//! enviar (`git push <remoto> refs/tags/<tag>`), apagar a daqui e a do remoto (com confirmação) e a seção "Tags (N)" no
//! Histórico. Enviar e apagar do remoto só rodam pelo clique.

use super::git_extra::PedidoCampo;
use super::*;
use crate::ide::git_acoes as ga;
use crate::ide::git_remotos::{self as gr, Tag};

impl Ide {
    /// O remoto para onde as tags vão: o da branch, senão o `origin`, senão o primeiro.
    fn remoto_das_tags(&self) -> Option<String> {
        self.gp.info.as_ref().and_then(ga::remoto_padrao)
    }

    /// Lê as tags quando o Histórico está à vista e elas ainda não foram lidas (ou foram mexidas).
    pub(super) fn carregar_tags_se_preciso(&mut self, cx: &mut Context<Self>) {
        if self.painel != Painel::Historico || self.git.is_none() || self.gp.extra.tags.is_some() || self.gp.extra.lendo_tags {
            return;
        }
        self.gp.extra.lendo_tags = true;
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let tags = cx.background_executor().spawn(async move { gr::tags(&raiz) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                ide.gp.extra.lendo_tags = false;
                ide.gp.extra.tags = Some(tags);
                cx.notify();
            });
        })
        .detach();
    }

    /// No fim de uma operação, as tags são relidas (na próxima vez que o Histórico aparecer).
    pub(super) fn esquecer_tags(&mut self) {
        if !self.gp.extra.lendo_tags {
            self.gp.extra.tags = None;
        }
    }

    /// "Criar tag neste commit…" no menu de um commit do Histórico.
    pub(super) fn item_criar_tag(&self, sha: String, cx: &mut Context<Self>) -> ItemMenu {
        let fraca = cx.entity().downgrade();
        ItemMenu::novo(tr!("Criar tag neste commit…"), move |w, cx| {
            let _ = fraca.update(cx, |ide: &mut Ide, cx| ide.pedir_criar_tag(sha.clone(), w, cx));
        })
        .desativado(self.gp.ocupado.is_some())
    }

    pub(super) fn pedir_criar_tag(&mut self, sha: String, window: &mut Window, cx: &mut Context<Self>) {
        let curto: String = sha.chars().take(8).collect();
        let campos = vec![
            PedidoCampo { rotulo: tr!("Nome da tag").into(), valor: String::new(), dica: "v1.0.0".into(), obrigatorio: true },
            PedidoCampo { rotulo: tr!("Mensagem (opcional: com ela, a tag é anotada)").into(), valor: String::new(), dica: tr!("Mensagem da tag").into(), obrigatorio: false },
        ];
        self.abrir_formulario(
            trf!("Nova tag em {curto}", curto),
            None,
            campos,
            tr!("Criar tag").into(),
            Rc::new(move |ide, v, cx| {
                let (nome, msg, sha) = (v[0].clone(), v[1].clone(), sha.clone());
                let n2 = nome.clone();
                ide.operar(
                    trf!("Criando a tag {nome}…", nome),
                    move |raiz| gr::criar_tag(raiz, &n2, &sha, &msg),
                    move |ide, r, _| match r {
                        Ok(()) => {
                            ide.gp.extra.tags_abertas = true;
                            ide.nota(trf!("Tag {nome} criada.", nome));
                        }
                        Err(e) => ide.mostrar_falha(e),
                    },
                    cx,
                );
            }),
            window,
            cx,
        );
    }

    pub(super) fn enviar_tag(&mut self, nome: String, cx: &mut Context<Self>) {
        let Some(remoto) = self.remoto_das_tags() else {
            self.aviso(tr!("Este repositório não tem remoto. Adicione um em Remotos… (o “…” do topo do painel do git).").into());
            cx.notify();
            return;
        };
        let (n2, r2) = (nome.clone(), remoto.clone());
        self.operar(
            trf!("Enviando a tag {nome}…", nome),
            move |raiz| gr::enviar_tag(raiz, &r2, &n2),
            move |ide, r, _| match r {
                Ok(()) => ide.nota(trf!("Tag {nome} enviada para {remoto}.", nome, remoto)),
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// Apagar pergunta antes: só a daqui, ou a daqui e a do remoto.
    pub(super) fn pedir_apagar_tag(&mut self, nome: String, cx: &mut Context<Self>) {
        self.menu = None;
        let remoto = self.remoto_das_tags();
        let n1 = nome.clone();
        let outra: Option<(String, AcaoConfirmada)> = remoto.clone().map(|r| {
            let n2 = nome.clone();
            let rotulo = trf!("Apagar daqui e de {remoto}", remoto = r);
            let acao: AcaoConfirmada = Rc::new(move |ide: &mut Ide, cx: &mut Context<Ide>| ide.apagar_tag(n2.clone(), Some(r.clone()), cx));
            (rotulo, acao)
        });
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Apagar a tag {nome}?", nome),
            texto: tr!("Apagar daqui tira só a tag deste repositório (os commits ficam). Apagar do remoto a tira para todo mundo (git push --delete).").into(),
            botao: tr!("Apagar só daqui").into(),
            acao: Rc::new(move |ide, cx| ide.apagar_tag(n1.clone(), None, cx)),
            outra,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    fn apagar_tag(&mut self, nome: String, remoto: Option<String>, cx: &mut Context<Self>) {
        let n2 = nome.clone();
        self.operar(
            trf!("Apagando a tag {nome}…", nome),
            move |raiz| {
                if let Some(r) = &remoto {
                    gr::apagar_tag_remota(raiz, r, &n2)?;
                }
                gr::apagar_tag(raiz, &n2)
            },
            move |ide, r, _| match r {
                Ok(()) => ide.nota(trf!("Tag {nome} apagada.", nome)),
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    pub(super) fn menu_tag(&mut self, tag: Tag, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let (f1, f2, f3) = (fraca.clone(), fraca.clone(), fraca);
        let (n1, n2, n3) = (tag.nome.clone(), tag.nome.clone(), tag.nome.clone());
        let ocupado = self.gp.ocupado.is_some();
        let remoto = self.remoto_das_tags();
        let enviar = match &remoto {
            Some(r) => trf!("Enviar para {remoto}", remoto = r),
            None => tr!("Enviar (sem remoto)").into(),
        };
        self.menu = Some(Menu::novo(
            x,
            y,
            vec![
                ItemMenu::novo(enviar, move |_, cx| {
                    let _ = f1.update(cx, |ide: &mut Ide, cx| ide.enviar_tag(n1.clone(), cx));
                })
                .desativado(ocupado || remoto.is_none()),
                ItemMenu::novo(tr!("Copiar o nome"), move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(n2.clone()));
                    let _ = f2.update(cx, |ide: &mut Ide, cx| {
                        ide.nota(trf!("Copiado: {nome}", nome = n2.clone()));
                        cx.notify();
                    });
                }),
                ItemMenu::Sep,
                ItemMenu::novo(tr!("Apagar…"), move |_, cx| {
                    let _ = f3.update(cx, |ide: &mut Ide, cx| ide.pedir_apagar_tag(n3.clone(), cx));
                })
                .desativado(ocupado),
            ],
        ));
        cx.notify();
    }

    /// A seção "Tags (N)" do Histórico.
    pub(super) fn tags_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let tags = self.gp.extra.tags.clone();
        let n = tags.as_ref().map(|v| v.len().to_string()).unwrap_or_else(|| "…".into());
        let abertas = self.gp.extra.tags_abertas;
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        div()
            .mx(px(8.))
            .mb(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(t.linha_forte)
            .child(
                div()
                    .id("git-tags")
                    .debug_selector(|| "git-tags".into())
                    .px(px(10.))
                    .py(px(6.))
                    .text_color(t.apagado)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.gp.extra.tags_abertas = !this.gp.extra.tags_abertas;
                        cx.notify();
                    }))
                    .child(format!("{} {}", if abertas { "▾" } else { "▸" }, trf!("Tags ({n})", n))),
            )
            .when(abertas, |d| {
                let tags = tags.unwrap_or_default();
                d.when(tags.is_empty(), |d| d.child(div().px(px(10.)).pb(px(6.)).text_size(pequeno).text_color(t.apagado).child(tr!("Nenhuma tag. Crie uma pelo botão direito num commit."))))
                    .children(tags.into_iter().map(|tag| {
                        let t2 = tag.clone();
                        let sel = format!("tag:{}", tag.nome);
                        let curto: String = tag.alvo.chars().take(8).collect();
                        let detalhe = if tag.anotada && !tag.assunto.is_empty() { format!("{curto} · {} · {}", tag.assunto, quando(tag.em)) } else { format!("{curto} · {}", quando(tag.em)) };
                        div()
                            .id(SharedString::from(format!("tag:{}", tag.nome)))
                            .debug_selector(move || sel.clone())
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(10.))
                            .py(px(3.))
                            .text_size(px(t.fontes.ui_tamanho * 0.875))
                            .hover(|d| d.bg(t.hover))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                    this.menu_tag(t2.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx);
                                    cx.stop_propagation();
                                }),
                            )
                            .child(svg().path("icons/tag.svg").flex_none().size(px(12.)).text_color(t.apagado))
                            .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_color(t.texto).child(tag.nome.clone())).child(div().truncate().text_size(pequeno).text_color(t.apagado).child(detalhe)))
                    }))
            })
            .into_any_element()
    }
}
