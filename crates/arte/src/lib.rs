//! Arte do Escritório: os personagens em pixel art (port de `client/src/art/character/*`, `client/src/art/core/*`,
//! `shared/appearance.ts` e `shared/appearance-flat.ts` do app em TypeScript). Sem interface gráfica: tudo é
//! desenhado num buffer RGBA e sai igual, byte a byte, ao que o app original gera.
//!
//! O avatar da barra lateral é o busto do personagem (em pé, de frente, quadro 0), recortado em 20x20 a partir de
//! (2, 2) do sprite de 24x34 e ampliado por um fator inteiro (vizinho mais próximo). Ver [`avatar`].

// os textos da interface: tr!, trf!, trn! e tm! (crates/traducao)
#[macro_use]
extern crate traducao;

pub mod aparencia;
pub mod cabelo;
pub mod cor;
pub mod editor;
pub mod personagem;
pub mod pixbuf;

pub use aparencia::{
    Accessory, Aparencia, AppearanceParts, BottomStyle, FacialHair, HairStyle, Look, TopStyle, aparencia_da_semente,
    hash32, parts_key,
};
pub use personagem::{
    CHAR_AX, CHAR_AY, CHAR_H, CHAR_W, Costume, Dir, HeldItem, PedidoQuadro, Pose, Sprite, desenhar_personagem,
};
pub use pixbuf::PixelBuf;

/// Imagem RGBA (não pré-multiplicada, linha a linha, 4 bytes por pixel).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imagem {
    pub largura: u32,
    pub altura: u32,
    pub rgba: Vec<u8>,
}

/// Recorte do avatar dentro do sprite do personagem: x, y, largura, altura (cabeça + ombros).
pub const AVATAR_RECORTE: (i32, i32, i32, i32) = (2, 2, CHAR_W - 4, 20);

/// Tamanhos do avatar no app original (`client/src/ui/avatar.ts` + `styles.css`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TamanhoAvatar {
    /// Feed, avisos e entregas: escala 1 (20x20) numa caixa de 20x20.
    Xs,
    /// Subagentes na barra lateral: escala 2 (40x40) numa caixa de 30x30.
    Sm,
    /// Agentes principais na barra lateral: escala 2 (40x40) numa caixa de 36x36.
    Md,
    /// Painel do agente (gaveta): escala 4 (80x80) numa caixa de 76x76.
    Lg,
}

impl TamanhoAvatar {
    /// Escala inteira usada pelo app original (`SCALE` em avatar.ts).
    pub fn escala(self) -> u32 {
        match self {
            TamanhoAvatar::Xs => 1,
            TamanhoAvatar::Sm | TamanhoAvatar::Md => 2,
            TamanhoAvatar::Lg => 4,
        }
    }

    /// Lado da moldura em px CSS. A imagem fica em tamanho natural, centrada na horizontal e encostada embaixo;
    /// o que sobra (topo e laterais) é cortado pela moldura (`overflow: hidden`).
    pub fn caixa(self) -> u32 {
        match self {
            TamanhoAvatar::Xs => 20,
            TamanhoAvatar::Sm => 30,
            TamanhoAvatar::Md => 36,
            TamanhoAvatar::Lg => 76,
        }
    }
}

/// Avatar de uma aparência já pronta (o editor do personagem usa esta): busto recortado e ampliado por `escala`
/// (mínimo 1) com vizinho mais próximo.
pub fn avatar_da_aparencia(a: &Aparencia, escala: u32) -> Imagem {
    let escala = escala.max(1) as i32;
    let s = desenhar_personagem(&PedidoQuadro::parado(a));
    let (x, y, w, h) = AVATAR_RECORTE;
    let crop = s.buf.crop(x, y, w, h);
    let (ow, oh) = (crop.w * escala, crop.h * escala);
    let mut rgba = vec![0u8; (ow * oh * 4) as usize];
    for yy in 0..oh {
        for xx in 0..ow {
            let si = (((yy / escala) * crop.w + xx / escala) * 4) as usize;
            let di = ((yy * ow + xx) * 4) as usize;
            rgba[di..di + 4].copy_from_slice(&crop.data[si..si + 4]);
        }
    }
    Imagem {
        largura: ow as u32,
        altura: oh as u32,
        rgba,
    }
}

/// Avatar de um agente (`avatarCanvas`): aparência sorteada pela `seed` com o `look` (`None` = sorteado), o crachá
/// de subagente (`sub`, no app original `kind === 'sub'`) e as peças escolhidas no editor por cima.
pub fn avatar(seed: u32, look: Option<Look>, sub: bool, parts: Option<&AppearanceParts>, escala: u32) -> Imagem {
    avatar_da_aparencia(&aparencia_da_semente(seed, look, sub, parts), escala)
}

/// Atalho com o `look` como no `AgentInfo` (`'f'` ou `'m'`; outro caractere = sorteado): (largura, altura, RGBA).
pub fn avatar_rgba(
    seed: u32,
    look: char,
    sub: bool,
    parts: Option<&AppearanceParts>,
    escala: u32,
) -> (u32, u32, Vec<u8>) {
    let img = avatar(seed, Look::do_char(look), sub, parts, escala);
    (img.largura, img.altura, img.rgba)
}

/// Sprite inteiro do personagem (24x34) em pé, de frente, quadro 0: a prévia do editor (`characterSprite`).
pub fn personagem_parado(a: &Aparencia) -> Imagem {
    let s = desenhar_personagem(&PedidoQuadro::parado(a));
    Imagem {
        largura: s.buf.w as u32,
        altura: s.buf.h as u32,
        rgba: s.buf.data,
    }
}
