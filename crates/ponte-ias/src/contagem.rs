//! O limite de chamadas por dia: a contagem fica em `<dados>/outras-ias/contagem.json` (o dia e quantas chamadas cada
//! IA teve nele), dividida por todos os servidores abertos (uma sessão, um servidor), com uma trava de arquivo.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Ia;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Dia {
    dia: String,
    #[serde(default)]
    chamadas: BTreeMap<String, u32>,
}

/// Roda `f` com a trava das outras IAs (`<dados>/.trava`): os servidores das outras sessões esperam. Sem dar para
/// travar (a pasta não existe e não dá para criar), roda assim mesmo.
pub(crate) fn com_trava<T>(dados: &Path, f: impl FnOnce() -> T) -> T {
    let _ = fs::create_dir_all(dados);
    let trava: Option<File> = OpenOptions::new().create(true).truncate(false).write(true).open(dados.join(".trava")).ok();
    if let Some(t) = &trava {
        let _ = t.lock();
    }
    let r = f();
    if let Some(t) = &trava {
        let _ = t.unlock();
    }
    r
}

/// O dia de hoje no relógio do computador (`2026-12-08`).
pub fn hoje() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn arquivo(dados: &Path) -> std::path::PathBuf {
    dados.join("contagem.json")
}

fn ler(dados: &Path, hoje: &str) -> Dia {
    let d: Dia = fs::read_to_string(arquivo(dados)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if d.dia == hoje { d } else { Dia { dia: hoje.to_string(), chamadas: BTreeMap::new() } }
}

/// Quantas chamadas a IA já teve hoje.
pub fn usadas(dados: &Path, ia: Ia, hoje: &str) -> u32 {
    ler(dados, hoje).chamadas.get(ia.chave()).copied().unwrap_or(0)
}

/// Conta mais uma chamada, se ainda cabe no limite do dia (0 = sem limite): `Ok(chamadas de hoje, já com esta)`, ou
/// `Err(chamadas de hoje)` quando o limite já foi.
pub fn reservar(dados: &Path, ia: Ia, limite: u32, hoje: &str) -> Result<u32, u32> {
    com_trava(dados, || {
        let mut d = ler(dados, hoje);
        let n = d.chamadas.entry(ia.chave().to_string()).or_insert(0);
        if limite > 0 && *n >= limite {
            return Err(*n);
        }
        *n += 1;
        let total = *n;
        let tmp = dados.join(format!("contagem.json.{}.tmp", std::process::id()));
        if fs::write(&tmp, serde_json::to_vec(&d).unwrap_or_default()).is_ok() && fs::rename(&tmp, arquivo(dados)).is_err() {
            let _ = fs::remove_file(&tmp);
        }
        Ok(total)
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn conta_por_ia_recusa_no_limite_e_zera_no_dia_seguinte() {
        let dir = tempfile::tempdir().unwrap();
        let dados = dir.path().join("outras-ias");
        assert_eq!(usadas(&dados, Ia::Gemini, "2026-12-08"), 0);
        assert_eq!(reservar(&dados, Ia::Gemini, 2, "2026-12-08"), Ok(1));
        assert_eq!(reservar(&dados, Ia::Gemini, 2, "2026-12-08"), Ok(2));
        assert_eq!(reservar(&dados, Ia::Gemini, 2, "2026-12-08"), Err(2));
        // a outra IA tem a conta dela; 0 = sem limite
        assert_eq!(reservar(&dados, Ia::Chatgpt, 0, "2026-12-08"), Ok(1));
        assert_eq!(usadas(&dados, Ia::Gemini, "2026-12-08"), 2);
        // outro dia, outra conta
        assert_eq!(usadas(&dados, Ia::Gemini, "2026-12-09"), 0);
        assert_eq!(reservar(&dados, Ia::Gemini, 2, "2026-12-09"), Ok(1));
        // um arquivo estragado vira zero
        fs::write(arquivo(&dados), "{nada").unwrap();
        assert_eq!(reservar(&dados, Ia::Gemini, 2, "2026-12-09"), Ok(1));
        assert!(fs::read_dir(&dados).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
    }

    #[test]
    fn varias_threads_nao_passam_do_limite() {
        let dir = tempfile::tempdir().unwrap();
        let dados = dir.path().to_path_buf();
        let ok: usize = std::thread::scope(|s| {
            let h: Vec<_> = (0..8).map(|_| s.spawn(|| (0..5).filter(|_| reservar(&dados, Ia::Chatgpt, 10, "d").is_ok()).count())).collect();
            h.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(ok, 10);
        assert_eq!(usadas(&dados, Ia::Chatgpt, "d"), 10);
    }
}
