//! OBJ (Wavefront): `v` e `f` (polígonos viram leque de triângulos; índices negativos contam do fim) e as cores:
//! os materiais (`mtllib` + `usemtl`, a cor difusa `Kd` do `.mtl`, que fica junto do `.obj`) e a cor por vértice
//! (`v x y z r g b`, como o MeshLab grava), que vale mais que o material. Texturas (`map_Kd`) ficam de fora: vale o `Kd`.

use crate::{Malha, MAX_TRIANGULOS, SEM_COR};
use std::collections::HashMap;
use std::io::BufRead;

/// O `.mtl`: a cor difusa (`Kd`, de 0 a 1) de cada material (`newmtl`).
pub fn ler_mtl(dados: &[u8]) -> HashMap<String, [u8; 3]> {
    let mut cores = HashMap::new();
    let mut atual: Option<String> = None;
    for l in String::from_utf8_lossy(dados).lines() {
        let l = l.trim();
        let (cmd, resto) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
        match cmd {
            "newmtl" => atual = Some(resto.trim().to_string()),
            "Kd" => {
                let v: Vec<f32> = resto.split_ascii_whitespace().take(3).filter_map(|s| s.parse().ok()).collect();
                if let (Some(nome), [r, g, b]) = (&atual, v.as_slice()) {
                    let c = |x: f32| (x.clamp(0., 1.) * 255. + 0.5) as u8;
                    cores.insert(nome.clone(), [c(*r), c(*g), c(*b)]);
                }
            }
            _ => {}
        }
    }
    cores
}

/// `abrir_mtl` dá o conteúdo de um arquivo citado no `mtllib` (o caminho como está no OBJ).
pub fn ler<R: BufRead>(mut r: R, abrir_mtl: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Malha, String> {
    let mut m = Malha::default();
    let mut linha = Vec::new();
    let mut face: Vec<u32> = Vec::with_capacity(8);
    let mut materiais: HashMap<String, [u8; 3]> = HashMap::new();
    // a cor de cada vértice (vazio enquanto nenhum tem)
    let mut cor_v: Vec<[u8; 3]> = Vec::new();
    let mut com_cor_v = false;
    let mut cor_atual = SEM_COR;
    let mut cor_tri: Vec<u16> = Vec::new();
    let mut idx: HashMap<[u8; 3], u16> = HashMap::new();
    let mut indice = |m: &mut Malha, c: [u8; 3]| -> u16 {
        *idx.entry(c).or_insert_with(|| {
            if m.cores.len() >= SEM_COR as usize - 1 {
                return SEM_COR;
            }
            m.cores.push(c);
            (m.cores.len() - 1) as u16
        })
    };
    loop {
        linha.clear();
        if r.read_until(b'\n', &mut linha).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let l = String::from_utf8_lossy(&linha);
        let mut it = l.split_ascii_whitespace();
        match it.next() {
            Some("v") => {
                let v: Vec<f32> = it.take(6).filter_map(|s| s.parse().ok()).collect();
                if v.len() < 3 {
                    return Err(trf!("vértice inválido no OBJ: {linha}", linha = l.trim()));
                }
                m.vertices.push([v[0], v[1], v[2]]);
                if v.len() == 6 {
                    if !com_cor_v {
                        com_cor_v = true;
                        cor_v.resize(m.vertices.len() - 1, [0; 3]);
                    }
                    // de 0 a 1 (o comum) ou de 0 a 255
                    let k = if v[3..].iter().any(|x| *x > 1.) { 1. } else { 255. };
                    let c = |x: f32| (x * k).clamp(0., 255.).round() as u8;
                    cor_v.push([c(v[3]), c(v[4]), c(v[5])]);
                } else if com_cor_v {
                    cor_v.push([0; 3]);
                }
            }
            Some("mtllib") => {
                // o nome pode ter espaço: vale o resto da linha
                let nome = l.trim().strip_prefix("mtllib").unwrap_or("").trim();
                // mais de um arquivo separado por espaço, ou um só com espaço no nome
                match abrir_mtl(nome) {
                    Some(d) => materiais.extend(ler_mtl(&d)),
                    None => {
                        for d in nome.split_ascii_whitespace().filter_map(abrir_mtl) {
                            materiais.extend(ler_mtl(&d));
                        }
                    }
                }
            }
            Some("usemtl") => {
                let nome = l.trim().strip_prefix("usemtl").unwrap_or("").trim();
                cor_atual = match materiais.get(nome) {
                    Some(&c) => indice(&mut m, c),
                    None => SEM_COR,
                };
            }
            Some("f") => {
                face.clear();
                let n = m.vertices.len() as i64;
                for tok in it {
                    // "i", "i/t", "i/t/n" ou "i//n": vale o primeiro número
                    let i: i64 = tok.split('/').next().and_then(|s| s.parse().ok()).ok_or_else(|| trf!("face inválida no OBJ: {linha}", linha = l.trim()))?;
                    let i = if i < 0 { n + i } else { i - 1 };
                    if i < 0 || i >= n {
                        return Err(trf!("face aponta para vértice que não existe: {linha}", linha = l.trim()));
                    }
                    face.push(i as u32);
                }
                for k in 1..face.len().saturating_sub(1) {
                    let t = [face[0], face[k], face[k + 1]];
                    m.triangulos.push(t);
                    let cor = if com_cor_v {
                        // a média dos três vértices
                        let s = t.iter().fold([0u32; 3], |s, &i| {
                            let c = cor_v[i as usize];
                            [s[0] + c[0] as u32, s[1] + c[1] as u32, s[2] + c[2] as u32]
                        });
                        // 5 bits por canal: a paleta não passa de 2¹⁵ cores
                        let q = |x: u32| {
                            let x = (x / 3) as u8 & 0xF8;
                            x | x >> 5
                        };
                        indice(&mut m, [q(s[0]), q(s[1]), q(s[2])])
                    } else {
                        cor_atual
                    };
                    cor_tri.push(cor);
                }
                if m.triangulos.len() >= MAX_TRIANGULOS {
                    m.aviso = Some(trf!("O arquivo passa de {max} triângulos: mostrando só esses.", max = traducao::milhar(MAX_TRIANGULOS as u64)));
                    break;
                }
            }
            _ => {}
        }
    }
    if cor_tri.iter().any(|&c| c != SEM_COR) {
        m.cor_tri = cor_tri;
    }
    Ok(m)
}
