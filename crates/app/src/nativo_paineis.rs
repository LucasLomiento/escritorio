//! Os painéis dos comandos da conversa nativa (`/mcp`, `/status`, `/memory`, `/hooks`, `/skills`, `/permissions`…): o que
//! o Claude Code responde (`sessoes::Pergunta`) virado nas linhas que a conversa mostra. Tudo aqui é puro. A leitura é
//! tolerante: um campo que falta ou muda de forma numa versão nova some da linha, não derruba o painel. Da configuração
//! de um servidor MCP só se lê o tipo e o endereço sem o que vem depois do "?" (ou o programa, sem os argumentos): o
//! resto pode ter chaves e não aparece nem fica guardado.

use serde_json::{Value, json};
use sessoes::{Edicao, Pergunta};

use crate::nativo_formas::{Forma, HookAtual, tirar_hook};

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
    Plugins,
    /// Voltar a uma mensagem: a conversa, os arquivos ou os dois.
    Voltar,
    Sandbox,
    Estilos,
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
        "plugin" | "plugins" | "marketplace" => Painel::Plugins,
        "rewind" | "checkpoint" | "undo" => Painel::Voltar,
        "sandbox" => Painel::Sandbox,
        "output-style" => Painel::Estilos,
        _ => return None,
    })
}

/// Os comandos que o app trata e o Claude Code não lista no modo da conversa: o nome, o que faz, o argumento e os
/// apelidos (para o menu de "/").
pub fn comandos_do_app() -> Vec<(&'static str, &'static str, Option<&'static str>, &'static [&'static str])> {
    vec![
        ("mcp", tr!("Servidores MCP: ver, adicionar, ligar, entrar na conta e reconectar"), None, &[]),
        ("status", tr!("Versão, conta, modelo e servidores desta sessão"), None, &[]),
        ("memory", tr!("Os CLAUDE.md e o que o Claude lembra deste projeto"), None, &[]),
        ("hooks", tr!("Os hooks que valem nesta sessão"), None, &[]),
        ("skills", tr!("As skills e quem pode usar cada uma"), None, &[]),
        ("permissions", tr!("As regras de permissão que valem nesta sessão"), None, &["allowed-tools"]),
        ("export", tr!("Copia ou salva a conversa em texto"), None, &[]),
        ("plugin", tr!("Os plugins: instalar, ligar, atualizar e tirar"), None, &["plugins", "marketplace"]),
        ("rewind", tr!("Volta a conversa, os arquivos ou os dois a uma mensagem sua"), None, &["checkpoint", "undo"]),
        ("sandbox", tr!("Os comandos do Claude isolados do resto do computador"), None, &[]),
        ("output-style", tr!("O estilo das respostas do Claude neste projeto"), None, &[]),
        ("add-dir", tr!("Deixa o Claude trabalhar em mais uma pasta nesta conversa"), None, &[]),
        ("release-notes", tr!("As novidades de cada versão do Claude Code, no navegador"), None, &[]),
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
    Fazer(Acao),
}

/// O que uma linha (ou um botão dela) pede.
#[derive(Clone, Debug, PartialEq)]
pub enum Acao {
    /// Uma mudança feita pelo Claude Code; depois dela, a lista se relê.
    Editar(Edicao),
    /// Uma mudança pelo canal da sessão.
    Pedir(Pergunta),
    /// Abre o formulário.
    Preencher(Forma),
    /// Tira uma pasta das que o app acrescentou (e reabre a sessão).
    TirarPasta(String),
}

/// Uma escolha que a linha oferece quando aberta.
#[derive(Clone, Debug, PartialEq)]
pub struct Opcao {
    pub rotulo: &'static str,
    pub acao: Acao,
    /// É a que vale agora.
    pub atual: bool,
    /// Tira alguma coisa.
    pub perigo: bool,
}

impl Opcao {
    fn nova(rotulo: &'static str, acao: Acao) -> Opcao {
        Opcao { rotulo, acao, atual: false, perigo: false }
    }
    fn tirar(rotulo: &'static str, acao: Acao) -> Opcao {
        Opcao { perigo: true, ..Opcao::nova(rotulo, acao) }
    }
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
    /// O que dá para fazer com ela (o botão à direita abre).
    pub opcoes: Vec<Opcao>,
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
                ..Default::default()
            })
        })
        .collect();
    let memorias: Vec<Linha> = lista(v, "memories")
        .iter()
        .filter_map(|m| {
            let caminho = txt(m, "path")?;
            Some(Linha {
                titulo: curto(txt(m, "name").unwrap_or(caminho), 120),
                detalhe: txt(m, "description").map(|d| curto(d, 300)),
                lado: txt(m, "type").map(str::to_string),
                clique: Some(AoClicar::Arquivo(caminho.to_string())),
                ..Default::default()
            })
        })
        .collect();
    let chave = |campo: &str, chave: &'static str, titulo: &str, oque: &str| {
        let a = v.get(campo)?;
        if a.get("shown") == Some(&Value::Bool(false)) {
            return None;
        }
        let ligada = sim(a, "enabled");
        let muda = a.get("toggleable") != Some(&Value::Bool(false));
        let opcao = |r, l: bool| Opcao { atual: l == ligada, ..Opcao::nova(r, Acao::Editar(Edicao::Memoria { chave, ligada: l })) };
        Some(Linha {
            titulo: titulo.to_string(),
            detalhe: Some(oque.to_string()),
            lado: Some(if ligada { tr!("ligada") } else { tr!("desligada") }.to_string()),
            opcoes: if muda { vec![opcao(tr!("Ligada"), true), opcao(tr!("Desligada"), false)] } else { Vec::new() },
            ..Default::default()
        })
    };
    let automatica = [
        chave("auto_memory", "autoMemoryEnabled", tr!("Memória automática"), tr!("O Claude anota sozinho o que vale lembrar deste projeto.")),
        // só quando o Claude Code diz que existe nesta conta
        v.get("auto_dream").filter(|d| sim(d, "shown")).and_then(|_| chave("auto_dream", "autoDreamEnabled", tr!("Arrumação automática"), tr!("O Claude organiza as anotações de vez em quando."))),
    ];
    com_linhas(vec![
        Grupo { titulo: tr!("Instruções").into(), linhas: arquivos },
        Grupo { titulo: tr!("O que o Claude lembra").into(), linhas: automatica.into_iter().flatten().chain(memorias).collect() },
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
            // só os que estão num arquivo que dá para mudar
            opcoes: h
                .get("editable")
                .filter(|e| e.get("config").is_some_and(Value::is_object))
                .map(|e| {
                    let atual = HookAtual {
                        origem: txt(h, "source").unwrap_or("").to_string(),
                        evento: evento.to_string(),
                        quando: e.get("matcher").and_then(Value::as_str).unwrap_or("").to_string(),
                        config: e["config"].clone(),
                    };
                    vec![Opcao::nova(tr!("Mudar…"), Acao::Preencher(Forma::Hook(Some(atual.clone())))), Opcao::tirar(tr!("Tirar"), Acao::Editar(tirar_hook(&atual)))]
                })
                .unwrap_or_default(),
        };
        match g.iter_mut().find(|x| x.titulo == evento) {
            Some(x) => x.linhas.push(linha),
            None => g.push(Grupo { titulo: evento.to_string(), linhas: vec![linha] }),
        }
    }
    g
}

/// Os eventos que aceitam hook, para o formulário.
pub fn eventos_de_hook(v: &Value) -> Vec<crate::nativo_formas::Evento> {
    lista(v, "eventCatalog").iter().filter_map(|e| Some((txt(e, "name")?.to_string(), txt(e, "summary").unwrap_or("").to_string(), sim(e, "supportsMatcher")))).collect()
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
            let presa = txt(s, "locked_by").map(|p| match p {
                "plugin" => tr!("vem do plugin"),
                "author" => tr!("definido na própria skill"),
                "reserved-name" => tr!("o nome não deixa mudar"),
                _ => tr!("da sua organização"),
            });
            let opcao = |rotulo, e: &str| Opcao {
                atual: e == estado,
                ..Opcao::nova(rotulo, Acao::Editar(Edicao::Skill { nome: nome.to_string(), estado: e.to_string(), nomes: s.get("handles").cloned().unwrap_or(Value::Null) }))
            };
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
                    .to_string()
                        + &presa.map(|p| format!(" · {p}")).unwrap_or_default(),
                ),
                clique: (estado != "off").then(|| AoClicar::NaCaixa(format!("/{nome} "))),
                apagada: estado == "off",
                opcoes: if presa.is_some() {
                    Vec::new()
                } else {
                    vec![
                        opcao(tr!("Ligada"), "on"),
                        opcao(tr!("O Claude só vê o nome"), "name-only"),
                        opcao(tr!("Só você usa"), "user-invocable-only"),
                        opcao(tr!("Desligada"), "off"),
                    ]
                },
            })
        })
        .collect();
    linhas.sort_by_key(|l| (l.apagada, l.titulo.to_lowercase()));
    com_linhas(vec![Grupo { titulo: String::new(), linhas }])
}

/// `list_permission_rules`: as regras por efeito e as pastas liberadas. `a_mais`: as pastas que o app acrescentou.
pub fn permissoes(v: &Value, a_mais: &[String]) -> Vec<Grupo> {
    let e = v.get("state").unwrap_or(v);
    let regras = |efeito: &str| -> Vec<Linha> {
        lista(e, "rules")
            .iter()
            .filter(|r| txt(r, "behavior") == Some(efeito))
            .filter_map(|r| {
                let origem = txt(r, "source");
                // a regra como está guardada, letra por letra: é por ela que o Claude Code acha a que sai
                let regra = r.get("rule").and_then(Value::as_str)?;
                let opcoes = match origem.filter(|_| txt(r, "editability") == Some("persistent")) {
                    Some(o) => vec![Opcao::tirar(tr!("Tirar"), Acao::Editar(Edicao::TirarRegra { regra: regra.to_string(), efeito: efeito.to_string(), origem: o.to_string() }))],
                    None => Vec::new(),
                };
                Some(Linha { titulo: curto(regra, 400), lado: origem.map(escopo_em_palavras), apagada: sim(r, "notInEffect"), opcoes, ..Default::default() })
            })
            .collect()
    };
    let mut pastas: Vec<Linha> = txt(e, "originalCwd").map(|p| Linha { titulo: p.to_string(), lado: Some(tr!("a pasta da sessão").into()), ..Default::default() }).into_iter().collect();
    pastas.extend(lista(e, "workspaceDirectories").iter().filter_map(|p| {
        let pasta = txt(p, "path")?;
        let do_app = a_mais.iter().find(|a| mesma_pasta(a, pasta));
        Some(Linha {
            titulo: pasta.to_string(),
            lado: if do_app.is_some() { Some(tr!("só desta conversa").into()) } else { txt(p, "source").map(escopo_em_palavras) },
            opcoes: do_app.map(|a| vec![Opcao::tirar(tr!("Tirar"), Acao::TirarPasta(a.clone()))]).unwrap_or_default(),
            ..Default::default()
        })
    }));
    com_linhas(vec![
        Grupo { titulo: tr!("Recusadas").into(), linhas: regras("deny") },
        Grupo { titulo: tr!("Sempre perguntam").into(), linhas: regras("ask") },
        Grupo { titulo: tr!("Liberadas").into(), linhas: regras("allow") },
        Grupo { titulo: tr!("Pastas em que ele trabalha").into(), linhas: pastas },
    ])
}

fn mesma_pasta(a: &str, b: &str) -> bool {
    let n = |s: &str| {
        let s = s.replace('\\', "/").trim_end_matches('/').to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    n(a) == n(b)
}

/// `get_sandbox_dialog`: o modo, a saída quando o sandbox barra e os comandos de fora; e por que não dá, se não der.
pub fn sandbox(v: &Value) -> (Vec<Grupo>, Option<String>) {
    if !sim(v, "supported") {
        return (
            Vec::new(),
            Some(match txt(v, "unsupported_reason") {
                Some("wsl1") => tr!("O sandbox precisa do WSL 2.").into(),
                Some(r) => trf!("O Claude Code não tem sandbox neste sistema ({motivo}).", motivo = curto(r, 120)),
                None => tr!("O Claude Code não tem sandbox neste sistema.").into(),
            }),
        );
    }
    let preso = sim(v, "locked");
    let modo = txt(v, "mode").unwrap_or("");
    let automatico = sim(v, "auto_allow_available");
    let mut modos = Vec::new();
    let mut por = |chave: &str, titulo: &str, oque: &str| {
        modos.push(Linha {
            titulo: titulo.to_string(),
            detalhe: Some(oque.to_string()),
            lado: (modo == chave).then(|| tr!("em uso").into()),
            clique: (!preso && modo != chave).then(|| AoClicar::Fazer(Acao::Editar(Edicao::Sandbox(json!({"mode": chave}))))),
            ..Default::default()
        })
    };
    if automatico {
        por("auto-allow", tr!("No sandbox, sem perguntar"), tr!("Os comandos rodam isolados e sem pedir permissão; as suas regras de recusar e de perguntar valem."));
    }
    por("regular", tr!("No sandbox, com as perguntas de sempre"), tr!("Os comandos rodam isolados e pedem permissão como hoje."));
    if sim(v, "no_sandbox_allowed") || modo == "disabled" {
        por("disabled", tr!("Sem sandbox"), tr!("Os comandos rodam direto no computador."));
    }
    let fora = sim(v, "unsandboxed_fallback");
    let saida = |r, l: bool| Opcao { atual: l == fora, ..Opcao::nova(r, Acao::Editar(Edicao::Sandbox(json!({"allowUnsandboxedCommands": l})))) };
    let saida = Linha {
        titulo: tr!("Tentar fora do sandbox quando ele barrar").into(),
        detalhe: Some(tr!("Com a pergunta de permissão de sempre.").into()),
        lado: Some(if fora { tr!("pode") } else { tr!("não pode") }.into()),
        opcoes: if preso || sim(v, "overrides_locked") { Vec::new() } else { vec![saida(tr!("Pode"), true), saida(tr!("Não pode"), false)] },
        ..Default::default()
    };
    let excluidos = lista(v, "excluded_commands").iter().filter_map(Value::as_str).map(|c| Linha { titulo: curto(c, 300), ..Default::default() }).collect();
    let g = com_linhas(vec![
        Grupo { titulo: tr!("Modo").into(), linhas: modos },
        Grupo { titulo: tr!("Exceções").into(), linhas: vec![saida] },
        Grupo { titulo: tr!("Comandos que rodam fora dele").into(), linhas: excluidos },
    ]);
    (g, preso.then(|| tr!("A sua organização definiu o sandbox: não dá para mudar aqui.").into()))
}

/// `reload_output_styles`: os estilos; `atual`: o que você escolheu agora.
pub fn estilos(v: &Value, atual: Option<&str>) -> Vec<Grupo> {
    let linhas = lista(v, "available_output_styles")
        .iter()
        .filter_map(Value::as_str)
        .map(|e| Linha { titulo: curto(e, 120), lado: (atual == Some(e)).then(|| tr!("em uso").into()), clique: Some(AoClicar::Fazer(Acao::Pedir(Pergunta::Estilo(e.to_string())))), ..Default::default() })
        .collect();
    com_linhas(vec![Grupo { titulo: String::new(), linhas }])
}

fn instalados(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_else(|| lista(v, "installed"))
}

/// `claude plugin list` e `claude plugin marketplace list`: os instalados e as lojas. `pasta`: a da sessão.
pub fn plugins(inst: &Value, lojas: &Value, pasta: &str) -> Vec<Grupo> {
    let mut linhas: Vec<Linha> = instalados(inst)
        .iter()
        .filter_map(|p| {
            let id = txt(p, "id")?;
            let (nome, loja) = id.split_once('@').unwrap_or((id, ""));
            let escopo = txt(p, "scope");
            let ligado = sim(p, "enabled");
            let noutro = txt(p, "projectPath").is_some_and(|c| !mesma_pasta(c, pasta)) && escopo != Some("user");
            let de = escopo.filter(|e| matches!(*e, "user" | "project" | "local")).map(str::to_string);
            let mut opcoes = Vec::new();
            if !noutro && escopo != Some("managed") {
                opcoes.push(Opcao::nova(if ligado { tr!("Desligar") } else { tr!("Ligar") }, Acao::Editar(Edicao::PluginLigar { id: id.into(), escopo: de.clone(), ligado: !ligado })));
                // o que vem com o Claude Code não se atualiza nem sai
                if txt(p, "installPath").is_some() {
                    opcoes.push(Opcao::nova(tr!("Atualizar"), Acao::Editar(Edicao::PluginAtualizar { id: id.into(), escopo: de.clone(), aceito: None })));
                    opcoes.push(Opcao::tirar(tr!("Desinstalar"), Acao::Editar(Edicao::PluginTirar { id: id.into(), escopo: de })));
                }
            }
            let erro = lista(p, "errors").iter().find_map(Value::as_str).map(|e| curto(e, 300));
            let fatos: Vec<String> = [Some(loja.to_string()), txt(p, "version").map(|v| curto(v, 40)), escopo.map(escopo_em_palavras), noutro.then(|| tr!("noutro projeto").to_string()), erro].into_iter().flatten().filter(|s| !s.is_empty()).collect();
            Some(Linha {
                titulo: curto(nome, 120),
                detalhe: Some(fatos.join(" · ")),
                lado: Some(if ligado { tr!("ligado") } else { tr!("desligado") }.into()),
                apagada: !ligado || noutro,
                opcoes,
                ..Default::default()
            })
        })
        .collect();
    linhas.sort_by_key(|l| (l.apagada, l.titulo.to_lowercase()));
    let lojas = lojas
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|l| {
            let nome = txt(l, "name")?;
            Some(Linha {
                titulo: curto(nome, 120),
                detalhe: txt(l, "repo").map(str::to_string).or_else(|| txt(l, "url").map(endereco_limpo)).or_else(|| txt(l, "path").map(str::to_string)).map(|s| curto(&s, 200)),
                opcoes: vec![Opcao::nova(tr!("Atualizar"), Acao::Editar(Edicao::LojaAtualizar { nome: nome.into() })), Opcao::tirar(tr!("Tirar"), Acao::Editar(Edicao::LojaTirar { nome: nome.into() }))],
                ..Default::default()
            })
        })
        .collect();
    com_linhas(vec![Grupo { titulo: tr!("Instalados").into(), linhas }, Grupo { titulo: tr!("Lojas").into(), linhas: lojas }])
}

/// Quantos plugins das lojas aparecem de uma vez (a busca acha os outros).
pub const PLUGINS_A_VISTA: usize = 60;

/// Os plugins das lojas que combinam com a busca, os mais instalados primeiro, e quantos são ao todo.
pub fn plugins_das_lojas(v: &Value, busca: &str) -> (Vec<Grupo>, usize) {
    let ja: std::collections::HashSet<&str> = instalados(v).iter().filter_map(|p| txt(p, "id")).collect();
    let q = crate::modelo::normalize_search(busca.trim());
    let mut achados: Vec<(u64, &Value)> = lista(v, "available")
        .iter()
        .filter(|p| txt(p, "pluginId").is_some_and(|i| !ja.contains(i)))
        .filter(|p| q.is_empty() || ["name", "description", "marketplaceName"].iter().any(|k| txt(p, k).is_some_and(|t| crate::modelo::normalize_search(t).contains(&q))))
        .map(|p| (p.get("installCount").and_then(Value::as_u64).unwrap_or(0), p))
        .collect();
    achados.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| txt(a.1, "name").cmp(&txt(b.1, "name"))));
    let total = achados.len();
    let linhas = achados
        .into_iter()
        .take(PLUGINS_A_VISTA)
        .filter_map(|(_, p)| {
            let id = txt(p, "pluginId")?;
            let em = |rotulo, escopo: &str| Opcao::nova(rotulo, Acao::Editar(Edicao::PluginInstalar { id: id.into(), escopo: escopo.into(), aceito: None }));
            Some(Linha {
                titulo: curto(txt(p, "name").unwrap_or(id), 120),
                detalhe: txt(p, "description").map(|d| curto(d, 300)),
                lado: txt(p, "marketplaceName").map(|m| curto(m, 60)),
                opcoes: vec![em(tr!("Instalar para você"), "user"), em(tr!("Instalar no projeto, para todos"), "project"), em(tr!("Instalar só aqui"), "local")],
                ..Default::default()
            })
        })
        .collect();
    (com_linhas(vec![Grupo { titulo: String::new(), linhas }]), total)
}

/// O comando que uma loja quer rodar para instalar o plugin: o texto inteiro e o sha256 que o aceita. `None` quando o
/// Claude Code não deixa aceitar por aqui.
pub fn comando_da_loja(v: &Value) -> Option<(String, String)> {
    let c = v.get("pedeAceite")?;
    let sha = txt(c, "sha256").filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))?;
    if sim(c, "acceptCommandMatched") || txt(c, "catalogRevision").is_some_and(|r| r.starts_with("unreadable:")) {
        return None;
    }
    // o que não se vê numa linha aparece escrito
    let visivel = |s: &str| s.chars().map(|c| if c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}') { c.escape_unicode().to_string() } else { c.to_string() }).collect::<String>();
    let comando = visivel(c.get("command").and_then(Value::as_str)?);
    let destino = txt(c, "archiveUrl").map(|u| format!("\n→ {}", visivel(u))).unwrap_or_default();
    Some((format!("{comando}{destino}"), sha.to_string()))
}

/// O que voltar os arquivos faria (`rewind_files` com `dry_run`) ou fez.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volta {
    pub da: bool,
    pub motivo: Option<String>,
    pub arquivos: Vec<String>,
    pub linhas: (u64, u64),
    /// Os que ficaram como estão (links, cópias que falharam).
    pub pulados: usize,
}

pub fn volta(v: &Value) -> Volta {
    let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    let quantos = |k: &str| v.get(k).map(|x| x.as_array().map(Vec::len).or(x.as_u64().map(|n| n as usize)).unwrap_or(0)).unwrap_or(0);
    Volta {
        da: sim(v, "canRewind"),
        motivo: txt(v, "error").map(|e| curto(e, 300)),
        arquivos: lista(v, "filesChanged").iter().filter_map(Value::as_str).map(str::to_string).collect(),
        linhas: (n("insertions"), n("deletions")),
        pulados: quantos("skippedLinks") + quantos("skippedForFailedBackup"),
    }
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
        assert_eq!(g[1].linhas[0].opcoes.iter().map(|o| o.atual).collect::<Vec<_>>(), [true, false]);
        assert_eq!(g[0].linhas[0].clique, Some(AoClicar::Arquivo("/p/CLAUDE.md".into())));
        assert!(g[0].linhas[1].apagada && g[0].linhas[1].clique.is_none());
        assert_eq!(g[1].linhas[1].lado.as_deref(), Some("user"));

        let g = skills(&json!({"skills": [{"name": "z", "state": "off"}, {"name": "b", "state": "on", "source": "plugin", "locked_by": "plugin"}, {"name": "a", "state": "user-invocable-only"}]}));
        assert_eq!(g[0].linhas.iter().map(|l| l.titulo.as_str()).collect::<Vec<_>>(), ["/a", "/b", "/z"]);
        assert_eq!(g[0].linhas[0].clique, Some(AoClicar::NaCaixa("/a ".into())));
        assert!(g[0].linhas[2].clique.is_none());
        assert_eq!(g[0].linhas[0].opcoes.iter().position(|o| o.atual), Some(2));
        assert!(g[0].linhas[1].opcoes.is_empty());
    }

    #[test]
    fn hooks_e_permissoes_agrupados() {
        let v = json!({"hooks": [
            {"event": "PreToolUse", "matcher": "Bash", "source": "userSettings", "displayText": "confere", "editable": {"matcher": "Bash", "config": {"type": "command", "command": "c"}}},
            {"event": "Stop", "matcher": "", "source": "pluginHook", "pluginName": "meu", "commandText": "fim.sh", "disabled": true},
            {"event": "PreToolUse", "matcher": "Edit", "condition": "x", "source": "projectSettings", "displayText": "formata"}
        ], "policy": {"allDisabled": true}});
        let g = hooks(&v);
        assert_eq!(g.iter().map(|x| (x.titulo.as_str(), x.linhas.len())).collect::<Vec<_>>(), [("PreToolUse", 2), ("Stop", 1)]);
        assert_eq!(g[0].linhas[1].detalhe.as_deref(), Some("Edit · x"));
        assert!(g[1].linhas[0].apagada && g[1].linhas[0].opcoes.is_empty());
        assert_eq!(g[0].linhas[0].opcoes.len(), 2);
        assert_eq!(g[1].linhas[0].lado.as_deref(), Some("meu"));
        assert!(aviso_dos_hooks(&v).is_some());
        assert!(aviso_dos_hooks(&json!({"policy": {}})).is_none());

        let g = permissoes(&json!({"state": {"originalCwd": "/p", "workspaceDirectories": [{"path": "/q", "source": "session"}], "rules": [
            {"behavior": "allow", "source": "userSettings", "rule": "Bash(git status)", "editability": "persistent"},
            {"behavior": "deny", "source": "projectSettings", "rule": "Read(./.env)", "notInEffect": true, "editability": "readonly"}
        ]}}), &["/q/".to_string()]);
        assert_eq!(g.iter().map(|x| x.linhas.len()).collect::<Vec<_>>(), [1, 1, 2]);
        assert!(g[0].linhas[0].apagada && g[0].linhas[0].opcoes.is_empty());
        assert_eq!(g[1].linhas[0].opcoes[0].acao, Acao::Editar(Edicao::TirarRegra { regra: "Bash(git status)".into(), efeito: "allow".into(), origem: "userSettings".into() }));
        assert!(g[2].linhas[0].opcoes.is_empty());
        assert_eq!(g[2].linhas[1].opcoes[0].acao, Acao::TirarPasta("/q/".into()));
    }

    #[test]
    fn plugins_e_lojas() {
        let inst = json!([
            {"id": "a@loja", "version": "1.0", "scope": "user", "enabled": true, "installPath": "/x"},
            {"id": "b@loja", "scope": "project", "projectPath": "/outro", "enabled": true, "installPath": "/x"},
            {"id": "c@builtin", "enabled": false}
        ]);
        let g = plugins(&inst, &json!([{"name": "loja", "source": "github", "repo": "dono/repo"}]), "/p");
        assert_eq!(g[0].linhas.iter().map(|l| (l.titulo.as_str(), l.opcoes.len())).collect::<Vec<_>>(), [("a", 3), ("b", 0), ("c", 1)]);
        assert_eq!(g[1].linhas[0].detalhe.as_deref(), Some("dono/repo"));

        let v = json!({"installed": inst, "available": [
            {"name": "a", "pluginId": "a@loja", "marketplaceName": "loja", "installCount": 9},
            {"name": "pouco", "pluginId": "p@loja", "marketplaceName": "loja", "installCount": 1},
            {"name": "muito", "pluginId": "m@loja", "description": "Revisão", "marketplaceName": "loja", "installCount": 5}
        ]});
        let (g, n) = plugins_das_lojas(&v, "");
        assert_eq!((n, g[0].linhas[0].titulo.as_str(), g[0].linhas[1].titulo.as_str()), (2, "muito", "pouco"));
        assert_eq!(plugins_das_lojas(&v, "revisao").1, 1);
        assert!(plugins_das_lojas(&v, "nada").0.is_empty());

        let sha = "a".repeat(64);
        assert_eq!(comando_da_loja(&json!({"pedeAceite": {"command": "curl x\u{202e}", "sha256": sha}})), Some(("curl x\\u{202e}".into(), sha.clone())));
        assert_eq!(comando_da_loja(&json!({"pedeAceite": {"command": "x", "sha256": "curto"}})), None);
        assert_eq!(comando_da_loja(&json!({"pedeAceite": {"command": "x", "sha256": sha, "catalogRevision": "unreadable:1"}})), None);
    }

    #[test]
    fn sandbox_estilos_e_volta() {
        let (g, a) = sandbox(&json!({"supported": false}));
        assert!(g.is_empty() && a.is_some());
        let (g, a) = sandbox(&json!({"supported": true, "mode": "disabled", "auto_allow_available": true, "no_sandbox_allowed": true, "unsandboxed_fallback": true, "excluded_commands": ["npm test"]}));
        assert!(a.is_none());
        assert_eq!(g.iter().map(|x| x.linhas.len()).collect::<Vec<_>>(), [3, 1, 1]);
        assert!(g[0].linhas[2].clique.is_none() && g[0].linhas[0].clique.is_some());
        let e = estilos(&json!({"available_output_styles": ["default", "Explanatory"]}), Some("default"));
        assert!(e[0].linhas[0].lado.is_some() && e[0].linhas[1].lado.is_none());
        let v = volta(&json!({"canRewind": true, "filesChanged": ["/a", "/b"], "insertions": 3, "deletions": 1, "skippedLinks": ["/c"]}));
        assert_eq!((v.da, v.arquivos.len(), v.linhas, v.pulados), (true, 2, (3, 1), 1));
        assert!(!volta(&Value::Null).da);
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
