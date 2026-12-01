//! Nomes das conversas: cada agente principal aparece pelo título da conversa. A pessoa pode renomear pelo
//! Escritório: o nome escolhido fica aqui, por conta e sessão, em `<dados>/titulos.json`, e passa na frente do título.
//! Port de `server/model/titulos.ts`.

use std::path::PathBuf;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::log;
use crate::tipos::Ms;

pub const TITULO_MAX: usize = 80;
const MAX_ENTRADAS: usize = 2_000;

fn chave(account: &str, session_id: &str) -> String {
    format!("{account}\n{session_id}")
}

/// Título limpo (espaços juntos, sem quebras), cortado no máximo; vazio = sem título próprio.
pub fn limpar_titulo(t: &str) -> String {
    super::limpar_e_cortar(t, TITULO_MAX)
}

#[derive(Debug, Default)]
pub struct TitulosProprios {
    arquivo: Option<PathBuf>,
    mapa: IndexMap<String, (String, Ms)>,
}

impl TitulosProprios {
    /// `arquivo` None = só em memória (testes).
    pub fn new(arquivo: Option<PathBuf>) -> Self {
        Self { arquivo, mapa: IndexMap::new() }
    }

    pub fn load(&mut self) {
        let Some(arquivo) = &self.arquivo else { return };
        match super::ler_json(arquivo) {
            Ok(Some(j)) => {
                if let Some(t) = j.get("titulos").and_then(Value::as_object) {
                    for (k, v) in t {
                        let Some(titulo) = v.get("titulo").and_then(Value::as_str) else { continue };
                        let limpo = limpar_titulo(titulo);
                        if !limpo.is_empty() {
                            let at = v.get("at").and_then(Value::as_f64).map_or(0, |f| f as Ms);
                            self.mapa.insert(k.clone(), (limpo, at));
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(e) => log::aviso(&format!("titulos.json ilegível ({e}); sem nomes de conversa escolhidos.")),
        }
    }

    pub fn get(&self, account: &str, session_id: &str) -> Option<&str> {
        self.mapa.get(&chave(account, session_id)).map(|(t, _)| t.as_str())
    }

    /// Define o nome da conversa; vazio volta ao título automático. Devolve o nome em uso (ou None).
    pub fn set(&mut self, account: &str, session_id: &str, titulo: &str, agora: Ms) -> Option<String> {
        let t = limpar_titulo(titulo);
        let k = chave(account, session_id);
        if t.is_empty() {
            self.mapa.shift_remove(&k);
        } else {
            self.mapa.insert(k, (t.clone(), agora));
        }
        if self.mapa.len() > MAX_ENTRADAS {
            let mut velhos: Vec<(String, Ms)> = self.mapa.iter().map(|(k, (_, at))| (k.clone(), *at)).collect();
            velhos.sort_by_key(|(_, at)| *at);
            for (k, _) in velhos.into_iter().take(self.mapa.len() - MAX_ENTRADAS) {
                self.mapa.shift_remove(&k);
            }
        }
        self.save();
        (!t.is_empty()).then_some(t)
    }

    fn save(&self) {
        let Some(arquivo) = &self.arquivo else { return };
        let mut m = Map::new();
        for (k, (t, at)) in &self.mapa {
            m.insert(k.clone(), json!({ "titulo": t, "at": at }));
        }
        let texto = super::json_recuado(&json!({ "version": 1, "titulos": m }), 1);
        if let Err(e) = super::gravar_atomico(arquivo, &texto, false) {
            log::aviso(&format!("Não consegui gravar {}: {e}", arquivo.display()));
        }
    }
}
