//! Tamanho da célula e da grade, com a mesma conta do app original: o renderizador WebGL do xterm.js arredonda a célula
//! para pixels inteiros da tela, e o `addon-fit` tira a largura da barra de rolagem antes de dividir.
//!
//! xterm.js (`WebglRenderer._updateDimensions`), com `escala` = pixels da tela por pixel lógico:
//! - largura da letra = `floor(avanço do 'W' × escala)`;
//! - altura da letra = `ceil((ascendente + descendente) × escala)`;
//! - altura da célula = `floor(altura da letra × altura de linha)`;
//! - a letra fica centrada na célula: `round((célula − letra) / 2)` do topo.
//!
//! `addon-fit`: colunas = `max(2, floor((largura − 14) / célula))`, linhas = `max(1, floor(altura / célula))`.

/// Largura (em pixels lógicos) reservada à barra de rolagem, que o `addon-fit` desconta das colunas.
pub const BARRA_ROLAGEM: f32 = 14.0;

/// Menor espaço (em pixels lógicos) em que a grade se ajusta: abaixo disso o tamanho fica como estava (o app original
/// também ignora o terminal com menos de 40 px).
pub const ESPACO_MINIMO: f32 = 40.0;

/// Medidas de uma célula em pixels lógicos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Celula {
    pub largura: f32,
    pub altura: f32,
    /// Altura da letra (ascendente + descendente, arredondada).
    pub altura_letra: f32,
    /// Distância do topo da célula ao topo da letra.
    pub topo_letra: f32,
}

/// `Math.round` do JavaScript (meio arredonda para cima).
fn round_js(v: f32) -> f32 {
    (v + 0.5).floor()
}

/// A célula para uma fonte com este avanço (do 'W'), ascendente e descendente (positivos), a altura de linha
/// (múltiplo da altura da letra, como no xterm.js) e a escala da tela.
pub fn celula(avanco: f32, ascendente: f32, descendente: f32, altura_linha: f32, escala: f32) -> Celula {
    let escala = if escala.is_finite() && escala > 0.0 { escala } else { 1.0 };
    let altura_linha = if altura_linha.is_finite() && altura_linha >= 1.0 { altura_linha } else { 1.0 };
    let largura = (avanco * escala).floor().max(1.0);
    let letra = ((ascendente + descendente.abs()) * escala).ceil().max(1.0);
    let altura = if altura_linha == 1.0 { letra } else { (letra * altura_linha).floor() };
    let topo = if altura_linha == 1.0 { 0.0 } else { round_js((altura - letra) / 2.0) };
    Celula { largura: largura / escala, altura: altura / escala, altura_letra: letra / escala, topo_letra: topo / escala }
}

/// Colunas e linhas que cabem num espaço de `largura` × `altura` pixels lógicos. `None` se o espaço for pequeno
/// demais para ajustar (menos de [`ESPACO_MINIMO`] em qualquer direção).
pub fn grade(largura: f32, altura: f32, celula: &Celula) -> Option<(u16, u16)> {
    if !(largura >= ESPACO_MINIMO && altura >= ESPACO_MINIMO) || celula.largura <= 0.0 || celula.altura <= 0.0 {
        return None;
    }
    // o addon-fit lê as medidas pelo CSS com parseInt: pixels inteiros
    let largura = largura.floor();
    let altura = altura.floor();
    let cols = ((largura - BARRA_ROLAGEM).max(0.0) / celula.largura).floor().max(2.0);
    let linhas = (altura / celula.altura).floor().max(1.0);
    Some((cols.min(u16::MAX as f32) as u16, linhas.min(u16::MAX as f32) as u16))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Lilex a 13 px: avanço 600/1000, ascendente 999, descendente 301 (hhea e typo iguais).
    fn lilex(escala: f32) -> Celula {
        celula(7.8, 12.987, 3.913, 1.2, escala)
    }

    #[test]
    fn celula_da_lilex_como_no_xterm() {
        let c = lilex(1.0);
        assert_eq!(c.largura, 7.0);
        assert_eq!(c.altura_letra, 17.0);
        assert_eq!(c.altura, 20.0);
        // (20 − 17) / 2 = 1,5 → 2 (Math.round)
        assert_eq!(c.topo_letra, 2.0);
    }

    #[test]
    fn celula_em_tela_com_escala() {
        let c = lilex(2.0);
        assert_eq!(c.largura, 7.5); // floor(15,6) = 15 px da tela
        assert_eq!(c.altura_letra, 17.0); // ceil(33,8) = 34
        assert_eq!(c.altura, 20.0); // floor(34 × 1,2) = floor(40,8) = 40
        assert_eq!(c.topo_letra, 1.5); // (40 − 34) / 2 = 3
    }

    #[test]
    fn altura_de_linha_um() {
        let c = celula(7.8, 12.987, 3.913, 1.0, 1.0);
        assert_eq!(c.altura, 17.0);
        assert_eq!(c.topo_letra, 0.0);
        // descendente negativo (como algumas fontes informam) dá o mesmo
        assert_eq!(celula(7.8, 12.987, -3.913, 1.0, 1.0), c);
    }

    #[test]
    fn colunas_e_linhas_pelo_espaco() {
        let c = lilex(1.0);
        // (800 − 14) / 7 = 112,28 → 112; 600 / 20 = 30
        assert_eq!(grade(800.0, 600.0, &c), Some((112, 30)));
        // frações de pixel são descartadas antes (parseInt)
        assert_eq!(grade(800.9, 619.9, &c), Some((112, 30)));
        assert_eq!(grade(813.0, 620.0, &c), Some((114, 31)));
        // estreito: pelo menos 2 colunas
        assert_eq!(grade(40.0, 40.0, &c), Some((3, 2)));
        assert_eq!(grade(39.0, 600.0, &c), None);
        assert_eq!(grade(600.0, 0.0, &c), None);
    }
}
