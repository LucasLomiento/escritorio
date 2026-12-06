//! A busca no terminal (Ctrl+F), como a do VS Code: o texto (ou a regex) procurado na tela e no histórico, com os
//! achados em ordem, o atual e a contagem. Sem interface: a vista desenha a caixa e o realce.
//!
//! A busca anda de baixo para cima, como no terminal do VS Code: o achado 1 é o mais perto do fim (o mais recente), o
//! "próximo" (Enter) é o de cima dele, mais antigo, e o "anterior" (Shift+Enter) o de baixo; nos dois sentidos, do
//! último volta ao primeiro.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Direction, Line, Point};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};

/// Mais achados que isto não são contados (a contagem mostra "1000+"), como o realce do xterm.js.
pub const LIMITE: usize = 1000;

/// As opções da caixa: diferenciar maiúsculas e minúsculas e ler o texto como expressão regular.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Opcoes {
    pub maiusculas: bool,
    pub regex: bool,
}

/// O padrão que o `alacritty_terminal` procura: o texto escapado (sem a opção de regex) e as maiúsculas forçadas para um
/// lado (o `RegexSearch` sozinho diferencia só quando o texto tem maiúscula). `None` sem texto.
pub fn padrao(termo: &str, op: Opcoes) -> Option<String> {
    if termo.is_empty() {
        return None;
    }
    let corpo = if op.regex { termo.to_string() } else { regex::escape(termo) };
    Some(format!("{}(?:{corpo})", if op.maiusculas { "(?-i)" } else { "(?i)" }))
}

/// O estado da busca num terminal.
#[derive(Default)]
pub struct Busca {
    termo: String,
    opcoes: Opcoes,
    /// O padrão não compila (regex inválida).
    invalida: bool,
    /// Os achados de cima para baixo (do começo do histórico ao fim da tela), até o [`LIMITE`].
    achados: Vec<Match>,
    passou: bool,
    /// O achado atual (índice em `achados`).
    atual: Option<usize>,
    /// O tamanho do histórico quando os achados foram procurados.
    historico: usize,
}

/// A posição contada do começo do histórico (com o tamanho dele quando o ponto foi achado): não muda quando a saída
/// nova empurra as linhas para cima (até o histórico encher).
fn absoluta(p: Point, historico: usize) -> (i64, usize) {
    (p.line.0 as i64 + historico as i64, p.column.0)
}

impl Busca {
    pub fn termo(&self) -> &str {
        &self.termo
    }

    pub fn opcoes(&self) -> Opcoes {
        self.opcoes
    }

    pub fn invalida(&self) -> bool {
        self.invalida
    }

    pub fn achados(&self) -> &[Match] {
        &self.achados
    }

    pub fn atual(&self) -> Option<&Match> {
        self.atual.and_then(|i| self.achados.get(i))
    }

    /// "N de M": a posição do atual contada de baixo (1 = o mais recente), o total e se passou do [`LIMITE`]. `None`
    /// sem achado.
    pub fn contagem(&self) -> Option<(usize, usize, bool)> {
        let i = self.atual?;
        Some((self.achados.len() - i, self.achados.len(), self.passou))
    }

    /// Texto ou opções novos: procura de novo e o atual passa a ser o primeiro achado de baixo para cima a partir do fim
    /// da parte à vista (a busca começa onde você está olhando).
    pub fn definir<T>(&mut self, termo: &str, opcoes: Opcoes, term: &Term<T>) {
        self.termo = termo.to_string();
        self.opcoes = opcoes;
        self.procurar(term);
        let desloc = term.grid().display_offset() as i32;
        let fim_da_vista = Point::new(Line(term.screen_lines() as i32 - 1 - desloc), term.last_column());
        self.atual = self.achados.iter().rposition(|m| *m.start() <= fim_da_vista).or_else(|| self.achados.len().checked_sub(1));
    }

    /// A tela mudou (saída nova, tamanho novo): procura de novo e fica no mesmo achado (pela linha contada do começo do
    /// histórico), ou no de cima mais perto dele.
    pub fn refazer<T>(&mut self, term: &Term<T>) {
        // o atual guardado tem as linhas de antes da mudança, mas a conta do começo do histórico é a mesma (a linha
        // desceu tanto quanto o histórico cresceu)
        let antes = self.atual().map(|m| absoluta(*m.start(), self.historico));
        self.procurar(term);
        let h = self.historico;
        self.atual = match antes {
            None => self.achados.len().checked_sub(1),
            Some(a) => {
                let pos = |m: &Match| absoluta(*m.start(), h);
                self.achados.iter().position(|m| pos(m) == a).or_else(|| self.achados.iter().rposition(|m| pos(m) < a)).or_else(|| (!self.achados.is_empty()).then_some(0))
            }
        };
    }

    fn procurar<T>(&mut self, term: &Term<T>) {
        self.achados.clear();
        self.passou = false;
        self.invalida = false;
        self.atual = None;
        self.historico = term.grid().history_size();
        let Some(p) = padrao(&self.termo, self.opcoes) else { return };
        let Ok(mut regex) = RegexSearch::new(&p) else {
            self.invalida = true;
            return;
        };
        let inicio = Point::new(term.topmost_line(), Column(0));
        let fim = Point::new(term.bottommost_line(), term.last_column());
        for m in RegexIter::new(inicio, fim, Direction::Right, term, &mut regex) {
            if self.achados.len() == LIMITE {
                self.passou = true;
                break;
            }
            self.achados.push(m);
        }
    }

    /// O próximo achado (Enter): o de cima do atual, mais antigo; do mais antigo volta ao mais recente.
    pub fn proximo(&mut self) -> Option<&Match> {
        let n = self.achados.len();
        if n == 0 {
            return None;
        }
        self.atual = Some(match self.atual {
            Some(0) | None => n - 1,
            Some(i) => i - 1,
        });
        self.atual()
    }

    /// O achado anterior (Shift+Enter): o de baixo do atual, mais recente; do mais recente volta ao mais antigo.
    pub fn anterior(&mut self) -> Option<&Match> {
        let n = self.achados.len();
        if n == 0 {
            return None;
        }
        self.atual = Some(match self.atual {
            Some(i) if i + 1 < n => i + 1,
            _ => 0,
        });
        self.atual()
    }

    /// Esquece os achados (a caixa fechou); o texto e as opções ficam para a próxima vez.
    pub fn limpar(&mut self) {
        self.achados.clear();
        self.atual = None;
        self.passou = false;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::cores::Cores;
    use crate::motor::Motor;

    fn motor_com(linhas: &[&str], cols: u16, altura: u16) -> Motor {
        let mut m = Motor::novo(cols, altura);
        let cores = Cores::default();
        for (i, l) in linhas.iter().enumerate() {
            if i > 0 {
                m.alimentar(b"\r\n", &cores);
            }
            m.alimentar(l.as_bytes(), &cores);
        }
        m
    }

    fn texto(m: &Motor, achado: &Match) -> String {
        m.term.bounds_to_string(*achado.start(), *achado.end())
    }

    #[test]
    fn padrao_escapa_e_forca_as_maiusculas() {
        let sem = Opcoes::default();
        assert_eq!(padrao("", sem), None);
        assert_eq!(padrao("a.b", sem).unwrap(), "(?i)(?:a\\.b)");
        assert_eq!(padrao("a.b", Opcoes { regex: true, maiusculas: true }).unwrap(), "(?-i)(?:a.b)");
    }

    #[test]
    fn acha_no_historico_e_comeca_pelo_mais_recente() {
        // 30 linhas num terminal de 5: as primeiras foram para o histórico
        let linhas: Vec<String> = (0..30).map(|i| if i % 10 == 3 { format!("erro {i}") } else { format!("ok {i}") }).collect();
        let refs: Vec<&str> = linhas.iter().map(|s| s.as_str()).collect();
        let m = motor_com(&refs, 20, 5);
        assert!(m.term.grid().history_size() > 0);
        let mut b = Busca::default();
        b.definir("erro", Opcoes::default(), &m.term);
        assert_eq!(b.achados().len(), 3);
        // as três no histórico (a tela mostra as linhas 25 a 29)
        assert!(b.achados().iter().all(|a| a.start().line.0 < 0));
        assert_eq!(b.contagem(), Some((1, 3, false)));
        assert_eq!(texto(&m, b.atual().unwrap()), "erro");
        assert_eq!(m.term.bounds_to_string(Point::new(b.atual().unwrap().start().line, Column(0)), *b.atual().unwrap().end()), "erro");
        // o atual é o da linha 23
        let linha_do = |b: &Busca| b.atual().unwrap().start().line;
        let l23 = linha_do(&b);
        b.proximo();
        assert_eq!(b.contagem(), Some((2, 3, false)));
        assert!(linha_do(&b) < l23);
        b.proximo();
        assert_eq!(b.contagem(), Some((3, 3, false)));
        // a volta ao começo: do mais antigo para o mais recente, e o contrário
        b.proximo();
        assert_eq!(b.contagem(), Some((1, 3, false)));
        assert_eq!(linha_do(&b), l23);
        // do mais recente, o anterior (para baixo) volta ao mais antigo
        b.anterior();
        assert_eq!(b.contagem(), Some((3, 3, false)));
        b.anterior();
        assert_eq!(b.contagem(), Some((2, 3, false)));
    }

    #[test]
    fn maiusculas_e_minusculas() {
        let m = motor_com(&["Erro aqui", "erro ali", "ERRO"], 20, 5);
        let mut b = Busca::default();
        b.definir("erro", Opcoes::default(), &m.term);
        assert_eq!(b.achados().len(), 3);
        // sem diferenciar, mesmo com maiúscula no texto (o RegexSearch sozinho passaria a diferenciar)
        b.definir("Erro", Opcoes::default(), &m.term);
        assert_eq!(b.achados().len(), 3);
        b.definir("Erro", Opcoes { maiusculas: true, regex: false }, &m.term);
        assert_eq!(b.achados().len(), 1);
        b.definir("erro", Opcoes { maiusculas: true, regex: false }, &m.term);
        assert_eq!(b.achados().len(), 1);
        assert_eq!(b.atual().unwrap().start().line, Line(1));
    }

    #[test]
    fn regex_e_texto_literal() {
        let m = motor_com(&["porta 8080", "porta 22", "a.b axb"], 20, 5);
        let mut b = Busca::default();
        b.definir("porta \\d+", Opcoes { regex: true, maiusculas: false }, &m.term);
        assert_eq!(b.achados().len(), 2);
        assert_eq!(texto(&m, &b.achados()[0]), "porta 8080");
        // sem a opção de regex, o ponto é ponto
        b.definir("a.b", Opcoes::default(), &m.term);
        assert_eq!(b.achados().len(), 1);
        b.definir("a.b", Opcoes { regex: true, maiusculas: false }, &m.term);
        assert_eq!(b.achados().len(), 2);
        // regex inválida: sem achados, marcada
        b.definir("(porta", Opcoes { regex: true, maiusculas: false }, &m.term);
        assert!(b.invalida());
        assert_eq!(b.contagem(), None);
        b.definir("(porta", Opcoes::default(), &m.term);
        assert!(!b.invalida());
        assert_eq!(b.achados().len(), 0);
    }

    #[test]
    fn contagem_e_limite() {
        let m = motor_com(&["x x x x x", "x x x"], 20, 5);
        let mut b = Busca::default();
        b.definir("x", Opcoes::default(), &m.term);
        assert_eq!(b.contagem(), Some((1, 8, false)));
        // mais que o limite: conta até ele e avisa
        let linhas: Vec<String> = (0..120).map(|_| "y ".repeat(10)).collect();
        let refs: Vec<&str> = linhas.iter().map(|s| s.as_str()).collect();
        let m = motor_com(&refs, 20, 5);
        b.definir("y", Opcoes::default(), &m.term);
        assert_eq!(b.contagem(), Some((1, LIMITE, true)));
        b.definir("", Opcoes::default(), &m.term);
        assert_eq!(b.contagem(), None);
    }

    #[test]
    fn refazer_fica_no_mesmo_achado() {
        let mut m = motor_com(&["alvo 1", "nada", "alvo 2", "nada"], 20, 4);
        let mut b = Busca::default();
        b.definir("alvo", Opcoes::default(), &m.term);
        b.proximo();
        assert_eq!(texto(&m, b.atual().unwrap()), "alvo");
        let antes = b.atual().unwrap().start().line;
        // saída nova empurra as linhas para o histórico
        m.alimentar(b"\r\nmais\r\nalvo 3\r\nfim", &Cores::default());
        b.refazer(&m.term);
        assert_eq!(b.achados().len(), 3);
        // o mesmo "alvo 1", agora 3 linhas mais acima
        assert_eq!(b.atual().unwrap().start().line, Line(antes.0 - 3));
        assert_eq!(b.contagem(), Some((3, 3, false)));
    }

    #[test]
    fn comeca_onde_a_vista_esta() {
        let linhas: Vec<String> = (0..40).map(|i| format!("alvo {i}")).collect();
        let refs: Vec<&str> = linhas.iter().map(|s| s.as_str()).collect();
        let mut m = motor_com(&refs, 20, 5);
        m.term.scroll_display(alacritty_terminal::grid::Scroll::Delta(10));
        let mut b = Busca::default();
        b.definir("alvo", Opcoes::default(), &m.term);
        // a última linha à vista é a 29 (a tela mostra 35 a 39; rolada 10 para cima, 25 a 29)
        let a = b.atual().unwrap();
        assert_eq!(m.term.bounds_to_string(*a.start(), Point::new(a.start().line, Column(6))), "alvo 29");
    }
}
