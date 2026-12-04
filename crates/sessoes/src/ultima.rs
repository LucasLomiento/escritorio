//! "Continuar conversa": a conversa mais recente do Claude Code numa pasta, como o `claude --continue` acha (port de
//! `pty/ultima.ts`). O Claude guarda cada pasta em `<conta>/projects/<caminho com tudo que não é letra ou número trocado
//! por "-">/<sessão>.jsonl`; os subagentes ficam em subpastas e não contam. Sessões abertas agora ficam de fora, para não
//! abrir a mesma conversa duas vezes. Só lê.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use nucleo::tipos::Ms;

/// Nome da pasta do projeto dentro de `projects/`.
pub fn pasta_do_projeto(cwd: &str) -> String {
    cwd.encode_utf16().map(|u| if u < 128 && (u as u8).is_ascii_alphanumeric() { u as u8 as char } else { '-' }).collect()
}

pub(crate) fn e_id_de_sessao(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// A conversa está gravada na conta (em qualquer pasta de `projects/`)? Uma sessão encerrada antes da primeira
/// mensagem não deixa arquivo, e aí o `claude --resume` dela não acha nada.
pub fn conversa_gravada(conta_dir: &Path, sessao: &str) -> bool {
    let Ok(pastas) = fs::read_dir(conta_dir.join("projects")) else { return false };
    let nome = format!("{sessao}.jsonl");
    pastas.flatten().any(|p| fs::metadata(p.path().join(&nome)).is_ok_and(|m| m.is_file() && m.len() > 0))
}

/// A conversa mais recente da pasta na conta (fora as `abertas`): (id da sessão, quando mudou).
pub fn ultima_conversa(conta_dir: &Path, cwd: &str, abertas: &HashSet<String>) -> Option<(String, Ms)> {
    let dir = conta_dir.join("projects").join(pasta_do_projeto(cwd));
    let mut melhor: Option<(String, Ms)> = None;
    for e in fs::read_dir(dir).ok()?.flatten() {
        let nome = e.file_name().to_string_lossy().into_owned();
        let Some(id) = nome.strip_suffix(".jsonl") else { continue };
        if !e_id_de_sessao(id) || abertas.contains(id) {
            continue;
        }
        let Ok(st) = e.metadata() else { continue };
        if !st.is_file() || st.len() == 0 {
            continue;
        }
        let at = st.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as Ms).unwrap_or(0);
        if melhor.as_ref().is_none_or(|m| at > m.1) {
            melhor = Some((id.to_string(), at));
        }
    }
    melhor
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acha_a_mais_recente_fora_as_abertas() {
        let tmp = tempfile::tempdir().unwrap();
        let cwd = "/home/eu/meu projeto";
        let proj = tmp.path().join("projects").join(pasta_do_projeto(cwd));
        fs::create_dir_all(proj.join("sub")).unwrap();
        assert_eq!(pasta_do_projeto(cwd), "-home-eu-meu-projeto");
        let a = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let b = "98ab9b6c-886a-40f0-bbd5-bd3070ee1fca";
        fs::write(proj.join(format!("{a}.jsonl")), "{}\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(proj.join(format!("{b}.jsonl")), "{}\n").unwrap();
        fs::write(proj.join("nao-e-sessao.jsonl"), "{}\n").unwrap();
        assert_eq!(ultima_conversa(tmp.path(), cwd, &HashSet::new()).unwrap().0, b);
        let abertas: HashSet<String> = [b.to_string()].into();
        assert_eq!(ultima_conversa(tmp.path(), cwd, &abertas).unwrap().0, a);
        assert!(ultima_conversa(tmp.path(), "/outra", &HashSet::new()).is_none());
    }
}
