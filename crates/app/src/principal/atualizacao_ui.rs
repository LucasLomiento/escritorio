//! A atualização a partir de uma pasta, no app (só no Windows; a lógica fica em `crate::atualizacao`): a procura em
//! segundo plano (ao abrir o app, a cada 30 min e no "Procurar agora" das Configurações), o aviso discreto no canto de
//! baixo ("Versão X disponível · Instalar · Depois"), a confirmação com sessões abertas e o instalador aberto desligado
//! do app, que fecha em seguida.

use super::*;
use crate::atualizacao::{self as at, Resultado, Versao};
use crate::preferencias::Preferencias;
use gpui::{App, Global};

/// O estado da procura nesta execução.
#[derive(Default)]
pub struct Atualizacoes {
    /// A pasta olhada e o que ela tinha (vale enquanto for a pasta das Configurações).
    achado: Option<(String, Resultado)>,
    procurando: bool,
    /// "Depois": esta versão não é avisada de novo até o app fechar.
    depois: Option<Versao>,
    /// O aviso pede confirmação (há sessões abertas).
    confirmar: bool,
    /// Conferindo o instalador de novo e abrindo; e por que não abriu.
    abrindo: bool,
    falha: Option<String>,
}

impl Global for Atualizacoes {}

fn pasta(cx: &App) -> String {
    Preferencias::global(cx).pasta_atualizacoes.trim().to_string()
}

/// O que a última procura achou na pasta das Configurações (nada com a pasta vazia ou fora do Windows).
pub fn resultado(cx: &App) -> Option<Resultado> {
    let p = pasta(cx);
    let e = cx.try_global::<Atualizacoes>()?;
    e.achado.as_ref().filter(|(q, _)| !p.is_empty() && *q == p).map(|(_, r)| r.clone())
}

pub fn procurando(cx: &App) -> bool {
    cx.try_global::<Atualizacoes>().is_some_and(|e| e.procurando)
}

/// Ao abrir o app: procura agora e a cada 30 min (com a pasta escolhida; só no Windows).
pub fn iniciar(cx: &mut App) {
    if !cfg!(windows) {
        return;
    }
    cx.set_global(Atualizacoes::default());
    cx.spawn(async move |cx| loop {
        cx.update(procurar);
        cx.background_executor().timer(at::INTERVALO).await;
    })
    .detach();
}

/// Olha a pasta numa thread de fundo (a interface não espera) e redesenha com o resultado.
pub fn procurar(cx: &mut App) {
    let p = pasta(cx);
    let Some(e) = cx.try_global::<Atualizacoes>() else { return };
    if p.is_empty() || e.procurando {
        return;
    }
    cx.global_mut::<Atualizacoes>().procurando = true;
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let p2 = p.clone();
        let r = cx.background_spawn(async move { at::procurar(std::path::Path::new(&p2), Versao::atual()) }).await;
        cx.update(|cx| {
            let e = cx.global_mut::<Atualizacoes>();
            e.procurando = false;
            e.achado = Some((p, r));
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Escolheu (ou limpou) a pasta nas Configurações: grava e procura de novo.
pub fn mudar_pasta(nova: String, cx: &mut App) {
    Preferencias::mudar(cx, |p| p.pasta_atualizacoes = nova);
    if cx.has_global::<Atualizacoes>() {
        let e = cx.global_mut::<Atualizacoes>();
        e.achado = None;
        e.confirmar = false;
        e.falha = None;
    }
    procurar(cx);
    cx.refresh_windows();
}

impl Principal {
    /// As sessões e os terminais abertos pelo app que ainda rodam.
    fn sessoes_vivas(&self, cx: &App) -> usize {
        self.escritorio.read(cx).snapshot.ptys.iter().filter(|p| p.exited_at.is_none()).count()
    }

    /// "Instalar" (no aviso ou nas Configurações): com sessões abertas, o aviso pede confirmação antes.
    pub(super) fn pedir_instalar(&mut self, cx: &mut Context<Self>) {
        let vivas = self.sessoes_vivas(cx);
        if !cx.has_global::<Atualizacoes>() {
            return;
        }
        let e = cx.global_mut::<Atualizacoes>();
        e.depois = None;
        e.falha = None;
        if vivas > 0 && !e.confirmar {
            e.confirmar = true;
            cx.notify();
            return;
        }
        self.instalar(cx);
    }

    /// Confere o instalador de novo (pode ter mudado desde a procura), abre-o desligado do app e fecha o app (as sessões
    /// seguem com os guardiões; o instalador abre o app de novo no fim).
    fn instalar(&mut self, cx: &mut Context<Self>) {
        let Some(Resultado::Disponivel(i)) = resultado(cx) else { return };
        let e = cx.global_mut::<Atualizacoes>();
        if e.abrindo {
            return;
        }
        e.abrindo = true;
        e.confirmar = false;
        cx.notify();
        cx.spawn(async move |_, cx| {
            let caminho = i.caminho.clone();
            let r = cx.background_spawn(async move { at::conferir(&caminho).and_then(|()| at::abrir_instalador(&caminho).map_err(|e| trf!("não consegui abrir o instalador ({e})", e))) }).await;
            cx.update(|cx| match r {
                Ok(pid) => {
                    log::info!("instalador da versão {} aberto (PID {pid}); o app fecha", i.versao);
                    cx.quit();
                }
                Err(motivo) => {
                    let e = cx.global_mut::<Atualizacoes>();
                    e.abrindo = false;
                    e.falha = Some(trf!("A versão {versao} não foi instalada: {motivo}.", versao = i.versao, motivo));
                    cx.refresh_windows();
                }
            });
        })
        .detach();
    }

    /// O aviso no canto de baixo, acima dos outros: só com uma versão nova conferida (e não adiada), ou a falha ao abrir.
    pub(super) fn render_aviso_atualizacao(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Resultado::Disponivel(i)) = resultado(cx) else { return None };
        let (confirmar, abrindo, falha) = {
            let e = cx.global::<Atualizacoes>();
            if e.depois == Some(i.versao) {
                return None;
            }
            (e.confirmar, e.abrindo, e.falha.clone())
        };
        let t = Tema::global(cx).clone();
        let vivas = self.sessoes_vivas(cx);
        let botao = |id: &str, texto: &str, forte: bool| {
            div()
                .id(SharedString::from(format!("atualizacao:{id}")))
                .flex_none()
                .px(px(9.))
                .py(px(4.))
                .rounded(px(6.))
                .text_size(px(12.))
                .when(forte, |d| d.border_1().border_color(t.destaque).bg(com_alfa(t.destaque, 0.25)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto))
                .when(!forte, |d| d.text_color(t.apagado))
                .hover(|d| d.bg(t.hover))
                .child(texto.to_string())
        };
        let titulo = if abrindo { trf!("Abrindo o instalador da versão {versao}…", versao = i.versao) } else { trf!("Versão {versao} disponível", versao = i.versao) };
        let v = i.versao;
        let depois = move |b: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>| {
            b.on_click(cx.listener(move |_, _, _, cx| {
                cx.global_mut::<Atualizacoes>().depois = Some(v);
                cx.notify();
            }))
        };
        // o normal numa linha só: "Versão X disponível · Depois · Instalar"
        let compacto = !confirmar && !abrindo && falha.is_none();
        let mut corpo = div().flex().flex_col().gap(px(8.)).flex_1().min_w_0().child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icone("circle-fading-arrow-up").flex_none().size(px(16.)).text_color(t.destaque))
                .child(div().flex_1().min_w_0().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(titulo))
                .when(compacto, |d| {
                    d.child(depois(botao("depois", tr!("Depois"), false), cx))
                        .child(botao("instalar", tr!("Instalar"), true).on_click(cx.listener(|this, _, _, cx| this.pedir_instalar(cx))))
                }),
        );
        if let Some(f) = falha {
            corpo = corpo.child(div().text_size(px(12.)).text_color(t.erro).child(f));
        }
        if confirmar {
            corpo = corpo.child(div().text_size(px(12.)).text_color(t.apagado).line_height(gpui::relative(1.4)).child(trf!(
                "{sessoes}. O Escritório fecha para instalar e abre de novo sozinho; as sessões seguem rodando e voltam quando ele abrir. Se alguma não voltar, a conversa continua salva e dá para continuá-la depois.",
                sessoes = at::sessoes_abertas(vivas)
            )));
        }
        let acoes = if abrindo || compacto {
            None
        } else if confirmar {
            Some(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(botao("cancelar", tr!("Cancelar"), false).on_click(cx.listener(|_, _, _, cx| {
                        cx.global_mut::<Atualizacoes>().confirmar = false;
                        cx.notify();
                    })))
                    .child(botao("confirmar", tr!("Fechar e instalar"), true).on_click(cx.listener(|this, _, _, cx| this.instalar(cx)))),
            )
        } else {
            // depois de uma falha: tentar de novo (a procura pode ter mudado) ou deixar para depois
            Some(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(depois(botao("depois", tr!("Depois"), false), cx))
                    .child(botao("instalar", tr!("Tentar de novo"), true).on_click(cx.listener(|this, _, _, cx| this.pedir_instalar(cx)))),
            )
        };
        Some(
            div()
                .id("aviso-atualizacao")
                .flex()
                .flex_col()
                .gap(px(8.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.elevado)
                .shadow_lg()
                .child(corpo)
                .children(acoes)
                .into_any_element(),
        )
    }
}
