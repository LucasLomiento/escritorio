//! Os trechos na aba de diferença de um arquivo alterado (`ide::git_trechos`): em cima do diff, a lista dos trechos
//! ainda fora do commit (Incluir no commit · Descartar, que pergunta antes) e dos já incluídos (Tirar do commit), como
//! o "Stage/Unstage/Revert Selected Ranges" do VS Code. Recolhe num clique no título.

use super::*;
use crate::ide::git_trechos::{self, Acao, Diferencas};

impl Ide {
    /// Lê os trechos do arquivo (numa thread) para a aba de diferença dele.
    pub(super) fn carregar_trechos(&mut self, caminho: &str, cx: &mut Context<Self>) {
        let (raiz, c) = (self.raiz.clone(), caminho.to_string());
        cx.spawn(async move |this, cx| {
            let c2 = c.clone();
            let r = cx.background_executor().spawn(async move { git_trechos::do_arquivo(&raiz, &c2) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                ide.trechos.insert(c, r);
                cx.notify();
            });
        })
        .detach();
    }

    /// Inclui, tira ou descarta o trecho `k` (dos do disco ou dos preparados).
    pub(super) fn aplicar_trecho(&mut self, caminho: &str, preparado: bool, k: usize, acao: Acao, cx: &mut Context<Self>) {
        let Some((disco, indice)) = self.trechos.get(caminho) else { return };
        let d: Diferencas = if preparado { indice.clone() } else { disco.clone() };
        let Some(t) = d.trechos.get(k).cloned() else { return };
        let (raiz, c) = (self.raiz.clone(), caminho.to_string());
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { git_trechos::aplicar(&raiz, &d, &t, acao) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if let Err(e) = r {
                    ide.aviso(trf!("O git não aplicou o trecho: {e}", e = e.titulo()));
                }
                ide.carregar_trechos(&c, cx);
                ide.reler_git(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// "Descartar" pergunta antes (o trecho some do disco; o editor aberto recarrega).
    fn pedir_descartar_trecho(&mut self, caminho: &str, k: usize, cx: &mut Context<Self>) {
        let c = caminho.to_string();
        self.confirmacao = Some(Confirmacao {
            titulo: tr!("Descartar este trecho?").into(),
            texto: trf!("A mudança volta a ser como está no último commit em {nome}. O resto do arquivo fica como está.", nome = nome_de(caminho)),
            botao: tr!("Descartar o trecho").into(),
            acao: Rc::new(move |ide, cx| ide.aplicar_trecho(&c, false, k, Acao::Descartar, cx)),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    /// A lista dos trechos em cima do diff do disco (só com algum trecho).
    pub(super) fn trechos_el(&self, a: &Aba, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !matches!(&a.diff, Some((None, _))) {
            return None;
        }
        let (disco, indice) = self.trechos.get(&a.caminho)?;
        let n = disco.trechos.len() + indice.trechos.len();
        if n == 0 {
            return None;
        }
        let aberto = self.trechos_abertos;
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let botao = |id: String, rotulo: &'static str| {
            let sel = id.clone();
            div()
                .id(SharedString::from(id))
                .debug_selector(move || sel.clone())
                .flex_none()
                .px(px(7.))
                .py(px(1.))
                .rounded(px(4.))
                .bg(t.el_fundo)
                .hover(|d| d.bg(t.el_hover).text_color(t.texto))
                .child(rotulo)
        };
        let mut linhas: Vec<AnyElement> = Vec::new();
        for (preparado, d) in [(false, disco), (true, indice)] {
            for (k, tr) in d.trechos.iter().enumerate() {
                let c = a.caminho.clone();
                let mut linha = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(2.))
                    .child(div().flex_none().w(px(8.)).h(px(8.)).rounded_full().bg(if preparado { t.sucesso } else { t.vc_modificado }))
                    .child(div().flex_none().text_color(t.texto).child(trf!("Linha {n}", n = tr.inicio)))
                    .child(div().flex_none().text_color(t.vc_criado).child(format!("+{}", tr.mais)))
                    .child(div().flex_none().text_color(t.vc_apagado).child(format!("−{}", tr.menos)))
                    .child(div().flex_1().min_w_0().truncate().font_family(SharedString::from(t.fontes.editor.clone())).text_color(t.apagado).child(tr.amostra()));
                if preparado {
                    let c1 = c.clone();
                    linha = linha.child(div().flex_none().text_color(t.apagado).child(tr!("no commit"))).child(
                        botao(format!("trecho-tirar:{k}"), tr!("Tirar do commit")).on_click(cx.listener(move |this, _, _, cx| this.aplicar_trecho(&c1, true, k, Acao::Tirar, cx))),
                    );
                } else {
                    let (c1, c2) = (c.clone(), c.clone());
                    linha = linha
                        .child(botao(format!("trecho-incluir:{k}"), tr!("Incluir no commit")).on_click(cx.listener(move |this, _, _, cx| this.aplicar_trecho(&c1, false, k, Acao::Incluir, cx))))
                        .child(botao(format!("trecho-descartar:{k}"), tr!("Descartar")).on_click(cx.listener(move |this, _, _, cx| this.pedir_descartar_trecho(&c2, k, cx))));
                }
                linhas.push(linha.into_any_element());
            }
        }
        Some(
            div()
                .id("ide-trechos")
                .debug_selector(|| "ide-trechos".into())
                .flex_none()
                .flex()
                .flex_col()
                .border_b_1()
                .border_color(t.linha)
                .text_size(pequeno)
                .font_family(SharedString::from(t.fontes.ui.clone()))
                .child(
                    div()
                        .id("ide-trechos-titulo")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .py(px(3.))
                        .text_color(t.apagado)
                        .hover(|d| d.text_color(t.texto))
                        .child(gpui::svg().path(if aberto { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }).size(px(12.)).text_color(t.apagado))
                        .child(trn!(n, "{n} trecho: inclua no commit só o que quiser", "{n} trechos: inclua no commit só os que quiser"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.trechos_abertos = !this.trechos_abertos;
                            cx.notify();
                        })),
                )
                .when(aberto, |d| d.child(div().id("ide-trechos-lista").max_h(px(150.)).overflow_y_scroll().pb(px(4.)).children(linhas)))
                .into_any_element(),
        )
    }
}
