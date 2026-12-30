//! Projetos dentro de uma sala: a pessoa cria e põe as conversas da sala em cada um. Um projeto pode ter uma subpasta.
//! Guardados em `<dados>/projetos.json`. A conversa é a unidade: o projeto fica preso a conta + id da sessão; um
//! terminal novo ainda sem sessão fica preso ao id do agente até a sessão aparecer. Port de `server/model/projetos.ts`.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use super::salas::normalize_cwd;
use crate::log;
use crate::tipos::{Ms, ProjectInfo};

pub const PROJETO_NOME_MAX: usize = 40;

fn chave(account: &str, session_id: &str) -> String {
    format!("{account}\n{session_id}")
}

/// `^[0-9a-f-]{8,64}$` (sem diferenciar caixa): um id de sessão do Claude Code.
pub(crate) fn sessao_valida(s: &str) -> bool {
    (8..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Projeto {
    pub id: String,
    /// Sala (o id dela: a pasta normalizada).
    pub sala: String,
    pub nome: String,
    /// Subpasta da sala, relativa, com "/" (já validada por quem cria).
    pub pasta: Option<String>,
    pub criado_em: Ms,
}

pub fn limpar_nome(nome: &str) -> String {
    super::limpar_e_cortar(nome, PROJETO_NOME_MAX)
}

fn valido(p: &Value) -> Option<Projeto> {
    let id = p.get("id")?.as_str()?;
    if !(6..=32).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return None;
    }
    let sala = p.get("sala")?.as_str()?;
    if !crate::js::e_absoluto(sala) {
        return None;
    }
    let nome = p.get("nome")?.as_str()?;
    if crate::js::trim(nome).is_empty() {
        return None;
    }
    let pasta = match p.get("pasta") {
        None => None,
        Some(v) => {
            let s = v.as_str()?;
            // relativa à sala, sem subir (no Windows, sem disco: `C:x`)
            if crate::js::e_absoluto(s) || s.split(crate::js::SEPARADORES).any(|x| x == "..") || (cfg!(windows) && s.contains(':')) {
                return None;
            }
            Some(s.to_string())
        }
    };
    let criado_em = p.get("criadoEm")?.as_f64()? as Ms;
    Some(Projeto { id: id.into(), sala: sala.into(), nome: limpar_nome(nome), pasta, criado_em })
}

/// 12 dígitos hexadecimais aleatórios (o `randomBytes(6).toString('hex')` do TS).
fn id_aleatorio() -> String {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:012x}", h.finish() & 0xffff_ffff_ffff)
}

#[derive(Debug, Default)]
pub struct Projetos {
    arquivo: Option<PathBuf>,
    projetos: IndexMap<String, Projeto>,
    /// conta + sessão -> projeto (gravado).
    sessoes: IndexMap<String, String>,
    /// id do agente -> projeto (só em memória).
    agentes: HashMap<String, String>,
    /// conta + sessão -> sala para onde a pessoa levou a conversa (gravado). A pasta da conversa não muda: ela continua
    /// (e é retomada) onde começou; a sala é só onde ela aparece.
    salas: IndexMap<String, String>,
    /// id do agente -> sala (só em memória, até a sessão aparecer).
    salas_agentes: HashMap<String, String>,
    sujo: bool,
    agora: Ms,
}

impl Projetos {
    /// `arquivo` None = só em memória (testes).
    pub fn new(arquivo: Option<PathBuf>) -> Self {
        let mut p = Self { arquivo, ..Self::default() };
        let Some(arquivo) = p.arquivo.clone() else { return p };
        match super::ler_json(&arquivo) {
            Ok(Some(j)) => {
                for x in j.get("projetos").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(proj) = valido(x) {
                        p.projetos.insert(proj.id.clone(), proj);
                    }
                }
                for (k, v) in j.get("sessoes").and_then(Value::as_object).into_iter().flatten() {
                    if let Some(v) = v.as_str().filter(|v| p.projetos.contains_key(*v)) {
                        p.sessoes.insert(k.clone(), v.to_string());
                    }
                }
                for (k, v) in j.get("salas").and_then(Value::as_object).into_iter().flatten() {
                    if let Some(v) = v.as_str().filter(|v| v.starts_with('/')) {
                        p.salas.insert(k.clone(), normalize_cwd(v));
                    }
                }
            }
            Ok(None) => {}
            Err(e) => log::aviso(&format!("projetos.json ilegível ({e}); começando sem projetos.")),
        }
        p
    }

    pub fn set_agora(&mut self, agora: Ms) {
        self.agora = agora;
    }

    pub fn get(&self, id: &str) -> Option<&Projeto> {
        self.projetos.get(id)
    }

    /// Projetos da sala, na ordem de criação.
    pub fn da_sala(&self, sala: &str) -> Vec<Projeto> {
        let k = normalize_cwd(sala);
        let mut v: Vec<Projeto> = self.projetos.values().filter(|p| p.sala == k).cloned().collect();
        v.sort_by(|a, b| a.criado_em.cmp(&b.criado_em).then_with(|| crate::js::compara_como_locale(&a.id, &b.id)));
        v
    }

    /// Salas com algum projeto (ficam no escritório mesmo vazias).
    pub fn salas(&self) -> Vec<String> {
        let mut vistas = HashSet::new();
        self.projetos.values().filter(|p| vistas.insert(p.sala.clone())).map(|p| p.sala.clone()).collect()
    }

    /// Como vai no snapshot.
    pub fn info(p: &Projeto) -> ProjectInfo {
        ProjectInfo { id: p.id.clone(), name: p.nome.clone(), folder: p.pasta.clone() }
    }

    pub fn criar(&mut self, sala: &str, nome: &str, pasta: Option<&str>) -> Result<Projeto, String> {
        let n = limpar_nome(nome);
        if n.is_empty() {
            return Err(tr!("o grupo precisa de um nome").into());
        }
        let mut id = id_aleatorio();
        while self.projetos.contains_key(&id) {
            id = id_aleatorio();
        }
        // dois criados no mesmo milissegundo ficam na ordem em que chegaram
        let ultimo = self.da_sala(sala).iter().map(|p| p.criado_em).max().unwrap_or(0).max(0);
        let p = Projeto { id: id.clone(), sala: normalize_cwd(sala), nome: n, pasta: pasta.filter(|x| !x.is_empty()).map(String::from), criado_em: self.agora.max(ultimo + 1) };
        self.projetos.insert(id, p.clone());
        self.sujo = true;
        Ok(p)
    }

    /// Muda o nome e/ou a subpasta (`pasta` vazia tira a subpasta).
    pub fn editar(&mut self, id: &str, nome: Option<&str>, pasta: Option<&str>) -> Result<Option<Projeto>, String> {
        let Some(p) = self.projetos.get_mut(id) else { return Ok(None) };
        if let Some(nome) = nome {
            let n = limpar_nome(nome);
            if n.is_empty() {
                return Err(tr!("o grupo precisa de um nome").into());
            }
            p.nome = n;
        }
        if let Some(pasta) = pasta {
            p.pasta = (!pasta.is_empty()).then(|| pasta.to_string());
        }
        let p = p.clone();
        self.sujo = true;
        Ok(Some(p))
    }

    /// Apaga o projeto; as conversas dele voltam para "Sem grupo".
    pub fn apagar(&mut self, id: &str) -> bool {
        if self.projetos.shift_remove(id).is_none() {
            return false;
        }
        self.sessoes.retain(|_, v| v != id);
        self.agentes.retain(|_, v| v != id);
        self.sujo = true;
        true
    }

    /// Põe a conversa no projeto (None tira). Sem sessão ainda, vale pelo id do agente até a sessão aparecer.
    pub fn atribuir(&mut self, agent_id: &str, account: Option<&str>, session_id: Option<&str>, projeto: Option<&str>) -> Result<(), String> {
        if let Some(p) = projeto
            && !self.projetos.contains_key(p)
        {
            return Err(tr!("grupo não encontrado").into());
        }
        match projeto {
            Some(p) => {
                self.agentes.insert(agent_id.to_string(), p.to_string());
            }
            None => {
                self.agentes.remove(agent_id);
            }
        }
        if let (Some(a), Some(s)) = (account.filter(|a| !a.is_empty()), session_id.filter(|s| !s.is_empty()))
            && sessao_valida(s)
        {
            let k = chave(a, s);
            match projeto {
                Some(p) => {
                    self.sessoes.insert(k, p.to_string());
                }
                None => {
                    self.sessoes.shift_remove(&k);
                }
            }
            self.sujo = true;
        }
        Ok(())
    }

    /// Projeto da conversa do agente. A sessão manda; sem ela registrada, vale o que foi preso ao id do agente.
    pub fn do_agente(&mut self, agent_id: &str, account: &str, session_id: &str) -> Option<String> {
        let vale_sessao = !session_id.is_empty() && sessao_valida(session_id);
        let k = if vale_sessao { chave(account, session_id) } else { String::new() };
        if vale_sessao && let Some(da_sessao) = self.sessoes.get(&k).cloned() {
            if self.agentes.get(agent_id) != Some(&da_sessao) {
                self.agentes.insert(agent_id.to_string(), da_sessao.clone());
            }
            return Some(da_sessao);
        }
        let do_id = self.agentes.get(agent_id).cloned()?;
        if !self.projetos.contains_key(&do_id) {
            return None;
        }
        if vale_sessao {
            self.sessoes.insert(k, do_id.clone());
            self.sujo = true;
        }
        Some(do_id)
    }

    /// Esquece o id do agente (o processo saiu); a sessão continua no projeto (e na sala).
    pub fn soltar_agente(&mut self, agent_id: &str) {
        self.agentes.remove(agent_id);
        self.salas_agentes.remove(agent_id);
    }

    /// Leva a conversa para outra sala (`None` = de volta à sala da pasta dela). Sem sessão ainda, vale pelo id do
    /// agente até a sessão aparecer (como o projeto).
    pub fn levar_para_sala(&mut self, agent_id: &str, account: Option<&str>, session_id: Option<&str>, sala: Option<&str>) {
        match sala {
            Some(s) => {
                self.salas_agentes.insert(agent_id.to_string(), normalize_cwd(s));
            }
            None => {
                self.salas_agentes.remove(agent_id);
            }
        }
        if let (Some(a), Some(s)) = (account.filter(|a| !a.is_empty()), session_id.filter(|s| !s.is_empty()))
            && sessao_valida(s)
        {
            let k = chave(a, s);
            match sala {
                Some(x) => {
                    self.salas.insert(k, normalize_cwd(x));
                }
                None => {
                    self.salas.shift_remove(&k);
                }
            }
            self.sujo = true;
        }
    }

    /// A sala para onde a conversa foi levada (None = a da pasta dela). A sessão manda; sem ela registrada, vale o que
    /// foi preso ao id do agente (e passa para a sessão, como depois de um /clear).
    pub fn sala_do_agente(&mut self, agent_id: &str, account: &str, session_id: &str) -> Option<String> {
        let vale_sessao = !session_id.is_empty() && sessao_valida(session_id);
        let k = if vale_sessao { chave(account, session_id) } else { String::new() };
        if vale_sessao && let Some(da_sessao) = self.salas.get(&k).cloned() {
            if self.salas_agentes.get(agent_id) != Some(&da_sessao) {
                self.salas_agentes.insert(agent_id.to_string(), da_sessao.clone());
            }
            return Some(da_sessao);
        }
        let do_id = self.salas_agentes.get(agent_id).cloned()?;
        if vale_sessao {
            self.salas.insert(k, do_id.clone());
            self.sujo = true;
        }
        Some(do_id)
    }

    /// A sala da conversa guardada (sem processo): só pela sessão.
    pub fn sala_da_sessao(&self, account: &str, session_id: &str) -> Option<String> {
        self.salas.get(&chave(account, session_id)).cloned()
    }

    /// O projeto da conversa, só pela sessão.
    pub fn projeto_da_sessao(&self, account: &str, session_id: &str) -> Option<String> {
        self.sessoes.get(&chave(account, session_id)).cloned()
    }

    /// A conversa saiu do escritório (removida ou demitida): esquece a sala para onde foi levada.
    pub fn esquecer_sala(&mut self, agent_id: &str, account: &str, session_id: &str) {
        self.salas_agentes.remove(agent_id);
        if self.salas.shift_remove(&chave(account, session_id)).is_some() {
            self.sujo = true;
        }
    }

    /// A sala foi removida: as conversas levadas para ela voltam para a sala da pasta delas.
    pub fn soltar_sala(&mut self, sala: &str) {
        let k = normalize_cwd(sala);
        let antes = self.salas.len();
        self.salas.retain(|_, v| *v != k);
        self.salas_agentes.retain(|_, v| *v != k);
        if self.salas.len() != antes {
            self.sujo = true;
        }
    }

    pub fn pendente(&self) -> bool {
        self.sujo
    }

    /// Grava agora.
    pub fn flush(&mut self) {
        self.sujo = false;
        let Some(arquivo) = &self.arquivo else { return };
        let projetos: Vec<Value> = self
            .projetos
            .values()
            .map(|p| {
                let mut o = Map::new();
                o.insert("id".into(), json!(p.id));
                o.insert("sala".into(), json!(p.sala));
                o.insert("nome".into(), json!(p.nome));
                if let Some(pasta) = &p.pasta {
                    o.insert("pasta".into(), json!(pasta));
                }
                o.insert("criadoEm".into(), json!(p.criado_em));
                Value::Object(o)
            })
            .collect();
        let sessoes: Map<String, Value> = self.sessoes.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        let mut tudo = json!({ "version": 1, "projetos": projetos, "sessoes": sessoes });
        if !self.salas.is_empty() {
            tudo["salas"] = Value::Object(self.salas.iter().map(|(k, v)| (k.clone(), json!(v))).collect());
        }
        let texto = super::json_recuado(&tudo, 1);
        if let Err(e) = super::gravar_atomico(arquivo, &texto, true) {
            log::aviso_uma_vez(&format!("projetos:{e}"), &format!("Projetos: não consegui gravar {} ({e}).", arquivo.display()));
        }
    }
}
