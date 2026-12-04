//! O seletor de emoji (U+FE0F) depois de um símbolo que é texto por padrão mas tem versão emoji (⚠ ✔ ❤ ☀ ✏ ⚙ ℹ ▶…): a
//! sequência é uma "apresentação emoji" do Unicode e ocupa duas colunas. É o que o Claude Code conta (o `string-width`
//! do Ink) e o que o `unicode-width` dá para a sequência; o `alacritty_terminal` mede caractere por caractere: o ⚠ fica
//! com uma coluna, o FE0F entra na célula dele sem largura, e tudo o que vem depois na linha sai uma coluna antes de
//! onde o programa pôs (e o desenho fica com o ▲ de texto).
//!
//! A [`Grade`] fica entre o leitor de sequências e o `Term`: repassa tudo e, quando o FE0F chega logo depois de um
//! desses símbolos, escreve o símbolo de novo como caractere largo (`WIDE_CHAR` + `WIDE_CHAR_SPACER`, o mesmo estado de
//! um ✅) pelo próprio `Term`, então a quebra de linha, o modo de inserção e o cursor saem como os de qualquer caractere
//! largo. Como olha a grade e não os bytes, vale com o FE0F em outra leitura, o UTF-8 partido entre leituras e a
//! atualização sincronizada (que o leitor guarda e solta de uma vez); um FE0F dentro de uma sequência (um título) nem
//! chega aqui. O terminal da interface (`crates/terminal`) desenha essa célula com a fonte de emoji; a tela do guardião
//! das sessões (`crates/sessoes`) passa pela mesma grade, então a tela que ele manda ao reconectar sai igual.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::Column;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::cursor_icon::CursorIcon;
use alacritty_terminal::vte::ansi::{
    Attr, CharsetIndex, ClearMode, CursorShape, CursorStyle, Handler, Hyperlink, KeyboardModes,
    KeyboardModesApplyBehavior, LineClearMode, Mode, ModifyOtherKeys, PrivateMode, Rgb, ScpCharPath, ScpUpdateMode,
    StandardCharset, TabulationClearMode,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// O seletor de variação 16: "mostrar como emoji".
pub const VS16: char = '\u{FE0F}';

/// Um caractere largo qualquer: o `Term` o escreve no lugar do símbolo para montar as duas células, e o símbolo volta
/// para a célula logo depois.
const LARGO: char = '\u{3000}';

/// `c` ocupa uma coluna sozinho e duas com o seletor de emoji (⚠ ✔ ❤ ☀ ✏ ⚙ ℹ ▶ © ™ e os dígitos dos keycaps); os emoji
/// que já são largos (✅ ❌ 😀) ficam de fora.
pub fn alarga_com_vs16(c: char) -> bool {
    c.width() == Some(1) && format!("{c}{VS16}").width() == 2
}

/// O `Term` visto pelo leitor de sequências (ver o começo do módulo).
pub struct Grade<'a, T>(pub &'a mut Term<T>);

/// Repassa ao `Term` os métodos do `Handler` que a [`Grade`] não muda. Todos têm corpo vazio por padrão: um que faltar
/// aqui some calado (ao atualizar o `alacritty_terminal`, conferir com a lista do `vte::ansi::Handler`; o teste
/// `sem_alargar_a_grade_e_a_do_term` pega a falta dos que mudam alguma coisa no `Term`).
macro_rules! repassar {
    ($($nome:ident($($arg:ident: $tipo:ty),*);)*) => {
        $(
            fn $nome(&mut self, $($arg: $tipo),*) {
                Handler::$nome(&mut *self.0, $($arg),*)
            }
        )*
    };
}

impl<T: EventListener> Handler for Grade<'_, T> {
    fn input(&mut self, c: char) {
        if c != VS16 || !alargar(self.0) {
            Handler::input(&mut *self.0, c)
        }
    }

    repassar! {
        set_title(titulo: Option<String>);
        set_cursor_style(estilo: Option<CursorStyle>);
        set_cursor_shape(forma: CursorShape);
        goto(linha: i32, col: usize);
        goto_line(linha: i32);
        goto_col(col: usize);
        insert_blank(n: usize);
        move_up(n: usize);
        move_down(n: usize);
        identify_terminal(intermediario: Option<char>);
        device_status(n: usize);
        move_forward(n: usize);
        move_backward(n: usize);
        move_down_and_cr(n: usize);
        move_up_and_cr(n: usize);
        put_tab(n: u16);
        backspace();
        carriage_return();
        linefeed();
        bell();
        substitute();
        newline();
        set_horizontal_tabstop();
        scroll_up(n: usize);
        scroll_down(n: usize);
        insert_blank_lines(n: usize);
        delete_lines(n: usize);
        erase_chars(n: usize);
        delete_chars(n: usize);
        move_backward_tabs(n: u16);
        move_forward_tabs(n: u16);
        save_cursor_position();
        restore_cursor_position();
        clear_line(modo: LineClearMode);
        clear_screen(modo: ClearMode);
        clear_tabs(modo: TabulationClearMode);
        set_tabs(intervalo: u16);
        reset_state();
        reverse_index();
        terminal_attribute(atributo: Attr);
        set_mode(modo: Mode);
        unset_mode(modo: Mode);
        report_mode(modo: Mode);
        set_private_mode(modo: PrivateMode);
        unset_private_mode(modo: PrivateMode);
        report_private_mode(modo: PrivateMode);
        set_scrolling_region(topo: usize, fim: Option<usize>);
        set_keypad_application_mode();
        unset_keypad_application_mode();
        set_active_charset(indice: CharsetIndex);
        configure_charset(indice: CharsetIndex, conjunto: StandardCharset);
        set_color(indice: usize, cor: Rgb);
        dynamic_color_sequence(prefixo: String, indice: usize, terminador: &str);
        reset_color(indice: usize);
        clipboard_store(area: u8, dados: &[u8]);
        clipboard_load(area: u8, terminador: &str);
        decaln();
        push_title();
        pop_title();
        text_area_size_pixels();
        text_area_size_chars();
        set_hyperlink(link: Option<Hyperlink>);
        set_mouse_cursor_icon(icone: CursorIcon);
        report_keyboard_mode();
        push_keyboard_mode(modo: KeyboardModes);
        pop_keyboard_modes(n: u16);
        set_keyboard_mode(modo: KeyboardModes, como: KeyboardModesApplyBehavior);
        set_modify_other_keys(modo: ModifyOtherKeys);
        report_modify_other_keys();
        set_scp(caminho: ScpCharPath, atualizacao: ScpUpdateMode);
    }
}

/// O FE0F chegando: se a célula em que o `Term` o poria (a do caractere antes do cursor) tem um símbolo que alarga com
/// ele, escreve o símbolo de novo com duas colunas e o FE0F junto. `false` = nada mudou (o FE0F vai ao `Term`).
fn alargar<T: EventListener>(term: &mut Term<T>) -> bool {
    let cursor = &term.grid().cursor;
    let linha = cursor.point.line;
    // a mesma célula do `Term::input` para os caracteres sem largura; no começo da linha, sem quebra pendente, não há
    // caractere antes
    let col = match (cursor.input_needs_wrap, cursor.point.column.0) {
        (true, c) => c,
        (false, 0) => return false,
        (false, c) => c - 1,
    };
    let base = term.grid()[linha][Column(col)].clone();
    let largo = Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
    if base.flags.intersects(largo) || base.zerowidth().is_some_and(|z| !z.is_empty()) || !alarga_com_vs16(base.c) {
        return false;
    }
    // na última coluna sem a quebra automática (DECAWM) não cabe: fica com uma
    if col + 1 >= term.columns() && !term.mode().contains(TermMode::LINE_WRAP) {
        return false;
    }

    // o cursor volta ao símbolo e o `Term` escreve um caractere largo por cima; no modo de inserção o símbolo já tinha
    // empurrado o resto da linha uma coluna e o largo empurra duas: tirar o símbolo antes
    let grade = term.grid_mut();
    grade.cursor.point.column = Column(col);
    grade.cursor.input_needs_wrap = false;
    if term.mode().contains(TermMode::INSERT) {
        Handler::delete_chars(&mut *term, 1);
    }
    Handler::input(&mut *term, LARGO);

    // o largo fica antes do espaçador (que, na última coluna, deixa a quebra pendente) e recebe o símbolo de volta
    let cursor = &term.grid().cursor;
    let linha = cursor.point.line;
    let col = cursor.point.column.0 - if cursor.input_needs_wrap { 1 } else { 2 };
    let celula = &mut term.grid_mut()[linha][Column(col)];
    debug_assert!(celula.c == LARGO && celula.flags.contains(Flags::WIDE_CHAR));
    *celula = Cell { flags: base.flags | Flags::WIDE_CHAR, ..base };
    celula.push_zerowidth(VS16);
    true
}

#[cfg(test)]
mod testes {
    use std::cell::RefCell;
    use std::rc::Rc;

    use alacritty_terminal::event::Event;
    use alacritty_terminal::index::Line;
    use alacritty_terminal::term::{Config, Osc52};
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;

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

    #[test]
    fn quem_alarga_com_o_seletor() {
        for c in ['⚠', '✔', '❤', '☀', '✏', '⚙', 'ℹ', '▶'] {
            assert!(alarga_com_vs16(c), "{c}");
        }
        assert!(!alarga_com_vs16('✅'));
        assert!(!alarga_com_vs16('a'));
        assert!(!alarga_com_vs16(VS16));
    }

    // ------------------------------------------------------------------ sem o seletor, a grade é a do `Term`

    #[derive(Clone, Default)]
    struct Eventos(Rc<RefCell<Vec<String>>>);

    impl EventListener for Eventos {
        fn send_event(&self, evento: Event) {
            self.0.borrow_mut().push(format!("{evento:?}"));
        }
    }

    fn term_de_teste() -> (Term<Eventos>, Eventos) {
        let config = Config { kitty_keyboard: true, osc52: Osc52::CopyPaste, ..Config::default() };
        let eventos = Eventos::default();
        (Term::new(config, &Tamanho { cols: 20, linhas: 6 }, eventos.clone()), eventos)
    }

    fn mesmo_estado(a: &Term<Eventos>, b: &Term<Eventos>, passo: &str) {
        let (ga, gb) = (a.grid(), b.grid());
        assert_eq!(ga.history_size(), gb.history_size(), "{passo:?}");
        for l in ga.topmost_line().0..=ga.bottommost_line().0 {
            for c in 0..ga.columns() {
                assert_eq!(ga[Line(l)][Column(c)], gb[Line(l)][Column(c)], "{passo:?}: linha {l}, coluna {c}");
            }
        }
        assert_eq!(ga.cursor, gb.cursor, "{passo:?}");
        assert_eq!(a.mode(), b.mode(), "{passo:?}");
        assert_eq!(a.cursor_style(), b.cursor_style(), "{passo:?}");
        for i in 0..alacritty_terminal::term::color::COUNT {
            assert_eq!(a.colors()[i], b.colors()[i], "{passo:?}: cor {i}");
        }
    }

    #[test]
    fn sem_alargar_a_grade_e_a_do_term() {
        // um pouco de cada método do `Handler`: com a `Grade` no meio, tudo sai igual ao `Term` sozinho
        let passos = [
            "ola\tmundo\r\nlinha 2\x08\x08X\x1a",
            "\x1b[31;1;4mcor\x1b[0m \x1b]8;id=l;https://x.y\x07link\x1b]8;;\x07",
            "\x1b[2;3Hp\x1b[5dq\x1b[7Gr\x1b[2As\x1b[Bt\x1b[3Cu\x1b[2Dv\x1b[Ew\x1b[Fx",
            "\x1b[1;1H\x1b[2@\x1b[P\x1b[3X\x1b[2L\x1b[M\x1b[K\x1b[1J",
            "\x1b[1;1Habcdef\x1b[3D\x1b[K\x1b[2;1Hxyz\r\n123\x1b[A\x1b[2C\x1b[J",
            "\r\x1b[2Ic\x1b[Zd",
            "\x1b[3g\r\x1b[5C\x1bH\r\tx\r\x1b[5C\x1b[0g\r\tz\x1b[?5W",
            "\x1b7\x1b[5;5Hy\x1b8z\x1bM\x1bD\x1bE",
            "\x1b[2;4r\x1b[S\x1b[T\x1b[r",
            "\x1b[4hins\x1b[4l\x1b[?7l\x1b[?25l\x1b[?2004h\x1b=",
            "\x1b>\x1b(0lqk\x1b(B\x1b)0\x0eq\x0fq",
            "\x1b]4;1;rgb:12/34/56\x07\x1b]10;?\x07\x1b]104;1\x07\x1b]4;2;rgb:ab/cd/ef\x07",
            "\x1b]0;titulo\x07\x1b[22t\x1b]2;outro\x07\x1b[23t\x07",
            "\x1b[c\x1b[>c\x1b[6n\x1b[4$p\x1b[?25$p\x1b[14t\x1b[18t",
            "\x1b]52;c;b2zDoQ==\x07\x1b]52;c;?\x07",
            "\x1b[4 q\x1b]50;CursorShape=1\x07",
            "\x1b[>1u\x1b[?u\x1b[<u\x1b[=3;1u\x1b[?u\x1b[>4;2m\x1b[?4m\x1b]22;pointer\x07",
            "\x1b[?1049halt\x1b[?1049l",
            "\x1b#8",
            "\x1bc\x1b[?7hdepois ⚠ ✅\u{FE0F} 漢 a\u{FE0F} ⚠\u{FE0E}\u{FE0F}",
            "\r\u{FE0F}\x1b[2;20Ha\u{FE0F}",
        ];
        let (mut so_term, eventos_a) = term_de_teste();
        let (mut com_grade, eventos_b) = term_de_teste();
        let mut leitor_a: Processor<StdSyncHandler> = Processor::new();
        let mut leitor_b: Processor<StdSyncHandler> = Processor::new();
        for passo in passos {
            leitor_a.advance(&mut so_term, passo.as_bytes());
            leitor_b.advance(&mut Grade(&mut com_grade), passo.as_bytes());
            mesmo_estado(&so_term, &com_grade, passo);
            assert_eq!(*eventos_a.0.borrow(), *eventos_b.0.borrow(), "{passo:?}");
        }
        assert!(eventos_a.0.borrow().len() > 10);
    }
}
