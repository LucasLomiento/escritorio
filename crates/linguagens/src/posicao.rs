//! Posições: o editor conta a coluna em caracteres; o LSP, em unidades de UTF-16 por padrão (ou UTF-8 / UTF-32, se o
//! servidor aceitar na negociação de `positionEncoding`). Aqui fica o texto de cada documento com o índice das
//! linhas, a conversão de colunas nos dois sentidos e a diferença entre duas versões do texto (para mandar ao
//! servidor só o trecho que mudou).

use lsp_types::{Position, PositionEncodingKind, Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codificacao {
    Utf8,
    Utf16,
    /// Um por caractere: igual à coluna do editor.
    Utf32,
}

impl Codificacao {
    pub fn de_lsp(k: Option<&PositionEncodingKind>) -> Self {
        match k.map(|k| k.as_str()) {
            Some("utf-8") => Codificacao::Utf8,
            Some("utf-32") => Codificacao::Utf32,
            _ => Codificacao::Utf16,
        }
    }

    pub(crate) fn largura(self, c: char) -> u32 {
        match self {
            Codificacao::Utf8 => c.len_utf8() as u32,
            Codificacao::Utf16 => c.len_utf16() as u32,
            Codificacao::Utf32 => 1,
        }
    }
}

/// O texto de um documento com o começo (em bytes) de cada linha. As linhas se separam no `\n` (o `\r` de um CRLF
/// fica no fim da linha, como no editor).
#[derive(Clone, Debug, Default)]
pub struct Texto {
    texto: String,
    linhas: Vec<usize>,
}

impl Texto {
    pub fn novo(texto: String) -> Self {
        let mut linhas = vec![0];
        linhas.extend(texto.match_indices('\n').map(|(i, _)| i + 1));
        Texto { texto, linhas }
    }

    pub fn como_str(&self) -> &str {
        &self.texto
    }

    pub fn len(&self) -> usize {
        self.texto.len()
    }

    pub fn is_empty(&self) -> bool {
        self.texto.is_empty()
    }

    /// A linha `n` sem o `\n` (vazia se não existe).
    fn linha(&self, n: usize) -> &str {
        self.linha_com_inicio(n).map(|(_, l)| l).unwrap_or("")
    }

    /// O byte onde a linha `n` começa e o texto dela sem o `\n` (None se não existe).
    pub(crate) fn linha_com_inicio(&self, n: usize) -> Option<(usize, &str)> {
        let &ini = self.linhas.get(n)?;
        let fim = self.linhas.get(n + 1).map(|f| f - 1).unwrap_or(self.texto.len());
        Some((ini, &self.texto[ini..fim]))
    }

    /// Quantas linhas (um texto vazio tem uma).
    pub fn linhas(&self) -> usize {
        self.linhas.len()
    }

    /// Converte a coluna de `p` de uma codificação para outra (a linha fica). Coluna além do fim vira o fim; uma
    /// coluna no meio de um caractere (UTF-16 no meio de um par substituto) vai para o começo dele.
    pub fn converter(&self, p: Position, de: Codificacao, para: Codificacao) -> Position {
        if de == para {
            return p;
        }
        let linha = self.linha(p.line as usize);
        let (mut origem, mut destino) = (0u32, 0u32);
        for c in linha.chars() {
            let w = de.largura(c);
            if origem + w > p.character {
                break;
            }
            origem += w;
            destino += para.largura(c);
        }
        Position::new(p.line, destino)
    }

    pub fn converter_faixa(&self, r: Range, de: Codificacao, para: Codificacao) -> Range {
        Range::new(self.converter(r.start, de, para), self.converter(r.end, de, para))
    }

    /// A posição (na codificação pedida) de um deslocamento em bytes.
    pub fn posicao_de_byte(&self, byte: usize, cod: Codificacao) -> Position {
        let byte = byte.min(self.texto.len());
        let n = self.linhas.partition_point(|&i| i <= byte) - 1;
        let ini = self.linhas[n];
        let mut b = byte;
        while !self.texto.is_char_boundary(b) {
            b -= 1;
        }
        let coluna: u32 = self.texto[ini..b].chars().map(|c| cod.largura(c)).sum();
        Position::new(n as u32, coluna)
    }

    /// O deslocamento em bytes de uma posição (coluna na codificação dada), preso ao texto.
    pub fn byte_de(&self, p: Position, cod: Codificacao) -> usize {
        let n = p.line as usize;
        let Some(&ini) = self.linhas.get(n) else { return self.texto.len() };
        let linha = self.linha(n);
        let mut col = 0u32;
        for (i, c) in linha.char_indices() {
            let w = cod.largura(c);
            if col + w > p.character {
                return ini + i;
            }
            col += w;
        }
        ini + linha.len()
    }
}

/// A mudança de `antigo` para `novo` num trecho só: o começo e o fim iguais ficam de fora. `None` se não mudou nada.
/// A faixa vem na codificação do servidor, contada no texto antigo.
pub fn diferenca(antigo: &Texto, novo: &str, cod: Codificacao) -> Option<(Range, String)> {
    let (a, b) = (antigo.como_str().as_bytes(), novo.as_bytes());
    if a == b {
        return None;
    }
    let mut ini = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    // nunca no meio de um caractere nem entre o \r e o \n de um CRLF
    while ini > 0 && (!antigo.como_str().is_char_boundary(ini) || !novo.is_char_boundary(ini) || (a[ini - 1] == b'\r' && a.get(ini) == Some(&b'\n'))) {
        ini -= 1;
    }
    let max_fim = (a.len() - ini).min(b.len() - ini);
    let mut fim = a.iter().rev().zip(b.iter().rev()).take(max_fim).take_while(|(x, y)| x == y).count();
    while fim > 0 {
        let (ca, cb) = (a.len() - fim, b.len() - fim);
        let corta_crlf = a[ca] == b'\n' && ca > 0 && a[ca - 1] == b'\r';
        if antigo.como_str().is_char_boundary(ca) && novo.is_char_boundary(cb) && !corta_crlf {
            break;
        }
        fim -= 1;
    }
    let faixa = Range::new(antigo.posicao_de_byte(ini, cod), antigo.posicao_de_byte(a.len() - fim, cod));
    Some((faixa, novo[ini..b.len() - fim].to_string()))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Aplica uma mudança (faixa em `cod`) num texto, como o servidor faria.
    fn aplicar(t: &str, faixa: Range, novo: &str, cod: Codificacao) -> String {
        let tx = Texto::novo(t.to_string());
        let (i, f) = (tx.byte_de(faixa.start, cod), tx.byte_de(faixa.end, cod));
        format!("{}{}{}", &t[..i], novo, &t[f..])
    }

    #[test]
    fn colunas_utf16_com_emoji_e_acento() {
        // "aé😀b": a(1) é(1) 😀(2 em UTF-16, 4 em UTF-8) b
        let t = Texto::novo("x\naé😀b".to_string());
        let p = |l, c| Position::new(l, c);
        assert_eq!(t.converter(p(1, 3), Codificacao::Utf32, Codificacao::Utf16), p(1, 4));
        assert_eq!(t.converter(p(1, 4), Codificacao::Utf16, Codificacao::Utf32), p(1, 3));
        assert_eq!(t.converter(p(1, 3), Codificacao::Utf32, Codificacao::Utf8), p(1, 7));
        // no meio do par substituto: volta para o começo do emoji
        assert_eq!(t.converter(p(1, 3), Codificacao::Utf16, Codificacao::Utf32), p(1, 2));
        // além do fim da linha: o fim
        assert_eq!(t.converter(p(1, 99), Codificacao::Utf32, Codificacao::Utf16), p(1, 5));
        assert_eq!(t.converter(p(7, 3), Codificacao::Utf32, Codificacao::Utf16), p(7, 0));
    }

    #[test]
    fn byte_e_posicao() {
        let t = Texto::novo("ab\r\nção\n".to_string());
        assert_eq!(t.posicao_de_byte(0, Codificacao::Utf16), Position::new(0, 0));
        assert_eq!(t.posicao_de_byte(4, Codificacao::Utf16), Position::new(1, 0));
        assert_eq!(t.posicao_de_byte(6, Codificacao::Utf16), Position::new(1, 1));
        assert_eq!(t.posicao_de_byte(6, Codificacao::Utf8), Position::new(1, 2));
        assert_eq!(t.posicao_de_byte(t.len(), Codificacao::Utf16), Position::new(2, 0));
        assert_eq!(t.byte_de(Position::new(1, 2), Codificacao::Utf32), 8);
        assert_eq!(t.byte_de(Position::new(9, 0), Codificacao::Utf32), t.len());
    }

    #[test]
    fn diferenca_de_um_trecho() {
        for cod in [Codificacao::Utf8, Codificacao::Utf16, Codificacao::Utf32] {
            let casos = [
                ("fn main() {}\n", "fn main() { x }\n"),
                ("abc", "abc"),
                ("", "novo"),
                ("tudo", ""),
                ("aaaa", "aaaaaa"),
                ("linha 1\r\nlinha 2\r\n", "linha 1\r\nnova\r\nlinha 2\r\n"),
                ("olá 😀 mundo", "olá 😃 mundo"),
                ("ação\nsim", "açao\nsim"),
                ("a\r\nb", "a\nb"),
            ];
            for (a, b) in casos {
                match diferenca(&Texto::novo(a.into()), b, cod) {
                    None => assert_eq!(a, b),
                    Some((faixa, txt)) => assert_eq!(aplicar(a, faixa, &txt, cod), b, "{a:?} → {b:?} em {cod:?}"),
                }
            }
        }
        // só o trecho do meio vai
        let (faixa, txt) = diferenca(&Texto::novo("um\ndois\ntres\n".into()), "um\nDOIS\ntres\n", Codificacao::Utf16).unwrap();
        assert_eq!(faixa, Range::new(Position::new(1, 0), Position::new(1, 4)));
        assert_eq!(txt, "DOIS");
    }
}
