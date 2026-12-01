//! Aparência do personagem: as peças escolhidas no editor (`AppearanceParts`, port de `shared/appearance.ts`) e o
//! sorteio determinístico a partir da semente (`aparencia_da_semente`, port de `appearanceFromSeed` em
//! `shared/appearance-flat.ts`). A ordem dos sorteios é fixa: mudar a ordem muda todas as aparências.

use serde::{Deserialize, Serialize};

macro_rules! enum_texto {
    ($(#[$m:meta])* $nome:ident { $($var:ident = $txt:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $nome {
            $(#[serde(rename = $txt)] $var),+
        }

        impl $nome {
            /// Todos os valores, na ordem do app original.
            pub const TODOS: &'static [$nome] = &[$($nome::$var),+];

            /// O texto usado no JSON do app original.
            pub fn texto(self) -> &'static str {
                match self { $($nome::$var => $txt),+ }
            }

            pub fn do_texto(s: &str) -> Option<Self> {
                match s { $($txt => Some($nome::$var),)+ _ => None }
            }
        }
    };
}

enum_texto!(
    /// Penteado (`HAIR_STYLES`).
    HairStyle {
        Short = "short", Buzz = "buzz", Spiky = "spiky", SidePart = "side_part", Curly = "curly", Afro = "afro",
        Bob = "bob", Long = "long", Ponytail = "ponytail", Bun = "bun", Pigtails = "pigtails", Mohawk = "mohawk",
        Bald = "bald", Wavy = "wavy",
    }
);
enum_texto!(
    /// Parte de cima da roupa (`TOP_STYLES`).
    TopStyle {
        Tshirt = "tshirt", Hoodie = "hoodie", ShirtTie = "shirt_tie", Sweater = "sweater", Jacket = "jacket",
        Blouse = "blouse", Polo = "polo",
    }
);
enum_texto!(
    /// Acessório (`ACCESSORIES`).
    Accessory {
        None = "none", Glasses = "glasses", Sunglasses = "sunglasses", Headphones = "headphones", Cap = "cap",
        Beanie = "beanie", Earrings = "earrings", Bow = "bow",
    }
);
enum_texto!(
    /// Barba/bigode (`FACIAL_HAIR`).
    FacialHair { None = "none", Stubble = "stubble", Beard = "beard", Mustache = "mustache", Goatee = "goatee" }
);
enum_texto!(
    /// Parte de baixo da roupa (`BOTTOM_STYLES`).
    BottomStyle { Pants = "pants", Shorts = "shorts", Skirt = "skirt" }
);
enum_texto!(
    /// Dica de apresentação (`AgentInfo.look`): só enviesa os estilos; barba só sai no 'm'.
    Look { F = "f", M = "m" }
);

impl Look {
    /// `'f'` ou `'m'`; outro caractere = sem dica (o sorteio escolhe).
    pub fn do_char(c: char) -> Option<Look> {
        match c {
            'f' => Some(Look::F),
            'm' => Some(Look::M),
            _ => None,
        }
    }
}

/// Peças escolhidas no editor do personagem, aplicadas por cima da aparência sorteada pela semente. Cores em
/// `#rrggbb`. Lê e escreve o mesmo JSON do app original (camelCase, peça ausente = sorteada).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceParts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hair: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hair_style: Option<HairStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eyes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_style: Option<TopStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_style: Option<BottomStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessory: Option<Accessory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessory_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facial_hair: Option<FacialHair>,
}

/// Ordem fixa das peças (`PART_KEYS`): a mesma do parse, da assinatura e do editor.
pub const PART_KEYS: [&str; 13] = [
    "skin",
    "hair",
    "hairStyle",
    "eyes",
    "top",
    "topAccent",
    "topStyle",
    "bottom",
    "bottomStyle",
    "shoes",
    "accessory",
    "accessoryColor",
    "facialHair",
];

fn cor_valida(v: &str) -> bool {
    let b = v.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(|c| c.is_ascii_hexdigit())
}

impl AppearanceParts {
    /// Valor de uma peça pelo nome de `PART_KEYS`, como texto.
    pub fn valor(&self, chave: &str) -> Option<&str> {
        match chave {
            "skin" => self.skin.as_deref(),
            "hair" => self.hair.as_deref(),
            "hairStyle" => self.hair_style.map(HairStyle::texto),
            "eyes" => self.eyes.as_deref(),
            "top" => self.top.as_deref(),
            "topAccent" => self.top_accent.as_deref(),
            "topStyle" => self.top_style.map(TopStyle::texto),
            "bottom" => self.bottom.as_deref(),
            "bottomStyle" => self.bottom_style.map(BottomStyle::texto),
            "shoes" => self.shoes.as_deref(),
            "accessory" => self.accessory.map(Accessory::texto),
            "accessoryColor" => self.accessory_color.as_deref(),
            "facialHair" => self.facial_hair.map(FacialHair::texto),
            _ => None,
        }
    }

    /// Peças válidas (cores em minúsculas), ou `None` se houver chave desconhecida, valor que não é texto, estilo
    /// fora da lista ou cor fora de `#rrggbb`. O mesmo critério de `parseAppearanceParts`.
    pub fn do_json(raw: &serde_json::Value) -> Option<AppearanceParts> {
        let src = raw.as_object()?;
        if src.keys().any(|k| !PART_KEYS.contains(&k.as_str())) {
            return None;
        }
        let mut out = AppearanceParts::default();
        for k in PART_KEYS {
            let Some(v) = src.get(k) else { continue };
            let v = v.as_str()?;
            let cor = || {
                if cor_valida(v) {
                    Some(Some(v.to_ascii_lowercase()))
                } else {
                    None
                }
            };
            match k {
                "skin" => out.skin = cor()?,
                "hair" => out.hair = cor()?,
                "hairStyle" => out.hair_style = Some(HairStyle::do_texto(v)?),
                "eyes" => out.eyes = cor()?,
                "top" => out.top = cor()?,
                "topAccent" => out.top_accent = cor()?,
                "topStyle" => out.top_style = Some(TopStyle::do_texto(v)?),
                "bottom" => out.bottom = cor()?,
                "bottomStyle" => out.bottom_style = Some(BottomStyle::do_texto(v)?),
                "shoes" => out.shoes = cor()?,
                "accessory" => out.accessory = Some(Accessory::do_texto(v)?),
                "accessoryColor" => out.accessory_color = cor()?,
                "facialHair" => out.facial_hair = Some(FacialHair::do_texto(v)?),
                _ => unreachable!(),
            }
        }
        Some(out)
    }
}

/// Assinatura estável das peças (`partsKey`): para cache de avatares e detecção de mudança.
pub fn parts_key(parts: Option<&AppearanceParts>) -> String {
    match parts {
        None => String::new(),
        Some(p) => PART_KEYS.map(|k| p.valor(k).unwrap_or("")).join(","),
    }
}

/// Aparência completa (o `Appearance` / `SeedAppearance` do app original).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aparencia {
    pub skin: String,
    pub hair: String,
    pub hair_style: HairStyle,
    pub eyes: String,
    pub top: String,
    pub top_accent: String,
    pub top_style: TopStyle,
    pub bottom: String,
    pub shoes: String,
    pub accessory: Accessory,
    pub accessory_color: String,
    /// Crachá/cordão no pescoço (subagentes). `None` = sem crachá.
    pub lanyard: Option<String>,
    pub look: Look,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facial_hair: Option<FacialHair>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_style: Option<BottomStyle>,
}

// ---------------------------------------------------------------- paletas (as mesmas do app original)

pub const SKINS: [&str; 8] = [
    "#ffe2cc", "#f6cfb0", "#eab894", "#d69f78", "#bd8560", "#9a6444", "#7a4a31", "#5a3623",
];

pub const HAIR_NATURAL: [(&str, f64); 10] = [
    ("#2b2530", 5.0), // preto
    ("#3f2c22", 5.0), // castanho-escuro
    ("#5f3c28", 4.0), // castanho
    ("#87593a", 2.5), // castanho-claro
    ("#b0703c", 1.2), // ruivo-acobreado
    ("#8e3b2b", 1.0), // acaju
    ("#d6ae68", 1.8), // loiro
    ("#ebdcb0", 0.7), // platinado
    ("#8f929b", 0.7), // grisalho
    ("#d9dbe0", 0.5), // branco
];
pub const HAIR_FUN: [&str; 7] = [
    "#e47aa8", "#5b8fe0", "#8f6ad8", "#3fb3a0", "#e0584e", "#7cc45a", "#f0a24a",
];

pub const EYES: [&str; 6] = ["#2b2236", "#2b2236", "#4a2f22", "#5a3b22", "#2f5f9e", "#3c7a52"];

pub const TOP_COLORS: [&str; 18] = [
    "#e2604f", "#4a86d8", "#4bab72", "#efb54a", "#8d66cf", "#36b0b0", "#e47aa8", "#3d4352", "#f1efe9", "#8a96a3",
    "#2f4c7d", "#c9713f", "#76913f", "#e3d3b2", "#f29b72", "#5bc0de", "#b04a5a", "#f2d16b",
];
pub const SHIRT_COLORS: [&str; 6] = ["#f4f4f0", "#d3e3f4", "#f3d6de", "#dfe3e8", "#e9f1dc", "#fbf0d6"];
pub const TIE_COLORS: [&str; 7] = [
    "#c0392b", "#2f4c7d", "#7b2d44", "#2e7d4f", "#d9a42e", "#5b3a8c", "#3d4352",
];
pub const JACKET_COLORS: [&str; 8] = [
    "#2f3b55", "#3d4352", "#6b4a35", "#55613b", "#262a33", "#b08a5e", "#7a2f3a", "#4a6a8a",
];
pub const LIGHT_ACCENTS: [&str; 5] = ["#f4f4f0", "#e8e3d6", "#dfe7ef", "#f6e7c8", "#c9ced6"];
pub const BOTTOMS: [(&str, f64); 11] = [
    ("#3f5f8c", 5.0),
    ("#2e3e5e", 4.0),
    ("#2c2c35", 4.0),
    ("#b49c72", 2.0),
    ("#6d7480", 2.0),
    ("#6e4c38", 1.5),
    ("#5f6845", 1.2),
    ("#2c3655", 2.0),
    ("#7f9cc4", 1.5),
    ("#e2ded5", 0.5),
    ("#9b3b3b", 0.4),
];
pub const SHOES: [(&str, f64); 7] = [
    ("#2b2b33", 5.0),
    ("#6b4630", 3.0),
    ("#ececec", 3.0),
    ("#d04848", 1.0),
    ("#3f63a8", 1.0),
    ("#b88752", 1.5),
    ("#7d8592", 1.0),
];

/// Cores de cada acessório (`ACC_COLORS`).
pub fn acc_colors(a: Accessory) -> &'static [&'static str] {
    match a {
        Accessory::None => &["#2b2b33"],
        Accessory::Glasses => &["#2b2b33", "#5a3a28", "#3f63a8", "#b03a3a", "#8a8f99"],
        Accessory::Sunglasses => &["#22232b"],
        Accessory::Headphones => &["#2b2b33", "#f1efe9", "#e2604f", "#4a86d8", "#efb54a", "#36b0b0"],
        Accessory::Cap => &[
            "#e2604f", "#4a86d8", "#2b2b33", "#4bab72", "#efb54a", "#f1efe9", "#2f4c7d",
        ],
        Accessory::Beanie => &["#e2604f", "#efb54a", "#4bab72", "#8d66cf", "#3d4352", "#36b0b0"],
        Accessory::Earrings => &["#f2c14e", "#d9dde3"],
        Accessory::Bow => &["#e2604f", "#e47aa8", "#efb54a", "#4a86d8", "#8d66cf"],
    }
}

const LANYARDS: [&str; 6] = ["#f2b33d", "#e2604f", "#4a86d8", "#4bab72", "#8d66cf", "#36b0b0"];

// Pesos dos sorteios, na ordem das chaves do objeto no TS (a ordem conta na soma e na escolha).

fn hair_w(look: Look) -> [(HairStyle, f64); 14] {
    use HairStyle::*;
    match look {
        Look::M => [
            (Short, 16.0),
            (Buzz, 9.0),
            (Spiky, 9.0),
            (SidePart, 12.0),
            (Curly, 9.0),
            (Afro, 6.0),
            (Bob, 2.0),
            (Long, 4.0),
            (Ponytail, 3.0),
            (Bun, 4.0),
            (Pigtails, 0.4),
            (Mohawk, 4.0),
            (Bald, 5.0),
            (Wavy, 9.0),
        ],
        Look::F => [
            (Short, 4.0),
            (Buzz, 1.2),
            (Spiky, 2.0),
            (SidePart, 4.0),
            (Curly, 9.0),
            (Afro, 7.0),
            (Bob, 13.0),
            (Long, 16.0),
            (Ponytail, 13.0),
            (Bun, 10.0),
            (Pigtails, 6.0),
            (Mohawk, 1.0),
            (Bald, 0.4),
            (Wavy, 13.0),
        ],
    }
}

fn top_w(look: Look) -> [(TopStyle, f64); 7] {
    use TopStyle::*;
    match look {
        Look::M => [
            (Tshirt, 20.0),
            (Hoodie, 16.0),
            (ShirtTie, 10.0),
            (Sweater, 13.0),
            (Jacket, 13.0),
            (Blouse, 2.0),
            (Polo, 14.0),
        ],
        Look::F => [
            (Tshirt, 17.0),
            (Hoodie, 14.0),
            (ShirtTie, 5.0),
            (Sweater, 14.0),
            (Jacket, 12.0),
            (Blouse, 20.0),
            (Polo, 8.0),
        ],
    }
}

fn acc_w(look: Look) -> [(Accessory, f64); 8] {
    use Accessory::*;
    match look {
        Look::M => [
            (None, 40.0),
            (Glasses, 18.0),
            (Sunglasses, 4.0),
            (Headphones, 13.0),
            (Cap, 7.0),
            (Beanie, 6.0),
            (Earrings, 2.0),
            (Bow, 0.3),
        ],
        Look::F => [
            (None, 36.0),
            (Glasses, 16.0),
            (Sunglasses, 4.0),
            (Headphones, 11.0),
            (Cap, 4.0),
            (Beanie, 5.0),
            (Earrings, 13.0),
            (Bow, 7.0),
        ],
    }
}

const FACIAL_W: [(FacialHair, f64); 5] = [
    (FacialHair::None, 62.0),
    (FacialHair::Stubble, 12.0),
    (FacialHair::Beard, 13.0),
    (FacialHair::Mustache, 7.0),
    (FacialHair::Goatee, 6.0),
];

fn bottom_w(look: Look) -> [(BottomStyle, f64); 3] {
    use BottomStyle::*;
    match look {
        Look::M => [(Pants, 88.0), (Shorts, 12.0), (Skirt, 0.0)],
        Look::F => [(Pants, 62.0), (Shorts, 10.0), (Skirt, 28.0)],
    }
}

// ---------------------------------------------------------------- sorteio

/// PRNG mulberry32 (`shared/hash.ts`).
pub struct Mulberry32(u32);

impl Mulberry32 {
    pub fn new(seed: u32) -> Self {
        Mulberry32(seed)
    }

    /// Próximo número em [0, 1).
    pub fn next_f64(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
}

/// Hash FNV-1a de 32 bits sobre as unidades UTF-16 do texto (`hash32` de `shared/hash.ts`).
pub fn hash32(texto: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for u in texto.encode_utf16() {
        h ^= u as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

/// Mistura a semente (sementes consecutivas viram sequências bem diferentes).
fn scramble(seed: u32) -> u32 {
    let mut h = seed ^ 0x9e3779b9;
    h = (h ^ (h >> 16)).wrapping_mul(0x85ebca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2ae35);
    h ^ (h >> 16)
}

struct Sorteio(Mulberry32);

impl Sorteio {
    fn rnd(&mut self) -> f64 {
        self.0.next_f64()
    }

    fn pick<T: Copy>(&mut self, arr: &[T]) -> T {
        let n = arr.len();
        arr[((self.rnd() * n as f64).floor() as usize) % n]
    }

    fn weighted<T: Copy>(&mut self, w: &[(T, f64)]) -> T {
        let total = w.iter().fold(0.0, |s, &(_, v)| s + v);
        let mut x = self.rnd() * total;
        for &(k, v) in w {
            x -= v;
            if x < 0.0 {
                return k;
            }
        }
        w[w.len() - 1].0
    }
}

/// Aparência sorteada pela semente (`appearanceFromSeed`), com as peças escolhidas no editor por cima. `look`
/// ausente = sorteado; `sub` põe o crachá dos subagentes.
pub fn aparencia_da_semente(seed: u32, look: Option<Look>, sub: bool, parts: Option<&AppearanceParts>) -> Aparencia {
    let mut s = Sorteio(Mulberry32::new(scramble(seed)));

    let look_roll = s.rnd();
    let look = look.unwrap_or(if look_roll < 0.5 { Look::F } else { Look::M });
    let skin = s.pick(&SKINS);
    let fun = s.rnd() < 0.08;
    let hair = if fun {
        s.pick(&HAIR_FUN)
    } else {
        s.weighted(&HAIR_NATURAL)
    };
    let mut hair_style = s.weighted(&hair_w(look));
    let eyes = s.pick(&EYES);
    let top_style = s.weighted(&top_w(look));

    let (top, mut top_accent) = match top_style {
        TopStyle::ShirtTie => {
            let top = s.pick(&SHIRT_COLORS);
            (top, s.pick(&TIE_COLORS))
        }
        TopStyle::Jacket => {
            let top = s.pick(&JACKET_COLORS);
            let acc = if s.rnd() < 0.7 {
                s.pick(&LIGHT_ACCENTS)
            } else {
                s.pick(&TOP_COLORS)
            };
            (top, acc)
        }
        TopStyle::Hoodie | TopStyle::Polo => {
            let top = s.pick(&TOP_COLORS);
            let acc = if s.rnd() < 0.6 {
                s.pick(&LIGHT_ACCENTS)
            } else {
                s.pick(&TOP_COLORS)
            };
            (top, acc)
        }
        _ => {
            let top = s.pick(&TOP_COLORS);
            (top, s.pick(&TOP_COLORS))
        }
    };
    if top_accent == top {
        top_accent = s.pick(&LIGHT_ACCENTS);
    }

    let bottom = s.weighted(&BOTTOMS);
    let shoes = s.weighted(&SHOES);
    let mut accessory = s.weighted(&acc_w(look));
    // Bonés e gorros não combinam com penteados volumosos no topo.
    if matches!(accessory, Accessory::Cap | Accessory::Beanie)
        && matches!(
            hair_style,
            HairStyle::Afro | HairStyle::Bun | HairStyle::Mohawk | HairStyle::Pigtails
        )
    {
        accessory = Accessory::Glasses;
    }
    if accessory == Accessory::Bow && matches!(hair_style, HairStyle::Bald | HairStyle::Buzz) {
        accessory = Accessory::Earrings;
    }
    let accessory_color = s.pick(acc_colors(accessory));
    let lanyard_roll = s.rnd();
    let facial_roll = s.weighted(&FACIAL_W);
    let facial_hair = if look == Look::M { facial_roll } else { FacialHair::None };
    let bottom_style = s.weighted(&bottom_w(look));
    // Cabelos raros e grisalhos pedem menos careca/raspado em looks femininos.
    if look == Look::F && hair_style == HairStyle::Bald {
        hair_style = HairStyle::Buzz;
    }

    let mut a = Aparencia {
        skin: skin.into(),
        hair: hair.into(),
        hair_style,
        eyes: eyes.into(),
        top: top.into(),
        top_accent: top_accent.into(),
        top_style,
        bottom: bottom.into(),
        shoes: shoes.into(),
        accessory,
        accessory_color: accessory_color.into(),
        lanyard: sub
            .then(|| LANYARDS[((lanyard_roll * LANYARDS.len() as f64).floor() as usize) % LANYARDS.len()].into()),
        look,
        facial_hair: Some(facial_hair),
        bottom_style: Some(bottom_style),
    };
    // Peças escolhidas no editor (por cima do sorteio, sem mudar a ordem dos sorteios).
    if let Some(p) = parts {
        let cor = |dst: &mut String, v: &Option<String>| {
            if let Some(v) = v {
                dst.clone_from(v);
            }
        };
        cor(&mut a.skin, &p.skin);
        cor(&mut a.hair, &p.hair);
        if let Some(v) = p.hair_style {
            a.hair_style = v;
        }
        cor(&mut a.eyes, &p.eyes);
        cor(&mut a.top, &p.top);
        cor(&mut a.top_accent, &p.top_accent);
        if let Some(v) = p.top_style {
            a.top_style = v;
        }
        cor(&mut a.bottom, &p.bottom);
        if let Some(v) = p.bottom_style {
            a.bottom_style = Some(v);
        }
        cor(&mut a.shoes, &p.shoes);
        if let Some(v) = p.accessory {
            a.accessory = v;
        }
        cor(&mut a.accessory_color, &p.accessory_color);
        if let Some(v) = p.facial_hair {
            a.facial_hair = Some(v);
        }
    }
    a
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn json_das_pecas_igual_ao_app_atual() {
        let json = r##"{"skin":"#FFE2CC","hairStyle":"side_part","topStyle":"shirt_tie","facialHair":"goatee"}"##;
        let v: serde_json::Value = serde_json::from_str(json).unwrap();
        let p = AppearanceParts::do_json(&v).unwrap();
        assert_eq!(p.skin.as_deref(), Some("#ffe2cc"));
        assert_eq!(p.hair_style, Some(HairStyle::SidePart));
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r##"{"skin":"#ffe2cc","hairStyle":"side_part","topStyle":"shirt_tie","facialHair":"goatee"}"##
        );
        let direto: AppearanceParts = serde_json::from_str(json).unwrap();
        assert_eq!(direto.top_style, Some(TopStyle::ShirtTie));
        assert_eq!(parts_key(Some(&p)), "#ffe2cc,,side_part,,,,shirt_tie,,,,,,goatee");
        assert_eq!(parts_key(None), "");
        assert!(AppearanceParts::do_json(&serde_json::json!({"skin": "#fff"})).is_none());
        assert!(AppearanceParts::do_json(&serde_json::json!({"cor": "#ffffff"})).is_none());
        assert!(AppearanceParts::do_json(&serde_json::json!({"hairStyle": "moicano"})).is_none());
        assert!(AppearanceParts::do_json(&serde_json::json!([])).is_none());
    }

    #[test]
    fn hash32_e_mulberry() {
        assert_eq!(hash32(""), 0x811c9dc5);
        assert_eq!(hash32("a"), 0xe40c292c);
        let mut r = Mulberry32::new(1);
        let v = r.next_f64();
        assert!((0.0..1.0).contains(&v));
    }
}
