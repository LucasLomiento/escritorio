//! OBJ (Wavefront): só `v` e `f` (polígonos viram leque de triângulos; índices negativos contam do fim). Materiais
//! (`.mtl`) ficam de fora: a cor é a padrão.

use crate::{Malha, MAX_TRIANGULOS};
use std::io::BufRead;

pub fn ler<R: BufRead>(mut r: R) -> Result<Malha, String> {
    let mut m = Malha::default();
    let mut linha = Vec::new();
    let mut face: Vec<u32> = Vec::with_capacity(8);
    loop {
        linha.clear();
        if r.read_until(b'\n', &mut linha).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let l = String::from_utf8_lossy(&linha);
        let mut it = l.split_ascii_whitespace();
        match it.next() {
            Some("v") => {
                let v: Vec<f32> = it.take(3).filter_map(|s| s.parse().ok()).collect();
                if v.len() != 3 {
                    return Err(format!("vértice inválido no OBJ: {}", l.trim()));
                }
                m.vertices.push([v[0], v[1], v[2]]);
            }
            Some("f") => {
                face.clear();
                let n = m.vertices.len() as i64;
                for tok in it {
                    // "i", "i/t", "i/t/n" ou "i//n": vale o primeiro número
                    let i: i64 = tok.split('/').next().and_then(|s| s.parse().ok()).ok_or_else(|| format!("face inválida no OBJ: {}", l.trim()))?;
                    let i = if i < 0 { n + i } else { i - 1 };
                    if i < 0 || i >= n {
                        return Err(format!("face aponta para vértice que não existe: {}", l.trim()));
                    }
                    face.push(i as u32);
                }
                for k in 1..face.len().saturating_sub(1) {
                    m.triangulos.push([face[0], face[k], face[k + 1]]);
                }
                if m.triangulos.len() >= MAX_TRIANGULOS {
                    m.aviso = Some(format!("O arquivo passa de {MAX_TRIANGULOS} triângulos: mostrando só esses."));
                    break;
                }
            }
            _ => {}
        }
    }
    Ok(m)
}
