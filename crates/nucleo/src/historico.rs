//! Histórico de sessões (port de `server/sources/history.ts`): as sessões dos últimos 7 dias de todas as contas, com o
//! título (o /rename, o nome do agente, o título que o Claude deu, ou o primeiro prompt), o projeto (o `cwd`) e os
//! horários. Lê só o começo e o fim de cada transcript; os metadados ficam guardados enquanto o arquivo não muda.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::tipos::{AgentInfo, AgentKind, AgentStatus, Ms};
use crate::transcript::{parse_line, title_of, ParseContext, TranscriptState};

pub const HISTORY_DAYS: i64 = 7;
pub const HISTORY_MAX_AGE_MS: Ms = HISTORY_DAYS * 24 * 3_600_000;
pub const HISTORY_LIMIT: usize = 150;
const HEAD_BYTES: u64 = 64 * 1024;
const TAIL_BYTES: u64 = 64 * 1024;
const TAIL_RETRY_BYTES: u64 = 512 * 1024;
const TITLE_MAX: usize = 90;
const TITLE_MARKERS: [&str; 4] = ["\"type\":\"custom-title\"", "\"type\":\"agent-name\"", "\"type\":\"ai-title\"", "\"type\":\"last-prompt\""];

/// Uma sessão do histórico.
#[derive(Clone, Debug, PartialEq)]
pub struct SessaoRecente {
    pub account: String,
    pub session_id: String,
    pub project_dir: String,
    pub project: Option<String>,
    pub title: Option<String>,
    pub first_at: Option<Ms>,
    pub last_at: Ms,
    pub size: u64,
    /// Ainda aberta no escritório (o agente principal dela).
    pub agent_id: Option<String>,
    /// O transcript.
    pub caminho: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub project: Option<String>,
    pub title: Option<String>,
    pub first_at: Option<Ms>,
    pub last_at: Option<Ms>,
}

/// O id de uma sessão do Claude Code tem formato de UUID (é também o nome do transcript).
pub fn eh_id_de_sessao(v: &str) -> bool {
    let b = v.as_bytes();
    b.len() == 36 && b.iter().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { *c == b'-' } else { c.is_ascii_hexdigit() })
}

/// Agente principal (ainda no escritório e não encerrado) da sessão.
pub fn agente_aberto(agentes: &[AgentInfo], conta: &str, sessao: &str) -> Option<String> {
    agentes.iter().find(|a| a.kind == AgentKind::Main && a.account == conta && a.session_id == sessao && a.status != AgentStatus::Offline).map(|a| a.id.clone())
}

#[derive(Default)]
pub struct Historico {
    cache: HashMap<PathBuf, (i64, u64, Meta)>,
}

fn mtime_ms(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Historico {
    /// As sessões recentes de todas as contas (conta, pasta), da atividade mais recente para a mais antiga.
    pub fn listar(&mut self, contas: &[(String, PathBuf)], agentes: &[AgentInfo], agora: Ms) -> Vec<SessaoRecente> {
        let mut todas = Vec::new();
        for (id, dir) in contas {
            let projects = dir.join("projects");
            let Ok(rd) = std::fs::read_dir(&projects) else { continue };
            for d in rd.flatten() {
                if !d.file_type().is_ok_and(|t| t.is_dir()) {
                    continue;
                }
                let project_dir = d.file_name().to_string_lossy().to_string();
                let Ok(arqs) = std::fs::read_dir(d.path()) else { continue };
                for a in arqs.flatten() {
                    let nome = a.file_name().to_string_lossy().to_string();
                    let Some(sessao) = nome.strip_suffix(".jsonl") else { continue };
                    if !eh_id_de_sessao(sessao) {
                        continue;
                    }
                    let Ok(m) = a.metadata() else { continue };
                    let mt = mtime_ms(&m);
                    if !m.is_file() || agora - mt > HISTORY_MAX_AGE_MS {
                        continue;
                    }
                    todas.push((id.clone(), sessao.to_string(), project_dir.clone(), a.path(), mt, m.len()));
                }
            }
        }
        todas.sort_by_key(|c| std::cmp::Reverse(c.4));
        todas.truncate(HISTORY_LIMIT);
        let manter: std::collections::HashSet<PathBuf> = todas.iter().map(|c| c.3.clone()).collect();
        self.cache.retain(|p, _| manter.contains(p));
        let mut out = Vec::new();
        for (conta, sessao, project_dir, caminho, mt, tam) in todas {
            let meta = match self.cache.get(&caminho) {
                Some((m, t, meta)) if *m == mt && *t == tam => meta.clone(),
                _ => {
                    let meta = ler_meta(&caminho, tam).unwrap_or_default();
                    self.cache.insert(caminho.clone(), (mt, tam, meta.clone()));
                    meta
                }
            };
            let agente = agente_aberto(agentes, &conta, &sessao);
            if agente.is_none() && meta.first_at.is_none() && meta.last_at.is_none() {
                continue;
            }
            out.push(SessaoRecente { account: conta, session_id: sessao, project_dir, project: meta.project, title: meta.title, first_at: meta.first_at, last_at: meta.last_at.unwrap_or(mt), size: tam, agent_id: agente, caminho });
        }
        out.sort_by_key(|s| std::cmp::Reverse(s.last_at));
        out
    }
}

fn linhas(texto: &str, tira_primeira: bool, tira_ultima: bool) -> Vec<String> {
    let mut v: Vec<&str> = texto.split('\n').collect();
    if tira_primeira && !v.is_empty() {
        v.remove(0);
    }
    if tira_ultima {
        v.pop();
    }
    v.into_iter().map(|l| l.trim_end_matches('\r').to_string()).filter(|l| !l.trim().is_empty()).collect()
}

fn ler_trecho(f: &mut std::fs::File, ini: u64, len: u64) -> std::io::Result<String> {
    f.seek(SeekFrom::Start(ini))?;
    let mut buf = vec![0u8; len as usize];
    let n = f.read(&mut buf)?;
    buf.truncate(n);
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Lê o começo e o fim do transcript e tira projeto, título e horários.
pub fn ler_meta(caminho: &Path, tamanho: u64) -> std::io::Result<Meta> {
    ler_meta_e_pedidos(caminho, tamanho).map(|(m, _)| m)
}

/// Como [`ler_meta`], com os pedidos do usuário que estão no trecho lido (o começo e o fim do transcript, sem reler
/// nada), para a busca do histórico da pasta. Cada um já limpo pelo leitor da conversa; juntos, até [`PEDIDOS_MAX`]
/// caracteres.
pub fn ler_meta_e_pedidos(caminho: &Path, tamanho: u64) -> std::io::Result<(Meta, Vec<String>)> {
    let mut f = std::fs::File::open(caminho)?;
    let (cabeca, cauda) = if tamanho <= HEAD_BYTES + TAIL_BYTES {
        let l = linhas(&ler_trecho(&mut f, 0, tamanho)?, false, false);
        (l.clone(), l)
    } else {
        (linhas(&ler_trecho(&mut f, 0, HEAD_BYTES)?, false, true), linhas(&ler_trecho(&mut f, tamanho - TAIL_BYTES, TAIL_BYTES)?, true, false))
    };
    let mut st = TranscriptState::new(false);
    let ctx = ParseContext { id_prefix: String::new(), now: 0, activities: false };
    for l in &cabeca {
        parse_line(&mut st, l, &ctx);
    }
    if cauda != cabeca {
        for l in &cauda {
            parse_line(&mut st, l, &ctx);
        }
    }
    if st.custom_title.is_none() {
        st.custom_title = crate::watcher::read_custom_title_file(&crate::subagentes::session_dir_of(caminho));
    }
    let sem_titulo = st.custom_title.is_none() && st.agent_name.is_none() && st.ai_title.is_none();
    if tamanho > HEAD_BYTES + TAIL_BYTES && !cauda.iter().any(|l| TITLE_MARKERS.iter().any(|m| l.contains(m))) && sem_titulo {
        let len = TAIL_RETRY_BYTES.min(tamanho - HEAD_BYTES);
        for l in linhas(&ler_trecho(&mut f, tamanho - len, len)?, true, false) {
            if TITLE_MARKERS.iter().any(|m| l.contains(m)) {
                parse_line(&mut st, &l, &ctx);
            }
        }
    }
    let project = cabeca.iter().filter(|l| l.contains("\"cwd\"")).find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()?.get("cwd")?.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
    let mut pedidos = pedidos_do_usuario(&cabeca, PEDIDOS_MAX);
    let title = title_of(&st).or_else(|| pedidos.first().map(|p| crate::atividade::truncate(p, TITLE_MAX)));
    if cauda != cabeca {
        let resto = PEDIDOS_MAX.saturating_sub(pedidos.iter().map(|p| p.chars().count()).sum());
        for p in pedidos_do_usuario(&cauda, resto) {
            if !pedidos.contains(&p) {
                pedidos.push(p);
            }
        }
    }
    Ok((Meta { project, title, first_at: st.first_at, last_at: st.last_at }, pedidos))
}

/// Quanto texto dos pedidos do usuário cada conversa guarda para a busca (caracteres).
pub const PEDIDOS_MAX: usize = 4000;

/// Os pedidos do usuário nas linhas (já limpos pelo leitor da conversa), até `max` caracteres ao todo.
fn pedidos_do_usuario(linhas: &[String], max: usize) -> Vec<String> {
    let mut p = crate::conversa::TerminalParser::new();
    let mut out = Vec::new();
    let mut total = 0;
    for l in linhas {
        if total >= max {
            break;
        }
        for e in p.push(l) {
            let resto = max.saturating_sub(total);
            if let crate::tipos::TerminalEntry::User { text, .. } = e
                && resto > 0
            {
                let t = crate::atividade::truncate(&text, resto);
                if !t.is_empty() {
                    total += t.chars().count();
                    out.push(t);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn id_de_sessao() {
        assert!(eh_id_de_sessao("0e1f2a3b-4c5d-6e7f-8091-a2b3c4d5e6f7"));
        assert!(!eh_id_de_sessao("../../etc/passwd"));
        assert!(!eh_id_de_sessao("0e1f2a3b4c5d6e7f8091a2b3c4d5e6f7aaaa"));
    }

    #[test]
    fn meta_do_transcript() {
        let dir = std::env::temp_dir().join(format!("escritorio-rs-hist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let arq = dir.join("0e1f2a3b-4c5d-6e7f-8091-a2b3c4d5e6f7.jsonl");
        let l1 = r#"{"type":"user","message":{"role":"user","content":"arrumar o login"},"uuid":"u1","timestamp":"2026-11-30T10:00:00.000Z","cwd":"/home/x/proj","sessionId":"s"}"#;
        let l2 = r#"{"type":"ai-title","aiTitle":"Arrumar o login"}"#;
        std::fs::write(&arq, format!("{l1}\n{l2}\n")).unwrap();
        let m = ler_meta(&arq, std::fs::metadata(&arq).unwrap().len()).unwrap();
        assert_eq!(m.project.as_deref(), Some("/home/x/proj"));
        assert!(m.title.is_some());
        assert!(m.first_at.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
