//! Mouse relatado ao programa quando ele pede (modos 1000, 1002 e 1003 do xterm), na codificação SGR (1006), na UTF-8
//! (1005) ou na normal (X10), como o xterm.js faz.

use alacritty_terminal::term::TermMode;
use gpui::Modifiers;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Botao {
    Esquerdo,
    Meio,
    Direito,
    /// Movimento sem botão apertado.
    Nenhum,
    RodaCima,
    RodaBaixo,
    RodaEsquerda,
    RodaDireita,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acao {
    Aperta,
    Solta,
    Move,
}

impl Botao {
    fn codigo(self) -> u32 {
        match self {
            Botao::Esquerdo => 0,
            Botao::Meio => 1,
            Botao::Direito => 2,
            Botao::Nenhum => 3,
            Botao::RodaCima => 64,
            Botao::RodaBaixo => 65,
            Botao::RodaEsquerda => 66,
            Botao::RodaDireita => 67,
        }
    }
}

/// O programa pediu o mouse (qualquer dos modos).
pub fn relatando(modo: TermMode) -> bool {
    modo.intersects(TermMode::MOUSE_MODE)
}

/// A sequência de um evento do mouse na célula `col` × `linha` (contadas de 0, na tela visível), ou `None` se o
/// programa não quer este evento (ou a posição não cabe na codificação normal).
pub fn relato(botao: Botao, acao: Acao, col: usize, linha: usize, mods: Modifiers, modo: TermMode) -> Option<String> {
    if !relatando(modo) {
        return None;
    }
    let roda = matches!(botao, Botao::RodaCima | Botao::RodaBaixo | Botao::RodaEsquerda | Botao::RodaDireita);
    if acao == Acao::Move {
        let quer = modo.contains(TermMode::MOUSE_MOTION) || (modo.contains(TermMode::MOUSE_DRAG) && botao != Botao::Nenhum);
        if !quer || roda {
            return None;
        }
    }
    if roda && acao == Acao::Solta {
        return None;
    }
    let sgr = modo.contains(TermMode::SGR_MOUSE);
    let mut codigo = if acao == Acao::Solta && !sgr { 3 } else { botao.codigo() };
    if acao == Acao::Move {
        codigo += 32;
    }
    if mods.shift {
        codigo += 4;
    }
    if mods.alt {
        codigo += 8;
    }
    if mods.control {
        codigo += 16;
    }
    let (x, y) = (col + 1, linha + 1);
    if sgr {
        let fim = if acao == Acao::Solta { 'm' } else { 'M' };
        return Some(format!("\x1b[<{codigo};{x};{y}{fim}"));
    }
    // normal: cada valor + 32 num caractere. Sem o modo UTF-8, só até 95 (um byte ASCII; o canal de entrada é texto)
    let limite = if modo.contains(TermMode::UTF8_MOUSE) { 2015 } else { 95 };
    if x > limite || y > limite {
        return None;
    }
    let c = |v: u32| char::from_u32(v + 32);
    Some(format!("\x1b[M{}{}{}", c(codigo)?, c(x as u32)?, c(y as u32)?))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn modo(extra: TermMode) -> TermMode {
        TermMode::default() | extra
    }

    const NADA: Modifiers = Modifiers { control: false, alt: false, shift: false, platform: false, function: false };

    #[test]
    fn sem_pedido_nao_relata() {
        assert_eq!(relato(Botao::Esquerdo, Acao::Aperta, 0, 0, NADA, TermMode::default()), None);
    }

    #[test]
    fn sgr() {
        let m = modo(TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE);
        assert_eq!(relato(Botao::Esquerdo, Acao::Aperta, 4, 2, NADA, m).as_deref(), Some("\x1b[<0;5;3M"));
        assert_eq!(relato(Botao::Esquerdo, Acao::Solta, 4, 2, NADA, m).as_deref(), Some("\x1b[<0;5;3m"));
        assert_eq!(relato(Botao::Direito, Acao::Aperta, 0, 0, NADA, m).as_deref(), Some("\x1b[<2;1;1M"));
        assert_eq!(relato(Botao::RodaCima, Acao::Aperta, 9, 9, NADA, m).as_deref(), Some("\x1b[<64;10;10M"));
        assert_eq!(relato(Botao::RodaBaixo, Acao::Aperta, 9, 9, NADA, m).as_deref(), Some("\x1b[<65;10;10M"));
        let ctrl = Modifiers { control: true, ..NADA };
        assert_eq!(relato(Botao::Esquerdo, Acao::Aperta, 0, 0, ctrl, m).as_deref(), Some("\x1b[<16;1;1M"));
        // só cliques: o movimento não vai
        assert_eq!(relato(Botao::Esquerdo, Acao::Move, 1, 1, NADA, m), None);
        // posição grande cabe no SGR
        assert_eq!(relato(Botao::Esquerdo, Acao::Aperta, 299, 0, NADA, m).as_deref(), Some("\x1b[<0;300;1M"));
    }

    #[test]
    fn arrastar_e_mover() {
        let arrasto = modo(TermMode::MOUSE_DRAG | TermMode::SGR_MOUSE);
        assert_eq!(relato(Botao::Esquerdo, Acao::Move, 1, 1, NADA, arrasto).as_deref(), Some("\x1b[<32;2;2M"));
        assert_eq!(relato(Botao::Nenhum, Acao::Move, 1, 1, NADA, arrasto), None);
        let tudo = modo(TermMode::MOUSE_MOTION | TermMode::SGR_MOUSE);
        assert_eq!(relato(Botao::Nenhum, Acao::Move, 1, 1, NADA, tudo).as_deref(), Some("\x1b[<35;2;2M"));
    }

    #[test]
    fn codificacao_normal() {
        let m = modo(TermMode::MOUSE_REPORT_CLICK);
        assert_eq!(relato(Botao::Esquerdo, Acao::Aperta, 0, 0, NADA, m).as_deref(), Some("\x1b[M !!"));
        // soltar é o botão 3
        assert_eq!(relato(Botao::Esquerdo, Acao::Solta, 1, 2, NADA, m).as_deref(), Some("\x1b[M#\"#"));
        assert_eq!(relato(Botao::Esquerdo, Acao::Aperta, 200, 0, NADA, m), None);
        let utf8 = modo(TermMode::MOUSE_REPORT_CLICK | TermMode::UTF8_MOUSE);
        assert_eq!(relato(Botao::Esquerdo, Acao::Aperta, 200, 0, NADA, utf8).as_deref(), Some("\x1b[M \u{e9}!"));
    }
}
