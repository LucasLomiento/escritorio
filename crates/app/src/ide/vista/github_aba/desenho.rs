//! O desenho da aba GitHub (`mod.rs`): o topo (o repositório, Pull requests e Issues, Atualizar, Abrir no GitHub), a
//! lista com os filtros à esquerda e o detalhe à direita; o aviso de instalar o `gh`; a lista de checks (também usada
//! no painel lateral).

use super::*;
use crate::ide::github::EstadoCheck;
use gpui::{percentage, Animation, AnimationExt, Transformation};
use gpui_kit::component::input::{Editor, Textarea};

pub(in crate::ide::vista) fn ico(nome: &str) -> gpui::Svg {
    svg().path(SharedString::from(format!("icons/{nome}.svg")))
}

pub(in crate::ide::vista) fn botao(id: impl Into<gpui::ElementId>, t: &Tema) -> gpui::Stateful<gpui::Div> {
    let (hover, fundo) = (t.el_hover, t.el_fundo);
    div().id(id).flex().flex_none().items_center().justify_center().gap(px(6.)).px(px(10.)).py(px(4.)).rounded(px(6.)).bg(fundo).hover(move |d| d.bg(hover))
}

/// "há 2 h" de uma data do GitHub (ISO 8601).
pub(in crate::ide::vista) fn quando_iso(s: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(s).map(|d| super::super::quando(d.timestamp_millis())).unwrap_or_default()
}

pub(in crate::ide::vista) fn girando(t: &Tema, id: &'static str) -> AnyElement {
    ico("loader-circle").flex_none().size(px(12.)).text_color(t.apagado).with_animation(id, Animation::new(Duration::from_secs(1)).repeat(), |s, d| s.with_transformation(Transformation::rotate(percentage(d)))).into_any_element()
}

/// O glifo e a cor de um estado de check: ✓, ✗ ou ●.
pub(in crate::ide::vista) fn glifo(e: Option<EstadoCheck>, t: &Tema) -> (&'static str, gpui::Hsla) {
    match e {
        Some(EstadoCheck::Passou) => ("✓", t.vc_criado),
        Some(EstadoCheck::Falhou) => ("✗", t.erro),
        Some(EstadoCheck::Pendente) => ("●", t.vc_modificado),
        Some(EstadoCheck::Cancelado) => ("⊘", t.apagado),
        Some(EstadoCheck::Pulado) => ("–", t.apagado),
        None => ("○", t.apagado),
    }
}

fn sel(s: String) -> impl Fn() -> String + 'static {
    move || s.clone()
}

impl Ide {
    /// O conteúdo de uma aba do GitHub.
    pub(in crate::ide::vista) fn github_aba_el(&self, c: &ConteudoGitHub, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        match c {
            ConteudoGitHub::Log(ed) => div()
                .id("gh-log")
                .debug_selector(|| "gh-log".into())
                .size_full()
                .font_family(SharedString::from(t.fontes.editor.clone()))
                .text_size(px(t.fontes.editor_tamanho))
                .child(Editor::new(ed).readonly(true).appearance(false).bordered(false).h_full())
                .into_any_element(),
            ConteudoGitHub::Painel => self.painel_github_el(t, cx),
        }
    }

    /// Sem o `gh`: o aviso e o link para instalar, e nada mais.
    pub(in crate::ide::vista) fn instalar_gh_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .p(px(24.))
            .text_color(t.apagado)
            .text_center()
            .child(ico("github").size(px(28.)).text_color(t.apagado))
            .child(div().text_color(t.texto).child(tr!("Instale o GitHub CLI (gh) para ver pull requests e issues")))
            .child(
                botao("gh-instalar", t)
                    .debug_selector(|| "gh-instalar".into())
                    .text_color(t.texto)
                    .on_click(cx.listener(|this, _, _, cx| this.abrir_no_navegador(gh::PAGINA_DO_GH, cx)))
                    .child(ico("external-link").size(px(13.)).text_color(t.texto))
                    .child("cli.github.com"),
            )
            .into_any_element()
    }

    fn painel_github_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        if matches!(self.gh.programa, Some(None)) {
            return div().size_full().flex().items_center().justify_center().child(self.instalar_gh_el(t, cx)).into_any_element();
        }
        let Some(repo) = self.repo_github().cloned() else {
            let texto = if self.gh.local.is_none() && self.git.is_none() { tr!("Esta pasta não é um repositório git.") } else { tr!("Este repositório não tem um remoto no github.com.") };
            return div().size_full().flex().items_center().justify_center().p(px(40.)).text_color(t.apagado).child(texto).into_any_element();
        };
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let secao = self.gh.secao;
        let aba_secao = |id: &'static str, rotulo: &'static str, s: Secao, cx: &mut Context<Self>| {
            let on = secao == s;
            div()
                .id(id)
                .debug_selector(move || id.into())
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .when(on, |d| d.bg(t.selecionado).text_color(t.texto))
                .when(!on, |d| d.text_color(t.apagado).hover(|d| d.bg(t.hover)))
                .on_click(cx.listener(move |this, _, _, cx| this.escolher_secao(s, cx)))
                .child(rotulo)
        };
        let url = repo.url();
        let topo = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .h(px(40.))
            .border_b_1()
            .border_color(t.linha)
            .child(ico("github").flex_none().size(px(15.)).text_color(t.texto))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(repo.completo()))
            .child(div().w(px(8.)))
            .child(aba_secao("gh-secao-prs", tr!("Pull requests"), Secao::Prs, cx))
            .child(aba_secao("gh-secao-issues", tr!("Issues"), Secao::Issues, cx))
            .child(div().flex_1())
            .children(self.gh.ocupado.clone().map(|o| div().flex().items_center().gap(px(6.)).min_w_0().text_size(pequeno).text_color(t.apagado).child(girando(t, "gh-ocupado")).child(div().truncate().child(o))))
            .child(
                botao("gh-atualizar", t)
                    .debug_selector(|| "gh-atualizar".into())
                    .text_color(t.texto)
                    .tooltip(crate::dica::dica(tr!("Busca de novo no GitHub (gh). Nada é buscado sozinho.")))
                    .on_click(cx.listener(|this, _, _, cx| this.atualizar_github(cx)))
                    .child(ico("refresh-cw").size(px(13.)).text_color(t.texto))
                    .child(tr!("Atualizar")),
            )
            .child(
                botao("gh-repo-site", t)
                    .text_color(t.texto)
                    .tooltip(crate::dica::dica(tr!("Abrir no GitHub")))
                    .on_click(cx.listener(move |this, _, _, cx| this.abrir_no_navegador(&url, cx)))
                    .child(ico("external-link").size(px(13.)).text_color(t.texto)),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.janela)
            .child(topo)
            .children(self.erro_gh_el(t, cx))
            .child(div().flex().flex_1().min_h_0().child(self.lista_gh_el(t, cx)).child(self.detalhe_gh_el(t, cx)))
            .into_any_element()
    }

    /// O erro da última ação: o título legível e a saída do `gh`.
    fn erro_gh_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let e = self.gh.erro.as_ref()?;
        Some(div().px(px(12.)).pt(px(8.)).child(erro_el(e, "gh-erro", t, Some(Box::new(cx.listener(|this, _, _, cx| {
            this.gh.erro = None;
            cx.notify();
        }))))).into_any_element())
    }

    /// A lista da esquerda: os filtros e os itens.
    fn lista_gh_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let chip = |id: String, rotulo: &'static str, on: bool| {
            let s = id.clone();
            div()
                .id(SharedString::from(id))
                .debug_selector(sel(s))
                .flex_none()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(10.))
                .border_1()
                .text_size(pequeno)
                .when(on, |d| d.border_color(t.foco).bg(t.foco.opacity(0.15)).text_color(t.texto))
                .when(!on, |d| d.border_color(t.linha_forte).text_color(t.apagado).hover(|d| d.bg(t.hover)))
                .child(rotulo)
        };
        let mut filtros = div().flex().flex_wrap().flex_none().gap(px(6.)).p(px(8.)).border_b_1().border_color(t.linha);
        let mut itens: Vec<AnyElement> = Vec::new();
        let carregando = |t: &Tema| div().flex().items_center().gap(px(6.)).p(px(12.)).text_color(t.apagado).child(girando(t, "gh-lista-girando")).child(tr!("Carregando…")).into_any_element();
        let vazio = |t: &Tema, s: &'static str| div().p(px(12.)).text_color(t.apagado).child(s).into_any_element();
        match self.gh.secao {
            Secao::Prs => {
                for f in FiltroPr::TODOS {
                    filtros = filtros.child(chip(format!("gh-filtro:{}", f.chave()), f.rotulo(), self.gh.filtro_pr == f).on_click(cx.listener(move |this, _, _, cx| this.escolher_filtro_pr(f, cx))));
                }
                match self.gh.prs.get(&self.gh.filtro_pr) {
                    None => itens.push(vazio(t, tr!("Clique em Atualizar para buscar."))),
                    Some(Carga::Carregando) => itens.push(carregando(t)),
                    Some(Carga::Erro(e)) => itens.push(div().p(px(8.)).child(erro_el(e, "gh-lista-erro", t, None)).into_any_element()),
                    Some(Carga::Pronto(v)) if v.is_empty() => itens.push(vazio(t, tr!("Nenhum pull request aqui."))),
                    Some(Carga::Pronto(v)) => {
                        for p in v {
                            itens.push(self.linha_pr_el(p, t, cx));
                        }
                    }
                }
            }
            Secao::Issues => {
                for f in FiltroIssue::TODOS {
                    filtros = filtros.child(chip(format!("gh-filtro:{}", f.chave()), f.rotulo(), self.gh.filtro_issue == f).on_click(cx.listener(move |this, _, _, cx| this.escolher_filtro_issue(f, cx))));
                }
                filtros = filtros.child(div().flex_1()).child(
                    botao("gh-nova-issue", t)
                        .debug_selector(|| "gh-nova-issue".into())
                        .py(px(2.))
                        .text_size(pequeno)
                        .text_color(t.texto)
                        .on_click(cx.listener(|this, _, _, cx| this.nova_issue(cx)))
                        .child(ico("plus").size(px(12.)).text_color(t.texto))
                        .child(tr!("Nova issue")),
                );
                match self.gh.issues.get(&self.gh.filtro_issue) {
                    None => itens.push(vazio(t, tr!("Clique em Atualizar para buscar."))),
                    Some(Carga::Carregando) => itens.push(carregando(t)),
                    Some(Carga::Erro(e)) => itens.push(div().p(px(8.)).child(erro_el(e, "gh-lista-erro", t, None)).into_any_element()),
                    Some(Carga::Pronto(v)) if v.is_empty() => itens.push(vazio(t, tr!("Nenhuma issue aqui."))),
                    Some(Carga::Pronto(v)) => {
                        for i in v {
                            itens.push(self.linha_issue_el(i, t, cx));
                        }
                    }
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(340.))
            .h_full()
            .border_r_1()
            .border_color(t.linha)
            .bg(t.painel)
            .child(filtros)
            .child(div().id("gh-lista").flex_1().min_h_0().overflow_y_scroll().pb(px(8.)).children(itens))
            .into_any_element()
    }

    fn linha_pr_el(&self, p: &Pr, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let n = p.numero;
        let on = self.gh.aberto == Some(Aberto::Pr(n));
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        let (icone, cor) = icone_do_pr(p, t);
        div()
            .id(SharedString::from(format!("gh-pr:{n}")))
            .debug_selector(sel(format!("gh-pr:{n}")))
            .flex()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .border_b_1()
            .border_color(t.linha)
            .when(on, |d| d.bg(t.selecionado))
            .when(!on, |d| d.hover(|d| d.bg(t.hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.abrir_pr(n, cx)))
            .child(ico(icone).flex_none().mt(px(2.)).size(px(14.)).text_color(cor))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_color(t.texto).child(p.titulo.clone()))
                    .child(div().truncate().text_size(pequeno).text_color(t.apagado).child(format!("#{n} · {} · {} → {} · {}", p.autor.login, p.branch, p.base, quando_iso(&p.atualizado)))),
            )
            .into_any_element()
    }

    fn linha_issue_el(&self, i: &Issue, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let n = i.numero;
        let on = self.gh.aberto == Some(Aberto::Issue(n));
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        let rotulos = i.rotulos.iter().map(|r| r.name.clone()).collect::<Vec<_>>().join(", ");
        div()
            .id(SharedString::from(format!("gh-issue:{n}")))
            .debug_selector(sel(format!("gh-issue:{n}")))
            .flex()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .border_b_1()
            .border_color(t.linha)
            .when(on, |d| d.bg(t.selecionado))
            .when(!on, |d| d.hover(|d| d.bg(t.hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.abrir_issue(n, cx)))
            .child(ico(if i.aberta() { "circle-dot" } else { "circle-check" }).flex_none().mt(px(2.)).size(px(14.)).text_color(if i.aberta() { t.vc_criado } else { t.apagado }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_color(t.texto).child(i.titulo.clone()))
                    .child(div().truncate().text_size(pequeno).text_color(t.apagado).child(format!("#{n} · {} · {}", i.autor.login, quando_iso(&i.atualizado))))
                    .when(!rotulos.is_empty(), |d| d.child(div().truncate().text_size(pequeno).text_color(t.destaque).child(rotulos))),
            )
            .into_any_element()
    }

    /// O detalhe à direita.
    fn detalhe_gh_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let caixa = div().flex().flex_col().flex_1().min_w_0().h_full();
        let centro = |s: String| div().size_full().flex().items_center().justify_center().p(px(24.)).text_color(t.apagado).child(s).into_any_element();
        let conteudo = match self.gh.aberto {
            None => centro(tr!("Escolha um pull request ou uma issue na lista.").into()),
            Some(Aberto::NovaIssue) => self.nova_issue_el(t, cx),
            Some(Aberto::Pr(n)) => match self.gh.pr.get(&n) {
                None | Some(Carga::Carregando) => div().flex().items_center().gap(px(6.)).p(px(16.)).text_color(t.apagado).child(girando(t, "gh-detalhe-girando")).child(tr!("Carregando…")).into_any_element(),
                Some(Carga::Erro(e)) => div().p(px(16.)).child(erro_el(e, "gh-detalhe-erro", t, None)).into_any_element(),
                Some(Carga::Pronto(p)) => self.pr_el(p, t, cx),
            },
            Some(Aberto::Issue(n)) => match self.gh.issue.get(&n) {
                None | Some(Carga::Carregando) => div().flex().items_center().gap(px(6.)).p(px(16.)).text_color(t.apagado).child(girando(t, "gh-detalhe-girando")).child(tr!("Carregando…")).into_any_element(),
                Some(Carga::Erro(e)) => div().p(px(16.)).child(erro_el(e, "gh-detalhe-erro", t, None)).into_any_element(),
                Some(Carga::Pronto(i)) => self.issue_el(i, t, cx),
            },
        };
        caixa.child(conteudo).into_any_element()
    }

    /// O detalhe de um pull request: o cabeçalho, as ações, as partes (conversa, arquivos, checks).
    fn pr_el(&self, p: &Pr, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let n = p.numero;
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let ocupado = self.gh.ocupado.is_some();
        let (estado, cor) = if p.mesclado() {
            (tr!("Mesclado"), t.destaque)
        } else if !p.aberto() {
            (tr!("Fechado"), t.erro)
        } else if p.rascunho {
            (tr!("Rascunho"), t.apagado)
        } else {
            (tr!("Aberto"), t.vc_criado)
        };
        let url = if p.url.is_empty() { self.repo_github().map(|r| r.url_pr(n)).unwrap_or_default() } else { p.url.clone() };
        let acao = |id: &'static str| botao(id, t).debug_selector(move || id.into()).text_color(t.texto).when(ocupado, |d| d.opacity(0.6));
        let mut acoes = div().flex().flex_wrap().gap(px(6.));
        acoes = acoes.child(acao("gh-checkout").when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.checkout_do_pr(n, cx)))).child(ico("git-branch").size(px(13.)).text_color(t.texto)).child(tr!("Trocar para esta branch")));
        acoes = acoes.child(acao("gh-abrir-site").on_click(cx.listener(move |this, _, _, cx| this.abrir_no_navegador(&url, cx))).child(ico("external-link").size(px(13.)).text_color(t.texto)).child(tr!("Abrir no GitHub")));
        if p.aberto() && p.rascunho {
            acoes = acoes.child(acao("gh-pronto").when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.marcar_pronto(n, cx)))).child(tr!("Marcar como pronto")));
        }
        if p.aberto() {
            acoes = acoes.child(
                acao("gh-merge")
                    .when(!ocupado, |d| {
                        d.on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            this.menu_merge(n, f32::from(ev.position.x), f32::from(ev.position.y), cx);
                            cx.stop_propagation();
                        }))
                    })
                    .child(ico("git-merge").size(px(13.)).text_color(t.texto))
                    .child(tr!("Merge…"))
                    .child(ico("chevron-down").size(px(12.)).text_color(t.texto)),
            );
            acoes = acoes.child(acao("gh-fechar").when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.fechar_ou_reabrir(TipoItem::Pr, n, true, cx)))).child(tr!("Fechar")));
        } else if !p.mesclado() {
            acoes = acoes.child(acao("gh-reabrir").when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.fechar_ou_reabrir(TipoItem::Pr, n, false, cx)))).child(tr!("Reabrir")));
        }
        let decisao = match p.decisao.as_str() {
            "APPROVED" => Some(tr!("Aprovado")),
            "CHANGES_REQUESTED" => Some(tr!("Mudanças pedidas")),
            "REVIEW_REQUIRED" => Some(tr!("Revisão pendente")),
            _ => None,
        };
        let cabeca = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(8.))
            .px(px(16.))
            .pt(px(14.))
            .pb(px(10.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(div().flex_1().min_w_0().text_size(px(t.fontes.ui_tamanho * 1.15)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(format!("{} #{n}", p.titulo)))
                    .child(div().flex_none().px(px(8.)).py(px(2.)).rounded(px(10.)).border_1().border_color(cor).text_size(pequeno).text_color(cor).child(estado)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .text_size(pequeno)
                    .text_color(t.apagado)
                    .child(trf!("{autor} quer juntar {branch} em {base}", autor = p.autor.login, branch = p.branch, base = p.base))
                    .child(div().text_color(t.vc_criado).child(format!("+{}", p.mais)))
                    .child(div().text_color(t.vc_apagado).child(format!("−{}", p.menos)))
                    .children(decisao.map(|d| div().text_color(t.texto).child(format!("· {d}"))))
                    .when(p.mesclavel == "CONFLICTING", |d| d.child(div().text_color(t.vc_conflito).child(tr!("· com conflitos")))),
            )
            .child(acoes);
        let parte = self.gh.parte;
        let n_checks = self.gh.checks_pr.get(&n).and_then(Carga::pronto).map(|v| v.len());
        let resumo_checks = self.gh.checks_pr.get(&n).and_then(Carga::pronto).and_then(|v| gh::resumo_checks(v));
        let aba_parte = |id: &'static str, rotulo: String, pp: ParteDoPr, cx: &mut Context<Self>| {
            let on = parte == pp;
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(6.))
                .border_b_2()
                .border_color(if on { t.foco } else { gpui::transparent_black() })
                .text_color(if on { t.texto } else { t.apagado })
                .hover(|d| d.text_color(t.texto))
                .on_click(cx.listener(move |this, _, _, cx| this.ver_parte_do_pr(pp, cx)))
                .child(rotulo)
        };
        let (g, cor_g) = glifo(resumo_checks, t);
        let partes = div()
            .flex()
            .flex_none()
            .px(px(8.))
            .border_b_1()
            .border_color(t.linha)
            .child(aba_parte("gh-parte:conversa", tr!("Conversa").into(), ParteDoPr::Conversa, cx))
            .child(aba_parte("gh-parte:arquivos", trf!("Arquivos mudados ({n})", n = p.arquivos), ParteDoPr::Arquivos, cx))
            .child(aba_parte("gh-parte:checks", match n_checks {
                Some(k) => trf!("Checks ({n})", n = k),
                None => tr!("Checks").into(),
            }, ParteDoPr::Checks, cx).when(resumo_checks.is_some(), |d| d.child(div().text_color(cor_g).child(g))));
        let corpo: AnyElement = match parte {
            ParteDoPr::Conversa => div().id("gh-conversa").flex_1().min_h_0().overflow_y_scroll().child(self.conversa_el(TipoItem::Pr, n, &p.autor.login, &p.criado, &p.corpo, &p.comentarios, &p.revisoes, t, cx)).into_any_element(),
            ParteDoPr::Arquivos => match self.gh.diff_pr.get(&n) {
                None | Some(Carga::Carregando) => div().flex().items_center().gap(px(6.)).p(px(16.)).text_color(t.apagado).child(girando(t, "gh-diff-girando")).child(tr!("Carregando…")).into_any_element(),
                Some(Carga::Erro(e)) => div().p(px(16.)).child(erro_el(e, "gh-diff-erro", t, None)).into_any_element(),
                Some(Carga::Pronto(st)) => div()
                    .debug_selector(|| "gh-diff".into())
                    .flex_1()
                    .min_h_0()
                    .font_family(SharedString::from(t.fontes.editor.clone()))
                    .text_size(px(t.fontes.editor_tamanho))
                    .child(Diff::new(st).line_number(true).syntax_highlight(true).header_visible(true).sticky_header(true).change_background(true).hunk_separator(gpui_kit::component::diff::DiffHunkSeparator::Simple))
                    .into_any_element(),
            },
            ParteDoPr::Checks => {
                let lista = match self.gh.checks_pr.get(&n) {
                    None | Some(Carga::Carregando) => div().flex().items_center().gap(px(6.)).p(px(16.)).text_color(t.apagado).child(girando(t, "gh-checks-girando")).child(tr!("Carregando…")).into_any_element(),
                    Some(Carga::Erro(e)) => div().p(px(16.)).child(erro_el(e, "gh-checks-erro", t, None)).into_any_element(),
                    Some(Carga::Pronto(v)) if v.is_empty() => div().p(px(16.)).text_color(t.apagado).child(tr!("Nenhum check neste pull request.")).into_any_element(),
                    Some(Carga::Pronto(v)) => self.checks_el(v, "pr", t, cx),
                };
                div().id("gh-checks-pr").flex_1().min_h_0().overflow_y_scroll().p(px(8.)).child(lista).into_any_element()
            }
        };
        div().size_full().flex().flex_col().child(cabeca).child(partes).child(corpo).into_any_element()
    }

    /// A conversa de um item: a descrição, as revisões e os comentários (por data) e a caixa de comentar.
    #[allow(clippy::too_many_arguments)]
    fn conversa_el(&self, tipo: TipoItem, n: u64, autor: &str, criado: &str, corpo: &str, comentarios: &[gh::Comentario], revisoes: &[gh::Revisao], t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let md = crate::conversa::CoresTerm::do_tema(t).md;
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let cartao = |cabeca: String, texto: &str, cor: gpui::Hsla| {
            div()
                .flex()
                .flex_col()
                .rounded(px(8.))
                .border_1()
                .border_color(t.linha_forte)
                .child(div().px(px(12.)).py(px(6.)).border_b_1().border_color(t.linha).bg(t.painel).text_size(pequeno).text_color(cor).child(cabeca))
                .child(
                    div()
                        .px(px(14.))
                        .py(px(10.))
                        .text_size(px(t.fontes.ui_tamanho))
                        .line_height(gpui::relative(1.5))
                        .child(if texto.trim().is_empty() { div().text_color(t.apagado).child(tr!("Sem descrição.")).into_any_element() } else { crate::markdown::render(texto, &md) }),
                )
                .into_any_element()
        };
        // as revisões e os comentários na ordem das datas
        let mut linha: Vec<(String, AnyElement)> = Vec::new();
        for r in revisoes.iter().filter(|r| r.estado != "PENDING") {
            let (acao, cor) = match r.estado.as_str() {
                "APPROVED" => (tr!("aprovou"), t.vc_criado),
                "CHANGES_REQUESTED" => (tr!("pediu mudanças"), t.erro),
                "DISMISSED" => (tr!("teve a revisão descartada"), t.apagado),
                _ => (tr!("revisou"), t.apagado),
            };
            let cabeca = format!("{} {acao} · {}", r.autor.login, quando_iso(&r.em));
            let el = if r.corpo.trim().is_empty() { div().px(px(4.)).text_size(pequeno).text_color(cor).child(cabeca).into_any_element() } else { cartao(cabeca, &r.corpo, cor) };
            linha.push((r.em.clone(), el));
        }
        for c in comentarios {
            linha.push((c.em.clone(), cartao(trf!("{autor} comentou · {quando}", autor = c.autor.login, quando = quando_iso(&c.em)), &c.corpo, t.apagado)));
        }
        linha.sort_by(|a, b| a.0.cmp(&b.0));
        let ocupado = self.gh.ocupado.is_some();
        let tem_texto = !self.texto_do_comentario(cx).trim().is_empty();
        let mut botoes = div().flex().flex_wrap().gap(px(6.)).justify_end();
        let b = |id: &'static str, ativo: bool| botao(id, t).debug_selector(move || id.into()).text_color(t.texto).when(!ativo || ocupado, |d| d.opacity(0.6));
        if tipo == TipoItem::Pr {
            botoes = botoes
                .child(b("gh-pedir-mudancas", tem_texto).when(tem_texto && !ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.revisar(n, TipoRevisao::PedirMudancas, cx)))).child(tr!("Pedir mudanças")))
                .child(b("gh-aprovar", true).when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.revisar(n, TipoRevisao::Aprovar, cx)))).child(ico("check").size(px(13.)).text_color(t.texto)).child(tr!("Aprovar")));
        }
        botoes = botoes.child(b("gh-comentar", tem_texto).when(tem_texto && !ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.comentar(tipo, n, cx)))).child(tr!("Comentar")));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .child(cartao(trf!("{autor} abriu {quando}", autor = autor, quando = quando_iso(criado)), corpo, t.apagado))
            .children(linha.into_iter().map(|(_, el)| el))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(self.gh.comentario.clone().map(|c| div().debug_selector(|| "gh-comentario".into()).px(px(8.)).py(px(4.)).rounded(px(6.)).border_1().border_color(t.linha_forte).child(Textarea::new(&c).appearance(false).bordered(false))))
                    .child(botoes),
            )
            .into_any_element()
    }

    /// O detalhe de uma issue.
    fn issue_el(&self, i: &Issue, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let n = i.numero;
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let ocupado = self.gh.ocupado.is_some();
        let (estado, cor) = if i.aberta() { (tr!("Aberta"), t.vc_criado) } else { (tr!("Fechada"), t.apagado) };
        let url = if i.url.is_empty() { self.repo_github().map(|r| r.url_issue(n)).unwrap_or_default() } else { i.url.clone() };
        let acao = |id: &'static str| botao(id, t).debug_selector(move || id.into()).text_color(t.texto).when(ocupado, |d| d.opacity(0.6));
        let titulo = i.titulo.clone();
        let aberta = i.aberta();
        let acoes = div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .child(acao("gh-trabalhar").tooltip(crate::dica::dica(trf!("Cria a branch {nome} e troca para ela", nome = gh::branch_da_issue(n, &i.titulo)))).when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.trabalhar_na_issue(n, titulo.clone(), cx)))).child(ico("git-branch").size(px(13.)).text_color(t.texto)).child(tr!("Trabalhar nesta issue")))
            .child(acao("gh-abrir-site").on_click(cx.listener(move |this, _, _, cx| this.abrir_no_navegador(&url, cx))).child(ico("external-link").size(px(13.)).text_color(t.texto)).child(tr!("Abrir no GitHub")))
            .child(if aberta {
                acao("gh-fechar").when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.fechar_ou_reabrir(TipoItem::Issue, n, true, cx)))).child(tr!("Fechar"))
            } else {
                acao("gh-reabrir").when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.fechar_ou_reabrir(TipoItem::Issue, n, false, cx)))).child(tr!("Reabrir"))
            });
        let rotulos = i.rotulos.iter().map(|r| r.name.clone()).collect::<Vec<_>>().join(", ");
        let responsaveis = i.responsaveis.iter().map(|r| r.login.clone()).collect::<Vec<_>>().join(", ");
        div()
            .id("gh-issue-detalhe")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .px(px(16.))
                    .pt(px(14.))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(10.))
                            .child(div().flex_1().min_w_0().text_size(px(t.fontes.ui_tamanho * 1.15)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(format!("{} #{n}", i.titulo)))
                            .child(div().flex_none().px(px(8.)).py(px(2.)).rounded(px(10.)).border_1().border_color(cor).text_size(pequeno).text_color(cor).child(estado)),
                    )
                    .when(!rotulos.is_empty(), |d| d.child(div().text_size(pequeno).text_color(t.destaque).child(trf!("Rótulos: {r}", r = rotulos))))
                    .when(!responsaveis.is_empty(), |d| d.child(div().text_size(pequeno).text_color(t.apagado).child(trf!("Responsáveis: {r}", r = responsaveis))))
                    .child(acoes),
            )
            .child(self.conversa_el(TipoItem::Issue, n, &i.autor.login, &i.criado, &i.corpo, &i.comentarios, &[], t, cx))
            .into_any_element()
    }

    /// O formulário da issue nova.
    fn nova_issue_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let Some(c) = &self.gh.nova_issue else { return div().into_any_element() };
        let ocupado = self.gh.ocupado.is_some();
        let pode = !ocupado && !c.titulo.read(cx).value().trim().is_empty();
        div()
            .id("gh-nova-issue-form")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(16.))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(tr!("Nova issue")))
            .child(div().debug_selector(|| "gh-issue-titulo".into()).child(Input::new(&c.titulo)))
            .child(div().debug_selector(|| "gh-issue-corpo".into()).px(px(8.)).py(px(4.)).rounded(px(6.)).border_1().border_color(t.linha_forte).child(Textarea::new(&c.corpo).appearance(false).bordered(false)))
            .child(div().debug_selector(|| "gh-issue-rotulos".into()).child(Input::new(&c.rotulos).with_size(Size::Small)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(botao("gh-issue-cancelar", t).text_color(t.texto).on_click(cx.listener(|this, _, _, cx| {
                        this.gh.aberto = None;
                        this.gh.nova_issue = None;
                        cx.notify();
                    })).child(tr!("Cancelar")))
                    .child(
                        botao("gh-criar-issue", t)
                            .debug_selector(|| "gh-criar-issue".into())
                            .bg(if pode { t.foco } else { t.el_fundo })
                            .text_color(if pode { gpui::white() } else { t.apagado })
                            .when(pode, |d| d.on_click(cx.listener(|this, _, _, cx| this.criar_issue(cx))))
                            .child(tr!("Criar issue")),
                    ),
            )
            .into_any_element()
    }

    /// Uma lista de checks com as ações: Abrir (no navegador), Ver o log da falha e Rodar de novo (só os do Actions).
    pub(in crate::ide::vista) fn checks_el(&self, checks: &[Check], onde: &'static str, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        let ocupado = self.gh.ocupado.is_some();
        div()
            .flex()
            .flex_col()
            .children(checks.iter().enumerate().map(|(i, c)| {
                let (g, cor) = glifo(Some(c.estado), t);
                let falhou = c.estado == EstadoCheck::Falhou;
                let link = c.link.clone();
                let (nome1, nome2) = (c.nome.clone(), c.nome.clone());
                let link_el = |id: String, rotulo: &'static str| {
                    let s = id.clone();
                    div().id(SharedString::from(id)).debug_selector(sel(s)).text_color(t.foco).hover(|d| d.underline()).child(rotulo)
                };
                let mut acoes = div().flex().flex_wrap().gap(px(10.)).text_size(pequeno);
                if !link.is_empty() {
                    acoes = acoes.child(link_el(format!("gh-check-abrir:{onde}:{i}"), tr!("Abrir")).on_click(cx.listener(move |this, _, _, cx| this.abrir_no_navegador(&link, cx))));
                }
                if let Some(run) = c.run {
                    if falhou {
                        acoes = acoes.child(link_el(format!("gh-check-log:{onde}:{i}"), tr!("Ver o log da falha")).when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.ver_log_da_falha(run, nome1.clone(), cx)))));
                    }
                    if c.estado != EstadoCheck::Pendente {
                        acoes = acoes.child(link_el(format!("gh-check-rodar:{onde}:{i}"), tr!("Rodar de novo")).when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.pedir_rodar_de_novo(run, nome2.clone(), falhou, cx)))));
                    }
                }
                div()
                    .flex()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(5.))
                    .border_b_1()
                    .border_color(t.linha)
                    .child(div().flex_none().w(px(14.)).text_color(cor).font_weight(FontWeight::BOLD).child(g))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().truncate().text_color(t.texto).child(c.nome.clone()))
                            .when(!c.descricao.is_empty(), |d| d.child(div().truncate().text_size(pequeno).text_color(t.apagado).child(c.descricao.clone())))
                            .child(acoes),
                    )
            }))
            .into_any_element()
    }
}

/// O ícone e a cor de um pull request na lista.
fn icone_do_pr(p: &Pr, t: &Tema) -> (&'static str, gpui::Hsla) {
    if p.mesclado() {
        ("git-merge", t.destaque)
    } else if !p.aberto() {
        ("git-pull-request-closed", t.erro)
    } else if p.rascunho {
        ("git-pull-request-draft", t.apagado)
    } else {
        ("git-pull-request", t.vc_criado)
    }
}

/// O que o × de um erro faz.
pub(in crate::ide::vista) type Fechar = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static>;

/// Um erro do `gh`: o título legível e a saída (rolável), com o × quando dá para fechar.
pub(in crate::ide::vista) fn erro_el(e: &FalhaGh, id: &'static str, t: &Tema, fechar: Option<Fechar>) -> AnyElement {
    let (titulo, saida) = titulo_e_saida(e);
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(8.))
        .rounded(px(6.))
        .border_1()
        .border_color(t.erro.opacity(0.6))
        .bg(t.erro.opacity(0.08))
        .text_size(px(t.fontes.ui_tamanho * 0.8125))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(6.))
                .child(ico("triangle-alert").flex_none().mt(px(2.)).size(px(13.)).text_color(t.erro))
                .child(div().flex_1().min_w_0().text_color(t.texto).child(titulo))
                .children(fechar.map(|f| div().id("gh-erro-fechar").flex_none().rounded(px(4.)).hover(|d| d.bg(t.hover)).on_click(f).child(ico("x").size(px(13.)).text_color(t.apagado)))),
        )
        .when(!saida.is_empty(), |d| {
            d.child(
                div()
                    .id("gh-erro-saida")
                    .max_h(px(140.))
                    .overflow_y_scroll()
                    .p(px(6.))
                    .rounded(px(4.))
                    .bg(t.janela)
                    .font_family(SharedString::from(t.fontes.editor.clone()))
                    .text_size(px(11.5))
                    .text_color(t.apagado)
                    .child(saida),
            )
        })
        .into_any_element()
}
