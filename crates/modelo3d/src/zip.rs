//! Leitor de zip só com o que o 3MF usa: o diretório central (com ZIP64), entradas guardadas ou com deflate, lidas
//! aos poucos (o XML de um 3MF grande passa de centenas de MB descomprimido e não cabe inteiro na memória à toa).

use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Arc;

/// De onde vem o zip: cada leitura abre o seu (as threads leem entradas diferentes ao mesmo tempo).
#[derive(Clone)]
pub enum Fonte {
    Arquivo(PathBuf),
    Memoria(Arc<Vec<u8>>),
}

pub trait LerPular: Read + Seek + Send {}
impl<T: Read + Seek + Send> LerPular for T {}

impl Fonte {
    pub fn abrir(&self) -> io::Result<Box<dyn LerPular>> {
        Ok(match self {
            Fonte::Arquivo(p) => Box::new(io::BufReader::with_capacity(1 << 16, std::fs::File::open(p)?)),
            Fonte::Memoria(d) => Box::new(Cursor::new(ArcBytes(d.clone()))),
        })
    }
}

struct ArcBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for ArcBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Clone, Debug)]
pub struct Entrada {
    pub nome: String,
    metodo: u16,
    pub comprimido: u64,
    local: u64,
}

fn u16_em(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32_em(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn u64_em(b: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(a)
}

fn ruim(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, trf!("zip inválido: {msg}", msg))
}

/// As entradas do zip, pelo diretório central.
pub fn entradas(r: &mut dyn LerPular) -> io::Result<Vec<Entrada>> {
    let tam = r.seek(SeekFrom::End(0))?;
    // o fim do diretório central fica nos últimos 22 bytes + até 64 KiB de comentário
    let cauda_n = tam.min(22 + 65_535) as usize;
    r.seek(SeekFrom::Start(tam - cauda_n as u64))?;
    let mut cauda = vec![0u8; cauda_n];
    r.read_exact(&mut cauda)?;
    let fim = (0..cauda_n.saturating_sub(21)).rev().find(|&i| u32_em(&cauda, i) == 0x0605_4b50).ok_or_else(|| ruim(tr!("sem diretório central")))?;
    let mut n = u16_em(&cauda, fim + 10) as u64;
    let mut dir_tam = u32_em(&cauda, fim + 12) as u64;
    let mut dir_ini = u32_em(&cauda, fim + 16) as u64;
    // ZIP64: o localizador fica logo antes do fim
    if (n == 0xFFFF || dir_tam == 0xFFFF_FFFF || dir_ini == 0xFFFF_FFFF) && fim >= 20 && u32_em(&cauda, fim - 20) == 0x0706_4b50 {
        let onde = u64_em(&cauda, fim - 20 + 8);
        r.seek(SeekFrom::Start(onde))?;
        let mut z = [0u8; 56];
        r.read_exact(&mut z)?;
        if u32_em(&z, 0) != 0x0606_4b50 {
            return Err(ruim(tr!("ZIP64 sem o fim do diretório")));
        }
        n = u64_em(&z, 32);
        dir_tam = u64_em(&z, 40);
        dir_ini = u64_em(&z, 48);
    }
    if dir_tam > 256 << 20 || dir_ini + dir_tam > tam {
        return Err(ruim(tr!("diretório central fora do arquivo")));
    }
    r.seek(SeekFrom::Start(dir_ini))?;
    let mut dir = vec![0u8; dir_tam as usize];
    r.read_exact(&mut dir)?;
    let mut v = Vec::with_capacity(n.min(100_000) as usize);
    let mut o = 0usize;
    while o + 46 <= dir.len() && u32_em(&dir, o) == 0x0201_4b50 {
        let metodo = u16_em(&dir, o + 10);
        let mut comprimido = u32_em(&dir, o + 20) as u64;
        let descomp = u32_em(&dir, o + 24);
        let (nn, ne, nc) = (u16_em(&dir, o + 28) as usize, u16_em(&dir, o + 30) as usize, u16_em(&dir, o + 32) as usize);
        let mut local = u32_em(&dir, o + 42) as u64;
        let fim_reg = o + 46 + nn + ne + nc;
        if fim_reg > dir.len() {
            return Err(ruim(tr!("entrada cortada")));
        }
        let nome = String::from_utf8_lossy(&dir[o + 46..o + 46 + nn]).into_owned();
        // ZIP64 no campo extra: os valores que estouraram, nesta ordem
        let mut e = o + 46 + nn;
        let e_fim = e + ne;
        while e + 4 <= e_fim {
            let (id, t) = (u16_em(&dir, e), u16_em(&dir, e + 2) as usize);
            if id == 0x0001 {
                let mut q = e + 4;
                let mut pegar = |cheio: bool| {
                    if cheio && q + 8 <= e + 4 + t {
                        let x = u64_em(&dir, q);
                        q += 8;
                        Some(x)
                    } else {
                        None
                    }
                };
                let _ = pegar(descomp == 0xFFFF_FFFF);
                if let Some(x) = pegar(comprimido == 0xFFFF_FFFF) {
                    comprimido = x;
                }
                if let Some(x) = pegar(local == 0xFFFF_FFFF) {
                    local = x;
                }
            }
            e += 4 + t;
        }
        v.push(Entrada { nome, metodo, comprimido, local });
        o = fim_reg;
    }
    Ok(v)
}

/// Procura a entrada pelo nome (sem a barra do começo e sem diferença de maiúsculas, como o 3MF permite).
pub fn achar<'a>(es: &'a [Entrada], nome: &str) -> Option<&'a Entrada> {
    let alvo = nome.trim_start_matches('/');
    es.iter().find(|e| e.nome == alvo).or_else(|| es.iter().find(|e| e.nome.eq_ignore_ascii_case(alvo)))
}

/// O conteúdo descomprimido da entrada, para ler aos poucos. `envolver` põe algo (o contador) entre o arquivo e o
/// deflate, para contar os bytes comprimidos.
pub fn abrir_entrada(mut r: Box<dyn LerPular>, e: &Entrada, envolver: impl FnOnce(Box<dyn Read + Send>) -> Box<dyn Read + Send>) -> io::Result<Box<dyn Read + Send>> {
    r.seek(SeekFrom::Start(e.local))?;
    let mut cab = [0u8; 30];
    r.read_exact(&mut cab)?;
    if u32_em(&cab, 0) != 0x0403_4b50 {
        return Err(ruim(tr!("cabeçalho local")));
    }
    let pular = u16_em(&cab, 26) as i64 + u16_em(&cab, 28) as i64;
    r.seek(SeekFrom::Current(pular))?;
    let dados = envolver(Box::new(r.take(e.comprimido)));
    match e.metodo {
        0 => Ok(dados),
        8 => Ok(Box::new(flate2::read::DeflateDecoder::new(dados))),
        m => Err(io::Error::new(io::ErrorKind::Unsupported, trf!("compressão {m} no zip não suportada", m))),
    }
}

/// A entrada inteira na memória (as pequenas: .rels, configurações).
pub fn ler_tudo(f: &Fonte, es: &[Entrada], nome: &str, max: u64) -> Option<Vec<u8>> {
    let e = achar(es, nome)?;
    let mut r = abrir_entrada(f.abrir().ok()?, e, |r| r).ok()?;
    let mut v = Vec::new();
    (&mut r).take(max).read_to_end(&mut v).ok()?;
    Some(v)
}

/// Monta um zip (os testes): cada entrada guardada ou com deflate.
#[cfg(test)]
pub fn montar(arquivos: &[(&str, &[u8], bool)]) -> Vec<u8> {
    use std::io::Write;
    let mut out = Vec::new();
    let mut dir = Vec::new();
    for (nome, dados, comprimir) in arquivos {
        let corpo = if *comprimir {
            let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(dados).unwrap();
            z.finish().unwrap()
        } else {
            dados.to_vec()
        };
        let metodo: u16 = if *comprimir { 8 } else { 0 };
        let local = out.len() as u32;
        let crc = 0u32; // o leitor não confere
        let cab = |sig: u32, central: bool| {
            let mut c = Vec::new();
            c.extend(sig.to_le_bytes());
            if central {
                c.extend(20u16.to_le_bytes());
            }
            c.extend(20u16.to_le_bytes());
            c.extend(0u16.to_le_bytes());
            c.extend(metodo.to_le_bytes());
            c.extend(0u32.to_le_bytes());
            c.extend(crc.to_le_bytes());
            c.extend((corpo.len() as u32).to_le_bytes());
            c.extend((dados.len() as u32).to_le_bytes());
            c.extend((nome.len() as u16).to_le_bytes());
            c.extend(0u16.to_le_bytes());
            if central {
                c.extend(0u16.to_le_bytes());
                c.extend(0u16.to_le_bytes());
                c.extend(0u16.to_le_bytes());
                c.extend(0u32.to_le_bytes());
                c.extend(local.to_le_bytes());
            }
            c.extend(nome.as_bytes());
            c
        };
        out.extend(cab(0x0403_4b50, false));
        out.extend(&corpo);
        dir.extend(cab(0x0201_4b50, true));
    }
    let ini = out.len() as u32;
    out.extend(&dir);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((arquivos.len() as u16).to_le_bytes());
    out.extend((arquivos.len() as u16).to_le_bytes());
    out.extend((dir.len() as u32).to_le_bytes());
    out.extend(ini.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}
