//! Escritório em Rust: a barra lateral com os agentes do Claude Code, a IDE e os terminais, num app só (GPUI).

mod ajuda;
mod avatar;
mod avisos;
mod bandeja;
mod configuracoes;
mod ditado;
mod conversa;
mod dica;
mod escritorio;
mod fontes;
mod gaveta;
mod hypr;
mod ide;
mod janela_conversa;
mod janela_movel;
mod links_ui;
mod markdown;
mod menu;
mod meu_dia;
mod modelo;
mod nativo_ui;
mod personagem;
mod plugins;
mod novo_agente;
mod preferencias;
mod principal;
mod selecao;
mod tarefas;
mod tema;
mod terminal_ui;

use gpui::{px, size, AnyWindowHandle, App, AppContext, Bounds, Entity, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions};

/// Mensagens da GPUI e do wgpu no stderr, só com `ESCRITORIO_RS_LOG` (error, warn, info, debug ou trace): para
/// entender uma janela que não desenha numa máquina diferente.
struct Registro(log::LevelFilter);

impl log::Log for Registro {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= self.0
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{} {}] {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

fn ligar_registro() {
    let Ok(nivel) = std::env::var("ESCRITORIO_RS_LOG") else { return };
    let filtro = nivel.trim().parse().unwrap_or(log::LevelFilter::Warn);
    if log::set_boxed_logger(Box::new(Registro(filtro))).is_ok() {
        log::set_max_level(filtro);
    }
}

fn main() {
    // o modo guardião (o processo que segura um terminal vivo) vem antes de tudo: antes de qualquer thread ou da GPUI
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "guardiao") {
        sessoes::guardiao::rodar(&args[2..]);
    }
    ligar_registro();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        // os textos dos componentes (busca no editor, linhas recolhidas do diff) em português
        gpui_kit::component::set_locale("pt-BR");
        terminal::registrar_teclas(cx);
        fontes::carregar(cx);
        cx.set_global(preferencias::Preferencias::carregar());
        tema::carregar(cx);
        let escritorio = escritorio::Escritorio::novo(cx);
        let janela = abrir_principal(escritorio.clone(), cx).expect("abrir a janela");
        bandeja::ligar(escritorio, janela, cx);
    });
}

/// A janela principal (na abertura do app e, pela bandeja, de novo se ela foi fechada com outra janela aberta).
pub(crate) fn abrir_principal(escritorio: Entity<escritorio::Escritorio>, cx: &mut App) -> Option<AnyWindowHandle> {
    let tamanho = size(px(1600.), px(1000.));
    let opcoes = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, tamanho, cx))),
        titlebar: Some(TitlebarOptions { title: Some("Escritório".into()), ..Default::default() }),
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("escritorio-rs".into()),
        ..Default::default()
    };
    gpui_kit::open_window(opcoes, cx, move |window, cx| cx.new(|cx| principal::Principal::novo(escritorio, window, cx))).ok().map(|(janela, _)| janela)
}
