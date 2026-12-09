//! O botão direito nas abas, como no VS Code: no painel de baixo, o menu da aba de um terminal comum (Renomear…,
//! Mudar cor…, Mudar ícone…, Limpar terminal, Copiar caminho da pasta e os de fechar) e o da aba de uma sessão do Claude (Mover para, a troca de
//! modo, Renomear sessão…, Bifurcar, Continuar ou Encerrar, Copiar id da sessão, Revelar no escritório, Fechar aba);
//! o mesmo menu da sessão serve à aba dela no editor (`ide/vista/conversa_aba.rs`). E a setinha ao lado do "+" do
//! painel, com os shells deste computador. Quais opções aparecem em cada estado fica em `painel.rs`.

use super::*;
use crate::menu::{Acao, ItemMenu, Menu};
use crate::painel::{self, Aba, EstadoSessao, Modo, Opcao, TerminalNaFaixa};
use gpui::{anchored, deferred, point};

impl Conversa {
    /// Abre o menu no ponto (px da janela), com o teclado nele (o Esc fecha). Outro menu aberto sai.
    pub(super) fn abrir_menu_aba(&mut self, x: f32, y: f32, itens: Vec<ItemMenu>, window: &mut Window, cx: &mut Context<Self>) {
        if itens.is_empty() {
            return;
        }
        let foco = cx.focus_handle();
        window.focus(&foco, cx);
        self.menu = None;
        self.menu_aba = Some((Menu::novo(x, y, itens), foco));
        cx.notify();
    }

    /// Fecha o menu. O teclado volta ao terminal à vista no próximo desenho se ainda estiver no menu (o Esc, ou o item
    /// que não pôs o foco em outro lugar, como o campo de renomear).
    pub(super) fn fechar_menu_aba(&mut self, cx: &mut Context<Self>) {
        if let Some((_, foco)) = self.menu_aba.take() {
            self.foco_do_menu = Some(foco);
            cx.notify();
        }
    }

    /// Para os testes: os textos do menu aberto (os separadores ficam de fora).
    #[cfg(test)]
    pub fn rotulos_do_menu(&self) -> Option<Vec<String>> {
        let (m, _) = self.menu_aba.as_ref()?;
        Some(m.itens.iter().filter_map(|i| if let ItemMenu::Item { rotulo, .. } = i { Some(rotulo.clone()) } else { None }).collect())
    }

    /// O menu aberto, por cima de tudo, em coordenadas da janela. Só o menu que estava aberto quando o clique aconteceu
    /// fecha (o botão direito noutra aba, com um aberto, abre o dela).
    pub(super) fn render_menu_aba(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (m, foco) = self.menu_aba.as_ref()?;
        let t = Tema::global(cx).clone();
        let v = window.viewport_size();
        let esse = foco.clone();
        let fraca = cx.entity().downgrade();
        let el = crate::menu::render(m, &t, f32::from(v.width), f32::from(v.height), move |_, cx| {
            let esse = esse.clone();
            let _ = fraca.update(cx, |c: &mut Conversa, cx| {
                if c.menu_aba.as_ref().is_some_and(|(_, f)| *f == esse) {
                    c.fechar_menu_aba(cx);
                }
            });
        });
        let fraca = cx.entity().downgrade();
        Some(
            deferred(
                anchored().position(point(px(0.), px(0.))).child(
                    div()
                        .size_full()
                        .track_focus(foco)
                        .on_key_down(move |e: &KeyDownEvent, _, cx| {
                            if e.keystroke.key == "escape" {
                                cx.stop_propagation();
                                let _ = fraca.update(cx, |c: &mut Conversa, cx| c.fechar_menu_aba(cx));
                            }
                        })
                        .child(el),
                ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    // ------------------------------------------------------------ a aba do terminal comum

    /// O nome da aba do terminal: o dado em "Renomear…" ou a pasta.
    pub(super) fn nome_do_shell(&self, id: &str, cx: &App) -> String {
        if let Some(n) = self.nomes_shell.get(id) {
            return n.clone();
        }
        self.shells.iter().find(|s| s.id == id).map(|s| s.nome.clone()).or_else(|| self.pty_do_shell(id, cx).map(|p| crate::painel::nome_da_pasta(&p.cwd))).unwrap_or_else(|| "terminal".into())
    }

    /// O terminal na lista do escritório (o guardado de antes do app fechar, que ainda não ganhou a vista).
    pub(super) fn pty_do_shell(&self, id: &str, cx: &App) -> Option<PtyInfo> {
        self.escritorio.as_ref()?.read(cx).snapshot.ptys.iter().find(|p| p.id == id && p.shell).cloned()
    }

    /// A pasta do terminal.
    pub(super) fn pasta_do_shell(&self, id: &str, cx: &App) -> Option<String> {
        self.shells.iter().find(|s| s.id == id).map(|s| s.cwd.clone()).or_else(|| self.pty_do_shell(id, cx).map(|p| p.cwd))
    }

    /// Botão direito na aba de um terminal comum do painel (`cabeca`: o id da aba). Numa aba dividida, Renomear…,
    /// Dividir, Limpar, Copiar e Fechar valem para o terminal ativo dela.
    pub(super) fn menu_do_shell(&mut self, cabeca: String, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let visiveis = self.abas_visiveis(cx);
        let qual = Aba::Shell(cabeca.clone());
        let grupo = painel::grupo_de(&self.divisoes, &cabeca).filter(|g| g.cabeca() == cabeca);
        let id = grupo.map(|g| g.ativo().to_string()).unwrap_or_else(|| cabeca.clone());
        let na_faixa = TerminalNaFaixa {
            outras: !painel::outras(&visiveis, &qual).is_empty(),
            a_direita: !painel::a_direita(&visiveis, &qual).is_empty(),
            com_tela: self.shells.iter().any(|s| s.id == id),
            dividido: grupo.is_some(),
            editor: self.ao_mover_terminal.is_some() && self.editor_aberto.as_ref().is_some_and(|f| f(cx)),
            reabrir: !self.fechados.is_empty(),
        };
        let este = cx.entity().downgrade();
        let com = |f: fn(&mut Conversa, &str, &mut Window, &mut Context<Conversa>)| {
            let (este, id) = (este.clone(), id.clone());
            move |w: &mut Window, cx: &mut App| {
                let _ = este.update(cx, |c, cx| f(c, &id, w, cx));
            }
        };
        // "Mudar cor…" e "Mudar ícone…" trocam este menu pelo das cores / dos ícones, no mesmo ponto
        let (mudar_cor, mudar_icone) = Conversa::itens_de_marca(este.clone(), &id, self.abrir_menu_no_lugar(x, y, cx));
        let itens = painel::opcoes_do_terminal(na_faixa)
            .into_iter()
            .map(|o| match o {
                Opcao::Renomear => ItemMenu::novo(tr!("Renomear…"), com(|c, id, w, cx| c.comecar_a_renomear(id.to_string(), w, cx))),
                Opcao::MudarCor => mudar_cor.clone(),
                Opcao::MudarIcone => mudar_icone.clone(),
                // o ativo da aba (dividida, o marcado) ganha outro ao lado
                Opcao::Dividir => ItemMenu::novo(tr!("Dividir terminal"), com(|c, id, _, cx| {
                    c.mostrar_aba_de_shell(id, cx);
                    c.dividir(cx);
                }))
                .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::DividirTerminal)),
                Opcao::Limpar => ItemMenu::novo(tr!("Limpar terminal"), com(|c, id, _, cx| c.limpar_shell(id, cx))),
                Opcao::CopiarPasta => ItemMenu::novo(tr!("Copiar caminho da pasta"), com(|c, id, _, cx| {
                    if let Some(p) = c.pasta_do_shell(id, cx) {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(p));
                    }
                }))
                .dica(self.pasta_do_shell(&id, cx)),
                Opcao::Fechar => ItemMenu::novo(tr!("Fechar"), com(|c, id, w, cx| c.fechar_terminal(id, w, cx))).dica(na_faixa.dividido.then(|| tr!("Só o terminal ativo; os outros do grupo ficam").to_string())),
                Opcao::FecharGrupo => {
                    let (este, qual) = (este.clone(), qual.clone());
                    ItemMenu::novo(tr!("Fechar o grupo"), move |w, cx| {
                        let _ = este.update(cx, |c: &mut Conversa, cx| c.fechar_aba(qual.clone(), w, cx));
                    })
                }
                Opcao::FecharOutras => ItemMenu::novo(tr!("Fechar as outras"), com(|c, id, w, cx| {
                    let qual = Aba::Shell(id.to_string());
                    let fechar = painel::outras(&c.abas_visiveis(cx), &qual);
                    c.fechar_varias(fechar, Some(qual), w, cx);
                })),
                Opcao::FecharDireita => ItemMenu::novo(tr!("Fechar as da direita"), com(|c, id, w, cx| {
                    let qual = Aba::Shell(id.to_string());
                    let fechar = painel::a_direita(&c.abas_visiveis(cx), &qual);
                    c.fechar_varias(fechar, Some(qual), w, cx);
                })),
                Opcao::FecharTerminais => ItemMenu::novo(tr!("Fechar todos os terminais"), com(|c, _, w, cx| {
                    let fechar = painel::terminais(&c.abas_visiveis(cx));
                    c.fechar_varias(fechar, None, w, cx);
                })),
                // o terminal (na aba dividida, o ativo) vai para uma aba da área dos editores, pela principal
                Opcao::MoverParaEditor => ItemMenu::novo(tr!("Mover para o editor"), com(|c, id, _, cx| {
                    if let Some(f) = c.ao_mover_terminal.clone() {
                        let id = id.to_string();
                        cx.defer(move |cx| f(id, crate::lugar_conversa::Lugar::Editor, cx));
                    }
                }))
                .dica(na_faixa.dividido.then(|| tr!("Só o terminal ativo; os outros do grupo ficam").to_string())),
                Opcao::Reabrir => ItemMenu::novo(tr!("Reabrir aba fechada"), com(|c, _, _, cx| {
                    c.reabrir_fechado(cx);
                }))
                .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ReabrirAba)),
                _ => ItemMenu::Sep,
            })
            .collect();
        self.abrir_menu_aba(x, y, itens, window, cx);
    }

    /// "Limpar terminal": o histórico e a tela do shell somem, menos a linha do prompt (como no VS Code).
    pub(super) fn limpar_shell(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.shells.iter().find(|s| s.id == id) {
            s.vista.update(cx, |v, cx| v.limpar_tela(cx));
        }
        self.focar_pendente = true;
        cx.notify();
    }

    /// "Renomear…": o nome da aba vira um campo (Enter ou clicar fora guarda, Esc desiste).
    pub(super) fn comecar_a_renomear(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let atual = self.nome_do_shell(&id, cx);
        let campo = cx.new(|cx| {
            let mut c = gpui_kit::component::input::InputState::new(window, cx).default_value(atual);
            c.focus(window, cx);
            c.select_all(window, cx);
            c
        });
        let sub = cx.subscribe_in(&campo, window, |this: &mut Conversa, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.confirmar_nome(cx),
            _ => {}
        });
        self.renomeando = Some((id, campo, sub));
        // o teclado fica no campo (não volta ao terminal)
        self.focar_pendente = false;
        cx.notify();
    }

    /// Guarda o nome digitado (vazio, ou o da pasta: a aba volta ao nome da pasta).
    pub(super) fn confirmar_nome(&mut self, cx: &mut Context<Self>) {
        let Some((id, campo, _)) = self.renomeando.take() else { return };
        let texto = campo.read(cx).value().to_string();
        let pasta = self.shells.iter().find(|s| s.id == id).map(|s| s.nome.clone());
        match painel::nome_dado(&texto).filter(|n| Some(n) != pasta.as_ref()) {
            Some(n) => self.nomes_shell.insert(id, n),
            None => self.nomes_shell.remove(&id),
        };
        self.focar_pendente = true;
        self.avisar_mudanca(cx);
        cx.notify();
    }

    /// Esc no campo de renomear: o nome fica como estava.
    pub(super) fn cancelar_nome(&mut self, cx: &mut Context<Self>) {
        if self.renomeando.take().is_some() {
            self.focar_pendente = true;
            cx.notify();
        }
    }

    /// O campo da aba sendo renomeada (se for esta).
    pub(super) fn campo_do_nome(&self, id: &str) -> Option<Entity<gpui_kit::component::input::InputState>> {
        self.renomeando.as_ref().filter(|(r, _, _)| r == id).map(|(_, c, _)| c.clone())
    }

    /// Fecha várias abas de uma vez (Fechar as outras, as da direita, todos os terminais): as sessões do Claude saem do
    /// painel (continuam rodando), os shells encerram. Se a aba à vista fechou, aparece `manter` (a do clique) ou a
    /// primeira que sobrou; sem nenhuma, o painel fecha.
    pub(super) fn fechar_varias(&mut self, fechar: Vec<Aba>, manter: Option<Aba>, window: &mut Window, cx: &mut Context<Self>) {
        if fechar.is_empty() {
            return;
        }
        let visiveis = self.abas_visiveis(cx);
        let atual = self.aba_ativa();
        for a in &fechar {
            self.painel.retain(|x| x != a);
            match a {
                Aba::Shell(id) => self.encerrar_aba_de_shell(id, cx),
                Aba::Claude(id) if self.agente_id.as_deref() == Some(id.as_str()) => self.largar_agente(),
                Aba::Claude(_) => {}
            }
        }
        let restantes: Vec<Aba> = visiveis.into_iter().filter(|a| !fechar.contains(a)).collect();
        if !atual.as_ref().is_some_and(|a| restantes.contains(a)) {
            match manter.filter(|m| restantes.contains(m)).or_else(|| restantes.first().cloned()) {
                Some(a) => self.ativar(a, cx),
                None => {
                    self.shell_atual = None;
                    self.fechar_janela(window, cx);
                }
            }
        }
        self.avisar_mudanca(cx);
        cx.notify();
    }

    // ------------------------------------------------------------ o "+" e a setinha

    /// A setinha ao lado do "+": os shells deste computador (os das Configurações), o padrão marcado. Cada um abre um
    /// terminal com ele na pasta do projeto.
    pub(super) fn menu_dos_shells(&mut self, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let padrao = crate::preferencias::Preferencias::global(cx).shell.clone();
        let opcoes = sessoes::shells::opcoes(&sessoes::shells::Sistema::deste_computador());
        let este = cx.entity().downgrade();
        let mut itens: Vec<ItemMenu> = opcoes
            .into_iter()
            .map(|o| {
                let marcado = o.chave == padrao;
                let este = este.clone();
                let shell = (o.programa.clone(), o.args.clone());
                let item = ItemMenu::novo(traducao::traduzir(&o.nome).to_string(), move |_, cx| {
                    let shell = shell.clone();
                    let _ = este.update(cx, |c: &mut Conversa, cx| c.novo_shell_no_projeto_com(Some(shell), cx));
                })
                .dica(Some(o.programa.to_string_lossy().into_owned()));
                (item, marcado)
            })
            .map(|(item, marcado)| if marcado { item.atalho(tr!("padrão")) } else { item })
            .collect();
        if itens.is_empty() {
            itens.push(ItemMenu::novo(tr!("Nenhum shell achado (abre o automático)"), move |_, _| {}).desativado(true));
        }
        self.abrir_menu_aba(x, y, itens, window, cx);
    }

    // ------------------------------------------------------------ a aba de uma sessão do Claude

    /// O que o menu da aba da sessão do agente precisa saber (e o id da sessão do Claude Code, para copiar). `outras`:
    /// há outras abas onde ela está; `confirmando`: o segundo clique de "Encerrar sessão".
    pub fn estado_da_sessao(&self, agente: &str, outras: bool, confirmando: bool, cx: &App) -> (EstadoSessao, Option<String>) {
        let snap = self.escritorio.as_ref().map(|e| &e.read(cx).snapshot);
        let ag = snap.and_then(|s| s.agents.iter().find(|a| a.id == agente)).or(self.agente.as_ref().filter(|a| a.id == agente));
        let pty = snap.and_then(|s| s.ptys.iter().find(|p| p.agent_id == agente && !p.shell && p.exited_at.is_none()));
        let claude = ag.is_some_and(|a| a.kind == nucleo::tipos::AgentKind::Main && a.do_claude()) && !nucleo::tipos::e_de_outra_ia(agente);
        let outra_ia = nucleo::tipos::e_de_outra_ia(agente);
        // a sessão de outra IA não tem id do Claude Code para copiar
        let sessao = ag.map(|a| a.session_id.clone()).filter(|s| !s.is_empty() && !outra_ia);
        let e = EstadoSessao {
            lugar: self.lugar,
            mover: self.fora.is_none() && self.ao_mover.is_some(),
            claude,
            parado: ag.is_some_and(|a| a.status == AgentStatus::Offline),
            trabalhando: ag.is_some_and(|a| a.status == AgentStatus::Working),
            modo: pty.map(|p| if p.nativo { Modo::Conversa } else { Modo::Terminal }),
            com_id: sessao.is_some(),
            renomear: self.fora.is_none() && self.ao_renomear_sessao.is_some(),
            revelar: self.fora.is_none() && self.ao_revelar.is_some(),
            outras,
            confirmando,
            outra_ia,
        };
        (e, sessao)
    }

    /// Os itens do menu da aba da sessão do agente; quem abre o menu dá o fechar da aba, o fechar as outras e o
    /// reabrir (o menu volta com "Confirmar: encerrar a sessão" depois do primeiro clique em Encerrar).
    #[allow(clippy::too_many_arguments)]
    pub fn itens_da_sessao(este: WeakEntity<Conversa>, agente: &str, sessao: Option<String>, x: f32, y: f32, opcoes: Vec<Opcao>, fechar: Acao, fechar_outras: Option<Acao>, reabrir: Acao) -> Vec<ItemMenu> {
        let com = |f: fn(&mut Conversa, &str, &mut Window, &mut Context<Conversa>)| {
            let (este, id) = (este.clone(), agente.to_string());
            move |w: &mut Window, cx: &mut App| {
                let _ = este.update(cx, |c, cx| f(c, &id, w, cx));
            }
        };
        opcoes
            .into_iter()
            .filter_map(|o| {
                Some(match o {
                    Opcao::Sep => ItemMenu::Sep,
                    Opcao::MoverPara(l) => {
                        let (este, id) = (este.clone(), agente.to_string());
                        ItemMenu::novo(trf!("Mover para: {lugar}", lugar = l.nome()), move |_, cx| {
                            let mover = este.upgrade().and_then(|c| c.read(cx).ao_mover.clone());
                            if let Some(f) = mover {
                                f(id.clone(), l, cx);
                            }
                        })
                    }
                    Opcao::AbrirNaConversa { esperar } => ItemMenu::novo(tr!("Abrir na conversa"), com(|c, id, _, cx| c.trocar_modo_do_agente(id, sessoes::ModoSessao::Nativo, cx)))
                        .desativado(esperar)
                        .dica(Some(if esperar { tr!("Espere ele terminar o turno para trocar") } else { tr!("Continua esta conversa na conversa do Bullpen, como a extensão do VS Code") }.to_string())),
                    Opcao::AbrirNoTerminal { esperar } => ItemMenu::novo(tr!("Abrir no terminal"), com(|c, id, _, cx| c.trocar_modo_do_agente(id, sessoes::ModoSessao::Terminal, cx)))
                        .desativado(esperar)
                        .dica(esperar.then(|| tr!("Espere ele terminar o turno para trocar").to_string())),
                    Opcao::RenomearSessao => ItemMenu::novo(tr!("Renomear sessão…"), {
                        let (este, id) = (este.clone(), agente.to_string());
                        move |w: &mut Window, cx: &mut App| {
                            let f = este.upgrade().and_then(|c| c.read(cx).ao_renomear_sessao.clone());
                            if let Some(f) = f {
                                f(id.clone(), x, y, w, cx);
                            }
                        }
                    }),
                    Opcao::Bifurcar => ItemMenu::novo(tr!("Bifurcar conversa"), com(|c, id, _, cx| c.acao_em("bifurcar", id.to_string(), cx))),
                    Opcao::Continuar => ItemMenu::novo(tr!("Continuar conversa"), com(|c, id, _, cx| c.acao_em("continuar", id.to_string(), cx))),
                    Opcao::Encerrar { confirmando: false } => {
                        let reabrir = reabrir.clone();
                        ItemMenu::novo(tr!("Encerrar sessão"), move |w, cx| reabrir(w, cx))
                    }
                    Opcao::Encerrar { confirmando: true } => ItemMenu::novo(tr!("Confirmar: encerrar a sessão"), com(|c, id, _, cx| c.acao_em("encerrar", id.to_string(), cx))),
                    Opcao::CopiarId => {
                        let s = sessao.clone()?;
                        let dica = s.clone();
                        ItemMenu::novo(tr!("Copiar id da sessão"), move |_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(s.clone()))).dica(Some(dica))
                    }
                    Opcao::Revelar => {
                        let (este, id) = (este.clone(), agente.to_string());
                        ItemMenu::novo(tr!("Revelar no escritório"), move |_, cx| {
                            let f = este.upgrade().and_then(|c| c.read(cx).ao_revelar.clone());
                            if let Some(f) = f {
                                f(id.clone(), cx);
                            }
                        })
                    }
                    Opcao::FecharAba => {
                        let fechar = fechar.clone();
                        ItemMenu::novo(tr!("Fechar aba"), move |w, cx| fechar(w, cx)).dica(Some(tr!("A sessão continua").to_string()))
                    }
                    Opcao::FecharOutrasAbas => {
                        let f = fechar_outras.clone()?;
                        ItemMenu::novo(tr!("Fechar as outras abas"), move |w, cx| f(w, cx))
                    }
                    // as do terminal comum não aparecem aqui
                    _ => return None,
                })
            })
            .collect()
    }

    /// Botão direito na aba de uma sessão do Claude no painel.
    pub(super) fn menu_da_sessao(&mut self, agente: String, x: f32, y: f32, confirmando: bool, window: &mut Window, cx: &mut Context<Self>) {
        let visiveis = self.abas_visiveis(cx);
        let qual = Aba::Claude(agente.clone());
        let (estado, sessao) = self.estado_da_sessao(&agente, !painel::outras(&visiveis, &qual).is_empty(), confirmando, cx);
        let este = cx.entity().downgrade();
        let fechar: Acao = {
            let (este, qual) = (este.clone(), qual.clone());
            Rc::new(move |w, cx| {
                let _ = este.update(cx, |c: &mut Conversa, cx| c.fechar_aba(qual.clone(), w, cx));
            })
        };
        let fechar_outras: Acao = {
            let (este, qual) = (este.clone(), qual.clone());
            Rc::new(move |w, cx| {
                let _ = este.update(cx, |c: &mut Conversa, cx| {
                    let fechar = painel::outras(&c.abas_visiveis(cx), &qual);
                    c.fechar_varias(fechar, Some(qual.clone()), w, cx);
                });
            })
        };
        let reabrir: Acao = {
            let (este, agente) = (este.clone(), agente.clone());
            Rc::new(move |w, cx| {
                let _ = este.update(cx, |c: &mut Conversa, cx| c.menu_da_sessao(agente.clone(), x, y, true, w, cx));
            })
        };
        let mut itens = Self::itens_da_sessao(este.clone(), &agente, sessao, x, y, painel::opcoes_da_sessao(&estado), fechar, Some(fechar_outras), reabrir);
        // o último terminal fechado no painel volta (Ctrl+Shift+T)
        if !self.fechados.is_empty() {
            itens.push(ItemMenu::Sep);
            itens.push(
                ItemMenu::novo(tr!("Reabrir aba fechada"), move |_, cx| {
                    let _ = este.update(cx, |c: &mut Conversa, cx| {
                        c.reabrir_fechado(cx);
                    });
                })
                .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ReabrirAba)),
            );
        }
        self.abrir_menu_aba(x, y, itens, window, cx);
    }

    /// "Abrir na conversa" / "Abrir no terminal" para a sessão de qualquer agente com sessão viva aqui (a barra só
    /// troca a do agente à vista).
    pub(super) fn trocar_modo_do_agente(&mut self, agente: &str, modo: sessoes::ModoSessao, cx: &mut Context<Self>) {
        let pty = self.escritorio.as_ref().and_then(|e| e.read(cx).snapshot.ptys.iter().find(|p| p.agent_id == agente && !p.shell && p.exited_at.is_none()).cloned());
        if let Some(p) = pty {
            self.trocar_modo_do_pty(p.id, modo, cx);
        }
    }
}
