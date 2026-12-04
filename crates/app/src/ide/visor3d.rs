//! A vista 3D da IDE (STL, 3MF, OBJ): a leitura e o desenho ficam no crate `modelo3d` (rasterizador na CPU, a GPUI
//! não desenha 3D); aqui só o vai-e-vem com a interface. Lê e desenha fora da thread da interface, um desenho por vez
//! (pedidos que chegam no meio viram um só, com a câmera mais nova) e só quando a câmera ou o tamanho mudam.
//!
//! Arrastar gira em volta do centro do modelo; a roda aproxima; botão direito, do meio ou Shift+arrastar move;
//! duplo clique (ou "Enquadrar") volta à vista inicial. Projeto do Bambu/Orca com várias placas: um seletor
//! ("Todas", "Placa 1", …) mostra uma placa por vez, de volta à cama, com as medidas dela.

use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, px, Bounds, Context, Corners, DispatchPhase, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Render, RenderImage, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Window,
};
use modelo3d::{Caixa, Camera, Malha, Opcoes, Progresso, VistaPadrao};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

enum Estado {
    Carregando(Progresso),
    Erro(String),
    /// A malha mostrada (a inteira ou só a placa escolhida) e a caixa dela.
    Pronto(Arc<Malha>, Caixa),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modo {
    Girar,
    Mover,
}

pub struct Visor3d {
    caminho: PathBuf,
    estado: Estado,
    camera: Option<Camera>,
    /// O modelo inteiro quando tem placas (`Malha::placas`); a placa mostrada (None: todas).
    inteira: Option<Arc<Malha>>,
    placa: Option<usize>,
    arestas: bool,
    /// O último desenho (cada imagem é uma textura no atlas da janela: a trocada sai de lá na hora).
    imagem: Option<Arc<RenderImage>>,
    /// A área em pixels lógicos e a escala da tela (o desenho é em pixels da tela).
    area: Option<Bounds<Pixels>>,
    escala: f32,
    arrasto: Option<(Modo, Point<Pixels>)>,
    desenhando: bool,
    /// A câmera ou o tamanho mudaram durante o desenho em andamento: desenha de novo quando ele acabar.
    de_novo: bool,
    /// O último desenho foi em resolução menor (arrasto, roda): falta o caprichado.
    reduzido: bool,
    ultima_roda: Option<Instant>,
    /// Quanto o último desenho em resolução cheia levou (decide se vale reduzir enquanto arrasta).
    ms_cheio: f32,
    /// Tamanho e data do arquivo, para notar quando ele muda no disco.
    assinatura: Option<(u64, SystemTime)>,
}

fn assinatura(p: &PathBuf) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// 12.345 (separador de milhar do português).
fn milhar(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Medida em mm com vírgula e sem zeros à toa.
fn medida(x: f32) -> String {
    let casas = if x >= 100. { 1 } else { 2 };
    let s = format!("{x:.casas$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    s.replace('.', ",")
}

impl Visor3d {
    pub fn novo(caminho: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut v = Visor3d {
            caminho,
            estado: Estado::Erro(String::new()),
            camera: None,
            inteira: None,
            placa: None,
            arestas: false,
            imagem: None,
            area: None,
            escala: 1.,
            arrasto: None,
            desenhando: false,
            de_novo: false,
            reduzido: false,
            ultima_roda: None,
            ms_cheio: 0.,
            assinatura: None,
        };
        v.carregar(cx);
        // a aba fechou: a textura sai do atlas
        cx.on_release(|v: &mut Visor3d, cx| {
            if let Some(i) = v.imagem.take() {
                cx.drop_image(i, None);
            }
        })
        .detach();
        v
    }

    fn carregar(&mut self, cx: &mut Context<Self>) {
        if let Estado::Carregando(p) = &self.estado {
            p.cancelar();
        }
        let p = Progresso::default();
        self.estado = Estado::Carregando(p.clone());
        self.assinatura = assinatura(&self.caminho);
        let caminho = self.caminho.clone();
        let (p1, p2) = (p.clone(), p.clone());
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { modelo3d::carregar(&caminho, &p2).and_then(|m| m.caixa().map(|c| (m, c)).ok_or_else(|| "o modelo está vazio".to_string())) }).await;
            let _ = this.update(cx, |v: &mut Visor3d, cx| {
                // outra leitura começou depois desta (o arquivo mudou de novo)
                if !matches!(&v.estado, Estado::Carregando(q) if q.ptr_eq(&p1)) {
                    return;
                }
                match r {
                    Ok((m, caixa)) => {
                        let mut m = Arc::new(m);
                        let mut caixa = caixa;
                        if m.placas.len() >= 2 {
                            v.inteira = Some(m.clone());
                            // recarregar mantém a placa escolhida (se ela ainda existe e tem algo)
                            match v.placa.and_then(|i| m.so_placa(i)).and_then(|p| p.caixa().map(|c| (p, c))) {
                                Some((p, c)) => (m, caixa) = (Arc::new(p), c),
                                None => v.placa = None,
                            }
                        } else {
                            (v.inteira, v.placa) = (None, None);
                        }
                        // recarregar (o arquivo mudou) mantém a câmera se o modelo é do mesmo tamanho
                        let manter = matches!(v.camera, Some(c) if (c.raio - caixa.raio()).abs() < caixa.raio() * 0.05);
                        if !manter {
                            v.camera = Some(Camera::enquadrar_malha(&m, &caixa, VistaPadrao::Iso));
                        }
                        v.estado = Estado::Pronto(m, caixa);
                        v.pedir_desenho(cx);
                    }
                    Err(e) => v.estado = Estado::Erro(e),
                }
                cx.notify();
            });
        })
        .detach();
        // o andamento na tela enquanto lê
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let seguir = this.update(cx, |v: &mut Visor3d, cx| {
                cx.notify();
                matches!(&v.estado, Estado::Carregando(q) if q.ptr_eq(&p))
            });
            if !matches!(seguir, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    /// Chamado de tempos em tempos pela IDE: se o arquivo mudou no disco, lê de novo.
    pub fn conferir_disco(&mut self, cx: &mut Context<Self>) {
        if matches!(self.estado, Estado::Carregando(_)) {
            return;
        }
        let a = assinatura(&self.caminho);
        if a.is_some() && a != self.assinatura {
            self.carregar(cx);
        }
    }

    /// Texto curto para a barra de status.
    pub fn resumo(&self) -> Option<String> {
        match &self.estado {
            Estado::Pronto(m, _) => Some(format!("{} triângulos", milhar(m.triangulos.len()))),
            _ => None,
        }
    }

    fn pedir_desenho(&mut self, cx: &mut Context<Self>) {
        if self.desenhando {
            self.de_novo = true;
            return;
        }
        let (Estado::Pronto(m, _), Some(cam), Some(area)) = (&self.estado, self.camera, self.area) else { return };
        let (lw, lh) = (f32::from(area.size.width), f32::from(area.size.height));
        if lw < 2. || lh < 2. {
            return;
        }
        // durante o arrasto e logo depois da roda, em resolução menor se o desenho cheio não é rápido
        let interagindo = self.arrasto.is_some() || self.ultima_roda.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
        let fator = if interagindo && self.ms_cheio > 28. { 0.5 } else { 1. };
        let (w, h) = (((lw * self.escala * fator).round() as u32).max(1), ((lh * self.escala * fator).round() as u32).max(1));
        let m = m.clone();
        let op = Opcoes { arestas: self.arestas, ..Opcoes::default() };
        self.desenhando = true;
        cx.spawn(async move |this, cx| {
            let (img, ms) = cx
                .background_executor()
                .spawn(async move {
                    let t = Instant::now();
                    let q = modelo3d::desenhar(&m, &cam, w, h, &op);
                    let ms = t.elapsed().as_secs_f32() * 1000.;
                    let buf = image::RgbaImage::from_raw(q.largura, q.altura, q.bgra).expect("tamanho do quadro");
                    (Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])), ms)
                })
                .await;
            let _ = this.update(cx, |v: &mut Visor3d, cx| {
                v.desenhando = false;
                if let Some(velha) = v.imagem.replace(img) {
                    cx.drop_image(velha, None);
                }
                v.reduzido = fator < 1.;
                if !v.reduzido {
                    v.ms_cheio = ms;
                }
                if std::mem::take(&mut v.de_novo) {
                    v.pedir_desenho(cx);
                } else if v.reduzido {
                    // acabou a interação: o desenho caprichado (depois da roda parar)
                    let espera = v.ultima_roda.map(|t| Duration::from_millis(260).saturating_sub(t.elapsed())).unwrap_or_default();
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(espera).await;
                        let _ = this.update(cx, |v: &mut Visor3d, cx| {
                            if v.reduzido && v.arrasto.is_none() {
                                v.pedir_desenho(cx);
                            }
                        });
                    })
                    .detach();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn mudar_camera(&mut self, f: impl FnOnce(&mut Camera), cx: &mut Context<Self>) {
        if let Some(c) = self.camera.as_mut() {
            f(c);
            self.pedir_desenho(cx);
        }
    }

    fn vista(&mut self, v: VistaPadrao, cx: &mut Context<Self>) {
        if let Estado::Pronto(m, caixa) = &self.estado {
            self.camera = Some(Camera::enquadrar_malha(m, caixa, v));
            self.pedir_desenho(cx);
        }
    }

    /// Mostra só a placa `i` (de `Malha::placas`) ou, com None, todas; enquadra de novo.
    fn escolher_placa(&mut self, i: Option<usize>, cx: &mut Context<Self>) {
        let Some(inteira) = &self.inteira else { return };
        if i == self.placa || !matches!(self.estado, Estado::Pronto(..)) {
            return;
        }
        let malha = match i {
            Some(i) => match inteira.so_placa(i) {
                Some(p) => Arc::new(p),
                None => return,
            },
            None => inteira.clone(),
        };
        let Some(caixa) = malha.caixa() else { return };
        self.placa = i;
        self.camera = Some(Camera::enquadrar_malha(&malha, &caixa, VistaPadrao::Iso));
        self.estado = Estado::Pronto(malha, caixa);
        self.pedir_desenho(cx);
        cx.notify();
    }

    fn alternar_arestas(&mut self, cx: &mut Context<Self>) {
        self.arestas = !self.arestas;
        self.pedir_desenho(cx);
        cx.notify();
    }

    fn apertar(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        if e.button == MouseButton::Left && e.click_count == 2 {
            self.arrasto = None;
            self.vista(VistaPadrao::Iso, cx);
            return;
        }
        let modo = if e.button == MouseButton::Left && !e.modifiers.shift { Modo::Girar } else { Modo::Mover };
        self.arrasto = Some((modo, e.position));
    }

    fn arrastar(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((modo, antes)) = self.arrasto else { return };
        let (dx, dy) = (f32::from(pos.x - antes.x), f32::from(pos.y - antes.y));
        if dx == 0. && dy == 0. {
            return;
        }
        self.arrasto = Some((modo, pos));
        let menor = self.area.map(|a| f32::from(a.size.width.min(a.size.height))).unwrap_or(400.);
        self.mudar_camera(
            |c| match modo {
                Modo::Girar => c.girar(dx, dy),
                Modo::Mover => c.mover(dx, dy, menor),
            },
            cx,
        );
    }

    fn soltar(&mut self, cx: &mut Context<Self>) {
        if self.arrasto.take().is_some() && self.reduzido {
            self.pedir_desenho(cx);
        }
    }

    fn rodar(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let passos = match e.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / 40.,
        };
        let Some(a) = self.area else { return };
        if passos != 0. {
            self.ultima_roda = Some(Instant::now());
            let centro = a.center();
            let (dx, dy) = (f32::from(e.position.x - centro.x), f32::from(e.position.y - centro.y));
            let menor = f32::from(a.size.width.min(a.size.height));
            self.mudar_camera(|c| c.zoom_em(passos, dx, dy, menor), cx);
        }
    }

    /// A área mudou de tamanho (ou a tela de escala): desenha de novo.
    fn nova_area(&mut self, b: Bounds<Pixels>, escala: f32, cx: &mut Context<Self>) {
        if self.area.map(|a| a.size) != Some(b.size) || self.escala != escala {
            self.area = Some(b);
            self.escala = escala;
            self.pedir_desenho(cx);
        } else {
            self.area = Some(b);
        }
    }
}

impl Drop for Visor3d {
    fn drop(&mut self) {
        // a aba fechou no meio da leitura: para de ler
        if let Estado::Carregando(p) = &self.estado {
            p.cancelar();
        }
    }
}

fn botao(id: impl Into<gpui::ElementId>, rotulo: impl Into<SharedString>, ligado: bool, t: &Tema) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .text_color(if ligado { t.texto } else { t.apagado })
        .when(ligado, |d| d.bg(t.selecionado))
        .hover(|d| d.bg(t.hover).text_color(t.texto))
        .child(rotulo.into())
}

impl Render for Visor3d {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx).clone();
        let pequeno = px(t.fontes.ui_tamanho * 0.8125);
        let centro = |texto: String, cor| div().absolute().inset_0().flex().items_center().justify_center().p(px(40.)).text_color(cor).text_center().child(texto);
        let (malha, caixa) = match &self.estado {
            Estado::Carregando(p) => {
                let f = p.fracao();
                let texto = if f > 0.005 { format!("Carregando o modelo… {}%", (f * 100.) as u32) } else { "Carregando o modelo…".to_string() };
                return div().relative().size_full().child(centro(texto, t.apagado)).into_any_element();
            }
            Estado::Erro(e) => return div().relative().size_full().child(centro(format!("Não foi possível abrir o modelo: {e}"), t.apagado)).into_any_element(),
            Estado::Pronto(m, c) => (m.clone(), *c),
        };
        let ent = cx.entity();
        let imagem = self.imagem.clone();
        let tela = {
            let ent0 = ent.clone();
            canvas(
                move |bounds, window, cx| {
                    let escala = window.scale_factor();
                    ent0.update(cx, |v, cx| v.nova_area(bounds, escala, cx));
                },
                move |bounds, _, window, _cx| {
                    if let Some(img) = imagem {
                        let _ = window.paint_image(bounds, bounds, Corners::default(), img, 0, false);
                    }
                    // mover e soltar valem mesmo fora da área (o arrasto continua)
                    let e1 = ent.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, fase, _, cx| {
                        if fase == DispatchPhase::Bubble && e1.read(cx).arrasto.is_some() {
                            e1.update(cx, |v, cx| v.arrastar(e.position, cx));
                        }
                    });
                    let e2 = ent.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, fase, _, cx| {
                        if fase == DispatchPhase::Bubble && e2.read(cx).arrasto.is_some() {
                            e2.update(cx, |v, cx| v.soltar(cx));
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
        };
        let tam = caixa.tamanho();
        let mut info = format!("{} × {} × {} mm · {} triângulos", medida(tam[0]), medida(tam[1]), medida(tam[2]), milhar(malha.triangulos.len()));
        // a placa escolhida, com o nome que o fatiador deu
        if let Some(p) = self.placa.and_then(|i| self.inteira.as_ref()?.placas.get(i)) {
            let nome = if p.nome.is_empty() { format!("Placa {}", p.numero) } else { format!("Placa {}: {}", p.numero, p.nome) };
            info = format!("{nome} · {info}");
        }
        // o seletor de placas: as vazias ficam apagadas e sem clique
        let placas = self.inteira.as_ref().map(|m| {
            let mut bts = vec![botao("v3d-placas-todas", "Todas", self.placa.is_none(), &t).on_click(cx.listener(|v, _, _, cx| v.escolher_placa(None, cx))).into_any_element()];
            for (i, p) in m.placas.iter().enumerate() {
                let b = botao(("v3d-placa", i), format!("Placa {}", p.numero), self.placa == Some(i), &t);
                bts.push(if p.triangulos.is_empty() {
                    b.text_color(t.fraco).hover(|d| d).cursor_default().into_any_element()
                } else {
                    b.on_click(cx.listener(move |v, _, _, cx| v.escolher_placa(Some(i), cx))).into_any_element()
                });
            }
            div().flex().flex_wrap().items_center().gap(px(2.)).p(px(2.)).rounded(px(8.)).bg(t.elevado).children(bts)
        });
        let barra = div()
            .absolute()
            .top(px(8.))
            .left(px(8.))
            .right(px(8.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .text_size(pequeno)
            // clique na barra não começa arrasto
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(div().mr(px(8.)).px(px(8.)).py(px(3.)).rounded(px(6.)).bg(t.elevado).text_color(t.texto).child(info))
            .child(div().flex().items_center().gap(px(2.)).p(px(2.)).rounded(px(8.)).bg(t.elevado).children([
                botao("v3d-frente", "Frente", false, &t).on_click(cx.listener(|v, _, _, cx| v.vista(VistaPadrao::Frente, cx))).into_any_element(),
                botao("v3d-topo", "Topo", false, &t).on_click(cx.listener(|v, _, _, cx| v.vista(VistaPadrao::Topo, cx))).into_any_element(),
                botao("v3d-lado", "Lado", false, &t).on_click(cx.listener(|v, _, _, cx| v.vista(VistaPadrao::Lado, cx))).into_any_element(),
                botao("v3d-iso", "Iso", false, &t).on_click(cx.listener(|v, _, _, cx| v.vista(VistaPadrao::Iso, cx))).into_any_element(),
                div().w(px(1.)).h(px(14.)).mx(px(2.)).bg(t.linha).into_any_element(),
                botao("v3d-enquadrar", "Enquadrar", false, &t).on_click(cx.listener(|v, _, _, cx| v.vista(VistaPadrao::Iso, cx))).into_any_element(),
                botao("v3d-arestas", "Arestas", self.arestas, &t).on_click(cx.listener(|v, _, _, cx| v.alternar_arestas(cx))).into_any_element(),
            ]))
            .children(placas);
        let rodape = div()
            .absolute()
            .bottom(px(8.))
            .left(px(10.))
            .right(px(10.))
            .flex()
            .justify_between()
            .gap(px(12.))
            .text_size(pequeno)
            .text_color(t.fraco)
            .child(div().px(px(6.)).py(px(2.)).rounded(px(6.)).bg(t.janela.opacity(0.7)).child("Arraste para girar · roda: zoom · botão direito ou Shift: mover · duplo clique: enquadrar"))
            .children(malha.aviso.clone().map(|a| div().px(px(6.)).py(px(2.)).rounded(px(6.)).bg(t.elevado).text_color(t.aviso).child(SharedString::from(a))));
        div()
            .id("visor-3d")
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor_grab()
            .on_mouse_down(MouseButton::Left, cx.listener(|v, e: &MouseDownEvent, _, cx| v.apertar(e, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|v, e: &MouseDownEvent, _, cx| v.apertar(e, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(|v, e: &MouseDownEvent, _, cx| v.apertar(e, cx)))
            .on_scroll(cx.listener(|v, e: &ScrollEvent, _, cx| v.rodar(e, cx)))
            .child(tela)
            .child(barra)
            .child(rodape)
            .into_any_element()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn numeros_em_portugues() {
        assert_eq!(milhar(7), "7");
        assert_eq!(milhar(14342), "14.342");
        assert_eq!(milhar(7416976), "7.416.976");
        assert_eq!(medida(145.0), "145");
        assert_eq!(medida(78.1), "78,1");
        assert_eq!(medida(48.96), "48,96");
        assert_eq!(medida(10.4), "10,4");
        assert_eq!(medida(3.0), "3");
        assert_eq!(medida(0.256), "0,26");
    }
}
