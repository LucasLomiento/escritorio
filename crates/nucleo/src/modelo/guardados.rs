//! Agentes guardados: os principais do Claude Code ficam no escritório mesmo depois de a sessão acabar, "parados" na
//! sala deles, até a pessoa remover. Guardados em `<dados>/agentes-guardados.json`. A conversa em si fica onde o
//! Claude Code guarda. Port de `server/model/guardados.ts`.

use std::path::PathBuf;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::log;
use crate::tipos::{Activity, AgentInfo, AgentStats, Ms, TaskItem};

/// Prefixo do id de um agente guardado (nunca colide com "<conta>:<pid>" de um processo vivo).
pub const PREFIXO_GUARDADO: &str = "guardado:";

pub fn id_guardado(account: &str, session_id: &str) -> String {
    format!("{PREFIXO_GUARDADO}{account}:{session_id}")
}

fn chave(account: &str, session_id: &str) -> String {
    format!("{account}\n{session_id}")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Guardado {
    pub account: String,
    pub session_id: String,
    /// Pasta do projeto (a sala).
    pub cwd: String,
    pub name: String,
    pub look: char,
    pub seed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Value>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub tasks: Vec<TaskItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<AgentStats>,
    /// Última atividade (o que estava fazendo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<Activity>,
    pub started_at: Ms,
    /// Último sinal de vida da sessão.
    pub last_event_at: Ms,
}

/// O que se guarda de um agente principal vivo.
pub fn de_agente(a: &AgentInfo, cwd: &str) -> Guardado {
    Guardado {
        account: a.account.clone(),
        session_id: a.session_id.clone(),
        cwd: cwd.into(),
        name: a.name.clone(),
        look: a.look,
        seed: a.seed,
        parts: a.parts.clone(),
        custom: a.custom,
        role: a.role.clone(),
        title: a.title.clone().filter(|t| !t.is_empty()),
        model: a.model.clone().filter(|m| !m.is_empty()),
        tasks: a.tasks.clone(),
        stats: Some(a.stats.clone()),
        activity: a.activity.clone(),
        started_at: a.started_at,
        last_event_at: a.last_event_at,
    }
}

fn valido(x: &Value) -> Option<Guardado> {
    let o = x.as_object()?;
    let s = |k: &str| o.get(k).and_then(Value::as_str);
    let n = |k: &str| o.get(k).is_some_and(Value::is_number);
    let ok = s("account").is_some()
        && s("sessionId").is_some_and(super::projetos::sessao_valida)
        && s("cwd").is_some_and(crate::js::e_absoluto)
        && s("name").is_some()
        && matches!(s("look"), Some("f" | "m"))
        && n("seed")
        && s("role").is_some()
        && o.get("tasks").is_some_and(Value::is_array)
        && n("startedAt")
        && n("lastEventAt");
    if !ok {
        return None;
    }
    serde_json::from_value(x.clone()).ok()
}

#[derive(Debug, Default)]
pub struct AgentesGuardados {
    caminho: Option<PathBuf>,
    itens: IndexMap<String, Guardado>,
    assinaturas: IndexMap<String, String>,
    sujo: bool,
}

impl AgentesGuardados {
    /// `caminho` None = só em memória (testes).
    pub fn new(caminho: Option<PathBuf>) -> Self {
        let mut g = Self { caminho, ..Self::default() };
        let lista = g.caminho.as_deref().and_then(|c| super::ler_json(c).ok().flatten()).and_then(|j| j.get("agentes").cloned());
        for x in lista.as_ref().and_then(Value::as_array).into_iter().flatten() {
            let Some(item) = valido(x) else { continue };
            let k = chave(&item.account, &item.session_id);
            g.assinaturas.insert(k.clone(), serde_json::to_string(&item).unwrap_or_default());
            g.itens.insert(k, item);
        }
        g
    }

    pub fn all(&self) -> Vec<Guardado> {
        self.itens.values().cloned().collect()
    }

    pub fn get(&self, account: &str, session_id: &str) -> Option<&Guardado> {
        self.itens.get(&chave(account, session_id))
    }

    /// Guarda ou atualiza (só marca para gravar se algo mudou).
    pub fn upsert(&mut self, g: Guardado) {
        let k = chave(&g.account, &g.session_id);
        let ass = serde_json::to_string(&g).unwrap_or_default();
        if self.assinaturas.get(&k) == Some(&ass) {
            return;
        }
        self.itens.insert(k.clone(), g);
        self.assinaturas.insert(k, ass);
        self.sujo = true;
    }

    pub fn remove(&mut self, account: &str, session_id: &str) -> bool {
        let k = chave(account, session_id);
        if self.itens.shift_remove(&k).is_none() {
            return false;
        }
        self.assinaturas.shift_remove(&k);
        self.sujo = true;
        true
    }

    /// Fica só com os que passam em `manter` (ao carregar: some quem não tem conversa gravada). Quantos saíram.
    pub fn reter(&mut self, mut manter: impl FnMut(&Guardado) -> bool) -> usize {
        let fora: Vec<String> = self.itens.iter().filter(|(_, g)| !manter(g)).map(|(k, _)| k.clone()).collect();
        for k in &fora {
            self.itens.shift_remove(k);
            self.assinaturas.shift_remove(k);
        }
        if !fora.is_empty() {
            self.sujo = true;
        }
        fora.len()
    }

    pub fn pendente(&self) -> bool {
        self.sujo
    }

    /// Grava agora.
    pub fn flush(&mut self) {
        self.sujo = false;
        let Some(caminho) = &self.caminho else { return };
        let texto = super::json_recuado(&json!({ "agentes": self.all() }), 1);
        if let Err(e) = super::gravar_atomico(caminho, &texto, true) {
            log::aviso_uma_vez(&format!("guardados:{e}"), &format!("Agentes guardados: não consegui gravar {} ({e}).", caminho.display()));
        }
    }
}
