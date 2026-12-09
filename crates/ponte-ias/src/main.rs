//! `escritorio-ias`: o servidor MCP das outras IAs (ver a biblioteca `ponte_ias`). O Claude Code o abre pelo arquivo do
//! `--mcp-config` que o app grava, na pasta da sessão, com os ajustes na variável `ESCRITORIO_IAS`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("escritorio-ias {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("escritorio-ias: MCP server (stdio) of Bullpen with the tools pedir_ao_chatgpt (Codex CLI), pedir_ao_gemini (Antigravity CLI, or Gemini CLI without it) and pedir_ao_nemotron (Codex CLI with the NVIDIA API and the NVIDIA_API_KEY environment variable), one pedir_ao_<id> for each AI the user added (Codex CLI with that service's Responses API and the user's environment variable), gerar_imagem (Codex CLI or Antigravity CLI, following the user's plans), and the local image tools pixelizar_imagem and comparar_imagens (no AI). Started by Claude Code; the settings come in the ESCRITORIO_IAS variable.");
        return;
    }
    let ajustes = ponte_ias::Ajustes::do_ambiente().unwrap_or_default();
    let pasta = std::env::current_dir().unwrap_or_default();
    // o PATH e as pastas onde os instaladores deixam os programas (o agy pode não estar no PATH)
    let path = ponte_ias::ajustes::path_com_padrao(std::env::var_os("PATH").as_deref());
    ponte_ias::servidor::rodar(ajustes, pasta, path.as_deref(), std::io::stdin().lock(), std::io::stdout());
}
