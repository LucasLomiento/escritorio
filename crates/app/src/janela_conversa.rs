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
use nucleo::tipos::AgentInfo;

/// As janelas de conversa (a separada e as outras) e a conversa de cada uma. Ficam no app, e não na principal: elas
/// continuam abertas com a principal fechada (o app na bandeja).
#[derive(Default)]
struct Janelas {
    abertas: Vec<(AnyWindowHandle, WeakEntity<Conversa>)>,
    /// Os terminais comuns das janelas (`None`: ainda não lidos do disco) e a janela em que cada um está.
    shells: Option<Vec<ShellDeJanela>>,
    donos: std::collections::HashMap<String, WeakEntity<Conversa>>,
    /// O app está fechando: as janelas saem de cena sem encerrar os terminais delas (`vigiando`: quem marca já foi
    /// registrado).
    saindo: bool,
    vigiando: bool,
}

impl gpui::Global for Janelas {}

/// Um terminal comum aberto ao lado da sessão numa janela de conversa: o id do pty e a pasta da conversa. Fechar o app
/// não encerra os terminais; por esta lista (guardada em disco), eles voltam na próxima janela de uma conversa da pasta.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct ShellDeJanela {
    id: String,
    pasta: String,
}

/// Quantos terminais a lista guarda (os mais antigos saem: já acabaram há muito).
const MAX_SHELLS_GUARDADOS: usize = 50;

fn arquivo_dos_shells() -> std::path::PathBuf {
    nucleo::Config::padrao().dados.join("terminais-das-janelas.json")
}

fn ler_shells(arq: &std::path::Path) -> Vec<ShellDeJanela> {
    std::fs::read_to_string(arq).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn gravar_shells(arq: &std::path::Path, shells: &[ShellDeJanela]) {
    if let Some(d) = arq.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = arq.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(shells).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, arq);
    }
}

/// Muda a lista dos terminais das janelas e a grava (nos testes, só na memória).
fn mudar_shells(cx: &mut App, f: impl FnOnce(&mut Vec<ShellDeJanela>)) {
    let j = cx.default_global::<Janelas>();
    let lista = j.shells.get_or_insert_with(|| if cfg!(test) { Vec::new() } else { ler_shells(&arquivo_dos_shells()) });
    let antes = lista.clone();
    f(lista);
    if *lista != antes && !cfg!(test) {
        gravar_shells(&arquivo_dos_shells(), lista);
    }
}

/// O terminal comum aberto (ou de volta) na janela da conversa `dono`.
pub fn guardar_shell(id: &str, pasta: &str, dono: WeakEntity<Conversa>, cx: &mut App) {
    mudar_shells(cx, |l| {
        if !l.iter().any(|s| s.id == id) {
            l.push(ShellDeJanela { id: id.into(), pasta: pasta.into() });
            let sobra = l.len().saturating_sub(MAX_SHELLS_GUARDADOS);
            l.drain(..sobra);
        }
    });
    cx.default_global::<Janelas>().donos.insert(id.into(), dono);
}

/// O terminal comum encerrado sai da lista.
pub fn esquecer_shell(id: &str, cx: &mut App) {
    mudar_shells(cx, |l| l.retain(|s| s.id != id));
    cx.default_global::<Janelas>().donos.remove(id);
}

/// Os terminais comuns desta pasta que nenhuma janela mostra agora (os de antes de o app fechar).
pub fn shells_sem_janela(pasta: &str, cx: &mut App) -> Vec<String> {
    mudar_shells(cx, |_| ());
    let j = cx.global::<Janelas>();
    let livre = |id: &str| j.donos.get(id).is_none_or(|d| d.upgrade().is_none());
    j.shells.iter().flatten().filter(|s| s.pasta == pasta && livre(&s.id)).map(|s| s.id.clone()).collect()
}

/// Marca quando o app começa a fechar (uma vez só, antes da primeira janela).
fn vigiar_saida(cx: &mut App) {
    if !std::mem::replace(&mut cx.default_global::<Janelas>().vigiando, true) {
        cx.on_app_quit(|cx| {
            cx.default_global::<Janelas>().saindo = true;
            async {}
        })
        .detach();
    }
}

/// O app está fechando (as janelas fecham junto, e os terminais continuam)?
pub fn saindo(cx: &App) -> bool {
    cx.try_global::<Janelas>().is_some_and(|j| j.saindo)
}

/// As que estão abertas agora.
pub fn abertas(cx: &App) -> Vec<(AnyWindowHandle, Entity<Conversa>)> {
    let Some(j) = cx.try_global::<Janelas>() else { return Vec::new() };
    let vivas = cx.windows();
    j.abertas.iter().filter(|(h, _)| vivas.iter().any(|v| v.window_id() == h.window_id())).filter_map(|(h, c)| Some((*h, c.upgrade()?))).collect()
}

/// Leva até a janela que já mostra a conversa do agente (de um subagente sem janela, a de quem o chamou), com a sessão
/// à vista: no Hyprland, troca para a área de trabalho em que ela está; nos outros, o sistema a traz para a frente
/// (minimizada, volta). `false`: nenhuma janela a mostra. Lê as conversas das janelas: não chamar de dentro do update
/// de uma delas.
pub fn ir_para(agente: &str, agentes: &[AgentInfo], cx: &mut App) -> bool {
    let quem_chamou = crate::modelo::principal_da_conversa(agente, agentes).map(|a| a.id.as_str());
    let janelas = abertas(cx);
    let de = |id: &str| janelas.iter().find(|(_, c)| c.read(cx).agente_id.as_deref() == Some(id)).cloned();
    let Some((janela, conversa)) = de(agente).or_else(|| quem_chamou.and_then(de)) else { return false };
    trazer_na_sessao(janela, conversa, cx);
    true
}

/// Leva até uma janela que tem a conversa do agente (de um subagente, a de quem o chamou) numa das abas, as sessões da
/// mesma sala, e a põe à vista ali. `false`: nenhuma tem. Lê as conversas das janelas, como [`ir_para`], e só vale
/// depois dele: a janela que já mostra a conversa vem antes.
pub fn ir_para_a_aba(agente: &str, agentes: &[AgentInfo], cx: &mut App) -> bool {
    for (janela, conversa) in abertas(cx) {
        if trocar_de_aba(&conversa, agente, agentes, cx) {
            trazer_na_sessao(janela, conversa, cx);
            return true;
        }
    }
    false
}

/// A janela troca para a aba do agente (como o clique nela). `false`: ela não tem essa aba.
fn trocar_de_aba(conversa: &Entity<Conversa>, agente: &str, agentes: &[AgentInfo], cx: &mut App) -> bool {
    let quem_chamou = crate::modelo::principal_da_conversa(agente, agentes).map(|a| a.id.as_str());
    let Some(id) = [Some(agente), quem_chamou].into_iter().flatten().find(|id| conversa.read(cx).tem_aba(id, cx)) else { return false };
    conversa.update(cx, |c, cx| {
        c.seguir(id.to_string(), cx);
        c.voltar_a_sessao(cx);
    });
    true
}

/// A janela vem para a frente com a sessão à vista (e não um terminal comum dela).
fn trazer_na_sessao(janela: AnyWindowHandle, conversa: Entity<Conversa>, cx: &mut App) {
    let endereco = conversa.update(cx, |c, cx| {
        c.voltar_a_sessao(cx);
        c.endereco_hypr.clone()
    });
    cx.spawn(async move |cx| {
        // o pedido de ativação do Wayland, no Hyprland, só marcaria a janela como urgente
        let foi = match endereco.filter(|_| crate::hypr::no_hyprland()) {
            Some(e) => cx.background_executor().spawn(async move { crate::hypr::ir_para(&e) }).await,
            None => false,
        };
        if !foi {
            let _ = janela.update(cx, |_, window, _| window.activate_window());
        }
    })
    .detach();
}

/// O sino de uma janela de conversa (`esta`): leva à conversa que chamou, na janela que já a mostra; se ela é uma das
/// abas daqui, a janela só troca de aba; senão, vai aonde ela está (dentro da principal ou numa aba de outra janela) e,
/// sem lugar nenhum, abre mais uma janela. A conversa de outro projeto nunca toma o lugar da desta.
fn atender(escritorio: &Entity<Escritorio>, id: String, esta: &WeakEntity<Conversa>, principal: &WeakEntity<Principal>, cx: &mut App) {
    let agentes = escritorio.read(cx).snapshot.agents.clone();
    if ir_para(&id, &agentes, cx) || esta.upgrade().is_some_and(|c| trocar_de_aba(&c, &id, &agentes, cx)) {
        return;
    }
    // a principal de agora: a que abriu esta janela pode ter fechado e aberto de novo (o app na bandeja)
    let atendeu = crate::janela_principal::aberta(cx).is_some_and(|(_, p)| p.update(cx, |p, cx| p.atender_de_fora(id.clone(), cx)).is_ok());
    if !atendeu && !ir_para_a_aba(&id, &agentes, cx) {
        abrir(escritorio.clone(), id, Fora::Extra, 40., principal.clone(), cx);
    }
}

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
                Some(n) => trf!("Terminal de {n} · Office", n),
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
    vigiar_saida(cx);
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
        crate::marca::icone_da_janela(window);
        let conversa = cx.new(|cx| {
            let mut c = Conversa::nova();
            c.fora = Some(fora);
            c.ligar_escritorio(escritorio.clone(), cx);
            c.ao_fechar = Some(Box::new(|window, _| window.remove_window()));
            let p = principal.clone();
            c.ao_outra_janela = Some(std::rc::Rc::new(move |id, cx| {
                let _ = p.update(cx, |p, cx| p.abrir_outra_janela(id, cx));
            }));
            let (esc, esta, p) = (escritorio.clone(), cx.weak_entity(), principal.clone());
            c.ao_atender = Some(std::rc::Rc::new(move |id, cx| atender(&esc, id, &esta, &p, cx)));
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
            // a janela fechada leva os terminais comuns dela (as sessões do Claude continuam)
            cx.on_release(|c: &mut Conversa, cx| c.encerrar_shells_da_janela(cx)).detach();
            c.seguir(agente.clone(), cx);
            c
        });
        conversa_fraca = Some(conversa.downgrade());
        let foco = cx.focus_handle();
        window.focus(&foco, cx);
        cx.new(|_| JanelaConversa { conversa, foco, no_lugar: !hypr, titulo: String::new() })
    })
    .ok()?;
    let conversa_fraca = conversa_fraca?;
    let abertas = &mut cx.default_global::<Janelas>().abertas;
    abertas.retain(|(_, c)| c.upgrade().is_some());
    abertas.push((handle, conversa_fraca.clone()));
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
    Some((handle, conversa_fraca))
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
