//! STL: binário (80 bytes de cabeçalho, o número de triângulos e 50 bytes por triângulo) ou ASCII
//! (`solid … facet … vertex x y z … endsolid`). Sem unidade no arquivo: fica em milímetros, como os fatiadores fazem.
//!
//! Cor por triângulo no binário (os 2 bytes de "atributo" do fim de cada registro), nos dois jeitos que existem:
//! - VisCAM/SolidView: bit 15 ligado = cor válida; RGB 5-5-5 com o azul nos bits baixos (0–4) e o vermelho em 10–14;
//! - Materialise Magics: o cabeçalho tem `COLOR=` (e às vezes `MATERIAL=`) com a cor do objeto em RGBA; bit 15
//!   desligado = o triângulo tem cor própria, com o vermelho nos bits baixos; ligado = a cor do objeto.

use crate::{Contador, Malha, Progresso, MAX_TRIANGULOS, SEM_COR};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

pub fn ler<R: Read + Seek>(mut r: R, p: &Progresso) -> Result<Malha, String> {
    let tam = r.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    r.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    p.somar_total(tam);
    let mut ini = [0u8; 84];
    let n_ini = ler_ate(&mut r, &mut ini).map_err(|e| e.to_string())?;
    r.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let n_bin = (n_ini == 84).then(|| u32::from_le_bytes([ini[80], ini[81], ini[82], ini[83]]) as u64);
    // o tamanho bate com o número de triângulos: é binário, mesmo que o cabeçalho comece com "solid" (muitos começam)
    let binario = n_bin.is_some_and(|n| 84 + n * 50 == tam);
    let ascii = ini[..n_ini].trim_ascii_start().starts_with(b"solid");
    let r = BufReader::with_capacity(1 << 16, Contador::novo(r, p));
    if binario || !ascii {
        ler_binario(r, n_bin.unwrap_or(0), tam)
    } else {
        ler_ascii(r)
    }
}

fn ler_ate<R: Read>(r: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

fn ler_binario<R: Read>(mut r: R, n: u64, tam: u64) -> Result<Malha, String> {
    if tam < 84 {
        return Err(tr!("STL curto demais").into());
    }
    // o número do cabeçalho às vezes mente: vale o que cabe no arquivo
    let cabem = (tam - 84) / 50;
    let n = if n == 0 || n > cabem { cabem } else { n };
    let mut m = Malha::default();
    let lim = (n as usize).min(MAX_TRIANGULOS);
    if (n as usize) > MAX_TRIANGULOS {
        m.aviso = Some(trf!("O arquivo tem {n} triângulos: mostrando os primeiros {max}.", n = traducao::milhar(n), max = traducao::milhar(MAX_TRIANGULOS as u64)));
    }
    m.vertices.reserve(lim * 3);
    m.triangulos.reserve(lim);
    let mut cab = [0u8; 84];
    r.read_exact(&mut cab).map_err(|e| e.to_string())?;
    let magics = cor_magics(&cab[..80]);
    let mut attrs: Vec<u16> = Vec::with_capacity(lim);
    let mut reg = [0u8; 50];
    for i in 0..lim {
        r.read_exact(&mut reg).map_err(|e| e.to_string())?;
        attrs.push(u16::from_le_bytes([reg[48], reg[49]]));
        let f = |o: usize| f32::from_le_bytes([reg[o], reg[o + 1], reg[o + 2], reg[o + 3]]);
        // a normal do arquivo (12 bytes) é ignorada: muitos programas gravam zero; o desenho recalcula
        for k in 0..3 {
            let o = 12 + k * 12;
            m.vertices.push([f(o), f(o + 4), f(o + 8)]);
        }
        let b = (i * 3) as u32;
        m.triangulos.push([b, b + 1, b + 2]);
    }
    aplicar_cores(&mut m, &attrs, magics);
    Ok(m)
}

/// O formato Magics: a cor do objeto do cabeçalho (`COLOR=` e, sem ele, a difusa do `MATERIAL=`). `Some(None)`: é
/// Magics, mas a cor do objeto não veio.
fn cor_magics(cab: &[u8]) -> Option<Option<[u8; 3]>> {
    let achar = |chave: &[u8]| cab.windows(chave.len()).position(|w| w == chave).map(|i| i + chave.len());
    let rgb = |i: usize| cab.get(i..i + 3).map(|c| [c[0], c[1], c[2]]);
    let cor = achar(b"COLOR=")?;
    Some(rgb(cor).or_else(|| achar(b"MATERIAL=").and_then(rgb)))
}

/// 5 bits (0–31) para 8 (0–255).
fn canal(v: u16) -> u8 {
    let v = (v & 31) as u8;
    (v << 3) | (v >> 2)
}

/// Põe a cor na paleta sem procurar (quem chama guarda o índice; são no máximo 2¹⁵ cores).
fn nova_cor(m: &mut Malha, c: [u8; 3]) -> u16 {
    m.cores.push(c);
    (m.cores.len() - 1) as u16
}

/// As cores dos atributos (`attrs`, um por triângulo). Sem nenhuma cor válida, a malha fica sem cor.
fn aplicar_cores(m: &mut Malha, attrs: &[u16], magics: Option<Option<[u8; 3]>>) {
    let mut cache: HashMap<u16, u16> = HashMap::new();
    let mut cor_tri = Vec::with_capacity(attrs.len());
    match magics {
        Some(objeto) => {
            // arquivo do Magics com todos os atributos zerados: só a cor do objeto (zero seria preto em tudo)
            let proprias = attrs.iter().any(|&a| a != 0);
            let obj = objeto.map(|c| m.indice_cor(c)).unwrap_or(SEM_COR);
            for &a in attrs {
                let c = if !proprias || a & 0x8000 != 0 {
                    obj
                } else {
                    *cache.entry(a).or_insert_with(|| nova_cor(m, [canal(a), canal(a >> 5), canal(a >> 10)]))
                };
                cor_tri.push(c);
            }
        }
        None => {
            if !attrs.iter().any(|&a| a & 0x8000 != 0) {
                return;
            }
            for &a in attrs {
                let c = if a & 0x8000 == 0 {
                    SEM_COR
                } else {
                    *cache.entry(a).or_insert_with(|| nova_cor(m, [canal(a >> 10), canal(a >> 5), canal(a)]))
                };
                cor_tri.push(c);
            }
        }
    }
    if cor_tri.iter().any(|&c| c != SEM_COR) {
        m.cor_tri = cor_tri;
    }
}

fn ler_ascii<R: BufRead>(mut r: R) -> Result<Malha, String> {
    let mut m = Malha::default();
    let mut linha = Vec::new();
    let mut soltos = 0usize;
    loop {
        linha.clear();
        if r.read_until(b'\n', &mut linha).map_err(|e| e.to_string())? == 0 {
            break;
        }
        // linha que não é UTF-8 (comentário de algum programa) não atrapalha
        let l = String::from_utf8_lossy(&linha);
        let mut it = l.split_ascii_whitespace();
        if it.next() != Some("vertex") {
            continue;
        }
        let v: Vec<f32> = it.take(3).filter_map(|s| s.parse().ok()).collect();
        if v.len() != 3 {
            return Err(trf!("vértice inválido no STL: {linha}", linha = l.trim()));
        }
        m.vertices.push([v[0], v[1], v[2]]);
        soltos += 1;
        if soltos == 3 {
            soltos = 0;
            let b = m.vertices.len() as u32 - 3;
            m.triangulos.push([b, b + 1, b + 2]);
            if m.triangulos.len() >= MAX_TRIANGULOS {
                m.aviso = Some(trf!("O arquivo passa de {max} triângulos: mostrando só esses.", max = traducao::milhar(MAX_TRIANGULOS as u64)));
                break;
            }
        }
    }
    m.vertices.truncate(m.triangulos.len() * 3);
    Ok(m)
}

