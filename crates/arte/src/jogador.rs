//! Os agentes como jogadores de beisebol: o mesmo sprite de 24x34 (âncora no centro dos pés, (12, 31)) e a mesma
//! cabeça dos personagens (pele, olhos, cabelo saindo por baixo do boné, barba, óculos), com o uniforme do time na
//! cor da "parte de cima", um número na camisa sorteado pela semente e o boné na cor do estado do agente. Cada
//! estado é uma jogada:
//!
//! | Estado            | Jogada              | Boné      |
//! |-------------------|---------------------|-----------|
//! | Trabalhando       | Rebatendo (o taco)  | `#7BD88F` |
//! | Esperando o shell | Correndo para a base| `#F2B544` |
//! | Precisa de você   | Pedindo tempo       | `#F08A64` |
//! | Parado            | No banco            | `#9A9EA6` |
//!
//! Sem estado (o editor do personagem), o jogador fica em pé com o boné na cor do time.

use crate::aparencia::{Aparencia, Mulberry32};
use crate::cor::{Cor, Ramp, hex, luminance, mix, parse_color, ramp, shade};
use crate::personagem::{CHAR_AX, CHAR_AY, CHAR_H, CHAR_W, Dir, ParteCabeca, Sprite, desenhar_parte_cabeca};
use crate::pixbuf::{Paleta, PixelBuf};

/// A jogada (o estado do agente), que dá a pose do corpo e a cor do boné.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Jogada {
    /// Trabalhando: com o taco, preparando e rebatendo.
    Rebatendo,
    /// Esperando o shell (um comando rodando): correndo para a base.
    Correndo,
    /// Precisa de você (permissão ou pergunta): braço levantado, pedindo tempo.
    PedindoTempo,
    /// Parado: sentado no banco.
    NoBanco,
}

impl Jogada {
    pub const TODAS: [Jogada; 4] = [Jogada::Rebatendo, Jogada::Correndo, Jogada::PedindoTempo, Jogada::NoBanco];

    /// A cor do boné nesta jogada.
    pub fn cor_bone(self) -> Cor {
        match self {
            Jogada::Rebatendo => hex(0x7bd88f),
            Jogada::Correndo => hex(0xf2b544),
            Jogada::PedindoTempo => hex(0xf08a64),
            Jogada::NoBanco => hex(0x9a9ea6),
        }
    }

    /// Quantos quadros a animação tem.
    pub fn quadros(self) -> i32 {
        match self {
            Jogada::Rebatendo | Jogada::Correndo => 4,
            Jogada::PedindoTempo | Jogada::NoBanco => 2,
        }
    }

    /// Quanto tempo cada quadro fica na tela (ms).
    pub fn duracao_ms(self) -> u32 {
        match self {
            Jogada::Rebatendo => 230,
            Jogada::Correndo => 130,
            Jogada::PedindoTempo => 420,
            Jogada::NoBanco => 900,
        }
    }

    /// O quadro a mostrar em `ms` (um relógio qualquer em milissegundos): todas as vistas andam juntas.
    pub fn quadro_em(self, ms: u64) -> i32 {
        ((ms / self.duracao_ms() as u64) % self.quadros() as u64) as i32
    }
}

/// O número da camisa (1 a 99), sorteado pela semente do agente.
pub fn numero_da_semente(seed: u32) -> u8 {
    let mut r = Mulberry32::new(seed ^ 0x5bd1_e995);
    1 + (r.next_f64() * 99.0).floor() as u8
}

/// Pose do corpo: a da jogada ou em pé (sem estado, e o busto do avatar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pose {
    EmPe,
    Jogada(Jogada),
}

/// Pedido de um quadro do jogador.
#[derive(Clone, Debug)]
pub struct PedidoJogador<'a> {
    pub aparencia: &'a Aparencia,
    /// O número da camisa (0 = sem número).
    pub numero: u8,
    /// A jogada (pose e cor do boné); `None` = em pé, com o boné do time.
    pub jogada: Option<Jogada>,
    /// O corpo fica em pé (o busto do avatar) mesmo com uma jogada: só o boné muda.
    pub em_pe: bool,
    pub quadro: i32,
}

// ---------------------------------------------------------------- cores

/// A cor do texto (número, logo) que aparece em cima de `fundo`: `preferida` se contrastar, senão claro ou escuro.
fn contraste(fundo: Cor, preferida: Cor) -> Cor {
    if (luminance(preferida) - luminance(fundo)).abs() >= 0.32 {
        return preferida;
    }
    if luminance(fundo) < 0.55 { hex(0xf4f2ee) } else { hex(0x23273a) }
}

struct Pal {
    pele: Ramp,
    camisa: Ramp,
    /// Número e acabamento da camisa (a cor de detalhe, se contrastar).
    letra: Cor,
    calca: Ramp,
    cinto: Cor,
    meia: Ramp,
    chuteira: Ramp,
    bone: Ramp,
    logo: Cor,
    taco: Ramp,
    banco: Ramp,
    cracha: Option<Cor>,
}

fn paleta(a: &Aparencia, jogada: Option<Jogada>) -> Pal {
    let camisa = parse_color(&a.top);
    let detalhe = parse_color(&a.top_accent);
    let bone = match jogada {
        Some(j) => j.cor_bone(),
        // sem estado: o boné do time, um tom abaixo da camisa
        None => shade(camisa, -0.08),
    };
    let meia = if luminance(camisa) > 0.8 { shade(detalhe, -0.05) } else { camisa };
    Pal {
        pele: ramp(parse_color(&a.skin), 0.07),
        camisa: ramp(camisa, 0.08),
        letra: contraste(camisa, detalhe),
        calca: ramp(hex(0xdcdde2), 0.07),
        cinto: hex(0x2b2d36),
        meia: ramp(meia, 0.08),
        chuteira: ramp(parse_color(&a.shoes), 0.08),
        bone: ramp(bone, 0.09),
        logo: if luminance(bone) < 0.8 { hex(0xf4f2ee) } else { shade(bone, -0.4) },
        taco: ramp(hex(0xc08a4e), 0.09),
        banco: ramp(hex(0x8a5a3b), 0.07),
        cracha: a.lanyard.as_deref().map(parse_color),
    }
}

// ---------------------------------------------------------------- primitivas

type Pt = (i32, i32);

/// Os pontos de um caminho (segmentos retos entre os pontos dados, sem repetir as juntas).
fn caminho(pts: &[Pt]) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::new();
    if pts.len() == 1 {
        out.push(pts[0]);
    }
    for i in 0..pts.len().saturating_sub(1) {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[i + 1];
        let passos = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for s in (if i == 0 { 0 } else { 1 })..=passos {
            let x = x0 as f64 + (x1 - x0) as f64 * s as f64 / passos as f64;
            let y = y0 as f64 + (y1 - y0) as f64 * s as f64 / passos as f64;
            out.push((x.round() as i32, y.round() as i32));
        }
    }
    out
}

/// Braço com o pincel 2x2 do personagem: manga nos `manga` primeiros pontos, pele depois e a mão no fim.
/// `escuro`: o braço de trás no perfil.
fn braco(b: &mut PixelBuf, p: &Pal, pts: &[Pt], manga: usize, escuro: bool) {
    let pts = caminho(pts);
    let (pele, camisa) = if escuro {
        (ramp(shade(p.pele.base, -0.1), 0.07), ramp(shade(p.camisa.base, -0.1), 0.08))
    } else {
        (p.pele, p.camisa)
    };
    let n = pts.len();
    for (i, &(x, y)) in pts.iter().enumerate() {
        let ultimo = i == n - 1;
        let c = if i < manga && !ultimo { camisa } else { pele };
        b.set(x, y, c.base);
        b.set(x + 1, y, c.dk);
        b.set(x, y + 1, if i + 1 == manga { c.dk } else { c.base });
        b.set(x + 1, y + 1, c.dk);
    }
    let (hx, hy) = pts[n - 1];
    b.set(hx, hy, pele.lt);
    b.set(hx + 1, hy, pele.base);
    b.set(hx, hy + 1, pele.base);
    b.set(hx + 1, hy + 1, pele.dk);
}

/// O taco do cabo (`cabo`, o pomo) à ponta: cabo fino e o barril com 2 px, claro de um lado e escuro do outro.
fn taco(b: &mut PixelBuf, p: &Pal, cabo: Pt, ponta: Pt) {
    let pts = caminho(&[cabo, ponta]);
    let n = pts.len();
    let vertical = (ponta.1 - cabo.1).abs() >= (ponta.0 - cabo.0).abs();
    for (i, &(x, y)) in pts.iter().enumerate() {
        let barril = i * 5 >= n * 2;
        if i == 0 {
            b.set(x, y, p.taco.dd);
            continue;
        }
        b.set(x, y, if barril { p.taco.lt } else { p.taco.base });
        if barril && i + 1 < n {
            if vertical {
                b.set(x + 1, y, p.taco.dk);
            } else {
                b.set(x, y + 1, p.taco.dk);
            }
        }
    }
}

/// Algarismos 3x5 do número da camisa.
const DIGITOS: [[&str; 5]; 10] = [
    ["###", "#.#", "#.#", "#.#", "###"],
    [".#.", "##.", ".#.", ".#.", "###"],
    ["###", "..#", "###", "#..", "###"],
    ["###", "..#", ".##", "..#", "###"],
    ["#.#", "#.#", "###", "..#", "..#"],
    ["###", "#..", "###", "..#", "###"],
    ["###", "#..", "###", "#.#", "###"],
    ["###", "..#", "..#", ".#.", ".#."],
    ["###", "#.#", "###", "#.#", "###"],
    ["###", "#.#", "###", "..#", "###"],
];

fn digito(b: &mut PixelBuf, d: u8, x: i32, y: i32, c: Cor) {
    let pal = Paleta::new(&[('#', c)]);
    b.stamp(&DIGITOS[(d % 10) as usize], x, y, &pal, false);
}

// ---------------------------------------------------------------- corpo de frente

/// O tronco de frente (x 8..15, a partir de `y`): camisa com gola em V, acabamento, número ou crachá do subagente.
fn tronco_frente(b: &mut PixelBuf, p: &Pal, y: i32, numero: u8) {
    let t = p.camisa;
    b.rect(8, y, 8, 6, t.base);
    for yy in y..y + 6 {
        b.set(8, yy, t.lt);
        b.set(15, yy, t.dk);
    }
    // gola em V com o acabamento
    b.set(10, y, p.letra);
    b.set(13, y, p.letra);
    b.set(11, y, p.pele.dk);
    b.set(12, y, p.pele.dk);
    b.set(11, y + 1, p.letra);
    b.set(12, y + 1, p.letra);
    if let Some(c) = p.cracha {
        // subagente: o cordão e o crachá no peito, no lugar do número
        b.set(10, y + 1, c);
        b.set(13, y + 1, c);
        b.rect(10, y + 2, 4, 3, hex(0xf6f4ee));
        b.rect(10, y + 2, 4, 1, shade(c, -0.05));
        b.set(11, y + 3, hex(0x7f93b3));
        b.set(12, y + 3, hex(0xc9d2e0));
        b.set(13, y + 4, hex(0xd6d3cb));
    } else if numero >= 10 {
        digito(b, numero / 10, 8, y + 2, p.letra);
        digito(b, numero % 10, 12, y + 2, p.letra);
    } else if numero > 0 {
        digito(b, numero, 10, y + 2, p.letra);
    }
}

/// Cinto e quadril de frente (a partir de `y`, a linha do cinto).
fn quadril_frente(b: &mut PixelBuf, p: &Pal, y: i32) {
    b.rect(8, y, 8, 1, p.cinto);
    b.set(11, y, hex(0x9aa0ad));
    b.set(12, y, hex(0x9aa0ad));
    b.rect(8, y + 1, 8, 1, p.calca.base);
    b.set(8, y + 1, p.calca.lt);
    b.set(15, y + 1, p.calca.dk);
}

/// Uma perna de frente de 3 px a partir de `x`, do quadril (`topo`) até o pé em `pe` (a linha da sola): calça, meia
/// na cor do time e a chuteira.
fn perna_frente(b: &mut PixelBuf, p: &Pal, x: i32, topo: i32, pe: i32) {
    for y in topo..=pe - 3 {
        b.set(x, y, p.calca.base);
        b.set(x + 1, y, p.calca.base);
        b.set(x + 2, y, p.calca.dk);
    }
    b.set(x, pe - 2, p.meia.base);
    b.set(x + 1, pe - 2, p.meia.base);
    b.set(x + 2, pe - 2, p.meia.dk);
    b.rect(x, pe - 1, 3, 1, p.chuteira.base);
    b.set(x, pe - 1, p.chuteira.lt);
    b.rect(x, pe, 3, 1, p.chuteira.dd);
}

// ---------------------------------------------------------------- cabeça e boné

/// A cabeça com o boné, de frente (`Dir::Down`) ou de perfil (`Dir::Left`), `dy` px abaixo do em pé.
fn cabeca(b: &mut PixelBuf, a: &Aparencia, p: &Pal, dir: Dir, dy: i32, lean: i32, boca_aberta: bool) {
    desenhar_parte_cabeca(b, a, dir, dy, lean, false, boca_aberta, ParteCabeca::Rosto);
    // o cabelo da frente, só o que sai por baixo da aba (o boné cobre o resto)
    let mut cabelo = PixelBuf::new(CHAR_W, CHAR_H);
    desenhar_parte_cabeca(&mut cabelo, a, dir, dy, lean, false, boca_aberta, ParteCabeca::CabeloFrente);
    let corte = 10 + dy;
    for y in 0..corte.clamp(0, CHAR_H) {
        for x in 0..CHAR_W {
            let i = ((y * CHAR_W + x) * 4) as usize;
            cabelo.data[i..i + 4].fill(0);
        }
    }
    b.draw(&cabelo, 0, 0, false);
    desenhar_parte_cabeca(b, a, dir, dy, lean, false, boca_aberta, ParteCabeca::Oculos);
    bone(b, p, dir, dy, lean);
}

/// O boné de beisebol: copa com o gomo de cima, logo do time na frente e a aba.
fn bone(b: &mut PixelBuf, p: &Pal, dir: Dir, dy: i32, lean: i32) {
    let c = p.bone;
    let pal = Paleta::new(&[
        ('o', c.base),
        ('h', c.lt),
        ('H', c.hi),
        ('d', c.dk),
        ('D', c.dd),
        ('w', p.logo),
        ('k', c.dd),
    ]);
    let ox = 5 + lean;
    let oy = 3 + dy;
    if dir == Dir::Down {
        let rows = [
            "......kk......",
            "....oohhoo....",
            "..oohhHhhood..",
            ".ohhHhwwoooodd",
            ".ohhhhwwoooodd",
            "oohhhhoooooodd",
            "hHHHHHHHHHHHhd",
            "..dddddddddd..",
        ];
        b.stamp(&rows, ox, oy, &pal, false);
    } else {
        // de perfil, virado à esquerda: a aba sai para a frente
        let rows = [
            "..........kk.....",
            "........oohhoo...",
            "......oohhHhhood.",
            ".....ohhHhhhooood",
            ".....ohhhhhoooodd",
            "....oooooooooooddd",
            "hHHHHHdoooooooddd",
            ".dddd............",
        ];
        b.stamp(&rows, ox - 3, oy, &pal, false);
    }
}

// ---------------------------------------------------------------- poses

/// Em pé, de frente, braços ao lado do corpo (o busto do avatar e o jogador sem estado). `f` 1: respira.
fn em_pe(b: &mut PixelBuf, a: &Aparencia, p: &Pal, numero: u8, f: i32) {
    desenhar_parte_cabeca(b, a, Dir::Down, 0, 0, false, false, ParteCabeca::CabeloAtras);
    quadril_frente(b, p, 24);
    perna_frente(b, p, 8, 26, 30);
    perna_frente(b, p, 13, 26, 30);
    tronco_frente(b, p, 18, numero);
    braco(b, p, &[(6, 18), (6, 22)], 2, false);
    braco(b, p, &[(16, 18), (16, 22)], 2, false);
    cabeca(b, a, p, Dir::Down, f.clamp(0, 1), 0, false);
}

/// Rebatendo: 0 e 1 preparando (o taco balança atrás do ombro), 2 o balanço e 3 a terminação.
fn rebatendo(b: &mut PixelBuf, a: &Aparencia, p: &Pal, numero: u8, f: i32) {
    let dy = if f == 2 { 0 } else { 1 };
    desenhar_parte_cabeca(b, a, Dir::Down, dy, 0, false, false, ParteCabeca::CabeloAtras);
    // base aberta, joelhos dobrados
    quadril_frente(b, p, 24 + dy);
    perna_frente(b, p, 7, 26 + dy, 30);
    perna_frente(b, p, 14, 26 + dy, 30);
    tronco_frente(b, p, 18 + dy, numero);
    match f {
        0 | 1 => {
            // o taco atrás da cabeça, apontando para cima; no quadro 1 a ponta balança
            let ponta = if f == 0 { (22, 3 + dy) } else { (23, 6 + dy) };
            taco(b, p, (17, 14 + dy), ponta);
            braco(b, p, &[(6, 18 + dy), (9, 20 + dy), (15, 15 + dy)], 3, false);
            braco(b, p, &[(16, 18 + dy), (18, 17 + dy), (17, 14 + dy)], 2, false);
            cabeca(b, a, p, Dir::Down, dy, 0, false);
        }
        2 => {
            // o balanço: o taco atravessa na frente do corpo
            cabeca(b, a, p, Dir::Down, dy, 0, true);
            braco(b, p, &[(16, 18), (14, 21), (10, 22)], 2, false);
            taco(b, p, (9, 22), (0, 20));
            braco(b, p, &[(6, 18), (7, 21), (9, 22)], 2, false);
        }
        _ => {
            // a terminação: o taco passa por cima do ombro esquerdo
            taco(b, p, (6, 15 + dy), (1, 7 + dy));
            braco(b, p, &[(16, 18 + dy), (12, 20 + dy), (7, 16 + dy)], 2, false);
            braco(b, p, &[(6, 18 + dy), (5, 16 + dy)], 2, false);
            cabeca(b, a, p, Dir::Down, dy, 0, false);
        }
    }
}

/// Pedindo tempo: o braço direito levantado acenando, o taco apoiado no chão pela outra mão.
fn pedindo_tempo(b: &mut PixelBuf, a: &Aparencia, p: &Pal, numero: u8, f: i32) {
    desenhar_parte_cabeca(b, a, Dir::Down, 0, 0, false, false, ParteCabeca::CabeloAtras);
    quadril_frente(b, p, 24);
    perna_frente(b, p, 8, 26, 30);
    perna_frente(b, p, 13, 26, 30);
    tronco_frente(b, p, 18, numero);
    taco(b, p, (5, 22), (3, 30));
    braco(b, p, &[(6, 18), (5, 21), (5, 22)], 2, false);
    cabeca(b, a, p, Dir::Down, 0, 0, f == 0);
    let aceno = if f == 1 { 1 } else { 0 };
    let mao = (19 + aceno, 6 + aceno);
    braco(b, p, &[(16, 18), (19, 13), mao], 2, false);
    // a mão aberta: os dedos em cima
    b.set(mao.0, mao.1 - 1, p.pele.lt);
    b.set(mao.0 + 1, mao.1 - 1, p.pele.base);
}

/// No banco: sentado, as mãos nos joelhos, o taco encostado; no quadro 1 a cabeça desce (respira).
fn no_banco(b: &mut PixelBuf, a: &Aparencia, p: &Pal, numero: u8, f: i32) {
    let dy = 4;
    let bn = p.banco;
    // o banco atrás: tábua e pés
    b.rect(1, 27, 22, 1, bn.lt);
    b.rect(1, 28, 22, 1, bn.base);
    b.rect(2, 29, 20, 1, bn.dd);
    for x in [2, 20] {
        b.rect(x, 30, 2, 2, bn.dk);
    }
    // o taco encostado no banco
    taco(b, p, (22, 18), (21, 30));
    desenhar_parte_cabeca(b, a, Dir::Down, dy + f, 0, false, false, ParteCabeca::CabeloAtras);
    tronco_frente(b, p, 18 + dy, numero);
    // colo (coxas para a frente), canelas com a meia e as chuteiras
    b.rect(8, 28, 8, 1, p.cinto);
    b.set(11, 28, hex(0x9aa0ad));
    b.set(12, 28, hex(0x9aa0ad));
    b.rect(8, 29, 8, 1, p.calca.lt);
    b.set(15, 29, p.calca.base);
    b.set(11, 29, p.calca.dk);
    for x in [8, 13] {
        b.set(x, 30, p.meia.base);
        b.set(x + 1, 30, p.meia.base);
        b.set(x + 2, 30, p.meia.dk);
        b.rect(x, 31, 3, 1, p.chuteira.base);
        b.set(x, 31, p.chuteira.lt);
    }
    cabeca(b, a, p, Dir::Down, dy + f, 0, false);
    braco(b, p, &[(6, 18 + dy), (6, 21 + dy), (8, 24 + dy)], 2, false);
    braco(b, p, &[(16, 18 + dy), (16, 21 + dy), (14, 24 + dy)], 2, false);
}

/// Correndo de perfil, virado à esquerda (o sprite é espelhado depois para correr para a direita). 4 passadas.
fn correndo(b: &mut PixelBuf, a: &Aparencia, p: &Pal, f: i32) {
    let fi = f.rem_euclid(4) as usize;
    let ub = if fi % 2 == 1 { -1 } else { 0 };
    let lean = -1;
    let passo = [4, 0, -4, 0][fi];
    let maos = [-3, 0, 3, 0][fi];
    desenhar_parte_cabeca(b, a, Dir::Left, ub, lean, false, false, ParteCabeca::CabeloAtras);
    // braço de trás
    braco(b, p, &[(12, 18 + ub), (12 - maos, 20 + ub), (10 - maos, 19 + ub)], 2, true);
    // pernas: a de trás mais escura
    let topo = 24 + ub;
    perna_lado(b, p, topo, passo, if fi == 1 { 2 } else { 0 }, true);
    b.rect(9, topo, 5, 1, p.cinto);
    b.rect(9, topo + 1, 5, 1, p.calca.base);
    b.set(13, topo + 1, p.calca.dk);
    perna_lado(b, p, topo, -passo, if fi == 3 { 2 } else { 0 }, false);
    // tronco de perfil (frente à esquerda), com o acabamento na frente
    let t = p.camisa;
    let y = 18 + ub;
    b.rect(8 + lean, y, 7, 6, t.base);
    for yy in y..y + 6 {
        b.set(8 + lean, yy, t.lt);
        b.set(14 + lean, yy, t.dk);
    }
    b.set(9 + lean, y, p.letra);
    b.set(9 + lean, y + 1, p.letra);
    if let Some(c) = p.cracha {
        b.set(10 + lean, y, c);
        b.set(9 + lean, y + 2, c);
        b.rect(8 + lean, y + 3, 2, 2, hex(0xf6f4ee));
    }
    cabeca(b, a, p, Dir::Left, ub, lean, true);
    // braço da frente
    braco(b, p, &[(10, 18 + ub), (10 + maos, 20 + ub), (8 + maos, 19 + ub)], 2, false);
}

/// Perna de perfil do quadril (x≈10) ao pé deslocado `dx`, levantado `sobe` px.
fn perna_lado(b: &mut PixelBuf, p: &Pal, topo: i32, dx: i32, sobe: i32, tras: bool) {
    let (calca, meia, chut) = if tras {
        (ramp(p.calca.dk, 0.07), ramp(p.meia.dk, 0.08), ramp(p.chuteira.dk, 0.08))
    } else {
        (p.calca, p.meia, p.chuteira)
    };
    let y0 = topo + 2;
    let y1 = 28 - sobe;
    for y in y0..=y1 {
        let t = (y - y0) as f64 / (y1 - y0).max(1) as f64;
        let x = (10.0 + dx as f64 * t).round() as i32;
        let c = if y == y1 { meia } else { calca };
        b.set(x, y, c.lt);
        b.set(x + 1, y, c.base);
        b.set(x + 2, y, c.dk);
    }
    let fx = 10 + dx;
    b.rect(fx - 1, y1 + 1, 4, 1, chut.base);
    b.set(fx - 1, y1 + 1, chut.lt);
    b.rect(fx - 1, y1 + 2, 4, 1, chut.dd);
    // as travas da chuteira
    b.set(fx, y1 + 3, chut.dd);
    b.set(fx + 2, y1 + 3, chut.dd);
}

/// Desenha um quadro do jogador: buffer de 24x34 com âncora no centro dos pés.
pub fn desenhar_jogador(req: &PedidoJogador) -> Sprite {
    let a = req.aparencia;
    let p = paleta(a, req.jogada);
    let pose = match req.jogada {
        Some(j) if !req.em_pe => Pose::Jogada(j),
        _ => Pose::EmPe,
    };
    let n = match pose {
        Pose::EmPe => 2,
        Pose::Jogada(j) => j.quadros(),
    };
    let f = req.quadro.rem_euclid(n);
    let mut b = PixelBuf::new(CHAR_W, CHAR_H);
    match pose {
        Pose::EmPe => em_pe(&mut b, a, &p, req.numero, f),
        Pose::Jogada(Jogada::Rebatendo) => rebatendo(&mut b, a, &p, req.numero, f),
        Pose::Jogada(Jogada::PedindoTempo) => pedindo_tempo(&mut b, a, &p, req.numero, f),
        Pose::Jogada(Jogada::NoBanco) => no_banco(&mut b, a, &p, req.numero, f),
        Pose::Jogada(Jogada::Correndo) => correndo(&mut b, a, &p, f),
    }
    b.outline();
    if pose == Pose::Jogada(Jogada::Correndo) {
        b = b.flipped();
    }
    if pose != Pose::Jogada(Jogada::NoBanco) {
        b.shadow(CHAR_AX as f64, CHAR_AY as f64 - 0.5, 6.0, 2.0, hex(0x1c2034), 0.2);
    }
    // depois do contorno: o rastro do taco e a poeira (meio transparentes, sem contorno)
    match pose {
        Pose::Jogada(Jogada::Rebatendo) if f == 2 => {
            let rastro = [255, 255, 255, 110];
            for &(x, y) in &[(20, 8), (21, 10), (21, 12), (20, 14), (19, 16), (17, 18), (2, 17), (4, 17), (6, 18)] {
                b.set(x, y, rastro);
            }
        }
        Pose::Jogada(Jogada::Correndo) if f % 2 == 0 => {
            let poeira = [156, 138, 110, 150];
            let x0 = if f == 0 { 3 } else { 5 };
            b.set(x0, 30, poeira);
            b.set(x0 + 1, 30, poeira);
            b.set(x0 - 1, 29, mix(poeira, [255, 255, 255, 110], 0.4));
        }
        _ => {}
    }
    Sprite { buf: b, ax: CHAR_AX, ay: CHAR_AY }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::aparencia::{AppearanceParts, HairStyle, Look, TopStyle, aparencia_da_semente};

    fn quadro(a: &Aparencia, jogada: Option<Jogada>, f: i32) -> PixelBuf {
        desenhar_jogador(&PedidoJogador { aparencia: a, numero: 27, jogada, em_pe: false, quadro: f }).buf
    }

    fn tem_cor(b: &PixelBuf, c: Cor) -> bool {
        b.data.chunks(4).any(|px| px[0] == c[0] && px[1] == c[1] && px[2] == c[2] && px[3] == 255)
    }

    #[test]
    fn dimensoes_e_ancora_iguais_as_do_personagem() {
        let a = aparencia_da_semente(5, None, false, None);
        for j in Jogada::TODAS.iter().copied().map(Some).chain([None]) {
            let s = desenhar_jogador(&PedidoJogador { aparencia: &a, numero: 3, jogada: j, em_pe: false, quadro: 0 });
            assert_eq!((s.buf.w, s.buf.h, s.ax, s.ay), (CHAR_W, CHAR_H, CHAR_AX, CHAR_AY));
            assert_eq!(s.buf.data.len(), (CHAR_W * CHAR_H * 4) as usize);
        }
    }

    #[test]
    fn mesma_semente_mesmo_jogador() {
        let a = aparencia_da_semente(1234, Some(Look::M), false, None);
        let b = aparencia_da_semente(1234, Some(Look::M), false, None);
        assert_eq!(quadro(&a, Some(Jogada::Correndo), 1), quadro(&b, Some(Jogada::Correndo), 1));
        assert_eq!(numero_da_semente(1234), numero_da_semente(1234));
        let outra = aparencia_da_semente(98765, Some(Look::M), false, None);
        assert_ne!(quadro(&a, None, 0), quadro(&outra, None, 0));
        // os números ficam de 1 a 99 e variam com a semente
        let numeros: std::collections::HashSet<u8> = (0..300).map(numero_da_semente).collect();
        assert!(numeros.iter().all(|n| (1..=99).contains(n)));
        assert!(numeros.len() > 50);
    }

    #[test]
    fn bone_na_cor_do_estado() {
        let a = aparencia_da_semente(77, None, false, None);
        for j in Jogada::TODAS {
            let b = desenhar_jogador(&PedidoJogador { aparencia: &a, numero: 9, jogada: Some(j), em_pe: true, quadro: 0 }).buf;
            assert!(tem_cor(&b, j.cor_bone()), "{j:?}");
            for outra in Jogada::TODAS.into_iter().filter(|o| *o != j) {
                assert!(!tem_cor(&b, outra.cor_bone()), "{j:?} com o boné de {outra:?}");
            }
        }
        // sem estado: o boné do time (um tom abaixo da camisa)
        let b = quadro(&a, None, 0);
        assert!(tem_cor(&b, shade(parse_color(&a.top), -0.08)));
        assert!(Jogada::TODAS.iter().all(|j| !tem_cor(&b, j.cor_bone())));
    }

    #[test]
    fn jogadas_diferentes_entre_si_e_animadas() {
        let a = aparencia_da_semente(42, None, false, None);
        let poses: Vec<PixelBuf> = Jogada::TODAS.iter().map(|j| {
            // o mesmo boné em todas: só a pose muda
            let mut b = quadro(&a, Some(*j), 0);
            for px in b.data.chunks_mut(4) {
                for jj in Jogada::TODAS {
                    let c = jj.cor_bone();
                    if px[..3] == c[..3] {
                        px.copy_from_slice(&[0, 0, 0, 255]);
                    }
                }
            }
            b
        }).collect();
        for i in 0..poses.len() {
            for k in i + 1..poses.len() {
                assert_ne!(poses[i], poses[k], "{:?} igual a {:?}", Jogada::TODAS[i], Jogada::TODAS[k]);
            }
        }
        for j in Jogada::TODAS {
            assert!(j.quadros() >= 2);
            let quadros: Vec<PixelBuf> = (0..j.quadros()).map(|f| quadro(&a, Some(j), f)).collect();
            for f in 1..quadros.len() {
                assert_ne!(quadros[f - 1], quadros[f], "{j:?}: quadro {f} igual ao anterior");
            }
            // o quadro dá a volta
            assert_eq!(quadro(&a, Some(j), j.quadros()), quadros[0]);
            assert_eq!(j.quadro_em(0), 0);
            assert_eq!(j.quadro_em(j.duracao_ms() as u64 * j.quadros() as u64 + 1), 0);
            assert_eq!(j.quadro_em(j.duracao_ms() as u64), 1);
        }
    }

    #[test]
    fn pecas_do_editor_e_cracha_aparecem() {
        let base = aparencia_da_semente(11, Some(Look::M), false, None);
        let parts = AppearanceParts { top: Some("#1d4ed8".into()), skin: Some("#8d5524".into()), hair_style: Some(HairStyle::Long), top_style: Some(TopStyle::Tshirt), ..Default::default() };
        let a = aparencia_da_semente(11, Some(Look::M), false, Some(&parts));
        let b = quadro(&a, None, 0);
        assert!(tem_cor(&b, parse_color("#1d4ed8")), "a camisa na cor do time");
        assert!(tem_cor(&b, parse_color("#8d5524")), "a pele");
        assert_ne!(b, quadro(&base, None, 0));
        // o subagente leva o crachá no peito (no lugar do número)
        let sub = aparencia_da_semente(11, Some(Look::M), true, Some(&parts));
        let bs = quadro(&sub, None, 0);
        assert!(tem_cor(&bs, parse_color(sub.lanyard.as_deref().unwrap())));
        assert_ne!(b, bs);
        // o número muda a camisa
        let outro = desenhar_jogador(&PedidoJogador { aparencia: &a, numero: 81, jogada: None, em_pe: false, quadro: 0 }).buf;
        assert_ne!(b, outro);
    }
}
