//! A conversa nativa: o Claude Code no modo estruturado (stream-json), o leitor de estado, o diário que o guardião
//! guarda e a sessão que liga tudo ao registro de permissões.

pub mod avisos;
pub mod diario;
pub mod edicoes;
pub mod perguntas;
pub mod protocolo;
pub mod sessao;

#[cfg(test)]
mod testes;
