//! A paleta do `pixelizar_imagem`: ler de um arquivo (`.gpl` do GIMP, `.hex` com uma cor por linha, ou uma imagem cujas
//! cores formam a paleta) ou de uma lista `#rrggbb`; reduzir as cores a N (corte pela mediana e uns passos de k-means,
//! sempre com o mesmo resultado para a mesma imagem); trocar cada pixel pela cor mais próxima da paleta.

use std::collections::BTreeMap;
use std::path::Path;

use image::RgbaImage;

/// Uma cor sem transparência.
pub type Rgb = [u8; 3];

/// O máximo de cores de uma paleta (de arquivo, da lista ou do `colors`).
pub const MAX_CORES: usize = 256;

/// `#rrggbb`.
pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Uma cor de `#rrggbb`, `rrggbb` ou `#rgb` (outra coisa: `None`).
pub fn ler_hex(s: &str) -> Option<Rgb> {
    let t = s.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    if !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let canal = |i: usize, n: usize| u8::from_str_radix(&t[i..i + n], 16).ok();
    match t.len() {
        6 => Some([canal(0, 2)?, canal(2, 2)?, canal(4, 2)?]),
        3 => Some([canal(0, 1)? * 17, canal(1, 1)? * 17, canal(2, 1)? * 17]),
        _ => None,
    }
}

/// Tira as repetidas, mantendo a ordem.
fn sem_repetir(v: Vec<Rgb>) -> Vec<Rgb> {
    let mut vistas = std::collections::HashSet::new();
    v.into_iter().filter(|c| vistas.insert(*c)).collect()
}

fn conferir(v: Vec<Rgb>, origem: &str) -> Result<Vec<Rgb>, String> {
    let v = sem_repetir(v);
    if v.is_empty() {
        return Err(trf!("a paleta {origem} não tem nenhuma cor", origem));
    }
    if v.len() > MAX_CORES {
        return Err(trf!("a paleta {origem} tem {n} cores; o máximo é {max}", origem, n = v.len(), max = MAX_CORES));
    }
    Ok(v)
}

/// Uma paleta do GIMP (`.gpl`): o cabeçalho `GIMP Palette`, `Name:`/`Columns:`, comentários `#` e uma cor por linha
/// (`R G B nome`).
pub fn ler_gpl(texto: &str) -> Vec<Rgb> {
    texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.contains(':') && !l.eq_ignore_ascii_case("GIMP Palette"))
        .filter_map(|l| {
            let mut n = l.split_whitespace().map(|x| x.parse::<u8>());
            Some([n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?])
        })
        .collect()
}

/// Uma cor por linha: `rrggbb` ou `#rrggbb` (o `.hex` do Lospec); `aarrggbb` (o `.txt` do Paint.NET) vale sem o alfa;
/// linhas com `;` ou `//` são comentários.
pub fn ler_linhas_hex(texto: &str) -> Vec<Rgb> {
    texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with(';') && !l.starts_with("//"))
        .filter_map(|l| {
            let t = l.strip_prefix('#').unwrap_or(l);
            if t.len() == 8 && t.chars().all(|c| c.is_ascii_hexdigit()) { ler_hex(&t[2..]) } else { ler_hex(t) }
        })
        .collect()
}

/// As cores (opacas) de uma imagem, na ordem em que aparecem.
pub fn da_imagem(img: &RgbaImage) -> Vec<Rgb> {
    let mut vistas = std::collections::HashSet::new();
    let mut v = Vec::new();
    for p in img.pixels() {
        if p[3] >= 128 && vistas.insert([p[0], p[1], p[2]]) {
            v.push([p[0], p[1], p[2]]);
            if v.len() > MAX_CORES {
                break;
            }
        }
    }
    v
}

/// A paleta de um arquivo: `.gpl`, `.hex`/`.txt`, ou uma imagem (as cores dela).
pub fn do_arquivo(caminho: &Path, max_pixels: u64) -> Result<Vec<Rgb>, String> {
    let nome = caminho.display().to_string();
    if !caminho.is_file() {
        return Err(trf!("não achei a paleta {caminho}", caminho = nome));
    }
    let ext = caminho.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let cores = match ext.as_str() {
        "gpl" | "hex" | "txt" => {
            let texto = std::fs::read_to_string(caminho).map_err(|e| trf!("não consegui ler a paleta {caminho}: {e}", caminho = nome, e))?;
            if ext == "gpl" { ler_gpl(&texto) } else { ler_linhas_hex(&texto) }
        }
        _ => da_imagem(&super::abrir(caminho, max_pixels)?),
    };
    conferir(cores, &nome)
}

/// A paleta de uma lista (`["#112233", "#445566"]`, ou um texto com as cores separadas por vírgula ou espaço).
pub fn da_lista(itens: &[&str]) -> Result<Vec<Rgb>, String> {
    let mut v = Vec::new();
    for i in itens.iter().flat_map(|i| i.split([',', ' ', ';'])).filter(|i| !i.trim().is_empty()) {
        v.push(ler_hex(i).ok_or_else(|| trf!("cor inválida na paleta: {cor} (use #rrggbb)", cor = i.trim()))?);
    }
    conferir(v, "inline")
}

/// A distância entre duas cores: o RGB com pesos que seguem a média do vermelho (a "redmean"), uma aproximação barata
/// de como o olho vê.
pub fn distancia(a: Rgb, b: Rgb) -> u32 {
    let rm = (a[0] as i32 + b[0] as i32) / 2;
    let (dr, dg, db) = (a[0] as i32 - b[0] as i32, a[1] as i32 - b[1] as i32, a[2] as i32 - b[2] as i32);
    (((512 + rm) * dr * dr) >> 8) as u32 + (4 * dg * dg) as u32 + (((767 - rm) * db * db) >> 8) as u32
}

/// A cor da paleta mais perto (no empate, a primeira).
pub fn mais_perto(paleta: &[Rgb], c: Rgb) -> Rgb {
    let mut melhor = (u32::MAX, c);
    for &p in paleta {
        let d = distancia(p, c);
        if d < melhor.0 {
            melhor = (d, p);
        }
    }
    melhor.1
}

/// Troca cada pixel opaco pela cor mais perto da paleta.
pub fn aplicar(img: &mut RgbaImage, paleta: &[Rgb]) {
    let mut memo: std::collections::HashMap<Rgb, Rgb> = std::collections::HashMap::new();
    for p in img.pixels_mut() {
        if p[3] == 0 {
            continue;
        }
        let c = [p[0], p[1], p[2]];
        let n = *memo.entry(c).or_insert_with(|| mais_perto(paleta, c));
        p[0] = n[0];
        p[1] = n[1];
        p[2] = n[2];
    }
}

/// As cores opacas da imagem e quantas vezes cada uma aparece (em ordem de cor: o resultado não depende da ordem dos
/// pixels).
pub fn histograma(img: &RgbaImage) -> BTreeMap<Rgb, u32> {
    let mut h = BTreeMap::new();
    for p in img.pixels().filter(|p| p[3] != 0) {
        *h.entry([p[0], p[1], p[2]]).or_insert(0) += 1;
    }
    h
}

fn media(itens: &[(Rgb, u32)]) -> Rgb {
    let total: u64 = itens.iter().map(|(_, n)| *n as u64).sum::<u64>().max(1);
    let canal = |k: usize| ((itens.iter().map(|(c, n)| c[k] as u64 * *n as u64).sum::<u64>() + total / 2) / total) as u8;
    [canal(0), canal(1), canal(2)]
}

/// Reduz as cores a `n`: corte pela mediana (a caixa de cores com o canal mais espalhado se divide na mediana da
/// população) e depois 4 passos de k-means. Determinístico. Com `n` ou menos cores, elas mesmas.
pub fn quantizar(hist: &BTreeMap<Rgb, u32>, n: usize) -> Vec<Rgb> {
    let n = n.clamp(1, MAX_CORES);
    let itens: Vec<(Rgb, u32)> = hist.iter().map(|(c, k)| (*c, *k)).collect();
    if itens.len() <= n {
        let mut v: Vec<Rgb> = itens.iter().map(|(c, _)| *c).collect();
        ordenar(&mut v);
        return v;
    }
    let mut caixas: Vec<Vec<(Rgb, u32)>> = vec![itens.clone()];
    while caixas.len() < n {
        // a caixa com o canal mais espalhado (no empate, a primeira)
        let mut escolha: Option<(usize, usize, u8)> = None;
        for (i, cx) in caixas.iter().enumerate() {
            if cx.len() < 2 {
                continue;
            }
            for k in 0..3 {
                let (min, max) = cx.iter().fold((255u8, 0u8), |(a, b), (c, _)| (a.min(c[k]), b.max(c[k])));
                let faixa = max - min;
                if escolha.is_none_or(|(_, _, f)| faixa > f) {
                    escolha = Some((i, k, faixa));
                }
            }
        }
        let Some((i, k, _)) = escolha else { break };
        let mut cx = caixas.swap_remove(i);
        cx.sort_by_key(|(c, _)| (c[k], *c));
        let total: u64 = cx.iter().map(|(_, q)| *q as u64).sum();
        let mut acc = 0u64;
        let mut corte = 1;
        for (j, (_, q)) in cx.iter().enumerate() {
            acc += *q as u64;
            if acc * 2 >= total {
                corte = j + 1;
                break;
            }
        }
        let corte = corte.clamp(1, cx.len() - 1);
        let resto = cx.split_off(corte);
        caixas.insert(i.min(caixas.len()), cx);
        caixas.push(resto);
    }
    let mut paleta: Vec<Rgb> = caixas.iter().map(|c| media(c)).collect();
    // k-means: cada cor vai para a mais perto; cada cor da paleta vira a média do seu grupo (vazio: fica como está)
    for _ in 0..4 {
        let mut grupos: Vec<Vec<(Rgb, u32)>> = vec![Vec::new(); paleta.len()];
        for (c, q) in &itens {
            let mut melhor = (u32::MAX, 0);
            for (j, p) in paleta.iter().enumerate() {
                let d = distancia(*p, *c);
                if d < melhor.0 {
                    melhor = (d, j);
                }
            }
            grupos[melhor.1].push((*c, *q));
        }
        for (p, g) in paleta.iter_mut().zip(&grupos) {
            if !g.is_empty() {
                *p = media(g);
            }
        }
    }
    let mut paleta = sem_repetir(paleta);
    ordenar(&mut paleta);
    paleta
}

/// Do mais escuro ao mais claro (e pela cor, no empate).
fn ordenar(v: &mut [Rgb]) {
    v.sort_by_key(|c| (c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114, *c));
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_hex_gpl_e_linhas() {
        assert_eq!(ler_hex("#ff0080"), Some([255, 0, 128]));
        assert_eq!(ler_hex("00FF00"), Some([0, 255, 0]));
        assert_eq!(ler_hex("#f0a"), Some([255, 0, 170]));
        assert_eq!(ler_hex("#12345"), None);
        assert_eq!(ler_hex("verde"), None);
        assert_eq!(hex([1, 2, 255]), "#0102ff");
        let gpl = "GIMP Palette\nName: Teste\nColumns: 4\n# comentário\n  0   0   0\tPreto\n255 255 255 Branco\n255 0 0\n";
        assert_eq!(ler_gpl(gpl), [[0, 0, 0], [255, 255, 255], [255, 0, 0]]);
        let linhas = "; paint.net\nFF112233\n#445566\n778899\n\nbobagem\n";
        assert_eq!(ler_linhas_hex(linhas), [[0x11, 0x22, 0x33], [0x44, 0x55, 0x66], [0x77, 0x88, 0x99]]);
        assert_eq!(da_lista(&["#000000", "#ffffff,#ff0000", "#000000"]).unwrap(), [[0, 0, 0], [255, 255, 255], [255, 0, 0]]);
        assert!(da_lista(&["#00000g"]).is_err());
        assert!(da_lista(&[]).is_err());
    }

    #[test]
    fn paleta_de_arquivo_gpl_hex_e_png() {
        let dir = tempfile::tempdir().unwrap();
        let gpl = dir.path().join("p.gpl");
        std::fs::write(&gpl, "GIMP Palette\n10 20 30 a\n40 50 60 b\n").unwrap();
        assert_eq!(do_arquivo(&gpl, 1_000_000).unwrap(), [[10, 20, 30], [40, 50, 60]]);
        let hexa = dir.path().join("p.hex");
        std::fs::write(&hexa, "0a141e\n283c50\n").unwrap();
        assert_eq!(do_arquivo(&hexa, 1_000_000).unwrap(), [[10, 20, 30], [40, 60, 80]]);
        let png = dir.path().join("p.png");
        let mut img = RgbaImage::from_pixel(4, 2, image::Rgba([1, 2, 3, 255]));
        img.put_pixel(3, 1, image::Rgba([9, 9, 9, 255]));
        img.put_pixel(2, 1, image::Rgba([7, 7, 7, 0]));
        img.save(&png).unwrap();
        assert_eq!(do_arquivo(&png, 1_000_000).unwrap(), [[1, 2, 3], [9, 9, 9]]);
        assert!(do_arquivo(&dir.path().join("nada.gpl"), 1_000_000).is_err());
        let vazio = dir.path().join("v.hex");
        std::fs::write(&vazio, "nada aqui\n").unwrap();
        assert!(do_arquivo(&vazio, 1_000_000).is_err());
    }

    #[test]
    fn mapeia_para_a_mais_perto() {
        let paleta = [[0, 0, 0], [255, 255, 255], [200, 30, 30]];
        assert_eq!(mais_perto(&paleta, [20, 10, 10]), [0, 0, 0]);
        assert_eq!(mais_perto(&paleta, [240, 250, 230]), [255, 255, 255]);
        assert_eq!(mais_perto(&paleta, [180, 60, 40]), [200, 30, 30]);
        let mut img = RgbaImage::from_pixel(2, 1, image::Rgba([230, 230, 230, 255]));
        img.put_pixel(1, 0, image::Rgba([230, 230, 230, 0]));
        aplicar(&mut img, &paleta);
        assert_eq!(img.get_pixel(0, 0).0, [255, 255, 255, 255]);
        // o transparente fica como está
        assert_eq!(img.get_pixel(1, 0).0, [230, 230, 230, 0]);
    }

    #[test]
    fn quantizar_e_deterministico_e_acha_os_grupos() {
        // três grupos de cores parecidas: três cores, perto do centro de cada grupo
        let mut h = BTreeMap::new();
        for d in 0..6u8 {
            h.insert([10 + d, 10, 10], 5);
            h.insert([200, 20 + d, 20], 3);
            h.insert([30, 30, 220 - d], 4);
        }
        let a = quantizar(&h, 3);
        assert_eq!(a.len(), 3);
        assert_eq!(a, quantizar(&h, 3));
        for alvo in [[12, 10, 10], [200, 22, 20], [30, 30, 217]] {
            let p = mais_perto(&a, alvo);
            assert!(distancia(p, alvo) < 200, "{alvo:?} → {p:?} em {a:?}");
        }
        // com menos cores que o pedido, as próprias
        let mut poucas = BTreeMap::new();
        poucas.insert([255, 255, 255], 1);
        poucas.insert([0, 0, 0], 9);
        assert_eq!(quantizar(&poucas, 8), [[0, 0, 0], [255, 255, 255]]);
        // a ordem de entrada não muda nada (o histograma é ordenado)
        let mut img = RgbaImage::new(18, 1);
        for (i, (c, _)) in h.iter().rev().enumerate() {
            img.put_pixel(i as u32, 0, image::Rgba([c[0], c[1], c[2], 255]));
        }
        assert_eq!(quantizar(&histograma(&img), 2), quantizar(&histograma(&img), 2));
    }
}
