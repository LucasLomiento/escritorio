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
    crate::js::e_absoluto(crate::js::trim(p))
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
            if a.contains(crate::js::SEPARADORES) { crate::js::basename(&normalize_cwd(a)).to_string() } else { crate::js::trim(a).to_string() }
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

/// Grava o arquivo com as salas dadas e as outras chaves do objeto como estavam: uma sala por linha.
fn gravar(file: &Path, obj: &serde_json::Map<String, Value>, rooms: &[&Value]) -> Result<(), String> {
    let linha = |item: &Value| match item.as_object() {
        Some(o) => format!("{{ {} }}", o.iter().map(|(k, v)| format!("{}: {v}", Value::String(k.clone()))).collect::<Vec<_>>().join(", ")),
        None => item.to_string(),
    };
    let outros: String = obj.iter().filter(|(k, _)| *k != "rooms").map(|(k, v)| format!("  {}: {v},\n", Value::String(k.clone()))).collect();
    let lista = if rooms.is_empty() { String::new() } else { format!("\n{}\n  ", rooms.iter().map(|r| format!("    {}", linha(r))).collect::<Vec<_>>().join(",\n")) };
    let texto = format!("{{\n{outros}  \"rooms\": [{lista}]\n}}\n");
    super::gravar_atomico(file, &texto, false).map_err(|e| {
        log::aviso(&format!("Salas fixas: não consegui gravar {} ({e}).", file.display()));
        e.to_string()
    })
}

fn e_a_sala(item: &Value, alvo: &str) -> bool {
    matches!(item.get("path").and_then(Value::as_str), Some(raw) if absoluto(raw) && normalize_cwd(raw) == alvo)
}

/// Fixa a pasta (Adicionar sala, Fixar sala): a sala entra no fim do arquivo, que é criado se não existe; o resto fica
/// como estava, uma sala por linha. `Ok(false)` se ela já estava lá. Um arquivo ilegível não é tocado.
pub fn pin_room(file: &Path, path: &str, name: Option<&str>, account: Option<&str>) -> Result<bool, String> {
    if !absoluto(path) {
        return Err(format!("caminho não absoluto: {path}"));
    }
    let json = match super::ler_json(file) {
        Ok(Some(j)) => j,
        Ok(None) => serde_json::json!({ "rooms": [] }),
        Err(e) => return Err(format!("{} ilegível ({e})", file.display())),
    };
    let Some(obj) = json.as_object() else { return Err(format!("{} não é um objeto", file.display())) };
    let vazia = Vec::new();
    let list = match obj.get("rooms") {
        None => &vazia,
        Some(Value::Array(l)) => l,
        Some(_) => return Err(format!("{}: \"rooms\" não é uma lista", file.display())),
    };
    let caminho = normalize_cwd(path);
    if list.iter().any(|item| e_a_sala(item, &caminho)) {
        return Ok(false);
    }
    let mut nova = serde_json::Map::new();
    nova.insert("path".into(), Value::String(caminho));
    let texto = |v: Option<&str>| v.map(crate::js::trim).filter(|v| !v.is_empty()).map(|v| Value::String(v.to_string()));
    if let Some(n) = texto(name) {
        nova.insert("name".into(), n);
    }
    if let Some(a) = texto(account) {
        nova.insert("account".into(), a);
    }
    let nova = Value::Object(nova);
    let mut rooms: Vec<&Value> = list.iter().collect();
    rooms.push(&nova);
    gravar(file, obj, &rooms)?;
    Ok(true)
}

/// Tira a sala do arquivo (Remover sala, Desafixar sala), deixando o resto como estava: uma sala por linha. false se
/// ela não estava lá ou não deu para gravar.
pub fn unpin_room(file: &Path, path: &str) -> bool {
    let Ok(Some(json)) = super::ler_json(file) else { return false };
    let Some(obj) = json.as_object() else { return false };
    let Some(list) = obj.get("rooms").and_then(Value::as_array) else { return false };
    let alvo = normalize_cwd(path);
    let resto: Vec<&Value> = list.iter().filter(|item| !e_a_sala(item, &alvo)).collect();
    if resto.len() == list.len() {
        return false;
    }
    gravar(file, obj, &resto).is_ok()
}

/// A sala está no arquivo? Arquivo ilegível conta como sim (não dá para garantir que saiu).
pub fn pinned_in_file(file: &Path, path: &str) -> bool {
    let json = match super::ler_json(file) {
        Ok(Some(j)) => j,
        Ok(None) => return false,
        Err(_) => return true,
    };
    let alvo = normalize_cwd(path);
    json.get("rooms").and_then(Value::as_array).is_some_and(|list| list.iter().any(|item| e_a_sala(item, &alvo)))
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
    fn pin_cria_o_arquivo_e_poe_a_sala_no_fim_sem_repetir() {
        let tmp = PastaTemp::nova();
        let arquivo = tmp.dir.join("sub").join("pinned-rooms.json");
        assert_eq!(pin_room(&arquivo, "/p/a/", None, None), Ok(true));
        assert_eq!(fs::read_to_string(&arquivo).unwrap(), "{\n  \"rooms\": [\n    { \"path\": \"/p/a\" }\n  ]\n}\n");
        assert_eq!(pin_room(&arquivo, "/p/b", Some("  Projeto B "), Some(".claude-x")), Ok(true));
        // a mesma pasta (com barra no fim ou repetida) não entra de novo
        assert_eq!(pin_room(&arquivo, "/p/a", Some("Outro"), None), Ok(false));
        assert_eq!(pin_room(&arquivo, "/p//b/", None, None), Ok(false));
        assert_eq!(
            fs::read_to_string(&arquivo).unwrap(),
            "{\n  \"rooms\": [\n    { \"path\": \"/p/a\" },\n    { \"path\": \"/p/b\", \"name\": \"Projeto B\", \"account\": \".claude-x\" }\n  ]\n}\n"
        );
        let (rooms, problems) = parse_pinned_rooms(&serde_json::from_str(&fs::read_to_string(&arquivo).unwrap()).unwrap(), |_| true);
        assert!(problems.is_empty());
        assert_eq!(rooms.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["/p/a", "/p/b"]);
        // relativo não entra
        assert!(pin_room(&arquivo, "relativo", None, None).is_err());
        // desafixar e fixar de novo: volta no fim
        assert!(unpin_room(&arquivo, "/p/a"));
        assert_eq!(pin_room(&arquivo, "/p/a", None, None), Ok(true));
        let v: Value = serde_json::from_str(&fs::read_to_string(&arquivo).unwrap()).unwrap();
        assert_eq!(v["rooms"][0]["path"], "/p/b");
        assert_eq!(v["rooms"][1]["path"], "/p/a");
    }

    #[test]
    fn pin_preserva_o_resto_do_arquivo_e_nao_toca_no_ilegivel() {
        let tmp = PastaTemp::nova();
        let arquivo = tmp.dir.join("pinned-rooms.json");
        fs::write(&arquivo, "{\n  \"versao\": 2,\n  \"rooms\": [\n    { \"path\": \"/p/a\", \"name\": \"A\", \"cor\": \"azul\" }\n  ]\n}\n").unwrap();
        assert_eq!(pin_room(&arquivo, "/p/b", None, None), Ok(true));
        assert_eq!(
            fs::read_to_string(&arquivo).unwrap(),
            "{\n  \"versao\": 2,\n  \"rooms\": [\n    { \"path\": \"/p/a\", \"name\": \"A\", \"cor\": \"azul\" },\n    { \"path\": \"/p/b\" }\n  ]\n}\n"
        );
        // sem a lista: ela nasce, as outras chaves ficam
        fs::write(&arquivo, "{ \"versao\": 3 }").unwrap();
        assert_eq!(pin_room(&arquivo, "/p/c", None, None), Ok(true));
        assert_eq!(serde_json::from_str::<Value>(&fs::read_to_string(&arquivo).unwrap()).unwrap(), json!({ "versao": 3, "rooms": [{ "path": "/p/c" }] }));
        // ilegível ou com "rooms" estranho: erro, e o arquivo fica como estava
        for ruim in ["{ quebrado", "[1, 2]", "{ \"rooms\": 5 }"] {
            fs::write(&arquivo, ruim).unwrap();
            assert!(pin_room(&arquivo, "/p/d", None, None).is_err(), "{ruim}");
            assert_eq!(fs::read_to_string(&arquivo).unwrap(), ruim);
        }
    }

    #[test]
    fn pin_com_espaco_e_acento_volta_igual_na_leitura() {
        let tmp = PastaTemp::nova();
        let arquivo = tmp.dir.join("pinned-rooms.json");
        let pasta = if cfg!(windows) { r"c:\Projetos\Meu Código\Ação\" } else { "/Projetos/Meu Código/Ação/" };
        let esperado = if cfg!(windows) { r"C:\Projetos\Meu Código\Ação" } else { "/Projetos/Meu Código/Ação" };
        assert_eq!(pin_room(&arquivo, pasta, Some("Ação"), None), Ok(true));
        let texto = fs::read_to_string(&arquivo).unwrap();
        assert!(texto.contains("Meu Código"), "{texto}");
        let (rooms, _) = parse_pinned_rooms(&serde_json::from_str(&texto).unwrap(), |_| true);
        assert_eq!(rooms, [PinnedRoom { path: esperado.into(), name: Some("Ação".into()), account: None }]);
        // a mesma pasta escrita de outro jeito (no Windows, a letra minúscula) não repete
        assert_eq!(pin_room(&arquivo, esperado, None, None), Ok(false));
        assert!(unpin_room(&arquivo, pasta));
    }

    #[test]
    fn esta_no_arquivo_conta_o_ilegivel_como_sim() {
        let tmp = PastaTemp::nova();
        let arquivo = tmp.dir.join("pinned-rooms.json");
        assert_eq!(pin_room(&arquivo, "/p/b", None, None), Ok(true));
        assert!(pinned_in_file(&arquivo, "/p/b/"));
        assert!(!pinned_in_file(&arquivo, "/p/a"));
        assert!(!pinned_in_file(&tmp.dir.join("nao-existe.json"), "/p/b"));
        fs::write(&arquivo, "{ quebrado").unwrap();
        assert!(pinned_in_file(&arquivo, "/p/b"));
    }
}
