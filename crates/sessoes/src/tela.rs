//! Tela de um terminal fora da interface (port de `pty/screen.ts`, que usava o `@xterm/headless` + `addon-serialize`):
//! recebe a saída e devolve, para quem conecta depois (o app que reabriu, ou outra aba), uma sequência que reconstrói a
//! tela atual com a rolagem e os modos que o programa ligou (colagem entre colchetes, teclas de aplicação, mouse, foco,
//! teclado do kitty, tela alternativa). Sem eles, a reprodução da saída bruta perderia esses modos: colar várias
//! linhas viraria vários prompts.
//!
//! Por dentro é o `alacritty_terminal` (o mesmo da interface), sem responder a perguntas do programa (quem responde é
//! o terminal da interface).

use std::fmt::Write as _;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, Row};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Processor, StdSyncHandler, Timeout};
use grade::Grade;

/// Linhas de rolagem guardadas por terminal (as mesmas do app original).
pub const ROLAGEM: usize = 5_000;

struct Tamanho {
    cols: usize,
    linhas: usize,
}

impl Dimensions for Tamanho {
    fn total_lines(&self) -> usize {
        self.linhas
    }
    fn screen_lines(&self) -> usize {
        self.linhas
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// Atributos de uma célula que mudam o SGR.
#[derive(Clone, PartialEq)]
struct Estilo {
    fg: Color,
    bg: Color,
    flags: Flags,
    sublinhado: Option<Color>,
}

const FLAGS_DE_ESTILO: Flags = Flags::BOLD
    .union(Flags::DIM)
    .union(Flags::ITALIC)
    .union(Flags::ALL_UNDERLINES)
    .union(Flags::INVERSE)
    .union(Flags::HIDDEN)
    .union(Flags::STRIKEOUT);

impl Estilo {
    fn padrao() -> Self {
        Estilo { fg: Color::Named(NamedColor::Foreground), bg: Color::Named(NamedColor::Background), flags: Flags::empty(), sublinhado: None }
    }

    fn de(c: &Cell) -> Self {
        Estilo { fg: c.fg, bg: c.bg, flags: c.flags & FLAGS_DE_ESTILO, sublinhado: c.underline_color() }
    }

    /// `ESC [ 0 ; ... m` com tudo deste estilo.
    fn sgr(&self, out: &mut String) {
        out.push_str("\x1b[0");
        let f = self.flags;
        if f.contains(Flags::BOLD) {
            out.push_str(";1");
        }
        if f.contains(Flags::DIM) {
            out.push_str(";2");
        }
        if f.contains(Flags::ITALIC) {
            out.push_str(";3");
        }
        if f.contains(Flags::DOUBLE_UNDERLINE) {
            out.push_str(";4:2");
        } else if f.contains(Flags::UNDERCURL) {
            out.push_str(";4:3");
        } else if f.contains(Flags::DOTTED_UNDERLINE) {
            out.push_str(";4:4");
        } else if f.contains(Flags::DASHED_UNDERLINE) {
            out.push_str(";4:5");
        } else if f.contains(Flags::UNDERLINE) {
            out.push_str(";4");
        }
        if f.contains(Flags::INVERSE) {
            out.push_str(";7");
        }
        if f.contains(Flags::HIDDEN) {
            out.push_str(";8");
        }
        if f.contains(Flags::STRIKEOUT) {
            out.push_str(";9");
        }
        cor(out, self.fg, 30, 90, 38);
        cor(out, self.bg, 40, 100, 48);
        if let Some(c) = self.sublinhado {
            match c {
                Color::Spec(rgb) => {
                    let _ = write!(out, ";58;2;{};{};{}", rgb.r, rgb.g, rgb.b);
                }
                Color::Indexed(i) => {
                    let _ = write!(out, ";58;5;{i}");
                }
                Color::Named(n) => {
                    if let Some(i) = indice_basico(n) {
                        let _ = write!(out, ";58;5;{i}");
                    }
                }
            }
        }
        out.push('m');
    }
}

/// Posição 0-15 de uma cor com nome (as "dim" voltam à cor base: o DIM vai nos atributos).
fn indice_basico(n: NamedColor) -> Option<u8> {
    use NamedColor as N;
    let i = n as usize;
    if i < 16 {
        return Some(i as u8);
    }
    Some(match n {
        N::DimBlack => 0,
        N::DimRed => 1,
        N::DimGreen => 2,
        N::DimYellow => 3,
        N::DimBlue => 4,
        N::DimMagenta => 5,
        N::DimCyan => 6,
        N::DimWhite => 7,
        _ => return None,
    })
}

fn cor(out: &mut String, c: Color, base: u8, brilhante: u8, estendida: u8) {
    match c {
        Color::Named(n) => {
            if let Some(i) = indice_basico(n) {
                let codigo = if i < 8 { base + i } else { brilhante + i - 8 };
                let _ = write!(out, ";{codigo}");
            }
        }
        Color::Indexed(i) => {
            let _ = write!(out, ";{estendida};5;{i}");
        }
        Color::Spec(rgb) => {
            let _ = write!(out, ";{estendida};2;{};{};{}", rgb.r, rgb.g, rgb.b);
        }
    }
}

/// Célula que não precisa ser escrita no fim de uma linha (espaço sem fundo nem enfeite).
fn em_branco(c: &Cell) -> bool {
    (c.c == ' ' || c.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER))
        && c.bg == Color::Named(NamedColor::Background)
        && !c.flags.intersects(Flags::INVERSE | Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
        && c.zerowidth().is_none_or(|z| z.is_empty())
}

pub struct Tela {
    term: Term<VoidListener>,
    parser: Processor<StdSyncHandler>,
}

impl Tela {
    pub fn nova(cols: u16, rows: u16) -> Tela {
        let config = Config { scrolling_history: ROLAGEM, kitty_keyboard: true, ..Config::default() };
        let tamanho = Tamanho { cols: cols.max(2) as usize, linhas: rows.max(1) as usize };
        Tela { term: Term::new(config, &tamanho, VoidListener), parser: Processor::new() }
    }

    pub fn escrever(&mut self, dados: &[u8]) {
        // atualização sincronizada que passou do prazo: o que ficou guardado entra antes do que chegou agora
        let sync = self.parser.sync_timeout();
        if sync.sync_timeout().is_some() && !sync.pending_timeout() {
            self.parser.stop_sync(&mut Grade(&mut self.term));
        }
        // pelo meio da `Grade`: o ⚠️ com duas colunas, a mesma grade do terminal da interface
        self.parser.advance(&mut Grade(&mut self.term), dados);
    }

    pub fn redimensionar(&mut self, cols: u16, rows: u16) {
        self.term.resize(Tamanho { cols: cols.max(2) as usize, linhas: rows.max(1) as usize });
    }

    pub fn colunas(&self) -> usize {
        self.term.columns()
    }

    pub fn linhas(&self) -> usize {
        self.term.screen_lines()
    }

    /// A sequência que reconstrói esta tela num terminal novo do mesmo tamanho.
    pub fn serializar(&mut self) -> String {
        // Atualização sincronizada pela metade (o programa abriu e ainda não fechou): o que já chegou entra agora. O
        // resto chega depois, como saída comum, na mesma ordem.
        if self.parser.sync_timeout().sync_timeout().is_some() {
            self.parser.stop_sync(&mut Grade(&mut self.term));
        }
        let mut out = String::new();
        let modo = *self.term.mode();
        let grid = self.term.grid();
        if modo.contains(TermMode::ALT_SCREEN) {
            // A tela principal fica escondida atrás da alternativa e o alacritty não a expõe: vai só a alternativa.
            out.push_str("\x1b[?1049h\x1b[H\x1b[2J");
        }
        let cols = grid.columns();
        let topo = grid.topmost_line().0;
        let fundo = grid.bottommost_line().0;
        let mut atual = Estilo::padrao();
        let mut quebrou = false;
        for l in topo..=fundo {
            if l > topo && !quebrou {
                out.push_str("\r\n");
            }
            let row = &grid[Line(l)];
            quebrou = self.linha(row, cols, &mut atual, &mut out);
        }
        if atual != Estilo::padrao() {
            out.push_str("\x1b[0m");
        }
        let cursor = &grid.cursor;
        let _ = write!(out, "\x1b[{};{}H", cursor.point.line.0 + 1, cursor.point.column.0 + 1);
        let modelo = Estilo::de(&cursor.template);
        if modelo != Estilo::padrao() {
            modelo.sgr(&mut out);
        }
        modos(&self.term, modo, &mut out);
        out
    }

    /// Escreve uma linha; devolve se ela continua na seguinte (quebra automática).
    fn linha(&self, row: &Row<Cell>, cols: usize, atual: &mut Estilo, out: &mut String) -> bool {
        let quebra = row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
        let mut fim = cols;
        if !quebra {
            while fim > 0 && em_branco(&row[Column(fim - 1)]) {
                fim -= 1;
            }
        }
        for col in 0..fim {
            let c = &row[Column(col)];
            if c.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let e = Estilo::de(c);
            if e != *atual {
                e.sgr(out);
                *atual = e;
            }
            out.push(c.c);
            if let Some(z) = c.zerowidth() {
                out.extend(z.iter());
            }
        }
        quebra
    }
}

/// Os modos que o programa ligou (e os padrões que desligou), como o `addon-serialize` faz, mais os que o alacritty sabe.
fn modos(term: &Term<VoidListener>, modo: TermMode, out: &mut String) {
    let liga = |m: TermMode, seq: &str, out: &mut String| {
        if modo.contains(m) {
            out.push_str(seq);
        }
    };
    liga(TermMode::APP_CURSOR, "\x1b[?1h", out);
    liga(TermMode::APP_KEYPAD, "\x1b=", out);
    liga(TermMode::BRACKETED_PASTE, "\x1b[?2004h", out);
    liga(TermMode::INSERT, "\x1b[4h", out);
    liga(TermMode::LINE_FEED_NEW_LINE, "\x1b[20h", out);
    liga(TermMode::FOCUS_IN_OUT, "\x1b[?1004h", out);
    liga(TermMode::MOUSE_REPORT_CLICK, "\x1b[?1000h", out);
    liga(TermMode::MOUSE_DRAG, "\x1b[?1002h", out);
    liga(TermMode::MOUSE_MOTION, "\x1b[?1003h", out);
    liga(TermMode::UTF8_MOUSE, "\x1b[?1005h", out);
    liga(TermMode::SGR_MOUSE, "\x1b[?1006h", out);
    if !modo.contains(TermMode::LINE_WRAP) {
        out.push_str("\x1b[?7l");
    }
    if !modo.contains(TermMode::ALTERNATE_SCROLL) {
        out.push_str("\x1b[?1007l");
    }
    if !modo.contains(TermMode::SHOW_CURSOR) {
        out.push_str("\x1b[?25l");
    }
    let teclado = (modo & TermMode::KITTY_KEYBOARD_PROTOCOL).bits() >> TermMode::DISAMBIGUATE_ESC_CODES.bits().trailing_zeros();
    if teclado != 0 {
        let _ = write!(out, "\x1b[>{teclado}u");
    }
    let estilo = term.cursor_style();
    if estilo != Config::default().default_cursor_style {
        let base = match estilo.shape {
            CursorShape::Block | CursorShape::HollowBlock | CursorShape::Hidden => 1,
            CursorShape::Underline => 3,
            CursorShape::Beam => 5,
        };
        let _ = write!(out, "\x1b[{} q", if estilo.blinking { base } else { base + 1 });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O texto visível de uma tela (para comparar duas telas).
    fn texto(t: &Tela) -> Vec<String> {
        let g = t.term.grid();
        (g.topmost_line().0..=g.bottommost_line().0)
            .map(|l| {
                let row = &g[Line(l)];
                let s: String = (0..g.columns()).map(|c| row[Column(c)].c).collect();
                s.trim_end().to_string()
            })
            .collect()
    }

    fn copia(t: &mut Tela) -> Tela {
        let mut nova = Tela::nova(t.colunas() as u16, t.linhas() as u16);
        let s = t.serializar();
        nova.escrever(s.as_bytes());
        nova
    }

    #[test]
    fn reconstroi_texto_cores_cursor_e_rolagem() {
        let mut t = Tela::nova(20, 5);
        for i in 0..12 {
            t.escrever(format!("linha {i}\r\n").as_bytes());
        }
        t.escrever(b"\x1b[31;1mvermelho\x1b[0m e \x1b[38;2;1;2;3mrgb\x1b[0m");
        let mut n = copia(&mut t);
        assert_eq!(texto(&n), texto(&t));
        assert_eq!(n.term.grid().cursor.point, t.term.grid().cursor.point);
        assert_eq!(n.term.grid().history_size(), t.term.grid().history_size());
        let c = &n.term.grid()[Line(4)][Column(0)];
        assert_eq!(c.fg, Color::Named(NamedColor::Red));
        assert!(c.flags.contains(Flags::BOLD));
        // de novo, da cópia: igual
        let n2 = copia(&mut n);
        assert_eq!(texto(&n2), texto(&t));
    }

    #[test]
    fn linha_quebrada_e_caractere_largo() {
        let mut t = Tela::nova(10, 4);
        t.escrever("0123456789abc\r\n".as_bytes());
        t.escrever("ação 😀 漢字漢字漢".as_bytes());
        let n = copia(&mut t);
        assert_eq!(texto(&n), texto(&t));
        assert_eq!(n.term.grid().cursor.point, t.term.grid().cursor.point);
    }

    #[test]
    fn aviso_com_seletor_e_posicao_absoluta_na_mesma_linha() {
        // o ⚠️ ocupa duas colunas aqui também: o que o programa põe depois numa coluna fixa volta no mesmo lugar
        let mut t = Tela::nova(20, 4);
        t.escrever("⚠\u{FE0F} ok\x1b[12Gfim\r\n✔\u{FE0F}x".as_bytes());
        assert_eq!(t.term.grid()[Line(0)][Column(3)].c, 'o');
        assert!(t.term.grid()[Line(0)][Column(0)].flags.contains(Flags::WIDE_CHAR));
        let n = copia(&mut t);
        assert_eq!(texto(&n), texto(&t));
        assert_eq!(n.term.grid()[Line(0)][Column(11)].c, 'f');
        assert_eq!(n.term.grid().cursor.point, t.term.grid().cursor.point);
    }

    #[test]
    fn modos_ligados_voltam() {
        let mut t = Tela::nova(40, 10);
        t.escrever(b"\x1b[?2004h\x1b[?1h\x1b[?1004h\x1b[?1000h\x1b[?1006h\x1b[>1u\x1b[?25lprompt> ");
        let n = copia(&mut t);
        let m = *n.term.mode();
        for esperado in [TermMode::BRACKETED_PASTE, TermMode::APP_CURSOR, TermMode::FOCUS_IN_OUT, TermMode::MOUSE_REPORT_CLICK, TermMode::SGR_MOUSE, TermMode::DISAMBIGUATE_ESC_CODES] {
            assert!(m.contains(esperado), "{esperado:?}");
        }
        assert!(!m.contains(TermMode::SHOW_CURSOR));
        assert_eq!(texto(&n), texto(&t));
    }

    #[test]
    fn tela_alternativa() {
        let mut t = Tela::nova(20, 5);
        t.escrever(b"shell$ vim\r\n\x1b[?1049h\x1b[Hdentro do vim");
        let n = copia(&mut t);
        assert!(n.term.mode().contains(TermMode::ALT_SCREEN));
        assert_eq!(texto(&n), texto(&t));
    }

    #[test]
    fn atualizacao_sincronizada_pela_metade() {
        let mut t = Tela::nova(20, 5);
        t.escrever(b"antes\r\n\x1b[?2026hdurante");
        let mut n = copia(&mut t);
        assert_eq!(texto(&n)[1], "durante");
        // o resto da atualização chega depois, como saída comum
        n.escrever(b" e fim\x1b[?2026l");
        assert_eq!(texto(&n)[1], "durante e fim");
    }
}
