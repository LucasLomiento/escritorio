//! A aba Tarefas da IDE: a lista do projeto, com as seções, os checkpoints, os prazos e a repetição. Tudo o que se faz
//! aqui vai direto para o Markdown (relido antes de cada mudança); o que o Claude muda lá aparece em até 1 s.

use super::{Campos, Lista, Repeticao, Tarefa, Tipo, Urgencia};
use crate::menu::{ItemMenu, Menu};
use crate::tema::Tema;
use chrono::{Datelike, Duration, NaiveDate};
use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, point, px, svg, AnyElement, AppContext, ClickEvent, Context, Entity, EventEmitter, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable, Size};
use std::path::PathBuf;
use std::time::{Duration as Dur, SystemTime};

pub enum EventoTarefas {
    /// Abrir o Markdown no editor.
    AbrirArquivo(PathBuf),
}

/// Uma tarefa pelo que dá para achá-la de novo no arquivo (a linha e o texto dela).
#[derive(Clone)]
struct Alvo {
    linha: usize,
    texto: String,
}

/// O que um item do menu de uma tarefa faz.
type AcaoDoMenu = dyn Fn(&mut VistaTarefas, Alvo, &mut Window, &mut Context<VistaTarefas>);

enum Campo {
    /// Editando o texto de uma tarefa.
    Texto(Alvo),
    /// Um checkpoint novo embaixo de uma tarefa.
    Checkpoint(Alvo),
    /// Uma data digitada para o prazo.
    Prazo(Alvo),
}

pub struct VistaTarefas {
    pub sala: PathBuf,
    pub nome: String,
    pub arquivo: PathBuf,
    pub lista: Lista,
    lido: Option<SystemTime>,
    nova: Option<Entity<InputState>>,
    /// O idioma da dica da caixa nova (trocou, a dica é refeita).
    idioma_da_caixa: traducao::Idioma,
    /// O campo aberto numa tarefa e o estado dele.
    campo: Option<(Campo, Entity<InputState>)>,
    /// A lista das feitas, separadas por dia, no lugar das abertas.
    vendo_feitas: bool,
    menu: Option<Menu>,
    erro: Option<String>,
    foco: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EventoTarefas> for VistaTarefas {}

fn ico(nome: &str) -> gpui::Svg {
    svg().path(SharedString::from(format!("icons/{nome}.svg")))
}

fn mtime(p: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

pub fn cor_da_urgencia(t: &Tema, u: Urgencia) -> Hsla {
    match u {
        Urgencia::Atrasada => t.erro,
        Urgencia::Hoje => t.aviso,
        Urgencia::Semana => t.texto,
        Urgencia::Depois => t.apagado,
    }
}

/// A cor de um tipo de feita: o verde e o vermelho do tema para o que entrou e o que saiu, e o azul, o âmbar e o roxo na
/// mesma força deles; o trabalho em volta (testar, conferir, aprovar) fica apagado.
pub fn cor_do_tipo(t: &Tema, tipo: Tipo) -> Hsla {
    let base = t.vc_criado;
    let tom = |h: f32| Hsla { h, s: base.s.max(0.35), l: base.l, a: 1. };
    match tipo {
        Tipo::Adicionado => t.vc_criado,
        Tipo::Alterado => tom(0.58),
        Tipo::Corrigido => tom(0.11),
        Tipo::Removido => t.vc_apagado,
        Tipo::Publicado => tom(0.75),
        Tipo::Testado | Tipo::Conferido | Tipo::Aprovado => t.apagado,
    }
}

/// O quadradinho de marcar.
pub fn caixa(id: SharedString, feita: bool, pequena: bool, t: &Tema) -> gpui::Stateful<gpui::Div> {
    caixa_colorida(id, feita, pequena, t.destaque, t)
}

/// O quadradinho de marcar, na cor `cor` quando marcado.
pub fn caixa_colorida(id: SharedString, feita: bool, pequena: bool, cor: Hsla, t: &Tema) -> gpui::Stateful<gpui::Div> {
    let lado = if pequena { 14. } else { 16. };
    div()
        .id(id)
        .flex_none()
        .size(px(lado))
        .mt(px(2.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(if feita { cor } else { t.fraco })
        .when(feita, |d| d.bg(cor))
        .hover(|d| d.border_color(cor))
        .cursor_pointer()
        .when(feita, |d| d.child(ico("check").size(px(lado - 5.)).text_color(t.elevado)))
}

impl VistaTarefas {
    pub fn nova(sala: PathBuf, nome: String, cx: &mut Context<Self>) -> Self {
        let arquivo = super::arquivo_da_sala(&sala);
        let mut v = VistaTarefas { sala, nome, arquivo, lista: Lista::default(), lido: None, nova: None, idioma_da_caixa: traducao::idioma(), campo: None, vendo_feitas: false, menu: None, erro: None, foco: cx.focus_handle(), _subs: Vec::new() };
        v.reler(cx);
        // o Claude (ou outro editor) mexe no arquivo: relê quando ele muda
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Dur::from_millis(1000)).await;
            let Ok(()) = this.update(cx, |v: &mut VistaTarefas, cx| {
                if mtime(&v.arquivo) != v.lido {
                    v.reler(cx);
                }
            }) else {
                break;
            };
        })
        .detach();
        v
    }

    /// Relê o arquivo; uma tarefa repetida que o Claude marcou ganha a próxima aqui.
    fn reler(&mut self, cx: &mut Context<Self>) {
        self.lido = mtime(&self.arquivo);
        let mut l = super::ler(&self.arquivo);
        if l.rolar_repeticoes(super::hoje()) && super::gravar(&self.arquivo, &l).is_ok() {
            self.lido = mtime(&self.arquivo);
            l = super::ler(&self.arquivo);
        }
        self.lista = l;
        cx.notify();
    }

    pub fn abertas(&self) -> usize {
        self.lista.tarefas.iter().filter(|t| !t.feita && t.pai.is_none()).count()
    }

    /// Atrasadas ou para hoje (o número em destaque na aba).
    pub fn urgentes(&self) -> usize {
        let hoje = super::hoje();
        self.lista.tarefas.iter().filter(|t| !t.feita && t.campos.prazo.is_some_and(|p| p <= hoje)).count()
    }

    fn alvo(&self, i: usize) -> Alvo {
        let t = &self.lista.tarefas[i];
        Alvo { linha: t.linha, texto: self.lista.linhas[t.linha].clone() }
    }

    /// Relê, acha a tarefa de novo, muda e grava.
    fn mudar(&mut self, alvo: Option<Alvo>, f: impl FnOnce(&mut Lista, Option<usize>) -> bool, cx: &mut Context<Self>) {
        let mut sumiu = false;
        let r = super::mudar(&self.arquivo, &self.sala, &self.nome, |l| {
            let i = alvo.as_ref().and_then(|a| l.achar(a.linha, &a.texto));
            if alvo.is_some() && i.is_none() {
                sumiu = true;
                return false;
            }
            f(l, i)
        });
        match r {
            Ok(l) => {
                self.lista = l;
                self.lido = mtime(&self.arquivo);
                self.erro = sumiu.then(|| tr!("Essa tarefa mudou no arquivo (talvez pelo Claude). A lista foi relida.").into());
            }
            Err(e) => self.erro = Some(trf!("Não consegui gravar {arquivo}: {e}", arquivo = self.arquivo.display(), e)),
        }
        cx.notify();
    }

    fn alternar(&mut self, i: usize, cx: &mut Context<Self>) {
        let a = self.alvo(i);
        self.mudar(
            Some(a),
            |l, i| {
                l.alternar(i.unwrap_or_default(), super::hoje());
                true
            },
            cx,
        );
    }

    fn adicionar_da_caixa(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(caixa) = self.nova.clone() else { return };
        let texto = caixa.read(cx).value().to_string();
        let p = super::ler_pedido(&texto, &self.lista.secoes, super::hoje());
        if p.texto.trim().is_empty() {
            return;
        }
        let campos = Campos { texto: p.texto.clone(), prazo: p.prazo, repete: p.repete, criada: Some(super::hoje()), ..Default::default() };
        let secao = p.secao.clone();
        self.mudar(
            None,
            move |l, _| {
                l.adicionar(secao.as_deref(), campos);
                true
            },
            cx,
        );
        // a seção fica na caixa: dá para anotar várias seguidas na mesma
        let resto = p.secao.map(|s| format!("#{} ", s.replace(' ', "_"))).unwrap_or_default();
        caixa.update(cx, |c, cx| c.set_value(resto, window, cx));
    }

    /// Põe `#Seção ` na caixa e leva o foco para ela.
    fn anotar_na_secao(&mut self, secao: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(caixa) = self.nova.clone() else { return };
        let v = secao.map(|s| format!("#{} ", s.replace(' ', "_"))).unwrap_or_default();
        caixa.update(cx, |c, cx| {
            c.set_value(v, window, cx);
            c.focus(window, cx);
        });
    }

    fn abrir_campo(&mut self, campo: Campo, valor: String, dica: &str, window: &mut Window, cx: &mut Context<Self>) {
        let estado = cx.new(|cx| InputState::new(window, cx).placeholder(dica.to_string()).default_value(valor));
        // o foco depois do clique (no mouse-down, o próprio clique o tiraria do campo)
        let e2 = estado.clone();
        window.defer(cx, move |window, cx| e2.update(cx, |c, cx| c.focus(window, cx)));
        // Enter confirma, Esc cancela (ver linha_tarefa)
        let sub = cx.subscribe_in(&estado, window, |this: &mut VistaTarefas, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.confirmar_campo(window, cx);
            }
        });
        self.campo = Some((campo, estado));
        self._subs.push(sub);
        cx.notify();
    }

    fn confirmar_campo(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((campo, estado)) = self.campo.take() else { return };
        let valor = estado.read(cx).value().trim().to_string();
        match campo {
            Campo::Texto(a) => {
                if !valor.is_empty() && valor != a.texto {
                    self.mudar(
                        Some(a),
                        move |l, i| {
                            let i = i.unwrap_or_default();
                            if l.tarefas[i].texto() == valor {
                                return false;
                            }
                            l.editar(i, &valor);
                            true
                        },
                        cx,
                    );
                }
            }
            Campo::Checkpoint(a) => {
                if !valor.is_empty() {
                    let campos = Campos { texto: valor, ..Default::default() };
                    self.mudar(
                        Some(a),
                        move |l, i| {
                            l.adicionar_checkpoint(i.unwrap_or_default(), campos);
                            true
                        },
                        cx,
                    );
                }
            }
            Campo::Prazo(a) => match super::ler_data(&valor, super::hoje()) {
                Some(d) => self.definir_prazo(a, Some(d), cx),
                None if valor.is_empty() => {}
                None => self.erro = Some(trf!("Não entendi a data “{valor}”. Use hoje, amanhã, sexta, +3, 05/12 ou 2026-12-05.", valor)),
            },
        }
        cx.notify();
    }

    fn definir_prazo(&mut self, a: Alvo, d: Option<NaiveDate>, cx: &mut Context<Self>) {
        self.mudar(
            Some(a),
            move |l, i| {
                l.definir_prazo(i.unwrap_or_default(), d);
                true
            },
            cx,
        );
    }

    fn definir_repeticao(&mut self, a: Alvo, r: Option<Repeticao>, cx: &mut Context<Self>) {
        self.mudar(
            Some(a),
            move |l, i| {
                l.definir_repeticao(i.unwrap_or_default(), r);
                true
            },
            cx,
        );
    }

    fn apagar(&mut self, a: Alvo, cx: &mut Context<Self>) {
        self.mudar(
            Some(a),
            |l, i| {
                l.apagar(i.unwrap_or_default());
                true
            },
            cx,
        );
    }

    // ------------------------------------------------------------------ menus

    fn menu_prazo(&mut self, i: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        let hoje = super::hoje();
        let a = self.alvo(i);
        let tem = self.lista.tarefas[i].campos.prazo.is_some();
        let fraca = cx.entity().downgrade();
        let opcao = |rotulo: String, d: Option<NaiveDate>, atalho: Option<String>| {
            let (f, a) = (fraca.clone(), a.clone());
            let it = ItemMenu::novo(rotulo, move |_, cx| {
                let a = a.clone();
                let _ = f.update(cx, |v: &mut VistaTarefas, cx| v.definir_prazo(a, d, cx));
            });
            match atalho {
                Some(s) => it.atalho(s),
                None => it,
            }
        };
        let fmt = |d: NaiveDate| traducao::dia_mes(d.day(), d.month());
        let sexta = super::ler_data("sexta", hoje).unwrap_or(hoje);
        let segunda = super::ler_data("seg", hoje + Duration::days(1)).unwrap_or(hoje);
        let mut itens = vec![
            opcao(tr!("Hoje").into(), Some(hoje), Some(fmt(hoje))),
            opcao(tr!("Amanhã").into(), Some(hoje + Duration::days(1)), Some(fmt(hoje + Duration::days(1)))),
        ];
        if sexta > hoje + Duration::days(1) {
            itens.push(opcao(tr!("Sexta").into(), Some(sexta), Some(fmt(sexta))));
        }
        itens.push(opcao(tr!("Segunda que vem").into(), Some(segunda), Some(fmt(segunda))));
        itens.push(opcao(tr!("Daqui a uma semana").into(), Some(hoje + Duration::days(7)), Some(fmt(hoje + Duration::days(7)))));
        let (f, a2) = (fraca.clone(), a.clone());
        itens.push(ItemMenu::Sep);
        itens.push(ItemMenu::novo(tr!("Outra data…"), move |w, cx| {
            let a = a2.clone();
            let _ = f.update(cx, |v: &mut VistaTarefas, cx| v.abrir_campo(Campo::Prazo(a), String::new(), tr!("sexta, 05/12, +3…"), w, cx));
        }));
        if tem {
            itens.push(opcao(tr!("Sem prazo").into(), None, None));
        }
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    fn menu_tarefa(&mut self, i: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        let a = self.alvo(i);
        let t = self.lista.tarefas[i].clone();
        let fraca = cx.entity().downgrade();
        let acao = |rotulo: &str, f: Box<AcaoDoMenu>| {
            let (fr, a) = (fraca.clone(), a.clone());
            let f: std::rc::Rc<AcaoDoMenu> = f.into();
            ItemMenu::novo(rotulo.to_string(), move |w, cx| {
                let (a, f) = (a.clone(), f.clone());
                let _ = fr.update(cx, |v: &mut VistaTarefas, cx| f(v, a, w, cx));
            })
        };
        let texto = t.texto().to_string();
        let mut itens = vec![
            acao(tr!("Editar o texto"), Box::new(move |v, a, w, cx| v.abrir_campo(Campo::Texto(a), texto.clone(), tr!("Texto da tarefa"), w, cx))),
            acao(tr!("Adicionar checkpoint"), Box::new(|v, a, w, cx| v.abrir_campo(Campo::Checkpoint(a), String::new(), tr!("Checkpoint (Enter adiciona)"), w, cx))),
        ];
        if t.pai.is_none() {
            itens.push(ItemMenu::Sep);
            for r in Repeticao::TODAS {
                let marca = if t.campos.repete == Some(r) { "✓ " } else { "" };
                itens.push(acao(&trf!("{marca}Repetir {repeticao}", marca, repeticao = r.rotulo()), Box::new(move |v, a, _, cx| v.definir_repeticao(a, Some(r), cx))));
            }
            if t.campos.repete.is_some() {
                itens.push(acao(tr!("Não repetir"), Box::new(|v, a, _, cx| v.definir_repeticao(a, None, cx))));
            }
        }
        itens.push(ItemMenu::Sep);
        itens.push(acao(tr!("Apagar"), Box::new(|v, a, _, cx| v.apagar(a, cx))));
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    // ------------------------------------------------------------------ desenho

    fn garantir_caixa(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = &self.nova {
            // o idioma pode ter mudado desde que a caixa nasceu
            if self.idioma_da_caixa != traducao::idioma() {
                self.idioma_da_caixa = traducao::idioma();
                c.update(cx, |c, cx| c.set_placeholder(tr!("Nova tarefa…  (#seção  @sexta  !semana)"), window, cx));
            }
            return;
        }
        let c = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Nova tarefa…  (#seção  @sexta  !semana)")));
        let sub = cx.subscribe_in(&c, window, |this: &mut VistaTarefas, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.adicionar_da_caixa(window, cx);
            }
        });
        self.nova = Some(c);
        self._subs.push(sub);
    }

    fn resumo(&self) -> String {
        let hoje = super::hoje();
        let mut abertas = 0;
        let (mut atrasadas, mut para_hoje, mut semana) = (0, 0, 0);
        for t in self.lista.tarefas.iter().filter(|t| !t.feita && t.pai.is_none()) {
            abertas += 1;
            if let Some(p) = t.campos.prazo {
                match super::rotulo_prazo(p, hoje).1 {
                    Urgencia::Atrasada => atrasadas += 1,
                    Urgencia::Hoje => para_hoje += 1,
                    Urgencia::Semana => semana += 1,
                    Urgencia::Depois => {}
                }
            }
        }
        if abertas == 0 {
            return if self.lista.tarefas.is_empty() { String::new() } else { tr!("nada aberto").into() };
        }
        let mut partes = vec![trn!(abertas, "{n} aberta", "{n} abertas")];
        if atrasadas > 0 {
            partes.push(trn!(atrasadas, "{n} atrasada", "{n} atrasadas"));
        }
        if para_hoje > 0 {
            partes.push(trf!("{n} para hoje", n = para_hoje));
        }
        if semana > 0 {
            partes.push(trf!("{n} esta semana", n = semana));
        }
        partes.join(" · ")
    }

    fn linha_tarefa(&self, i: usize, t: &Tema, ui: f32, cx: &mut Context<Self>) -> AnyElement {
        let tarefa: &Tarefa = &self.lista.tarefas[i];
        let hoje = super::hoje();
        let sub = tarefa.pai.is_some();
        let filhos: Vec<usize> = self.lista.filhos(i).collect();
        let feitos = filhos.iter().filter(|k| self.lista.tarefas[**k].feita).count();
        let editando = match &self.campo {
            Some((Campo::Texto(a), e)) if a.linha == tarefa.linha => Some(e.clone()),
            _ => None,
        };
        let campo_abaixo = match &self.campo {
            Some((Campo::Checkpoint(a) | Campo::Prazo(a), e)) if a.linha == tarefa.linha => Some((matches!(self.campo, Some((Campo::Prazo(_), _))), e.clone())),
            _ => None,
        };
        let id = |s: &str| SharedString::from(format!("tarefa-{s}:{}", tarefa.linha));
        let mut meta: Vec<AnyElement> = Vec::new();
        if let Some(p) = tarefa.campos.prazo.filter(|_| !tarefa.feita) {
            let (rotulo, u) = super::rotulo_prazo(p, hoje);
            let cor = cor_da_urgencia(t, u);
            meta.push(
                div()
                    .id(id("prazo"))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(5.))
                    .rounded(px(4.))
                    .text_color(cor)
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.menu_prazo(i, f32::from(e.position().x), f32::from(e.position().y), cx)))
                    .child(ico("calendar").size(px(12.)).text_color(cor))
                    .child(rotulo)
                    .into_any_element(),
            );
        }
        if let Some(r) = tarefa.campos.repete {
            meta.push(div().flex().items_center().gap(px(4.)).text_color(t.apagado).child(ico("repeat").size(px(12.)).text_color(t.apagado)).child(r.rotulo()).into_any_element());
        }
        if !filhos.is_empty() {
            meta.push(div().text_color(if feitos == filhos.len() { t.sucesso } else { t.apagado }).child(format!("{feitos}/{}", filhos.len())).into_any_element());
        }
        let do_claude = (tarefa.feita && tarefa.campos.feita_pelo_claude) || (!tarefa.feita && tarefa.campos.criada_pelo_claude);
        if do_claude {
            let dica = if tarefa.feita { tr!("Marcada pelo Claude") } else { tr!("Anotada pelo Claude") };
            meta.push(div().id(id("claude")).tooltip(crate::dica::dica(dica)).child(ico("bot").size(px(13.)).text_color(t.apagado)).into_any_element());
        }
        let quando = if tarefa.feita {
            tarefa.campos.concluida.map(|d| trf!("feita {quando}", quando = super::rotulo_dia_passado(d, hoje)))
        } else {
            tarefa.campos.criada.map(|d| trf!("anotada {quando}", quando = super::rotulo_dia_passado(d, hoje)))
        };
        let botao = |nome: &'static str, icone: &'static str, dica: Option<&'static str>| {
            div()
                .id(id(nome))
                .flex_none()
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .invisible()
                .group_hover(SharedString::from("tarefa"), |d| d.visible())
                .hover(|d| d.bg(t.hover))
                .when_some(dica, |d, x| d.tooltip(crate::dica::dica(x)))
                .child(ico(icone).size(px(13.)).text_color(t.apagado))
        };
        let texto_el: AnyElement = match editando {
            Some(e) => div()
                .flex_1()
                .min_w_0()
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" {
                        this.campo = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(Input::new(&e).appearance(false).bordered(false).with_size(Size::Size(px(ui))))
                .into_any_element(),
            None => div()
                .id(id("texto"))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_baseline()
                .gap_x(px(10.))
                .gap_y(px(2.))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    if e.click_count >= 2 {
                        let a = this.alvo(i);
                        let v = this.lista.tarefas[i].texto().to_string();
                        this.abrir_campo(Campo::Texto(a), v, tr!("Texto da tarefa"), w, cx);
                    }
                }))
                .child(div().max_w_full().text_color(if tarefa.feita { t.apagado } else { t.texto }).when(tarefa.feita, |d| d.line_through()).child(tarefa.texto().to_string()))
                .child(div().flex().items_center().gap(px(8.)).text_size(px(ui * 0.8)).children(meta))
                .into_any_element(),
        };
        let mut col = div().flex().flex_col();
        col = col.child(
            div()
                .id(id("linha"))
                .group("tarefa")
                .flex()
                .items_start()
                .gap(px(10.))
                .pl(px(if sub { 26. } else { 0. }))
                .py(px(if sub { 3. } else { 5. }))
                .pr(px(4.))
                .rounded(px(6.))
                .hover(|d| d.bg(t.hover))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.menu_tarefa(i, f32::from(e.position.x), f32::from(e.position.y), cx)))
                .child(caixa(id("caixa"), tarefa.feita, sub, t).ml(px(6.)).on_click(cx.listener(move |this, _, _, cx| this.alternar(i, cx))))
                .child(texto_el)
                .children(quando.map(|q| div().flex_none().mt(px(1.)).text_size(px(ui * 0.75)).text_color(t.fraco).child(q)))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .w(px(68.))
                        .justify_end()
                        .gap(px(1.))
                        .when(!tarefa.feita, |d| {
                            d.child(botao("b-prazo", "calendar", None).on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.menu_prazo(i, f32::from(e.position().x), f32::from(e.position().y), cx))))
                                .when(!sub, |d| {
                                    d.child(botao("b-check", "plus", Some(tr!("Adicionar checkpoint"))).on_click(cx.listener(move |this, _, w, cx| {
                                        let a = this.alvo(i);
                                        this.abrir_campo(Campo::Checkpoint(a), String::new(), tr!("Checkpoint (Enter adiciona)"), w, cx);
                                    })))
                                })
                        })
                        .child(botao("b-mais", "ellipsis", None).on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.menu_tarefa(i, f32::from(e.position().x), f32::from(e.position().y), cx)))),
                ),
        );
        // checkpoints e notas na ordem do arquivo
        let mut embaixo: Vec<(usize, Result<usize, String>)> = filhos.iter().map(|k| (self.lista.tarefas[*k].linha, Ok(*k))).collect();
        embaixo.extend(tarefa.notas.iter().map(|(l, n)| (*l, Err(n.clone()))));
        embaixo.sort_by_key(|(l, _)| *l);
        for (_, e) in embaixo {
            match e {
                Ok(k) => {
                    if !self.lista.tarefas[k].feita || self.lista.tarefas[i].feita {
                        col = col.child(self.linha_tarefa(k, t, ui, cx));
                    }
                }
                Err(n) => col = col.child(div().pl(px(if sub { 58. } else { 32. })).py(px(1.)).text_size(px(ui * 0.85)).text_color(t.apagado).child(n)),
            }
        }
        if let Some((prazo, e)) = campo_abaixo {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(32.))
                    .py(px(3.))
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                        if ev.keystroke.key == "escape" {
                            this.campo = None;
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(if prazo { ico("calendar").size(px(13.)).text_color(t.apagado).into_any_element() } else { caixa(id("nova-caixa"), false, true, t).into_any_element() })
                    .child(div().flex_1().child(Input::new(&e).appearance(false).bordered(false).with_size(Size::Size(px(ui * 0.95))))),
            );
        }
        col.into_any_element()
    }
}

impl VistaTarefas {
    /// As feitas do projeto, por dia (o mais novo em cima), e dentro do dia por seção.
    fn feitas_por_dia(&self, t: &Tema, ui: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hoje = super::hoje();
        let mut out = Vec::new();
        let caixa_de = |i: usize, cor: Hsla| {
            caixa_colorida(SharedString::from(format!("feita-caixa:{}", self.lista.tarefas[i].linha)), true, false, cor, t).on_click(cx.listener(move |this, _, _, cx| this.alternar(i, cx))).into_any_element()
        };
        for (dia, itens) in super::feitas_por_dia(self.lista.tarefas.iter().enumerate()) {
            let claude = itens.iter().filter(|i| self.lista.tarefas[**i].campos.feita_pelo_claude).count();
            out.push(cabecalho_dia(dia, hoje, itens.len(), claude, None, t, ui));
            out.extend(feitas_do_dia(&self.lista, &itens, "p", &caixa_de, t, ui));
        }
        out
    }
}

/// A troca de duas (ou mais) listas no alto: o rótulo, o número e se está escolhida.
pub fn troca<const N: usize>(opcoes: [(&'static str, usize, bool); N], t: &Tema, ao_escolher: impl Fn(&usize, &mut Window, &mut gpui::App) + 'static) -> AnyElement {
    let ao_escolher = std::rc::Rc::new(ao_escolher);
    div()
        .flex()
        .flex_none()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(7.))
        .bg(t.el_fundo)
        .children(opcoes.into_iter().enumerate().map(|(i, (rotulo, n, on))| {
            let f = ao_escolher.clone();
            div()
                .id(SharedString::from(format!("troca:{rotulo}")))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(2.))
                .rounded(px(5.))
                .text_color(if on { t.texto } else { t.apagado })
                .when(on, |d| d.bg(t.selecionado))
                .when(!on, |d| d.hover(|d| d.text_color(t.texto)))
                .on_click(move |_, w, cx| f(&i, w, cx))
                .child(rotulo)
                .when(n > 0, |d| d.child(div().text_color(t.fraco).child(n.to_string())))
        }))
        .into_any_element()
}

/// O título de um dia nas feitas: "ONTEM  28 feitas · 23 pelo Claude", com um texto a mais no fim (os projetos).
pub fn cabecalho_dia(dia: Option<NaiveDate>, hoje: NaiveDate, n: usize, claude: usize, extra: Option<String>, t: &Tema, ui: f32) -> AnyElement {
    let rotulo = dia.map(|d| super::rotulo_dia(d, hoje)).unwrap_or_else(|| tr!("Sem data").into());
    let mut conta = trn!(n, "{n} feita", "{n} feitas");
    if claude > 0 {
        conta += &trf!(" · {n} pelo Claude", n = claude);
    }
    div()
        .flex()
        .items_baseline()
        .gap(px(10.))
        .mt(px(18.))
        .mb(px(4.))
        .px(px(6.))
        .child(div().text_size(px(ui * 0.8)).font_weight(FontWeight::SEMIBOLD).text_color(if dia == Some(hoje) { t.texto } else { t.apagado }).child(rotulo.to_uppercase()))
        .child(div().text_size(px(ui * 0.75)).text_color(t.fraco).child(conta))
        .children(extra.map(|e| div().ml_auto().text_size(px(ui * 0.75)).text_color(t.fraco).child(e)))
        .into_any_element()
}

/// Uma feita: a caixa marcada (o clique desmarca), o texto e o robô quando foi o Claude; recuada quando `recuo` (um
/// checkpoint embaixo da tarefa dele); `direita`, o que vem no fim da linha.
#[allow(clippy::too_many_arguments)]
pub fn linha_feita(id: SharedString, lista: &Lista, i: usize, texto: String, recuo: bool, caixa: impl IntoElement, direita: Option<AnyElement>, t: &Tema) -> AnyElement {
    let tarefa = &lista.tarefas[i];
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(px(10.))
        .pl(px(if recuo { 32. } else { 6. }))
        .pr(px(6.))
        .py(px(3.))
        .rounded(px(6.))
        .hover(|d| d.bg(t.hover))
        .child(caixa)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().max_w_full().text_color(t.texto).child(texto))
                .when(tarefa.campos.feita_pelo_claude, |d| d.child(ico("bot").size(px(13.)).flex_none().text_color(t.apagado))),
        )
        .children(direita)
        .into_any_element()
}

/// O título de um grupo de feitas do mesmo tipo: a bolinha e o nome na cor do tipo, e quantas.
pub fn titulo_tipo(rotulo: &str, n: usize, cor: Hsla, t: &Tema, ui: f32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .mt(px(12.))
        .mb(px(2.))
        .px(px(6.))
        // a bolinha no meio da coluna das caixas, o nome na coluna dos textos
        .child(div().flex_none().w(px(16.)).flex().justify_center().child(div().size(px(8.)).rounded_full().bg(cor)))
        .child(div().text_size(px(ui * 0.85)).font_weight(FontWeight::SEMIBOLD).text_color(cor).child(rotulo.to_string()))
        .child(div().text_size(px(ui * 0.75)).text_color(t.fraco).child(n.to_string()))
        .into_any_element()
}

/// O nome de uma seção dentro de um dia das feitas.
pub fn titulo_secao(nome: &str, t: &Tema, ui: f32) -> AnyElement {
    div().mt(px(8.)).mb(px(2.)).px(px(6.)).text_size(px(ui * 0.72)).font_weight(FontWeight::SEMIBOLD).text_color(t.fraco).child(nome.to_uppercase()).into_any_element()
}

/// A tarefa (ainda aberta) que agrupa checkpoints feitos no dia.
pub fn linha_pai(texto: &str, t: &Tema) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(6.))
        .py(px(3.))
        .child(div().flex_none().size(px(16.)).flex().items_center().justify_center().child(div().size(px(6.)).rounded_full().bg(t.fraco)))
        .child(div().max_w_full().text_color(t.apagado).child(texto.to_string()))
        .into_any_element()
}

/// As feitas de um projeto num dia, separadas pelo tipo ("Adicionado: …", "Corrigido: …"), cada grupo com a cor dele e
/// o texto sem o tipo; as que não começam por um tipo vêm depois, por seção, com cada checkpoint embaixo da tarefa dele.
/// `caixa` faz a caixa marcada de uma tarefa na cor dada (com o clique que desmarca); `id` diferencia os projetos na visão
/// de todos.
pub fn feitas_do_dia(lista: &Lista, itens: &[usize], id: &str, caixa: &dyn Fn(usize, Hsla) -> AnyElement, t: &Tema, ui: f32) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let (tipos, sem_tipo) = super::por_tipo(lista, itens);
    for (tipo, linhas) in &tipos {
        let cor = cor_do_tipo(t, *tipo);
        out.push(titulo_tipo(tipo.rotulo(), linhas.len(), cor, t, ui));
        for (i, texto) in linhas {
            out.push(linha_feita(SharedString::from(format!("feita:{id}:{i}")), lista, *i, texto.clone(), false, caixa(*i, cor), None, t));
        }
    }
    if sem_tipo.is_empty() {
        return out;
    }
    // ao lado dos tipos, as outras num grupo só, sem o nome das seções
    let com_tipos = !tipos.is_empty();
    if com_tipos {
        out.push(titulo_tipo("Outras", sem_tipo.len(), t.fraco, t, ui));
    }
    let linha = |i: usize| linha_feita(SharedString::from(format!("feita:{id}:{i}")), lista, i, lista.tarefas[i].texto().to_string(), lista.tarefas[i].pai.is_some(), caixa(i, t.destaque), None, t);
    for (secao, blocos) in super::por_secao(lista, &sem_tipo) {
        if let (Some(s), false) = (secao, com_tipos) {
            out.push(titulo_secao(&s, t, ui));
        }
        for b in blocos {
            if b.no_dia {
                out.push(linha(b.tarefa));
            } else {
                out.push(linha_pai(lista.tarefas[b.tarefa].texto(), t));
            }
            out.extend(b.filhos.into_iter().map(linha));
        }
    }
    out
}

impl Render for VistaTarefas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.garantir_caixa(window, cx);
        let t = Tema::global(cx).clone();
        let ui = t.fontes.ui_tamanho;
        let resumo = self.resumo();
        let feitas = self.lista.tarefas.iter().filter(|t| t.feita).count();
        let abertas = self.abertas();
        let vendo_feitas = self.vendo_feitas;
        // as seções na ordem do arquivo; as tarefas soltas (sem seção) primeiro
        let mut grupos: Vec<(Option<String>, Vec<usize>)> = vec![(None, Vec::new())];
        for s in &self.lista.secoes {
            if !grupos.iter().any(|(g, _)| g.as_deref() == Some(s.as_str())) {
                grupos.push((Some(s.clone()), Vec::new()));
            }
        }
        for (i, tarefa) in self.lista.tarefas.iter().enumerate().filter(|(_, x)| x.pai.is_none()) {
            if tarefa.feita {
                continue;
            }
            if let Some(g) = grupos.iter_mut().find(|(g, _)| *g == tarefa.secao) {
                g.1.push(i);
            }
        }
        let mut corpo: Vec<AnyElement> = Vec::new();
        if vendo_feitas {
            grupos.clear();
            corpo = self.feitas_por_dia(&t, ui, cx);
        }
        for (secao, itens) in grupos {
            let total_abertas = self.lista.tarefas.iter().filter(|x| x.pai.is_none() && !x.feita && x.secao == secao).count();
            if secao.is_none() && itens.is_empty() {
                continue;
            }
            if let Some(nome) = secao.clone() {
                let n2 = nome.clone();
                corpo.push(
                    div()
                        .id(SharedString::from(format!("secao:{nome}")))
                        .group("secao")
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .mt(px(18.))
                        .mb(px(4.))
                        .pl(px(6.))
                        .child(div().text_size(px(ui * 0.8)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(nome.to_uppercase()))
                        .when(total_abertas > 0, |d| d.child(div().text_size(px(ui * 0.75)).text_color(t.fraco).child(total_abertas.to_string())))
                        .child(
                            div()
                                .id(SharedString::from(format!("secao-mais:{nome}")))
                                .size(px(20.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .invisible()
                                .group_hover(SharedString::from("secao"), |d| d.visible())
                                .hover(|d| d.bg(t.hover))
                                .tooltip(crate::dica::dica(tr!("Anotar nesta seção")))
                                .on_click(cx.listener(move |this, _, w, cx| this.anotar_na_secao(Some(n2.clone()), w, cx)))
                                .child(ico("plus").size(px(12.)).text_color(t.apagado)),
                        )
                        .into_any_element(),
                );
                if itens.is_empty() {
                    corpo.push(div().pl(px(32.)).py(px(4.)).text_size(px(ui * 0.85)).text_color(t.fraco).child(tr!("Tudo feito aqui.")).into_any_element());
                }
            }
            for i in itens {
                corpo.push(self.linha_tarefa(i, &t, ui, cx));
            }
        }
        let vazio = self.lista.tarefas.is_empty();
        let sem_feitas = vendo_feitas && feitas == 0 && !vazio;
        let v = window.viewport_size();
        let menu = self.menu.as_ref().map(|m| {
            let fraca = cx.entity().downgrade();
            let el = crate::menu::render(m, &t, f32::from(v.width), f32::from(v.height), move |_, cx| {
                let f = fraca.clone();
                cx.defer(move |cx| {
                    let _ = f.update(cx, |v: &mut VistaTarefas, cx| {
                        v.menu = None;
                        cx.notify();
                    });
                });
            });
            deferred(anchored().position(point(px(0.), px(0.))).child(div().size_full().child(el))).with_priority(2)
        });
        let arquivo = self.arquivo.clone();
        let caixa_nova = self.nova.clone();
        div()
            .id("tarefas")
            .track_focus(&self.foco)
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(ui * 0.875))
            .text_color(t.texto)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_baseline()
                    .gap(px(12.))
                    .px(px(28.))
                    .pt(px(20.))
                    .child(div().text_size(px(ui * 1.1)).font_weight(FontWeight::BOLD).child(tr!("Tarefas")))
                    .child(div().text_color(t.apagado).child(resumo))
                    .child(div().flex_1())
                    .child(troca(
                        [(tr!("Abertas"), abertas, !vendo_feitas), (tr!("Feitas"), feitas, vendo_feitas)],
                        &t,
                        cx.listener(|this, i: &usize, _, cx| {
                            this.vendo_feitas = *i == 1;
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .id("tarefas-arquivo")
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .text_color(t.apagado)
                            .hover(|d| d.bg(t.hover).text_color(t.texto))
                            .tooltip(crate::dica::dica(tr!("O Markdown destas tarefas (o Claude lê e marca nele)")))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // ainda sem tarefas: cria o arquivo com o cabeçalho, para abrir
                                if !arquivo.exists() {
                                    let _ = super::mudar(&this.arquivo, &this.sala, &this.nome, |_| true);
                                }
                                cx.emit(EventoTarefas::AbrirArquivo(arquivo.clone()))
                            }))
                            .child(ico("file-text").size(px(13.)).text_color(t.apagado))
                            .child(tr!("Abrir o .md")),
                    ),
            )
            .when(!vendo_feitas, |d| d.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .mx(px(22.))
                    .mt(px(12.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .hover(|d| d.bg(t.hover))
                    .child(ico("plus").size(px(16.)).text_color(t.apagado).ml(px(6.)))
                    .children(caixa_nova.map(|c| div().flex_1().child(Input::new(&c).appearance(false).bordered(false).with_size(Size::Size(px(ui)))))),
            ))
            .children(self.erro.clone().map(|e| {
                div()
                    .id("tarefas-erro")
                    .mx(px(28.))
                    .mt(px(6.))
                    .text_size(px(ui * 0.8))
                    .text_color(t.erro)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.erro = None;
                        cx.notify();
                    }))
                    .child(e)
            }))
            .child(
                div()
                    .id("tarefas-lista")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(22.))
                    .pt(px(8.))
                    .pb(px(40.))
                    .when(sem_feitas, |d| d.child(div().mt(px(40.)).flex().justify_center().text_color(t.apagado).child(tr!("Nada marcado como feito ainda."))))
                    .when(vazio, |d| {
                        d.child(
                            div()
                                .mt(px(40.))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(8.))
                                .text_color(t.apagado)
                                .child(div().text_size(px(ui)).text_color(t.texto).child(tr!("Nenhuma tarefa neste projeto ainda")))
                                .child(tr!("Escreva acima e aperte Enter. #seção agrupa por área, @sexta (ou @05/12) põe prazo e !semana repete."))
                                .child(tr!("O Claude das sessões abertas aqui também lê esta lista, anota quando você pedir e marca o que terminar.")),
                        )
                    })
                    .children(corpo),
            )
            .children(menu)
    }
}
