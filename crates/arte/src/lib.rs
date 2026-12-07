//! Arte do Escritório: os personagens em pixel art (port de `client/src/art/character/*`, `client/src/art/core/*`,
//! `shared/appearance.ts` e `shared/appearance-flat.ts` do app em TypeScript). Sem interface gráfica: tudo é
//! desenhado num buffer RGBA e sai igual, byte a byte, ao que o app original gera.
//!
//! O avatar da barra lateral é o busto do personagem (em pé, de frente, quadro 0), recortado em 20x20 a partir de
//! (2, 2) do sprite de 24x34 e ampliado por um fator inteiro (vizinho mais próximo). Ver [`avatar`].
//!
//! Os mesmos agentes também podem ser jogadores de beisebol ([`jogador`]): a mesma cabeça, o uniforme do time e o boné
//! na cor do estado, com uma jogada para cada estado. Ver [`avatar_jogador`] e [`jogador_quadro`].

// os textos da interface: tr!, trf!, trn! e tm! (crates/traducao)
#[macro_use]
extern crate traducao;

pub mod aparencia;
pub mod cabelo;
pub mod cor;
pub mod editor;
pub mod jogador;
pub mod personagem;
pub mod pixbuf;

pub use aparencia::{
    Accessory, Aparencia, AppearanceParts, BottomStyle, FacialHair, HairStyle, Look, TopStyle, aparencia_da_semente,
    hash32, parts_key,
};
pub use jogador::{Jogada, PedidoJogador, desenhar_jogador, numero_da_semente};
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

/// Recorta o busto (`AVATAR_RECORTE`) e amplia por `escala` (mínimo 1) com vizinho mais próximo.
fn busto(buf: &PixelBuf, escala: u32) -> Imagem {
    let escala = escala.max(1) as i32;
    let (x, y, w, h) = AVATAR_RECORTE;
    let crop = buf.crop(x, y, w, h);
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

/// Avatar de uma aparência já pronta (o editor do personagem usa esta): busto recortado e ampliado por `escala`
/// (mínimo 1) com vizinho mais próximo.
pub fn avatar_da_aparencia(a: &Aparencia, escala: u32) -> Imagem {
    busto(&desenhar_personagem(&PedidoQuadro::parado(a)).buf, escala)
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

/// Busto do jogador (boné na cor da `jogada`, rosto e ombros com a camisa), recortado como o do personagem e ampliado
/// por `escala`. `jogada` `None`: o boné do time. Sem o número: no recorte só caberia o pedaço de cima dele.
pub fn avatar_jogador_da_aparencia(a: &Aparencia, jogada: Option<Jogada>, escala: u32) -> Imagem {
    let s = desenhar_jogador(&PedidoJogador {
        aparencia: a,
        numero: 0,
        jogada,
        em_pe: true,
        quadro: 0,
    });
    busto(&s.buf, escala)
}

/// Avatar de um agente como jogador: a aparência sorteada pela `seed`, com as peças do editor por cima.
pub fn avatar_jogador(
    seed: u32,
    look: Option<Look>,
    sub: bool,
    parts: Option<&AppearanceParts>,
    jogada: Option<Jogada>,
    escala: u32,
) -> Imagem {
    let a = aparencia_da_semente(seed, look, sub, parts);
    avatar_jogador_da_aparencia(&a, jogada, escala)
}

/// O jogador de corpo inteiro (24x34) no `quadro` da `jogada` (`None`: em pé, com o boné do time).
pub fn jogador_quadro(a: &Aparencia, numero: u8, jogada: Option<Jogada>, quadro: i32) -> Imagem {
    let s = desenhar_jogador(&PedidoJogador {
        aparencia: a,
        numero,
        jogada,
        em_pe: false,
        quadro,
    });
    Imagem {
        largura: s.buf.w as u32,
        altura: s.buf.h as u32,
        rgba: s.buf.data,
    }
}

/// Amplia uma imagem por `escala` (mínimo 1) com vizinho mais próximo.
pub fn ampliar(im: &Imagem, escala: u32) -> Imagem {
    let e = escala.max(1);
    let (w, h) = (im.largura * e, im.altura * e);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let s = (((y / e) * im.largura + x / e) * 4) as usize;
            let d = ((y * w + x) * 4) as usize;
            rgba[d..d + 4].copy_from_slice(&im.rgba[s..s + 4]);
        }
    }
    Imagem {
        largura: w,
        altura: h,
        rgba,
    }
}
