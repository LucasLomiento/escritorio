//! As sessões do Claude em abas da área dos editores, como a extensão do Claude no VS Code: cada sessão numa aba dela
//! (`conversa:<agente>`, a conversa daquele agente e só dele), em qualquer grupo, quantas forem. A principal cria a
//! conversa e diz onde ela entra (`abrir_conversa`); a IDE a põe no grupo e na posição pedidos (ou no grupo em foco) e
//! lembra o lugar com as outras abas da sala (`lembrar.rs`). Arrastar a aba muda de lugar ou de grupo como as de
//! arquivo; arrastada para o painel de baixo (ou, com ele fechado, para a faixa "Painel de baixo"), ela vai para lá.
//! A aba do painel ou a janela solta (pelo ícone da barra) arrastada para cá vira uma aba ou divide o editor. Fechar a
//! aba fecha a conversa (a sessão continua).
//!
//! Os terminais comuns também viram abas daqui (`shell:<pty>`, como o "Move Terminal into Editor Area" do VS Code): a
//! conversa da aba tem só aquele terminal (`Conversa::so_terminal`). Arrastados do painel ou pelo "Mover para o editor"
//! do botão direito, entram aqui; arrastados para o painel ou pelo "Mover para o painel", voltam. Fechar a aba de um
//! terminal encerra o shell, como o "×" do painel.

use super::grupos::{self, Alvo, MAX_GRUPOS};
use super::{Aba, ArrastoAba, Ide, Vista};
use crate::conversa::Conversa;
use crate::menu::{Acao, Menu};
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Styled};
use std::rc::Rc;

/// O começo do id da aba de uma conversa (as outras são "arquivo:…" e "diff:…").
pub const PREFIXO: &str = "conversa:";
/// O "grupo" da conversa arrastada da janela solta (pelo ícone da barra dela).
pub const DE_FORA: usize = usize::MAX;
/// O "grupo" de uma aba arrastada do painel de baixo (uma sessão do Claude ou um terminal comum).
pub const DE_PAINEL: usize = usize::MAX - 1;

/// O id da aba da conversa do agente.
pub fn id_da_conversa(agente: &str) -> String {
    format!("{PREFIXO}{agente}")
}

/// O agente de uma aba de conversa (pelo id dela).
pub fn agente_do_id(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIXO).filter(|a| !a.is_empty())
}

/// O começo do id da aba de um terminal comum (o mesmo do arrasto das abas do painel).
pub const PREFIXO_TERMINAL: &str = "shell:";

/// O id da aba do terminal comum (o id do pty).
pub fn id_do_terminal(pty: &str) -> String {
    format!("{PREFIXO_TERMINAL}{pty}")
}

/// O terminal (o pty) de uma aba de terminal comum (pelo id dela).
pub fn terminal_do_id(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIXO_TERMINAL).filter(|a| !a.is_empty())
}

/// O que as abas das conversas pedem à principal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PedidoConversa {
    /// A aba fechou (Ctrl+W, o "×", o botão do meio): a sessão continua.
    Fechou(String),
    /// Arrastada para a faixa "Painel de baixo": a sessão vai para o painel.
    ParaOPainel(String),
    /// A sessão arrastada do painel de baixo ou da janela solta caiu aqui: o grupo e a ordem no grupo
    /// (`usize::MAX`: no fim).
    Receber(String, (usize, usize)),
    /// O terminal comum da aba foi para o painel de baixo (arrastado para lá ou "Mover para o painel"): o pty.
    TerminalParaOPainel(String),
    /// O terminal comum arrastado do painel de baixo caiu aqui (o pty; o grupo e a ordem no grupo).
    ReceberTerminal(String, (usize, usize)),
    /// "Reabrir aba fechada" no botão direito de uma aba (a principal reabre: a conversa e o terminal são dela).
    Reabrir,
}

pub type AoConversa = Rc<dyn Fn(PedidoConversa, &mut App)>;
/// Uma conversa (ou um terminal) pedida antes de as abas guardadas voltarem: o id da aba, a conversa e onde entra
/// (grupo, ordem no grupo).
pub(super) type Pendente = (String, Entity<Conversa>, Option<(usize, usize)>);
/// Cria a conversa da aba guardada de um terminal comum que volta (o pty e o que se guardou dele; `None`: está no painel
/// de baixo, ou não existe mais e "Restaurar terminais ao abrir o app" está desligado).
pub type NovoTerminal = Rc<dyn Fn(String, crate::painel::TerminalGuardado, &mut App) -> Option<Entity<Conversa>>>;
/// Cria a conversa de um agente para uma aba guardada que volta (`None`: o agente não existe mais ou está em outro
/// lugar, no painel de baixo ou numa janela).
pub type NovaConversa = Rc<dyn Fn(String, &mut App) -> Option<Entity<Conversa>>>;

impl ArrastoAba {
    /// A sessão do agente arrastada de fora da IDE (`de`: `DE_PAINEL` ou `DE_FORA`).
    pub fn conversa(agente: &str, de: usize) -> ArrastoAba {
        ArrastoAba { id: id_da_conversa(agente), grupo: de }
    }

    /// Vem de fora da área dos editores (o painel de baixo ou a janela solta)?
    pub fn de_fora(&self) -> bool {
        self.grupo == DE_FORA || self.grupo == DE_PAINEL
    }

    /// O agente, se é a aba de uma conversa.
    pub fn agente(&self) -> Option<&str> {
        agente_do_id(&self.id)
    }
}

impl Aba {
    /// O agente da aba da conversa (as de arquivo e as de terminal: `None`).
    pub fn agente(&self) -> Option<&str> {
        self.eh_conversa().then(|| agente_do_id(&self.id)).flatten()
    }

    /// O terminal comum (o pty) da aba de um terminal.
    pub fn terminal(&self) -> Option<&str> {
        self.eh_conversa().then(|| terminal_do_id(&self.id)).flatten()
    }
}

impl Ide {
    /// Abre a conversa do agente numa aba: na posição pedida (grupo, ordem no grupo; a arrastada para cá) ou no fim
    /// do grupo em foco, ativa e com o teclado nela. Já aberta, só vem para a frente. Antes de as abas guardadas
    /// voltarem, fica esperando (entra no lugar guardado dela, se houver).
    pub fn abrir_conversa(&mut self, agente: &str, c: Entity<Conversa>, pos: Option<(usize, usize)>, cx: &mut Context<Self>) {
        self.abrir_vista(id_da_conversa(agente), c, pos, cx);
    }

    /// Abre a aba do terminal comum (a conversa com ele, `so_terminal`): na posição pedida ou no fim do grupo em foco,
    /// ativa e com o teclado nele. O terminal novo, que ainda não tem o id do shell, entra com um id provisório (a aba
    /// passa ao do shell quando ele abre).
    pub fn abrir_terminal(&mut self, c: Entity<Conversa>, pos: Option<(usize, usize)>, cx: &mut Context<Self>) {
        let id = match c.read(cx).terminal_do_editor() {
            Some(t) => id_do_terminal(&t),
            None => {
                self.terminais_novos += 1;
                id_do_terminal(&format!("novo-{}", self.terminais_novos))
            }
        };
        self.abrir_vista(id, c, pos, cx);
    }

    /// A aba `id` (de uma conversa ou de um terminal) com a vista `c`. Já aberta, só vem para a frente; antes de as abas
    /// guardadas voltarem, fica esperando (entra no lugar guardado dela, se houver).
    fn abrir_vista(&mut self, id: String, c: Entity<Conversa>, pos: Option<(usize, usize)>, cx: &mut Context<Self>) {
        if let Some(i) = self.abas.iter().position(|a| a.eh_conversa() && a.id == id) {
            self.ativar_aba(i, cx);
            return;
        }
        if !self.lembrar_pronto() {
            self.conversas_pendentes.retain(|(a, _, _)| *a != id);
            self.conversas_pendentes.push((id, c, pos));
            cx.notify();
            return;
        }
        self.inserir_vista(id, c, pos, cx);
        cx.notify();
    }

    fn indice_da_conversa(&self, agente: &str) -> Option<usize> {
        let id = id_da_conversa(agente);
        self.abas.iter().position(|a| a.eh_conversa() && a.id == id)
    }

    /// As conversas abertas (ou a caminho) em abas daqui: o agente e a conversa.
    pub fn conversas(&self) -> Vec<(String, Entity<Conversa>)> {
        let abertas = self.abas.iter().filter_map(|a| match (&a.vista, a.agente()) {
            (Vista::Conversa(c), Some(ag)) => Some((ag.to_string(), c.clone())),
            _ => None,
        });
        abertas.chain(self.conversas_pendentes.iter().filter_map(|(id, c, _)| agente_do_id(id).map(|a| (a.to_string(), c.clone())))).collect()
    }

    /// Os terminais comuns em abas daqui (ou a caminho): o pty e a conversa com ele.
    pub fn terminais(&self) -> Vec<(String, Entity<Conversa>)> {
        let abertas = self.abas.iter().filter_map(|a| match (&a.vista, a.terminal()) {
            (Vista::Conversa(c), Some(t)) => Some((t.to_string(), c.clone())),
            _ => None,
        });
        abertas.chain(self.conversas_pendentes.iter().filter_map(|(id, c, _)| terminal_do_id(id).map(|t| (t.to_string(), c.clone())))).collect()
    }

    /// A conversa da aba do terminal comum, se ele tem uma aba aqui.
    pub fn conversa_do_terminal(&self, pty: &str) -> Option<Entity<Conversa>> {
        self.terminais().into_iter().find(|(t, _)| t == pty).map(|(_, c)| c)
    }

    /// Todas as vistas em abas daqui (as conversas e os terminais).
    pub fn vistas_de_sessao(&self) -> Vec<Entity<Conversa>> {
        let abertas = self.abas.iter().filter_map(|a| if let Vista::Conversa(c) = &a.vista { Some(c.clone()) } else { None });
        abertas.chain(self.conversas_pendentes.iter().map(|(_, c, _)| c.clone())).collect()
    }

    /// Tira a aba do terminal comum (ele vai para o painel) e devolve a conversa com ele. `None`: não estava aqui.
    pub fn tirar_terminal(&mut self, pty: &str, cx: &mut Context<Self>) -> Option<Entity<Conversa>> {
        let id = id_do_terminal(pty);
        if let Some(k) = self.conversas_pendentes.iter().position(|(a, _, _)| *a == id) {
            return Some(self.conversas_pendentes.remove(k).1);
        }
        let i = self.abas.iter().position(|a| a.eh_conversa() && a.id == id)?;
        let aba = self.tirar_aba(i)?;
        cx.notify();
        match aba.vista {
            Vista::Conversa(c) => Some(c),
            _ => None,
        }
    }

    /// Tira a aba desta vista (o terminal da aba saiu com `exit`, ou o guardado não voltou).
    pub fn tirar_vista(&mut self, c: &Entity<Conversa>, cx: &mut Context<Self>) {
        self.conversas_pendentes.retain(|(_, x, _)| x != c);
        if let Some(i) = self.abas.iter().position(|a| matches!(&a.vista, Vista::Conversa(x) if x == c)) {
            self.tirar_aba(i);
        }
        cx.notify();
    }

    /// Fecha a aba da conversa do agente como o "×" da aba (fica para "Reabrir aba fechada"; a sessão continua).
    pub fn fechar_aba_da_conversa(&mut self, agente: &str, cx: &mut Context<Self>) {
        match self.indice_da_conversa(agente) {
            Some(i) => self.fechar_conversa(i, cx),
            None => {
                self.tirar_conversa(agente, cx);
            }
        }
    }

    /// A conversa do agente, se ele tem uma aba aqui.
    pub fn conversa_de(&self, agente: &str) -> Option<Entity<Conversa>> {
        self.conversas().into_iter().find(|(a, _)| a == agente).map(|(_, c)| c)
    }

    /// A aba da conversa do agente é a que aparece no grupo dela?
    pub fn conversa_a_vista(&self, agente: &str) -> bool {
        self.indice_da_conversa(agente).is_some_and(|i| self.ativa_do(self.abas[i].grupo) == Some(i))
    }

    /// Mostra a aba da conversa do agente (atrás de um arquivo, vem para a frente) e põe o grupo dela em foco.
    pub fn revelar_conversa(&mut self, agente: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.indice_da_conversa(agente) {
            self.ativar_aba(i, cx);
        }
    }

    /// Tira a aba da conversa do agente (ela foi para outro lugar). `false`: não estava aqui.
    pub fn tirar_conversa(&mut self, agente: &str, cx: &mut Context<Self>) -> bool {
        let antes = self.conversas_pendentes.len();
        let id = id_da_conversa(agente);
        self.conversas_pendentes.retain(|(a, _, _)| *a != id);
        let pendente = self.conversas_pendentes.len() != antes;
        let Some(i) = self.indice_da_conversa(agente) else { return pendente };
        self.tirar_aba(i);
        cx.notify();
        true
    }

    /// Para os testes: onde a aba arrastada cairia agora (o grupo e antes de qual aba) e se a faixa "Painel de baixo"
    /// está acesa.
    #[cfg(test)]
    pub fn alvo_de_teste(&self) -> (Option<(usize, Option<usize>)>, bool) {
        (self.alvo.map(|a| (a.grupo, a.antes)), self.alvo_embaixo)
    }

    /// Para os testes: o teclado na própria IDE (fora do editor e dos terminais), como depois de um clique na árvore.
    #[cfg(test)]
    pub fn focar_de_teste(&self, window: &mut gpui::Window, cx: &mut App) {
        window.focus(&self.foco, cx);
    }

    /// Para os testes: os ids das abas, na ordem da lista (todos os grupos).
    #[cfg(test)]
    pub fn ids_das_abas(&self) -> Vec<String> {
        self.abas.iter().map(|a| a.id.clone()).collect()
    }

    /// Nada recebe a aba arrastada agora (o mouse está por cima da janela solta da conversa).
    pub fn limpar_alvo(&mut self, cx: &mut Context<Self>) {
        self.definir_alvo(None, cx);
    }

    /// A aba da conversa (ou do terminal) entra na posição pedida (sem posição, no fim do grupo em foco) e fica ativa.
    fn inserir_vista(&mut self, id: String, c: Entity<Conversa>, pos: Option<(usize, usize)>, cx: &mut Context<Self>) {
        let (g, k) = pos.unwrap_or((self.grupo_foco, usize::MAX));
        let (g, novo) = grupos::grupo_de_entrada(g, self.grupos, self.grupo_foco);
        if novo {
            self.grupos += 1;
            self.proporcao = grupos::PROPORCAO_PADRAO;
            self.ativas[g] = None;
        }
        let mut aba = Aba::vazia(id, String::new());
        aba.vista = Vista::Conversa(c.clone());
        aba.grupo = g;
        let pos = grupos::indice_para(&self.abas, g, k);
        self.abas.insert(pos, aba);
        self.ativar_indice(pos);
        c.update(cx, |c, cx| c.pedir_foco(cx));
    }

    /// Depois que as abas guardadas voltaram, as conversas que esperavam entram (no fim do grupo em foco ou onde foram
    /// soltas); e a conversa que passou a acompanhar outro agente (Continuar e Assumir abrem uma sessão nova no
    /// lugar da que acabou) muda o id da aba junto.
    pub(super) fn sincronizar_conversas(&mut self, cx: &mut Context<Self>) {
        if self.lembrar_pronto() {
            for (id, c, pos) in std::mem::take(&mut self.conversas_pendentes) {
                if !self.abas.iter().any(|a| a.eh_conversa() && a.id == id) {
                    self.inserir_vista(id, c, pos, cx);
                }
            }
        }
        let mut repetidas = Vec::new();
        for i in 0..self.abas.len() {
            let Vista::Conversa(c) = &self.abas[i].vista else { continue };
            // o terminal novo que abriu: a aba passa ao id do shell
            let agora = {
                let c = c.read(cx);
                if c.so_terminal { c.terminal_do_editor().map(|t| id_do_terminal(&t)) } else { c.agente_id.as_deref().map(id_da_conversa) }
            };
            let Some(id) = agora else { continue };
            if self.abas[i].id == id {
                continue;
            }
            if self.abas.iter().any(|a| a.id == id) {
                // o agente novo já tem aba: esta sai
                repetidas.push(self.abas[i].id.clone());
                continue;
            }
            let velho = std::mem::replace(&mut self.abas[i].id, id.clone());
            for x in self.ativas.iter_mut().filter(|x| x.as_deref() == Some(velho.as_str())) {
                *x = Some(id.clone());
            }
        }
        for id in repetidas {
            if let Some(i) = self.abas.iter().position(|a| a.id == id) {
                self.tirar_aba(i);
            }
        }
    }

    /// Fechou a aba da conversa: sai daqui e a principal fica sabendo (a sessão continua). A de um terminal comum
    /// encerra o shell, como o "×" do painel. As duas ficam para "Reabrir aba fechada".
    pub(super) fn fechar_conversa(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(a) = self.abas.get(i) else { return };
        if let (Some(_), Vista::Conversa(c)) = (a.terminal(), &a.vista) {
            let c = c.clone();
            let t = c.update(cx, |c, cx| c.encerrar_terminal_do_editor(cx));
            let fechada = super::Fechada::da_aba(&self.abas, i, t);
            self.guardar_fechada(fechada);
            self.tirar_aba(i);
            cx.notify();
            return;
        }
        let agente = a.agente().map(String::from);
        let fechada = super::Fechada::da_aba(&self.abas, i, None);
        self.guardar_fechada(fechada);
        self.tirar_aba(i);
        if let Some(a) = agente {
            self.pedir(PedidoConversa::Fechou(a), cx);
        }
        cx.notify();
    }

    /// A sessão (ou o terminal comum) arrastada do painel de baixo ou da janela solta caiu no alvo: entra ali quando a
    /// principal a mandar para cá.
    pub(super) fn receber_de_fora(&mut self, id: &str, alvo: Alvo, cx: &mut Context<Self>) {
        if alvo.grupo > self.grupos || alvo.grupo >= MAX_GRUPOS {
            return;
        }
        let pos = grupos::posicao_do_alvo(&self.abas, alvo);
        if let Some(agente) = agente_do_id(id) {
            self.pedir(PedidoConversa::Receber(agente.to_string(), pos), cx);
        } else if let Some(pty) = terminal_do_id(id) {
            self.pedir(PedidoConversa::ReceberTerminal(pty.to_string(), pos), cx);
        }
    }

    /// O pedido vai para a principal depois deste update (ela mexe nesta IDE de volta).
    fn pedir(&self, p: PedidoConversa, cx: &mut Context<Self>) {
        if let Some(f) = self.ao_conversa.clone() {
            cx.defer(move |cx| f(p, cx));
        }
    }

    /// Arrastando a aba de uma conversa (ou de um terminal) daqui (para a faixa "Painel de baixo")?
    fn arrastando_conversa_daqui(&self, cx: &App) -> bool {
        self.arrasto.as_ref().is_some_and(|(id, de)| cx.has_active_drag() && *de < MAX_GRUPOS && (agente_do_id(id).is_some() || terminal_do_id(id).is_some()))
    }

    /// A faixa "Painel de baixo" embaixo da área dos editores, enquanto a aba de uma conversa é arrastada com o painel
    /// fechado (aberto, é ele que recebe): soltar ali leva a sessão para o painel embaixo da IDE.
    pub(super) fn faixa_embaixo(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.painel_aberto || !self.arrastando_conversa_daqui(cx) {
            return None;
        }
        let acesa = self.alvo_embaixo;
        Some(
            div()
                .id("ide-soltar-embaixo")
                .debug_selector(|| "ide-soltar-embaixo".into())
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(gpui::relative(0.25))
                .min_h(px(60.))
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .border_t_2()
                .border_color(t.foco.opacity(if acesa { 0.9 } else { 0.4 }))
                // quase opaca (o texto se lê por cima do editor), com o tom do foco por cima quando o mouse está nela
                .bg(t.elevado.opacity(0.95))
                .child(div().absolute().inset_0().bg(t.foco.opacity(if acesa { 0.16 } else { 0.04 })))
                .text_size(px(t.fontes.ui_tamanho))
                .text_color(if acesa { t.texto } else { t.apagado })
                .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<ArrastoAba>, _, cx| {
                    let dentro = ev.bounds.contains(&ev.event.position);
                    if dentro {
                        // por cima dos grupos: o grupo embaixo não recebe
                        this.alvo = None;
                    }
                    if this.alvo_embaixo != dentro {
                        this.alvo_embaixo = dentro;
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(|this, a: &ArrastoAba, _, cx| {
                    this.arrasto = None;
                    this.alvo = None;
                    this.alvo_embaixo = false;
                    if let Some(agente) = a.agente() {
                        this.pedir(PedidoConversa::ParaOPainel(agente.to_string()), cx);
                    } else if let Some(pty) = terminal_do_id(&a.id) {
                        this.pedir(PedidoConversa::TerminalParaOPainel(pty.to_string()), cx);
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(gpui::svg().path("icons/panel-bottom.svg").size(px(16.)).text_color(t.foco))
                        .child(tr!("Soltar aqui para levar ao painel de baixo")),
                )
                .into_any_element(),
        )
    }

    /// Botão direito na aba da conversa: o menu da sessão (o mesmo da aba dela no painel: Mover para, a troca de modo,
    /// Renomear sessão…, Bifurcar, Continuar ou Encerrar, Copiar id da sessão, Revelar no escritório) com Fechar aba (a
    /// sessão continua) e Fechar as outras abas (as do grupo). `confirmando`: o segundo clique de "Encerrar sessão".
    pub(super) fn menu_da_conversa(&mut self, id_aba: String, g: usize, x: f32, y: f32, confirmando: bool, cx: &mut Context<Self>) {
        let Some(i) = self.abas.iter().position(|a| a.id == id_aba && a.grupo == g) else { return };
        let (Vista::Conversa(c), Some(agente)) = (&self.abas[i].vista, self.abas[i].agente()) else { return };
        let (c, agente) = (c.clone(), agente.to_string());
        let outras = self.abas.iter().filter(|a| a.grupo == g).count() > 1;
        let (estado, sessao) = c.read(cx).estado_da_sessao(&agente, outras, confirmando, cx);
        let fraca = cx.entity().downgrade();
        let fechar: Acao = {
            let (f, id) = (fraca.clone(), id_aba.clone());
            Rc::new(move |_, cx| {
                let _ = f.update(cx, |ide: &mut Ide, cx| {
                    if let Some(i) = ide.abas.iter().position(|a| a.id == id && a.grupo == g) {
                        ide.fechar_conversa(i, cx);
                    }
                });
            })
        };
        let fechar_outras: Acao = {
            let (f, id) = (fraca.clone(), id_aba.clone());
            Rc::new(move |_, cx| {
                let _ = f.update(cx, |ide: &mut Ide, cx| ide.fechar_outras_do_grupo(&id, g, cx));
            })
        };
        // o menu fecha depois do clique (`fechar_menu`, adiado): o de confirmar abre depois dele
        let reabrir: Acao = Rc::new(move |_, cx| {
            let (f, id) = (fraca.clone(), id_aba.clone());
            cx.defer(move |cx| {
                let _ = f.update(cx, |ide: &mut Ide, cx| ide.menu_da_conversa(id, g, x, y, true, cx));
            });
        });
        let mut itens = Conversa::itens_da_sessao(c.downgrade(), &agente, sessao, x, y, crate::painel::opcoes_da_sessao(&estado), fechar, Some(fechar_outras), reabrir);
        if let Some(r) = self.item_reabrir(cx) {
            itens.push(crate::menu::ItemMenu::Sep);
            itens.push(r);
        }
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// Botão direito numa aba: a de uma sessão do Claude, a de um terminal comum ou a de um arquivo.
    pub(super) fn menu_da_aba(&mut self, id_aba: String, g: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        if agente_do_id(&id_aba).is_some() {
            self.menu_da_conversa(id_aba, g, x, y, false, cx);
        } else if terminal_do_id(&id_aba).is_some() {
            self.menu_do_terminal(id_aba, g, x, y, cx);
        } else {
            self.menu_da_aba_de_arquivo(id_aba, g, x, y, cx);
        }
    }

    /// Botão direito na aba de um terminal comum: Renomear…, Limpar terminal, Copiar caminho da pasta, Mover para o
    /// painel, Fechar (encerra o shell), Fechar as outras abas (as do grupo) e Reabrir aba fechada.
    fn menu_do_terminal(&mut self, id_aba: String, g: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(i) = self.abas.iter().position(|a| a.id == id_aba && a.grupo == g) else { return };
        let (Vista::Conversa(c), Some(pty)) = (&self.abas[i].vista, self.abas[i].terminal()) else { return };
        let (c, pty) = (c.clone(), pty.to_string());
        let outras = self.abas.iter().filter(|a| a.grupo == g).count() > 1;
        let fraca = cx.entity().downgrade();
        let fechar: Acao = {
            let (f, id) = (fraca.clone(), id_aba.clone());
            Rc::new(move |_, cx| {
                let _ = f.update(cx, |ide: &mut Ide, cx| {
                    if let Some(i) = ide.abas.iter().position(|a| a.id == id && a.grupo == g) {
                        ide.fechar_conversa(i, cx);
                    }
                });
            })
        };
        let fechar_outras: Acao = {
            let (f, id) = (fraca.clone(), id_aba.clone());
            Rc::new(move |_, cx| {
                let _ = f.update(cx, |ide: &mut Ide, cx| ide.fechar_outras_do_grupo(&id, g, cx));
            })
        };
        let reabrir: Option<Acao> = self.ao_conversa.clone().filter(|_| self.tem_fechada()).map(|f| -> Acao {
            Rc::new(move |_, cx| {
                let f = f.clone();
                cx.defer(move |cx| f(PedidoConversa::Reabrir, cx));
            })
        });
        let com_tela = c.read(cx).com_tela();
        let opcoes = crate::painel::opcoes_do_terminal_no_editor(com_tela, outras, reabrir.is_some());
        // "Mudar cor…" e "Mudar ícone…": o menu das cores / dos ícones no mesmo ponto (depois do fechar do clique, que
        // também é adiado)
        let outro_menu: crate::conversa::AbrirMenu = {
            let f = fraca.clone();
            Rc::new(move |itens, _, cx| {
                let f = f.clone();
                cx.defer(move |cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| {
                        ide.menu = Some(Menu::novo(x, y, itens));
                        cx.notify();
                    });
                });
            })
        };
        let itens = Conversa::itens_do_terminal_no_editor(c.downgrade(), &pty, x, y, opcoes, fechar, Some(fechar_outras), reabrir, outro_menu, cx);
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// "Fechar as outras abas" na aba da conversa: as outras do grupo fecham (as conversas saem, as sessões continuam);
    /// as de arquivo com alterações não salvas ficam, com um aviso.
    pub(super) fn fechar_outras_do_grupo(&mut self, id: &str, g: usize, cx: &mut Context<Self>) {
        let outras: Vec<String> = self.abas.iter().filter(|a| a.grupo == g && a.id != id).map(|a| a.id.clone()).collect();
        let mut ficaram = 0;
        for o in outras {
            let Some(i) = self.abas.iter().position(|a| a.grupo == g && a.id == o) else { continue };
            if self.abas[i].sujo {
                ficaram += 1;
                continue;
            }
            self.fechar_aba(i, false, 0., 0., cx);
        }
        if let Some(i) = self.abas.iter().position(|a| a.grupo == g && a.id == id) {
            self.ativar_aba(i, cx);
        }
        if ficaram > 0 {
            self.nota(trn!(ficaram, "{n} aba com alterações não salvas ficou aberta", "{n} abas com alterações não salvas ficaram abertas"));
        }
        cx.notify();
    }

    /// Para os testes: os textos do menu aberto (os separadores ficam de fora).
    #[cfg(test)]
    pub fn rotulos_do_menu(&self) -> Option<Vec<String>> {
        let m = self.menu.as_ref()?;
        Some(m.itens.iter().filter_map(|i| if let crate::menu::ItemMenu::Item { rotulo, .. } = i { Some(rotulo.clone()) } else { None }).collect())
    }

    /// O título e o ícone da aba da conversa (o nome do agente; o ícone do Claude ou do terminal). A de um terminal
    /// comum: o nome dado em "Renomear…" ou o da pasta.
    /// A de um terminal com cor ou ícone dados ("Mudar cor…", "Mudar ícone…"): o ícone na cor e a cor da risca embaixo.
    pub(super) fn aba_da_conversa(c: &Entity<Conversa>, ativa: bool, t: &Tema, cx: &App) -> (AnyElement, String, Option<gpui::Hsla>) {
        let conversa = c.read(cx);
        let (nome, terminal) = conversa.titulo_da_aba();
        let pty = conversa.terminal_do_editor().filter(|_| conversa.so_terminal);
        let marcado = pty.as_deref().and_then(|p| conversa.icone_da_marca(p, 15., t));
        let risca = pty.as_deref().and_then(|p| conversa.cor_da_aba(p, t));
        let icone = match marcado {
            Some(i) => div().flex_none().when(!ativa, |d| d.opacity(0.85)).child(i).into_any_element(),
            None => super::super::icones::icone(if terminal { "console" } else { "claude" }, 16., t.escuro).when(!ativa, |s| s.opacity(0.75)).into_any_element(),
        };
        (icone, nome, risca)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn id_da_aba_leva_o_agente() {
        assert_eq!(id_da_conversa("ag1"), "conversa:ag1");
        assert_eq!(agente_do_id("conversa:ag1"), Some("ag1"));
        // a aba única da versão anterior não tinha agente
        assert_eq!(agente_do_id("conversa"), None);
        assert_eq!(agente_do_id("conversa:"), None);
        assert_eq!(agente_do_id("arquivo:conversa:x"), None);
        let a = ArrastoAba::conversa("ag1", DE_PAINEL);
        assert!(a.de_fora());
        assert_eq!(a.agente(), Some("ag1"));
        // o terminal comum do painel: sem agente, vira aba "shell:<pty>"
        let s = ArrastoAba { id: "shell:7".into(), grupo: DE_PAINEL };
        assert!(s.de_fora());
        assert_eq!(s.agente(), None);
        assert_eq!(terminal_do_id(&s.id), Some("7"));
        assert_eq!(id_do_terminal("7"), "shell:7");
        assert_eq!(terminal_do_id("shell:"), None);
        assert_eq!(terminal_do_id("conversa:ag1"), None);
        assert!(!ArrastoAba { id: "conversa:ag1".into(), grupo: 1 }.de_fora());
    }
}
