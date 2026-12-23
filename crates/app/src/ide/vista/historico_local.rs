//! O histórico local na IDE (`ide::historico_local`): cada Ctrl+S (e o salvar sozinho) e cada mudança que chega pelo
//! disco num arquivo aberto guarda uma versão; "Histórico local…" (o menu do arquivo na árvore, o do editor e o das
//! abas) lista as versões do arquivo, da mais nova para a mais velha. Clicar numa compara com o arquivo de agora (uma
//! aba de diferença); "Restaurar" põe o texto dela no editor (um Ctrl+Z desfaz) e salva.

use super::*;
use crate::ide::historico_local::{Entrada, Historico, Origem};

/// A lista aberta.
pub(super) struct Aberto {
    pub caminho: String,
    pub entradas: Vec<Entrada>,
    pub sel: usize,
    /// O foco já veio para a IDE (as teclas da lista chegam a ela mesmo depois de um clique fora do editor).
    pub focado: bool,
}

impl Ide {
    fn historico_ligado(&self, cx: &App) -> bool {
        crate::preferencias::Preferencias::global(cx).historico_local
    }

    /// Guarda uma versão de `caminho` (`antes`: o texto que o disco tinha, para a primeira versão).
    pub(super) fn guardar_versao(&self, caminho: &str, texto: &str, origem: Origem, antes: Option<&str>, cx: &App) {
        if !self.historico_ligado(cx) || caminho.is_empty() {
            return;
        }
        Historico::novo().registrar(self.lembrar.chave(), caminho, texto, origem, antes, crate::escritorio::agora_ms());
    }

    /// O arquivo mudou de lugar: o histórico vai junto.
    pub(super) fn mover_historico(&self, de: &str, para: &str) {
        Historico::novo().mover(self.lembrar.chave(), de, para);
    }

    /// "Histórico local…": a lista das versões do arquivo.
    pub(super) fn abrir_historico_local(&mut self, caminho: &str, cx: &mut Context<Self>) {
        self.menu = None;
        let entradas = Historico::novo().listar(self.lembrar.chave(), caminho);
        self.historico_aberto = Some(Aberto { caminho: caminho.to_string(), entradas, sel: 0, focado: false });
        cx.notify();
    }

    pub(super) fn fechar_historico_local(&mut self, cx: &mut Context<Self>) {
        self.historico_aberto = None;
        cx.notify();
    }

    /// O texto de agora do arquivo: o do editor aberto (com o que não foi salvo), senão o do disco.
    fn texto_de_agora(&self, caminho: &str, cx: &App) -> Option<String> {
        let aberto = self.abas.iter().find_map(|a| match &a.vista {
            Vista::Editor(ed) if a.diff.is_none() && a.caminho == caminho => Some(ed.read(cx).value().to_string()),
            _ => None,
        });
        aberto.or_else(|| match ler(&self.raiz, caminho) {
            Some(Conteudo::Texto(t)) => Some(t),
            _ => None,
        })
    }

    /// Compara a versão com o arquivo de agora, numa aba de diferença.
    pub(super) fn comparar_versao(&mut self, caminho: &str, e: &Entrada, cx: &mut Context<Self>) {
        let Some(velho) = Historico::novo().ler(self.lembrar.chave(), caminho, e.em) else {
            self.aviso(tr!("Essa versão não está mais no histórico.").into());
            cx.notify();
            return;
        };
        let agora = self.texto_de_agora(caminho, cx).unwrap_or_default();
        let rotulo = format!("{} · {}", e.origem.nome(), quando(e.em));
        let file = DiffFile::parse(&patch(caminho, &velho, &agora)).ok().and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)));
        let vista = match file {
            Some(f) => {
                let f = f.with_language(linguagem(caminho));
                let modo = self.modo_diff;
                let st = cx.new(|cx| DiffState::new([f], cx).with_mode(modo).with_context_lines(Some(3)).with_min_collapsed_lines(8));
                Vista::Diff(st, rotulo, tr!("Agora").into())
            }
            None => Vista::Aviso(tr!("Essa versão é igual ao arquivo de agora.").into()),
        };
        let id = format!("historico:{}:{caminho}", e.em);
        self.historico_aberto = None;
        if let Some(j) = self.abas.iter().position(|a| a.id == id) {
            self.abas[j].vista = vista;
            self.ativar_indice(j);
        } else {
            let mut aba = Aba::vazia(id, caminho.to_string());
            // como o "Comparar" do texto não salvo: não é lembrada nem relida do git
            aba.diff = Some((Some(nao_salvos::COMPARAR.into()), None));
            aba.vista = vista;
            self.empurrar_aba(aba);
        }
        cx.notify();
    }

    /// Restaura a versão: no editor aberto (um Ctrl+Z desfaz), e salva; com o arquivo fechado, direto no disco.
    pub(super) fn restaurar_versao(&mut self, caminho: &str, e: &Entrada, cx: &mut Context<Self>) {
        let Some(texto) = Historico::novo().ler(self.lembrar.chave(), caminho, e.em) else {
            self.aviso(tr!("Essa versão não está mais no histórico.").into());
            cx.notify();
            return;
        };
        self.historico_aberto = None;
        let aberta = self.abas.iter().position(|a| a.diff.is_none() && a.caminho == caminho && matches!(a.vista, Vista::Editor(_)));
        if let Some(i) = aberta {
            // o texto entra numa troca só (o desfazer volta ao de antes); o salvar vem no próximo desenho (precisa da
            // janela para trocar o texto)
            self.restaurar_pendente = Some((i, texto));
            cx.notify();
            return;
        }
        let versao = escrita::versao_no_disco(&self.raiz, caminho);
        match escrita::salvar(&self.raiz, caminho, &texto, versao.as_deref(), true) {
            Ok(_) => {
                self.guardar_versao(caminho, &texto, Origem::Restaurado, None, cx);
                self.reler_git(cx);
                self.nota(trf!("{nome} voltou à versão de {quando}.", nome = nome_de(caminho), quando = quando(e.em)));
            }
            Err(err) => self.aviso(trf!("Não restaurou {nome}: {e}", nome = nome_de(caminho), e = err)),
        }
        cx.notify();
    }

    /// Antes de desenhar: o texto restaurado entra no editor aberto e salva.
    pub(super) fn restaurar_o_pendente(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((i, texto)) = self.restaurar_pendente.take() else { return };
        let Some(a) = self.abas.get(i) else { return };
        let Vista::Editor(ed) = &a.vista else { return };
        let (ed, caminho) = (ed.clone(), a.caminho.clone());
        ed.update(cx, |e, cx| {
            let n = e.text().len();
            e.set_selected_range(0..n, cx);
            e.replace(texto.clone(), window, cx);
            e.set_selected_range(0..0, cx);
        });
        // o Change do editor marca a aba como suja antes de salvar
        if let Some(a) = self.abas.get_mut(i) {
            a.sujo = texto != a.texto_salvo;
        }
        // a versão entra como restaurada antes de salvar (o salvar não repete uma versão igual à última)
        self.guardar_versao(&caminho, &texto, Origem::Restaurado, None, cx);
        self.salvar_aba(i, true, cx);
        self.nota(trf!("{nome} voltou à versão escolhida (Ctrl+Z desfaz).", nome = nome_de(&caminho)));
        cx.notify();
    }

    pub(super) fn mover_historico_local(&mut self, passo: isize, cx: &mut Context<Self>) {
        if let Some(h) = self.historico_aberto.as_mut() {
            h.sel = (h.sel as isize + passo).clamp(0, h.entradas.len().saturating_sub(1) as isize) as usize;
        }
        cx.notify();
    }

    /// A lista das versões, por cima da IDE (como a busca rápida).
    pub(super) fn historico_local_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let h = self.historico_aberto.as_ref()?;
        let caminho = h.caminho.clone();
        let ligado = self.historico_ligado(cx);
        let linhas: Vec<AnyElement> = h
            .entradas
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let (e1, e2, c1, c2) = (e.clone(), e.clone(), caminho.clone(), caminho.clone());
                let icone = match e.origem {
                    Origem::Antes => "icons/clock.svg",
                    Origem::Salvo => "icons/save.svg",
                    Origem::Disco => "icons/hard-drive.svg",
                    Origem::Restaurado => "icons/undo-2.svg",
                };
                div()
                    .id(SharedString::from(format!("versao:{i}")))
                    .debug_selector(move || format!("versao:{i}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .when(i == h.sel, |d| d.bg(t.selecionado))
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.comparar_versao(&c1, &e1, cx)))
                    .child(gpui::svg().path(icone).flex_none().size(px(14.)).text_color(t.apagado))
                    .child(div().flex_none().text_color(t.texto).child(e.origem.nome()))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(t.fontes.ui_tamanho * 0.8125)).text_color(t.apagado).child(format!("{} · {}", quando(e.em), tamanho(e.tamanho as u64))))
                    .child(
                        div()
                            .id(SharedString::from(format!("restaurar:{i}")))
                            .debug_selector(move || format!("restaurar:{i}"))
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(t.el_fundo)
                            .hover(|d| d.bg(t.el_hover).text_color(t.texto))
                            .text_size(px(t.fontes.ui_tamanho * 0.8125))
                            .child(tr!("Restaurar"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.restaurar_versao(&c2, &e2, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        let vazio = linhas.is_empty();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.))
                .bg(gpui::rgba(0x00000033))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.fechar_historico_local(cx)))
                .child(
                    div()
                        .id("ide-historico-local")
                        .debug_selector(|| "ide-historico-local".into())
                        .w(px(620.))
                        .max_h(gpui::relative(0.7))
                        .flex()
                        .flex_col()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .px(px(14.))
                                .py(px(8.))
                                .border_b_1()
                                .border_color(t.linha)
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(gpui::svg().path("icons/file-clock.svg").size(px(15.)).text_color(t.apagado))
                                .child(div().text_color(t.texto).child(trf!("Histórico local de {nome}", nome = nome_de(&caminho))))
                                .child(div().flex_1())
                                .child(div().text_size(px(t.fontes.ui_tamanho * 0.8125)).text_color(t.apagado).child(tr!("Clique para comparar com o de agora"))),
                        )
                        .child(
                            div()
                                .id("ide-historico-lista")
                                .overflow_y_scroll()
                                .p(px(4.))
                                .when(vazio, |d| {
                                    let aviso = if ligado {
                                        tr!("Nenhuma versão guardada ainda: elas entram ao salvar o arquivo na IDE e quando ele muda no disco aberto aqui.")
                                    } else {
                                        tr!("O histórico local está desligado (Configurações > Editor).")
                                    };
                                    d.child(div().px(px(14.)).py(px(12.)).text_color(t.apagado).child(aviso))
                                })
                                .children(linhas),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Ide {
    /// "Histórico local…" para os menus de um arquivo.
    pub(super) fn item_historico_local(&self, caminho: &str, cx: &mut Context<Self>) -> crate::menu::ItemMenu {
        let (f, c) = (cx.entity().downgrade(), caminho.to_string());
        crate::menu::ItemMenu::novo(tr!("Histórico local…"), move |_, cx| {
            let _ = f.update(cx, |ide: &mut Ide, cx| ide.abrir_historico_local(&c, cx));
        })
        .dica(Some(tr!("As versões guardadas ao salvar e quando o arquivo mudou no disco (comparar, restaurar)").into()))
    }
}
