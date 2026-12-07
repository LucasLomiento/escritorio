//! Grava as jogadas e os bustos dos jogadores ampliados em `target/jogadores/` (para olhar a arte sem abrir o app):
//! `cargo run -p arte --example jogadores`.
//!
//! - `jogadas.png`: uma linha por jogador (sementes variadas, um subagente), com em pé, os quadros de cada jogada e
//!   o busto do avatar de cada estado (20x20).
//! - `pessoas.png`: os mesmos agentes como pessoas, para comparar.

use arte::{Imagem, Jogada, Look, aparencia_da_semente, jogador_quadro, numero_da_semente};

const ESCALA: u32 = 6;
const FUNDO: [u8; 4] = [0x1d, 0x1e, 0x23, 255];

struct Tela {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Tela {
    fn new(w: u32, h: u32) -> Tela {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            rgba.extend_from_slice(&FUNDO);
        }
        Tela { w, h, rgba }
    }

    /// Cola `im` ampliada em (x, y), compondo o alfa sobre o fundo.
    fn colar(&mut self, im: &Imagem, x: u32, y: u32, escala: u32) {
        for yy in 0..im.altura * escala {
            for xx in 0..im.largura * escala {
                let s = (((yy / escala) * im.largura + xx / escala) * 4) as usize;
                let (tx, ty) = (x + xx, y + yy);
                if tx >= self.w || ty >= self.h {
                    continue;
                }
                let d = ((ty * self.w + tx) * 4) as usize;
                let a = im.rgba[s + 3] as u32;
                for c in 0..3 {
                    self.rgba[d + c] = ((im.rgba[s + c] as u32 * a + self.rgba[d + c] as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    }

    fn gravar(self, caminho: &std::path::Path) {
        image::RgbaImage::from_raw(self.w, self.h, self.rgba).expect("tamanho").save(caminho).expect("gravar o png");
        println!("{}", caminho.display());
    }
}

fn main() {
    let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/jogadores");
    std::fs::create_dir_all(&pasta).expect("criar a pasta");
    let agentes: [(u32, Option<Look>, bool); 6] =
        [(7, Some(Look::M), false), (42, Some(Look::F), false), (1234, Some(Look::M), false), (2024, Some(Look::F), false), (99, None, false), (31337, None, true)];
    let colunas: Vec<(Option<Jogada>, i32)> = std::iter::once((None, 0))
        .chain(Jogada::TODAS.iter().flat_map(|j| (0..j.quadros()).map(move |f| (Some(*j), f))))
        .collect();
    let (cw, ch) = (24 * ESCALA + 12, 34 * ESCALA + 12);
    let bustos = 5;
    let w = cw * colunas.len() as u32 + (20 * ESCALA + 12) * bustos;
    let h = ch * agentes.len() as u32;
    let mut tela = Tela::new(w, h);
    let mut pessoas = Tela::new((24 * ESCALA + 12) * agentes.len() as u32, ch);
    for (i, &(seed, look, sub)) in agentes.iter().enumerate() {
        let a = aparencia_da_semente(seed, look, sub, None);
        let n = numero_da_semente(seed);
        let y = i as u32 * ch + 6;
        for (k, &(j, f)) in colunas.iter().enumerate() {
            tela.colar(&jogador_quadro(&a, n, j, f), k as u32 * cw + 6, y, ESCALA);
        }
        let x0 = cw * colunas.len() as u32;
        for (k, j) in std::iter::once(None).chain(Jogada::TODAS.map(Some)).enumerate() {
            let busto = arte::avatar_jogador_da_aparencia(&a, j, 1);
            tela.colar(&busto, x0 + k as u32 * (20 * ESCALA + 12) + 6, y + 7 * ESCALA, ESCALA);
        }
        pessoas.colar(&arte::personagem_parado(&a), i as u32 * (24 * ESCALA + 12) + 6, 6, ESCALA);
    }
    tela.gravar(&pasta.join("jogadas.png"));
    // um jogador de perto: cada quadro de cada jogada e os bustos maiores
    let (seed, look, sub) = agentes[std::env::args().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0usize)];
    let a = aparencia_da_semente(seed, look, sub, None);
    let n = numero_da_semente(seed);
    let e = 12;
    let mut perto = Tela::new((24 * e + 12) * 7, (34 * e + 12) * 2);
    for (k, &(j, f)) in colunas.iter().enumerate() {
        let (lin, col) = (k as u32 / 7, k as u32 % 7);
        perto.colar(&jogador_quadro(&a, n, j, f), col * (24 * e + 12) + 6, lin * (34 * e + 12) + 6, e);
    }
    perto.gravar(&pasta.join("perto.png"));
    pessoas.gravar(&pasta.join("pessoas.png"));
}
