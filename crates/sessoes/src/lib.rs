//! Sessões vivas do Escritório em Rust: os guardiões que seguram os processos (o Claude Code num terminal de verdade, a
//! conversa nativa em stream-json e o terminal comum), o gerente que abre, lista, reencontra e controla as sessões, o
//! leitor de estado da conversa nativa e o registro dos pedidos de permissão dela. Port de `server/pty/*` e
//! `server/nativo/*` do app original, mais o mínimo de `server/permissions/registry.ts`.
//!
//! O binário do app liga o modo guardião logo no começo do `main`, antes de abrir a interface:
//!
//! ```ignore
//! let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
//! if args.get(1).is_some_and(|a| a == "guardiao") {
//!     sessoes::guardiao::rodar(&args[2..]);
//! }
//! ```

// os textos da interface: tr!, trf!, trn! e tm! (crates/traducao)
#[macro_use]
extern crate traducao;

pub mod ambiente;
pub mod comum;
pub mod conexao;
pub mod eventos;
pub mod execucao;
pub mod gerente;
pub mod memoria;
pub mod guardiao;
pub mod nativo;
pub mod permissoes;
pub mod procinfo;
pub mod processo;
pub mod shells;
pub mod tela;
pub mod ultima;

#[cfg_attr(windows, path = "filho_windows.rs")]
mod filho;
mod js;
#[cfg(test)]
mod testes;

pub use comum::{pasta_de_execucao, pasta_dos_guardioes, pasta_dos_guardioes_do_app};
pub use eventos::Evento;
pub use gerente::{Abrir, AgenteRef, AoDerivar, Assinatura, BuscaAgente, Config, Conta, ModoSessao, NovaSessao, ProgramaDeOutraIa, ProgramaDeOutraIaFn, Saida, Sessoes};
pub use js::agora_ms;
pub use memoria::AjustesDaConversa;
pub use nativo::edicoes::{Comando, Edicao, NovoMcp, Terminou};
pub use nativo::perguntas::Pergunta;
pub use nativo::protocolo::Imagem;
pub use permissoes::{Decisao, Filtro, Resposta, ResultadoDecisao, aplicar_permissao};
pub use processo::{Abridor, DoProcesso, Erro, Processo};

/// Um programa de console (git, ffmpeg, claude…) aberto pelo app sem janela própria. No Windows o app não tem console
/// (é um programa de janela): sem isto, cada processo de console que ele abre ganharia uma janela piscando. Nos outros
/// sistemas não muda nada.
pub fn sem_janela(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    cmd
}
