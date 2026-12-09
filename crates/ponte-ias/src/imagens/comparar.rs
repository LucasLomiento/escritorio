//! O `comparar_imagens` por dentro: os pixels que mudam entre duas imagens, agrupados em regiões, e a imagem da
//! diferença (a segunda escurecida, os pixels diferentes em magenta e as regiões em ciano).

use image::{Rgba, RgbaImage};

/// O máximo de regiões listadas (as maiores).
pub const MAX_REGIOES: usize = 20;

/// Uma região alterada: o retângulo (exato) dos pixels diferentes dela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regiao {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// Quantos pixels diferentes tem.
    pub pixels: u64,
}

impl Regiao {
    fn fim(&self) -> (u32, u32) {
        (self.x + self.w, self.y + self.h)
    }

    fn juntar(&mut self, o: &Regiao) {
        let (fx, fy) = (self.fim().0.max(o.fim().0), self.fim().1.max(o.fim().1));
        self.x = self.x.min(o.x);
        self.y = self.y.min(o.y);
        self.w = fx - self.x;
        self.h = fy - self.y;
        self.pixels += o.pixels;
    }

    /// A distância entre as duas (0 se encostam ou se cruzam), no eixo que mais separa.
    fn distancia(&self, o: &Regiao) -> u32 {
        let dx = if o.x >= self.fim().0 { o.x - self.fim().0 } else { self.x.saturating_sub(o.fim().0) };
        let dy = if o.y >= self.fim().1 { o.y - self.fim().1 } else { self.y.saturating_sub(o.fim().1) };
        dx.max(dy)
    }
}

/// O resultado da comparação (na área comum às duas, a partir do canto de cima à esquerda).
#[derive(Debug)]
pub struct Comparacao {
    pub largura: u32,
    pub altura: u32,
    pub diferentes: u64,
    /// As maiores regiões (até [`MAX_REGIOES`]), da maior para a menor.
    pub regioes: Vec<Regiao>,
    /// Quantas regiões menores ficaram de fora da lista.
    pub outras: usize,
    mascara: Vec<bool>,
}

impl Comparacao {
    pub fn total(&self) -> u64 {
        self.largura as u64 * self.altura as u64
    }

    fn difere(&self, x: u32, y: u32) -> bool {
        self.mascara[(y * self.largura + x) as usize]
    }
}

/// Compara pixel a pixel: diferente quando algum canal (com o alfa) muda mais que `tolerancia`. As regiões: a máscara
/// reduzida a células (de 1 pixel nas imagens até 512, maiores acima), as células vizinhas (com as diagonais) formam
/// um grupo, e grupos a até 8 pixels (ou 2 células) um do outro se juntam.
pub fn comparar(a: &RgbaImage, b: &RgbaImage, tolerancia: u8) -> Comparacao {
    let (w, h) = (a.width().min(b.width()), a.height().min(b.height()));
    let mut mascara = vec![false; (w as usize) * (h as usize)];
    let mut diferentes = 0u64;
    for y in 0..h {
        for x in 0..w {
            let (p, q) = (a.get_pixel(x, y), b.get_pixel(x, y));
            if (0..4).any(|k| p[k].abs_diff(q[k]) > tolerancia) {
                mascara[(y * w + x) as usize] = true;
                diferentes += 1;
            }
        }
    }
    let mut c = Comparacao { largura: w, altura: h, diferentes, regioes: Vec::new(), outras: 0, mascara };
    if diferentes > 0 {
        let mut r = regioes(&c);
        c.outras = r.len().saturating_sub(MAX_REGIOES);
        r.truncate(MAX_REGIOES);
        c.regioes = r;
    }
    c
}

fn regioes(c: &Comparacao) -> Vec<Regiao> {
    let (w, h) = (c.largura, c.altura);
    let f = w.max(h).div_ceil(512).max(1);
    let (cw, ch) = (w.div_ceil(f), h.div_ceil(f));
    // cada célula: a região exata dos pixels diferentes dentro dela
    let mut celulas: Vec<Option<Regiao>> = vec![None; (cw * ch) as usize];
    for y in 0..h {
        for x in 0..w {
            if c.difere(x, y) {
                let r = Regiao { x, y, w: 1, h: 1, pixels: 1 };
                let cel = &mut celulas[((y / f) * cw + x / f) as usize];
                match cel {
                    Some(e) => e.juntar(&r),
                    None => *cel = Some(r),
                }
            }
        }
    }
    // os grupos de células vizinhas (8 vizinhas)
    let mut visto = vec![false; celulas.len()];
    let mut grupos = Vec::new();
    for inicio in 0..celulas.len() {
        if visto[inicio] || celulas[inicio].is_none() {
            continue;
        }
        visto[inicio] = true;
        let mut pilha = vec![inicio];
        let mut g: Option<Regiao> = None;
        while let Some(i) = pilha.pop() {
            let r = celulas[i].expect("célula marcada");
            match &mut g {
                Some(e) => e.juntar(&r),
                None => g = Some(r),
            }
            let (cx, cy) = ((i as u32 % cw) as i64, (i as u32 / cw) as i64);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (nx, ny) = (cx + dx, cy + dy);
                    if nx < 0 || ny < 0 || nx >= cw as i64 || ny >= ch as i64 {
                        continue;
                    }
                    let n = (ny as u32 * cw + nx as u32) as usize;
                    if !visto[n] && celulas[n].is_some() {
                        visto[n] = true;
                        pilha.push(n);
                    }
                }
            }
        }
        grupos.extend(g);
    }
    // junta os grupos perto um do outro, até não sobrar nenhum par perto
    let perto = 8u32.max(2 * f);
    loop {
        let mut juntou = false;
        let mut i = 0;
        while i < grupos.len() {
            let mut j = i + 1;
            while j < grupos.len() {
                if grupos[i].distancia(&grupos[j]) <= perto {
                    let o = grupos.swap_remove(j);
                    grupos[i].juntar(&o);
                    juntou = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !juntou {
            break;
        }
    }
    grupos.sort_by(|a, b| b.pixels.cmp(&a.pixels).then((a.y, a.x).cmp(&(b.y, b.x))));
    grupos
}

const MAGENTA: Rgba<u8> = Rgba([255, 0, 255, 255]);
const CIANO: Rgba<u8> = Rgba([0, 255, 255, 255]);

/// A imagem da diferença em `1/escala` do tamanho: cada pixel é magenta se algum pixel do bloco dele mudou, senão o
/// pixel de `b` (sobre cinza, se transparente) escurecido; as regiões em volta, em ciano.
pub fn desenhar(b: &RgbaImage, c: &Comparacao, escala: u32) -> RgbaImage {
    let s = escala.max(1);
    let (w, h) = (c.largura.div_ceil(s).max(1), c.altura.div_ceil(s).max(1));
    let mut out = RgbaImage::new(w, h);
    for oy in 0..h {
        for ox in 0..w {
            let (x0, y0) = (ox * s, oy * s);
            let mudou = (y0..(y0 + s).min(c.altura)).any(|y| (x0..(x0 + s).min(c.largura)).any(|x| c.difere(x, y)));
            let p = if mudou {
                MAGENTA
            } else if x0 < c.largura && y0 < c.altura {
                let q = b.get_pixel(x0, y0);
                let canal = |k: usize| {
                    let sobre_cinza = (q[k] as u32 * q[3] as u32 + 128 * (255 - q[3] as u32)) / 255;
                    (24 + sobre_cinza * 35 / 100) as u8
                };
                Rgba([canal(0), canal(1), canal(2), 255])
            } else {
                Rgba([0, 0, 0, 255])
            };
            out.put_pixel(ox, oy, p);
        }
    }
    let grossura = if w.max(h) >= 1000 { 2 } else { 1 };
    for r in &c.regioes {
        // o contorno por fora dos pixels da região (um pixel de folga)
        let x0 = (r.x / s) as i64 - 1;
        let y0 = (r.y / s) as i64 - 1;
        let x1 = ((r.x + r.w - 1) / s) as i64 + 1;
        let y1 = ((r.y + r.h - 1) / s) as i64 + 1;
        for t in 0..grossura as i64 {
            retangulo(&mut out, x0 - t, y0 - t, x1 + t, y1 + t);
        }
    }
    out
}

fn retangulo(img: &mut RgbaImage, x0: i64, y0: i64, x1: i64, y1: i64) {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let mut pintar = |x: i64, y: i64| {
        if x >= 0 && y >= 0 && x < w && y < h {
            img.put_pixel(x as u32, y as u32, CIANO);
        }
    };
    for x in x0..=x1 {
        pintar(x, y0);
        pintar(x, y1);
    }
    for y in y0..=y1 {
        pintar(x0, y);
        pintar(x1, y);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn fundo() -> RgbaImage {
        RgbaImage::from_fn(80, 60, |x, y| Rgba([(x * 3) as u8, (y * 4) as u8, 90, 255]))
    }

    #[test]
    fn iguais_dao_zero() {
        let c = comparar(&fundo(), &fundo(), 0);
        assert_eq!((c.diferentes, c.total(), c.regioes.len(), c.outras), (0, 4800, 0, 0));
        // dentro da tolerância também
        let mut b2 = fundo();
        let p = *b2.get_pixel(3, 3);
        b2.put_pixel(3, 3, Rgba([p[0] + 5, p[1], p[2], 255]));
        assert_eq!(comparar(&fundo(), &b2, 8).diferentes, 0);
        assert_eq!(comparar(&fundo(), &b2, 4).diferentes, 1);
    }

    #[test]
    fn um_bloco_mudado_vira_uma_regiao_no_lugar_certo() {
        let mut b = fundo();
        for y in 5..12 {
            for x in 10..20 {
                b.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
        }
        let c = comparar(&fundo(), &b, 8);
        assert_eq!(c.diferentes, 70);
        assert_eq!(c.regioes, [Regiao { x: 10, y: 5, w: 10, h: 7, pixels: 70 }]);
        let d = desenhar(&b, &c, 1);
        assert_eq!(d.dimensions(), (80, 60));
        assert_eq!(*d.get_pixel(12, 7), MAGENTA);
        // o contorno por fora
        assert_eq!(*d.get_pixel(9, 4), CIANO);
        assert_eq!(*d.get_pixel(20, 12), CIANO);
        // o resto escurecido
        let q = d.get_pixel(50, 40);
        assert!(q[0] < b.get_pixel(50, 40)[0] && q[3] == 255);
        // em escala menor, o bloco continua magenta
        let pequena = desenhar(&b, &c, 4);
        assert_eq!(pequena.dimensions(), (20, 15));
        assert_eq!(*pequena.get_pixel(3, 2), MAGENTA);
    }

    #[test]
    fn mudancas_perto_se_juntam_e_longe_ficam_separadas() {
        let mut b = fundo();
        // dois pontos a 5 pixels um do outro: uma região; outro longe: outra
        for (x, y) in [(10, 10), (15, 10), (70, 50), (71, 50)] {
            b.put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
        let c = comparar(&fundo(), &b, 8);
        assert_eq!(c.regioes.len(), 2);
        assert_eq!(c.regioes[0], Regiao { x: 10, y: 10, w: 6, h: 1, pixels: 2 });
        assert_eq!(c.regioes[1], Regiao { x: 70, y: 50, w: 2, h: 1, pixels: 2 });
    }

    #[test]
    fn so_as_maiores_regioes_e_a_area_comum() {
        let a = RgbaImage::from_pixel(300, 40, Rgba([0, 0, 0, 255]));
        let mut b = RgbaImage::from_pixel(310, 30, Rgba([0, 0, 0, 255]));
        // 25 pontos bem separados; o primeiro maior
        for i in 0..25 {
            b.put_pixel(i * 12, 5, Rgba([255, 0, 0, 255]));
        }
        b.put_pixel(1, 5, Rgba([255, 0, 0, 255]));
        let c = comparar(&a, &b, 8);
        assert_eq!((c.largura, c.altura), (300, 30));
        assert_eq!(c.regioes.len(), MAX_REGIOES);
        assert_eq!(c.outras, 5);
        assert_eq!(c.regioes[0], Regiao { x: 0, y: 5, w: 2, h: 1, pixels: 2 });
    }
}
