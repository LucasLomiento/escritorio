//! O realce semântico (`textDocument/semanticTokens`): o servidor diz o que cada identificador é (parâmetro,
//! propriedade, membro de enum, namespace…) e o app pinta por cima do realce do tree-sitter.
//!
//! Aqui ficam a legenda que o servidor anuncia (os nomes dos tipos e dos modificadores), a leitura das respostas
//! inteiras (`full`) e por diferença (`full/delta`, que mexem no vetor da resposta anterior) e a decodificação dos
//! números relativos (cinco por token: linha relativa, coluna relativa, comprimento, tipo e modificadores) em faixas de
//! bytes do texto. As colunas vêm na codificação negociada com o servidor (UTF-16 na maioria).

use crate::posicao::{Codificacao, Texto};
use serde_json::Value;
use std::sync::Arc;

/// Os tipos de token do LSP 3.17 (os que o cliente diz conhecer).
pub const TIPOS_PADRAO: &[&str] = &[
    "namespace",
    "type",
    "class",
    "enum",
    "interface",
    "struct",
    "typeParameter",
    "parameter",
    "variable",
    "property",
    "enumMember",
    "event",
    "function",
    "method",
    "macro",
    "keyword",
    "modifier",
    "comment",
    "string",
    "number",
    "regexp",
    "operator",
    "decorator",
];

/// Os modificadores do LSP 3.17.
pub const MODIFICADORES_PADRAO: &[&str] =
    &["declaration", "definition", "readonly", "static", "deprecated", "abstract", "async", "modification", "documentation", "defaultLibrary"];

/// O que o servidor anunciou em `semanticTokensProvider`: os nomes (o número do tipo de um token é a posição em
/// `tipos`; os modificadores são bits na ordem de `modificadores`) e os pedidos que ele atende.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Legenda {
    pub tipos: Arc<[String]>,
    pub modificadores: Arc<[String]>,
    /// `textDocument/semanticTokens/full`.
    pub inteiro: bool,
    /// `textDocument/semanticTokens/full/delta`.
    pub delta: bool,
    /// `textDocument/semanticTokens/range`.
    pub faixa: bool,
}

impl Legenda {
    /// Lê o `semanticTokensProvider` das capacidades do servidor (None: não tem, ou não atende nenhum pedido).
    pub fn do_servidor(v: &Value) -> Option<Legenda> {
        if v.is_null() || v.as_bool() == Some(false) {
            return None;
        }
        let nomes = |k: &str| -> Arc<[String]> {
            v.pointer(&format!("/legend/{k}")).and_then(Value::as_array).map(|a| a.iter().map(|s| s.as_str().unwrap_or_default().to_string()).collect()).unwrap_or_default()
        };
        let ligado = |k: &str| v.get(k).is_some_and(|x| !x.is_null() && x.as_bool() != Some(false));
        let l = Legenda {
            tipos: nomes("tokenTypes"),
            modificadores: nomes("tokenModifiers"),
            inteiro: ligado("full"),
            delta: v.get("full").and_then(|f| f.get("delta")).and_then(Value::as_bool).unwrap_or(false),
            faixa: ligado("range"),
        };
        (!l.tipos.is_empty() && (l.inteiro || l.faixa)).then_some(l)
    }

    pub fn tipo(&self, t: &Token) -> Option<&str> {
        self.tipos.get(t.tipo as usize).map(String::as_str).filter(|s| !s.is_empty())
    }

    /// Os nomes dos modificadores ligados nos bits de `m` (os bits sem nome na legenda ficam de fora).
    pub fn modificadores_de(&self, m: u32) -> Vec<&str> {
        self.modificadores.iter().enumerate().filter(|(i, n)| *i < 32 && m & (1 << i) != 0 && !n.is_empty()).map(|(_, n)| n.as_str()).collect()
    }
}

/// Um token: a faixa em bytes no texto, o número do tipo e os bits dos modificadores (ver [`Legenda`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub inicio: usize,
    pub fim: usize,
    pub tipo: u32,
    pub modificadores: u32,
}

/// Os tokens de um documento, prontos para pintar.
#[derive(Clone, Debug)]
pub struct Semanticos {
    pub legenda: Legenda,
    /// O `languageId` do documento (as regras do tema podem ser só de uma linguagem: `variable:rust`).
    pub linguagem: String,
    /// Em ordem, sem sobreposição; as faixas valem no texto mandado ao servidor no último `mudar`.
    pub tokens: Vec<Token>,
}

/// Uma troca de um `full/delta`: tira `apagar` números a partir de `inicio` e põe `dados` no lugar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Troca {
    pub inicio: usize,
    pub apagar: usize,
    pub dados: Vec<u32>,
}

/// O que veio numa resposta de `full`, `full/delta` ou `range`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resposta {
    /// Os números todos (`SemanticTokens`), com o `resultId`, se o servidor mandou.
    Inteira { id: Option<String>, dados: Vec<u32> },
    /// As trocas sobre a resposta anterior (`SemanticTokensDelta`).
    Delta { id: Option<String>, trocas: Vec<Troca> },
    /// `null`: nada a pintar.
    Nada,
}

fn numeros(v: Option<&Value>) -> Vec<u32> {
    v.and_then(Value::as_array).map(|a| a.iter().map(|n| n.as_u64().unwrap_or(0).min(u32::MAX as u64) as u32).collect()).unwrap_or_default()
}

/// Lê a resposta (inteira ou por diferença: o servidor pode responder um `delta` com a lista inteira).
pub fn ler_resposta(v: &Value) -> Resposta {
    if !v.is_object() {
        return Resposta::Nada;
    }
    let id = v.get("resultId").and_then(Value::as_str).map(str::to_string);
    if let Some(e) = v.get("edits").and_then(Value::as_array) {
        let trocas = e
            .iter()
            .map(|t| Troca {
                inicio: t.get("start").and_then(Value::as_u64).unwrap_or(0) as usize,
                apagar: t.get("deleteCount").and_then(Value::as_u64).unwrap_or(0) as usize,
                dados: numeros(t.get("data")),
            })
            .collect();
        return Resposta::Delta { id, trocas };
    }
    Resposta::Inteira { id, dados: numeros(v.get("data")) }
}

/// Aplica as trocas de um `full/delta` sobre os números da resposta anterior. As posições das trocas contam no vetor
/// anterior (como o VS Code faz: em ordem de `inicio`, sem se sobrepor). None: trocas que não cabem.
pub fn aplicar_delta(anterior: &[u32], mut trocas: Vec<Troca>) -> Option<Vec<u32>> {
    trocas.sort_by_key(|t| t.inicio);
    let mut novo = Vec::with_capacity(anterior.len() + trocas.iter().map(|t| t.dados.len()).sum::<usize>());
    let mut pos = 0;
    for t in trocas {
        let fim = t.inicio.checked_add(t.apagar)?;
        if t.inicio < pos || fim > anterior.len() {
            return None;
        }
        novo.extend_from_slice(&anterior[pos..t.inicio]);
        novo.extend(t.dados);
        pos = fim;
    }
    novo.extend_from_slice(&anterior[pos..]);
    Some(novo)
}

/// Onde a leitura de uma linha parou: a coluna (na codificação do servidor) e o byte dentro da linha.
struct Cursor {
    linha: u32,
    coluna: u32,
    byte: usize,
}

impl Cursor {
    /// Anda até a coluna `alvo` (ou até o fim da linha; no meio de um caractere, para no começo dele) e devolve o byte.
    fn ate(&mut self, linha: &str, alvo: u32, cod: Codificacao) -> usize {
        while self.coluna < alvo {
            let Some(c) = linha[self.byte..].chars().next() else { break };
            let w = cod.largura(c);
            if self.coluna + w > alvo {
                break;
            }
            self.coluna += w;
            self.byte += c.len_utf8();
        }
        self.byte
    }
}

/// Decodifica os números relativos (`formats: relative`) em tokens com a faixa em bytes de `texto`. Um token só vale
/// numa linha (o cliente não aceita tokens de várias linhas): o que passar do fim dela é cortado. Tokens vazios, fora
/// do texto ou fora de ordem ficam de fora.
pub fn decodificar(dados: &[u32], texto: &Texto, cod: Codificacao) -> Vec<Token> {
    let mut out = Vec::with_capacity(dados.len() / 5);
    let (mut linha, mut coluna) = (0u32, 0u32);
    let mut cur = Cursor { linha: u32::MAX, coluna: 0, byte: 0 };
    let mut fim_anterior = 0usize;
    for &[dl, dc, comprimento, tipo, modificadores] in dados.as_chunks::<5>().0 {
        if dl > 0 {
            linha = linha.saturating_add(dl);
            coluna = dc;
        } else {
            coluna = coluna.saturating_add(dc);
        }
        if comprimento == 0 {
            continue;
        }
        let Some((ini_linha, txt)) = texto.linha_com_inicio(linha as usize) else { break };
        if cur.linha != linha || cur.coluna > coluna {
            cur = Cursor { linha, coluna: 0, byte: 0 };
        }
        let a = cur.ate(txt, coluna, cod);
        let b = cur.ate(txt, coluna.saturating_add(comprimento), cod);
        let (inicio, fim) = (ini_linha + a, ini_linha + b);
        if fim > inicio && inicio >= fim_anterior {
            out.push(Token { inicio, fim, tipo, modificadores });
            fim_anterior = fim;
        }
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn legenda() -> Legenda {
        Legenda::do_servidor(&json!({
            "legend": { "tokenTypes": ["variable", "parameter", "function"], "tokenModifiers": ["declaration", "readonly", "mutable"] },
            "full": { "delta": true },
            "range": true
        }))
        .unwrap()
    }

    #[test]
    fn legenda_do_servidor() {
        let l = legenda();
        assert_eq!(&l.tipos[..], &["variable".to_string(), "parameter".into(), "function".into()]);
        assert!(l.inteiro && l.delta && l.faixa);
        assert_eq!(l.modificadores_de(0b101), vec!["declaration", "mutable"]);
        // bits além da legenda ficam de fora
        assert_eq!(l.modificadores_de(0b1000), Vec::<&str>::new());
        let t = Token { inicio: 0, fim: 1, tipo: 2, modificadores: 0 };
        assert_eq!(l.tipo(&t), Some("function"));
        assert_eq!(l.tipo(&Token { tipo: 9, ..t }), None);
        // `full: true` sem delta; sem legenda ou sem pedido nenhum: não tem
        let l = Legenda::do_servidor(&json!({ "legend": { "tokenTypes": ["a"], "tokenModifiers": [] }, "full": true })).unwrap();
        assert!(l.inteiro && !l.delta && !l.faixa);
        assert!(Legenda::do_servidor(&json!({ "legend": { "tokenTypes": [], "tokenModifiers": [] }, "full": true })).is_none());
        assert!(Legenda::do_servidor(&json!({ "legend": { "tokenTypes": ["a"], "tokenModifiers": [] } })).is_none());
        assert!(Legenda::do_servidor(&Value::Null).is_none());
    }

    #[test]
    fn decodifica_colunas_utf16_com_acento_e_emoji() {
        // linha 0: "fn ação(x: i32) {}"; linha 1: "  let 😀a = x;" (o 😀 conta dois em UTF-16)
        let fonte = "fn ação(x: i32) {}\n  let 😀a = x;\n";
        let t = Texto::novo(fonte.to_string());
        #[rustfmt::skip]
        let dados = [
            0, 3, 4, 2, 1,  // ação (função, declaration): colunas 3..7
            0, 5, 1, 1, 0,  // x (parâmetro): coluna 8
            1, 6, 3, 0, 4,  // 😀a (variável, mutable): colunas 6..9 em UTF-16
            0, 6, 1, 1, 0,  // x: coluna 12
        ];
        let v = decodificar(&dados, &t, Codificacao::Utf16);
        let textos: Vec<&str> = v.iter().map(|k| &fonte[k.inicio..k.fim]).collect();
        assert_eq!(textos, vec!["ação", "x", "😀a", "x"]);
        assert_eq!((v[0].tipo, v[0].modificadores), (2, 1));
        assert_eq!((v[2].tipo, v[2].modificadores), (0, 4));
        // em UTF-8 as colunas contam bytes: "ação" ocupa 6
        let dados8 = [0, 3, 6, 2, 0, 1, 6, 5, 0, 0];
        let v = decodificar(&dados8, &t, Codificacao::Utf8);
        assert_eq!(v.iter().map(|k| &fonte[k.inicio..k.fim]).collect::<Vec<_>>(), vec!["ação", "😀a"]);
        // em UTF-32, uma coluna por caractere
        let dados32 = [1, 6, 2, 0, 0];
        let v = decodificar(&dados32, &t, Codificacao::Utf32);
        assert_eq!(&fonte[v[0].inicio..v[0].fim], "😀a");
    }

    #[test]
    fn decodifica_cortando_o_que_passa_da_linha_e_pulando_o_invalido() {
        let fonte = "ab\r\ncd\n";
        let t = Texto::novo(fonte.to_string());
        #[rustfmt::skip]
        let dados = [
            0, 0, 99, 0, 0, // passa do fim: vai até o fim da linha (o \r fica, como no editor)
            1, 0, 0, 0, 0,  // vazio: fora
            0, 1, 1, 0, 0,  // "d"
            5, 0, 1, 0, 0,  // linha que não existe: fora (e para)
            0, 0, 1, 0, 0,
        ];
        let v = decodificar(&dados, &t, Codificacao::Utf16);
        assert_eq!(v.iter().map(|k| &fonte[k.inicio..k.fim]).collect::<Vec<_>>(), vec!["ab\r", "d"]);
        // começo no meio de um par substituto: vai para o começo do emoji
        let fonte = "😀x";
        let v = decodificar(&[0, 1, 1, 0, 0], &Texto::novo(fonte.into()), Codificacao::Utf16);
        assert_eq!(&fonte[v[0].inicio..v[0].fim], "😀");
        // números quebrados (menos de cinco no fim) são ignorados
        assert!(decodificar(&[0, 0, 1], &Texto::novo("a".into()), Codificacao::Utf16).is_empty());
    }

    #[test]
    fn delta_sobre_a_resposta_anterior() {
        let anterior = vec![0, 0, 3, 0, 0, 1, 2, 4, 1, 0, 0, 5, 1, 2, 0];
        // troca o segundo token e apaga o terceiro (fora de ordem: são postas em ordem)
        let trocas = vec![Troca { inicio: 10, apagar: 5, dados: vec![] }, Troca { inicio: 5, apagar: 5, dados: vec![2, 0, 7, 2, 1] }];
        assert_eq!(aplicar_delta(&anterior, trocas).unwrap(), vec![0, 0, 3, 0, 0, 2, 0, 7, 2, 1]);
        // inserir no fim e no começo
        let t = vec![Troca { inicio: 15, apagar: 0, dados: vec![1, 0, 1, 0, 0] }, Troca { inicio: 0, apagar: 0, dados: vec![9] }];
        let novo = aplicar_delta(&anterior, t).unwrap();
        assert_eq!((novo[0], novo.len()), (9, 21));
        // trocas que não cabem ou se sobrepõem
        assert!(aplicar_delta(&anterior, vec![Troca { inicio: 14, apagar: 2, dados: vec![] }]).is_none());
        assert!(aplicar_delta(&anterior, vec![Troca { inicio: 0, apagar: 5, dados: vec![] }, Troca { inicio: 3, apagar: 1, dados: vec![] }]).is_none());
        // sem trocas: igual
        assert_eq!(aplicar_delta(&anterior, vec![]).unwrap(), anterior);
    }

    #[test]
    fn le_as_respostas() {
        assert_eq!(ler_resposta(&json!({ "resultId": "3", "data": [0, 1, 2, 3, 4] })), Resposta::Inteira { id: Some("3".into()), dados: vec![0, 1, 2, 3, 4] });
        assert_eq!(ler_resposta(&json!({ "data": [] })), Resposta::Inteira { id: None, dados: vec![] });
        assert_eq!(
            ler_resposta(&json!({ "resultId": "4", "edits": [{ "start": 5, "deleteCount": 1, "data": [7] }, { "start": 9, "deleteCount": 0 }] })),
            Resposta::Delta { id: Some("4".into()), trocas: vec![Troca { inicio: 5, apagar: 1, dados: vec![7] }, Troca { inicio: 9, apagar: 0, dados: vec![] }] }
        );
        assert_eq!(ler_resposta(&Value::Null), Resposta::Nada);
    }
}
