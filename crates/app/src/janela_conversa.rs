//! A conversa numa janela do sistema (port de `client/src/ui/separado.ts` e `janela-terminal.ts`): a janela separada
//! (liga pelo botão da barra e fica valendo até "Voltar para dentro do Escritório": as próximas conversas também abrem
//! lá) e as outras janelas (cada uma abre num agente e segue sozinha). Só a conversa, ocupando a janela toda; a barra
//! de cima move a janela. No Hyprland, flutua e volta ao último lugar (`hypr.rs`).

use crate::conversa::{Conversa, Fora};
use crate::escritorio::Escritorio;
use crate::principal::Principal;
use crate::tema::Tema;
use gpui::{
    div, px, size, AnyWindowHandle, App, AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, Styled, TitlebarOptions, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use gpui_kit::component::WindowExt as _;

pub struct JanelaConversa {
    pub conversa: Entity<Conversa>,
    foco: FocusHandle,
    /// Já está no lugar (no Hyprland): daí em diante o título mostra o agente.
    no_lugar: bool,
    titulo: String,
}

impl JanelaConversa {
    fn fechar(&mut self, window: &mut Window) {
        window.remove_window();
    }
}

impl Render for JanelaConversa {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.no_lugar {
            let nome = self.conversa.read(cx).agente.as_ref().map(|a| a.name.clone());
            let titulo = match nome {
                Some(n) => trf!("Terminal de {n} · Bullpen", n),
                None => crate::hypr::TITULO.to_string(),
            };
            if titulo != self.titulo {
                window.set_window_title(&titulo);
                self.titulo = titulo;
            }
        }
        let t = Tema::global(cx).clone();
        div()
            .track_focus(&self.foco)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let k = &e.keystroke;
                if k.key != "escape" || k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
                    return;
                }
                // Esc num campo ou num terminal devolve o foco à janela; o próximo fecha
                let em_campo = window.focused_input(cx).is_some() || this.conversa.read(cx).terminal_em_foco(window, cx);
                if em_campo {
                    window.focus(&this.foco, cx);
                } else {
                    this.fechar(window);
                }
            }))
            .size_full()
            .font_family(SharedString::from(t.fontes.ui.clone()))
            .text_size(px(13.))
            .line_height(gpui::relative(1.45))
            .text_color(t.texto)
            .child(self.conversa.clone())
    }
}

/// Abre uma janela com a conversa do agente. `fora` diz se é a separada ou uma das outras; `deslocar` (px) afasta as
/// outras da separada. Devolve a janela e a conversa dela (fraca: a janela fechada leva a conversa junto).
pub fn abrir(
    escritorio: Entity<Escritorio>,
    agente: String,
    fora: Fora,
    deslocar: f64,
    principal: WeakEntity<Principal>,
    cx: &mut App,
) -> Option<(AnyWindowHandle, WeakEntity<Conversa>)> {
    let hypr = crate::hypr::no_hyprland();
    if hypr {
        // a regra precisa estar valendo antes de a janela aparecer
        crate::hypr::regra_flutua();
    }
    let g = crate::hypr::ler_geometria();
    let opcoes = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(g.width as f32), px(g.height as f32)), cx))),
        titlebar: Some(TitlebarOptions { title: Some(crate::hypr::TITULO.into()), ..Default::default() }),
        window_background: WindowBackgroundAppearance::Transparent,
        window_min_size: Some(size(px(420.), px(260.))),
        app_id: Some(crate::hypr::CLASSE.into()),
        ..Default::default()
    };
    let mut conversa_fraca = None;
    let (handle, vista) = gpui_kit::open_window(opcoes, cx, |window, cx| {
        crate::marca::icone_da_janela(window, crate::marca::atual(cx));
        let conversa = cx.new(|cx| {
            let mut c = Conversa::nova();
            c.fora = Some(fora);
            c.ligar_escritorio(escritorio.clone(), cx);
            c.ao_fechar = Some(Box::new(|window, _| window.remove_window()));
            let p = principal.clone();
            c.ao_outra_janela = Some(std::rc::Rc::new(move |id, cx| {
                let _ = p.update(cx, |p, cx| p.abrir_outra_janela(id, cx));
            }));
            if fora == Fora::Separada {
                // "Voltar para dentro do Escritório": a principal abre ali o que esta mostrava; esta fecha
                let p = principal.clone();
                c.ao_separar = Some(std::rc::Rc::new(move |agente, window, cx| {
                    window.remove_window();
                    let p = p.clone();
                    cx.defer(move |cx| {
                        let _ = p.update(cx, |p, cx| p.voltar_para_dentro(agente, cx));
                    });
                }));
            }
            c.seguir(agente.clone(), cx);
            c
        });
        conversa_fraca = Some(conversa.downgrade());
        let foco = cx.focus_handle();
        window.focus(&foco, cx);
        cx.new(|_| JanelaConversa { conversa, foco, no_lugar: !hypr, titulo: String::new() })
    })
    .ok()?;
    if hypr {
        // no lugar guardado; a separada ainda tem o lugar lido a cada 2 s enquanto estiver aberta
        vista.update(cx, |_, cx| {
            cx.spawn(async move |this, cx| {
                let endereco = cx.background_executor().spawn(async move { crate::hypr::arrumar(deslocar) }).await;
                let _ = this.update(cx, |j: &mut JanelaConversa, cx| {
                    j.no_lugar = true;
                    cx.notify();
                });
                let Some(endereco) = endereco else { return };
                let _ = this.update(cx, |j: &mut JanelaConversa, cx| {
                    j.conversa.update(cx, |c, _| c.endereco_hypr = Some(endereco.clone()));
                });
                if fora != Fora::Separada {
                    return;
                }
                loop {
                    cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                    if this.update(cx, |_, _| ()).is_err() {
                        break;
                    }
                    let e = endereco.clone();
                    cx.background_executor().spawn(async move { crate::hypr::guardar_lugar(&e) }).await;
                }
            })
            .detach();
        });
    }
    Some((handle, conversa_fraca?))
}

/// Traz a janela para a frente: no Hyprland, à vista, só sobe entre as flutuantes (sem foco: o mouse fica onde está);
/// escondida noutra área de trabalho, pede foco para aparecer.
pub fn trazer(handle: AnyWindowHandle, endereco: Option<String>, cx: &mut App) {
    match endereco {
        Some(e) if crate::hypr::no_hyprland() => {
            cx.spawn(async move |cx| {
                let e2 = e.clone();
                let vista = cx.background_executor().spawn(async move { crate::hypr::a_vista(&e2) }).await;
                if vista {
                    cx.background_executor().spawn(async move { crate::hypr::subir(&e) }).await;
                } else {
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                }
            })
            .detach();
        }
        _ => {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
    }
}
