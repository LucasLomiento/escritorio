//! A câmera em órbita em volta de um alvo, com Z para cima (como nos fatiadores): girar, aproximar, mover e as vistas
//! prontas. A projeção é perspectiva com o campo de visão no lado menor da imagem, então enquadrar não depende do
//! formato da área.

use crate::Caixa;

pub type V3 = [f32; 3];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn soma(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn esc(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn normalizar(a: V3) -> V3 {
    let n = dot(a, a).sqrt();
    if n > 0. { esc(a, 1. / n) } else { a }
}

/// As vistas dos botões.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VistaPadrao {
    Frente,
    Topo,
    Lado,
    Iso,
}

impl VistaPadrao {
    /// (giro em volta de Z, elevação), em graus.
    fn angulos(self) -> (f32, f32) {
        match self {
            VistaPadrao::Frente => (0., 0.),
            VistaPadrao::Topo => (0., 90.),
            VistaPadrao::Lado => (90., 0.),
            // isométrica, de frente pela direita: a diagonal do cubo (elevação de atan(1/√2) ≈ 35,26°)
            VistaPadrao::Iso => (45., 35.264_39),
        }
    }
}

/// O olho fica em `alvo + distancia · direção(giro, elevação)`; giro 0 e elevação 0 olham de −Y (a frente).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub alvo: V3,
    /// Em radianos.
    pub giro: f32,
    pub elevacao: f32,
    pub distancia: f32,
    /// Campo de visão no lado menor da imagem, em radianos.
    pub fov: f32,
    /// O tamanho do modelo (limita o zoom e o plano de perto).
    pub raio: f32,
}

/// A base da câmera para projetar: o olho, a direita, o cima e a frente (para onde olha).
#[derive(Clone, Copy, Debug)]
pub struct Base {
    pub olho: V3,
    pub direita: V3,
    pub cima: V3,
    pub frente: V3,
    /// Pixels por unidade a 1 de distância (para a altura/largura menor da imagem).
    pub focal: f32,
    pub cx: f32,
    pub cy: f32,
    pub perto: f32,
}

impl Base {
    /// Coordenadas da câmera: (x para a direita, y para cima, z para a frente).
    pub fn na_camera(&self, p: V3) -> V3 {
        let d = sub(p, self.olho);
        [dot(d, self.direita), dot(d, self.cima), dot(d, self.frente)]
    }

    /// Na tela (pixels, y para baixo) e o z da câmera; None atrás do plano de perto.
    pub fn projetar(&self, p: V3) -> Option<(f32, f32, f32)> {
        let c = self.na_camera(p);
        if c[2] < self.perto {
            return None;
        }
        let k = self.focal / c[2];
        Some((self.cx + c[0] * k, self.cy - c[1] * k, c[2]))
    }
}

impl Camera {
    /// O modelo inteiro na vista pedida.
    pub fn enquadrar(caixa: &Caixa, vista: VistaPadrao) -> Camera {
        let fov = 30f32.to_radians();
        let raio = caixa.raio().max(1e-3);
        let (g, e) = vista.angulos();
        let mut c = Camera { alvo: caixa.centro(), giro: g.to_radians(), elevacao: e.to_radians(), distancia: raio / (fov * 0.5).sin(), fov, raio };
        // a distância em que os 8 cantos da caixa cabem (com folga): mais justo que a esfera em volta
        let b = c.base(1, 1);
        let tg = (fov * 0.5).tan() * 0.9;
        let mut d = 0f32;
        for i in 0..8 {
            let p = [if i & 1 == 0 { caixa.min[0] } else { caixa.max[0] }, if i & 2 == 0 { caixa.min[1] } else { caixa.max[1] }, if i & 4 == 0 { caixa.min[2] } else { caixa.max[2] }];
            let q = sub(p, c.alvo);
            let (x, y, z) = (dot(q, b.direita), dot(q, b.cima), dot(q, b.frente));
            d = d.max(x.abs().max(y.abs()) / tg - z).max(raio * 0.05 - z);
        }
        c.distancia = d.max(raio * 0.05);
        c
    }

    /// Como `enquadrar`, mas justo no que se vê do modelo (uma amostra dos vértices): o alvo vai para o meio da
    /// silhueta e a distância é a menor em que tudo cabe. A caixa sobra muito na isométrica de peças compridas.
    pub fn enquadrar_malha(m: &crate::Malha, caixa: &Caixa, vista: VistaPadrao) -> Camera {
        let mut c = Camera::enquadrar(caixa, vista);
        if m.vertices.is_empty() {
            return c;
        }
        let passo = (m.vertices.len() / 200_000).max(1);
        let b = c.base(1, 1);
        let plano = |p: V3, alvo: V3| {
            let q = sub(p, alvo);
            (dot(q, b.direita), dot(q, b.cima), dot(q, b.frente))
        };
        // o meio da silhueta (no plano da câmera)
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for v in m.vertices.iter().step_by(passo) {
            let (x, y, _) = plano(*v, c.alvo);
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
        c.alvo = soma(c.alvo, soma(esc(b.direita, (x0 + x1) * 0.5), esc(b.cima, (y0 + y1) * 0.5)));
        let tg = (c.fov * 0.5).tan() * 0.92;
        let mut d = 0f32;
        for v in m.vertices.iter().step_by(passo) {
            let (x, y, z) = plano(*v, c.alvo);
            d = d.max(x.abs().max(y.abs()) / tg - z).max(c.raio * 0.05 - z);
        }
        c.distancia = d.max(c.raio * 0.05);
        c
    }

    pub fn direcao(&self) -> V3 {
        let (sg, cg) = self.giro.sin_cos();
        let (se, ce) = self.elevacao.sin_cos();
        [ce * sg, -ce * cg, se]
    }

    pub fn base(&self, largura: u32, altura: u32) -> Base {
        let olho = soma(self.alvo, esc(self.direcao(), self.distancia));
        let frente = esc(self.direcao(), -1.);
        // a direita só depende do giro: no topo (elevação de 90°) continua definida
        let (sg, cg) = self.giro.sin_cos();
        let direita = [cg, sg, 0.];
        let cima = cross(direita, frente);
        let menor = largura.min(altura).max(1) as f32;
        Base {
            olho,
            direita,
            cima,
            frente,
            focal: menor * 0.5 / (self.fov * 0.5).tan(),
            cx: largura as f32 * 0.5,
            cy: altura as f32 * 0.5,
            perto: (self.distancia * 0.002).max(self.raio * 1e-4),
        }
    }

    /// Arrastar para girar: `dx`, `dy` em pixels da tela (180° por 600 px).
    pub fn girar(&mut self, dx: f32, dy: f32) {
        let k = std::f32::consts::PI / 600.;
        self.giro -= dx * k;
        self.elevacao = (self.elevacao + dy * k).clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
    }

    /// Arrastar para mover: o ponto sob o mouse acompanha o mouse (no plano do alvo). `altura` é a do menor lado da
    /// área, em pixels.
    pub fn mover(&mut self, dx: f32, dy: f32, menor_lado: f32) {
        let b = self.base(menor_lado as u32, menor_lado as u32);
        let por_px = self.distancia / b.focal;
        self.alvo = soma(self.alvo, soma(esc(b.direita, -dx * por_px), esc(b.cima, dy * por_px)));
    }

    /// Roda do mouse: `passos` > 0 aproxima.
    pub fn zoom(&mut self, passos: f32) {
        self.distancia = (self.distancia * 0.92f32.powf(passos)).clamp(self.raio * 0.02, self.raio * 200.);
    }

    /// Zoom na direção do mouse: o ponto sob ele (no plano do alvo) fica parado. `dx`, `dy` contam do meio da
    /// área, em pixels; `menor_lado` é o menor lado da área.
    pub fn zoom_em(&mut self, passos: f32, dx: f32, dy: f32, menor_lado: f32) {
        let b = self.base(menor_lado as u32, menor_lado as u32);
        let por_px = self.distancia / b.focal;
        let antes = self.distancia;
        self.zoom(passos);
        let k = 1. - self.distancia / antes;
        self.alvo = soma(self.alvo, soma(esc(b.direita, dx * por_px * k), esc(b.cima, -dy * por_px * k)));
    }
}
