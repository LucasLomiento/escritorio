//! A janela principal vista do app: qual está aberta, para a bandeja, um segundo Office aberto pelo menu e o clique numa
//! notificação a trazerem para a frente (ou a abrirem de novo, se foi fechada); e o que o app faz com ela fechada (no
//! Linux, ele continua na bandeja): o sino, o estalo e as notificações do sistema dos agentes continuam.

use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedReceiver;
use futures::StreamExt;
use gpui::{AnyWindowHandle, App, Entity, Global, WeakEntity};
use nucleo::tipos::{AgentInfo, Notice, NoticeLevel};

use crate::avisos::{Agendador, Som};
use crate::escritorio::{AvisosNovos, Escritorio};
use crate::notificacoes::{Clique, Limite, Pedido};
use crate::preferencias::Preferencias;
use crate::principal::Principal;

/// A janela principal mais recente (cada uma se registra ao abrir).
struct Atual(AnyWindowHandle, WeakEntity<Principal>);

impl Global for Atual {}

pub fn registrar(janela: AnyWindowHandle, vista: WeakEntity<Principal>, cx: &mut App) {
    cx.set_global(Atual(janela, vista));
}

/// A janela principal, se está aberta.
pub fn aberta(cx: &App) -> Option<(AnyWindowHandle, WeakEntity<Principal>)> {
    let Atual(janela, vista) = cx.try_global::<Atual>()?;
    let viva = cx.windows().iter().any(|w| w.window_id() == janela.window_id()) && vista.upgrade().is_some();
    viva.then(|| (*janela, vista.clone()))
}

/// Traz a janela principal para a frente (no Hyprland, pelo foco dele: o pedido de ativação do Wayland só a marcaria
/// como urgente) ou, se ela foi fechada, abre de novo.
pub fn trazer(escritorio: &Entity<Escritorio>, cx: &mut App) -> Option<WeakEntity<Principal>> {
    if let Some((janela, vista)) = aberta(cx) {
        cx.spawn(async move |cx| {
            let focou = crate::hypr::no_hyprland() && cx.background_executor().spawn(async { crate::hypr::focar_principal() }).await;
            if !focou {
                cx.update(|cx| {
                    let _ = janela.update(cx, |_, w, _| w.activate_window());
                });
            }
        })
        .detach();
        return Some(vista);
    }
    crate::abrir_principal(escritorio.clone(), cx)?;
    aberta(cx).map(|(_, vista)| vista)
}

/// Na abertura do app: o clique nas notificações e os avisos com a janela principal fechada.
pub fn ligar(escritorio: &Entity<Escritorio>, cx: &mut App) {
    if let Some(cliques) = crate::notificacoes::cliques() {
        atender_cliques(escritorio.clone(), cliques, cx);
    }
    // com a janela aberta, quem cuida dos avisos é ela (os cartões, o som e a notificação)
    let mut agendador = Agendador::default();
    let mut limite = Limite::default();
    cx.subscribe(escritorio, move |esc, ev: &AvisosNovos, cx| {
        if aberta(cx).is_some() {
            return;
        }
        let prefs = Preferencias::global(cx).clone();
        soar_e_notificar(&ev.0, &esc.read(cx).snapshot.agents, &prefs, &mut agendador, &mut limite, prefs.notificacoes, Instant::now());
    })
    .detach();
}

/// O clique leva à janela da própria conversa: a que já a mostra (na área de trabalho em que ela está) ou, com o
/// terminal separado ligado, a que a tem numa aba ou uma nova. `false`: a conversa não tem janela, e quem a mostra é a
/// principal.
fn na_janela_da_conversa(esc: &Entity<Escritorio>, clique: &Clique, cx: &mut App) -> bool {
    let agentes = esc.read(cx).snapshot.agents.clone();
    let Some(id) = crate::notificacoes::resolver(clique, &agentes) else { return false };
    if crate::janela_conversa::ir_para(&id, &agentes, cx) {
        return true;
    }
    match aberta(cx) {
        Some((_, vista)) => vista.update(cx, |p, cx| p.abrir_na_janela_dela(&id, cx)).unwrap_or(false),
        // o app na bandeja: a aba de uma janela aberta basta, sem abrir a principal de novo
        None => crate::principal::fechou_com_o_terminal_separado(cx) && crate::janela_conversa::ir_para_a_aba(&id, &agentes, cx),
    }
}

/// Para onde o clique vai: `None` se a janela da conversa já resolveu; senão a principal, trazida para a frente.
fn receber_clique(esc: &Entity<Escritorio>, clique: &Clique, cx: &mut App) -> Option<WeakEntity<Principal>> {
    if na_janela_da_conversa(esc, clique, cx) {
        return None;
    }
    trazer(esc, cx)
}

/// O clique numa notificação: a janela da conversa vem para a frente; sem uma, a principal vem (ou abre de novo) e o
/// agente aparece; se ele ainda não apareceu, tenta de novo por até 15 s (um clique mais novo toma o lugar).
pub(crate) fn atender_cliques(esc: Entity<Escritorio>, mut cliques: UnboundedReceiver<Clique>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut proximo = cliques.next().await;
        while let Some(mut clique) = proximo.take() {
            log::info!("clique na notificação: {clique:?}");
            let mut vista = cx.update(|cx| receber_clique(&esc, &clique, cx));
            for _ in 0..30 {
                let pronto = vista.as_ref().is_none_or(|v| v.update(cx, |p: &mut Principal, cx| p.abrir_pela_notificacao(&clique, cx)).unwrap_or(true));
                if pronto {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(500)).await;
                if let Ok(novo) = cliques.try_recv() {
                    clique = novo;
                    vista = cx.update(|cx| receber_clique(&esc, &clique, cx));
                }
            }
            proximo = cliques.next().await;
        }
    })
    .detach();
}

/// O sino (alguém precisa de você) e o estalo (respondeu, concluiu) dos avisos e, com `notificar`, as notificações do
/// sistema que passam do limite ("precisa de você" e "concluiu"). Devolve as notificações mostradas.
pub fn soar_e_notificar(avisos: &[Notice], agentes: &[AgentInfo], prefs: &Preferencias, agendador: &mut Agendador, limite: &mut Limite, notificar: bool, agora: Instant) -> Vec<Pedido> {
    for n in avisos {
        let som = match n.level {
            NoticeLevel::Alert => Some(Som::Sino),
            NoticeLevel::Success => Some(Som::Estalo),
            _ => None,
        };
        if let Some(som) = som
            && let Some(g) = agendador.decidir(prefs.sons, prefs.volume, agora)
        {
            crate::avisos::tocar(som, g);
        }
    }
    if !notificar {
        return Vec::new();
    }
    let pedidos = avisos.iter().filter_map(|n| crate::notificacoes::pedido(n, n.agent_id.as_ref().and_then(|id| agentes.iter().find(|a| &a.id == id)))).collect();
    let mostradas = limite.filtrar(pedidos, agora);
    for p in &mostradas {
        crate::notificacoes::mostrar(p);
    }
    mostradas
}
