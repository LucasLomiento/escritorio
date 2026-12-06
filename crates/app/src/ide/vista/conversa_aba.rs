//! A conversa numa aba da área dos editores, como a extensão do Claude no VS Code: a principal diz se ela aparece
//! (`mostrar_conversa`) e a IDE a põe no grupo e na posição onde estava (ou no grupo em foco), sempre uma só e nunca nos
//! dois grupos. Arrastar a aba muda de lugar ou de grupo como as de arquivo; arrastada para a faixa "Painel de baixo",
//! ela vai para o painel embaixo da IDE. A conversa arrastada do painel ou da janela solta (pelo ícone da barra dela)
//! cai numa aba ou divide o editor. Fechar a aba fecha a conversa (a sessão continua).

use super::grupos::{self, Alvo, MAX_GRUPOS};
use super::{Aba, ArrastoAba, Ide, Vista};
use crate::lugar_conversa::Lugar;
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Styled};
use std::rc::Rc;

/// O id da aba da conversa (as outras são "arquivo:…" e "diff:…").
pub const ID_CONVERSA: &str = "conversa";
/// O "grupo" da conversa arrastada de fora da IDE (o painel de baixo ou a janela solta).
pub const DE_FORA: usize = usize::MAX;

/// O que a aba da conversa pede à principal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PedidoConversa {
    /// Fechou a aba (Ctrl+W, o "×", o botão do meio): a conversa fecha; a sessão continua.
    Fechar,
    /// Ir para outro lugar (arrastada para a faixa do painel de baixo) ou vir para cá (arrastada de fora).
    Lugar(Lugar),
}

pub type AoConversa = Rc<dyn Fn(PedidoConversa, &mut App)>;

impl ArrastoAba {
    /// A conversa arrastada pela barra dela, do painel de baixo ou da janela solta.
    pub fn conversa() -> ArrastoAba {
        ArrastoAba { id: ID_CONVERSA.into(), grupo: DE_FORA }
    }
}

impl Ide {
    /// A principal diz se a conversa aparece numa aba daqui (`None`: sai). Antes de as abas guardadas voltarem, só fica
    /// anotado (ela entra no lugar guardado junto com as outras).
    pub fn mostrar_conversa(&mut self, c: Option<Entity<crate::conversa::Conversa>>, cx: &mut Context<Self>) {
        self.conversa = c;
        if self.lembrar_pronto() {
            self.sincronizar_conversa(cx);
        }
        cx.notify();
    }

    /// A conversa está (ou vai estar) numa aba daqui?
    pub fn tem_conversa(&self) -> bool {
        self.conversa.is_some()
    }

    /// Nada recebe a aba arrastada agora (o mouse está por cima da janela solta da conversa).
    pub fn limpar_alvo(&mut self, cx: &mut Context<Self>) {
        self.definir_alvo(None, cx);
    }

    /// A aba da conversa é a que aparece no grupo dela?
    pub fn conversa_a_vista(&self) -> bool {
        self.abas.iter().position(|a| a.eh_conversa()).is_some_and(|i| self.ativa_do(self.abas[i].grupo) == Some(i))
    }

    /// Mostra a aba da conversa (abrir um agente com ela atrás de um arquivo) e põe o grupo dela em foco.
    pub fn revelar_conversa(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.abas.iter().position(|a| a.eh_conversa()) {
            self.ativar_aba(i, cx);
        }
    }

    /// Põe ou tira a aba conforme o pedido da principal (e troca a entidade, se for outra).
    pub(super) fn sincronizar_conversa(&mut self, cx: &mut Context<Self>) {
        let i = self.abas.iter().position(|a| a.eh_conversa());
        match (self.conversa.clone(), i) {
            (Some(c), None) => self.inserir_conversa(c, cx),
            (None, Some(_)) => self.tirar_conversa(),
            (Some(c), Some(i)) => {
                if !matches!(&self.abas[i].vista, Vista::Conversa(x) if x.entity_id() == c.entity_id()) {
                    self.abas[i].vista = Vista::Conversa(c);
                }
            }
            (None, None) => {}
        }
    }

    /// A aba da conversa entra no lugar guardado (sem lugar, no fim do grupo em foco) e fica ativa.
    fn inserir_conversa(&mut self, c: Entity<crate::conversa::Conversa>, cx: &mut Context<Self>) {
        let (g, k) = self.pos_conversa.take().unwrap_or((self.grupo_foco, usize::MAX));
        let (g, novo) = grupos::grupo_de_entrada(g, self.grupos, self.grupo_foco);
        if novo {
            self.grupos += 1;
            self.proporcao = grupos::PROPORCAO_PADRAO;
            self.ativas[g] = None;
        }
        let mut aba = Aba::vazia(ID_CONVERSA.into(), String::new());
        aba.vista = Vista::Conversa(c.clone());
        aba.grupo = g;
        let pos = grupos::indice_para(&self.abas, g, k);
        self.abas.insert(pos, aba);
        self.ativar_indice(pos);
        c.update(cx, |c, cx| c.pedir_foco(cx));
    }

    /// Tira a aba da conversa, guardando o grupo e a posição dela (é ali que ela volta).
    fn tirar_conversa(&mut self) {
        let Some(i) = self.abas.iter().position(|a| a.eh_conversa()) else { return };
        self.pos_conversa = Some((self.abas[i].grupo, grupos::posicao_no_grupo(&self.abas, i).unwrap_or(usize::MAX)));
        self.tirar_aba(i);
    }

    /// Fechou a aba da conversa: sai daqui e a principal fecha a conversa (a sessão continua).
    pub(super) fn fechar_conversa(&mut self, cx: &mut Context<Self>) {
        self.tirar_conversa();
        self.conversa = None;
        self.pedir(PedidoConversa::Fechar, cx);
        cx.notify();
    }

    /// A conversa arrastada de fora caiu no alvo: ela entra ali quando a principal a mandar para cá.
    pub(super) fn receber_conversa(&mut self, alvo: Alvo, cx: &mut Context<Self>) {
        if alvo.grupo > self.grupos || alvo.grupo >= MAX_GRUPOS {
            return;
        }
        self.pos_conversa = Some(grupos::posicao_do_alvo(&self.abas, alvo));
        self.pedir(PedidoConversa::Lugar(Lugar::Editor), cx);
    }

    /// O pedido vai para a principal depois deste update (ela mexe nesta IDE de volta).
    fn pedir(&self, p: PedidoConversa, cx: &mut Context<Self>) {
        if let Some(f) = self.ao_conversa.clone() {
            cx.defer(move |cx| f(p, cx));
        }
    }

    /// Arrastando a conversa: de fora (o painel ou a janela solta) ou a própria aba daqui.
    pub(super) fn arrastando_conversa(&self, cx: &App) -> Option<bool> {
        let (id, de) = self.arrasto.as_ref()?;
        (cx.has_active_drag() && id == ID_CONVERSA).then_some(*de == DE_FORA)
    }

    /// A faixa "Painel de baixo" embaixo da área dos editores, enquanto a aba da conversa é arrastada: soltar ali leva
    /// a conversa para o painel embaixo da IDE.
    pub(super) fn faixa_embaixo(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.arrastando_conversa(cx) != Some(false) {
            return None;
        }
        let acesa = self.alvo_embaixo;
        Some(
            div()
                .id("ide-soltar-embaixo")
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
                .on_drop(cx.listener(|this, _: &ArrastoAba, _, cx| {
                    this.arrasto = None;
                    this.alvo = None;
                    this.alvo_embaixo = false;
                    this.pedir(PedidoConversa::Lugar(Lugar::Embaixo), cx);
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

    /// O título e o ícone da aba da conversa (o nome do agente ou do terminal; o ícone do Claude ou do terminal).
    pub(super) fn aba_da_conversa(c: &Entity<crate::conversa::Conversa>, ativa: bool, t: &Tema, cx: &App) -> (AnyElement, String) {
        let (nome, terminal) = c.read(cx).titulo_da_aba();
        let icone = super::super::icones::icone(if terminal { "console" } else { "claude" }, 16., t.escuro).when(!ativa, |s| s.opacity(0.75));
        (icone.into_any_element(), nome)
    }
}
