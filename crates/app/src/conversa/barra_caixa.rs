//! A barra embaixo da caixa da conversa nativa, no visual e na ordem da extensão do Claude Code para o VS Code: à
//! esquerda o "+" (anexar), o "/" (comandos), o anel do uso do contexto, o relógio do cache do prompt, os subagentes
//! rodando e o modelo com o esforço; à direita o Remote Control, o modo de permissão e o botão de enviar (que vira
//! parar com o Claude trabalhando). O microfone (o ditado com o Whisper local) fica no canto de cima à direita da
//! caixa; sem o Whisper, o clique abre o cartão do que falta e de como instalar. Com a caixa estreita (uma aba
//! dividida), os chips menos importantes viram só ícone e depois somem. A lógica pura está em `nativo_ui.rs` e
//! `ditado.rs`; aqui, o desenho e os cliques.

use super::*;
use crate::ditado::{self, EstadoMic, Falta, Gravacao, Whisper};
use crate::nativo_ui as nu;
use gpui::{canvas, percentage, Animation, Div, MouseButton, PathBuilder, Pixels, Point, Transformation};
use nucleo::tipos::ShellJob;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// Segurar o microfone (ou o Ctrl+D) mais que isto grava só enquanto segura; menos é um clique: começa, e o próximo
/// clique para.
const SEGURAR: Duration = Duration::from_millis(450);

/// Quem procura o Whisper: o computador (`ditado::procurar`) ou, nos testes, uma resposta fixa (sem olhar o computador
/// nem gravar de verdade).
type Procurador = fn() -> Result<Whisper, Vec<Falta>>;

/// O estado da barra e do ditado da caixa.
#[derive(Default)]
pub(crate) struct Barra {
    procurador: Option<Procurador>,
    /// A largura da barra no último quadro (numa aba dividida, os chips apertam).
    largura: Rc<Cell<f32>>,
    /// O Whisper procurado (no primeiro clique no microfone e no "Procurar de novo").
    achado: Option<Result<Whisper, Vec<Falta>>>,
    gravando: Option<Gravacao>,
    transcrevendo: bool,
    /// O aperto que começou a gravação (o mouse ou o Ctrl+D): soltando depois de `SEGURAR`, para.
    segurando: Option<Instant>,
    /// O cartão do que falta para o ditado está aberto; `procurou`: o "Procurar de novo" já rodou e ainda falta algo.
    cartao: bool,
    procurou: bool,
    /// O aviso do ditado embaixo da caixa ("Ditado em português: confira o texto.") e se é erro.
    pub(super) msg: Option<(String, bool)>,
    /// O comando que acabou de ser copiado no cartão (o botão mostra o ✓).
    copiado: Option<String>,
    /// A tarefa aberta no detalhe da lista das tarefas (o id).
    pub(super) tarefa: Option<String>,
    /// O fim da saída da tarefa aberta, lido do arquivo: o id, quando foi lido e o texto (None: não dá para ler).
    pub(super) saida: RefCell<Option<(String, Instant, Option<String>)>>,
    rolagem_saida: gpui::ScrollHandle,
    /// A vez da gravação: o relógio de uma gravação que acabou para sozinho.
    vez: u64,
}

impl Barra {
    pub(crate) fn estado_mic(&self) -> EstadoMic {
        ditado::estado_microfone(self.achado.as_ref(), self.gravando.as_ref().map(|g| g.inicio.elapsed()), self.transcrevendo)
    }

    fn procurar(&self) -> Result<Whisper, Vec<Falta>> {
        self.procurador.unwrap_or(ditado::procurar)()
    }

    /// Nos testes: o que a procura do Whisper acha (sem olhar o computador).
    #[cfg(test)]
    pub(crate) fn procurar_de_teste(&mut self, f: Procurador) {
        self.procurador = Some(f);
    }

    #[cfg(test)]
    pub(crate) fn msg_de_teste(&self) -> Option<(String, bool)> {
        self.msg.clone()
    }

    #[cfg(test)]
    pub(crate) fn cartao_aberto(&self) -> bool {
        self.cartao
    }
}

/// Um botão quadrado só com o ícone (o "+", o "/", o terminal).
fn botao_icone(id: &'static str, icone: &'static str, cor: Hsla, t: &Tema) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .hover(|d| d.bg(t.hover))
        .child(svg().path(SharedString::from(format!("icons/{icone}.svg"))).size(px(15.)).text_color(cor))
}

/// Um chip da barra (o modelo, os agentes, o Remote Control, o modo).
fn chip(id: &'static str, t: &Tema) -> gpui::Stateful<gpui::Div> {
    div().id(id).debug_selector(move || id.into()).flex_none().h(px(24.)).flex().items_center().gap(px(5.)).px(px(7.)).rounded(px(6.)).whitespace_nowrap().hover(|d| d.bg(t.hover))
}

fn icone(nome: &str, tamanho: f32, cor: Hsla) -> gpui::Svg {
    svg().path(SharedString::from(format!("icons/{nome}.svg"))).flex_none().size(px(tamanho)).text_color(cor)
}

/// Os pontos de um arco (em graus, 0 = em cima, no sentido do relógio), em linha quebrada.
fn arco(centro: Point<Pixels>, raio: f32, de: f32, ate: f32) -> Option<gpui::Path> {
    let mut p = PathBuilder::stroke(px(1.8));
    let passos = (((ate - de).abs() / 360.0) * 64.0).ceil().max(2.0) as usize;
    let (cx, cy) = (f32::from(centro.x), f32::from(centro.y));
    for i in 0..=passos {
        let a = (de + (ate - de) * i as f32 / passos as f32 - 90.0).to_radians();
        let ponto = Point { x: px(cx + raio * a.cos()), y: px(cy + raio * a.sin()) };
        if i == 0 {
            p.move_to(ponto);
        } else {
            p.line_to(ponto);
        }
    }
    p.build().ok()
}

/// O anel do uso do contexto: o trilho apagado e o arco do quanto foi usado, na cor do nível.
fn anel(p: u32, cor: Hsla, trilho: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let c = b.center();
            let r = f32::from(b.size.width.min(b.size.height)) / 2.0 - 1.5;
            if let Some(t) = arco(c, r, 0.0, 360.0) {
                window.paint_path(t, trilho);
            }
            if p > 0
                && let Some(a) = arco(c, r, 0.0, 360.0 * p.min(100) as f32 / 100.0)
            {
                window.paint_path(a, cor);
            }
        },
    )
    .size(px(15.))
}

impl Conversa {
    // ---------------------------------------------------------------- o ditado

    /// O aperto no microfone (o mouse ou o Ctrl+D): gravando, para e transcreve; faltando algo, abre o cartão.
    pub(super) fn apertar_microfone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.barra.transcrevendo {
            return;
        }
        if self.barra.gravando.is_some() {
            self.parar_ditado(window, cx);
            return;
        }
        // enquanto falta algo, cada clique procura de novo (pode ter acabado de instalar)
        if !matches!(self.barra.achado, Some(Ok(_))) {
            self.barra.achado = Some(self.barra.procurar());
        }
        if matches!(self.barra.achado, Some(Err(_))) {
            self.barra.cartao = true;
            self.barra.procurou = false;
        } else {
            self.comecar_ditado(window, cx);
        }
        cx.notify();
    }

    /// Soltou o microfone (ou o Ctrl+D): se segurou, para e transcreve; se foi um clique, continua gravando.
    pub(super) fn soltar_microfone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(t) = self.barra.segurando.take()
            && t.elapsed() >= SEGURAR
            && self.barra.gravando.is_some()
        {
            self.parar_ditado(window, cx);
        }
    }

    fn comecar_ditado(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match Gravacao::comecar() {
            Ok(g) => {
                self.barra.gravando = Some(g);
                self.barra.segurando = Some(Instant::now());
                self.barra.msg = None;
                self.barra.vez += 1;
                let vez = self.barra.vez;
                // o relógio do botão, o limite de 3 minutos e o gravador que para sozinho (o microfone sumiu)
                cx.spawn_in(window, async move |this, cx| loop {
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    let seguir = this
                        .update_in(cx, |c: &mut Conversa, window, cx| {
                            if c.barra.vez != vez {
                                return false;
                            }
                            let Some(g) = c.barra.gravando.as_mut() else { return false };
                            if let Some(motivo) = g.parou_sozinho() {
                                c.barra.gravando = None;
                                c.barra.segurando = None;
                                c.barra.msg = Some((trf!("O ditado não saiu: {e}", e = motivo), true));
                                cx.notify();
                                return false;
                            }
                            if g.inicio.elapsed() >= ditado::MAX_GRAVACAO {
                                c.parar_ditado(window, cx);
                                return false;
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if !seguir {
                        break;
                    }
                })
                .detach();
            }
            Err(e) => self.barra.msg = Some((trf!("O ditado não saiu: {e}", e), true)),
        }
    }

    /// Para a gravação e transcreve (numa thread de fundo); o texto entra na caixa, no cursor.
    pub(super) fn parar_ditado(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.barra.gravando.take() else { return };
        self.barra.segurando = None;
        let Some(Ok(w)) = self.barra.achado.clone() else {
            cx.background_executor().spawn(async move { drop(g) }).detach();
            return;
        };
        self.barra.transcrevendo = true;
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let (arquivo, pasta) = g.parar()?;
                    let r = ditado::transcrever(&w, &arquivo, &pasta);
                    let _ = std::fs::remove_dir_all(&pasta);
                    r
                })
                .await;
            let _ = this.update_in(cx, |c: &mut Conversa, window, cx| {
                c.barra.transcrevendo = false;
                c.barra.msg = Some(match r {
                    Ok((texto, _)) if texto.trim().is_empty() => (tr!("Não entendi nada na gravação.").into(), true),
                    Ok((texto, idioma)) => {
                        c.inserir_ditado(&texto, window, cx);
                        (ditado::aviso_pronto(&idioma).into(), false)
                    }
                    Err(e) => (trf!("O ditado não saiu: {e}", e), true),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Joga fora a gravação (o gravador para e a pasta some, numa thread de fundo).
    pub(super) fn cancelar_ditado(&mut self, cx: &mut Context<Self>) {
        if let Some(g) = self.barra.gravando.take() {
            cx.background_executor().spawn(async move { drop(g) }).detach();
        }
        self.barra.segurando = None;
        self.barra.msg = None;
        cx.notify();
    }

    /// O texto ditado no cursor da caixa, com os espaços que faltarem.
    fn inserir_ditado(&mut self, texto: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(caixa) = self.caixa.clone() else { return };
        caixa.update(cx, |c, cx| {
            let valor = c.value().to_string();
            let r = c.selected_range();
            let (ini, fim) = (r.start.min(valor.len()), r.end.min(valor.len()));
            let (ini, fim) = if valor.is_char_boundary(ini) && valor.is_char_boundary(fim) { (ini, fim) } else { (valor.len(), valor.len()) };
            let t = ditado::com_espacos(&valor[..ini], &valor[fim..], texto);
            if !t.is_empty() {
                c.insert(&t, window, cx);
            }
            c.focus(window, cx);
        });
    }

    /// O Ctrl+D com o foco na caixa: aperta (o repetido de segurar a tecla não conta) e solta o microfone.
    pub(super) fn tecla_do_microfone(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !crate::atalhos::bate(cx, crate::atalhos::Acao::Microfone, &e.keystroke) || self.estado.as_ref().is_some_and(|e| e.encerrado.is_some()) {
            return false;
        }
        if !e.is_held {
            self.apertar_microfone(window, cx);
        }
        true
    }

    // ---------------------------------------------------------------- o desenho

    /// O microfone no canto de cima à direita da caixa; gravando, vermelho, com o tempo e o cancelar.
    pub(super) fn microfone(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let estado = self.barra.estado_mic();
        let dica = ditado::dica_microfone(&estado, &crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::Microfone));
        let soltar = |d: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>| {
            d.on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.apertar_microfone(window, cx);
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.soltar_microfone(window, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, window, cx| this.soltar_microfone(window, cx)))
        };
        let el = match estado {
            EstadoMic::Gravando(d) => {
                let branco = gpui::white();
                let pilula = div()
                    .id("nat-microfone")
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .pl(px(7.))
                    .pr(px(3.))
                    .rounded(px(12.))
                    .bg(t.erro)
                    .text_size(px(12.))
                    .text_color(branco)
                    .debug_selector(|| "nat-gravando".into())
                    .tooltip(crate::dica::dica(dica))
                    .child(icone("mic", 13., branco))
                    .child(div().font_family(SharedString::from(t.fontes.editor.clone())).child(ditado::tempo(d)))
                    .child(
                        div()
                            .id("nat-cancelar-ditado")
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .hover(|d| d.bg(gpui::rgba(0xffffff33)))
                            .tooltip(crate::dica::dica(tr!("Cancelar a gravação")))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.cancelar_ditado(cx);
                                }),
                            )
                            .child(icone("x", 12., branco)),
                    );
                soltar(pilula, cx).into_any_element()
            }
            EstadoMic::Transcrevendo => div()
                .id("nat-microfone")
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .tooltip(crate::dica::dica(dica))
                .child(
                    icone("loader-circle", 14., t.apagado)
                        .with_animation("nat-transcrevendo", Animation::new(Duration::from_secs(1)).repeat(), |s, d| s.with_transformation(Transformation::rotate(percentage(d)))),
                )
                .into_any_element(),
            EstadoMic::Pronto | EstadoMic::Falta(_) => {
                let b = div()
                    .id("nat-microfone")
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .hover(|d| d.bg(t.hover))
                    .debug_selector(|| "nat-microfone".into())
                    .tooltip(crate::dica::dica(dica))
                    .child(icone("mic", 15., t.apagado));
                soltar(b, cx).into_any_element()
            }
        };
        div().absolute().top(px(5.)).right(px(6.)).child(el).into_any_element()
    }

    /// O cartão do que falta para o ditado, acima da caixa: o que instalar, como, onde pôr o modelo e o "Procurar de
    /// novo". O app não baixa nem instala nada.
    pub(super) fn cartao_ditado(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.barra.cartao {
            return None;
        }
        let faltas = match &self.barra.achado {
            Some(Err(f)) => f.clone(),
            _ => return None,
        };
        let instrucoes = ditado::instrucoes(&faltas, &ditado::pasta_do_app());
        let mono = SharedString::from(t.fontes.editor.clone());
        let comando = |cmd: String, i: usize, cx: &mut Context<Self>| {
            let copiado = self.barra.copiado.as_deref() == Some(cmd.as_str());
            let c2 = cmd.clone();
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(5.))
                .bg(gpui::rgba(0x0000004d))
                .border_1()
                .border_color(t.linha)
                .child(div().flex_1().min_w_0().font_family(mono.clone()).text_size(px(12.)).text_color(t.texto).child(cmd))
                .child(
                    div()
                        .id(SharedString::from(format!("ditado-copiar:{i}")))
                        .flex_none()
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .hover(|d| d.bg(t.hover))
                        .tooltip(crate::dica::dica(if copiado { tr!("Copiado") } else { tr!("Copiar") }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(c2.clone()));
                            this.barra.copiado = Some(c2.clone());
                            cx.notify();
                        }))
                        .child(icone(if copiado { "check" } else { "copy" }, 12., if copiado { t.sucesso } else { t.apagado })),
                )
        };
        let mut corpo = div().flex().flex_col().gap(px(10.));
        let mut n = 0;
        for ins in instrucoes {
            let mut bloco = div()
                .id(SharedString::from(format!("ditado-falta:{:?}", ins.falta)))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(ins.titulo))
                .child(div().text_color(t.apagado).child(ins.texto));
            for c in ins.comandos {
                bloco = bloco.child(comando(c, n, cx));
                n += 1;
            }
            corpo = corpo.child(bloco);
        }
        let botao = |id: &'static str, rotulo: &'static str, primario: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(if primario { t.selecionado } else { t.el_fundo })
                .hover(|d| d.bg(t.el_hover))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.texto)
                .child(rotulo)
        };
        Some(
            div()
                .mx(px(12.))
                .mt(px(6.))
                .p(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.elevado)
                .flex()
                .flex_col()
                .gap(px(10.))
                .text_size(px(12.5))
                .debug_selector(|| "ditado-cartao".into())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icone("mic-off", 15., t.st_esperando))
                        .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(tr!("Para ditar, falta instalar:")))
                        .child(
                            div()
                                .id("ditado-fechar")
                                .size(px(20.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .hover(|d| d.bg(t.hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.barra.cartao = false;
                                    cx.notify();
                                }))
                                .child(icone("x", 13., t.apagado)),
                        ),
                )
                .child(corpo)
                .child(div().text_size(px(11.5)).text_color(t.fraco).child(tr!(
                    "O Office não baixa nem instala nada: o ditado roda neste computador e a voz não sai dele. Depois de instalar, \"Procurar de novo\" (não precisa reabrir o app)."
                )))
                .when(self.barra.procurou, |d| d.child(div().text_color(t.st_esperando).child(tr!("Procurei de novo: ainda falta o que está acima."))))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(botao("ditado-procurar", tr!("Procurar de novo"), true).on_click(cx.listener(|this, _, _, cx| {
                            this.barra.achado = Some(this.barra.procurar());
                            if matches!(this.barra.achado, Some(Ok(_))) {
                                this.barra.cartao = false;
                                this.barra.msg = Some((trf!("Achei o Whisper: clique no microfone (ou {tecla}) para ditar.", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::Microfone)), false));
                            } else {
                                this.barra.procurou = true;
                            }
                            cx.notify();
                        })))
                        .child(botao("ditado-fechar-cartao", tr!("Fechar"), false).on_click(cx.listener(|this, _, _, cx| {
                            this.barra.cartao = false;
                            cx.notify();
                        }))),
                )
                .into_any_element(),
        )
    }

    /// O aviso do ditado embaixo da caixa.
    pub(super) fn aviso_do_ditado(&self, t: &Tema) -> Option<AnyElement> {
        let (m, erro) = self.barra.msg.clone()?;
        Some(div().px(px(16.)).pb(px(6.)).mt(px(-4.)).text_size(px(12.)).text_color(if erro { t.erro } else { t.apagado }).child(m).into_any_element())
    }

    /// A barra embaixo do texto da caixa, como a da extensão.
    pub(super) fn barra_da_caixa(&mut self, t: &Tema, est: &NativoEstado, cx: &mut Context<Self>) -> AnyElement {
        let fim = est.encerrado.is_some();
        let ocupado = est.ocupado;
        let aperto = nu::aperto_da_barra(self.barra.largura.get());
        let tem_texto = self.caixa.as_ref().is_some_and(|c| !c.read(cx).value().trim().is_empty()) || !self.anexos.is_empty();
        let medida = self.barra.largura.clone();
        let fraca = cx.entity().downgrade();
        // a largura deste quadro: mudou, desenha de novo com o aperto certo
        let medidor = canvas(
            move |b, _, cx| {
                let w = f32::from(b.size.width);
                if (w - medida.get()).abs() > 1.0 {
                    medida.set(w);
                    let _ = fraca.update(cx, |_, cx: &mut Context<Conversa>| cx.notify());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let mut esquerda = div().flex().flex_1().min_w_0().items_center().gap(px(2.)).overflow_hidden();
        // "+": anexar (imagens viram anexos; os outros arquivos, @caminho, como soltar na caixa)
        esquerda = esquerda.child(
            botao_icone("nat-anexar", "plus", t.apagado, t)
                .tooltip(crate::dica::dica(tr!("Anexar arquivo ou imagem")))
                .on_click(cx.listener(|this, _, window, cx| this.escolher_anexos(window, cx))),
        );
        if !fim {
            esquerda = esquerda.child(
                botao_icone("nat-barra", "square-slash", t.apagado, t)
                    .tooltip(crate::dica::dica(tr!("Comandos (/)")))
                    .on_click(cx.listener(|this, _, window, cx| this.abrir_comandos(window, cx))),
            );
        }
        // o anel do contexto: a dica dá o número; o clique pede confirmação e compacta (/compact)
        if let Some(p) = nu::porcentagem_contexto(est.contexto_usados, est.contexto_janela).filter(|_| aperto < 3) {
            let cor = match nu::nivel_contexto(p) {
                nu::NivelContexto::Folgado => t.destaque,
                nu::NivelContexto::Enchendo => t.st_esperando,
                nu::NivelContexto::Cheio => t.erro,
            };
            let confirmando = self.confirmar.is_some_and(|(q, ate)| q == "compactar" && Instant::now() < ate);
            let dica = if confirmando { tr!("Clique de novo para compactar a conversa agora (/compact)").to_string() } else { format!("{} · {}", nu::dica_contexto(p), tr!("Clique para compactar")) };
            esquerda = esquerda.child(
                div()
                    .id("nat-contexto")
                    .debug_selector(|| "nat-contexto".into())
                    .flex_none()
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .when(confirmando, |d| d.bg(t.selecionado))
                    .hover(|d| d.bg(t.hover))
                    .tooltip(crate::dica::dica(dica))
                    .on_click(cx.listener(|this, _, window, cx| this.compactar(window, cx)))
                    .child(anel(p, cor, t.linha_forte)),
            );
        }
        // o relógio do cache do prompt ("59m"); frio, só o ícone apagado; sem resposta ainda, nada
        let janela = nu::janela_cache(est.cache.as_ref(), crate::escritorio::agora_ms());
        if janela != nu::JanelaCache::Desconhecida && aperto < 2 && !fim {
            let rotulo = nu::rotulo_cache(&janela);
            let quente = rotulo.is_some();
            esquerda = esquerda.child(
                chip("nat-cache", t)
                    .px(px(5.))
                    .text_color(if quente { t.apagado } else { t.fraco })
                    .tooltip(crate::dica::dica(nu::dica_cache(&janela)))
                    .child(icone("clock", 13., if quente { t.apagado } else { t.fraco }))
                    .children(rotulo),
            );
        }
        // os subagentes rodando: "● 2 agentes" (o ponto amarelo com algum esperando você); o clique mostra a lista
        let rodando = self.agente.as_ref().map(|a| nu::agentes_rodando(&a.id, &self.agentes).len()).unwrap_or(0);
        if rodando > 0 {
            let esperando = self.agente.as_ref().is_some_and(|a| nu::agentes_rodando(&a.id, &self.agentes).iter().any(|s| s.status == AgentStatus::Waiting));
            let rotulo = if aperto >= 2 { rodando.to_string() } else { nu::rotulo_agentes(rodando) };
            esquerda = esquerda.child(
                chip("nat-agentes", t)
                    .border_1()
                    .border_color(t.linha)
                    .rounded_full()
                    .text_color(t.apagado)
                    .tooltip(crate::dica::dica(if esperando { tr!("Um subagente espera você · clique para ver a lista") } else { tr!("Subagentes trabalhando · clique para ver a lista") }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = if this.menu == Some("agentes") { None } else { Some("agentes") };
                        cx.notify();
                    }))
                    .child(ponto(if esperando { t.st_esperando } else { t.st_trabalhando }))
                    .child(rotulo),
            );
        }
        // as tarefas em segundo plano (Bash e Monitor, dele e dos subagentes): "● 2 tarefas", como o dos agentes; o
        // clique mostra a lista
        let tarefas = self.agente.as_ref().map(|a| nu::tarefas_rodando(&a.id, &self.agentes).len()).unwrap_or(0);
        if tarefas > 0 && !fim {
            let rotulo = if aperto >= 2 { tarefas.to_string() } else { nu::rotulo_tarefas(tarefas) };
            esquerda = esquerda.child(
                chip("nat-tarefas", t)
                    .border_1()
                    .border_color(t.linha)
                    .rounded_full()
                    .text_color(t.apagado)
                    .tooltip(crate::dica::dica(tr!("Tarefas em segundo plano · clique para ver a lista")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = if this.menu == Some("tarefas") { None } else { Some("tarefas") };
                        this.barra.tarefa = None;
                        cx.notify();
                    }))
                    .child(ponto(t.st_shell))
                    .child(rotulo),
            );
        }
        // o modelo usado de verdade e o esforço ("Opus 5.5 Alto"); o clique abre o seletor
        if (est.modelo.is_some() || est.modelo_servido.is_some() || !est.modelos.is_empty()) && aperto < 3 && !fim {
            let esforco = nu::esforco_do_chip(est).filter(|_| aperto < 2);
            esquerda = esquerda.child(
                chip("nat-modelo", t)
                    .min_w_0()
                    .flex_shrink(1.)
                    .text_color(t.apagado)
                    .tooltip(crate::dica::dica(tr!("Modelo e esforço (/model)")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = if this.menu == Some("modelo") { None } else { Some("modelo") };
                        cx.notify();
                    }))
                    .child(div().min_w_0().truncate().text_color(t.texto).child(nu::rotulo_modelo(est)))
                    .children(esforco.map(|e| div().flex_none().text_color(t.apagado).child(e))),
            );
        }

        let mut direita = div().flex().flex_none().items_center().gap(px(4.));
        // o Remote Control: desligado (clique liga), conectando, ligado (a pílula verde; o clique abre o menu com o link
        // e o desligar) ou com erro
        if !fim && (est.remoto_disponivel || est.remoto.is_some()) {
            let azul = t.foco;
            let verde = t.sucesso;
            let (rotulo, cor, icone_rc, ligado, dica) = match &est.remoto {
                None => (tr!("Remote Control"), t.apagado, "smartphone", false, tr!("Remote Control: continue esta conversa no app Claude do celular ou em claude.ai/code. Quem conecta é o Claude Code. Clique para ligar (/remote-control).")),
                Some(r) if r.conectando => (tr!("Remote Control…"), azul, "smartphone", false, tr!("O Claude Code está conectando com claude.ai/code")),
                Some(r) if r.url.is_some() => (tr!("Remote Control"), t.texto, "smartphone", true, tr!("Remote Control ligado: esta conversa continua no app Claude do celular e em claude.ai/code. Clique para copiar o link ou desligar.")),
                Some(_) => (tr!("Remote Control"), t.erro, "triangle-alert", false, tr!("O Remote Control não ligou: clique para tentar de novo")),
            };
            direita = direita.child(
                chip("nat-remoto", t)
                    .text_color(cor)
                    .when(ligado, |d| d.bg(Hsla { a: 0.15, ..verde }).border_1().border_color(Hsla { a: 0.5, ..verde }).rounded_full())
                    .tooltip(crate::dica::dica(dica))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if ligado {
                            this.menu = if this.menu == Some("remoto") { None } else { Some("remoto") };
                            cx.notify();
                        } else {
                            this.alternar_remoto(cx);
                        }
                    }))
                    .when(ligado, |d| d.child(ponto(verde)))
                    .when(!ligado, |d| d.child(icone(icone_rc, 13., cor)))
                    .when(aperto < 1, |d| d.child(rotulo)),
            );
        }
        // continua a mesma conversa no Claude Code de verdade (para o que só existe lá)
        if !fim {
            direita = direita.child(
                botao_icone("nat-terminal", "square-terminal", if ocupado { t.fraco } else { t.apagado }, t)
                    .tooltip(crate::dica::dica(if ocupado { tr!("Espere ele terminar o turno para trocar") } else { tr!("Abrir no terminal") }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !ocupado {
                            this.trocar_modo(sessoes::ModoSessao::Terminal, cx);
                        }
                    })),
            );
            // o modo de permissão: o ícone e o nome curto ("⚡ Auto"); o clique abre a lista (Shift+Tab troca)
            let modo = est.modo.clone();
            let cor_modo = match modo.as_str() {
                "acceptEdits" => t.st_trabalhando,
                "plan" => t.destaque,
                "auto" | "bypassPermissions" | "dontAsk" => t.st_esperando,
                _ => t.apagado,
            };
            direita = direita.child(
                chip("nat-modo", t)
                    .text_color(cor_modo)
                    .tooltip(crate::dica::dica(format!("{} · {}", nu::dica_modo(&modo), trf!("{tecla} troca", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::TrocarModo)))))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = if this.menu == Some("modo") { None } else { Some("modo") };
                        cx.notify();
                    }))
                    .child(icone(nu::icone_modo(&modo), 13., cor_modo))
                    .when(aperto < 1, |d| d.child(nu::rotulo_curto_modo(&modo))),
            );
        }
        // enviar (o quadrado na cor do Claude com a seta branca), pôr na fila ou parar
        let botao = nu::botao_enviar(tem_texto, ocupado, fim);
        let dica = match botao {
            nu::BotaoEnviar::Desligado | nu::BotaoEnviar::Enviar => super::enviar_tecla::dica_enviar(super::enviar_tecla::ctrl_envia(cx)).to_string(),
            nu::BotaoEnviar::NaFila => trf!(
                "Pôr na fila ({enviar}): vai quando ele terminar o turno · {tecla} interrompe",
                enviar = super::enviar_tecla::tecla(super::enviar_tecla::ctrl_envia(cx)),
                tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::Interromper)
            ),
            nu::BotaoEnviar::Parar => crate::atalhos::com_tecla(cx, tr!("Parar"), crate::atalhos::Acao::Interromper),
        };
        let (fundo, fundo_hover, frente) = nu::cores_do_enviar(botao);
        direita = direita.child(
            div()
                .id("nat-enviar")
                .flex_none()
                .size(px(24.))
                .ml(px(2.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .bg(fundo)
                .when(botao != nu::BotaoEnviar::Desligado, |d| d.hover(move |d| d.bg(fundo_hover)))
                .debug_selector(move || format!("nat-enviar:{botao:?}"))
                .tooltip(crate::dica::dica(dica))
                .on_click(cx.listener(move |this, _, window, cx| match botao {
                    nu::BotaoEnviar::Enviar | nu::BotaoEnviar::NaFila => this.enviar(window, cx),
                    nu::BotaoEnviar::Parar => this.acao(cx, |s, id| s.interromper(id)),
                    nu::BotaoEnviar::Desligado => {}
                }))
                .child(if botao == nu::BotaoEnviar::Parar {
                    div().size(px(9.)).rounded(px(2.)).bg(frente).into_any_element()
                } else {
                    icone("arrow-up", 15., frente).into_any_element()
                }),
        );

        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(6.))
            .pr(px(6.))
            .pb(px(6.))
            .font_family(SharedString::from(t.fontes.ui.clone()))
            .text_size(px(12.))
            .text_color(t.apagado)
            .debug_selector(move || format!("nat-barra-aperto:{aperto}"))
            .child(medidor)
            .child(esquerda)
            .child(direita)
            .into_any_element()
    }

    /// O clique no anel do contexto: o primeiro pede confirmação; o segundo (em 3 s) manda o /compact.
    fn compactar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ok = self.confirmar.is_some_and(|(q, ate)| q == "compactar" && Instant::now() < ate);
        if !ok {
            self.confirmar = Some(("compactar", Instant::now() + Duration::from_secs(3)));
            cx.notify();
            return;
        }
        self.confirmar = None;
        let Some((id, s)) = self.nativa() else { return };
        let fraca = cx.entity().downgrade();
        let _ = window;
        cx.spawn(async move |_, cx| {
            let r = cx.background_executor().spawn(async move { s.nativo_enviar(&id, "/compact", Vec::new()) }).await;
            if let Err(e) = r {
                let _ = fraca.update(cx, |this: &mut Conversa, cx| {
                    this.erro = Some(e.mensagem.clone());
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Abre uma tarefa da lista: o detalhe se atualiza a cada segundo (o tempo e o fim da saída) enquanto está aberto.
    pub(super) fn abrir_tarefa(&mut self, id: String, cx: &mut Context<Self>) {
        self.barra.tarefa = Some(id.clone());
        self.barra.saida.replace(None);
        self.barra.rolagem_saida = gpui::ScrollHandle::new();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1_000)).await;
            let seguir = this
                .update(cx, |c: &mut Conversa, cx| {
                    let aberta = c.menu == Some("tarefas") && c.barra.tarefa.as_deref() == Some(id.as_str());
                    if aberta {
                        cx.notify();
                    }
                    aberta
                })
                .unwrap_or(false);
            if !seguir {
                break;
            }
        })
        .detach();
        cx.notify();
    }

    /// O fim da saída da tarefa, relido do arquivo no máximo uma vez por segundo; se mudou, a rolagem vai para o fim.
    fn saida_da_tarefa(&self, j: &ShellJob) -> Option<String> {
        let mut guardada = self.barra.saida.borrow_mut();
        if let Some((id, quando, texto)) = guardada.as_ref()
            && *id == j.id
            && quando.elapsed() < Duration::from_millis(900)
        {
            return texto.clone();
        }
        let novo = j.output.as_deref().and_then(|c| nu::fim_da_saida(c, 60));
        let mudou = guardada.as_ref().is_none_or(|(id, _, texto)| *id != j.id || *texto != novo);
        *guardada = Some((j.id.clone(), Instant::now(), novo.clone()));
        if mudou {
            self.barra.rolagem_saida.scroll_to_bottom();
        }
        novo
    }

    /// O detalhe de uma tarefa em segundo plano: o nome e o comando inteiros (com copiar), há quanto tempo roda, de
    /// qual subagente é e o fim da saída. Parar a tarefa fica com o Claude Code (o app não encerra o que não abriu).
    fn detalhe_da_tarefa(&self, j: ShellJob, caixa: Div, agora: i64, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let monitor = j.kind == nucleo::tipos::ShellKind::Monitor;
        let rotulo = Some(j.label.trim().to_string()).filter(|s| !s.is_empty()).or_else(|| j.command.clone()).unwrap_or_else(|| if monitor { tr!("Monitor").into() } else { tr!("Comando").into() });
        let comando = j.command.clone().map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
        let mono = SharedString::from(t.fontes.editor.clone());
        // de qual subagente (a do próprio agente não diz nada)
        let principal = self.agente.as_ref().map(|a| a.id.clone());
        let dono = self
            .agentes
            .iter()
            .find(|a| a.shells.iter().any(|s| s.id == j.id))
            .filter(|a| Some(&a.id) != principal.as_ref())
            .map(|a| a.title.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| if a.role.is_empty() { a.name.clone() } else { a.role.clone() }));
        let mut estado = trf!("Rodando há {tempo}", tempo = nu::tempo_da_tarefa(agora - j.started_at));
        if let Some(d) = dono {
            estado = format!("{estado} · {}", trf!("de {agente}", agente = d));
        }
        let saida = self.saida_da_tarefa(&j);
        let titulo_secao = |s: &str| div().px(px(10.)).pt(px(8.)).pb(px(3.)).text_size(px(11.5)).text_color(t.apagado).child(s.to_string());
        let quadro = || div().mx(px(6.)).px(px(8.)).py(px(6.)).rounded(px(5.)).bg(gpui::rgba(0x0000004d)).border_1().border_color(t.linha);
        caixa
            .left(px(14.))
            .w(px(440.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .px(px(6.))
                    .pt(px(4.))
                    .child(
                        div()
                            .id("nat-tarefa-voltar")
                            .debug_selector(|| "nat-tarefa-voltar".into())
                            .flex_none()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .hover(|d| d.bg(t.hover))
                            .tooltip(crate::dica::dica(tr!("Voltar à lista")))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.barra.tarefa = None;
                                cx.notify();
                            }))
                            .child(icone("chevron-left", 14., t.apagado)),
                    )
                    .child(div().flex_none().pt(px(4.)).child(icone(if monitor { "activity" } else { "terminal" }, 13., t.st_shell)))
                    .child(div().flex_1().min_w_0().pt(px(2.)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(rotulo)),
            )
            .child(div().pl(px(53.)).pr(px(10.)).text_size(px(11.5)).text_color(t.apagado).child(estado))
            .children(comando.map(|c| {
                let copiado = self.barra.copiado.as_deref() == Some(c.as_str());
                let c2 = c.clone();
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(titulo_secao(tr!("Comando")).flex_1())
                            .child(
                                div()
                                    .id("nat-tarefa-copiar")
                                    .debug_selector(|| "nat-tarefa-copiar".into())
                                    .mr(px(6.))
                                    .mt(px(4.))
                                    .size(px(20.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.))
                                    .hover(|d| d.bg(t.hover))
                                    .tooltip(crate::dica::dica(if copiado { tr!("Copiado") } else { tr!("Copiar o comando") }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(c2.clone()));
                                        this.barra.copiado = Some(c2.clone());
                                        cx.notify();
                                    }))
                                    .child(icone(if copiado { "check" } else { "copy" }, 12., if copiado { t.sucesso } else { t.apagado })),
                            ),
                    )
                    .child(
                        quadro()
                            .id("nat-tarefa-comando")
                            .max_h(px(120.))
                            .overflow_y_scroll()
                            .font_family(mono.clone())
                            .text_size(px(11.5))
                            .text_color(t.texto)
                            .child(c),
                    )
            }))
            .child(titulo_secao(tr!("Saída")))
            .child(
                quadro()
                    .id("nat-tarefa-saida")
                    .mb(px(6.))
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .track_scroll(&self.barra.rolagem_saida)
                    .font_family(mono)
                    .text_size(px(11.))
                    .debug_selector(|| "nat-tarefa-saida".into())
                    .map(|d| match saida {
                        Some(s) if !s.is_empty() => d.text_color(t.texto).children(s.lines().map(|l| div().child(if l.is_empty() { " ".to_string() } else { l.to_string() })).collect::<Vec<_>>()),
                        Some(_) => d.text_color(t.apagado).child(tr!("Ainda sem saída")),
                        None => d.text_color(t.apagado).child(tr!("A saída desta tarefa não aparece aqui")),
                    }),
            )
            .into_any_element()
    }

    /// O menu de modo, de modelo (com o esforço) ou dos subagentes, por cima da barra (abre para cima).
    pub(super) fn menu_rodape(&self, qual: &'static str, est: &NativoEstado, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let item = |id: String, atual: bool| div().id(SharedString::from(id)).flex().flex_col().px(px(10.)).py(px(5.)).rounded(px(5.)).when(atual, |d| d.bg(t.selecionado)).hover(|d| d.bg(t.hover));
        let caixa = div()
            .occlude()
            .absolute()
            .bottom(px(44.))
            .w(px(320.))
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.linha_forte)
            .bg(t.elevado)
            .shadow_lg()
            .font_family(SharedString::from(t.fontes.ui.clone()))
            .text_size(px(12.5))
            .debug_selector(move || format!("nat-menu:{qual}"));
        match qual {
            "modo" => caixa
                .right(px(14.))
                .children(nu::modos_do_menu(&est.modo).into_iter().map(|m| {
                    let atual = m == est.modo;
                    let (rotulo, dica, ico) = (nu::rotulo_modo(&m), nu::dica_modo(&m), nu::icone_modo(&m));
                    let v = m.clone();
                    item(format!("menu:modo:{m}"), atual)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let v = v.clone();
                            this.acao(cx, move |s, id| s.mudar_modo(id, &v));
                            this.menu = None;
                            cx.notify();
                        }))
                        .child(div().flex().items_center().gap(px(6.)).child(icone(ico, 13., t.apagado)).child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(rotulo)))
                        .when(!dica.is_empty(), |d| d.child(div().pl(px(19.)).text_size(px(11.5)).text_color(t.apagado).child(dica)))
                }))
                .into_any_element(),
            // o Remote Control ligado: o link da sessão (o app não abre o navegador), copiar e desligar
            "remoto" => {
                let url = est.remoto.as_ref().and_then(|r| r.url.clone()).unwrap_or_default();
                let u2 = url.clone();
                caixa
                    .right(px(14.))
                    .child(div().px(px(10.)).pt(px(4.)).text_size(px(11.5)).text_color(t.apagado).child(tr!("Continue no app Claude do celular ou em")))
                    .child(div().px(px(10.)).pb(px(4.)).min_w_0().truncate().text_color(t.texto).child(url))
                    .child(
                        item("menu:remoto:copiar".into(), false)
                            .debug_selector(|| "nat-remoto-copiar".into())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(u2.clone()));
                                this.menu = None;
                                cx.notify();
                            }))
                            .child(div().flex().items_center().gap(px(6.)).child(icone("copy", 13., t.apagado)).child(div().text_color(t.texto).child(tr!("Copiar o link")))),
                    )
                    .child(
                        item("menu:remoto:desligar".into(), false)
                            .debug_selector(|| "nat-remoto-desligar".into())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.menu = None;
                                this.alternar_remoto(cx);
                                cx.notify();
                            }))
                            .child(div().flex().items_center().gap(px(6.)).child(icone("power", 13., t.apagado)).child(div().text_color(t.texto).child(tr!("Desligar o Remote Control")))),
                    )
                    .into_any_element()
            }
            "tarefas" => {
                let lista = self.agente.as_ref().map(|a| nu::tarefas_rodando(&a.id, &self.agentes)).unwrap_or_default();
                let agora = crate::escritorio::agora_ms();
                // a tarefa aberta (o nome e o comando inteiros e o fim da saída); se ela acabou, volta à lista
                if let Some(j) = self.barra.tarefa.as_ref().and_then(|id| lista.iter().find(|j| &j.id == id)) {
                    return self.detalhe_da_tarefa(j.clone(), caixa, agora, t, cx);
                }
                caixa
                    .left(px(14.))
                    .child(div().px(px(10.)).py(px(4.)).text_size(px(11.5)).text_color(t.apagado).child(tr!("Tarefas em segundo plano")))
                    .children(lista.into_iter().map(|j| {
                        let monitor = j.kind == nucleo::tipos::ShellKind::Monitor;
                        let rotulo = Some(j.label.trim().to_string()).filter(|s| !s.is_empty()).or_else(|| j.command.clone()).unwrap_or_else(|| if monitor { tr!("Monitor").into() } else { tr!("Comando").into() });
                        // o comando inteiro embaixo, se o rótulo é a descrição dele
                        let comando = j.command.clone().map(|c| c.trim().to_string()).filter(|c| !c.is_empty() && *c != rotulo);
                        let tempo = nu::tempo_da_tarefa(agora - j.started_at);
                        let id = j.id.clone();
                        item(format!("menu:tarefa:{}", j.id), false)
                            .debug_selector(move || format!("nat-tarefa:{}", j.id))
                            .tooltip(crate::dica::dica(tr!("Clique para ver a tarefa inteira")))
                            .on_click(cx.listener(move |this, _, _, cx| this.abrir_tarefa(id.clone(), cx)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(icone(if monitor { "activity" } else { "terminal" }, 13., t.st_shell))
                                    .child(div().flex_1().min_w_0().truncate().text_color(t.texto).child(rotulo))
                                    .child(div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(tempo)),
                            )
                            .children(comando.map(|c| div().pl(px(19.)).min_w_0().truncate().font_family("Lilex").text_size(px(11.)).text_color(t.apagado).child(c)))
                    }))
                    .into_any_element()
            }
            "agentes" => {
                let lista: Vec<AgentInfo> = self.agente.as_ref().map(|a| nu::agentes_rodando(&a.id, &self.agentes).into_iter().cloned().collect()).unwrap_or_default();
                caixa
                    .left(px(14.))
                    .child(div().px(px(10.)).py(px(4.)).text_size(px(11.5)).text_color(t.apagado).child(tr!("Subagentes rodando")))
                    .children(lista.into_iter().map(|a| {
                        let esperando = a.status == AgentStatus::Waiting;
                        let nome = a.title.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| if a.role.is_empty() { a.name.clone() } else { a.role.clone() });
                        let o_que = a.activity.as_ref().map(|x| x.text.clone()).filter(|s| !s.trim().is_empty());
                        let id = a.id.clone();
                        item(format!("menu:agente:{}", a.id), false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.menu = None;
                                this.abrir_agente(id.clone(), cx);
                                cx.notify();
                            }))
                            .child(div().flex().items_center().gap(px(6.)).child(ponto(if esperando { t.st_esperando } else { t.st_trabalhando })).child(div().min_w_0().truncate().text_color(t.texto).child(nome)))
                            .children(o_que.map(|o| div().pl(px(13.)).min_w_0().truncate().text_size(px(11.5)).text_color(t.apagado).child(o)))
                            .when(esperando, |d| d.child(div().pl(px(13.)).text_size(px(11.5)).text_color(t.st_esperando).child(tr!("Esperando você"))))
                    }))
                    .into_any_element()
            }
            _ => {
                let escolhido = nu::modelo_escolhido(est).map(|m| m.value.clone());
                let niveis = nu::niveis_esforco(est);
                caixa
                    .left(px(14.))
                    .children(est.modelos.iter().map(|m| {
                        let v = m.value.clone();
                        let atual = escolhido.as_deref() == Some(m.value.as_str());
                        item(format!("menu:modelo:{}", m.value), atual)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let v = v.clone();
                                this.acao(cx, move |s, id| s.mudar_modelo(id, &v));
                                this.menu = None;
                                cx.notify();
                            }))
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(m.display_name.clone()))
                            .children(m.description.clone().filter(|d| !d.is_empty()).map(|d| div().text_size(px(11.5)).text_color(t.apagado).child(d)))
                    }))
                    // o esforço do modelo em uso (só nesta sessão: nada vai para as configurações do Claude Code)
                    .when(!niveis.is_empty(), |d| {
                        d.child(div().mx(px(6.)).my(px(4.)).h(px(1.)).bg(t.linha))
                            .child(
                                div()
                                    .id("menu:esforco")
                                    .px(px(10.))
                                    .pt(px(2.))
                                    .text_size(px(11.5))
                                    .text_color(t.apagado)
                                    .tooltip(crate::dica::dica(tr!("O quanto ele pensa antes de responder: mais esforço, respostas melhores e mais demoradas. Vale só para esta sessão.")))
                                    .child(tr!("Esforço")),
                            )
                            .child(div().flex().flex_wrap().gap(px(4.)).px(px(8.)).py(px(6.)).children(niveis.iter().map(|n| {
                                let atual = est.esforco.as_deref() == Some(n.as_str());
                                let v = n.clone();
                                let seletor = format!("nat-esforco:{n}");
                                div()
                                    .id(SharedString::from(format!("menu:esforco:{n}")))
                                    .debug_selector(move || seletor)
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(if atual { t.destaque } else { t.linha })
                                    .when(atual, |d| d.bg(t.selecionado))
                                    .text_color(if atual { t.texto } else { t.apagado })
                                    .hover(|d| d.bg(t.hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let v = v.clone();
                                        this.acao(cx, move |s, id| s.mudar_esforco(id, &v));
                                        this.menu = None;
                                        cx.notify();
                                    }))
                                    .child(nu::rotulo_esforco(n))
                            })))
                    })
                    .into_any_element()
            }
        }
    }
}
