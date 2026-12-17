//! Janela com o terminal alimentado por bytes fixos (cores, estilos, caracteres largos, caixas, linha comprida), para
//! conferir o desenho por foto. Não abre processo nenhum: o que o terminal manda (teclas, tamanho) sai no stdout.
//!
//! ```sh
//! cargo run -p terminal --example demo
//! ```
//!
//! Variáveis (para fotos e testes sem ninguém na frente):
//! - `DEMO_SELECIONAR=1`: simula um arrasto do mouse (seleção) e deixa o mouse em cima (barra de rolagem à vista);
//! - `DEMO_TECLAS=1`: simula algumas teclas (Shift+Enter, Ctrl+C, seta, Alt+B) e imprime o que o terminal mandou;
//! - `DEMO_BUSCA=texto`: abre a busca (Ctrl+F) já procurando o texto;
//! - `DEMO_SEGUNDOS=N`: fecha sozinho depois de N segundos.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::time::Duration;

use gpui::{
    AppContext, Bounds, Context, Entity, IntoElement, KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PlatformInput, Render, Styled, Subscription, Window, WindowBounds,
    WindowOptions, div, point, px, rgb, size,
};
use terminal::{Cores, EventoTerminal, TerminalView};

/// A Lilex que o app embute (o app registra as fontes; aqui o exemplo faz o papel dele).
const LILEX: [&[u8]; 3] = [
    include_bytes!("../../app/assets/fonts/Lilex-Regular.ttf"),
    include_bytes!("../../app/assets/fonts/Lilex-Bold.ttf"),
    include_bytes!("../../app/assets/fonts/Lilex-Italic.ttf"),
];

struct Demo {
    terminal: Entity<TerminalView>,
    _assinatura: Subscription,
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // o respiro do `.ui-pty__body` do app original (10 6 6 16) sobre o fundo da janela
        div().size_full().bg(rgb(0x0c0b0c)).pt(px(10.)).pr(px(6.)).pb(px(6.)).pl(px(16.)).child(self.terminal.clone())
    }
}

fn texto_da_demo() -> String {
    let mut s = String::new();
    for i in 1..=60 {
        let _ = write!(s, "\x1b[2mhistórico {i:02}\x1b[0m\r\n");
    }
    s.push_str("\x1b[1mCrew\x1b[0m · terminal em GPUI sobre o \x1b[3malacritty_terminal\x1b[0m\r\n\r\n");
    s.push_str("16 cores   ");
    for i in 0..8 {
        let _ = write!(s, "\x1b[3{i}m██\x1b[0m");
    }
    s.push(' ');
    for i in 0..8 {
        let _ = write!(s, "\x1b[9{i}m██\x1b[0m");
    }
    s.push_str("   texto: ");
    for (i, nome) in ["preto", "vermelho", "verde", "amarelo", "azul", "magenta", "ciano", "branco"].iter().enumerate() {
        let _ = write!(s, "\x1b[3{i}m{nome}\x1b[0m ");
    }
    s.push_str("\r\n256 cores  ");
    for n in (16..232).step_by(3) {
        let _ = write!(s, "\x1b[48;5;{n}m \x1b[0m");
    }
    for n in 232..256 {
        let _ = write!(s, "\x1b[48;5;{n}m \x1b[0m");
    }
    s.push_str("\r\ntruecolor  ");
    for i in 0..96 {
        let t = i as f32 / 95.0;
        let (r, g, b) = ((255.0 * t) as u8, (120.0 + 100.0 * (1.0 - t)) as u8, (255.0 * (1.0 - t)) as u8);
        let _ = write!(s, "\x1b[48;2;{r};{g};{b}m \x1b[0m");
    }
    s.push_str("\r\nestilos    \x1b[1mnegrito\x1b[0m  \x1b[3mitálico\x1b[0m  \x1b[1;3mnegrito itálico\x1b[0m  \x1b[4msublinhado\x1b[0m  ");
    s.push_str("\x1b[4:3;58;2;195;139;123mondulado\x1b[0m  \x1b[9mriscado\x1b[0m  \x1b[2mapagado\x1b[0m  \x1b[7m inverso \x1b[0m  ");
    s.push_str("\x1b[30;43m fundo \x1b[0m  \x1b[38;2;135;169;176mrgb\x1b[0m\r\n");
    s.push_str("largos     漢字かなカナ 한국어 😀🎉👍 ação ñ ü\r\n");
    s.push_str("régua      ||||||||||||||||||||||||||||||||||| (cada largo ocupa 2 colunas)\r\n");
    s.push_str("seletor    ⚠\u{FE0F}|✔\u{FE0F}|❤\u{FE0F}|ℹ\u{FE0F}|✅|⚠| (com o seletor de emoji, como o Claude conta: 2 colunas)\r\n");
    s.push_str("régua      ||||||||||||| \x1b[20G← a coluna 20 vem por posição fixa\r\n");
    s.push_str("ligaduras  -> => != === <= >= :: www (desligadas, como no xterm.js)\r\n\r\n");
    s.push_str("\x1b[38;2;195;139;123m ▐▛███▜▌\x1b[0m   \x1b[1mClaude Code\x1b[0m v2\r\n");
    s.push_str("\x1b[38;2;195;139;123m▝▜█████▛▘\x1b[0m  Opus · Claude Max\r\n");
    s.push_str("\x1b[38;2;195;139;123m  ▘▘ ▝▝\x1b[0m    \x1b[2m~/Work/escritorio-rs\x1b[0m\r\n\r\n");
    s.push_str("\x1b[2m╭──────────────────────────────────────────────╮\x1b[0m  ┌─┬─┐ ┏━┳━┓ ╔═╗ ░▒▓█ ▁▂▃▄▅▆▇█\r\n");
    s.push_str("\x1b[2m│\x1b[0m > caixa com bordas que se emendam            \x1b[2m│\x1b[0m  ├─┼─┤ ┣━╋━┫ ╚═╝ ┄┄┄ ╌╌╌ ┆┊╎\r\n");
    s.push_str("\x1b[2m╰──────────────────────────────────────────────╯\x1b[0m  └─┴─┘ ┗━┻━┛ ▖▗▘▙▚▛▜▝▞▟\r\n");
    s.push_str("  \x1b[38;2;135;169;176m⎿\x1b[0m  Read \x1b[1msrc/vista.rs\x1b[0m (1100 linhas)  ● ✻ ✔ ✗ ⏺ \u{e0b0} \u{f07b}\r\n\r\n");
    s.push_str("Linha comprida que quebra sozinha no fim da grade: ");
    for i in 0..30 {
        let _ = write!(s, "palavra{i} ");
    }
    s.push_str("\r\n\r\n\x1b[38;2;135;169;176m❯\x1b[0m digite aqui");
    s
}

fn main() {
    let selecionar = std::env::var_os("DEMO_SELECIONAR").is_some();
    let teclas = std::env::var_os("DEMO_TECLAS").is_some();
    let segundos: Option<u64> = std::env::var("DEMO_SEGUNDOS").ok().and_then(|s| s.parse().ok());
    let busca = std::env::var("DEMO_BUSCA").ok();
    gpui_platform::application().run(move |cx| {
        // o tema dos componentes (o campo da busca, Ctrl+F)
        gpui_kit::init(cx);
        if let Err(e) = cx.text_system().add_fonts(LILEX.iter().map(|b| Cow::Borrowed(*b)).collect()) {
            eprintln!("demo: a Lilex não carregou: {e}");
        }
        let opcoes = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size: size(px(1100.), px(720.)) })),
            app_id: Some("terminal-demo".into()),
            ..Default::default()
        };
        cx.open_window(opcoes, move |window, cx| {
            let terminal = cx.new(|cx| TerminalView::new(cx, Cores::do_foot()));
            terminal.update(cx, |t, cx| t.focar(window, cx));
            let t = terminal.clone();
            // depois do primeiro quadro (a grade já com o tamanho da janela), como o app faz ao assinar uma sessão
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                    let _ = cx.update(|_, cx| t.update(cx, |t, cx| t.alimentar(texto_da_demo().as_bytes(), cx)));
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    if selecionar {
                        let _ = cx.update(simular_selecao);
                    }
                    if teclas {
                        let _ = cx.update(simular_teclas);
                    }
                    if let Some(b) = busca.clone() {
                        let t = t.clone();
                        let _ = cx.update(move |window, cx| t.update(cx, |t, cx| t.buscar(&b, window, cx)));
                    }
                    if let Some(s) = segundos {
                        cx.background_executor().timer(Duration::from_secs(s)).await;
                        let _ = cx.update(|_, cx| cx.quit());
                    }
                })
                .detach();
            cx.new(|cx| {
                let assinatura = cx.subscribe(&terminal, |_, _, ev: &EventoTerminal, _| match ev {
                    EventoTerminal::Entrada(s) => println!("entrada {s:?}"),
                    outro => println!("{outro:?}"),
                });
                Demo { terminal, _assinatura: assinatura }
            })
        })
        .expect("abrir a janela");
    });
}

const NADA: Modifiers = Modifiers { control: false, alt: false, shift: false, platform: false, function: false };

/// Arrasta da coluna 11 da linha "estilos" (16ª da tela) até o meio da linha "largos" (17ª) (células de 7 × 20 px a partir de 16, 10).
fn simular_selecao(window: &mut Window, cx: &mut gpui::App) {
    let celula = |col: f32, linha: f32| point(px(16. + 7. * col + 2.), px(10. + 20. * linha + 5.));
    let inicio = celula(11., 16.);
    let fim = celula(30., 17.);
    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: inicio, pressed_button: None, modifiers: NADA }), cx);
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: inicio, modifiers: NADA, click_count: 1, first_mouse: false }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent { position: fim, pressed_button: Some(MouseButton::Left), modifiers: NADA }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: fim, modifiers: NADA, click_count: 1 }),
        cx,
    );
}

fn simular_teclas(window: &mut Window, cx: &mut gpui::App) {
    let tecla = |key: &str, control: bool, alt: bool, shift: bool, key_char: Option<&str>| {
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke { modifiers: Modifiers { control, alt, shift, ..NADA }, key: key.into(), key_char: key_char.map(Into::into) },
            is_held: false,
            prefer_character_input: false,
        })
    };
    for ev in [
        tecla("enter", false, false, true, None),
        tecla("c", true, false, false, None),
        tecla("up", false, false, false, None),
        tecla("b", false, true, false, Some("b")),
        tecla("a", false, false, false, Some("a")),
    ] {
        window.dispatch_event(ev, cx);
    }
}
