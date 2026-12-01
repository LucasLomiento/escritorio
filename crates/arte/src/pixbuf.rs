//! Buffer de pixels RGBA (port de `client/src/art/core/pixbuf.ts`): toda a arte é composta aqui. Só as operações
//! que o personagem usa.

use crate::cor::{Cor, clamp_u8, outline_for};

/// Paleta de um template ASCII: caractere → cor (ausente = não desenha).
#[derive(Clone, Debug)]
pub struct Paleta([Option<Cor>; 128]);

impl Paleta {
    /// Paleta com as entradas dadas; uma letra repetida fica com a última cor (como `{ ...pal, a: cor }`).
    pub fn new(entradas: &[(char, Cor)]) -> Self {
        let mut p = Paleta([None; 128]);
        for &(ch, cor) in entradas {
            p.0[ch as usize & 127] = Some(cor);
        }
        p
    }

    pub fn com(mut self, ch: char, cor: Cor) -> Self {
        self.0[ch as usize & 127] = Some(cor);
        self
    }

    pub fn get(&self, ch: u8) -> Option<Cor> {
        if ch < 128 { self.0[ch as usize] } else { None }
    }
}

/// Buffer RGBA não pré-multiplicado, linha a linha (o mesmo layout do `ImageData`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelBuf {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u8>,
    /// Origem de desenho: as operações de pintura somam (ox, oy); outline e crop usam coordenadas absolutas.
    pub ox: i32,
    pub oy: i32,
}

impl PixelBuf {
    pub fn new(w: i32, h: i32) -> Self {
        PixelBuf {
            w,
            h,
            data: vec![0; (w.max(0) * h.max(0) * 4) as usize],
            ox: 0,
            oy: 0,
        }
    }

    pub fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    fn idx(&self, x: i32, y: i32) -> usize {
        ((y * self.w + x) * 4) as usize
    }

    /// Alfa do pixel (com a origem), 0 fora do buffer.
    pub fn alpha(&self, x: i32, y: i32) -> u8 {
        let xi = x + self.ox;
        let yi = y + self.oy;
        if !self.inside(xi, yi) {
            return 0;
        }
        self.data[self.idx(xi, yi) + 3]
    }

    /// RGB do pixel como `0xRRGGBB`, ou -1 fora do buffer (o `pixelKey` do render.ts).
    pub fn rgb_key(&self, x: i32, y: i32) -> i64 {
        let xi = x + self.ox;
        let yi = y + self.oy;
        if !self.inside(xi, yi) {
            return -1;
        }
        let i = self.idx(xi, yi);
        ((self.data[i] as i64) << 16) | ((self.data[i + 1] as i64) << 8) | self.data[i + 2] as i64
    }

    /// Pinta um pixel; cores com alfa < 255 são compostas por cima (source-over).
    pub fn set(&mut self, x: i32, y: i32, c: Cor) {
        let xi = x + self.ox;
        let yi = y + self.oy;
        if !self.inside(xi, yi) {
            return;
        }
        self.blend(xi, yi, c);
    }

    /// `set` com cor opcional (paleta sem a letra = não desenha).
    pub fn set_opt(&mut self, x: i32, y: i32, c: Option<Cor>) {
        if let Some(c) = c {
            self.set(x, y, c);
        }
    }

    fn blend(&mut self, x: i32, y: i32, c: Cor) {
        let i = self.idx(x, y);
        let [r, g, b, a] = c;
        let d = &mut self.data;
        if a == 255 {
            d[i] = r;
            d[i + 1] = g;
            d[i + 2] = b;
            d[i + 3] = 255;
            return;
        }
        if a == 0 {
            return;
        }
        let sa = a as f64 / 255.0;
        let da = d[i + 3] as f64 / 255.0;
        let oa = sa + da * (1.0 - sa);
        d[i] = clamp_u8((r as f64 * sa + d[i] as f64 * da * (1.0 - sa)) / oa);
        d[i + 1] = clamp_u8((g as f64 * sa + d[i + 1] as f64 * da * (1.0 - sa)) / oa);
        d[i + 2] = clamp_u8((b as f64 * sa + d[i + 2] as f64 * da * (1.0 - sa)) / oa);
        d[i + 3] = clamp_u8(oa * 255.0);
    }

    /// Pinta POR BAIXO do que já existe (destination-over), para sombras de contato.
    pub fn under(&mut self, x: i32, y: i32, c: Cor) {
        let xi = x + self.ox;
        let yi = y + self.oy;
        if !self.inside(xi, yi) {
            return;
        }
        let i = self.idx(xi, yi);
        let [r, g, b, a] = c;
        let d = &mut self.data;
        let da = d[i + 3] as f64 / 255.0;
        if da >= 1.0 {
            return;
        }
        let sa = (a as f64 / 255.0) * (1.0 - da);
        let oa = da + sa;
        if oa <= 0.0 {
            return;
        }
        d[i] = clamp_u8((d[i] as f64 * da + r as f64 * sa) / oa);
        d[i + 1] = clamp_u8((d[i + 1] as f64 * da + g as f64 * sa) / oa);
        d[i + 2] = clamp_u8((d[i + 2] as f64 * da + b as f64 * sa) / oa);
        d[i + 3] = clamp_u8(oa * 255.0);
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Cor) {
        if w <= 0 || h <= 0 {
            return;
        }
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    /// Linha horizontal inclusiva de x0 a x1.
    pub fn hline(&mut self, x0: i32, x1: i32, y: i32, c: Cor) {
        for x in x0.min(x1)..=x0.max(x1) {
            self.set(x, y, c);
        }
    }

    /// Linha vertical inclusiva de y0 a y1.
    pub fn vline(&mut self, x: i32, y0: i32, y1: i32, c: Cor) {
        for y in y0.min(y1)..=y0.max(y1) {
            self.set(x, y, c);
        }
    }

    /// Sombra de contato (elipse) composta por baixo do sprite.
    pub fn shadow(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, c: Cor, alpha: f64) {
        // No TS a cor vira o texto `rgba(r,g,b,alpha)` e volta pelo parse: alfa = round(clamp(alpha) * 255).
        let a_de = |v: f64| crate::cor::js_round(crate::cor::clamp01(v) * 255.0) as u8;
        let col = [c[0], c[1], c[2], a_de(alpha)];
        let inner = [c[0], c[1], c[2], a_de((alpha * 1.35).min(1.0))];
        let mut y = (cy - ry).floor() as i32;
        while y as f64 <= (cy + ry).ceil() {
            let mut x = (cx - rx).floor() as i32;
            while x as f64 <= (cx + rx).ceil() {
                let nx = (x as f64 + 0.5 - cx) / rx;
                let ny = (y as f64 + 0.5 - cy) / ry;
                let d = nx * nx + ny * ny;
                if d <= 1.0 {
                    self.under(x, y, if d < 0.45 { inner } else { col });
                }
                x += 1;
            }
            y += 1;
        }
    }

    /// Carimba um template ASCII: cada caractere é procurado na paleta; '.' e ' ' (ou ausentes) são ignorados.
    /// `flip` espelha horizontalmente dentro da largura de cada linha.
    pub fn stamp(&mut self, rows: &[&str], x: i32, y: i32, pal: &Paleta, flip: bool) {
        for (r, row) in rows.iter().enumerate() {
            let bytes = row.as_bytes();
            let n = bytes.len() as i32;
            for (i, &ch) in bytes.iter().enumerate() {
                if ch == b'.' || ch == b' ' {
                    continue;
                }
                let Some(col) = pal.get(ch) else { continue };
                let cx = if flip { n - 1 - i as i32 } else { i as i32 };
                self.set(x + cx, y + r as i32, col);
            }
        }
    }

    /// Copia outro buffer por cima deste (com alfa), opcionalmente espelhado.
    pub fn draw(&mut self, src: &PixelBuf, dx: i32, dy: i32, flip: bool) {
        for y in 0..src.h {
            for x in 0..src.w {
                let i = src.idx(x, y);
                let a = src.data[i + 3];
                if a == 0 {
                    continue;
                }
                let tx = dx + self.ox + if flip { src.w - 1 - x } else { x };
                let ty = dy + self.oy + y;
                if !self.inside(tx, ty) {
                    continue;
                }
                self.blend(tx, ty, [src.data[i], src.data[i + 1], src.data[i + 2], a]);
            }
        }
    }

    pub fn flipped(&self) -> PixelBuf {
        let mut out = PixelBuf::new(self.w, self.h);
        out.draw(self, 0, 0, true);
        out
    }

    /// Recorta uma região num buffer novo (o que cai fora fica transparente).
    pub fn crop(&self, x: i32, y: i32, w: i32, h: i32) -> PixelBuf {
        let mut out = PixelBuf::new(w, h);
        for yy in 0..h {
            for xx in 0..w {
                if !self.inside(x + xx, y + yy) {
                    continue;
                }
                let si = self.idx(x + xx, y + yy);
                let di = out.idx(xx, yy);
                out.data[di..di + 4].copy_from_slice(&self.data[si..si + 4]);
            }
        }
        out
    }

    /// Contorno automático de 1 px (vizinhança 4) ao redor dos pixels opacos (alfa >= 160): versão escura da cor
    /// vizinha mais escura, puxada para o cinza-azulado padrão.
    pub fn outline(&mut self) {
        let (w, h) = (self.w, self.h);
        let src = self.data.clone();
        let opaque = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && src[((y * w + x) * 4 + 3) as usize] >= 160;
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                if src[i + 3] >= 160 {
                    continue;
                }
                let mut best: Option<usize> = None;
                let mut best_lum = 1e9;
                for (nx, ny) in [(x, y - 1), (x - 1, y), (x + 1, y), (x, y + 1)] {
                    if !opaque(nx, ny) {
                        continue;
                    }
                    let j = ((ny * w + nx) * 4) as usize;
                    let lum = src[j] as f64 * 0.3 + src[j + 1] as f64 * 0.59 + src[j + 2] as f64 * 0.11;
                    if lum < best_lum {
                        best_lum = lum;
                        best = Some(j);
                    }
                }
                let Some(j) = best else { continue };
                let [r, g, b, _] = outline_for(src[j], src[j + 1], src[j + 2]);
                self.data[i] = r;
                self.data[i + 1] = g;
                self.data[i + 2] = b;
                self.data[i + 3] = 255;
            }
        }
    }
}
