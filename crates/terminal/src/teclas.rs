//! Teclas do GPUI para o que o terminal manda ao programa: a tabela do xterm.js 6 (`evaluateKeyboardEvent`, a que o
//! app original usa) mais as teclas do foot.ini que o app original repete (`client/src/ui/ptypane.ts`): Shift+Enter e
//! Alt+Shift+Enter em CSI-u, copiar com Ctrl+Shift+C / Ctrl+Insert e colar com Ctrl+Shift+V / Shift+Insert (no
//! Windows, também Ctrl+V).
//!
//! O texto comum (letras sem Ctrl nem Alt, acentos, a escrita do Mozc) não passa por aqui: vem pelo tratador de
//! entrada do GPUI ([`gpui::EntityInputHandler`]), que também recebe a composição das teclas mortas e do IME.

use alacritty_terminal::term::TermMode;
use gpui::Keystroke;

/// Shift+Enter (quebra de linha no Claude Code).
pub const SHIFT_ENTER: &str = "\x1b[13;2u";
/// Alt+Shift+Enter.
pub const ALT_SHIFT_ENTER: &str = "\x1b[13;4u";

/// Teclas que o próprio terminal trata (não vão ao programa).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Atalho {
    /// Ctrl+F: a busca do terminal.
    Buscar,
    Copiar,
    Colar,
    /// Shift+PgUp: sobe uma tela no histórico.
    PaginaAcima,
    /// Shift+PgDn.
    PaginaAbaixo,
}

/// O atalho desta tecla pelas teclas padrão (o app troca pelas configuradas: [`crate::AtalhosDoTerminal`]).
pub fn atalho(t: &Keystroke) -> Option<Atalho> {
    let m = &t.modifiers;
    if t.key == "f" && m.control && !m.shift && !m.alt && !m.platform {
        return Some(Atalho::Buscar);
    }
    if m.platform {
        return None;
    }
    let (ctrl, alt, shift) = (m.control, m.alt, m.shift);
    match t.key.as_str() {
        "c" if ctrl && shift && !alt => Some(Atalho::Copiar),
        "insert" if ctrl && !shift => Some(Atalho::Copiar),
        "copy" | "paste" => atalho_fixo(t),
        "v" if ctrl && shift && !alt => Some(Atalho::Colar),
        // no Windows, Ctrl+V também cola (como no Terminal do Windows e no VS Code): o Claude Code de lá não usa o
        // Ctrl+V (cola imagem com Alt+V), e o print colado vira um arquivo (ver `colagem.rs`)
        "v" if cfg!(windows) && ctrl && !alt => Some(Atalho::Colar),
        "insert" if shift && !ctrl => Some(Atalho::Colar),
        "pageup" if shift => Some(Atalho::PaginaAcima),
        "pagedown" if shift => Some(Atalho::PaginaAbaixo),
        _ => None,
    }
}

/// As teclas de copiar e colar dos teclados que as têm (não mudam com os atalhos configurados).
pub fn atalho_fixo(t: &Keystroke) -> Option<Atalho> {
    if t.modifiers.platform {
        return None;
    }
    match t.key.as_str() {
        "copy" => Some(Atalho::Copiar),
        "paste" => Some(Atalho::Colar),
        _ => None,
    }
}

/// O caractere de controle de Ctrl+tecla (xterm.js: letras, espaço, 3 a 8, `[`, `\`, `]`; mais Ctrl+2 e Ctrl+/,
/// como o xterm e o foot).
fn controle(tecla: &str) -> Option<char> {
    let c = match tecla {
        "space" | "2" | "@" => '\x00',
        "3" | "[" => '\x1b',
        "4" | "\\" => '\x1c',
        "5" | "]" => '\x1d',
        "6" => '\x1e',
        "7" | "/" | "_" => '\x1f',
        "8" => '\x7f',
        _ => {
            let mut ch = tecla.chars();
            let (Some(l), None) = (ch.next(), ch.next()) else { return None };
            if !l.is_ascii_alphabetic() {
                return None;
            }
            (l.to_ascii_lowercase() as u8 - b'a' + 1) as char
        }
    };
    Some(c)
}

/// A sequência que a tecla manda ao programa, ou `None` quando ela é texto comum (vai pelo tratador de entrada) ou
/// não manda nada. `modo` é o modo atual do terminal (teclas de cursor no modo de aplicação, Enter como CR LF).
pub fn sequencia(t: &Keystroke, modo: TermMode) -> Option<String> {
    let m = &t.modifiers;
    if m.platform || atalho(t).is_some() {
        return None;
    }
    let (ctrl, alt, shift) = (m.control, m.alt, m.shift);
    // o parâmetro de modificadores do xterm: 1 + Shift(1) + Alt(2) + Ctrl(4)
    let n = (shift as u8) | ((alt as u8) << 1) | ((ctrl as u8) << 2);
    let aplicacao = modo.contains(TermMode::APP_CURSOR);
    let esc = |s: &str| if alt { format!("\x1b{s}") } else { s.to_string() };
    let cursor = |letra: char| {
        if n > 0 {
            format!("\x1b[1;{}{letra}", n + 1)
        } else if aplicacao {
            format!("\x1bO{letra}")
        } else {
            format!("\x1b[{letra}")
        }
    };
    let til = |codigo: u8| if n > 0 { format!("\x1b[{codigo};{}~", n + 1) } else { format!("\x1b[{codigo}~") };
    let funcao = |letra: char| if n > 0 { format!("\x1b[1;{}{letra}", n + 1) } else { format!("\x1bO{letra}") };
    let s = match t.key.as_str() {
        "enter" => {
            if shift && !ctrl {
                return Some(if alt { ALT_SHIFT_ENTER } else { SHIFT_ENTER }.into());
            }
            esc(if modo.contains(TermMode::LINE_FEED_NEW_LINE) { "\r\n" } else { "\r" })
        }
        "tab" if shift => "\x1b[Z".into(),
        "tab" => "\t".into(),
        "backspace" => esc(if ctrl { "\x08" } else { "\x7f" }),
        "escape" => esc("\x1b"),
        "up" => cursor('A'),
        "down" => cursor('B'),
        "right" => cursor('C'),
        "left" => cursor('D'),
        "home" => cursor('H'),
        "end" => cursor('F'),
        "insert" => "\x1b[2~".into(),
        "delete" => til(3),
        // xterm.js: o Alt sozinho não entra no PgUp/PgDn
        "pageup" if ctrl => til(5),
        "pageup" => "\x1b[5~".into(),
        "pagedown" if ctrl => til(6),
        "pagedown" => "\x1b[6~".into(),
        "f1" => funcao('P'),
        "f2" => funcao('Q'),
        "f3" => funcao('R'),
        "f4" => funcao('S'),
        "f5" => til(15),
        "f6" => til(17),
        "f7" => til(18),
        "f8" => til(19),
        "f9" => til(20),
        "f10" => til(21),
        "f11" => til(23),
        "f12" => til(24),
        tecla => {
            if ctrl && !alt && !shift {
                controle(tecla)?.to_string()
            } else if alt {
                if tecla == "space" {
                    return Some(if ctrl { "\x1b\x00" } else { "\x1b " }.into());
                }
                let mut ch = tecla.chars();
                match (ch.next(), ch.next()) {
                    (Some(l), None) if l.is_ascii_alphabetic() => {
                        let base = if ctrl { controle(tecla)? } else { l.to_ascii_lowercase() };
                        let base = if shift { base.to_ascii_uppercase() } else { base };
                        format!("\x1b{base}")
                    }
                    // número ou símbolo: o caractere da tecla no teclado de quem digita
                    _ => {
                        let texto = t.key_char.as_deref().filter(|s| !s.is_empty()).unwrap_or(tecla);
                        if texto.chars().count() != 1 {
                            return None;
                        }
                        format!("\x1b{texto}")
                    }
                }
            } else if ctrl {
                // Ctrl+Shift: só Ctrl+_ e Ctrl+@ mandam algo no xterm.js
                match tecla {
                    "_" => "\x1f".into(),
                    "@" => "\x00".into(),
                    _ => return None,
                }
            } else {
                return None;
            }
        }
    };
    Some(s)
}

#[cfg(test)]
mod testes {
    use super::*;
    use gpui::Modifiers;

    fn tecla(nome: &str, mods: &str, texto: Option<&str>) -> Keystroke {
        Keystroke {
            modifiers: Modifiers {
                control: mods.contains('c'),
                alt: mods.contains('a'),
                shift: mods.contains('s'),
                platform: mods.contains('p'),
                function: false,
            },
            key: nome.into(),
            key_char: texto.map(Into::into),
        }
    }

    fn seq(nome: &str, mods: &str) -> Option<String> {
        sequencia(&tecla(nome, mods, None), TermMode::default())
    }

    fn app(nome: &str, mods: &str) -> Option<String> {
        sequencia(&tecla(nome, mods, None), TermMode::default() | TermMode::APP_CURSOR)
    }

    #[test]
    fn enter_e_as_teclas_do_claude() {
        assert_eq!(seq("enter", "").as_deref(), Some("\r"));
        assert_eq!(seq("enter", "a").as_deref(), Some("\x1b\r"));
        assert_eq!(seq("enter", "c").as_deref(), Some("\r"));
        assert_eq!(seq("enter", "s").as_deref(), Some("\x1b[13;2u"));
        assert_eq!(seq("enter", "as").as_deref(), Some("\x1b[13;4u"));
        assert_eq!(seq("enter", "cs").as_deref(), Some("\r"));
        let lnm = TermMode::default() | TermMode::LINE_FEED_NEW_LINE;
        assert_eq!(sequencia(&tecla("enter", "", None), lnm).as_deref(), Some("\r\n"));
    }

    #[test]
    fn edicao() {
        assert_eq!(seq("backspace", "").as_deref(), Some("\x7f"));
        assert_eq!(seq("backspace", "c").as_deref(), Some("\x08"));
        assert_eq!(seq("backspace", "a").as_deref(), Some("\x1b\x7f"));
        assert_eq!(seq("tab", "").as_deref(), Some("\t"));
        assert_eq!(seq("tab", "s").as_deref(), Some("\x1b[Z"));
        assert_eq!(seq("escape", "").as_deref(), Some("\x1b"));
        assert_eq!(seq("escape", "a").as_deref(), Some("\x1b\x1b"));
        assert_eq!(seq("delete", "").as_deref(), Some("\x1b[3~"));
        assert_eq!(seq("delete", "c").as_deref(), Some("\x1b[3;5~"));
        assert_eq!(seq("insert", "").as_deref(), Some("\x1b[2~"));
    }

    #[test]
    fn setas_home_end_e_modo_de_aplicacao() {
        assert_eq!(seq("up", "").as_deref(), Some("\x1b[A"));
        assert_eq!(seq("down", "").as_deref(), Some("\x1b[B"));
        assert_eq!(seq("right", "").as_deref(), Some("\x1b[C"));
        assert_eq!(seq("left", "").as_deref(), Some("\x1b[D"));
        assert_eq!(app("up", "").as_deref(), Some("\x1bOA"));
        assert_eq!(app("left", "").as_deref(), Some("\x1bOD"));
        assert_eq!(seq("home", "").as_deref(), Some("\x1b[H"));
        assert_eq!(seq("end", "").as_deref(), Some("\x1b[F"));
        assert_eq!(app("home", "").as_deref(), Some("\x1bOH"));
        assert_eq!(app("end", "").as_deref(), Some("\x1bOF"));
        // com modificador, o modo de aplicação não conta
        assert_eq!(app("left", "c").as_deref(), Some("\x1b[1;5D"));
        assert_eq!(seq("right", "a").as_deref(), Some("\x1b[1;3C"));
        assert_eq!(seq("up", "s").as_deref(), Some("\x1b[1;2A"));
        assert_eq!(seq("home", "cs").as_deref(), Some("\x1b[1;6H"));
    }

    #[test]
    fn paginas_e_funcoes() {
        assert_eq!(seq("pageup", "").as_deref(), Some("\x1b[5~"));
        assert_eq!(seq("pagedown", "").as_deref(), Some("\x1b[6~"));
        assert_eq!(seq("pageup", "c").as_deref(), Some("\x1b[5;5~"));
        assert_eq!(seq("pageup", "a").as_deref(), Some("\x1b[5~"));
        // Shift+PgUp rola o histórico, não vai ao programa
        assert_eq!(seq("pageup", "s"), None);
        assert_eq!(atalho(&tecla("pageup", "s", None)), Some(Atalho::PaginaAcima));
        assert_eq!(atalho(&tecla("pagedown", "s", None)), Some(Atalho::PaginaAbaixo));
        assert_eq!(seq("f1", "").as_deref(), Some("\x1bOP"));
        assert_eq!(seq("f4", "").as_deref(), Some("\x1bOS"));
        assert_eq!(seq("f1", "s").as_deref(), Some("\x1b[1;2P"));
        assert_eq!(seq("f5", "").as_deref(), Some("\x1b[15~"));
        assert_eq!(seq("f10", "").as_deref(), Some("\x1b[21~"));
        assert_eq!(seq("f11", "").as_deref(), Some("\x1b[23~"));
        assert_eq!(seq("f12", "c").as_deref(), Some("\x1b[24;5~"));
    }

    #[test]
    fn ctrl_e_alt() {
        assert_eq!(seq("c", "c").as_deref(), Some("\x03"));
        assert_eq!(seq("a", "c").as_deref(), Some("\x01"));
        assert_eq!(seq("z", "c").as_deref(), Some("\x1a"));
        assert_eq!(seq("space", "c").as_deref(), Some("\x00"));
        assert_eq!(seq("[", "c").as_deref(), Some("\x1b"));
        assert_eq!(seq("\\", "c").as_deref(), Some("\x1c"));
        assert_eq!(seq("]", "c").as_deref(), Some("\x1d"));
        assert_eq!(seq("3", "c").as_deref(), Some("\x1b"));
        assert_eq!(seq("8", "c").as_deref(), Some("\x7f"));
        assert_eq!(seq("1", "c"), None);
        assert_eq!(sequencia(&tecla("b", "a", Some("b")), TermMode::default()).as_deref(), Some("\x1bb"));
        assert_eq!(sequencia(&tecla("b", "as", Some("B")), TermMode::default()).as_deref(), Some("\x1bB"));
        assert_eq!(seq("x", "ca").as_deref(), Some("\x1b\x18"));
        assert_eq!(seq("space", "a").as_deref(), Some("\x1b "));
        // Alt com número ou símbolo: o caractere do teclado de quem digita
        assert_eq!(sequencia(&tecla("1", "a", Some("1")), TermMode::default()).as_deref(), Some("\x1b1"));
        assert_eq!(sequencia(&tecla("!", "a", Some("!")), TermMode::default()).as_deref(), Some("\x1b!"));
        assert_eq!(sequencia(&tecla("_", "c", Some("_")), TermMode::default()).as_deref(), Some("\x1f"));
    }

    #[test]
    fn texto_comum_fica_para_o_tratador_de_entrada() {
        assert_eq!(sequencia(&tecla("a", "", Some("a")), TermMode::default()), None);
        assert_eq!(sequencia(&tecla("a", "s", Some("A")), TermMode::default()), None);
        assert_eq!(sequencia(&tecla("space", "", Some(" ")), TermMode::default()), None);
        assert_eq!(sequencia(&tecla("ç", "", Some("ç")), TermMode::default()), None);
        // tecla com Super: do sistema, não do terminal
        assert_eq!(seq("c", "p"), None);
    }

    #[test]
    fn copiar_e_colar() {
        assert_eq!(atalho(&tecla("c", "cs", None)), Some(Atalho::Copiar));
        assert_eq!(atalho(&tecla("insert", "c", None)), Some(Atalho::Copiar));
        assert_eq!(atalho(&tecla("copy", "", None)), Some(Atalho::Copiar));
        assert_eq!(atalho(&tecla("v", "cs", None)), Some(Atalho::Colar));
        assert_eq!(atalho(&tecla("insert", "s", None)), Some(Atalho::Colar));
        assert_eq!(atalho(&tecla("paste", "", None)), Some(Atalho::Colar));
        assert_eq!(atalho(&tecla("v", "c", None)), if cfg!(windows) { Some(Atalho::Colar) } else { None });
        // Ctrl+C sem Shift é o ^C do programa
        assert_eq!(atalho(&tecla("c", "c", None)), None);
        assert_eq!(seq("c", "cs"), None);
        assert_eq!(seq("insert", "s"), None);
    }
}
