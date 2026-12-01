//! A parte viva da tela do Claude Code: o que fica embaixo da conversa e muda enquanto ele trabalha (o
//! "trabalhando…", a ferramenta rodando, a caixa de digitar entre as duas réguas ──── com o rodapé dela, os menus do `/`
//! e do `@`, os pedidos de permissão e as perguntas). Com um filtro da conversa ligado, a janela mostra a conversa
//! filtrada (lida do transcript) e, embaixo dela, só esta parte da tela do Claude.
//!
//! O Claude Code roda na tela alternativa (como um app de tela cheia, com a rolagem dele mesmo): o terminal só vê a tela
//! atual, nunca a conversa inteira. Por isso o filtro não é feito na tela, e sim no transcript. Sem nenhuma régua à
//! vista (um painel de tela cheia, como o /config ou um seletor), não há parte viva: a tela aparece inteira.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::Term;

/// Régua do bloco de baixo (a caixa de digitar, uma pergunta, um pedido de permissão): quase tudo `─`/`━`, de pelo menos
/// metade da largura (pode levar um nome no fim). Caixas com canto (╭───╮, como a de boas-vindas) não contam.
fn regua(texto: &str, cols: usize) -> bool {
    let s = texto.trim();
    let n = s.chars().count();
    if n < (cols / 2).min(20) || !s.starts_with("────") && !s.starts_with("━━━━") {
        return false;
    }
    let riscos = s.chars().filter(|c| *c == '─' || *c == '━').count();
    riscos * 10 >= n * 6
}

/// A linha do "trabalhando…": o símbolo que gira, a palavra com reticências e o tempo (`✢ Ebbing… (33s · ↓ 3.2k)`).
fn trabalhando(texto: &str) -> bool {
    let mut cs = texto.trim_start().chars();
    matches!(cs.next(), Some('·' | '✢' | '✳' | '✶' | '✻' | '✽' | '*' | '+')) && cs.next() == Some(' ') && texto.contains('…')
}

fn texto_da_linha<T>(term: &Term<T>, l: Line) -> String {
    let grade = term.grid();
    let mut s = String::new();
    for col in 0..grade.columns() {
        let cel = &grade[l][Column(col)];
        if cel.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        s.push(if cel.c == '\0' { ' ' } else { cel.c });
    }
    s.trim_end().to_string()
}

/// As linhas da tela visível (0 = a de cima) que são a parte viva: da primeira à última, inclusive. `None` = sem a
/// caixa de digitar à vista (painel de tela cheia ou outro programa): mostrar a tela inteira.
pub fn parte_viva<T>(term: &Term<T>) -> Option<(usize, usize)> {
    let grade = term.grid();
    let (cols, linhas) = (grade.columns(), grade.screen_lines());
    let textos: Vec<String> = (0..linhas as i32).map(|i| texto_da_linha(term, Line(i))).collect();
    let vazia = |i: usize| textos[i].trim().is_empty();
    let mut fim = linhas.checked_sub(1)?;
    while fim > 0 && vazia(fim) {
        fim -= 1;
    }
    // o bloco de baixo começa na régua mais alta dele: a caixa de digitar tem duas, uma pergunta ou um pedido de
    // permissão começam numa régua e podem ter outra no meio (a das opções). A conversa nunca some de vez: só valem as
    // réguas dos 85% de baixo da tela.
    let limite = fim.saturating_sub(linhas * 85 / 100);
    let mut ini = (limite..=fim).find(|&i| regua(&textos[i], cols))?;
    if ini > 0 && !vazia(ini - 1) {
        // colado no bloco: o menu do / ou do @, ou o título de um pedido
        let mut n = 0;
        while n < 16 && ini > limite && !vazia(ini - 1) {
            ini -= 1;
            n += 1;
        }
    } else if let Some(y) = (ini.saturating_sub(16).max(limite)..ini.saturating_sub(1)).rev().find(|&y| trabalhando(&textos[y])) {
        // uma linha em branco acima: o "trabalhando…" (com a dica e a lista de tarefas embaixo dele). A ferramenta que
        // está rodando, acima dele, fica de fora: ela vai para a conversa (e o filtro decide) quando termina.
        ini = y;
    }
    ini = ini.max(limite);
    let cursor = grade.cursor.point.line.0;
    let ultima = if cursor >= 0 && (cursor as usize) < linhas { fim.max(cursor as usize) } else { fim };
    Some((ini, ultima))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::cores::Cores;
    use crate::motor::Motor;

    /// A tela do Claude Code 2.1 (na tela alternativa): conversa, a ferramenta rodando, o "trabalhando…" e a caixa.
    fn tela(trabalhando: bool) -> Motor {
        let mut m = Motor::novo(60, 20);
        let regua = "─".repeat(60);
        let mut s = String::from("\x1b[?1049h");
        s += "● Achei o erro.\r\n\r\n  Ran 2 shell commands\r\n\r\n❯ conserte\r\n\r\n";
        if trabalhando {
            s += "● Running 1 shell command…\r\n  ⎿  $ npm test\r\n\r\n✢ Ebbing… (33s · ↓ 3.2k tokens)\r\n\r\n";
        }
        s += &format!("{regua}\r\n❯ \r\n{regua}\r\n  ⏵⏵ auto mode on (shift+tab to cycle)");
        m.alimentar(s.as_bytes(), &Cores::default());
        m
    }

    fn linhas(m: &Motor) -> Vec<String> {
        let (a, b) = parte_viva(&m.term).unwrap();
        (a..=b).map(|i| texto_da_linha(&m.term, Line(i as i32))).collect()
    }

    #[test]
    fn a_caixa_de_digitar_com_o_rodape() {
        let l = linhas(&tela(false));
        assert!(l[0].starts_with("────"), "{l:?}");
        assert!(l[1].starts_with('❯'));
        assert!(l.last().unwrap().contains("auto mode on"));
        assert!(!l.iter().any(|x| x.contains("conserte")), "a conversa fica de fora");
    }

    #[test]
    fn trabalhando_entra_e_a_ferramenta_rodando_nao() {
        let l = linhas(&tela(true));
        assert!(l[0].contains("Ebbing…"), "{l:?}");
        assert!(!l.iter().any(|x| x.contains("Running 1 shell command") || x.contains("npm test")));
        assert!(!l.iter().any(|x| x.contains("Achei o erro")));
    }

    #[test]
    fn pergunta_alta_aparece_inteira() {
        let mut m = Motor::novo(60, 30);
        let regua = "─".repeat(60);
        let mut s = String::from("\x1b[?1049h╭──────────────────────────────╮\r\n│ Welcome                      │\r\n╰──────────────────────────────╯\r\n\r\n● Antes de apagar, duas perguntas.\r\n\r\n");
        s += &format!("{regua}\r\n ☐ Código  ☐ Conversas  ✔ Submit →\r\n\r\nO que faço com o código?\r\n\r\n");
        for i in 1..=4 {
            s += &format!("  {i}. Opção {i}\r\n     explicação da opção {i}\r\n");
        }
        s += &format!("{regua}\r\n  5. Chat about this\r\n\r\nEnter to select · Esc to cancel");
        m.alimentar(s.as_bytes(), &Cores::default());
        let l = linhas(&m);
        assert!(l[0].starts_with("────"), "{l:?}");
        assert!(l.iter().any(|x| x.contains("O que faço com o código?")));
        assert!(l.iter().any(|x| x.contains("Chat about this")));
        assert!(!l.iter().any(|x| x.contains("Antes de apagar") || x.contains("Welcome")));
    }

    #[test]
    fn painel_de_tela_cheia_nao_tem_parte_viva() {
        let mut m = Motor::novo(40, 10);
        m.alimentar(b"\x1b[?1049h Settings\r\n  Theme: dark\r\n  Model: opus", &Cores::default());
        assert!(parte_viva(&m.term).is_none());
    }

    #[test]
    fn reguas() {
        assert!(regua(&"─".repeat(40), 60));
        assert!(regua(&format!("{} crm-provider ─", "─".repeat(40)), 60));
        assert!(!regua(&format!("╭{}╮", "─".repeat(40)), 60), "o quadro de boas-vindas não é régua");
        assert!(!regua("── curta", 60));
        assert!(trabalhando("✢ Ebbing… (33s · ↓ 3.2k tokens)"));
        assert!(!trabalhando("✻ Cooked for 1m 26s · done 11:18 PM"));
    }
}
