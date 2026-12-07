//! Editor do personagem no painel do agente (port de `client/src/ui/character-editor.ts` e `appearance-fields.ts`):
//! nome, "Sortear" e as peças (pele, cabelo, roupa...) com a prévia de corpo inteiro. "Salvar" grava o personagem do
//! projeto (a sala): a próxima sessão nesta sala chega com ele. Com os agentes como jogadores, a prévia é o jogador
//! na jogada do estado do agente (animada) e as peças são as que o uniforme usa (as mesmas chaves das pessoas).

use crate::menu::AoClicar;
use crate::tema::Tema;
use arte::editor;
use arte::{Aparencia, Look};
use gpui::prelude::FluentBuilder;
use gpui::{div, img, px, AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString, StatefulInteractiveElement, Styled, Window};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Sizable, Size};
use nucleo::tipos::AgentInfo;
use std::rc::Rc;
use std::sync::Arc;

/// Pixels de tela por pixel do personagem na prévia.
const ESCALA_PREVIA: u32 = 4;
const NOME_MAX: usize = 24;

/// O jogador da prévia: a seed (o número da camisa), a jogada e o quadro.
type QuadroJogador = (u32, arte::Jogada, i32);

/// A última prévia desenhada: a aparência, o jogador (`None` = pessoa) e a imagem.
type Previa = (Aparencia, Option<QuadroJogador>, Arc<RenderImage>);

pub struct EditorPersonagem {
    pub agente: String,
    seed: u32,
    look: Look,
    /// A aparência sorteada pela seed (sem peças): o que não mudar não vai em `parts`.
    base: Aparencia,
    pub rascunho: Aparencia,
    pub nome: Entity<InputState>,
    pub erro: Option<String>,
    pub ocupado: bool,
    pub confirmar_reset: bool,
    previa: std::cell::RefCell<Option<Previa>>,
}

fn semente_aleatoria() -> u32 {
    let mut b = [0u8; 4];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_err() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        return (n as u32) ^ ((n >> 32) as u32);
    }
    u32::from_le_bytes(b)
}

impl EditorPersonagem {
    pub fn abrir<V: 'static>(a: &AgentInfo, window: &mut Window, cx: &mut Context<V>) -> Self {
        let look = Look::do_char(a.look).unwrap_or(Look::F);
        let base = arte::aparencia_da_semente(a.seed, Some(look), false, None);
        let parts = a.parts.as_ref().and_then(arte::AppearanceParts::do_json);
        let rascunho = arte::aparencia_da_semente(a.seed, Some(look), false, parts.as_ref());
        let valor = a.personagem.clone().unwrap_or_else(|| a.name.clone());
        let nome = cx.new(|cx| {
            let mut c = InputState::new(window, cx).default_value(valor);
            c.focus(window, cx);
            c.select_all(window, cx);
            c
        });
        EditorPersonagem { agente: a.id.clone(), seed: a.seed, look, base, rascunho, nome, erro: None, ocupado: false, confirmar_reset: false, previa: Default::default() }
    }

    /// "Sortear": outra aparência (desfaz as peças escolhidas).
    pub fn sortear(&mut self) {
        self.seed = semente_aleatoria();
        self.base = arte::aparencia_da_semente(self.seed, Some(self.look), false, None);
        self.rascunho = self.base.clone();
    }

    pub fn escolher(&mut self, chave: &str, v: &str) {
        if editor::conflito(&self.rascunho, chave, v).is_some() {
            return;
        }
        editor::definir(&mut self.rascunho, chave, v);
        editor::ajustar(&mut self.rascunho);
    }

    /// O que vai para o núcleo: nome, seed e as peças mudadas.
    pub fn pedido(&self, cx: &App) -> (String, u32, serde_json::Map<String, serde_json::Value>) {
        let nome: String = self.nome.read(cx).value().trim().chars().take(NOME_MAX).collect();
        (nome, self.seed, editor::pecas_mudadas(&self.base, &self.rascunho))
    }

    /// A prévia de corpo inteiro: a pessoa parada ou, com `jogo` (a jogada e o relógio em ms), o jogador no quadro.
    fn imagem_previa(&self, jogo: Option<(arte::Jogada, u64)>) -> Arc<RenderImage> {
        let chave = jogo.map(|(j, ms)| (self.seed, j, j.quadro_em(ms)));
        if let Some((a, c, i)) = &*self.previa.borrow()
            && *a == self.rascunho
            && *c == chave
        {
            return i.clone();
        }
        let im = match chave {
            Some((seed, j, q)) => arte::jogador_quadro(&self.rascunho, arte::numero_da_semente(seed), Some(j), q),
            None => arte::personagem_parado(&self.rascunho),
        };
        let i = crate::avatar::render_image(arte::ampliar(&im, ESCALA_PREVIA));
        *self.previa.borrow_mut() = Some((self.rascunho.clone(), chave, i.clone()));
        i
    }
}

/// Escolher uma peça do personagem: a parte e o valor.
pub type AoEscolherPeca = Rc<dyn Fn(&'static str, String, &mut Window, &mut App)>;

/// As ações do editor (na vista que o mostra).
pub struct AcoesPersonagem {
    pub escolher: AoEscolherPeca,
    pub sortear: AoClicar,
    pub salvar: AoClicar,
    pub cancelar: AoClicar,
    pub reset: AoClicar,
}

/// O editor, embaixo do topo do painel. `custom`: o agente já tem personagem salvo ("Voltar ao sorteio" aparece).
/// `jogo`: os agentes são jogadores (a jogada do estado do agente e o relógio da animação, em ms).
pub fn render(e: &EditorPersonagem, custom: bool, jogo: Option<(arte::Jogada, u64)>, t: &Tema, acoes: AcoesPersonagem) -> AnyElement {
    let previa = e.imagem_previa(jogo);
    let (grupos_do_estilo, opcoes_de): (_, fn(&Aparencia, &str) -> Vec<String>) =
        if jogo.is_some() { (editor::GRUPOS_JOGADOR, editor::opcoes_jogador) } else { (editor::GRUPOS, editor::opcoes) };
    let a = e.rascunho.clone();
    let AcoesPersonagem { escolher, sortear, salvar, cancelar, reset } = acoes;
    let botao = |id: &'static str, rotulo: &'static str, primario: bool| {
        div()
            .id(id)
            .h(px(28.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .bg(if primario { t.destaque } else { t.el_fundo })
            .hover(|d| d.opacity(0.9))
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if primario { gpui::white() } else { t.texto })
            .child(rotulo)
    };
    let grupos = grupos_do_estilo.iter().map(|(titulo, linhas)| {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().mb(px(2.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(traducao::traduzir(titulo)))
            .children(linhas.iter().filter(|l| editor::linha_visivel(l.chave, &a)).map(|l| {
                let atual = editor::valor(&a, l.chave);
                let opcoes = opcoes_de(&a, l.chave);
                div()
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .child(div().w(px(56.)).flex_none().pt(px(4.)).text_size(px(11.)).text_color(t.fraco).child(traducao::traduzir(l.rotulo)))
                    .child(div().flex().flex_wrap().gap(px(4.)).flex_1().min_w_0().children(opcoes.into_iter().map(|v| {
                        let marcado = v == atual;
                        let conflito = editor::conflito(&a, l.chave, &v).is_some();
                        let (chave, esc, v2) = (l.chave, escolher.clone(), v.clone());
                        let seletor = format!("char:{}:{v}", l.chave);
                        let d = div().id(SharedString::from(seletor.clone())).debug_selector(move || seletor);
                        let d = if l.cor {
                            let c = crate::tema::cor(&v).unwrap_or(t.texto);
                            d.size(px(22.)).rounded(px(5.)).bg(c).border_2().border_color(if marcado { t.texto } else { gpui::transparent_black() })
                        } else {
                            d.h(px(24.))
                                .px(px(8.))
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .border_1()
                                .border_color(if marcado { t.destaque } else { t.linha_forte })
                                .bg(if marcado { crate::tema::misturar(t.destaque, t.elevado, 0.2) } else { t.el_fundo })
                                .text_size(px(12.))
                                .text_color(t.texto)
                                .child(editor::rotulo_estilo(l.chave, &v))
                        };
                        d.when(conflito, |d| d.opacity(0.35))
                            .when(!conflito, |d| d.hover(|d| d.opacity(0.85)).on_click(move |_, w, cx| esc(chave, v2.clone(), w, cx)))
                            .into_any_element()
                    })))
            }))
    });
    div()
        .mt(px(12.))
        .p(px(12.))
        .flex()
        .flex_col()
        .rounded(px(9.))
        .border_1()
        .border_color(t.linha_forte)
        .bg(t.el_fundo)
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(12.))
                .child(div().id("char-previa").debug_selector(|| "char-previa".into()).flex_none().rounded(px(4.)).bg(gpui::rgba(0xffffff0a)).child(img(previa).w(px(96.)).h(px(136.))))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .flex_1()
                        .min_w_0()
                        .child(div().flex().flex_col().gap(px(4.)).text_size(px(12.)).text_color(t.apagado).child(tr!("Nome")).child(Input::new(&e.nome).with_size(Size::Size(px(14. / 0.875)))))
                        .child(botao("char-sortear", tr!("Sortear"), false).self_start().on_click(move |_, w, cx| sortear(w, cx))),
                ),
        )
        .child(div().mt(px(8.)).text_size(px(11.5)).text_color(t.apagado).child(tr!("Vale para o projeto: a próxima sessão nele chega com este personagem.")))
        .child(div().mt(px(10.)).flex().flex_col().gap(px(10.)).children(grupos))
        .children(e.erro.clone().map(|m| div().mt(px(8.)).text_size(px(12.)).text_color(t.erro).child(m)))
        .child(
            div()
                .mt(px(12.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(botao("char-salvar", tr!("Salvar"), true).when(e.ocupado, |d| d.opacity(0.6)).on_click(move |_, w, cx| salvar(w, cx)))
                .child(botao("char-cancelar", tr!("Cancelar"), false).on_click(move |_, w, cx| cancelar(w, cx)))
                .when(custom, |d| {
                    d.child(
                        div()
                            .id("char-reset")
                            .ml(px(6.))
                            .text_size(px(12.))
                            .text_color(t.apagado)
                            .hover(|d| d.text_color(t.texto))
                            .on_click(move |_, w, cx| reset(w, cx))
                            .child(if e.confirmar_reset { tr!("Confirmar: voltar ao sorteio") } else { tr!("Voltar ao sorteio") }),
                    )
                }),
        )
        .into_any_element()
}
