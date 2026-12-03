//! STL: binário (80 bytes de cabeçalho, o número de triângulos e 50 bytes por triângulo) ou ASCII
//! (`solid … facet … vertex x y z … endsolid`). Sem unidade no arquivo: fica em milímetros, como os fatiadores fazem.

use crate::{Contador, Malha, Progresso, MAX_TRIANGULOS};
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
        return Err("STL curto demais".into());
    }
    // o número do cabeçalho às vezes mente: vale o que cabe no arquivo
    let cabem = (tam - 84) / 50;
    let n = if n == 0 || n > cabem { cabem } else { n };
    let mut m = Malha::default();
    let lim = (n as usize).min(MAX_TRIANGULOS);
    if (n as usize) > MAX_TRIANGULOS {
        m.aviso = Some(format!("O arquivo tem {n} triângulos: mostrando os primeiros {MAX_TRIANGULOS}."));
    }
    m.vertices.reserve(lim * 3);
    m.triangulos.reserve(lim);
    let mut cab = [0u8; 84];
    r.read_exact(&mut cab).map_err(|e| e.to_string())?;
    let mut reg = [0u8; 50];
    for i in 0..lim {
        r.read_exact(&mut reg).map_err(|e| e.to_string())?;
        let f = |o: usize| f32::from_le_bytes([reg[o], reg[o + 1], reg[o + 2], reg[o + 3]]);
        // a normal do arquivo (12 bytes) é ignorada: muitos programas gravam zero; o desenho recalcula
        for k in 0..3 {
            let o = 12 + k * 12;
            m.vertices.push([f(o), f(o + 4), f(o + 8)]);
        }
        let b = (i * 3) as u32;
        m.triangulos.push([b, b + 1, b + 2]);
    }
    Ok(m)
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
            return Err(format!("vértice inválido no STL: {}", l.trim()));
        }
        m.vertices.push([v[0], v[1], v[2]]);
        soltos += 1;
        if soltos == 3 {
            soltos = 0;
            let b = m.vertices.len() as u32 - 3;
            m.triangulos.push([b, b + 1, b + 2]);
            if m.triangulos.len() >= MAX_TRIANGULOS {
                m.aviso = Some(format!("O arquivo passa de {MAX_TRIANGULOS} triângulos: mostrando só esses."));
                break;
            }
        }
    }
    m.vertices.truncate(m.triangulos.len() * 3);
    Ok(m)
}

