//! O rasterizador por software: projeta os vértices, preenche os triângulos com z-buffer e sombreia cada face (Lambert
//! com a luz presa à câmera, mais um brilho leve), com contorno na silhueta e, se pedido, as arestas por cima.
//!
//! Paralelo sem trava: cada thread pega lotes de triângulos e grava no z-buffer com `fetch_min` num `u64` que junta a
//! profundidade (32 bits de cima, menor = mais perto) e a cor já sombreada (32 de baixo). Assim o resultado não
//! depende da ordem dos triângulos nem de qual thread chegou primeiro.

use crate::camera::{cross, dot, esc, normalizar, soma, sub, Base, Camera, V3};
use crate::{Malha, SEM_COR};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

#[derive(Clone, Debug)]
pub struct Opcoes {
    /// Cor dos triângulos sem cor no arquivo.
    pub cor_padrao: [u8; 3],
    /// Fundo (RGBA); transparente deixa ver o fundo da interface.
    pub fundo: [u8; 4],
    /// As arestas dos triângulos por cima do sólido.
    pub arestas: bool,
    /// Linha na silhueta e onde a profundidade salta.
    pub contorno: bool,
}

impl Default for Opcoes {
    fn default() -> Self {
        Opcoes { cor_padrao: [0xB4, 0xBC, 0xC8], fundo: [0, 0, 0, 0], arestas: false, contorno: true }
    }
}

/// Uma imagem desenhada, em BGRA (o formato que a GPUI guarda).
#[derive(Clone)]
pub struct Quadro {
    pub largura: u32,
    pub altura: u32,
    pub bgra: Vec<u8>,
}

impl Quadro {
    /// O pixel (r, g, b, a).
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.largura + x) * 4) as usize;
        [self.bgra[i + 2], self.bgra[i + 1], self.bgra[i], self.bgra[i + 3]]
    }
}

const VAZIO: u64 = u64::MAX;

fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 32)
}

/// A profundidade guardada no z-buffer: 1/z (linear na tela), invertido para que o menor seja o mais perto.
fn chave(iz: f32, cor: u32) -> u64 {
    ((!iz.to_bits()) as u64) << 32 | cor as u64
}

fn iz_da_chave(k: u64) -> f32 {
    f32::from_bits(!((k >> 32) as u32))
}

fn bgra(c: [f32; 3]) -> u32 {
    let q = |x: f32| (x.clamp(0., 1.) * 255. + 0.5) as u32;
    q(c[2]) | q(c[1]) << 8 | q(c[0]) << 16 | 0xFF << 24
}

/// A luz e o sombreamento de uma face (normal já virada para a câmera).
struct Luz {
    l: V3,
    meio: V3,
    frente: V3,
}

impl Luz {
    fn nova(b: &Base) -> Luz {
        // de cima e um pouco da esquerda, atrás de quem olha
        let l = normalizar(soma(soma(esc(b.direita, -0.35), esc(b.cima, 0.6)), esc(b.frente, -1.)));
        let meio = normalizar(sub(l, b.frente));
        Luz { l, meio, frente: b.frente }
    }

    fn sombrear(&self, n: V3, base: [f32; 3]) -> [f32; 3] {
        let dif = dot(n, self.l).max(0.);
        let frente = (-dot(n, self.frente)).max(0.);
        let s = 0.26 + 0.58 * dif + 0.2 * frente * frente;
        let brilho = dot(n, self.meio).max(0.).powi(32) * 0.22;
        [base[0] * s + brilho, base[1] * s + brilho, base[2] * s + brilho]
    }
}

/// A cor base (0…1) de cada entrada da paleta; as muito escuras clareiam um pouco para a luz aparecer.
fn cor_base(c: [u8; 3]) -> [f32; 3] {
    let f = |x: u8| x as f32 / 255. * 0.82 + 0.12;
    [f(c[0]), f(c[1]), f(c[2])]
}

/// Desenha a malha vista pela câmera numa imagem `largura`×`altura`.
pub fn desenhar(m: &Malha, cam: &Camera, largura: u32, altura: u32, op: &Opcoes) -> Quadro {
    let (w, h) = (largura.max(1), altura.max(1));
    let b = cam.base(w, h);
    let nt = threads();
    let n_px = (w * h) as usize;

    // 1. os vértices na tela: (x, y, 1/z); 1/z ≤ 0 marca atrás do plano de perto
    let mut tela = vec![[0f32; 3]; m.vertices.len()];
    let lote_v = m.vertices.len().div_ceil(nt).max(4096);
    std::thread::scope(|s| {
        for (vs, ts) in m.vertices.chunks(lote_v).zip(tela.chunks_mut(lote_v)) {
            s.spawn(move || {
                for (v, t) in vs.iter().zip(ts) {
                    *t = match b.projetar(*v) {
                        Some((x, y, z)) => [x, y, 1. / z],
                        None => [0., 0., -1.],
                    };
                }
            });
        }
    });

    // 2. os triângulos no z-buffer
    let zbuf: Vec<AtomicU64> = (0..n_px).map(|_| AtomicU64::new(VAZIO)).collect();
    let luz = Luz::nova(&b);
    let padrao = cor_base(op.cor_padrao);
    let paleta: Vec<[f32; 3]> = m.cores.iter().map(|c| cor_base(*c)).collect();
    const LOTE: usize = 8192;
    let proximo = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..nt {
            s.spawn(|| loop {
                let ini = proximo.fetch_add(LOTE, Ordering::Relaxed);
                if ini >= m.triangulos.len() {
                    break;
                }
                let fim = (ini + LOTE).min(m.triangulos.len());
                for i in ini..fim {
                    let t = m.triangulos[i];
                    let (pa, pb, pc) = (tela[t[0] as usize], tela[t[1] as usize], tela[t[2] as usize]);
                    if pa[2] <= 0. || pb[2] <= 0. || pc[2] <= 0. {
                        continue;
                    }
                    let area = (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pb[1] - pa[1]) * (pc[0] - pa[0]);
                    if area == 0. || !area.is_finite() {
                        continue;
                    }
                    // a caixa em pixels (o centro do pixel em +0,5)
                    let x0 = (pa[0].min(pb[0]).min(pc[0]) - 0.5).ceil().max(0.);
                    let x1 = (pa[0].max(pb[0]).max(pc[0]) - 0.5).floor().min((w - 1) as f32);
                    let y0 = (pa[1].min(pb[1]).min(pc[1]) - 0.5).ceil().max(0.);
                    let y1 = (pa[1].max(pb[1]).max(pc[1]) - 0.5).floor().min((h - 1) as f32);
                    if x0 > x1 || y0 > y1 {
                        continue;
                    }
                    // a cor da face: normal no mundo, virada para quem olha (as duas faces aparecem)
                    let (va, vb, vc) = (m.vertices[t[0] as usize], m.vertices[t[1] as usize], m.vertices[t[2] as usize]);
                    let mut n = normalizar(cross(sub(vb, va), sub(vc, va)));
                    if dot(n, sub(va, b.olho)) > 0. {
                        n = esc(n, -1.);
                    }
                    let base = match m.cor_tri.get(i) {
                        Some(&c) if c != SEM_COR => paleta.get(c as usize).copied().unwrap_or(padrao),
                        _ => padrao,
                    };
                    let cor = bgra(luz.sombrear(n, base));
                    let inv = 1. / area;
                    let (x0, x1, y0, y1) = (x0 as u32, x1 as u32, y0 as u32, y1 as u32);
                    for y in y0..=y1 {
                        let py = y as f32 + 0.5;
                        let linha = (y * w) as usize;
                        for x in x0..=x1 {
                            let px = x as f32 + 0.5;
                            // coordenadas baricêntricas (com o sinal da área: vale para as duas orientações)
                            let w0 = ((pc[0] - pb[0]) * (py - pb[1]) - (pc[1] - pb[1]) * (px - pb[0])) * inv;
                            let w1 = ((pa[0] - pc[0]) * (py - pc[1]) - (pa[1] - pc[1]) * (px - pc[0])) * inv;
                            let w2 = 1. - w0 - w1;
                            if w0 < 0. || w1 < 0. || w2 < 0. {
                                continue;
                            }
                            let iz = w0 * pa[2] + w1 * pb[2] + w2 * pc[2];
                            let k = chave(iz, cor);
                            let z = &zbuf[linha + x as usize];
                            if k < z.load(Ordering::Relaxed) {
                                z.fetch_min(k, Ordering::Relaxed);
                            }
                        }
                    }
                }
            });
        }
    });

    // 3. as arestas visíveis (passam no z-buffer com uma folga)
    let fio: Vec<AtomicBool> = if op.arestas { (0..n_px).map(|_| AtomicBool::new(false)).collect() } else { Vec::new() };
    if op.arestas {
        let proximo = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..nt {
                s.spawn(|| loop {
                    let ini = proximo.fetch_add(LOTE, Ordering::Relaxed);
                    if ini >= m.triangulos.len() {
                        break;
                    }
                    for t in &m.triangulos[ini..(ini + LOTE).min(m.triangulos.len())] {
                        let p = [tela[t[0] as usize], tela[t[1] as usize], tela[t[2] as usize]];
                        if p.iter().any(|v| v[2] <= 0.) {
                            continue;
                        }
                        for k in 0..3 {
                            linha_fio(p[k], p[(k + 1) % 3], w, h, &zbuf, &fio);
                        }
                    }
                });
            }
        });
    }

    // 4. a imagem: fundo, cor, contorno e arestas
    let mut out = vec![0u8; n_px * 4];
    let fundo = [op.fundo[2], op.fundo[1], op.fundo[0], op.fundo[3]];
    // salto de profundidade que vira linha: uma fração do modelo
    let salto = cam.raio * 0.04;
    let linhas_por = (h as usize).div_ceil(nt).max(16);
    std::thread::scope(|s| {
        for (bloco, saida) in out.chunks_mut(linhas_por * w as usize * 4).enumerate() {
            let (zbuf, fio) = (&zbuf, &fio);
            s.spawn(move || {
                let y_ini = bloco * linhas_por;
                for (j, px) in saida.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let idx = y_ini * w as usize + j;
                    let k = zbuf[idx].load(Ordering::Relaxed);
                    if k == VAZIO {
                        *px = fundo;
                        continue;
                    }
                    let mut c = (k as u32).to_le_bytes();
                    let (x, y) = ((idx % w as usize) as u32, (idx / w as usize) as u32);
                    let mut linha = 0f32;
                    if op.contorno {
                        let z = 1. / iz_da_chave(k);
                        let viz = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
                        for (vx, vy) in viz {
                            if vx >= w || vy >= h {
                                continue;
                            }
                            let kv = zbuf[(vy * w + vx) as usize].load(Ordering::Relaxed);
                            if kv == VAZIO || 1. / iz_da_chave(kv) - z > salto {
                                linha = 0.5;
                                break;
                            }
                        }
                    }
                    if !fio.is_empty() && fio[idx].load(Ordering::Relaxed) {
                        linha = linha.max(0.45);
                    }
                    if linha > 0. {
                        // escurece as cores claras e clareia as escuras
                        let lum = (c[0] as f32 * 0.11 + c[1] as f32 * 0.59 + c[2] as f32 * 0.3) / 255.;
                        let alvo = if lum > 0.28 { 0. } else { 255. };
                        for v in c.iter_mut().take(3) {
                            *v = (*v as f32 * (1. - linha) + alvo * linha) as u8;
                        }
                    }
                    *px = c;
                }
            });
        }
    });
    Quadro { largura: w, altura: h, bgra: out }
}

/// Uma aresta de `a` a `b` (na tela, com 1/z), marcada onde não está escondida.
fn linha_fio(a: [f32; 3], b: [f32; 3], w: u32, h: u32, zbuf: &[AtomicU64], fio: &[AtomicBool]) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let passos = dx.abs().max(dy.abs()).ceil();
    if !passos.is_finite() || passos > 20_000. {
        return;
    }
    let n = passos as u32;
    for i in 0..=n {
        let t = if n == 0 { 0. } else { i as f32 / n as f32 };
        let (x, y) = (a[0] + dx * t, a[1] + dy * t);
        if x < 0. || y < 0. || x >= w as f32 || y >= h as f32 {
            continue;
        }
        let idx = (y as u32 * w + x as u32) as usize;
        let k = zbuf[idx].load(Ordering::Relaxed);
        if k == VAZIO {
            continue;
        }
        let iz = a[2] + (b[2] - a[2]) * t;
        // folga relativa: a aresta está na própria superfície
        if iz >= iz_da_chave(k) * 0.995 {
            fio[idx].store(true, Ordering::Relaxed);
        }
    }
}
