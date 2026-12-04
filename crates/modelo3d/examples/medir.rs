//! Mede a leitura e o desenho de um arquivo 3D e grava a imagem (BMP) para conferir.
//! `cargo run -p modelo3d --release --example medir -- modelo.3mf [saida.bmp] [largura] [altura] [arestas]`
//! Com `PLACA=n` no ambiente, desenha só a placa n (projetos do Bambu/Orca com várias).

use modelo3d::{carregar, desenhar, Camera, Opcoes, Progresso, VistaPadrao};
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let Some(arq) = a.get(1) else {
        eprintln!("uso: medir <arquivo> [saida.bmp] [largura] [altura] [arestas]");
        return;
    };
    let (w, h) = (a.get(3).and_then(|s| s.parse().ok()).unwrap_or(1600u32), a.get(4).and_then(|s| s.parse().ok()).unwrap_or(1000u32));
    let t = Instant::now();
    let m = match carregar(std::path::Path::new(arq), &Progresso::default()) {
        Ok(m) => m,
        Err(e) => return eprintln!("erro: {e}"),
    };
    for p in &m.placas {
        println!("placa {} {:?}: {} triângulos, origem {:?}", p.numero, p.nome, p.triangulos.len(), p.origem);
    }
    let m = match std::env::var("PLACA").ok().and_then(|n| n.parse::<usize>().ok()) {
        Some(n) => m.so_placa(n.saturating_sub(1)).expect("não há essa placa"),
        None => m,
    };
    let caixa = m.caixa().unwrap();
    println!("leitura: {:.0} ms, {} triângulos, {} vértices, {} cores, caixa {:?}, aviso {:?}", t.elapsed().as_secs_f64() * 1e3, m.triangulos.len(), m.vertices.len(), m.cores.len(), caixa.tamanho(), m.aviso);
    let cam = Camera::enquadrar_malha(&m, &caixa, VistaPadrao::Iso);
    let op = Opcoes { arestas: a.get(5).is_some(), fundo: [40, 42, 48, 255], ..Opcoes::default() };
    let mut q = None;
    for (ww, hh) in [(w / 2, h / 2), (w, h), (w, h)] {
        let t = Instant::now();
        q = Some(desenhar(&m, &cam, ww, hh, &op));
        println!("desenho {ww}x{hh}: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    }
    if let (Some(saida), Some(q)) = (a.get(2), q) {
        let mut b = Vec::new();
        let tam = 54 + q.bgra.len() as u32;
        b.extend(b"BM");
        b.extend(tam.to_le_bytes());
        b.extend([0u8; 4]);
        b.extend(54u32.to_le_bytes());
        b.extend(40u32.to_le_bytes());
        b.extend((q.largura as i32).to_le_bytes());
        b.extend((-(q.altura as i32)).to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(32u16.to_le_bytes());
        b.extend([0u8; 24]);
        b.extend(&q.bgra);
        std::fs::write(saida, b).unwrap();
    }
}
