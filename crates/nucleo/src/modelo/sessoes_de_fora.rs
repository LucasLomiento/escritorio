//! Sessões do Claude Code abertas fora do Escritório: não aparecem sozinhas na barra lateral. Ficam numa lista à parte
//! e entram quando a pessoa importa. Guarda, em `<dados>/sessoes-de-fora.json`, as importadas e as ignoradas (por conta
//! e sessão) e a opção "mostrar todas". Port de `server/model/sessoes-de-fora.ts`.

use std::cell::RefCell;
use std::path::PathBuf;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::log;
use crate::tipos::Ms;

/// Importada ou ignorada há mais que isso (e sem uso) sai do arquivo.
const VALIDADE_MS: Ms = 120 * 24 * 3_600_000;
const MAX_ENTRADAS: usize = 4_000;

fn chave(account: &str, session_id: &str) -> String {
    format!("{account}\n{session_id}")
}

#[derive(Debug, Default)]
pub struct SessoesDeFora {
    arquivo: Option<PathBuf>,
    /// Consultar renova a data (como o TS), por isso fica atrás de um RefCell.
    importadas: RefCell<IndexMap<String, Ms>>,
    ignoradas: IndexMap<String, Ms>,
    todas: bool,
    agora: Ms,
}

impl SessoesDeFora {
    /// `arquivo` None = só em memória (testes).
    pub fn new(arquivo: Option<PathBuf>) -> Self {
        Self { arquivo, ..Self::default() }
    }

    pub fn set_agora(&mut self, agora: Ms) {
        self.agora = agora;
    }

    pub fn load(&mut self) {
        let Some(arquivo) = &self.arquivo else { return };
        match super::ler_json(arquivo) {
            Ok(Some(j)) => {
                self.todas = j.get("mostrarTodas") == Some(&Value::Bool(true));
                let limite = self.agora - VALIDADE_MS;
                let ler = |campo: &str| -> IndexMap<String, Ms> {
                    j.get(campo)
                        .and_then(Value::as_object)
                        .map(|m| m.iter().filter_map(|(k, v)| v.as_f64().map(|at| (k.clone(), at as Ms))).filter(|(_, at)| *at > limite).collect())
                        .unwrap_or_default()
                };
                *self.importadas.get_mut() = ler("importadas");
                self.ignoradas = ler("ignoradas");
            }
            Ok(None) => {}
            Err(e) => log::aviso(&format!("sessoes-de-fora.json ilegível ({e}); nenhuma sessão de fora importada.")),
        }
    }

    /// Toda sessão de fora aparece sozinha (o jeito antigo).
    pub fn mostrar_todas(&self) -> bool {
        self.todas
    }

    pub fn set_mostrar_todas(&mut self, v: bool) {
        self.todas = v;
        self.save();
    }

    /// Muda só em memória (configuração vinda de fora, sem gravar).
    pub fn set_mostrar_todas_sem_gravar(&mut self, v: bool) {
        self.todas = v;
    }

    pub fn importada(&self, account: &str, session_id: &str) -> bool {
        let k = chave(account, session_id);
        let mut m = self.importadas.borrow_mut();
        match m.get_mut(&k) {
            Some(at) => {
                *at = self.agora;
                true
            }
            None => false,
        }
    }

    pub fn ignorada(&self, account: &str, session_id: &str) -> bool {
        self.ignoradas.contains_key(&chave(account, session_id))
    }

    pub fn importar(&mut self, account: &str, session_id: &str) {
        let k = chave(account, session_id);
        self.importadas.get_mut().insert(k.clone(), self.agora);
        self.ignoradas.shift_remove(&k);
        self.save();
    }

    pub fn ignorar(&mut self, account: &str, session_id: &str) {
        self.ignoradas.insert(chave(account, session_id), self.agora);
        self.save();
    }

    fn save(&mut self) {
        for m in [self.importadas.get_mut(), &mut self.ignoradas] {
            if m.len() <= MAX_ENTRADAS {
                continue;
            }
            let mut v: Vec<(String, Ms)> = m.iter().map(|(k, at)| (k.clone(), *at)).collect();
            v.sort_by_key(|(_, at)| *at);
            let sobra = m.len() - MAX_ENTRADAS;
            for (k, _) in v.into_iter().take(sobra) {
                m.shift_remove(&k);
            }
        }
        let Some(arquivo) = &self.arquivo else { return };
        let mapa = |m: &IndexMap<String, Ms>| Value::Object(m.iter().map(|(k, at)| (k.clone(), json!(at))).collect::<Map<_, _>>());
        let j = json!({ "version": 1, "mostrarTodas": self.todas, "importadas": mapa(&self.importadas.borrow()), "ignoradas": mapa(&self.ignoradas) });
        if let Err(e) = super::gravar_atomico(arquivo, &super::json_recuado(&j, 1), false) {
            log::aviso(&format!("Não consegui gravar {}: {e}", arquivo.display()));
        }
    }
}
