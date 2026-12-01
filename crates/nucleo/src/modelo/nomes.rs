//! Nomes dos personagens, persistidos por sessão/subagente em `<dados>/names.json` para que cada um mantenha o nome
//! entre reinícios, e o personagem escolhido para cada projeto (sala) no editor, com a sessão dona dele.
//! Port de `server/model/names.ts`, `shared/names.ts`, `shared/hash.ts` e da validação de `shared/appearance.ts`.

use std::collections::HashSet;
use std::path::PathBuf;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::log;
use crate::tipos::Ms;

/// Hash FNV-1a 32-bit (sobre as unidades UTF-16, como o `charCodeAt` do JS): determinístico, para sementes visuais.
pub fn hash32(input: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for u in input.encode_utf16() {
        h ^= u32::from(u);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonName {
    pub name: String,
    /// 'f' ou 'm'.
    pub look: char,
}

// Nomes brasileiros para os personagens. Sem duplicatas e sem variações quase iguais.
const F: [&str; 60] = [
    "Ana", "Beatriz", "Camila", "Daniela", "Eduarda", "Fernanda", "Gabriela", "Helena", "Isabela", "Júlia", "Larissa", "Mariana", "Natália", "Olívia",
    "Paula", "Rebeca", "Sofia", "Tatiana", "Valentina", "Yasmin", "Alice", "Bianca", "Cecília", "Débora", "Elisa", "Flávia", "Giovana", "Heloísa", "Iara",
    "Jéssica", "Lívia", "Manuela", "Melissa", "Nina", "Priscila", "Rafaela", "Sabrina", "Teresa", "Vitória", "Zoe", "Aline", "Bruna", "Clara", "Estela",
    "Fabiana", "Glória", "Ingrid", "Joana", "Kátia", "Lara", "Maitê", "Mirela", "Noemi", "Pietra", "Renata", "Simone", "Sara", "Vanessa", "Luana", "Marina",
];
const M: [&str; 60] = [
    "Arthur", "Bruno", "Caio", "Diego", "Enzo", "Felipe", "Gustavo", "Henrique", "Igor", "João", "Kauã", "Lucas", "Mateus", "Nicolas", "Otávio", "Pedro",
    "Rafael", "Samuel", "Thiago", "Vinícius", "Bernardo", "Danilo", "Davi", "Emanuel", "Fábio", "Gael", "Heitor", "Hugo", "Joaquim", "Jorge", "Leonardo",
    "Lorenzo", "Luan", "Marcelo", "Murilo", "Noah", "Otto", "Raul", "Renato", "Ricardo", "Rodrigo", "Sérgio", "Theo", "Tomás", "Ulisses", "Vicente",
    "Wagner", "Yuri", "Augusto", "Benício", "César", "Douglas", "Elias", "Francisco", "Guilherme", "Ícaro", "Jonas", "Leandro", "Miguel", "Paulo",
];

/// O pool intercalado (feminino, masculino, ...), para que nomes vizinhos alternem a dica visual.
pub fn name_pool() -> &'static [PersonName] {
    static POOL: std::sync::LazyLock<Vec<PersonName>> = std::sync::LazyLock::new(|| {
        F.iter()
            .zip(M.iter())
            .flat_map(|(f, m)| [PersonName { name: f.to_string(), look: 'f' }, PersonName { name: m.to_string(), look: 'm' }])
            .collect()
    });
    &POOL
}

/// Chave para comparar nomes: "ana" e "Ana" são o mesmo nome. (O TS também normaliza para NFC; aqui não.)
pub fn name_key(name: &str) -> String {
    name.to_lowercase()
}

/// Nomes em uso, comparados sem diferenciar caixa (o `NameSet` do TS).
#[derive(Debug, Default, Clone)]
pub struct NomesUsados {
    chaves: HashSet<String>,
}

impl NomesUsados {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add(&mut self, name: &str) {
        self.chaves.insert(name_key(name));
    }
    pub fn has(&self, name: &str) -> bool {
        self.chaves.contains(&name_key(name))
    }
}

impl<'a> FromIterator<&'a str> for NomesUsados {
    fn from_iter<I: IntoIterator<Item = &'a str>>(iter: I) -> Self {
        let mut n = Self::new();
        for x in iter {
            n.add(x);
        }
        n
    }
}

/// Escolhe um nome determinístico para `id`, evitando os já usados. Se o pool esgotar, acrescenta um sufixo ("Ana 2").
pub fn pick_name(id: &str, used: &NomesUsados) -> PersonName {
    let pool = name_pool();
    let n = pool.len();
    let start = hash32(id) as usize % n;
    for i in 0..n {
        let cand = &pool[(start + i) % n];
        if !used.has(&cand.name) {
            return cand.clone();
        }
    }
    let base = &pool[start];
    let mut k = 2;
    loop {
        let name = format!("{} {k}", base.name);
        if !used.has(&name) {
            return PersonName { name, look: base.look };
        }
        k += 1;
    }
}

// ------------------------------------------------------------------ aparência (validação de shared/appearance.ts)

const PART_KEYS: [&str; 13] = ["skin", "hair", "hairStyle", "eyes", "top", "topAccent", "topStyle", "bottom", "bottomStyle", "shoes", "accessory", "accessoryColor", "facialHair"];

fn style_values(k: &str) -> Option<&'static [&'static str]> {
    Some(match k {
        "hairStyle" => &["short", "buzz", "spiky", "side_part", "curly", "afro", "bob", "long", "ponytail", "bun", "pigtails", "mohawk", "bald", "wavy"],
        "topStyle" => &["tshirt", "hoodie", "shirt_tie", "sweater", "jacket", "blouse", "polo"],
        "bottomStyle" => &["pants", "shorts", "skirt"],
        "accessory" => &["none", "glasses", "sunglasses", "headphones", "cap", "beanie", "earrings", "bow"],
        "facialHair" => &["none", "stubble", "beard", "mustache", "goatee"],
        _ => return None,
    })
}

fn cor_valida(v: &str) -> bool {
    let b = v.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit)
}

/// Peças válidas na ordem de PART_KEYS (cores em minúsculas), ou None se houver algo fora do formato.
pub fn parse_appearance_parts(raw: &Value) -> Option<Map<String, Value>> {
    let src = raw.as_object()?;
    if src.keys().any(|k| !PART_KEYS.contains(&k.as_str())) {
        return None;
    }
    let mut out = Map::new();
    for k in PART_KEYS {
        let Some(v) = src.get(k) else { continue };
        let v = v.as_str()?;
        match style_values(k) {
            Some(allowed) if allowed.contains(&v) => {
                out.insert(k.into(), json!(v));
            }
            None if cor_valida(v) => {
                out.insert(k.into(), json!(v.to_lowercase()));
            }
            _ => return None,
        }
    }
    Some(out)
}

const NAME_MAX: usize = 24;

fn controle(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Nome de personagem: espaços juntos, sem controle, até 24 caracteres. (O TS também normaliza para NFC.)
pub fn parse_character_name(raw: &Value) -> Option<String> {
    let name = super::limpar_e_cortar(raw.as_str()?, usize::MAX);
    if name.is_empty() || name.chars().any(controle) || name.chars().count() > NAME_MAX {
        return None;
    }
    Some(name)
}

/// Semente da aparência: inteiro de 32 bits sem sinal.
pub fn parse_seed(raw: &Value) -> Option<u32> {
    let f = raw.as_f64()?;
    (f.fract() == 0.0 && (0.0..=4_294_967_295.0).contains(&f)).then_some(f as u32)
}

// ------------------------------------------------------------------ NameStore

#[derive(Clone, Debug)]
struct StoredName {
    name: String,
    look: char,
    at: Ms,
}

/// Personagem escolhido para uma sala (chave: cwd normalizado). `owner` = sessionId da sessão que o está usando;
/// `at` = último uso, para a expiração.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredCharacter {
    pub name: String,
    pub look: char,
    pub seed: u32,
    /// As peças (o JSON de `AppearanceParts`).
    pub parts: Option<Map<String, Value>>,
    pub owner: Option<String>,
    pub at: Ms,
}

const MAX_OWNER_LENGTH: usize = 200;
const MAX_ENTRIES: usize = 4000;
const MAX_AGE_MS: Ms = 60 * 24 * 3_600_000;

fn parse_stored_character(raw: &Value) -> Option<StoredCharacter> {
    let v = raw.as_object()?;
    let name = parse_character_name(v.get("name").unwrap_or(&Value::Null))?;
    let seed = parse_seed(v.get("seed").unwrap_or(&Value::Null))?;
    let parts = match v.get("parts") {
        None => Map::new(),
        Some(p) => parse_appearance_parts(p)?,
    };
    let look = match v.get("look").and_then(Value::as_str) {
        Some("f") => 'f',
        Some("m") => 'm',
        _ => return None,
    };
    let at = v.get("at").and_then(Value::as_f64).map_or(0, |f| f as Ms);
    // Dono fora do formato não invalida a entrada: ela volta a valer para quem chegar primeiro.
    let owner = v.get("owner").and_then(Value::as_str).filter(|o| !o.is_empty() && crate::js::len16(o) <= MAX_OWNER_LENGTH).map(String::from);
    Some(StoredCharacter { name, look, seed, parts: (!parts.is_empty()).then_some(parts), owner, at })
}

fn look_de(v: Option<&Value>) -> Option<char> {
    match v.and_then(Value::as_str) {
        Some("f") => Some('f'),
        Some("m") => Some('m'),
        _ => None,
    }
}

#[derive(Debug)]
pub struct NameStore {
    file: Option<PathBuf>,
    names: IndexMap<String, StoredName>,
    rooms: IndexMap<String, StoredCharacter>,
    sujo: bool,
    now: Ms,
}

impl NameStore {
    /// `file` None = só em memória (testes ou pasta de dados indisponível).
    pub fn new(file: Option<PathBuf>) -> Self {
        Self { file, names: IndexMap::new(), rooms: IndexMap::new(), sujo: false, now: 0 }
    }

    /// O relógio das marcas `at` (quem chama atualiza a cada ciclo).
    pub fn set_now(&mut self, now: Ms) {
        self.now = now;
    }

    pub fn load(&mut self) {
        let Some(file) = &self.file else { return };
        let j = match super::ler_json(file) {
            Ok(Some(j)) => j,
            Ok(None) => return,
            Err(e) => {
                log::aviso(&format!("names.json ilegível ({e}); começando do zero."));
                return;
            }
        };
        if let Some(names) = j.get("names").and_then(Value::as_object) {
            for (key, v) in names {
                if let (Some(name), Some(look)) = (v.get("name").and_then(Value::as_str), look_de(v.get("look"))) {
                    let at = v.get("at").and_then(Value::as_f64).map_or(0, |f| f as Ms);
                    self.names.insert(key.clone(), StoredName { name: name.to_string(), look, at });
                }
            }
        }
        if let Some(rooms) = j.get("rooms").and_then(Value::as_object) {
            for (room, v) in rooms {
                if let Some(c) = parse_stored_character(v) {
                    self.rooms.insert(room.clone(), c);
                }
            }
        }
    }

    /// Nome de `key`: o persistido, se não colidir com `used`; senão um novo do pool.
    pub fn assign(&mut self, key: &str, used: &NomesUsados) -> PersonName {
        let now = self.now;
        if let Some(stored) = self.names.get_mut(key)
            && !used.has(&stored.name)
        {
            stored.at = now;
            self.sujo = self.file.is_some();
            return PersonName { name: stored.name.clone(), look: stored.look };
        }
        let person = pick_name(key, used);
        self.remember(key, &person);
        person
    }

    /// Associa `person` a mais uma chave (ex.: a sessão nova depois de um /clear).
    pub fn remember(&mut self, key: &str, person: &PersonName) {
        self.names.insert(key.to_string(), StoredName { name: person.name.clone(), look: person.look, at: self.now });
        self.sujo = self.file.is_some();
    }

    pub fn get(&self, key: &str) -> Option<PersonName> {
        self.names.get(key).map(|s| PersonName { name: s.name.clone(), look: s.look })
    }

    pub fn character(&self, room_id: &str) -> Option<StoredCharacter> {
        self.rooms.get(room_id).cloned()
    }

    /// A sessão `session_id` passa a usar o personagem da sala: vira a dona e renova a expiração.
    pub fn claim_character(&mut self, room_id: &str, session_id: &str) {
        let now = self.now;
        if let Some(c) = self.rooms.get_mut(room_id) {
            c.at = now;
            c.owner = Some(session_id.to_string());
            self.sujo = self.file.is_some();
        }
    }

    pub fn set_character(&mut self, room_id: &str, mut c: StoredCharacter) {
        c.at = self.now;
        self.rooms.insert(room_id.to_string(), c);
        self.sujo = self.file.is_some();
    }

    pub fn clear_character(&mut self, room_id: &str) {
        if self.rooms.shift_remove(room_id).is_some() {
            self.sujo = self.file.is_some();
        }
    }

    /// Nomes escolhidos para as salas (nome -> sala), sem a `except_room`.
    pub fn reserved_names(&self, except_room: Option<&str>) -> IndexMap<String, String> {
        let mut out = IndexMap::new();
        for (room, c) in &self.rooms {
            if Some(room.as_str()) != except_room {
                out.insert(c.name.clone(), room.clone());
            }
        }
        out
    }

    /// Há algo para gravar.
    pub fn pendente(&self) -> bool {
        self.sujo
    }

    pub fn flush(&mut self) {
        self.sujo = false;
        let Some(file) = self.file.clone() else { return };
        let now = self.now;
        let mut kept: Vec<(String, StoredName)> = self.names.iter().filter(|(_, v)| now - v.at < MAX_AGE_MS).map(|(k, v)| (k.clone(), v.clone())).collect();
        kept.sort_by_key(|x| std::cmp::Reverse(x.1.at));
        kept.truncate(MAX_ENTRIES);
        let mut rooms: Vec<(String, StoredCharacter)> = self.rooms.iter().filter(|(_, v)| now - v.at < MAX_AGE_MS).map(|(k, v)| (k.clone(), v.clone())).collect();
        rooms.sort_by_key(|x| std::cmp::Reverse(x.1.at));
        rooms.truncate(MAX_ENTRIES);
        self.names = kept.iter().cloned().collect();
        self.rooms = rooms.iter().cloned().collect();
        let mut names = Map::new();
        for (k, v) in &kept {
            names.insert(k.clone(), json!({ "name": v.name, "look": v.look.to_string(), "at": v.at }));
        }
        let mut data = Map::new();
        data.insert("version".into(), json!(1));
        data.insert("names".into(), Value::Object(names));
        if !rooms.is_empty() {
            let mut r = Map::new();
            for (k, c) in &rooms {
                let mut o = Map::new();
                o.insert("name".into(), json!(c.name));
                o.insert("look".into(), json!(c.look.to_string()));
                o.insert("seed".into(), json!(c.seed));
                if let Some(p) = &c.parts {
                    o.insert("parts".into(), Value::Object(p.clone()));
                }
                if let Some(owner) = &c.owner {
                    o.insert("owner".into(), json!(owner));
                }
                o.insert("at".into(), json!(c.at));
                r.insert(k.clone(), Value::Object(o));
            }
            data.insert("rooms".into(), Value::Object(r));
        }
        match super::gravar_atomico(&file, &Value::Object(data).to_string(), false) {
            Ok(()) => log::esquecer("names-write"),
            Err(e) => log::aviso_uma_vez("names-write", &format!("Não foi possível gravar {} ({e}); os nomes valem só nesta execução.", file.display())),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes::PastaTemp;
    use std::fs;

    const NOW: Ms = 1_700_000_000_000;
    const DAY: Ms = 86_400_000;

    fn ler(file: &std::path::Path) -> Value {
        serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
    }

    fn personagem(name: &str, look: char, seed: u32, parts: Option<Value>) -> StoredCharacter {
        StoredCharacter { name: name.into(), look, seed, parts: parts.and_then(|p| p.as_object().cloned()), owner: None, at: 0 }
    }

    #[test]
    fn hash32_e_pool_como_no_ts() {
        // FNV-1a de "" e de "a" (valores conhecidos).
        assert_eq!(hash32(""), 0x811c9dc5);
        assert_eq!(hash32("a"), 0xe40c292c);
        assert_eq!(name_pool().len(), 120);
        assert_eq!((name_pool()[0].name.as_str(), name_pool()[1].name.as_str()), ("Ana", "Arthur"));
    }

    // model.test.ts: NameStore
    #[test]
    fn nomes_unicos_entre_os_presentes_e_persistidos_entre_reinicios() {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("dados").join("names.json");
        let mut a = NameStore::new(Some(file.clone()));
        let mut used = NomesUsados::new();
        let first = a.assign("sess-1", &used);
        used.add(&first.name);
        let second = a.assign("sess-2", &used);
        assert_ne!(second.name, first.name);
        assert!(name_pool().iter().any(|p| p.name == first.name && p.look == first.look));
        a.flush();
        assert_eq!(ler(&file)["names"]["sess-1"]["name"], json!(first.name));

        let mut b = NameStore::new(Some(file.clone()));
        b.load();
        assert_eq!(b.assign("sess-1", &NomesUsados::new()).name, first.name);
        // Se o nome persistido colidir com alguém presente, escolhe outro.
        assert_ne!(b.assign("sess-1", &[first.name.as_str()].into_iter().collect()).name, first.name);
    }

    #[test]
    fn personagem_grava_recarrega_devolve_copias_e_reserved_names_deixa_a_propria_sala_de_fora() {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("names.json");
        let mut a = NameStore::new(Some(file.clone()));
        a.set_now(NOW);
        a.set_character("/p/api", personagem("Ana", 'f', 7, Some(json!({ "hairStyle": "bob" }))));
        a.set_character("/p/web", personagem("Bia", 'f', 8, None));
        a.flush();
        assert_eq!(ler(&file)["rooms"]["/p/api"], json!({ "name": "Ana", "look": "f", "seed": 7, "parts": { "hairStyle": "bob" }, "at": NOW }));

        let mut b = NameStore::new(Some(file.clone()));
        b.set_now(NOW);
        b.load();
        assert_eq!(b.character("/p/api"), Some(StoredCharacter { at: NOW, ..personagem("Ana", 'f', 7, Some(json!({ "hairStyle": "bob" }))) }));
        assert_eq!(b.reserved_names(Some("/p/api")).into_iter().collect::<Vec<_>>(), [("Bia".to_string(), "/p/web".to_string())]);
        assert_eq!(b.reserved_names(None).len(), 2);
        let mut copia = b.character("/p/api").unwrap();
        copia.parts.as_mut().unwrap().insert("hairStyle".into(), json!("long"));
        assert_eq!(b.character("/p/api").unwrap().parts, json!({ "hairStyle": "bob" }).as_object().cloned());
        b.clear_character("/p/api");
        assert_eq!(b.character("/p/api"), None);
    }

    #[test]
    fn names_json_antigo_ou_com_rooms_invalido_so_o_que_nao_presta_e_descartado() {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("names.json");
        let names = json!({ "s1": { "name": "Marina", "look": "f", "at": NOW } });
        fs::write(
            &file,
            json!({
                "version": 1,
                "names": names,
                "rooms": {
                    "/ok": { "name": " Ana   Paula ", "look": "f", "seed": 1, "at": NOW },
                    "/cor": { "name": "Bia", "look": "f", "seed": 1, "parts": { "skin": "red" }, "at": NOW },
                    "/seed": { "name": "Caio", "look": "m", "seed": -1, "at": NOW },
                    "/look": { "name": "Davi", "look": "x", "seed": 1, "at": NOW },
                    "/nome": { "name": "", "look": "m", "seed": 1, "at": NOW },
                    "/lixo": "x",
                },
            })
            .to_string(),
        )
        .unwrap();
        let mut s = NameStore::new(Some(file.clone()));
        s.set_now(NOW);
        s.load();
        assert_eq!(s.assign("s1", &NomesUsados::new()).name, "Marina");
        assert_eq!(s.character("/ok").map(|c| c.name), Some("Ana Paula".into()));
        for r in ["/cor", "/seed", "/look", "/nome", "/lixo"] {
            assert_eq!(s.character(r), None, "{r}");
        }
        for rooms in [json!("x"), json!([1]), Value::Null] {
            fs::write(&file, json!({ "version": 1, "names": names, "rooms": rooms }).to_string()).unwrap();
            let mut t = NameStore::new(Some(file.clone()));
            t.load();
            assert_eq!(t.assign("s1", &NomesUsados::new()).name, "Marina");
            assert!(t.reserved_names(None).is_empty());
        }
    }

    #[test]
    fn owner_claim_character_troca_o_dono_e_owner_fora_do_formato_e_descartado() {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("names.json");
        let base = |name: &str, owner: Value| json!({ "look": "f", "seed": 1, "at": NOW, "name": name, "owner": owner });
        fs::write(
            &file,
            json!({
                "version": 1,
                "names": {},
                "rooms": {
                    "/ok": base("Ana", json!("sess-1")),
                    "/limite": base("Bia", json!("x".repeat(200))),
                    "/numero": base("Caio", json!(5)),
                    "/vazio": base("Davi", json!("")),
                    "/longo": base("Eva", json!("x".repeat(201))),
                },
            })
            .to_string(),
        )
        .unwrap();
        let mut s = NameStore::new(Some(file.clone()));
        s.set_now(NOW);
        s.load();
        let esperado = |name: &str, owner: Option<&str>| StoredCharacter { name: name.into(), look: 'f', seed: 1, parts: None, owner: owner.map(String::from), at: NOW };
        assert_eq!(s.character("/ok"), Some(esperado("Ana", Some("sess-1"))));
        assert_eq!(s.character("/limite").and_then(|c| c.owner), Some("x".repeat(200)));
        for (r, name) in [("/numero", "Caio"), ("/vazio", "Davi"), ("/longo", "Eva")] {
            assert_eq!(s.character(r), Some(esperado(name, None)), "{r}");
        }
        s.claim_character("/numero", "sess-2");
        s.flush();
        assert_eq!(ler(&file)["rooms"]["/numero"], json!({ "look": "f", "seed": 1, "at": NOW, "name": "Caio", "owner": "sess-2" }));
    }

    #[test]
    fn personagem_sem_uso_ha_60_dias_some_no_flush_usar_renova_o_prazo() {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("names.json");
        let mut clock = NOW;
        let mut s = NameStore::new(Some(file.clone()));
        s.set_now(clock);
        s.set_character("/velho", personagem("Otto", 'm', 1, None));
        s.set_character("/usado", personagem("Nina", 'f', 2, None));
        clock += 59 * DAY;
        s.set_now(clock);
        s.claim_character("/usado", "s1");
        clock += 2 * DAY;
        s.set_now(clock);
        s.flush();
        assert_eq!(s.character("/velho"), None);
        let mut r = NameStore::new(Some(file.clone()));
        r.set_now(clock);
        r.load();
        assert_eq!(r.character("/velho"), None);
        assert_eq!(r.character("/usado").map(|c| c.name), Some("Nina".into()));
    }
}
