//! As configurações que o servidor pede ao cliente (`workspace/configuration`), como o VS Code responde: cada seção
//! (`python`, `python.analysis`, `pyright`…) é um objeto montado das chaves com pontos do `settings.json`
//! (`"python.analysis.typeCheckingMode": "off"` vira `{ "python": { "analysis": { "typeCheckingMode": "off" } } }`).
//!
//! As camadas vêm do app (a de depois vence): o `settings.json` do usuário do VS Code, o `.vscode/settings.json` do
//! projeto e as escolhas do próprio app. Por cima, os padrões do Pylance que o VS Code mandaria mesmo sem a chave no
//! arquivo: a checagem de tipos desligada (`typeCheckingMode` "off"; o pyright sozinho usaria "standard", o
//! basedpyright "recommended") e a busca automática das pastas de código (`autoSearchPaths`). O basedpyright recebe nas
//! seções dele as do Python e do pyright (ver [`basedpyright`]). Um `pyrightconfig.json` ou o `[tool.pyright]` do
//! `pyproject.toml` do projeto continuam valendo por cima disto (é o pyright quem dá a prioridade a eles).

use serde_json::{Map, Value};
use std::path::Path;
use std::sync::Arc;

/// As camadas de configuração para a raiz de um projeto (a de depois vence), cada uma no formato do `settings.json`.
pub type Camadas = Arc<dyn Fn(&Path) -> Vec<Map<String, Value>> + Send + Sync>;

/// Os rigores da checagem de tipos do pyright (o `typeCheckingMode`).
pub const RIGORES: &[&str] = &["off", "basic", "standard", "strict"];

/// O padrão do Pylance no VS Code (o pyright sozinho usaria "standard").
pub const RIGOR_PADRAO: &str = "off";

/// Põe `v` no caminho com pontos `chave` (objetos são juntados chave a chave; o resto substitui).
fn por(arvore: &mut Map<String, Value>, chave: &str, v: &Value) {
    let mut partes = chave.split('.').filter(|p| !p.is_empty()).peekable();
    let mut atual = arvore;
    while let Some(p) = partes.next() {
        if partes.peek().is_none() {
            match (atual.get_mut(p), v) {
                (Some(Value::Object(antigo)), Value::Object(novo)) => {
                    for (k, x) in novo {
                        por(antigo, k, x);
                    }
                }
                _ => {
                    atual.insert(p.to_string(), v.clone());
                }
            }
            return;
        }
        let filho = atual.entry(p.to_string()).or_insert_with(|| Value::Object(Map::new()));
        if !filho.is_object() {
            *filho = Value::Object(Map::new());
        }
        let Value::Object(m) = filho else { return };
        atual = m;
    }
}

fn pegar<'a>(arvore: &'a Map<String, Value>, chave: &str) -> Option<&'a Value> {
    let mut partes = chave.split('.').filter(|p| !p.is_empty());
    let mut v = arvore.get(partes.next()?)?;
    for p in partes {
        v = v.as_object()?.get(p)?;
    }
    Some(v)
}

/// A árvore das camadas juntas, com os padrões do Pylance. As chaves por linguagem (`"[python]": {…}`) ficam de fora.
pub fn arvore(camadas: &[Map<String, Value>]) -> Map<String, Value> {
    let mut a = Map::new();
    for c in camadas {
        for (k, v) in c {
            if !k.starts_with('[') {
                por(&mut a, k, v);
            }
        }
    }
    if pegar(&a, "python.analysis.typeCheckingMode").and_then(Value::as_str).is_none() {
        por(&mut a, "python.analysis.typeCheckingMode", &Value::from(RIGOR_PADRAO));
    }
    if pegar(&a, "python.analysis.autoSearchPaths").is_none() {
        por(&mut a, "python.analysis.autoSearchPaths", &Value::Bool(true));
    }
    // o interpretador escolhido no VS Code (a extensão do Python passa para o Pylance; aqui vai como `pythonPath`)
    if pegar(&a, "python.pythonPath").is_none()
        && let Some(p) = pegar(&a, "python.defaultInterpreterPath").cloned()
    {
        por(&mut a, "python.pythonPath", &p);
    }
    basedpyright(&mut a);
    a
}

/// O basedpyright lê só as seções dele quando elas existem: `basedpyright.analysis` no lugar de `python.analysis` e
/// `basedpyright` no lugar de `pyright`. Para ele seguir o VS Code como o pyright (o rigor "off" do Pylance, e não o
/// "recommended" dele, que é muito mais rigoroso; os `extraPaths`, os `diagnosticSeverityOverrides`…), as seções dele
/// recebem as do Python e do pyright, com as chaves próprias dele por cima.
fn basedpyright(a: &mut Map<String, Value>) {
    // `null` vale como ausente (a camada do app limpa assim o rigor próprio do basedpyright)
    let dele = |a: &Map<String, Value>, k: &str| pegar(a, k).filter(|v| !v.is_null()).cloned();
    let mut analise = pegar(a, "python.analysis").and_then(Value::as_object).cloned().unwrap_or_default();
    if let Some(Value::Object(proprio)) = pegar(a, "basedpyright.analysis") {
        for (k, v) in proprio.iter().filter(|(_, v)| !v.is_null()) {
            por(&mut analise, k, v);
        }
    }
    let rigor_proprio = dele(a, "basedpyright.analysis.typeCheckingMode").is_some() || dele(a, "basedpyright.typeCheckingMode").is_some();
    let mut topo = pegar(a, "pyright").and_then(Value::as_object).cloned().unwrap_or_default();
    // o rigor do pyright passa por cima do de `python.analysis` (como no pyright), mas não do que o basedpyright diz
    if dele(a, "basedpyright.analysis.typeCheckingMode").is_some() {
        topo.remove("typeCheckingMode");
    }
    if let Some(Value::Object(proprio)) = pegar(a, "basedpyright") {
        for (k, v) in proprio.iter().filter(|(k, v)| *k != "analysis" && !v.is_null()) {
            por(&mut topo, k, v);
        }
    }
    // o "off" do basedpyright cala também o nome indefinido e o import que não existe, que o "off" do pyright (e do
    // Pylance) mostra como aviso: vindo do Python (sem o rigor próprio do basedpyright), eles voltam a ser avisos
    let rigor = topo.get("typeCheckingMode").or_else(|| analise.get("typeCheckingMode")).and_then(Value::as_str);
    if !rigor_proprio && rigor == Some("off") {
        let mut niveis = analise.get("diagnosticSeverityOverrides").and_then(Value::as_object).cloned().unwrap_or_default();
        for regra in AVISOS_DO_OFF {
            niveis.entry(regra.to_string()).or_insert_with(|| Value::from("warning"));
        }
        analise.insert("diagnosticSeverityOverrides".into(), Value::Object(niveis));
    }
    topo.insert("analysis".into(), Value::Object(analise));
    a.insert("basedpyright".into(), Value::Object(topo));
}

/// As regras que o "off" do pyright deixa como aviso e o do basedpyright desliga.
const AVISOS_DO_OFF: &[&str] = &["reportUndefinedVariable", "reportMissingImports", "reportMissingModuleSource", "reportInvalidTypeForm"];

/// O valor de uma seção (`None` = tudo); `null` quando ela não existe (o servidor fica com o padrão dele).
pub fn secao(arvore: &Map<String, Value>, secao: Option<&str>) -> Value {
    match secao.filter(|s| !s.is_empty()) {
        None => Value::Object(arvore.clone()),
        Some(s) => pegar(arvore, s).cloned().unwrap_or(Value::Null),
    }
}

/// A resposta a um `workspace/configuration`: um valor por item pedido, na ordem.
pub fn resposta(camadas: &[Map<String, Value>], params: &Value) -> Value {
    let a = arvore(camadas);
    let itens = params.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    Value::Array(itens.iter().map(|i| secao(&a, i.get("section").and_then(Value::as_str))).collect())
}

/// O rigor que vale com estas camadas (o do pyright passa por cima do de `python.analysis`, como no pyright).
pub fn rigor(camadas: &[Map<String, Value>]) -> String {
    let a = arvore(camadas);
    pegar(&a, "pyright.typeCheckingMode").or_else(|| pegar(&a, "python.analysis.typeCheckingMode")).and_then(Value::as_str).unwrap_or(RIGOR_PADRAO).to_string()
}

/// A camada das escolhas do app: o rigor da checagem de tipos por cima do VS Code (vazio = segue o VS Code).
pub fn camada_do_app(rigor: &str) -> Map<String, Value> {
    let mut m = Map::new();
    if RIGORES.contains(&rigor) {
        for k in ["python.analysis.typeCheckingMode", "pyright.typeCheckingMode"] {
            m.insert(k.into(), Value::from(rigor));
        }
        // o basedpyright segue o Python (ver [`basedpyright`]); o "off" escolhido aqui é o do Pylance, não o dele
        let b = if rigor == "off" { Value::Null } else { Value::from(rigor) };
        m.insert("basedpyright.analysis.typeCheckingMode".into(), b);
        m.insert("basedpyright.typeCheckingMode".into(), Value::Null);
    }
    m
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn mapa(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    fn pedido(secoes: &[&str]) -> Value {
        json!({ "items": secoes.iter().map(|s| json!({ "scopeUri": "file:///c%3A/p", "section": s })).collect::<Vec<_>>() })
    }

    #[test]
    fn sem_a_chave_fica_o_padrao_do_pylance() {
        // o settings.json do usuário sem nada de Python: o rigor é "off", como no VS Code
        let usuario = mapa(json!({ "workbench.colorTheme": "Dark+", "[python]": { "editor.tabSize": 4 }, "python.createEnvironment.trigger": "off" }));
        let r = resposta(&[usuario], &pedido(&["python", "python.analysis", "pyright", "rust-analyzer"]));
        assert_eq!(r[0]["analysis"]["typeCheckingMode"], "off");
        assert_eq!(r[0]["analysis"]["autoSearchPaths"], true);
        assert_eq!(r[0]["createEnvironment"]["trigger"], "off");
        assert_eq!(r[1]["typeCheckingMode"], "off");
        assert_eq!(r[2], Value::Null);
        assert_eq!(r[3], Value::Null);
        assert!(r[0].get("[python]").is_none());
    }

    #[test]
    fn chaves_do_usuario_e_do_projeto() {
        let usuario = mapa(json!({
            "python.analysis.typeCheckingMode": "basic",
            "python.analysis.extraPaths": ["libs"],
            "python.analysis.diagnosticSeverityOverrides": { "reportCallIssue": "none" },
            "python.defaultInterpreterPath": "${workspaceFolder}/.venv/Scripts/python.exe",
            "python.analysis": { "diagnosticMode": "workspace" },
        }));
        let projeto = mapa(json!({ "python.analysis.diagnosticSeverityOverrides": { "reportOptionalMemberAccess": "warning" } }));
        let r = resposta(&[usuario, projeto], &pedido(&["python"]));
        let a = &r[0]["analysis"];
        assert_eq!(a["typeCheckingMode"], "basic");
        assert_eq!(a["extraPaths"], json!(["libs"]));
        assert_eq!(a["diagnosticMode"], "workspace");
        // os objetos se juntam chave a chave
        assert_eq!(a["diagnosticSeverityOverrides"], json!({ "reportCallIssue": "none", "reportOptionalMemberAccess": "warning" }));
        assert_eq!(r[0]["pythonPath"], "${workspaceFolder}/.venv/Scripts/python.exe");
        assert_eq!(rigor(&[mapa(json!({ "python.analysis.typeCheckingMode": "basic" }))]), "basic");
    }

    #[test]
    fn a_escolha_do_app_passa_por_cima() {
        let usuario = mapa(json!({ "python.analysis.typeCheckingMode": "basic", "pyright.typeCheckingMode": "strict" }));
        assert_eq!(rigor(std::slice::from_ref(&usuario)), "strict");
        let camadas = [usuario, camada_do_app("standard")];
        let r = resposta(&camadas, &pedido(&["python.analysis", "pyright", "basedpyright.analysis"]));
        assert_eq!(r[0]["typeCheckingMode"], "standard");
        assert_eq!(r[1]["typeCheckingMode"], "standard");
        assert_eq!(r[2]["typeCheckingMode"], "standard");
        assert_eq!(rigor(&camadas), "standard");
        // vazio (seguir o VS Code) ou um valor estranho: nenhuma camada
        assert!(camada_do_app("").is_empty());
        assert!(camada_do_app("todos").is_empty());
    }

    #[test]
    fn basedpyright_segue_o_rigor_do_python() {
        // sem chave nenhuma: "off" (o padrão dele seria o "recommended") e a busca das pastas, como o Pylance
        let r = resposta(&[], &pedido(&["basedpyright.analysis", "basedpyright"]));
        assert_eq!(r[0]["typeCheckingMode"], "off");
        assert_eq!(r[0]["autoSearchPaths"], true);
        assert!(r[1].get("typeCheckingMode").is_none());
        // o "off" dele cala o nome indefinido e o import que falta; o do pyright (e do Pylance) avisa
        let niveis = &r[0]["diagnosticSeverityOverrides"];
        for regra in AVISOS_DO_OFF {
            assert_eq!(niveis[regra], "warning", "{regra}");
        }
        let r = resposta(&[mapa(json!({ "basedpyright.analysis.typeCheckingMode": "recommended" }))], &pedido(&["basedpyright.analysis"]));
        assert_eq!(r[0]["typeCheckingMode"], "recommended");
        assert!(r[0].get("diagnosticSeverityOverrides").is_none());
        // o "off" pedido ao basedpyright é o dele mesmo
        let r = resposta(&[mapa(json!({ "basedpyright.analysis.typeCheckingMode": "off" }))], &pedido(&["basedpyright.analysis"]));
        assert!(r[0].get("diagnosticSeverityOverrides").is_none());
        // com outro rigor do Python, nada é acrescentado
        let r = resposta(&[camada_do_app("basic")], &pedido(&["basedpyright.analysis"]));
        assert!(r[0].get("diagnosticSeverityOverrides").is_none());
        // "Desligado" escolhido no app vale como o do Pylance, mesmo com o rigor do basedpyright no settings.json
        let usuario = mapa(json!({ "basedpyright.analysis.typeCheckingMode": "strict" }));
        let r = resposta(&[usuario, camada_do_app("off")], &pedido(&["basedpyright.analysis"]));
        assert_eq!(r[0]["typeCheckingMode"], "off");
        assert_eq!(r[0]["diagnosticSeverityOverrides"]["reportUndefinedVariable"], "warning");
        // ele ignora o `python.analysis` quando a seção dele existe: as chaves do Python vão junto, as dele por cima
        let usuario = mapa(json!({
            "python.analysis.extraPaths": ["libs"],
            "python.analysis.diagnosticSeverityOverrides": { "reportCallIssue": "none" },
            "basedpyright.analysis.diagnosticSeverityOverrides": { "reportAny": "none" },
            "pyright.disableOrganizeImports": true,
        }));
        let r = resposta(&[usuario], &pedido(&["basedpyright.analysis", "basedpyright"]));
        assert_eq!(r[0]["extraPaths"], json!(["libs"]));
        assert_eq!(r[0]["diagnosticSeverityOverrides"]["reportCallIssue"], "none");
        assert_eq!(r[0]["diagnosticSeverityOverrides"]["reportAny"], "none");
        assert_eq!(r[0]["diagnosticSeverityOverrides"]["reportUndefinedVariable"], "warning");
        assert_eq!(r[0]["typeCheckingMode"], "off");
        assert_eq!(r[1]["disableOrganizeImports"], true);
        // o rigor do pyright vale para ele também (a não ser que ele tenha o dele)
        let r = resposta(&[mapa(json!({ "pyright.typeCheckingMode": "basic" }))], &pedido(&["basedpyright"]));
        assert_eq!(r[0]["typeCheckingMode"], "basic");
        let r = resposta(&[mapa(json!({ "pyright.typeCheckingMode": "basic", "basedpyright.analysis.typeCheckingMode": "strict" }))], &pedido(&["basedpyright"]));
        assert!(r[0].get("typeCheckingMode").is_none());
        assert_eq!(r[0]["analysis"]["typeCheckingMode"], "strict");
    }

    #[test]
    fn sem_secao_vai_tudo() {
        let r = resposta(&[], &json!({ "items": [{}] }));
        assert_eq!(r[0]["python"]["analysis"]["typeCheckingMode"], "off");
    }
}
