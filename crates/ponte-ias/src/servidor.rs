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
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};

use crate::ajustes::Cli;
use crate::executor::{self, Fim, Pedido};
use crate::registro::{self, Entrada, EntradaLocal};
use crate::roteamento::{self, Rota, Situacao, Tarefa};
use crate::{Ajustes, Ia, Modo, contagem, gerar, imagens};

/// As versões do protocolo MCP que este servidor conhece (a pedida pelo cliente, se for uma delas; senão a última).
pub const VERSOES: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

const DESCRICAO_GEMINI: &str = "Ask Google Gemini (the user's Antigravity CLI or Gemini CLI, on the user's Google account) to do a read-only task in this project folder and return its answer. Best for reading a lot at once (a whole repository, huge logs, long PDFs) without filling your own context, and current information from Google Search. Files listed in `paths` may be images, PDFs, audio or video: Gemini may read them itself (the only other AI here that may understand video and audio; through the Antigravity CLI this is not verified). It cannot edit files or run commands that change anything. Give a self-contained prompt and list the files or folders it should read in `paths`. It can take minutes.";

const DESCRICAO_CHATGPT: &str = "Ask OpenAI ChatGPT (the user's Codex CLI and ChatGPT plan, read-only sandbox) one self-contained question and return its answer: a second opinion on a code review, architecture, a tricky algorithm or a hard decision, or another solution to compare with yours. It can read files and run read-only commands but cannot edit anything; images listed in `paths` are attached. Give a self-contained prompt with the context it needs (it does not see this conversation) and list the files or folders to read in `paths`. It can take minutes.";

const DESCRICAO_NEMOTRON: &str = "Ask NVIDIA Nemotron (an open model on NVIDIA's API, run through the user's Codex CLI with the user's NVIDIA API key, read-only sandbox) to do a read-only task in this project folder and return its answer. Best for high-volume, mechanical or long-input work: summarizing long logs, test or build output, or many files; translation; extraction and classification; drafting boilerplate text or commit messages; a cheap extra opinion. Not for hard architecture decisions, subtle bugs or high-quality code. The prompt and the files it reads are sent to NVIDIA's servers. It cannot edit files. Give a self-contained prompt and list the files or folders to read in `paths`. It can take minutes.";

/// O começo da descrição de uma IA cadastrada (o resto é o [`roteamento::sobre_a_ia`], com o "para que serve" dela).
fn descricao_da_propria(nome: &str) -> String {
    format!(
        "Ask {nome} (a model on a service the user added in Bullpen, run through the user's Codex CLI with the user's API key, read-only sandbox) to do a read-only task in this project folder and return its answer. It cannot edit files. Give a self-contained prompt and list the files or folders to read in `paths`. It can take minutes."
    )
}

/// A definição de uma ferramenta (em inglês: é para o Claude), com o que dizer da IA no plano da pessoa.
pub fn definicao(ia: Ia, modo: Modo, s: &Situacao) -> Value {
    let mut descricao = match ia {
        Ia::Gemini => DESCRICAO_GEMINI.to_string(),
        Ia::Chatgpt => DESCRICAO_CHATGPT.to_string(),
        Ia::Nemotron => DESCRICAO_NEMOTRON.to_string(),
        Ia::Propria(_) => descricao_da_propria(s.nome(ia)),
    };
    descricao.push(' ');
    descricao.push_str(&roteamento::sobre_a_ia(ia, s));
    if modo == Modo::Pedir {
        descricao.push_str(&format!(" Only call this tool when the user explicitly asks for {}.", s.nome(ia)));
    }
    json!({
        "name": ia.ferramenta(),
        "title": format!("Ask {}", s.nome(ia)),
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
    /// As IAs ligadas e prontas (o programa achado e, no Nemotron e nas cadastradas, a variável da chave no ambiente).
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
    /// O Nemotron e as cadastradas só entram com a variável da chave no ambiente deste processo (o Codex a herda
    /// daqui).
    pub fn novo(ajustes: Ajustes, pasta: PathBuf, path: Option<&OsStr>, saida: Box<dyn Write + Send>) -> Arc<Servidor> {
        traducao::definir(traducao::da_preferencia(&ajustes.idioma));
        let programas = ajustes.todas().into_iter().filter_map(|ia| ajustes.pronta(ia, path, &crate::ajustes::tem_variavel).map(|p| (ia, p))).collect();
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

    /// A situação agora (as IAs prontas, sem as que ficaram sem login) para a tabela de quem faz o quê.
    fn situacao(&self) -> Situacao {
        let sem = trava(&self.sem_login).clone();
        Situacao::de(&self.ajustes, self.programas.iter().filter(|(ia, _)| !sem.contains(ia)).map(|(ia, p)| (*ia, p.as_path())))
    }

    /// A linha "Gerar imagem" da tabela, agora.
    fn rota_da_imagem(&self) -> Rota {
        roteamento::rota(Tarefa::GerarImagem, &self.situacao(), &self.ajustes.escolhas)
    }

    /// As ferramentas disponíveis agora.
    pub fn ferramentas(&self) -> Vec<Value> {
        let sem = trava(&self.sem_login).clone();
        let s = self.situacao();
        let mut v: Vec<Value> = self.programas.iter().filter(|(ia, _)| !sem.contains(ia)).map(|(ia, _)| definicao(*ia, self.ajustes.da(*ia).modo, &s)).collect();
        // gerar_imagem: com alguma IA pronta na linha dela
        let rota = self.rota_da_imagem();
        if rota.principal.is_some() {
            let so_quando_pedir = rota.ordem().iter().all(|ia| self.ajustes.da(*ia).modo == Modo::Pedir);
            v.push(gerar::definicao(&rota, &s, so_quando_pedir));
        }
        // as ferramentas de imagem locais (sem IA), se ligadas nas Configurações
        if self.ajustes.ferramentas_de_imagem {
            v.extend(crate::imagens::definicoes());
        }
        // o controle do computador, se ligado (e onde há como)
        if self.ajustes.controle_do_computador {
            v.extend(crate::computador::definicoes());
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
        if nome == gerar::FERRAMENTA {
            let a = params.get("arguments").cloned().unwrap_or(Value::Null);
            return self.gerar_imagem(&a, cancelado);
        }
        if self.ajustes.ferramentas_de_imagem && crate::imagens::FERRAMENTAS.contains(&nome) {
            let a = params.get("arguments").cloned().unwrap_or(Value::Null);
            let r = crate::imagens::atender(nome, &a, &self.pasta, &self.ajustes.dados);
            // cancelada: o cliente não espera resposta
            return (!cancelado.load(Ordering::SeqCst)).then_some(r);
        }
        if self.ajustes.controle_do_computador && crate::computador::disponivel() && crate::computador::FERRAMENTAS.contains(&nome) {
            let a = params.get("arguments").cloned().unwrap_or(Value::Null);
            let r = crate::computador::atender(nome, &a, &self.pasta, &self.ajustes.dados, self.ajustes.pid_do_app);
            return (!cancelado.load(Ordering::SeqCst)).then_some(r);
        }
        // só as prontas desta sessão (o nome que chega não cria nada)
        let ia = self.programas.iter().map(|(ia, _)| *ia).find(|ia| ia.ferramenta() == nome);
        let Some((ia, programa)) = ia.and_then(|ia| self.programa(ia).map(|p| (ia, p.to_path_buf()))) else {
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
            let e = Entrada { em: em.clone(), ia, pasta: self.pasta.display().to_string(), pedido: pedido.prompt.clone(), resposta, ms: inicio.elapsed().as_millis() as u64, erro, ferramenta: None };
            if let Err(e) = registro::anotar(dados, &e) {
                eprintln!("escritorio-ias: não consegui anotar no registro: {e}");
            }
        };
        let falhou = |msg: String| {
            anotar(0, Some(msg.clone()));
            Some(resultado(&msg, true))
        };
        let comando = match executor::montar(ia, &programa, &pedido, &self.pasta, &dados.join("tmp"), self.ajustes.tempo_maximo(), &self.ajustes) {
            Ok(c) => c,
            Err(e) => return falhou(e),
        };
        let limite = self.ajustes.da(ia).limite_diario;
        if contagem::reservar(dados, ia, limite, &contagem::hoje()).is_err() {
            return falhou(trn!(
                limite,
                "limite do dia atingido: {n} chamada ao {ia} por dia. Para mudar: Configurações > Outras IAs, no Bullpen.",
                "limite do dia atingido: {n} chamadas ao {ia} por dia. Para mudar: Configurações > Outras IAs, no Bullpen.",
                ia = self.ajustes.nome(ia)
            ));
        }
        let cli = comando.cli;
        match executor::rodar(&comando, self.ajustes.tempo_maximo(), cancelado) {
            Fim::Resposta(t) => {
                anotar(t.chars().count(), None);
                Some(resultado(&executor::cortar_resposta(&t), false))
            }
            Fim::SemLogin => falhou(self.sem_login(ia, cli)),
            Fim::Erro(e) => falhou(e),
            Fim::TempoEsgotado => falhou(trf!("o {cli} não respondeu em {tempo} e foi encerrado", cli = cli.nome(), tempo = duracao(self.ajustes.tempo_maximo()))),
            Fim::Cancelado => {
                anotar(0, Some("cancelado".into()));
                None
            }
        }
    }
}

impl Servidor {
    /// A IA ficou sem login: sai da lista (com o aviso ao cliente) até a próxima sessão; devolve a mensagem.
    fn sem_login(&self, ia: Ia, cli: Cli) -> String {
        trava(&self.sem_login).insert(ia);
        self.enviar(&json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
        if let Ia::Propria(_) = ia {
            return trf!(
                "o {servico} recusou a chave: a variável de ambiente {var} falta ou não vale. Confira a chave no serviço, rode setx {var} \"...\" num terminal e reabra o Bullpen.",
                servico = self.ajustes.nome(ia),
                var = self.ajustes.variavel(ia).unwrap_or("")
            );
        }
        match (ia, cli) {
            (Ia::Nemotron, _) => trf!(
                "a API da NVIDIA recusou a chave: a variável de ambiente {var} falta ou não vale. Crie uma chave em build.nvidia.com, rode setx {var} \"nvapi-...\" num terminal e reabra o Bullpen.",
                var = crate::ajustes::VAR_CHAVE_NVIDIA
            ),
            (_, Cli::Antigravity) => tr!("o Antigravity CLI não está conectado: abra um terminal e rode `agy` para entrar com a sua conta do Google").to_string(),
            (_, _) => trf!("o {cli} não está conectado; rode `{comando}` no terminal para entrar", cli = cli.nome(), comando = cli.comando_de_login()),
        }
    }

    /// A `gerar_imagem`: a principal da linha dela e, se falhar, a alternativa; a primeira imagem achada vai em PNG para o
    /// `output`. Cada tentativa conta no limite do dia daquela IA e vai ao registro. `None`: cancelada.
    fn gerar_imagem(&self, a: &Value, cancelado: &AtomicBool) -> Option<Value> {
        let dados = &self.ajustes.dados;
        let ctx = imagens::Contexto { pasta: self.pasta.clone(), temp: dados.join("tmp"), max_pixels: imagens::MAX_PIXELS };
        let rota = self.rota_da_imagem();
        let pedido = match gerar::ler_pedido(a, &ctx) {
            Ok(p) if rota.principal.is_some() => p,
            r => {
                let msg = match r {
                    Err(e) => e,
                    Ok(_) => tr!("nenhuma IA pronta gera imagem agora; veja Configurações > Outras IAs > Quem faz o quê, no Bullpen").to_string(),
                };
                // nenhuma IA chamada: anotada como uma ferramenta local
                let mut caminhos: Vec<String> = ["output"].iter().filter_map(|k| imagens::texto(a, k).map(String::from)).collect();
                match a.get("reference") {
                    Some(Value::String(r)) => caminhos.push(r.clone()),
                    Some(Value::Array(v)) => caminhos.extend(v.iter().filter_map(Value::as_str).map(String::from)),
                    _ => {}
                }
                let e = EntradaLocal { em: agora(), ferramenta: gerar::FERRAMENTA.to_string(), pasta: self.pasta.display().to_string(), caminhos, ms: 0, erro: Some(msg.clone()) };
                if let Err(e) = registro::anotar_local(dados, &e) {
                    eprintln!("escritorio-ias: não consegui anotar no registro: {e}");
                }
                return Some(resultado(&msg, true));
            }
        };
        let mut falhas: Vec<String> = Vec::new();
        for ia in rota.ordem() {
            let Some(programa) = self.programa(ia).map(Path::to_path_buf) else { continue };
            let (em, inicio) = (agora(), Instant::now());
            let anotar = |resposta: usize, erro: Option<String>| {
                let e = Entrada { em: em.clone(), ia, pasta: self.pasta.display().to_string(), pedido: pedido.prompt.clone(), resposta, ms: inicio.elapsed().as_millis() as u64, erro, ferramenta: Some(gerar::FERRAMENTA.to_string()) };
                if let Err(e) = registro::anotar(dados, &e) {
                    eprintln!("escritorio-ias: não consegui anotar no registro: {e}");
                }
            };
            match self.tentar_imagem(ia, &programa, &pedido, cancelado) {
                Err(None) => {
                    anotar(0, Some("cancelado".into()));
                    return None;
                }
                Err(Some(e)) => {
                    anotar(0, Some(e.clone()));
                    falhas.push(format!("- {}: {e}", ia.nome()));
                }
                Ok(img) => {
                    anotar(img.as_raw().len(), None);
                    if cancelado.load(Ordering::SeqCst) {
                        return None;
                    }
                    return Some(self.imagem_feita(ia, &pedido, &img, &falhas).valor());
                }
            }
        }
        if falhas.is_empty() {
            return Some(resultado(tr!("nenhuma IA pronta gera imagem agora; veja Configurações > Outras IAs > Quem faz o quê, no Bullpen"), true));
        }
        Some(resultado(&trf!("nenhuma IA conseguiu gerar a imagem:\n{falhas}", falhas = falhas.join("\n")), true))
    }

    /// Uma tentativa de gerar a imagem com uma IA: a imagem gravada no `output` (em PNG), ou o erro (`None`: cancelada).
    fn tentar_imagem(&self, ia: Ia, programa: &Path, p: &gerar::Pedido, cancelado: &AtomicBool) -> Result<image::RgbaImage, Option<String>> {
        let dados = &self.ajustes.dados;
        let tempo = self.ajustes.tempo_maximo();
        let c = gerar::montar(ia, programa, p, &self.pasta, &dados.join("tmp"), tempo).map_err(Some)?;
        let limite = self.ajustes.da(ia).limite_diario;
        if contagem::reservar(dados, ia, limite, &contagem::hoje()).is_err() {
            if let Some(r) = &c.regras {
                let _ = std::fs::remove_file(r);
            }
            return Err(Some(trn!(
                limite,
                "limite do dia atingido: {n} chamada ao {ia} por dia. Para mudar: Configurações > Outras IAs, no Bullpen.",
                "limite do dia atingido: {n} chamadas ao {ia} por dia. Para mudar: Configurações > Outras IAs, no Bullpen.",
                ia = ia.nome()
            )));
        }
        // a imagem tem de ser desta chamada (uma folga para o relógio do sistema de arquivos)
        let desde = SystemTime::now() - Duration::from_secs(2);
        let saidas = match executor::executar(&c, tempo, cancelado) {
            Ok(s) => s,
            Err(Fim::Cancelado) => return Err(None),
            Err(Fim::TempoEsgotado) => return Err(Some(trf!("o {cli} não respondeu em {tempo} e foi encerrado", cli = c.cli.nome(), tempo = duracao(tempo)))),
            Err(Fim::Erro(e)) => return Err(Some(e)),
            Err(_) => return Err(Some(tr!("o programa terminou sem resposta").to_string())),
        };
        let (raiz, achada) = match ia {
            Ia::Chatgpt => {
                let raiz = gerar::imagens_do_codex();
                let achada = raiz.as_deref().and_then(|r| gerar::imagem_do_codex(&saidas, r, desde));
                (raiz, achada)
            }
            _ => {
                let raiz = gerar::conversas_do_agy();
                let achada = raiz.as_deref().and_then(|r| gerar::imagem_do_agy(&saidas, r, desde));
                (raiz, achada)
            }
        };
        if let Some(origem) = achada {
            return gerar::copiar_como_png(&origem, &p.saida).map_err(Some);
        }
        let fim = executor::interpretar(&c, &saidas);
        let texto_do_fim = match &fim {
            Fim::SemLogin => return Err(Some(self.sem_login(ia, c.cli))),
            Fim::Resposta(t) | Fim::Erro(t) => t.clone(),
            _ => String::new(),
        };
        let detalhe = format!("{texto_do_fim}\n{}\n{}", saidas.stderr, gerar::erros_dos_eventos(&saidas.stdout));
        let curto = |t: &str| executor::esconder_chaves(&crate::cortar(t.trim(), 500));
        match gerar::classificar(&detalhe) {
            Some(gerar::Falha::Cota) => Err(Some(trf!("o {ia} recusou por cota ou limite de uso: {detalhe}", ia = ia.nome(), detalhe = curto(&texto_do_fim)))),
            Some(gerar::Falha::Plano) => {
                let plano = match ia {
                    Ia::Chatgpt => self.ajustes.planos.chatgpt.nome(),
                    _ => self.ajustes.planos.google.nome(),
                };
                Err(Some(trf!("o {ia} não gera imagem no seu plano ({plano}): {detalhe}", ia = ia.nome(), plano = traducao::traduzir(plano), detalhe = curto(&texto_do_fim))))
            }
            None => match fim {
                Fim::Resposta(t) => Err(Some(trf!(
                    "o {ia} respondeu, mas não gerou nenhuma imagem (procurei em {pasta}): {resposta}",
                    ia = ia.nome(),
                    pasta = raiz.map(|r| r.display().to_string()).unwrap_or_default(),
                    resposta = curto(&t)
                ))),
                _ => Err(Some(texto_do_fim)),
            },
        }
    }

    /// O resultado da imagem feita: quem fez, onde ficou, o tamanho, os avisos e a imagem junto.
    fn imagem_feita(&self, ia: Ia, p: &gerar::Pedido, img: &image::RgbaImage, falhas: &[String]) -> imagens::Saida {
        let (w, h) = img.dimensions();
        let como = match ia {
            Ia::Chatgpt => tr!("a ferramenta de imagem do ChatGPT, pelo Codex CLI"),
            _ => tr!("o Nano Banana do Gemini, pelo Antigravity CLI"),
        };
        let mut linhas = vec![trf!("Imagem gerada pelo {ia} ({como}) e gravada em {saida} ({w}×{h} pixels, PNG).", ia = ia.nome(), como, saida = p.saida.display(), w, h)];
        if !falhas.is_empty() {
            linhas.push(trf!("Antes, sem sucesso:\n{falhas}", falhas = falhas.join("\n")));
        }
        if p.transparente {
            let tem_alfa = img.pixels().any(|px| px[3] < 255);
            linhas.push(match (tem_alfa, ia) {
                (true, _) => tr!("O fundo saiu transparente.").to_string(),
                (false, Ia::Chatgpt) => tr!("Pedi fundo transparente, mas a imagem veio sem transparência: use pixelizar_imagem com background \"auto\" para tirar o fundo.").to_string(),
                (false, _) => tr!("O Gemini não faz fundo transparente (a imagem sai sem alfa): use pixelizar_imagem com background \"auto\" para tirar o fundo.").to_string(),
            });
        }
        if let Some((tw, th)) = p.tamanho.as_deref().and_then(gerar::tamanho_pedido)
            && (tw, th) != (w, h)
        {
            linhas.push(trf!("Tamanho pedido: {tw}×{th}; para chegar nele, use pixelizar_imagem com width {tw} e height {th}.", tw, th));
        }
        let (imagem, reduzida) = gerar::previa(img);
        match (&imagem, reduzida) {
            (None, _) => linhas.push(tr!("A imagem passou de 1 MB e não vai junto; abra o arquivo.").to_string()),
            (Some(_), Some((rw, rh))) => linhas.push(trf!("A imagem que vai junto está reduzida a {w}×{h} pixels; o arquivo tem o tamanho real.", w = rw, h = rh)),
            _ => {}
        }
        imagens::Saida { texto: linhas.join("\n"), imagem }
    }
}

/// Agora, para o registro (RFC 3339, no fuso do computador).
fn agora() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Atende pela entrada e pela saída padrão (o binário `escritorio-ias`).
pub fn rodar(ajustes: Ajustes, pasta: PathBuf, path: Option<&OsStr>, entrada: impl BufRead, saida: impl Write + Send + 'static) {
    Servidor::novo(ajustes, pasta, path, Box::new(saida)).atender(entrada);
}
