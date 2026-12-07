//! Renderização procedural dos personagens chibi (port de `client/src/art/character/render.ts`).
//! Folha de 24x34 px com âncora (12, 31) no centro dos pés. Em pé: cabelo a partir de y≈5, cabeça y 7–17,
//! tronco 18–23, calça 24–28, sapatos 29–30. Sentado: tronco/cabeça 4 px abaixo.

use serde::{Deserialize, Serialize};

use crate::aparencia::{Accessory, Aparencia, BottomStyle, FacialHair, HairStyle, Look, TopStyle};
use crate::cabelo::{HEAD_BASE, Tpl, Vista, cabelo, texturizado};
use crate::cor::{Cor, Ramp, hex, js_round, luminance, mix, parse_color, ramp, shade};
use crate::pixbuf::{Paleta, PixelBuf};

pub const CHAR_W: i32 = 24;
pub const CHAR_H: i32 = 34;
pub const CHAR_AX: i32 = 12;
pub const CHAR_AY: i32 = 31;
/// Origem da grade da cabeça (coluna 0, linha 0) em pé.
const HX: i32 = 5;
const HY: i32 = 3;
/// Quanto o corpo desce quando sentado.
pub const SEAT_DROP: i32 = 4;

/// Direção do personagem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    Down,
    Up,
    Left,
    Right,
}

/// Poses do personagem (ver `client/src/art/api.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pose {
    Stand,
    Walk,
    Run,
    Sit,
    Type,
    Sleep,
    Drink,
    Use,
    RaiseHand,
    Talk,
    Stretch,
    Read,
    Play,
    Wait,
    Cheer,
    Laugh,
    Game,
    Rps,
    Groom,
    Sulk,
}

impl Pose {
    pub const TODAS: [Pose; 20] = [
        Pose::Stand,
        Pose::Walk,
        Pose::Run,
        Pose::Sit,
        Pose::Type,
        Pose::Sleep,
        Pose::Drink,
        Pose::Use,
        Pose::RaiseHand,
        Pose::Talk,
        Pose::Stretch,
        Pose::Read,
        Pose::Play,
        Pose::Wait,
        Pose::Cheer,
        Pose::Laugh,
        Pose::Game,
        Pose::Rps,
        Pose::Groom,
        Pose::Sulk,
    ];

    /// Número de quadros da pose (`POSE_FRAMES`).
    pub fn quadros(self) -> i32 {
        match self {
            Pose::Walk | Pose::Run | Pose::Type => 4,
            _ => 2,
        }
    }

    /// Duração de cada quadro em ms (`POSE_DURATION`).
    pub fn duracao_ms(self) -> u32 {
        match self {
            Pose::Stand => 650,
            Pose::Walk => 140,
            Pose::Run => 95,
            Pose::Sit => 800,
            Pose::Type => 120,
            Pose::Sleep => 1000,
            Pose::Drink => 700,
            Pose::Use => 380,
            Pose::RaiseHand => 320,
            Pose::Talk => 280,
            Pose::Stretch => 800,
            Pose::Read => 1100,
            Pose::Play => 200,
            Pose::Wait => 480,
            Pose::Cheer => 260,
            Pose::Laugh => 190,
            Pose::Game => 150,
            Pose::Rps => 300,
            Pose::Groom => 420,
            Pose::Sulk => 1300,
        }
    }
}

/// Item na mão.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeldItem {
    None,
    Coffee,
    Water,
    Papers,
    Laptop,
    Book,
    Box,
    Paddle,
    Popcorn,
    Controller,
    Rock,
    Paper,
    Scissors,
    Phone,
    Lipstick,
    Comb,
}

impl HeldItem {
    pub const TODOS: [HeldItem; 16] = [
        HeldItem::None,
        HeldItem::Coffee,
        HeldItem::Water,
        HeldItem::Papers,
        HeldItem::Laptop,
        HeldItem::Book,
        HeldItem::Box,
        HeldItem::Paddle,
        HeldItem::Popcorn,
        HeldItem::Controller,
        HeldItem::Rock,
        HeldItem::Paper,
        HeldItem::Scissors,
        HeldItem::Phone,
        HeldItem::Lipstick,
        HeldItem::Comb,
    ];
}

/// Fantasia sazonal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Costume {
    Santa,
    Witch,
    Pumpkin,
    Vampire,
}

/// Pedido de um quadro do personagem (`CharacterFrameRequest`).
#[derive(Clone, Debug)]
pub struct PedidoQuadro<'a> {
    pub aparencia: &'a Aparencia,
    pub dir: Dir,
    pub pose: Pose,
    pub frame: i32,
    pub held: Option<HeldItem>,
    /// Para poses que podem ser em pé ou sentado (raise_hand, read, talk...).
    pub seated: Option<bool>,
    pub costume: Option<Costume>,
}

impl<'a> PedidoQuadro<'a> {
    /// Em pé, de frente, quadro 0 (o que o avatar e o editor usam).
    pub fn parado(aparencia: &'a Aparencia) -> Self {
        PedidoQuadro {
            aparencia,
            dir: Dir::Down,
            pose: Pose::Stand,
            frame: 0,
            held: None,
            seated: None,
            costume: None,
        }
    }
}

/// Sprite em buffer: imagem + âncora (centro dos pés).
#[derive(Clone, Debug)]
pub struct Sprite {
    pub buf: PixelBuf,
    pub ax: i32,
    pub ay: i32,
}

fn seated_only(p: Pose) -> bool {
    matches!(p, Pose::Sit | Pose::Type | Pose::Sleep | Pose::Wait)
}
fn never_seated(p: Pose) -> bool {
    matches!(p, Pose::Walk | Pose::Run | Pose::Stretch | Pose::Play | Pose::Groom)
}
/// Poses que posicionam as mãos (e o item) por conta própria.
fn own_hands(p: Pose) -> bool {
    matches!(
        p,
        Pose::Play
            | Pose::Drink
            | Pose::RaiseHand
            | Pose::Stretch
            | Pose::Cheer
            | Pose::Laugh
            | Pose::Game
            | Pose::Rps
            | Pose::Groom
            | Pose::Sulk
    )
}
/// Gestos do jokenpô.
fn gesture(h: HeldItem) -> bool {
    matches!(h, HeldItem::Rock | HeldItem::Paper | HeldItem::Scissors)
}
fn two_handed(h: HeldItem) -> bool {
    matches!(h, HeldItem::Box | HeldItem::Laptop | HeldItem::Papers | HeldItem::Book)
}

pub fn is_seated(pose: Pose, seated: Option<bool>) -> bool {
    seated_only(pose) || (seated.unwrap_or(false) && !never_seated(pose))
}

// ---------------------------------------------------------------- paleta

struct CharPal {
    skin: Ramp,
    hair: Ramp,
    top: Ramp,
    acc: Ramp,
    bottom: Ramp,
    shoes: Ramp,
    item: Ramp,
    eye_top: Cor,
    eye_bot: Cor,
    blush: Cor,
    mouth: Cor,
    mouth_open: Cor,
    shaved: Cor,
    stubble: Cor,
}

fn palette_of(a: &Aparencia) -> CharPal {
    let skin_c = parse_color(&a.skin);
    let hair_c = parse_color(&a.hair);
    let eyes_c = parse_color(&a.eyes);
    let skin = ramp(skin_c, 0.07);
    let dark = luminance(skin_c) < 0.38;
    CharPal {
        skin,
        hair: ramp(hair_c, 0.09),
        top: ramp(parse_color(&a.top), 0.08),
        acc: ramp(parse_color(&a.top_accent), 0.08),
        bottom: ramp(parse_color(&a.bottom), 0.07),
        shoes: ramp(parse_color(&a.shoes), 0.08),
        item: ramp(parse_color(&a.accessory_color), 0.1),
        eye_top: if dark { hex(0xece8f2) } else { hex(0x1d1826) },
        eye_bot: if dark {
            mix(eyes_c, hex(0x0c0910), 0.55)
        } else {
            mix(eyes_c, hex(0x1d1826), 0.25)
        },
        blush: mix(skin_c, hex(0xff7a7a), 0.32),
        mouth: shade(skin_c, -0.2),
        mouth_open: hex(0x7a2e35),
        shaved: mix(skin_c, hair_c, 0.42),
        stubble: mix(skin_c, hair_c, 0.3),
    }
}

// ---------------------------------------------------------------- rig (pose -> posições)

type Pt = (i32, i32);

#[derive(Clone, Debug)]
struct Arm {
    /// Caminho do pincel 2x2: ombro -> ... -> mão (coordenadas em pé, sem deslocamento).
    pts: Vec<Pt>,
}

fn arm(pts: &[Pt]) -> Arm {
    Arm { pts: pts.to_vec() }
}

#[derive(Clone, Copy, Debug, Default)]
struct Leg {
    dx: i32,
    dy: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Olhos {
    Open,
    Closed,
    Half,
    Happy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Boca {
    None,
    Open,
    Wide,
    Frown,
}

struct Rig {
    view: Vista,
    seated: bool,
    /// Deslocamento vertical do tronco/braços/cabeça (sentado, respiração, quique).
    ub: i32,
    /// Deslocamento extra só da cabeça (cochilo).
    hd: i32,
    /// Inclinação para frente no perfil: desloca cabeça/tronco em x.
    lean: i32,
    leg_a: Leg,
    leg_b: Leg,
    /// Braço A = esquerdo da tela (frente/costas) ou distante (perfil). B = direito/próximo.
    arm_a: Arm,
    arm_b: Arm,
    eyes: Olhos,
    mouth: Boca,
    held: HeldItem,
    /// Item atrás do corpo (costas).
    item_behind: bool,
    /// Mãos que seguram o item com as duas mãos (desenhadas por cima do item).
    two_hands: bool,
    /// Posição fixa do item (coordenadas em pé, sem ub/lean); `None` = acompanha a mão do braço B.
    item_at: Option<Pt>,
    /// Sentado: a ponta do sapato direito sobe 1 px.
    toe_tap: bool,
    /// Pontas dos dedos batendo sobre o braço (de costas, braços cruzados).
    tap_at: Option<Pt>,
    /// Uma pipoca entre os dedos, a caminho da boca.
    kernel_at: Option<Pt>,
    /// De frente: braços cruzados desenhados à mão; 1 = dedos levantados.
    cross_front: Option<u8>,
}

fn make_rig(req: &PedidoQuadro, view: Vista) -> Rig {
    let pose = req.pose;
    let n = pose.quadros();
    let f = req.frame.rem_euclid(n);
    let seated = is_seated(pose, req.seated);
    let held = req.held.unwrap_or(HeldItem::None);
    let side = view == Vista::Side;
    let mut rig = Rig {
        view,
        seated,
        ub: if seated { SEAT_DROP } else { 0 },
        hd: 0,
        lean: 0,
        leg_a: Leg::default(),
        leg_b: Leg::default(),
        arm_a: if side {
            arm(&[(12, 18), (12, 22)])
        } else {
            arm(&[(6, 18), (6, 22)])
        },
        arm_b: if side {
            arm(&[(10, 18), (10, 22)])
        } else {
            arm(&[(16, 18), (16, 22)])
        },
        eyes: Olhos::Open,
        mouth: Boca::None,
        held,
        item_behind: view == Vista::Up,
        two_hands: false,
        item_at: None,
        toe_tap: false,
        tap_at: None,
        kernel_at: None,
        cross_front: None,
    };

    match pose {
        Pose::Stand | Pose::Sit => {
            // Respiração: a cabeça desce 1 px no segundo quadro.
            if f == 1 {
                rig.hd = 1;
            }
        }
        Pose::Walk | Pose::Run => {
            let run = pose == Pose::Run;
            let amp = if run { 2 } else { 1 };
            let fi = f as usize;
            if f == 1 || f == 3 {
                rig.ub -= 1;
            }
            if side {
                let sw = [amp + 2, 0, -(amp + 2), 0][fi];
                rig.leg_b = Leg {
                    dx: -sw,
                    dy: if f == 3 { -2 } else { 0 },
                };
                rig.leg_a = Leg {
                    dx: sw,
                    dy: if f == 1 { -2 } else { 0 },
                };
                let r1 = if run { 1 } else { 0 };
                let hs = [-2 - r1, 0, 2 + r1, 0][fi];
                rig.arm_b = arm(&[(10, 18), (10 + hs, if run { 21 } else { 22 })]);
                rig.arm_a = arm(&[(12, 18), (12 - hs, if run { 21 } else { 22 })]);
                if run {
                    rig.lean = -1;
                }
            } else {
                rig.leg_a.dy = [1, 0, 0, -amp][fi];
                rig.leg_b.dy = [0, -amp, 1, 0][fi];
                let s_a = [-1, 0, 1, 0][fi] * if run { 2 } else { 1 };
                let r1 = if run { 1 } else { 0 };
                rig.arm_a = arm(&[(6, 18), (6 - r1, 22 + s_a)]);
                rig.arm_b = arm(&[(16, 18), (16 + r1, 22 - s_a)]);
            }
        }
        Pose::Type => {
            let up = f % 2 == 0;
            let (u0, u1) = if up { (-1, 0) } else { (0, -1) };
            if view == Vista::Up {
                rig.arm_a = arm(&[(7, 19), (5, 21), (6, 18 + u0)]);
                rig.arm_b = arm(&[(15, 19), (17, 21), (16, 18 + u1)]);
            } else if view == Vista::Down {
                rig.arm_a = arm(&[(6, 18), (6, 21), (8, 22 + if up { 0 } else { 1 })]);
                rig.arm_b = arm(&[(16, 18), (16, 21), (14, 22 + if up { 1 } else { 0 })]);
            } else {
                rig.arm_b = arm(&[(10, 18), (9, 21), (6, 21 + if up { 0 } else { -1 })]);
                rig.arm_a = arm(&[(12, 18), (11, 21), (7, 21 + if up { -1 } else { 0 })]);
            }
        }
        Pose::Sleep => {
            rig.hd = if f == 0 { 2 } else { 3 };
            rig.eyes = Olhos::Closed;
            if view == Vista::Down {
                rig.arm_a = arm(&[(6, 18), (7, 21), (9, 22)]);
                rig.arm_b = arm(&[(16, 18), (15, 21), (13, 22)]);
            }
        }
        Pose::RaiseHand => {
            let wave = if f == 1 { 1 } else { 0 };
            if side {
                rig.arm_b = arm(&[(10, 18), (4, 14), (3 - wave, 6)]);
            } else {
                rig.arm_b = arm(&[(16, 18), (19, 14), (19 + wave, 7 + wave)]);
            }
            rig.mouth = if view == Vista::Down && f == 0 {
                Boca::Open
            } else {
                Boca::None
            };
        }
        Pose::Talk => {
            rig.mouth = if f == 0 { Boca::Open } else { Boca::None };
            if side {
                rig.arm_b = arm(&[(10, 18), (9, 21), if f == 0 { (6, 19) } else { (7, 21) }]);
            } else if f == 0 {
                rig.arm_b = arm(&[(16, 18), (17, 21), (18, 19)]);
            } else {
                rig.arm_a = arm(&[(6, 18), (5, 21), (4, 19)]);
            }
        }
        Pose::Stretch => {
            rig.eyes = Olhos::Closed;
            rig.mouth = if view == Vista::Down { Boca::Open } else { Boca::None };
            if f == 1 {
                rig.ub -= 1;
            }
            let t = if f == 0 { 4 } else { 3 };
            if side {
                rig.arm_b = arm(&[(10, 18), (5, 13), (5, t)]);
                rig.arm_a = arm(&[(12, 18), (17, 12), (16, t)]);
            } else {
                rig.arm_a = arm(&[(6, 18), (4, 13), if f == 0 { (5, 5) } else { (4, 4) }]);
                rig.arm_b = arm(&[(16, 18), (18, 13), if f == 0 { (17, 5) } else { (18, 4) }]);
            }
        }
        Pose::Read => {
            rig.held = if held == HeldItem::None { HeldItem::Book } else { held };
            if f == 1 {
                rig.hd = 1;
            }
        }
        Pose::Play => {
            rig.held = HeldItem::Paddle;
            if side {
                rig.arm_b = if f == 0 {
                    arm(&[(10, 18), (13, 20), (15, 18)])
                } else {
                    arm(&[(10, 18), (8, 19), (5, 18)])
                };
            } else {
                rig.arm_b = if f == 0 {
                    arm(&[(16, 18), (18, 20), (19, 18)])
                } else {
                    arm(&[(16, 18), (18, 17), (19, 14)])
                };
            }
        }
        Pose::Use => {
            let p = if f == 1 { 1 } else { 0 };
            if view == Vista::Up {
                rig.arm_b = arm(&[(16, 18), (17, 15), (16, 12 - p)]);
            } else if view == Vista::Down {
                rig.arm_b = arm(&[(16, 18), (16, 21), (14, 23 + p)]);
            } else {
                rig.arm_b = arm(&[(10, 18), (8, 20), (5 - p, 20)]);
            }
        }
        Pose::Wait => wait_rig(&mut rig, view, f, held),
        Pose::Drink => {
            if held == HeldItem::None {
                rig.held = HeldItem::Coffee;
            }
            let up = f == 1;
            rig.arm_b = if side {
                if up {
                    arm(&[(10, 18), (8, 19), (6, 15)])
                } else {
                    arm(&[(10, 18), (10, 21), (8, 21)])
                }
            } else if view == Vista::Down {
                if up {
                    arm(&[(16, 18), (16, 19), (13, 15)])
                } else {
                    arm(&[(16, 18), (17, 21), (16, 21)])
                }
            } else if up {
                arm(&[(16, 18), (18, 17), (16, 14)])
            } else {
                arm(&[(16, 18), (17, 21), (16, 21)])
            };
        }
        Pose::Cheer => cheer_rig(&mut rig, view, f),
        Pose::Laugh => laugh_rig(&mut rig, view, f),
        Pose::Game => game_rig(&mut rig, view, f),
        Pose::Rps => rps_rig(&mut rig, view, f, held),
        Pose::Groom => groom_rig(&mut rig, view, f, held),
        Pose::Sulk => sulk_rig(&mut rig, view, f),
    }

    // Itens segurados: braços e posição do item (exceto poses que já posicionam a mão).
    let h = rig.held;
    if h != HeldItem::None && rig.item_at.is_none() && !own_hands(pose) {
        if two_handed(h) || pose == Pose::Read {
            rig.two_hands = true;
            if side {
                rig.arm_b = arm(&[(10, 18), (10, 21), (7, 21)]);
                rig.arm_a = arm(&[(12, 18), (12, 21), (8, 20)]);
            } else {
                rig.arm_a = arm(&[(6, 18), (6, 20), (8, 21)]);
                rig.arm_b = arm(&[(16, 18), (16, 20), (14, 21)]);
            }
        } else if !matches!(pose, Pose::Type | Pose::Use | Pose::Sleep | Pose::Talk) {
            // Copo, garrafa ou raquete numa mão só, braço dobrado à frente.
            if side {
                rig.arm_b = arm(&[(10, 18), (10, 21), (8, 21)]);
            } else {
                rig.arm_b = arm(&[(16, 18), (17, 21), (16, 21)]);
            }
        }
    }
    if h == HeldItem::Paddle && pose != Pose::Play {
        rig.held = if matches!(pose, Pose::Stand | Pose::Walk | Pose::Run) {
            HeldItem::Paddle
        } else {
            HeldItem::None
        };
    }
    rig
}

/// Pose 'wait': sentado e recostado; com pipoca, balde e mão indo à boca; sem item, braços cruzados batendo os
/// dedos e o pé; outros itens: como 'sit' segurando o item.
fn wait_rig(rig: &mut Rig, view: Vista, f: i32, held: HeldItem) {
    match view {
        Vista::Down => rig.ub -= 1,
        Vista::Up => rig.ub += 1,
        Vista::Side => rig.lean = 1,
    }
    let eat = f == 1;
    if held == HeldItem::Popcorn {
        rig.item_behind = false;
        match view {
            Vista::Down => {
                rig.item_at = Some((9, 17));
                rig.arm_a = arm(&[(6, 18), (6, 21), (9, 21)]);
                rig.arm_b = if eat {
                    arm(&[(16, 18), (17, 19), (11, 15)])
                } else {
                    arm(&[(16, 18), (16, 20), (15, 20)])
                };
                rig.mouth = if eat { Boca::None } else { Boca::Open };
                if eat {
                    rig.kernel_at = Some((11, 14));
                }
            }
            Vista::Up => {
                rig.item_at = Some((0, 18));
                rig.arm_b = arm(&[(16, 18), (16, 22)]);
                rig.arm_a = if eat {
                    arm(&[(6, 18), (3, 16), (6, 13)])
                } else {
                    arm(&[(6, 18), (4, 20), (3, 18)])
                };
            }
            Vista::Side => {
                rig.item_at = Some((3, 18));
                rig.arm_a = arm(&[(12, 18), (12, 21), (8, 22)]);
                rig.arm_b = if eat {
                    arm(&[(10, 18), (9, 21), (5, 16)])
                } else {
                    arm(&[(10, 18), (10, 21), (6, 19)])
                };
                rig.mouth = if eat { Boca::None } else { Boca::Open };
                if eat {
                    rig.kernel_at = Some((5, 15));
                }
            }
        }
        return;
    }
    if held != HeldItem::None {
        return;
    }
    // Braços cruzados, batendo os dedos (no 2º quadro a mão de cima sobe 1 px) e o pé.
    let lifted = f == 1;
    rig.eyes = Olhos::Half;
    rig.toe_tap = lifted;
    let tap = if lifted { -1 } else { 0 };
    match view {
        Vista::Down => rig.cross_front = Some(if lifted { 1 } else { 0 }),
        Vista::Up => {
            rig.arm_a = arm(&[(6, 18), (4, 20), (6, 22)]);
            rig.arm_b = arm(&[(16, 18), (18, 20), (16, 22)]);
            rig.tap_at = Some((3, 19 + tap));
        }
        Vista::Side => {
            rig.arm_a = arm(&[(12, 18), (12, 21), (9, 21)]);
            rig.arm_b = arm(&[(10, 18), (10, 21), (7, 20 + tap)]);
        }
    }
}

// ---------------------------------------------------------------- vida social

/// 'cheer': os dois braços para o alto em V, boca aberta; no quadro 1, pulinho e olhos de alegria.
fn cheer_rig(rig: &mut Rig, view: Vista, f: i32) {
    let jump = f == 1;
    rig.mouth = Boca::Open;
    if jump {
        rig.eyes = Olhos::Happy;
        if rig.seated {
            rig.ub -= 1;
        } else {
            rig.ub -= 2;
            rig.leg_a = Leg { dx: 0, dy: -2 };
            rig.leg_b = Leg { dx: 0, dy: -2 };
        }
    }
    if view == Vista::Side {
        rig.arm_b = if jump {
            arm(&[(10, 18), (5, 13), (3, 3)])
        } else {
            arm(&[(10, 18), (6, 13), (4, 4)])
        };
        rig.arm_a = if jump {
            arm(&[(12, 18), (17, 12), (18, 2)])
        } else {
            arm(&[(12, 18), (16, 12), (17, 3)])
        };
        return;
    }
    rig.arm_a = if jump {
        arm(&[(6, 18), (3, 12), (2, 3)])
    } else {
        arm(&[(6, 18), (4, 12), (3, 4)])
    };
    rig.arm_b = if jump {
        arm(&[(16, 18), (19, 12), (20, 3)])
    } else {
        arm(&[(16, 18), (18, 12), (19, 4)])
    };
}

/// 'laugh': olhos fechados em arco, boca larga, uma mão na barriga e o corpo sacudindo 1 px.
fn laugh_rig(rig: &mut Rig, view: Vista, f: i32) {
    rig.eyes = Olhos::Happy;
    rig.mouth = if f == 0 { Boca::Wide } else { Boca::Open };
    if f == 0 {
        rig.ub -= 1;
    }
    if view == Vista::Side {
        rig.lean = if f == 0 { 1 } else { -1 };
        rig.arm_b = arm(&[(10, 18), (10, 21), (7, 22)]);
        rig.arm_a = if f == 0 {
            arm(&[(12, 18), (12, 22)])
        } else {
            arm(&[(12, 18), (11, 21), (9, 23)])
        };
        return;
    }
    if view == Vista::Up {
        rig.arm_a = arm(&[(6, 18), (4, 21), (7, 22)]);
        rig.arm_b = arm(&[(16, 18), (18, 21), (15, 22)]);
        return;
    }
    rig.arm_b = arm(&[(16, 18), (17, 21), (14, 22)]);
    rig.arm_a = if f == 0 {
        arm(&[(6, 18), (6, 22)])
    } else {
        arm(&[(6, 18), (5, 21), (4, 23)])
    };
}

/// 'game': controle nas duas mãos à frente do peito, polegares alternando.
fn game_rig(rig: &mut Rig, view: Vista, f: i32) {
    rig.held = HeldItem::Controller;
    rig.two_hands = true;
    let a = if f == 0 { 0 } else { 1 };
    let b = 1 - a;
    if view == Vista::Down {
        rig.item_at = Some((9, 20));
        rig.arm_a = arm(&[(6, 18), (6, 20), (8, 20 + a)]);
        rig.arm_b = arm(&[(16, 18), (16, 20), (15, 20 + b)]);
        return;
    }
    if view == Vista::Side {
        rig.lean = -1;
        rig.item_at = Some((4, 19));
        rig.arm_a = arm(&[(12, 18), (11, 21), (7, 20 + a)]);
        rig.arm_b = arm(&[(10, 18), (10, 21), (6, 20 + b)]);
        return;
    }
    rig.held = HeldItem::None;
    rig.two_hands = false;
    rig.arm_a = arm(&[(6, 18), (4, 20), (7, 21 + a)]);
    rig.arm_b = arm(&[(16, 18), (18, 20), (15, 21 + b)]);
}

/// 'rps' (pedra-papel-tesoura): sem gesto, o punho sobe e desce na contagem; com gesto, braço estendido.
fn rps_rig(rig: &mut Rig, view: Vista, f: i32, held: HeldItem) {
    let reveal = gesture(held);
    rig.held = if reveal { held } else { HeldItem::Rock };
    rig.item_behind = false;
    if !reveal {
        let up = f == 0;
        if view != Vista::Up {
            rig.mouth = if up { Boca::Open } else { Boca::None };
        }
        match view {
            Vista::Side => {
                rig.arm_b = if up {
                    arm(&[(10, 18), (6, 16), (3, 12)])
                } else {
                    arm(&[(10, 18), (6, 18), (3, 16)])
                };
                rig.arm_a = arm(&[(12, 18), (12, 22)]);
            }
            Vista::Down => {
                rig.arm_b = if up {
                    arm(&[(16, 18), (18, 15), (18, 11)])
                } else {
                    arm(&[(16, 18), (18, 18), (18, 15)])
                };
                rig.arm_a = arm(&[(6, 18), (5, 21), (6, 22)]);
            }
            Vista::Up => {
                rig.arm_b = if up {
                    arm(&[(16, 18), (19, 15), (20, 11)])
                } else {
                    arm(&[(16, 18), (19, 18), (20, 15)])
                };
                rig.arm_a = arm(&[(6, 18), (6, 22)]);
            }
        }
        return;
    }
    let bob = if f == 1 { -1 } else { 0 };
    match view {
        Vista::Side => {
            rig.arm_b = arm(&[(10, 18), (7, 19), (4, 19 + bob)]);
            rig.arm_a = arm(&[(12, 18), (12, 22)]);
        }
        Vista::Down => {
            rig.arm_b = arm(&[(16, 18), (16, 20), (13, 20 + bob)]);
            rig.arm_a = arm(&[(6, 18), (6, 22)]);
        }
        Vista::Up => {
            rig.arm_b = arm(&[(16, 18), (19, 18), (21, 17 + bob)]);
            rig.arm_a = arm(&[(6, 18), (6, 22)]);
        }
    }
}

/// 'groom' (diante do espelho): uma mão perto do rosto/cabelo indo e voltando.
fn groom_rig(rig: &mut Rig, view: Vista, f: i32, held: HeldItem) {
    rig.item_behind = false;
    let comb = held == HeldItem::Comb;
    if view == Vista::Up {
        rig.arm_b = if f == 0 {
            arm(&[(16, 18), (20, 15), (18, 11)])
        } else {
            arm(&[(16, 18), (20, 14), (17, 9)])
        };
        return;
    }
    if view == Vista::Side {
        rig.arm_b = if comb {
            if f == 0 {
                arm(&[(10, 18), (8, 15), (9, 9)])
            } else {
                arm(&[(10, 18), (8, 14), (11, 8)])
            }
        } else if f == 0 {
            arm(&[(10, 18), (9, 17), (6, 15)])
        } else {
            arm(&[(10, 18), (9, 16), (6, 14)])
        };
        return;
    }
    rig.arm_b = if comb {
        if f == 0 {
            arm(&[(16, 18), (19, 14), (18, 9)])
        } else {
            arm(&[(16, 18), (19, 13), (16, 8)])
        }
    } else if f == 0 {
        arm(&[(16, 18), (18, 17), (14, 15)])
    } else {
        arm(&[(16, 18), (18, 17), (13, 15)])
    };
    if !comb {
        rig.mouth = Boca::None;
    }
}

/// 'sulk' (chateado): ombros caídos, cabeça baixa, olhos semicerrados e braços pendurados.
fn sulk_rig(rig: &mut Rig, view: Vista, f: i32) {
    rig.eyes = Olhos::Half;
    rig.mouth = Boca::Frown;
    rig.hd = if f == 0 { 1 } else { 2 };
    if !rig.seated {
        rig.ub += 1;
    }
    if view == Vista::Side {
        rig.lean = -1;
        rig.arm_b = arm(&[(10, 18), (10, 22)]);
        rig.arm_a = arm(&[(12, 18), (12, 22)]);
        return;
    }
    rig.arm_a = arm(&[(6, 18), (7, 22)]);
    rig.arm_b = arm(&[(16, 18), (15, 22)]);
}

// ---------------------------------------------------------------- desenho

/// Contexto de desenho: buffer + aparência + paleta + rig.
struct Dc<'a> {
    b: PixelBuf,
    a: &'a Aparencia,
    p: CharPal,
    r: Rig,
}

/// Braços cruzados de frente, pixel a pixel.
fn draw_crossed_arms(dc: &mut Dc, sl: Ramp, sleeve: i32, fingers_up: bool) {
    let y = dc.r.ub;
    let fa = if sleeve < 4 { dc.p.skin } else { sl }; // antebraço: pele em mangas curtas
    let sk = dc.p.skin;
    let b = &mut dc.b;
    for yy in 18..=20 {
        b.set(6, yy + y, if yy == 20 { sl.dk } else { sl.base });
        b.set(7, yy + y, sl.dk);
        b.set(16, yy + y, sl.base);
        b.set(17, yy + y, if yy == 20 { sl.dd } else { sl.dk });
    }
    b.hline(8, 15, 21 + y, fa.dk);
    b.set(16, 21 + y, sk.base);
    b.set(17, 21 + y, sk.dk);
    b.hline(8, 17, 19 + y, fa.lt);
    b.hline(8, 17, 20 + y, fa.base);
    b.set(17, 20 + y, fa.dk);
    b.set(12, 20 + y, fa.dk); // dobra onde os antebraços se cruzam
    let hy = if fingers_up { 18 } else { 19 };
    b.set(5, hy + y, sk.lt);
    b.set(6, hy + y, sk.base);
    b.set(5, hy + 1 + y, sk.base);
    b.set(6, hy + 1 + y, sk.dk);
    b.set(7, 19 + y, sk.base);
    b.set(7, 20 + y, sk.dk);
}

fn hair_palette(p: &CharPal, buzz: bool) -> Paleta {
    let h = p.hair;
    if buzz {
        let b = mix(h.base, p.skin.base, 0.3);
        return Paleta::new(&[
            ('o', b),
            ('h', mix(h.lt, p.skin.base, 0.3)),
            ('H', mix(h.hi, p.skin.base, 0.35)),
            ('d', mix(h.dk, p.skin.base, 0.2)),
            ('D', h.dd),
            ('z', p.shaved),
            ('k', p.skin.hi),
        ]);
    }
    Paleta::new(&[
        ('o', h.base),
        ('h', h.lt),
        ('H', h.hi),
        ('d', h.dk),
        ('D', h.dd),
        ('z', p.shaved),
        ('k', p.skin.hi),
    ])
}

fn stamp_tpl(dc: &mut Dc, tpl: &Tpl, pal: &Paleta, dy: i32, textured: bool) {
    let ox = HX + tpl.x + dc.r.lean;
    let oy = HY + tpl.y + dy;
    if !textured {
        dc.b.stamp(tpl.rows, ox, oy, pal, false);
        return;
    }
    // Textura de cachos: pontilhado determinístico nas áreas de base.
    let n = tpl.rows.len() as i32;
    for (r, row) in tpl.rows.iter().enumerate() {
        let r = r as i32;
        for (i, &c) in row.as_bytes().iter().enumerate() {
            let mut ch = c;
            if ch == b'.' || ch == b' ' {
                continue;
            }
            if ch == b'o' {
                let k = (i as i32 * 5 + (tpl.y + r) * 3) % 7;
                if k == 0 {
                    ch = b'd';
                } else if k == 3 && 2 * r < n {
                    ch = b'h';
                }
            }
            dc.b.set_opt(ox + i as i32, oy + r, pal.get(ch));
        }
    }
}

fn draw_head(dc: &mut Dc) {
    let p = &dc.p;
    let r = &dc.r;
    let tpl = &HEAD_BASE[r.view as usize];
    let dy = r.ub + r.hd;
    let closed = matches!(r.eyes, Olhos::Closed | Olhos::Happy);
    let half = r.eyes == Olhos::Half;
    let pupil = if luminance(p.eye_top) > 0.5 {
        p.eye_bot
    } else {
        p.eye_top
    };
    let pal = Paleta::new(&[
        ('s', p.skin.base),
        ('S', p.skin.dk),
        ('L', p.skin.lt),
        (
            'e',
            if closed {
                p.skin.base
            } else if half {
                shade(p.skin.base, -0.16)
            } else {
                p.eye_top
            },
        ),
        (
            'E',
            if closed {
                shade(p.skin.base, -0.3)
            } else if half {
                pupil
            } else {
                p.eye_bot
            },
        ),
        ('b', p.blush),
        (
            'm',
            if matches!(r.mouth, Boca::Open | Boca::Wide) {
                p.mouth_open
            } else if dc.a.look == Look::F {
                mix(p.mouth, hex(0xc0505a), 0.25)
            } else {
                p.mouth
            },
        ),
        ('r', p.skin.dk),
    ]);
    let ox = HX + tpl.x + r.lean;
    let oy = HY + tpl.y + dy;
    let (view, eyes, mouth, lean) = (r.view, r.eyes, r.mouth, r.lean);
    let (skin, mouth_c, mouth_open) = (p.skin, p.mouth, p.mouth_open);
    let b = &mut dc.b;
    b.stamp(tpl.rows, ox, oy, &pal, false);
    if eyes == Olhos::Happy && view != Vista::Up {
        // Olhos de riso: arco "^" de 3 px no lugar de cada olho.
        let ink = mix(skin.base, hex(0x1d1826), 0.7);
        let cols: &[i32] = if view == Vista::Down { &[4, 9] } else { &[3] };
        for &cx in cols {
            b.set(ox + cx, oy + 6, ink);
            b.set(ox + cx, oy + 7, skin.base);
            b.set(ox + cx - 1, oy + 7, ink);
            b.set(ox + cx + 1, oy + 7, ink);
        }
    }
    if mouth == Boca::Frown && view != Vista::Up {
        let corner = shade(mouth_c, -0.12);
        if view == Vista::Down {
            b.set(ox + 5, oy + 10, corner);
            b.set(ox + 8, oy + 10, corner);
        } else {
            b.set(ox + 3, oy + 10, corner);
        }
    }
    if mouth == Boca::Wide && view != Vista::Up {
        let tongue = hex(0xd8646e);
        if view == Vista::Down {
            b.set(ox + 5, oy + 9, mouth_open);
            b.set(ox + 8, oy + 9, mouth_open);
            b.set(ox + 6, oy + 10, tongue);
            b.set(ox + 7, oy + 10, tongue);
        } else {
            b.set(ox + 1, oy + 9, mouth_open);
            b.set(ox + 2, oy + 10, tongue);
        }
    }
    // Brilho na testa (luz de cima/esquerda).
    if view != Vista::Up {
        b.set(HX + 3 + lean, HY + 7 + dy, skin.lt);
    }
}

fn draw_facial_hair(dc: &mut Dc) {
    let style = dc.a.facial_hair.unwrap_or(FacialHair::None);
    if style == FacialHair::None || dc.r.view == Vista::Up {
        return;
    }
    let p = &dc.p;
    let ox = HX + dc.r.lean;
    let oy = HY + dc.r.ub + dc.r.hd;
    let stubble = style == FacialHair::Stubble;
    let c = if stubble { p.stubble } else { p.hair.base };
    let cd = if stubble { shade(p.stubble, -0.04) } else { p.hair.dk };
    let hair_dk = p.hair.dk;
    let view = dc.r.view;
    let b = &mut dc.b;
    let mut put = |cx: i32, cy: i32, col: Cor| b.set(ox + cx, oy + cy, col);
    if view == Vista::Down {
        match style {
            FacialHair::Beard | FacialHair::Stubble => {
                for cx in [1, 12] {
                    for cy in [10, 11] {
                        put(cx, cy, cd);
                    }
                }
                for cx in 1..=12 {
                    put(cx, 12, if cx > 9 { cd } else { c });
                }
                for cx in 2..=11 {
                    if !(6..=7).contains(&cx) {
                        put(cx, 13, if cx > 9 { cd } else { c });
                    }
                }
                for cx in 3..=10 {
                    put(cx, 14, cd);
                }
                if style == FacialHair::Beard {
                    put(5, 12, hair_dk);
                    put(8, 12, hair_dk);
                }
            }
            FacialHair::Mustache => {
                for cx in 5..=8 {
                    put(cx, 12, if cx == 8 { cd } else { c });
                }
            }
            FacialHair::Goatee => {
                put(5, 13, c);
                put(8, 13, cd);
                for cx in 5..=8 {
                    put(cx, 14, if cx > 6 { cd } else { c });
                }
            }
            FacialHair::None => {}
        }
    } else {
        match style {
            FacialHair::Beard | FacialHair::Stubble => {
                for cy in [10, 11] {
                    put(7, cy, cd);
                }
                for cx in 1..=8 {
                    put(cx, 12, c);
                }
                for cx in 1..=8 {
                    if cx != 2 {
                        put(cx, 13, if cx > 5 { cd } else { c });
                    }
                }
                for cx in 2..=8 {
                    put(cx, 14, cd);
                }
            }
            FacialHair::Mustache => {
                put(1, 12, c);
                put(2, 12, c);
                put(3, 12, cd);
            }
            FacialHair::Goatee => {
                put(1, 13, c);
                put(2, 14, c);
                put(3, 14, cd);
            }
            FacialHair::None => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Camada {
    Front,
    Back,
}

fn draw_hair(dc: &mut Dc, layer: Camada) {
    let style = dc.a.hair_style;
    let set = cabelo(style, dc.r.view);
    let tpl = match layer {
        Camada::Front => set.front,
        Camada::Back => set.back,
    };
    let Some(tpl) = tpl else { return };
    let pal = hair_palette(&dc.p, style == HairStyle::Buzz).com(
        'a',
        if dc.a.accessory == Accessory::Bow {
            dc.p.item.base
        } else {
            shade(parse_color(&dc.a.top), 0.05)
        },
    );
    let dy = dc.r.ub + dc.r.hd;
    stamp_tpl(dc, &tpl, &pal, dy, texturizado(style));
}

fn draw_accessory(dc: &mut Dc) {
    let ox = HX + dc.r.lean;
    let oy = HY + dc.r.ub + dc.r.hd;
    let it = dc.p.item;
    let v = dc.r.view;
    let acc = dc.a.accessory;
    let b = &mut dc.b;
    let put = |b: &mut PixelBuf, cx: i32, cy: i32, col: Cor| b.set(ox + cx, oy + cy, col);
    match acc {
        Accessory::Glasses => {
            // Duas lentes emolduradas (o olho continua visível dentro) + ponte e hastes.
            let fr = shade(it.dk, -0.08);
            let lens = parse_color("rgba(225,240,255,0.6)");
            if v == Vista::Down {
                for x0 in [3, 8] {
                    put(b, x0, 10, fr);
                    put(b, x0 + 1, 10, fr);
                    put(b, x0 + 2, 10, fr);
                    put(b, x0, 11, fr);
                    put(b, x0 + 2, 11, lens);
                }
                for cx in [1, 2, 6, 7, 11, 12] {
                    put(b, cx, 10, it.base);
                }
            } else if v == Vista::Side {
                put(b, 2, 10, fr);
                put(b, 3, 10, fr);
                put(b, 4, 10, fr);
                put(b, 2, 11, fr);
                put(b, 4, 11, fr);
                for cx in 5..=8 {
                    put(b, cx, 10, it.base);
                }
            } else {
                put(b, 0, 10, it.dk);
                put(b, 13, 10, it.dk);
            }
        }
        Accessory::Sunglasses => {
            let escuro = hex(0x15161c);
            let brilho = hex(0x5a6b8a);
            if v == Vista::Down {
                for cx in 2..=11 {
                    put(b, cx, 10, escuro);
                }
                for cx in [2, 3, 4, 5, 8, 9, 10, 11] {
                    put(b, cx, 11, if cx == 3 || cx == 9 { brilho } else { escuro });
                }
                put(b, 0, 10, escuro);
                put(b, 13, 10, escuro);
            } else if v == Vista::Side {
                for cx in 1..=4 {
                    put(b, cx, 10, escuro);
                }
                for cx in 1..=3 {
                    put(b, cx, 11, if cx == 2 { brilho } else { escuro });
                }
                for cx in 5..=8 {
                    put(b, cx, 10, escuro);
                }
            } else {
                put(b, 0, 10, escuro);
                put(b, 13, 10, escuro);
            }
        }
        Accessory::Headphones => {
            if v == Vista::Side {
                for cx in 5..=9 {
                    put(b, cx, 2, if cx == 7 { it.lt } else { it.base });
                }
                put(b, 4, 3, it.base);
                put(b, 10, 3, it.dk);
                for cy in 4..=8 {
                    put(b, 7, cy, it.dk);
                }
                for cy in 9..=12 {
                    for cx in 6..=9 {
                        put(b, cx, cy, if cy == 9 || cx == 6 { it.lt } else { it.base });
                    }
                }
                put(b, 9, 12, it.dk);
            } else {
                for cx in 3..=10 {
                    put(b, cx, 1, if cx < 6 { it.lt } else { it.base });
                }
                put(b, 2, 2, it.base);
                put(b, 11, 2, it.dk);
                for cy in 3..=8 {
                    put(b, 1, cy, it.base);
                    put(b, 12, cy, it.dk);
                }
                for cy in 9..=12 {
                    put(b, 0, cy, it.base);
                    put(b, 1, cy, if cy == 9 { it.lt } else { it.base });
                    put(b, 12, cy, it.dk);
                    put(b, 13, cy, it.dk);
                }
            }
        }
        Accessory::Cap => {
            let brim = it.dk;
            let pal = Paleta::new(&[('o', it.base), ('h', it.lt), ('H', it.hi), ('d', it.dk), ('b', brim)]);
            if v == Vista::Down {
                let rows = [
                    "....oooooo....",
                    "..oohhhhoooo..",
                    ".ohhHhhhooood.",
                    ".oohhhooooood.",
                    "bbbbbbbbbbbbbb",
                ];
                b.stamp(&rows, ox, oy + 2, &pal, false);
                put(b, 6, 3, hex(0xf4f2ee));
                put(b, 7, 3, hex(0xf4f2ee));
            } else if v == Vista::Up {
                let rows = [
                    "....oooooo....",
                    "..oohhhhoooo..",
                    ".ohhHhhhooood.",
                    ".oohhhooooood.",
                    ".oooo....oodd.",
                    ".....d..d.....",
                ];
                let pal = Paleta::new(&[('o', it.base), ('h', it.lt), ('H', it.hi), ('d', it.dk)]);
                b.stamp(&rows, ox, oy + 2, &pal, false);
            } else {
                let rows = [
                    ".....oooooo...",
                    "...oohhhhooo..",
                    "..ohHhhhoooood",
                    "..ohhhooooooo.",
                    "bbbbbboooood..",
                ];
                b.stamp(&rows, ox - 1, oy + 2, &pal, false);
            }
        }
        Accessory::Beanie => {
            let rib = it.dk;
            let rows: [&str; 6] = if v == Vista::Side {
                [
                    ".....ww.......",
                    "....oooooo....",
                    "..oohhhooooo..",
                    ".ohhHhhoooood.",
                    ".ohhhhooooood.",
                    ".rrrrrrrrrrrr.",
                ]
            } else {
                [
                    "......ww......",
                    "....oooooo....",
                    "..oohhhooooo..",
                    ".ohhHhhoooood.",
                    ".ohhhhooooood.",
                    "rrrrrrrrrrrrrr",
                ]
            };
            let pal = Paleta::new(&[
                ('o', it.base),
                ('h', it.lt),
                ('H', it.hi),
                ('d', it.dk),
                ('r', rib),
                ('w', hex(0xf4f2ee)),
            ]);
            b.stamp(&rows, ox, oy + 1, &pal, false);
            let mut cx = 1;
            while cx <= 12 {
                put(b, cx, 6, shade(rib, -0.06));
                cx += 2;
            }
        }
        Accessory::Earrings => {
            if v == Vista::Down {
                put(b, 0, 12, it.base);
                put(b, 13, 12, it.dk);
            } else if v == Vista::Side {
                put(b, 8, 12, it.base);
            }
        }
        Accessory::Bow => {
            let rows = ["oo.oo", "ohdho", ".o.o."];
            let pal = Paleta::new(&[('o', it.base), ('h', it.lt), ('d', it.dd)]);
            match v {
                Vista::Down => b.stamp(&rows, ox + 8, oy + 2, &pal, false),
                Vista::Up => b.stamp(&rows, ox + 1, oy + 2, &pal, false),
                Vista::Side => b.stamp(&rows, ox + 7, oy + 1, &pal, false),
            }
        }
        Accessory::None => {}
    }
}

// ----- corpo

/// Pincel 2x2 ao longo do caminho do braço: manga até `sleeve` pontos, depois pele; mão no fim.
fn draw_arm(dc: &mut Dc, a: &Arm, sleeve_col: Ramp, sleeve: i32, dim: f64, back_shadow: bool) {
    let mut pts: Vec<Pt> = Vec::new();
    for i in 0..a.pts.len().saturating_sub(1) {
        let (x0, y0) = a.pts[i];
        let (x1, y1) = a.pts[i + 1];
        let steps = (x1 - x0).abs().max((y1 - y0).abs());
        let div = steps.max(1) as f64;
        for s in (if i == 0 { 0 } else { 1 })..=steps {
            pts.push((
                js_round(x0 as f64 + ((x1 - x0) as f64 * s as f64) / div) as i32,
                js_round(y0 as f64 + ((y1 - y0) as f64 * s as f64) / div) as i32,
            ));
        }
    }
    if a.pts.len() == 1 {
        pts.push(a.pts[0]);
    }
    let dy = dc.r.ub;
    let lean = dc.r.lean;
    let sk = if dim != 0.0 {
        ramp(shade(dc.p.skin.base, -dim), 0.07)
    } else {
        dc.p.skin
    };
    let sl = if dim != 0.0 {
        ramp(shade(sleeve_col.base, -dim), 0.08)
    } else {
        sleeve_col
    };
    let b = &mut dc.b;
    if back_shadow {
        // Linha de sombra atrás do braço (sobre o tronco) para separá-lo do corpo no perfil.
        let sep = shade(sleeve_col.dd, -0.06);
        for &(x, y) in &pts {
            if b.alpha(x + 2 + lean, y + dy) > 0 {
                b.set(x + 2 + lean, y + dy, sep);
            }
        }
    }
    let n = pts.len();
    for (i, &(x, y)) in pts.iter().enumerate() {
        let last = i == n - 1;
        let is_sleeve = (i as i32) < sleeve && !last;
        let c = if is_sleeve { sl } else { sk };
        b.set(x + lean, y + dy, c.base);
        b.set(x + 1 + lean, y + dy, c.dk);
        b.set(
            x + lean,
            y + 1 + dy,
            if is_sleeve && i as i32 == sleeve - 1 {
                c.dk
            } else {
                c.base
            },
        );
        b.set(x + 1 + lean, y + 1 + dy, c.dk);
    }
    let (hx, hy) = pts[n - 1];
    b.set(hx + lean, hy + dy, sk.lt);
    b.set(hx + 1 + lean, hy + dy, sk.base);
    b.set(hx + lean, hy + 1 + dy, sk.base);
    b.set(hx + 1 + lean, hy + 1 + dy, sk.dk);
}

fn sleeve_length(a: &Aparencia) -> i32 {
    match a.top_style {
        TopStyle::Tshirt | TopStyle::Polo => 2,
        TopStyle::Blouse => 3,
        _ => 99,
    }
}

fn draw_legs(dc: &mut Dc) {
    let pants = dc.p.bottom;
    let sh = dc.p.shoes;
    let style = dc.a.bottom_style.unwrap_or(BottomStyle::Pants);
    let skin_leg = style != BottomStyle::Pants;
    if dc.r.view == Vista::Side {
        draw_legs_side(dc, pants, sh, skin_leg);
        return;
    }
    let skin = dc.p.skin;
    let r = &dc.r;
    let b = &mut dc.b;
    if r.seated {
        if r.view == Vista::Down {
            // Colo (coxas em direção à câmera) e pontas dos sapatos.
            let y0 = 24 + r.ub;
            let lap_top = pants;
            b.rect(8, y0, 8, 1, lap_top.lt);
            b.rect(8, y0 + 1, 8, 1, lap_top.base);
            b.set(15, y0, lap_top.base);
            b.set(15, y0 + 1, lap_top.dk);
            b.set(11, y0 + 1, lap_top.dk);
            if skin_leg {
                b.rect(9, y0 + 2, 2, 1, skin.base);
                b.rect(13, y0 + 2, 2, 1, skin.dk);
            } else {
                b.rect(8, y0 + 2, 3, 1, pants.dk);
                b.rect(13, y0 + 2, 3, 1, pants.dk);
            }
            b.rect(8, 30, 3, 1, sh.base);
            b.set(8, 30, sh.lt);
            if r.toe_tap {
                // Ponta do pé direito no ar (o calcanhar fica no chão).
                b.rect(13, 29, 3, 1, sh.base);
                b.set(13, 29, sh.lt);
                b.set(14, 30, sh.dk);
            } else {
                b.rect(13, 30, 3, 1, sh.base);
                b.set(13, 30, sh.lt);
            }
        } else {
            let y0 = 24 + r.ub;
            b.rect(8, y0, 8, 2, pants.base);
            b.rect(8, y0 + 1, 8, 1, pants.dk);
            b.set(11, y0, pants.dk);
            b.set(12, y0, pants.dk);
        }
        return;
    }
    // Em pé (frente/costas). Quadril/cintura.
    let top = 24 + r.ub;
    b.rect(8, top, 8, 2, pants.base);
    b.set(15, top, pants.dk);
    b.set(15, top + 1, pants.dk);
    if style == BottomStyle::Skirt {
        b.rect(7, top + 2, 10, 1, pants.base);
        b.set(16, top + 2, pants.dk);
        b.rect(8, top + 2, 1, 1, pants.lt);
        b.set(11, top + 1, pants.dk);
        b.set(12, top + 2, pants.dk);
    }
    let leg = |b: &mut PixelBuf, x: i32, dy_foot: i32, shade_right: bool| {
        let y1 = 28 + dy_foot;
        for y in top + 2..=y1 {
            let is_skin = skin_leg && y >= top + 3;
            let c = if is_skin { skin } else { pants };
            b.set(x, y, c.base);
            b.set(x + 1, y, c.base);
            b.set(x + 2, y, if shade_right { c.dk } else { c.base });
        }
        // Sapato: duas linhas, ponta clara, sola escura.
        b.rect(x, y1 + 1, 3, 1, sh.base);
        b.set(x, y1 + 1, sh.lt);
        b.rect(x, y1 + 2, 3, 1, sh.dk);
    };
    let a1 = if r.view == Vista::Up { r.leg_b.dy } else { r.leg_a.dy };
    let b1 = if r.view == Vista::Up { r.leg_a.dy } else { r.leg_b.dy };
    leg(b, 8, a1, true);
    leg(b, 13, b1, true);
    if !skin_leg || style == BottomStyle::Shorts {
        b.set(10, top + 2, pants.dk);
        b.set(13, top + 2, pants.base);
    }
}

fn draw_legs_side(dc: &mut Dc, pants: Ramp, sh: Ramp, skin_leg: bool) {
    let style = dc.a.bottom_style.unwrap_or(BottomStyle::Pants);
    let skin = dc.p.skin;
    let r = &dc.r;
    let b = &mut dc.b;
    if r.seated {
        let y0 = 24 + r.ub; // linha do quadril
        // Coxa horizontal para a frente (esquerda) e canela para baixo.
        b.rect(7, y0 - 1, 7, 2, pants.base);
        b.rect(7, y0 - 1, 6, 1, pants.lt);
        b.set(13, y0, pants.dk);
        let shin = if skin_leg { skin } else { pants };
        b.rect(7, y0 + 1, 2, 30 - (y0 + 1), shin.base);
        b.set(8, y0 + 1, shin.dk);
        if r.toe_tap {
            b.rect(5, 29, 2, 1, sh.base);
            b.set(5, 29, sh.lt);
            b.rect(7, 30, 2, 1, sh.base);
        } else {
            b.rect(5, 30, 4, 1, sh.base);
            b.set(5, 30, sh.lt);
        }
        return;
    }
    let top = 24 + r.ub;
    b.rect(9, top, 5, 2, pants.base);
    b.set(9, top, pants.lt);
    b.set(13, top, pants.dk);
    b.set(13, top + 1, pants.dk);
    if style == BottomStyle::Skirt {
        b.rect(8, top + 1, 7, 2, pants.base);
        b.set(8, top + 1, pants.lt);
        b.set(14, top + 2, pants.dk);
    }
    let leg = |b: &mut PixelBuf, dx: i32, lift: i32, dim: bool| {
        // Perna de 3 px do quadril (x≈11) ao pé deslocado `dx`.
        let pc = if dim { ramp(pants.dk, 0.07) } else { pants };
        let sc = if dim { ramp(skin.dk, 0.07) } else { skin };
        let shc = if dim { ramp(sh.dk, 0.08) } else { sh };
        let y0 = top + 2;
        let y1 = 28 - lift;
        for y in y0..=y1 {
            let tt = (y - y0) as f64 / (y1 - y0).max(1) as f64;
            let x = js_round(10.0 + dx as f64 * tt) as i32;
            let c = if skin_leg && y >= top + 3 { sc } else { pc };
            b.set(x, y, c.lt);
            b.set(x + 1, y, c.base);
            b.set(x + 2, y, c.dk);
        }
        let fx = 10 + dx;
        b.rect(fx - 1, y1 + 1, 4, 1, shc.base);
        b.set(fx - 1, y1 + 1, shc.lt);
        b.rect(fx - 1, y1 + 2, 4, 1, shc.dk);
    };
    leg(b, r.leg_a.dx, -r.leg_a.dy, true);
    leg(b, r.leg_b.dx, -r.leg_b.dy, false);
}

fn draw_torso(dc: &mut Dc) {
    let y = 18 + dc.r.ub;
    let t = dc.p.top;
    let ac = dc.p.acc;
    let lx = dc.r.lean;
    let view = dc.r.view;
    let top_style = dc.a.top_style;
    let b = &mut dc.b;
    if view == Vista::Side {
        // Tronco de perfil (x 8..14), frente à esquerda.
        b.rect(8 + lx, y, 7, 6, t.base);
        for yy in y..y + 6 {
            b.set(8 + lx, yy, t.lt);
            b.set(14 + lx, yy, t.dk);
        }
        b.rect(8 + lx, y + 5, 7, 1, t.dk);
        match top_style {
            TopStyle::Hoodie => {
                b.rect(12 + lx, y - 1, 3, 2, t.dk);
                b.set(13 + lx, y - 1, t.base);
                b.set(9 + lx, y + 1, ac.base);
                b.set(9 + lx, y + 2, ac.base);
                b.rect(9 + lx, y + 4, 4, 1, t.dk);
            }
            TopStyle::ShirtTie => {
                b.set(9 + lx, y, t.hi);
                b.set(10 + lx, y, t.hi);
                for yy in y + 1..=y + 4 {
                    b.set(9 + lx, yy, ac.base);
                }
                b.set(9 + lx, y, ac.dk);
            }
            TopStyle::Jacket => {
                b.set(9 + lx, y + 1, ac.base);
                b.set(9 + lx, y + 2, ac.base);
                b.set(9 + lx, y + 3, ac.base);
                b.set(10 + lx, y, t.hi);
            }
            TopStyle::Sweater => {
                b.rect(9 + lx, y + 2, 6, 1, ac.base);
                b.rect(9 + lx, y + 5, 6, 1, t.dd);
            }
            TopStyle::Polo => {
                b.set(10 + lx, y, ac.base);
                b.set(11 + lx, y, ac.base);
            }
            TopStyle::Blouse => {
                b.set(9 + lx, y, ac.lt);
                b.set(10 + lx, y, ac.lt);
                b.set(9 + lx, y + 2, ac.base);
                b.rect(8 + lx, y + 5, 7, 1, t.dk);
            }
            TopStyle::Tshirt => {
                b.set(9 + lx, y + 2, ac.base);
            }
        }
        draw_lanyard(dc);
        return;
    }
    // Frente / costas: x 8..15.
    b.rect(8, y, 8, 6, t.base);
    for yy in y..y + 6 {
        b.set(8, yy, t.lt);
        b.set(15, yy, t.dk);
    }
    b.rect(8, y + 5, 8, 1, t.dk);
    b.set(8, y + 5, t.base);
    let front = view == Vista::Down;
    match top_style {
        TopStyle::Tshirt => {
            b.rect(10, y, 4, 1, t.dk);
            if front {
                b.rect(10, y + 2, 2, 2, ac.base);
                b.set(11, y + 3, ac.dk);
            }
        }
        TopStyle::Hoodie => {
            if front {
                b.rect(9, y, 6, 1, t.dk);
                b.set(9, y, t.lt);
                b.set(10, y + 1, ac.lt);
                b.set(10, y + 2, ac.base);
                b.set(13, y + 1, ac.lt);
                b.set(13, y + 2, ac.base);
                b.rect(9, y + 3, 6, 2, t.dk);
                b.rect(10, y + 3, 4, 1, t.base);
            } else {
                b.rect(9, y, 6, 3, t.dk);
                b.rect(10, y, 4, 2, t.dd);
                b.rect(10, y, 4, 1, t.dk);
            }
            b.rect(8, y + 5, 8, 1, t.dd);
        }
        TopStyle::ShirtTie => {
            if front {
                b.set(9, y, t.hi);
                b.set(10, y, t.hi);
                b.set(13, y, t.hi);
                b.set(14, y, t.hi);
                b.set(11, y, ac.lt);
                b.set(12, y, ac.base);
                for yy in y + 1..=y + 4 {
                    b.set(11, yy, ac.base);
                    b.set(12, yy, ac.dk);
                }
                b.set(11, y + 5, ac.dk);
            } else {
                b.rect(9, y, 6, 1, t.hi);
            }
        }
        TopStyle::Sweater => {
            if front {
                b.rect(10, y, 4, 1, t.dd);
            }
            b.rect(8, y + 2, 8, 1, ac.base);
            b.set(15, y + 2, ac.dk);
            b.rect(8, y + 5, 8, 1, t.dd);
        }
        TopStyle::Jacket => {
            if front {
                b.rect(10, y, 4, 6, ac.base);
                b.set(13, y, ac.dk);
                for yy in y..y + 6 {
                    b.set(13, yy, ac.dk);
                }
                b.set(10, y, t.hi);
                b.set(13, y, t.lt);
                b.set(10, y + 1, t.lt);
                b.set(13, y + 1, t.base);
            } else {
                b.vline(11, y + 1, y + 5, t.dk);
                b.rect(9, y, 6, 1, t.lt);
            }
        }
        TopStyle::Blouse => {
            if front {
                b.rect(9, y, 6, 1, ac.lt);
                b.set(11, y + 1, ac.lt);
                b.set(12, y + 1, ac.base);
                b.set(11, y + 3, ac.dk);
            } else {
                b.rect(9, y, 6, 1, ac.base);
            }
            b.rect(7, y + 5, 10, 1, t.dk);
            b.set(7, y + 5, t.base);
        }
        TopStyle::Polo => {
            if front {
                b.set(9, y, ac.lt);
                b.set(10, y, ac.base);
                b.set(13, y, ac.base);
                b.set(14, y, ac.dk);
                b.set(11, y, t.dk);
                b.set(12, y, t.dk);
                b.set(11, y + 1, t.dk);
                b.set(11, y + 2, ac.lt);
            } else {
                b.rect(9, y, 6, 1, ac.base);
            }
        }
    }
    draw_lanyard(dc);
}

fn draw_lanyard(dc: &mut Dc) {
    let Some(col) = dc.a.lanyard.as_deref() else { return };
    let col = parse_color(col);
    let y = 18 + dc.r.ub;
    let card = hex(0xf6f4ee);
    let lx = dc.r.lean;
    let view = dc.r.view;
    let b = &mut dc.b;
    match view {
        Vista::Down => {
            b.set(10, y, col);
            b.set(13, y, col);
            b.set(10, y + 1, col);
            b.set(13, y + 1, col);
            b.set(11, y + 2, col);
            b.set(12, y + 2, col);
            b.rect(10, y + 3, 4, 3, card);
            b.rect(10, y + 3, 4, 1, shade(col, -0.05));
            b.set(11, y + 4, hex(0x7f93b3));
            b.set(12, y + 4, hex(0xc9d2e0));
            b.set(13, y + 5, hex(0xd6d3cb));
        }
        Vista::Up => {
            b.hline(9, 14, y, col);
            b.set(9, y + 1, shade(col, -0.1));
            b.set(14, y + 1, shade(col, -0.1));
        }
        Vista::Side => {
            b.set(11 + lx, y, col);
            b.set(10 + lx, y + 1, col);
            b.set(9 + lx, y + 2, col);
            b.rect(8 + lx, y + 3, 2, 3, card);
            b.set(8 + lx, y + 3, shade(col, -0.05));
            b.set(9 + lx, y + 3, shade(col, -0.05));
        }
    }
}

// ----- itens segurados

const MUG: [&str; 5] = ["wwwo", "cccw", "rrrh", "wwwh", "www."];
const CUP: [&str; 4] = ["bbb", "www", "www", ".w."];
/// Controle de videogame (7x3).
const CONTROLLER: [&str; 3] = [".hLLLL.", "LdLLrbL", "cc...cc"];
const CONTROLLER_SIDE: [&str; 2] = ["hLL", "cLr"];
/// Celular (3x5) com a tela azul acesa; de perfil (2x4).
const PHONE: [&str; 5] = ["dDd", "dBd", "dbd", "dbd", "ddd"];
const PHONE_SIDE: [&str; 4] = ["dB", "db", "db", "dd"];
/// Balde de pipoca (6x7).
const POPCORN: [&str; 7] = [".pk.p.", "kpypkK", "aAAAAa", "lwrwrW", "lwrwrW", "lwrwrW", ".wrwr."];
const POPCORN_P: Cor = hex(0xfff9e6);
const POPCORN_Y: Cor = hex(0xffd75e);

fn controller_pal() -> Paleta {
    Paleta::new(&[
        ('L', hex(0x4c5263)),
        ('h', hex(0x737b8f)),
        ('d', hex(0x1d2029)),
        ('r', hex(0xe8545a)),
        ('b', hex(0x4f8fe6)),
        ('c', hex(0x363b48)),
    ])
}

fn phone_pal() -> Paleta {
    Paleta::new(&[
        ('d', hex(0x2b2f3a)),
        ('D', hex(0x5a6172)),
        ('b', hex(0x6fbdf0)),
        ('B', hex(0xc8eaff)),
    ])
}

fn popcorn_pal() -> Paleta {
    Paleta::new(&[
        ('p', POPCORN_P),
        ('k', hex(0xf3e3b8)),
        ('K', hex(0xe2cc92)),
        ('y', POPCORN_Y),
        ('a', hex(0xe9e3d6)),
        ('A', hex(0xfbf8f1)),
        ('l', hex(0xef6457)),
        ('r', hex(0xd8413f)),
        ('w', hex(0xf6f1e6)),
        ('W', hex(0xcfc6b6)),
    ])
}

fn draw_item(dc: &mut Dc, x: i32, y: i32) {
    let it = dc.r.held;
    let side = dc.r.view == Vista::Side;
    let view = dc.r.view;
    let two_hands = dc.r.two_hands;
    if gesture(it) {
        draw_gesture(dc, it, x, y);
        return;
    }
    let b = &mut dc.b;
    match it {
        HeldItem::Coffee => {
            let pal = Paleta::new(&[
                ('w', hex(0xf4f2ee)),
                ('c', hex(0x6b4226)),
                ('r', hex(0xe2604f)),
                ('h', hex(0xcfcac0)),
                ('o', hex(0xf4f2ee)),
            ]);
            b.stamp(&MUG, x, y, &pal, side);
        }
        HeldItem::Water => {
            b.stamp(
                &CUP,
                x,
                y,
                &Paleta::new(&[('b', hex(0x9ad4f5)), ('w', hex(0xeef6fb))]),
                false,
            );
        }
        HeldItem::Papers => {
            if side {
                b.rect(x, y, 2, 6, hex(0xf6f4ee));
                b.vline(x + 1, y, y + 5, hex(0xd9d5cb));
            } else {
                b.rect(x + 1, y - 1, 6, 6, hex(0xe7e3d8));
                b.rect(x, y, 6, 6, hex(0xf8f6f0));
                for i in 0..3 {
                    b.hline(x + 1, x + 3 + (i % 2), y + 1 + i * 2, hex(0xa6b0c0));
                }
            }
        }
        HeldItem::Book => {
            if side {
                b.rect(x, y, 2, 6, hex(0x3f63a8));
                b.vline(x + 1, y + 1, y + 4, hex(0xf2efe6));
            } else if view == Vista::Down && two_hands {
                // Livro aberto diante do peito.
                b.rect(x, y, 8, 5, hex(0xf6f3ea));
                b.vline(x + 3, y, y + 4, hex(0xcfc8b8));
                b.vline(x + 4, y, y + 4, hex(0xe2dccd));
                for i in 0..2 {
                    b.hline(x + 1, x + 2, y + 1 + i * 2, hex(0xa8b0bf));
                    b.hline(x + 5, x + 6, y + 1 + i * 2, hex(0xa8b0bf));
                }
                b.hline(x, x + 7, y + 5, hex(0x3f63a8));
            } else {
                b.rect(x, y, 5, 6, hex(0x3f63a8));
                b.rect(x + 1, y + 1, 3, 1, hex(0xf2c14e));
                b.vline(x + 4, y, y + 5, hex(0x2d4a85));
            }
        }
        HeldItem::Laptop => {
            if side {
                b.rect(x, y, 2, 7, hex(0xaeb6c2));
                b.vline(x, y, y + 6, hex(0xd3d8df));
            } else {
                b.rect(x, y, 8, 5, hex(0xb9c0cb));
                b.hline(x, x + 7, y, hex(0xd9dee5));
                b.rect(x + 3, y + 2, 2, 1, hex(0xeef1f5));
                b.hline(x, x + 7, y + 4, hex(0x8d96a5));
            }
        }
        HeldItem::Box => {
            let w = if side { 6 } else { 10 };
            b.rect(x, y, w, 7, hex(0xc99a5e));
            b.hline(x, x + w - 1, y, hex(0xdcb27a));
            b.hline(x, x + w - 1, y + 6, hex(0xa87b45));
            b.rect(x + w / 2 - 1, y, 2, 7, hex(0xe8d3a8));
            b.vline(x + w - 1, y + 1, y + 5, hex(0xb3854d));
        }
        HeldItem::Paddle => {
            let pal = Paleta::new(&[
                ('r', hex(0xd64545)),
                ('R', hex(0xef7a6a)),
                ('d', hex(0xa83232)),
                ('h', hex(0x6b4a32)),
            ]);
            b.stamp(&[".rr.", "rRrr", "rrrd", ".rd.", ".h..", ".h.."], x, y, &pal, side);
        }
        HeldItem::Popcorn => b.stamp(&POPCORN, x, y, &popcorn_pal(), false),
        HeldItem::Controller => {
            if side {
                b.stamp(&CONTROLLER_SIDE, x, y, &controller_pal(), false);
            } else {
                b.stamp(&CONTROLLER, x, y, &controller_pal(), false);
            }
        }
        HeldItem::Phone => {
            if side {
                b.stamp(&PHONE_SIDE, x, y, &phone_pal(), false);
            } else {
                b.stamp(&PHONE, x, y, &phone_pal(), false);
            }
        }
        HeldItem::Lipstick => {
            // Batom deitado, ponta vermelha para o lado da boca (de costas não aparece).
            if view != Vista::Up {
                let pal = Paleta::new(&[('r', hex(0xd8365a)), ('g', hex(0xf0c75a)), ('G', hex(0xb38a2e))]);
                b.stamp(&["rgG"], x, y, &pal, false);
            }
        }
        HeldItem::Comb => b.stamp(&["cccc", "c.c."], x, y, &Paleta::new(&[('c', hex(0x3d4252))]), false),
        HeldItem::Rock | HeldItem::Paper | HeldItem::Scissors | HeldItem::None => {}
    }
}

/// Gestos do jokenpô em pele (L = luz, s = base, S = sombra), relativos à mão (canto do pincel 2x2).
struct GestureTpl {
    rows: &'static [&'static str],
    dx: i32,
    dy: i32,
}

fn gesture_side(kind: HeldItem) -> GestureTpl {
    match kind {
        HeldItem::Rock => GestureTpl {
            rows: &[".LLs", "LsLs", "sssS", ".SS."],
            dx: -2,
            dy: -1,
        },
        HeldItem::Paper => GestureTpl {
            rows: &["..L.L.", "L.L.Ls", ".LsLss", "LsssSS", ".SSSS."],
            dx: -4,
            dy: -3,
        },
        _ => GestureTpl {
            rows: &["L....", ".L...", "..Lss", ".SsSS", "S...."],
            dx: -3,
            dy: -2,
        },
    }
}

fn gesture_front(kind: HeldItem) -> GestureTpl {
    match kind {
        HeldItem::Rock => GestureTpl {
            rows: &[".LL.", "LsLs", "sSsS", ".SS."],
            dx: -1,
            dy: -1,
        },
        HeldItem::Paper => GestureTpl {
            rows: &["L.L.L", "L.L.s", "sLsLs", "sssss", "SsssS", ".SSS."],
            dx: -2,
            dy: -4,
        },
        _ => GestureTpl {
            rows: &["L...s", "L...s", ".L.s.", ".LsS.", ".sSS.", "..S.."],
            dx: -2,
            dy: -4,
        },
    }
}

fn draw_gesture(dc: &mut Dc, kind: HeldItem, hx: i32, mut hy: i32) {
    let skin = dc.p.skin;
    let pal = Paleta::new(&[('L', skin.lt), ('s', skin.base), ('S', skin.dk)]);
    let mut flip = false;
    let (rows, x0) = if dc.r.view == Vista::Down {
        let g = gesture_front(kind);
        hy += g.dy;
        (g.rows, hx + g.dx)
    } else {
        let g = gesture_side(kind);
        flip = dc.r.view == Vista::Up;
        // Espelhado em torno do centro da mão (o pincel ocupa hx..hx+1).
        let x0 = if flip {
            hx - g.dx - g.rows[0].len() as i32 + 2
        } else {
            hx + g.dx
        };
        hy += g.dy;
        (g.rows, x0)
    };
    let b = &mut dc.b;
    b.stamp(rows, x0, hy, &pal, flip);
    // Contorno próprio onde o gesto passa por cima da roupa (o contorno geral só pega o lado de fora).
    let ink = mix(skin.dd, hex(0x1d2433), 0.45);
    let w = rows[0].len() as i32;
    let h = rows.len() as i32;
    let on = |cx: i32, cy: i32| -> bool {
        if cy < 0 || cy >= h || cx < 0 || cx >= w {
            return false;
        }
        let row = rows[cy as usize].as_bytes();
        let i = (if flip { w - 1 - cx } else { cx }) as usize;
        // Fora da linha o TS lê `undefined`, que conta como desenhado.
        match row.get(i) {
            Some(&ch) => ch != b'.' && ch != b' ',
            None => true,
        }
    };
    // `hexKey` das cores de pele: só cores opacas viram chave (como um `#rrggbb`).
    let key = |c: Cor| -> i64 {
        if c[3] == 255 {
            ((c[0] as i64) << 16) | ((c[1] as i64) << 8) | c[2] as i64
        } else {
            -1
        }
    };
    let skins = [key(skin.lt), key(skin.base), key(skin.dk), key(skin.hi)];
    for cy in -1..=h {
        for cx in -1..=w {
            if on(cx, cy) {
                continue;
            }
            if !(on(cx - 1, cy) || on(cx + 1, cy) || on(cx, cy - 1) || on(cx, cy + 1)) {
                continue;
            }
            let xx = x0 + cx;
            let yy = hy + cy;
            if b.alpha(xx, yy) < 160 || skins.contains(&b.rgb_key(xx, yy)) {
                continue;
            }
            b.set(xx, yy, ink);
        }
    }
}

/// Posição do item em relação à mão (mão = último ponto do braço B, em coordenadas desenhadas).
fn item_pos(r: &Rig) -> Option<Pt> {
    let it = r.held;
    if it == HeldItem::None {
        return None;
    }
    if let Some((x, y)) = r.item_at {
        return Some((x + r.lean, y + r.ub));
    }
    let hand = r.arm_b.pts[r.arm_b.pts.len() - 1];
    let hx = hand.0 + r.lean;
    let hy = hand.1 + r.ub;
    if gesture(it) {
        return Some((hx, hy));
    }
    let side = r.view == Vista::Side;
    if r.two_hands {
        if side {
            return Some((hx - 2, hy - 3));
        }
        let y = 18 + r.ub + 1;
        return Some(match it {
            HeldItem::Phone => (10, y),
            HeldItem::Box => (7, y),
            HeldItem::Laptop => (8, y + 1),
            HeldItem::Book if r.view == Vista::Down => (8, y + 1),
            _ => (9, y),
        });
    }
    Some(match it {
        HeldItem::Coffee => {
            if side {
                (hx - 3, hy - 3)
            } else {
                (hx, hy - 3)
            }
        }
        HeldItem::Water => {
            if side {
                (hx - 2, hy - 3)
            } else {
                (hx, hy - 3)
            }
        }
        HeldItem::Paddle => {
            if side {
                (hx - 2, hy - 5)
            } else {
                (hx + 1, hy - 4)
            }
        }
        HeldItem::Popcorn => {
            if side {
                (hx - 5, hy - 4)
            } else {
                (hx + 1, hy - 4)
            }
        }
        HeldItem::Controller => (hx - 2, hy),
        HeldItem::Phone => {
            if side {
                (hx - 2, hy - 3)
            } else {
                (hx, hy - 4)
            }
        }
        HeldItem::Lipstick => (hx - 2, hy + 1),
        HeldItem::Comb => (hx - 1, hy - 2),
        _ => (hx, hy - 2),
    })
}

// ---------------------------------------------------------------- composição

/// Fantasia sazonal: usa o mesmo rig da cabeça para acompanhar quique, cochilo e poses sentadas.
fn draw_costume(dc: &mut Dc, costume: Option<Costume>) {
    let Some(costume) = costume else { return };
    let x = HX + dc.r.lean;
    let y = HY + dc.r.ub + dc.r.hd;
    let b = &mut dc.b;
    match costume {
        Costume::Santa => {
            b.rect(x + 2, y, 9, 4, hex(0xc93945));
            b.rect(x + 4, y - 2, 5, 2, hex(0xe95452));
            b.rect(x + 9, y - 1, 3, 3, hex(0xa82436));
            b.rect(x + 11, y + 1, 3, 3, hex(0xfff3d9));
            b.rect(x + 1, y + 4, 11, 2, hex(0xfff3d9));
            b.hline(x + 2, x + 10, y + 5, hex(0xddd9cb));
        }
        Costume::Witch => {
            b.rect(x + 6, y - 2, 2, 2, hex(0x50336f));
            b.rect(x + 5, y, 4, 2, hex(0x69428e));
            b.rect(x + 3, y + 2, 7, 3, hex(0x50336f));
            b.hline(x + 3, x + 9, y + 4, hex(0xe9a548));
            b.rect(x - 1, y + 5, 15, 2, hex(0x372641));
            b.set(x + 7, y + 4, hex(0xffe0a3));
        }
        Costume::Pumpkin => {
            b.rect(x + 6, y - 2, 2, 3, hex(0x47754b));
            b.rect(x + 2, y + 1, 10, 4, hex(0xed963c));
            b.rect(x + 1, y + 2, 12, 3, hex(0xdc792e));
            b.vline(x + 4, y + 1, y + 4, hex(0xf9ae48));
            b.vline(x + 8, y + 1, y + 4, hex(0xf9ae48));
            b.hline(x + 2, x + 11, y + 5, hex(0x8d4930));
        }
        Costume::Vampire => {
            // Gola da capa: rosto e crachá continuam visíveis.
            b.rect(x, y + 12, 2, 5, hex(0x702743));
            b.rect(x + 12, y + 12, 2, 5, hex(0x702743));
        }
    }
}

/// Uma parte da cabeça para quem desenha só ela (o jogador, `jogador.rs`), na ordem em que vão no sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParteCabeca {
    /// O cabelo comprido que cai atrás do corpo.
    CabeloAtras,
    /// O rosto (pele, olhos, boca) e a barba.
    Rosto,
    /// O cabelo por cima da cabeça.
    CabeloFrente,
    /// Os acessórios que ficam com o boné do jogador: óculos, óculos escuros e brincos.
    Oculos,
}

/// Desenha uma parte da cabeça de `a` em `b` (24x34) olhando para `dir` (`Left` = perfil), com o corpo `dy` px abaixo
/// do em pé e inclinado `lean` px. `olhos_fechados`/`boca_aberta`: a expressão.
#[allow(clippy::too_many_arguments)]
pub(crate) fn desenhar_parte_cabeca(
    b: &mut PixelBuf,
    a: &Aparencia,
    dir: Dir,
    dy: i32,
    lean: i32,
    olhos_fechados: bool,
    boca_aberta: bool,
    parte: ParteCabeca,
) {
    let view = match dir {
        Dir::Up => Vista::Up,
        Dir::Down => Vista::Down,
        _ => Vista::Side,
    };
    let req = PedidoQuadro { dir, ..PedidoQuadro::parado(a) };
    let mut r = make_rig(&req, view);
    r.ub = dy;
    r.hd = 0;
    r.lean = lean;
    r.eyes = if olhos_fechados { Olhos::Closed } else { Olhos::Open };
    r.mouth = if boca_aberta { Boca::Open } else { Boca::None };
    let mut dc = Dc {
        b: std::mem::replace(b, PixelBuf::new(0, 0)),
        a,
        p: palette_of(a),
        r,
    };
    match parte {
        ParteCabeca::CabeloAtras => draw_hair(&mut dc, Camada::Back),
        ParteCabeca::Rosto => {
            draw_head(&mut dc);
            draw_facial_hair(&mut dc);
        }
        ParteCabeca::CabeloFrente => draw_hair(&mut dc, Camada::Front),
        ParteCabeca::Oculos => {
            if matches!(a.accessory, Accessory::Glasses | Accessory::Sunglasses | Accessory::Earrings) {
                draw_accessory(&mut dc);
            }
        }
    }
    *b = dc.b;
}

fn head_stack(dc: &mut Dc, costume: Option<Costume>) {
    draw_head(dc);
    draw_facial_hair(dc);
    draw_hair(dc, Camada::Front);
    draw_accessory(dc);
    draw_costume(dc, costume);
}

/// Desenha um quadro do personagem (`renderCharacter`): buffer de 24x34 com âncora no centro dos pés.
pub fn desenhar_personagem(req: &PedidoQuadro) -> Sprite {
    if req.dir == Dir::Right {
        let left = desenhar_personagem(&PedidoQuadro {
            dir: Dir::Left,
            ..req.clone()
        });
        return Sprite {
            buf: left.buf.flipped(),
            ax: CHAR_W - left.ax,
            ay: left.ay,
        };
    }
    let view = match req.dir {
        Dir::Up => Vista::Up,
        Dir::Down => Vista::Down,
        _ => Vista::Side,
    };
    let a = req.aparencia;
    let mut dc = Dc {
        b: PixelBuf::new(CHAR_W, CHAR_H),
        a,
        p: palette_of(a),
        r: make_rig(req, view),
    };
    let sleeve = sleeve_length(a);
    let sr = dc.p.top;
    let ip = item_pos(&dc.r);
    let arm_a = dc.r.arm_a.clone();
    let arm_b = dc.r.arm_b.clone();

    // 1) Atrás de tudo: cabelo longo (frente), item nas costas.
    if req.costume == Some(Costume::Vampire) {
        let (lean, ub) = (dc.r.lean, dc.r.ub);
        dc.b.rect(5 + lean, 18 + ub, 14, 8, hex(0x35283e));
        dc.b.rect(6 + lean, 19 + ub, 12, 6, hex(0x702743));
    }
    draw_hair(&mut dc, Camada::Back);
    if let Some((ix, iy)) = ip
        && dc.r.item_behind
    {
        draw_item(&mut dc, ix, iy);
    }

    if view != Vista::Side && dc.r.item_at.is_some() {
        // Item em posição fixa (pipoca na pose 'wait').
        draw_legs(&mut dc);
        draw_torso(&mut dc);
        if view == Vista::Up {
            if let Some((ix, iy)) = ip {
                draw_item(&mut dc, ix, iy);
            }
            draw_arm(&mut dc, &arm_a, sr, sleeve, 0.0, false);
            draw_arm(&mut dc, &arm_b, sr, sleeve, 0.0, false);
            head_stack(&mut dc, req.costume);
        } else {
            head_stack(&mut dc, req.costume);
            if let Some((ix, iy)) = ip {
                draw_item(&mut dc, ix, iy);
            }
            draw_arm(&mut dc, &arm_a, sr, sleeve, 0.0, false);
            draw_arm(&mut dc, &arm_b, sr, sleeve, 0.0, false);
        }
    } else if view == Vista::Side {
        draw_arm(&mut dc, &arm_a, sr, sleeve, 0.08, false);
        draw_legs(&mut dc);
        draw_torso(&mut dc);
        head_stack(&mut dc, req.costume);
        if let Some((ix, iy)) = ip
            && !dc.r.item_behind
        {
            draw_item(&mut dc, ix, iy);
        }
        draw_arm(&mut dc, &arm_b, sr, sleeve, 0.0, true);
    } else {
        draw_legs(&mut dc);
        let arms_behind_head = view == Vista::Up && matches!(req.pose, Pose::Type | Pose::Use | Pose::Drink);
        draw_torso(&mut dc);
        if arms_behind_head {
            draw_arm(&mut dc, &arm_a, sr, sleeve, 0.0, false);
            draw_arm(&mut dc, &arm_b, sr, sleeve, 0.0, false);
        }
        let raised_high = |a: &Arm| a.pts[a.pts.len() - 1].1 < 16;
        let cross = dc.r.cross_front;
        let item_frente = ip.is_some() && !dc.r.item_behind;
        if cross.is_none() && !arms_behind_head {
            if !raised_high(&arm_a) {
                draw_arm(&mut dc, &arm_a, sr, sleeve, 0.0, false);
            }
            if !raised_high(&arm_b) && !(item_frente && dc.r.two_hands) {
                draw_arm(&mut dc, &arm_b, sr, sleeve, 0.0, false);
            }
        }
        head_stack(&mut dc, req.costume);
        // Braços cruzados por cima do cabelo comprido que cai no peito.
        if let Some(c) = cross {
            draw_crossed_arms(&mut dc, sr, sleeve, c == 1);
        }
        if let Some((ix, iy)) = ip
            && item_frente
        {
            draw_item(&mut dc, ix, iy);
            if dc.r.two_hands {
                // Mãos por cima das bordas do item.
                draw_arm(&mut dc, &arm_a, sr, sleeve, 0.0, false);
                draw_arm(&mut dc, &arm_b, sr, sleeve, 0.0, false);
            }
        }
        if !arms_behind_head && cross.is_none() {
            if raised_high(&arm_a) {
                draw_arm(&mut dc, &arm_a, sr, sleeve, 0.0, false);
            }
            if raised_high(&arm_b) {
                draw_arm(&mut dc, &arm_b, sr, sleeve, 0.0, false);
            }
        }
    }
    let (lean, ub) = (dc.r.lean, dc.r.ub);
    if let Some((tx, ty)) = dc.r.tap_at {
        let skin = dc.p.skin;
        dc.b.set(tx + lean, ty + ub, skin.base);
        dc.b.set(tx + lean, ty + 1 + ub, skin.dk);
    }
    if let Some((kx, ky)) = dc.r.kernel_at {
        dc.b.set(kx + lean, ky + ub, POPCORN_P);
        dc.b.set(kx + 1 + lean, ky + ub, POPCORN_Y);
    }

    dc.b.outline();
    if !dc.r.seated {
        dc.b.shadow(CHAR_AX as f64, CHAR_AY as f64 - 0.5, 6.0, 2.0, hex(0x1c2034), 0.2);
    }
    Sprite {
        buf: dc.b,
        ax: CHAR_AX,
        ay: CHAR_AY,
    }
}
