//! O estado do git do dia a dia que entrou depois do painel (`git_painel.rs`): a seleção de vários arquivos
//! (`git_selecao.rs`), a caixa dos remotos (`git_remotos_ui.rs`), as tags (`git_tags.rs`), o push forçado e a branch do
//! remoto (`git_forcar.rs`), a troca de branch com alterações (`git_trocar.rs`). Aqui ficam o estado de tudo isso, o
//! formulário de vários campos (nova tag, adicionar ou editar remoto), as caixas por cima da IDE e o Esc delas.

use super::git_remotos_ui::Remotos;
use super::*;
use crate::ide::git_remotos::Tag;

/// O que roda com os valores do formulário (na ordem dos campos).
pub(super) type AcaoFormulario = Rc<dyn Fn(&mut Ide, Vec<String>, &mut Context<Ide>)>;

pub(super) struct Campo {
    pub rotulo: String,
    pub campo: Entity<InputState>,
    pub obrigatorio: bool,
}

/// Uma caixa com vários campos (nova tag: nome e mensagem; remoto: nome e endereço).
pub(super) struct Formulario {
    pub titulo: String,
    pub texto: Option<String>,
    pub campos: Vec<Campo>,
    pub botao: String,
    pub acao: AcaoFormulario,
    _subs: Vec<Subscription>,
}

/// Um campo pedido: o rótulo, o valor inicial, a dica e se é obrigatório.
pub(super) struct PedidoCampo {
    pub rotulo: String,
    pub valor: String,
    pub dica: String,
    pub obrigatorio: bool,
}

#[derive(Default)]
pub(super) struct Extra {
    /// Os arquivos selecionados na lista de Alterações (Ctrl e Shift) e o de onde o Shift conta.
    pub selecao: HashSet<String>,
    pub ancora: Option<String>,
    pub formulario: Option<Formulario>,
    pub remotos: Option<Remotos>,
    /// As tags (None: ainda não lidas, ou para reler), se estão sendo lidas e se a seção do Histórico está aberta.
    pub tags: Option<Vec<Tag>>,
    pub lendo_tags: bool,
    pub tags_abertas: bool,
}

impl Ide {
    /// Abre o formulário (os campos precisam da janela). O primeiro campo recebe o teclado; Enter em qualquer um
    /// confirma.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn abrir_formulario(&mut self, titulo: String, texto: Option<String>, campos: Vec<PedidoCampo>, botao: String, acao: AcaoFormulario, window: &mut Window, cx: &mut Context<Self>) {
        let mut subs = Vec::new();
        let mut cs = Vec::new();
        for (i, p) in campos.into_iter().enumerate() {
            let campo = cx.new(|cx| {
                let mut c = InputState::new(window, cx).placeholder(p.dica.clone());
                c.set_value(p.valor.clone(), window, cx);
                if i == 0 {
                    c.focus(window, cx);
                }
                c
            });
            subs.push(cx.subscribe_in(&campo, window, |this: &mut Ide, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.responder_formulario(true, window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }));
            cs.push(Campo { rotulo: p.rotulo, campo, obrigatorio: p.obrigatorio });
        }
        self.menu = None;
        self.gp.extra.formulario = Some(Formulario { titulo, texto, campos: cs, botao, acao, _subs: subs });
        cx.notify();
    }

    /// Confirma (com os obrigatórios preenchidos) ou fecha o formulário.
    pub(super) fn responder_formulario(&mut self, sim: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.gp.extra.formulario.take() else { return };
        if sim {
            let valores: Vec<String> = f.campos.iter().map(|c| c.campo.read(cx).value().trim().to_string()).collect();
            if f.campos.iter().zip(&valores).any(|(c, v)| c.obrigatorio && v.is_empty()) {
                self.gp.extra.formulario = Some(f);
                return;
            }
            (f.acao)(self, valores, cx);
        }
        window.focus(&self.foco, cx);
        cx.notify();
    }

    /// O Esc das caixas daqui (o formulário, depois a dos remotos). `true` se a tecla foi usada.
    pub(super) fn teclas_git_extra(&mut self, k: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if k.key != "escape" || self.confirmacao.is_some() || self.menu.is_some() {
            return false;
        }
        if self.gp.extra.formulario.is_some() {
            self.responder_formulario(false, window, cx);
        } else if self.gp.extra.remotos.is_some() {
            self.gp.extra.remotos = None;
            window.focus(&self.foco, cx);
        } else {
            return false;
        }
        cx.stop_propagation();
        cx.notify();
        true
    }

    /// As caixas por cima da IDE (a dos remotos e o formulário), antes da confirmação e do menu (que ficam por cima).
    pub(super) fn git_extra_el(&mut self, t: &Tema, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.carregar_tags_se_preciso(cx);
        let mut v = Vec::new();
        v.extend(self.remotos_el(t, cx));
        v.extend(self.formulario_el(t, cx));
        v
    }

    fn formulario_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.gp.extra.formulario.as_ref()?;
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let campos: Vec<AnyElement> = f
            .campos
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let sel = format!("form-git-campo:{i}");
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().text_size(pequeno).text_color(t.apagado).child(c.rotulo.clone()))
                    .child(div().debug_selector(move || sel.clone()).child(Input::new(&c.campo)))
                    .into_any_element()
            })
            .collect();
        let pode = !f.campos.iter().any(|c| c.obrigatorio && c.campo.read(cx).value().trim().is_empty());
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.))
                .bg(gpui::rgba(0x00000033))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.responder_formulario(false, window, cx)))
                .child(
                    div()
                        .w(px(420.))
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
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(f.titulo.clone()))
                        .children(f.texto.clone().map(|x| div().text_size(pequeno).text_color(t.apagado).child(x)))
                        .children(campos)
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .child(div().id("form-git-nao").debug_selector(|| "form-git-nao".into()).px(px(12.)).py(px(4.)).rounded(px(6.)).bg(t.el_fundo).hover(|d| d.bg(t.el_hover)).on_click(cx.listener(|this, _, window, cx| this.responder_formulario(false, window, cx))).child(tr!("Cancelar")))
                                .child(
                                    div()
                                        .id("form-git-sim")
                                        .debug_selector(|| "form-git-sim".into())
                                        .px(px(12.))
                                        .py(px(4.))
                                        .rounded(px(6.))
                                        .bg(t.el_fundo)
                                        .text_color(if pode { t.texto } else { t.apagado })
                                        .hover(|d| d.bg(t.el_hover))
                                        .on_click(cx.listener(|this, _, window, cx| this.responder_formulario(true, window, cx)))
                                        .child(f.botao.clone()),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
