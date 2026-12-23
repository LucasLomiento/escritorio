//! Um servidor de linguagem rodando: uma thread dona dele (o "ator") recebe os comandos do app e as mensagens do
//! servidor por um canal só, e é a única que escreve na entrada do processo. A saída é lida noutra thread (que só
//! desenquadra e repassa), e a saída de erros noutra (guardada para explicar uma queda). Nada disto roda na thread da
//! interface: um servidor lento ou travado não trava o app.
//!
//! O ator guarda o texto de cada documento aberto: com ele converte as colunas (o editor conta caracteres; o servidor,
//! UTF-16 na maioria) e manda ao servidor só o trecho que mudou. Se o servidor cai, reabre (até [`MAX_QUEDAS`] vezes)
//! e reenvia os documentos abertos.

use crate::mensagem::{ErroResposta, Mensagem, METODO_NAO_ENCONTRADO};
use crate::posicao::{diferenca, Codificacao, Texto};
use crate::quadro::{enquadrar, Leitor};
use crate::semantico::{self, Legenda, Semanticos};
use crate::servidores::{localizar, Definicao};
use crate::uri::{normalizar, uri_para_caminho};
use crate::{Capacidades, Chave, Estado, Evento, MudancaArquivo, Renomeavel, RespostaEdicao};
use futures_channel::mpsc::UnboundedSender;
use futures_channel::oneshot;
use lsp_types::{
    CodeAction, CodeActionOrCommand, CompletionItem, CompletionResponse, CompletionTextEdit, Diagnostic, DocumentChangeOperation, DocumentChanges,
    DocumentSymbol, DocumentSymbolResponse, FormattingOptions, GotoDefinitionResponse, Hover, LocationLink, OneOf, ParameterLabel, Position, Range,
    SignatureHelp, TextEdit, Uri, WorkspaceEdit,
};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Quedas seguidas antes de desistir do servidor.
pub const MAX_QUEDAS: u32 = 3;
/// Quanto esperar o `shutdown` e depois a saída, ao fechar.
const ESPERA_FECHAR: Duration = Duration::from_secs(2);
/// O progresso ("Indexing 12/300") não vai à interface mais que uma vez por este tempo.
const INTERVALO_PROGRESSO: Duration = Duration::from_millis(300);
/// Arquivo de fora (destino de uma definição) maior que isto não é lido para converter colunas.
const MAIOR_ARQUIVO_LIDO: u64 = 8 * 1024 * 1024;

pub type Resposta<T> = oneshot::Sender<Result<T, String>>;

pub(crate) enum Pedido {
    Completar { pos: Position, gatilho: Option<String>, resp: Resposta<CompletionResponse> },
    Hover { pos: Position, resp: Resposta<Option<Hover>> },
    Definicao { pos: Position, resp: Resposta<Vec<LocationLink>> },
    Acoes { faixa: Range, resp: Resposta<Vec<CodeAction>> },
    Executar { comando: lsp_types::Command, resp: Resposta<()> },
    Resolver { item: Box<CompletionItem>, resp: Resposta<CompletionItem> },
    PrepararRenomear { pos: Position, resp: Resposta<Renomeavel> },
    Renomear { pos: Position, nome: String, resp: Resposta<Option<WorkspaceEdit>> },
    Semantico { resp: Resposta<Option<Semanticos>> },
    Formatar { opcoes: FormattingOptions, resp: Resposta<Vec<TextEdit>> },
    Simbolos { resp: Resposta<Vec<DocumentSymbol>> },
    Assinatura { pos: Position, gatilho: Option<String>, resp: Resposta<Option<SignatureHelp>> },
}

pub(crate) enum Cmd {
    Abrir { caminho: PathBuf, uri: Uri, linguagem: String, texto: String },
    Mudar { caminho: PathBuf, texto: String },
    Salvo { caminho: PathBuf },
    Fechar { caminho: PathBuf },
    Pedido { caminho: PathBuf, pedido: Pedido },
    /// A resposta do app a um `workspace/applyEdit` (do processo da geração dada).
    RespostaEdicao { id: Value, geracao: u64, aplicada: bool, motivo: Option<String> },
    /// Arquivos que o app mudou no disco.
    Arquivos(Vec<(Uri, MudancaArquivo)>),
    /// A configuração mudou: o servidor pede de novo (`workspace/didChangeConfiguration`).
    Configuracao,
    Encerrar,
}

pub(crate) enum Entrada {
    Cmd(Cmd),
    /// Mensagem do processo da geração dada (as de um processo anterior, que caiu, são ignoradas).
    Msg(u64, Mensagem),
    /// A saída do processo fechou.
    Fim(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sincronia {
    Nenhuma,
    Inteira,
    Incremental,
}

struct Doc {
    uri: Uri,
    linguagem: String,
    versao: i32,
    texto: Texto,
    /// Abas abertas com ele (o mesmo arquivo em duas IDEs).
    abertos: usize,
    /// Os diagnósticos como o servidor mandou (vão de volta no pedido de ações de código).
    diags: Vec<Diagnostic>,
    /// O `resultId` e os números da última resposta do realce semântico (a base do próximo `full/delta`).
    sem_anterior: Option<(String, Vec<u32>)>,
    /// O pedido de realce semântico em voo (um novo cancela este).
    sem_pedido: Option<i64>,
}

struct Processo {
    filho: Child,
    entrada: ChildStdin,
    _job: Option<crate::job::Job>,
}

type Retorno = Box<dyn FnOnce(&mut Ator, Result<Value, ErroResposta>) + Send>;

pub(crate) struct Ator {
    def: Definicao,
    chave: Chave,
    tx: Sender<Entrada>,
    eventos: UnboundedSender<Evento>,
    caps: Arc<Mutex<Capacidades>>,
    proc: Option<Processo>,
    geracao: u64,
    pronto: bool,
    ja_ficou_pronto: bool,
    cod: Codificacao,
    sync: Sincronia,
    salvar_com_texto: bool,
    docs: HashMap<PathBuf, Doc>,
    /// Pedidos que chegaram enquanto o servidor iniciava.
    espera: Vec<Cmd>,
    pendentes: HashMap<i64, Retorno>,
    proximo_id: i64,
    quedas: u32,
    completar_atual: Option<i64>,
    progresso: Vec<(String, String)>,
    ultimo_estado: Option<Estado>,
    estado_enviado_em: Instant,
    cauda_erros: Arc<Mutex<VecDeque<String>>>,
    programa: String,
    /// `initializationOptions` desta partida (as da definição, com o que depende de onde o servidor está instalado).
    opcoes: Option<serde_json::Value>,
    /// As respostas ao `workspace/configuration`.
    camadas: Option<crate::configuracao::Camadas>,
}

impl Ator {
    pub(crate) fn novo(def: Definicao, chave: Chave, tx: Sender<Entrada>, eventos: UnboundedSender<Evento>, caps: Arc<Mutex<Capacidades>>, camadas: Option<crate::configuracao::Camadas>) -> Self {
        let programa = def.nome.clone();
        Ator {
            def,
            chave,
            tx,
            eventos,
            caps,
            proc: None,
            geracao: 0,
            pronto: false,
            ja_ficou_pronto: false,
            cod: Codificacao::Utf16,
            sync: Sincronia::Inteira,
            salvar_com_texto: false,
            opcoes: None,
            docs: HashMap::new(),
            espera: Vec::new(),
            pendentes: HashMap::new(),
            proximo_id: 1,
            quedas: 0,
            completar_atual: None,
            progresso: Vec::new(),
            ultimo_estado: None,
            estado_enviado_em: Instant::now() - INTERVALO_PROGRESSO,
            cauda_erros: Arc::new(Mutex::new(VecDeque::new())),
            programa,
            camadas,
        }
    }

    pub(crate) fn rodar(mut self, rx: Receiver<Entrada>) {
        self.iniciar();
        while let Ok(e) = rx.recv() {
            match e {
                Entrada::Cmd(Cmd::Encerrar) => break,
                Entrada::Cmd(c) => self.comando(c),
                Entrada::Msg(g, m) if g == self.geracao => self.mensagem(m),
                Entrada::Fim(g) if g == self.geracao => self.caiu(),
                _ => {}
            }
        }
        self.encerrar(&rx);
    }

    // ------------------------------------------------------------ estado para a interface

    fn estado(&mut self, e: Estado) {
        if self.ultimo_estado.as_ref() == Some(&e) {
            return;
        }
        // o progresso muda o tempo todo: no máximo um a cada INTERVALO_PROGRESSO (a troca de estado vai sempre)
        let so_progresso = matches!((&self.ultimo_estado, &e), (Some(Estado::Trabalhando(_)), Estado::Trabalhando(_)));
        if so_progresso && self.estado_enviado_em.elapsed() < INTERVALO_PROGRESSO {
            return;
        }
        self.estado_enviado_em = Instant::now();
        self.ultimo_estado = Some(e.clone());
        let _ = self.eventos.unbounded_send(Evento::Estado { chave: self.chave.clone(), programa: self.programa.clone(), estado: e });
    }

    fn ultima_linha_de_erro(&self) -> Option<String> {
        let c = self.cauda_erros.lock().ok()?;
        c.iter().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim().chars().take(160).collect())
    }

    // ------------------------------------------------------------ processo

    fn iniciar(&mut self) {
        self.geracao += 1;
        self.pronto = false;
        let achado = self.def.comandos.iter().find_map(|c| localizar(c).map(|l| (l, c[0].clone())));
        let Some((lanc, nome)) = achado else {
            let nomes: Vec<&str> = self.def.comandos.iter().filter_map(|c| c.first().map(String::as_str)).collect();
            let msg = if nomes.len() == 1 { trf!("{programa} não encontrado", programa = nomes[0]) } else { trf!("nenhum servidor de {linguagem} encontrado ({programas})", linguagem = self.def.nome, programas = nomes.join(", ")) };
            self.estado(Estado::Indisponivel(msg));
            return;
        };
        // o nome curto ("rust-analyzer"), mesmo se o comando for um caminho
        self.programa = std::path::Path::new(&nome).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(nome);
        self.estado(Estado::Iniciando);
        self.opcoes = crate::servidores::opcoes_de_inicio(&self.def, &lanc, &self.chave.raiz);
        let mut cmd = Command::new(&lanc.programa);
        cmd.args(&lanc.args).current_dir(&self.chave.raiz).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        sessoes::sem_janela(&mut cmd);
        let mut filho = match cmd.spawn() {
            Ok(f) => f,
            Err(e) => {
                self.estado(Estado::Indisponivel(trf!("{programa} não abriu: {e}", programa = self.programa, e)));
                return;
            }
        };
        let job = crate::job::prender(&filho);
        let (Some(entrada), Some(mut saida), Some(erros)) = (filho.stdin.take(), filho.stdout.take(), filho.stderr.take()) else {
            let _ = filho.kill();
            let _ = filho.wait();
            return;
        };
        let (tx, g) = (self.tx.clone(), self.geracao);
        let nome = self.programa.clone();
        let _ = std::thread::Builder::new().name(format!("lsp-saida-{nome}")).spawn(move || {
            let mut leitor = Leitor::default();
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = match saida.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                leitor.empurrar(&buf[..n]);
                loop {
                    match leitor.proxima() {
                        Ok(Some(corpo)) => match Mensagem::ler(&corpo) {
                            Some(m) => {
                                if tx.send(Entrada::Msg(g, m)).is_err() {
                                    return;
                                }
                            }
                            None => log::debug!("lsp {nome}: mensagem ilegível"),
                        },
                        Ok(None) => break,
                        Err(e) => log::debug!("lsp {nome}: {e:?}"),
                    }
                }
            }
            let _ = tx.send(Entrada::Fim(g));
        });
        let cauda = self.cauda_erros.clone();
        let nome = self.programa.clone();
        let _ = std::thread::Builder::new().name(format!("lsp-erros-{nome}")).spawn(move || {
            for linha in std::io::BufReader::new(erros).lines() {
                let Ok(linha) = linha else { break };
                log::debug!("lsp {nome}: {linha}");
                if let Ok(mut c) = cauda.lock() {
                    c.push_back(linha);
                    if c.len() > 40 {
                        c.pop_front();
                    }
                }
            }
        });
        self.proc = Some(Processo { filho, entrada, _job: job });
        let raiz_uri = crate::uri::caminho_para_uri(&self.chave.raiz);
        let nome_pasta = self.chave.raiz.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let params = json!({
            "processId": std::process::id(),
            "clientInfo": { "name": "Office", "version": env!("CARGO_PKG_VERSION") },
            "locale": "pt-br",
            "rootPath": crate::uri::sem_prefixo_longo(&self.chave.raiz),
            "rootUri": raiz_uri,
            "workspaceFolders": raiz_uri.as_ref().map(|u| json!([{ "uri": u, "name": nome_pasta }])),
            "initializationOptions": self.opcoes,
            "capabilities": capacidades_do_cliente(),
        });
        self.requisitar("initialize", params, Box::new(|ator, r| ator.inicializado(r)));
    }

    fn inicializado(&mut self, r: Result<Value, ErroResposta>) {
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                self.estado(Estado::Indisponivel(trf!("{programa} não iniciou: {e}", programa = self.programa, e = e.mensagem)));
                self.parar_processo();
                return;
            }
        };
        let caps = v.get("capabilities").cloned().unwrap_or(Value::Null);
        self.cod = Codificacao::de_lsp(caps.get("positionEncoding").and_then(Value::as_str).map(|s| lsp_types::PositionEncodingKind::from(s.to_string())).as_ref());
        let sync = caps.get("textDocumentSync");
        let tipo = sync.and_then(|s| s.as_i64().or_else(|| s.get("change").and_then(Value::as_i64))).unwrap_or(0);
        self.sync = match tipo {
            1 => Sincronia::Inteira,
            2 => Sincronia::Incremental,
            _ => Sincronia::Nenhuma,
        };
        self.salvar_com_texto = sync.and_then(|s| s.get("save")).and_then(|s| s.get("includeText")).and_then(Value::as_bool).unwrap_or(false);
        let tem = |k: &str| caps.get(k).is_some_and(|v| !v.is_null() && v.as_bool() != Some(false));
        let novas = Capacidades {
            gatilhos: caps
                .get("completionProvider")
                .and_then(|c| c.get("triggerCharacters"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            completar: tem("completionProvider"),
            hover: tem("hoverProvider"),
            definicao: tem("definitionProvider"),
            acoes: tem("codeActionProvider"),
            resolver: caps.get("completionProvider").and_then(|c| c.get("resolveProvider")).and_then(Value::as_bool).unwrap_or(false),
            renomear: tem("renameProvider"),
            preparar_renomear: caps.get("renameProvider").and_then(|r| r.get("prepareProvider")).and_then(Value::as_bool).unwrap_or(false),
            comandos: caps
                .get("executeCommandProvider")
                .and_then(|c| c.get("commands"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            semantico: caps.get("semanticTokensProvider").and_then(Legenda::do_servidor),
            formatar: tem("documentFormattingProvider"),
            simbolos: tem("documentSymbolProvider"),
            assinatura: tem("signatureHelpProvider"),
            gatilhos_assinatura: ["triggerCharacters", "retriggerCharacters"]
                .iter()
                .flat_map(|k| caps.get("signatureHelpProvider").and_then(|c| c.get(*k)).and_then(Value::as_array).cloned().unwrap_or_default())
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect(),
        };
        if let Ok(mut c) = self.caps.lock() {
            *c = novas;
        }
        self.notificar("initialized", json!({}));
        self.pronto = true;
        self.ja_ficou_pronto = true;
        self.estado(Estado::Pronto);
        let caminhos: Vec<PathBuf> = self.docs.keys().cloned().collect();
        for c in caminhos {
            self.did_open(&c);
        }
        for c in std::mem::take(&mut self.espera) {
            self.comando(c);
        }
    }

    /// A saída do processo fechou sem pedirmos: reabre (com limite) ou desiste.
    fn caiu(&mut self) {
        self.parar_processo();
        let motivo = self.ultima_linha_de_erro();
        if !self.ja_ficou_pronto {
            let m = motivo.map(|m| format!(": {m}")).unwrap_or_default();
            self.estado(Estado::Indisponivel(trf!("{programa} não iniciou{m}", programa = self.programa, m)));
            return;
        }
        self.quedas += 1;
        if self.quedas > MAX_QUEDAS {
            let m = motivo.map(|m| format!(": {m}")).unwrap_or_default();
            self.estado(Estado::Indisponivel(trf!("{programa} parou de responder{m}", programa = self.programa, m)));
            return;
        }
        log::warn!("lsp {}: caiu ({}), reabrindo", self.programa, motivo.unwrap_or_default());
        std::thread::sleep(Duration::from_millis(500 * self.quedas as u64));
        self.iniciar();
    }

    /// Larga o processo atual: os pedidos sem resposta falham (o canal de cada um fecha).
    fn parar_processo(&mut self) {
        self.pronto = false;
        self.pendentes.clear();
        self.espera.retain(|c| !matches!(c, Cmd::Pedido { .. }));
        self.completar_atual = None;
        self.progresso.clear();
        // o processo novo não conhece os resultIds deste
        for d in self.docs.values_mut() {
            d.sem_anterior = None;
            d.sem_pedido = None;
        }
        if let Some(mut p) = self.proc.take() {
            drop(p.entrada);
            // o processo é o nosso filho: encerrado pelo handle dele (o PID que abrimos), nunca por nome
            let _ = p.filho.kill();
            let _ = p.filho.wait();
        }
    }

    /// `shutdown`, `exit` e a espera; se não sair, encerra o processo (e, no Windows, o job leva o que ele abriu).
    fn encerrar(&mut self, rx: &Receiver<Entrada>) {
        let Some(_) = self.proc.as_ref() else { return };
        if self.pronto {
            let (tx, ok) = std::sync::mpsc::channel();
            self.requisitar("shutdown", Value::Null, Box::new(move |_, _| {
                let _ = tx.send(());
            }));
            let prazo = Instant::now() + ESPERA_FECHAR;
            loop {
                let falta = prazo.saturating_duration_since(Instant::now());
                if falta.is_zero() || ok.try_recv().is_ok() {
                    break;
                }
                match rx.recv_timeout(falta) {
                    Ok(Entrada::Msg(g, m)) if g == self.geracao => self.mensagem(m),
                    Ok(Entrada::Fim(g)) if g == self.geracao => break,
                    Ok(_) => {}
                    Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            self.notificar("exit", Value::Null);
        }
        let Some(mut p) = self.proc.take() else { return };
        drop(p.entrada);
        let prazo = Instant::now() + ESPERA_FECHAR;
        while Instant::now() < prazo {
            if matches!(p.filho.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if !matches!(p.filho.try_wait(), Ok(Some(_))) {
            let _ = p.filho.kill();
            let _ = p.filho.wait();
        }
        self.pronto = false;
        self.estado(Estado::Parado);
    }

    // ------------------------------------------------------------ escrita

    fn escrever(&mut self, m: Mensagem) {
        let Some(p) = self.proc.as_mut() else { return };
        // erro de escrita: o processo saiu; o leitor avisa com o Fim
        let _ = p.entrada.write_all(&enquadrar(&m.para_json())).and_then(|_| p.entrada.flush());
    }

    fn notificar(&mut self, metodo: &str, params: Value) {
        self.escrever(Mensagem::Notificacao { metodo: metodo.into(), params });
    }

    fn requisitar(&mut self, metodo: &str, params: Value, retorno: Retorno) -> i64 {
        let id = self.proximo_id;
        self.proximo_id += 1;
        self.pendentes.insert(id, retorno);
        self.escrever(Mensagem::Requisicao { id: json!(id), metodo: metodo.into(), params });
        id
    }

    /// Desiste de uma requisição: a resposta, se vier, é ignorada (quem esperava recebe o canal fechado).
    fn cancelar(&mut self, id: i64) {
        if self.pendentes.remove(&id).is_some() {
            self.notificar("$/cancelRequest", json!({ "id": id }));
        }
    }

    fn did_open(&mut self, caminho: &PathBuf) {
        let Some(d) = self.docs.get(caminho) else { return };
        let p = json!({ "textDocument": { "uri": d.uri, "languageId": d.linguagem, "version": d.versao, "text": d.texto.como_str() } });
        self.notificar("textDocument/didOpen", p);
    }

    // ------------------------------------------------------------ comandos do app

    fn comando(&mut self, c: Cmd) {
        match c {
            Cmd::Abrir { caminho, uri, linguagem, texto } => {
                if let Some(d) = self.docs.get_mut(&caminho) {
                    d.abertos += 1;
                    self.comando(Cmd::Mudar { caminho, texto });
                    return;
                }
                self.docs.insert(caminho.clone(), Doc { uri, linguagem, versao: 0, texto: Texto::novo(texto), abertos: 1, diags: Vec::new(), sem_anterior: None, sem_pedido: None });
                if self.pronto {
                    self.did_open(&caminho);
                }
            }
            Cmd::Mudar { caminho, texto } => {
                let (pronto, sync, cod) = (self.pronto, self.sync, self.cod);
                let Some(d) = self.docs.get_mut(&caminho) else { return };
                let mudancas = match sync {
                    _ if !pronto => None,
                    Sincronia::Nenhuma => None,
                    Sincronia::Inteira => (d.texto.como_str() != texto).then(|| json!([{ "text": texto }])),
                    Sincronia::Incremental => diferenca(&d.texto, &texto, cod).map(|(faixa, t)| json!([{ "range": faixa, "text": t }])),
                };
                d.texto = Texto::novo(texto);
                if let Some(m) = mudancas {
                    d.versao += 1;
                    let p = json!({ "textDocument": { "uri": d.uri, "version": d.versao }, "contentChanges": m });
                    self.notificar("textDocument/didChange", p);
                } else if !pronto {
                    // antes de iniciar, o didOpen do fim do initialize leva o texto novo
                    d.versao += 1;
                }
            }
            Cmd::Salvo { caminho } => {
                let Some(d) = self.docs.get(&caminho) else { return };
                if self.pronto {
                    let mut p = json!({ "textDocument": { "uri": d.uri } });
                    if self.salvar_com_texto {
                        p["text"] = json!(d.texto.como_str());
                    }
                    self.notificar("textDocument/didSave", p);
                }
            }
            Cmd::Fechar { caminho } => {
                let Some(d) = self.docs.get_mut(&caminho) else { return };
                d.abertos = d.abertos.saturating_sub(1);
                if d.abertos > 0 {
                    return;
                }
                let uri = d.uri.clone();
                self.docs.remove(&caminho);
                if self.pronto {
                    self.notificar("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
                }
                // a interface limpa o que mostrava deste arquivo
                let _ = self.eventos.unbounded_send(Evento::Diagnosticos { arquivo: caminho, diagnosticos: Vec::new() });
            }
            c @ Cmd::Pedido { .. } if !self.pronto => {
                // iniciando: espera; indisponível: o pedido cai (o canal da resposta fecha)
                if self.proc.is_some() {
                    self.espera.push(c);
                }
            }
            Cmd::Pedido { caminho, pedido } => self.pedido(caminho, pedido),
            Cmd::RespostaEdicao { id, geracao, aplicada, motivo } => {
                if geracao == self.geracao && self.proc.is_some() {
                    let mut r = json!({ "applied": aplicada });
                    if let Some(m) = motivo.filter(|_| !aplicada) {
                        r["failureReason"] = json!(m);
                    }
                    self.escrever(Mensagem::Resposta { id, resultado: Ok(r) });
                }
            }
            Cmd::Arquivos(v) => {
                if self.pronto {
                    let changes: Vec<Value> = v.iter().map(|(u, t)| json!({ "uri": u, "type": *t as u8 })).collect();
                    self.notificar("workspace/didChangeWatchedFiles", json!({ "changes": changes }));
                }
            }
            Cmd::Configuracao => {
                if self.pronto {
                    self.notificar("workspace/didChangeConfiguration", json!({ "settings": null }));
                }
            }
            Cmd::Encerrar => {}
        }
    }

    fn pedido(&mut self, caminho: PathBuf, p: Pedido) {
        let cod = self.cod;
        let Some(d) = self.docs.get(&caminho) else { return };
        let doc = json!({ "uri": d.uri });
        // as posições do pedido, já na codificação do servidor (antes de pegar o ator emprestado para escrever)
        let (pos_srv, faixa_srv) = match &p {
            Pedido::Completar { pos, .. }
            | Pedido::Hover { pos, .. }
            | Pedido::Definicao { pos, .. }
            | Pedido::PrepararRenomear { pos, .. }
            | Pedido::Renomear { pos, .. }
            | Pedido::Assinatura { pos, .. } => (d.texto.converter(*pos, Codificacao::Utf32, cod), None),
            Pedido::Acoes { faixa, .. } => (Position::default(), Some(d.texto.converter_faixa(*faixa, Codificacao::Utf32, cod))),
            Pedido::Executar { .. } | Pedido::Resolver { .. } | Pedido::Semantico { .. } | Pedido::Formatar { .. } | Pedido::Simbolos { .. } => (Position::default(), None),
        };
        let diags_da_faixa: Vec<Diagnostic> = match faixa_srv {
            Some(f) => d.diags.iter().filter(|x| !(pos_menor(x.range.end, f.start) || pos_menor(f.end, x.range.start))).cloned().collect(),
            None => Vec::new(),
        };
        match p {
            Pedido::Completar { gatilho, resp, .. } => {
                // a lista anterior já não serve: cancela no servidor
                if let Some(id) = self.completar_atual.take() {
                    self.cancelar(id);
                }
                let contexto = match gatilho {
                    Some(c) => json!({ "triggerKind": 2, "triggerCharacter": c }),
                    None => json!({ "triggerKind": 1 }),
                };
                let params = json!({ "textDocument": doc, "position": pos_srv, "context": contexto });
                let c2 = caminho.clone();
                let id = self.requisitar(
                    "textDocument/completion",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let mut lista: CompletionResponse = serde_json::from_value::<Option<CompletionResponse>>(v).ok().flatten().unwrap_or(CompletionResponse::Array(Vec::new()));
                            if let Some(d) = ator.docs.get(&c2) {
                                let itens = match &mut lista {
                                    CompletionResponse::Array(v) => v,
                                    CompletionResponse::List(l) => &mut l.items,
                                };
                                for it in itens.iter_mut() {
                                    converter_item(&d.texto, it, ator.cod, Codificacao::Utf32);
                                }
                            }
                            lista
                        });
                        let _ = resp.send(r);
                    }),
                );
                self.completar_atual = Some(id);
            }
            Pedido::Hover { resp, .. } => {
                let params = json!({ "textDocument": doc, "position": pos_srv });
                self.requisitar(
                    "textDocument/hover",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let mut h: Option<Hover> = serde_json::from_value(v).ok().flatten();
                            if let (Some(h), Some(d)) = (h.as_mut(), ator.docs.get(&caminho)) {
                                h.range = h.range.map(|r| d.texto.converter_faixa(r, ator.cod, Codificacao::Utf32));
                            }
                            h
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
            Pedido::Definicao { resp, .. } => {
                let params = json!({ "textDocument": doc, "position": pos_srv });
                self.requisitar(
                    "textDocument/definition",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let resp: Option<GotoDefinitionResponse> = serde_json::from_value(v).ok().flatten();
                            let links: Vec<LocationLink> = match resp {
                                None => Vec::new(),
                                Some(GotoDefinitionResponse::Scalar(l)) => vec![para_link(l)],
                                Some(GotoDefinitionResponse::Array(v)) => v.into_iter().map(para_link).collect(),
                                Some(GotoDefinitionResponse::Link(v)) => v,
                            };
                            links.into_iter().map(|l| ator.converter_link(&caminho, l)).collect()
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
            Pedido::Acoes { resp, .. } => {
                let params = json!({ "textDocument": doc, "range": faixa_srv, "context": { "diagnostics": diags_da_faixa, "triggerKind": 1 } });
                self.requisitar(
                    "textDocument/codeAction",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let lista: Vec<CodeActionOrCommand> = serde_json::from_value::<Option<Vec<CodeActionOrCommand>>>(v).ok().flatten().unwrap_or_default();
                            lista
                                .into_iter()
                                .map(|a| match a {
                                    CodeActionOrCommand::CodeAction(mut a) => {
                                        if let Some(e) = a.edit.as_mut() {
                                            ator.converter_edicao(e);
                                        }
                                        a
                                    }
                                    CodeActionOrCommand::Command(c) => CodeAction { title: c.title.clone(), command: Some(c), ..Default::default() },
                                })
                                .collect()
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
            Pedido::Executar { comando, resp } => {
                let params = json!({ "command": comando.command, "arguments": comando.arguments });
                self.requisitar("workspace/executeCommand", params, Box::new(move |_, r| drop(resp.send(r.map(|_| ()).map_err(|e| e.mensagem)))));
            }
            Pedido::Resolver { mut item, resp } => {
                converter_item(&d.texto, &mut item, Codificacao::Utf32, cod);
                let params = serde_json::to_value(&item).unwrap_or(Value::Null);
                self.requisitar(
                    "completionItem/resolve",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).and_then(|v| {
                            let mut it: CompletionItem = serde_json::from_value(v).map_err(|e| e.to_string())?;
                            if let Some(d) = ator.docs.get(&caminho) {
                                converter_item(&d.texto, &mut it, ator.cod, Codificacao::Utf32);
                            }
                            Ok(it)
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
            Pedido::PrepararRenomear { resp, .. } => {
                let params = json!({ "textDocument": doc, "position": pos_srv });
                self.requisitar(
                    "textDocument/prepareRename",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let conv = |f: Range| ator.docs.get(&caminho).map(|d| d.texto.converter_faixa(f, ator.cod, Codificacao::Utf32)).unwrap_or(f);
                            if v.is_null() {
                                return Renomeavel::Nao;
                            }
                            // Range | { range, placeholder } | { defaultBehavior }
                            if let Ok(f) = serde_json::from_value::<Range>(v.clone()) {
                                return Renomeavel::Sim { faixa: Some(conv(f)), nome: None };
                            }
                            let faixa = v.get("range").and_then(|f| serde_json::from_value::<Range>(f.clone()).ok()).map(conv);
                            let nome = v.get("placeholder").and_then(Value::as_str).map(str::to_string);
                            Renomeavel::Sim { faixa, nome }
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
            Pedido::Renomear { nome, resp, .. } => {
                let params = json!({ "textDocument": doc, "position": pos_srv, "newName": nome });
                self.requisitar(
                    "textDocument/rename",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let mut e: Option<WorkspaceEdit> = serde_json::from_value(v).ok().flatten();
                            if let Some(e) = e.as_mut() {
                                ator.converter_edicao(e);
                            }
                            e
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
            Pedido::Semantico { resp } => self.pedir_semantico(caminho, resp, true),
            Pedido::Formatar { opcoes, resp } => {
                let params = json!({ "textDocument": doc, "options": opcoes });
                self.requisitar(
                    "textDocument/formatting",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let mut edits: Vec<TextEdit> = serde_json::from_value::<Option<Vec<TextEdit>>>(v).ok().flatten().unwrap_or_default();
                            if let Some(d) = ator.docs.get(&caminho) {
                                for e in &mut edits {
                                    e.range = d.texto.converter_faixa(e.range, ator.cod, Codificacao::Utf32);
                                }
                            }
                            edits
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
            Pedido::Simbolos { resp } => {
                let params = json!({ "textDocument": doc });
                self.requisitar(
                    "textDocument/documentSymbol",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let mut lista = simbolos_da_resposta(serde_json::from_value::<Option<DocumentSymbolResponse>>(v).ok().flatten());
                            if let Some(d) = ator.docs.get(&caminho) {
                                converter_simbolos(&mut lista, &d.texto, ator.cod);
                            }
                            lista
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
            Pedido::Assinatura { gatilho, resp, .. } => {
                let contexto = match gatilho {
                    Some(c) => json!({ "triggerKind": 2, "triggerCharacter": c, "isRetrigger": false }),
                    None => json!({ "triggerKind": 1, "isRetrigger": false }),
                };
                let params = json!({ "textDocument": doc, "position": pos_srv, "context": contexto });
                self.requisitar(
                    "textDocument/signatureHelp",
                    params,
                    Box::new(move |ator, r| {
                        let r = r.map_err(|e| e.mensagem).map(|v| {
                            let mut a: Option<SignatureHelp> = serde_json::from_value(v).ok().flatten();
                            if let Some(a) = a.as_mut() {
                                converter_assinatura(a, ator.cod);
                            }
                            a
                        });
                        let _ = resp.send(r);
                    }),
                );
            }
        }
    }

    // ------------------------------------------------------------ realce semântico

    /// Pede o realce semântico do documento: por diferença sobre a resposta anterior, se o servidor aceita e há uma
    /// (`delta`: pode tentar), senão inteiro (ou, se ele só atende faixas, a faixa do texto todo). Cancela o pedido
    /// anterior ainda em voo.
    fn pedir_semantico(&mut self, caminho: PathBuf, resp: Resposta<Option<Semanticos>>, delta: bool) {
        let Some(leg) = self.caps.lock().ok().and_then(|c| c.semantico.clone()) else {
            let _ = resp.send(Ok(None));
            return;
        };
        let Some(d) = self.docs.get_mut(&caminho) else { return };
        let anterior = d.sem_pedido.take();
        let doc = json!({ "uri": d.uri });
        let base = d.sem_anterior.as_ref().filter(|_| delta && leg.delta).map(|(id, _)| id.clone());
        let usou_delta = base.is_some();
        let (metodo, params) = match base {
            Some(id) => ("textDocument/semanticTokens/full/delta", json!({ "textDocument": doc, "previousResultId": id })),
            None if leg.inteiro => ("textDocument/semanticTokens/full", json!({ "textDocument": doc })),
            None => {
                let fim = Position::new(d.texto.linhas() as u32, 0);
                ("textDocument/semanticTokens/range", json!({ "textDocument": doc, "range": Range::new(Position::new(0, 0), fim) }))
            }
        };
        let versao = d.versao;
        if let Some(id) = anterior {
            self.cancelar(id);
        }
        let c2 = caminho.clone();
        let id = self.requisitar(metodo, params, Box::new(move |ator, r| ator.semantico_chegou(c2, r, versao, usou_delta, leg, resp)));
        if let Some(d) = self.docs.get_mut(&caminho) {
            d.sem_pedido = Some(id);
        }
    }

    fn semantico_chegou(&mut self, caminho: PathBuf, r: Result<Value, ErroResposta>, versao: i32, usou_delta: bool, leg: Legenda, resp: Resposta<Option<Semanticos>>) {
        let cod = self.cod;
        let Some(d) = self.docs.get_mut(&caminho) else { return };
        d.sem_pedido = None;
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                d.sem_anterior = None;
                if usou_delta {
                    // o servidor não quis a diferença (esqueceu o resultId): pede inteiro
                    self.pedir_semantico(caminho, resp, false);
                } else {
                    let _ = resp.send(Err(e.mensagem));
                }
                return;
            }
        };
        let dados = match semantico::ler_resposta(&v) {
            semantico::Resposta::Inteira { id, dados } => Some((id, dados)),
            semantico::Resposta::Delta { id, trocas } => d.sem_anterior.take().and_then(|(_, ant)| semantico::aplicar_delta(&ant, trocas)).map(|n| (id, n)),
            semantico::Resposta::Nada => Some((None, Vec::new())),
        };
        let Some((id, dados)) = dados else {
            // diferença que não cabe na resposta anterior: pede inteiro
            d.sem_anterior = None;
            self.pedir_semantico(caminho, resp, false);
            return;
        };
        // o texto mudou depois do pedido: as colunas não valem mais neste texto (a próxima resposta traz as certas)
        let tokens = (d.versao == versao).then(|| semantico::decodificar(&dados, &d.texto, cod));
        d.sem_anterior = id.map(|id| (id, dados));
        let _ = resp.send(match tokens {
            Some(tokens) => Ok(Some(Semanticos { legenda: leg, linguagem: d.linguagem.clone(), tokens })),
            None => Err(tr!("o texto mudou antes da resposta").into()),
        });
    }

    // ------------------------------------------------------------ conversões de colunas

    /// O texto de um arquivo para converter colunas: o do documento aberto ou o do disco.
    fn texto_de(&self, uri: &Uri) -> Option<Texto> {
        let c = normalizar(&uri_para_caminho(uri)?);
        if let Some(d) = self.docs.get(&c) {
            return Some(d.texto.clone());
        }
        if std::fs::metadata(&c).ok()?.len() > MAIOR_ARQUIVO_LIDO {
            return None;
        }
        Some(Texto::novo(String::from_utf8_lossy(&std::fs::read(&c).ok()?).into_owned()))
    }

    fn converter_link(&self, origem: &PathBuf, mut l: LocationLink) -> LocationLink {
        if self.cod == Codificacao::Utf32 {
            return l;
        }
        if let (Some(r), Some(d)) = (l.origin_selection_range, self.docs.get(origem)) {
            l.origin_selection_range = Some(d.texto.converter_faixa(r, self.cod, Codificacao::Utf32));
        }
        if let Some(t) = self.texto_de(&l.target_uri) {
            l.target_range = t.converter_faixa(l.target_range, self.cod, Codificacao::Utf32);
            l.target_selection_range = t.converter_faixa(l.target_selection_range, self.cod, Codificacao::Utf32);
        }
        l
    }

    fn converter_edicao(&self, e: &mut WorkspaceEdit) {
        if self.cod == Codificacao::Utf32 {
            return;
        }
        let conv = |uri: &Uri, edits: &mut [TextEdit]| {
            if let Some(t) = self.texto_de(uri) {
                for e in edits {
                    e.range = t.converter_faixa(e.range, self.cod, Codificacao::Utf32);
                }
            }
        };
        if let Some(ch) = e.changes.as_mut() {
            for (uri, edits) in ch.iter_mut() {
                conv(uri, edits);
            }
        }
        let conv_doc = |de: &mut lsp_types::TextDocumentEdit| {
            if let Some(t) = self.texto_de(&de.text_document.uri) {
                for e in de.edits.iter_mut() {
                    let r = match e {
                        OneOf::Left(e) => &mut e.range,
                        OneOf::Right(e) => &mut e.text_edit.range,
                    };
                    *r = t.converter_faixa(*r, self.cod, Codificacao::Utf32);
                }
            }
        };
        match e.document_changes.as_mut() {
            Some(DocumentChanges::Edits(v)) => v.iter_mut().for_each(conv_doc),
            // um arquivo criado no meio da lista ainda não existe: fica sem conversão (vazio, coluna 0 é coluna 0)
            Some(DocumentChanges::Operations(v)) => v
                .iter_mut()
                .filter_map(|op| match op {
                    DocumentChangeOperation::Edit(de) => Some(de),
                    DocumentChangeOperation::Op(_) => None,
                })
                .for_each(conv_doc),
            None => {}
        }
    }

    // ------------------------------------------------------------ mensagens do servidor

    fn mensagem(&mut self, m: Mensagem) {
        match m {
            Mensagem::Resposta { id, resultado } => {
                let Some(id) = id.as_i64() else { return };
                if self.completar_atual == Some(id) {
                    self.completar_atual = None;
                }
                if let Some(r) = self.pendentes.remove(&id) {
                    r(self, resultado);
                }
            }
            Mensagem::Requisicao { id, metodo, params } => {
                let resultado = match metodo.as_str() {
                    // as seções pedidas, montadas do settings.json do VS Code e das escolhas do app (as que ninguém
                    // define vão nulas: o servidor fica com o padrão dele)
                    "workspace/configuration" => {
                        let camadas = self.camadas.as_ref().map(|c| c(&self.chave.raiz)).unwrap_or_default();
                        Ok(crate::configuracao::resposta(&camadas, &params))
                    }
                    "workspace/workspaceFolders" => {
                        let nome = self.chave.raiz.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        Ok(json!([{ "uri": crate::uri::caminho_para_uri(&self.chave.raiz), "name": nome }]))
                    }
                    "client/registerCapability" | "client/unregisterCapability" | "window/workDoneProgress/create" | "window/showMessageRequest" => Ok(Value::Null),
                    // o realce semântico de todos os arquivos deste servidor ficou velho: o app pede de novo
                    "workspace/semanticTokens/refresh" => {
                        let _ = self.eventos.unbounded_send(Evento::SemanticoMudou { chave: self.chave.clone() });
                        Ok(Value::Null)
                    }
                    // edições pedidas pelo servidor (depois de um comando): o app aplica e responde depois
                    "workspace/applyEdit" => {
                        let rotulo = params.get("label").and_then(Value::as_str).map(str::to_string);
                        match params.get("edit").and_then(|e| serde_json::from_value::<WorkspaceEdit>(e.clone()).ok()) {
                            Some(mut edicao) => {
                                self.converter_edicao(&mut edicao);
                                let resposta = RespostaEdicao::nova(self.tx.clone(), id.clone(), self.geracao);
                                // canal fechado: o evento cai e a resposta (soltada) diz que não aplicou
                                let _ = self.eventos.unbounded_send(Evento::AplicarEdicao { chave: self.chave.clone(), rotulo, edicao, resposta });
                                return;
                            }
                            None => Ok(json!({ "applied": false, "failureReason": "edição ilegível" })),
                        }
                    }
                    _ => Err(ErroResposta { codigo: METODO_NAO_ENCONTRADO, mensagem: format!("não suportado: {metodo}") }),
                };
                self.escrever(Mensagem::Resposta { id, resultado });
            }
            Mensagem::Notificacao { metodo, params } => match metodo.as_str() {
                "textDocument/publishDiagnostics" => self.diagnosticos(params),
                "$/progress" => self.progresso(params),
                "window/logMessage" | "window/showMessage" => {
                    let texto = params.get("message").and_then(Value::as_str).unwrap_or("");
                    log::info!("lsp {}: {texto}", self.programa);
                }
                _ => {}
            },
        }
    }

    fn diagnosticos(&mut self, params: Value) {
        let Some(uri) = params.get("uri").and_then(|u| serde_json::from_value::<Uri>(u.clone()).ok()) else { return };
        let Some(caminho) = uri_para_caminho(&uri).map(|c| normalizar(&c)) else { return };
        let diags: Vec<Diagnostic> = params.get("diagnostics").and_then(|d| serde_json::from_value(d.clone()).ok()).unwrap_or_default();
        let cod = self.cod;
        let Some(d) = self.docs.get_mut(&caminho) else { return };
        let convertidos = diags
            .iter()
            .cloned()
            .map(|mut x| {
                x.range = d.texto.converter_faixa(x.range, cod, Codificacao::Utf32);
                x
            })
            .collect();
        d.diags = diags;
        let _ = self.eventos.unbounded_send(Evento::Diagnosticos { arquivo: caminho, diagnosticos: convertidos });
    }

    fn progresso(&mut self, params: Value) {
        let token = match params.get("token") {
            Some(Value::String(s)) => s.clone(),
            Some(t) => t.to_string(),
            None => return,
        };
        let v = params.get("value").cloned().unwrap_or(Value::Null);
        let tipo = v.get("kind").and_then(Value::as_str).unwrap_or("");
        let titulo_antigo = self.progresso.iter().find(|(t, _)| *t == token).map(|(_, x)| x.split(':').next().unwrap_or("").to_string());
        match tipo {
            "begin" | "report" => {
                let titulo = v.get("title").and_then(Value::as_str).map(str::to_string).or(titulo_antigo).unwrap_or_default();
                let mut texto = titulo;
                if let Some(m) = v.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()) {
                    texto = if texto.is_empty() { m.to_string() } else { format!("{texto}: {m}") };
                }
                if let Some(p) = v.get("percentage").and_then(Value::as_u64) {
                    texto = format!("{texto} ({p}%)");
                }
                match self.progresso.iter_mut().find(|(t, _)| *t == token) {
                    Some(x) => x.1 = texto,
                    None => self.progresso.push((token, texto)),
                }
            }
            "end" => self.progresso.retain(|(t, _)| *t != token),
            _ => return,
        }
        let e = match self.progresso.last() {
            Some((_, t)) => Estado::Trabalhando(t.chars().take(80).collect()),
            None => Estado::Pronto,
        };
        // o fim do trabalho não pode ficar preso no intervalo do progresso
        if e == Estado::Pronto {
            self.estado_enviado_em = Instant::now() - INTERVALO_PROGRESSO;
        }
        self.estado(e);
    }
}

/// Converte as faixas de um item do autocompletar (a edição principal e as extras) entre codificações.
fn converter_item(t: &Texto, it: &mut CompletionItem, de: Codificacao, para: Codificacao) {
    if de == para {
        return;
    }
    match &mut it.text_edit {
        Some(CompletionTextEdit::Edit(e)) => e.range = t.converter_faixa(e.range, de, para),
        Some(CompletionTextEdit::InsertAndReplace(e)) => {
            e.insert = t.converter_faixa(e.insert, de, para);
            e.replace = t.converter_faixa(e.replace, de, para);
        }
        None => {}
    }
    for e in it.additional_text_edits.iter_mut().flatten() {
        e.range = t.converter_faixa(e.range, de, para);
    }
}

fn pos_menor(a: Position, b: Position) -> bool {
    (a.line, a.character) < (b.line, b.character)
}

fn para_link(l: lsp_types::Location) -> LocationLink {
    LocationLink { origin_selection_range: None, target_uri: l.uri, target_range: l.range, target_selection_range: l.range }
}

/// O que o cliente sabe fazer: posições em UTF-32 (a coluna do editor) se o servidor aceitar, senão UTF-16; snippets
/// no autocompletar (expandidos sem os campos: o cursor vai para o primeiro) e as edições extras resolvidas depois
/// (imports automáticos); markdown no hover; edições em vários arquivos (com criar, renomear e apagar arquivo),
/// aplicadas em ordem e paradas no primeiro erro; renomear com `prepareRename`; realce semântico (inteiro, por diferença
/// ou por faixa, relativo, um token por linha, sem sobreposição) com o pedido de atualizar vindo do servidor.
/// Os símbolos do arquivo como árvore (`DocumentSymbol`): a resposta plana (`SymbolInformation`, só com o lugar) vira
/// uma lista sem filhos.
fn simbolos_da_resposta(r: Option<DocumentSymbolResponse>) -> Vec<DocumentSymbol> {
    match r {
        None => Vec::new(),
        Some(DocumentSymbolResponse::Nested(v)) => v,
        #[allow(deprecated)]
        Some(DocumentSymbolResponse::Flat(v)) => v
            .into_iter()
            .map(|s| DocumentSymbol {
                name: s.name,
                detail: s.container_name,
                kind: s.kind,
                tags: s.tags,
                deprecated: None,
                range: s.location.range,
                selection_range: s.location.range,
                children: None,
            })
            .collect(),
    }
}

fn converter_simbolos(v: &mut [DocumentSymbol], t: &Texto, de: Codificacao) {
    if de == Codificacao::Utf32 {
        return;
    }
    for s in v {
        s.range = t.converter_faixa(s.range, de, Codificacao::Utf32);
        s.selection_range = t.converter_faixa(s.selection_range, de, Codificacao::Utf32);
        if let Some(f) = s.children.as_mut() {
            converter_simbolos(f, t, de);
        }
    }
}

/// Os parâmetros marcados por posição no rótulo (`labelOffsetSupport`) passam a contar caracteres.
fn converter_assinatura(a: &mut SignatureHelp, de: Codificacao) {
    if de == Codificacao::Utf32 {
        return;
    }
    for s in &mut a.signatures {
        let t = Texto::novo(s.label.clone());
        for p in s.parameters.iter_mut().flatten() {
            if let ParameterLabel::LabelOffsets([i, f]) = &mut p.label {
                *i = t.converter(Position::new(0, *i), de, Codificacao::Utf32).character;
                *f = t.converter(Position::new(0, *f), de, Codificacao::Utf32).character;
            }
        }
    }
}

fn capacidades_do_cliente() -> Value {
    json!({
        "general": { "positionEncodings": ["utf-32", "utf-16"] },
        "window": { "workDoneProgress": true, "showMessage": {} },
        "workspace": {
            "workspaceFolders": true,
            "configuration": true,
            "didChangeConfiguration": { "dynamicRegistration": false },
            "applyEdit": true,
            "workspaceEdit": {
                "documentChanges": true,
                "resourceOperations": ["create", "rename", "delete"],
                "failureHandling": "abort",
                "normalizesLineEndings": true
            },
            "executeCommand": { "dynamicRegistration": false },
            "semanticTokens": { "refreshSupport": true }
        },
        "textDocument": {
            "synchronization": { "dynamicRegistration": false, "didSave": true, "willSave": false, "willSaveWaitUntil": false },
            "completion": {
                "contextSupport": true,
                "completionItem": {
                    "snippetSupport": true,
                    "resolveSupport": { "properties": ["additionalTextEdits", "command"] },
                    "documentationFormat": ["markdown", "plaintext"],
                    "deprecatedSupport": true,
                    "insertReplaceSupport": false,
                    "labelDetailsSupport": true
                }
            },
            "hover": { "contentFormat": ["markdown", "plaintext"] },
            "definition": { "linkSupport": true },
            "rename": { "prepareSupport": true },
            "formatting": { "dynamicRegistration": false },
            "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
            "signatureHelp": {
                "contextSupport": true,
                "signatureInformation": { "documentationFormat": ["markdown", "plaintext"], "parameterInformation": { "labelOffsetSupport": true }, "activeParameterSupport": true }
            },
            "publishDiagnostics": { "relatedInformation": false, "versionSupport": false },
            "codeAction": {
                "codeActionLiteralSupport": {
                    "codeActionKind": { "valueSet": ["", "quickfix", "refactor", "refactor.extract", "refactor.inline", "refactor.rewrite", "source", "source.organizeImports"] }
                }
            },
            "semanticTokens": {
                "dynamicRegistration": false,
                "requests": { "range": true, "full": { "delta": true } },
                "tokenTypes": semantico::TIPOS_PADRAO,
                "tokenModifiers": semantico::MODIFICADORES_PADRAO,
                "formats": ["relative"],
                "overlappingTokenSupport": false,
                "multilineTokenSupport": false,
                "serverCancelSupport": true,
                "augmentsSyntaxTokens": true
            }
        }
    })
}
