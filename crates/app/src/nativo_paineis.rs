//! Os painéis dos comandos da conversa nativa (`/mcp`, `/status`, `/memory`, `/hooks`, `/skills`, `/permissions`…): o que
//! o Claude Code responde (`sessoes::Pergunta`) virado nas linhas que a conversa mostra. Tudo aqui é puro. A leitura é
//! tolerante: um campo que falta ou muda de forma numa versão nova some da linha, não derruba o painel. Da configuração
//! de um servidor MCP só se lê o tipo e o endereço sem o que vem depois do "?" (ou o programa, sem os argumentos): o
//! resto pode ter chaves e não aparece nem fica guardado.

use serde_json::Value;

/// Um painel aberto na conversa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Painel {
    Mcp,
    Situacao,
    Memoria,
    Hooks,
    Skills,
    Permissoes,
    Exportar,
    DeLado,
}

/// O painel de um comando digitado sem argumentos (o nome ou um apelido dele).
pub fn painel_do_comando(nome: &str) -> Option<Painel> {
    Some(match nome {
        "mcp" => Painel::Mcp,
        "status" => Painel::Situacao,
        "memory" => Painel::Memoria,
        "hooks" => Painel::Hooks,
        "skills" => Painel::Skills,
        "permissions" | "allowed-tools" => Painel::Permissoes,
        "export" => Painel::Exportar,
        _ => return None,
    })
}

/// Os comandos que o app trata e o Claude Code não lista no modo da conversa: o nome, o que faz, o argumento e os
/// apelidos (para o menu de "/").
pub fn comandos_do_app() -> Vec<(&'static str, &'static str, Option<&'static str>, &'static [&'static str])> {
    vec![
        ("mcp", tr!("Servidores MCP: ver, ligar, entrar na conta e reconectar"), None, &[]),
        ("status", tr!("Versão, conta, modelo e servidores desta sessão"), None, &[]),
        ("memory", tr!("Os CLAUDE.md e o que o Claude lembra deste projeto"), None, &[]),
        ("hooks", tr!("Os hooks que valem nesta sessão"), None, &[]),
        ("skills", tr!("As skills e quem pode usar cada uma"), None, &[]),
        ("permissions", tr!("As regras de permissão que valem nesta sessão"), None, &["allowed-tools"]),
        ("export", tr!("Copia ou salva a conversa em texto"), None, &[]),
        ("copy", tr!("Copia a última resposta do Claude"), None, &[]),
        ("resume", tr!("As conversas desta pasta, para continuar uma delas"), None, &["continue"]),
        ("btw", tr!("Pergunta de lado, sem entrar na conversa nem parar o Claude"), Some(tr!("<pergunta>")), &[]),
    ]
}

fn txt<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn lista<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn sim(v: &Value, k: &str) -> bool {
    v.get(k) == Some(&Value::Bool(true))
}

/// Uma linha só, sem caracteres de controle, com até `n` caracteres.
fn curto(s: &str, n: usize) -> String {
    let limpo = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    if limpo.chars().count() <= n { limpo } else { limpo.chars().take(n).chain(['…']).collect() }
}

// ---------------------------------------------------------------- MCP

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoMcp {
    Conectado,
    Conectando,
    PrecisaEntrar,
    Falhou,
    Desligado,
}

impl EstadoMcp {
    pub fn rotulo(self) -> &'static str {
        match self {
            EstadoMcp::Conectado => tr!("Conectado"),
            EstadoMcp::Conectando => tr!("Conectando…"),
            EstadoMcp::PrecisaEntrar => tr!("Precisa entrar na conta"),
            EstadoMcp::Falhou => tr!("Falhou"),
            EstadoMcp::Desligado => tr!("Desligado"),
        }
    }
}

/// Como se entra na conta de um servidor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntradaMcp {
    /// Pelo navegador, com o Claude Code esperando a volta (servidores http e sse).
    Navegador,
    /// Um conector da conta do claude.ai: a conexão é feita na página deles.
    ClaudeAi,
    /// Um programa deste computador: não tem conta.
    Nenhuma,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServidorMcp {
    pub nome: String,
    pub estado: EstadoMcp,
    pub entrada: EntradaMcp,
    /// De onde veio (user, project, local, claudeai, plugin…).
    pub escopo: String,
    /// O endereço (sem o que vem depois do "?") ou o programa.
    pub onde: Option<String>,
    pub versao: Option<String>,
    pub erro: Option<String>,
    pub ferramentas: Vec<(String, Option<String>)>,
}

/// O endereço sem usuário, senha, parâmetros nem âncora.
fn endereco_limpo(u: &str) -> String {
    let u = u.split(['?', '#']).next().unwrap_or(u);
    match u.split_once("://") {
        Some((esquema, resto)) => {
            let fim = resto.find('/').unwrap_or(resto.len());
            let (host, caminho) = resto.split_at(fim);
            format!("{esquema}://{}{caminho}", host.rsplit('@').next().unwrap_or(host))
        }
        None => u.to_string(),
    }
}

pub fn servidores_mcp(v: &Value) -> Vec<ServidorMcp> {
    let mut s: Vec<ServidorMcp> = lista(v, "mcpServers")
        .iter()
        .filter_map(|x| {
            let nome = txt(x, "name")?.to_string();
            let config = x.get("config").unwrap_or(&Value::Null);
            let tipo = txt(config, "type").unwrap_or("stdio");
            Some(ServidorMcp {
                nome,
                estado: match txt(x, "status").unwrap_or("") {
                    "connected" => EstadoMcp::Conectado,
                    "needs-auth" => EstadoMcp::PrecisaEntrar,
                    "pending" => EstadoMcp::Conectando,
                    "disabled" => EstadoMcp::Desligado,
                    _ => EstadoMcp::Falhou,
                },
                entrada: match tipo {
                    "claudeai-proxy" => EntradaMcp::ClaudeAi,
                    "http" | "sse" => EntradaMcp::Navegador,
                    _ => EntradaMcp::Nenhuma,
                },
                escopo: txt(x, "scope").or_else(|| txt(x, "source")).unwrap_or("").to_string(),
                onde: txt(config, "url").map(endereco_limpo).or_else(|| txt(config, "command").map(str::to_string)).map(|s| curto(&s, 200)),
                versao: x.get("serverInfo").and_then(|i| txt(i, "version")).map(|s| curto(s, 40)),
                erro: txt(x, "error").map(|e| curto(e, 400)),
                ferramentas: lista(x, "tools").iter().filter_map(|f| Some((txt(f, "name")?.to_string(), txt(f, "description").map(|d| curto(d, 200))))).collect(),
            })
        })
        .collect();
    // os que pedem alguma coisa sua primeiro; depois pelo nome
    let peso = |e: EstadoMcp| match e {
        EstadoMcp::PrecisaEntrar | EstadoMcp::Falhou => 0,
        EstadoMcp::Conectando | EstadoMcp::Conectado => 1,
        EstadoMcp::Desligado => 2,
    };
    s.sort_by_key(|x| (peso(x.estado), x.nome.to_lowercase()));
    s
}

/// De onde o servidor (ou a regra, ou o hook) veio, em palavras.
pub fn escopo_em_palavras(e: &str) -> String {
    match e {
        "user" | "userSettings" => tr!("suas configurações").into(),
        "project" | "projectSettings" => tr!("do projeto").into(),
        "local" | "localSettings" => tr!("deste projeto, só neste computador").into(),
        "claudeai" => "claude.ai".into(),
        "plugin" | "pluginHook" => tr!("de um plugin").into(),
        "enterprise" | "managed" | "policySettings" => tr!("da sua organização").into(),
        "session" | "sessionHook" | "dynamic" | "cliArg" | "command" => tr!("só desta sessão").into(),
        outro => outro.to_string(),
    }
}

// ---------------------------------------------------------------- listas

/// O que o clique numa linha faz.
#[derive(Clone, Debug, PartialEq)]
pub enum AoClicar {
    /// Abre o arquivo na IDE.
    Arquivo(String),
    /// Põe o texto na caixa da conversa.
    NaCaixa(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Linha {
    pub titulo: String,
    pub detalhe: Option<String>,
    /// À direita, apagado (o estado, a origem).
    pub lado: Option<String>,
    pub clique: Option<AoClicar>,
    /// Existe, mas não vale agora.
    pub apagada: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grupo {
    pub titulo: String,
    pub linhas: Vec<Linha>,
}

fn com_linhas(g: Vec<Grupo>) -> Vec<Grupo> {
    g.into_iter().filter(|g| !g.linhas.is_empty()).collect()
}

/// `get_status`: as seções como o Claude Code as escreve.
pub fn situacao(v: &Value) -> Vec<Grupo> {
    com_linhas(
        lista(v, "sections")
            .iter()
            .map(|s| Grupo {
                titulo: txt(s, "title").unwrap_or("").to_string(),
                linhas: lista(s, "rows")
                    .iter()
                    .filter_map(|r| {
                        let valor = txt(r, "value")?;
                        Some(Linha { titulo: txt(r, "label").unwrap_or("").to_string(), detalhe: Some(curto(valor, 600)), ..Default::default() })
                    })
                    .collect(),
            })
            .collect(),
    )
}

/// `get_memory_dialog`: os arquivos de instruções e as memórias (o clique abre na IDE). O arquivo que ainda não existe
/// aparece apagado: quem o cria é você ou o Claude.
pub fn memoria(v: &Value) -> Vec<Grupo> {
    let arquivos = lista(v, "files")
        .iter()
        .filter_map(|f| {
            let caminho = txt(f, "path")?;
            let existe = f.get("exists") != Some(&Value::Bool(false));
            Some(Linha {
                titulo: curto(txt(f, "label").unwrap_or(caminho), 120),
                detalhe: Some(caminho.to_string()),
                lado: if existe { None } else { Some(tr!("ainda não existe").into()) },
                clique: existe.then(|| AoClicar::Arquivo(caminho.to_string())),
                apagada: !existe,
            })
        })
        .collect();
    let memorias = lista(v, "memories")
        .iter()
        .filter_map(|m| {
            let caminho = txt(m, "path")?;
            Some(Linha {
                titulo: curto(txt(m, "name").unwrap_or(caminho), 120),
                detalhe: txt(m, "description").map(|d| curto(d, 300)),
                lado: txt(m, "type").map(str::to_string),
                clique: Some(AoClicar::Arquivo(caminho.to_string())),
                apagada: false,
            })
        })
        .collect();
    let automatica = v.get("auto_memory").map(|a| if sim(a, "enabled") { tr!("O que o Claude lembra (memória automática ligada)") } else { tr!("O que o Claude lembra (memória automática desligada)") });
    com_linhas(vec![
        Grupo { titulo: tr!("Instruções").into(), linhas: arquivos },
        Grupo { titulo: automatica.unwrap_or(tr!("O que o Claude lembra")).into(), linhas: memorias },
    ])
}

/// `get_hooks_listing`: os hooks por evento.
pub fn hooks(v: &Value) -> Vec<Grupo> {
    let mut g: Vec<Grupo> = Vec::new();
    for h in lista(v, "hooks") {
        let Some(evento) = txt(h, "event") else { continue };
        let quando = txt(h, "matcher");
        let linha = Linha {
            titulo: curto(txt(h, "displayText").or_else(|| txt(h, "commandText")).unwrap_or("?"), 200),
            detalhe: match (quando, txt(h, "condition")) {
                (Some(q), Some(c)) => Some(format!("{} · {}", curto(q, 120), curto(c, 120))),
                (Some(x), None) | (None, Some(x)) => Some(curto(x, 200)),
                _ => None,
            },
            lado: txt(h, "pluginName").map(str::to_string).or_else(|| txt(h, "source").map(escopo_em_palavras)),
            clique: None,
            apagada: sim(h, "disabled"),
        };
        match g.iter_mut().find(|x| x.titulo == evento) {
            Some(x) => x.linhas.push(linha),
            None => g.push(Grupo { titulo: evento.to_string(), linhas: vec![linha] }),
        }
    }
    g
}

/// Todos os hooks desligados, ou só os da organização valendo.
pub fn aviso_dos_hooks(v: &Value) -> Option<&'static str> {
    let p = v.get("policy")?;
    if sim(p, "disabledByPolicy") || sim(p, "allDisabled") {
        Some(tr!("Os hooks estão desligados nas configurações do Claude Code."))
    } else if sim(p, "managedOnly") {
        Some(tr!("Só valem os hooks da sua organização."))
    } else {
        None
    }
}

/// `get_skills_dialog`: as skills e quem usa cada uma (o clique põe o comando na caixa).
pub fn skills(v: &Value) -> Vec<Grupo> {
    let mut linhas: Vec<Linha> = lista(v, "skills")
        .iter()
        .filter_map(|s| {
            let nome = txt(s, "name")?;
            let estado = txt(s, "state").unwrap_or("on");
            Some(Linha {
                titulo: format!("/{nome}"),
                detalhe: txt(s, "description").map(|d| curto(d, 300)).or_else(|| txt(s, "source").map(|o| curto(o, 120))),
                lado: Some(
                    match estado {
                        "on" => tr!("ligada"),
                        "name-only" => tr!("o Claude só vê o nome"),
                        "user-invocable-only" => tr!("só você usa"),
                        "off" => tr!("desligada"),
                        outro => outro,
                    }
                    .to_string(),
                ),
                clique: (estado != "off").then(|| AoClicar::NaCaixa(format!("/{nome} "))),
                apagada: estado == "off",
            })
        })
        .collect();
    linhas.sort_by_key(|l| (l.apagada, l.titulo.to_lowercase()));
    com_linhas(vec![Grupo { titulo: String::new(), linhas }])
}

/// `list_permission_rules`: as regras por efeito e as pastas liberadas.
pub fn permissoes(v: &Value) -> Vec<Grupo> {
    let e = v.get("state").unwrap_or(v);
    let regras = |efeito: &str| -> Vec<Linha> {
        lista(e, "rules")
            .iter()
            .filter(|r| txt(r, "behavior") == Some(efeito))
            .filter_map(|r| {
                Some(Linha { titulo: curto(txt(r, "rule")?, 400), lado: txt(r, "source").map(escopo_em_palavras), apagada: sim(r, "notInEffect"), ..Default::default() })
            })
            .collect()
    };
    let mut pastas: Vec<Linha> = txt(e, "originalCwd").map(|p| Linha { titulo: p.to_string(), lado: Some(tr!("a pasta da sessão").into()), ..Default::default() }).into_iter().collect();
    pastas.extend(lista(e, "workspaceDirectories").iter().filter_map(|p| Some(Linha { titulo: txt(p, "path")?.to_string(), lado: txt(p, "source").map(escopo_em_palavras), ..Default::default() })));
    com_linhas(vec![
        Grupo { titulo: tr!("Recusadas").into(), linhas: regras("deny") },
        Grupo { titulo: tr!("Sempre perguntam").into(), linhas: regras("ask") },
        Grupo { titulo: tr!("Liberadas").into(), linhas: regras("allow") },
        Grupo { titulo: tr!("Pastas em que ele trabalha").into(), linhas: pastas },
    ])
}

/// `export_conversation`: o texto e o nome sugerido (só o nome, sem pasta).
pub fn exportada(v: &Value) -> Option<(String, String)> {
    let texto = v.get("text").and_then(Value::as_str).filter(|t| !t.trim().is_empty())?;
    let nome = txt(v, "default_filename").and_then(|n| n.rsplit(['/', '\\']).next()).filter(|n| !n.is_empty() && *n != "." && *n != "..");
    Some((texto.to_string(), nome.unwrap_or("conversa.txt").to_string()))
}

/// `side_question`: a resposta (`None` = ele não respondeu).
pub fn resposta_de_lado(v: &Value) -> Option<String> {
    txt(v, "response").map(str::to_string)
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn mcp_em_ordem_e_sem_segredos() {
        let v = json!({"mcpServers": [
            {"name": "parado", "status": "disabled", "config": {"type": "http", "url": "https://x.dev/mcp"}},
            {"name": "Beta", "status": "connected", "scope": "user", "serverInfo": {"name": "b", "version": "1.2"}, "config": {"command": "npx", "args": ["--token", "segredo"], "env": {"K": "segredo"}}, "tools": [{"name": "ler", "description": "Lê\num arquivo"}, {"description": "sem nome"}]},
            {"name": "contas", "status": "needs-auth", "config": {"type": "http", "url": "https://u:segredo@api.dev/mcp?key=segredo#x", "headers": {"Authorization": "segredo"}}},
            {"name": "agenda", "status": "connected", "scope": "claudeai", "config": {"type": "claudeai-proxy", "url": "https://claude.ai/x", "id": "mcprs1"}},
            {"name": "novo", "status": "estado-novo", "error": "caiu"},
            {"status": "connected"}
        ]});
        let s = servidores_mcp(&v);
        assert_eq!(s.iter().map(|x| x.nome.as_str()).collect::<Vec<_>>(), ["contas", "novo", "agenda", "Beta", "parado"]);
        assert_eq!((s[0].estado, s[0].entrada, s[0].onde.as_deref()), (EstadoMcp::PrecisaEntrar, EntradaMcp::Navegador, Some("https://api.dev/mcp")));
        assert_eq!((s[1].estado, s[1].erro.as_deref()), (EstadoMcp::Falhou, Some("caiu")));
        assert_eq!(s[2].entrada, EntradaMcp::ClaudeAi);
        assert_eq!((s[3].entrada, s[3].onde.as_deref(), s[3].versao.as_deref()), (EntradaMcp::Nenhuma, Some("npx"), Some("1.2")));
        assert_eq!(s[3].ferramentas, [("ler".to_string(), Some("Lê um arquivo".to_string()))]);
        assert!(!format!("{s:?}").contains("segredo"));
        assert!(servidores_mcp(&Value::Null).is_empty());
    }

    #[test]
    fn situacao_memoria_e_skills() {
        let g = situacao(&json!({"sections": [{"title": "Session", "rows": [{"label": "Version", "value": "2.1.345"}, {"label": "vazio", "value": ""}]}, {"title": "nada", "rows": []}]}));
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].linhas[0].titulo.as_str(), g[0].linhas[0].detalhe.as_deref()), ("Version", Some("2.1.345")));

        let g = memoria(&json!({"auto_memory": {"enabled": true}, "files": [{"kind": "project", "path": "/p/CLAUDE.md", "label": "Project", "exists": true}, {"path": "/p/CLAUDE.local.md", "label": "Local", "exists": false}], "memories": [{"path": "/m/a.md", "name": "a", "description": null, "type": "user"}]}));
        assert_eq!(g[0].linhas[0].clique, Some(AoClicar::Arquivo("/p/CLAUDE.md".into())));
        assert!(g[0].linhas[1].apagada && g[0].linhas[1].clique.is_none());
        assert_eq!(g[1].linhas[0].lado.as_deref(), Some("user"));

        let g = skills(&json!({"skills": [{"name": "z", "state": "off"}, {"name": "b", "state": "on", "source": "plugin"}, {"name": "a", "state": "user-invocable-only"}]}));
        assert_eq!(g[0].linhas.iter().map(|l| l.titulo.as_str()).collect::<Vec<_>>(), ["/a", "/b", "/z"]);
        assert_eq!(g[0].linhas[0].clique, Some(AoClicar::NaCaixa("/a ".into())));
        assert!(g[0].linhas[2].clique.is_none());
    }

    #[test]
    fn hooks_e_permissoes_agrupados() {
        let v = json!({"hooks": [
            {"event": "PreToolUse", "matcher": "Bash", "source": "userSettings", "displayText": "confere"},
            {"event": "Stop", "matcher": "", "source": "pluginHook", "pluginName": "meu", "commandText": "fim.sh", "disabled": true},
            {"event": "PreToolUse", "matcher": "Edit", "condition": "x", "source": "projectSettings", "displayText": "formata"}
        ], "policy": {"allDisabled": true}});
        let g = hooks(&v);
        assert_eq!(g.iter().map(|x| (x.titulo.as_str(), x.linhas.len())).collect::<Vec<_>>(), [("PreToolUse", 2), ("Stop", 1)]);
        assert_eq!(g[0].linhas[1].detalhe.as_deref(), Some("Edit · x"));
        assert!(g[1].linhas[0].apagada);
        assert_eq!(g[1].linhas[0].lado.as_deref(), Some("meu"));
        assert!(aviso_dos_hooks(&v).is_some());
        assert!(aviso_dos_hooks(&json!({"policy": {}})).is_none());

        let g = permissoes(&json!({"state": {"originalCwd": "/p", "workspaceDirectories": [{"path": "/q", "source": "session"}], "rules": [
            {"behavior": "allow", "source": "userSettings", "rule": "Bash(git status)", "editability": "persistent"},
            {"behavior": "deny", "source": "projectSettings", "rule": "Read(./.env)", "notInEffect": true}
        ]}}));
        assert_eq!(g.iter().map(|x| x.linhas.len()).collect::<Vec<_>>(), [1, 1, 2]);
        assert!(g[0].linhas[0].apagada);
    }

    #[test]
    fn exportar_e_pergunta_de_lado() {
        assert_eq!(exportada(&json!({"text": "oi", "default_filename": "../../x/conversa-1.txt"})), Some(("oi".into(), "conversa-1.txt".into())));
        assert_eq!(exportada(&json!({"text": "oi"})), Some(("oi".into(), "conversa.txt".into())));
        assert_eq!(exportada(&json!({"text": " "})), None);
        assert_eq!(resposta_de_lado(&json!({"response": "é 4"})).as_deref(), Some("é 4"));
        assert_eq!(resposta_de_lado(&json!({"response": null})), None);
    }
}
