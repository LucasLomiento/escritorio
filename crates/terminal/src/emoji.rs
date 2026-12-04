//! O ⚠️ no terminal da interface. A `Grade` (crate `grade`) deixa o símbolo com o seletor de emoji (U+FE0F) com duas
//! colunas, como o Claude Code conta; aqui fica a escolha da fonte para desenhar essa célula ([`com_fonte_de_emoji`]) e
//! os testes do caminho inteiro (bytes do programa → `Motor` → grade).

use grade::VS16;

/// O texto de uma célula larga que vai para a fonte de emoji: um emoji de apresentação colorida, ou um caractere com o
/// seletor de emoji logo depois (o ⚠️, que a `grade::Grade` deixa com duas colunas).
pub(crate) fn com_fonte_de_emoji(texto: &str) -> bool {
    let mut cs = texto.chars();
    cs.next().is_some_and(crate::vista::emoji_colorido) || cs.next() == Some(VS16)
}

#[cfg(test)]
mod testes {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::cell::{Cell, Flags};
    use grade::alarga_com_vs16;

    use super::*;
    use crate::cores::Cores;
    use crate::motor::{Aviso, Motor};

    /// Uma linha da tela, coluna por coluna: `_` = a metade direita de um caractere largo, `>` = o espaço que o largo
    /// deixa no fim da linha ao pular para a seguinte; sem os seletores e os espaços do fim.
    fn mapa(m: &Motor, linha: i32) -> String {
        let grade = m.term.grid();
        let s: String = (0..grade.columns())
            .map(|c| {
                let cel = &grade[Line(linha)][Column(c)];
                if cel.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    '_'
                } else if cel.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                    '>'
                } else {
                    cel.c
                }
            })
            .collect();
        s.trim_end().to_string()
    }

    fn celula(m: &Motor, linha: i32, col: usize) -> &Cell {
        &m.term.grid()[Line(linha)][Column(col)]
    }

    fn cursor(m: &Motor) -> (i32, usize) {
        let p = m.term.grid().cursor.point;
        (p.line.0, p.column.0)
    }

    fn motor_com(partes: &[&[u8]]) -> Motor {
        let mut m = Motor::novo(20, 3);
        for p in partes {
            m.alimentar(p, &Cores::default());
        }
        m
    }

    #[test]
    fn aviso_com_seletor_ocupa_duas_colunas() {
        let m = motor_com(&["⚠\u{FE0F}ok".as_bytes()]);
        assert_eq!(mapa(&m, 0), "⚠_ok");
        let c = celula(&m, 0, 0);
        assert!(c.flags.contains(Flags::WIDE_CHAR));
        assert_eq!(c.zerowidth(), Some(&[VS16][..]));
        assert_eq!(cursor(&m), (0, 4));
        assert_eq!(m.linha_visivel(0), "⚠\u{FE0F}ok");
    }

    #[test]
    fn outros_simbolos_com_seletor() {
        for c in ['⚠', '✔', '❤', '☀', '✏', '⚙', 'ℹ', '▶'] {
            assert!(alarga_com_vs16(c), "{c}");
            let m = motor_com(&[format!("{c}{VS16}x").as_bytes()]);
            assert_eq!(mapa(&m, 0), format!("{c}_x"));
        }
        assert!(!alarga_com_vs16('✅'));
        assert!(!alarga_com_vs16('a'));
        assert!(!alarga_com_vs16(VS16));
    }

    #[test]
    fn seletor_em_outra_leitura() {
        // o FE0F inteiro na leitura seguinte
        let m = motor_com(&["⚠".as_bytes(), "\u{FE0F}ok".as_bytes()]);
        assert_eq!(mapa(&m, 0), "⚠_ok");
        assert_eq!(celula(&m, 0, 0).zerowidth(), Some(&[VS16][..]));
        // o UTF-8 do FE0F partido (EF B8 | 8F) e o do ⚠ também (E2 9A | A0)
        let m = motor_com(&[b"\xE2\x9A", b"\xA0\xEF\xB8", b"\x8Fok"]);
        assert_eq!(mapa(&m, 0), "⚠_ok");
        assert_eq!(cursor(&m), (0, 4));
    }

    #[test]
    fn aviso_sem_seletor_fica_com_uma_coluna() {
        let m = motor_com(&["⚠ok".as_bytes()]);
        assert_eq!(mapa(&m, 0), "⚠ok");
        assert!(!celula(&m, 0, 0).flags.contains(Flags::WIDE_CHAR));
        assert_eq!(cursor(&m), (0, 3));
    }

    #[test]
    fn emoji_largo_nao_muda() {
        let m = motor_com(&["✅\u{FE0F}ok ✅ok".as_bytes()]);
        assert_eq!(mapa(&m, 0), "✅_ok ✅_ok");
        assert_eq!(celula(&m, 0, 0).zerowidth(), Some(&[VS16][..]));
        assert_eq!(celula(&m, 0, 5).zerowidth(), None);
    }

    #[test]
    fn na_ultima_coluna_pula_de_linha_como_um_largo() {
        let mut m = Motor::novo(5, 3);
        m.alimentar("abcd⚠\u{FE0F}x".as_bytes(), &Cores::default());
        let mut largo = Motor::novo(5, 3);
        largo.alimentar("abcd漢x".as_bytes(), &Cores::default());
        assert_eq!((mapa(&m, 0), mapa(&m, 1)), ("abcd>".to_string(), "⚠_x".to_string()));
        assert_eq!((mapa(&largo, 0), mapa(&largo, 1)), ("abcd>".to_string(), "漢_x".to_string()));
        assert_eq!(cursor(&m), cursor(&largo));
        assert_eq!(m.linha_visivel(1), "⚠\u{FE0F}x");
        // terminando na última coluna, a quebra fica pendente como a de um largo
        let mut m = Motor::novo(5, 3);
        m.alimentar("abc⚠\u{FE0F}".as_bytes(), &Cores::default());
        assert_eq!(mapa(&m, 0), "abc⚠_");
        assert!(m.term.grid().cursor.input_needs_wrap);
    }

    #[test]
    fn no_modo_de_insercao_empurra_duas_colunas() {
        let m = motor_com(&["abc\r\x1b[4h⚠\u{FE0F}".as_bytes()]);
        assert_eq!(mapa(&m, 0), "⚠_abc");
        assert_eq!(cursor(&m), (0, 2));
    }

    #[test]
    fn dentro_da_atualizacao_sincronizada() {
        let m = motor_com(&["\x1b[?2026h⚠".as_bytes(), "\u{FE0F}ok\x1b[?2026l".as_bytes()]);
        assert_eq!(mapa(&m, 0), "⚠_ok");
    }

    #[test]
    fn seletor_fora_da_grade_nao_alarga() {
        // no título (fora da grade) e no começo da linha (sem caractere antes)
        let mut m = Motor::novo(20, 3);
        let avisos = m.alimentar("\x1b]0;⚠\u{FE0F}\x07⚠ok\r\n\u{FE0F}a".as_bytes(), &Cores::default());
        assert_eq!(avisos, vec![Aviso::Titulo("⚠\u{FE0F}".into())]);
        assert_eq!(mapa(&m, 0), "⚠ok");
        assert_eq!(mapa(&m, 1), "a");
    }

    #[test]
    fn fonte_de_emoji_para_o_largo_com_seletor() {
        assert!(com_fonte_de_emoji("⚠\u{FE0F}"));
        assert!(com_fonte_de_emoji("✅"));
        assert!(!com_fonte_de_emoji("⚠"));
        assert!(!com_fonte_de_emoji("漢"));
    }
}
