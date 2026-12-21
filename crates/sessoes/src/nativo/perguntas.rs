//! As perguntas que a conversa do app faz ao Claude Code pelo mesmo canal (`control_request`), com a resposta de volta a
//! quem perguntou: os servidores MCP, a situação da sessão, a memória, os hooks, as skills, as permissões, a conversa em
//! texto e a pergunta de lado. São os pedidos que a extensão do VS Code usa nos painéis dela. Quem conecta, entra numa
//! conta e grava a configuração é sempre o Claude Code; o app só pede, com um clique seu.

use std::time::Duration;

use serde_json::{Value, json};

/// O começo do id destes pedidos: a resposta vai a quem perguntou, sem passar pelo estado da sessão nem pelo diário (a
/// lista dos servidores MCP traz a configuração deles, que pode ter chaves).
pub const ID_PERGUNTA: &str = "escritorio-pergunta-";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pergunta {
    /// Os servidores MCP e como cada um está.
    Mcp,
    McpLigar { servidor: String, ligado: bool },
    McpReconectar { servidor: String },
    /// Começa a entrada na conta do servidor: a resposta traz o endereço para abrir no navegador.
    McpEntrar { servidor: String },
    /// Esquece a conta do servidor.
    McpSair { servidor: String },
    /// O endereço para onde o navegador voltou (quando a página não abriu).
    McpEndereco { servidor: String, endereco: String },
    Situacao,
    Memoria,
    Hooks,
    Skills,
    Permissoes,
    /// A conversa em texto (o `/export`).
    Exportar,
    /// Uma pergunta de lado (o `/btw`): respondida sem entrar na conversa.
    DeLado(String),
    /// Os arquivos como estavam antes de uma mensagem sua (o `/rewind`). `so_ver`: só diz o que mudaria.
    VoltarArquivos { mensagem: String, so_ver: bool },
    /// Os plugins de agora valendo já nesta sessão (parada: no meio de um turno, o Claude Code recusa).
    RecarregarPlugins,
    Sandbox,
    /// Os estilos de resposta que existem (relidos do disco).
    Estilos,
    /// Escolhe o estilo de resposta (fica nas configurações deste projeto, só neste computador).
    Estilo(String),
}

impl Pergunta {
    pub fn pedido(&self) -> Value {
        match self {
            Pergunta::Mcp => json!({"subtype": "mcp_status"}),
            Pergunta::McpLigar { servidor, ligado } => json!({"subtype": "mcp_toggle", "serverName": servidor, "enabled": ligado}),
            Pergunta::McpReconectar { servidor } => json!({"subtype": "mcp_reconnect", "serverName": servidor}),
            Pergunta::McpEntrar { servidor } => json!({"subtype": "mcp_authenticate", "serverName": servidor}),
            Pergunta::McpSair { servidor } => json!({"subtype": "mcp_clear_auth", "serverName": servidor}),
            Pergunta::McpEndereco { servidor, endereco } => json!({"subtype": "mcp_oauth_callback_url", "serverName": servidor, "callbackUrl": endereco}),
            Pergunta::Situacao => json!({"subtype": "get_status"}),
            Pergunta::Memoria => json!({"subtype": "get_memory_dialog"}),
            Pergunta::Hooks => json!({"subtype": "get_hooks_listing"}),
            Pergunta::Skills => json!({"subtype": "get_skills_dialog"}),
            Pergunta::Permissoes => json!({"subtype": "list_permission_rules"}),
            Pergunta::Exportar => json!({"subtype": "export_conversation"}),
            Pergunta::DeLado(p) => json!({"subtype": "side_question", "question": p}),
            Pergunta::VoltarArquivos { mensagem, so_ver } => json!({"subtype": "rewind_files", "user_message_id": mensagem, "dry_run": so_ver}),
            Pergunta::RecarregarPlugins => json!({"subtype": "reload_plugins", "refuse_if_busy": true}),
            Pergunta::Sandbox => json!({"subtype": "get_sandbox_dialog"}),
            Pergunta::Estilos => json!({"subtype": "reload_output_styles"}),
            Pergunta::Estilo(e) => json!({"subtype": "update_settings", "source": "localSettings", "settings": {"outputStyle": e}}),
        }
    }

    /// Quanto esperar a resposta: conectar num servidor e responder uma pergunta demoram; as listas, não.
    pub fn prazo(&self) -> Duration {
        Duration::from_secs(match self {
            Pergunta::DeLado(_) => 300,
            Pergunta::McpLigar { .. } | Pergunta::McpReconectar { .. } | Pergunta::McpEntrar { .. } | Pergunta::McpEndereco { .. } | Pergunta::VoltarArquivos { .. } | Pergunta::RecarregarPlugins => 90,
            _ => 30,
        })
    }
}
