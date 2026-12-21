//! O botão direito nas abas, como no VS Code: no painel de baixo, o menu da aba de uma sessão do Claude (Mover para, a
//! troca de modo, Renomear sessão…, Bifurcar, Continuar ou Encerrar, Copiar id da sessão, Revelar no escritório, Fechar
//! aba); o mesmo menu serve à aba dela no editor (`ide/vista/conversa_aba.rs`). Quais opções aparecem em cada estado
//! fica em `painel.rs`. O "⋯" da barra da conversa abre o mesmo menu para a sessão à vista, sem os de fechar abas e com
//! os da janela.

use super::*;
use crate::menu::{Acao, ItemMenu, Menu};
use crate::painel::{self, Aba, EstadoSessao, Modo, Opcao};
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

    /// Fecha várias abas de uma vez ("Fechar as outras abas"): as sessões saem do painel (continuam rodando). Se a aba à
    /// vista fechou, aparece `manter` (a do clique) ou a primeira que sobrou; sem nenhuma, o painel fecha.
    pub(super) fn fechar_varias(&mut self, fechar: Vec<Aba>, manter: Option<Aba>, window: &mut Window, cx: &mut Context<Self>) {
        if fechar.is_empty() {
            return;
        }
        let visiveis = self.abas_visiveis(cx);
        let atual = self.aba_ativa();
        for a in &fechar {
            self.painel.retain(|x| x != a);
            match a {
                Aba::Shell(id) => self.encerrar_shell(id, cx),
                Aba::Claude(id) if self.agente_id.as_deref() == Some(id.as_str()) => self.largar_agente(),
                Aba::Claude(_) => {}
            }
        }
        let restantes: Vec<Aba> = visiveis.into_iter().filter(|a| !fechar.contains(a)).collect();
        if !atual.as_ref().is_some_and(|a| restantes.contains(a)) {
            match manter.filter(|m| restantes.contains(m)).or_else(|| restantes.first().cloned()) {
                Some(a) => self.ativar(a, cx),
                None => self.fechar_janela(window, cx),
            }
        }
        self.avisar_mudanca(cx);
        cx.notify();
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
                        .dica(Some(if esperar { tr!("Espere ele terminar o turno para trocar") } else { tr!("Continua esta conversa na conversa do Office, como a extensão do VS Code") }.to_string())),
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
        let itens = Self::itens_da_sessao(este, &agente, sessao, x, y, painel::opcoes_da_sessao(&estado), fechar, Some(fechar_outras), reabrir);
        self.abrir_menu_aba(x, y, itens, window, cx);
    }

    /// O "⋯" da barra: as ações da sessão à vista (as do botão direito na aba, sem as de fechar abas) e as da janela
    /// (mais uma janela, a janela separada). Volta com "Confirmar: encerrar a sessão" depois do primeiro clique em
    /// Encerrar, como o da aba.
    pub(super) fn menu_da_barra(&mut self, x: f32, y: f32, confirmando: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agente) = self.agente_id.clone() else { return };
        let (estado, sessao) = self.estado_da_sessao(&agente, false, confirmando, cx);
        let este = cx.entity().downgrade();
        let reabrir: Acao = {
            let este = este.clone();
            Rc::new(move |w, cx| {
                let _ = este.update(cx, |c: &mut Conversa, cx| c.menu_da_barra(x, y, true, w, cx));
            })
        };
        let opcoes = painel::sem_sobras(painel::opcoes_da_sessao(&estado).into_iter().filter(|o| !matches!(o, Opcao::FecharAba | Opcao::FecharOutrasAbas)).collect());
        let mut itens = Self::itens_da_sessao(este.clone(), &agente, sessao, x, y, opcoes, Rc::new(|_, _| {}), None, reabrir);
        let mut janela = Vec::new();
        if let Some(f) = self.ao_outra_janela.clone() {
            let id = agente.clone();
            janela.push(ItemMenu::novo(tr!("Abrir em outra janela"), move |_, cx| f(id.clone(), cx)));
        }
        if self.fora.is_none()
            && let Some(f) = self.ao_separar.clone()
        {
            let id = agente.clone();
            janela.push(ItemMenu::novo(tr!("Levar para uma janela separada"), move |w, cx| f(Some(id.clone()), w, cx)));
        }
        if !janela.is_empty() {
            if !itens.is_empty() {
                itens.push(ItemMenu::Sep);
            }
            itens.extend(janela);
        }
        self.abrir_menu_aba(x, y, itens, window, cx);
    }

    /// O terminal do sistema (fora do Office, sem o Claude Code) na pasta da sessão (`terminal_externo.rs`).
    pub(super) fn abrir_terminal_externo(&mut self, cx: &mut Context<Self>) {
        let Some(pasta) = self.cwd.clone() else { return };
        if let Err(e) = crate::terminal_externo::abrir(&pasta) {
            self.msg = Some((e, true));
            cx.notify();
        }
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
