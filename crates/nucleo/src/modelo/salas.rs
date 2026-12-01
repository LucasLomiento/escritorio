//! Salas do escritório: identidade (cwd normalizado), nome exibido e posição (slot) no prédio.
//! Port de `server/model/rooms.ts`.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::tipos::Ms;

/// cwd normalizado: sem barras repetidas nem barra final.
pub fn normalize_cwd(cwd: &str) -> String {
    let mut p = String::with_capacity(cwd.len());
    for c in crate::js::trim(cwd).chars() {
        if c == '/' && p.ends_with('/') {
            continue;
        }
        p.push(c);
    }
    if crate::js::len16(&p) > 1 {
        let sem = p.trim_end_matches('/');
        return sem.to_string();
    }
    p
}

fn segments(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).filter(|s| !s.is_empty()).collect()
}

/// Nome de cada sala: o basename do caminho; salas com o mesmo basename ganham o(s) diretório(s)
/// pai até ficarem distintas (ex.: "applications/app" e "outro/app").
pub fn room_display_names(rooms: &IndexMap<String, String>) -> HashMap<String, String> {
    let segs: HashMap<&str, Vec<&str>> = rooms.iter().map(|(id, path)| (id.as_str(), segments(path))).collect();
    let mut depth: HashMap<&str, usize> = rooms.keys().map(|id| (id.as_str(), 1)).collect();
    let name_of = |id: &str, depth: &HashMap<&str, usize>| -> String {
        let s = &segs[id];
        if s.is_empty() {
            let p = &rooms[id];
            return if p.is_empty() { "/".into() } else { p.clone() };
        }
        let d = depth[id].min(s.len());
        s[s.len() - d..].join("/")
    };
    for _ in 0..16 {
        let mut groups: IndexMap<String, Vec<&str>> = IndexMap::new();
        for id in rooms.keys() {
            groups.entry(name_of(id, &depth)).or_default().push(id);
        }
        let mut grew = false;
        for ids in groups.values() {
            if ids.len() < 2 {
                continue;
            }
            for id in ids {
                if depth[id] < segs[id].len() {
                    *depth.get_mut(id).unwrap() += 1;
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    rooms.keys().map(|id| (id.clone(), name_of(id, &depth))).collect()
}

/// Distribui slots: a sala nova pega o menor slot livre que não esteja em espera.
/// Um slot liberado só volta a ser usado após `cooldown_ms` (tempo da animação de saída).
#[derive(Debug)]
pub struct SlotAllocator {
    slots: IndexMap<String, u32>,
    freed_at: HashMap<u32, Ms>,
    cooldown_ms: Ms,
}

impl SlotAllocator {
    pub fn new(cooldown_ms: Ms) -> Self {
        Self { slots: IndexMap::new(), freed_at: HashMap::new(), cooldown_ms }
    }

    /// Ajusta as alocações ao conjunto atual de salas. Devolve true se algo mudou.
    pub fn sync<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>, now: Ms) -> bool {
        let live: IndexMap<&str, ()> = ids.into_iter().map(|i| (i, ())).collect();
        let mut changed = false;
        let saem: Vec<(String, u32)> = self.slots.iter().filter(|(id, _)| !live.contains_key(id.as_str())).map(|(id, s)| (id.clone(), *s)).collect();
        for (id, slot) in saem {
            self.slots.shift_remove(&id);
            self.freed_at.insert(slot, now);
            changed = true;
        }
        for id in live.keys() {
            if self.slots.contains_key(*id) {
                continue;
            }
            let slot = self.first_free(now);
            self.slots.insert(id.to_string(), slot);
            changed = true;
        }
        changed
    }

    pub fn slot_of(&self, id: &str) -> Option<u32> {
        self.slots.get(id).copied()
    }

    fn first_free(&mut self, now: Ms) -> u32 {
        let used: HashSet<u32> = self.slots.values().copied().collect();
        let mut slot = 0u32;
        loop {
            if !used.contains(&slot) {
                match self.freed_at.get(&slot) {
                    Some(freed) if now - freed < self.cooldown_ms => {}
                    _ => {
                        self.freed_at.remove(&slot);
                        return slot;
                    }
                }
            }
            slot += 1;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    // model.test.ts: SlotAllocator e salas
    #[test]
    fn menor_slot_livre_estavel_enquanto_a_sala_existe() {
        let mut s = SlotAllocator::new(30_000);
        s.sync(["a", "b", "c"], 0);
        assert_eq!(["a", "b", "c"].map(|id| s.slot_of(id)), [Some(0), Some(1), Some(2)]);
        s.sync(["c", "a", "b"], 1);
        assert_eq!(s.slot_of("c"), Some(2));
    }

    #[test]
    fn slot_liberado_so_volta_a_ser_usado_depois_do_cooldown() {
        let mut s = SlotAllocator::new(30_000);
        s.sync(["a", "b"], 0);
        s.sync(["b"], 1_000);
        s.sync(["b", "c"], 2_000);
        assert_eq!(s.slot_of("c"), Some(2));
        s.sync(["b", "c", "d"], 31_000);
        assert_eq!(s.slot_of("d"), Some(0));
    }

    #[test]
    fn normaliza_o_cwd() {
        assert_eq!(normalize_cwd("/a//b/"), "/a/b");
        assert_eq!(normalize_cwd("/"), "/");
    }

    #[test]
    fn desambigua_basenames_repetidos_com_o_diretorio_pai() {
        let rooms: IndexMap<String, String> =
            [("1", "/p/empresa/applications/app"), ("2", "/p/outro/app"), ("3", "/p/escritorio")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        let n = room_display_names(&rooms);
        assert_eq!(["1", "2", "3"].map(|k| n[k].as_str()), ["applications/app", "outro/app", "escritorio"]);
    }
}
