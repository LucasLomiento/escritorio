//! Caracteres de caixa (U+2500–U+257F) e blocos (U+2580–U+259F) desenhados com retângulos, como o `customGlyphs` do
//! xterm.js: as linhas encostam nas bordas da célula e se emendam de uma linha para a outra, coisa que a fonte não faz
//! com a altura de linha de 1,2 (e a Lilex nem tem vários deles). As diagonais e os cruzamentos com linha dupla ficam
//! com a fonte.
//!
//! As medidas saem em pixels lógicos a partir do canto de cima à esquerda da célula, já alinhadas aos pixels da tela.

/// Canto arredondado de um arco (`╭╮╯╰`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Canto {
    SupEsq,
    SupDir,
    InfDir,
    InfEsq,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Peca {
    /// Retângulo cheio na cor do texto, com esta opacidade (as sombras `░▒▓` são parciais).
    Ret { x: f32, y: f32, l: f32, a: f32, alfa: f32 },
    /// Arco: um retângulo com borda só nos dois lados do canto, que é arredondado.
    Arco { x: f32, y: f32, l: f32, a: f32, espessura: f32, raio: f32, canto: Canto },
}

/// Pesos dos quatro braços (cima, direita, baixo, esquerda): 0 nenhum, 1 fino, 2 grosso, 3 duplo; `t`/`T`: tracejado
/// fino/grosso de 3 (horizontal `h`, vertical `v`); `q`/`Q`: de 4; `d`/`D`: de 2; `a`: arco; `-`: fica com a fonte.
const LINHAS: [&str; 128] = [
    "0101", "0202", "1010", "2020", "th3", "Th3", "tv3", "Tv3", "th4", "Th4", "tv4", "Tv4", // 2500
    "0110", "0210", "0120", "0220", "0011", "0012", "0021", "0022", // 250C
    "1100", "1200", "2100", "2200", "1001", "1002", "2001", "2002", // 2514
    "1110", "1210", "2110", "1120", "2120", "2210", "1220", "2220", // 251C
    "1011", "1012", "2011", "1021", "2021", "2012", "1022", "2022", // 2524
    "0111", "0112", "0211", "0212", "0121", "0122", "0221", "0222", // 252C
    "1101", "1102", "1201", "1202", "2101", "2102", "2201", "2202", // 2534
    "1111", "1112", "1211", "1212", "2111", "1121", "2121", "2112", // 253C
    "2211", "1122", "1221", "2212", "1222", "2122", "2221", "2222", // 2544
    "th2", "Th2", "tv2", "Tv2", // 254C
    "0303", "3030", "-", "-", "0330", "-", "-", "0033", "-", "-", "3300", "-", "-", "3003", // 2550
    "-", "-", "-", "-", "-", "-", "-", "-", "-", "-", "-", "-", "-", "-", // 255E
    "-", "a", "a", "a", "a", "-", "-", "-", // 256C..2573
    "0001", "1000", "0100", "0010", "0002", "2000", "0200", "0020", "0201", "1020", "0102", "2010", // 2574
];

/// As peças que desenham `c` numa célula de `largura` × `altura` pixels lógicos, ou `None` se ele fica com a fonte.
pub fn pecas(c: char, largura: f32, altura: f32, escala: f32) -> Option<Vec<Peca>> {
    let u = c as u32;
    if !(0x2500..=0x259f).contains(&u) {
        return None;
    }
    let escala = if escala > 0.0 { escala } else { 1.0 };
    let w = (largura * escala).round().max(1.0);
    let h = (altura * escala).round().max(1.0);
    let mut d = Desenho { escala, out: Vec::new() };
    if u >= 0x2580 {
        blocos(u, w, h, &mut d);
    } else {
        let codigo = LINHAS[(u - 0x2500) as usize];
        linhas(u, codigo, w, h, escala, &mut d)?;
    }
    Some(d.out)
}

struct Desenho {
    escala: f32,
    out: Vec<Peca>,
}

impl Desenho {
    /// Retângulo em pixels da tela.
    fn ret(&mut self, x: f32, y: f32, l: f32, a: f32) {
        self.ret_alfa(x, y, l, a, 1.0);
    }

    fn ret_alfa(&mut self, x: f32, y: f32, l: f32, a: f32, alfa: f32) {
        if l <= 0.0 || a <= 0.0 {
            return;
        }
        let e = self.escala;
        self.out.push(Peca::Ret { x: x / e, y: y / e, l: l / e, a: a / e, alfa });
    }
}

fn linhas(u: u32, codigo: &str, w: f32, h: f32, escala: f32, d: &mut Desenho) -> Option<()> {
    let fino = escala.round().max(1.0);
    let grosso = fino * 2.0;
    let esp = |p: u8| if p == 2 { grosso } else { fino };
    // posição da linha vertical (x) e da horizontal (y) com esta espessura, centradas
    let vx = |t: f32| ((w - t) / 2.0).floor();
    let hy = |t: f32| ((h - t) / 2.0).floor();
    let b = codigo.as_bytes();
    match b[0] {
        b'-' => return None,
        b'a' => {
            let t = fino;
            let (x, y) = (vx(t), hy(t));
            let raio = (w / 2.0).round().max(1.0);
            let e = d.escala;
            let (px, py, l, a, canto) = match u {
                0x256d => (x, y, w - x, h - y, Canto::SupEsq),
                0x256e => (0.0, y, x + t, h - y, Canto::SupDir),
                0x256f => (0.0, 0.0, x + t, y + t, Canto::InfDir),
                _ => (x, 0.0, w - x, y + t, Canto::InfEsq),
            };
            d.out.push(Peca::Arco { x: px / e, y: py / e, l: l / e, a: a / e, espessura: t / e, raio: raio / e, canto });
            return Some(());
        }
        b't' | b'T' => {
            let t = if b[0] == b'T' { grosso } else { fino };
            let n = (b[2] - b'0') as f32;
            let horizontal = b[1] == b'h';
            let total = if horizontal { w } else { h };
            let periodo = total / n;
            let traco = (periodo / 2.0).round().max(1.0);
            for i in 0..n as usize {
                let inicio = (i as f32 * periodo + (periodo - traco) / 2.0).round();
                if horizontal {
                    d.ret(inicio, hy(t), traco, t);
                } else {
                    d.ret(vx(t), inicio, t, traco);
                }
            }
            return Some(());
        }
        _ => {}
    }
    let p: Vec<u8> = b.iter().map(|c| c - b'0').collect();
    let (cima, dir, baixo, esq) = (p[0], p[1], p[2], p[3]);
    if p.contains(&3) {
        return duplas(u, w, h, fino, d);
    }
    // espessura do encontro: a linha mais grossa que passa pelo centro em cada direção
    let t_h = [dir, esq].iter().filter(|&&v| v > 0).map(|&v| esp(v)).fold(0.0, f32::max);
    let t_v = [cima, baixo].iter().filter(|&&v| v > 0).map(|&v| esp(v)).fold(0.0, f32::max);
    if cima > 0 {
        let t = esp(cima);
        let fim = if t_h > 0.0 { hy(t_h) + t_h } else { hy(t) + t };
        d.ret(vx(t), 0.0, t, fim);
    }
    if baixo > 0 {
        let t = esp(baixo);
        let ini = if t_h > 0.0 { hy(t_h) } else { hy(t) };
        d.ret(vx(t), ini, t, h - ini);
    }
    if esq > 0 {
        let t = esp(esq);
        let fim = if t_v > 0.0 { vx(t_v) + t_v } else { vx(t) + t };
        d.ret(0.0, hy(t), fim, t);
    }
    if dir > 0 {
        let t = esp(dir);
        let ini = if t_v > 0.0 { vx(t_v) } else { vx(t) };
        d.ret(ini, hy(t), w - ini, t);
    }
    Some(())
}

/// Linhas duplas retas e os quatro cantos duplos (`═ ║ ╔ ╗ ╚ ╝`).
fn duplas(u: u32, w: f32, h: f32, t: f32, d: &mut Desenho) -> Option<()> {
    let c = ((w - t) / 2.0).floor();
    let cy = ((h - t) / 2.0).floor();
    let o = t; // distância de cada linha ao centro
    let (esq, dir, cima, baixo) = (c - o, c + o, cy - o, cy + o);
    match u {
        0x2550 => {
            d.ret(0.0, cima, w, t);
            d.ret(0.0, baixo, w, t);
        }
        0x2551 => {
            d.ret(esq, 0.0, t, h);
            d.ret(dir, 0.0, t, h);
        }
        0x2554 => {
            // ╔ por fora: em cima e à esquerda
            d.ret(esq, cima, w - esq, t);
            d.ret(esq, cima, t, h - cima);
            d.ret(dir, baixo, w - dir, t);
            d.ret(dir, baixo, t, h - baixo);
        }
        0x2557 => {
            // ╗
            d.ret(0.0, cima, dir + t, t);
            d.ret(dir, cima, t, h - cima);
            d.ret(0.0, baixo, esq + t, t);
            d.ret(esq, baixo, t, h - baixo);
        }
        0x255a => {
            // ╚
            d.ret(esq, baixo, w - esq, t);
            d.ret(esq, 0.0, t, baixo + t);
            d.ret(dir, cima, w - dir, t);
            d.ret(dir, 0.0, t, cima + t);
        }
        0x255d => {
            // ╝
            d.ret(0.0, baixo, dir + t, t);
            d.ret(dir, 0.0, t, baixo + t);
            d.ret(0.0, cima, esq + t, t);
            d.ret(esq, 0.0, t, cima + t);
        }
        _ => return None,
    }
    Some(())
}

fn blocos(u: u32, w: f32, h: f32, d: &mut Desenho) {
    let oitavo_y = |k: f32| (h * k / 8.0).round();
    let oitavo_x = |k: f32| (w * k / 8.0).round();
    let meio_x = (w / 2.0).round();
    let meio_y = (h / 2.0).round();
    match u {
        0x2580 => d.ret(0.0, 0.0, w, meio_y),
        0x2581..=0x2587 => {
            let k = (u - 0x2580) as f32;
            let topo = h - oitavo_y(k);
            d.ret(0.0, topo, w, h - topo);
        }
        0x2588 => d.ret(0.0, 0.0, w, h),
        0x2589..=0x258f => {
            let k = (0x2590 - u) as f32;
            d.ret(0.0, 0.0, oitavo_x(k), h);
        }
        0x2590 => d.ret(meio_x, 0.0, w - meio_x, h),
        0x2591..=0x2593 => d.ret_alfa(0.0, 0.0, w, h, (u - 0x2590) as f32 * 0.25),
        0x2594 => d.ret(0.0, 0.0, w, oitavo_y(1.0)),
        0x2595 => {
            let x = w - oitavo_x(1.0);
            d.ret(x, 0.0, w - x, h);
        }
        _ => {
            // quadrantes: (sup. esq., sup. dir., inf. esq., inf. dir.)
            let (se, sd, ie, id) = match u {
                0x2596 => (false, false, true, false),
                0x2597 => (false, false, false, true),
                0x2598 => (true, false, false, false),
                0x2599 => (true, false, true, true),
                0x259a => (true, false, false, true),
                0x259b => (true, true, true, false),
                0x259c => (true, true, false, true),
                0x259d => (false, true, false, false),
                0x259e => (false, true, true, false),
                _ => (false, true, true, true),
            };
            if se {
                d.ret(0.0, 0.0, meio_x, meio_y);
            }
            if sd {
                d.ret(meio_x, 0.0, w - meio_x, meio_y);
            }
            if ie {
                d.ret(0.0, meio_y, meio_x, h - meio_y);
            }
            if id {
                d.ret(meio_x, meio_y, w - meio_x, h - meio_y);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rets(c: char) -> Vec<(f32, f32, f32, f32)> {
        pecas(c, 7.0, 20.0, 1.0)
            .unwrap()
            .into_iter()
            .map(|p| match p {
                Peca::Ret { x, y, l, a, .. } => (x, y, l, a),
                Peca::Arco { .. } => panic!("arco"),
            })
            .collect()
    }

    #[test]
    fn linhas_encostam_nas_bordas() {
        // ─: duas metades que cobrem a largura toda na altura do meio
        let r = rets('─');
        assert_eq!(r, vec![(0.0, 9.0, 4.0, 1.0), (3.0, 9.0, 4.0, 1.0)]);
        // │: de cima a baixo
        assert_eq!(rets('│'), vec![(3.0, 0.0, 1.0, 10.0), (3.0, 9.0, 1.0, 11.0)]);
        // ┃ grossa
        assert!(rets('┃').iter().all(|&(_, _, l, _)| l == 2.0));
    }

    #[test]
    fn cantos_e_cruzamentos() {
        // ┌: braço para baixo e para a direita, emendados no centro
        assert_eq!(rets('┌'), vec![(3.0, 9.0, 1.0, 11.0), (3.0, 9.0, 4.0, 1.0)]);
        assert_eq!(rets('┼').len(), 4);
        assert_eq!(rets('╋').len(), 4);
        assert_eq!(rets('╴'), vec![(0.0, 9.0, 4.0, 1.0)]);
    }

    #[test]
    fn arcos() {
        let p = pecas('╭', 7.0, 20.0, 1.0).unwrap();
        assert_eq!(p, vec![Peca::Arco { x: 3.0, y: 9.0, l: 4.0, a: 11.0, espessura: 1.0, raio: 4.0, canto: Canto::SupEsq }]);
        assert!(matches!(pecas('╯', 7.0, 20.0, 1.0).unwrap()[0], Peca::Arco { canto: Canto::InfDir, .. }));
    }

    #[test]
    fn blocos_e_quadrantes() {
        assert_eq!(rets('█'), vec![(0.0, 0.0, 7.0, 20.0)]);
        assert_eq!(rets('▀'), vec![(0.0, 0.0, 7.0, 10.0)]);
        assert_eq!(rets('▄'), vec![(0.0, 10.0, 7.0, 10.0)]);
        assert_eq!(rets('▌'), vec![(0.0, 0.0, 4.0, 20.0)]);
        assert_eq!(rets('▐'), vec![(4.0, 0.0, 3.0, 20.0)]);
        assert_eq!(rets('▛').len(), 3);
        assert_eq!(rets('▝'), vec![(4.0, 0.0, 3.0, 10.0)]);
        match pecas('▒', 7.0, 20.0, 1.0).unwrap()[0] {
            Peca::Ret { alfa, .. } => assert_eq!(alfa, 0.5),
            _ => panic!(),
        }
    }

    #[test]
    fn duplas_e_tracejadas() {
        assert_eq!(rets('═'), vec![(0.0, 8.0, 7.0, 1.0), (0.0, 10.0, 7.0, 1.0)]);
        assert_eq!(rets('╔').len(), 4);
        assert_eq!(rets('┄').len(), 3);
        assert_eq!(rets('╎').len(), 2);
    }

    #[test]
    fn com_a_fonte() {
        assert!(pecas('╱', 7.0, 20.0, 1.0).is_none());
        assert!(pecas('╬', 7.0, 20.0, 1.0).is_none());
        assert!(pecas('╞', 7.0, 20.0, 1.0).is_none());
        assert!(pecas('a', 7.0, 20.0, 1.0).is_none());
        assert!(pecas('●', 7.0, 20.0, 1.0).is_none());
    }

    #[test]
    fn tela_com_escala() {
        // em escala 2 as medidas lógicas continuam inteiras ou meias
        let p = pecas('─', 7.0, 20.0, 2.0).unwrap();
        for peca in p {
            if let Peca::Ret { y, a, .. } = peca {
                assert_eq!(a, 1.0); // 2 pixels da tela
                assert_eq!(y * 2.0, (y * 2.0).round());
            }
        }
    }
}
