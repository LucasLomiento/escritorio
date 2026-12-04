//! Salas fixas: pastas que ficam no prédio mesmo sem nenhuma sessão aberta, lidas de `<dados>/pinned-rooms.json`.
//!
//!   { "rooms": [ { "path": "/abs/projeto", "name": "Nome opcional", "account": ".claude-empresa" } ] }
//!
//! A ordem do arquivo é a ordem das vagas no prédio. Port de `server/model/pinned-rooms.ts`.

use std::path::Path;

use serde_json::Value;

use super::apelidos::ROOM_NAME_MAX;
use super::salas::normalize_cwd;
use crate::log;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedRoom {
    /// Pasta do projeto, normalizada como o id das salas.
    pub path: String,
    pub name: Option<String>,
    /// Id da conta do Claude Code (o nome da pasta da conta, ex.: ".claude-empresa").
    pub account: Option<String>,
}

fn absoluto(p: &str) -> bool {
    crate::js::trim(p).starts_with('/')
}

/// Valida o conteúdo do arquivo. `is_dir` diz se a pasta existe (injetável nos testes).
pub fn parse_pinned_rooms(json: &Value, is_dir: impl Fn(&str) -> bool) -> (Vec<PinnedRoom>, Vec<String>) {
    let mut rooms = Vec::new();
    let mut problems = Vec::new();
    let Some(list) = json.get("rooms").and_then(Value::as_array) else {
        return (rooms, vec!["falta a lista \"rooms\"".into()]);
    };
    let mut seen = std::collections::HashSet::new();
    for item in list {
        let raw = item.get("path");
        let Some(raw) = raw.and_then(Value::as_str).filter(|r| absoluto(r)) else {
            let mostrado = raw.map_or("undefined".to_string(), Value::to_string);
            problems.push(format!("sala sem caminho absoluto: {mostrado}"));
            continue;
        };
        let path = normalize_cwd(raw);
        if seen.contains(&path) {
            continue;
        }
        if !is_dir(&path) {
            problems.push(format!("pasta não encontrada: {path}"));
            continue;
        }
        seen.insert(path.clone());
        let name = item.get("name").and_then(Value::as_str).filter(|n| !crate::js::trim(n).is_empty()).map(|n| super::limpar_e_cortar(n, ROOM_NAME_MAX));
        // aceita o id da conta ou o caminho da pasta dela
        let account = item.get("account").and_then(Value::as_str).filter(|a| !crate::js::trim(a).is_empty()).map(|a| {
            if a.contains('/') { crate::js::basename(&normalize_cwd(a)).to_string() } else { crate::js::trim(a).to_string() }
        });
        rooms.push(PinnedRoom { path, name, account });
    }
    (rooms, problems)
}

pub fn load_pinned_rooms(file: &Path) -> Vec<PinnedRoom> {
    let json = match super::ler_json(file) {
        Ok(Some(j)) => j,
        Ok(None) => return Vec::new(),
        Err(e) => {
            log::aviso(&format!("{} ilegível ({e}); sem salas fixas.", file.display()));
            return Vec::new();
        }
    };
    let (rooms, problems) = parse_pinned_rooms(&json, |p| Path::new(p).is_dir());
    for p in problems {
        log::aviso(&format!("Salas fixas: {p}"));
    }
    rooms
}

/// Grava a lista no arquivo, uma sala por linha, com as outras chaves do objeto como estavam.
fn gravar_lista(file: &Path, obj: &serde_json::Map<String, Value>, salas: &[&Value]) -> bool {
    let linha = |item: &Value| match item.as_object() {
        Some(o) => format!("{{ {} }}", o.iter().map(|(k, v)| format!("{}: {v}", Value::String(k.clone()))).collect::<Vec<_>>().join(", ")),
        None => item.to_string(),
    };
    let outros: String = obj.iter().filter(|(k, _)| *k != "rooms").map(|(k, v)| format!("  {}: {v},\n", Value::String(k.clone()))).collect();
    let lista = if salas.is_empty() { String::new() } else { format!("\n{}\n  ", salas.iter().map(|r| format!("    {}", linha(r))).collect::<Vec<_>>().join(",\n")) };
    let texto = format!("{{\n{outros}  \"rooms\": [{lista}]\n}}\n");
    match super::gravar_atomico(file, &texto, false) {
        Ok(()) => true,
        Err(e) => {
            log::aviso(&format!("Salas fixas: não consegui gravar {} ({e}).", file.display()));
            false
        }
    }
}

/// Tira a sala do arquivo (Remover sala), deixando o resto como estava: uma sala por linha. false se ela não estava lá
/// ou não deu para gravar.
pub fn unpin_room(file: &Path, path: &str) -> bool {
    let Ok(Some(json)) = super::ler_json(file) else { return false };
    let Some(obj) = json.as_object() else { return false };
    let Some(list) = obj.get("rooms").and_then(Value::as_array) else { return false };
    let alvo = normalize_cwd(path);
    let resto: Vec<&Value> = list
        .iter()
        .filter(|item| !matches!(item.get("path").and_then(Value::as_str), Some(raw) if absoluto(raw) && normalize_cwd(raw) == alvo))
        .collect();
    if resto.len() == list.len() {
        return false;
    }
    gravar_lista(file, obj, &resto)
}

/// A sala está no arquivo? Arquivo ilegível conta como sim (não dá para garantir que saiu).
pub fn pinned_in_file(file: &Path, path: &str) -> bool {
    let json = match super::ler_json(file) {
        Ok(Some(j)) => j,
        Ok(None) => return false,
        Err(_) => return true,
    };
    let alvo = normalize_cwd(path);
    json.get("rooms")
        .and_then(Value::as_array)
        .is_some_and(|list| list.iter().any(|item| matches!(item.get("path").and_then(Value::as_str), Some(raw) if absoluto(raw) && normalize_cwd(raw) == alvo)))
}

/// Põe a sala no fim do arquivo (Fixar sala), criando o arquivo se ainda não existe (já estando lá, fica como está).
pub fn pin_room(file: &Path, path: &str) -> Result<(), String> {
    let json = match super::ler_json(file) {
        Ok(Some(j)) => j,
        Ok(None) => serde_json::json!({ "rooms": [] }),
        Err(e) => return Err(format!("{} ilegível ({e})", file.display())),
    };
    let Some(obj) = json.as_object() else { return Err(format!("{} não é um objeto", file.display())) };
    let list: Vec<Value> = obj.get("rooms").and_then(Value::as_array).cloned().unwrap_or_default();
    let alvo = normalize_cwd(path);
    if list.iter().any(|item| matches!(item.get("path").and_then(Value::as_str), Some(raw) if absoluto(raw) && normalize_cwd(raw) == alvo)) {
        return Ok(());
    }
    let nova = serde_json::json!({ "path": alvo });
    let mut salas: Vec<&Value> = list.iter().collect();
    salas.push(&nova);
    if gravar_lista(file, obj, &salas) { Ok(()) } else { Err(format!("não consegui gravar {}", file.display())) }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes::PastaTemp;
    use serde_json::json;
    use std::fs;

    #[test]
    fn valida_o_arquivo_caminho_absoluto_pasta_existente_sem_repetir() {
        let existe = ["/p/a", "/p/b", "/p/c"];
        let (rooms, problems) = parse_pinned_rooms(
            &json!({
                "rooms": [
                    { "path": "/p/a/", "name": "  Projeto   A ", "account": ".claude-empresa" },
                    { "path": "relativo" },
                    { "path": "/p/sumiu" },
                    { "path": "/p/a" },
                    { "path": "/p/b", "account": "/home/x/.claude-conta2/" },
                    { "path": "/p/c", "name": "" },
                ],
            }),
            |p| existe.contains(&p),
        );
        let r = |path: &str, name: Option<&str>, account: Option<&str>| PinnedRoom { path: path.into(), name: name.map(Into::into), account: account.map(Into::into) };
        assert_eq!(rooms, [r("/p/a", Some("Projeto A"), Some(".claude-empresa")), r("/p/b", None, Some(".claude-conta2")), r("/p/c", None, None)]);
        assert_eq!(problems.len(), 2);
        assert!(parse_pinned_rooms(&json!({}), |_| true).0.is_empty());
    }

    #[test]
    fn unpin_tira_a_sala_do_arquivo_e_o_resto_fica_como_estava() {
        let tmp = PastaTemp::nova();
        let arquivo = tmp.dir.join("pinned-rooms.json");
        fs::write(
            &arquivo,
            "{\n  \"rooms\": [\n    { \"path\": \"/p/a\", \"name\": \"A\", \"account\": \".claude-x\" },\n    { \"path\": \"/p/b/\", \"name\": \"B\" },\n    { \"path\": \"/p/c\" }\n  ]\n}\n",
        )
        .unwrap();
        assert!(unpin_room(&arquivo, "/p/b"));
        assert_eq!(
            fs::read_to_string(&arquivo).unwrap(),
            "{\n  \"rooms\": [\n    { \"path\": \"/p/a\", \"name\": \"A\", \"account\": \".claude-x\" },\n    { \"path\": \"/p/c\" }\n  ]\n}\n"
        );
        assert!(!unpin_room(&arquivo, "/p/b"));
        assert!(unpin_room(&arquivo, "/p/a"));
        assert!(unpin_room(&arquivo, "/p/c"));
        assert_eq!(serde_json::from_str::<Value>(&fs::read_to_string(&arquivo).unwrap()).unwrap(), json!({ "rooms": [] }));
        assert!(!unpin_room(&tmp.dir.join("nao-existe.json"), "/p/a"));
    }

    #[test]
    fn pin_cria_o_arquivo_poe_no_fim_e_nao_repete() {
        let tmp = PastaTemp::nova();
        let arquivo = tmp.dir.join("pinned-rooms.json");
        assert_eq!(pin_room(&arquivo, "/p/a/"), Ok(()));
        assert_eq!(pin_room(&arquivo, "/p/b"), Ok(()));
        assert_eq!(pin_room(&arquivo, "/p/a"), Ok(()));
        assert_eq!(fs::read_to_string(&arquivo).unwrap(), "{\n  \"rooms\": [\n    { \"path\": \"/p/a\" },\n    { \"path\": \"/p/b\" }\n  ]\n}\n");
        assert!(unpin_room(&arquivo, "/p/a"));
        assert_eq!(serde_json::from_str::<Value>(&fs::read_to_string(&arquivo).unwrap()).unwrap(), json!({ "rooms": [{ "path": "/p/b" }] }));
        // está no arquivo? (soltar que não gravou é erro; ilegível conta como sim)
        assert!(pinned_in_file(&arquivo, "/p/b/"));
        assert!(!pinned_in_file(&arquivo, "/p/a"));
        assert!(!pinned_in_file(&tmp.dir.join("nao-existe.json"), "/p/b"));
        fs::write(&arquivo, "{ quebrado").unwrap();
        assert!(pinned_in_file(&arquivo, "/p/b"));
    }
}
