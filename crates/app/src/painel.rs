//! O terminal encaixado embaixo da IDE (como o painel do VS Code): as abas abertas nele (as sessões do Claude e os
//! terminais comuns), qual fica à vista depois de fechar uma e a altura do painel. Só a lógica: quem desenha é a
//! conversa (`conversa.rs`, a mesma vista da janela flutuante) e a principal (o lugar e a borda de arrastar).

use serde::{Deserialize, Serialize};

/// Uma aba do painel: a sessão do Claude de um agente ou um terminal comum (o id do pty do shell).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", content = "id", rename_all = "camelCase")]
pub enum Aba {
    Claude(String),
    Shell(String),
}

/// Põe a aba no fim, se ainda não estiver aberta (abrir de novo só a mostra).
pub fn abrir(abas: &mut Vec<Aba>, aba: Aba) {
    if !abas.contains(&aba) {
        abas.push(aba);
    }
}

/// A aba que fica à vista depois de fechar `fechada`: a atual, se for outra; senão a da direita e, na ponta, a da
/// esquerda (como no VS Code). `None`: não sobrou nenhuma.
pub fn depois_de_fechar(abas: &[Aba], fechada: &Aba, atual: Option<&Aba>) -> Option<Aba> {
    if let Some(a) = atual.filter(|a| *a != fechada && abas.contains(a)) {
        return Some(a.clone());
    }
    let restantes: Vec<&Aba> = abas.iter().filter(|a| *a != fechada).collect();
    let i = abas.iter().position(|a| a == fechada).unwrap_or(0);
    // a da direita ocupa o índice da fechada; sem ela, a última (a da esquerda)
    restantes.get(i).or(restantes.last()).map(|a| (*a).clone())
}

/// O valor do arrasto da borda de cima do painel (a altura no começo fica na principal).
#[derive(Clone, Copy, Debug)]
pub struct ArrastoPainel;

/// Altura do painel ao ligar pela primeira vez.
pub const ALTURA_PADRAO: f32 = 340.;
/// O mínimo do painel (a barra, as ferramentas e umas linhas do terminal).
pub const ALTURA_MIN: f32 = 140.;
/// O que fica do editor acima do painel, no mínimo.
pub const EDITOR_MIN: f32 = 120.;

/// A altura do painel cabendo em `disponivel` (a área central): nem menor que o mínimo, nem cobrindo o editor todo.
pub fn limitar_altura(altura: f32, disponivel: f32) -> f32 {
    let max = (disponivel - EDITOR_MIN).max(ALTURA_MIN);
    if altura.is_finite() { altura.clamp(ALTURA_MIN, max) } else { ALTURA_PADRAO.clamp(ALTURA_MIN, max) }
}

/// O nome curto do terminal comum: a última pasta do caminho (no Windows ou fora dele).
pub fn nome_da_pasta(cwd: &str) -> String {
    let limpo = cwd.trim_end_matches(['/', '\\']);
    let nome = limpo.rsplit(['/', '\\']).next().unwrap_or(limpo);
    if nome.is_empty() { cwd.to_string() } else { nome.to_string() }
}

/// Os números para nomes repetidos, na ordem: `None` na primeira vez, 2, 3… a partir da segunda.
pub fn numerar<'a>(nomes: impl IntoIterator<Item = &'a str>) -> Vec<Option<usize>> {
    let mut vistos: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    nomes
        .into_iter()
        .map(|n| {
            let c = vistos.entry(n).or_insert(0);
            *c += 1;
            (*c > 1).then_some(*c)
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn c(id: &str) -> Aba {
        Aba::Claude(id.into())
    }
    fn s(id: &str) -> Aba {
        Aba::Shell(id.into())
    }

    #[test]
    fn abrir_de_novo_nao_repete_a_aba() {
        let mut v = vec![c("a")];
        abrir(&mut v, s("1"));
        abrir(&mut v, c("a"));
        assert_eq!(v, vec![c("a"), s("1")]);
    }

    #[test]
    fn fechar_a_atual_passa_para_a_da_direita_e_na_ponta_para_a_da_esquerda() {
        let v = vec![c("a"), s("1"), c("b")];
        assert_eq!(depois_de_fechar(&v, &s("1"), Some(&s("1"))), Some(c("b")));
        assert_eq!(depois_de_fechar(&v, &c("b"), Some(&c("b"))), Some(s("1")));
        assert_eq!(depois_de_fechar(&v, &c("a"), Some(&c("a"))), Some(s("1")));
        // fechar outra mantém a atual
        assert_eq!(depois_de_fechar(&v, &c("a"), Some(&c("b"))), Some(c("b")));
        // sem atual, a vizinha da fechada
        assert_eq!(depois_de_fechar(&v, &c("a"), None), Some(s("1")));
        assert_eq!(depois_de_fechar(&[c("a")], &c("a"), Some(&c("a"))), None);
    }

    #[test]
    fn altura_fica_entre_o_minimo_e_o_que_deixa_o_editor() {
        assert_eq!(limitar_altura(50., 800.), ALTURA_MIN);
        assert_eq!(limitar_altura(5000., 800.), 800. - EDITOR_MIN);
        assert_eq!(limitar_altura(300., 800.), 300.);
        // janela baixa demais: o mínimo vence
        assert_eq!(limitar_altura(300., 200.), ALTURA_MIN);
        assert_eq!(limitar_altura(f32::NAN, 800.), ALTURA_PADRAO);
    }

    #[test]
    fn nome_do_shell_e_a_ultima_pasta() {
        assert_eq!(nome_da_pasta(r"C:\writechoice\escritorio\"), "escritorio");
        assert_eq!(nome_da_pasta("/home/eu/projeto"), "projeto");
        assert_eq!(nome_da_pasta("/"), "/");
    }

    #[test]
    fn nomes_repetidos_ganham_numero() {
        assert_eq!(numerar(["a", "b", "a", "a"]), vec![None, None, Some(2), Some(3)]);
    }

    #[test]
    fn abas_guardadas_em_json() {
        let v = vec![c("x"), s("7")];
        let j = serde_json::to_string(&v).unwrap();
        assert_eq!(j, r#"[{"tipo":"claude","id":"x"},{"tipo":"shell","id":"7"}]"#);
        assert_eq!(serde_json::from_str::<Vec<Aba>>(&j).unwrap(), v);
    }
}
