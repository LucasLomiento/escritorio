//! Uma consulta por vez, em segundo plano. Só o clique em "Baixar e instalar" inicia uma transferência.
//! O estado pertence ao app, inclusive quando a janela principal fica fechada na bandeja.

use super::*;
use crate::atualizacao::{self as at, DepoisDeInstalar, Origem, Resultado, Versao};
use crate::preferencias::Preferencias;
use futures::StreamExt;
use gpui::{App, Global};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub enum Etapa {
    #[default]
    Livre,
    Procurando,
    Confirmar,
    Baixando(u8),
    Instalando,
    Falha(String),
}

impl Etapa {
    pub fn ocupada(&self) -> bool {
        matches!(self, Self::Baixando(_) | Self::Instalando)
    }

    pub fn texto(&self, versao: Versao) -> Option<String> {
        match self {
            Self::Baixando(n) => Some(trf!("Baixando a versão {versao}… {n}%", versao, n)),
            Self::Instalando => Some(trf!("Instalando a versão {versao}…", versao)),
            Self::Falha(motivo) => Some(trf!("A versão {versao} não foi instalada: {motivo}.", versao, motivo)),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Atualizacoes {
    achado: Option<Resultado>,
    etapa: Etapa,
    /// "Depois" vale até fechar o app, mudar a fonte ou pedir uma verificação manual.
    depois: Option<Versao>,
    /// Interrompe a transferência e invalida as respostas já a caminho da interface.
    cancelada: Arc<AtomicBool>,
}

impl Global for Atualizacoes {}

pub fn resultado(cx: &App) -> Option<&Resultado> {
    cx.try_global::<Atualizacoes>()?.achado.as_ref()
}

pub fn etapa(cx: &App) -> &Etapa {
    cx.try_global::<Atualizacoes>().map(|e| &e.etapa).unwrap_or(&Etapa::Livre)
}

pub fn iniciar(cx: &mut App) {
    cx.set_global(Atualizacoes::default());
    #[cfg(windows)]
    cx.background_spawn(async { at::limpar_downloads() }).detach();
    cx.spawn(async move |cx| {
        loop {
            cx.update(|cx| procurar(false, cx));
            cx.background_executor().timer(at::INTERVALO).await;
        }
    })
    .detach();
}

fn procurar(manual: bool, cx: &mut App) {
    let prefs = Preferencias::global(cx);
    let pasta = prefs.pasta_de_atualizacao().to_owned();
    if !manual && pasta.is_empty() && (!prefs.consultar_github || !at::github::suportado()) {
        return;
    }
    // o GitHub é a fonte principal; a pasta local, a segunda (o que se compila aqui). Sem pasta, o GitHub sempre (o
    // "Procurar agora" também com a consulta automática desligada); com ela, o GitHub se ligado (ou no clique)
    let usar_github = pasta.is_empty() || (at::github::suportado() && (prefs.consultar_github || manual));
    let Some(e) = cx.try_global::<Atualizacoes>() else { return };
    if !matches!(e.etapa, Etapa::Livre) && !(manual && matches!(e.etapa, Etapa::Falha(_))) {
        return;
    }
    let e = cx.global_mut::<Atualizacoes>();
    e.etapa = Etapa::Procurando;
    if manual {
        e.depois = None;
    }
    let cancelada = e.cancelada.clone();
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let r = cx
            .background_spawn(async move {
                let github = usar_github.then(|| at::github::procurar(Versao::atual()));
                let local = (!pasta.is_empty()).then(|| at::procurar(std::path::Path::new(&pasta), Versao::atual()));
                at::combinar(github, local)
            })
            .await;
        if !cancelada.load(Ordering::Relaxed) {
            cx.update(|cx| {
                let e = cx.global_mut::<Atualizacoes>();
                e.etapa = Etapa::Livre;
                e.achado = Some(r);
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

pub fn procurar_agora(cx: &mut App) {
    procurar(true, cx);
}

pub fn configurar(cx: &mut App, mudar: impl FnOnce(&mut Preferencias)) {
    if etapa(cx).ocupada() {
        return;
    }
    Preferencias::mudar(cx, mudar);
    cx.global::<Atualizacoes>().cancelada.store(true, Ordering::Relaxed);
    cx.set_global(Atualizacoes::default());
    procurar(false, cx);
    cx.refresh_windows();
}

pub fn cancelar(cx: &mut App) {
    let e = cx.global_mut::<Atualizacoes>();
    if matches!(e.etapa, Etapa::Baixando(_) | Etapa::Confirmar) {
        std::mem::take(&mut e.cancelada).store(true, Ordering::Relaxed);
        e.etapa = Etapa::Livre;
        cx.refresh_windows();
    }
}

/// Também é usada no painel de Configurações.
pub fn tamanho(pacote: &at::github::Pacote) -> String {
    trf!("{mb} MB", mb = traducao::decimal(format!("{:.1}", pacote.tamanho as f64 / 1_000_000.)))
}

impl Principal {
    fn sessoes_vivas(&self, cx: &App) -> usize {
        self.escritorio.read(cx).snapshot.ptys.iter().filter(|p| p.exited_at.is_none()).count()
    }

    pub(super) fn pedir_instalar(&mut self, cx: &mut Context<Self>) {
        let Some(Resultado::Disponivel(i)) = resultado(cx).cloned() else { return };
        let vivas = self.sessoes_vivas(cx);
        let e = cx.global_mut::<Atualizacoes>();
        if !matches!(e.etapa, Etapa::Livre | Etapa::Falha(_)) {
            return;
        }
        e.depois = None;
        if vivas > 0 {
            e.etapa = Etapa::Confirmar;
            cx.notify();
        } else {
            instalar(i, cx);
        }
    }

    pub(super) fn render_aviso_atualizacao(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Resultado::Disponivel(i) = resultado(cx)? else { return None };
        let estado = cx.global::<Atualizacoes>();
        let v = i.versao;
        if estado.depois == Some(v) || estado.etapa == Etapa::Procurando {
            return None;
        }
        let etapa = estado.etapa.clone();
        let t = Tema::global(cx).clone();
        let botao = |id: &str, texto: &str, forte: bool| {
            div()
                .id(SharedString::from(format!("atualizacao:{id}")))
                .debug_selector(|| format!("atualizacao:{id}"))
                .flex_none()
                .px(px(9.))
                .py(px(4.))
                .rounded(px(6.))
                .text_size(px(12.))
                .cursor_pointer()
                .when(forte, |d| {
                    d.border_1().border_color(t.destaque).bg(com_alfa(t.destaque, 0.25)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto)
                })
                .when(!forte, |d| d.text_color(t.apagado))
                .hover(|d| d.bg(t.hover))
                .child(texto.to_string())
        };
        let titulo = if etapa.ocupada() { etapa.texto(v)? } else { trf!("Versão {versao} disponível", versao = v) };
        let mut cabeca = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icone("circle-fading-arrow-up").flex_none().size(px(16.)).text_color(t.destaque))
            .child(div().flex_1().min_w_0().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(titulo));
        let mut corpo = div().flex().flex_col().gap(px(8.)).flex_1().min_w_0();
        let mut acoes = div().flex().flex_wrap().items_center().justify_end().gap(px(6.));
        if let Origem::GitHub(pacote) = &i.origem
            && !etapa.ocupada()
        {
            let url = pacote.notas();
            cabeca = cabeca.child(div().text_size(px(12.)).text_color(t.apagado).child(tamanho(pacote)));
            if etapa == Etapa::Livre {
                acoes = acoes
                    .child(botao("notas", tr!("Novidades"), false).on_click(move |_, _, cx| crate::links_ui::abrir(&url, true, None, cx)))
                    .child(div().flex_1());
            }
        }
        corpo = corpo.child(cabeca);
        let botao_cancelar = || botao("cancelar", tr!("Cancelar"), false).on_click(|_, _, cx| cancelar(cx));
        match etapa {
            Etapa::Baixando(n) => {
                corpo = corpo.child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(t.linha)
                        .child(div().h_full().w(gpui::relative(n as f32 / 100.)).rounded(px(2.)).bg(t.destaque)),
                );
                acoes = acoes.child(botao_cancelar());
            }
            Etapa::Confirmar => {
                corpo = corpo.child(div().text_size(px(12.)).text_color(t.apagado).line_height(gpui::relative(1.4)).child(trf!(
                    "{sessoes}. O Office fecha para instalar e reabre sozinho. As sessões continuam rodando. Se alguma não voltar, você pode retomar a conversa salva.",
                    sessoes = at::sessoes_abertas(self.sessoes_vivas(cx))
                )));
                let i = i.clone();
                acoes = acoes.child(botao_cancelar()).child(botao("confirmar", tr!("Fechar e instalar"), true).on_click(move |_, _, cx| {
                    if self::etapa(cx) == &Etapa::Confirmar && oferta_atual(&i, cx) {
                        instalar(i.clone(), cx);
                    }
                }));
            }
            Etapa::Livre | Etapa::Falha(_) => {
                let acao = if let Some(falha) = etapa.texto(v) {
                    corpo = corpo.child(div().text_size(px(12.)).text_color(t.erro).child(falha));
                    tr!("Tentar de novo")
                } else {
                    i.acao()
                };
                let i = i.clone();
                acoes = acoes
                    .child(botao("depois", tr!("Depois"), false).on_click(cx.listener(move |_, _, _, cx| {
                        let e = cx.global_mut::<Atualizacoes>();
                        if !matches!(e.etapa, Etapa::Livre | Etapa::Falha(_)) {
                            return;
                        }
                        e.depois = Some(v);
                        e.etapa = Etapa::Livre;
                        cx.notify();
                    })))
                    .child(botao("instalar", acao, true).on_click(cx.listener(move |this, _, _, cx| {
                        if oferta_atual(&i, cx) {
                            this.pedir_instalar(cx);
                        }
                    })));
            }
            Etapa::Instalando | Etapa::Procurando => {}
        }
        Some(
            div()
                .id("aviso-atualizacao")
                .debug_selector(|| "aviso-atualizacao".into())
                // o clique fica aqui: não passa para o que está embaixo (a IDE, o painel)
                .occlude()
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
                .when(etapa != Etapa::Instalando, |d| d.child(acoes))
                .into_any_element(),
        )
    }
}

/// O clique vale para a oferta desenhada, inclusive o hash daquela consulta.
pub fn oferta_atual(i: &at::Instalador, cx: &App) -> bool {
    matches!(resultado(cx), Some(Resultado::Disponivel(atual)) if atual == i)
}

fn instalar(i: at::Instalador, cx: &mut App) {
    let e = cx.global_mut::<Atualizacoes>();
    let cancelada = e.cancelada.clone();
    e.etapa = match i.origem {
        Origem::GitHub(_) => Etapa::Baixando(0),
        Origem::Pasta(_) => Etapa::Instalando,
    };
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let interromper = cancelada.clone();
        let preparo = cx.background_spawn(async move {
            let mut ultimo = 0;
            i.preparar(|n| {
                if interromper.load(Ordering::Relaxed) {
                    return false;
                }
                // Confere o cancelamento a cada bloco, mas só redesenha quando muda a porcentagem.
                if n == ultimo {
                    return true;
                }
                ultimo = n;
                tx.unbounded_send(n).is_ok()
            })
        });
        while let Some(n) = rx.next().await {
            if cancelada.load(Ordering::Relaxed) {
                return;
            }
            cx.update(|cx| {
                cx.global_mut::<Atualizacoes>().etapa = Etapa::Baixando(n);
                cx.refresh_windows();
            });
        }
        let pronto = preparo.await;
        // Último ponto de cancelamento. Mesmo se a resposta chegou junto com o clique, não instala.
        if cancelada.load(Ordering::Relaxed) {
            return;
        }
        let r = match pronto {
            Ok(pacote) => {
                cx.update(|cx| {
                    cx.global_mut::<Atualizacoes>().etapa = Etapa::Instalando;
                    cx.refresh_windows();
                });
                cx.background_spawn(async move { pacote.instalar() }).await
            }
            Err(motivo) => Err(motivo),
        };
        cx.update(|cx| match r {
            #[cfg(windows)]
            Ok(DepoisDeInstalar::Fechar) => cx.quit(),
            #[cfg(target_os = "linux")]
            Ok(DepoisDeInstalar::Reabrir(caminho)) => {
                cx.set_restart_path(caminho);
                cx.restart();
            }
            Err(motivo) => {
                cx.global_mut::<Atualizacoes>().etapa = Etapa::Falha(motivo);
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ide::testes_arrasto::{caixa, redesenhar};
    use crate::principal::testes_arrasto::{janela, snapshot};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
        let p = caixa(vcx, seletor.into()).center();
        vcx.simulate_mouse_move(p, None, Modifiers::none());
        vcx.simulate_click(p, Modifiers::none());
        redesenhar(vcx);
    }

    #[gpui::test]
    fn aviso_adiar_instalar_pelas_configuracoes_e_cancelar_com_sessao_aberta(cx: &mut TestAppContext) {
        let tmp = tempfile::tempdir().unwrap();
        let (p, vcx) = janela(cx, snapshot(tmp.path(), &["ag1"]), Lugar::Embaixo);
        vcx.update(|_, cx| cx.set_global(Atualizacoes { achado: Some(at::github::testes::oferta()), ..Default::default() }));
        redesenhar(vcx);
        clicar(vcx, "atualizacao:notas");
        crate::links_ui::ABERTOS_NO_TESTE.with(|a| assert_eq!(a.borrow_mut().pop().unwrap(), format!("{}/tag/v1.10.0", at::github::RELEASES)));
        clicar(vcx, "atualizacao:depois");
        assert!(vcx.debug_bounds("atualizacao:instalar").is_none());
        p.update(vcx, |p, cx| {
            p.config_aberta = true;
            p.config_categoria = crate::configuracoes::Categoria::Atualizacoes;
            cx.notify();
        });
        redesenhar(vcx);
        assert!(vcx.debug_bounds("config-botao-atualizacao-procurar").is_some());
        clicar(vcx, "config-botao-atualizacao-instalar");
        assert!(vcx.debug_bounds("atualizacao:confirmar").is_some());
        assert_eq!(vcx.update(|_, cx| etapa(cx).clone()), Etapa::Confirmar);
        clicar(vcx, "atualizacao:cancelar");
        assert_eq!(vcx.update(|_, cx| etapa(cx).clone()), Etapa::Livre);
        assert!(vcx.debug_bounds("atualizacao:instalar").is_some());
    }

    /// O cartão fica por cima do segundo grupo do editor: o clique nele não chega ao grupo (que passaria a ter o foco).
    #[gpui::test]
    fn o_clique_no_aviso_nao_passa_para_o_que_esta_embaixo(cx: &mut TestAppContext) {
        use crate::ide::testes_arrasto::{abrir, dividir, focar_grupo, grupo_de, pasta_com};
        let pasta = pasta_com(&["a.txt", "b.txt", "c.txt"]);
        let (p, vcx) = janela(cx, snapshot(pasta.path(), &["ag1"]), Lugar::Embaixo);
        let ide = p.read_with(vcx, |p, _| p.ide.as_ref().map(|(_, i)| i.clone())).unwrap();
        abrir(&ide, vcx, "a.txt");
        dividir(&ide, vcx);
        focar_grupo(&ide, vcx, 0);
        vcx.update(|_, cx| cx.set_global(Atualizacoes { achado: Some(at::github::testes::oferta()), ..Default::default() }));
        redesenhar(vcx);
        let cartao = caixa(vcx, "aviso-atualizacao".into());
        let botao = caixa(vcx, "atualizacao:depois".into()).center();
        assert!(caixa(vcx, "ide-grupo:1".into()).contains(&botao), "o botão tem de estar por cima do grupo 1");
        // no fundo do cartão e num botão
        let fundo = gpui::point(cartao.left() + px(4.), cartao.top() + px(4.));
        vcx.simulate_click(fundo, Modifiers::none());
        redesenhar(vcx);
        abrir(&ide, vcx, "b.txt");
        assert_eq!(grupo_de(&ide, vcx, "arquivo:b.txt"), vec![0]);
        clicar(vcx, "atualizacao:depois");
        assert!(vcx.debug_bounds("aviso-atualizacao").is_none());
        abrir(&ide, vcx, "c.txt");
        assert_eq!(grupo_de(&ide, vcx, "arquivo:c.txt"), vec![0]);
    }

    #[gpui::test]
    fn cancelar_download_invalida_resposta_e_nao_instala(cx: &mut TestAppContext) {
        let tmp = tempfile::tempdir().unwrap();
        let (_, vcx) = janela(cx, snapshot(tmp.path(), &["ag1"]), Lugar::Embaixo);
        vcx.update(|_, cx| {
            cx.set_global(Atualizacoes { achado: Some(at::github::testes::oferta()), etapa: Etapa::Baixando(72), ..Default::default() })
        });
        redesenhar(vcx);
        assert!(vcx.debug_bounds("atualizacao:instalar").is_none());
        let download = vcx.update(|_, cx| cx.global::<Atualizacoes>().cancelada.clone());
        clicar(vcx, "atualizacao:cancelar");
        assert!(download.load(Ordering::Relaxed));
        assert!(!vcx.update(|_, cx| cx.global::<Atualizacoes>().cancelada.load(Ordering::Relaxed)));
        assert_eq!(vcx.update(|_, cx| etapa(cx).clone()), Etapa::Livre);
    }

    #[gpui::test]
    fn configuracao_antiga_e_verificacao_desligada(cx: &mut TestAppContext) {
        let mut prefs: Preferencias = serde_json::from_str(r#"{"pastaAtualizacoes":"local"}"#).unwrap();
        assert!(prefs.consultar_github);
        assert_eq!(prefs.pasta_de_atualizacao(), if cfg!(windows) { "local" } else { "" });
        prefs.pasta_atualizacoes.clear();
        prefs.consultar_github = false;
        let salva: Preferencias = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        cx.update(|cx| {
            cx.set_global(salva);
            cx.set_global(Atualizacoes::default());
            procurar(false, cx);
            assert_eq!(etapa(cx), &Etapa::Livre);
            assert!(resultado(cx).is_none());
        });
    }
}
