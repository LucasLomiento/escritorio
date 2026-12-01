// Gerado a partir de client/src/art/character/hair.ts (app em TypeScript): templates ASCII de cabeça e cabelo.
// Não editar à mão: regenerar com `tsx tests/referencias/gerar-cabelo.ts > src/cabelo.rs` e passar o rustfmt.
//
// Grade de 14 colunas: a coluna c vira x = c + 5 no sprite do personagem e a linha r vira y = r + 3 (em pé).
// Cabelo: o = base, h = claro, H = brilho, d = sombra, D = sombra profunda, z = raspado, k = brilho da pele,
// a = acessório (elástico). Cabeça: s = pele, S = pele em sombra, L = pele clara, e/E = olho, b = blush,
// m = boca, r = interior da orelha.

use crate::aparencia::HairStyle;

/// Template ASCII posicionado na grade da cabeça.
#[derive(Clone, Copy, Debug)]
pub struct Tpl {
    /// Deslocamento em colunas da grade (pode ser negativo para volumes largos).
    pub x: i32,
    /// Linha inicial na grade.
    pub y: i32,
    pub rows: &'static [&'static str],
}

/// Camadas de um penteado numa direção: `back` vai atrás do corpo; `front` por cima da cabeça.
#[derive(Clone, Copy, Debug)]
pub struct Camadas {
    pub front: Option<Tpl>,
    pub back: Option<Tpl>,
}

/// Vista da cabeça: de frente (`Down`), de costas (`Up`) ou de perfil virado à esquerda (`Side`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vista {
    Down = 0,
    Up = 1,
    Side = 2,
}

/// Cabeça base por vista (índice = `Vista as usize`).
pub const HEAD_BASE: [Tpl; 3] = [
    // down
    Tpl {
        x: 0,
        y: 4,
        rows: &[
            "...ssssssss...",
            "..ssssssssss..",
            ".sssssssssssS.",
            ".sssssssssssS.",
            ".sssssssssssS.",
            ".sssssssssssS.",
            "ssssessssessSs",
            "SsssEssssEssSS",
            ".ssbssssssbsS.",
            "..ssssmmsssS..",
            "...sssssssS...",
        ],
    },
    // up
    Tpl {
        x: 0,
        y: 4,
        rows: &[
            "...ssssssss...",
            "..ssssssssss..",
            ".sssssssssssS.",
            ".sssssssssssS.",
            ".sssssssssssS.",
            ".sssssssssssS.",
            "ssssssssssssSs",
            "SssssssssssSSS",
            ".sssssssssssS.",
            "..ssssssssSS..",
            "...sssssssS...",
        ],
    },
    // side
    Tpl {
        x: 0,
        y: 4,
        rows: &[
            "...ssssssss...",
            "..ssssssssss..",
            ".sssssssssssS.",
            ".sssssssssssS.",
            ".sssssssssssS.",
            ".sssssssssssS.",
            ".sseSssssrsSS.",
            "sssEsssssrsSS.",
            ".sssbsssssSS..",
            ".smssssssSS...",
            "..sssssssS....",
        ],
    },
];

/// Penteados por estilo (ordem de `HAIR_STYLES`) e vista (ordem de `Vista`).
pub const HAIR: [[Camadas; 3]; 14] = [
    // short
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..ooohhhhooo..",
                    ".oohhHHhhoood.",
                    "oohhhhhhoooodd",
                    "ohhooooooooddd",
                    "oooooooo...odd",
                    "ood.d.......dd",
                    "od..........dd",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..ooohhhhooo..",
                    ".oohhHHhhoood.",
                    "oohhhhhhoooodd",
                    "ohhooooooooddd",
                    "oooooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooddd",
                    ".oooooooooodd.",
                    ".dooooooooodd.",
                    "..ddoooooddd..",
                    "....dddddd....",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "oohhhhhhoooodd",
                    "oooooohooooodd",
                    ".o.o.ooooooodd",
                    ".......oooodd.",
                    ".......ooooddd",
                    ".......d.oodd.",
                    ".........oddd.",
                    "..........dd..",
                ],
            }),
            back: None,
        },
    ],
    // buzz
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 3,
                rows: &[
                    "...oooooooo...",
                    "..ohhhhooood..",
                    ".ohhooooooood.",
                    ".oooooooooood.",
                    ".od........do.",
                    ".d..........d.",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 3,
                rows: &[
                    "...oooooooo...",
                    "..ohhhhooood..",
                    ".ohhooooooood.",
                    ".oooooooooood.",
                    ".oooooooooood.",
                    ".oooooooooodd.",
                    ".oooooooooodd.",
                    ".dooooooooodd.",
                    "..dooooooodd..",
                    "...dddddddd...",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 3,
                rows: &[
                    "...oooooooo...",
                    "..ohhhhooood..",
                    ".ohhooooooood.",
                    ".oooooooooood.",
                    "....oooooood..",
                    ".......ooood..",
                    ".......d.ood..",
                    ".........od...",
                    ".........dd...",
                ],
            }),
            back: None,
        },
    ],
    // spiky
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    "...o...o..o...",
                    "..oo..oho.oo..",
                    ".ooohhhhhoood.",
                    ".ohhHHhhooood.",
                    "oohhhhhooooodd",
                    "ohhooooooooodd",
                    "oooo.ooo.oo.dd",
                    "oo.o..o.....dd",
                    "od..........dd",
                    ".d..........d.",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    "...o...o..o...",
                    "..oo..oho.oo..",
                    ".ooohhhhhoood.",
                    ".ohhHHhhooood.",
                    "oohhhhhooooodd",
                    "ohhooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooddd",
                    ".oooooooooodd.",
                    ".dooooooooodd.",
                    "..ddoooooddd..",
                    "....dddddd....",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    ".......o...o..",
                    "....oo.oo.oo..",
                    "..ooohhhhooo..",
                    ".ohhHHhhhoood.",
                    "oohhhhhhoooodd",
                    "oooooohooooodd",
                    "oo.o.ooooooodd",
                    ".......oooodd.",
                    ".......ooooddd",
                    ".......d.oodd.",
                    ".........oddd.",
                    "..........dd..",
                ],
            }),
            back: None,
        },
    ],
    // side_part
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..ooDhhhhooo..",
                    ".ooDhHHhhhood.",
                    "oooDhhhhhhoodd",
                    "ooo.oooooooddd",
                    "oo....oooooodd",
                    "od.......oo.dd",
                    "od..........dd",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..ooDhhhhooo..",
                    ".ooDhHHhhhood.",
                    "oooDhhhhhhoodd",
                    "oooDoooooooddd",
                    "oooooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooddd",
                    ".oooooooooodd.",
                    ".dooooooooodd.",
                    "..ddoooooddd..",
                    "....dddddd....",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "oohhhhhhoooodd",
                    "ohhhooooooodd.",
                    "oo.ooooooooodd",
                    "o......oooodd.",
                    ".......ooooddd",
                    ".......d.oodd.",
                    ".........oddd.",
                    "..........dd..",
                ],
            }),
            back: None,
        },
    ],
    // curly
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 1,
                rows: &[
                    "....ohoooo....",
                    "..ohoHohooho..",
                    ".oHohhohohood.",
                    "ohohoohooohodd",
                    "oohoohoooohodd",
                    "ohoodoohodoodd",
                    "oodo.o..o.oodd",
                    "odo........odd",
                    "do..........dd",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 1,
                rows: &[
                    "....ohoooo....",
                    "..ohoHohooho..",
                    ".oHohhohohood.",
                    "ohohoohooohodd",
                    "oohoohoooohodd",
                    "ohoodoohodoodd",
                    "oodoohoodoohdd",
                    "odohoodohoodod",
                    "ooodohooododdd",
                    ".ohoodohoodod.",
                    ".dodoohodoodd.",
                    "..ddodooddd...",
                    "....dddddd....",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 1,
                rows: &[
                    "....ohoooo....",
                    "..ohoHohooho..",
                    ".oHohhohohood.",
                    "ohohoohooohodd",
                    "oohoohoooohodd",
                    "odo.dooohodood",
                    ".o.o..oodoohdd",
                    ".......ohooddd",
                    ".......doodod.",
                    "........d.odd.",
                    ".........oddd.",
                    "..........dd..",
                ],
            }),
            back: None,
        },
    ],
    // afro
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: -1,
                y: 0,
                rows: &[
                    "....oohhhooo....",
                    "..oohhHHhhoooo..",
                    ".oohhHHhhhooooo.",
                    "oohhhhhhoooooodd",
                    "ohhhhooooooooodd",
                    "ohhooooooooooodd",
                    "oooooooooooooodd",
                    "oooo........oodd",
                    "ooo..........odd",
                    "ood..........ddd",
                    "od............dd",
                    ".d............d.",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: -1,
                y: 0,
                rows: &[
                    "....oohhhooo....",
                    "..oohhHHhhoooo..",
                    ".oohhHHhhhooooo.",
                    "oohhhhhhoooooodd",
                    "ohhhhooooooooodd",
                    "ohhooooooooooodd",
                    "oooooooooooooodd",
                    "oooooooooooooodd",
                    "oooooooooooooddd",
                    "oooooooooooooddd",
                    ".oooooooooooodd.",
                    ".ddooooooooddd..",
                    "...ddddddddd....",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: -1,
                y: 0,
                rows: &[
                    "....oohhhooo....",
                    "..oohhHHhhoooo..",
                    ".oohhHHhhhooooo.",
                    "oohhhhhhoooooodd",
                    "ohhhoooooooooodd",
                    "ohhooooooooooodd",
                    "oooooooooooooodd",
                    "oo...ooooooooodd",
                    "........oooooddd",
                    "........d.oooddd",
                    "..........oooddd",
                    "..........oddd..",
                    "...........dd...",
                ],
            }),
            back: None,
        },
    ],
    // bob
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohhooooooooodd",
                    "oooooooooooodd",
                    "ooo........odd",
                    "ood........odd",
                    "od..........dd",
                    "od..........dd",
                    "od..........dd",
                    "odd........ddd",
                    ".dd........dd.",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohhooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooddd",
                    "oooooooooooddd",
                    "oooooooooooddd",
                    "odoooooooodddd",
                    ".dddddddddddd.",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "oohhhhhhoooodd",
                    "ohhooooooooood",
                    "ooooooooooood.",
                    "oo....oooooodd",
                    "o.....oooooddd",
                    "......ohoooddd",
                    "......oooooddd",
                    "......ooooodd.",
                    "......dddoddd.",
                    ".......ddddd..",
                ],
            }),
            back: None,
        },
    ],
    // long
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHhDhhHood.",
                    "ohhhhDDohhoodd",
                    "ohhoo....ooodd",
                    "oho........odd",
                    "oho........odd",
                    "oo..........dd",
                    "oo..........dd",
                    "oh..........dd",
                    "oo..........dd",
                    "oo..........dd",
                    "oho........odd",
                    "ooo........odd",
                    "odd........ddd",
                    ".dd........dd.",
                ],
            }),
            back: Some(Tpl {
                x: -1,
                y: 8,
                rows: &[
                    "oooooooooooooodd",
                    "oooooooooooooodd",
                    "oooooooooooooodd",
                    "oooooooooooooodd",
                    "oooooooooooooodd",
                    "oooooooooooooodd",
                    "oooooooooooooodd",
                    "oooooooooooooodd",
                    "dooooooooooooddd",
                    "dddoooooooooddd.",
                    ".dddddddddddd...",
                ],
            }),
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohhooooooooodd",
                    "oooooooooooodd",
                    "ohoooooooooodd",
                    "ohoooooooooodd",
                    "oooooooooooddd",
                    "oooooooooooddd",
                    "ooohoooooooddd",
                    "oooooooooooddd",
                    "ooohooooooodd.",
                    "oooooooooooddd",
                    "odoooooooooddd",
                    "oddooooooodddd",
                    ".dddoooooddd..",
                    "...dddddddd...",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "oohhhhhhoooodd",
                    "ohhooooooooodd",
                    "ooooooooooood.",
                    "oo....oooooodd",
                    "o.....ooooodd.",
                    "......ohooodd.",
                    "......oooooddd",
                    "......ooohoddd",
                    ".......oooodd.",
                    ".......ooooddd",
                    ".......ohooodd",
                    ".......oooodd.",
                    ".......ooood..",
                    "........dddd..",
                ],
            }),
            back: None,
        },
    ],
    // ponytail
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohoooooooooodd",
                    "oo..........dd",
                    "od..........dd",
                    ".d...........d",
                ],
            }),
            back: Some(Tpl {
                x: 12,
                y: 4,
                rows: &[".aa", "ohd", "ohd", "ood", "ohd", ".od", ".od", ".od", ".dd", "..d"],
            }),
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohoooohooooddd",
                    "ooooodaadooodd",
                    "oooooohhoooodd",
                    "ooooohoodooood",
                    ".ooooohoddood.",
                    ".dooooohodood.",
                    "..ddooohodod..",
                    "....ddohoddd..",
                    "......ohod....",
                    "......ohdd....",
                    "......ood.....",
                    ".......dd.....",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo.....",
                    "..oohhhhhoooo..",
                    ".ohhHHhhhooaad.",
                    "oohhhhhhoooohd.",
                    "ohoooooooooohd.",
                    "oo.ooooooooohd.",
                    ".......ooood.od",
                    ".......oood..od",
                    ".......d.od..od",
                    ".........dd..dd",
                    "..............d",
                ],
            }),
            back: None,
        },
    ],
    // bun
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    ".....oooo.....",
                    "....ohHhod....",
                    "...ooddddoo...",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohoooooooooodd",
                    "oo..........dd",
                    "od..........dd",
                    ".d..........d.",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    ".....oooo.....",
                    "....ohHhod....",
                    "...ooddddoo...",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohoooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooodd",
                    "oooooooooooddd",
                    ".oooooooooodd.",
                    ".dooooooooodd.",
                    "..ddoooooddd..",
                    "....dddddd....",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    ".........ooo..",
                    "........ohHod.",
                    "....ooooodddd.",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "oohhhhhhoooodd",
                    "ohoooooooooodd",
                    "oo.ooooooooodd",
                    ".......oooodd.",
                    ".......ooooddd",
                    ".......d.oodd.",
                    ".........oddd.",
                    "..........dd..",
                ],
            }),
            back: None,
        },
    ],
    // pigtails
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhDhhooo..",
                    ".ohhHhDhHhood.",
                    "ohhhhhDhhhoodd",
                    "ohhooooooooodd",
                    "ooo.o....o.odd",
                    "od..........dd",
                    "od..........dd",
                ],
            }),
            back: Some(Tpl {
                x: -2,
                y: 8,
                rows: &[
                    ".a..............a.",
                    "oho............ohd",
                    "ohd............ohd",
                    "ohd............odd",
                    "ood............odd",
                    ".od............dd.",
                    ".d..............d.",
                ],
            }),
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: -2,
                y: 2,
                rows: &[
                    "......oooooo......",
                    "....oohhDhhooo....",
                    "...ohhHhDhHhood...",
                    "..ohhhhhDhhhoodd..",
                    "..ohhoooDooooodd..",
                    "..ooooooDoooooddd.",
                    "..ooooooDoooooodd.",
                    ".aooooooDooooodda.",
                    "ohooooooDoooooodhd",
                    "ohd.ooooDooooo.ohd",
                    "ohd..ddoDoodd..odd",
                    "ood....dddd....odd",
                    ".od............dd.",
                    ".d..............d.",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "oohhhhhhoooodd",
                    "ohhooooooooodd",
                    "oo.o.ooooooodd",
                    ".......oooodd.",
                    ".......oooaad.",
                    ".......d.oohd.",
                    ".........ohdd.",
                    ".........ohd..",
                    ".........ood..",
                    ".........odd..",
                    "..........d...",
                ],
            }),
            back: None,
        },
    ],
    // mohawk
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    "......oo......",
                    ".....ohoo.....",
                    ".....hHod.....",
                    "...zzhhodzz...",
                    "..zzzohodzzz..",
                    ".zzzzoooodzzz.",
                    ".zzzzoood.zzz.",
                    ".z..........z.",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    "......oo......",
                    ".....ohoo.....",
                    ".....hHod.....",
                    "...zzhhodzz...",
                    "..zzzohodzzz..",
                    ".zzzzoooodzzz.",
                    ".zzzzoooodzzz.",
                    ".zzzzoooodzzz.",
                    ".zzzzoooodzzz.",
                    ".zzzzzoodzzzz.",
                    ".zzzzzoodzzzz.",
                    "..zzzzoddzzz..",
                    "....zzddzz....",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 0,
                rows: &[
                    "...ooo.o......",
                    "..oohhoooo.o..",
                    "..ohHHhhoooo..",
                    "..zzzzzzzzodd.",
                    ".zzzzzzzzzzzz.",
                    ".zzzzzzzzzzzz.",
                    ".......zzzzzz.",
                    "........zzzzz.",
                    ".......z.zzzz.",
                    ".........zzz..",
                ],
            }),
            back: None,
        },
    ],
    // bald
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 4,
                rows: &[
                    "..............",
                    "....kk........",
                    "...k..........",
                    "..............",
                    "zz..........zz",
                    "zz..........zz",
                ],
            }),
            back: None,
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 4,
                rows: &[
                    "..............",
                    "....kk........",
                    "...k..........",
                    "..............",
                    ".zzzzzzzzzzzz.",
                    "zzzzzzzzzzzzzz",
                    ".zzzzzzzzzzzz.",
                    "..zzzzzzzzzz..",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 4,
                rows: &[
                    "..............",
                    "....kk........",
                    "...k..........",
                    "..............",
                    ".......zzzzzz.",
                    ".......z.zzzz.",
                    ".........zzz..",
                ],
            }),
            back: None,
        },
    ],
    // wavy
    [
        // down
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohhooooooooddd",
                    "oooooo....oodd",
                    "ohd.......oodd",
                    "oo........ohdd",
                    "ho..........dh",
                    "oh..........od",
                    "oo..........hd",
                    "ho..........do",
                    "dho........ohd",
                    ".dd........dd.",
                ],
            }),
            back: Some(Tpl {
                x: -1,
                y: 9,
                rows: &[
                    "oooooooooooooodd",
                    "hoooooooooooooho",
                    "oooooooooooooodd",
                    "ohooooooooooodhd",
                    "oooooooooooooodd",
                    "dhooooooooooohdd",
                    ".ddoooooooooddd.",
                ],
            }),
        },
        // up
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "ohhhhhhhoooodd",
                    "ohhooooooooddd",
                    "oooooooooooodd",
                    "ohoooohooooodd",
                    "oohooooohooodd",
                    "ooohoooooohodd",
                    "oohooooohooodd",
                    "ohoooohooooddd",
                    "oohoooooohoddd",
                    "ooohoooohooddd",
                    "dohooohooohodd",
                    ".ddohooohoddd.",
                    "...dddddddd...",
                ],
            }),
            back: None,
        },
        // side
        Camadas {
            front: Some(Tpl {
                x: 0,
                y: 2,
                rows: &[
                    "....oooooo....",
                    "..oohhhhhooo..",
                    ".ohhHHhhhoood.",
                    "oohhhhhhoooodd",
                    "ohhooooooooodd",
                    "oooooo.oooood.",
                    "oo....oooooodd",
                    "......ohoooodd",
                    "......oohoohd.",
                    "......ohooohdd",
                    ".......oohoodd",
                    ".......ohoohd.",
                    ".......dohodd.",
                    "........ddd...",
                ],
            }),
            back: None,
        },
    ],
];

/// Estilos cuja textura recebe pontilhado de cachos.
pub fn texturizado(estilo: HairStyle) -> bool {
    matches!(estilo, HairStyle::Curly | HairStyle::Afro)
}

/// Camadas do penteado `estilo` na vista `vista`.
pub fn cabelo(estilo: HairStyle, vista: Vista) -> &'static Camadas {
    &HAIR[estilo as usize][vista as usize]
}
