//! "Quem faz o quê": que IA o Claude chama primeiro para cada tipo de tarefa (e qual depois, se a primeira falhar ou
//! estiver sem cota), a partir dos planos que a pessoa tem (Configurações > Outras IAs > Seus planos) e das IAs ligadas
//! e prontas. A recomendação é uma função pura ([`recomendada`]); a pessoa pode trocar a escolha de uma tarefa, e só a
//! troca fica gravada ([`Escolha`], pela chave da tarefa). O guia que vai ao Claude ([`crate::guia`]) e a ferramenta
//! `gerar_imagem` ([`crate::gerar`]) seguem a tabela que sai daqui ([`tabela`]).
//!
//! O que embasa a recomendação (pesquisa de dezembro de 2026, em boa parte de agregadores de benchmark e de terceiros):
//! o ChatGPT nos planos Gratuito e Go só tem o GPT-6 Luna pelo Codex (rápido, mas fraco em código) e não gera imagem no
//! Gratuito (no Go, não está claro); no Plus e no Pro tem o GPT-6.2 Sol e Astra (topo em código) e gera imagem com fundo
//! transparente. O Gemini no plano gratuito e no AI Plus é o Gemini 4 Hydrogen (melhor em código que o Luna, 1 milhão de
//! tokens de contexto, lê PDF, vídeo e áudio, gera imagem pelo Nano Banana do Antigravity CLI); no AI Pro e no AI Ultra
//! há mais cota e, segundo fontes de terceiros, modelos mais fortes. O Nemotron é grátis, rápido e fraco: trabalho em
//! volume; pelo Codex só passam imagens (anexadas), nunca vídeo nem áudio.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ajustes::Cli;
use crate::{Ajustes, Ia};

/// O plano do ChatGPT da pessoa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanoChatgpt {
    /// Sem conta: o ChatGPT fica fora da tabela (mesmo ligado).
    Nenhum,
    #[default]
    Gratuito,
    Go,
    Plus,
    Pro,
}

impl PlanoChatgpt {
    pub const TODOS: [PlanoChatgpt; 5] = [PlanoChatgpt::Nenhum, PlanoChatgpt::Gratuito, PlanoChatgpt::Go, PlanoChatgpt::Plus, PlanoChatgpt::Pro];

    pub fn chave(self) -> &'static str {
        match self {
            PlanoChatgpt::Nenhum => "nenhum",
            PlanoChatgpt::Gratuito => "gratuito",
            PlanoChatgpt::Go => "go",
            PlanoChatgpt::Plus => "plus",
            PlanoChatgpt::Pro => "pro",
        }
    }

    pub fn da_chave(k: &str) -> Option<PlanoChatgpt> {
        PlanoChatgpt::TODOS.into_iter().find(|p| p.chave() == k)
    }

    /// O nome que aparece (passar por `traducao::traduzir`: "Nenhum" e "Gratuito" se traduzem; o resto é marca).
    pub fn nome(self) -> &'static str {
        match self {
            PlanoChatgpt::Nenhum => tm!("Nenhum"),
            PlanoChatgpt::Gratuito => tm!("Gratuito"),
            PlanoChatgpt::Go => "Go",
            PlanoChatgpt::Plus => "Plus",
            PlanoChatgpt::Pro => "Pro",
        }
    }

    /// O nome em inglês, para o guia do Claude.
    fn ingles(self) -> &'static str {
        match self {
            PlanoChatgpt::Nenhum => "no",
            PlanoChatgpt::Gratuito => "Free",
            PlanoChatgpt::Go => "Go",
            PlanoChatgpt::Plus => "Plus",
            PlanoChatgpt::Pro => "Pro",
        }
    }

    /// O Plus e o Pro: o GPT-6.2 (Sol, Astra) e a geração de imagem.
    pub fn forte(self) -> bool {
        matches!(self, PlanoChatgpt::Plus | PlanoChatgpt::Pro)
    }
}

/// O plano do Google (o do Antigravity CLI) da pessoa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanoGoogle {
    /// Sem conta: o Gemini fica fora da tabela (mesmo ligado).
    Nenhum,
    #[default]
    Gratuito,
    AiPlus,
    AiPro,
    AiUltra,
}

impl PlanoGoogle {
    pub const TODOS: [PlanoGoogle; 5] = [PlanoGoogle::Nenhum, PlanoGoogle::Gratuito, PlanoGoogle::AiPlus, PlanoGoogle::AiPro, PlanoGoogle::AiUltra];

    pub fn chave(self) -> &'static str {
        match self {
            PlanoGoogle::Nenhum => "nenhum",
            PlanoGoogle::Gratuito => "gratuito",
            PlanoGoogle::AiPlus => "aiPlus",
            PlanoGoogle::AiPro => "aiPro",
            PlanoGoogle::AiUltra => "aiUltra",
        }
    }

    pub fn da_chave(k: &str) -> Option<PlanoGoogle> {
        PlanoGoogle::TODOS.into_iter().find(|p| p.chave() == k)
    }

    /// O nome que aparece (passar por `traducao::traduzir`).
    pub fn nome(self) -> &'static str {
        match self {
            PlanoGoogle::Nenhum => tm!("Nenhum"),
            PlanoGoogle::Gratuito => tm!("Gratuito"),
            PlanoGoogle::AiPlus => "AI Plus",
            PlanoGoogle::AiPro => "AI Pro",
            PlanoGoogle::AiUltra => "AI Ultra",
        }
    }

    fn ingles(self) -> &'static str {
        match self {
            PlanoGoogle::Nenhum => "no",
            PlanoGoogle::Gratuito => "free",
            PlanoGoogle::AiPlus => "Google AI Plus",
            PlanoGoogle::AiPro => "Google AI Pro",
            PlanoGoogle::AiUltra => "Google AI Ultra",
        }
    }

    /// O AI Pro e o AI Ultra: mais cota e, segundo terceiros, modelos mais fortes.
    pub fn forte(self) -> bool {
        matches!(self, PlanoGoogle::AiPro | PlanoGoogle::AiUltra)
    }
}

/// Os planos da pessoa (a NVIDIA não tem plano: vale a chave no ambiente).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Planos {
    pub chatgpt: PlanoChatgpt,
    pub google: PlanoGoogle,
}

/// Os tipos de tarefa da tabela.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tarefa {
    /// Uma segunda opinião numa revisão de código ou num desenho.
    SegundaOpiniao,
    /// Ler e resumir muita coisa: pastas grandes, logs longos, arquivos enormes.
    LerMuito,
    /// Gerar ou editar uma imagem (a ferramenta `gerar_imagem`).
    GerarImagem,
    /// Entender PDF, vídeo e áudio.
    Midia,
    /// Trabalho mecânico em volume: tradução, extração, classificação, texto padrão, rascunho de commit.
    Volume,
}

impl Tarefa {
    pub const TODAS: [Tarefa; 5] = [Tarefa::SegundaOpiniao, Tarefa::LerMuito, Tarefa::GerarImagem, Tarefa::Midia, Tarefa::Volume];

    /// A chave nos arquivos.
    pub fn chave(self) -> &'static str {
        match self {
            Tarefa::SegundaOpiniao => "segunda_opiniao",
            Tarefa::LerMuito => "ler_muito",
            Tarefa::GerarImagem => "gerar_imagem",
            Tarefa::Midia => "midia",
            Tarefa::Volume => "volume",
        }
    }

    pub fn da_chave(k: &str) -> Option<Tarefa> {
        Tarefa::TODAS.into_iter().find(|t| t.chave() == k)
    }

    /// O nome que aparece (passar por `traducao::traduzir`).
    pub fn nome(self) -> &'static str {
        match self {
            Tarefa::SegundaOpiniao => tm!("Segunda opinião (revisão de código, desenho)"),
            Tarefa::LerMuito => tm!("Ler muita coisa (pastas grandes, logs longos, arquivos enormes)"),
            Tarefa::GerarImagem => tm!("Gerar imagem"),
            Tarefa::Midia => tm!("PDF, vídeo e áudio"),
            Tarefa::Volume => tm!("Trabalho em volume (traduzir, extrair, classificar, texto padrão, commits)"),
        }
    }

    /// Em inglês, para o guia do Claude.
    fn ingles(self) -> &'static str {
        match self {
            Tarefa::SegundaOpiniao => "An independent second opinion on a code review, a design or a hard decision",
            Tarefa::LerMuito => "Reading or summarizing a lot (big folders, long logs, huge files) without filling your own context",
            Tarefa::GerarImagem => "Generating or editing an image",
            Tarefa::Midia => "Understanding PDF, video or audio files",
            Tarefa::Volume => "High-volume mechanical work (translation, extraction, classification, boilerplate, commit message drafts)",
        }
    }

    /// As IAs na ordem de preferência para a tarefa, pelos planos (a [`recomendada`] pega as duas primeiras que
    /// podem).
    fn ordem(self, planos: &Planos) -> Vec<Ia> {
        use Ia::*;
        match self {
            Tarefa::SegundaOpiniao if planos.chatgpt.forte() => vec![Chatgpt, Gemini, Nemotron],
            Tarefa::SegundaOpiniao if planos.google != PlanoGoogle::Nenhum => vec![Gemini, Chatgpt, Nemotron],
            Tarefa::SegundaOpiniao => vec![Chatgpt, Nemotron, Gemini],
            Tarefa::LerMuito => vec![Gemini, Nemotron, Chatgpt],
            Tarefa::GerarImagem if planos.chatgpt.forte() => vec![Chatgpt, Gemini],
            Tarefa::GerarImagem => vec![Gemini, Chatgpt],
            Tarefa::Midia => vec![Gemini, Nemotron],
            Tarefa::Volume => vec![Nemotron, Gemini, Chatgpt],
        }
    }
}

/// A escolha da pessoa para uma tarefa (no lugar da recomendada): a principal e a alternativa (`None` = nenhuma).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Escolha {
    pub principal: Option<Ia>,
    pub alternativa: Option<Ia>,
}

/// As escolhas da pessoa, pela chave da tarefa (só as trocadas; o resto segue a recomendada).
pub type Escolhas = BTreeMap<String, Escolha>;

/// O modelo do Nemotron vê imagens? (O Super VL e o Nano Omni; pelo Codex, só as imagens anexadas passam.)
pub fn nemotron_ve_imagem(modelo: &str) -> bool {
    let m = modelo.to_ascii_lowercase();
    m.contains("-vl") || m.contains("omni")
}

/// O que se sabe para escolher: os planos, as IAs ligadas e prontas, o modelo do Nemotron e se o Gemini vai pelo
/// Antigravity CLI (o Gemini CLI não gera imagem).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Situacao {
    pub planos: Planos,
    /// As IAs ligadas (em qualquer modo) e prontas (o programa e, no Nemotron, a chave).
    pub prontas: Vec<Ia>,
    pub modelo_nemotron: String,
    pub gemini_pelo_agy: bool,
}

impl Situacao {
    /// A situação dos ajustes, com as IAs prontas e o programa achado de cada uma.
    pub fn de<'a>(ajustes: &Ajustes, prontas: impl IntoIterator<Item = (Ia, &'a Path)>) -> Situacao {
        let mut s = Situacao { planos: ajustes.planos, modelo_nemotron: ajustes.modelo_nemotron().to_string(), ..Default::default() };
        for (ia, programa) in prontas {
            if !s.prontas.contains(&ia) {
                s.prontas.push(ia);
            }
            if ia == Ia::Gemini {
                s.gemini_pelo_agy = Cli::do_caminho(ia, programa) == Cli::Antigravity;
            }
        }
        s
    }

    /// A IA serve para a tarefa, pelos planos e pelo que ela sabe fazer (pronta ou não).
    pub fn serve(&self, ia: Ia, tarefa: Tarefa) -> bool {
        let tem_conta = match ia {
            Ia::Chatgpt => self.planos.chatgpt != PlanoChatgpt::Nenhum,
            Ia::Gemini => self.planos.google != PlanoGoogle::Nenhum,
            Ia::Nemotron => true,
        };
        tem_conta
            && match (tarefa, ia) {
                // o Gratuito do ChatGPT não gera imagem; o Gemini só pelo Antigravity CLI; o Nemotron nunca
                (Tarefa::GerarImagem, Ia::Chatgpt) => self.planos.chatgpt != PlanoChatgpt::Gratuito,
                (Tarefa::GerarImagem, Ia::Gemini) => self.gemini_pelo_agy,
                (Tarefa::GerarImagem, Ia::Nemotron) => false,
                // o Codex não lê PDF, vídeo nem áudio; o Nemotron só com um modelo que vê imagem
                (Tarefa::Midia, Ia::Chatgpt) => false,
                (Tarefa::Midia, Ia::Nemotron) => nemotron_ve_imagem(&self.modelo_nemotron),
                _ => true,
            }
    }

    /// A IA pode fazer a tarefa agora: pronta e servindo.
    pub fn pode(&self, ia: Ia, tarefa: Tarefa) -> bool {
        self.prontas.contains(&ia) && self.serve(ia, tarefa)
    }

    /// As IAs que podem fazer a tarefa agora (as escolhas que as Configurações oferecem), na ordem de [`Ia::TODAS`].
    pub fn opcoes(&self, tarefa: Tarefa) -> Vec<Ia> {
        Ia::TODAS.into_iter().filter(|ia| self.pode(*ia, tarefa)).collect()
    }

    /// Um aviso sobre a IA nesta tarefa (passar por `traducao::traduzir`).
    pub fn aviso(&self, ia: Ia, tarefa: Tarefa) -> Option<&'static str> {
        (tarefa == Tarefa::GerarImagem && ia == Ia::Chatgpt && self.planos.chatgpt == PlanoChatgpt::Go).then_some(tm!("No plano Go, o ChatGPT pode não gerar imagem."))
    }
}

/// Uma linha da tabela, já valendo: a IA principal e a alternativa (só as que podem agora), se é a recomendada e por
/// quê.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rota {
    pub tarefa: Tarefa,
    pub principal: Option<Ia>,
    pub alternativa: Option<Ia>,
    /// Segue a recomendação (sem escolha gravada).
    pub recomendada: bool,
    /// Por quê (passar por `traducao::traduzir`).
    pub motivo: &'static str,
}

impl Rota {
    /// A principal e depois a alternativa (as que houver).
    pub fn ordem(&self) -> Vec<Ia> {
        self.principal.into_iter().chain(self.alternativa).collect()
    }
}

/// Por que a recomendação ficou assim (o que pesa é a principal).
fn motivo(tarefa: Tarefa, principal: Option<Ia>, s: &Situacao) -> &'static str {
    use Ia::*;
    match (tarefa, principal) {
        (Tarefa::GerarImagem, None) => tm!("Nenhuma IA pronta gera imagem: o ChatGPT precisa do plano Go ou acima; o Gemini, do Antigravity CLI."),
        (_, None) => tm!("Nenhuma IA pronta para isto: o Claude faz sozinho."),
        (Tarefa::SegundaOpiniao, Some(Chatgpt)) if s.planos.chatgpt.forte() => {
            tm!("O ChatGPT Plus ou Pro tem o GPT-6.2 (Sol, Astra), de outra família e no topo em código: erra em coisas diferentes do Claude.")
        }
        (Tarefa::SegundaOpiniao, Some(Chatgpt)) => tm!("O ChatGPT do seu plano é o GPT-6 Luna: rápido, mas fraco; serve para conferir, não como a opinião principal."),
        (Tarefa::SegundaOpiniao, Some(Gemini)) => tm!("O Gemini vai melhor em código que o GPT-6 Luna, o modelo dos planos Gratuito e Go do ChatGPT."),
        (Tarefa::SegundaOpiniao, Some(Nemotron)) => tm!("Só o Nemotron está pronto: uma opinião extra barata (o Ultra é o melhor dele em texto)."),
        (Tarefa::LerMuito, Some(Gemini)) => tm!("O Gemini lê até 1 milhão de tokens de uma vez, rápido, e com a cota do Google (poupa a do Claude)."),
        (Tarefa::LerMuito, Some(Nemotron)) => tm!("O Nemotron tem contexto longo e é grátis, mas é um agente mais fraco."),
        (Tarefa::LerMuito, Some(Chatgpt)) => tm!("Só o ChatGPT está pronto para isto."),
        (Tarefa::GerarImagem, Some(Chatgpt)) => tm!("O ChatGPT (pelo Codex) faz fundo transparente de verdade e edita a partir de uma referência; cada imagem gasta de 3 a 5 vezes a cota de um pedido."),
        (Tarefa::GerarImagem, Some(_)) => tm!("O Gemini gera pelo Nano Banana do Antigravity CLI: JPEG sem fundo transparente e cota pequena (o pixelizar_imagem tira o fundo depois)."),
        (Tarefa::Midia, Some(Gemini)) => tm!("O Gemini lê PDF, vídeo e áudio (o Claude e o Codex não leem vídeo nem áudio)."),
        (Tarefa::Midia, Some(_)) => tm!("O Nemotron (Super VL ou Nano Omni) vê só as imagens anexadas: vídeo, áudio e PDF não passam pelo Codex."),
        (Tarefa::Volume, Some(Nemotron)) => tm!("O Nemotron é grátis e rápido para trabalho mecânico e não gasta as cotas pagas."),
        (Tarefa::Volume, Some(Gemini)) => tm!("O Gemini é rápido e tem cota própria."),
        (Tarefa::Volume, Some(Chatgpt)) => tm!("O ChatGPT (o GPT-6 Luna nos planos Gratuito e Go) é rápido para trabalho mecânico."),
    }
}

/// A recomendação para a tarefa: as duas primeiras IAs da ordem dela que podem agora.
pub fn recomendada(tarefa: Tarefa, s: &Situacao) -> Rota {
    let mut v = tarefa.ordem(&s.planos).into_iter().filter(|ia| s.pode(*ia, tarefa));
    let (principal, alternativa) = (v.next(), v.next());
    Rota { tarefa, principal, alternativa, recomendada: true, motivo: motivo(tarefa, principal, s) }
}

/// A linha que vale para a tarefa: a escolha da pessoa (só com as IAs que podem agora; sem a principal, a alternativa
/// sobe) ou a recomendada.
pub fn rota(tarefa: Tarefa, s: &Situacao, escolhas: &Escolhas) -> Rota {
    let Some(e) = escolhas.get(tarefa.chave()) else { return recomendada(tarefa, s) };
    let mut v = e.principal.into_iter().chain(e.alternativa).filter(|ia| s.pode(*ia, tarefa));
    let principal = v.next();
    let alternativa = v.next().filter(|a| Some(*a) != principal);
    Rota { tarefa, principal, alternativa, recomendada: false, motivo: tm!("Escolhida por você.") }
}

/// A tabela inteira, na ordem de [`Tarefa::TODAS`].
pub fn tabela(s: &Situacao, escolhas: &Escolhas) -> Vec<Rota> {
    Tarefa::TODAS.into_iter().map(|t| rota(t, s, escolhas)).collect()
}

/// A ferramenta que o Claude chama para a IA nesta tarefa (na imagem, a `gerar_imagem`).
fn ferramenta(tarefa: Tarefa, ia: Ia) -> &'static str {
    if tarefa == Tarefa::GerarImagem { crate::gerar::FERRAMENTA } else { ia.ferramenta() }
}

/// A seção do guia com a tabela (em inglês, para o Claude): para cada tarefa, quem chamar primeiro e depois.
pub fn guia_da_tabela(rotas: &[Rota]) -> String {
    let mut linhas = vec!["Routing set in Bullpen from the user's plans (who to ask for what; the second one is the fallback when the first fails or is over quota):".to_string()];
    for r in rotas {
        let desc = r.tarefa.ingles();
        let linha = match (r.tarefa, r.principal, r.alternativa) {
            (Tarefa::GerarImagem, None, _) => format!("- {desc}: no other AI can do it for this user; say so instead of trying."),
            (_, None, _) => format!("- {desc}: no other AI is set up for this; do it yourself."),
            (Tarefa::GerarImagem, Some(p), a) => {
                let depois = a.map(|a| format!(", then {} if that fails", a.nome())).unwrap_or_default();
                format!(
                    "- {desc}: call {} (it uses {}{depois}). It never makes exact pixel art: for sprites or tiles, run pixelizar_imagem on the result.",
                    crate::gerar::FERRAMENTA,
                    p.nome()
                )
            }
            (t, Some(p), a) => {
                let mut l = format!("- {desc}: {} ({})", ferramenta(t, p), p.nome());
                if let Some(a) = a {
                    l.push_str(&format!(", then {} ({})", ferramenta(t, a), a.nome()));
                }
                if t == Tarefa::Midia {
                    l.push_str("; pass the files in `paths`");
                }
                l.push('.');
                l
            }
        };
        linhas.push(linha);
    }
    linhas.join("\n")
}

/// Uma frase sobre o modelo do Nemotron escolhido (em inglês).
fn sobre_o_modelo_do_nemotron(modelo: &str) -> &'static str {
    let m = modelo.to_ascii_lowercase();
    if m.contains("ultra") {
        "Nemotron 3 Ultra: its strongest text reasoning; output capped at about 32K tokens."
    } else if m.contains("-vl") {
        "Nemotron 3.5 Super VL: also sees images listed in `paths` (attached), clearly below you, ChatGPT and Gemini at vision."
    } else if m.contains("omni") {
        "Nemotron 3 Nano Omni: also sees images listed in `paths` (attached); audio and video do not pass through the Codex CLI."
    } else if m.contains("lightning") {
        "Nemotron 3.5 Lightning: small and very fast; only for trivial tasks (classify, extract, short summaries)."
    } else {
        ""
    }
}

/// O que dizer ao Claude sobre a IA no plano da pessoa (em inglês; vai no guia e na descrição da ferramenta).
pub fn sobre_a_ia(ia: Ia, s: &Situacao) -> String {
    match ia {
        Ia::Chatgpt => match s.planos.chatgpt {
            p if p.forte() => format!(
                "On this user's ChatGPT {} plan it runs GPT-6.2 Sol (Astra when quota allows): top tier at code review, architecture, tricky algorithms and math, and a different model family, so its mistakes differ from yours. It uses the user's 5-hour and weekly quota: prefer one well-specified call over several small ones.",
                p.ingles()
            ),
            PlanoChatgpt::Nenhum => "The user set no ChatGPT plan in Bullpen: it may not work.".to_string(),
            p => format!("On this user's ChatGPT {} plan it runs GPT-6 Luna: fast but weaker; use it for quick checks, not as the main second opinion.", p.ingles()),
        },
        Ia::Gemini => match s.planos.google {
            p if p.forte() => format!(
                "On this user's {} plan it has a larger quota and may use stronger Gemini 4 models: good for skimming very large inputs (up to about 1M tokens) without filling your own context, PDFs, video and audio, Google Search grounding, and a solid second reader of code.",
                p.ingles()
            ),
            PlanoGoogle::Nenhum => "The user set no Google plan in Bullpen: it may not work.".to_string(),
            p => format!(
                "On this user's {} Google plan it runs Gemini 4 Hydrogen with a small weekly quota: good for skimming very large inputs (up to about 1M tokens) without filling your own context, PDFs, video and audio, and Google Search grounding; weaker than you at hard code review, so do not spend it on tasks you can do.",
                p.ingles()
            ),
        },
        Ia::Nemotron => {
            let mut t = format!(
                "It runs {} on NVIDIA's free API with the user's key (about 40 requests per minute; NVIDIA's trial terms allow using the content to improve its products, so never send secrets or personal data). Use it to save the user's paid quotas, not for final decisions.",
                s.modelo_nemotron
            );
            let m = sobre_o_modelo_do_nemotron(&s.modelo_nemotron);
            if !m.is_empty() {
                t.push(' ');
                t.push_str(m);
            }
            t
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn situacao(chatgpt: PlanoChatgpt, google: PlanoGoogle, prontas: &[Ia], modelo: &str) -> Situacao {
        Situacao { planos: Planos { chatgpt, google }, prontas: prontas.to_vec(), modelo_nemotron: modelo.into(), gemini_pelo_agy: true }
    }

    const SUPER_VL: &str = crate::ajustes::MODELO_NEMOTRON_PADRAO;
    const ULTRA: &str = "nvidia/nemotron-3-ultra-550b-a55b";

    fn par(r: &Rota) -> (Option<Ia>, Option<Ia>) {
        (r.principal, r.alternativa)
    }

    #[test]
    fn o_caso_go_gratuito_e_a_chave_da_nvidia() {
        use Ia::*;
        let s = situacao(PlanoChatgpt::Go, PlanoGoogle::Gratuito, &Ia::TODAS, SUPER_VL);
        let t = tabela(&s, &Escolhas::new());
        let pares: Vec<_> = t.iter().map(par).collect();
        assert_eq!(
            pares,
            [
                // o Hydrogen ganha do Luna em código
                (Some(Gemini), Some(Chatgpt)),
                (Some(Gemini), Some(Nemotron)),
                // a imagem: o Gemini; o ChatGPT no Go como alternativa (com aviso)
                (Some(Gemini), Some(Chatgpt)),
                // o Super VL vê imagens: a alternativa da mídia
                (Some(Gemini), Some(Nemotron)),
                (Some(Nemotron), Some(Gemini)),
            ]
        );
        assert!(t.iter().all(|r| r.recomendada));
        assert!(s.aviso(Chatgpt, Tarefa::GerarImagem).is_some());
        assert!(s.aviso(Gemini, Tarefa::GerarImagem).is_none());
        assert!(t[0].motivo.contains("GPT-6 Luna"));
        // com o Ultra, a mídia fica sem alternativa
        let s = situacao(PlanoChatgpt::Go, PlanoGoogle::Gratuito, &Ia::TODAS, ULTRA);
        assert_eq!(par(&recomendada(Tarefa::Midia, &s)), (Some(Gemini), None));
    }

    #[test]
    fn o_caso_plus_e_ai_pro() {
        use Ia::*;
        let s = situacao(PlanoChatgpt::Plus, PlanoGoogle::AiPro, &Ia::TODAS, ULTRA);
        let pares: Vec<_> = tabela(&s, &Escolhas::new()).iter().map(par).collect();
        assert_eq!(
            pares,
            [(Some(Chatgpt), Some(Gemini)), (Some(Gemini), Some(Nemotron)), (Some(Chatgpt), Some(Gemini)), (Some(Gemini), None), (Some(Nemotron), Some(Gemini))]
        );
        assert!(recomendada(Tarefa::SegundaOpiniao, &s).motivo.contains("GPT-6.2"));
        assert!(s.aviso(Chatgpt, Tarefa::GerarImagem).is_none());
    }

    #[test]
    fn nada_instalado_e_os_planos_que_tiram_a_ia() {
        use Ia::*;
        let s = situacao(PlanoChatgpt::Nenhum, PlanoGoogle::Nenhum, &[], SUPER_VL);
        for r in tabela(&s, &Escolhas::new()) {
            assert_eq!(par(&r), (None, None));
        }
        assert!(recomendada(Tarefa::GerarImagem, &s).motivo.contains("gera imagem"));
        assert!(recomendada(Tarefa::Volume, &s).motivo.contains("sozinho"));
        // o ChatGPT instalado sem plano: fora; no Gratuito, não gera imagem
        let mut s = situacao(PlanoChatgpt::Nenhum, PlanoGoogle::Nenhum, &[Chatgpt, Gemini], SUPER_VL);
        assert_eq!(par(&recomendada(Tarefa::SegundaOpiniao, &s)), (None, None));
        s.planos.chatgpt = PlanoChatgpt::Gratuito;
        assert_eq!(par(&recomendada(Tarefa::SegundaOpiniao, &s)), (Some(Chatgpt), None));
        assert_eq!(par(&recomendada(Tarefa::GerarImagem, &s)), (None, None));
        assert_eq!(s.opcoes(Tarefa::GerarImagem), []);
        // o Gemini pelo Gemini CLI não gera imagem
        s.planos.google = PlanoGoogle::Gratuito;
        s.gemini_pelo_agy = false;
        assert_eq!(par(&recomendada(Tarefa::GerarImagem, &s)), (None, None));
        s.gemini_pelo_agy = true;
        assert_eq!(par(&recomendada(Tarefa::GerarImagem, &s)), (Some(Gemini), None));
    }

    #[test]
    fn a_escolha_da_pessoa_vale_com_as_ias_que_podem() {
        use Ia::*;
        let s = situacao(PlanoChatgpt::Go, PlanoGoogle::Gratuito, &[Chatgpt, Gemini], SUPER_VL);
        let mut e = Escolhas::new();
        e.insert("volume".into(), Escolha { principal: Some(Chatgpt), alternativa: None });
        // o Nemotron escolhido não está pronto: a alternativa sobe
        e.insert("segunda_opiniao".into(), Escolha { principal: Some(Nemotron), alternativa: Some(Chatgpt) });
        // a mesma nas duas: uma só
        e.insert("ler_muito".into(), Escolha { principal: Some(Gemini), alternativa: Some(Gemini) });
        let t = tabela(&s, &e);
        assert_eq!((par(&t[4]), t[4].recomendada), ((Some(Chatgpt), None), false));
        assert_eq!(par(&t[0]), (Some(Chatgpt), None));
        assert_eq!(par(&t[1]), (Some(Gemini), None));
        assert!(t[2].recomendada && t[3].recomendada);
        assert_eq!(t[4].motivo, "Escolhida por você.");
        // de ida e volta (só as trocadas ficam gravadas)
        let j = serde_json::to_string(&e).unwrap();
        assert!(j.contains("\"volume\":{\"principal\":\"chatgpt\",\"alternativa\":null}"), "{j}");
        assert_eq!(serde_json::from_str::<Escolhas>(&j).unwrap(), e);
    }

    #[test]
    fn as_chaves_e_a_secao_do_guia() {
        for t in Tarefa::TODAS {
            assert_eq!(Tarefa::da_chave(t.chave()), Some(t));
        }
        for p in PlanoChatgpt::TODOS {
            assert_eq!(PlanoChatgpt::da_chave(p.chave()), Some(p));
        }
        for p in PlanoGoogle::TODOS {
            assert_eq!(PlanoGoogle::da_chave(p.chave()), Some(p));
            assert_eq!(serde_json::to_value(p).unwrap(), p.chave());
        }
        assert_eq!(serde_json::to_value(PlanoChatgpt::Plus).unwrap(), "plus");
        let s = situacao(PlanoChatgpt::Go, PlanoGoogle::Gratuito, &Ia::TODAS, SUPER_VL);
        let g = guia_da_tabela(&tabela(&s, &Escolhas::new()));
        assert!(g.contains("- An independent second opinion on a code review, a design or a hard decision: pedir_ao_gemini (Gemini), then pedir_ao_chatgpt (ChatGPT)."), "{g}");
        assert!(g.contains("- Generating or editing an image: call gerar_imagem (it uses Gemini, then ChatGPT if that fails)."), "{g}");
        assert!(g.contains("pedir_ao_nemotron (Nemotron); pass the files in `paths`."), "{g}");
        let nada = guia_da_tabela(&tabela(&situacao(PlanoChatgpt::Nenhum, PlanoGoogle::Nenhum, &[], ULTRA), &Escolhas::new()));
        assert!(nada.contains("Generating or editing an image: no other AI can do it") && nada.contains("do it yourself"));
        // o que se diz de cada IA muda com o plano
        assert!(sobre_a_ia(Ia::Chatgpt, &s).contains("ChatGPT Go plan it runs GPT-6 Luna"));
        assert!(sobre_a_ia(Ia::Gemini, &s).contains("free Google plan it runs Gemini 4 Hydrogen"));
        assert!(sobre_a_ia(Ia::Nemotron, &s).contains("Super VL"));
        let forte = situacao(PlanoChatgpt::Pro, PlanoGoogle::AiUltra, &Ia::TODAS, ULTRA);
        assert!(sobre_a_ia(Ia::Chatgpt, &forte).contains("ChatGPT Pro plan it runs GPT-6.2 Sol"));
        assert!(sobre_a_ia(Ia::Gemini, &forte).contains("Google AI Ultra plan"));
        assert!(sobre_a_ia(Ia::Nemotron, &forte).contains("32K"));
        assert!(nemotron_ve_imagem("nvidia/nemotron-3-nano-omni-30b-a3b-reasoning") && !nemotron_ve_imagem(ULTRA));
    }
}
