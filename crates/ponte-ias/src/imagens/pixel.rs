//! O `pixelizar_imagem` por dentro: tirar o fundo, achar a grade de uma imagem de pixel art ampliada e reduzir cada
//! célula à cor dominante (a moda, não a média: as bordas ficam nítidas).

use std::collections::HashMap;
use std::collections::VecDeque;

use image::{Rgba, RgbaImage};

/// Um pixel conta como transparente com o alfa abaixo disto.
pub const ALFA_MINIMO: u8 = 128;

/// A diferença (no canal que mais muda) a partir da qual dois pixels vizinhos fazem uma borda, na detecção da grade.
const LIMIAR_BORDA: u8 = 32;

/// Na detecção da grade, a parte das bordas que precisa cair nas linhas da grade.
const CONFIANCA_MINIMA: f32 = 0.8;

/// A maior célula que a detecção procura.
const MAX_CELULA: u32 = 256;

/// O pixel com o transparente normalizado (todo transparente vira `[0, 0, 0, 0]`).
fn norm(p: Rgba<u8>) -> [u8; 4] {
    if p[3] < ALFA_MINIMO { [0; 4] } else { [p[0], p[1], p[2], 255] }
}

/// A diferença entre duas cores: a do canal que mais muda (0 a 255).
pub fn diferenca(a: [u8; 4], b: [u8; 4]) -> u8 {
    (0..4).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0)
}

/// Fundo `auto`: a partir de cada canto (opaco), pinta de transparente a área ligada a ele (vizinhos de lado) com a
/// cor até `tolerancia` da cor do canto. Uma área da mesma cor cercada pelo desenho fica. Devolve quantos pixels
/// ficaram transparentes.
pub fn fundo_auto(img: &mut RgbaImage, tolerancia: u8) -> usize {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return 0;
    }
    let mut visto = vec![false; (w * h) as usize];
    let mut total = 0;
    for (cx, cy) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        let semente = norm(*img.get_pixel(cx, cy));
        if semente[3] == 0 || visto[(cy * w + cx) as usize] {
            continue;
        }
        let mut fila = VecDeque::from([(cx, cy)]);
        visto[(cy * w + cx) as usize] = true;
        while let Some((x, y)) = fila.pop_front() {
            img.put_pixel(x, y, Rgba([0, 0, 0, 0]));
            total += 1;
            let vizinhos = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
            for (nx, ny) in vizinhos {
                if nx >= w || ny >= h || visto[(ny * w + nx) as usize] {
                    continue;
                }
                let p = norm(*img.get_pixel(nx, ny));
                if p[3] != 0 && diferenca(p, semente) <= tolerancia {
                    visto[(ny * w + nx) as usize] = true;
                    fila.push_back((nx, ny));
                }
            }
        }
    }
    total
}

/// Fundo de uma cor: todo pixel até `tolerancia` dela fica transparente. Devolve quantos.
pub fn fundo_cor(img: &mut RgbaImage, cor: [u8; 3], tolerancia: u8) -> usize {
    let alvo = [cor[0], cor[1], cor[2], 255];
    let mut total = 0;
    for p in img.pixels_mut() {
        let n = norm(*p);
        if n[3] != 0 && diferenca(n, alvo) <= tolerancia {
            *p = Rgba([0, 0, 0, 0]);
            total += 1;
        }
    }
    total
}

/// A grade de uma imagem de pixel art ampliada.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    /// O tamanho de uma célula (um pixel da arte), em pixels da imagem.
    pub celula: u32,
    /// Onde começa a primeira célula inteira (as bordas de um recorte podem cortar uma célula).
    pub ox: u32,
    pub oy: u32,
    /// A parte das bordas que caiu nas linhas da grade (0 a 1).
    pub confianca: f32,
}

/// Acha a grade pelas bordas: numa imagem ampliada sem suavizar, as mudanças de cor entre colunas (e entre linhas)
/// vizinhas só acontecem nas linhas da grade, a cada `celula` pixels. Para cada tamanho de 2 a 256, a melhor posição da
/// grade e a parte das bordas que cai nela; vale o maior tamanho com pelo menos 80% das bordas (os divisores dele
/// também passam; os múltiplos, não). Sem bordas suficientes ou sem nenhum tamanho que passe: `None`.
pub fn detectar_grade(img: &RgbaImage) -> Option<Grade> {
    let (w, h) = img.dimensions();
    if w < 4 || h < 4 {
        return None;
    }
    // ex[x]: em quantas linhas o pixel x difere do x-1; ey[y], o mesmo entre as linhas
    let mut ex = vec![0u64; w as usize];
    let mut ey = vec![0u64; h as usize];
    for y in 0..h {
        for x in 0..w {
            let p = norm(*img.get_pixel(x, y));
            if x > 0 && diferenca(p, norm(*img.get_pixel(x - 1, y))) > LIMIAR_BORDA {
                ex[x as usize] += 1;
            }
            if y > 0 && diferenca(p, norm(*img.get_pixel(x, y - 1))) > LIMIAR_BORDA {
                ey[y as usize] += 1;
            }
        }
    }
    let total: u64 = ex.iter().sum::<u64>() + ey.iter().sum::<u64>();
    if total < 4 {
        return None;
    }
    // a posição da grade com mais bordas, e quantas
    let melhor = |e: &[u64], k: u32| -> (u32, u64) {
        let mut acc = vec![0u64; k as usize];
        for (i, n) in e.iter().enumerate() {
            acc[i % k as usize] += n;
        }
        let mut m = (0u32, 0u64);
        for (o, n) in acc.iter().enumerate() {
            if *n > m.1 {
                m = (o as u32, *n);
            }
        }
        m
    };
    let max = (w.min(h) / 2).min(MAX_CELULA);
    let mut achada = None;
    for k in 2..=max {
        let (ox, nx) = melhor(&ex, k);
        let (oy, ny) = melhor(&ey, k);
        let confianca = (nx + ny) as f32 / total as f32;
        if confianca >= CONFIANCA_MINIMA {
            achada = Some(Grade { celula: k, ox, oy, confianca });
        }
    }
    achada
}

/// As faixas (início, fim) de uma grade de `k` começando em `o` num eixo de `total` pixels. As células cortadas na
/// beirada entram se tiverem pelo menos metade do tamanho.
pub fn faixas_da_grade(total: u32, k: u32, o: u32) -> Vec<(u32, u32)> {
    let mut v = Vec::new();
    let o = o % k.max(1);
    if o > 0 && o * 2 >= k {
        v.push((0, o));
    }
    let mut x = o;
    while x < total {
        let fim = (x + k).min(total);
        if fim - x == k || (fim - x) * 2 >= k {
            v.push((x, fim));
        }
        x += k;
    }
    v
}

/// As faixas de `n` células iguais (arredondadas) num eixo de `total` pixels.
pub fn faixas_iguais(total: u32, n: u32) -> Vec<(u32, u32)> {
    let n = n.max(1) as u64;
    let t = total as u64;
    (0..n).map(|i| (((i * t + n / 2) / n) as u32, (((i + 1) * t + n / 2) / n) as u32)).map(|(a, b)| (a, b.max(a + 1).min(total.max(a + 1)))).collect()
}

/// Reduz a imagem: cada célula (faixa de x × faixa de y) vira um pixel com a cor dominante dela, olhando só o miolo
/// (um quinto de cada lado sai, nas células de 5 pixels ou mais: a borda de uma ampliação suavizada mistura as cores).
/// Com mais pixels transparentes que opacos, a célula fica transparente; senão os transparentes não contam. A cor
/// dominante: as cores parecidas (os 5 bits de cima de cada canal) contam juntas, e a célula fica com a média do grupo
/// que mais aparece (no empate, o que aparece primeiro). O alfa sai 0 ou 255.
pub fn reduzir(img: &RgbaImage, xs: &[(u32, u32)], ys: &[(u32, u32)]) -> RgbaImage {
    let miolo = |(a, b): (u32, u32)| {
        let n = b.saturating_sub(a);
        let m = if n >= 5 { n / 5 } else { 0 };
        (a + m, b - m)
    };
    let mut out = RgbaImage::new(xs.len() as u32, ys.len() as u32);
    let mut grupos: HashMap<u16, (u32, u32, [u64; 3])> = HashMap::new();
    for (j, fy) in ys.iter().enumerate() {
        let (y0, y1) = miolo(*fy);
        for (i, fx) in xs.iter().enumerate() {
            let (x0, x1) = miolo(*fx);
            grupos.clear();
            let (mut transparentes, mut ordem) = (0u32, 0u32);
            for y in y0..y1.min(img.height()) {
                for x in x0..x1.min(img.width()) {
                    let p = img.get_pixel(x, y);
                    if p[3] < ALFA_MINIMO {
                        transparentes += 1;
                        continue;
                    }
                    let chave = ((p[0] as u16 >> 3) << 10) | ((p[1] as u16 >> 3) << 5) | (p[2] as u16 >> 3);
                    let g = grupos.entry(chave).or_insert_with(|| {
                        ordem += 1;
                        (0, ordem, [0; 3])
                    });
                    g.0 += 1;
                    for k in 0..3 {
                        g.2[k] += p[k] as u64;
                    }
                }
            }
            let opacos: u32 = grupos.values().map(|g| g.0).sum();
            let cor = if opacos == 0 || transparentes > opacos {
                Rgba([0, 0, 0, 0])
            } else {
                let g = grupos.values().max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1))).expect("há opacos");
                let n = g.0 as u64;
                Rgba([((g.2[0] + n / 2) / n) as u8, ((g.2[1] + n / 2) / n) as u8, ((g.2[2] + n / 2) / n) as u8, 255])
            };
            out.put_pixel(i as u32, j as u32, cor);
        }
    }
    out
}

/// Amplia sem suavizar (cada pixel vira um quadrado de `escala`).
pub fn ampliar(img: &RgbaImage, escala: u32) -> RgbaImage {
    let e = escala.max(1);
    RgbaImage::from_fn(img.width() * e, img.height() * e, |x, y| *img.get_pixel(x / e, y / e))
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    /// Um sprite 8×8 com detalhes em posições pares e ímpares (para nenhum múltiplo da célula passar por ela), com um
    /// fundo verde-claro nas beiradas e um "buraco" da cor do fundo cercado pelo desenho.
    pub fn sprite() -> RgbaImage {
        const F: [u8; 4] = [200, 240, 200, 255];
        const P: [u8; 4] = [20, 20, 30, 255];
        const V: [u8; 4] = [220, 40, 40, 255];
        const A: [u8; 4] = [250, 210, 60, 255];
        let mapa = ["........", ".PPPPPP.", ".PVVAVP.", ".PV..VP.", ".PA..VP.", ".PVVVAP.", ".PPPPPP.", "...P...."];
        RgbaImage::from_fn(8, 8, |x, y| {
            Rgba(match mapa[y as usize].as_bytes()[x as usize] {
                b'P' => P,
                b'V' => V,
                b'A' => A,
                _ => F,
            })
        })
    }

    #[test]
    fn acha_a_grade_de_um_sprite_ampliado() {
        for k in [4, 7] {
            let grande = ampliar(&sprite(), k);
            let g = detectar_grade(&grande).unwrap_or_else(|| panic!("sem grade em ×{k}"));
            assert_eq!((g.celula, g.ox, g.oy), (k, 0, 0), "×{k}: {g:?}");
            assert!(g.confianca > 0.99);
            let xs = faixas_da_grade(grande.width(), g.celula, g.ox);
            let ys = faixas_da_grade(grande.height(), g.celula, g.oy);
            assert_eq!(reduzir(&grande, &xs, &ys), sprite());
        }
    }

    #[test]
    fn acha_a_grade_de_um_recorte_deslocado() {
        // 3 pixels cortados na esquerda e 2 em cima de um ×5: a grade começa em 2 e em 3
        let grande = ampliar(&sprite(), 5);
        let recorte = image::imageops::crop_imm(&grande, 3, 2, 37, 38).to_image();
        let g = detectar_grade(&recorte).unwrap();
        assert_eq!((g.celula, g.ox, g.oy), (5, 2, 3));
        let xs = faixas_da_grade(recorte.width(), 5, 2);
        // a célula cortada de 2 pixels na esquerda sai (menos de metade); a de cima, de 3, fica
        assert_eq!(xs[0], (2, 7));
        assert_eq!(faixas_da_grade(recorte.height(), 5, 3)[0], (0, 3));
    }

    #[test]
    fn sem_grade_numa_imagem_sem_padrao() {
        // um degradê com ruído: borda em toda coluna
        let img = RgbaImage::from_fn(64, 64, |x, y| Rgba([(x * 4) as u8, ((x * 37 + y * 91) % 256) as u8, (y * 4) as u8, 255]));
        assert_eq!(detectar_grade(&img), None);
        // uma cor só: nenhuma borda
        assert_eq!(detectar_grade(&RgbaImage::from_pixel(32, 32, Rgba([1, 2, 3, 255]))), None);
    }

    #[test]
    fn a_moda_mantem_as_bordas() {
        // uma ampliação "suavizada" (cada célula 6×6 com a borda de 1 pixel misturada): a moda devolve as cores puras
        let s = sprite();
        let mut borrada = ampliar(&s, 6);
        for y in 0..borrada.height() {
            for x in 0..borrada.width() {
                if x % 6 == 0 && x > 0 {
                    let (a, b) = (s.get_pixel(x / 6 - 1, y / 6), s.get_pixel(x / 6, y / 6));
                    let m = Rgba([((a[0] as u16 + b[0] as u16) / 2) as u8, ((a[1] as u16 + b[1] as u16) / 2) as u8, ((a[2] as u16 + b[2] as u16) / 2) as u8, 255]);
                    borrada.put_pixel(x, y, m);
                }
            }
        }
        let r = reduzir(&borrada, &faixas_iguais(48, 8), &faixas_iguais(48, 8));
        assert_eq!(r, s);
        // com mais de uma cor na célula (sem miolo: 2×2), fica a que mais aparece; uma média faria uma cor nova
        let mut img = RgbaImage::from_pixel(4, 2, Rgba([0, 0, 0, 255]));
        img.put_pixel(1, 1, Rgba([255, 255, 255, 255]));
        img.put_pixel(2, 0, Rgba([255, 255, 255, 255]));
        img.put_pixel(3, 0, Rgba([255, 255, 255, 255]));
        img.put_pixel(3, 1, Rgba([255, 255, 255, 255]));
        let r = reduzir(&img, &faixas_iguais(4, 2), &faixas_iguais(2, 1));
        assert_eq!((r.get_pixel(0, 0).0, r.get_pixel(1, 0).0), ([0, 0, 0, 255], [255, 255, 255, 255]));
    }

    #[test]
    fn celula_mais_transparente_fica_transparente() {
        let mut img = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 0]));
        img.put_pixel(0, 0, Rgba([9, 9, 9, 255]));
        // na outra célula, 3 opacos e 1 transparente: a cor dos opacos
        for (x, y) in [(2, 0), (3, 0), (2, 1)] {
            img.put_pixel(x, y, Rgba([50, 60, 70, 255]));
        }
        let r = reduzir(&img, &faixas_iguais(4, 2), &faixas_iguais(4, 2));
        assert_eq!(r.get_pixel(0, 0).0, [0, 0, 0, 0]);
        assert_eq!(r.get_pixel(1, 0).0, [50, 60, 70, 255]);
    }

    #[test]
    fn fundo_auto_tira_o_de_fora_e_deixa_o_cercado() {
        let mut s = sprite();
        let n = fundo_auto(&mut s, 24);
        // o fundo de fora (cantos) sai; o buraco 2×2 no meio do desenho, da mesma cor, fica
        assert_eq!(s.get_pixel(0, 0)[3], 0);
        assert_eq!(s.get_pixel(7, 7)[3], 0);
        assert_eq!(s.get_pixel(3, 3).0, [200, 240, 200, 255]);
        assert_eq!(s.get_pixel(4, 4).0, [200, 240, 200, 255]);
        assert_eq!(s.get_pixel(1, 1).0, [20, 20, 30, 255]);
        let fundo_total = sprite().pixels().filter(|p| p.0 == [200, 240, 200, 255]).count();
        assert_eq!(n, fundo_total - 4);
        // com tolerância: um fundo com ruído leve também sai
        let mut ruido = RgbaImage::from_fn(10, 10, |x, y| Rgba([100 + ((x + y) % 3) as u8 * 5, 100, 100, 255]));
        ruido.put_pixel(5, 5, Rgba([0, 0, 0, 255]));
        assert_eq!(fundo_auto(&mut ruido, 24), 99);
        assert_eq!(fundo_auto(&mut sprite(), 0), fundo_total - 4);
    }

    #[test]
    fn fundo_de_uma_cor_sai_em_todo_lugar() {
        let mut s = sprite();
        let n = fundo_cor(&mut s, [205, 235, 205], 10);
        assert_eq!(n, sprite().pixels().filter(|p| p.0 == [200, 240, 200, 255]).count());
        assert_eq!(s.get_pixel(3, 3)[3], 0);
        assert_eq!(fundo_cor(&mut sprite(), [205, 235, 205], 2), 0);
    }

    #[test]
    fn faixas() {
        assert_eq!(faixas_iguais(10, 3), [(0, 3), (3, 7), (7, 10)]);
        assert_eq!(faixas_iguais(4, 4), [(0, 1), (1, 2), (2, 3), (3, 4)]);
        assert_eq!(faixas_da_grade(10, 4, 0), [(0, 4), (4, 8), (8, 10)]);
        assert_eq!(faixas_da_grade(9, 4, 0), [(0, 4), (4, 8)]);
    }
}
