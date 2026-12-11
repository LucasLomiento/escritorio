//! O desenho do painel do git (`git_painel.rs`): a branch e o seletor, o botão de sincronizar, o erro, o merge parado,
//! a lista de alterações com as caixas, a caixa de commit e o "Desfazer"; a caixa que pede um nome; os stashes no
//! Histórico.

use super::git_painel::{marca_de, Marca, Sincronia};
use super::*;
use crate::ide::git_acoes::Operacao;
use crate::ide::icones;
use gpui::{percentage, Animation, AnimationExt, Transformation};
use gpui_kit::component::input::Textarea;

fn ico(nome: &str) -> gpui::Svg {
    svg().path(SharedString::from(format!("icons/{nome}.svg")))
}

/// A caixa de marcar (marcada, vazia ou com o traço de "em parte").
fn caixa_el(marca: Marca, t: &Tema) -> gpui::Div {
    let cheia = marca != Marca::Nao;
    div()
        .flex_none()
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .border_color(if cheia { t.foco } else { t.linha_forte })
        .when(cheia, |d| d.bg(t.foco))
        .when(marca == Marca::Sim, |d| d.child(ico("check").size(px(11.)).text_color(t.janela)))
        .when(marca == Marca::Parte, |d| d.child(ico("minus").size(px(11.)).text_color(t.janela)))
}

fn botao(id: impl Into<gpui::ElementId>, t: &Tema) -> gpui::Stateful<gpui::Div> {
    let (hover, fundo) = (t.el_hover, t.el_fundo);
    div().id(id).flex().items_center().justify_center().gap(px(6.)).px(px(10.)).py(px(4.)).rounded(px(6.)).bg(fundo).hover(move |d| d.bg(hover))
}

fn quando_curto(em: i64) -> String {
    super::quando(em)
}

impl Ide {
    /// O painel do git inteiro (a aba Alterações).
    pub(super) fn git_el(&mut self, t: &Tema, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.preparar_campos(window, cx);
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let Some(g) = self.git.clone() else {
            // fora de um repositório: o "git init"
            let ocupado = self.gp.ocupado.clone();
            return div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(16.))
                .text_color(t.apagado)
                .child(if self.git_lido { tr!("Esta pasta não é um repositório git.") } else { "…" })
                .when(self.git_lido, |d| {
                    d.child(
                        botao("git-iniciar", t)
                            .debug_selector(|| "git-iniciar".into())
                            .text_color(t.texto)
                            .on_click(cx.listener(|this, _, _, cx| this.iniciar_repositorio(cx)))
                            .child(ico("git-branch").size(px(13.)).text_color(t.apagado))
                            .child(tr!("Iniciar repositório")),
                    )
                })
                .children(ocupado.filter(|o| !o.is_empty()).map(|o| div().text_size(pequeno).child(o)))
                .children(self.erro_git_el(t, cx))
                .into_any_element();
        };
        let mudancas = self.mudancas_do_foco();
        let info = self.gp.info.clone();
        let ocupado = self.gp.ocupado.is_some();
        // ---------------------------------------------------------------- topo: branch e sincronizar
        let nome_branch = g.branch.clone().unwrap_or_else(|| match &g.head {
            Some(h) => trf!("HEAD destacado ({h})", h),
            None => tr!("sem commits").into(),
        });
        let seletor = self.gp.seletor;
        let topo = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .px(px(8.))
            .pt(px(6.))
            .pb(px(8.))
            .border_b_1()
            .border_color(t.linha)
            .child(
                div()
                    .id("git-branch-botao")
                    .debug_selector(|| "git-branch-botao".into())
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if seletor { t.foco } else { t.linha_forte })
                    .hover(|d| d.bg(t.hover))
                    .tooltip(crate::dica::dica(tr!("Trocar, criar, renomear ou apagar branches")))
                    .on_click(cx.listener(|this, _, window, cx| this.alternar_seletor(window, cx)))
                    .child(ico("git-branch").flex_none().size(px(13.)).text_color(t.apagado))
                    .child(div().flex_1().min_w_0().truncate().text_color(t.texto).child(nome_branch))
                    .children((g.a_frente.unwrap_or(0) > 0).then(|| div().flex_none().text_size(pequeno).text_color(t.apagado).child(format!("↑{}", g.a_frente.unwrap_or(0)))))
                    .children((g.atras.unwrap_or(0) > 0).then(|| div().flex_none().text_size(pequeno).text_color(t.apagado).child(format!("↓{}", g.atras.unwrap_or(0)))))
                    .child(ico(if seletor { "chevron-up" } else { "chevron-down" }).flex_none().size(px(13.)).text_color(t.apagado)),
            )
            // o botão de sincronizar e, ao lado, o "…" (Push forçado…, Remotos…; `git_forcar.rs`)
            .child(div().flex().items_center().gap(px(6.)).child(div().flex_1().min_w_0().children(self.sincronia_el(t, cx))).child(self.botao_mais_topo_el(t, cx)))
            // o GitHub (só com remoto do github.com): a aba, os checks, criar pull request, abrir no site
            .children(self.github_lateral_el(t, cx))
            // a aba Git (o grafo, comparar, o blame...; `git_aba`) e, na mesma linha, a operação em andamento (numa
            // linha própria, ela empurrava a lista)
            .child(div().flex().items_center().gap(px(6.)).child(div().flex_1().min_w_0().child(self.abrir_aba_git_el(t, cx))).children(self.ocupado_el(t)))
            .children(self.erro_git_el(t, cx))
            // de volta à branch onde as alterações ficaram (`git_trocar.rs`)
            .children(self.deixadas_el(t, cx))
            .children(self.operacao_el(t, &g, info.as_ref(), cx));
        // ---------------------------------------------------------------- o commit (antes da lista, como no VS Code)
        let commit = self.caixa_commit_el(t, &g, info.as_ref(), cx);
        // ---------------------------------------------------------------- embaixo: o seletor ou a lista
        let meio = if seletor { self.seletor_el(t, cx) } else { self.lista_el(t, &mudancas, ocupado, cx) };
        div().size_full().flex().flex_col().child(topo).children((!seletor).then_some(commit)).child(meio).into_any_element()
    }

    /// A operação em andamento (o rótulo vazio é uma operação sem aviso, como incluir no commit).
    pub(super) fn ocupado_el(&self, t: &Tema) -> Option<AnyElement> {
        let o = self.gp.ocupado.clone().filter(|o| !o.is_empty())?;
        Some(
            div()
                .flex_none()
                .max_w(px(170.))
                .truncate()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(4.))
                .text_size(px(t.fontes.ui_tamanho * 0.8125))
                .text_color(t.apagado)
                .child(ico("loader-circle").size(px(12.)).text_color(t.apagado).with_animation("git-girando", Animation::new(Duration::from_secs(1)).repeat(), |s, d| s.with_transformation(Transformation::rotate(percentage(d)))))
                .child(o)
                .into_any_element(),
        )
    }

    /// O botão de sincronizar, como o do GitHub Desktop: Publicar branch, Pull ↓M, Push ↑N ou Buscar.
    fn sincronia_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.sincronia()?;
        let info = self.gp.info.as_ref()?;
        let (icone, rotulo, dica) = match &s {
            Sincronia::SemRemoto => ("cloud-off", tr!("Sem remoto").to_string(), tr!("Este repositório não tem remoto. Clique para adicionar um (Remotos…).").to_string()),
            Sincronia::Publicar(r) => ("upload", tr!("Publicar branch").to_string(), trf!("Envia a branch para {r} (git push -u)", r)),
            Sincronia::Pull(n) => ("arrow-down", trf!("Pull ↓{n}", n), tr!("Traz os commits do remoto (git pull)").to_string()),
            Sincronia::Push(n) => ("arrow-up", trf!("Push ↑{n}", n), tr!("Envia os commits para o remoto (git push)").to_string()),
            Sincronia::Buscar(r) => ("refresh-cw", trf!("Buscar {r}", r), tr!("Confere se há commits novos no remoto (git fetch). O app nunca busca sozinho.").to_string()),
        };
        let fetch = info.ultimo_fetch.map(|em| trf!("Última busca: {quando}", quando = quando_curto(em))).unwrap_or_else(|| tr!("Nunca buscou").to_string());
        let ocupado = self.gp.ocupado.is_some();
        let sem = s == Sincronia::SemRemoto;
        Some(
            div()
                .id("git-sinc")
                .debug_selector(|| "git-sinc".into())
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(t.el_fundo)
                .when(!ocupado, |d| d.hover(|d| d.bg(t.el_hover)))
                .when(ocupado || sem, |d| d.opacity(0.6))
                .tooltip(crate::dica::dica(dica))
                .on_click(cx.listener(|this, _, _, cx| this.sincronizar(cx)))
                .child(ico(icone).flex_none().size(px(13.)).text_color(t.texto))
                .child(div().flex_none().text_color(t.texto).child(rotulo))
                .child(div().flex_1().min_w_0().truncate().text_size(px(t.fontes.ui_tamanho * 0.75)).text_color(t.apagado).child(fetch))
                .into_any_element(),
        )
    }

    /// O erro do git: o título legível, a saída do git e o que dá para fazer.
    pub(super) fn erro_git_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let e = self.gp.erro.as_ref()?;
        let (titulo, saida) = (e.titulo.clone(), e.saida.clone());
        let acao = e.acao.as_ref().map(|(r, _)| r.clone());
        let outra = e.outra.as_ref().map(|(r, _)| r.clone());
        let s2 = saida.clone();
        Some(
            div()
                .id("git-erro")
                .debug_selector(|| "git-erro".into())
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
                        .child(
                            div()
                                .id("git-erro-fechar")
                                .flex_none()
                                .rounded(px(4.))
                                .hover(|d| d.bg(t.hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.gp.erro = None;
                                    cx.notify();
                                }))
                                .child(ico("x").size(px(13.)).text_color(t.apagado)),
                        ),
                )
                .when(!saida.is_empty(), |d| {
                    d.child(
                        div()
                            .id("git-erro-saida")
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
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .children(acao.map(|r| {
                            botao("git-erro-acao", t)
                                .debug_selector(|| "git-erro-acao".into())
                                .text_color(t.texto)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some((_, f)) = this.gp.erro.take().and_then(|e| e.acao) {
                                        f(this, cx);
                                    }
                                    cx.notify();
                                }))
                                .child(r)
                        }))
                        .children(outra.map(|r| {
                            botao("git-erro-outra", t)
                                .debug_selector(|| "git-erro-outra".into())
                                .text_color(t.erro)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some((_, f)) = this.gp.erro.take().and_then(|e| e.outra) {
                                        f(this, cx);
                                    }
                                    cx.notify();
                                }))
                                .child(r)
                        }))
                        .when(!s2.is_empty(), |d| {
                            d.child(botao("git-erro-copiar", t).text_color(t.apagado).on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(s2.clone()));
                                this.nota(tr!("Saída do git copiada.").into());
                                cx.notify();
                            })).child(tr!("Copiar a saída")))
                        }),
                )
                .into_any_element(),
        )
    }

    /// Merge (ou rebase, cherry-pick, revert) parado: quantos conflitos faltam, abortar e continuar.
    pub(super) fn operacao_el(&self, t: &Tema, g: &git::Status, info: Option<&crate::ide::git_acoes::Info>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let op = info?.operacao?;
        let conflitos = g.mudancas.iter().filter(|m| m.tipo == TipoGit::Conflito).count();
        let nome = match op {
            Operacao::Merge => tr!("Merge em andamento"),
            Operacao::Rebase => tr!("Rebase em andamento"),
            Operacao::CherryPick => tr!("Cherry-pick em andamento"),
            Operacao::Revert => tr!("Revert em andamento"),
        };
        let texto = if conflitos > 0 {
            trn!(conflitos, "{n} arquivo em conflito: abra, resolva e marque como resolvido (a caixa).", "{n} arquivos em conflito: abra, resolva e marque como resolvidos (as caixas).")
        } else if op == Operacao::Merge {
            tr!("Conflitos resolvidos: conclua com o commit embaixo.").to_string()
        } else {
            tr!("Conflitos resolvidos: continue a operação.").to_string()
        };
        let ocupado = self.gp.ocupado.is_some();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(8.))
                .rounded(px(6.))
                .border_1()
                .border_color(t.vc_conflito.opacity(0.6))
                .text_size(px(t.fontes.ui_tamanho * 0.8125))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.vc_conflito).child(nome))
                .child(div().text_color(t.texto).child(texto))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(botao("git-abortar", t).debug_selector(|| "git-abortar".into()).text_color(t.erro).when(ocupado, |d| d.opacity(0.6)).on_click(cx.listener(move |this, _, _, cx| this.pedir_abortar(op, cx))).child(tr!("Abortar")))
                        .when(op != Operacao::Merge && conflitos == 0, |d| {
                            d.child(botao("git-continuar", t).text_color(t.texto).on_click(cx.listener(move |this, _, _, cx| this.continuar_operacao(op, cx))).child(tr!("Continuar")))
                        })
                        // como o da extensão do VS Code: a lista dos arquivos em conflito vai para a conversa do Claude
                        .when(conflitos > 0, |d| {
                            let arquivos: Vec<String> = g.mudancas.iter().filter(|m| m.tipo == TipoGit::Conflito).map(|m| m.caminho.clone()).collect();
                            d.child(
                                botao("git-conflitos-claude", t)
                                    .debug_selector(|| "git-conflitos-claude".into())
                                    .text_color(t.texto)
                                    .tooltip(crate::dica::dica(tr!("Manda a lista dos arquivos em conflito para a conversa nativa do Claude neste projeto")))
                                    .on_click(cx.listener(move |this, _, _, cx| this.resolver_conflitos_com_o_claude(op, arquivos.clone(), cx)))
                                    .child(tr!("Resolver conflitos com o Claude")),
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    /// A lista de alterações com as caixas (o meio do painel).
    fn lista_el(&self, t: &Tema, mudancas: &[Mudanca], ocupado: bool, cx: &mut Context<Self>) -> AnyElement {
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let ativa = self.ativa().and_then(|i| self.abas.get(i)).map(|a| a.id.clone());
        let normais: Vec<&Mudanca> = mudancas.iter().filter(|m| m.tipo != TipoGit::Conflito).collect();
        let marca_todos = if normais.is_empty() || normais.iter().all(|m| marca_de(m) == Marca::Nao) {
            Marca::Nao
        } else if normais.iter().all(|m| marca_de(m) == Marca::Sim) {
            Marca::Sim
        } else {
            Marca::Parte
        };
        let (mais, menos) = mudancas.iter().fold((0, 0), |s, m| (s.0 + m.mais.unwrap_or(0), s.1 + m.menos.unwrap_or(0)));
        let foco = self.pasta_foco();
        let cabeca = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .h(px(30.))
            .border_b_1()
            .border_color(t.linha)
            .text_size(pequeno)
            .text_color(t.apagado)
            .child(
                div()
                    .id("git-todos")
                    .debug_selector(|| "git-todos".into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_1()
                    .min_w_0()
                    .tooltip(crate::dica::dica(tr!("Incluir todos no commit (ou tirar todos)")))
                    .when(!ocupado && !normais.is_empty(), |d| d.on_click(cx.listener(|this, _, _, cx| this.alternar_todos(cx))))
                    .child(caixa_el(marca_todos, t))
                    .child(div().truncate().child(trn!(mudancas.len(), "{n} arquivo alterado", "{n} arquivos alterados"))),
            )
            .when(!mudancas.is_empty(), |d| {
                d.child(div().flex_none().text_color(t.vc_criado).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.)).child(format!("+{mais}")))
                    .child(div().flex_none().text_color(t.vc_apagado).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.)).child(format!("−{menos}")))
            })
            .child(
                div()
                    .id("git-mais")
                    .flex_none()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .hover(|d| d.bg(t.hover))
                    .tooltip(crate::dica::dica(tr!("Mais ações")))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                        this.menu_alteracoes(f32::from(ev.position.x), f32::from(ev.position.y), cx);
                        cx.stop_propagation();
                    }))
                    .child(ico("ellipsis").size(px(14.)).text_color(t.apagado)),
            );
        let corpo = if mudancas.is_empty() {
            let texto = if foco.is_empty() { tr!("Nada mudou desde o último commit.").to_string() } else { trf!("Nada mudou em {foco}/ desde o último commit.", foco) };
            vec![div().p(px(16.)).text_color(t.apagado).child(texto).into_any_element()]
        } else {
            mudancas
                .iter()
                .map(|m| {
                    let a = ativa.as_deref() == Some(format!("diff::{}", m.caminho).as_str()) || self.selecionado_no_git(&m.caminho);
                    self.linha_git(m, a, ocupado, t, cx)
                })
                .collect()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(cabeca)
            .child(div().id("git-lista").flex_1().min_h_0().overflow_y_scroll().pt(px(2.)).pb(px(8.)).children(corpo))
            .into_any_element()
    }

    /// Uma linha da lista: a caixa, a letra, o ícone, o nome, a pasta e o +/−.
    fn linha_git(&self, m: &Mudanca, ativa: bool, ocupado: bool, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let (pasta, nome) = match m.caminho.rsplit_once('/') {
            Some((p, n)) => (p.to_string(), n.to_string()),
            None => (String::new(), m.caminho.clone()),
        };
        let cor = match m.tipo {
            TipoGit::Modificado | TipoGit::Renomeado | TipoGit::Transformado => t.vc_modificado,
            TipoGit::Adicionado | TipoGit::Novo => t.vc_criado,
            TipoGit::Apagado => t.vc_apagado,
            TipoGit::Conflito => t.vc_conflito,
        };
        let conflito = m.tipo == TipoGit::Conflito;
        let apagado = m.tipo == TipoGit::Apagado;
        let (m1, m2, c1) = (m.clone(), m.clone(), m.caminho.clone());
        let dica_tipo = match m.tipo {
            TipoGit::Modificado => tr!("modificado"),
            TipoGit::Adicionado | TipoGit::Novo => tr!("novo"),
            TipoGit::Apagado => tr!("apagado"),
            TipoGit::Renomeado => tr!("renomeado"),
            TipoGit::Conflito => tr!("em conflito"),
            TipoGit::Transformado => tr!("mudou de tipo"),
        };
        let marca = marca_de(m);
        let seletor_caixa = format!("git-caixa:{}", m.caminho);
        let seletor_linha = format!("git-mud:{}", m.caminho);
        let abs = self.raiz.join(&m.caminho);
        let nome_arrasto = nome.clone();
        div()
            .id(SharedString::from(format!("git-mud:{}", m.caminho)))
            .debug_selector(move || seletor_linha.clone())
            .flex()
            .items_center()
            .gap(px(7.))
            .min_h(px(26.))
            .pl(px(12.))
            .pr(px(10.))
            .overflow_hidden()
            .when(ativa, |d| d.bg(t.selecionado))
            .when(!ativa, |d| d.hover(|d| d.bg(t.hover)))
            // Ctrl e Shift selecionam vários; sem nada, abre o diff (`git_selecao.rs`)
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| this.clique_mudanca(&m1, ev, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.clique_direito_mudanca(m2.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx);
                    cx.stop_propagation();
                }),
            )
            .when(!apagado, |d| {
                d.on_drag(crate::ide::ArrastoArquivo { caminho: abs.clone(), todos: vec![abs], da_arvore: None }, move |_, _, _, cx| cx.new(|_| crate::ide::FantasmaArquivo { nome: nome_arrasto.clone() }))
                    .external_drag_payload(|a: &crate::ide::ArrastoArquivo, _, _| Some(gpui::ExternalDragPayload::Files(gpui::FileDragPaths::new(a.todos.iter().map(|p| (p.clone(), p.is_dir()))))))
            })
            .child(
                div()
                    .id(SharedString::from(format!("git-caixa:{}", m.caminho)))
                    .debug_selector(move || seletor_caixa.clone())
                    .flex_none()
                    .p(px(2.))
                    .tooltip(crate::dica::dica(if conflito { tr!("Marcar como resolvido (git add)") } else if marca == Marca::Sim { tr!("Tirar do commit") } else { tr!("Incluir no commit") }))
                    .when(!ocupado, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.alternar_no_commit(&c1, cx);
                            cx.stop_propagation();
                        }))
                    })
                    .child(caixa_el(marca, t)),
            )
            .child(div().id(SharedString::from(format!("git-letra:{}", m.caminho))).w(px(12.)).flex_none().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(cor).flex().justify_center().tooltip(crate::dica::dica(dica_tipo)).child(m.tipo.letra()))
            .child(icones::de_arquivo(&nome, 16., t.escuro).when(apagado, |s| s.opacity(0.6)))
            .child(div().flex_shrink(1.).min_w_0().truncate().text_color(if conflito { t.vc_conflito } else { cor }).when(apagado, |d| d.line_through()).child(nome))
            .child(div().flex_1().min_w_0().truncate().text_size(px(t.fontes.ui_tamanho * 0.8125)).text_color(t.apagado).child(pasta))
            .children(m.mais.map(|n| div().flex_none().text_color(t.vc_criado).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.)).child(format!("+{n}"))))
            .children(m.menos.map(|n| div().flex_none().text_color(t.vc_apagado).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.)).child(format!("−{n}"))))
            .into_any_element()
    }

    /// O seletor de branch (no lugar da lista): o filtro, nova branch, as locais e as do remoto.
    fn seletor_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let branches = self.branches_filtradas(cx);
        let carregando = self.gp.branches.is_none();
        let (locais, remotas): (Vec<_>, Vec<_>) = branches.into_iter().partition(|b| !b.remota);
        let ocupado = self.gp.ocupado.is_some();
        let linha = |b: crate::ide::git_acoes::BranchRef, cx: &mut Context<Self>| {
            let (b1, b2) = (b.clone(), b.clone());
            let seletor = format!("git-branch:{}", b.nome);
            div()
                .id(SharedString::from(format!("git-branch:{}", b.nome)))
                .debug_selector(move || seletor.clone())
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(4.))
                .when(b.atual, |d| d.bg(t.selecionado))
                .when(!b.atual, |d| d.hover(|d| d.bg(t.hover)))
                .when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.trocar_branch(b1.clone(), cx))))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                        this.menu_branch(b2.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx);
                        cx.stop_propagation();
                    }),
                )
                .child(div().w(px(13.)).flex_none().children(b.atual.then(|| ico("check").size(px(13.)).text_color(t.destaque))))
                .child(div().flex_1().min_w_0().truncate().text_color(if b.atual { t.destaque } else { t.texto }).child(b.nome.clone()))
                .child(div().flex_none().text_size(pequeno).text_color(t.apagado).child(quando_curto(b.em)))
                .into_any_element()
        };
        let titulo = |s: &'static str| div().px(px(12.)).pt(px(8.)).pb(px(4.)).text_size(pequeno).text_color(t.apagado).child(s).into_any_element();
        let mut itens: Vec<AnyElement> = Vec::new();
        if carregando {
            itens.push(div().p(px(12.)).text_color(t.apagado).child("…").into_any_element());
        }
        if !locais.is_empty() {
            itens.push(titulo(tr!("Locais")));
            for b in locais {
                itens.push(linha(b, cx));
            }
        }
        if !remotas.is_empty() {
            itens.push(titulo(tr!("No remoto")));
            for b in remotas {
                itens.push(linha(b, cx));
            }
        }
        let atual = self.git.as_ref().and_then(|g| g.branch.clone());
        let tem_head = self.git.as_ref().is_some_and(|g| g.head.is_some());
        let filtro = self.gp.filtro.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(6.))
                    .p(px(8.))
                    .border_b_1()
                    .border_color(t.linha)
                    .children(filtro.map(|f| Input::new(&f).with_size(Size::Small)))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                botao("git-nova-branch", t)
                                    .debug_selector(|| "git-nova-branch".into())
                                    .flex_1()
                                    .text_color(t.texto)
                                    .when(ocupado || !tem_head, |d| d.opacity(0.6))
                                    .when(!ocupado && tem_head, |d| d.on_click(cx.listener(|this, _, window, cx| this.pedir_nova_branch(None, window, cx))))
                                    .child(ico("plus").size(px(13.)).text_color(t.texto))
                                    .child(tr!("Nova branch…")),
                            )
                            .when_some(atual, |d, a| {
                                let a2 = a.clone();
                                d.child(
                                    botao("git-renomear-branch", t)
                                        .text_color(t.texto)
                                        .tooltip(crate::dica::dica(trf!("Renomear {a}", a)))
                                        .when(!ocupado, |d| d.on_click(cx.listener(move |this, _, window, cx| this.pedir_renomear_branch(a2.clone(), window, cx))))
                                        .child(ico("pencil").size(px(13.)).text_color(t.texto)),
                                )
                            }),
                    ),
            )
            .child(div().id("git-branches").flex_1().min_h_0().overflow_y_scroll().pb(px(8.)).children(itens))
            .into_any_element()
    }

    /// A caixa de commit (entre o topo e a lista): resumo, descrição, amend, autor, o botão e o "Desfazer".
    fn caixa_commit_el(&self, t: &Tema, g: &git::Status, info: Option<&crate::ide::git_acoes::Info>, cx: &mut Context<Self>) -> AnyElement {
        let pequeno = px(t.fontes.ui_tamanho * 0.75);
        let pode = self.pode_commitar(cx);
        let merge = info.is_some_and(|i| i.operacao == Some(Operacao::Merge));
        let branch = g.branch.clone().unwrap_or_else(|| "HEAD".into());
        let rotulo = if self.gp.amend {
            tr!("Refazer o último commit (amend)").to_string()
        } else if merge {
            tr!("Concluir o merge").to_string()
        } else {
            trf!("Commit para {branch}", branch)
        };
        let ultimo = info.and_then(|i| i.ultimo.clone());
        let autor = info.and_then(|i| i.autor.clone());
        let pode_amend = ultimo.as_ref().is_some_and(|u| !u.enviado) && !merge;
        let enviado = ultimo.as_ref().is_some_and(|u| u.enviado);
        let desfazer = self.gp.feito_aqui.clone().and_then(|s| ultimo.clone().filter(|u| u.sha == s && !u.enviado));
        let ocupado = self.gp.ocupado.is_some();
        let (resumo, descricao) = (self.gp.resumo.clone(), self.gp.descricao.clone());
        let amend = self.gp.amend;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .p(px(8.))
            .border_b_1()
            .border_color(t.linha)
            .bg(t.painel)
            .children(resumo.map(|r| div().debug_selector(|| "git-resumo".into()).child(Input::new(&r).with_size(Size::Small))))
            .children(descricao.map(|d| div().px(px(8.)).py(px(4.)).rounded(px(6.)).border_1().border_color(t.linha_forte).text_size(px(t.fontes.ui_tamanho * 0.875)).child(Textarea::new(&d).appearance(false).bordered(false))))
            .child(
                div()
                    .id("git-amend")
                    .debug_selector(|| "git-amend".into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(t.fontes.ui_tamanho * 0.8125))
                    .text_color(if pode_amend || amend { t.texto } else { t.apagado })
                    .tooltip(crate::dica::dica(if enviado { tr!("O último commit já foi enviado: refazê-lo exigiria um push forçado.") } else { tr!("Refaz o último commit com o que está selecionado e a mensagem acima") }))
                    .when(!ocupado && (pode_amend || amend || enviado), |d| d.on_click(cx.listener(|this, _, _, cx| this.alternar_amend(cx))))
                    .child(caixa_el(if amend { Marca::Sim } else { Marca::Nao }, t).when(!pode_amend && !amend, |d| d.opacity(0.5)))
                    .child(tr!("Amend do último commit"))
                    .when(enviado && !merge, |d| d.child(div().text_size(pequeno).text_color(t.apagado).child(tr!("(já enviado)")))),
            )
            .child(
                div()
                    .id("git-commit")
                    .debug_selector(|| "git-commit".into())
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(if pode { t.foco } else { t.el_fundo })
                    .text_color(if pode { gpui::white() } else { t.apagado })
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(pode, |d| d.hover(|d| d.opacity(0.9)).on_click(cx.listener(|this, _, _, cx| this.commitar(cx))))
                    .tooltip(crate::dica::dica(crate::atalhos::rotulo(cx, crate::atalhos::Acao::Commit)))
                    .child(div().min_w_0().truncate().child(rotulo)),
            )
            .children(autor.map(|a| div().min_w_0().truncate().text_size(pequeno).text_color(t.apagado).child(trf!("Autor: {a}", a))))
            .children(desfazer.map(|u| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .bg(t.el_fundo)
                    .text_size(px(t.fontes.ui_tamanho * 0.8125))
                    .child(div().flex_1().min_w_0().truncate().text_color(t.apagado).child(trf!("Commit feito: {resumo}", resumo = u.resumo)))
                    .child(
                        div()
                            .id("git-desfazer")
                            .debug_selector(|| "git-desfazer".into())
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .text_color(t.texto)
                            .hover(|d| d.bg(t.el_hover))
                            .when(!ocupado, |d| d.on_click(cx.listener(|this, _, _, cx| this.desfazer_commit(cx))))
                            .child(tr!("Desfazer")),
                    )
            }))
            .into_any_element()
    }

    /// A caixa que pede um nome (nova branch, renomear, mensagem do stash), por cima da IDE.
    pub(super) fn pedido_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.gp.pedido.as_ref()?;
        let (titulo, botao_t, campo) = (p.titulo.clone(), p.botao.clone(), p.campo.clone());
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.))
                .bg(gpui::rgba(0x00000033))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.responder_pedido(false, cx)))
                .child(
                    div()
                        .w(px(380.))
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
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(titulo))
                        .child(Input::new(&campo))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .child(div().id("pedido-nao").debug_selector(|| "pedido-nao".into()).px(px(12.)).py(px(4.)).rounded(px(6.)).bg(t.el_fundo).hover(|d| d.bg(t.el_hover)).on_click(cx.listener(|this, _, _, cx| this.responder_pedido(false, cx))).child(tr!("Cancelar")))
                                .child(div().id("pedido-sim").debug_selector(|| "pedido-sim".into()).px(px(12.)).py(px(4.)).rounded(px(6.)).bg(t.el_fundo).text_color(t.texto).hover(|d| d.bg(t.el_hover)).on_click(cx.listener(|this, _, _, cx| this.responder_pedido(true, cx))).child(botao_t)),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Os stashes (no Histórico): guardar, aplicar, descartar.
    pub(super) fn stashes_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let stashes = self.gp.info.as_ref().map(|i| i.stashes.clone()).unwrap_or_default();
        let abertos = self.gp.stashes_abertos;
        let ocupado = self.gp.ocupado.is_some();
        let tem_mudancas = self.git.as_ref().is_some_and(|g| !g.mudancas.is_empty());
        div()
            .mx(px(8.))
            .mb(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(t.linha_forte)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id("git-stashes")
                            .debug_selector(|| "git-stashes".into())
                            .flex_1()
                            .px(px(10.))
                            .py(px(6.))
                            .text_color(t.apagado)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.gp.stashes_abertos = !this.gp.stashes_abertos;
                                cx.notify();
                            }))
                            .child(format!("{} {}", if abertos { "▾" } else { "▸" }, trf!("Stashes ({n})", n = stashes.len()))),
                    )
                    .child(
                        div()
                            .id("git-guardar")
                            .debug_selector(|| "git-guardar".into())
                            .flex_none()
                            .mr(px(6.))
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .text_size(px(t.fontes.ui_tamanho * 0.8125))
                            .text_color(if tem_mudancas { t.texto } else { t.apagado })
                            .hover(|d| d.bg(t.hover))
                            .tooltip(crate::dica::dica(tr!("Guarda as alterações (também os arquivos novos) num stash")))
                            .when(tem_mudancas && !ocupado, |d| d.on_click(cx.listener(|this, _, window, cx| this.pedir_stash(window, cx))))
                            .child(tr!("Guardar alterações…")),
                    ),
            )
            .when(abertos, |d| {
                d.children(stashes.into_iter().map(|s| {
                    let (n1, s2, s3) = (s.nome.clone(), s.clone(), s.clone());
                    let (sel_a, sel_d) = (format!("stash-aplicar:{}", s.nome), format!("stash-descartar:{}", s.nome));
                    div()
                        .id(SharedString::from(format!("stash:{}", s.nome)))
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
                                this.menu_stash(s3.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx);
                                cx.stop_propagation();
                            }),
                        )
                        .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_color(t.texto).child(s.mensagem.clone())).child(div().text_size(px(t.fontes.ui_tamanho * 0.75)).text_color(t.apagado).child(format!("{} · {}", s.nome, quando_curto(s.em)))))
                        .child(div().id(SharedString::from(format!("stash-aplicar:{}", s.nome))).debug_selector(move || sel_a.clone()).flex_none().px(px(6.)).rounded(px(4.)).text_color(t.texto).hover(|d| d.bg(t.el_hover)).when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.aplicar_stash(n1.clone(), false, cx)))).child(tr!("Aplicar")))
                        .child(div().id(SharedString::from(format!("stash-descartar:{}", s.nome))).debug_selector(move || sel_d.clone()).flex_none().px(px(6.)).rounded(px(4.)).text_color(t.erro).hover(|d| d.bg(t.el_hover)).when(!ocupado, |d| d.on_click(cx.listener(move |this, _, _, cx| this.pedir_descartar_stash(s2.clone(), cx)))).child(tr!("Descartar")))
                }))
            })
            .into_any_element()
    }
}
