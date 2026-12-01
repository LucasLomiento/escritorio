//! Ajudantes dos testes: pasta temporária e linhas JSONL SINTÉTICAS no formato dos transcripts do Claude Code
//! (o `server/test/fixtures.ts` do app original). Nada aqui vem de conversas reais.

use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::js;
use crate::tipos::Ms;

/// Pasta temporária própria do teste, apagada no fim.
pub(crate) struct PastaTemp {
    pub dir: PathBuf,
}

impl PastaTemp {
    pub fn nova() -> Self {
        let base = std::env::temp_dir();
        loop {
            let dir = base.join(format!("escritorio-rs-nucleo-{}-{}", std::process::id(), js::proximo()));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Self { dir },
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("pasta temporária: {e}"),
            }
        }
    }
}

impl Drop for PastaTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn uuid() -> String {
    format!("00000000-0000-4000-8000-{:012}", js::proximo())
}

fn ts(at: Ms) -> String {
    js::ms_para_iso(at)
}

#[derive(Clone, Default)]
pub(crate) struct LineOpts {
    pub at: Option<Ms>,
    pub session_id: Option<&'static str>,
    pub agent_id: Option<&'static str>,
    pub git_branch: Option<&'static str>,
    // assistant
    pub msg_id: Option<&'static str>,
    /// None = stop_reason null (o padrão).
    pub stop: Option<&'static str>,
    pub usage: Option<Value>,
    pub model: Option<&'static str>,
    // result
    pub error: bool,
    pub tool_use_result: Option<Value>,
    pub extra_text: Option<String>,
}

pub(crate) fn at(at: Ms) -> LineOpts {
    LineOpts { at: Some(at), ..LineOpts::default() }
}

fn base(kind: &str, o: &LineOpts) -> Map<String, Value> {
    let mut rec = Map::new();
    rec.insert("type".into(), json!(kind));
    rec.insert("uuid".into(), json!(uuid()));
    rec.insert("timestamp".into(), json!(ts(o.at.unwrap_or_else(js::agora_ms))));
    rec.insert("sessionId".into(), json!(o.session_id.unwrap_or("sess-teste")));
    rec.insert("cwd".into(), json!("/projetos/demo"));
    rec.insert("gitBranch".into(), json!(o.git_branch.unwrap_or("main")));
    rec.insert("isSidechain".into(), json!(o.agent_id.is_some()));
    if let Some(a) = o.agent_id {
        rec.insert("agentId".into(), json!(a));
    }
    rec
}

fn com(mut rec: Map<String, Value>, extra: Value) -> String {
    if let Value::Object(m) = extra {
        rec.extend(m);
    }
    Value::Object(rec).to_string()
}

pub(crate) mod l {
    use super::*;

    pub fn prompt(text: &str, o: LineOpts) -> String {
        com(base("user", &o), json!({ "message": { "role": "user", "content": text } }))
    }

    pub fn meta(text: &str, o: LineOpts) -> String {
        com(base("user", &o), json!({ "isMeta": true, "message": { "role": "user", "content": text } }))
    }

    pub fn assistant(blocks: Vec<Value>, o: LineOpts) -> String {
        let n = js::proximo();
        let request = format!("req_{}", o.msg_id.map_or(n.to_string(), String::from));
        let id = o.msg_id.map_or_else(|| format!("msg_{}", js::proximo()), String::from);
        let usage = o.usage.clone().unwrap_or(json!({ "input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 100, "cache_creation_input_tokens": 0 }));
        com(
            base("assistant", &o),
            json!({
                "requestId": request,
                "message": {
                    "id": id,
                    "role": "assistant",
                    "model": o.model.unwrap_or("claude-teste-1"),
                    "content": blocks,
                    "stop_reason": o.stop,
                    "usage": usage,
                },
            }),
        )
    }

    pub fn thinking() -> Value {
        json!({ "type": "thinking", "thinking": "hmm", "signature": "x" })
    }

    pub fn text(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    pub fn tool(id: &str, name: &str, input: Value) -> Value {
        json!({ "type": "tool_use", "id": id, "name": name, "input": input })
    }

    pub fn result(id: &str, content: &str, o: LineOpts) -> String {
        let mut bloco = json!({ "type": "tool_result", "tool_use_id": id, "content": content });
        if o.error {
            bloco["is_error"] = json!(true);
        }
        let mut blocks = vec![bloco];
        if let Some(extra) = &o.extra_text {
            blocks.push(json!({ "type": "text", "text": extra }));
        }
        let mut rec = base("user", &o);
        rec.insert("message".into(), json!({ "role": "user", "content": blocks }));
        if let Some(tur) = &o.tool_use_result {
            rec.insert("toolUseResult".into(), tur.clone());
        }
        Value::Object(rec).to_string()
    }

    pub fn system(subtype: &str, extra: Value, o: LineOpts) -> String {
        let mut rec = base("system", &o);
        rec.insert("subtype".into(), json!(subtype));
        com(rec, extra)
    }

    /// Linhas de metadados sem timestamp (custom-title, ai-title, cost-state...).
    pub fn raw(kind: &str, fields: Value) -> String {
        let mut rec = Map::new();
        rec.insert("type".into(), json!(kind));
        rec.insert("sessionId".into(), json!("sess-teste"));
        com(rec, fields)
    }

    pub fn notification(tool_use_id: &str, status: &str, summary: &str, o: LineOpts) -> String {
        let text = format!(
            "<task-notification>\n<task-id>t1</task-id>\n<tool-use-id>{tool_use_id}</tool-use-id>\n<status>{status}</status>\n<summary>{summary}</summary>\n</task-notification>"
        );
        com(base("user", &o), json!({ "origin": { "kind": "task-notification" }, "message": { "role": "user", "content": text } }))
    }

    /// Começo do transcript de um fork, como o Claude Code grava: a referência ao contexto do pai, a
    /// CÓPIA da chamada Agent do pai (mesmo tool_use id do meta.json) e o resultado dela ("Fork
    /// started…") com a instrução do fork depois do bloco <fork-boilerplate>.
    pub fn fork_start(agent_id: &'static str, tool_use_id: &str, directive: &str, o: LineOpts) -> Vec<String> {
        let r = json!({ "type": "fork-context-ref", "agentId": agent_id, "parentSessionId": o.session_id.unwrap_or("sess-teste"), "parentLastUuid": uuid(), "contextLength": 42 })
            .to_string();
        let spawn_opts = LineOpts { agent_id: Some(agent_id), stop: Some("tool_use"), ..o.clone() };
        let mut spawn: Value = serde_json::from_str(&assistant(
            vec![tool(tool_use_id, "Agent", json!({ "description": "x", "subagent_type": "fork", "prompt": directive, "run_in_background": true }))],
            spawn_opts,
        ))
        .unwrap();
        spawn["parentUuid"] = Value::Null;
        let text = format!("<fork-boilerplate>\nYou are a worker fork. Do the directive.\n</fork-boilerplate>\n\nYour directive: {directive}");
        vec![
            r,
            spawn.to_string(),
            result(tool_use_id, "Fork started — processing in background", LineOpts { agent_id: Some(agent_id), extra_text: Some(text), ..o }),
        ]
    }

    /// Bash em segundo plano lançado: tool_result com o id da tarefa (como o Claude Code grava).
    pub fn bg_launched(tool_use_id: &str, task_id: &str, o: LineOpts) -> String {
        result(
            tool_use_id,
            &format!("Command running in background with ID: {task_id}. Output is being written to: /tmp/tasks/{task_id}.output"),
            LineOpts {
                tool_use_result: Some(json!({ "stdout": "", "stderr": "", "interrupted": false, "isImage": false, "noOutputExpected": false, "backgroundTaskId": task_id })),
                ..o
            },
        )
    }

    pub enum Via {
        Queue,
        Message,
    }

    /// Fim de um shell em segundo plano: Queue = linha queue-operation (enqueue, no momento em que termina);
    /// Message = a notificação entregue ao agente como mensagem user.
    pub fn shell_notification(via: Via, task_id: &str, tool_use_id: Option<&str>, status: &str, summary: Option<&str>, o: LineOpts) -> String {
        let mut partes = vec!["<task-notification>".to_string(), format!("<task-id>{task_id}</task-id>")];
        if let Some(t) = tool_use_id {
            partes.push(format!("<tool-use-id>{t}</tool-use-id>"));
        }
        partes.push(format!("<output-file>/tmp/tasks/{task_id}.output</output-file>"));
        partes.push(format!("<status>{status}</status>"));
        partes.push(format!("<summary>{}</summary>", summary.map_or(format!("Background command \"x\" {status}"), String::from)));
        partes.push("</task-notification>".into());
        let text = partes.join("\n");
        match via {
            Via::Queue => json!({
                "type": "queue-operation",
                "operation": "enqueue",
                "timestamp": ts(o.at.unwrap_or_else(js::agora_ms)),
                "sessionId": o.session_id.unwrap_or("sess-teste"),
                "content": text,
            })
            .to_string(),
            Via::Message => com(base("user", &o), json!({ "origin": { "kind": "task-notification" }, "message": { "role": "user", "content": text } })),
        }
    }
}
