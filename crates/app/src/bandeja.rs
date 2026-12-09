//! O ícone do Crew na bandeja do sistema (StatusNotifierItem, pelo D-Bus da sessão; só no Linux). O clique traz a
//! janela; o menu fecha o Crew deixando as sessões rodando (elas ficam nos guardiões e voltam quando ele abre de novo) ou
//! fecha tudo, encerrando antes as sessões e os terminais abertos por ele. Sem uma barra que mostre a bandeja, o app
//! segue sem o ícone; se a barra reinicia, o ícone volta sozinho.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, App, Entity};
use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;

use crate::escritorio::Escritorio;

/// O id do ícone (é por ele que a barra do Omarchy guarda o ícone fixado ou escondido).
const ID: &str = "escritorio-rs";

/// O que o ícone pede ao app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pedido {
    Abrir,
    Fechar,
    FecharTudo,
}

/// Quantos terminais abertos por este app ainda rodam: sessões do Claude e os terminais comuns que uma versão anterior
/// (que os tinha) deixou rodando. Estes só aparecem aqui, e "Fechar e encerrar" os encerra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Abertas {
    sessoes: usize,
    terminais: usize,
}

impl Abertas {
    fn de(s: &sessoes::Sessoes) -> Abertas {
        let mut a = Abertas::default();
        for p in s.listar().into_iter().filter(|p| p.exited_at.is_none()) {
            if p.shell {
                a.terminais += 1;
            } else {
                a.sessoes += 1;
            }
        }
        a
    }

    fn nenhuma(self) -> bool {
        self.sessoes + self.terminais == 0
    }
}

/// "2 sessões e 1 terminal abertos" (a linha de cima do menu e a dica do ícone).
fn resumo(a: Abertas) -> String {
    match (a.sessoes, a.terminais) {
        (0, 0) => tr!("Nenhuma sessão aberta").into(),
        (s, 0) => trn!(s, "{n} sessão aberta", "{n} sessões abertas"),
        (0, t) => trn!(t, "{n} terminal aberto", "{n} terminais abertos"),
        (s, t) => trf!("{sessoes} e {terminais} abertos", sessoes = trn!(s, "{n} sessão", "{n} sessões"), terminais = trn!(t, "{n} terminal", "{n} terminais")),
    }
}

/// Os dois jeitos de fechar, com o que fica rodando ou é encerrado: a sessão, as sessões, o terminal, os terminais ou
/// tudo.
fn fechar(a: Abertas) -> (&'static str, &'static str) {
    match (a.sessoes, a.terminais) {
        (1, 0) => (tr!("Fechar e deixar a sessão rodando"), tr!("Fechar e encerrar a sessão")),
        (_, 0) => (tr!("Fechar e deixar as sessões rodando"), tr!("Fechar e encerrar as sessões")),
        (0, 1) => (tr!("Fechar e deixar o terminal rodando"), tr!("Fechar e encerrar o terminal")),
        (0, _) => (tr!("Fechar e deixar os terminais rodando"), tr!("Fechar e encerrar os terminais")),
        _ => (tr!("Fechar e deixar tudo rodando"), tr!("Fechar e encerrar tudo")),
    }
}

/// Uma linha do menu: o texto e o pedido (sem pedido, é só informação, apagada).
#[derive(Debug, PartialEq, Eq)]
enum Linha {
    Item(String, Option<Pedido>),
    Separador,
}

fn linhas(a: Abertas) -> Vec<Linha> {
    let mut v = vec![Linha::Item(tr!("Abrir o Crew").into(), Some(Pedido::Abrir)), Linha::Separador, Linha::Item(resumo(a), None)];
    if a.nenhuma() {
        v.push(Linha::Item(tr!("Fechar o Crew").into(), Some(Pedido::Fechar)));
    } else {
        let (deixar, encerrar) = fechar(a);
        v.push(Linha::Item(deixar.into(), Some(Pedido::Fechar)));
        v.push(Linha::Item(encerrar.into(), Some(Pedido::FecharTudo)));
    }
    v
}

/// O desenho do ícone: o logo (o monitor com o `>_`), em ARGB32 (o formato do StatusNotifierItem), em 32 e 128 px.
fn imagens() -> Vec<ksni::Icon> {
    [&include_bytes!("../assets/brand/logo-mark.png")[..], &include_bytes!("../assets/brand/logo-mark@4x.png")[..]]
        .into_iter()
        .filter_map(|png| {
            let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
            let (w, h) = img.dimensions();
            let data = img.pixels().flat_map(|p| [p.0[3], p.0[0], p.0[1], p.0[2]]).collect();
            Some(ksni::Icon { width: w as i32, height: h as i32, data })
        })
        .collect()
}

struct Icone {
    pedir: async_channel::Sender<Pedido>,
    sessoes: Option<sessoes::Sessoes>,
    abertas: Abertas,
    imagens: Vec<ksni::Icon>,
}

impl Icone {
    fn pedir(&self, p: Pedido) {
        let _ = self.pedir.try_send(p);
    }
}

impl ksni::Tray for Icone {
    fn id(&self) -> String {
        ID.into()
    }

    fn title(&self) -> String {
        "Crew".into()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.imagens.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: "Crew".into(), description: resumo(self.abertas), ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.pedir(Pedido::Abrir);
    }

    fn menu_about_to_show(&mut self) {
        if let Some(s) = &self.sessoes {
            self.abertas = Abertas::de(s);
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        linhas(self.abertas)
            .into_iter()
            .map(|l| match l {
                Linha::Separador => ksni::MenuItem::Separator,
                Linha::Item(label, pedido) => StandardItem {
                    label,
                    enabled: pedido.is_some(),
                    activate: Box::new(move |t: &mut Icone| {
                        if let Some(p) = pedido {
                            t.pedir(p);
                        }
                    }),
                    ..Default::default()
                }
                .into(),
            })
            .collect()
    }

    // a barra saiu (reiniciou, por exemplo): continua esperando por ela, e o ícone volta quando ela volta
    fn watcher_offline(&self, _motivo: ksni::OfflineReason) -> bool {
        true
    }
}

/// Põe o ícone na bandeja e atende o que ele pede. `principal` é a janela principal (reaberta se tiver sido fechada).
pub fn ligar(escritorio: Entity<Escritorio>, principal: AnyWindowHandle, cx: &mut App) {
    let (pedir, pedidos) = async_channel::unbounded();
    let sessoes = escritorio.read(cx).sessoes();
    let icone = Icone { pedir, sessoes: sessoes.clone(), abertas: sessoes.as_ref().map(Abertas::de).unwrap_or_default(), imagens: imagens() };
    // o D-Bus fica numa thread própria (a da ksni); esta só o liga e depois mantém a contagem do menu em dia
    let _ = std::thread::Builder::new().name("bandeja".into()).spawn(move || {
        let Ok(icone) = icone.assume_sni_available(true).spawn() else { return };
        let Some(s) = sessoes else { return };
        let mut antes = Abertas::de(&s);
        while !icone.is_closed() {
            std::thread::sleep(Duration::from_secs(2));
            let agora = Abertas::de(&s);
            if agora != antes {
                antes = agora;
                icone.update(|i| i.abertas = agora);
            }
        }
    });
    cx.spawn(async move |cx| {
        let mut principal = principal;
        while let Ok(p) = pedidos.recv().await {
            cx.update(|cx| match p {
                Pedido::Abrir => abrir(&mut principal, &escritorio, cx),
                Pedido::Fechar => cx.quit(),
                Pedido::FecharTudo => fechar_tudo(&escritorio, cx),
            });
        }
    })
    .detach();
}

/// Traz a janela principal (no Hyprland, pelo foco dele: o pedido de ativação do Wayland só a marcaria como urgente);
/// se ela foi fechada com outra janela do app aberta, abre de novo.
fn abrir(principal: &mut AnyWindowHandle, escritorio: &Entity<Escritorio>, cx: &mut App) {
    let viva = principal.update(cx, |_, _, _| ()).is_ok();
    if !viva {
        if let Some(nova) = crate::abrir_principal(escritorio.clone(), cx) {
            *principal = nova;
        }
        return;
    }
    let janela = *principal;
    cx.spawn(async move |cx| {
        let focou = crate::hypr::no_hyprland() && cx.background_executor().spawn(async { crate::hypr::focar_principal() }).await;
        if !focou {
            cx.update(|cx| {
                let _ = janela.update(cx, |_, w, _| w.activate_window());
            });
        }
    })
    .detach();
}

/// Encerra as sessões e os terminais abertos por este app, espera eles saírem (até 5 s) e fecha o app.
fn fechar_tudo(escritorio: &Entity<Escritorio>, cx: &mut App) {
    let Some(s) = escritorio.read(cx).sessoes() else {
        cx.quit();
        return;
    };
    let (feito, fim) = mpsc::channel();
    let _ = std::thread::Builder::new().name("fechar-tudo".into()).spawn(move || {
        encerrar_todas(&s);
        let _ = feito.send(());
    });
    cx.spawn(async move |cx| {
        let _ = cx.background_executor().spawn(async move { fim.recv() }).await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

fn encerrar_todas(s: &sessoes::Sessoes) {
    let vivas: Vec<String> = s.listar().into_iter().filter(|p| p.exited_at.is_none()).map(|p| p.id).collect();
    for id in &vivas {
        let _ = s.fechar(id);
    }
    let prazo = Instant::now() + Duration::from_secs(5);
    while Instant::now() < prazo && s.listar().iter().any(|p| p.exited_at.is_none() && vivas.contains(&p.id)) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn textos(a: Abertas) -> Vec<String> {
        linhas(a)
            .into_iter()
            .map(|l| match l {
                Linha::Separador => "—".to_string(),
                Linha::Item(t, None) => format!("({t})"),
                Linha::Item(t, Some(_)) => t,
            })
            .collect()
    }

    #[test]
    fn sem_nada_aberto_so_fecha() {
        assert_eq!(textos(Abertas::default()), ["Abrir o Crew", "—", "(Nenhuma sessão aberta)", "Fechar o Crew"]);
    }

    #[test]
    fn os_dois_jeitos_de_fechar_dizem_o_que_fica_rodando() {
        let a = |sessoes, terminais| Abertas { sessoes, terminais };
        assert_eq!(textos(a(1, 0))[2..], ["(1 sessão aberta)", "Fechar e deixar a sessão rodando", "Fechar e encerrar a sessão"]);
        assert_eq!(textos(a(3, 0))[2..], ["(3 sessões abertas)", "Fechar e deixar as sessões rodando", "Fechar e encerrar as sessões"]);
        assert_eq!(textos(a(0, 1))[2..], ["(1 terminal aberto)", "Fechar e deixar o terminal rodando", "Fechar e encerrar o terminal"]);
        assert_eq!(textos(a(0, 2))[2..], ["(2 terminais abertos)", "Fechar e deixar os terminais rodando", "Fechar e encerrar os terminais"]);
        assert_eq!(textos(a(2, 1))[2..], ["(2 sessões e 1 terminal abertos)", "Fechar e deixar tudo rodando", "Fechar e encerrar tudo"]);
    }

    #[test]
    fn os_pedidos_de_cada_linha() {
        let pedidos: Vec<Option<Pedido>> = linhas(Abertas { sessoes: 1, terminais: 0 })
            .into_iter()
            .filter_map(|l| match l {
                Linha::Item(_, p) => Some(p),
                Linha::Separador => None,
            })
            .collect();
        assert_eq!(pedidos, [Some(Pedido::Abrir), None, Some(Pedido::Fechar), Some(Pedido::FecharTudo)]);
    }

    #[test]
    fn o_desenho_vira_argb_nos_dois_tamanhos() {
        let v = imagens();
        assert_eq!(v.iter().map(|i| (i.width, i.height)).collect::<Vec<_>>(), [(32, 32), (128, 128)]);
        for i in &v {
            assert_eq!(i.data.len(), (i.width * i.height * 4) as usize);
        }
        // o canto do logo é arredondado (transparente) e o meio, opaco
        let i = &v[0];
        assert_eq!(i.data[0], 0);
        let meio = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(i.data[meio], 255);
    }
}
