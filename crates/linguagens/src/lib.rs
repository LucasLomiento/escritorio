//! O cliente do Language Server Protocol da IDE: diagnósticos, autocompletar, hover, ir para a definição e ações de
//! código vindos dos servidores de linguagem que já estão instalados na máquina (o app nunca baixa nem instala nada;
//! tudo roda local).
//!
//! Um servidor por (raiz do projeto, servidor), aberto quando o primeiro arquivo dele abre ([`Gerente::abrir`]).
//! Cada servidor tem uma thread própria (ver [`servidor`]); o app conversa com ela por canais e recebe os
//! diagnósticos e o estado (iniciando, pronto, indisponível…) pelo canal de [`Evento`]s. As posições que entram e
//! saem daqui contam a coluna em caracteres, como o editor.
//!
//! As edições em vários arquivos (ações de código, renomear, `workspace/applyEdit`) chegam ao app como
//! `WorkspaceEdit` já com as colunas em caracteres; [`edicao`] as transforma em operações e aplica num texto, e o app
//! decide se cada arquivo é o do editor aberto ou o do disco. [`snippet`] expande os snippets do autocompletar.
//!
//! O realce semântico ([`semantico`]) chega como faixas em bytes do texto mandado por último, com os nomes dos tipos e
//! dos modificadores da legenda do servidor; o app resolve as cores pelo tema.

// os textos da interface: tr!, trf!, trn! e tm! (crates/traducao)
#[macro_use]
extern crate traducao;

pub mod configuracao;
pub mod edicao;
pub mod job;
pub mod mensagem;
pub mod posicao;
pub mod quadro;
pub mod semantico;
mod servidor;
pub mod servidores;
pub mod snippet;
pub mod uri;

pub use lsp_types;
pub use servidores::Definicao;

use futures_channel::mpsc::UnboundedSender;
use futures_channel::oneshot;
use lsp_types::{CodeAction, CompletionItem, CompletionResponse, Diagnostic, Hover, LocationLink, Position, Range, TextEdit, Uri, WorkspaceEdit};
use servidor::{Ator, Cmd, Entrada, Pedido};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Um servidor: a raiz do projeto e o nome da definição.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Chave {
    pub raiz: PathBuf,
    pub servidor: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Estado {
    Iniciando,
    Pronto,
    /// Trabalhando (indexando, rodando o `cargo check`…), com o texto do servidor.
    Trabalhando(String),
    /// Não encontrado, não iniciou ou caiu demais: o editor segue sem ele.
    Indisponivel(String),
    Parado,
}

#[derive(Clone, Debug)]
pub enum Evento {
    /// `programa`: o comando achado (ou o nome da definição, antes de achar).
    Estado { chave: Chave, programa: String, estado: Estado },
    /// Os diagnósticos de um arquivo aberto (o caminho como [`uri::normalizar`] dá), colunas em caracteres. Lista
    /// vazia: limpar.
    Diagnosticos { arquivo: PathBuf, diagnosticos: Vec<Diagnostic> },
    /// O servidor pediu para aplicar edições (`workspace/applyEdit`, depois de um comando): colunas em caracteres. O
    /// app aplica e responde por `resposta` (soltar sem responder conta como não aplicada).
    AplicarEdicao { chave: Chave, rotulo: Option<String>, edicao: WorkspaceEdit, resposta: RespostaEdicao },
    /// O servidor pediu para o cliente pedir de novo o realce semântico de todos os arquivos dele
    /// (`workspace/semanticTokens/refresh`: terminou de indexar, mudou a configuração…).
    SemanticoMudou { chave: Chave },
}

/// A resposta que o servidor espera de um `workspace/applyEdit`.
#[derive(Clone)]
pub struct RespostaEdicao(Arc<Mutex<EdicaoPendente>>);

struct EdicaoPendente {
    tx: Sender<Entrada>,
    id: serde_json::Value,
    geracao: u64,
    respondida: bool,
}

impl RespostaEdicao {
    pub(crate) fn nova(tx: Sender<Entrada>, id: serde_json::Value, geracao: u64) -> Self {
        RespostaEdicao(Arc::new(Mutex::new(EdicaoPendente { tx, id, geracao, respondida: false })))
    }

    /// `motivo`: por que não aplicou (vai ao servidor como `failureReason`).
    pub fn responder(&self, aplicada: bool, motivo: Option<String>) {
        if let Ok(mut p) = self.0.lock() {
            p.responder(aplicada, motivo);
        }
    }
}

impl EdicaoPendente {
    fn responder(&mut self, aplicada: bool, motivo: Option<String>) {
        if std::mem::replace(&mut self.respondida, true) {
            return;
        }
        let _ = self.tx.send(Entrada::Cmd(Cmd::RespostaEdicao { id: self.id.clone(), geracao: self.geracao, aplicada, motivo }));
    }
}

impl Drop for EdicaoPendente {
    fn drop(&mut self) {
        self.responder(false, Some("o editor não aplicou".into()));
    }
}

impl std::fmt::Debug for RespostaEdicao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RespostaEdicao")
    }
}

/// Como um arquivo mudou no disco (`workspace/didChangeWatchedFiles`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MudancaArquivo {
    Criado = 1,
    Mudado = 2,
    Apagado = 3,
}

/// O que o `prepareRename` disse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Renomeavel {
    /// Não há o que renomear aí.
    Nao,
    /// A faixa do nome (se o servidor disse) e o nome atual (se mandou).
    Sim { faixa: Option<Range>, nome: Option<String> },
}

/// O que o servidor disse que sabe fazer (no `initialize`).
#[derive(Clone, Debug, Default)]
pub struct Capacidades {
    /// Os caracteres que abrem o autocompletar (`.`, `::`…).
    pub gatilhos: Vec<String>,
    pub completar: bool,
    pub hover: bool,
    pub definicao: bool,
    pub acoes: bool,
    /// Completa os itens do autocompletar sob pedido (`completionItem/resolve`): os imports automáticos vêm assim.
    pub resolver: bool,
    pub renomear: bool,
    pub preparar_renomear: bool,
    /// Os comandos que o servidor executa (`workspace/executeCommand`).
    pub comandos: Vec<String>,
    /// O realce semântico (`semanticTokensProvider`): a legenda e os pedidos atendidos.
    pub semantico: Option<semantico::Legenda>,
    /// Formata o documento inteiro (`textDocument/formatting`).
    pub formatar: bool,
    /// Os símbolos do arquivo (`textDocument/documentSymbol`): a estrutura, o Ctrl+Shift+O, a trilha.
    pub simbolos: bool,
    /// A ajuda da assinatura (`textDocument/signatureHelp`) e os caracteres que a abrem ou atualizam (`(`, `,`).
    pub assinatura: bool,
    pub gatilhos_assinatura: Vec<String>,
}

/// A ponta do app de um servidor (a thread dele do outro lado do canal).
struct Servidor {
    tx: Mutex<Sender<Entrada>>,
    caps: Arc<Mutex<Capacidades>>,
    abertos: AtomicUsize,
    ocioso_desde: Mutex<Option<Instant>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Servidor {
    fn mandar(&self, c: Cmd) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(Entrada::Cmd(c));
        }
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        self.mandar(Cmd::Encerrar);
    }
}

pub struct Gerente {
    defs: Vec<Definicao>,
    servidores: Mutex<HashMap<Chave, Arc<Servidor>>>,
    eventos: UnboundedSender<Evento>,
    /// De onde vêm as respostas ao `workspace/configuration` (sem: só os padrões de [`configuracao`]).
    camadas: Option<configuracao::Camadas>,
}

impl Gerente {
    pub fn novo(defs: Vec<Definicao>, eventos: UnboundedSender<Evento>) -> Self {
        Gerente { defs, servidores: Mutex::new(HashMap::new()), eventos, camadas: None }
    }

    /// As camadas de configuração que os servidores recebem quando pedem (`workspace/configuration`).
    pub fn com_configuracao(mut self, camadas: configuracao::Camadas) -> Self {
        self.camadas = Some(camadas);
        self
    }

    /// A configuração mudou (o `settings.json` do VS Code, uma escolha do app): cada servidor aberto fica sabendo
    /// (`workspace/didChangeConfiguration`) e pede de novo.
    pub fn configuracao_mudou(&self) {
        let Ok(m) = self.servidores.lock() else { return };
        for srv in m.values() {
            srv.mandar(Cmd::Configuracao);
        }
    }

    /// O servidor (e o `languageId`) deste arquivo, se a extensão tem um.
    pub fn definicao_de(&self, arquivo: &Path) -> Option<(&Definicao, String)> {
        servidores::para_arquivo(&self.defs, arquivo)
    }

    /// Abre o documento no servidor da linguagem dele (abrindo o servidor, se for o primeiro arquivo do projeto).
    /// `limite`: a pasta da sala (a raiz do projeto nunca fica acima dela). None: a extensão não tem servidor.
    pub fn abrir(&self, arquivo: &Path, limite: &Path, texto: String) -> Option<Documento> {
        let arquivo = uri::normalizar(arquivo);
        let limite = uri::normalizar(limite);
        let (def, linguagem) = self.definicao_de(&arquivo)?;
        let uri = uri::caminho_para_uri(&arquivo)?;
        let chave = Chave { raiz: servidores::raiz_para(def, &arquivo, &limite), servidor: def.nome.clone() };
        let srv = {
            let mut m = self.servidores.lock().ok()?;
            m.entry(chave.clone()).or_insert_with(|| self.lancar(def.clone(), chave.clone())).clone()
        };
        srv.abertos.fetch_add(1, Ordering::SeqCst);
        srv.mandar(Cmd::Abrir { caminho: arquivo.clone(), uri: uri.clone(), linguagem, texto });
        Some(Documento { srv, caminho: arquivo, chave, uri })
    }

    fn lancar(&self, def: Definicao, chave: Chave) -> Arc<Servidor> {
        let (tx, rx) = std::sync::mpsc::channel();
        let caps = Arc::new(Mutex::new(Capacidades::default()));
        let ator = Ator::novo(def, chave.clone(), tx.clone(), self.eventos.clone(), caps.clone(), self.camadas.clone());
        let nome = format!("lsp-{}", chave.servidor);
        let thread = std::thread::Builder::new().name(nome).spawn(move || ator.rodar(rx)).ok();
        Arc::new(Servidor { tx: Mutex::new(tx), caps, abertos: AtomicUsize::new(0), ocioso_desde: Mutex::new(None), thread: Mutex::new(thread) })
    }

    /// Fecha os servidores sem nenhum documento aberto há mais de `depois` (reabrem quando um arquivo deles abrir;
    /// um indisponível volta a ser procurado assim).
    pub fn limpar_ociosos(&self, depois: Duration) {
        let Ok(mut m) = self.servidores.lock() else { return };
        m.retain(|_, s| {
            let Ok(mut o) = s.ocioso_desde.lock() else { return true };
            if s.abertos.load(Ordering::SeqCst) > 0 {
                *o = None;
                return true;
            }
            let desde = *o.get_or_insert_with(Instant::now);
            desde.elapsed() < depois
        });
    }

    /// Arquivos que o app mudou no disco (edições em arquivos fechados, criados, renomeados, apagados): cada servidor
    /// do projeto deles fica sabendo (`workspace/didChangeWatchedFiles`).
    pub fn avisar_arquivos(&self, mudancas: &[(PathBuf, MudancaArquivo)]) {
        let Ok(m) = self.servidores.lock() else { return };
        for (chave, srv) in m.iter() {
            let deste: Vec<(Uri, MudancaArquivo)> =
                mudancas.iter().filter(|(c, _)| c.starts_with(&chave.raiz)).filter_map(|(c, t)| Some((uri::caminho_para_uri(c)?, *t))).collect();
            if !deste.is_empty() {
                srv.mandar(Cmd::Arquivos(deste));
            }
        }
    }

    /// Fecha todos (o app saindo): `shutdown` e `exit` em cada um, ao mesmo tempo; espera até `prazo` no total.
    pub fn encerrar_todos(&self, prazo: Duration) {
        let fim = Instant::now() + prazo;
        let todos: Vec<Arc<Servidor>> = self.servidores.lock().map(|mut m| m.drain().map(|(_, s)| s).collect()).unwrap_or_default();
        for s in &todos {
            s.mandar(Cmd::Encerrar);
        }
        for s in &todos {
            let Some(t) = s.thread.lock().ok().and_then(|mut t| t.take()) else { continue };
            while !t.is_finished() && Instant::now() < fim {
                std::thread::sleep(Duration::from_millis(20));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

/// Um arquivo aberto num servidor. Soltar fecha o documento lá (`didClose`).
pub struct Documento {
    srv: Arc<Servidor>,
    caminho: PathBuf,
    pub chave: Chave,
    pub uri: Uri,
}

pub type Recebe<T> = oneshot::Receiver<Result<T, String>>;

impl Documento {
    /// O caminho como o gerente compara (o mesmo dos [`Evento::Diagnosticos`]).
    pub fn caminho(&self) -> &Path {
        &self.caminho
    }

    pub fn capacidades(&self) -> Capacidades {
        self.srv.caps.lock().map(|c| c.clone()).unwrap_or_default()
    }

    /// O texto inteiro de agora (o servidor recebe só o trecho que mudou, quando aceita).
    pub fn mudar(&self, texto: String) {
        self.srv.mandar(Cmd::Mudar { caminho: self.caminho.clone(), texto });
    }

    pub fn salvo(&self) {
        self.srv.mandar(Cmd::Salvo { caminho: self.caminho.clone() });
    }

    fn pedir<T>(&self, f: impl FnOnce(servidor::Resposta<T>) -> Pedido) -> Recebe<T> {
        let (tx, rx) = oneshot::channel();
        self.srv.mandar(Cmd::Pedido { caminho: self.caminho.clone(), pedido: f(tx) });
        rx
    }

    /// `gatilho`: o caractere de gatilho digitado (`.`), ou None quando foi pedido ou é uma palavra.
    pub fn completar(&self, pos: Position, gatilho: Option<String>) -> Recebe<CompletionResponse> {
        self.pedir(|resp| Pedido::Completar { pos, gatilho, resp })
    }

    pub fn hover(&self, pos: Position) -> Recebe<Option<Hover>> {
        self.pedir(|resp| Pedido::Hover { pos, resp })
    }

    pub fn definicao(&self, pos: Position) -> Recebe<Vec<LocationLink>> {
        self.pedir(|resp| Pedido::Definicao { pos, resp })
    }

    pub fn acoes(&self, faixa: Range) -> Recebe<Vec<CodeAction>> {
        self.pedir(|resp| Pedido::Acoes { faixa, resp })
    }

    pub fn executar(&self, comando: lsp_types::Command) -> Recebe<()> {
        self.pedir(|resp| Pedido::Executar { comando, resp })
    }

    /// Completa um item do autocompletar (`completionItem/resolve`): as edições extras (o import) e o comando.
    pub fn resolver(&self, item: CompletionItem) -> Recebe<CompletionItem> {
        self.pedir(|resp| Pedido::Resolver { item: Box::new(item), resp })
    }

    pub fn preparar_renomear(&self, pos: Position) -> Recebe<Renomeavel> {
        self.pedir(|resp| Pedido::PrepararRenomear { pos, resp })
    }

    /// O realce semântico do documento, com o texto mandado no último [`Documento::mudar`] (o pedido anterior ainda sem
    /// resposta é cancelado). `Ok(None)`: o servidor não faz realce semântico. Um erro (o texto mudou de novo antes da
    /// resposta, o servidor recusou ou caiu) deixa o realce de antes valendo.
    pub fn semantico(&self) -> Recebe<Option<semantico::Semanticos>> {
        self.pedir(|resp| Pedido::Semantico { resp })
    }

    /// As edições que formatam o documento inteiro (sobre o texto mandado no último [`Documento::mudar`]).
    pub fn formatar(&self, opcoes: lsp_types::FormattingOptions) -> Recebe<Vec<TextEdit>> {
        self.pedir(|resp| Pedido::Formatar { opcoes, resp })
    }

    /// Os símbolos do arquivo, em árvore, com as faixas em caracteres.
    pub fn simbolos(&self) -> Recebe<Vec<lsp_types::DocumentSymbol>> {
        self.pedir(|resp| Pedido::Simbolos { resp })
    }

    /// A assinatura da chamada em `pos` (None: fora de uma chamada). `gatilho`: o caractere digitado (`(`, `,`).
    pub fn assinatura(&self, pos: Position, gatilho: Option<String>) -> Recebe<Option<lsp_types::SignatureHelp>> {
        self.pedir(|resp| Pedido::Assinatura { pos, gatilho, resp })
    }

    /// As edições de renomear o símbolo em `pos` (None: o servidor não mandou nenhuma).
    pub fn renomear(&self, pos: Position, nome: String) -> Recebe<Option<WorkspaceEdit>> {
        self.pedir(|resp| Pedido::Renomear { pos, nome, resp })
    }
}

impl Drop for Documento {
    fn drop(&mut self) {
        self.srv.mandar(Cmd::Fechar { caminho: self.caminho.clone() });
        self.srv.abertos.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod testes;
