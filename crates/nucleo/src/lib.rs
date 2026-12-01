//! Núcleo do Escritório: lê as sessões do Claude Code (`~/.claude*`, só leitura) e monta o modelo que a interface
//! desenha. Sem interface gráfica: dá para testar tudo com `cargo test -p nucleo`.

pub mod tipos;
pub mod atividade;
pub mod cauda;
pub mod contas;
pub mod estatisticas;
pub mod conversa;
pub mod fachada;
pub mod historico;
pub mod modelo;
pub mod registro;
pub mod shells;
pub mod subagentes;
pub mod transcript;
pub mod uso;
pub mod watcher;

pub use fachada::{Config, Escritorio};

mod js;
mod log;
#[cfg(test)]
mod testes;
