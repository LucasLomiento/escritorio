//! Arquivos 3D para a IDE: a leitura de STL (binário e ASCII), 3MF e OBJ numa malha só, a câmera em órbita e um
//! rasterizador por software (a GPUI não desenha 3D). Sem interface gráfica: dá para testar tudo com
//! `cargo test -p modelo3d`.

// os textos da interface: tr!, trf!, trn! e tm! (crates/traducao)
#[macro_use]
extern crate traducao;

pub mod camera;
mod obj;
pub mod raster;
mod stl;
mod tresmf;
mod zip;

use std::io::{self, Read};
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub use camera::{Camera, VistaPadrao};
pub use raster::{desenhar, Opcoes, Quadro};

/// Acima disto a leitura para e avisa: cada triângulo custa uns 20 bytes, mais o desenho.
pub const MAX_TRIANGULOS: usize = 20_000_000;

/// Cor de triângulo sem cor no arquivo (o renderizador usa a cor padrão).
pub const SEM_COR: u16 = u16::MAX;

/// A malha já com as transformações aplicadas, em milímetros.
#[derive(Clone, Debug, Default)]
pub struct Malha {
    pub vertices: Vec<[f32; 3]>,
    pub triangulos: Vec<[u32; 3]>,
    /// Índice em `cores` para cada triângulo (`SEM_COR`: a cor padrão); vazio quando nada tem cor.
    pub cor_tri: Vec<u16>,
    pub cores: Vec<[u8; 3]>,
    /// Algo que a leitura deixou de fora (passou do limite, objeto que não deu para ler).
    pub aviso: Option<String>,
    /// As placas de um projeto do Bambu Studio/Orca com mais de uma (vazio nos outros casos), em ordem.
    pub placas: Vec<Placa>,
}

/// Uma placa do Bambu/Orca: os triângulos dela ficam juntos na malha.
#[derive(Clone, Debug, PartialEq)]
pub struct Placa {
    /// O número que o fatiador mostra (1, 2, …).
    pub numero: u32,
    /// O nome dado no fatiador (quase sempre vazio).
    pub nome: String,
    pub triangulos: Range<usize>,
    /// Os vértices usados por esses triângulos.
    pub vertices: Range<usize>,
    /// O canto da placa na cena, em mm: sozinha, a placa volta para a origem da cama.
    pub origem: [f32; 2],
}

/// Caixa alinhada aos eixos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caixa {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Caixa {
    pub fn tamanho(&self) -> [f32; 3] {
        [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]]
    }

    pub fn centro(&self) -> [f32; 3] {
        [(self.max[0] + self.min[0]) * 0.5, (self.max[1] + self.min[1]) * 0.5, (self.max[2] + self.min[2]) * 0.5]
    }

    /// Raio da esfera que envolve a caixa.
    pub fn raio(&self) -> f32 {
        let t = self.tamanho();
        (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt() * 0.5
    }
}

impl Malha {
    /// A caixa só dos vértices usados por algum triângulo (None sem triângulos).
    pub fn caixa(&self) -> Option<Caixa> {
        if self.triangulos.is_empty() {
            return None;
        }
        let mut usado = vec![false; self.vertices.len()];
        for t in &self.triangulos {
            for &i in t {
                if let Some(u) = usado.get_mut(i as usize) {
                    *u = true;
                }
            }
        }
        let mut c = Caixa { min: [f32::INFINITY; 3], max: [f32::NEG_INFINITY; 3] };
        for (v, _) in self.vertices.iter().zip(&usado).filter(|(_, u)| **u) {
            for k in 0..3 {
                c.min[k] = c.min[k].min(v[k]);
                c.max[k] = c.max[k].max(v[k]);
            }
        }
        c.min[0].is_finite().then_some(c)
    }

    /// Só a placa `i` (de `placas`), de volta à origem da cama. None se não há essa placa.
    pub fn so_placa(&self, i: usize) -> Option<Malha> {
        let p = self.placas.get(i)?;
        let base = p.vertices.start as u32;
        let [ox, oy] = p.origem;
        Some(Malha {
            vertices: self.vertices.get(p.vertices.clone())?.iter().map(|v| [v[0] - ox, v[1] - oy, v[2]]).collect(),
            triangulos: self.triangulos.get(p.triangulos.clone())?.iter().map(|t| [t[0] - base, t[1] - base, t[2] - base]).collect(),
            cor_tri: self.cor_tri.get(p.triangulos.clone()).map(<[u16]>::to_vec).unwrap_or_default(),
            cores: self.cores.clone(),
            aviso: self.aviso.clone(),
            placas: Vec::new(),
        })
    }

    /// O índice da cor na paleta (põe se ainda não tem).
    pub(crate) fn indice_cor(&mut self, c: [u8; 3]) -> u16 {
        if let Some(i) = self.cores.iter().position(|x| *x == c) {
            return i as u16;
        }
        if self.cores.len() >= SEM_COR as usize - 1 {
            return SEM_COR;
        }
        self.cores.push(c);
        (self.cores.len() - 1) as u16
    }
}

/// O andamento de uma leitura (bytes lidos do arquivo de um total) e o pedido para parar.
#[derive(Clone, Default)]
pub struct Progresso {
    lidos: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    cancelado: Arc<AtomicBool>,
}

impl Progresso {
    /// De 0 a 1.
    pub fn fracao(&self) -> f32 {
        let t = self.total.load(Ordering::Relaxed);
        if t == 0 {
            return 0.;
        }
        (self.lidos.load(Ordering::Relaxed) as f64 / t as f64).min(1.) as f32
    }

    pub fn cancelar(&self) {
        self.cancelado.store(true, Ordering::Relaxed);
    }

    /// A mesma leitura (as cópias dividem o estado).
    pub fn ptr_eq(&self, outro: &Progresso) -> bool {
        Arc::ptr_eq(&self.cancelado, &outro.cancelado)
    }

    pub fn cancelado(&self) -> bool {
        self.cancelado.load(Ordering::Relaxed)
    }

    fn somar_total(&self, n: u64) {
        self.total.fetch_add(n, Ordering::Relaxed);
    }
}

/// Leitor que conta os bytes no `Progresso` e para (com erro) quando a leitura foi cancelada.
pub(crate) struct Contador<R> {
    r: R,
    p: Progresso,
}

impl<R> Contador<R> {
    pub(crate) fn novo(r: R, p: &Progresso) -> Self {
        Contador { r, p: p.clone() }
    }
}

impl<R: Read> Read for Contador<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.p.cancelado() {
            return Err(io::Error::other(CANCELADO));
        }
        let n = self.r.read(buf)?;
        self.p.lidos.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

pub(crate) const CANCELADO: &str = "leitura cancelada";

/// Os formatos que a IDE mostra em 3D.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formato {
    Stl,
    TresMf,
    Obj,
}

/// O formato pelo nome do arquivo.
pub fn formato(caminho: &str) -> Option<Formato> {
    let l = caminho.to_lowercase();
    if l.ends_with(".stl") {
        Some(Formato::Stl)
    } else if l.ends_with(".3mf") {
        Some(Formato::TresMf)
    } else if l.ends_with(".obj") {
        Some(Formato::Obj)
    } else {
        None
    }
}

/// Lê o arquivo (pela extensão). Feito para rodar fora da thread da interface: arquivos grandes levam segundos.
pub fn carregar(caminho: &Path, p: &Progresso) -> Result<Malha, String> {
    let fmt = formato(&caminho.to_string_lossy()).ok_or(tr!("formato 3D desconhecido"))?;
    let r = match fmt {
        Formato::Stl => {
            let f = std::fs::File::open(caminho).map_err(|e| e.to_string())?;
            stl::ler(f, p)
        }
        Formato::Obj => {
            let f = std::fs::File::open(caminho).map_err(|e| e.to_string())?;
            p.somar_total(f.metadata().map(|m| m.len()).unwrap_or(0));
            // o `.mtl` é relativo ao `.obj`
            let pasta = caminho.parent().map(Path::to_path_buf).unwrap_or_default();
            let abrir_mtl = move |nome: &str| -> Option<Vec<u8>> {
                let f = std::fs::File::open(pasta.join(nome.replace('\\', "/"))).ok()?;
                let mut v = Vec::new();
                f.take(16 << 20).read_to_end(&mut v).ok()?;
                Some(v)
            };
            obj::ler(io::BufReader::with_capacity(1 << 16, Contador::novo(f, p)), &abrir_mtl)
        }
        Formato::TresMf => tresmf::ler(&zip::Fonte::Arquivo(caminho.to_path_buf()), p),
    };
    match r {
        Err(e) if p.cancelado() => Err(format!("{CANCELADO} ({e})")),
        Ok(m) if m.triangulos.is_empty() => Err(tr!("o arquivo não tem nenhum triângulo").into()),
        r => r,
    }
}

/// Lê de bytes na memória (os testes; `nome` dá o formato).
pub fn carregar_bytes(nome: &str, dados: Vec<u8>) -> Result<Malha, String> {
    let p = Progresso::default();
    match formato(nome).ok_or(tr!("formato 3D desconhecido"))? {
        Formato::Stl => stl::ler(io::Cursor::new(dados), &p),
        Formato::Obj => obj::ler(io::Cursor::new(dados), &|_| None),
        Formato::TresMf => tresmf::ler(&zip::Fonte::Memoria(Arc::new(dados)), &p),
    }
}

#[cfg(test)]
mod testes;
