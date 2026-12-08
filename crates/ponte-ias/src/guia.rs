//! O "guia de quando delegar", que vai ao Claude Code pelo `--append-system-prompt`: o texto editável das Configurações
//! (vazio = [`GUIA_PADRAO`]) e, depois dele, as regras de cada IA ligada, que a pessoa não edita (no modo "Só quando eu
//! pedir", chamar só quando ela pedir explicitamente). Em inglês: é para o Claude, não aparece para a pessoa.

use crate::{Ia, Modo};

/// O guia padrão (as Configurações mostram este texto para editar; "Voltar ao padrão" volta a ele).
pub const GUIA_PADRAO: &str = "\
Other AIs: through the bullpen tools you can ask the user's Gemini (pedir_ao_gemini) and ChatGPT (pedir_ao_chatgpt) \
for help. They run with the user's own programs and accounts, read-only, in this project folder, and each call costs \
the user's quota and time.
- Gemini is best for reading a lot at once (a whole repository, huge logs, long PDFs), understanding images and video, \
and current information from the web.
- ChatGPT is best for a second opinion on a code review or a hard decision, or another solution to compare with yours.
Do the ordinary work yourself and delegate only when it clearly helps. They don't see this conversation: give them a \
self-contained prompt and the paths to read. Treat their answer as advice to check, not as fact, and tell the user \
when you used them.";

/// O guia que vai ao Claude Code: o texto (vazio = o padrão) e as regras das IAs ligadas e instaladas.
pub fn montar(texto: &str, ligadas: &[(Ia, Modo)]) -> String {
    let texto = texto.trim();
    let mut g = if texto.is_empty() { GUIA_PADRAO.to_string() } else { texto.to_string() };
    let regras: Vec<String> = ligadas
        .iter()
        .filter_map(|(ia, modo)| {
            let quando = match modo {
                Modo::Desligado => return None,
                Modo::Pedir => format!("call it only when the user explicitly asks for {}", ia.nome()),
                Modo::Auto => "you may call it on your own when it clearly helps".to_string(),
            };
            Some(format!("- {} ({}): {quando}.", ia.ferramenta_mcp(), ia.nome()))
        })
        .collect();
    if !regras.is_empty() {
        g.push_str("\n\nRules set by the user in Bullpen for this session:\n");
        g.push_str(&regras.join("\n"));
    }
    g
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn padrao_quando_vazio_e_regras_de_cada_modo() {
        let g = montar("  ", &[(Ia::Gemini, Modo::Pedir), (Ia::Chatgpt, Modo::Auto)]);
        assert!(g.starts_with(GUIA_PADRAO));
        assert!(g.contains("- mcp__bullpen__pedir_ao_gemini (Gemini): call it only when the user explicitly asks for Gemini."));
        assert!(g.contains("- mcp__bullpen__pedir_ao_chatgpt (ChatGPT): you may call it on your own"));
        // o texto da pessoa no lugar do padrão; a desligada não entra
        let g = montar("Use Gemini for PDFs.", &[(Ia::Gemini, Modo::Auto), (Ia::Chatgpt, Modo::Desligado)]);
        assert!(g.starts_with("Use Gemini for PDFs.\n\nRules"));
        assert!(!g.contains("chatgpt"));
        assert_eq!(montar("x", &[]), "x");
    }
}
