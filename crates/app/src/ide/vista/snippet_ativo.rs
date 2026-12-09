//! O "modo snippet" do VS Code: depois de um item do autocompletar com campos (`foo(${1:a}, ${2:b})$0`), o Tab vai
//! para o campo seguinte selecionando o texto dele, o Shift+Tab volta, e chegar no `$0` (ou no fim do snippet, sem
//! ele) termina. O editor do gpui-kit não tem campos de snippet: aqui fica só a conta (onde está cada campo, em bytes,
//! acompanhando as edições), testável sem editor; quem liga as teclas e a seleção é `lsp.rs`.
//!
//! As faixas acompanham as edições como no VS Code: o texto digitado dentro do campo ativo (ou colado nas pontas
//! dele) aumenta o campo; edições antes de um campo o deslocam; um campo cujo texto todo foi trocado (um campo dentro
//! de outro que foi reescrito) some e o Tab passa por cima dele. Campos com o mesmo número são espelhos: o app põe um
//! cursor em cada um.

use linguagens::snippet::Snippet;
use std::collections::BTreeMap;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Campo {
    numero: u32,
    faixa: Range<usize>,
    /// O texto todo dele foi trocado por uma edição maior (estava dentro de outro campo reescrito).
    apagado: bool,
}

/// Para onde a seleção vai ao chegar num campo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destino {
    /// As faixas do campo: a primeira é a principal (o cursor ativo); as outras, os espelhos.
    pub faixas: Vec<Range<usize>>,
    /// As opções, se for um campo de escolha (`${1|a,b|}`).
    pub escolhas: Option<Vec<String>>,
    /// É o `$0` (ou o fim do snippet): o modo termina aqui.
    pub ultimo: bool,
}

#[derive(Clone, Debug)]
pub struct SnippetAtivo {
    campos: Vec<Campo>,
    /// Os números na ordem do Tab: 1, 2, 3… e o 0 por último.
    ordem: Vec<u32>,
    atual: usize,
    escolhas: BTreeMap<u32, Vec<String>>,
    /// O snippet inteiro no texto.
    limite: Range<usize>,
    /// O tamanho do texto depois da última edição vista (outro tamanho: há edição ainda não vista).
    tamanho: usize,
}

/// Onde um ponto do texto vai parar depois de trocar `ini..fim_antigo` por um texto que termina em `fim_novo`.
/// `a_esquerda`: um texto inserido bem no ponto fica depois dele (o ponto não anda).
fn mapear(p: usize, ini: usize, fim_antigo: usize, fim_novo: usize, a_esquerda: bool) -> usize {
    if p < ini {
        p
    } else if p > fim_antigo || (p == fim_antigo && p > ini) {
        p - fim_antigo + fim_novo
    } else if a_esquerda {
        ini
    } else {
        fim_novo
    }
}

impl SnippetAtivo {
    /// O snippet `s` inserido no byte `inicio`, com o texto ficando com `tamanho` bytes. None: não há para onde ir com
    /// o Tab (nenhum campo numerado; o `$0` sozinho só põe o cursor).
    pub fn novo(inicio: usize, s: &Snippet, tamanho: usize) -> Option<SnippetAtivo> {
        let mut campos: Vec<Campo> = s.paradas.iter().map(|p| Campo { numero: p.numero, faixa: inicio + p.faixa.start..inicio + p.faixa.end, apagado: false }).collect();
        let mut ordem: Vec<u32> = campos.iter().map(|c| c.numero).filter(|n| *n > 0).collect();
        if ordem.is_empty() {
            return None;
        }
        ordem.sort_unstable();
        ordem.dedup();
        let limite = inicio..inicio + s.texto.len();
        if !campos.iter().any(|c| c.numero == 0) {
            // sem `$0`: o fim do snippet faz o papel dele
            campos.push(Campo { numero: 0, faixa: limite.end..limite.end, apagado: false });
        }
        ordem.push(0);
        Some(SnippetAtivo { campos, ordem, atual: 0, escolhas: s.escolhas.clone(), limite, tamanho })
    }

    /// O número do campo atual.
    pub fn numero(&self) -> u32 {
        self.ordem[self.atual]
    }

    pub fn tamanho(&self) -> usize {
        self.tamanho
    }

    /// O campo atual: as faixas (na ordem do texto; a primeira é a principal) e as opções.
    pub fn destino(&self) -> Destino {
        let n = self.numero();
        let faixas = self.campos.iter().filter(|c| c.numero == n && !c.apagado).map(|c| c.faixa.clone()).collect();
        Destino { faixas, escolhas: self.escolhas.get(&n).cloned(), ultimo: n == 0 }
    }

    /// Anda `passo` campos (1: o Tab, -1: o Shift+Tab), passando por cima dos apagados. None: não há para onde (o
    /// Shift+Tab no primeiro campo).
    pub fn ir(&mut self, passo: isize) -> Option<Destino> {
        let mut i = self.atual as isize;
        loop {
            i += passo.signum();
            if i < 0 || i >= self.ordem.len() as isize {
                return None;
            }
            let n = self.ordem[i as usize];
            // o `$0` sempre vale (mesmo apagado, é onde o snippet termina)
            if n == 0 || self.campos.iter().any(|c| c.numero == n && !c.apagado) {
                self.atual = i as usize;
                return Some(self.destino());
            }
        }
    }

    /// Uma edição no texto (em bytes: `ini..fim_antigo` virou `ini..fim_novo`). false: o snippet acabou (a edição
    /// levou o snippet inteiro, como um desfazer da inserção).
    pub fn editar(&mut self, ini: usize, fim_antigo: usize, fim_novo: usize) -> bool {
        if fim_antigo < ini || fim_novo < ini {
            return false;
        }
        self.tamanho = (self.tamanho + fim_novo).saturating_sub(fim_antigo);
        let ativo = self.numero();
        // a edição levou o snippet inteiro (e não é o texto digitado no lugar do campo ativo)
        let l = &self.limite;
        let no_ativo = self.campos.iter().any(|c| c.numero == ativo && c.faixa.start <= ini && fim_antigo <= c.faixa.end);
        if !l.is_empty() && ini <= l.start && fim_antigo >= l.end && !no_ativo {
            return false;
        }
        for c in &mut self.campos {
            let (s, e) = (c.faixa.start, c.faixa.end);
            // o texto todo do campo (e mais) foi trocado: um campo de dentro de outro que foi reescrito (um campo vazio
            // na ponta do trecho trocado fica)
            let na_ponta = s == e && (s == ini || s == fim_antigo);
            if c.numero != ativo && c.numero != 0 && ini <= s && e <= fim_antigo && fim_antigo - ini > e - s && !na_ponta {
                c.apagado = true;
            }
            // o campo ativo cresce com o que se digita nas pontas; os outros não
            let cresce = c.numero == ativo;
            let novo_ini = mapear(s, ini, fim_antigo, fim_novo, cresce);
            let novo_fim = mapear(e, ini, fim_antigo, fim_novo, !cresce).max(novo_ini);
            c.faixa = novo_ini..novo_fim;
        }
        self.limite = mapear(self.limite.start, ini, fim_antigo, fim_novo, false)..mapear(self.limite.end, ini, fim_antigo, fim_novo, false);
        true
    }

    /// A seleção está num dos campos (com as pontas)? Fora deles, o modo termina (como no VS Code).
    pub fn contem(&self, sel: &Range<usize>) -> bool {
        self.campos.iter().any(|c| !c.apagado && c.faixa.start <= sel.start && sel.end <= c.faixa.end)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use linguagens::snippet::expandir;

    /// Aplica a edição num texto e no snippet (como o editor faria).
    fn editar(t: &mut String, s: &mut SnippetAtivo, faixa: Range<usize>, novo: &str) -> bool {
        t.replace_range(faixa.clone(), novo);
        s.editar(faixa.start, faixa.end, faixa.start + novo.len())
    }

    fn textos(t: &str, d: &Destino) -> Vec<String> {
        d.faixas.iter().map(|f| t[f.clone()].to_string()).collect()
    }

    #[test]
    fn tab_anda_pelos_campos_e_termina_no_zero() {
        let s = expandir("soma(${1:a}, ${2:b})$0;");
        let mut t = format!("x = {};", s.texto);
        let mut a = SnippetAtivo::novo(4, &s, t.len()).unwrap();
        assert_eq!(textos(&t, &a.destino()), ["a"]);
        // digitar no lugar do "a" (selecionado): o campo vira o texto novo
        assert!(editar(&mut t, &mut a, 9..10, "x"));
        assert!(editar(&mut t, &mut a, 10..10, "yz"));
        assert_eq!(t, "x = soma(xyz, b);;");
        assert_eq!(textos(&t, &a.destino()), ["xyz"]);
        assert!(a.contem(&(12..12)));
        // Tab: o "b", já deslocado
        let d = a.ir(1).unwrap();
        assert_eq!((textos(&t, &d), d.ultimo), (vec!["b".to_string()], false));
        // Shift+Tab volta; antes do primeiro não há
        assert_eq!(textos(&t, &a.ir(-1).unwrap()), ["xyz"]);
        assert_eq!(a.ir(-1), None);
        assert_eq!(a.numero(), 1);
        a.ir(1);
        let d = a.ir(1).unwrap();
        assert!(d.ultimo);
        assert_eq!(d.faixas, vec![16..16]);
        assert_eq!(a.ir(1), None);
        assert_eq!(a.tamanho(), t.len());
    }

    #[test]
    fn sem_zero_o_fim_do_snippet_e_o_ultimo() {
        let s = expandir("if ${1:cond} {\n    ${2}\n}");
        let mut t = s.texto.clone();
        let mut a = SnippetAtivo::novo(0, &s, t.len()).unwrap();
        assert!(editar(&mut t, &mut a, 3..7, "x > 0"));
        a.ir(1);
        // digitar no campo vazio: ele cresce (é o ativo); o fim do snippet anda
        let d = a.destino();
        assert_eq!(d.faixas, vec![15..15]);
        assert!(editar(&mut t, &mut a, 15..15, "y();"));
        assert_eq!(textos(&t, &a.destino()), ["y();"]);
        let d = a.ir(1).unwrap();
        assert!(d.ultimo);
        assert_eq!(d.faixas, vec![t.len()..t.len()]);
        // só com o $0 (ou sem campos), não há modo
        assert!(SnippetAtivo::novo(0, &expandir("x = $0;"), 6).is_none());
        assert!(SnippetAtivo::novo(0, &expandir("abc"), 3).is_none());
    }

    #[test]
    fn ordem_pelo_numero_e_espelhos() {
        let s = expandir("for ${2:i} in ${1:lista} { $2 }");
        let mut t = s.texto.clone();
        let mut a = SnippetAtivo::novo(0, &s, t.len()).unwrap();
        assert_eq!(textos(&t, &a.destino()), ["lista"]);
        let d = a.ir(1).unwrap();
        assert_eq!(textos(&t, &d), ["i", "i"]);
        // o editor digita em cada cursor (dois eventos, um por espelho, na ordem)
        assert!(editar(&mut t, &mut a, d.faixas[0].clone(), "item"));
        let f = a.destino().faixas[1].clone();
        assert!(editar(&mut t, &mut a, f, "item"));
        assert_eq!(t, "for item in lista { item }");
        assert_eq!(textos(&t, &a.destino()), ["item", "item"]);
    }

    #[test]
    fn campos_vizinhos_e_edicoes_fora() {
        // dois campos vazios no mesmo lugar: só o ativo cresce; o outro anda
        let s = expandir("($1$2)");
        let mut t = s.texto.clone();
        let mut a = SnippetAtivo::novo(0, &s, t.len()).unwrap();
        assert!(editar(&mut t, &mut a, 1..1, "ab"));
        assert_eq!(textos(&t, &a.destino()), ["ab"]);
        assert_eq!(a.ir(1).unwrap().faixas, vec![3..3]);
        // uma edição antes do snippet (o import que o servidor põe no topo) desloca tudo
        assert!(editar(&mut t, &mut a, 0..0, "use x;\n"));
        assert_eq!(a.destino().faixas, vec![10..10]);
        assert!(a.contem(&(10..10)));
        assert!(!a.contem(&(0..0)));
        // depois do snippet: nada muda
        let n = t.len();
        assert!(editar(&mut t, &mut a, n..n, " // fim"));
        assert_eq!(a.destino().faixas, vec![10..10]);
    }

    #[test]
    fn campo_dentro_de_campo_reescrito_some() {
        let s = expandir("new ${1:Tipo(${2:arg})}$0");
        let mut t = s.texto.clone();
        let mut a = SnippetAtivo::novo(0, &s, t.len()).unwrap();
        assert_eq!(textos(&t, &a.destino()), ["Tipo(arg)"]);
        assert!(editar(&mut t, &mut a, 4..13, "X"));
        // o Tab pula o campo 2 (apagado) e vai ao $0
        let d = a.ir(1).unwrap();
        assert!(d.ultimo);
        assert_eq!(d.faixas, vec![5..5]);
        // reescrito só por dentro, o de dentro fica
        let s = expandir("new ${1:Tipo(${2:arg})}$0");
        let mut t = s.texto.clone();
        let mut a = SnippetAtivo::novo(0, &s, t.len()).unwrap();
        assert!(editar(&mut t, &mut a, 4..8, "Outro"));
        assert_eq!(textos(&t, &a.ir(1).unwrap()), ["arg"]);
    }

    #[test]
    fn desfazer_a_insercao_termina() {
        let s = expandir("soma(${1:a}, ${2:b})");
        let mut t = format!("x = {}", s.texto);
        let mut a = SnippetAtivo::novo(4, &s, t.len()).unwrap();
        // o desfazer troca o snippet pela palavra de antes
        assert!(!editar(&mut t, &mut a, 4..14, "so"));
    }

    #[test]
    fn escolhas_e_acentos() {
        let s = expandir("ação(${1|um,dois|}, ${2:ç})");
        let t = s.texto.clone();
        let mut a = SnippetAtivo::novo(0, &s, t.len()).unwrap();
        let d = a.destino();
        assert_eq!(d.escolhas, Some(vec!["um".to_string(), "dois".into()]));
        assert_eq!(textos(&t, &d), ["um"]);
        let d = a.ir(1).unwrap();
        assert_eq!((textos(&t, &d), d.escolhas), (vec!["ç".to_string()], None));
    }
}
