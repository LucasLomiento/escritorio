//! ↑/↓ na caixa da conversa nativa passeiam pelos prompts já digitados, como no Claude Code (o CLI e a extensão do VS
//! Code): primeiro os desta conversa (os do transcript, inclusive os de antes de reabrir o app, e os mandados por esta
//! caixa), depois os do projeto no `history.jsonl` das contas (o histórico do ↑ do CLI; só lido). O que estava digitado
//! fica guardado ao começar a subir e volta descendo além do mais novo.

use super::Item;
use nucleo::prompts::{sem_imagens, PromptDoHistorico};
use nucleo::tipos::TerminalEntry;

/// Os prompts desta conversa no log (as suas mensagens: sem resultados de ferramenta, avisos do sistema, mensagens
/// internas nem a saída dos comandos, que o leitor do transcript já separa), do mais antigo ao mais novo, com a hora.
/// Os que o leitor cortou (muito longos, terminam em "…") ficam de fora; as imagens coladas não voltam.
pub fn prompts_do_log(itens: &[Item]) -> Vec<(i64, String)> {
    itens
        .iter()
        .filter_map(|it| match it {
            Item::Entrada { entry: TerminalEntry::User { at, text, .. }, .. } if !text.ends_with("\n…") => Some((*at, sem_imagens(text))),
            _ => None,
        })
        .filter(|(_, t)| !t.is_empty())
        .collect()
}

/// A lista do ↑, do mais novo ao mais antigo, sem repetir iguais seguidos: a conversa (`conversa`, o log e o que foi
/// mandado daqui, postos pela hora) e depois o projeto (do mais antigo ao mais novo, como vem do `history.jsonl`; sem
/// os da própria `sessao`, que já vieram do transcript).
pub fn montar(mut conversa: Vec<(i64, String)>, projeto: Vec<PromptDoHistorico>, sessao: Option<&str>) -> Vec<String> {
    conversa.sort_by_key(|(at, _)| *at);
    let da_conversa = conversa.into_iter().rev().map(|(_, t)| t);
    let do_projeto = projeto.into_iter().rev().filter(|p| sessao.is_none() || p.sessao.as_deref() != sessao).map(|p| p.texto);
    let mut lista: Vec<String> = Vec::new();
    for t in da_conversa.chain(do_projeto) {
        if t.trim().is_empty() || lista.last().is_some_and(|u| u.trim() == t.trim()) {
            continue;
        }
        lista.push(t);
    }
    lista
}

/// Um passeio pelo histórico, do ↑ que começou até voltar ao rascunho.
#[derive(Debug)]
pub struct Percurso {
    /// Do mais novo ao mais antigo.
    lista: Vec<String>,
    /// Onde está (`None`: ainda no rascunho).
    pos: Option<usize>,
    /// O que estava na caixa ao começar a subir.
    rascunho: String,
}

impl Percurso {
    pub fn novo(lista: Vec<String>, rascunho: String) -> Self {
        Self { lista, pos: None, rascunho }
    }

    /// ↑: o prompt anterior (`None` no mais antigo: fica onde está).
    pub fn subir(&mut self) -> Option<&str> {
        let prox = self.pos.map_or(0, |i| i + 1);
        let t = self.lista.get(prox)?;
        self.pos = Some(prox);
        Some(t)
    }

    /// ↓: o prompt seguinte; além do mais novo, o rascunho (e o passeio acaba: `terminou`).
    pub fn descer(&mut self) -> Option<&str> {
        match self.pos? {
            0 => {
                self.pos = None;
                Some(&self.rascunho)
            }
            i => {
                self.pos = Some(i - 1);
                Some(&self.lista[i - 1])
            }
        }
    }

    /// Voltou ao rascunho.
    pub fn terminou(&self) -> bool {
        self.pos.is_none()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn usuario(id: &str, at: i64, text: &str) -> Item {
        let entry = TerminalEntry::User { id: id.into(), at, text: text.into() };
        Item::Entrada { key: format!("user:{id}"), entry }
    }

    fn do_projeto(texto: &str, at: i64, sessao: &str) -> PromptDoHistorico {
        PromptDoHistorico { texto: texto.into(), at, sessao: Some(sessao.into()) }
    }

    #[test]
    fn so_os_prompts_do_log_sem_imagens_nem_cortados() {
        let sistema = Item::Entrada { key: "system:s".into(), entry: TerminalEntry::System { id: "s".into(), at: 2, text: "Saída de /context".into(), detail: None, level: None } };
        let resposta = Item::Entrada { key: "assistant:a".into(), entry: TerminalEntry::Assistant { id: "a".into(), at: 3, text: "feito".into() } };
        let resultado = TerminalEntry::Result { id: "r".into(), at: 4, tool_use_id: "t".into(), text: "ok".into(), error: false, truncated: false };
        let itens = vec![
            usuario("1", 1, "arruma o login"),
            sistema,
            resposta,
            Item::Avulso { key: "result:r".into(), result: resultado },
            usuario("2", 5, "olha [Image #1]"),
            usuario("3", 6, "[imagem]"),
            usuario("4", 7, "muito longo\n…"),
            usuario("5", 8, "/context"),
        ];
        assert_eq!(prompts_do_log(&itens), [(1, "arruma o login".to_string()), (5, "olha".into()), (8, "/context".into())]);
    }

    #[test]
    fn conversa_primeiro_depois_o_projeto_sem_repetir_seguidos() {
        // o "oi" mandado daqui (na memória) e o mesmo do transcript, logo depois: um só
        let conversa = vec![(10, "primeiro".to_string()), (30, "oi".into()), (20, "segundo".into()), (31, "oi".into())];
        let projeto = vec![do_projeto("antigo", 1, "outra"), do_projeto("primeiro", 9, "esta"), do_projeto("oi", 2, "outra"), do_projeto("oi", 3, "outra")];
        let lista = montar(conversa, projeto, Some("esta"));
        // o "primeiro" do projeto é desta sessão (já veio do transcript); os dois "oi" de outra viram um
        assert_eq!(lista, ["oi", "segundo", "primeiro", "oi", "antigo"]);
        // sem a sessão (ainda sem transcript), todos os do projeto entram
        assert_eq!(montar(Vec::new(), vec![do_projeto("a", 1, "x"), do_projeto("b", 2, "y")], None), ["b", "a"]);
    }

    #[test]
    fn sobe_desce_e_o_rascunho_volta() {
        let mut p = Percurso::novo(vec!["c".into(), "b".into(), "a".into()], "rascunho".into());
        assert!(p.terminou());
        // ↓ sem ter subido: nada
        assert_eq!(p.descer(), None);
        assert_eq!(p.subir(), Some("c"));
        assert_eq!(p.subir(), Some("b"));
        assert_eq!(p.subir(), Some("a"));
        // no mais antigo, fica
        assert_eq!(p.subir(), None);
        assert_eq!(p.descer(), Some("b"));
        assert_eq!(p.descer(), Some("c"));
        assert!(!p.terminou());
        assert_eq!(p.descer(), Some("rascunho"));
        assert!(p.terminou());
        assert_eq!(Percurso::novo(Vec::new(), String::new()).subir(), None);
    }
}
