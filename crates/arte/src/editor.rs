//! O que é só do editor do personagem (port de `client/src/art/character/appearance.ts` e
//! `client/src/ui/character-model.ts`): as opções de cada peça conforme a aparência atual, as combinações que o sorteio
//! evita, o ajuste das cores depois de trocar um estilo, os grupos e rótulos e o que vai em `parts`.

use crate::aparencia::*;

/// Lê uma peça da aparência como texto (`PART_KEYS`).
pub fn valor(a: &Aparencia, chave: &str) -> String {
    match chave {
        "skin" => a.skin.clone(),
        "hair" => a.hair.clone(),
        "hairStyle" => a.hair_style.texto().into(),
        "eyes" => a.eyes.clone(),
        "top" => a.top.clone(),
        "topAccent" => a.top_accent.clone(),
        "topStyle" => a.top_style.texto().into(),
        "bottom" => a.bottom.clone(),
        "bottomStyle" => a.bottom_style.unwrap_or(BottomStyle::Pants).texto().into(),
        "shoes" => a.shoes.clone(),
        "accessory" => a.accessory.texto().into(),
        "accessoryColor" => a.accessory_color.clone(),
        "facialHair" => a.facial_hair.unwrap_or(FacialHair::None).texto().into(),
        _ => String::new(),
    }
}

/// Troca uma peça (valor inválido não muda nada).
pub fn definir(a: &mut Aparencia, chave: &str, v: &str) {
    match chave {
        "skin" => a.skin = v.into(),
        "hair" => a.hair = v.into(),
        "hairStyle" => {
            if let Some(x) = HairStyle::do_texto(v) {
                a.hair_style = x;
            }
        }
        "eyes" => a.eyes = v.into(),
        "top" => a.top = v.into(),
        "topAccent" => a.top_accent = v.into(),
        "topStyle" => {
            if let Some(x) = TopStyle::do_texto(v) {
                a.top_style = x;
            }
        }
        "bottom" => a.bottom = v.into(),
        "bottomStyle" => a.bottom_style = BottomStyle::do_texto(v).or(a.bottom_style),
        "shoes" => a.shoes = v.into(),
        "accessory" => {
            if let Some(x) = Accessory::do_texto(v) {
                a.accessory = x;
            }
        }
        "accessoryColor" => a.accessory_color = v.into(),
        "facialHair" => a.facial_hair = FacialHair::do_texto(v).or(a.facial_hair),
        _ => {}
    }
}

fn uniq(lista: impl IntoIterator<Item = &'static str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in lista {
        if !out.iter().any(|x| x == c) {
            out.push(c.to_string());
        }
    }
    out
}

/// As opções de uma peça no editor, conforme a aparência atual (as cores da roupa dependem do estilo).
pub fn opcoes(a: &Aparencia, chave: &str) -> Vec<String> {
    let acentos = || uniq(LIGHT_ACCENTS.iter().copied().chain(TOP_COLORS.iter().copied()));
    match chave {
        "skin" => uniq(SKINS),
        "hair" => uniq(HAIR_NATURAL.iter().map(|(c, _)| *c).chain(HAIR_FUN.iter().copied())),
        "hairStyle" => HairStyle::TODOS.iter().map(|x| x.texto().to_string()).collect(),
        "eyes" => uniq(EYES),
        "top" => match a.top_style {
            TopStyle::ShirtTie => uniq(SHIRT_COLORS),
            TopStyle::Jacket => uniq(JACKET_COLORS),
            _ => uniq(TOP_COLORS),
        },
        "topAccent" => match a.top_style {
            TopStyle::ShirtTie => uniq(TIE_COLORS),
            _ => acentos(),
        },
        "topStyle" => TopStyle::TODOS.iter().map(|x| x.texto().to_string()).collect(),
        "bottom" => uniq(BOTTOMS.iter().map(|(c, _)| *c)),
        "bottomStyle" => BottomStyle::TODOS.iter().map(|x| x.texto().to_string()).collect(),
        "shoes" => uniq(SHOES.iter().map(|(c, _)| *c)),
        "accessory" => Accessory::TODOS.iter().map(|x| x.texto().to_string()).collect(),
        "accessoryColor" => uniq(acc_colors(a.accessory).iter().copied()),
        "facialHair" => FacialHair::TODOS.iter().map(|x| x.texto().to_string()).collect(),
        _ => Vec::new(),
    }
}

const ALTOS: [HairStyle; 4] = [HairStyle::Afro, HairStyle::Bun, HairStyle::Mohawk, HairStyle::Pigtails];
const CURTOS: [HairStyle; 2] = [HairStyle::Bald, HairStyle::Buzz];

/// Combinação que o sorteio evita (o editor desabilita a opção): o motivo, ou None se pode.
pub fn conflito(a: &Aparencia, chave: &str, v: &str) -> Option<&'static str> {
    if chave == "accessory" {
        if (v == "cap" || v == "beanie") && ALTOS.contains(&a.hair_style) {
            return Some(tr!("Não combina com este cabelo"));
        }
        if v == "bow" && CURTOS.contains(&a.hair_style) {
            return Some(tr!("Não combina com este cabelo"));
        }
    }
    if chave == "hairStyle" {
        let h = HairStyle::do_texto(v)?;
        if matches!(a.accessory, Accessory::Cap | Accessory::Beanie) && ALTOS.contains(&h) {
            return Some(tr!("Não combina com o boné ou o gorro"));
        }
        if a.accessory == Accessory::Bow && CURTOS.contains(&h) {
            return Some(tr!("Não combina com o laço"));
        }
    }
    None
}

/// Depois de trocar um estilo: cores que não existem na paleta nova caem na primeira dela.
pub fn ajustar(a: &mut Aparencia) {
    for chave in ["top", "topAccent", "accessoryColor"] {
        let lista = opcoes(a, chave);
        let atual = valor(a, chave);
        if !lista.contains(&atual)
            && let Some(p) = lista.first() {
                definir(a, chave, p);
            }
    }
}

/// As peças que diferem da aparência sorteada (o que vai em `parts`), na ordem de `PART_KEYS`.
pub fn pecas_mudadas(base: &Aparencia, editada: &Aparencia) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    for k in PART_KEYS {
        let v = valor(editada, k);
        if !v.is_empty() && v != valor(base, k) {
            out.insert(k.to_string(), serde_json::Value::String(v));
        }
    }
    out
}

/// Uma linha do editor: a peça, o rótulo (em português; `traducao::traduzir` ao mostrar) e se é cor (bolinhas) ou
/// estilo (botões com nome).
pub struct Linha {
    pub chave: &'static str,
    pub rotulo: &'static str,
    pub cor: bool,
}

/// Os grupos do editor, na ordem do app original.
pub const GRUPOS: &[(&str, &[Linha])] = &[
    (tm!("Pele"), &[Linha { chave: "skin", rotulo: tm!("Tom"), cor: true }]),
    (tm!("Cabelo"), &[Linha { chave: "hairStyle", rotulo: tm!("Estilo"), cor: false }, Linha { chave: "hair", rotulo: tm!("Cor"), cor: true }]),
    (tm!("Barba"), &[Linha { chave: "facialHair", rotulo: tm!("Estilo"), cor: false }]),
    (tm!("Olhos"), &[Linha { chave: "eyes", rotulo: tm!("Cor"), cor: true }]),
    (
        tm!("Parte de cima"),
        &[
            Linha { chave: "topStyle", rotulo: tm!("Estilo"), cor: false },
            Linha { chave: "top", rotulo: tm!("Cor"), cor: true },
            Linha { chave: "topAccent", rotulo: tm!("Detalhe"), cor: true },
        ],
    ),
    (tm!("Parte de baixo"), &[Linha { chave: "bottomStyle", rotulo: tm!("Estilo"), cor: false }, Linha { chave: "bottom", rotulo: tm!("Cor"), cor: true }]),
    (tm!("Sapatos"), &[Linha { chave: "shoes", rotulo: tm!("Cor"), cor: true }]),
    (tm!("Acessório"), &[Linha { chave: "accessory", rotulo: tm!("Tipo"), cor: false }, Linha { chave: "accessoryColor", rotulo: tm!("Cor"), cor: true }]),
];

/// Os grupos do editor quando os agentes são jogadores: sem o que o uniforme não usa (o estilo da roupa e a parte de
/// baixo) e com os nomes do uniforme. As chaves são as mesmas: as peças salvas valem nos dois estilos.
pub const GRUPOS_JOGADOR: &[(&str, &[Linha])] = &[
    (tm!("Pele"), &[Linha { chave: "skin", rotulo: tm!("Tom"), cor: true }]),
    (tm!("Cabelo"), &[Linha { chave: "hairStyle", rotulo: tm!("Estilo"), cor: false }, Linha { chave: "hair", rotulo: tm!("Cor"), cor: true }]),
    (tm!("Barba"), &[Linha { chave: "facialHair", rotulo: tm!("Estilo"), cor: false }]),
    (tm!("Olhos"), &[Linha { chave: "eyes", rotulo: tm!("Cor"), cor: true }]),
    (
        tm!("Camisa do time"),
        &[Linha { chave: "top", rotulo: tm!("Cor"), cor: true }, Linha { chave: "topAccent", rotulo: tm!("Número"), cor: true }],
    ),
    (tm!("Chuteiras"), &[Linha { chave: "shoes", rotulo: tm!("Cor"), cor: true }]),
    (tm!("Acessório"), &[Linha { chave: "accessory", rotulo: tm!("Tipo"), cor: false }, Linha { chave: "accessoryColor", rotulo: tm!("Cor"), cor: true }]),
];

/// As opções de uma peça no editor do jogador: como [`opcoes`], mas só os acessórios que aparecem com o boné do time.
pub fn opcoes_jogador(a: &Aparencia, chave: &str) -> Vec<String> {
    let mut v = opcoes(a, chave);
    if chave == "accessory" {
        v.retain(|x| matches!(Accessory::do_texto(x), Some(Accessory::None | Accessory::Glasses | Accessory::Sunglasses | Accessory::Earrings)));
    }
    v
}

/// A linha aparece com esta aparência? (sem acessório, não há cor de acessório para escolher)
pub fn linha_visivel(chave: &str, a: &Aparencia) -> bool {
    !(chave == "accessoryColor" && a.accessory == Accessory::None)
}

/// Rótulo de um estilo, no idioma da interface.
pub fn rotulo_estilo(chave: &str, v: &str) -> String {
    let r = match (chave, v) {
        ("hairStyle", "short") => tr!("Curto"),
        ("hairStyle", "buzz") => tr!("Raspado"),
        ("hairStyle", "spiky") => tr!("Espetado"),
        ("hairStyle", "side_part") => tr!("Repartido"),
        ("hairStyle", "curly") => tr!("Cacheado"),
        ("hairStyle", "afro") => tr!("Black power"),
        ("hairStyle", "bob") => tr!("Chanel"),
        ("hairStyle", "long") => tr!("Longo"),
        ("hairStyle", "ponytail") => tr!("Rabo de cavalo"),
        ("hairStyle", "bun") => tr!("Coque"),
        ("hairStyle", "pigtails") => tr!("Maria-chiquinha"),
        ("hairStyle", "mohawk") => tr!("Moicano"),
        ("hairStyle", "bald") => tr!("Careca"),
        ("hairStyle", "wavy") => tr!("Ondulado"),
        ("topStyle", "tshirt") => tr!("Camiseta"),
        ("topStyle", "hoodie") => tr!("Moletom"),
        ("topStyle", "shirt_tie") => tr!("Camisa e gravata"),
        ("topStyle", "sweater") => tr!("Suéter"),
        ("topStyle", "jacket") => tr!("Jaqueta"),
        ("topStyle", "blouse") => tr!("Blusa"),
        ("topStyle", "polo") => tr!("Polo"),
        ("bottomStyle", "pants") => tr!("Calça"),
        ("bottomStyle", "shorts") => tr!("Bermuda"),
        ("bottomStyle", "skirt") => tr!("Saia"),
        ("accessory", "none") => tr!("Nenhum"),
        ("accessory", "glasses") => tr!("Óculos"),
        ("accessory", "sunglasses") => tr!("Óculos escuros"),
        ("accessory", "headphones") => tr!("Fone"),
        ("accessory", "cap") => tr!("Boné"),
        ("accessory", "beanie") => tr!("Gorro"),
        ("accessory", "earrings") => tr!("Brincos"),
        ("accessory", "bow") => tr!("Laço"),
        ("facialHair", "none") => tr!("Sem barba"),
        ("facialHair", "stubble") => tr!("Por fazer"),
        ("facialHair", "beard") => tr!("Barba"),
        ("facialHair", "mustache") => tr!("Bigode"),
        ("facialHair", "goatee") => tr!("Cavanhaque"),
        _ => return v.to_string(),
    };
    r.to_string()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_vao_as_pecas_mudadas_e_a_cor_ajusta_ao_estilo() {
        let base = aparencia_da_semente(42, Some(Look::M), false, None);
        let mut e = base.clone();
        assert!(pecas_mudadas(&base, &e).is_empty());
        let (estilo, cores) = if base.top_style == TopStyle::ShirtTie { ("jacket", &JACKET_COLORS[..]) } else { ("shirt_tie", &SHIRT_COLORS[..]) };
        definir(&mut e, "topStyle", estilo);
        ajustar(&mut e);
        assert!(cores.contains(&e.top.as_str()));
        let p = pecas_mudadas(&base, &e);
        assert_eq!(p.get("topStyle").and_then(|v| v.as_str()), Some(estilo));
    }

    #[test]
    fn editor_do_jogador_usa_as_mesmas_pecas() {
        // as chaves do jogador existem no editor das pessoas (o JSON salvo vale nos dois)
        let todas: Vec<&str> = GRUPOS.iter().flat_map(|(_, l)| l.iter().map(|l| l.chave)).collect();
        assert!(GRUPOS_JOGADOR.iter().flat_map(|(_, l)| l.iter()).all(|l| todas.contains(&l.chave)));
        let a = aparencia_da_semente(3, Some(Look::F), false, None);
        let acess = opcoes_jogador(&a, "accessory");
        assert!(acess.contains(&"glasses".to_string()) && !acess.contains(&"cap".to_string()));
        assert_eq!(opcoes_jogador(&a, "skin"), opcoes(&a, "skin"));
    }

    #[test]
    fn bone_nao_combina_com_cabelo_alto() {
        let mut a = aparencia_da_semente(7, Some(Look::F), false, None);
        a.hair_style = HairStyle::Afro;
        assert!(conflito(&a, "accessory", "cap").is_some());
        assert!(conflito(&a, "accessory", "glasses").is_none());
    }
}
