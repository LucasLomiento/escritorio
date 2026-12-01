//! Confere o port contra os pixels gerados pelo código TypeScript original (o Habblaud, de onde a arte veio).
//!
//! As referências em `tests/referencias/` (`*.json` com os pedidos e `*.rgba` com os pixels) foram geradas uma vez
//! pelo código original (`client/src/art/character/render.ts` e `shared/appearance-flat.ts`, sem alterar nada) e ficam
//! aqui como gabarito: o desenho em Rust tem de sair igual, byte a byte.

use arte::{
    AppearanceParts, Costume, Dir, HeldItem, Look, PedidoQuadro, Pose, aparencia_da_semente, avatar,
    desenhar_personagem,
};
use serde::Deserialize;

const AVATARES_JSON: &str = include_str!("referencias/avatares.json");
const AVATARES_RGBA: &[u8] = include_bytes!("referencias/avatares.rgba");
const SPRITES_JSON: &str = include_str!("referencias/sprites.json");
const SPRITES_RGBA: &[u8] = include_bytes!("referencias/sprites.rgba");

#[derive(Deserialize)]
struct CasoAvatar {
    seed: u32,
    look: Option<Look>,
    sub: bool,
    parts: Option<AppearanceParts>,
    scale: u32,
    largura: u32,
    altura: u32,
    offset: usize,
}

#[derive(Deserialize)]
struct CasoSprite {
    seed: u32,
    look: Look,
    sub: bool,
    pose: Pose,
    dir: Dir,
    frame: i32,
    held: Option<HeldItem>,
    seated: Option<bool>,
    costume: Option<Costume>,
    largura: i32,
    altura: i32,
    ax: i32,
    ay: i32,
    offset: usize,
}

/// Primeira diferença, para a mensagem de erro dizer onde.
fn primeira_diferenca(a: &[u8], b: &[u8], largura: u32) -> String {
    match a.iter().zip(b).position(|(x, y)| x != y) {
        Some(i) => {
            let px = i / 4;
            let (x, y) = (px as u32 % largura, px as u32 / largura);
            let ini = px * 4;
            format!(
                "pixel ({x}, {y}): rust {:?} x ts {:?}",
                &a[ini..ini + 4],
                &b[ini..ini + 4]
            )
        }
        None => format!("tamanhos diferentes: {} x {}", a.len(), b.len()),
    }
}

#[test]
fn avatares_iguais_ao_app_atual() {
    let casos: Vec<CasoAvatar> = serde_json::from_str(AVATARES_JSON).unwrap();
    assert!(casos.len() >= 40, "poucos casos: {}", casos.len());
    let mut falhas = Vec::new();
    for (n, c) in casos.iter().enumerate() {
        let img = avatar(c.seed, c.look, c.sub, c.parts.as_ref(), c.scale);
        let tam = (c.largura * c.altura * 4) as usize;
        let esperado = &AVATARES_RGBA[c.offset..c.offset + tam];
        assert_eq!((img.largura, img.altura), (c.largura, c.altura), "caso {n}: tamanho");
        if img.rgba != esperado {
            falhas.push(format!(
                "caso {n} (seed {}, look {:?}, sub {}, escala {}): {}",
                c.seed,
                c.look,
                c.sub,
                c.scale,
                primeira_diferenca(&img.rgba, esperado, c.largura)
            ));
        }
    }
    assert!(
        falhas.is_empty(),
        "{} de {} avatares diferentes:\n{}",
        falhas.len(),
        casos.len(),
        falhas.join("\n")
    );
}

#[test]
fn sprites_iguais_ao_app_atual() {
    let casos: Vec<CasoSprite> = serde_json::from_str(SPRITES_JSON).unwrap();
    let mut falhas = Vec::new();
    for (n, c) in casos.iter().enumerate() {
        let a = aparencia_da_semente(c.seed, Some(c.look), c.sub, None);
        let s = desenhar_personagem(&PedidoQuadro {
            aparencia: &a,
            dir: c.dir,
            pose: c.pose,
            frame: c.frame,
            held: c.held,
            seated: c.seated,
            costume: c.costume,
        });
        assert_eq!(
            (s.buf.w, s.buf.h, s.ax, s.ay),
            (c.largura, c.altura, c.ax, c.ay),
            "caso {n}: tamanho/âncora"
        );
        let esperado = &SPRITES_RGBA[c.offset..c.offset + (c.largura * c.altura * 4) as usize];
        if s.buf.data != esperado {
            falhas.push(format!(
                "caso {n} ({:?} {:?} quadro {}): {}",
                c.pose,
                c.dir,
                c.frame,
                primeira_diferenca(&s.buf.data, esperado, c.largura as u32)
            ));
        }
    }
    assert!(
        falhas.is_empty(),
        "{} de {} sprites diferentes:\n{}",
        falhas.len(),
        casos.len(),
        falhas.join("\n")
    );
}
