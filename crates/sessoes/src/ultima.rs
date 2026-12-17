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

/// O que vem antes de uma mensagem sua na conversa gravada: onde a conversa é cortada para voltar até ali.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Antes {
    /// O id da última resposta (ou mensagem) que fica.
    Fica(String),
    /// É a primeira mensagem: não sobra nada.
    Nada,
    /// A conversa foi resumida depois dela: o Claude Code não a tem mais inteira.
    Resumida,
    NaoAchei,
}

/// Acha o ponto logo antes da mensagem `uuid` no transcript da sessão (só lê).
pub fn antes_da_mensagem(conta_dir: &Path, sessao: &str, uuid: &str) -> Antes {
    use std::collections::HashMap;
    use std::io::BufRead;
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Linha {
        uuid: Option<String>,
        parent_uuid: Option<String>,
        #[serde(rename = "type", default)]
        tipo: String,
        #[serde(default)]
        subtype: Option<String>,
        #[serde(default)]
        is_sidechain: Option<bool>,
    }
    if !e_id_de_sessao(sessao) {
        return Antes::NaoAchei;
    }
    let nome = format!("{sessao}.jsonl");
    let arq = fs::read_dir(conta_dir.join("projects")).ok().and_then(|d| d.flatten().map(|p| p.path().join(&nome)).find(|f| f.is_file()));
    let Some(arq) = arq.and_then(|a| fs::File::open(a).ok()) else { return Antes::NaoAchei };
    let mut pais: HashMap<String, (Option<String>, bool)> = HashMap::new();
    let mut resumida = false;
    for l in std::io::BufReader::new(arq).split(b'\n') {
        let Ok(l) = l else { break };
        let Ok(l) = serde_json::from_slice::<Linha>(&l) else { continue };
        if l.is_sidechain == Some(true) {
            continue;
        }
        resumida |= l.subtype.as_deref() == Some("compact_boundary") && pais.contains_key(uuid);
        if let Some(id) = l.uuid {
            pais.insert(id, (l.parent_uuid, matches!(l.tipo.as_str(), "user" | "assistant")));
        }
    }
    if !pais.contains_key(uuid) {
        return Antes::NaoAchei;
    }
    if resumida {
        return Antes::Resumida;
    }
    let mut atual = pais.get(uuid).and_then(|(p, _)| p.clone());
    // um transcript estragado pode ter uma volta: no máximo tantos passos quantas linhas
    for _ in 0..pais.len() {
        let Some(id) = atual else { break };
        match pais.get(&id) {
            Some((_, true)) => return Antes::Fica(id),
            Some((p, false)) => atual = p.clone(),
            None => return Antes::NaoAchei,
        }
    }
    Antes::Nada
}

/// O último modo de permissão que o próprio Claude Code anotou na conversa (os registros `permission-mode` do
/// transcript): o de uma conversa que o app não lembra (aberta noutro terminal com `claude --permission-mode auto`, ou de
/// antes desta versão). Só lê; `None` sem transcript ou sem registro.
pub fn modo_gravado(conta_dir: &Path, sessao: &str) -> Option<String> {
    use std::io::{BufRead, BufReader};
    if !e_id_de_sessao(sessao) {
        return None;
    }
    let nome = format!("{sessao}.jsonl");
    let arq = fs::read_dir(conta_dir.join("projects")).ok()?.flatten().map(|p| p.path().join(&nome)).find(|f| f.is_file())?;
    let mut ultimo = None;
    let mut ler = BufReader::new(fs::File::open(arq).ok()?);
    let mut linha = Vec::new();
    while ler.read_until(b'\n', &mut linha).ok()? > 0 {
        // a conta rápida antes de ler o JSON: quase nenhuma linha é dessas
        if linha.windows(17).any(|w| w == b"\"permission-mode\"")
            && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&linha)
            && v.get("type").and_then(|t| t.as_str()) == Some("permission-mode")
            && let Some(m) = v.get("permissionMode").and_then(|m| m.as_str())
        {
            ultimo = Some(m.to_string());
        }
        linha.clear();
    }
    ultimo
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

    #[test]
    fn modo_gravado_e_o_ultimo_registro_do_transcript() {
        let tmp = tempfile::tempdir().unwrap();
        let proj = tmp.path().join("projects").join("-qualquer-pasta");
        fs::create_dir_all(&proj).unwrap();
        let a = "0f8fad5b-d9cb-469f-a165-70867728950e";
        assert!(modo_gravado(tmp.path(), a).is_none());
        let linhas = [
            r#"{"type":"permission-mode","permissionMode":"plan","sessionId":"x"}"#,
            r#"{"type":"user","message":{"content":"fale de \"permission-mode\""}}"#,
            r#"{"type":"permission-mode","permissionMode":"auto","sessionId":"x"}"#,
            r#"{"type":"assistant"}"#,
        ];
        fs::write(proj.join(format!("{a}.jsonl")), linhas.join("\n")).unwrap();
        assert_eq!(modo_gravado(tmp.path(), a).as_deref(), Some("auto"));
        let b = "98ab9b6c-886a-40f0-bbd5-bd3070ee1fca";
        fs::write(proj.join(format!("{b}.jsonl")), "{}\n").unwrap();
        assert!(modo_gravado(tmp.path(), b).is_none());
        assert!(modo_gravado(tmp.path(), "../a").is_none());
    }
}
