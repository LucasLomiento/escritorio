//! Salas do escritório: identidade (cwd normalizado), nome exibido e posição (slot) no prédio.
//! Port de `server/model/rooms.ts`.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::tipos::Ms;

/// cwd normalizado: sem barras repetidas nem barra final. No Windows as duas barras contam (o `\\servidor` do começo
/// fica), a raiz do disco guarda a barra (`C:\`) e a letra do disco vai para maiúscula: o mesmo projeto aberto como
/// `c:\x` (pelo VS Code) e `C:\x` (pelo terminal) é uma sala só.
pub fn normalize_cwd(cwd: &str) -> String {
    let sep = crate::js::e_separador;
    let mut p = String::with_capacity(cwd.len());
    for (i, c) in crate::js::trim(cwd).chars().enumerate() {
        if sep(c) && p.ends_with(sep) && !(cfg!(windows) && i == 1) {
            continue;
        }
        p.push(c);
    }
    if cfg!(windows) && p.as_bytes().get(1) == Some(&b':') && p.as_bytes()[0].is_ascii_lowercase() {
        p = p[..1].to_ascii_uppercase() + &p[1..];
    }
    if crate::js::len16(&p) > 1 {
        let sem = p.trim_end_matches(sep);
        // `C:\` fica com a barra (sem ela, `C:` é "a pasta atual do disco C")
        if cfg!(windows) && sem.len() == 2 && sem.ends_with(':') {
            return p[..3].to_string();
        }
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
            return if p.is_empty() { crate::js::SEP.to_string() } else { p.clone() };
        }
        let d = depth[id].min(s.len());
        // só para exibir: com "/" em qualquer sistema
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

/// Os pedaços de um caminho para comparar pastas. No Windows (`windows`) as duas barras separam e não há diferença de
/// maiúsculas: `C:\Modelos` e `c:/modelos/3D` são a mesma pasta e a de dentro dela.
fn pedacos_para_comparar(path: &str, windows: bool) -> Vec<String> {
    let seps: &[char] = if windows { &['/', '\\'] } else { &['/'] };
    path.split(seps).filter(|s| !s.is_empty() && *s != ".").map(|s| if windows { s.to_lowercase() } else { s.to_string() }).collect()
}

/// A pasta `filho` fica dentro da pasta `pai` (e não é ela)? Pedaço a pedaço do caminho: `Modelos2` não fica dentro
/// de `Modelos`. No Windows, as duas barras e sem diferença de maiúsculas.
pub fn pasta_dentro_de(pai: &str, filho: &str) -> bool {
    pasta_dentro_de_em(pai, filho, cfg!(windows))
}

fn pasta_dentro_de_em(pai: &str, filho: &str, windows: bool) -> bool {
    let (p, f) = (pedacos_para_comparar(pai, windows), pedacos_para_comparar(filho, windows));
    f.len() > p.len() && f[..p.len()] == p[..]
}

/// As duas pastas são a mesma (no Windows, sem diferença de barra nem de maiúsculas)?
pub fn mesma_pasta(a: &str, b: &str) -> bool {
    pedacos_para_comparar(a, cfg!(windows)) == pedacos_para_comparar(b, cfg!(windows))
}

/// A raiz do disco (`/`, `C:\`, `\\servidor\pasta`): conteria tudo, então não é mãe de nenhuma sala.
pub fn e_raiz(path: &str) -> bool {
    raiz_em(path, cfg!(windows))
}

fn raiz_em(path: &str, windows: bool) -> bool {
    let p = pedacos_para_comparar(path, windows);
    match p.len() {
        0 => true,
        1 => windows && p[0].ends_with(':'),
        // `\\servidor\pasta`: o compartilhamento é a raiz
        2 => windows && (path.starts_with(r"\\") || path.starts_with("//")),
        _ => false,
    }
}

/// A sala-mãe de cada sala na árvore de pastas (os subprojetos da barra lateral): entre as salas cuja pasta contém a
/// dela, a de pasta mais funda (`Modelos/3D/peças` fica em `Modelos/3D`, que fica em `Modelos`). As de `soltas`
/// ("Mostrar como projeto separado") ficam sem mãe, e só pode ser mãe a sala que `abriga` aceita (o app tira a raiz
/// do disco e a pasta pessoal, que conteriam quase tudo). `salas`: (id, pasta). Devolve id -> id da mãe.
pub fn maes_por_pasta(salas: &[(&str, &str)], soltas: &HashSet<String>, abriga: impl Fn(&str) -> bool) -> HashMap<String, String> {
    maes_por_pasta_em(salas, soltas, abriga, cfg!(windows))
}

fn maes_por_pasta_em(salas: &[(&str, &str)], soltas: &HashSet<String>, abriga: impl Fn(&str) -> bool, windows: bool) -> HashMap<String, String> {
    let maes: Vec<(&str, Vec<String>)> = salas.iter().filter(|(_, p)| !raiz_em(p, windows) && abriga(p)).map(|(id, p)| (*id, pedacos_para_comparar(p, windows))).collect();
    let mut r = HashMap::new();
    for (id, path) in salas {
        if soltas.contains(*id) {
            continue;
        }
        let f = pedacos_para_comparar(path, windows);
        let mae = maes.iter().filter(|(mid, p)| mid != id && f.len() > p.len() && f[..p.len()] == p[..]).max_by_key(|(_, p)| p.len());
        if let Some((mid, _)) = mae {
            r.insert(id.to_string(), mid.to_string());
        }
    }
    r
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
    fn pasta_dentro_pedaco_a_pedaco_com_as_regras_do_windows() {
        // no Linux
        assert!(pasta_dentro_de_em("/p/Modelos", "/p/Modelos/3D", false));
        assert!(pasta_dentro_de_em("/p/Modelos", "/p/Modelos/3D/peças", false));
        assert!(!pasta_dentro_de_em("/p/Modelos", "/p/Modelos2", false), "prefixo parecido não é pasta de dentro");
        assert!(!pasta_dentro_de_em("/p/Modelos", "/p/Modelos2/3D", false));
        assert!(!pasta_dentro_de_em("/p/Modelos", "/p/Modelos", false), "a mesma pasta não fica dentro dela");
        assert!(!pasta_dentro_de_em("/p/Modelos", "/p/modelos/3D", false), "no Linux a caixa conta");
        assert!(!pasta_dentro_de_em("/p/Modelos/3D", "/p/Modelos", false));
        // no Windows: as duas barras e sem diferença de maiúsculas
        assert!(pasta_dentro_de_em(r"C:\Proj\Modelos", r"C:\Proj\Modelos\3D", true));
        assert!(pasta_dentro_de_em(r"C:\Proj\Modelos", r"c:\proj\MODELOS\2D", true));
        assert!(pasta_dentro_de_em(r"C:\Proj\Modelos", "C:/Proj/Modelos/3D", true));
        assert!(!pasta_dentro_de_em(r"C:\Proj\Modelos", r"C:\Proj\Modelos2", true));
        assert!(!pasta_dentro_de_em(r"C:\Proj\Modelos", r"C:\Proj\modelos", true));
        assert!(!pasta_dentro_de_em(r"C:\Proj\Modelos", r"D:\Proj\Modelos\3D", true));
    }

    #[test]
    fn raizes_nao_abrigam() {
        assert!(raiz_em("/", false) && !raiz_em("/home", false));
        assert!(raiz_em(r"C:\", true) && raiz_em(r"\\srv\share", true) && !raiz_em(r"C:\Proj", true) && !raiz_em(r"\\srv\share\x", true));
    }

    #[test]
    fn arvore_de_salas_pela_pasta() {
        let soltas = HashSet::new();
        let todas = |_: &str| true;
        // Modelos com 3D e 2D dentro, 3D com peças dentro; Modelos2 é irmã (não aninha)
        let salas = [
            ("m", "/p/Modelos"),
            ("3d", "/p/Modelos/3D"),
            ("2d", "/p/Modelos/2D"),
            ("pecas", "/p/Modelos/3D/peças"),
            ("m2", "/p/Modelos2"),
            ("m2x", "/p/Modelos2/x"),
            ("raiz", "/"),
        ];
        let m = maes_por_pasta_em(&salas, &soltas, todas, false);
        let mae = |id: &str| m.get(id).map(String::as_str);
        assert_eq!([mae("m"), mae("3d"), mae("2d"), mae("pecas"), mae("m2"), mae("m2x"), mae("raiz")], [None, Some("m"), Some("m"), Some("3d"), None, Some("m2"), None]);
        // a mãe pulada (a pasta pessoal, por exemplo) não abriga: o filho sobe para a próxima
        let m = maes_por_pasta_em(&salas, &soltas, |p| p != "/p/Modelos/3D", false);
        assert_eq!(m.get("pecas").map(String::as_str), Some("m"));
        // a solta fica sem mãe, mas continua abrigando as de dentro dela
        let soltas: HashSet<String> = ["3d".to_string()].into();
        let m = maes_por_pasta_em(&salas, &soltas, todas, false);
        assert_eq!((m.get("3d"), m.get("pecas").map(String::as_str)), (None, Some("3d")));
        // no Windows: barras e maiúsculas misturadas
        let salas = [("m", r"C:\Proj\Modelos"), ("3d", r"c:\proj\modelos\3D"), ("2d", "C:/Proj/MODELOS/2D"), ("m2", r"C:\Proj\Modelos2"), ("disco", r"C:\")];
        let m = maes_por_pasta_em(&salas, &HashSet::new(), todas, true);
        let mae = |id: &str| m.get(id).map(String::as_str);
        assert_eq!([mae("m"), mae("3d"), mae("2d"), mae("m2"), mae("disco")], [None, Some("m"), Some("m"), None, None]);
    }

    #[test]
    fn desambigua_basenames_repetidos_com_o_diretorio_pai() {
        let rooms: IndexMap<String, String> =
            [("1", "/p/empresa/applications/app"), ("2", "/p/outro/app"), ("3", "/p/escritorio")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        let n = room_display_names(&rooms);
        assert_eq!(["1", "2", "3"].map(|k| n[k].as_str()), ["applications/app", "outro/app", "escritorio"]);
    }
}
