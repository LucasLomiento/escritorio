//! O servidor MCP (stdio: uma mensagem JSON-RPC 2.0 por linha). Responde ao `initialize`, ao `ping`, ao `tools/list`
//! (só as IAs ligadas e com o programa instalado) e ao `tools/call` (cada chamada numa thread: o Claude pode pedir às
//! duas ao mesmo tempo). O `notifications/cancelled` encerra a chamada; a entrada fechada (o Claude Code saiu) encerra
//! todas. Sem login, a primeira chamada devolve o erro e a ferramenta sai da lista (`notifications/tools/list_changed`)
//! até a próxima sessão. As ferramentas de imagem locais ([`crate::imagens`]), se ligadas, entram na mesma lista.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::ajustes::Cli;
use crate::executor::{self, Fim, Pedido};
use crate::registro::{self, Entrada};
use crate::{Ajustes, Ia, Modo, contagem};

/// As versões do protocolo MCP que este servidor conhece (a pedida pelo cliente, se for uma delas; senão a última).
pub const VERSOES: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

const DESCRICAO_GEMINI: &str = "Ask Google Gemini (the user's Antigravity CLI or Gemini CLI, on the user's account) to do a read-only task in this project folder and return its answer. Best for reading a lot at once (a whole repository, huge logs, long PDFs), understanding images and video, and current information from the web. It cannot edit files or run commands. Give a self-contained prompt and list the files or folders it should read in `paths`. It can take minutes.";

const DESCRICAO_CHATGPT: &str = "Ask OpenAI ChatGPT (the user's Codex CLI, on the user's account, read-only sandbox) for its view and return its answer. Best for a second opinion on a code review or a hard decision, or another solution to compare with yours. It cannot edit files. Give a self-contained prompt with the context it needs and list the files or folders to read in `paths`. It can take minutes.";

const DESCRICAO_NEMOTRON: &str = "Ask NVIDIA Nemotron (an open model on NVIDIA's API, run through the user's Codex CLI with the user's NVIDIA API key, read-only sandbox) to do a read-only task in this project folder and return its answer. Best for high-volume, mechanical or long-input work: summarizing long logs, test or build output, or many files; translation; extraction and classification; drafting boilerplate text or commit messages; a cheap extra opinion. Not for hard architecture decisions, subtle bugs or high-quality code. The prompt and the files it reads are sent to NVIDIA's servers. It cannot edit files. Give a self-contained prompt and list the files or folders to read in `paths`. It can take minutes.";

/// A definição de uma ferramenta (em inglês: é para o Claude).
pub fn definicao(ia: Ia, modo: Modo) -> Value {
    let mut descricao = match ia {
        Ia::Gemini => DESCRICAO_GEMINI,
        Ia::Chatgpt => DESCRICAO_CHATGPT,
        Ia::Nemotron => DESCRICAO_NEMOTRON,
    }
    .to_string();
    if modo == Modo::Pedir {
        descricao.push_str(&format!(" Only call this tool when the user explicitly asks for {}.", ia.nome()));
    }
    json!({
        "name": ia.ferramenta(),
        "title": format!("Ask {}", ia.nome()),
        "description": descricao,
        "inputSchema": {
            "type": "object",
            "properties": {
                "prompt": {"type": "string", "description": "The complete, self-contained request. The other AI does not see this conversation."},
                "paths": {"type": "array", "items": {"type": "string"}, "description": "Optional files or folders it should read, absolute or relative to the project folder."}
            },
            "required": ["prompt"],
            "additionalProperties": false
        }
    })
}

pub struct Servidor {
    ajustes: Ajustes,
    /// A pasta da sessão (onde o Claude Code abriu o servidor).
    pasta: PathBuf,
    /// As IAs ligadas e prontas (o programa achado e, no Nemotron, a variável da chave da NVIDIA no ambiente).
    programas: Vec<(Ia, PathBuf)>,
    sem_login: Mutex<HashSet<Ia>>,
    saida: Mutex<Box<dyn Write + Send>>,
    /// As chamadas rodando, pelo id do pedido (o JSON dele), com o sinal de cancelar.
    em_curso: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

fn trava<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// O resultado de uma ferramenta.
fn resultado(texto: &str, erro: bool) -> Value {
    json!({"content": [{"type": "text", "text": texto}], "isError": erro})
}

/// "10 min" ou "90 s".
fn duracao(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 && s.is_multiple_of(60) { format!("{} min", s / 60) } else { format!("{s} s") }
}

impl Servidor {
    /// O servidor de uma sessão: `pasta` é a pasta dela; `path`, o PATH onde procurar os programas que o app não achou.
    /// O Nemotron só entra com a variável da chave da NVIDIA no ambiente deste processo (o Codex a herda daqui).
    pub fn novo(ajustes: Ajustes, pasta: PathBuf, path: Option<&OsStr>, saida: Box<dyn Write + Send>) -> Arc<Servidor> {
        traducao::definir(traducao::da_preferencia(&ajustes.idioma));
        let chave = crate::ajustes::tem_chave_nvidia();
        let programas = Ia::TODAS.into_iter().filter_map(|ia| ajustes.pronta(ia, path, chave).map(|p| (ia, p))).collect();
        Arc::new(Servidor { ajustes, pasta, programas, sem_login: Mutex::default(), saida: Mutex::new(saida), em_curso: Mutex::default() })
    }

    /// Atende até a entrada fechar; então cancela as chamadas que ainda rodam e espera elas acabarem.
    pub fn atender(self: &Arc<Self>, entrada: impl BufRead) {
        let mut threads = Vec::new();
        for linha in entrada.lines() {
            let Ok(linha) = linha else { break };
            let linha = linha.trim();
            if linha.is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(linha) {
                Ok(Value::Array(v)) => threads.extend(v.into_iter().filter_map(|m| self.mensagem(m))),
                Ok(m) => threads.extend(self.mensagem(m)),
                Err(_) => self.enviar(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}})),
            }
        }
        for f in trava(&self.em_curso).values() {
            f.store(true, Ordering::SeqCst);
        }
        for t in threads {
            let _ = t.join();
        }
    }

    fn enviar(&self, v: &Value) {
        let mut s = trava(&self.saida);
        let _ = writeln!(s, "{v}");
        let _ = s.flush();
    }

    fn responder(&self, id: &Value, r: Value) {
        self.enviar(&json!({"jsonrpc": "2.0", "id": id, "result": r}));
    }

    fn erro(&self, id: &Value, codigo: i64, mensagem: &str) {
        self.enviar(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": codigo, "message": mensagem}}));
    }

    /// Uma mensagem do cliente. Um `tools/call` vira uma thread (devolvida para quem espera o fim).
    fn mensagem(self: &Arc<Self>, m: Value) -> Option<JoinHandle<()>> {
        // sem método: uma resposta do cliente (este servidor não pergunta nada)
        let metodo = m.get("method").and_then(Value::as_str)?;
        let Some(id) = m.get("id").filter(|i| !i.is_null()).cloned() else {
            if metodo == "notifications/cancelled"
                && let Some(r) = m.get("params").and_then(|p| p.get("requestId"))
                && let Some(f) = trava(&self.em_curso).get(&r.to_string())
            {
                f.store(true, Ordering::SeqCst);
            }
            return None;
        };
        let params = m.get("params").cloned().unwrap_or(Value::Null);
        match metodo {
            "initialize" => {
                let pedida = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
                let versao = VERSOES.iter().find(|v| **v == pedida).copied().unwrap_or(VERSOES[VERSOES.len() - 1]);
                self.responder(
                    &id,
                    json!({
                        "protocolVersion": versao,
                        "capabilities": {"tools": {"listChanged": true}},
                        "serverInfo": {"name": crate::SERVIDOR, "title": "Bullpen", "version": env!("CARGO_PKG_VERSION")}
                    }),
                );
            }
            "ping" => self.responder(&id, json!({})),
            "tools/list" => self.responder(&id, json!({"tools": self.ferramentas()})),
            "tools/call" => {
                let sinal = Arc::new(AtomicBool::new(false));
                let chave = id.to_string();
                trava(&self.em_curso).insert(chave.clone(), sinal.clone());
                let s = self.clone();
                return Some(thread::spawn(move || {
                    let r = s.chamar(&params, &sinal);
                    trava(&s.em_curso).remove(&chave);
                    // cancelada: o cliente não espera resposta
                    if let Some(r) = r {
                        s.responder(&id, r);
                    }
                }));
            }
            _ => self.erro(&id, -32601, "Method not found"),
        }
        None
    }

    /// As ferramentas disponíveis agora.
    pub fn ferramentas(&self) -> Vec<Value> {
        let sem = trava(&self.sem_login).clone();
        let mut v: Vec<Value> = self.programas.iter().filter(|(ia, _)| !sem.contains(ia)).map(|(ia, _)| definicao(*ia, self.ajustes.da(*ia).modo)).collect();
        // as ferramentas de imagem locais (sem IA), se ligadas nas Configurações
        if self.ajustes.ferramentas_de_imagem {
            v.extend(crate::imagens::definicoes());
        }
        v
    }

    fn programa(&self, ia: Ia) -> Option<&Path> {
        if trava(&self.sem_login).contains(&ia) {
            return None;
        }
        self.programas.iter().find(|(i, _)| *i == ia).map(|(_, p)| p.as_path())
    }

    /// Uma chamada: o resultado da ferramenta, ou `None` se o cliente cancelou.
    fn chamar(&self, params: &Value, cancelado: &AtomicBool) -> Option<Value> {
        let nome = params.get("name").and_then(Value::as_str).unwrap_or("");
        if self.ajustes.ferramentas_de_imagem && crate::imagens::FERRAMENTAS.contains(&nome) {
            let a = params.get("arguments").cloned().unwrap_or(Value::Null);
            let r = crate::imagens::atender(nome, &a, &self.pasta, &self.ajustes.dados);
            // cancelada: o cliente não espera resposta
            return (!cancelado.load(Ordering::SeqCst)).then_some(r);
        }
        let Some((ia, programa)) = Ia::da_ferramenta(nome).and_then(|ia| self.programa(ia).map(|p| (ia, p.to_path_buf()))) else {
            return Some(resultado(&trf!("ferramenta desconhecida: {nome}", nome), true));
        };
        let a = params.get("arguments").cloned().unwrap_or(Value::Null);
        let caminhos = match a.get("paths") {
            Some(Value::Array(v)) => v.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
            Some(Value::String(s)) => vec![s.clone()],
            _ => Vec::new(),
        };
        let pedido = Pedido { prompt: a.get("prompt").and_then(Value::as_str).unwrap_or("").to_string(), caminhos };
        let em = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        let inicio = Instant::now();
        let dados = &self.ajustes.dados;
        let anotar = |resposta: usize, erro: Option<String>| {
            let e = Entrada { em: em.clone(), ia, pasta: self.pasta.display().to_string(), pedido: pedido.prompt.clone(), resposta, ms: inicio.elapsed().as_millis() as u64, erro };
            if let Err(e) = registro::anotar(dados, &e) {
                eprintln!("escritorio-ias: não consegui anotar no registro: {e}");
            }
        };
        let falhou = |msg: String| {
            anotar(0, Some(msg.clone()));
            Some(resultado(&msg, true))
        };
        let comando = match executor::montar(ia, &programa, &pedido, &self.pasta, &dados.join("tmp"), self.ajustes.tempo_maximo(), &self.ajustes.modelo_nemotron) {
            Ok(c) => c,
            Err(e) => return falhou(e),
        };
        let limite = self.ajustes.da(ia).limite_diario;
        if contagem::reservar(dados, ia, limite, &contagem::hoje()).is_err() {
            return falhou(trn!(
                limite,
                "limite do dia atingido: {n} chamada ao {ia} por dia. Para mudar: Configurações > Outras IAs, no Bullpen.",
                "limite do dia atingido: {n} chamadas ao {ia} por dia. Para mudar: Configurações > Outras IAs, no Bullpen.",
                ia = ia.nome()
            ));
        }
        let cli = comando.cli;
        match executor::rodar(&comando, self.ajustes.tempo_maximo(), cancelado) {
            Fim::Resposta(t) => {
                anotar(t.chars().count(), None);
                Some(resultado(&executor::cortar_resposta(&t), false))
            }
            Fim::SemLogin => {
                trava(&self.sem_login).insert(ia);
                self.enviar(&json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
                falhou(match (ia, cli) {
                    (Ia::Nemotron, _) => trf!(
                        "a API da NVIDIA recusou a chave: a variável de ambiente {var} falta ou não vale. Crie uma chave em build.nvidia.com, rode setx {var} \"nvapi-...\" num terminal e reabra o Bullpen.",
                        var = crate::ajustes::VAR_CHAVE_NVIDIA
                    ),
                    (_, Cli::Antigravity) => tr!("o Antigravity CLI não está conectado: abra um terminal e rode `agy` para entrar com a sua conta do Google").to_string(),
                    (_, _) => trf!("o {cli} não está conectado; rode `{comando}` no terminal para entrar", cli = cli.nome(), comando = cli.comando_de_login()),
                })
            }
            Fim::Erro(e) => falhou(e),
            Fim::TempoEsgotado => falhou(trf!("o {cli} não respondeu em {tempo} e foi encerrado", cli = cli.nome(), tempo = duracao(self.ajustes.tempo_maximo()))),
            Fim::Cancelado => {
                anotar(0, Some("cancelado".into()));
                None
            }
        }
    }
}

/// Atende pela entrada e pela saída padrão (o binário `escritorio-ias`).
pub fn rodar(ajustes: Ajustes, pasta: PathBuf, path: Option<&OsStr>, entrada: impl BufRead, saida: impl Write + Send + 'static) {
    Servidor::novo(ajustes, pasta, path, Box::new(saida)).atender(entrada);
}
