//! O desenho da IDE: cabeçalho (painéis, projeto, branch, ações), o lado (árvore, alterações, histórico), as abas e o
//! corpo (editor, prévia, diff, imagem), a busca rápida, a confirmação, o menu e os avisos.

use super::*;
use crate::ide::icones;

fn cor_do_git(t: &Tema, tipo: TipoGit) -> gpui::Hsla {
    match tipo {
        TipoGit::Modificado | TipoGit::Renomeado | TipoGit::Transformado => t.vc_modificado,
        TipoGit::Adicionado | TipoGit::Novo => t.vc_criado,
        TipoGit::Apagado => t.vc_apagado,
        TipoGit::Conflito => t.vc_conflito,
    }
}

/// Um botão do aviso de "mudou no disco".
fn botao_conflito(t: &Tema, id: &'static str, rotulo: &'static str) -> gpui::Stateful<gpui::Div> {
    let hover = t.hover;
    div().id(id).flex_none().px(px(8.)).py(px(3.)).rounded(px(6.)).hover(move |d| d.bg(hover)).child(rotulo)
}

fn ico(nome: &str) -> gpui::Svg {
    svg().path(SharedString::from(format!("icons/{nome}.svg")))
}

impl Ide {
    fn cabecalho(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let repo = self.git.clone().is_some();
        let foco = self.pasta_foco();
        let n = self.git.clone().map(|g| g.mudancas.iter().filter(|m| na_pasta(&foco, &m.caminho)).count()).unwrap_or(0);
        let (abertas, urgentes) = { let v = self.tarefas.read(cx); (v.abertas(), v.urgentes()) };
        // as abas do painel da esquerda: ícones, como a barra de atividades do VS Code, com o nome na dica, a ativa
        // realçada (o fundo e a risca embaixo) e o número num selo pequeno
        let painel = |id: &'static str, rotulo: &'static str, icone: &'static str, p: Painel, contador: Option<usize>, urgente: bool| {
            let on = self.painel == p;
            let n = contador.filter(|n| *n > 0);
            let dica = match n {
                Some(n) => format!("{rotulo} ({n})"),
                None => rotulo.to_string(),
            };
            // o número ao lado do ícone, sem selo por cima (no fundo transparente, o ícone aparecia por baixo dele)
            let cor_n = if urgente { t.erro } else { t.vc_modificado };
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .relative()
                .flex_none()
                .h(px(28.))
                .min_w(px(28.))
                .when(n.is_some(), |d| d.pl(px(6.)).pr(px(7.)))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .rounded(px(6.))
                .when(on, |d| d.bg(t.selecionado))
                .when(!on, |d| d.hover(|d| d.bg(t.hover)))
                .tooltip(crate::dica::dica(dica))
                .on_click(cx.listener(move |this, _, _, cx| this.trocar_painel(p, cx)))
                .child(ico(icone).size(px(16.)).text_color(if on { t.texto } else { t.apagado }))
                .children(n.map(|n| div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(cor_n).child(if n > 99 { "99+".to_string() } else { n.to_string() })))
                .when(on, |d| d.child(div().absolute().bottom(px(-3.)).left(px(7.)).right(px(7.)).h(px(2.)).rounded(px(1.)).bg(t.foco)))
        };
        let branch = self.git.clone().map(|g| {
            let b = g.branch.clone().or_else(|| g.head.as_ref().map(|h| format!("commit {h}"))).unwrap_or_else(|| tr!("sem commits").into());
            let sinc = if g.a_frente.unwrap_or(0) > 0 || g.atras.unwrap_or(0) > 0 { format!(" ↑{} ↓{}", g.a_frente.unwrap_or(0), g.atras.unwrap_or(0)) } else { String::new() };
            format!("{b}{sinc}")
        });
        let botao = |id: &'static str| div().id(id).flex().items_center().gap(px(6.)).px(px(8.)).py(px(3.)).rounded(px(6.)).text_color(t.apagado).hover(|d| d.bg(t.hover).text_color(t.texto));
        let (foco_nome, foco_pasta) = match self.foco_atual() {
            Some((p, n)) => (Some(n.clone()), Some(p.clone())),
            None => (None, None),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .min_h(px(34.))
            .pl(px(6.))
            .pr(px(8.))
            .bg(t.titulo)
            .border_b_1()
            .border_color(t.linha)
            .text_size(px(t.fontes.ui_tamanho * 0.8125))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .child(painel("ide-p-arquivos", tr!("Arquivos"), "files", Painel::Arquivos, None, false))
                    .child(painel("ide-p-buscar", tr!("Buscar"), "search", Painel::Buscar, None, false).on_click(cx.listener(|this, _, window, cx| this.abrir_procura(false, window, cx))))
                    // as Alterações (o painel do git) aparecem também fora de um repositório: lá fica o "Iniciar repositório"
                    .child(painel("ide-p-alteracoes", tr!("Alterações"), "git-compare", Painel::Alteracoes, Some(n), false))
                    .when(repo, |d| d.child(painel("ide-p-historico", tr!("Histórico"), "rotate-ccw-clock", Painel::Historico, None, false)))
                    .child(painel("ide-p-tarefas", tr!("Tarefas"), "list-todo", Painel::Tarefas, Some(if urgentes > 0 { urgentes } else { abertas }), urgentes > 0)),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .min_w_0()
                    .overflow_hidden()
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(self.nome.clone()))
                    .when_some(foco_nome, |d, n| d.child(div().text_color(t.apagado).child("/")).child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(n)))
                    .child(div().min_w_0().truncate().text_color(t.apagado).child(match &foco_pasta {
                        Some(p) => format!("{}/{p}", self.caminho_curto),
                        None => self.caminho_curto.clone(),
                    }))
                    .when(foco_pasta.is_some(), |d| {
                        d.child(
                            div()
                                .id("ide-sair-foco")
                                .flex_none()
                                .self_center()
                                .size(px(20.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .hover(|d| d.bg(t.hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.focar(None);
                                    cx.notify();
                                }))
                                .child(ico("x").size(px(12.)).text_color(t.apagado)),
                        )
                    }),
            )
            .when_some(branch, |d, b| {
                d.child(
                    div()
                        .id("ide-branch")
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .text_color(t.texto)
                        .hover(|d| d.bg(t.hover))
                        .on_click(cx.listener(|this, _, _, cx| this.trocar_painel(Painel::Historico, cx)))
                        .child(ico("git-branch").size(px(13.)).text_color(t.apagado))
                        .child(b),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(2.))
                    .child(
                        botao("ide-buscar")
                            .on_click(cx.listener(|this, _, window, cx| this.abrir_busca(window, cx)))
                            .child(tr!("Buscar arquivo"))
                            .child(div().px(px(5.)).rounded(px(4.)).border_1().border_color(t.linha).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(11.)).text_color(t.apagado).child("Ctrl P")),
                    )
                    .child(botao("ide-reler").tooltip(crate::dica::dica(tr!("Atualizar a árvore e o git"))).on_click(cx.listener(|this, _, _, cx| this.recarregar_tudo(cx))).child(ico("refresh-cw").size(px(13.)).text_color(t.apagado)))
                    .child({
                        // o nome do editor escolhido nas Configurações (ou o de `ESCRITORIO_EDITOR`)
                        let p = crate::preferencias::Preferencias::global(cx);
                        let nome = crate::editor_externo::rotulo(crate::editor_externo::Editor::escolhido(&p.editor), &p.editor_comando, &crate::editor_externo::Sistema::deste_computador());
                        botao("ide-editor").tooltip(crate::dica::dica(trf!("Abrir a pasta no {nome}", nome))).on_click(cx.listener(|this, _, _, cx| {
                            this.abrir_no_editor(cx);
                            cx.notify();
                        })).child(nome)
                    }),
            )
    }

    fn arvore(&mut self, t: &Tema, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mud = self.mudancas();
        let mut pastas_mudadas = HashSet::new();
        for c in mud.keys() {
            let partes: Vec<&str> = c.split('/').collect();
            for i in 1..partes.len() {
                pastas_mudadas.insert(partes[..i].join("/"));
            }
        }
        let mut linhas = Vec::new();
        let mut ordem = Vec::new();
        let raiz = self.pasta_foco();
        self.desenhar_pasta(&raiz, 0, &mud, &pastas_mudadas, t, cx, &mut linhas, &mut ordem);
        self.ordem = ordem;
        // o arquivo aberto por um link já tem a linha dele: a árvore rola até ela (só o necessário para que apareça)
        if let Some(i) = self.revelar_em.take() {
            self.rolagem_lado.scroll_to_item(i);
            self.revelar = None;
        }
        linhas
    }

    #[allow(clippy::too_many_arguments)]
    fn desenhar_pasta(&self, dir: &str, nivel: usize, mud: &HashMap<String, Mudanca>, pastas_mudadas: &HashSet<String>, t: &Tema, cx: &mut Context<Self>, out: &mut Vec<AnyElement>, ordem: &mut Vec<String>) {
        let Some(lista) = self.listas.get(dir) else {
            out.push(div().pl(px(34. + nivel as f32 * 16.)).text_color(t.apagado).child("…").into_any_element());
            return;
        };
        // arquivo ou pasta novos: o campo do nome no começo da pasta
        if let Some(campo) = self.edicao.as_ref().filter(|e| e.tipo != TipoEdicao::Renomear && e.dir == dir).map(|e| e.campo.clone()) {
            out.push(self.linha_campo(campo, nivel, t));
        }
        let ativo = self.ativa().and_then(|i| self.abas.get(i)).filter(|a| a.diff.is_none()).map(|a| a.caminho.clone());
        for e in lista.clone() {
            let aberta = e.tipo == Tipo::Pasta && self.abertas.contains(&e.caminho);
            if self.revelar.as_deref() == Some(e.caminho.as_str()) {
                self.revelar_em.set(Some(out.len()));
            }
            ordem.push(e.caminho.clone());
            if let Some(campo) = self.edicao.as_ref().filter(|x| x.tipo == TipoEdicao::Renomear && x.caminho.as_deref() == Some(e.caminho.as_str())).map(|x| x.campo.clone()) {
                out.push(self.linha_campo(campo, nivel, t));
                if aberta {
                    self.desenhar_pasta(&e.caminho, nivel + 1, mud, pastas_mudadas, t, cx, out, ordem);
                }
                continue;
            }
            let c = mud.get(&e.caminho);
            let ignorado = self.ignorados.contains(&e.caminho);
            let selecionado = self.selecao.contains(&e.caminho);
            let eh_ativo = ativo.as_deref() == Some(e.caminho.as_str());
            let recortado = self.recortados.as_ref().is_some_and(|r| r.contains(&e.caminho));
            let cor = match c {
                Some(m) => cor_do_git(t, m.tipo),
                None if e.pesada || ignorado || e.tipo == Tipo::Link => t.vc_ignorado,
                None => t.texto,
            };
            let cor_nome = if c.is_none() && e.tipo == Tipo::Pasta && pastas_mudadas.contains(&e.caminho) { t.vc_modificado } else { cor };
            // ícones coloridos por tipo (como no VS Code); o link fica no traço do tema
            let icone = match e.tipo {
                Tipo::Pasta => icones::de_pasta(&e.nome, aberta, 16., t.escuro).into_any_element(),
                Tipo::Arquivo => icones::de_arquivo(&e.nome, 16., t.escuro).into_any_element(),
                Tipo::Link => ico("link").flex_none().size(px(16.)).text_color(t.icone).into_any_element(),
            };
            let (c1, c2, c3, c4) = (e.caminho.clone(), e.caminho.clone(), e.caminho.clone(), e.caminho.clone());
            let tipo = e.tipo;
            // arrastando itens da árvore: a pasta onde cairiam e o que está dentro dela (como no VS Code)
            let na_zona = self.zona_do_arrasto().filter(|z| *z != self.pasta_foco()).is_some_and(|z| e.caminho == z || e.caminho.starts_with(&format!("{z}/")));
            let seletor = format!("arv:{}", e.caminho);
            // os da seleção vão juntos se o item arrastado faz parte dela; senão, só ele
            let mut itens: Vec<String> = if selecionado && self.selecao.len() > 1 { self.selecao.iter().cloned().collect() } else { vec![e.caminho.clone()] };
            itens.sort();
            out.push(
                div()
                    .id(SharedString::from(format!("arv:{}", e.caminho)))
                    .debug_selector(move || seletor.clone())
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(26.))
                    .pl(px(10. + nivel as f32 * 16.))
                    .pr(px(8.))
                    .when(selecionado || eh_ativo, |d| d.bg(t.selecionado))
                    .when(selecionado && !eh_ativo, |d| d.border_l_1().border_color(t.foco))
                    .when(!selecionado && !eh_ativo, |d| d.hover(|d| d.bg(t.hover)))
                    .when(na_zona, |d| d.bg(t.foco.opacity(0.16)))
                    .when(recortado, |d| d.opacity(0.5))
                    .when(e.tipo == Tipo::Link, |d| d.italic())
                    .child(div().flex_none().flex().when(e.pesada || ignorado, |s| s.opacity(0.6)).child(icone))
                    .child(div().min_w_0().truncate().text_size(px(t.fontes.ui_tamanho)).text_color(cor_nome).child(e.nome.clone()))
                    .children(c.map(|m| div().ml_auto().pl(px(8.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(cor).child(m.tipo.letra())))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            this.clique_direito_item(&c1, f32::from(ev.position.x), f32::from(ev.position.y), cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| this.clique_item(&c2, tipo, ev, window, cx)))
                    .on_drag(
                        crate::ide::ArrastoArquivo {
                            caminho: self.raiz.join(&e.caminho),
                            todos: itens.iter().map(|c| self.raiz.join(c)).collect(),
                            da_arvore: Some((self.raiz.clone(), itens)),
                        },
                        {
                            let nome = e.nome.clone();
                            move |_, _, _, cx| cx.new(|_| crate::ide::FantasmaArquivo { nome: nome.clone() })
                        },
                    )
                    // saindo da janela, o arrasto passa para o sistema (soltar no Nautilus, no Slack, no navegador…)
                    .external_drag_payload(|a: &crate::ide::ArrastoArquivo, _, _| {
                        Some(gpui::ExternalDragPayload::Files(gpui::FileDragPaths::new(a.todos.iter().map(|p| (p.clone(), p.is_dir())))))
                    })
                    // arrastando por cima: a pasta (ou a do arquivo) vira o destino (`arvore_arrasto.rs`)
                    .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<crate::ide::ArrastoArquivo>, _, _| {
                        if ev.bounds.contains(&ev.event.position) {
                            this.arrasto_na_linha(&c3, tipo);
                        }
                    }))
                    // e arquivos de fora (o Explorador): vão copiados para lá
                    .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<gpui::ExternalPaths>, _, _| {
                        if ev.bounds.contains(&ev.event.position) {
                            this.arrasto_na_linha(&c4, tipo);
                        }
                    }))
                    .into_any_element(),
            );
            if aberta {
                self.desenhar_pasta(&e.caminho, nivel + 1, mud, pastas_mudadas, t, cx, out, ordem);
            }
        }
    }

    fn linha_campo(&self, campo: Entity<gpui_kit::component::input::InputState>, nivel: usize, t: &Tema) -> AnyElement {
        div()
            .flex()
            .items_center()
            .h(px(26.))
            .pl(px(10. + nivel as f32 * 16.))
            .pr(px(8.))
            .bg(t.hover)
            .child(div().flex_1().child(Input::new(&campo).with_size(Size::Size(px(t.fontes.ui_tamanho / 0.875)))))
            .into_any_element()
    }

    fn linha_mudanca(&self, m: &Mudanca, r: Option<String>, ativa: bool, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let (pasta, nome) = match m.caminho.rsplit_once('/') {
            Some((p, n)) => (p.to_string(), n.to_string()),
            None => (String::new(), m.caminho.clone()),
        };
        let cor = cor_do_git(t, m.tipo);
        let cor_nome = if matches!(m.tipo, TipoGit::Modificado | TipoGit::Adicionado | TipoGit::Novo | TipoGit::Apagado) { cor } else { t.texto };
        let (m1, m2, r1) = (m.clone(), m.caminho.clone(), r.clone());
        let apagado = m.tipo == TipoGit::Apagado;
        div()
            .id(SharedString::from(format!("mud:{}:{}", r.as_deref().unwrap_or(""), m.caminho)))
            .flex()
            .items_center()
            .gap(px(7.))
            .min_h(px(26.))
            .px(px(12.))
            .overflow_hidden()
            .when(ativa, |d| d.bg(t.selecionado))
            .when(!ativa, |d| d.hover(|d| d.bg(t.hover)))
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| this.abrir_diff(&m1, r1.clone(), ev.click_count() < 2, cx)))
            .when(!apagado && r.is_none(), |d| {
                let abs = self.raiz.join(&m.caminho);
                let nome_arrasto = nome.clone();
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                        this.menu_arquivos(vec![m2.clone()], f32::from(ev.position.x), f32::from(ev.position.y), false, cx);
                    }),
                )
                // arrastar o arquivo alterado: para o terminal (o caminho) ou, saindo da janela, para outro programa
                .on_drag(crate::ide::ArrastoArquivo { caminho: abs.clone(), todos: vec![abs], da_arvore: None }, move |_, _, _, cx| cx.new(|_| crate::ide::FantasmaArquivo { nome: nome_arrasto.clone() }))
                .external_drag_payload(|a: &crate::ide::ArrastoArquivo, _, _| Some(gpui::ExternalDragPayload::Files(gpui::FileDragPaths::new(a.todos.iter().map(|p| (p.clone(), p.is_dir()))))))
            })
            .child(div().w(px(12.)).flex_none().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(cor).flex().justify_center().child(m.tipo.letra()))
            .child(icones::de_arquivo(&nome, 16., t.escuro).when(apagado, |s| s.opacity(0.6)))
            .child(div().flex_shrink(1.).min_w_0().truncate().text_color(cor_nome).child(nome))
            .child(div().flex_1().min_w_0().truncate().text_size(px(t.fontes.ui_tamanho * 0.8125)).text_color(t.apagado).child(pasta))
            .children(m.mais.map(|n| div().flex_none().text_color(t.vc_criado).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.)).child(format!("+{n}"))))
            .children(m.menos.map(|n| div().flex_none().text_color(t.vc_apagado).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(12.)).child(format!("−{n}"))))
            .into_any_element()
    }

    fn historico_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let Some((branches, commits)) = self.historico.clone() else {
            return div().p(px(16.)).text_color(t.apagado).child("…").into_any_element();
        };
        let abertos = self.branches_abertos;
        let commit_aberto = self.commit_aberto.clone();
        let ativa = self.ativa().and_then(|i| self.abas.get(i)).map(|a| a.id.clone());
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .mx(px(8.))
                    .mt(px(4.))
                    .mb(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.linha_forte)
                    .child(
                        div()
                            .id("ide-branches")
                            .px(px(10.))
                            .py(px(6.))
                            .text_color(t.apagado)
                            .on_click(cx.listener(|this, _, _, cx| this.alternar_branches(cx)))
                            .child(format!("{} Branches ({})", if abertos { "▾" } else { "▸" }, branches.len())),
                    )
                    .when(abertos, |d| {
                        d.children(branches.into_iter().map(|b| {
                            div()
                                .flex()
                                .justify_between()
                                .gap(px(8.))
                                .px(px(10.))
                                .py(px(3.))
                                .text_size(px(t.fontes.ui_tamanho * 0.875))
                                .text_color(if b.atual { t.destaque } else { t.texto })
                                .child(div().min_w_0().truncate().child(if b.atual { format!("● {}", b.nome) } else { b.nome.clone() }))
                                .child(div().flex_none().text_color(t.apagado).child(quando(b.em)))
                        }))
                    }),
            )
            .child(self.stashes_el(t, cx))
            .child(self.tags_el(t, cx))
            .child(div().px(px(12.)).pt(px(6.)).pb(px(8.)).text_size(px(t.fontes.ui_tamanho * 0.8125)).text_color(t.apagado).child(tr!("Commits recentes")))
            .children(commits.into_iter().map(|c| {
                let aberto = commit_aberto.as_ref().is_some_and(|(s, _)| *s == c.sha);
                let sha = c.sha.clone();
                let c2 = c.clone();
                let seletor = format!("commit:{}", c.sha);
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(SharedString::from(format!("commit:{}", c.sha)))
                            .debug_selector(move || seletor.clone())
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .px(px(12.))
                            .py(px(6.))
                            .when(aberto, |d| d.bg(t.selecionado))
                            .when(!aberto, |d| d.hover(|d| d.bg(t.hover)))
                            .on_click(cx.listener(move |this, _, _, cx| this.alternar_commit(sha.clone(), cx)))
                            // copiar o SHA, reverter, criar branch a partir dele, checkout (`git_painel.rs`)
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                    this.menu_commit(c2.clone(), f32::from(ev.position.x), f32::from(ev.position.y), cx);
                                    cx.stop_propagation();
                                }),
                            )
                            .child(div().w_full().truncate().text_color(t.texto).child(c.assunto.clone()))
                            .child(div().text_size(px(t.fontes.ui_tamanho * 0.75)).text_color(t.apagado).child(format!("{} · {} · {}", c.curto, c.autor, quando(c.em)))),
                    )
                    .when(aberto, |d| {
                        let arquivos = commit_aberto.as_ref().map(|(_, f)| f.clone()).unwrap_or_default();
                        d.child(div().flex().flex_col().pt(px(2.)).pb(px(6.)).pl(px(10.)).children(arquivos.into_iter().map(|f| {
                            let a = ativa.as_deref() == Some(format!("diff:{}:{}", c.sha, f.caminho).as_str());
                            self.linha_mudanca(&f, Some(c.sha.clone()), a, t, cx)
                        })))
                    })
            }))
            .into_any_element()
    }

    /// O estado do git do arquivo de uma aba do editor (a cor do nome dela); nada nas abas do diff, das conversas, do Git
    /// e do GitHub, nem no arquivo sem alteração.
    pub(super) fn tipo_git_da_aba(&self, a: &Aba) -> Option<TipoGit> {
        if a.diff.is_some() || !matches!(a.vista, Vista::Editor(_) | Vista::Imagem(_) | Vista::Aviso(_)) {
            return None;
        }
        self.git.as_ref()?.mudancas.iter().find(|m| m.caminho == a.caminho).map(|m| m.tipo)
    }

    /// A barra das abas do grupo `g`: as abas (arrastáveis), o marcador de onde a aba arrastada cai e, à direita, o
    /// modo do diff, a prévia do Markdown e o "Dividir à direita".
    fn abas_el(&self, g: usize, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let abas = &self.abas;
        let ativa = self.ativa_do(g);
        let tem_diff = abas.iter().any(|a| a.grupo == g && a.diff.is_some());
        let md = ativa.and_then(|i| abas.get(i)).filter(|a| a.diff.is_none() && matches!(a.vista, Vista::Editor(_)) && eh_markdown(&a.caminho)).map(|a| a.previa);
        // com o editor dividido, a aba ativa do grupo em foco ganha uma risca em cima
        let marca_foco = self.grupos > 1 && g == self.grupo_foco;
        let arrastando = cx.has_active_drag() && self.arrasto.is_some();
        let alvo = self.alvo.filter(|a| arrastando && a.grupo == g);
        let marcador = || div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(t.foco);
        div()
            .flex()
            .flex_none()
            .items_stretch()
            .min_h(px(34.))
            .bg(t.abas)
            .border_b_1()
            .border_color(t.linha)
            // as abas rolam para o lado (a roda do mouse, em pé, vira rolagem de lado aqui); a ativa sempre aparece
            .child(
                div()
                    .id(SharedString::from(format!("abas-rolagem:{g}")))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_stretch()
                    .overflow_x_scroll()
                    .track_scroll(&self.rolagem_abas[g])
            .children(abas.iter().enumerate().filter(|(_, a)| a.grupo == g).map(|(i, a)| {
                let on = Some(i) == ativa;
                // a da conversa: o nome do agente e o ícone do Claude ou do terminal
                let conversa = match &a.vista {
                    Vista::Conversa(c) => Some(Ide::aba_da_conversa(c, on, t, cx)),
                    // a aba Git: o ícone do grafo
                    Vista::Git => Some((ico("git-graph").flex_none().size(px(15.)).text_color(if on { t.foco } else { t.apagado }).into_any_element(), tr!("Git").to_string())),
                    Vista::GitHub(c) => Some(Ide::aba_do_github(c, &a.caminho, on, t)),
                    _ => None,
                };
                let (icone_conversa, nome) = match conversa {
                    Some((icone, nome)) => (Some(icone), nome),
                    None => (None, a.caminho.rsplit('/').next().unwrap_or(&a.caminho).to_string()),
                };
                let eh_diff = a.diff.is_some();
                // a aba de um arquivo alterado tem a cor do git dele, como na árvore (e no VS Code)
                let cor_git = self.tipo_git_da_aba(a).map(|tipo| cor_do_git(t, tipo));
                let grupo = SharedString::from(format!("aba-g:{}:{g}", a.id));
                let arrastada = arrastando && self.arrasto.as_ref().is_some_and(|(id, de)| *id == a.id && *de == g);
                let fraca = cx.entity().downgrade();
                let (id_arrasto, nome_arrasto) = (a.id.clone(), nome.clone());
                div()
                    .id(SharedString::from(format!("aba:{}:{g}", a.id)))
                    // os testes de arrastar acham a aba por aqui (só nos testes)
                    .debug_selector(|| format!("aba:{}:{g}", a.id))
                    .group(grupo.clone())
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .pl(px(12.))
                    .pr(px(6.))
                    .border_r_1()
                    .border_color(t.linha)
                    .when(on, |d| d.bg(t.aba_ativa))
                    .when(arrastada, |d| d.opacity(0.5))
                    .text_size(px(t.fontes.ui_tamanho * 0.875))
                    .text_color(if on { t.texto } else { t.apagado })
                    .hover(|d| d.text_color(t.texto))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        this.ativar_aba(i, cx);
                        // clique duplo fixa a aba provisória
                        if ev.click_count() >= 2 {
                            this.fixar_aba(i, cx);
                        }
                    }))
                    // botão do meio fecha (no soltar, sobre a mesma aba, como no VS Code), como o "×"
                    .on_aux_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        if ev.is_middle_click() {
                            let p = ev.position();
                            this.fechar_aba(i, false, f32::from(p.x), f32::from(p.y) + 14., cx);
                        }
                    }))
                    // botão direito: na aba de uma sessão do Claude, as opções da sessão e da aba; na de um arquivo, fechar e
                    // reabrir
                    .on_mouse_down(MouseButton::Right, {
                        let id = a.id.clone();
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.menu_da_aba(id.clone(), g, f32::from(ev.position.x), f32::from(ev.position.y), cx);
                        })
                    })
                    // arrastar muda a ordem ou leva a aba para o outro grupo
                    .on_drag(ArrastoAba { id: id_arrasto, grupo: g }, move |a, _, _, cx| {
                        let id = a.id.clone();
                        let _ = fraca.update(cx, |ide: &mut Ide, cx| {
                            ide.arrasto = Some((id, g));
                            ide.alvo = None;
                            cx.notify();
                        });
                        let nome = nome_arrasto.clone();
                        cx.new(|_| crate::ide::FantasmaArquivo { nome })
                    })
                    .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<ArrastoAba>, _, cx| {
                        if ev.bounds.contains(&ev.event.position) {
                            let direita = ev.event.position.x > ev.bounds.center().x;
                            this.definir_alvo(grupos::alvo_sobre(&this.abas, i, direita), cx);
                        }
                    }))
                    .on_drop(cx.listener(|this, a: &ArrastoAba, window, cx| this.soltar_aba(a, window, cx)))
                    .when(on && marca_foco, |d| d.child(div().absolute().left_0().right_0().top_0().h(px(1.)).bg(t.foco)))
                    .when(alvo.is_some_and(|x| x.antes == Some(i)), |d| d.child(marcador()))
                    .child(match icone_conversa {
                        Some(i) => i,
                        None => icones::de_arquivo(&nome, 16., t.escuro).when(!on, |s| s.opacity(0.75)).into_any_element(),
                    })
                    .child({
                        let id = a.id.clone();
                        let cor = match cor_git {
                            Some(c) if on => c,
                            Some(c) => c.opacity(0.8),
                            None if eh_diff => t.vc_modificado,
                            None if on => t.texto,
                            None => t.apagado,
                        };
                        div().debug_selector(move || format!("aba-nome:{id}:{g}")).text_color(cor).when(a.provisoria, |d| d.italic()).child(nome)
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("fechar:{}:{g}", a.id)))
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .text_color(t.apagado)
                            .when(!on && !a.sujo, |d| d.invisible().group_hover(grupo.clone(), |s| s.visible()))
                            .hover(|d| d.bg(t.hover).text_color(t.texto))
                            .child(if a.sujo { "●" } else { "×" })
                            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let p = ev.position();
                                this.fechar_aba(i, false, f32::from(p.x), f32::from(p.y) + 14., cx);
                            })),
                    )
            }))
            // o resto da barra: soltar aqui põe a aba no fim do grupo
            .child(
                div()
                    .id(SharedString::from(format!("abas-fim:{g}")))
                    .debug_selector(|| format!("abas-fim:{g}"))
                    .relative()
                    .flex_1()
                    .min_w(px(24.))
                    .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<ArrastoAba>, _, cx| {
                        if ev.bounds.contains(&ev.event.position) {
                            this.definir_alvo(Some(Alvo { grupo: g, antes: None }), cx);
                        }
                    }))
                    .on_drop(cx.listener(|this, a: &ArrastoAba, window, cx| this.soltar_aba(a, window, cx)))
                    .when(alvo.is_some_and(|x| x.antes.is_none()), |d| d.child(marcador())),
            ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .pr(px(6.))
                    .when(tem_diff, |d| {
                        d.child(
                            div()
                                .id("ide-modo-diff")
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(6.))
                                .text_size(px(t.fontes.ui_tamanho * 0.8125))
                                .text_color(t.apagado)
                                .hover(|d| d.bg(t.hover).text_color(t.texto))
                                .on_click(cx.listener(|this, _, _, cx| this.trocar_modo_diff(cx)))
                                .child(if self.modo_diff == DiffMode::Split { tr!("Lado a lado") } else { tr!("Uma coluna") }),
                        )
                    })
                    .when_some(md, |d, previa| {
                        d.child(
                            div()
                                .id("ide-previa")
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(6.))
                                .text_size(px(t.fontes.ui_tamanho * 0.8125))
                                .text_color(if previa { t.texto } else { t.apagado })
                                .when(previa, |d| d.bg(t.selecionado))
                                .hover(|d| d.bg(t.hover).text_color(t.texto))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.focar_grupo(g, cx);
                                    this.alternar_previa(cx);
                                }))
                                .child(tr!("Prévia")),
                        )
                    })
                    .children(self.botoes_de_rodar(g, t, cx))
                    .when(self.grupos < MAX_GRUPOS, |d| {
                        d.child(
                            div()
                                .id("ide-dividir")
                                .size(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .hover(|d| d.bg(t.hover))
                                .tooltip(crate::dica::dica(crate::atalhos::com_tecla(cx, tr!("Dividir à direita"), crate::atalhos::Acao::DividirEditor)))
                                .on_click(cx.listener(|this, _, window, cx| this.dividir(window, cx)))
                                .child(ico("columns-2").size(px(15.)).text_color(t.apagado)),
                        )
                    }),
            )
            .into_any_element()
    }

    /// Um grupo do editor: a barra das abas e o conteúdo da aba ativa. Arrastando uma aba, uma camada por cima do
    /// conteúdo recebe o soltar: no outro grupo, leva a aba para ele; com um grupo só, a metade da direita divide.
    fn grupo_el(&self, g: usize, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let tem_abas = self.grupos > 1 || self.abas.iter().any(|a| a.grupo == g);
        let origem = self.arrasto.as_ref().map(|(_, de)| *de);
        let arrastando = cx.has_active_drag() && origem.is_some();
        let camada = arrastando.then(|| {
            let origem = origem.unwrap_or(0);
            // a sessão vinda do painel de baixo ou da janela solta: entra em qualquer grupo
            let de_fora = origem >= DE_PAINEL;
            let no_grupo = self.abas.iter().filter(|a| a.grupo == g).count();
            let alvo = self.alvo.filter(|a| a.antes.is_none());
            // com um grupo só, a metade da direita fica marcada (o grupo novo); no outro grupo (ou vinda de fora, neste),
            // ele todo
            let dividir = self.grupos == 1 && alvo.is_some_and(|a| a.grupo == 1);
            let mover = (self.grupos > 1 || de_fora) && origem != g && alvo.is_some_and(|a| a.grupo == g);
            let grupos = self.grupos;
            div()
                .id(SharedString::from(format!("ide-soltar:{g}")))
                .absolute()
                .inset_0()
                .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<ArrastoAba>, _, cx| {
                    if !ev.bounds.contains(&ev.event.position) {
                        return;
                    }
                    let direita = ev.event.position.x > ev.bounds.center().x;
                    let alvo = if de_fora && grupos == 1 {
                        // de fora: a metade da direita divide (com algo ficando à esquerda); o resto, neste grupo
                        Some(Alvo { grupo: if no_grupo > 0 && direita { 1 } else { 0 }, antes: None })
                    } else if grupos == 1 {
                        // dividir só faz sentido com outra aba ficando no grupo
                        (no_grupo > 1 && direita).then_some(Alvo { grupo: 1, antes: None })
                    } else {
                        (origem != g).then_some(Alvo { grupo: g, antes: None })
                    };
                    this.definir_alvo(alvo, cx);
                }))
                .on_drop(cx.listener(|this, a: &ArrastoAba, window, cx| this.soltar_aba(a, window, cx)))
                .when(dividir, |d| d.child(div().absolute().top_0().bottom_0().right_0().w(gpui::relative(0.5)).bg(t.foco.opacity(0.12)).border_1().border_color(t.foco.opacity(0.6))))
                .when(mover, |d| d.child(div().absolute().inset_0().bg(t.foco.opacity(0.12)).border_1().border_color(t.foco.opacity(0.6))))
        });
        // com o editor dividido, o da esquerda tem a largura da divisória e o da direita fica com o resto
        let proporcao = (self.grupos > 1 && g == 0).then_some(self.proporcao);
        div()
            .id(SharedString::from(format!("ide-grupo:{g}")))
            .debug_selector(|| format!("ide-grupo:{g}"))
            .when_some(proporcao, |d, p| d.flex_none().w(gpui::relative(p)))
            .when(proporcao.is_none(), |d| d.flex_1())
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when(g > 0, |d| d.border_l_1().border_color(t.linha))
            // clicar num grupo o põe em foco (o próximo arquivo aberto vai para ele)
            .capture_any_mouse_down(cx.listener(move |this, _, _, cx| this.focar_grupo(g, cx)))
            .when(tem_abas, |d| d.child(self.abas_el(g, t, cx)))
            .child(div().relative().flex_1().min_h_0().child(self.corpo(g, t, cx)).children(camada))
            .into_any_element()
    }

    /// A divisória entre os dois grupos: puxar muda as larguras (cada um com um mínimo); o duplo clique volta a metade
    /// a metade.
    fn divisoria_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let foco = t.foco;
        div()
            .id("ide-divisoria")
            .absolute()
            .top_0()
            .bottom_0()
            .left(gpui::relative(self.proporcao))
            .ml(px(-3.))
            .w(px(6.))
            .flex()
            .justify_center()
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .group("ide-divisoria")
            .child(div().w(px(2.)).h_full().group_hover("ide-divisoria", move |d| d.bg(foco.opacity(0.7))))
            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                if ev.click_count() >= 2 {
                    this.igualar_grupos(cx);
                }
            }))
            .on_drag(ArrastoDivisoria, |_, _, _, cx| cx.new(|_| crate::janela_movel::Nada))
            .into_any_element()
    }

    fn corpo(&self, g: usize, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let Some(i) = self.ativa_do(g) else {
            if self.grupos > 1 {
                return div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .items_center()
                    .justify_center()
                    .p(px(40.))
                    .text_size(px(t.fontes.ui_tamanho))
                    .text_color(t.apagado)
                    .child(div().max_w(px(320.)).text_center().child(tr!("Abra um arquivo na árvore ou arraste uma aba para cá.")))
                    .child(
                        div()
                            .id(SharedString::from(format!("fechar-grupo:{g}")))
                            .px(px(12.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .bg(t.el_fundo)
                            .hover(|d| d.bg(t.el_hover).text_color(t.texto))
                            .on_click(cx.listener(move |this, _, _, cx| this.fechar_grupo(g, cx)))
                            .child(tr!("Fechar o grupo")),
                    )
                    .into_any_element();
            }
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(40.))
                .text_size(px(t.fontes.ui_tamanho))
                .text_color(t.apagado)
                .child(div().max_w(px(320.)).text_center().child(trf!("Abra um arquivo na árvore, uma alteração ou use {tecla}.", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::BuscarArquivo))))
                .into_any_element();
        };
        let a = &&self.abas[i];
        let conteudo: AnyElement = match &a.vista {
            Vista::Editor(ed) if a.previa => {
                let texto = ed.read(cx).value().to_string();
                let c = crate::conversa::CoresTerm::do_tema(t);
                div()
                    .id("previa-md")
                    .size_full()
                    .overflow_y_scroll()
                    .px(px(32.))
                    .py(px(24.))
                    .text_size(px(t.fontes.ui_tamanho))
                    .line_height(gpui::relative(1.55))
                    .child(crate::markdown::render(&texto, &c.md))
                    .into_any_element()
            }
            // a trilha em cima, o editor com as linhas presas no alto e o minimapa na direita (`estrutura.rs`)
            Vista::Editor(ed) => div()
                .size_full()
                .flex()
                .flex_col()
                .when(a.diff.is_none(), |d| d.child(self.trilha_el(ed, &a.caminho, t, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(div()
                .id("ide-editor")
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .font_family(SharedString::from(t.fontes.editor.clone()))
                .text_size(px(t.fontes.editor_tamanho))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| this.menu_editor(f32::from(ev.position.x), f32::from(ev.position.y), cx)))
                // os comandos de edição do VS Code (Ctrl+/, Alt+↑/↓, Ctrl+D…) e a seleção em coluna com o botão do meio
                .map(|d| self.comandos_no_editor(d, ed, &a.caminho, a.diff.is_none(), cx))
                // a busca no arquivo (Ctrl+F, Ctrl+H) como a do VS Code (`localizar.rs`)
                .map(|d| self.localizar_no_editor(d, ed, a.diff.is_none(), cx))
                .child(
                    Editor::new(ed)
                        .appearance(false)
                        .bordered(false)
                        .h_full()
                        // os números das linhas com as cores do tema (o muted_foreground do kit fica para os campos)
                        .gutter_style(
                            gpui_kit::component::input::GutterStyle::default()
                                .with_line_number_color(t.editor.numero)
                                .with_active_line_number_color(t.editor.numero_atual),
                        )
                        // a altura da linha e as ligaduras do editor seguido (o VS Code); sem elas, as do gpui-kit
                        .when_some(t.fontes.editor_altura_linha, |e, a| e.line_height(px(a)))
                        .when(t.fontes.editor_ligaduras == Some(false), |e| e.font_features(gpui::FontFeatures::disable_ligatures())),
                )
                // "Mostrar autor das linhas": o autor da linha do cursor no fim dela (`git_aba/blame.rs`)
                .children(if a.diff.is_none() { self.autor_da_linha_el(&a.caminho, ed, t, cx) } else { None })
                .children(self.localizar_el(ed, t, cx))
                .children(self.linhas_presas_el(ed, &a.caminho, t, cx))
                .children(super::lsp::estrutura::assinatura_el(t, cx)))
                        .children(self.minimapa_el(ed, t, cx)),
                )
                .into_any_element(),
            Vista::Diff(st, ra, rd) => div()
                .size_full()
                .flex()
                .flex_col()
                .when(self.modo_diff == DiffMode::Split, |d| {
                    d.child(
                        div()
                            .flex()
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
                // os trechos, para incluir no commit um a um (`git_trechos_ui.rs`)
                .children(self.trechos_el(a, t, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .font_family(SharedString::from(t.fontes.editor.clone()))
                        .text_size(px(t.fontes.editor_tamanho))
                        .child(Diff::new(st).line_number(true).syntax_highlight(true).header_visible(false).change_background(true).hunk_separator(gpui_kit::component::diff::DiffHunkSeparator::Simple)),
                )
                .into_any_element(),
            Vista::Imagem(p) => div().size_full().flex().items_center().justify_center().p(px(24.)).overflow_hidden().child(img(p.clone()).max_w_full().max_h_full()).into_any_element(),
            Vista::Modelo3d(v) => v.clone().into_any_element(),
            // a conversa ocupa o grupo (a barra, o terminal ou a conversa nativa, como no painel)
            Vista::Conversa(c) => div().size_full().child(c.clone()).into_any_element(),
            Vista::Git => self.git_aba_el(t, cx),
            Vista::GitHub(c) => self.github_aba_el(c, t, cx),
            Vista::Aviso(m) => div().size_full().flex().items_center().justify_center().p(px(40.)).text_color(t.apagado).text_center().child(m.clone()).into_any_element(),
        };
        let conflito = a.conflito.then(|| {
            let nome = a.caminho.rsplit('/').next().unwrap_or(&a.caminho).to_string();
            div()
                .absolute()
                .top(px(10.))
                .left_0()
                .right_0()
                .px(px(8.))
                .flex()
                .justify_center()
                .child(
                    div()
                        // num grupo estreito, o texto encurta (com "…") e os botões descem de linha
                        .max_w_full()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .py(px(6.))
                        .pl(px(12.))
                        .pr(px(6.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(t.vc_modificado)
                        .bg(t.elevado)
                        .shadow_lg()
                        .text_size(px(t.fontes.ui_tamanho * 0.8125))
                        .child(div().mr(px(6.)).min_w_0().truncate().child(if a.recuperado {
                            trf!("{nome} mudou no disco desde a alteração não salva.", nome)
                        } else {
                            trf!("{nome} mudou no disco enquanto você editava (talvez um agente).", nome)
                        }))
                        .child(botao_conflito(t, "conflito-comparar", tr!("Comparar")).on_click(cx.listener(move |this, _, _, cx| this.comparar_com_disco(i, cx))))
                        .child(
                            botao_conflito(t, "conflito-manter", tr!("Manter a minha"))
                                .tooltip(crate::dica::dica(trf!("Fica com o texto daqui (o próximo {tecla} grava por cima do disco)", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::Salvar))))
                                .on_click(cx.listener(move |this, _, _, cx| this.manter_a_minha(i, cx))),
                        )
                        .when(!a.recuperado, |d| d.child(botao_conflito(t, "conflito-meu", tr!("Salvar a minha por cima")).on_click(cx.listener(move |this, _, _, cx| this.salvar_aba(i, true, cx)))))
                        .child(botao_conflito(t, "conflito-disco", tr!("Usar a do disco")).on_click(cx.listener(move |this, _, window, cx| this.descartar(i, window, cx)))),
                )
        });
        div().relative().size_full().child(conteudo).children(conflito).into_any_element()
    }

    fn busca_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (campo, sel) = self.busca.as_ref().map(|b| (b.campo.clone(), b.sel))?;
        let achados = self.achados(cx);
        let q_busca = campo.read(cx).value().trim().to_string();
        // "@": os símbolos do arquivo aberto (`estrutura.rs`), no lugar dos arquivos
        let simbolos = q_busca.starts_with('@').then(|| self.lista_de_simbolos(&q_busca, sel, t, cx));
        let carregando = !self.arquivos.is_some() && simbolos.is_none();
        let mud = self.mudancas();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.))
                .bg(gpui::rgba(0x00000033))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.fechar_busca(cx)))
                .child(
                    div()
                        .id("ide-busca")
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
                        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                            match e.keystroke.key.as_str() {
                                "escape" => this.fechar_busca(cx),
                                "down" => this.mover_busca(1, cx),
                                "up" => this.mover_busca(-1, cx),
                                _ => return,
                            }
                            cx.stop_propagation();
                        }))
                        .child(div().px(px(6.)).py(px(4.)).border_b_1().border_color(t.linha).child(Input::new(&campo).appearance(false).with_size(Size::Size(px(t.fontes.ui_tamanho / 0.875)))))
                        .child(
                            div()
                                .id("ide-busca-lista")
                                .overflow_y_scroll()
                                .p(px(4.))
                                .when(carregando, |d| d.child(div().px(px(14.)).py(px(12.)).text_color(t.apagado).child("…")))
                                .when_some(simbolos, |d, s| d.children(s))
                                .when(!carregando && achados.is_empty() && !q_busca.starts_with('@'), |d| {
                                    // ":42" (o Ctrl+G): ir para a linha no editor ativo
                                    let q = campo.read(cx).value().trim().to_string();
                                    let aviso = if q.starts_with(':') {
                                        match super::comandos_editor::linha_e_coluna(&q) {
                                            Some((l, _)) => trf!("Ir para a linha {linha} (Enter)", linha = l),
                                            None => tr!("Digite o número da linha (e :coluna, se quiser)").to_string(),
                                        }
                                    } else {
                                        tr!("Nenhum arquivo com esse nome.").to_string()
                                    };
                                    d.child(div().px(px(14.)).py(px(12.)).text_color(t.apagado).child(aviso))
                                })
                                .children(achados.into_iter().enumerate().map(|(i, f)| {
                                    let (pasta, nome) = match f.rsplit_once('/') {
                                        Some((p, n)) => (p.to_string(), n.to_string()),
                                        None => (String::new(), f.clone()),
                                    };
                                    let cor = mud.get(&f).map(|m| cor_do_git(t, m.tipo)).unwrap_or(t.texto);
                                    let f2 = f.clone();
                                    div()
                                        .id(SharedString::from(format!("busca:{f}")))
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .px(px(10.))
                                        .py(px(4.))
                                        .rounded(px(6.))
                                        .when(i == sel, |d| d.bg(t.selecionado))
                                        .hover(|d| d.bg(t.hover))
                                        .on_click(cx.listener(move |this, _, window, cx| this.escolher_busca(&f2, window, cx)))
                                        .child(icones::de_arquivo(&nome, 16., t.escuro))
                                        .child(div().flex_none().text_color(cor).child(nome))
                                        .child(div().min_w_0().truncate().text_size(px(t.fontes.ui_tamanho * 0.8125)).text_color(t.apagado).child(pasta))
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn confirmacao_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.confirmacao.as_ref()?;
        let (titulo, texto, botao, neutro) = (c.titulo.clone(), c.texto.clone(), c.botao.clone(), c.neutro);
        let outra = c.outra.as_ref().map(|(r, _)| r.clone());
        let nao_perguntar = c.nao_perguntar.as_ref().map(|(m, _)| *m);
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.))
                .bg(gpui::rgba(0x00000033))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.responder_confirmacao(false, cx)))
                .child(
                    div()
                        .w(px(420.))
                        .h_auto()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .p(px(16.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(titulo))
                        .when(!texto.is_empty(), |d| d.child(div().text_color(t.apagado).text_size(px(t.fontes.ui_tamanho * 0.875)).child(texto)))
                        // "Não perguntar de novo" (mover arrastando na árvore)
                        .when_some(nao_perguntar, |d, marcada| {
                            d.child(
                                div()
                                    .id("conf-nao-perguntar")
                                    .debug_selector(|| "conf-nao-perguntar".into())
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(px(t.fontes.ui_tamanho * 0.875))
                                    .text_color(t.texto)
                                    .on_click(cx.listener(|this, _, _, cx| this.alternar_nao_perguntar(cx)))
                                    .child(
                                        div()
                                            .size(px(14.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(3.))
                                            .border_1()
                                            .border_color(if marcada { t.foco } else { t.linha_forte })
                                            .when(marcada, |d| d.bg(t.foco))
                                            .when(marcada, |d| d.child(ico("check").size(px(11.)).text_color(t.janela))),
                                    )
                                    .child(tr!("Não perguntar de novo")),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .mt(px(4.))
                                .child(div().id("conf-nao").debug_selector(|| "conf-nao".into()).px(px(12.)).py(px(4.)).rounded(px(6.)).bg(t.el_fundo).hover(|d| d.bg(t.el_hover)).on_click(cx.listener(|this, _, _, cx| this.responder_confirmacao(false, cx))).child(tr!("Cancelar")))
                                .when_some(outra, |d, rotulo| {
                                    d.child(div().id("conf-outra").debug_selector(|| "conf-outra".into()).px(px(12.)).py(px(4.)).rounded(px(6.)).bg(t.el_fundo).hover(|d| d.bg(t.el_hover)).on_click(cx.listener(|this, _, _, cx| this.responder_outra(cx))).child(rotulo))
                                })
                                .child(div().id("conf-sim").debug_selector(|| "conf-sim".into()).px(px(12.)).py(px(4.)).rounded(px(6.)).bg(t.el_fundo).text_color(if neutro { t.texto } else { t.erro }).hover(|d| d.bg(t.el_hover)).on_click(cx.listener(|this, _, _, cx| this.responder_confirmacao(true, cx))).child(botao)),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Render for Ide {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.antes_de_desenhar(window, cx);
        let t = Tema::global(cx).clone();
        let lado: Vec<AnyElement> = match self.painel {
            Painel::Arquivos => self.arvore(&t, cx),
            Painel::Alteracoes => vec![self.git_el(&t, window, cx)],
            Painel::Historico => vec![self.historico_el(&t, cx)],
            Painel::Tarefas => Vec::new(),
            Painel::Buscar => vec![self.procura_el(&t, window, cx)],
        };
        let em_tarefas = self.painel == Painel::Tarefas;
        let em_arvore = self.painel == Painel::Arquivos;
        let raiz_na_zona = self.zona_do_arrasto().is_some_and(|z| z == self.pasta_foco());
        // o Buscar tem a lista virtual dele (com a rolagem própria) embaixo dos campos
        let em_busca = self.painel == Painel::Buscar;
        // o painel do git tem a lista dele (que rola) entre o topo e a caixa de commit
        let em_git = self.painel == Painel::Alteracoes;
        let v = window.viewport_size();
        let menu = self.menu.as_ref().map(|m| {
            let fraca = cx.entity().downgrade();
            let el = crate::menu::render(m, &t, f32::from(v.width), f32::from(v.height), move |_, cx| {
                let f = fraca.clone();
                cx.defer(move |cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.fechar_menu(cx));
                });
            });
            // o menu é posto em coordenadas da janela, por cima de tudo
            deferred(anchored().position(point(px(0.), px(0.))).child(div().size_full().child(el))).with_priority(2)
        });
        let nota = self.nota_ativa().map(|(texto, erro)| {
            div()
                .absolute()
                .right(px(12.))
                .bottom(px(12.))
                .max_w(gpui::relative(0.6))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(if erro { t.vc_apagado } else { t.linha_forte })
                .bg(t.elevado)
                .text_size(px(13.))
                .text_color(t.texto)
                .child(texto)
        });
        div()
            .id("ide")
            .track_focus(&self.foco)
            .key_context("Ide")
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.teclas_antes(e, window, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.teclas(e, window, cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(self.cabecalho(&t, cx))
            .when(em_tarefas, |d| d.child(div().flex_1().min_h_0().child(self.tarefas.clone())))
            .when(!em_tarefas, |d| d.child(
                self.ouvir_arrasto_do_lado(div(), cx)
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.lado_com_alca(
                        div().relative().size_full().child(div()
                            .id("ide-lado")
                            .size_full()
                            .when(!em_busca && !em_git, |d| d.overflow_y_scroll().track_scroll(&self.rolagem_lado).pt(px(4.)).pb(px(24.)))
                            .when(em_busca || em_git, |d| d.flex().flex_col())
                            .bg(t.painel)
                            .border_r_1()
                            .border_color(t.linha)
                            .when(em_arvore, |d| {
                                d.debug_selector(|| "ide-lado".into())
                                    .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| this.menu_fundo(f32::from(ev.position.x), f32::from(ev.position.y), cx)))
                                    // arrastar itens da árvore para uma pasta dela (no vazio: a pasta de cima)
                                    .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<crate::ide::ArrastoArquivo>, window, cx| this.arrasto_no_fundo(ev, window, cx)))
                                    .on_drop(cx.listener(|this, a: &crate::ide::ArrastoArquivo, window, cx| this.soltar_na_arvore(a, window, cx)))
                                    // arquivos e pastas de fora (o Explorador): copiados para a pasta embaixo do mouse
                                    .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<gpui::ExternalPaths>, window, cx| this.de_fora_no_fundo(ev, window, cx)))
                                    .on_drop(cx.listener(|this, p: &gpui::ExternalPaths, _, cx| this.soltar_de_fora(p, cx)))
                                    .when(raiz_na_zona, |d| d.bg(t.painel.blend(t.foco.opacity(0.10))))
                            })
                            .children(lado))
                            // a barra de rolagem à vista (aparece com o mouse em cima ou rolando), que também se arrasta
                            .when(!em_busca && !em_git, |d| d.child(
                                div().absolute().inset_0().child(
                                    gpui_kit::component::scroll::Scrollbar::vertical(&self.rolagem_lado)
                                        .id("ide-lado-barra")
                                        .mode(gpui_kit::component::scroll::ScrollbarMode::Hover)
                                        .viewport_from_layout(),
                                ),
                            )),
                        &t,
                        cx,
                    ))
                    .child({
                        let grupos: Vec<AnyElement> = (0..self.grupos).map(|g| self.grupo_el(g, &t, cx)).collect();
                        // arrastando uma aba para fora das barras e dos grupos, ela não cai em lugar nenhum
                        let editores = div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<ArrastoAba>, _, cx| {
                                // a sessão arrastada do painel de baixo ou da janela solta: os grupos passam a recebê-la
                                let a = ev.drag(cx);
                                if a.de_fora() && a.agente().is_some() && this.arrasto.as_ref().is_none_or(|(id, de)| *id != a.id || *de != a.grupo) {
                                    this.arrasto = Some((a.id.clone(), a.grupo));
                                    cx.notify();
                                }
                                this.definir_alvo(None, cx);
                            }))
                            // puxando a divisória entre os grupos
                            .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<ArrastoDivisoria>, _, cx| {
                                let x = f32::from(ev.event.position.x - ev.bounds.left());
                                this.puxar_divisoria(x, f32::from(ev.bounds.size.width), cx);
                            }))
                            .children(grupos)
                            .when(self.grupos > 1, |d| d.child(self.divisoria_el(&t, cx)))
                            // arrastando a aba da conversa: a faixa de baixo a leva para o painel embaixo da IDE
                            .children(self.faixa_embaixo(&t, cx));
                        // a saída do que o ▶ rodou fica embaixo dos editores
                        self.com_a_saida(editores, &t, cx)
                    }),
            ))
            .children(self.busca_el(&t, cx))
            .children(self.historico_local_el(&t, cx))
            .children(lsp::renomear_el(&t, cx))
            .children(cartao::el(&t, window, cx))
            .children(self.git_extra_el(&t, cx))
            .children(self.confirmacao_el(&t, cx))
            .children(self.pedido_el(&t, cx))
            .children(self.reword_el(&t, cx))
            .children(self.form_pr_el(&t, cx))
            .children(nota)
            .children(menu)
    }
}
