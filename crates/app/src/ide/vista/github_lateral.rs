//! O GitHub no painel lateral do git (só num repositório com remoto do github.com): o botão "GitHub" (a aba,
//! `github_aba`), os checks da branch atual (✓, ✗ ou ●, que só atualizam com um clique, e a lista com Abrir, Ver o log
//! da falha e Rodar de novo), "Abrir no GitHub" (o repositório, a branch, comparar e criar pull request no site) e
//! "Criar pull request" (o formulário por cima da IDE: título e descrição a partir dos commits, a base entre as
//! branches do remoto, rascunho; sem a branch publicada, publica antes). E os itens "Abrir no GitHub" dos menus do
//! editor, da árvore e do Histórico (só montam a URL a partir do remoto: funcionam sem o `gh`).

use super::github_aba::{botao, erro_el, girando, glifo, ico, Carga, FormPr};
use super::*;
use crate::ide::git_acoes as ga;
use crate::ide::github::{self as gh, EstadoCheck, FalhaGh, NovoPr};
use gpui_kit::component::input::Textarea;

impl Ide {
    // ------------------------------------------------------------ os checks da branch

    /// Busca os checks da branch atual (o clique no indicador ou no botão de atualizar).
    pub(super) fn atualizar_checks(&mut self, cx: &mut Context<Self>) {
        self.gh.checks_abertos = true;
        if !self.gh_instalado() {
            cx.notify();
            return;
        }
        let Some(branch) = self.gh.local.as_ref().and_then(|l| l.branch_remota.clone().or_else(|| l.branch.clone())) else { return };
        let pediu = self.rodar_gh(None, move |c| gh::checks_da_branch(&c.gh, &c.raiz, &c.repo, &branch), |ide, r, _| {
            ide.gh.checks = Some(match r {
                Ok(v) => Carga::Pronto(v),
                Err(e) => Carga::Erro(e),
            });
        }, cx);
        if pediu {
            self.gh.checks = Some(Carga::Carregando);
        }
        cx.notify();
    }

    /// O clique no indicador: a primeira vez busca; depois abre e fecha a lista.
    pub(super) fn clicar_checks(&mut self, cx: &mut Context<Self>) {
        if self.gh.checks.is_none() {
            self.atualizar_checks(cx);
        } else {
            self.gh.checks_abertos = !self.gh.checks_abertos;
            cx.notify();
        }
    }

    /// "Ver o log da falha": `gh run view --log-failed`, numa aba de texto.
    pub(super) fn ver_log_da_falha(&mut self, run: u64, nome: String, cx: &mut Context<Self>) {
        self.rodar_gh(
            Some(tr!("Buscando o log da falha…").into()),
            move |c| gh::log_da_falha(&c.gh, &c.raiz, &c.repo, run),
            move |ide, r, cx| match r {
                Ok(t) if t.trim().is_empty() => ide.nota(tr!("O log da falha veio vazio.").into()),
                Ok(t) => ide.abrir_log(run, nome, t, cx),
                Err(e) => ide.gh.erro = Some(e),
            },
            cx,
        );
    }

    /// "Rodar de novo" pergunta antes (`gh run rerun`; numa que falhou, só os jobs que falharam).
    pub(super) fn pedir_rodar_de_novo(&mut self, run: u64, nome: String, falhou: bool, cx: &mut Context<Self>) {
        self.menu = None;
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Rodar {nome} de novo?", nome),
            texto: if falhou { tr!("Só os jobs que falharam rodam de novo no GitHub Actions (gh run rerun --failed).").into() } else { tr!("A execução inteira roda de novo no GitHub Actions (gh run rerun).").into() },
            botao: tr!("Rodar de novo").into(),
            acao: Rc::new(move |ide, cx| {
                ide.rodar_gh(
                    Some(tr!("Pedindo para rodar de novo…").into()),
                    move |c| gh::rodar_de_novo(&c.gh, &c.raiz, &c.repo, run, falhou),
                    |ide, r, cx| match r {
                        Ok(()) => {
                            ide.nota(tr!("Pedido: vai rodar de novo.").into());
                            // o resultado novo aparece no próximo clique em atualizar; o que estava à vista fica velho
                            if ide.gh.checks.is_some() {
                                ide.atualizar_checks(cx);
                            }
                        }
                        Err(e) => ide.gh.erro = Some(e),
                    },
                    cx,
                );
            }),
            outra: None,
            nao_perguntar: None,
            neutro: true,
        });
        cx.notify();
    }

    // ------------------------------------------------------------ Abrir no GitHub (local: só a URL)

    /// O menu do botão "Abrir no GitHub" do painel: o repositório, a branch e comparar para criar o pull request.
    pub(super) fn menu_abrir_no_github(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(l) = self.gh.local.clone() else { return };
        let Some(repo) = l.repo.clone() else { return };
        let fraca = cx.entity().downgrade();
        let abrir = |url: String| {
            let fraca = fraca.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = fraca.update(cx, |ide: &mut Ide, cx| ide.abrir_no_navegador(&url, cx));
            }
        };
        let nao_publicada = (!l.publicada()).then(|| tr!("A branch ainda não foi publicada").to_string());
        let branch = l.branch_remota.clone().or_else(|| l.branch.clone());
        let mut itens = vec![ItemMenu::novo(tr!("O repositório"), abrir(repo.url())).dica(Some(repo.url()))];
        if let Some(b) = &branch {
            itens.push(ItemMenu::novo(trf!("A branch {b}", b), abrir(repo.url_branch(b))).desativado(!l.publicada()).dica(nao_publicada.clone()));
            if let Some(base) = l.padrao.clone().filter(|p| p != b) {
                itens.push(ItemMenu::novo(tr!("Comparar e criar pull request"), abrir(repo.url_comparar(&base, b))).desativado(!l.publicada()).dica(nao_publicada.or_else(|| Some(trf!("{base} ← {b}", base, b)))));
            }
        }
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// "Abrir no GitHub" do arquivo (o editor com as linhas da seleção; a árvore sem): `None` sem remoto do GitHub.
    pub(super) fn item_github_arquivo(&self, caminho: &str, linhas: Option<(usize, usize)>, cx: &mut Context<Self>) -> Option<ItemMenu> {
        let l = self.gh.local.as_ref()?;
        let repo = l.repo.as_ref()?;
        let url = repo.url_arquivo(&l.referencia()?, &l.caminho_no_repo(caminho), linhas);
        let fraca = cx.entity().downgrade();
        let dica = (!l.publicada()).then(|| tr!("A branch não está publicada: o link usa o commit, que pode não estar no GitHub ainda.").to_string());
        Some(
            ItemMenu::novo(tr!("Abrir no GitHub"), move |_, cx| {
                let _ = fraca.update(cx, |ide: &mut Ide, cx| ide.abrir_no_navegador(&url, cx));
            })
            .dica(dica),
        )
    }

    /// "Abrir no GitHub" de um commit (o menu do Histórico).
    pub(super) fn item_github_commit(&self, sha: &str, cx: &mut Context<Self>) -> Option<ItemMenu> {
        let url = self.repo_github()?.url_commit(sha);
        let fraca = cx.entity().downgrade();
        Some(ItemMenu::novo(tr!("Abrir no GitHub"), move |_, cx| {
            let _ = fraca.update(cx, |ide: &mut Ide, cx| ide.abrir_no_navegador(&url, cx));
        }))
    }

    // ------------------------------------------------------------ criar pull request

    /// Abre o formulário: as bases (as branches do remoto, sem rede), a padrão já escolhida e o título e a descrição
    /// a partir dos commits. Só quando o remoto não diz a padrão é que o `gh` é chamado (`gh repo view`).
    pub(super) fn abrir_form_pr(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.gh.local.clone() else { return };
        let Some(branch) = l.branch.clone() else { return };
        let gh_ok = self.gh_instalado();
        self.gh.form_pr = Some(FormPr { branch: branch.clone(), publicada: l.publicada(), bases: Vec::new(), base: None, rascunho: false, carregando: gh_ok, titulo: None, corpo: None, preencher: None, erro: None });
        if !gh_ok {
            cx.notify();
            return;
        }
        let pediu = self.rodar_gh(
            None,
            move |c| {
                let bases: Vec<String> = gh::branches_do_remoto(&c.raiz, &c.local.remoto).into_iter().filter(|b| *b != branch).collect();
                let padrao = match c.local.padrao.clone() {
                    Some(p) => Some(p),
                    None => gh::branch_padrao(&c.gh, &c.raiz, &c.repo).ok(),
                };
                let base = padrao.clone().or_else(|| bases.first().cloned());
                let commits = base.as_ref().map(|b| gh::commits_para_pr(&c.raiz, &format!("{}/{b}", c.local.remoto))).unwrap_or_default();
                let mut bases = bases;
                if let Some(p) = &padrao
                    && !bases.contains(p)
                {
                    bases.insert(0, p.clone());
                }
                Ok::<_, FalhaGh>((bases, base, gh::sugestao_de_pr(&branch, &commits)))
            },
            |ide, r, _| {
                let Some(f) = ide.gh.form_pr.as_mut() else { return };
                f.carregando = false;
                match r {
                    Ok((bases, base, sugestao)) => {
                        f.bases = bases;
                        f.base = base;
                        f.preencher = Some(sugestao);
                    }
                    Err(e) => f.erro = Some(e),
                }
            },
            cx,
        );
        if !pediu {
            self.gh.form_pr = None;
        }
        cx.notify();
    }

    fn fechar_form_pr(&mut self, cx: &mut Context<Self>) {
        self.gh.form_pr = None;
        cx.notify();
    }

    /// O menu das bases (as branches do remoto).
    fn menu_bases(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(f) = &self.gh.form_pr else { return };
        let fraca = cx.entity().downgrade();
        let cor = Tema::global(cx).foco;
        let itens = f
            .bases
            .iter()
            .take(40)
            .map(|b| {
                let (fraca, b2) = (fraca.clone(), b.clone());
                let item = ItemMenu::novo(b.clone(), move |_, cx| {
                    let _ = fraca.update(cx, |ide: &mut Ide, cx| {
                        if let Some(f) = ide.gh.form_pr.as_mut() {
                            f.base = Some(b2.clone());
                        }
                        cx.notify();
                    });
                });
                item.simbolo(if f.base.as_ref() == Some(b) { crate::menu::Simbolo::Icone("check", cor) } else { crate::menu::Simbolo::Vazio })
            })
            .collect();
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// Cria o pull request (publicando a branch antes, se ela não está no remoto).
    pub(super) fn enviar_pr(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.gh.form_pr else { return };
        let titulo = f.titulo.as_ref().map(|t| t.read(cx).value().trim().to_string()).unwrap_or_default();
        let corpo = f.corpo.as_ref().map(|t| t.read(cx).value().to_string()).unwrap_or_default();
        let Some(base) = f.base.clone() else { return };
        if titulo.is_empty() || f.carregando {
            return;
        }
        let publicar = !f.publicada;
        let p = NovoPr { titulo, corpo, base, branch: f.branch.clone(), rascunho: f.rascunho };
        let rotulo = if publicar { tr!("Publicando e criando o pull request…") } else { tr!("Criando o pull request…") };
        self.rodar_gh(
            Some(rotulo.into()),
            move |c| {
                if publicar {
                    ga::publicar(&c.raiz, &c.local.remoto, &p.branch)?;
                }
                gh::criar_pr(&c.gh, &c.raiz, &c.repo, &p)
            },
            move |ide, r, cx| {
                match r {
                    Ok(url) => {
                        ide.gh.form_pr = None;
                        ide.nota(trf!("Pull request criado: {url}", url));
                        ide.gh.prs.clear();
                        if ide.abas.iter().any(|a| a.id == super::github_aba::ID_ABA) {
                            ide.atualizar_github(cx);
                        }
                    }
                    Err(e) => {
                        if let Some(f) = ide.gh.form_pr.as_mut() {
                            f.erro = Some(e);
                        }
                    }
                }
                if publicar {
                    ide.depois_de_operar(cx);
                }
            },
            cx,
        );
    }

    // ------------------------------------------------------------ o desenho

    /// A faixa do GitHub no topo do painel do git (só com um remoto do github.com).
    pub(super) fn github_lateral_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let l = self.gh.local.as_ref()?;
        l.repo.as_ref()?;
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let sem_gh = matches!(self.gh.programa, Some(None));
        let (glifo_txt, cor, texto) = match &self.gh.checks {
            None => ("○", t.apagado, tr!("Checks").to_string()),
            Some(Carga::Carregando) => ("", t.apagado, tr!("Checks").to_string()),
            Some(Carga::Erro(_)) => ("!", t.erro, tr!("Checks").to_string()),
            Some(Carga::Pronto(c)) => {
                let (g, cor) = glifo(c.resumo(), t);
                let ok = c.checks.iter().filter(|x| x.estado == EstadoCheck::Passou).count();
                let texto = if c.checks.is_empty() { tr!("Sem checks").to_string() } else { format!("{ok}/{}", c.checks.len()) };
                (g, cor, texto)
            }
        };
        let carregando = matches!(self.gh.checks, Some(Carga::Carregando));
        let ocupado = self.gh.ocupado.is_some();
        let linha = div()
            .flex()
            .items_center()
            .gap(px(6.))
            // o botão dividido: à esquerda a aba do GitHub (pelo gh); à direita, abrir no GitHub (o navegador)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_stretch()
                    .child(
                        botao("gh-abrir", t)
                            .debug_selector(|| "gh-abrir".into())
                            .rounded_none()
                            .rounded_l(px(6.))
                            .text_color(t.texto)
                            .tooltip(crate::dica::dica(tr!("Pull requests e issues numa aba (pelo gh)")))
                            .on_click(cx.listener(|this, _, _, cx| this.abrir_github(cx)))
                            .child(ico("github").size(px(13.)).text_color(t.texto))
                            .child(tr!("GitHub")),
                    )
                    .child(
                        botao("gh-abrir-no-github", t)
                            .debug_selector(|| "gh-abrir-no-github".into())
                            .rounded_none()
                            .rounded_r(px(6.))
                            .px(px(7.))
                            .border_l_1()
                            .border_color(t.linha_forte)
                            .tooltip(crate::dica::dica(tr!("Abrir no GitHub")))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.menu_abrir_no_github(f32::from(ev.position.x), f32::from(ev.position.y), cx);
                                cx.stop_propagation();
                            }))
                            .child(ico("external-link").size(px(13.)).text_color(t.texto)),
                    ),
            )
            .child(
                div()
                    .id("gh-checks")
                    .debug_selector(|| "gh-checks".into())
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(t.el_fundo)
                    .hover(|d| d.bg(t.el_hover))
                    .tooltip(crate::dica::dica(tr!("Os checks do CI desta branch (gh). Só atualiza com um clique.")))
                    .on_click(cx.listener(|this, _, _, cx| this.clicar_checks(cx)))
                    .when(carregando, |d| d.child(girando(t, "gh-checks-girando-lado")))
                    .when(!carregando, |d| d.child(div().debug_selector(|| "gh-checks-glifo".into()).flex_none().font_weight(FontWeight::BOLD).text_color(cor).child(glifo_txt)))
                    .child(div().min_w_0().truncate().text_size(pequeno).text_color(t.texto).child(texto)),
            )
            .child(
                div()
                    .id("gh-checks-atualizar")
                    .debug_selector(|| "gh-checks-atualizar".into())
                    .flex_none()
                    .p(px(4.))
                    .rounded(px(4.))
                    .hover(|d| d.bg(t.hover))
                    .tooltip(crate::dica::dica(tr!("Atualizar os checks")))
                    .on_click(cx.listener(|this, _, _, cx| this.atualizar_checks(cx)))
                    .child(ico("refresh-cw").size(px(13.)).text_color(t.apagado)),
            );
        let lista = self.gh.checks_abertos.then(|| {
            let dentro: AnyElement = if sem_gh {
                self.instalar_gh_el(t, cx)
            } else {
                match &self.gh.checks {
                    None | Some(Carga::Carregando) => div().p(px(8.)).text_size(pequeno).text_color(t.apagado).child(tr!("Carregando…")).into_any_element(),
                    Some(Carga::Erro(e)) => erro_el(e, "gh-checks-erro-lado", t, None),
                    Some(Carga::Pronto(c)) if c.checks.is_empty() => div().p(px(8.)).text_size(pequeno).text_color(t.apagado).child(tr!("Nenhum check nesta branch.")).into_any_element(),
                    Some(Carga::Pronto(c)) => div()
                        .flex()
                        .flex_col()
                        .child(div().px(px(8.)).pt(px(4.)).text_size(px(t.fontes.ui_tamanho * 0.75)).text_color(t.apagado).child(if c.do_pr { tr!("Do pull request desta branch") } else { tr!("Últimas execuções nesta branch") }))
                        .child(self.checks_el(&c.checks, "lado", t, cx))
                        .into_any_element(),
                }
            };
            div().id("gh-checks-lista").debug_selector(|| "gh-checks-lista".into()).max_h(px(240.)).overflow_y_scroll().rounded(px(6.)).border_1().border_color(t.linha_forte).text_size(pequeno).child(dentro)
        });
        let tem_aba = self.abas.iter().any(|a| a.id == super::github_aba::ID_ABA);
        let erro = self.gh.erro.as_ref().filter(|_| !tem_aba).map(|e| {
            erro_el(e, "gh-erro-lado", t, Some(Box::new(cx.listener(|this, _, _, cx| {
                this.gh.erro = None;
                cx.notify();
            }))))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(linha)
                .children(lista)
                .when(l.pode_criar_pr(), |d| {
                    d.child(
                        botao("gh-criar-pr", t)
                            .debug_selector(|| "gh-criar-pr".into())
                            .text_color(t.texto)
                            .when(ocupado, |d| d.opacity(0.6))
                            .tooltip(crate::dica::dica(tr!("Abre o formulário do pull request desta branch (gh pr create)")))
                            .when(!ocupado, |d| d.on_click(cx.listener(|this, _, _, cx| this.abrir_form_pr(cx))))
                            .child(ico("git-pull-request-create").size(px(13.)).text_color(t.texto))
                            .child(tr!("Criar pull request")),
                    )
                })
                .children(self.gh.ocupado.clone().filter(|_| !tem_aba).map(|o| div().flex().items_center().gap(px(6.)).text_size(pequeno).text_color(t.apagado).child(girando(t, "gh-ocupado-lado")).child(o)))
                .children(erro)
                .into_any_element(),
        )
    }

    /// O formulário de criar pull request, por cima da IDE.
    pub(super) fn form_pr_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.gh.form_pr.as_ref()?;
        let sem_gh = matches!(self.gh.programa, Some(None));
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let ocupado = self.gh.ocupado.is_some();
        let titulo_ok = f.titulo.as_ref().is_some_and(|c| !c.read(cx).value().trim().is_empty());
        let pode = !ocupado && !f.carregando && titulo_ok && f.base.is_some() && !sem_gh;
        let base = f.base.clone().unwrap_or_else(|| "…".into());
        let rascunho = f.rascunho;
        let url_comparar = self.gh.local.as_ref().and_then(|l| l.repo.as_ref().map(|r| r.url_comparar(&base, &f.branch)));
        let corpo: AnyElement = if sem_gh {
            self.instalar_gh_el(t, cx)
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(pequeno)
                        .text_color(t.apagado)
                        .child(tr!("Juntar em"))
                        .child(
                            botao("gh-pr-base", t)
                                .debug_selector(|| "gh-pr-base".into())
                                .py(px(2.))
                                .text_color(t.texto)
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                    this.menu_bases(f32::from(ev.position.x), f32::from(ev.position.y), cx);
                                    cx.stop_propagation();
                                }))
                                .child(ico("git-branch").size(px(12.)).text_color(t.texto))
                                .child(base.clone())
                                .child(ico("chevron-down").size(px(12.)).text_color(t.texto)),
                        )
                        .child(format!("← {}", f.branch)),
                )
                .when(!f.publicada, |d| d.child(div().text_size(pequeno).text_color(t.vc_modificado).child(trf!("{branch} ainda não está no remoto: ela será publicada (git push -u) antes de criar o pull request.", branch = f.branch))))
                .when(f.carregando, |d| d.child(div().flex().items_center().gap(px(6.)).text_size(pequeno).text_color(t.apagado).child(girando(t, "gh-pr-girando")).child(tr!("Carregando…"))))
                .children(f.titulo.clone().map(|c| div().debug_selector(|| "gh-pr-titulo".into()).child(Input::new(&c))))
                .children(f.corpo.clone().map(|c| div().debug_selector(|| "gh-pr-corpo".into()).px(px(8.)).py(px(4.)).rounded(px(6.)).border_1().border_color(t.linha_forte).child(Textarea::new(&c).appearance(false).bordered(false))))
                .child(
                    div()
                        .id("gh-pr-rascunho")
                        .debug_selector(|| "gh-pr-rascunho".into())
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(pequeno)
                        .text_color(t.texto)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(f) = this.gh.form_pr.as_mut() {
                                f.rascunho = !f.rascunho;
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .size(px(14.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(3.))
                                .border_1()
                                .border_color(if rascunho { t.foco } else { t.linha_forte })
                                .when(rascunho, |d| d.bg(t.foco).child(ico("check").size(px(11.)).text_color(t.janela))),
                        )
                        .child(tr!("Criar como rascunho")),
                )
                .children(f.erro.as_ref().map(|e| erro_el(e, "gh-pr-erro", t, None)))
                .children(self.gh.ocupado.clone().map(|o| div().flex().items_center().gap(px(6.)).text_size(pequeno).text_color(t.apagado).child(girando(t, "gh-pr-ocupado")).child(o)))
                .into_any_element()
        };
        let enviar = if f.publicada { tr!("Criar pull request") } else { tr!("Publicar e criar pull request") };
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(48.))
                .bg(gpui::rgba(0x00000033))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    if this.gh.ocupado.is_none() {
                        this.fechar_form_pr(cx);
                    }
                }))
                .child(
                    div()
                        .id("gh-form-pr")
                        .w(px(560.))
                        .max_h(gpui::relative(0.85))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .p(px(16.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().flex().items_center().gap(px(8.)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(ico("git-pull-request-create").size(px(15.))).child(tr!("Criar pull request")))
                        .child(corpo)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .children(url_comparar.filter(|_| f.publicada).map(|u| {
                                    botao("gh-pr-site", t).text_color(t.apagado).tooltip(crate::dica::dica(tr!("Comparar e criar pull request no GitHub"))).on_click(cx.listener(move |this, _, _, cx| this.abrir_no_navegador(&u, cx))).child(ico("external-link").size(px(13.))).child(tr!("No site"))
                                }))
                                .child(div().flex_1())
                                .child(botao("gh-pr-cancelar", t).debug_selector(|| "gh-pr-cancelar".into()).text_color(t.texto).on_click(cx.listener(|this, _, _, cx| this.fechar_form_pr(cx))).child(tr!("Cancelar")))
                                .child(
                                    botao("gh-pr-enviar", t)
                                        .debug_selector(|| "gh-pr-enviar".into())
                                        .bg(if pode { t.foco } else { t.el_fundo })
                                        .text_color(if pode { gpui::white() } else { t.apagado })
                                        .when(pode, |d| d.on_click(cx.listener(|this, _, _, cx| this.enviar_pr(cx))))
                                        .child(enviar),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
