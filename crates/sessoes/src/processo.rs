//! O processo de uma sessão, visto pelo gerente (o `PtyProcess` do app original): normalmente a conexão com um guardião
//! ([`crate::conexao::Conexao`]); nos testes, um processo falso.

use std::fmt;
use std::io;
use std::sync::Arc;

use nucleo::tipos::PtyInfo;

use crate::comum::Spec;

/// O que chega do processo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DoProcesso {
    /// Saída (no terminal, o primeiro pedaço é a tela montada pelo guardião; na sessão nativa, o diário).
    Dados(String),
    /// O processo saiu (−1: o guardião sumiu sem avisar).
    Fim(i32),
}

pub trait Processo: Send + Sync {
    fn pid(&self) -> u32;
    fn escrever(&self, dados: &str);
    fn redimensionar(&self, cols: u16, rows: u16);
    /// Encerra a sessão (no pty, SIGHUP; na sessão nativa, SIGTERM).
    fn matar(&self);
    /// O PtyInfo do gerente, para o guardião devolver depois de o app reabrir (mesmo id).
    fn registrar(&self, _info: &PtyInfo) {}
    /// App fechando: larga o processo sem encerrar a sessão.
    fn soltar(&self) {}
    /// Liga a saída (uma vez). O que chegou antes é entregue já, na ordem.
    fn ligar(&self, destino: Box<dyn FnMut(DoProcesso) + Send>);
}

/// Abre o processo de uma sessão (o `SpawnPty` do app original). O padrão abre um guardião.
pub type Abridor = Arc<dyn Fn(&Spec) -> io::Result<Arc<dyn Processo>> + Send + Sync>;

/// Erro das operações das sessões, com o código HTTP equivalente do app original (400 pedido inválido, 404 não encontrado,
/// 409 conflito, 429 limite, 500 falha, 503 indisponível).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Erro {
    pub status: u16,
    pub mensagem: String,
}

impl Erro {
    pub fn novo(status: u16, mensagem: impl Into<String>) -> Erro {
        Erro { status, mensagem: mensagem.into() }
    }
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.mensagem)
    }
}

impl std::error::Error for Erro {}
