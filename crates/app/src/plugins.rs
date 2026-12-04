//! A portinha local dos plugins do Claude Code (os de `plugins/`: `escritorio`, `escritorio-mensagens`,
//! `escritorio-permissoes`), que falam com `127.0.0.1:$ESCRITORIO_PORT` (padrão 4747). As sessões abertas aqui levam
//! `ESCRITORIO_PORT` com a porta que esta janela conseguiu abrir (a 4747 ou, ocupada, a seguinte livre):
//! - `GET /api/mod/summary`: quem precisa de você (o aviso embaixo do prompt do Claude Code);
//! - `POST /api/mod/inbox` e `/api/mod/inbox/ack`: as mensagens da caixa "Mandar mensagem" da gaveta, que o plugin
//!   busca a cada 2 s e entrega à sessão como se você tivesse digitado (e a pergunta marca a presença da sessão);
//! - `POST /api/permissions`: `{skip}` (o pedido fica no próprio terminal do Claude, que está à vista aqui).
//!
//! Só 127.0.0.1; pedido com `Origin` (vindo de um navegador) ou POST sem JSON é recusado. Nada sai do computador.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nucleo::tipos::{Activity, ActivityKind, AgentInfo, AgentKind, AgentStatus, OfficeSnapshot};
use serde_json::{json, Value};

/// Sessão que perguntou pela caixa de entrada há até este tempo recebe mensagens.
pub const PRESENCA_MS: i64 = 10_000;
/// Mensagem na fila que a sessão não buscou neste tempo: falha.
pub const FILA_MS: i64 = 60_000;
/// Mensagem buscada que a sessão não confirmou neste tempo: falha.
pub const ENVIADA_MS: i64 = 30_000;
/// Mensagem resolvida fica este tempo para a situação ser consultada.
pub const GUARDA_MS: i64 = 10 * 60_000;
/// Mensagens ainda não resolvidas por agente.
pub const MAX_ABERTAS: usize = 5;
pub const LOTE: usize = 5;
pub const MAX_TEXTO: usize = 20_000;
/// Primeira porta tentada: a que os plugins usam sem `ESCRITORIO_PORT` (de outra janela aberta, a seguinte livre).
pub const PORTA_PADRAO: u16 = 4747;

pub const ERRO_NAO_BUSCOU: &str = tm!("a sessão não buscou a mensagem: o plugin escritorio-mensagens está instalado e a sessão aberta?");
pub const ERRO_NAO_CONFIRMOU: &str = tm!("a sessão não confirmou a entrega");
pub const ERRO_SAIU: &str = tm!("o agente saiu do escritório");
pub const ERRO_RECUSOU: &str = tm!("a sessão não aceitou a mensagem");
pub const ERRO_TROCOU: &str = tm!("a conversa do agente mudou (/clear ou /resume) antes da entrega");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Situacao {
    Fila,
    Enviada,
    Entregue,
    Falhou,
}

/// A situação de uma mensagem, como a caixa da gaveta mostra.
#[derive(Clone, Debug, PartialEq)]
pub struct Envio {
    pub id: String,
    pub agente: String,
    pub situacao: Situacao,
    pub erro: Option<String>,
    /// Última mudança.
    pub em: i64,
}

struct Item {
    envio: Envio,
    criado: i64,
    texto: String,
    /// Sessão do agente quando a mensagem foi mandada: só ela recebe.
    alvo: String,
    sessao: Option<String>,
    enviada_em: Option<i64>,
    atrasada: bool,
}

/// Uma entrega confirmada: a atividade "Mensagem pelo Escritório" no agente.
pub struct Entregue {
    pub agente: String,
    pub atividade: Activity,
}

fn presente(a: &AgentInfo) -> bool {
    a.status != AgentStatus::Offline && a.status != AgentStatus::Done
}

#[derive(Default)]
pub struct Mensagens {
    itens: Vec<Item>,
    /// Última vez que a sessão de cada agente principal perguntou pela caixa de entrada.
    vistos: HashMap<String, i64>,
    seq: u64,
}

impl Mensagens {
    /// A sessão deste agente está com o plugin conectado (recebe mensagens)?
    pub fn pode(&self, agente: &str, agora: i64) -> bool {
        self.vistos.get(agente).is_some_and(|at| agora - at < PRESENCA_MS)
    }

    /// Mensagem da gaveta. `Err` com o motivo (o texto fica na caixa).
    pub fn mandar(&mut self, a: &AgentInfo, texto: &str, agora: i64) -> Result<Envio, String> {
        if texto.trim().is_empty() {
            return Err(tr!("a mensagem está vazia").into());
        }
        if texto.chars().count() > MAX_TEXTO {
            return Err(trf!("a mensagem passa de {n} caracteres", n = traducao::milhar(MAX_TEXTO as u64)));
        }
        if a.kind != AgentKind::Main {
            return Err(tr!("subagentes não recebem mensagens: mande para o agente principal").into());
        }
        if !presente(a) {
            return Err(tr!("o agente já saiu do escritório").into());
        }
        if !self.pode(&a.id, agora) {
            return Err(tr!("a sessão não está com o plugin escritorio-mensagens conectado").into());
        }
        let abertas = self.itens.iter().filter(|i| i.envio.agente == a.id && matches!(i.envio.situacao, Situacao::Fila | Situacao::Enviada)).count();
        if abertas >= MAX_ABERTAS {
            return Err(trf!("já há {n} mensagens esperando a entrega para este agente: espere a sessão buscar", n = MAX_ABERTAS));
        }
        self.seq += 1;
        let id = format!("m-{agora:x}-{}-{:x}", self.seq, std::process::id());
        let envio = Envio { id, agente: a.id.clone(), situacao: Situacao::Fila, erro: None, em: agora };
        self.itens.push(Item { envio: envio.clone(), criado: agora, texto: texto.to_string(), alvo: a.session_id.clone(), sessao: None, enviada_em: None, atrasada: false });
        Ok(envio)
    }

    pub fn situacao(&self, id: &str) -> Option<Envio> {
        self.itens.iter().find(|i| i.envio.id == id).map(|i| i.envio.clone())
    }

    /// Rodada do plugin: marca a presença e entrega as próximas mensagens da sessão (ficam `Enviada`).
    pub fn inbox(&mut self, sessao: &str, conta: Option<&str>, agentes: &[AgentInfo], agora: i64) -> Vec<(String, String)> {
        let Some(a) = agentes.iter().find(|a| a.kind == AgentKind::Main && a.session_id == sessao && conta.is_none_or(|c| a.account == c) && presente(a)) else {
            return Vec::new();
        };
        self.vistos.insert(a.id.clone(), agora);
        let mut out = Vec::new();
        for i in self.itens.iter_mut() {
            if out.len() >= LOTE {
                break;
            }
            if i.envio.agente != a.id || i.envio.situacao != Situacao::Fila || i.alvo != sessao {
                continue;
            }
            i.envio.situacao = Situacao::Enviada;
            i.envio.em = agora;
            i.sessao = Some(sessao.to_string());
            i.enviada_em = Some(agora);
            out.push((i.envio.id.clone(), i.texto.clone()));
        }
        out
    }

    /// Confirmação do plugin: `Enviada` → `Entregue` (ok) ou `Falhou`. Só vale da sessão que buscou; uma confirmação
    /// atrasada ainda corrige a situação. Devolve as entregas (para a atividade no agente).
    pub fn ack(&mut self, sessao: &str, resultados: &[(String, bool, Option<String>)], agora: i64) -> Vec<Entregue> {
        let mut out = Vec::new();
        for (id, ok, erro) in resultados.iter().take(50) {
            let Some(i) = self.itens.iter_mut().find(|i| &i.envio.id == id) else { continue };
            if i.sessao.as_deref() != Some(sessao) {
                continue;
            }
            if i.envio.situacao != Situacao::Enviada && !(i.envio.situacao == Situacao::Falhou && i.atrasada) {
                continue;
            }
            i.atrasada = false;
            i.envio.em = agora;
            if *ok {
                i.envio.situacao = Situacao::Entregue;
                i.envio.erro = None;
                let detalhe = nucleo::atividade::truncate(&nucleo::atividade::mask_secrets(&i.texto.chars().take(1200).collect::<String>()), 300);
                out.push(Entregue {
                    agente: i.envio.agente.clone(),
                    atividade: Activity {
                        id: format!("{}#msg:{}", i.envio.agente, i.envio.id),
                        kind: ActivityKind::Communicate,
                        icon: "✉️".into(),
                        text: tr!("Mensagem pelo Escritório").into(),
                        detail: (!detalhe.is_empty()).then_some(detalhe),
                        tool: Some("EscritorioMessage".into()),
                        at: agora,
                        duration_ms: None,
                        error: false,
                        questions: Vec::new(),
                    },
                });
            } else {
                i.envio.situacao = Situacao::Falhou;
                i.envio.erro = Some(nucleo::atividade::truncate(erro.as_deref().unwrap_or(traducao::traduzir(ERRO_RECUSOU)), 300));
            }
            i.texto.clear();
        }
        out
    }

    /// Relógio: prazos, agente que saiu, conversa que trocou, presença vencida e limpeza das resolvidas.
    pub fn tick(&mut self, agentes: &[AgentInfo], agora: i64) {
        let achar = |id: &str| agentes.iter().find(|a| a.id == id);
        self.itens.retain(|i| !(matches!(i.envio.situacao, Situacao::Entregue | Situacao::Falhou) && agora - i.envio.em >= GUARDA_MS));
        for i in self.itens.iter_mut() {
            if matches!(i.envio.situacao, Situacao::Entregue | Situacao::Falhou) {
                continue;
            }
            let erro = match achar(&i.envio.agente) {
                Some(a) if !presente(a) => Some(ERRO_SAIU),
                None => Some(ERRO_SAIU),
                Some(a) if i.envio.situacao == Situacao::Fila && a.session_id != i.alvo => Some(ERRO_TROCOU),
                Some(_) if i.envio.situacao == Situacao::Fila && agora - i.criado >= FILA_MS => Some(ERRO_NAO_BUSCOU),
                Some(_) if i.envio.situacao == Situacao::Enviada && agora - i.enviada_em.unwrap_or(agora) >= ENVIADA_MS => {
                    i.atrasada = true;
                    Some(ERRO_NAO_CONFIRMOU)
                }
                _ => None,
            };
            if let Some(e) = erro {
                i.envio.situacao = Situacao::Falhou;
                i.envio.erro = Some(traducao::traduzir(e).to_string());
                i.envio.em = agora;
                if !i.atrasada {
                    i.texto.clear();
                }
            }
        }
        self.vistos.retain(|id, at| agora - *at < PRESENCA_MS && achar(id).is_some_and(presente));
    }
}

/// Quem precisa de você, para o plugin `escritorio` (o `modSummary` do app original): a própria sessão (e os subagentes
/// dela) fica de fora.
pub fn resumo(snap: &OfficeSnapshot, versao: &str, conta: Option<&str>, sessao: Option<&str>) -> Value {
    let por_id: HashMap<&str, &AgentInfo> = snap.agents.iter().map(|a| (a.id.as_str(), a)).collect();
    let salas: HashMap<&str, &str> = snap.rooms.iter().map(|r| (r.id.as_str(), r.name.as_str())).collect();
    let propria = |a: &AgentInfo| -> bool {
        let Some(s) = sessao else { return false };
        if conta.is_some_and(|c| c != a.account) {
            return false;
        }
        let mut cur = Some(a);
        for _ in 0..=16 {
            let Some(x) = cur else { break };
            if x.session_id == s {
                return true;
            }
            cur = x.parent_id.as_deref().and_then(|p| por_id.get(p).copied());
        }
        false
    };
    let presentes: Vec<&AgentInfo> = snap.agents.iter().filter(|a| !a.id.starts_with("demo:") && presente(a) && !propria(a)).collect();
    let mut esperando: Vec<&&AgentInfo> = presentes.iter().filter(|a| a.status == AgentStatus::Waiting).collect();
    esperando.sort_by(|a, b| a.status_since.cmp(&b.status_since).then_with(|| a.id.cmp(&b.id)));
    json!({
        "version": versao,
        "agents": presentes.len(),
        "working": presentes.iter().filter(|a| a.status == AgentStatus::Working).count(),
        "waiting": esperando.iter().map(|a| json!({
            "id": a.id,
            "name": a.name,
            "room": salas.get(a.room_id.as_str()).copied().unwrap_or(a.room_id.as_str()),
            "account": a.account,
            "waitingFor": a.waiting_for.clone().unwrap_or_else(|| "responder no terminal".into()),
            "since": a.status_since,
            "answerable": false,
        })).collect::<Vec<_>>(),
    })
}

/// O que a portinha usa do app.
#[derive(Clone)]
pub struct Portinha {
    pub mensagens: Arc<Mutex<Mensagens>>,
    pub snapshot: Arc<Mutex<OfficeSnapshot>>,
    /// Entregas confirmadas, para o núcleo registrar a atividade no próximo ciclo.
    pub entregues: Arc<Mutex<Vec<Entregue>>>,
    pub porta: u16,
}

/// Abre a portinha na primeira porta livre a partir de `ESCRITORIO_RS_PORTA` (ou 4747). `None` sem
/// porta livre (as sessões seguem sem os plugins daqui).
pub fn abrir(snapshot: Arc<Mutex<OfficeSnapshot>>) -> Option<Portinha> {
    let inicio = std::env::var("ESCRITORIO_RS_PORTA").ok().and_then(|p| p.trim().parse::<u16>().ok()).unwrap_or(PORTA_PADRAO);
    let (ouvinte, porta) = (inicio..inicio.saturating_add(20)).find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok().map(|l| (l, p)))?;
    let p = Portinha { mensagens: Arc::new(Mutex::new(Mensagens::default())), snapshot, entregues: Arc::new(Mutex::new(Vec::new())), porta };
    let p2 = p.clone();
    std::thread::Builder::new()
        .name("portinha".into())
        .spawn(move || {
            for conexao in ouvinte.incoming().flatten() {
                let p = p2.clone();
                let _ = std::thread::Builder::new().name("portinha-pedido".into()).spawn(move || {
                    let _ = atender(&p, conexao);
                });
            }
        })
        .ok()?;
    Some(p)
}

fn responder(c: &mut TcpStream, status: u16, corpo: &Value) -> std::io::Result<()> {
    let texto = corpo.to_string();
    let motivo = match status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    write!(c, "HTTP/1.1 {status} {motivo}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{texto}", texto.len())
}

fn atender(p: &Portinha, mut c: TcpStream) -> std::io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut leitor = BufReader::new(c.try_clone()?);
    let mut primeira = String::new();
    leitor.read_line(&mut primeira)?;
    let mut partes = primeira.split_whitespace();
    let (metodo, alvo) = (partes.next().unwrap_or("").to_string(), partes.next().unwrap_or("").to_string());
    let mut tamanho = 0usize;
    let mut json_ok = false;
    let mut origem = false;
    let mut host_ok = false;
    loop {
        let mut l = String::new();
        if leitor.read_line(&mut l)? == 0 || l.trim().is_empty() {
            break;
        }
        let Some((k, v)) = l.split_once(':') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        match k.as_str() {
            "content-length" => tamanho = v.parse().unwrap_or(0),
            "content-type" => json_ok = v.to_ascii_lowercase().starts_with("application/json"),
            "origin" => origem = true,
            "host" => host_ok = v.starts_with("127.0.0.1") || v.starts_with("localhost") || v.starts_with("[::1]"),
            _ => {}
        }
    }
    // só programas deste computador (os plugins); navegador (Origin) e nome de host de fora ficam de fora
    if origem || !host_ok {
        return responder(&mut c, 403, &json!({"error": "só pelo próprio computador"}));
    }
    if tamanho > 256 * 1024 {
        return responder(&mut c, 400, &json!({"error": "corpo grande demais"}));
    }
    let mut corpo = vec![0u8; tamanho];
    leitor.read_exact(&mut corpo)?;
    let (caminho, consulta) = alvo.split_once('?').unwrap_or((alvo.as_str(), ""));
    let param = |nome: &str| consulta.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == nome).map(|(_, v)| terminal::links::decodificar_url(&v.replace('+', " "))));
    let agora = crate::escritorio::agora_ms();
    let corpo_json = || -> Option<Value> { serde_json::from_slice(&corpo).ok() };
    match (metodo.as_str(), caminho) {
        ("GET", "/api/health") => responder(&mut c, 200, &json!({"ok": true})),
        ("GET", "/api/mod/summary") => {
            let snap = p.snapshot.lock().map(|s| s.clone()).unwrap_or_default();
            responder(&mut c, 200, &resumo(&snap, env!("CARGO_PKG_VERSION"), param("account").as_deref().filter(|x| !x.is_empty()), param("session").as_deref().filter(|x| !x.is_empty())))
        }
        ("POST", _) if !json_ok => responder(&mut c, 400, &json!({"error": "esperado JSON"})),
        ("POST", "/api/mod/inbox") => {
            let Some(j) = corpo_json() else { return responder(&mut c, 400, &json!({"error": "esperado {session, account?}"})) };
            let Some(sessao) = j.get("session").and_then(|s| s.as_str()).map(str::trim).filter(|s| !s.is_empty() && s.len() <= 300) else {
                return responder(&mut c, 400, &json!({"error": "esperado {session, account?}"}));
            };
            let conta = j.get("account").and_then(|s| s.as_str()).map(str::trim).filter(|s| !s.is_empty());
            let agentes = p.snapshot.lock().map(|s| s.agents.clone()).unwrap_or_default();
            let msgs = p.mensagens.lock().map(|mut m| m.inbox(sessao, conta, &agentes, agora)).unwrap_or_default();
            responder(&mut c, 200, &json!({"messages": msgs.into_iter().map(|(id, text)| json!({"id": id, "text": text})).collect::<Vec<_>>()}))
        }
        ("POST", "/api/mod/inbox/ack") => {
            let Some(j) = corpo_json() else { return responder(&mut c, 400, &json!({"error": "esperado {session, results}"})) };
            let Some(sessao) = j.get("session").and_then(|s| s.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return responder(&mut c, 400, &json!({"error": "esperado {session, results}"}));
            };
            let resultados: Vec<(String, bool, Option<String>)> = j
                .get("results")
                .and_then(|r| r.as_array())
                .map(|a| a.iter().filter_map(|x| Some((x.get("id")?.as_str()?.to_string(), x.get("ok")?.as_bool()?, x.get("error").and_then(|e| e.as_str()).map(String::from)))).collect())
                .unwrap_or_default();
            let entregues = p.mensagens.lock().map(|mut m| m.ack(sessao, &resultados, agora)).unwrap_or_default();
            if !entregues.is_empty()
                && let Ok(mut e) = p.entregues.lock()
            {
                e.extend(entregues);
            }
            responder(&mut c, 200, &json!({"ok": true}))
        }
        // o pedido de permissão fica no terminal do Claude (que está à vista aqui): o hook sai na hora
        ("POST", "/api/permissions") => responder(&mut c, 200, &json!({"skip": "no-viewers"})),
        ("GET" | "POST", _) => responder(&mut c, 404, &json!({"error": "rota desconhecida"})),
        _ => responder(&mut c, 405, &json!({"error": "método não permitido"})),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn agente(id: &str, sessao: &str) -> AgentInfo {
        serde_json::from_value(json!({
            "id": id, "kind": "main", "roomId": "/p", "name": "Conversa", "look": "f", "role": "Agente principal",
            "sessionId": sessao, "account": "conta", "status": "idle", "statusSince": 0, "startedAt": 0, "lastEventAt": 0,
            "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
        }))
        .unwrap()
    }

    #[test]
    fn fila_entrega_e_confirmacao() {
        let a = agente("conta:1", "s1");
        let mut m = Mensagens::default();
        assert!(m.mandar(&a, "oi", 0).is_err(), "sem o plugin conectado, não manda");
        assert!(m.inbox("s1", Some("conta"), std::slice::from_ref(&a), 0).is_empty());
        assert!(m.pode("conta:1", 1_000));
        let e = m.mandar(&a, "faça o teste", 1_000).unwrap();
        let caixa = m.inbox("s1", None, std::slice::from_ref(&a), 2_000);
        assert_eq!(caixa, vec![(e.id.clone(), "faça o teste".to_string())]);
        assert_eq!(m.situacao(&e.id).unwrap().situacao, Situacao::Enviada);
        // outra sessão não confirma
        assert!(m.ack("s2", &[(e.id.clone(), true, None)], 2_500).is_empty());
        let ent = m.ack("s1", &[(e.id.clone(), true, None)], 3_000);
        assert_eq!(ent.len(), 1);
        assert_eq!(ent[0].atividade.text, "Mensagem pelo Escritório");
        assert_eq!(m.situacao(&e.id).unwrap().situacao, Situacao::Entregue);
    }

    #[test]
    fn prazos_e_presenca() {
        let a = agente("conta:1", "s1");
        let mut m = Mensagens::default();
        m.inbox("s1", None, std::slice::from_ref(&a), 0);
        let e = m.mandar(&a, "x", 0).unwrap();
        m.tick(std::slice::from_ref(&a), FILA_MS);
        let s = m.situacao(&e.id).unwrap();
        assert_eq!(s.situacao, Situacao::Falhou);
        assert_eq!(s.erro.as_deref(), Some(ERRO_NAO_BUSCOU));
        assert!(!m.pode("conta:1", FILA_MS), "a presença vence em 10 s");
    }

    #[test]
    fn resumo_tira_a_propria_sessao() {
        let mut snap = OfficeSnapshot::default();
        let mut a = agente("conta:1", "s1");
        a.status = AgentStatus::Waiting;
        a.waiting_for = Some("aprovar uma permissão".into());
        let mut b = agente("conta:2", "s2");
        b.status = AgentStatus::Waiting;
        snap.agents = vec![a, b];
        let r = resumo(&snap, "0.1", Some("conta"), Some("s1"));
        assert_eq!(r["agents"], 1);
        assert_eq!(r["waiting"].as_array().unwrap().len(), 1);
        assert_eq!(r["waiting"][0]["id"], "conta:2");
    }
}
