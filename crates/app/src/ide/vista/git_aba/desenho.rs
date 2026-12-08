//! O desenho da aba Git (`git_aba.rs`): a barra (os modos, a busca, todas as branches ou só a atual), os avisos (a
//! operação em andamento, o erro, o merge ou rebase parado, o "Desfazer"), o grafo (lista virtual, com as linhas das
//! branches pintadas linha a linha), o commit aberto à direita, a comparação, o histórico do arquivo, o blame e a caixa
//! de editar a mensagem.

use super::*;
use gpui::{canvas, quad, uniform_list, BorderStyle, Bounds, ContentMask, PathBuilder, Pixels};
use gpui_kit::component::input::Textarea;

/// A altura de uma linha do grafo (a lista é virtual: todas iguais).
const ALTURA: f32 = 26.;
/// A largura de cada coluna das linhas das branches.
const COLUNA: f32 = 14.;
/// Colunas desenhadas, no máximo (as de fora ficam cortadas).
const MAX_COLUNAS: usize = 20;
const MARGEM_GRAFO: f32 = 6.;
const ALTURA_BLAME: f32 = 20.;

fn ico(nome: &str) -> gpui::Svg {
    svg().path(SharedString::from(format!("icons/{nome}.svg")))
}

fn botao(id: impl Into<gpui::ElementId>, t: &Tema) -> gpui::Stateful<gpui::Div> {
    let (hover, fundo) = (t.el_hover, t.el_fundo);
    div().id(id).flex_none().flex().items_center().justify_center().gap(px(6.)).px(px(10.)).py(px(4.)).rounded(px(6.)).bg(fundo).hover(move |d| d.bg(hover))
}

/// As cores das linhas das branches (uma por branch, em rodízio).
fn cores_dos_trilhos(t: &Tema) -> Rc<Vec<gpui::Hsla>> {
    let l = if t.escuro { 0.62 } else { 0.45 };
    Rc::new([0.58, 0.33, 0.08, 0.83, 0.5, 0.0, 0.15, 0.7, 0.42, 0.92].iter().map(|h| gpui::hsla(*h, 0.65, l, 1.)).collect())
}

fn cor_do_tipo(t: &Tema, tipo: TipoGit) -> gpui::Hsla {
    match tipo {
        TipoGit::Modificado | TipoGit::Renomeado | TipoGit::Transformado => t.vc_modificado,
        TipoGit::Adicionado | TipoGit::Novo => t.vc_criado,
        TipoGit::Apagado => t.vc_apagado,
        TipoGit::Conflito => t.vc_conflito,
    }
}

/// Um traço entre duas colunas (reto ou em curva).
fn tracar(window: &mut Window, x0: Pixels, y0: Pixels, x1: Pixels, y1: Pixels, cor: gpui::Hsla) {
    let mut p = PathBuilder::stroke(px(1.6));
    p.move_to(point(x0, y0));
    if x0 == x1 {
        p.line_to(point(x1, y1));
    } else {
        let ym = (y0 + y1) / 2.;
        p.cubic_bezier_to(point(x1, y1), point(x0, ym), point(x1, ym));
    }
    if let Ok(path) = p.build() {
        window.paint_path(path, cor);
    }
}

/// As linhas das branches de uma linha do grafo e a bolinha do commit (vazada no merge).
fn trilhos_el(l: LinhaGrafo, largura: f32, cores: Rc<Vec<gpui::Hsla>>, merge: bool, fundo: gpui::Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                let x = |k: usize| b.origin.x + px(MARGEM_GRAFO + COLUNA * k as f32 + COLUNA / 2.);
                let (topo, meio, base) = (b.origin.y, b.origin.y + b.size.height / 2., b.origin.y + b.size.height);
                let cor = |c: usize| cores[c % cores.len()];
                for &(de, para, c) in &l.cima {
                    tracar(window, x(de), topo, x(para), meio, cor(c));
                }
                for &(de, para, c) in &l.baixo {
                    tracar(window, x(de), meio, x(para), base, cor(c));
                }
                let r = px(4.5);
                let centro = point(x(l.no), meio);
                let caixa = Bounds::new(point(centro.x - r, centro.y - r), gpui::size(r * 2., r * 2.));
                window.paint_quad(quad(caixa, r, if merge { fundo } else { cor(l.cor) }, px(2.), cor(l.cor), BorderStyle::Solid));
            });
        },
    )
    .flex_none()
    .w(px(largura))
    .h_full()
}

impl Ide {
    /// A aba inteira.
    pub(in crate::ide::vista) fn git_aba_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        if self.git.is_none() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(40.))
                .text_color(t.apagado)
                .child(if self.git_lido { tr!("Esta pasta não é um repositório git.") } else { "…" })
                .into_any_element();
        }
        let corpo = match self.ga.modo {
            Modo::Grafo => self.ga_grafo_el(t, cx),
            Modo::Comparar => self.ga_comparar_el(t, cx),
            Modo::Arquivo => self.ga_arquivo_el(t, cx),
            Modo::Blame => self.ga_blame_el(t, cx),
        };
        div()
            .id("git-aba")
            .debug_selector(|| "git-aba".into())
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(t.fontes.ui_tamanho * 0.875))
            .child(self.ga_barra_el(t, cx))
            .children(self.ga_avisos_el(t, cx))
            .child(div().flex_1().min_h_0().flex().child(corpo))
            .into_any_element()
    }

    /// O botão do painel do git que abre a aba Git.
    pub(in crate::ide::vista) fn abrir_aba_git_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("git-abrir-aba")
            .debug_selector(|| "git-abrir-aba".into())
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(6.))
            .text_size(px(t.fontes.ui_tamanho * 0.8125))
            .text_color(t.apagado)
            .hover(|d| d.bg(t.hover).text_color(t.texto))
            .tooltip(crate::dica::dica(trf!("O histórico em grafo, comparar branches, o blame, juntar branches e reescrever commits ({tecla})", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::AbrirGit))))
            .on_click(cx.listener(|this, _, _, cx| this.abrir_aba_git(cx)))
            .child(ico("git-graph").flex_none().size(px(13.)).text_color(t.apagado))
            .child(tr!("Abrir o Git numa aba"))
            .into_any_element()
    }

    // ------------------------------------------------------------ a barra de cima

    fn ga_modo_el(&self, id: &'static str, icone: &str, rotulo: String, m: Modo, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let on = self.ga.modo == m;
        div()
            .id(id)
            .debug_selector(move || id.to_string())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(9.))
            .py(px(4.))
            .rounded(px(6.))
            .max_w(px(260.))
            .when(on, |d| d.bg(t.selecionado).text_color(t.texto))
            .when(!on, |d| d.text_color(t.apagado).hover(|d| d.bg(t.hover).text_color(t.texto)))
            .on_click(cx.listener(move |this, _, _, cx| this.ga_trocar_modo(m, cx)))
            .child(ico(icone).flex_none().size(px(13.)).text_color(if on { t.foco } else { t.apagado }))
            .child(div().min_w_0().truncate().child(rotulo))
            .into_any_element()
    }

    fn ga_barra_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let mut modos = vec![self.ga_modo_el("ga-modo-grafo", "git-graph", tr!("Histórico").into(), Modo::Grafo, t, cx), self.ga_modo_el("ga-modo-comparar", "git-compare", tr!("Comparar branches").into(), Modo::Comparar, t, cx)];
        if let Some(a) = &self.ga.arquivo {
            modos.push(self.ga_modo_el("ga-modo-arquivo", "file-clock", trf!("Histórico de {nome}", nome = nome_de(a)), Modo::Arquivo, t, cx));
        }
        if let Some(a) = &self.ga.blame_de {
            modos.push(self.ga_modo_el("ga-modo-blame", "user", trf!("Blame de {nome}", nome = nome_de(a)), Modo::Blame, t, cx));
        }
        let lado_a_lado = self.modo_diff == DiffMode::Split;
        let grafo = self.ga.modo == Modo::Grafo;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .py(px(5.))
            .border_b_1()
            .border_color(t.linha)
            .children(modos)
            .child(div().flex_1())
            .when(grafo, |d| {
                d.children(self.ga.campo_busca.as_ref().map(|c| div().w(px(280.)).flex_none().debug_selector(|| "ga-busca".into()).child(Input::new(c).with_size(Size::Small).cleanable(true))))
                    .child(
                        botao("ga-so-atual", t)
                            .debug_selector(|| "ga-so-atual".into())
                            .text_color(t.texto)
                            .tooltip(crate::dica::dica(if self.ga.so_atual { tr!("Mostrar os commits de todas as branches, das do remoto e das tags") } else { tr!("Mostrar só os commits da branch atual") }))
                            .on_click(cx.listener(|this, _, _, cx| this.ga_alternar_so_atual(cx)))
                            .child(ico("git-branch").size(px(13.)).text_color(t.apagado))
                            .child(if self.ga.so_atual { tr!("Só a atual") } else { tr!("Todas as branches") }),
                    )
                    .child(
                        botao("ga-reler", t)
                            .debug_selector(|| "ga-reler".into())
                            .tooltip(crate::dica::dica(tr!("Ler o histórico de novo")))
                            .on_click(cx.listener(|this, _, _, cx| this.ga_recarregar(cx)))
                            .child(ico("refresh-cw").size(px(13.)).text_color(t.apagado)),
                    )
            })
            .child(
                botao("ga-modo-diff", t)
                    .tooltip(crate::dica::dica(if lado_a_lado { tr!("Diff numa coluna") } else { tr!("Diff lado a lado") }))
                    .on_click(cx.listener(|this, _, _, cx| this.ga_trocar_modo_diff(cx)))
                    .child(ico(if lado_a_lado { "rows-2" } else { "columns-2" }).size(px(13.)).text_color(t.apagado)),
            )
            .into_any_element()
    }

    /// A operação em andamento, o erro, o merge ou rebase parado e o "Desfazer" da última reescrita.
    fn ga_avisos_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let g = self.git.clone()?;
        let info = self.gp.info.clone();
        let ocupado = self.ocupado_el(t);
        let erro = self.erro_git_el(t, cx);
        let operacao = self.operacao_el(t, &g, info.as_ref(), cx);
        let desfazer = self.ga_desfazer_visivel().map(|sha| {
            let branch = self.branch_atual().unwrap_or_default();
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .border_1()
                .border_color(t.linha_forte)
                .child(ico("undo-2").flex_none().size(px(13.)).text_color(t.apagado))
                .child(div().flex_1().min_w_0().truncate().text_color(t.texto).child(trf!("O histórico de {branch} foi reescrito. O de antes ({c}) continua guardado.", branch, c = curto(&sha))))
                .child(botao("ga-desfazer", t).debug_selector(|| "ga-desfazer".into()).text_color(t.texto).on_click(cx.listener(|this, _, _, cx| this.ga_pedir_desfazer(cx))).child(tr!("Desfazer")))
                .child(
                    div()
                        .id("ga-desfazer-fechar")
                        .flex_none()
                        .rounded(px(4.))
                        .hover(|d| d.bg(t.hover))
                        .tooltip(crate::dica::dica(tr!("Esconder (o de antes continua guardado)")))
                        .on_click(cx.listener(|this, _, _, cx| this.ga_fechar_desfazer(cx)))
                        .child(ico("x").size(px(13.)).text_color(t.apagado)),
                )
        });
        if ocupado.is_none() && erro.is_none() && operacao.is_none() && desfazer.is_none() {
            return None;
        }
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(10.))
                .py(px(6.))
                .border_b_1()
                .border_color(t.linha)
                .children(ocupado)
                .children(erro)
                .children(operacao)
                .children(desfazer)
                .into_any_element(),
        )
    }

    // ------------------------------------------------------------ o grafo

    fn ga_grafo_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let (lista, n, vazio): (AnyElement, usize, String) = match &self.ga.achados {
            Some(a) => (
                uniform_list("ga-achados", a.len(), cx.processor(|this: &mut Ide, faixa: std::ops::Range<usize>, _, cx| this.ga_linhas(faixa, true, cx))).track_scroll(&self.ga.rolagem).flex_1().min_h_0().into_any_element(),
                a.len(),
                if self.ga.buscando { "…".into() } else { tr!("Nenhum commit encontrado.").into() },
            ),
            None => (
                uniform_list("ga-grafo", self.ga.commits.len(), cx.processor(|this: &mut Ide, faixa: std::ops::Range<usize>, _, cx| this.ga_linhas(faixa, false, cx))).track_scroll(&self.ga.rolagem).flex_1().min_h_0().into_any_element(),
                self.ga.commits.len(),
                if self.ga.carregando { "…".into() } else if let Some(e) = &self.ga.erro { e.clone() } else { tr!("Nenhum commit ainda.").into() },
            ),
        };
        let rodape = match &self.ga.achados {
            Some(a) => trn!(a.len(), "{n} commit encontrado", "{n} commits encontrados"),
            None if self.ga.carregando => tr!("Carregando…").into(),
            None if self.ga.fim => trn!(self.ga.commits.len(), "{n} commit", "{n} commits"),
            None => trf!("{n} commits (role para carregar mais)", n = self.ga.commits.len()),
        };
        let esquerda = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when(n == 0, |d| d.child(div().flex_1().flex().items_center().justify_center().p(px(24.)).text_color(t.apagado).child(vazio)))
            .when(n > 0, |d| d.child(lista))
            .child(div().flex_none().px(px(10.)).py(px(3.)).border_t_1().border_color(t.linha).text_size(px(t.fontes.ui_tamanho * 0.75)).text_color(t.apagado).child(rodape));
        div().size_full().flex().child(esquerda).children(self.ga_detalhe_el(t, cx)).into_any_element()
    }

    /// As linhas visíveis do grafo (ou dos achados da busca, sem as linhas das branches). Perto do fim, pede o lote
    /// seguinte.
    fn ga_linhas(&mut self, faixa: std::ops::Range<usize>, achados: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = Tema::global(cx).clone();
        if !achados && faixa.end + 80 >= self.ga.commits.len() && !self.ga.fim && !self.ga.carregando {
            self.ga_mais(cx);
        }
        let cores = cores_dos_trilhos(&t);
        let largura = if achados { 0. } else { MARGEM_GRAFO * 2. + COLUNA * self.ga.colunas.clamp(1, MAX_COLUNAS) as f32 };
        let mut out = Vec::new();
        for ix in faixa {
            let c = if achados { self.ga.achados.as_ref().and_then(|a| a.get(ix)) } else { self.ga.commits.get(ix) };
            let Some(c) = c.cloned() else { break };
            let l = if achados { None } else { self.ga.linhas.get(ix).cloned() };
            out.push(self.ga_linha_el(ix, c, l, largura, &t, &cores, cx));
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn ga_linha_el(&self, ix: usize, c: CommitG, l: Option<LinhaGrafo>, largura: f32, t: &Tema, cores: &Rc<Vec<gpui::Hsla>>, cx: &mut Context<Self>) -> AnyElement {
        let sel = self.ga.sel.as_deref() == Some(c.sha.as_str());
        let alvo = cx.has_active_drag() && self.ga.alvo_arrasto.as_deref() == Some(c.sha.as_str());
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        let chips: Vec<AnyElement> = c.rotulos.iter().enumerate().map(|(k, r)| self.ga_chip_el(r, ix * 100 + k, t, cx)).collect();
        let (s1, s2, s3) = (c.sha.clone(), c.sha.clone(), c.sha.clone());
        let arrasto = ArrastoCommit { sha: c.sha.clone(), assunto: c.assunto.clone() };
        let c2 = c.clone();
        div()
            .id(("ga-commit", ix))
            .debug_selector(move || format!("ga-commit:{s3}"))
            .h(px(ALTURA))
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .pr(px(10.))
            .when(largura == 0., |d| d.pl(px(10.)))
            .when(sel, |d| d.bg(t.selecionado))
            .when(!sel, |d| d.hover(|d| d.bg(t.hover)))
            .when(alvo, |d| d.border_t_2().border_color(t.foco))
            .on_click(cx.listener(move |this, _, _, cx| this.ga_selecionar(s1.clone(), cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.ga_selecionar(c2.sha.clone(), cx);
                    this.ga_menu_commit(c2.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx);
                }),
            )
            // arrastar: até uma branch (cherry-pick) ou até outro commit da branch atual (reordenar)
            .on_drag(arrasto, |a, _, _, cx| cx.new(|_| crate::ide::FantasmaArquivo { nome: a.assunto.clone() }))
            .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<ArrastoCommit>, _, cx| {
                if ev.bounds.contains(&ev.event.position) && this.ga.alvo_arrasto.as_deref() != Some(s2.as_str()) {
                    this.ga.alvo_arrasto = Some(s2.clone());
                    cx.notify();
                }
            }))
            .on_drop({
                let alvo = c.sha.clone();
                cx.listener(move |this, a: &ArrastoCommit, _, cx| this.ga_soltar_no_commit(alvo.clone(), a, cx))
            })
            .children(l.map(|l| trilhos_el(l, largura, cores.clone(), c.eh_merge(), if sel { t.selecionado } else { t.janela })))
            .children(chips)
            .child(div().flex_1().min_w_0().truncate().text_color(if c.eh_merge() { t.apagado } else { t.texto }).child(c.assunto.clone()))
            .child(div().flex_none().w(px(140.)).truncate().text_size(pequeno).text_color(t.apagado).child(c.autor.clone()))
            .child(div().flex_none().w(px(84.)).truncate().text_size(pequeno).text_color(t.apagado).child(quando(c.em)))
            .child(div().flex_none().w(px(64.)).font_family(SharedString::from(t.fontes.editor.clone())).text_size(pequeno).text_color(t.apagado).child(c.curto()))
            .into_any_element()
    }

    /// Uma branch, tag ou o HEAD num commit: botão direito abre o menu (merge, squash, rebase, comparar); numa branch
    /// local, soltar um commit arrastado faz o cherry-pick nela.
    fn ga_chip_el(&self, r: &Rotulo, id: usize, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let (cor, icone) = match r {
            Rotulo::Head => (t.foco, "circle-dot"),
            Rotulo::Local(_, true) => (t.foco, "git-branch"),
            Rotulo::Local(_, false) => (t.vc_criado, "git-branch"),
            Rotulo::Remota(_) => (t.info, "cloud"),
            Rotulo::Tag(_) => (t.aviso, "tag"),
        };
        let nome = r.nome().to_string();
        let atual = matches!(r, Rotulo::Local(_, true));
        let local = matches!(r, Rotulo::Local(..));
        let alvo = local && cx.has_active_drag() && self.ga.alvo_arrasto.as_deref() == Some(nome.as_str());
        let r2 = r.clone();
        let (n1, n2, n3) = (nome.clone(), nome.clone(), nome.clone());
        div()
            .id(("ga-chip", id))
            .debug_selector(move || format!("ga-chip:{n3}"))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(3.))
            .px(px(5.))
            .h(px(18.))
            .max_w(px(170.))
            .rounded(px(4.))
            .border_1()
            .border_color(cor.opacity(if alvo { 1. } else { 0.55 }))
            .bg(cor.opacity(if alvo { 0.35 } else { 0.12 }))
            .text_size(px(t.fontes.ui_tamanho * 0.75))
            .text_color(t.texto)
            .when(atual, |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(local, |d| d.tooltip(crate::dica::dica(trf!("Arraste um commit até aqui para aplicá-lo em {nome} (cherry-pick). Botão direito: merge, squash, rebase, comparar.", nome = nome.clone()))))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.ga_menu_rotulo(r2.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx);
                }),
            )
            .when(local, |d| {
                d.on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<ArrastoCommit>, _, cx| {
                    if ev.bounds.contains(&ev.event.position) && this.ga.alvo_arrasto.as_deref() != Some(n1.as_str()) {
                        this.ga.alvo_arrasto = Some(n1.clone());
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(move |this, a: &ArrastoCommit, _, cx| {
                    cx.stop_propagation();
                    this.ga_soltar_na_branch(n2.clone(), a, cx);
                }))
            })
            .child(ico(icone).flex_none().size(px(11.)).text_color(cor))
            .child(div().min_w_0().truncate().child(nome))
            .into_any_element()
    }

    // ------------------------------------------------------------ o commit aberto

    fn ga_arquivos_el(&self, id: &'static str, arquivos: &[Mudanca], t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        div()
            .id(id)
            .flex_none()
            .max_h(px(180.))
            .overflow_y_scroll()
            .border_b_1()
            .border_color(t.linha)
            .py(px(2.))
            .children(arquivos.iter().enumerate().map(|(i, m)| {
                let c = m.caminho.clone();
                let (pasta, nome) = match m.caminho.rsplit_once('/') {
                    Some((p, n)) => (p.to_string(), n.to_string()),
                    None => (String::new(), m.caminho.clone()),
                };
                div()
                    .id((id, i))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(10.))
                    .h(px(22.))
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.ga_ir_ao_arquivo(c.clone(), cx)))
                    .child(div().flex_none().w(px(12.)).text_size(pequeno).text_color(cor_do_tipo(t, m.tipo)).child(m.tipo.letra()))
                    .child(div().flex_none().text_color(t.texto).child(nome))
                    .child(div().flex_1().min_w_0().truncate().text_size(pequeno).text_color(t.apagado).child(pasta))
                    .into_any_element()
            }))
            .into_any_element()
    }

    fn ga_diff_el(&self, diff: &DiffAberto, cabecalhos: bool, t: &Tema) -> AnyElement {
        match diff {
            DiffAberto::Pronto(st) => div()
                .flex_1()
                .min_h_0()
                .font_family(SharedString::from(t.fontes.editor.clone()))
                .text_size(px(t.fontes.editor_tamanho))
                .child(Diff::new(st).line_number(true).syntax_highlight(true).header_visible(cabecalhos).change_background(true).hunk_separator(gpui_kit::component::diff::DiffHunkSeparator::Simple))
                .into_any_element(),
            DiffAberto::Aviso(m) => div().flex_1().flex().items_center().justify_center().p(px(24.)).text_color(t.apagado).text_center().child(m.clone()).into_any_element(),
        }
    }

    /// O commit selecionado, à direita: o SHA, o autor, a data, os pais, a mensagem, os arquivos e o diff.
    fn ga_detalhe_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.ga.sel.as_ref()?;
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let conteudo: AnyElement = match &self.ga.detalhe {
            None => div().p(px(16.)).text_color(t.apagado).child("…").into_any_element(),
            Some((d, diff)) => {
                let sha = d.sha.clone();
                let pais: Vec<AnyElement> = d
                    .pais
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let p2 = p.clone();
                        div()
                            .id(("ga-pai", i))
                            .font_family(SharedString::from(t.fontes.editor.clone()))
                            .text_color(t.foco)
                            .hover(|d| d.underline())
                            .on_click(cx.listener(move |this, _, _, cx| this.ga_ir_ao_commit(p2.clone(), cx)))
                            .child(curto(p))
                            .into_any_element()
                    })
                    .collect();
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .px(px(10.))
                            .py(px(8.))
                            .border_b_1()
                            .border_color(t.linha)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().font_family(SharedString::from(t.fontes.editor.clone())).text_color(t.texto).child(curto(&d.sha)))
                                    .child(
                                        div()
                                            .id("ga-copiar-sha")
                                            .rounded(px(4.))
                                            .hover(|d| d.bg(t.hover))
                                            .tooltip(crate::dica::dica(tr!("Copiar SHA")))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(sha.clone()));
                                                this.nota(trf!("Copiado: {sha}", sha = sha.clone()));
                                                cx.notify();
                                            }))
                                            .child(ico("copy").size(px(13.)).text_color(t.apagado)),
                                    )
                                    .child(div().flex_1().min_w_0().truncate().text_size(pequeno).text_color(t.apagado).child(format!("{} <{}> · {}", d.autor, d.email, quando(d.em))))
                                    .child(
                                        div()
                                            .id("ga-fechar-detalhe")
                                            .debug_selector(|| "ga-fechar-detalhe".into())
                                            .rounded(px(4.))
                                            .hover(|d| d.bg(t.hover))
                                            .on_click(cx.listener(|this, _, _, cx| this.ga_fechar_detalhe(cx)))
                                            .child(ico("x").size(px(14.)).text_color(t.apagado)),
                                    ),
                            )
                            .when(!pais.is_empty(), |d| d.child(div().flex().gap(px(6.)).text_size(pequeno).text_color(t.apagado).child(if pais.len() > 1 { tr!("Pais:") } else { tr!("Pai:") }).children(pais)))
                            .child(div().id("ga-mensagem").debug_selector(|| "ga-mensagem".into()).max_h(px(150.)).overflow_y_scroll().text_color(t.texto).child(d.mensagem.clone())),
                    )
                    .child(div().flex_none().px(px(10.)).py(px(3.)).text_size(pequeno).text_color(t.apagado).child(trn!(d.arquivos.len(), "{n} arquivo", "{n} arquivos")))
                    .child(self.ga_arquivos_el("ga-arquivos", &d.arquivos, t, cx))
                    .child(self.ga_diff_el(diff, true, t))
                    .into_any_element()
            }
        };
        Some(div().id("ga-detalhe").debug_selector(|| "ga-detalhe".into()).w(gpui::relative(0.5)).flex_none().h_full().border_l_1().border_color(t.linha).flex().flex_col().child(conteudo).into_any_element())
    }

    // ------------------------------------------------------------ comparar

    /// O rótulo de uma branch pelo nome (para o menu do botão direito na comparação).
    fn ga_rotulo_da_branch(&self, nome: &str) -> Rotulo {
        match self.ga.branches.iter().find(|b| b.nome == nome) {
            Some(b) if b.remota => Rotulo::Remota(nome.to_string()),
            _ => Rotulo::Local(nome.to_string(), self.branch_atual().as_deref() == Some(nome)),
        }
    }

    fn ga_escolha_el(&self, lado: usize, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let nome = if lado == 0 { self.ga.cmp.0.clone() } else { self.ga.cmp.1.clone() };
        let rotulo = nome.as_deref().map(|n| self.ga_rotulo_da_branch(n));
        div()
            .id(("ga-escolher", lado))
            .debug_selector(move || format!("ga-escolher:{lado}"))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(t.linha_forte)
            .hover(|d| d.bg(t.hover))
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                let p = ev.position();
                this.ga_menu_escolher_branch(lado, f32::from(p.x), f32::from(p.y) + 12., cx);
            }))
            .when_some(rotulo, |d, r| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| this.ga_menu_rotulo(r.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx)),
                )
            })
            .child(ico("git-branch").size(px(13.)).text_color(t.apagado))
            .child(div().text_color(if nome.is_some() { t.texto } else { t.apagado }).child(nome.unwrap_or_else(|| tr!("Escolher a branch…").into())))
            .child(ico("chevron-down").size(px(13.)).text_color(t.apagado))
            .into_any_element()
    }

    fn ga_lista_de_commits_el(&self, id: &'static str, titulo: String, commits: &[CommitG], t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        div()
            .flex()
            .flex_col()
            .child(div().px(px(10.)).py(px(4.)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(titulo))
            .when(commits.is_empty(), |d| d.child(div().px(px(10.)).pb(px(6.)).text_color(t.apagado).child(tr!("Nenhum."))))
            .children(commits.iter().enumerate().map(|(i, c)| {
                let (s1, c2) = (c.sha.clone(), c.clone());
                div()
                    .id((id, i))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .h(px(24.))
                    .hover(|d| d.bg(t.hover))
                    .tooltip(crate::dica::dica(tr!("Clique para ver no histórico")))
                    .on_click(cx.listener(move |this, _, _, cx| this.ga_ir_ao_commit(s1.clone(), cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| this.ga_menu_commit(c2.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx)))
                    .child(div().flex_none().w(px(64.)).font_family(SharedString::from(t.fontes.editor.clone())).text_size(pequeno).text_color(t.apagado).child(c.curto()))
                    .child(div().flex_1().min_w_0().truncate().text_color(t.texto).child(c.assunto.clone()))
                    .child(div().flex_none().w(px(110.)).truncate().text_size(pequeno).text_color(t.apagado).child(c.autor.clone()))
                    .into_any_element()
            }))
            .into_any_element()
    }

    fn ga_comparar_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let topo = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(8.))
            .border_b_1()
            .border_color(t.linha)
            .child(self.ga_escolha_el(0, t, cx))
            .child(div().text_color(t.apagado).child("…"))
            .child(self.ga_escolha_el(1, t, cx))
            .child(
                botao("ga-inverter", t)
                    .tooltip(crate::dica::dica(tr!("Inverter as duas")))
                    .on_click(cx.listener(|this, _, _, cx| this.ga_inverter_comparacao(cx)))
                    .child(ico("arrow-left-right").size(px(13.)).text_color(t.apagado)),
            )
            .child(div().flex_1().min_w_0().truncate().text_size(px(t.fontes.ui_tamanho * 0.75)).text_color(t.apagado).child(tr!("Os commits que só uma tem e o que a segunda mudou desde que saiu da primeira (git diff a...b).")));
        let corpo: AnyElement = match &self.ga.comparacao {
            _ if self.ga.comparando => div().flex_1().flex().items_center().justify_center().text_color(t.apagado).child(tr!("Comparando…")).into_any_element(),
            None => div().flex_1().flex().items_center().justify_center().p(px(24.)).text_color(t.apagado).child(tr!("Escolha as duas branches para comparar.")).into_any_element(),
            Some(Err(e)) => div().flex_1().p(px(16.)).text_color(t.erro).child(e.clone()).into_any_element(),
            Some(Ok(c)) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .id("ga-cmp-commits")
                        .debug_selector(|| "ga-cmp-commits".into())
                        .w(gpui::relative(0.4))
                        .flex_none()
                        .h_full()
                        .overflow_y_scroll()
                        .border_r_1()
                        .border_color(t.linha)
                        .child(self.ga_lista_de_commits_el("ga-so-a", trf!("Só em {a} ({n})", a = c.a.clone(), n = c.dados.so_a.len()), &c.dados.so_a, t, cx))
                        .child(self.ga_lista_de_commits_el("ga-so-b", trf!("Só em {b} ({n})", b = c.b.clone(), n = c.dados.so_b.len()), &c.dados.so_b, t, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(div().flex_none().px(px(10.)).py(px(4.)).text_color(t.apagado).child(trf!("O que {b} mudou desde que saiu de {a}: {n}", b = c.b.clone(), a = c.a.clone(), n = trn!(c.dados.arquivos.len(), "{n} arquivo", "{n} arquivos"))))
                        .child(self.ga_arquivos_el("ga-cmp-arquivos", &c.dados.arquivos, t, cx))
                        .child(self.ga_diff_el(&c.diff, true, t)),
                )
                .into_any_element(),
        };
        div().size_full().flex().flex_col().child(topo).child(corpo).into_any_element()
    }

    // ------------------------------------------------------------ o histórico do arquivo

    fn ga_cabecalho_do_arquivo_el(&self, caminho: &str, icone: &str, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let (c1, c2, c3) = (caminho.to_string(), caminho.to_string(), caminho.to_string());
        let blame = self.ga.modo == Modo::Blame;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .border_b_1()
            .border_color(t.linha)
            .child(ico(icone).size(px(14.)).text_color(t.apagado))
            .child(div().flex_1().min_w_0().truncate().text_color(t.texto).child(caminho.to_string()))
            .child(
                botao("ga-arq-abrir", t).debug_selector(|| "ga-arq-abrir".into())
                    .text_color(t.texto)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.painel = Painel::Arquivos;
                        this.abrir_caminho(&c1, None, cx);
                    }))
                    .child(tr!("Abrir o arquivo")),
            )
            .child(if blame {
                botao("ga-arq-historico", t).debug_selector(|| "ga-arq-historico".into()).text_color(t.texto).on_click(cx.listener(move |this, _, _, cx| this.abrir_historico_do_arquivo(c2.clone(), cx))).child(tr!("Histórico do arquivo"))
            } else {
                botao("ga-arq-blame", t).debug_selector(|| "ga-arq-blame".into()).text_color(t.texto).on_click(cx.listener(move |this, _, _, cx| this.abrir_blame(c3.clone(), cx))).child(tr!("Blame"))
            })
            .into_any_element()
    }

    fn ga_arquivo_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let Some(caminho) = self.ga.arquivo.clone() else { return div().into_any_element() };
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        let lista: AnyElement = match &self.ga.versoes {
            None => div().p(px(16.)).text_color(t.apagado).child(tr!("Lendo o histórico…")).into_any_element(),
            Some(Err(e)) => div().p(px(16.)).text_color(t.erro).child(e.clone()).into_any_element(),
            Some(Ok(v)) if v.is_empty() => div().p(px(16.)).text_color(t.apagado).child(tr!("Este arquivo ainda não está em nenhum commit.")).into_any_element(),
            Some(Ok(v)) => div()
                .id("ga-versoes")
                .debug_selector(|| "ga-versoes".into())
                .size_full()
                .overflow_y_scroll()
                .children(v.iter().enumerate().map(|(i, x)| {
                    let on = self.ga.versao == Some(i);
                    let c2 = x.commit.clone();
                    let extra = match (&x.orig, x.tipo) {
                        (Some(o), _) => trf!("renomeado de {orig}", orig = o.clone()),
                        (None, TipoGit::Adicionado) => tr!("criado").into(),
                        (None, TipoGit::Apagado) => tr!("apagado").into(),
                        _ => String::new(),
                    };
                    div()
                        .id(("ga-versao", i))
                        .debug_selector(move || format!("ga-versao:{i}"))
                        .flex()
                        .flex_col()
                        .px(px(10.))
                        .py(px(5.))
                        .border_b_1()
                        .border_color(t.linha)
                        .when(on, |d| d.bg(t.selecionado))
                        .when(!on, |d| d.hover(|d| d.bg(t.hover)))
                        .on_click(cx.listener(move |this, _, _, cx| this.ga_ver_versao(i, cx)))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| this.ga_menu_commit(c2.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx)))
                        .child(div().truncate().text_color(t.texto).child(x.commit.assunto.clone()))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .text_size(pequeno)
                                .text_color(t.apagado)
                                .child(div().font_family(SharedString::from(t.fontes.editor.clone())).child(x.commit.curto()))
                                .child(div().min_w_0().truncate().child(x.commit.autor.clone()))
                                .child(div().flex_none().child(quando(x.commit.em)))
                                .when(!extra.is_empty(), |d| d.child(div().min_w_0().truncate().text_color(t.vc_modificado).child(extra))),
                        )
                        .into_any_element()
                }))
                .into_any_element(),
        };
        let diff: AnyElement = match &self.ga.versao_diff {
            None => div().flex_1().flex().items_center().justify_center().text_color(t.apagado).child(if self.ga.versao.is_some() { "…" } else { "" }).into_any_element(),
            Some((d, ra, rd)) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .when(!ra.is_empty() || !rd.is_empty(), |x| {
                    x.child(
                        div()
                            .flex()
                            .flex_none()
                            .px(px(12.))
                            .py(px(4.))
                            .border_b_1()
                            .border_color(t.linha)
                            .font_family(SharedString::from(t.fontes.editor.clone()))
                            .text_size(px(12.))
                            .text_color(t.apagado)
                            .child(div().flex_1().child(ra.clone()))
                            .child(div().flex_1().child(rd.clone())),
                    )
                })
                .child(self.ga_diff_el(d, false, t))
                .into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.ga_cabecalho_do_arquivo_el(&caminho, "file-clock", t, cx))
            .child(div().flex_1().min_h_0().flex().child(div().w(px(340.)).flex_none().h_full().border_r_1().border_color(t.linha).child(lista)).child(div().flex_1().min_w_0().h_full().flex().flex_col().child(diff)))
            .into_any_element()
    }

    // ------------------------------------------------------------ o blame

    fn ga_blame_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let Some(caminho) = self.ga.blame_de.clone() else { return div().into_any_element() };
        let corpo: AnyElement = match &self.ga.blame {
            None => div().p(px(16.)).text_color(t.apagado).child(tr!("Lendo quem mudou cada linha…")).into_any_element(),
            Some(Err(e)) => div().p(px(16.)).text_color(t.erro).child(e.clone()).into_any_element(),
            Some(Ok(l)) => uniform_list("ga-blame", l.len(), cx.processor(|this: &mut Ide, faixa: std::ops::Range<usize>, _, cx| this.ga_linhas_blame(faixa, cx)))
                .track_scroll(&self.ga.rolagem_blame)
                .flex_1()
                .min_h_0()
                .into_any_element(),
        };
        div().size_full().flex().flex_col().child(self.ga_cabecalho_do_arquivo_el(&caminho, "user", t, cx)).child(corpo).into_any_element()
    }

    fn ga_linhas_blame(&mut self, faixa: std::ops::Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = Tema::global(cx).clone();
        let Some(Ok(linhas)) = &self.ga.blame else { return Vec::new() };
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        let mono = SharedString::from(t.fontes.editor.clone());
        let mut out = Vec::new();
        for ix in faixa {
            let Some(l) = linhas.get(ix) else { break };
            // a anotação só na primeira linha de cada trecho do mesmo commit
            let primeira = ix == 0 || linhas.get(ix - 1).is_none_or(|a| a.sha != l.sha);
            let anotacao = if !primeira {
                String::new()
            } else if l.sem_commit() {
                tr!("Você, sem commit").into()
            } else {
                format!("{} {} · {}", curto(&l.sha), l.autor, quando(l.em))
            };
            let (sha, assunto, sem) = (l.sha.clone(), l.assunto.clone(), l.sem_commit());
            out.push(
                div()
                    .id(("ga-blame-linha", ix))
                    .debug_selector(move || format!("ga-blame:{ix}"))
                    .h(px(ALTURA_BLAME))
                    .w_full()
                    .flex()
                    .items_center()
                    .when(primeira && ix > 0, |d| d.border_t_1().border_color(t.linha))
                    .when(!sem, |d| d.hover(|d| d.bg(t.hover)).on_click(cx.listener(move |this, _, _, cx| this.ga_ir_ao_commit(sha.clone(), cx))))
                    .when(primeira && !sem, |d| d.tooltip(crate::dica::dica(assunto)))
                    .child(div().flex_none().w(px(260.)).px(px(8.)).truncate().text_size(pequeno).text_color(t.apagado).child(anotacao))
                    .child(div().flex_none().w(px(44.)).pr(px(8.)).text_right().font_family(mono.clone()).text_size(pequeno).text_color(t.editor.numero).child((ix + 1).to_string()))
                    .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().font_family(mono.clone()).text_size(px(t.fontes.editor_tamanho * 0.9)).text_color(t.texto).child(l.texto.replace('\t', "    ")))
                    .into_any_element(),
            );
        }
        out
    }

    // ------------------------------------------------------------ editar a mensagem

    /// A caixa de editar a mensagem de um commit (por cima de tudo, como a que pede um nome).
    pub(in crate::ide::vista) fn reword_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.ga.reword.as_ref()?;
        let (resumo, descricao) = (r.resumo.clone(), r.descricao.clone());
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.))
                .bg(gpui::rgba(0x00000033))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.ga_responder_reword(false, cx)))
                .child(
                    div()
                        .id("reword")
                        .debug_selector(|| "reword".into())
                        .w(px(480.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .p(px(16.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                            if e.keystroke.key == "escape" {
                                this.ga_responder_reword(false, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(trf!("Editar a mensagem de {c}", c = curto(&r.sha))))
                        .child(div().debug_selector(|| "reword-resumo".into()).child(Input::new(&resumo)))
                        .child(div().px(px(8.)).py(px(4.)).rounded(px(6.)).border_1().border_color(t.linha_forte).child(Textarea::new(&descricao).appearance(false).bordered(false)))
                        .child(div().text_size(px(t.fontes.ui_tamanho * 0.75)).text_color(t.apagado).child(tr!("O commit e os de cima ganham SHAs novos; “Desfazer” volta ao de antes.")))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .child(div().id("reword-nao").debug_selector(|| "reword-nao".into()).px(px(12.)).py(px(4.)).rounded(px(6.)).bg(t.el_fundo).hover(|d| d.bg(t.el_hover)).on_click(cx.listener(|this, _, _, cx| this.ga_responder_reword(false, cx))).child(tr!("Cancelar")))
                                .child(div().id("reword-sim").debug_selector(|| "reword-sim".into()).px(px(12.)).py(px(4.)).rounded(px(6.)).bg(t.el_fundo).text_color(t.texto).hover(|d| d.bg(t.el_hover)).on_click(cx.listener(|this, _, _, cx| this.ga_responder_reword(true, cx))).child(tr!("Salvar a mensagem"))),
                        ),
                )
                .into_any_element(),
        )
    }
}
