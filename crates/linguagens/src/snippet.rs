//! Os snippets do LSP (itens do autocompletar com `insertTextFormat = 2`): `$1`, `${1:texto}`, `${1|a,b|}`, `$0`,
//! variáveis (`$TM_FILENAME`, `${VAR:padrão}`) e os escapes (`\$`, `\}`, `\\`). O texto entra sem as marcas, com o
//! padrão de cada campo; o app guarda onde ficou cada campo (e as opções das escolhas) para o Tab pular de um para o
//! outro (o editor do gpui-kit não tem campos de snippet: ver `ide/vista/snippet_ativo.rs`).

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

/// Um campo do snippet já expandido: o número e onde ficou no texto (em bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parada {
    pub numero: u32,
    pub faixa: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snippet {
    /// O texto sem as marcas.
    pub texto: String,
    /// Os campos na ordem em que aparecem no texto.
    pub paradas: Vec<Parada>,
    /// As opções de cada campo de escolha (`${1|a,b|}`), pelo número do campo.
    pub escolhas: BTreeMap<u32, Vec<String>>,
}

impl Snippet {
    /// Onde o cursor fica depois de inserir (em bytes no texto): o primeiro campo (o de menor número a partir do 1,
    /// selecionando o padrão dele), senão o `$0`, senão o fim.
    pub fn cursor(&self) -> Range<usize> {
        let primeiro = self.paradas.iter().filter(|p| p.numero > 0).min_by_key(|p| p.numero);
        let zero = || self.paradas.iter().find(|p| p.numero == 0);
        primeiro.or_else(zero).map(|p| p.faixa.clone()).unwrap_or(self.texto.len()..self.texto.len())
    }
}

#[derive(Debug)]
enum No {
    Texto(String),
    /// `$1`, `${1}`, `${1:padrão}` e a escolha `${1|a,b|}` (com a primeira opção como padrão).
    Campo { numero: u32, filhos: Vec<No>, escolhas: Option<Vec<String>> },
    /// `$NOME`, `${NOME:padrão}`: o app não resolve variáveis; fica o padrão (ou nada).
    Variavel { padrao: Vec<No> },
}

/// Expande um snippet: o texto sem as marcas e onde ficou cada campo. Marca malformada vira texto como está.
pub fn expandir(s: &str) -> Snippet {
    let mut l = Leitor { c: s.chars().collect(), i: 0 };
    let nos = l.lista(false);
    // o padrão de cada campo é o da primeira vez que ele aparece com conteúdo (as outras são espelhos)
    let mut padroes = HashMap::new();
    coletar_padroes(&nos, &mut padroes);
    let mut out = Snippet::default();
    juntar(&nos, &padroes, &mut out);
    out
}

/// Só o texto (sem as marcas).
pub fn texto(s: &str) -> String {
    expandir(s).texto
}

fn coletar_padroes(nos: &[No], padroes: &mut HashMap<u32, String>) {
    for n in nos {
        match n {
            No::Campo { numero, filhos, .. } => {
                if !filhos.is_empty() && !padroes.contains_key(numero) {
                    let mut s = Snippet::default();
                    juntar(filhos, &HashMap::new(), &mut s);
                    padroes.insert(*numero, s.texto);
                }
                coletar_padroes(filhos, padroes);
            }
            No::Variavel { padrao } => coletar_padroes(padrao, padroes),
            No::Texto(_) => {}
        }
    }
}

fn juntar(nos: &[No], padroes: &HashMap<u32, String>, out: &mut Snippet) {
    for n in nos {
        match n {
            No::Texto(t) => out.texto.push_str(t),
            No::Campo { numero, filhos, escolhas } => {
                if let Some(e) = escolhas {
                    out.escolhas.entry(*numero).or_insert_with(|| e.clone());
                }
                let ini = out.texto.len();
                if filhos.is_empty() {
                    if let Some(p) = padroes.get(numero) {
                        out.texto.push_str(p);
                    }
                } else {
                    juntar(filhos, padroes, out);
                }
                out.paradas.push(Parada { numero: *numero, faixa: ini..out.texto.len() });
            }
            No::Variavel { padrao } => juntar(padrao, padroes, out),
        }
    }
    out.paradas.sort_by_key(|p| (p.faixa.start, p.faixa.end));
}

struct Leitor {
    c: Vec<char>,
    i: usize,
}

impl Leitor {
    fn olhar(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    /// Uma sequência de texto e marcas; `dentro`: de um `${…}` (para no `}` que fecha, sem consumi-lo).
    fn lista(&mut self, dentro: bool) -> Vec<No> {
        let mut nos = Vec::new();
        let mut texto = String::new();
        while let Some(ch) = self.olhar() {
            if dentro && ch == '}' {
                break;
            }
            if ch == '\\' && self.c.get(self.i + 1).is_some_and(|n| matches!(n, '$' | '}' | '\\')) {
                texto.push(self.c[self.i + 1]);
                self.i += 2;
                continue;
            }
            if ch == '$'
                && let Some(no) = self.marca()
            {
                if !texto.is_empty() {
                    nos.push(No::Texto(std::mem::take(&mut texto)));
                }
                nos.push(no);
                continue;
            }
            texto.push(ch);
            self.i += 1;
        }
        if !texto.is_empty() {
            nos.push(No::Texto(texto));
        }
        nos
    }

    fn numero(&mut self) -> Option<u32> {
        let ini = self.i;
        while self.olhar().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        (self.i > ini).then(|| self.c[ini..self.i].iter().collect::<String>().parse().ok()).flatten()
    }

    fn nome(&mut self) -> bool {
        if !self.olhar().is_some_and(|c| c == '_' || c.is_ascii_alphabetic()) {
            return false;
        }
        while self.olhar().is_some_and(|c| c == '_' || c.is_ascii_alphanumeric()) {
            self.i += 1;
        }
        true
    }

    /// Uma marca começando no `$`; None (e nada consumido) se não for uma.
    fn marca(&mut self) -> Option<No> {
        let ini = self.i;
        let r = self.marca_dentro();
        if r.is_none() {
            self.i = ini;
        }
        r
    }

    fn marca_dentro(&mut self) -> Option<No> {
        self.i += 1; // o $
        if let Some(n) = self.numero() {
            return Some(No::Campo { numero: n, filhos: Vec::new(), escolhas: None });
        }
        if self.nome() {
            return Some(No::Variavel { padrao: Vec::new() });
        }
        if self.olhar() != Some('{') {
            return None;
        }
        self.i += 1;
        if let Some(numero) = self.numero() {
            return match self.olhar()? {
                '}' => {
                    self.i += 1;
                    Some(No::Campo { numero, filhos: Vec::new(), escolhas: None })
                }
                ':' => {
                    self.i += 1;
                    let filhos = self.lista(true);
                    self.fechar()?;
                    Some(No::Campo { numero, filhos, escolhas: None })
                }
                '|' => {
                    self.i += 1;
                    let opcoes = self.escolha()?;
                    Some(No::Campo { numero, filhos: vec![No::Texto(opcoes.first()?.clone())], escolhas: Some(opcoes) })
                }
                // transformação (${1/regex/formato/opções}): o campo fica, sem padrão
                '/' => {
                    self.pular_transformacao()?;
                    Some(No::Campo { numero, filhos: Vec::new(), escolhas: None })
                }
                _ => None,
            };
        }
        if self.nome() {
            return match self.olhar()? {
                '}' => {
                    self.i += 1;
                    Some(No::Variavel { padrao: Vec::new() })
                }
                ':' => {
                    self.i += 1;
                    let padrao = self.lista(true);
                    self.fechar()?;
                    Some(No::Variavel { padrao })
                }
                '/' => {
                    self.pular_transformacao()?;
                    Some(No::Variavel { padrao: Vec::new() })
                }
                _ => None,
            };
        }
        None
    }

    fn fechar(&mut self) -> Option<()> {
        (self.olhar()? == '}').then(|| self.i += 1)
    }

    /// As opções de `${1|a,b|}` (depois do primeiro `|`), consumindo até o `}`.
    fn escolha(&mut self) -> Option<Vec<String>> {
        let mut opcoes = vec![String::new()];
        loop {
            let ch = self.olhar()?;
            match ch {
                '\\' if self.c.get(self.i + 1).is_some_and(|n| matches!(n, ',' | '|' | '\\' | '$' | '}')) => {
                    opcoes.last_mut()?.push(self.c[self.i + 1]);
                    self.i += 2;
                }
                ',' => {
                    opcoes.push(String::new());
                    self.i += 1;
                }
                '|' => {
                    self.i += 1;
                    self.fechar()?;
                    return Some(opcoes);
                }
                _ => {
                    opcoes.last_mut()?.push(ch);
                    self.i += 1;
                }
            }
        }
    }

    /// Pula `/regex/formato/opções}` (com escapes e `${1:/upcase}` dentro do formato), consumindo o `}`.
    fn pular_transformacao(&mut self) -> Option<()> {
        let mut nivel = 0;
        loop {
            match self.olhar()? {
                '\\' => self.i += 2,
                '{' => {
                    nivel += 1;
                    self.i += 1;
                }
                '}' if nivel > 0 => {
                    nivel -= 1;
                    self.i += 1;
                }
                '}' => {
                    self.i += 1;
                    return Some(());
                }
                _ => self.i += 1,
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn texto_sem_marcas() {
        assert_eq!(texto("println!(\"$1\")$0"), "println!(\"\")");
        assert_eq!(texto("fn ${1:nome}(${2:args}) {\n\t$0\n}"), "fn nome(args) {\n\t\n}");
        assert_eq!(texto("${1|um,dois|}"), "um");
        assert_eq!(texto("${1:a${2:b}c}"), "abc");
        assert_eq!(texto("custa \\$5 e \\} e \\\\"), "custa $5 e } e \\");
        assert_eq!(texto("texto sem marcas"), "texto sem marcas");
        // $ solto, { sem número, } solto: ficam como estão
        assert_eq!(texto("a $ b ${ c } d $"), "a $ b ${ c } d $");
        assert_eq!(texto("${TM_FILENAME:x.rs} $HOME ${VAR}"), "x.rs  ");
        assert_eq!(texto("${1/(.*)/${1:/upcase}/} fim"), " fim");
        assert_eq!(texto("${1|a\\,b,c|}"), "a,b");
        // malformado: sem fechar
        assert_eq!(texto("${1:aberto"), "${1:aberto");
    }

    #[test]
    fn campos_e_cursor() {
        let s = expandir("fn ${1:nome}(${2:args}) {\n\t$0\n}");
        assert_eq!(&s.texto[s.cursor()], "nome");
        assert_eq!(s.paradas.iter().map(|p| p.numero).collect::<Vec<_>>(), vec![1, 2, 0]);
        let s = expandir("foo($1)$0");
        assert_eq!(s.cursor(), 4..4);
        // só o $0: o cursor vai para ele
        let s = expandir("x = $0;");
        assert_eq!(s.cursor(), 4..4);
        // sem campos: o fim
        let s = expandir("abc");
        assert_eq!(s.cursor(), 3..3);
        // o menor número primeiro, mesmo aparecendo depois
        let s = expandir("${2:b} ${1:a}");
        assert_eq!(&s.texto[s.cursor()], "a");
        // espelho: o mesmo campo repete o padrão
        let s = expandir("${1:i} < n; $1++");
        assert_eq!(s.texto, "i < n; i++");
        // acentos: as faixas são em bytes
        let s = expandir("ação(${1:ção})");
        assert_eq!(&s.texto[s.cursor()], "ção");
        // escolhas: a primeira entra; as opções ficam guardadas pelo número do campo
        let s = expandir("${1|pub,pub(crate)|} fn ${2:nome}() -> ${3|i32,u8\\,x|}");
        assert_eq!(s.texto, "pub fn nome() -> i32");
        assert_eq!(s.escolhas.get(&1), Some(&vec!["pub".to_string(), "pub(crate)".into()]));
        assert_eq!(s.escolhas.get(&3), Some(&vec!["i32".to_string(), "u8,x".into()]));
        assert!(!s.escolhas.contains_key(&2));
    }
}
