//! O cliente do Language Server Protocol da IDE: diagnósticos, autocompletar, hover, ir para a definição e ações de
//! código vindos dos servidores de linguagem que já estão instalados na máquina (o app nunca baixa nem instala nada;
//! tudo roda local).
//!
//! Um servidor por (raiz do projeto, servidor), aberto quando o primeiro arquivo dele abre ([`Gerente::abrir`]).
//! Cada servidor tem uma thread própria (ver [`servidor`]); o app conversa com ela por canais e recebe os
//! diagnósticos e o estado (iniciando, pronto, indisponível…) pelo canal de [`Evento`]s. As posições que entram e
//! saem daqui contam a coluna em caracteres, como o editor.

pub mod job;
pub mod mensagem;
pub mod posicao;
pub mod quadro;
mod servidor;
pub mod servidores;
pub mod uri;

pub use lsp_types;
pub use servidores::Definicao;

use futures_channel::mpsc::UnboundedSender;
use futures_channel::oneshot;
use lsp_types::{CodeAction, CompletionResponse, Diagnostic, Hover, LocationLink, Position, Range, Uri};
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
}

impl Gerente {
    pub fn novo(defs: Vec<Definicao>, eventos: UnboundedSender<Evento>) -> Self {
        Gerente { defs, servidores: Mutex::new(HashMap::new()), eventos }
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
        let ator = Ator::novo(def, chave.clone(), tx.clone(), self.eventos.clone(), caps.clone());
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
}

impl Drop for Documento {
    fn drop(&mut self) {
        self.srv.mandar(Cmd::Fechar { caminho: self.caminho.clone() });
        self.srv.abertos.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod testes;
