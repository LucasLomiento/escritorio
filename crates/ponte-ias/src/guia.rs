//! O "guia de quando delegar", que vai ao Claude Code pelo `--append-system-prompt`: a introdução editável das
//! Configurações (vazia = [`GUIA_PADRAO`]) e, depois dela, o que a pessoa não edita, gerado dos planos dela e da tabela
//! de quem faz o quê ([`crate::roteamento`]): para cada tipo de tarefa, quem chamar primeiro e depois; o que dizer de
//! cada IA ligada no plano dela; e as regras do modo de cada uma (no "Só quando eu pedir", chamar só quando ela pedir
//! explicitamente). Com as ferramentas de imagem locais ligadas, um parágrafo sobre elas no fim ([`completo`]). Em
//! inglês: é para o Claude, não aparece para a pessoa.

use crate::roteamento::{self, Rota, Situacao};
use crate::{Ia, Modo};

/// A introdução padrão (as Configurações mostram este texto para editar; "Voltar ao padrão" volta a ele). O que muda
/// com os planos e a tabela vem depois, gerado ([`montar`]).
pub const GUIA_PADRAO: &str = "\
Other AIs: through the bullpen tools you can ask the user's other AIs for help. They run with the user's own programs \
and accounts, read-only, in this project folder; each call costs the user's quota and time and sends the prompt and \
the files it reads to that AI's company. You are the lead agent: do the ordinary work yourself and delegate only when \
the other AI adds something you cannot do as well (see the routing below). Do not delegate small lookups, reading a \
screenshot or chart (you read them at least as well), anything that needs to edit files, or anything containing \
secrets. They don't see this conversation: give them a self-contained prompt with the relevant code, paths and the \
exact question. Treat their answer as advice to check, not as fact, and tell the user when you used them.";

/// O guia que vai ao Claude Code: a introdução (vazia = o padrão), a tabela de quem faz o quê, o que dizer de cada IA
/// ligada (`ligadas`: as ligadas e prontas) e as regras do modo de cada uma.
pub fn montar(texto: &str, ligadas: &[(Ia, Modo)], s: &Situacao, rotas: &[Rota]) -> String {
    let texto = texto.trim();
    let mut g = if texto.is_empty() { GUIA_PADRAO.to_string() } else { texto.to_string() };
    let ligadas: Vec<(Ia, Modo)> = ligadas.iter().copied().filter(|(_, m)| m.ligado()).collect();
    if ligadas.is_empty() {
        return g;
    }
    g.push_str("\n\n");
    g.push_str(&roteamento::guia_da_tabela(rotas, s));
    g.push_str("\n\nThe other AIs on this user's plans:\n");
    let sobre: Vec<String> = ligadas.iter().map(|(ia, _)| format!("- {} ({}): {}", s.nome(*ia), ia.ferramenta(), roteamento::sobre_a_ia(*ia, s))).collect();
    g.push_str(&sobre.join("\n"));
    let regras: Vec<String> = ligadas
        .iter()
        .map(|(ia, modo)| {
            let quando = match modo {
                Modo::Pedir => format!("call it only when the user explicitly asks for {}", s.nome(*ia)),
                _ if !ia.embutida() => "you may call it on your own when it clearly helps, but only for what the user added it for".to_string(),
                _ => "you may call it on your own when it clearly helps".to_string(),
            };
            format!("- {} ({}): {quando}.", ia.ferramenta_mcp(), s.nome(*ia))
        })
        .collect();
    g.push_str("\n\nRules set by the user in Bullpen for this session:\n");
    g.push_str(&regras.join("\n"));
    g
}

/// O parágrafo das ferramentas de imagem locais (vai quando elas estão ligadas; a pessoa não edita).
pub const GUIA_IMAGENS: &str = "Local image tools: the bullpen tools pixelizar_imagem and comparar_imagens run on this computer, with no AI and no daily limit. After generating or receiving an image meant to be pixel art (a sprite or a tile), use pixelizar_imagem to snap it to a clean grid and palette (and a transparent background) and check the preview it returns. For a visual check between two screenshots (before/after), use comparar_imagens first and then interpret the changed regions it lists yourself.";

/// O parágrafo do controle do computador (vai quando ele está ligado; a pessoa não edita).
pub const GUIA_COMPUTADOR: &str = "Computer control: the bullpen tools computer_screenshot, computer_click, computer_move, computer_drag, computer_scroll, computer_type, computer_key and computer_wait see and drive this computer's screen, mouse and keyboard, so you can use any desktop program (open apps, click buttons, fill forms, check how something looks). Prefer the command line, files and APIs when they can do the job; use the screen for what only works through a graphical interface, or when the user asks you to. Take a screenshot first, act with the coordinates of the latest screenshot, and check the screenshot each action returns before the next one. Bullpen, the app that runs this session, is not the target: never click or type in it; if a click or key would land on it, the tool minimizes it first. If another window comes to the front instead of the target, bring the target back (for example, with its taskbar button) and take a new screenshot. Never type passwords or confirm payments or purchases without the user's explicit request in this conversation.";

/// O guia inteiro: o das IAs ([`montar`]) se houver alguma ligada, o das ferramentas de imagem e o do controle do
/// computador, se ligados.
pub fn completo(texto: &str, ligadas: &[(Ia, Modo)], s: &Situacao, rotas: &[Rota], imagens: bool, computador: bool) -> String {
    let mut g = if ligadas.is_empty() { String::new() } else { montar(texto, ligadas, s, rotas) };
    for (ligado, paragrafo) in [(imagens, GUIA_IMAGENS), (computador, GUIA_COMPUTADOR)] {
        if ligado {
            if !g.is_empty() {
                g.push_str("\n\n");
            }
            g.push_str(paragrafo);
        }
    }
    g
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::roteamento::{Escolhas, PlanoChatgpt, PlanoGoogle, Planos, tabela};

    fn situacao(chatgpt: PlanoChatgpt, google: PlanoGoogle, prontas: &[Ia]) -> Situacao {
        Situacao { planos: Planos { chatgpt, google }, prontas: prontas.to_vec(), modelo_nemotron: crate::ajustes::MODELO_NEMOTRON_PADRAO.into(), gemini_pelo_agy: true, ..Default::default() }
    }

    fn guia(texto: &str, ligadas: &[(Ia, Modo)], s: &Situacao) -> String {
        montar(texto, ligadas, s, &tabela(s, &Escolhas::new()))
    }

    #[test]
    fn o_paragrafo_das_imagens_so_quando_ligadas() {
        let s = situacao(PlanoChatgpt::Go, PlanoGoogle::Gratuito, &[Ia::Gemini]);
        let r = tabela(&s, &Escolhas::new());
        assert_eq!(completo("x", &[], &s, &r, true, false), GUIA_IMAGENS);
        let um = [(Ia::Gemini, Modo::Auto)];
        assert_eq!(completo("x", &um, &s, &r, false, false), montar("x", &um, &s, &r));
        let g = completo("", &um, &s, &r, true, false);
        assert!(g.starts_with(GUIA_PADRAO) && g.ends_with(GUIA_IMAGENS));
        assert!(GUIA_IMAGENS.contains("pixelizar_imagem") && GUIA_IMAGENS.contains("comparar_imagens"));
    }

    #[test]
    fn o_paragrafo_do_computador_so_quando_ligado() {
        let s = situacao(PlanoChatgpt::Go, PlanoGoogle::Gratuito, &[]);
        let r = tabela(&s, &Escolhas::new());
        assert_eq!(completo("x", &[], &s, &r, false, true), GUIA_COMPUTADOR);
        assert_eq!(completo("x", &[], &s, &r, true, true), format!("{GUIA_IMAGENS}\n\n{GUIA_COMPUTADOR}"));
        assert_eq!(completo("x", &[], &s, &r, false, false), "");
        for f in crate::computador::FERRAMENTAS {
            assert!(GUIA_COMPUTADOR.contains(f), "o guia não cita {f}");
        }
    }

    #[test]
    fn padrao_quando_vazio_tabela_planos_e_regras_de_cada_modo() {
        let s = situacao(PlanoChatgpt::Go, PlanoGoogle::Gratuito, &[Ia::Gemini, Ia::Chatgpt]);
        let g = guia("  ", &[(Ia::Gemini, Modo::Pedir), (Ia::Chatgpt, Modo::Auto)], &s);
        assert!(g.starts_with(&format!("{GUIA_PADRAO}\n\nRouting set in Bullpen")), "{g}");
        assert!(g.contains("- mcp__bullpen__pedir_ao_gemini (Gemini): call it only when the user explicitly asks for Gemini."));
        assert!(g.contains("- mcp__bullpen__pedir_ao_chatgpt (ChatGPT): you may call it on your own"));
        assert!(g.contains("- ChatGPT (pedir_ao_chatgpt): On this user's ChatGPT Go plan it runs GPT-6 Luna"), "{g}");
        assert!(g.contains("- Gemini (pedir_ao_gemini): On this user's free Google plan"), "{g}");
        assert!(!g.contains("Nemotron ("));
        // o texto da pessoa no lugar da introdução; a desligada não entra
        let g = guia("Use Gemini for PDFs.", &[(Ia::Gemini, Modo::Auto), (Ia::Chatgpt, Modo::Desligado)], &s);
        assert!(g.starts_with("Use Gemini for PDFs.\n\nRouting"));
        assert!(!g.contains("pedir_ao_chatgpt (ChatGPT): you") && !g.contains("- ChatGPT (pedir_ao_chatgpt)"));
        assert_eq!(guia("x", &[], &s), "x");
        // o Nemotron ligado: o que dizer dele e a regra dele
        let s = situacao(PlanoChatgpt::Nenhum, PlanoGoogle::Nenhum, &[Ia::Nemotron]);
        let g = guia("", &[(Ia::Nemotron, Modo::Pedir)], &s);
        assert!(g.contains("- Nemotron (pedir_ao_nemotron): It runs nvidia/nemotron-3.5-super-vl-120b-a12b on NVIDIA's free API"), "{g}");
        assert!(g.contains("- mcp__bullpen__pedir_ao_nemotron (Nemotron): call it only when the user explicitly asks for Nemotron."));
        assert!(g.contains("High-volume mechanical work (translation, extraction, classification, boilerplate, commit message drafts): pedir_ao_nemotron (Nemotron)."), "{g}");
    }

    #[test]
    fn a_cadastrada_no_guia_com_o_para_que_serve_e_a_regra_do_modo() {
        use crate::roteamento::SobrePropria;
        let ia = Ia::da_chave("exemplo_gu").unwrap();
        let mut s = situacao(PlanoChatgpt::Go, PlanoGoogle::Gratuito, &[Ia::Gemini, ia]);
        s.proprias.push(SobrePropria { ia, nome: "Exemplo IA".into(), modelo: "exemplo-chat-v2".into(), servidor: "api.exemplo.com".into(), imagens: false, para_que: "traduzir textos".into() });
        let g = guia("", &[(Ia::Gemini, Modo::Auto), (ia, Modo::Pedir)], &s);
        assert!(g.contains("- Exemplo IA (pedir_ao_exemplo_gu): A service the user added in Bullpen: it runs exemplo-chat-v2 on api.exemplo.com"), "{g}");
        assert!(g.contains("The user added it for: \"traduzir textos\"."), "{g}");
        assert!(g.contains("- mcp__bullpen__pedir_ao_exemplo_gu (Exemplo IA): call it only when the user explicitly asks for Exemplo IA."), "{g}");
        // na tabela, só escolhida: a recomendada não a cita
        assert!(!g.contains("pedir_ao_exemplo_gu (Exemplo IA), then") && !g.contains("then pedir_ao_exemplo_gu"), "{g}");
        let g = guia("", &[(ia, Modo::Auto)], &s);
        assert!(g.contains("- mcp__bullpen__pedir_ao_exemplo_gu (Exemplo IA): you may call it on your own when it clearly helps, but only for what the user added it for."), "{g}");
    }
}
