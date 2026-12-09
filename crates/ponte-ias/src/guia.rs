//! O "guia de quando delegar", que vai ao Claude Code pelo `--append-system-prompt`: o texto editável das Configurações
//! (vazio = [`GUIA_PADRAO`]) e, depois dele, as regras de cada IA ligada, que a pessoa não edita (no modo "Só quando eu
//! pedir", chamar só quando ela pedir explicitamente); com as ferramentas de imagem locais ligadas, um parágrafo sobre
//! elas no fim ([`completo`]). Em inglês: é para o Claude, não aparece para a pessoa.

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

/// Para que serve o Nemotron, depois do guia quando ele está ligado (fora do [`GUIA_PADRAO`], que só fala das duas
/// primeiras e que a pessoa pode ter editado antes de o Nemotron existir).
pub const GUIA_NEMOTRON: &str = "\
Nemotron (pedir_ao_nemotron: an open NVIDIA model through the user's Codex CLI and NVIDIA API key) is for \
high-volume, mechanical or long-input work: summarizing long logs, test or build output, or many files; translation; \
extraction and classification; drafting boilerplate text or commit messages; a cheap extra opinion. Don't use it for \
hard architecture decisions, subtle bugs or high-quality code. The prompt and the files it reads go to NVIDIA's servers.";

/// O guia que vai ao Claude Code: o texto (vazio = o padrão), o [`GUIA_NEMOTRON`] se ele está ligado e as regras das IAs
/// ligadas e instaladas.
pub fn montar(texto: &str, ligadas: &[(Ia, Modo)]) -> String {
    let texto = texto.trim();
    let mut g = if texto.is_empty() { GUIA_PADRAO.to_string() } else { texto.to_string() };
    if ligadas.iter().any(|(ia, modo)| *ia == Ia::Nemotron && modo.ligado()) {
        g.push_str("\n\n");
        g.push_str(GUIA_NEMOTRON);
    }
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

/// O parágrafo das ferramentas de imagem locais (vai quando elas estão ligadas; a pessoa não edita).
pub const GUIA_IMAGENS: &str = "Local image tools: the bullpen tools pixelizar_imagem and comparar_imagens run on this computer, with no AI and no daily limit. After generating or receiving an image meant to be pixel art (a sprite or a tile), use pixelizar_imagem to snap it to a clean grid and palette (and a transparent background) and check the preview it returns. For a visual check between two screenshots (before/after), use comparar_imagens first and then interpret the changed regions it lists yourself.";

/// O guia inteiro: o das IAs ([`montar`]) se houver alguma ligada, e o das ferramentas de imagem se ligadas.
pub fn completo(texto: &str, ligadas: &[(Ia, Modo)], imagens: bool) -> String {
    let mut g = if ligadas.is_empty() { String::new() } else { montar(texto, ligadas) };
    if imagens {
        if !g.is_empty() {
            g.push_str("

");
        }
        g.push_str(GUIA_IMAGENS);
    }
    g
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_paragrafo_das_imagens_so_quando_ligadas() {
        assert_eq!(completo("x", &[], true), GUIA_IMAGENS);
        assert_eq!(completo("x", &[(Ia::Gemini, Modo::Auto)], false), montar("x", &[(Ia::Gemini, Modo::Auto)]));
        let g = completo("", &[(Ia::Gemini, Modo::Auto)], true);
        assert!(g.starts_with(GUIA_PADRAO) && g.ends_with(GUIA_IMAGENS));
        assert!(GUIA_IMAGENS.contains("pixelizar_imagem") && GUIA_IMAGENS.contains("comparar_imagens"));
    }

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
        assert!(!g.contains("pedir_ao_nemotron"));
        // o Nemotron ligado: para que serve, depois do guia, e a regra dele
        let g = montar("", &[(Ia::Nemotron, Modo::Pedir)]);
        assert!(g.starts_with(&format!("{GUIA_PADRAO}\n\n{GUIA_NEMOTRON}\n\nRules")), "{g}");
        assert!(g.contains("- mcp__bullpen__pedir_ao_nemotron (Nemotron): call it only when the user explicitly asks for Nemotron."));
        assert!(!montar("", &[(Ia::Nemotron, Modo::Desligado)]).contains("Nemotron"));
    }
}
