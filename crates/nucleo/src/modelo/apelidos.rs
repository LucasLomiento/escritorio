//! Nomes de sala escolhidos pelo usuário (Renomear), persistidos por pasta em `<dados>/rooms.json`. Sem apelido, a
//! sala usa o nome da pasta ([`super::salas::room_display_names`]); `set_default` dá nomes fixos a pastas conhecidas
//! (as salas fixas com nome). Port de `server/model/room-aliases.ts`.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::log;

pub const ROOM_NAME_MAX: usize = 40;

/// Chave comparável de um caminho (barras normais, sem barra final, sem diferença de maiúsculas).
pub fn path_key(p: &str) -> String {
    crate::js::trim(p).replace('\\', "/").trim_end_matches('/').to_lowercase()
}

#[derive(Debug, Default)]
pub struct RoomAliases {
    file: Option<PathBuf>,
    aliases: HashMap<String, String>,
    defaults: HashMap<String, String>,
}

impl RoomAliases {
    /// `file` None = só em memória (testes).
    pub fn new(file: Option<PathBuf>) -> Self {
        Self { file, ..Self::default() }
    }

    pub fn load(&mut self) {
        let Some(file) = &self.file else { return };
        match super::ler_json(file) {
            Ok(Some(j)) => {
                if let Some(a) = j.get("aliases").and_then(Value::as_object) {
                    for (k, v) in a {
                        if let Some(v) = v.as_str().map(crate::js::trim).filter(|v| !v.is_empty()) {
                            self.aliases.insert(path_key(k), crate::js::corta16(v, ROOM_NAME_MAX).to_string());
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(e) => log::aviso(&format!("rooms.json ilegível ({e}); sem nomes de sala personalizados.")),
        }
    }

    /// Nome fixo para uma pasta quando o usuário não escolheu outro.
    pub fn set_default(&mut self, path: &str, name: &str) {
        self.defaults.insert(path_key(path), name.to_string());
    }

    pub fn get(&self, path: &str) -> Option<String> {
        let k = path_key(path);
        self.aliases.get(&k).or_else(|| self.defaults.get(&k)).cloned()
    }

    /// Define o nome da sala da pasta; vazio volta ao padrão. Devolve o nome em uso.
    pub fn set(&mut self, path: &str, name: &str) -> Option<String> {
        let k = path_key(path);
        let clean = super::limpar_e_cortar(name, ROOM_NAME_MAX);
        if clean.is_empty() {
            self.aliases.remove(&k);
        } else {
            self.aliases.insert(k, clean);
        }
        self.save();
        self.get(path)
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let mut a = Map::new();
        for (k, v) in &self.aliases {
            a.insert(k.clone(), json!(v));
        }
        let texto = super::json_recuado(&json!({ "version": 1, "aliases": a }), 2);
        if let Err(e) = super::gravar_atomico(file, &texto, false) {
            log::aviso(&format!("Não consegui gravar {}: {e}", file.display()));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes::PastaTemp;

    const ASSETS: &str = r"C:\Users\x\.escritorio\assets";
    const DASH: &str = r"C:\repos\dash";

    #[test]
    fn padrao_apelido_por_pasta_vazio_volta_ao_padrao_e_persiste() {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("rooms.json");
        let mut a = RoomAliases::new(Some(file.clone()));
        a.set_default(ASSETS, "Arquiteto");
        assert_eq!(a.get("c:/users/x/.escritorio/assets/").as_deref(), Some("Arquiteto"));
        assert_eq!(a.set(DASH, "  Painel   do  Dash ").as_deref(), Some("Painel do Dash"));
        assert_eq!(a.set(ASSETS, "Oficina").as_deref(), Some("Oficina"));
        let mut b = RoomAliases::new(Some(file));
        b.load();
        assert_eq!(b.get("c:/repos/dash").as_deref(), Some("Painel do Dash"));
        b.set_default(ASSETS, "Arquiteto");
        assert_eq!(b.set(ASSETS, "").as_deref(), Some("Arquiteto"));
        assert_eq!(b.get("/outro"), None);
    }
}
