//! Outras IAs no Claude Code: o ChatGPT (o Codex CLI do usuário), o Gemini (o Antigravity CLI do usuário ou, sem ele, o
//! Gemini CLI), o Nemotron da NVIDIA e as IAs que a pessoa cadastrar (o Codex CLI do usuário apontado para a API da
//! NVIDIA ou para um serviço com o Responses API, com a chave dele numa variável de ambiente), pelas ferramentas de um
//! servidor MCP do próprio app. O modelo do ChatGPT e do Gemini pode ser escolhido (o `-m` do Codex, o `--model` do
//! `agy`).
//!
//! - [`servidor`]: o servidor MCP (stdio, JSON-RPC 2.0: `initialize`, `tools/list`, `tools/call`), o binário
//!   `escritorio-ias`. O Claude Code o abre a cada sessão e cada chamada passa pela permissão dele;
//! - [`executor`]: roda o `codex exec` (sandbox read-only), o `agy -p` (o modo plan, só leitura) ou o `gemini -p` (sem
//!   poder editar) na pasta da sessão, sem shell, e encerra pelo PID (o grupo do processo) no tempo máximo;
//! - [`contagem`] e [`registro`]: o limite de chamadas por dia e o `registro.jsonl`, na pasta de dados do app;
//! - [`config`]: o que o app passa ao Claude Code (`--mcp-config` com o arquivo do servidor e `--append-system-prompt`
//!   com o [`guia`]). Sem nenhuma IA ligada e instalada, nada: o Claude Code abre como sempre.
//!
//! - [`roteamento`]: a tabela de quem faz o quê (que IA chamar para cada tipo de tarefa), recomendada a partir dos planos
//!   da pessoa ou escolhida por ela; o guia e a `gerar_imagem` seguem a tabela;
//! - [`gerar`]: a ferramenta `gerar_imagem` (o ChatGPT pelo Codex CLI ou o Gemini pelo Antigravity CLI, na ordem da
//!   tabela; a imagem copiada em PNG para a pasta da sessão);
//! - [`sessao`]: as sessões de outras IAs no terminal do app (o programa interativo da IA no lugar do Claude Code);
//! - [`imagens`]: as ferramentas de imagem locais (`pixelizar_imagem` e `comparar_imagens`), sem IA nenhuma; ligadas, o
//!   servidor vai às sessões mesmo sem nenhuma IA ligada;
//! - [`computador`]: o controle do computador (`computer_*`: ver a tela, o mouse e o teclado), só neste computador e
//!   pela permissão do Claude Code; ligado, o servidor também vai às sessões sem nenhuma IA.
//!
//! Nada aqui fala com a rede: quem fala é o programa do usuário, com a conta dele, quando o Claude Code chama.

// os textos da interface: tr!, trf!, trn! e tm! (crates/traducao)
#[macro_use]
extern crate traducao;

pub mod ajustes;
pub mod computador;
pub mod config;
pub mod contagem;
pub mod executor;
pub mod gerar;
pub mod guia;
pub mod imagens;
pub mod registro;
pub mod roteamento;
pub mod servidor;
pub mod sessao;

pub use ajustes::{Ajustes, AjustesIa, Ia, Modo};

/// O nome do servidor no `--mcp-config`: as ferramentas chegam ao Claude como `mcp__bullpen__pedir_ao_gemini`.
pub const SERVIDOR: &str = "bullpen";

/// A variável com os ajustes do servidor (JSON de [`Ajustes`]), posta no `env` do arquivo do `--mcp-config`.
pub const VAR_AJUSTES: &str = "ESCRITORIO_IAS";

/// O nome do executável do servidor, ao lado do `escritorio-rs`.
pub const EXECUTAVEL: &str = if cfg!(windows) { "escritorio-ias.exe" } else { "escritorio-ias" };

/// Corta um texto em `max` caracteres (sem partir um caractere).
pub fn cortar(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => s[..i].to_string(),
        None => s.to_string(),
    }
}
