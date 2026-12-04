//! Arquivos de subagentes de uma sessão:
//!   `<projeto>/<sessionId>/subagents/agent-<agentId>.jsonl` (+ `.meta.json`)
//!   `<projeto>/<sessionId>/subagents/workflows/<runId>/agent-<agentId>.jsonl` (+ `.meta.json`, `journal.jsonl`)
//! Port de `server/sources/subagents.ts`.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;

use crate::js::{self, re};
use crate::registro::nomes_ordenados;
use crate::tipos::Ms;

#[derive(Clone, Debug, PartialEq)]
pub struct SubagentFile {
    pub agent_id: String,
    pub path: PathBuf,
    pub meta_path: PathBuf,
    /// Execução de workflow dona do subagente (pasta subagents/workflows/<runId>/).
    pub run_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubagentMeta {
    pub agent_type: Option<String>,
    pub description: Option<String>,
    pub tool_use_id: Option<String>,
    pub spawn_depth: Option<f64>,
    pub request_shape: Option<String>,
    pub workflow_phase: Option<String>,
    /// Fork da conversa (/btw, /fork, /subtask): meta "isFork": true (ou agentType "fork").
    pub fork: bool,
}

/// Sem escrita há 5 s depois de um end_turn: concluiu.
pub const END_TURN_QUIET_MS: Ms = 5_000;
/// Sem escrita há 120 s: concluiu (ou travou).
pub const IDLE_TIMEOUT_MS: Ms = 120_000;
/// Com uma ferramenta em andamento (ex.: comando longo), espera mais antes de desistir.
pub const PENDING_TOOL_TIMEOUT_MS: Ms = 600_000;
/// No boot, só entram subagentes escritos nos últimos 90 s.
pub const BOOT_RECENT_MS: Ms = 90_000;

static AGENT_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"^agent-([\w-]+)\.jsonl$", ""));

/// Pasta de dados da sessão (irmã do transcript `<sessionId>.jsonl`).
pub fn session_dir_of(transcript_path: &Path) -> PathBuf {
    let bytes = transcript_path.as_os_str().as_encoded_bytes();
    match bytes.strip_suffix(b".jsonl") {
        // SAFETY: o corte é logo antes de um trecho ASCII não vazio (".jsonl"), o que o contrato de
        // `from_encoded_bytes_unchecked` permite.
        Some(sem) => PathBuf::from(unsafe { OsStr::from_encoded_bytes_unchecked(sem) }),
        None => transcript_path.to_path_buf(),
    }
}

fn list_dir(dir: &Path) -> Vec<std::ffi::OsString> {
    nomes_ordenados(dir).unwrap_or_default()
}

pub fn list_subagent_files(session_dir: &Path) -> Vec<SubagentFile> {
    let mut out = Vec::new();
    let base = session_dir.join("subagents");
    let mut collect = |dir: &Path, run_id: Option<String>| {
        for name in list_dir(dir) {
            let Some(name) = name.to_str() else { continue };
            let Some(m) = AGENT_FILE.captures(name) else { continue };
            let agent_id = m[1].to_string();
            out.push(SubagentFile {
                path: dir.join(name),
                meta_path: dir.join(format!("agent-{agent_id}.meta.json")),
                agent_id,
                run_id: run_id.clone(),
            });
        }
    };
    collect(&base, None);
    let workflows = base.join("workflows");
    for run_id in list_dir(&workflows) {
        let nome = run_id.to_string_lossy().into_owned();
        collect(&workflows.join(&run_id), Some(nome).filter(|n| !n.is_empty()));
    }
    out
}

/// Texto aparado e não vazio.
fn texto(v: Option<&Value>) -> Option<String> {
    let s = js::trim(v?.as_str()?);
    (!s.is_empty()).then(|| s.to_string())
}

pub fn parse_subagent_meta(raw: &str) -> Option<SubagentMeta> {
    let j: Value = serde_json::from_str(raw).ok()?;
    if !js::e_objeto(Some(&j)) {
        return None;
    }
    let j = Some(&j);
    let agent_type = texto(js::campo(j, "agentType"));
    Some(SubagentMeta {
        fork: js::campo(j, "isFork") == Some(&Value::Bool(true)) || agent_type.as_deref() == Some("fork"),
        agent_type,
        description: texto(js::campo(j, "description")),
        tool_use_id: texto(js::campo(j, "toolUseId")),
        spawn_depth: js::campo(j, "spawnDepth").and_then(Value::as_f64),
        request_shape: texto(js::campo(j, "requestShape")),
        workflow_phase: texto(js::campo(j, "workflowPhase")),
    })
}

pub fn read_subagent_meta(meta_path: &Path) -> Option<SubagentMeta> {
    let bytes = fs::read(meta_path).ok()?;
    parse_subagent_meta(&String::from_utf8_lossy(&bytes))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct JournalAgent {
    pub label: Option<String>,
    pub done: bool,
}

static JOURNAL_DONE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(completed?|finished|done|failed|errored|error|killed|cancell?ed|stopped|succeeded|result)$", "i"));

/// journal.jsonl de um workflow: rótulo de cada agente e quais já terminaram.
pub fn parse_journal(text: &str) -> IndexMap<String, JournalAgent> {
    let mut out: IndexMap<String, JournalAgent> = IndexMap::new();
    for line in text.split('\n') {
        if js::trim(line).is_empty() {
            continue;
        }
        let Ok(j) = serde_json::from_str::<Value>(line) else { continue };
        let j = Some(&j);
        let (Some(agent_id), Some(kind)) = (texto(js::campo(j, "agentId")), texto(js::campo(j, "type"))) else { continue };
        let cur = out.entry(agent_id).or_default();
        if let Some(label) = texto(js::campo(j, "label")) {
            cur.label = Some(label);
        }
        if JOURNAL_DONE.is_match(&kind) {
            cur.done = true;
        }
    }
    out
}

/// Papel exibido para o subagente (fica guardado: o genérico vai em português e é traduzido na hora de mostrar).
pub fn subagent_role(meta: Option<&SubagentMeta>, spawn_type: Option<&str>) -> String {
    let t = meta.and_then(|m| m.agent_type.as_deref()).or(spawn_type);
    match t {
        None | Some("") => tm!("Subagente").into(),
        Some("workflow-subagent") => "Workflow".into(),
        Some(t) => t.into(),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct IdleCheck {
    pub now: Ms,
    /// mtime do arquivo em ms (com fração, como o `mtimeMs` do Node).
    pub last_write_at: f64,
    /// A última mensagem do subagente terminou com end_turn.
    pub ended: bool,
    /// Há ferramenta chamada sem resultado ainda.
    pub pending_tool: bool,
}

/// Conclusão por inatividade: end_turn + 5 s de silêncio, ou silêncio prolongado.
pub fn concluded_by_idle(c: &IdleCheck) -> bool {
    let quiet = c.now as f64 - c.last_write_at;
    if c.ended && !c.pending_tool && quiet >= END_TURN_QUIET_MS as f64 {
        return true;
    }
    quiet >= (if c.pending_tool { PENDING_TOOL_TIMEOUT_MS } else { IDLE_TIMEOUT_MS }) as f64
}

// O TS não tem testes próprios deste módulo; estes cobrem o comportamento lido no código.
#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes::PastaTemp;

    #[test]
    fn lista_os_subagentes_da_sessao_e_dos_workflows() {
        let tmp = PastaTemp::nova();
        let sessao = session_dir_of(&tmp.dir.join("sess-1.jsonl"));
        assert_eq!(sessao, tmp.dir.join("sess-1"));
        let sub = sessao.join("subagents");
        fs::create_dir_all(sub.join("workflows/wf_2")).unwrap();
        for f in ["agent-b2.jsonl", "agent-a1.jsonl", "agent-a1.meta.json", "outro.jsonl", "agent-x y.jsonl"] {
            fs::write(sub.join(f), "").unwrap();
        }
        fs::write(sub.join("workflows/wf_2/agent-w-3.jsonl"), "").unwrap();
        fs::write(sub.join("workflows/wf_2/journal.jsonl"), "").unwrap();
        let files = list_subagent_files(&sessao);
        assert_eq!(
            files,
            [
                SubagentFile { agent_id: "a1".into(), path: sub.join("agent-a1.jsonl"), meta_path: sub.join("agent-a1.meta.json"), run_id: None },
                SubagentFile { agent_id: "b2".into(), path: sub.join("agent-b2.jsonl"), meta_path: sub.join("agent-b2.meta.json"), run_id: None },
                SubagentFile {
                    agent_id: "w-3".into(),
                    path: sub.join("workflows/wf_2/agent-w-3.jsonl"),
                    meta_path: sub.join("workflows/wf_2/agent-w-3.meta.json"),
                    run_id: Some("wf_2".into()),
                },
            ]
        );
        assert!(list_subagent_files(&tmp.dir.join("nao-existe")).is_empty());
    }

    #[test]
    fn le_o_meta_e_reconhece_o_fork() {
        let m = parse_subagent_meta(r#"{"agentType":" Explore ","description":"Revisar","toolUseId":"toolu_1","spawnDepth":2,"isFork":false}"#).unwrap();
        assert_eq!(
            m,
            SubagentMeta {
                agent_type: Some("Explore".into()),
                description: Some("Revisar".into()),
                tool_use_id: Some("toolu_1".into()),
                spawn_depth: Some(2.0),
                ..SubagentMeta::default()
            }
        );
        assert!(parse_subagent_meta(r#"{"isFork":true}"#).unwrap().fork);
        assert!(parse_subagent_meta(r#"{"agentType":"fork"}"#).unwrap().fork);
        assert_eq!(parse_subagent_meta("[]"), Some(SubagentMeta::default()));
        assert_eq!(parse_subagent_meta("null"), None);
        assert_eq!(parse_subagent_meta("{"), None);
        assert_eq!(subagent_role(Some(&m), Some("Plan")), "Explore");
        assert_eq!(subagent_role(None, Some("workflow-subagent")), "Workflow");
        assert_eq!(subagent_role(None, None), "Subagente");
    }

    #[test]
    fn journal_rotulos_e_terminos() {
        let j = parse_journal(
            "{\"agentId\":\"a\",\"type\":\"started\",\"label\":\"Pesquisa\"}\nlixo\n\n{\"agentId\":\"b\",\"type\":\"started\"}\n{\"agentId\":\"a\",\"type\":\"Completed\"}\n{\"type\":\"done\"}\nnull\n",
        );
        assert_eq!(j.len(), 2);
        assert_eq!(j["a"], JournalAgent { label: Some("Pesquisa".into()), done: true });
        assert_eq!(j["b"], JournalAgent { label: None, done: false });
    }

    #[test]
    fn conclusao_por_inatividade() {
        let c = |quiet: Ms, ended, pending_tool| concluded_by_idle(&IdleCheck { now: 1_000_000 + quiet, last_write_at: 1_000_000.0, ended, pending_tool });
        assert!(c(5_000, true, false));
        assert!(!c(4_999, true, false));
        assert!(!c(5_000, true, true));
        assert!(c(120_000, false, false));
        assert!(!c(120_000, false, true));
        assert!(c(600_000, true, true));
    }
}
