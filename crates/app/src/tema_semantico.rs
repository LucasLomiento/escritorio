//! As cores do realce semântico como o VS Code resolve (`ColorThemeData.getTokenStyle`): para um token com tipo,
//! modificadores e linguagem, cada propriedade (a cor, o itálico, o negrito, o sublinhado, o riscado) vem da regra de
//! `semanticTokenColors` do tema ou de `editor.semanticTokenColorCustomizations.rules` do usuário que casar com mais
//! pontos; o que nenhuma regra disser sai das regras padrão, que sondam os escopos TextMate do tema (`parameter` →
//! `variable.parameter`, `variable.readonly` → `variable.other.constant`…), resolvidos pelo mesmo casamento do realce
//! TextMate de `tema_vscode`.
//!
//! As regras padrão são as do próprio VS Code ([`TIPOS_DO_VSCODE`], [`MODIFICADORES_DO_VSCODE`]) e as das extensões
//! instaladas (`contributes.semanticTokenTypes` com os supertipos e `contributes.semanticTokenScopes`), lidas dos
//! `package.json` — só lidos, nada é escrito. O rust-analyzer usa tipos e modificadores próprios que o VS Code só sabe
//! pintar com a extensão dele; sem ela instalada, valem os de [`RUST_ANALYZER`].
//!
//! Os pontos de um seletor (`tipo.mod1.mod2:linguagem`, `*` no tipo para qualquer um): +10 pela linguagem, +100 pelo
//! tipo (menos 1 por nível de supertipo: `selfKeyword` casa com `keyword` valendo 99) e +100 por modificador. No empate,
//! a regra de depois vence (as do usuário vêm depois das do tema; as das extensões depois das do VS Code).

use crate::tema_vscode::{Estilo, Instalacao, TemaLido};
use gpui::{FontStyle, FontWeight, HighlightStyle, Hsla, StrikethroughStyle, UnderlineStyle, px};
use serde_json::Value;
use std::collections::HashMap;

/// As sondas padrão de cada tipo (as do VS Code: `tokenClassificationRegistry`). Cada uma é uma pilha de escopos; vale a
/// primeira que o tema pinta.
pub const TIPOS_DO_VSCODE: &[(&str, &[&str])] = &[
    ("comment", &["comment"]),
    ("string", &["string"]),
    ("keyword", &["keyword.control"]),
    ("number", &["constant.numeric"]),
    ("regexp", &["constant.regexp"]),
    ("operator", &["keyword.operator"]),
    ("namespace", &["entity.name.namespace"]),
    ("type", &["entity.name.type", "support.type"]),
    ("struct", &["entity.name.type.struct"]),
    ("class", &["entity.name.type.class", "support.class"]),
    ("interface", &["entity.name.type.interface"]),
    ("enum", &["entity.name.type.enum"]),
    ("typeParameter", &["entity.name.type.parameter"]),
    ("function", &["entity.name.function", "support.function"]),
    ("method", &["entity.name.function.member", "support.function"]),
    ("macro", &["entity.name.function.preprocessor"]),
    ("variable", &["variable.other.readwrite", "entity.name.variable"]),
    ("parameter", &["variable.parameter"]),
    ("property", &["variable.other.property"]),
    ("enumMember", &["variable.other.enummember"]),
    ("event", &["variable.other.event"]),
    ("decorator", &["entity.name.decorator", "entity.name.function"]),
];

/// As do VS Code para tipo com modificadores.
pub const MODIFICADORES_DO_VSCODE: &[(&str, &[&str])] = &[
    ("variable.readonly", &["variable.other.constant"]),
    ("property.readonly", &["variable.other.constant.property"]),
    ("type.defaultLibrary", &["support.type"]),
    ("class.defaultLibrary", &["support.class"]),
    ("interface.defaultLibrary", &["support.class"]),
    ("variable.defaultLibrary", &["support.variable", "support.other.variable"]),
    ("variable.defaultLibrary.readonly", &["support.constant"]),
    ("property.defaultLibrary", &["support.variable.property"]),
    ("property.defaultLibrary.readonly", &["support.constant.property"]),
    ("function.defaultLibrary", &["support.function"]),
    ("member.defaultLibrary", &["support.function"]),
];

/// Os tipos do rust-analyzer e os supertipos deles (os da extensão rust-analyzer do VS Code).
pub const RUST_ANALYZER_SUPERTIPOS: &[(&str, &str)] = &[
    ("angle", "punctuation"),
    ("arithmetic", "operator"),
    ("attributeBracket", "punctuation"),
    ("bitwise", "operator"),
    ("brace", "punctuation"),
    ("bracket", "punctuation"),
    ("builtinAttribute", "attribute"),
    ("character", "string"),
    ("colon", "punctuation"),
    ("comma", "punctuation"),
    ("comparison", "operator"),
    ("const", "variable"),
    ("derive", "attribute"),
    ("deriveHelper", "attribute"),
    ("dot", "punctuation"),
    ("escapeSequence", "string"),
    ("logical", "operator"),
    ("macroBang", "macro"),
    ("negation", "operator"),
    ("parenthesis", "punctuation"),
    ("procMacro", "macro"),
    ("selfKeyword", "keyword"),
    ("selfTypeKeyword", "keyword"),
    ("semicolon", "punctuation"),
    ("static", "variable"),
    ("toolModule", "decorator"),
];

/// Os escopos do rust-analyzer (os de `semanticTokenScopes` da extensão dele, mais `const` e `escapeSequence`, que o app
/// pinta como as constantes e os escapes da gramática TextMate do Rust). Só para a linguagem `rust`.
pub const RUST_ANALYZER: &[(&str, &[&str])] = &[
    ("attribute", &["meta.attribute.rust"]),
    ("boolean", &["constant.language.boolean.rust"]),
    ("builtinType", &["support.type.primitive.rust"]),
    ("constParameter", &["constant.other.caps.rust"]),
    ("enum", &["entity.name.type.enum.rust"]),
    ("formatSpecifier", &["punctuation.section.embedded.rust"]),
    ("function", &["entity.name.function.rust"]),
    ("interface", &["entity.name.type.trait.rust"]),
    ("keyword", &["keyword.other.rust"]),
    ("keyword.controlFlow", &["keyword.control.rust"]),
    ("lifetime", &["storage.modifier.lifetime.rust"]),
    ("macroBang", &["entity.name.function.macro.rust"]),
    ("method", &["entity.name.function.rust"]),
    ("struct", &["entity.name.type.struct.rust"]),
    ("typeAlias", &["entity.name.type.declaration.rust"]),
    ("union", &["entity.name.type.union.rust"]),
    ("variable", &["variable.other.rust"]),
    ("variable.constant", &["variable.other.constant.rust"]),
    ("const", &["variable.other.constant.rust"]),
    ("escapeSequence", &["constant.character.escape.rust"]),
    ("*.mutable", &["markup.underline"]),
];

/// Os tipos próprios do basedpyright (e do Pylance) e os supertipos deles (os da extensão Pylance do VS Code).
pub const PYTHON_SUPERTIPOS: &[(&str, &str)] = &[("selfParameter", "parameter"), ("clsParameter", "parameter"), ("module", "namespace"), ("magicFunction", "function"), ("builtinConstant", "constant")];

/// Os escopos do Pylance para os tipos do Python (os de `semanticTokenScopes` da extensão), para quando ela não está
/// instalada. Só para a linguagem `python`.
pub const PYTHON: &[(&str, &[&str])] = &[
    ("selfParameter", &["variable.parameter.function.language.special.self.python"]),
    ("clsParameter", &["variable.parameter.function.language.special.cls.python"]),
    ("magicFunction", &["support.function.magic.python"]),
    ("builtinConstant", &["constant.language.python"]),
    ("function.decorator", &["meta.function.decorator.python"]),
    ("class.decorator", &["meta.function.decorator.python"]),
];

// ---------------------------------------------------------------- seletores

/// Um seletor de token semântico: `tipo.mod1.mod2:linguagem` (`*` no tipo: qualquer um).
#[derive(Clone, Debug, PartialEq)]
pub struct Seletor {
    tipo: String,
    modificadores: Vec<String>,
    linguagem: Option<String>,
}

impl Seletor {
    /// Lê como o VS Code: de trás para a frente, `:` separa a linguagem e `.` os modificadores. `linguagem`: a da
    /// contribuição (a do seletor vale por cima). None: sem tipo.
    pub fn ler(s: &str, linguagem: Option<&str>) -> Option<Seletor> {
        let (mut fim, mut ling, mut modificadores) = (s.len(), linguagem.map(str::to_string), Vec::new());
        for (i, c) in s.char_indices().rev() {
            if c == ':' || c == '.' {
                let parte = s[i + 1..fim].to_string();
                fim = i;
                if c == ':' {
                    ling = Some(parte);
                } else {
                    modificadores.push(parte);
                }
            }
        }
        let tipo = s[..fim].trim().to_string();
        (!tipo.is_empty()).then_some(Seletor { tipo, modificadores, linguagem: ling })
    }

    /// Os pontos do casamento com um token (`hierarquia`: o tipo dele e os supertipos, nesta ordem). None: não casa.
    fn casa(&self, hierarquia: &[&str], modificadores: &[&str], linguagem: &str) -> Option<i64> {
        let mut pontos = 0;
        if let Some(l) = &self.linguagem {
            if l != linguagem {
                return None;
            }
            pontos += 10;
        }
        if self.tipo != "*" {
            let nivel = hierarquia.iter().position(|t| *t == self.tipo)?;
            pontos += 100 - nivel as i64;
        }
        if !self.modificadores.iter().all(|m| modificadores.contains(&m.as_str())) {
            return None;
        }
        Some(pontos + 100 * self.modificadores.len() as i64)
    }
}

// ---------------------------------------------------------------- as regras padrão

/// Os supertipos e as regras padrão (seletor → sondas de escopos), na ordem em que o VS Code as registra.
#[derive(Clone, Debug, Default)]
pub struct Contribuicoes {
    supertipos: HashMap<String, String>,
    padroes: Vec<(Seletor, Vec<Vec<String>>)>,
}

fn sondas(escopos: &[&str]) -> Vec<Vec<String>> {
    escopos.iter().map(|e| e.split_whitespace().map(str::to_string).collect()).collect()
}

impl Contribuicoes {
    /// As do VS Code, sem extensão nenhuma.
    pub fn do_vscode() -> Contribuicoes {
        let mut c = Contribuicoes::default();
        // `member` é o nome antigo de `method`
        c.supertipos.insert("member".into(), "method".into());
        for (sel, escopos) in TIPOS_DO_VSCODE.iter().chain(MODIFICADORES_DO_VSCODE) {
            c.registrar(sel, None, sondas(escopos));
        }
        c
    }

    fn registrar(&mut self, seletor: &str, linguagem: Option<&str>, sondas: Vec<Vec<String>>) {
        if let Some(s) = Seletor::ler(seletor, linguagem)
            && !sondas.is_empty()
        {
            self.padroes.push((s, sondas));
        }
    }

    /// O que um `package.json` de extensão contribui (`contributes`): os tipos novos com o supertipo e os escopos.
    pub fn juntar_pacote(&mut self, contributes: &Value) {
        for t in contributes.get("semanticTokenTypes").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(id), Some(sup)) = (t.get("id").and_then(Value::as_str), t.get("superType").and_then(Value::as_str)) {
                self.supertipos.insert(id.to_string(), sup.to_string());
            }
        }
        for c in contributes.get("semanticTokenScopes").and_then(Value::as_array).into_iter().flatten() {
            let linguagem = c.get("language").and_then(Value::as_str);
            for (sel, escopos) in c.get("scopes").and_then(Value::as_object).into_iter().flatten() {
                let escopos: Vec<&str> = escopos.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                self.registrar(sel, linguagem, sondas(&escopos));
            }
        }
    }

    /// Sem nenhuma extensão que fale de Rust, os tipos e escopos do rust-analyzer ([`RUST_ANALYZER`]).
    pub fn completar_rust_analyzer(&mut self) {
        if self.padroes.iter().any(|(s, _)| s.linguagem.as_deref() == Some("rust")) {
            return;
        }
        for (t, sup) in RUST_ANALYZER_SUPERTIPOS {
            self.supertipos.entry(t.to_string()).or_insert_with(|| sup.to_string());
        }
        for (sel, escopos) in RUST_ANALYZER {
            self.registrar(sel, Some("rust"), sondas(escopos));
        }
    }

    /// Sem a extensão Pylance (nenhuma extensão que fale de Python), os tipos e escopos dela ([`PYTHON`]): o
    /// basedpyright manda `selfParameter` e `clsParameter`, que sem o supertipo não casariam com nada.
    pub fn completar_python(&mut self) {
        if self.padroes.iter().any(|(s, _)| s.linguagem.as_deref() == Some("python")) {
            return;
        }
        for (t, sup) in PYTHON_SUPERTIPOS {
            self.supertipos.entry(t.to_string()).or_insert_with(|| sup.to_string());
        }
        for (sel, escopos) in PYTHON {
            self.registrar(sel, Some("python"), sondas(escopos));
        }
    }

    /// As do VS Code, as das extensões embutidas e das instaladas pelo usuário, e as do rust-analyzer e do Python se
    /// faltarem.
    pub fn da_instalacao(inst: &Instalacao) -> Contribuicoes {
        let mut c = Contribuicoes::do_vscode();
        for (pasta, embutido) in [(&inst.embutidas, true), (&inst.extensoes, false)] {
            for ext in crate::tema_vscode::pastas_de_extensoes(pasta, embutido) {
                let Some(pacote) = std::fs::read_to_string(ext.join("package.json")).ok().and_then(|t| crate::tema::ler_jsonc(t.trim_start_matches('\u{feff}'))) else { continue };
                if let Some(contrib) = pacote.get("contributes") {
                    c.juntar_pacote(contrib);
                }
            }
        }
        c.completar_rust_analyzer();
        c.completar_python();
        c
    }

    /// O tipo e os supertipos dele, do mais perto ao mais longe.
    fn hierarquia<'a>(&'a self, tipo: &'a str) -> Vec<&'a str> {
        let mut v = vec![tipo];
        while let Some(sup) = self.supertipos.get(*v.last().unwrap_or(&"")) {
            if v.contains(&sup.as_str()) || v.len() > 8 {
                break;
            }
            v.push(sup);
        }
        v
    }
}

// ---------------------------------------------------------------- o estilo

/// O estilo de um token semântico, cada propriedade só quando alguma regra diz.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EstiloSemantico {
    pub cor: Option<Hsla>,
    pub italico: Option<bool>,
    pub negrito: Option<bool>,
    pub sublinhado: Option<bool>,
    pub riscado: Option<bool>,
}

impl EstiloSemantico {
    /// O estilo para o editor. Só entra o que pinta (cor, itálico, negrito, sublinhado e riscado ligados): um
    /// "sem itálico" não tira o itálico do realce de baixo. None: nada a pintar.
    pub fn para_o_editor(&self) -> Option<HighlightStyle> {
        let sim = |b: Option<bool>| b == Some(true);
        let h = HighlightStyle {
            color: self.cor,
            font_style: sim(self.italico).then_some(FontStyle::Italic),
            font_weight: sim(self.negrito).then_some(FontWeight::BOLD),
            underline: sim(self.sublinhado).then_some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }),
            strikethrough: sim(self.riscado).then_some(StrikethroughStyle { thickness: px(1.), color: None }),
            ..Default::default()
        };
        (h != HighlightStyle::default()).then_some(h)
    }
}

/// Os pontos e o valor de cada propriedade, enquanto as regras são vistas.
#[derive(Default)]
struct Placar {
    cor: Option<(i64, Hsla)>,
    fonte: [Option<(i64, bool)>; 4],
}

impl Placar {
    /// Como o `_processStyle` do VS Code: a regra vale para cada propriedade que diz se tiver pelo menos os pontos de
    /// quem já disse.
    fn processar(&mut self, pontos: i64, e: &Estilo) {
        if let Some(c) = e.cor
            && self.cor.is_none_or(|(p, _)| p <= pontos)
        {
            self.cor = Some((pontos, c));
        }
        if let Some(f) = e.fonte {
            for (i, v) in [f.italico, f.negrito, f.sublinhado, f.riscado].into_iter().enumerate() {
                if self.fonte[i].is_none_or(|(p, _)| p <= pontos) {
                    self.fonte[i] = Some((pontos, v));
                }
            }
        }
    }

    fn completo(&self) -> bool {
        self.cor.is_some() && self.fonte.iter().all(Option::is_some)
    }

    /// O que já foi dito não muda mais (as regras padrão só preenchem o que falta).
    fn travar(&mut self) {
        if let Some(c) = &mut self.cor {
            c.0 = i64::MAX;
        }
        for f in self.fonte.iter_mut().flatten() {
            f.0 = i64::MAX;
        }
    }

    fn estilo(&self) -> EstiloSemantico {
        let f = |i: usize| self.fonte[i].map(|x| x.1);
        EstiloSemantico { cor: self.cor.map(|x| x.1), italico: f(0), negrito: f(1), sublinhado: f(2), riscado: f(3) }
    }
}

/// O realce semântico de um tema do VS Code: as regras semânticas dele (com as do usuário) e as regras padrão.
#[derive(Clone, Debug)]
pub struct RealceSemantico {
    tema: TemaLido,
    regras: Vec<(Seletor, Estilo)>,
    contrib: Contribuicoes,
}

impl RealceSemantico {
    pub fn novo(tema: &TemaLido, contrib: Contribuicoes) -> RealceSemantico {
        let regras = tema.semanticas.iter().filter(|(_, e)| !e.vazio()).filter_map(|(k, e)| Some((Seletor::ler(k, None)?, *e))).collect();
        RealceSemantico { tema: tema.clone(), regras, contrib }
    }

    /// O estilo de um token (`tipo` e `modificadores` como o servidor nomeia; `linguagem`: o `languageId`).
    pub fn estilo(&self, tipo: &str, modificadores: &[&str], linguagem: &str) -> EstiloSemantico {
        let hier = self.contrib.hierarquia(tipo);
        let mut placar = Placar::default();
        for (s, e) in &self.regras {
            if let Some(p) = s.casa(&hier, modificadores, linguagem) {
                placar.processar(p, e);
            }
        }
        if !placar.completo() {
            placar.travar();
            for (s, sondas) in &self.contrib.padroes {
                if let Some(p) = s.casa(&hier, modificadores, linguagem)
                    && let Some(e) = self.sondar(sondas)
                {
                    placar.processar(p, &e);
                }
            }
        }
        placar.estilo()
    }

    /// A primeira sonda que o tema pinta (como o `resolveScopes` do VS Code).
    fn sondar(&self, sondas: &[Vec<String>]) -> Option<Estilo> {
        sondas.iter().find_map(|pilha| {
            let p: Vec<&str> = pilha.iter().map(String::as_str).collect();
            let e = self.tema.estilo(&p);
            (!e.vazio()).then_some(e)
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::tema_vscode::{TipoUi, aplicar_personalizacoes, ler_tema};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// `#RRGGBB` em maiúsculas (os testes comparam sem diferença de caixa e sem o alfa opaco).
    fn hex(c: Option<Hsla>) -> String {
        c.map(|c| crate::tema_vscode::hex(c)[..7].to_uppercase()).unwrap_or_default()
    }

    /// Um tema de teste com as regras TextMate do Dark+ que importam aqui.
    fn tema(semanticas: &str) -> TemaLido {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("target").join("teste").join("tema-semantico");
        std::fs::create_dir_all(&dir).unwrap();
        // um arquivo por chamada (os testes rodam juntos)
        static N: AtomicUsize = AtomicUsize::new(0);
        let arq = dir.join(format!("t{}-{}.json", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let json = format!(
            r##"{{ "semanticHighlighting": true, "semanticTokenColors": {semanticas}, "tokenColors": [
              {{ "scope": "keyword", "settings": {{ "foreground": "#569CD6" }} }},
              {{ "scope": "keyword.control", "settings": {{ "foreground": "#C586C0" }} }},
              {{ "scope": "storage.modifier", "settings": {{ "foreground": "#569CD6" }} }},
              {{ "scope": ["entity.name.function", "support.function"], "settings": {{ "foreground": "#DCDCAA" }} }},
              {{ "scope": ["support.class", "support.type", "entity.name.type", "entity.name.namespace"], "settings": {{ "foreground": "#4EC9B0" }} }},
              {{ "scope": ["variable", "support.variable"], "settings": {{ "foreground": "#9CDCFE" }} }},
              {{ "scope": ["variable.other.constant", "variable.other.enummember"], "settings": {{ "foreground": "#4FC1FF" }} }},
              {{ "scope": "entity.name.function.preprocessor", "settings": {{ "foreground": "#569CD6" }} }},
              {{ "scope": "markup.underline", "settings": {{ "fontStyle": "underline" }} }},
              {{ "scope": "comment", "settings": {{ "foreground": "#6A9955", "fontStyle": "italic" }} }}
            ] }}"##
        );
        std::fs::write(&arq, json).unwrap();
        ler_tema(&arq, TipoUi::Escuro).unwrap()
    }

    fn realce(semanticas: &str) -> RealceSemantico {
        let mut c = Contribuicoes::do_vscode();
        c.completar_rust_analyzer();
        RealceSemantico::novo(&tema(semanticas), c)
    }

    #[test]
    fn le_seletores_como_o_vscode() {
        let s = Seletor::ler("variable.readonly.static:rust", None).unwrap();
        assert_eq!((s.tipo.as_str(), s.linguagem.as_deref()), ("variable", Some("rust")));
        assert_eq!(s.modificadores, vec!["static".to_string(), "readonly".into()]);
        assert_eq!(Seletor::ler("*.declaration", Some("ts")).unwrap().linguagem.as_deref(), Some("ts"));
        assert!(Seletor::ler(".readonly", None).is_none());
        // pontos: linguagem 10, tipo 100 (menos o nível do supertipo), 100 por modificador
        let c = Contribuicoes { supertipos: [("selfKeyword".to_string(), "keyword".to_string())].into(), padroes: vec![] };
        let h = c.hierarquia("selfKeyword");
        assert_eq!(h, vec!["selfKeyword", "keyword"]);
        assert_eq!(Seletor::ler("keyword", None).unwrap().casa(&h, &[], "rust"), Some(99));
        assert_eq!(Seletor::ler("selfKeyword:rust", None).unwrap().casa(&h, &[], "rust"), Some(110));
        assert_eq!(Seletor::ler("*.mutable", None).unwrap().casa(&h, &["mutable"], "rust"), Some(100));
        assert_eq!(Seletor::ler("keyword.mutable", None).unwrap().casa(&h, &[], "rust"), None);
        assert_eq!(Seletor::ler("keyword:python", None).unwrap().casa(&h, &[], "rust"), None);
    }

    #[test]
    fn sem_regra_semantica_vale_o_escopo_textmate_padrao() {
        let r = realce("{}");
        let c = |t: &str, m: &[&str], l: &str| hex(r.estilo(t, m, l).cor);
        assert_eq!(c("parameter", &[], "typescript"), "#9CDCFE");
        assert_eq!(c("variable", &["declaration"], "typescript"), "#9CDCFE");
        // o modificador mais específico vence: readonly → variable.other.constant
        assert_eq!(c("variable", &["readonly"], "typescript"), "#4FC1FF");
        assert_eq!(c("property", &[], "typescript"), "#9CDCFE");
        assert_eq!(c("enumMember", &[], "typescript"), "#4FC1FF");
        assert_eq!(c("namespace", &[], "typescript"), "#4EC9B0");
        assert_eq!(c("class", &[], "typescript"), "#4EC9B0");
        assert_eq!(c("interface", &[], "typescript"), "#4EC9B0");
        assert_eq!(c("typeParameter", &[], "typescript"), "#4EC9B0");
        assert_eq!(c("function", &[], "typescript"), "#DCDCAA");
        assert_eq!(c("method", &["defaultLibrary"], "typescript"), "#DCDCAA");
        assert_eq!(c("member", &[], "typescript"), "#DCDCAA");
        assert_eq!(c("variable", &["defaultLibrary"], "typescript"), "#9CDCFE");
        // macro: entity.name.function.preprocessor (azul no Dark+)
        assert_eq!(c("macro", &[], "c"), "#569CD6");
        // sem sonda (label) ou sem regra no tema: nada (fica o realce de baixo)
        assert!(r.estilo("label", &[], "rust").para_o_editor().is_none());
        assert!(r.estilo("desconhecido", &[], "rust").para_o_editor().is_none());
        // a fonte vem junto da sonda
        let e = r.estilo("comment", &[], "rust");
        assert_eq!((hex(e.cor).as_str(), e.italico), ("#6A9955", Some(true)));
        assert_eq!(e.para_o_editor().unwrap().font_style, Some(FontStyle::Italic));
    }

    #[test]
    fn rust_analyzer_sem_a_extensao() {
        let r = realce("{}");
        let c = |t: &str, m: &[&str]| hex(r.estilo(t, m, "rust").cor);
        // as palavras-chave comuns em azul (keyword.other), as de controle em roxo (keyword.control)
        assert_eq!(c("keyword", &[]), "#569CD6");
        assert_eq!(c("keyword", &["controlFlow"]), "#C586C0");
        // self: supertipo keyword
        assert_eq!(c("selfKeyword", &[]), "#569CD6");
        assert_eq!(c("lifetime", &[]), "#569CD6");
        assert_eq!(c("builtinType", &[]), "#4EC9B0");
        assert_eq!(c("macroBang", &[]), "#DCDCAA");
        assert_eq!(c("variable", &[]), "#9CDCFE");
        assert_eq!(c("const", &[]), "#4FC1FF");
        assert_eq!(c("enumMember", &[]), "#4FC1FF");
        assert_eq!(c("namespace", &[]), "#4EC9B0");
        assert_eq!(c("struct", &[]), "#4EC9B0");
        assert_eq!(c("interface", &[]), "#4EC9B0");
        assert_eq!(c("parameter", &[]), "#9CDCFE");
        // variável mutável: sublinhada (como a extensão faz), com a cor de variável
        let e = r.estilo("variable", &["mutable", "declaration"], "rust");
        assert_eq!((hex(e.cor).as_str(), e.sublinhado), ("#9CDCFE", Some(true)));
        assert!(e.para_o_editor().unwrap().underline.is_some());
        // só para rust: em outra linguagem `keyword` é keyword.control
        assert_eq!(hex(r.estilo("keyword", &[], "typescript").cor), "#C586C0");
        // com uma extensão que fala de Rust, os do app ficam de fora
        let mut c2 = Contribuicoes::do_vscode();
        c2.juntar_pacote(&serde_json::json!({ "semanticTokenScopes": [{ "language": "rust", "scopes": { "keyword": ["storage.modifier"] } }] }));
        c2.completar_rust_analyzer();
        assert!(!c2.supertipos.contains_key("selfKeyword"));
    }

    #[test]
    fn regras_do_tema_e_do_usuario_com_especificidade() {
        let r = realce(
            r##"{ "variable": "#111111", "variable.readonly": { "foreground": "#222222", "bold": true }, "*.declaration": { "italic": true },
                 "parameter:python": "#333333", "selfKeyword": "#444444" }"##,
        );
        // a regra do tema vale por cima da sonda
        assert_eq!(hex(r.estilo("variable", &[], "ts").cor), "#111111");
        // o tipo com o modificador (200) vence o tipo só (100)
        let e = r.estilo("variable", &["readonly"], "ts");
        assert_eq!((hex(e.cor).as_str(), e.negrito), ("#222222", Some(true)));
        // cada propriedade por si: a cor do tipo e o itálico do *.declaration
        let e = r.estilo("variable", &["declaration"], "ts");
        assert_eq!((hex(e.cor).as_str(), e.italico), ("#111111", Some(true)));
        // :linguagem só na linguagem certa; fora dela vale a sonda
        assert_eq!(hex(r.estilo("parameter", &[], "python").cor), "#333333");
        assert_eq!(hex(r.estilo("parameter", &[], "rust").cor), "#9CDCFE");
        assert_eq!(hex(r.estilo("selfKeyword", &[], "rust").cor), "#444444");
        // as do usuário (editor.semanticTokenColorCustomizations) entram por cima
        let mut t = tema(r##"{ "parameter": "#555555" }"##);
        let settings = serde_json::json!({ "editor.semanticTokenColorCustomizations": { "rules": { "parameter": "#666666", "*.readonly": "#777777" } } });
        aplicar_personalizacoes(&mut t, settings.as_object().unwrap(), &["x"]);
        let r = RealceSemantico::novo(&t, Contribuicoes::do_vscode());
        assert_eq!(hex(r.estilo("parameter", &[], "ts").cor), "#666666");
        // *.readonly (100) empata com variable (sonda), mas a regra semântica vem antes das padrão
        assert_eq!(hex(r.estilo("variable", &["readonly"], "ts").cor), "#777777");
    }

    /// O Dark+ desta máquina com as extensões instaladas (as embutidas do TypeScript e do JavaScript contribuem escopos
    /// próprios). Sem VS Code, pula.
    #[test]
    fn dark_plus_desta_maquina() {
        use crate::tema_vscode::{carregar, instalacoes};
        let Some(inst) = instalacoes().into_iter().find(|i| i.nome == "VS Code") else {
            eprintln!("sem VS Code: teste pulado");
            return;
        };
        let (l, _) = carregar(&inst.temas(), &serde_json::Map::new(), Some("Dark+")).unwrap();
        assert!(l.semantico(), "o Dark+ liga o realce semântico (semanticHighlighting: true do dark_vs)");
        let r = RealceSemantico::novo(&l, Contribuicoes::da_instalacao(&inst));
        let c = |t: &str, m: &[&str], ling: &str| hex(r.estilo(t, m, ling).cor);
        for ling in ["typescript", "rust"] {
            assert_eq!(c("parameter", &["declaration"], ling), "#9CDCFE", "{ling}");
            assert_eq!(c("property", &[], ling), "#9CDCFE", "{ling}");
            assert_eq!(c("enumMember", &[], ling), "#4FC1FF", "{ling}");
            assert_eq!(c("namespace", &[], ling), "#4EC9B0", "{ling}");
            assert_eq!(c("interface", &[], ling), "#4EC9B0", "{ling}");
            assert_eq!(c("function", &[], ling), "#DCDCAA", "{ling}");
            assert_eq!(c("method", &[], ling), "#DCDCAA", "{ling}");
        }
        assert_eq!(c("variable", &["readonly"], "typescript"), "#4FC1FF");
        assert_eq!(c("variable", &["local"], "typescript"), "#9CDCFE");
        assert_eq!(c("class", &["declaration"], "typescript"), "#4EC9B0");
        assert_eq!(c("property", &["readonly"], "typescript"), "#4FC1FF");
        assert_eq!(c("variable", &["mutable"], "rust"), "#9CDCFE");
        assert_eq!(c("const", &[], "rust"), "#4FC1FF");
        assert_eq!(c("macroBang", &[], "rust"), "#DCDCAA");
        assert_eq!(c("selfKeyword", &[], "rust"), "#569CD6");
        assert_eq!(c("keyword", &["controlFlow"], "rust"), "#C586C0");
        assert_eq!(c("builtinType", &[], "rust"), "#4EC9B0");
        assert_eq!(c("lifetime", &[], "rust"), "#569CD6");
        // Python (os tipos do basedpyright): o self e o cls como parâmetro, os builtins pelos escopos support.*
        let py = |t: &str, m: &[&str]| c(t, m, "python");
        assert_eq!(py("parameter", &["declaration"]), "#9CDCFE");
        assert_eq!(py("selfParameter", &[]), "#9CDCFE");
        assert_eq!(py("clsParameter", &[]), "#9CDCFE");
        assert_eq!(py("property", &["classMember"]), "#9CDCFE");
        assert_eq!(py("class", &[]), "#4EC9B0");
        assert_eq!(py("class", &["defaultLibrary", "builtin"]), "#4EC9B0");
        assert_eq!(py("function", &["defaultLibrary", "builtin"]), "#DCDCAA");
        assert_eq!(py("method", &[]), "#DCDCAA");
        assert_eq!(py("variable", &[]), "#9CDCFE");
        assert_eq!(py("variable", &["readonly"]), "#4FC1FF");
        assert_eq!(py("namespace", &[]), "#4EC9B0");
        assert_eq!(py("decorator", &[]), "#DCDCAA");
        // sem a extensão Pylance, os tipos dela vêm do app
        let so_vscode = RealceSemantico::novo(&l, Contribuicoes::do_vscode());
        assert!(so_vscode.estilo("selfParameter", &[], "python").cor.is_none());
        let mut sem = Contribuicoes::do_vscode();
        sem.completar_python();
        let r2 = RealceSemantico::novo(&l, sem);
        assert_eq!(hex(r2.estilo("selfParameter", &[], "python").cor), "#9CDCFE");
        assert_eq!(hex(r2.estilo("clsParameter", &[], "python").cor), "#9CDCFE");
    }

    #[test]
    fn ligado_ou_desligado_pelo_tema_e_pelo_usuario() {
        let mut t = tema("{}");
        assert!(t.semantico());
        let desligar = serde_json::json!({ "editor.semanticHighlighting.enabled": false });
        aplicar_personalizacoes(&mut t, desligar.as_object().unwrap(), &["x"]);
        assert!(!t.semantico());
        // "configuredByTheme": o do tema
        let pelo_tema = serde_json::json!({ "editor.semanticHighlighting.enabled": "configuredByTheme" });
        aplicar_personalizacoes(&mut t, pelo_tema.as_object().unwrap(), &["x"]);
        assert!(t.semantico());
        t.semantico_do_tema = None;
        assert!(!t.semantico(), "sem dizer nada: desligado");
        let ligar = serde_json::json!({ "editor.semanticHighlighting.enabled": true });
        aplicar_personalizacoes(&mut t, ligar.as_object().unwrap(), &["x"]);
        assert!(t.semantico());
    }
}
