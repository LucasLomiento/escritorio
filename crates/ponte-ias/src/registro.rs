//! O registro das chamadas, em `<dados>/outras-ias/registro.jsonl` (uma linha por chamada: a data, a IA, a pasta, o
//! começo do pedido, o tamanho da resposta, o tempo e o erro; nas ferramentas locais, como as de imagem, o nome da
//! ferramenta e os caminhos no lugar da IA e do pedido). Passando de [`MAX_BYTES`], fica só a metade mais nova.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Ia;

/// O tamanho em que o registro é cortado (fica a metade mais nova).
pub const MAX_BYTES: u64 = 1_000_000;

/// Quanto do pedido entra no registro.
pub const MAX_PEDIDO: usize = 300;

/// Uma chamada.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entrada {
    /// Quando começou (RFC 3339, no fuso do computador).
    pub em: String,
    pub ia: Ia,
    pub pasta: String,
    /// O começo do pedido.
    pub pedido: String,
    /// O tamanho da resposta, em caracteres (0 sem resposta).
    pub resposta: usize,
    /// Quanto tempo levou, em milissegundos.
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erro: Option<String>,
    /// A ferramenta, quando não é a pergunta (`pedir_ao_…`): `gerar_imagem`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ferramenta: Option<String>,
}

pub fn arquivo(dados: &Path) -> PathBuf {
    dados.join("registro.jsonl")
}

/// Uma chamada a uma ferramenta local (sem IA: `pixelizar_imagem`, `comparar_imagens`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntradaLocal {
    pub em: String,
    pub ferramenta: String,
    pub pasta: String,
    /// Os caminhos dos argumentos (entradas e saídas).
    #[serde(default)]
    pub caminhos: Vec<String>,
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erro: Option<String>,
}

/// Anota uma chamada (e corta o arquivo se passou do tamanho).
pub fn anotar(dados: &Path, e: &Entrada) -> io::Result<()> {
    let mut e = e.clone();
    e.pedido = crate::cortar(&e.pedido, MAX_PEDIDO);
    anotar_linha(dados, serde_json::to_string(&e).map_err(io::Error::other)?)
}

/// Anota uma chamada a uma ferramenta local.
pub fn anotar_local(dados: &Path, e: &EntradaLocal) -> io::Result<()> {
    let mut e = e.clone();
    e.caminhos = e.caminhos.iter().map(|c| crate::cortar(c, MAX_PEDIDO)).collect();
    anotar_linha(dados, serde_json::to_string(&e).map_err(io::Error::other)?)
}

fn anotar_linha(dados: &Path, mut linha: String) -> io::Result<()> {
    linha.push('\n');
    crate::contagem::com_trava(dados, || {
        fs::create_dir_all(dados)?;
        let arq = arquivo(dados);
        OpenOptions::new().create(true).append(true).open(&arq)?.write_all(linha.as_bytes())?;
        if fs::metadata(&arq)?.len() > MAX_BYTES {
            cortar_arquivo(&arq)?;
        }
        Ok(())
    })
}

/// Deixa só as linhas mais novas, até a metade do tamanho máximo.
fn cortar_arquivo(arq: &Path) -> io::Result<()> {
    let texto = fs::read_to_string(arq).unwrap_or_default();
    let mut total = 0u64;
    let mut ficam: Vec<&str> = Vec::new();
    for l in texto.lines().rev() {
        total += l.len() as u64 + 1;
        if total > MAX_BYTES / 2 {
            break;
        }
        ficam.push(l);
    }
    ficam.reverse();
    let mut novo = ficam.join("\n");
    if !novo.is_empty() {
        novo.push('\n');
    }
    let tmp = arq.with_extension(format!("jsonl.{}.tmp", std::process::id()));
    fs::write(&tmp, novo)?;
    fs::rename(&tmp, arq).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// As chamadas às IAs anotadas, da mais velha para a mais nova (as linhas ilegíveis e as das ferramentas locais ficam de
/// fora).
pub fn ler(dados: &Path) -> Vec<Entrada> {
    fs::read_to_string(arquivo(dados)).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// As chamadas às ferramentas locais anotadas, da mais velha para a mais nova.
pub fn ler_locais(dados: &Path) -> Vec<EntradaLocal> {
    fs::read_to_string(arquivo(dados))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        // as de uma IA (com `ia`, como a `gerar_imagem`) não são locais
        .filter(|v| v.get("ia").is_none())
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn entrada(n: usize, erro: Option<&str>) -> Entrada {
        Entrada { em: "2026-12-08T10:00:00-03:00".into(), ia: Ia::Gemini, pasta: "/p".into(), pedido: format!("pedido {n} {}", "x".repeat(400)), resposta: n, ms: 10, erro: erro.map(String::from), ferramenta: None }
    }

    #[test]
    fn anota_corta_o_pedido_e_le_de_volta() {
        let dir = tempfile::tempdir().unwrap();
        let dados = dir.path().join("outras-ias");
        anotar(&dados, &entrada(1, None)).unwrap();
        anotar(&dados, &entrada(2, Some("tempo esgotado"))).unwrap();
        let v = ler(&dados);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].pedido.chars().count(), MAX_PEDIDO);
        assert_eq!(v[1].erro.as_deref(), Some("tempo esgotado"));
        let bruto = fs::read_to_string(arquivo(&dados)).unwrap();
        assert!(bruto.lines().next().unwrap().contains("\"ia\":\"gemini\""));
        assert!(!bruto.lines().next().unwrap().contains("erro"));
    }

    #[test]
    fn as_locais_ficam_no_mesmo_arquivo_sem_misturar() {
        let dir = tempfile::tempdir().unwrap();
        let dados = dir.path().to_path_buf();
        anotar(&dados, &entrada(1, None)).unwrap();
        let local = EntradaLocal { em: "2026-12-08T10:00:00-03:00".into(), ferramenta: "comparar_imagens".into(), pasta: "/p".into(), caminhos: vec!["a.png".into(), "b.png".into()], ms: 3, erro: None };
        anotar_local(&dados, &local).unwrap();
        assert_eq!(ler(&dados).len(), 1);
        assert_eq!(ler_locais(&dados), [local]);
    }

    #[test]
    fn passando_do_tamanho_fica_a_metade_mais_nova() {
        let dir = tempfile::tempdir().unwrap();
        let dados = dir.path().to_path_buf();
        let tamanho = || fs::metadata(arquivo(&dados)).unwrap().len();
        let (mut n, mut antes) = (0, 0);
        loop {
            n += 1;
            anotar(&dados, &entrada(n, None)).unwrap();
            let t = tamanho();
            assert!(t <= MAX_BYTES);
            if t < antes {
                break;
            }
            antes = t;
        }
        let v = ler(&dados);
        assert!(v.len() < n);
        assert!(fs::metadata(arquivo(&dados)).unwrap().len() <= MAX_BYTES / 2);
        // a última é a mais nova; as velhas saíram
        assert_eq!(v.last().unwrap().resposta, n);
        assert!(v.first().unwrap().resposta > 1);
    }
}
