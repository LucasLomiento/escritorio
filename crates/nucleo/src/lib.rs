//! Núcleo do Escritório: lê as sessões do Claude Code (`~/.claude*`, só leitura) e monta o modelo que a interface
//! desenha. Sem interface gráfica: dá para testar tudo com `cargo test -p nucleo`.

// os textos da interface: tr!, trf!, trn! e tm! (crates/traducao)
#[macro_use]
extern crate traducao;

pub mod tipos;
pub mod atividade;
pub mod cauda;
pub mod contas;
pub mod estatisticas;
pub mod conversa;
pub mod fachada;
pub mod historico;
pub mod historico_pasta;
pub mod prompts;
pub mod modelo;
pub mod registro;
pub mod shells;
pub mod subagentes;
pub mod transcript;
pub mod uso;
pub mod watcher;

pub use fachada::{Config, Escritorio};

/// Caminhos como o `path` do Node (no Windows, o `path.win32`: `C:\`, as duas barras): para o app tratar os caminhos
/// do mesmo jeito que o núcleo.
pub mod caminhos {
    pub use crate::contas::casa_do_ambiente;
    pub use crate::js::{SEP, SEPARADORES, basename, e_absoluto, e_separador, resolve};

    /// A pasta do usuário (`$HOME`; no Windows, `%USERPROFILE%` quando ele falta).
    pub fn casa() -> String {
        casa_do_ambiente(&crate::contas::ambiente_do_processo())
    }
}

mod js;
mod log;
#[cfg(test)]
mod testes;
