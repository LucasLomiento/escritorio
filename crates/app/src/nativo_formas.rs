//! Os formulários dos painéis da conversa (regra de permissão, hook, servidor MCP, loja de plugins, comando fora do
//! sandbox): quais campos aparecem e como o que você escreveu vira o pedido ao Claude Code ([`sessoes::Edicao`]). Tudo
//! aqui é puro. Do hook editado, o que o formulário não mostra fica como estava.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use sessoes::{Edicao, NovoMcp};

/// O que você escreveu ou escolheu, pela chave do campo.
pub type Valores = HashMap<&'static str, String>;

/// O hook que está sendo mudado: de onde é e como está guardado.
#[derive(Clone, Debug, PartialEq)]
pub struct HookAtual {
    pub origem: String,
    pub evento: String,
    pub quando: String,
    pub config: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Forma {
    Regra,
    /// Um hook novo ou a mudança de um.
    Hook(Option<HookAtual>),
    Mcp,
    Loja,
    /// Um comando que roda fora do sandbox.
    Excluir,
}

/// Um evento de hook (do `eventCatalog`): o nome, o resumo e se tem o "quando".
pub type Evento = (String, String, bool);

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Escolha { chave: &'static str, rotulo: &'static str, opcoes: Vec<(String, String)> },
    Campo { chave: &'static str, rotulo: &'static str, exemplo: &'static str, linhas: usize },
}

impl Forma {
    pub fn titulo(&self) -> &'static str {
        match self {
            Forma::Regra => tr!("Regra de permissão nova"),
            Forma::Hook(None) => tr!("Hook novo"),
            Forma::Hook(Some(_)) => tr!("Mudar o hook"),
            Forma::Mcp => tr!("Servidor MCP novo"),
            Forma::Loja => tr!("Loja de plugins nova"),
            Forma::Excluir => tr!("Comando fora do sandbox"),
        }
    }

    /// O aviso em cima dos campos.
    pub fn nota(&self) -> &'static str {
        match self {
            Forma::Regra => tr!("Exemplos: Bash(npm test:*), Read(./docs/**), WebFetch(domain:docs.dev). Uma recusa vale mais que uma liberação."),
            Forma::Hook(_) => tr!("Um hook roda sozinho no seu computador, com as suas permissões, sempre que o evento acontece."),
            Forma::Mcp => tr!("Um servidor MCP roda com as suas permissões e o Claude usa o que ele oferece. Adicione só os de confiança."),
            Forma::Loja => tr!("Um repositório do GitHub (dono/repo), um endereço git ou uma pasta. Os plugins rodam no seu computador: use só lojas de confiança."),
            Forma::Excluir => tr!("O comando que combinar com este padrão roda fora do sandbox. Exemplo: npm run test:*"),
        }
    }
}

fn op(v: &str, r: &str) -> (String, String) {
    (v.to_string(), r.to_string())
}

fn onde_guardar() -> Vec<(String, String)> {
    vec![
        op("localSettings", tr!("Este projeto, só neste computador")),
        op("projectSettings", tr!("Este projeto, para todos")),
        op("userSettings", tr!("Todos os seus projetos")),
    ]
}

/// Com que valores o formulário abre.
pub fn iniciais(f: &Forma, eventos: &[Evento]) -> Valores {
    let mut v = Valores::new();
    match f {
        Forma::Regra => {
            v.insert("efeito", "allow".into());
            v.insert("onde", "localSettings".into());
        }
        Forma::Mcp => {
            v.insert("transporte", "http".into());
            v.insert("escopo", "local".into());
        }
        Forma::Hook(None) => {
            v.insert("onde", "localSettings".into());
            v.insert("evento", eventos.first().map(|e| e.0.clone()).unwrap_or_else(|| "PreToolUse".into()));
            v.insert("tipo", "command".into());
            v.insert("fundo", "nao".into());
        }
        Forma::Hook(Some(h)) => {
            let texto = |k: &str| h.config.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            v.insert("onde", h.origem.clone());
            v.insert("evento", h.evento.clone());
            v.insert("quando", h.quando.clone());
            v.insert("tipo", h.config.get("type").and_then(Value::as_str).unwrap_or("command").to_string());
            v.insert("comando", texto("command"));
            v.insert("pedido", texto("prompt"));
            v.insert("modelo", texto("model"));
            v.insert("url", texto("url"));
            v.insert("servidor", texto("server"));
            v.insert("ferramenta", texto("tool"));
            v.insert("se", texto("if"));
            v.insert("mensagem", texto("statusMessage"));
            v.insert("fundo", if h.config.get("async") == Some(&Value::Bool(true)) { "sim" } else { "nao" }.into());
            v.insert("prazo", h.config.get("timeout").filter(|t| t.is_number()).map(Value::to_string).unwrap_or_default());
            v.insert("cabecalhos", nomes_dos_cabecalhos(&h.config));
            v.insert("entrada", h.config.get("input").filter(|i| i.is_object()).map(Value::to_string).unwrap_or_default());
        }
        Forma::Loja | Forma::Excluir => {}
    }
    v
}

/// Só os nomes: os valores guardados não aparecem aqui.
fn nomes_dos_cabecalhos(config: &Value) -> String {
    config.get("headers").and_then(Value::as_object).map(|h| h.keys().map(|k| format!("{k}: ")).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

/// O que o formulário mostra com o que está escolhido agora.
pub fn itens(f: &Forma, v: &Valores, eventos: &[Evento]) -> Vec<Item> {
    let campo = |chave, rotulo, exemplo, linhas| Item::Campo { chave, rotulo, exemplo, linhas };
    let escolha = |chave, rotulo, opcoes| Item::Escolha { chave, rotulo, opcoes };
    let tem = |k: &str| v.get(k).map(String::as_str).unwrap_or("");
    match f {
        Forma::Regra => vec![
            escolha("efeito", tr!("O que fazer"), vec![op("allow", tr!("Liberar")), op("ask", tr!("Sempre perguntar")), op("deny", tr!("Recusar"))]),
            campo("regra", tr!("Regra"), "Bash(npm test:*)", 1),
            escolha("onde", tr!("Onde vale"), onde_guardar()),
        ],
        Forma::Mcp => {
            let mut i = vec![
                campo("nome", tr!("Nome"), "docs", 1),
                escolha("transporte", tr!("Tipo"), vec![op("http", tr!("Endereço (HTTP)")), op("sse", tr!("Endereço antigo (SSE)")), op("stdio", tr!("Programa deste computador"))]),
            ];
            if tem("transporte") == "stdio" {
                i.push(campo("comando", tr!("Programa e argumentos"), "npx -y @playwright/mcp@latest", 1));
                i.push(campo("variaveis", tr!("Variáveis de ambiente, uma por linha (opcional)"), "NOME=valor", 2));
            } else {
                i.push(campo("url", tr!("Endereço"), "https://mcp.exemplo.dev/mcp", 1));
                i.push(campo("cabecalhos", tr!("Cabeçalhos, um por linha (opcional)"), "Authorization: Bearer …", 2));
            }
            i.push(escolha("escopo", tr!("Onde vale"), vec![op("local", tr!("Este projeto, só neste computador")), op("project", tr!("Este projeto, para todos")), op("user", tr!("Todos os seus projetos"))]));
            i
        }
        Forma::Hook(_) => {
            let mut nomes: Vec<(String, String)> = eventos.iter().map(|e| (e.0.clone(), e.0.clone())).collect();
            if nomes.is_empty() {
                nomes.push(op(tem("evento"), tem("evento")));
            }
            let mut i = vec![escolha("evento", tr!("Evento"), nomes)];
            if eventos.iter().any(|e| e.0 == tem("evento") && e.2) || !tem("quando").is_empty() {
                i.push(campo("quando", tr!("Só quando combinar com (opcional)"), "Bash|Edit", 1));
            }
            i.push(escolha(
                "tipo",
                tr!("O que roda"),
                vec![op("command", tr!("Um comando")), op("prompt", tr!("Um pedido ao Claude")), op("agent", tr!("Um agente")), op("http", tr!("Um endereço")), op("mcp_tool", tr!("Uma ferramenta MCP"))],
            ));
            match tem("tipo") {
                "prompt" | "agent" => {
                    i.push(campo("pedido", tr!("Pedido"), "", 3));
                    i.push(campo("modelo", tr!("Modelo (opcional)"), "haiku", 1));
                }
                "http" => {
                    i.push(campo("url", tr!("Endereço"), "https://exemplo.dev/hook", 1));
                    i.push(campo("cabecalhos", tr!("Cabeçalhos, um por linha (os guardados ficam, se você não mexer)"), "Authorization: Bearer …", 2));
                }
                "mcp_tool" => {
                    i.push(campo("servidor", tr!("Servidor MCP"), "docs", 1));
                    i.push(campo("ferramenta", tr!("Ferramenta"), "buscar", 1));
                    i.push(campo("entrada", tr!("Entrada em JSON (opcional)"), "{}", 2));
                }
                _ => {
                    i.push(campo("comando", tr!("Comando"), "npx prettier --check .", 2));
                    i.push(escolha("fundo", tr!("O Claude espera ele acabar?"), vec![op("nao", tr!("Espera")), op("sim", tr!("Roda em segundo plano"))]));
                }
            }
            i.push(campo("se", tr!("Só quando a ferramenta combinar com (opcional)"), "Bash(git *)", 1));
            i.push(campo("prazo", tr!("Prazo em segundos (opcional)"), "60", 1));
            i.push(campo("mensagem", tr!("Mensagem enquanto roda (opcional)"), "", 1));
            // o hook que já existe fica no arquivo dele
            if matches!(f, Forma::Hook(None)) {
                i.push(escolha("onde", tr!("Onde vale"), onde_guardar()));
            }
            i
        }
        Forma::Loja => vec![campo("origem", tr!("De onde vem"), "anthropics/claude-plugins-official", 1)],
        Forma::Excluir => vec![campo("padrao", tr!("Comando"), "npm run test:*", 1)],
    }
}

/// O que você escreveu virado no pedido ao Claude Code, ou o que falta.
pub fn montar(f: &Forma, v: &Valores) -> Result<Edicao, String> {
    let tem = |k: &str| v.get(k).map(|s| s.trim().to_string()).unwrap_or_default();
    let preciso = |k: &str, nome: &str| Some(tem(k)).filter(|s| !s.is_empty()).ok_or_else(|| trf!("Falta preencher: {campo}", campo = nome));
    Ok(match f {
        Forma::Regra => Edicao::Regra { regra: preciso("regra", tr!("Regra"))?, efeito: tem("efeito"), destino: tem("onde") },
        Forma::Loja => Edicao::LojaAdicionar { origem: preciso("origem", tr!("De onde vem"))? },
        Forma::Excluir => Edicao::Sandbox(json!({"excludeCommand": preciso("padrao", tr!("Comando"))?})),
        Forma::Mcp => {
            let nome = preciso("nome", tr!("Nome"))?;
            if !nome.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
                return Err(tr!("O nome do servidor só pode ter letras sem acento, números, \"-\" e \"_\".").into());
            }
            let transporte = tem("transporte");
            let mut m = NovoMcp { nome, escopo: tem("escopo"), transporte: transporte.clone(), ..Default::default() };
            if transporte == "stdio" {
                m.alvo = partes(&preciso("comando", tr!("Programa e argumentos"))?)?;
                m.variaveis = linhas(&tem("variaveis"));
                if let Some(i) = m.variaveis.iter().position(|l| l.split_once('=').is_none_or(|(n, _)| n.trim().is_empty())) {
                    return Err(trf!("A variável da linha {n} precisa ser NOME=valor.", n = i + 1));
                }
            } else {
                let url = preciso("url", tr!("Endereço"))?;
                if !(url.starts_with("https://") || url.starts_with("http://")) {
                    return Err(tr!("O endereço precisa começar com https:// ou http://.").into());
                }
                m.alvo = vec![url];
                m.cabecalhos = linhas(&tem("cabecalhos"));
                if let Some(i) = m.cabecalhos.iter().position(|l| l.split_once(':').is_none_or(|(n, _)| n.trim().is_empty())) {
                    return Err(trf!("O cabeçalho da linha {n} precisa ser Nome: valor.", n = i + 1));
                }
            }
            Edicao::McpAdicionar(m)
        }
        Forma::Hook(atual) => {
            let hook = montar_hook(atual.as_ref(), v)?;
            let mut p = json!({"op": if atual.is_some() { "replace" } else { "add" }, "source": tem("onde"), "event": tem("evento"), "matcher": tem("quando"), "hook": hook});
            if let Some(h) = atual {
                p["target"] = json!({"event": h.evento, "matcher": h.quando, "hook": h.config});
                // a mudança é no arquivo onde ele está; mudar de lugar seria outro hook
                p["source"] = json!(h.origem);
            }
            Edicao::Hook(p)
        }
    })
}

/// O pedido para tirar um hook.
pub fn tirar_hook(h: &HookAtual) -> Edicao {
    Edicao::Hook(json!({"op": "remove", "source": h.origem, "event": h.evento, "target": {"event": h.evento, "matcher": h.quando, "hook": h.config}}))
}

fn montar_hook(atual: Option<&HookAtual>, v: &Valores) -> Result<Value, String> {
    let tem = |k: &str| v.get(k).map(|s| s.trim().to_string()).unwrap_or_default();
    let tipo = tem("tipo");
    // do mesmo tipo, o que o formulário não mostra (shell, args…) fica
    let mut h: Map<String, Value> = match atual {
        Some(a) if a.config.get("type").and_then(Value::as_str) == Some(tipo.as_str()) => a.config.as_object().cloned().unwrap_or_default(),
        _ => Map::new(),
    };
    h.insert("type".into(), json!(tipo));
    let preciso = |k: &str, nome: &str| Some(tem(k)).filter(|s| !s.is_empty()).ok_or_else(|| trf!("Falta preencher: {campo}", campo = nome));
    let mut por = |k: &str, valor: Option<Value>| {
        match valor {
            Some(x) => h.insert(k.into(), x),
            None => h.remove(k),
        };
    };
    let texto = |s: String| Some(s).filter(|s| !s.is_empty()).map(Value::String);
    match tipo.as_str() {
        "prompt" | "agent" => {
            por("prompt", Some(json!(preciso("pedido", tr!("Pedido"))?)));
            por("model", texto(tem("modelo")));
        }
        "http" => {
            por("url", Some(json!(preciso("url", tr!("Endereço"))?)));
            let escrito = tem("cabecalhos");
            let antes = atual.map(|a| nomes_dos_cabecalhos(&a.config)).unwrap_or_default();
            if escrito == antes.trim() {
                // sem mexer: não vai no pedido, e o Claude Code mantém os valores guardados
                por("headers", None);
            } else {
                let mut c = Map::new();
                for (i, l) in linhas(&escrito).iter().enumerate() {
                    let (n, x) = l.split_once(':').filter(|(n, _)| !n.trim().is_empty()).ok_or_else(|| trf!("O cabeçalho da linha {n} precisa ser Nome: valor.", n = i + 1))?;
                    c.insert(n.trim().to_string(), json!(x.trim()));
                }
                por("headers", Some(Value::Object(c)));
            }
        }
        "mcp_tool" => {
            por("server", Some(json!(preciso("servidor", tr!("Servidor MCP"))?)));
            por("tool", Some(json!(preciso("ferramenta", tr!("Ferramenta"))?)));
            let e = tem("entrada");
            let entrada = if e.is_empty() { None } else { Some(serde_json::from_str::<Value>(&e).ok().filter(Value::is_object).ok_or_else(|| tr!("A entrada precisa ser um objeto JSON.").to_string())?) };
            por("input", entrada);
        }
        _ => {
            por("command", Some(json!(preciso("comando", tr!("Comando"))?)));
            por("async", (tem("fundo") == "sim").then_some(Value::Bool(true)));
        }
    }
    por("if", texto(tem("se")));
    por("statusMessage", texto(tem("mensagem")));
    let prazo = tem("prazo");
    let prazo = if prazo.is_empty() {
        None
    } else {
        let n: f64 = prazo.replace(',', ".").parse().ok().filter(|n: &f64| n.is_finite() && *n > 0.).ok_or_else(|| tr!("O prazo precisa ser um número maior que 0.").to_string())?;
        Some(if n.fract() == 0. { json!(n as u64) } else { json!(n) })
    };
    por("timeout", prazo);
    Ok(Value::Object(h))
}

fn linhas(s: &str) -> Vec<String> {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

/// Uma linha de comando em pedaços: as aspas juntam o que tem espaço, e a barra invertida é só uma barra (os caminhos do
/// Windows).
pub fn partes(s: &str) -> Result<Vec<String>, String> {
    let mut v = Vec::new();
    let mut atual: Option<String> = None;
    let mut aspas: Option<char> = None;
    for c in s.chars() {
        match aspas {
            Some(a) if c == a => aspas = None,
            Some(_) => atual.get_or_insert_default().push(c),
            None if c == '"' || c == '\'' => {
                aspas = Some(c);
                atual.get_or_insert_default();
            }
            None if c.is_whitespace() => v.extend(atual.take()),
            None => atual.get_or_insert_default().push(c),
        }
    }
    if aspas.is_some() {
        return Err(tr!("Faltou fechar as aspas.").into());
    }
    v.extend(atual);
    Ok(v)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn v(p: &[(&'static str, &str)]) -> Valores {
        p.iter().map(|(k, x)| (*k, x.to_string())).collect()
    }

    #[test]
    fn linha_de_comando_em_pedacos() {
        assert_eq!(partes(r#"npx -y "meu servidor" --pasta 'C:\a b' C:\x\y"#).unwrap(), ["npx", "-y", "meu servidor", "--pasta", r"C:\a b", r"C:\x\y"]);
        assert_eq!(partes(r#"a """#).unwrap(), ["a", ""]);
        assert!(partes("a \"b").is_err());
    }

    #[test]
    fn servidor_mcp() {
        let e = montar(&Forma::Mcp, &v(&[("nome", " docs "), ("transporte", "http"), ("escopo", "user"), ("url", "https://x.dev/mcp"), ("cabecalhos", "A: 1\n\n B: 2 "), ("comando", "sobra")])).unwrap();
        assert_eq!(
            e,
            Edicao::McpAdicionar(NovoMcp { nome: "docs".into(), escopo: "user".into(), transporte: "http".into(), alvo: vec!["https://x.dev/mcp".into()], variaveis: vec![], cabecalhos: vec!["A: 1".into(), "B: 2".into()] })
        );
        let com = |nome: &str, url: &str, cab: &str| montar(&Forma::Mcp, &v(&[("nome", nome), ("transporte", "http"), ("url", url), ("cabecalhos", cab)]));
        assert!(com("", "https://x", "").is_err());
        assert!(com("com espaço", "https://x", "").is_err());
        assert!(com("a", "x.dev", "").is_err());
        assert!(com("a", "https://x", "sem dois pontos").is_err());
        assert!(montar(&Forma::Mcp, &v(&[("nome", "a"), ("transporte", "stdio"), ("comando", "node s.js"), ("variaveis", "SEM")])).is_err());
    }

    #[test]
    fn hook_novo_mudado_e_tirado() {
        let Edicao::Hook(p) = montar(&Forma::Hook(None), &v(&[("onde", "localSettings"), ("evento", "Stop"), ("tipo", "command"), ("comando", "fim.sh"), ("prazo", "30"), ("fundo", "sim")])).unwrap() else { panic!() };
        assert_eq!(p, json!({"op": "add", "source": "localSettings", "event": "Stop", "matcher": "", "hook": {"type": "command", "command": "fim.sh", "async": true, "timeout": 30}}));

        // o que o formulário não mostra fica, e o alvo vai como estava
        let h = HookAtual { origem: "userSettings".into(), evento: "PreToolUse".into(), quando: "Bash".into(), config: json!({"type": "command", "command": "a", "shell": "bash", "timeout": 5}) };
        let f = Forma::Hook(Some(h.clone()));
        let mut i = iniciais(&f, &[]);
        i.insert("comando", "b".into());
        i.insert("prazo", String::new());
        let Edicao::Hook(p) = montar(&f, &i).unwrap() else { panic!() };
        assert_eq!(p["hook"], json!({"type": "command", "command": "b", "shell": "bash"}));
        assert_eq!(p["target"], json!({"event": "PreToolUse", "matcher": "Bash", "hook": h.config}));
        assert_eq!((p["op"].as_str(), p["source"].as_str(), p["matcher"].as_str()), (Some("replace"), Some("userSettings"), Some("Bash")));
        let Edicao::Hook(p) = tirar_hook(&h) else { panic!() };
        assert_eq!(p["op"], "remove");
        assert!(p.get("hook").is_none());

        assert!(montar(&Forma::Hook(None), &v(&[("tipo", "command")])).is_err());
        assert!(montar(&Forma::Hook(None), &v(&[("tipo", "command"), ("comando", "a"), ("prazo", "já")])).is_err());
        assert!(montar(&Forma::Hook(None), &v(&[("tipo", "mcp_tool"), ("servidor", "a"), ("ferramenta", "b"), ("entrada", "[1]")])).is_err());
    }

    #[test]
    fn cabecalhos_guardados_do_hook_so_mudam_se_voce_mexer() {
        let h = HookAtual { origem: "userSettings".into(), evento: "Stop".into(), quando: String::new(), config: json!({"type": "http", "url": "https://x.dev", "headers": {"X-Chave": "•••"}}) };
        let f = Forma::Hook(Some(h));
        let mut i = iniciais(&f, &[]);
        assert_eq!(i["cabecalhos"], "X-Chave: ");
        let Edicao::Hook(p) = montar(&f, &i).unwrap() else { panic!() };
        assert!(p["hook"].get("headers").is_none());
        i.insert("cabecalhos", "X-Chave: nova".into());
        let Edicao::Hook(p) = montar(&f, &i).unwrap() else { panic!() };
        assert_eq!(p["hook"]["headers"], json!({"X-Chave": "nova"}));
    }

    #[test]
    fn campos_conforme_a_escolha() {
        let chaves = |f: &Forma, v: &Valores| itens(f, v, &[("PreToolUse".into(), String::new(), true), ("Stop".into(), String::new(), false)]).iter().map(|i| match i { Item::Campo { chave, .. } | Item::Escolha { chave, .. } => *chave }).collect::<Vec<_>>();
        assert!(chaves(&Forma::Mcp, &v(&[("transporte", "stdio")])).contains(&"comando"));
        assert!(!chaves(&Forma::Mcp, &v(&[("transporte", "http")])).contains(&"comando"));
        assert!(chaves(&Forma::Hook(None), &v(&[("evento", "PreToolUse")])).contains(&"quando"));
        assert!(!chaves(&Forma::Hook(None), &v(&[("evento", "Stop")])).contains(&"quando"));
        assert!(montar(&Forma::Regra, &v(&[("regra", " ")])).is_err());
        assert!(montar(&Forma::Excluir, &v(&[("padrao", "npm test")])).is_ok());
        assert!(montar(&Forma::Loja, &v(&[("origem", "dono/repo")])).is_ok());
    }
}
