//! Configurações > Atalhos de teclado, no jeito do "Keyboard Shortcuts" do VS Code: a busca (pelo nome, pela
//! categoria, por onde vale ou pela tecla: "ctrl+j" acha), a lista com Ação, Tecla e Onde vale (uma linha por tecla; a
//! ação sem tecla tem uma linha vazia) e a marca "Alterado". O clique duplo ou o lápis abre a captura ("Pressione a
//! combinação desejada e Enter", Esc cancela), que mostra a combinação enquanto ela é apertada e avisa quando outra
//! ação já usa a tecla no mesmo lugar (com "Trocar mesmo assim", que a tira da outra) ou quando ela não pode ser usada.
//! O botão direito: Alterar, Adicionar outra tecla, Remover tecla, Voltar ao padrão, Copiar o id.

use super::{reservada, tira_do_terminal, Acao, Atalhos, Combinacao, Tecla, DEFS};
use crate::menu::{ItemMenu, Menu};
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, point, px, svg, AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, Modifiers,
    MouseButton, MouseDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable, Size};

/// A tela de trocar uma tecla.
pub struct Captura {
    pub acao: Acao,
    /// A tecla trocada (a posição dela na lista da ação); `None`: uma tecla a mais.
    pub indice: Option<usize>,
    /// A combinação apertada (a última).
    pub tecla: Option<Tecla>,
    /// Os modificadores apertados agora (para mostrar "Ctrl+Shift+…" antes da tecla).
    mods: Modifiers,
    foco: FocusHandle,
    _teclas: Subscription,
}

pub struct EditorAtalhos {
    busca: Entity<InputState>,
    /// A busca das Configurações (vale quando a daqui está vazia).
    pub de_fora: String,
    pub captura: Option<Captura>,
    menu: Option<Menu>,
    /// "Voltar todos ao padrão" pedindo confirmação.
    pub confirmar_todos: bool,
    idioma: traducao::Idioma,
    _subs: Vec<Subscription>,
}

/// Uma linha da lista: a ação e a posição da tecla (`None`: a ação está sem tecla).
type Linha = (Acao, Option<usize>);

fn termos(consulta: &str) -> Vec<String> {
    // "ctrl + j" vale como "ctrl+j"
    let c = crate::modelo::normalize_search(consulta).replace(" + ", "+").replace("+ ", "+").replace(" +", "+");
    c.split_whitespace().map(String::from).collect()
}

/// O texto onde a busca procura: o nome, o id, a categoria, onde vale e as teclas ("ctrl+j" e "ctrl-j").
fn texto_da_busca(a: Acao, tecla: Option<&Tecla>) -> String {
    let d = a.def();
    let mut s = format!("{} {} {} {}", d.nome(), d.id, d.categoria.nome(), d.contexto.nome());
    if let Some(t) = tecla {
        s.push(' ');
        s.push_str(&t.mostrar());
        s.push(' ');
        s.push_str(&t.texto());
    }
    crate::modelo::normalize_search(&s)
}

/// As linhas que batem com a busca, na ordem da lista.
pub fn linhas(atalhos: &Atalhos, consulta: &str) -> Vec<Linha> {
    let termos = termos(consulta);
    let mut v = Vec::new();
    for d in DEFS {
        let teclas = atalhos.teclas(d.acao);
        let bate = |t: Option<&Tecla>| {
            let texto = texto_da_busca(d.acao, t);
            termos.iter().all(|x| texto.contains(x.as_str()))
        };
        if teclas.is_empty() {
            if bate(None) {
                v.push((d.acao, None));
            }
        } else {
            for (i, t) in teclas.iter().enumerate() {
                if bate(Some(t)) {
                    v.push((d.acao, Some(i)));
                }
            }
        }
    }
    v
}

/// O texto que a busca das Configurações procura para achar esta categoria (todas as ações e teclas).
pub fn texto_para_as_configuracoes(atalhos: &Atalhos) -> String {
    DEFS.iter()
        .map(|d| {
            let teclas = atalhos.teclas(d.acao);
            let mut s = format!("{} {}", d.nome(), d.id);
            for t in &teclas {
                s.push_str(&format!(" {} {}", t.mostrar(), t.texto()));
            }
            s
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl EditorAtalhos {
    pub fn novo(window: &mut Window, cx: &mut Context<Self>) -> EditorAtalhos {
        let busca = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Buscar por ação, categoria ou tecla (ex.: ctrl+j)")));
        let sub = cx.subscribe(&busca, |_, _, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        });
        EditorAtalhos { busca, de_fora: String::new(), captura: None, menu: None, confirmar_todos: false, idioma: traducao::idioma(), _subs: vec![sub] }
    }

    /// A busca que vale: a daqui ou, vazia, a das Configurações.
    pub fn consulta(&self, cx: &App) -> String {
        let aqui = self.busca.read(cx).value().to_string();
        if aqui.trim().is_empty() { self.de_fora.clone() } else { aqui }
    }

    /// O Esc da janela: fecha primeiro o que está por cima aqui (a captura, o menu, a confirmação). `true`: fechou algo.
    pub fn fechar_por_cima(&mut self, cx: &mut Context<Self>) -> bool {
        if self.captura.is_some() {
            self.cancelar_captura(cx);
            return true;
        }
        if self.menu.take().is_some() || std::mem::take(&mut self.confirmar_todos) {
            cx.notify();
            return true;
        }
        false
    }

    /// Fecha a captura, o menu e a confirmação (as Configurações fecharam).
    pub fn fechar_tudo(&mut self, cx: &mut Context<Self>) {
        while self.fechar_por_cima(cx) {}
    }

    /// Abre a captura da tecla `indice` da ação (`None`: uma tecla a mais).
    pub fn capturar(&mut self, acao: Acao, indice: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.confirmar_todos = false;
        let foco = cx.focus_handle();
        window.focus(&foco, cx);
        super::capturar(cx, true);
        // antes de tudo (até do Tab da raiz e dos atalhos da janela): a combinação vai para a captura
        let fraca = cx.entity().downgrade();
        let teclas = cx.intercept_keystrokes(move |ev, window, cx| {
            let k = ev.keystroke.clone();
            let _ = fraca.update(cx, |e: &mut EditorAtalhos, cx| {
                if e.captura.is_some() {
                    cx.stop_propagation();
                    e.tecla_na_captura(&k, window, cx);
                }
            });
        });
        self.captura = Some(Captura { acao, indice, tecla: None, mods: Modifiers::default(), foco, _teclas: teclas });
        cx.notify();
    }

    fn tecla_na_captura(&mut self, k: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let m = &k.modifiers;
        let sem_mods = !m.control && !m.alt && !m.shift && !m.platform;
        if k.key == "escape" && sem_mods {
            self.cancelar_captura(cx);
            return;
        }
        if k.key == "enter" && sem_mods {
            self.salvar_captura(false, window, cx);
            return;
        }
        let Some(c) = self.captura.as_mut() else { return };
        c.mods = *m;
        if !super::so_modificador(&k.key) && !k.key.is_empty() {
            c.tecla = Some(Tecla::uma(Combinacao::do_evento(k)));
        }
        cx.notify();
    }

    pub fn cancelar_captura(&mut self, cx: &mut Context<Self>) {
        if self.captura.take().is_some() {
            super::capturar(cx, false);
            cx.notify();
        }
    }

    /// Grava a tecla capturada. Em uso por outra ação: só com `trocar` (e aí sai da outra).
    pub fn salvar_captura(&mut self, trocar: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = &self.captura else { return };
        let (acao, indice) = (c.acao, c.indice);
        let Some(t) = c.tecla.clone() else { return };
        if reservada(&t, acao).is_some() {
            return;
        }
        let conflitos = super::de(cx).conflitos(acao, &t);
        if !conflitos.is_empty() && !trocar {
            return;
        }
        self.captura = None;
        super::capturar(cx, false);
        super::mudar(cx, |a| {
            for o in &conflitos {
                a.tirar_tecla(*o, &t);
            }
            let mut v = a.teclas(acao);
            match indice {
                Some(i) if i < v.len() => v[i] = t,
                _ => v.push(t),
            }
            a.definir(acao, v);
        });
        cx.notify();
    }

    fn remover_tecla(acao: Acao, indice: Option<usize>, cx: &mut App) {
        super::mudar(cx, |a| {
            let mut v = a.teclas(acao);
            if let Some(i) = indice.filter(|i| *i < v.len()) {
                v.remove(i);
            }
            a.definir(acao, v);
        });
    }

    fn abrir_menu(&mut self, (acao, indice): Linha, x: f32, y: f32, cx: &mut Context<Self>) {
        let f = cx.entity().downgrade();
        let (f1, f2) = (f.clone(), f.clone());
        let mudou = super::de(cx).mudou(acao);
        let id = acao.def().id;
        let itens = vec![
            ItemMenu::novo(tr!("Alterar a tecla"), move |w, cx| {
                let _ = f1.update(cx, |e, cx| e.capturar(acao, indice, w, cx));
            }),
            ItemMenu::novo(tr!("Adicionar outra tecla"), move |w, cx| {
                let _ = f2.update(cx, |e, cx| e.capturar(acao, None, w, cx));
            })
            .desativado(indice.is_none()),
            ItemMenu::novo(tr!("Remover a tecla"), move |_, cx| Self::remover_tecla(acao, indice, cx)).desativado(indice.is_none()),
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Voltar ao padrão"), move |_, cx| super::mudar(cx, |a| a.voltar_ao_padrao(acao))).desativado(!mudou),
            ItemMenu::novo(tr!("Copiar o id"), move |_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(id.to_string()))).atalho(id),
        ];
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    // ---------------------------------------------------------------- o desenho

    fn tecla_em_caixas(t: &Tema, tecla: &Tecla) -> AnyElement {
        let caixa = |s: String| {
            div().px(px(5.)).rounded(px(3.)).border_1().border_color(t.linha_forte).bg(t.el_fundo).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(11.5)).child(s)
        };
        let mut d = div().flex().flex_wrap().items_center().gap(px(3.));
        for (n, c) in tecla.0.iter().enumerate() {
            if n > 0 {
                d = d.child(div().w(px(4.)));
            }
            let mostrado = c.mostrar();
            let partes: Vec<String> = if mostrado.ends_with("++") { mostrado.trim_end_matches("++").split('+').map(String::from).chain(std::iter::once("+".into())).collect() } else { mostrado.split('+').map(String::from).collect() };
            for (i, p) in partes.into_iter().enumerate() {
                if i > 0 {
                    d = d.child(div().text_size(px(11.)).text_color(t.fraco).child("+"));
                }
                d = d.child(caixa(p));
            }
        }
        d.into_any_element()
    }

    fn linha(&self, t: &Tema, n: usize, (acao, indice): Linha, cx: &mut Context<Self>) -> AnyElement {
        let atalhos = super::de(cx);
        let d = acao.def();
        let tecla = indice.and_then(|i| atalhos.teclas(acao).get(i).cloned());
        let mudou = atalhos.mudou(acao);
        let chave = format!("{}:{}", d.id, indice.map(|i| i.to_string()).unwrap_or_else(|| "-".into()));
        let seletor = format!("atalho:{chave}");
        let lapis_sel = format!("atalho-lapis:{chave}");
        let grupo = SharedString::from(format!("atalho-linha:{chave}"));
        let impar = n % 2 == 1;
        let fundo_impar = gpui::Hsla { a: t.hover.a * 0.35, ..t.hover };
        div()
            .id(SharedString::from(format!("atalho-linha:{chave}")))
            .debug_selector(move || seletor)
            .group(grupo.clone())
            .flex()
            .items_center()
            .min_h(px(30.))
            .px(px(8.))
            .gap(px(8.))
            .rounded(px(4.))
            .when(impar, |d| d.bg(fundo_impar))
            .hover(|d| d.bg(t.hover))
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, w, cx| {
                if e.click_count() >= 2 {
                    this.capturar(acao, indice, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.abrir_menu((acao, indice), f32::from(e.position.x), f32::from(e.position.y), cx);
                }),
            )
            // o lápis, à esquerda, com o mouse por cima da linha
            .child(
                div()
                    .id(SharedString::from(lapis_sel.clone()))
                    .debug_selector(move || lapis_sel)
                    .flex_none()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .invisible()
                    .group_hover(grupo, |d| d.visible())
                    .hover(|d| d.bg(t.el_hover))
                    .cursor_pointer()
                    .tooltip(crate::dica::dica(tr!("Alterar a tecla")))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        cx.stop_propagation();
                        this.capturar(acao, indice, w, cx);
                    }))
                    .child(svg().path("icons/pencil.svg").size(px(13.)).text_color(t.apagado)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().min_w_0().truncate().text_color(t.texto).child(d.nome()))
                    .when(mudou, |x| {
                        x.child(
                            div()
                                .flex_none()
                                .px(px(5.))
                                .rounded(px(3.))
                                .bg(gpui::Hsla { a: 0.22, ..t.destaque })
                                .text_size(px(11.))
                                .text_color(t.texto)
                                .debug_selector(move || format!("atalho-alterado:{}", d.id))
                                .child(tr!("Alterado")),
                        )
                    }),
            )
            .child(div().flex_none().w(px(220.)).child(match &tecla {
                Some(k) => Self::tecla_em_caixas(t, k),
                None => div().text_size(px(12.)).text_color(t.fraco).child(tr!("sem tecla")).into_any_element(),
            }))
            .child(div().flex_none().w(px(200.)).truncate().text_size(px(12.)).text_color(t.apagado).child(d.contexto.nome()))
            .into_any_element()
    }

    /// A captura, no meio da janela por cima de tudo.
    fn janela_da_captura(&self, t: &Tema, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.captura.as_ref()?;
        let atalhos = super::de(cx);
        let d = c.acao.def();
        let mostrado = match &c.tecla {
            Some(k) => k.mostrar(),
            None => {
                let m = c.mods;
                let mut v: Vec<&str> = Vec::new();
                if m.control {
                    v.push("Ctrl");
                }
                if m.alt {
                    v.push("Alt");
                }
                if m.shift {
                    v.push("Shift");
                }
                if v.is_empty() { String::new() } else { format!("{}+…", v.join("+")) }
            }
        };
        let motivo = c.tecla.as_ref().and_then(|k| reservada(k, c.acao));
        let conflitos = c.tecla.as_ref().map(|k| atalhos.conflitos(c.acao, k)).unwrap_or_default();
        let ja_era = c.tecla.as_ref().is_some_and(|k| atalhos.teclas(c.acao).iter().any(|x| x.colide(k)));
        let do_terminal = motivo.is_none() && !ja_era && c.tecla.as_ref().is_some_and(|k| tira_do_terminal(k, c.acao));
        let pode = c.tecla.is_some() && motivo.is_none() && conflitos.is_empty();
        let v = window.viewport_size();
        let (w, h) = (460., 250.);
        let x = ((f32::from(v.width) - w) / 2.).max(0.);
        let y = ((f32::from(v.height) - h) / 2.).max(0.);
        let botao = |id: &str, texto: &str, principal: bool| {
            div()
                .id(SharedString::from(id.to_string()))
                .debug_selector({
                    let id = id.to_string();
                    move || id
                })
                .px(px(12.))
                .py(px(4.))
                .rounded(px(4.))
                .border_1()
                .border_color(if principal { t.destaque } else { t.linha_forte })
                .bg(if principal { gpui::Hsla { a: 0.35, ..t.destaque } } else { t.el_fundo })
                .hover(|d| d.bg(t.el_hover))
                .cursor_pointer()
                .text_color(t.texto)
                .child(texto.to_string())
        };
        let nomes_conflito = conflitos.iter().map(|a| a.def().nome()).collect::<Vec<_>>().join(", ");
        let caixa = div()
            .id("atalho-captura")
            .debug_selector(|| "atalho-captura".into())
            .track_focus(&c.foco)
            .on_modifiers_changed(cx.listener(|this, e: &gpui::ModifiersChangedEvent, _, cx| {
                if let Some(c) = this.captura.as_mut() {
                    c.mods = e.modifiers;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.linha_forte)
            .bg(t.elevado)
            .shadow_lg()
            .text_size(px(13.))
            .text_color(t.texto)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(trf!("Tecla de “{acao}”", acao = d.nome())))
            .child(div().text_color(t.apagado).child(tr!("Pressione a combinação desejada e Enter (Esc cancela).")))
            .child(
                div()
                    .h(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.destaque)
                    .bg(t.el_fundo)
                    .font_family(SharedString::from(t.fontes.editor.clone()))
                    .text_size(px(16.))
                    .debug_selector(|| "atalho-captura-tecla".into())
                    .child(if mostrado.is_empty() { div().text_color(t.fraco).child("…") } else { div().child(mostrado) }),
            )
            .when_some(motivo, |d, m| d.child(div().text_color(t.erro).child(trf!("Não dá para usar: {motivo}", motivo = m))))
            .when(!conflitos.is_empty(), |d| {
                d.child(
                    div()
                        .debug_selector(|| "atalho-conflito".into())
                        .text_color(t.st_esperando)
                        .child(trf!("Já usada por {acoes} ({onde}).", acoes = nomes_conflito, onde = conflitos[0].def().contexto.nome())),
                )
            })
            .when(do_terminal, |d| {
                d.child(div().text_size(px(12.)).text_color(t.apagado).child(tr!("Com o foco num terminal, esta tecla passa a ser do app e não chega mais ao programa (o Claude Code, o shell).")))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(botao("atalho-captura-cancelar", tr!("Cancelar"), false).on_click(cx.listener(|this, _, _, cx| this.cancelar_captura(cx))))
                    .when(!conflitos.is_empty() && motivo.is_none(), |d| {
                        d.child(botao("atalho-captura-trocar", tr!("Trocar mesmo assim"), true).on_click(cx.listener(|this, _, w, cx| this.salvar_captura(true, w, cx))))
                    })
                    .when(conflitos.is_empty(), |d| {
                        d.child(
                            botao("atalho-captura-salvar", tr!("Salvar"), true)
                                .when(!pode, |b| b.opacity(0.5))
                                .on_click(cx.listener(|this, _, w, cx| this.salvar_captura(false, w, cx))),
                        )
                    }),
            );
        Some(
            deferred(
                anchored().position(point(px(0.), px(0.))).child(
                    div()
                        .id("atalho-captura-fundo")
                        .w(v.width)
                        .h(v.height)
                        .bg(gpui::hsla(0., 0., 0., 0.35))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.cancelar_captura(cx)))
                        .child(caixa),
                ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    fn menu_aberto(&self, t: &Tema, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.menu.as_ref()?;
        let v = window.viewport_size();
        let fraca = cx.entity().downgrade();
        let el = crate::menu::render(m, t, f32::from(v.width), f32::from(v.height), move |_, cx| {
            let f = fraca.clone();
            cx.defer(move |cx| {
                let _ = f.update(cx, |e: &mut EditorAtalhos, cx| {
                    e.menu = None;
                    cx.notify();
                });
            });
        });
        Some(deferred(anchored().position(point(px(0.), px(0.))).child(div().size_full().child(el))).with_priority(2).into_any_element())
    }
}

impl Render for EditorAtalhos {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.idioma != traducao::idioma() {
            self.idioma = traducao::idioma();
            self.busca.update(cx, |b, cx| b.set_placeholder(tr!("Buscar por ação, categoria ou tecla (ex.: ctrl+j)"), window, cx));
        }
        // a captura perdeu o foco (clicou fora da janela dela): volta a ele, para a próxima tecla ir para lá
        if let Some(c) = &self.captura
            && !c.foco.is_focused(window)
        {
            let f = c.foco.clone();
            window.defer(cx, move |window, cx| window.focus(&f, cx));
        }
        let t = Tema::global(cx).clone();
        let atalhos = super::de(cx).clone();
        let consulta = self.consulta(cx);
        let lista = linhas(&atalhos, &consulta);
        let alguma = atalhos.alguma_mudou();
        let total = lista.len();
        let linhas_el: Vec<AnyElement> = lista.into_iter().enumerate().map(|(n, l)| self.linha(&t, n, l, cx)).collect();
        let cabeca_col = |s: &str| div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(s.to_string());
        let voltar = if self.confirmar_todos {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().text_color(t.st_esperando).child(tr!("Voltar todos os atalhos ao padrão?")))
                .child(
                    div()
                        .id("atalhos-voltar-todos-sim")
                        .debug_selector(|| "atalhos-voltar-todos-sim".into())
                        .px(px(10.))
                        .py(px(3.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(t.destaque)
                        .hover(|d| d.bg(t.el_hover))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirmar_todos = false;
                            super::mudar(cx, |a| a.voltar_todos());
                            cx.notify();
                        }))
                        .child(tr!("Voltar todos")),
                )
                .child(
                    div()
                        .id("atalhos-voltar-todos-nao")
                        .px(px(10.))
                        .py(px(3.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .hover(|d| d.bg(t.el_hover))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirmar_todos = false;
                            cx.notify();
                        }))
                        .child(tr!("Cancelar")),
                )
                .into_any_element()
        } else {
            div()
                .id("atalhos-voltar-todos")
                .debug_selector(|| "atalhos-voltar-todos".into())
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(3.))
                .rounded(px(4.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.el_fundo)
                .when(alguma, |d| d.hover(|d| d.bg(t.el_hover)).cursor_pointer())
                .when(!alguma, |d| d.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if alguma {
                        this.confirmar_todos = true;
                        cx.notify();
                    }
                }))
                .child(svg().path("icons/rotate-ccw.svg").size(px(13.)).text_color(t.apagado))
                .child(tr!("Voltar todos ao padrão"))
                .into_any_element()
        };
        let captura = self.janela_da_captura(&t, window, cx);
        let menu = self.menu_aberto(&t, window, cx);
        div()
            .id("editor-atalhos")
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(8.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(t.linha_forte)
                            .bg(t.el_fundo)
                            .child(svg().path("icons/keyboard.svg").size(px(14.)).text_color(t.apagado))
                            .child(div().flex_1().child(Input::new(&self.busca).appearance(false).with_size(Size::Size(px(13. / 0.875))))),
                    )
                    .child(voltar),
            )
            .when_some(atalhos.aviso.clone(), |d, a| d.child(div().text_size(px(12.)).text_color(t.erro).child(a)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .pt(px(4.))
                    .pb(px(2.))
                    .border_b_1()
                    .border_color(t.linha)
                    .child(div().flex_none().w(px(20.)))
                    .child(div().flex_1().child(cabeca_col(tr!("Ação"))))
                    .child(div().flex_none().w(px(220.)).child(cabeca_col(tr!("Tecla"))))
                    .child(div().flex_none().w(px(200.)).child(cabeca_col(tr!("Onde vale")))),
            )
            .when(total == 0, |d| d.child(div().py(px(18.)).flex().justify_center().text_color(t.fraco).child(tr!("Nenhum atalho encontrado."))))
            .child(div().flex().flex_col().children(linhas_el))
            .child(div().pt(px(6.)).text_size(px(12.)).text_color(t.fraco).child(tr!("Clique duplo numa linha (ou o lápis) para trocar a tecla; o botão direito tem o resto. As teclas que o terminal manda ao programa (as do Claude Code) não entram aqui.")))
            .children(captura)
            .children(menu)
    }
}
