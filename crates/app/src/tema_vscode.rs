//! Os temas de cores do VS Code desta máquina: o tema de `workbench.colorTheme` (o `settings.json` do usuário),
//! procurado nas extensões embutidas na instalação e nas instaladas em `~/.vscode/extensions`, com os `include`, os
//! `tokenColors` (lista ou arquivo .tmTheme), as `colors`, as `semanticTokenColors` e as personalizações do usuário
//! (`workbench.colorCustomizations`, `editor.tokenColorCustomizations`, `editor.semanticTokenColorCustomizations`).
//!
//! A sintaxe sai do mesmo casamento de seletores do TextMate que o VS Code faz (prefixo por pontos, o mais específico
//! vence, seletores com vírgula e com pais): para cada nome de captura do realce do gpui-kit há escopos TextMate
//! representativos ([`CAPTURAS`]). As cores da interface que o tema não diz vêm dos padrões do VS Code ([`PADROES`]).
//!
//! Só lê: nada é escrito nas pastas do VS Code nem na instalação dele. Quem aplica no app é `tema.rs`.

use gpui::{Hsla, Rgba};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::tema::{Fontes, Tema, cor, ler_jsonc};

// ---------------------------------------------------------------- tipos

/// O `uiTheme` da extensão: a base de cores que o VS Code usa por baixo do tema.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TipoUi {
    #[default]
    Escuro,
    Claro,
    ContrasteEscuro,
    ContrasteClaro,
}

impl TipoUi {
    pub fn do_ui_theme(s: &str) -> TipoUi {
        match s {
            "vs" => TipoUi::Claro,
            "hc-black" => TipoUi::ContrasteEscuro,
            "hc-light" => TipoUi::ContrasteClaro,
            _ => TipoUi::Escuro,
        }
    }

    pub fn escuro(self) -> bool {
        matches!(self, TipoUi::Escuro | TipoUi::ContrasteEscuro)
    }

    pub fn contraste(self) -> bool {
        matches!(self, TipoUi::ContrasteEscuro | TipoUi::ContrasteClaro)
    }

    pub fn nome(self) -> &'static str {
        match self {
            TipoUi::Escuro => tr!("escuro"),
            TipoUi::Claro => tr!("claro"),
            TipoUi::ContrasteEscuro => tr!("alto contraste escuro"),
            TipoUi::ContrasteClaro => tr!("alto contraste claro"),
        }
    }

    fn indice(self) -> usize {
        match self {
            TipoUi::Escuro => 0,
            TipoUi::Claro => 1,
            TipoUi::ContrasteEscuro => 2,
            TipoUi::ContrasteClaro => 3,
        }
    }
}

/// O `fontStyle` do TextMate: palavras separadas por espaço; vazio desliga tudo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fonte {
    pub italico: bool,
    pub negrito: bool,
    pub sublinhado: bool,
    pub riscado: bool,
}

impl Fonte {
    pub fn ler(s: &str) -> Fonte {
        let mut f = Fonte::default();
        for p in s.split_whitespace() {
            match p {
                "italic" => f.italico = true,
                "bold" => f.negrito = true,
                "underline" => f.sublinhado = true,
                "strikethrough" => f.riscado = true,
                _ => {}
            }
        }
        f
    }
}

/// O estilo de um token: a cor e o `fontStyle`, cada um só quando a regra diz.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Estilo {
    pub cor: Option<Hsla>,
    pub fonte: Option<Fonte>,
}

impl Estilo {
    pub fn vazio(&self) -> bool {
        self.cor.is_none() && self.fonte.is_none()
    }

    /// `settings` de uma regra de `tokenColors`.
    fn do_token(v: &Value) -> Estilo {
        Estilo {
            cor: v.get("foreground").and_then(Value::as_str).and_then(cor),
            fonte: v.get("fontStyle").and_then(Value::as_str).map(Fonte::ler),
        }
    }

    /// Um valor de `semanticTokenColors`: a cor em texto ou `{foreground, fontStyle, bold, italic, underline,
    /// strikethrough}`.
    fn do_semantico(v: &Value) -> Estilo {
        if let Some(s) = v.as_str() {
            return Estilo { cor: cor(s), fonte: None };
        }
        let mut e = Estilo::do_token(v);
        let flag = |k: &str| v.get(k).and_then(Value::as_bool);
        if ["bold", "italic", "underline", "strikethrough"].iter().any(|k| flag(k).is_some()) {
            let mut f = e.fonte.unwrap_or_default();
            if let Some(b) = flag("bold") {
                f.negrito = b;
            }
            if let Some(b) = flag("italic") {
                f.italico = b;
            }
            if let Some(b) = flag("underline") {
                f.sublinhado = b;
            }
            if let Some(b) = flag("strikethrough") {
                f.riscado = b;
            }
            e.fonte = Some(f);
        }
        e
    }
}

/// Um seletor do TextMate: o escopo do token (`alvo`), os escopos de fora que precisam existir (`pais`, na ordem) e as
/// exclusões (`a - b`).
#[derive(Clone, Debug, PartialEq)]
pub struct Seletor {
    pub alvo: String,
    pub pais: Vec<String>,
    pub excluir: Vec<String>,
}

/// `seletor` casa com `escopo` por prefixo de pontos: `keyword.control` casa com `keyword.control.rust`, não com
/// `keyword.controlx`.
fn casa_escopo(seletor: &str, escopo: &str) -> bool {
    escopo == seletor || (escopo.starts_with(seletor) && escopo.as_bytes().get(seletor.len()) == Some(&b'.'))
}

impl Seletor {
    /// A especificidade (quantas partes o alvo tem, quantos pais) se casa com a pilha de escopos (de fora para dentro;
    /// o último é o do token).
    fn casa(&self, pilha: &[&str]) -> Option<(usize, usize)> {
        let (dentro, fora) = pilha.split_last()?;
        if !casa_escopo(&self.alvo, dentro) || self.excluir.iter().any(|e| casa_escopo(e, dentro) || fora.iter().any(|f| casa_escopo(e, f))) {
            return None;
        }
        // os pais, do mais perto ao mais longe, em ordem, entre os escopos de fora (não precisam ser vizinhos)
        let mut i = fora.len();
        for pai in self.pais.iter().rev() {
            loop {
                if i == 0 {
                    return None;
                }
                i -= 1;
                if casa_escopo(pai, fora[i]) {
                    break;
                }
            }
        }
        Some((self.alvo.split('.').count(), self.pais.len()))
    }
}

/// O `scope` de uma regra: texto (com vírgulas) ou lista de textos.
pub fn ler_seletores(v: &Value) -> Vec<Seletor> {
    let textos: Vec<&str> = match v {
        Value::String(s) => vec![s.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    textos
        .iter()
        .flat_map(|t| t.split(','))
        .filter_map(|s| {
            let mut partes = s.split(" - ");
            let principal: Vec<&str> = partes.next()?.split_whitespace().filter(|p| *p != ">").collect();
            let excluir = partes.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
            let (alvo, pais) = principal.split_last()?;
            Some(Seletor { alvo: alvo.to_string(), pais: pais.iter().map(|p| p.to_string()).collect(), excluir })
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct Regra {
    pub seletores: Vec<Seletor>,
    pub estilo: Estilo,
}

// ---------------------------------------------------------------- o tema lido

#[derive(Clone, Debug, Default)]
pub struct TemaLido {
    pub nome: String,
    pub tipo: TipoUi,
    /// As `colors` do tema (com os `include` e as personalizações do usuário por cima).
    pub cores: HashMap<String, Hsla>,
    /// As regras de `tokenColors`, na ordem (a de depois vence no empate).
    pub regras: Vec<Regra>,
    /// A regra sem `scope` (dos .tmTheme): texto e fundo do editor quando as `colors` não dizem.
    pub padrao_texto: Option<Hsla>,
    pub padrao_fundo: Option<Hsla>,
    /// `semanticTokenColors` (seletor → estilo), com as do usuário no fim.
    pub semanticas: Vec<(String, Estilo)>,
    /// `semanticHighlighting` do tema.
    pub semantico_do_tema: Option<bool>,
    /// O que o usuário disse (`editor.semanticHighlighting.enabled` ou `enabled` das personalizações); `None` =
    /// o que o tema disser.
    pub semantico_do_usuario: Option<bool>,
}

/// Até onde seguir `include` dentro de `include`.
const INCLUDES: usize = 8;

/// Lê um arquivo de tema (JSON com comentários ou .tmTheme) com os `include`.
pub fn ler_tema(caminho: &Path, tipo: TipoUi) -> Result<TemaLido, String> {
    let mut t = TemaLido { tipo, ..Default::default() };
    juntar_arquivo(&mut t, caminho, 0)?;
    Ok(t)
}

fn eh_tmtheme(caminho: &Path) -> bool {
    caminho.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("tmTheme") || e.eq_ignore_ascii_case("plist"))
}

fn ler_valor(caminho: &Path) -> Result<Value, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    let texto = texto.trim_start_matches('\u{feff}');
    let v = if eh_tmtheme(caminho) { ler_plist(texto) } else { ler_jsonc(texto) };
    v.ok_or_else(|| format!("{}: não deu para ler o tema", caminho.display()))
}

fn juntar_arquivo(t: &mut TemaLido, caminho: &Path, nivel: usize) -> Result<(), String> {
    if nivel > INCLUDES {
        return Err(format!("{}: include demais", caminho.display()));
    }
    let v = ler_valor(caminho)?;
    let pasta = caminho.parent().unwrap_or(Path::new("."));
    if eh_tmtheme(caminho) {
        // .tmTheme como tema inteiro: só as regras em `settings`
        if let Some(a) = v.get("settings").and_then(Value::as_array) {
            juntar_regras(t, a);
        }
        return Ok(());
    }
    // o incluído primeiro; este arquivo vale por cima (cores) e depois (regras)
    if let Some(inc) = v.get("include").and_then(Value::as_str) {
        juntar_arquivo(t, &pasta.join(inc), nivel + 1)?;
    }
    if let Some(n) = v.get("name").and_then(Value::as_str) {
        t.nome = n.to_string();
    }
    if let Some(c) = v.get("colors").and_then(Value::as_object) {
        for (k, val) in c {
            if let Some(x) = val.as_str().and_then(cor) {
                t.cores.insert(k.clone(), x);
            }
        }
    }
    match v.get("tokenColors") {
        Some(Value::Array(a)) => juntar_regras(t, a),
        Some(Value::String(s)) => {
            let arq = pasta.join(s);
            match ler_valor(&arq) {
                // .tmTheme: `settings`; .json: a lista direto ou `tokenColors`
                Ok(v) => {
                    let lista = v.as_array().or_else(|| v.get("settings").and_then(Value::as_array)).or_else(|| v.get("tokenColors").and_then(Value::as_array));
                    if let Some(a) = lista {
                        juntar_regras(t, a);
                    }
                }
                Err(e) => log::warn!("tema do VS Code: tokenColors não entrou: {e}"),
            }
        }
        _ => {}
    }
    if let Some(s) = v.get("semanticTokenColors").and_then(Value::as_object) {
        for (k, val) in s {
            t.semanticas.retain(|(x, _)| x != k);
            t.semanticas.push((k.clone(), Estilo::do_semantico(val)));
        }
    }
    if let Some(b) = v.get("semanticHighlighting").and_then(Value::as_bool) {
        t.semantico_do_tema = Some(b);
    }
    Ok(())
}

fn juntar_regras(t: &mut TemaLido, regras: &[Value]) {
    for r in regras {
        let Some(s) = r.get("settings") else { continue };
        let escopo = r.get("scope").filter(|e| e.as_str() != Some("") && !e.is_null());
        match escopo {
            None => {
                if let Some(c) = s.get("foreground").and_then(Value::as_str).and_then(cor) {
                    t.padrao_texto = Some(c);
                }
                if let Some(c) = s.get("background").and_then(Value::as_str).and_then(cor) {
                    t.padrao_fundo = Some(c);
                }
            }
            Some(e) => {
                let seletores = ler_seletores(e);
                let estilo = Estilo::do_token(s);
                if !seletores.is_empty() && !estilo.vazio() {
                    t.regras.push(Regra { seletores, estilo });
                }
            }
        }
    }
}

impl TemaLido {
    /// O estilo do token com esta pilha de escopos (de fora para dentro), como o VS Code resolve: para a cor e para o
    /// `fontStyle`, cada um, vale a regra mais específica que diz algo; no empate, a de depois.
    pub fn estilo(&self, pilha: &[&str]) -> Estilo {
        type Melhor<T> = Option<((usize, usize), T)>;
        let mut melhor_cor: Melhor<Hsla> = None;
        let mut melhor_fonte: Melhor<Fonte> = None;
        for r in &self.regras {
            let Some(esp) = r.seletores.iter().filter_map(|s| s.casa(pilha)).max() else { continue };
            if let Some(c) = r.estilo.cor
                && melhor_cor.is_none_or(|(e, _)| esp >= e)
            {
                melhor_cor = Some((esp, c));
            }
            if let Some(f) = r.estilo.fonte
                && melhor_fonte.is_none_or(|(e, _)| esp >= e)
            {
                melhor_fonte = Some((esp, f));
            }
        }
        Estilo { cor: melhor_cor.map(|x| x.1), fonte: melhor_fonte.map(|x| x.1) }
    }

    /// A cor da interface: a do tema (com as personalizações) ou o padrão do VS Code para o tipo do tema.
    pub fn cor(&self, chave: &str) -> Option<Hsla> {
        self.cor_n(chave, 0)
    }

    fn cor_n(&self, chave: &str, n: usize) -> Option<Hsla> {
        if let Some(c) = self.cores.get(chave) {
            return Some(*c);
        }
        match chave {
            "editor.foreground" if self.padrao_texto.is_some() => return self.padrao_texto,
            "editor.background" if self.padrao_fundo.is_some() => return self.padrao_fundo,
            _ => {}
        }
        if n > 8 {
            return None;
        }
        let p = PADROES.iter().find(|p| p.0 == chave)?;
        let v = [p.1, p.2, p.3, p.4][self.tipo.indice()];
        if v.is_empty() {
            return None;
        }
        if let Some(r) = v.strip_prefix('=') {
            let (k, alfa) = match r.split_once('*') {
                Some((k, a)) => (k, a.parse::<f32>().ok()),
                None => (r, None),
            };
            let c = self.cor_n(k, n + 1)?;
            return Some(match alfa {
                Some(a) => Hsla { a: c.a * a, ..c },
                None => c,
            });
        }
        cor(v)
    }

    /// O realce semântico vale? (`editor.semanticHighlighting.enabled`: `true`, `false` ou "configuredByTheme").
    pub fn semantico(&self) -> bool {
        self.semantico_do_usuario.or(self.semantico_do_tema).unwrap_or(false)
    }
}

// ---------------------------------------------------------------- .tmTheme (plist em XML)

/// O pedaço do plist que os .tmTheme usam (dict, array, key, string, true/false; números e datas viram texto).
pub fn ler_plist(texto: &str) -> Option<Value> {
    let mut p = Plist { s: texto, i: 0 };
    let (nome, auto) = p.tag()?;
    p.valor(&nome, auto)
}

struct Plist<'a> {
    s: &'a str,
    i: usize,
}

fn desescapar(t: &str) -> String {
    t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

impl Plist<'_> {
    /// A próxima tag (o nome, com `/` na de fechar; e se fecha sozinha), pulando `<?xml`, `<!DOCTYPE` e comentários.
    fn tag(&mut self) -> Option<(String, bool)> {
        loop {
            let ini = self.s[self.i..].find('<')? + self.i;
            if self.s[ini..].starts_with("<!--") {
                self.i = self.s[ini..].find("-->")? + ini + 3;
                continue;
            }
            let fim = self.s[ini..].find('>')? + ini;
            self.i = fim + 1;
            let dentro = &self.s[ini + 1..fim];
            if dentro.starts_with('?') || dentro.starts_with('!') {
                continue;
            }
            let auto = dentro.ends_with('/');
            let nome = dentro.trim_end_matches('/').split_whitespace().next()?.to_string();
            return Some((nome, auto));
        }
    }

    fn texto_ate(&mut self, fecha: &str) -> Option<String> {
        let fim = self.s[self.i..].find(fecha)? + self.i;
        let t = desescapar(&self.s[self.i..fim]);
        self.i = fim + fecha.len();
        Some(t)
    }

    fn valor(&mut self, nome: &str, auto: bool) -> Option<Value> {
        Some(match (nome, auto) {
            ("plist", false) => {
                let (n, a) = self.tag()?;
                self.valor(&n, a)?
            }
            ("dict", false) => {
                let mut m = Map::new();
                loop {
                    let (n, _) = self.tag()?;
                    if n == "/dict" {
                        break;
                    }
                    if n == "key" {
                        let k = self.texto_ate("</key>")?;
                        let (n2, a2) = self.tag()?;
                        let v = self.valor(&n2, a2)?;
                        m.insert(k, v);
                    }
                }
                Value::Object(m)
            }
            ("array", false) => {
                let mut v = Vec::new();
                loop {
                    let (n, a) = self.tag()?;
                    if n == "/array" {
                        break;
                    }
                    v.push(self.valor(&n, a)?);
                }
                Value::Array(v)
            }
            ("dict", true) => Value::Object(Map::new()),
            ("array", true) => Value::Array(Vec::new()),
            ("true", _) => Value::Bool(true),
            ("false", _) => Value::Bool(false),
            (_, true) => Value::String(String::new()),
            (n, false) => Value::String(self.texto_ate(&format!("</{n}>"))?),
        })
    }
}

// ---------------------------------------------------------------- personalizações do usuário

/// `[Tema]` (ou `[A][B]`, com `*` coringa) casa com algum dos nomes do tema (o id e o rótulo)?
fn casa_nomes(chave: &str, nomes: &[&str]) -> bool {
    chave.split('[').filter_map(|p| p.split(']').next()).filter(|p| !p.is_empty()).any(|padrao| nomes.iter().any(|n| coringa(padrao, n)))
}

fn coringa(padrao: &str, texto: &str) -> bool {
    let partes: Vec<&str> = padrao.split('*').collect();
    if partes.len() == 1 {
        return padrao == texto;
    }
    let mut resto = texto;
    for (i, p) in partes.iter().enumerate() {
        if i == 0 {
            let Some(r) = resto.strip_prefix(p) else { return false };
            resto = r;
        } else if i == partes.len() - 1 {
            return resto.ends_with(p);
        } else {
            let Some(pos) = resto.find(p) else { return false };
            resto = &resto[pos + p.len()..];
        }
    }
    true
}

/// As partes de uma personalização: a geral e as do tema (`"[Nome]": {...}`), nesta ordem.
fn partes_da_personalizacao<'a>(v: Option<&'a Value>, nomes: &[&str]) -> Vec<&'a Map<String, Value>> {
    let Some(o) = v.and_then(Value::as_object) else { return Vec::new() };
    let mut partes = vec![o];
    partes.extend(o.iter().filter(|(k, _)| k.starts_with('[') && casa_nomes(k, nomes)).filter_map(|(_, v)| v.as_object()));
    partes
}

/// Os grupos simples de `editor.tokenColorCustomizations` e os escopos de cada um (os do VS Code).
const GRUPOS_DE_TOKENS: &[(&str, &[&str])] = &[
    ("comments", &["comment", "punctuation.definition.comment"]),
    ("strings", &["string", "meta.embedded.assembly"]),
    ("keywords", &["keyword - keyword.operator", "keyword.control", "storage", "storage.type"]),
    ("numbers", &["constant.numeric"]),
    ("types", &["entity.name.type", "entity.name.class", "support.type", "support.class"]),
    ("functions", &["entity.name.function", "support.function"]),
    ("variables", &["variable", "entity.name.variable"]),
];

/// Aplica as personalizações do `settings.json` do VS Code. `nomes` = o id e o rótulo do tema (o `[Nome]` casa com
/// qualquer um).
pub fn aplicar_personalizacoes(t: &mut TemaLido, settings: &Map<String, Value>, nomes: &[&str]) {
    for parte in partes_da_personalizacao(settings.get("workbench.colorCustomizations"), nomes) {
        for (k, v) in parte {
            if k.starts_with('[') {
                continue;
            }
            if let Some(c) = v.as_str().and_then(cor) {
                t.cores.insert(k.clone(), c);
            }
        }
    }
    for parte in partes_da_personalizacao(settings.get("editor.tokenColorCustomizations"), nomes) {
        for (grupo, escopos) in GRUPOS_DE_TOKENS {
            let Some(v) = parte.get(*grupo) else { continue };
            let estilo = if v.is_string() { Estilo { cor: v.as_str().and_then(cor), fonte: None } } else { Estilo::do_token(v) };
            if !estilo.vazio() {
                let seletores = escopos.iter().flat_map(|e| ler_seletores(&Value::String(e.to_string()))).collect();
                t.regras.push(Regra { seletores, estilo });
            }
        }
        if let Some(a) = parte.get("textMateRules").and_then(Value::as_array) {
            juntar_regras(t, a);
        }
    }
    match settings.get("editor.semanticHighlighting.enabled") {
        Some(Value::Bool(b)) => t.semantico_do_usuario = Some(*b),
        _ => t.semantico_do_usuario = None,
    }
    for parte in partes_da_personalizacao(settings.get("editor.semanticTokenColorCustomizations"), nomes) {
        if let Some(b) = parte.get("enabled").and_then(Value::as_bool) {
            t.semantico_do_usuario = Some(b);
        }
        if let Some(r) = parte.get("rules").and_then(Value::as_object) {
            for (k, v) in r {
                t.semanticas.retain(|(x, _)| x != k);
                t.semanticas.push((k.clone(), Estilo::do_semantico(v)));
            }
        }
    }
}

// ---------------------------------------------------------------- os temas instalados

/// Um tema contribuído por uma extensão (`contributes.themes` do package.json).
#[derive(Clone, Debug, PartialEq)]
pub struct TemaInstalado {
    pub id: String,
    pub rotulo: String,
    pub tipo: TipoUi,
    pub caminho: PathBuf,
    /// Embutido na instalação do VS Code (e não de uma extensão instalada pelo usuário).
    pub embutido: bool,
}

impl TemaInstalado {
    /// O nome que vai em `workbench.colorTheme`: o `id`, ou o rótulo quando não há id.
    pub fn chave(&self) -> &str {
        if self.id.is_empty() { &self.rotulo } else { &self.id }
    }
}

/// As subpastas de extensões que valem: na pasta do usuário, as do `extensions.json` (sem ele, todas menos as de
/// `.obsolete`).
pub(crate) fn pastas_de_extensoes(pasta: &Path, embutido: bool) -> Vec<PathBuf> {
    let mut todas: Vec<PathBuf> = std::fs::read_dir(pasta).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    todas.sort();
    if embutido {
        return todas;
    }
    let nome = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ler = |arq: &str| std::fs::read_to_string(pasta.join(arq)).ok().and_then(|t| ler_jsonc(&t));
    if let Some(Value::Array(lista)) = ler("extensions.json") {
        let validas: HashSet<String> = lista
            .iter()
            .filter_map(|e| e.get("relativeLocation").and_then(Value::as_str).map(String::from).or_else(|| e.pointer("/location/path").and_then(Value::as_str).and_then(|p| p.rsplit('/').next()).map(String::from)))
            .collect();
        if !validas.is_empty() {
            return todas.into_iter().filter(|p| validas.contains(&nome(p))).collect();
        }
    }
    let obsoletas: HashSet<String> = ler(".obsolete").and_then(|v| v.as_object().map(|o| o.keys().cloned().collect())).unwrap_or_default();
    todas.into_iter().filter(|p| !obsoletas.contains(&nome(p)) && !nome(p).starts_with('.')).collect()
}

/// Os temas das extensões de uma pasta (`<pasta>/<extensão>/package.json`).
pub fn temas_da_pasta(pasta: &Path, embutido: bool) -> Vec<TemaInstalado> {
    let mut out = Vec::new();
    for ext in pastas_de_extensoes(pasta, embutido) {
        let Some(pacote) = std::fs::read_to_string(ext.join("package.json")).ok().and_then(|t| ler_jsonc(t.trim_start_matches('\u{feff}'))) else { continue };
        let Some(temas) = pacote.pointer("/contributes/themes").and_then(Value::as_array) else { continue };
        let nls: Option<Value> = std::fs::read_to_string(ext.join("package.nls.json")).ok().and_then(|t| ler_jsonc(t.trim_start_matches('\u{feff}')));
        let traduzir = |s: &str| -> String {
            match s.strip_prefix('%').and_then(|r| r.strip_suffix('%')) {
                Some(chave) => nls
                    .as_ref()
                    .and_then(|n| n.get(chave))
                    .and_then(|v| v.as_str().map(String::from).or_else(|| v.get("message").and_then(Value::as_str).map(String::from)))
                    .unwrap_or_else(|| chave.to_string()),
                None => s.to_string(),
            }
        };
        for t in temas {
            let Some(caminho) = t.get("path").and_then(Value::as_str) else { continue };
            let id = t.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
            let rotulo = t.get("label").and_then(Value::as_str).map(traduzir).unwrap_or_else(|| id.clone());
            if id.is_empty() && rotulo.is_empty() {
                continue;
            }
            let tipo = TipoUi::do_ui_theme(t.get("uiTheme").and_then(Value::as_str).unwrap_or("vs-dark"));
            out.push(TemaInstalado { id, rotulo, tipo, caminho: ext.join(caminho), embutido });
        }
    }
    out
}

/// O tema de `workbench.colorTheme`: casa com o id, depois com o rótulo (e sem diferença de maiúsculas).
pub fn escolher<'a>(lista: &'a [TemaInstalado], nome: &str) -> Option<&'a TemaInstalado> {
    lista
        .iter()
        .find(|t| t.id == nome)
        .or_else(|| lista.iter().find(|t| t.rotulo == nome))
        .or_else(|| lista.iter().find(|t| t.id.eq_ignore_ascii_case(nome) || t.rotulo.eq_ignore_ascii_case(nome)))
}

/// Sem `workbench.colorTheme`, o padrão do VS Code (o Dark Modern; nas versões antigas, o Dark+).
const PADRAO_DO_VSCODE: &[&str] = &["Default Dark Modern", "Dark Modern", "Default Dark+", "Dark+"];

/// Uma instalação do VS Code (ou de um parente: VSCodium, Cursor).
#[derive(Clone, Debug, PartialEq)]
pub struct Instalacao {
    pub nome: &'static str,
    /// O `settings.json` do usuário (pode não existir).
    pub settings: PathBuf,
    /// As extensões embutidas (`resources/app/extensions`).
    pub embutidas: PathBuf,
    /// As extensões do usuário (`~/.vscode/extensions`).
    pub extensoes: PathBuf,
}

/// `<raiz>/resources/app/extensions` ou, nas instalações novas do Windows, `<raiz>/<versão>/resources/app/extensions`
/// (a mais recente, se houver mais de uma).
fn extensoes_embutidas(raiz: &Path) -> Option<PathBuf> {
    let direto = raiz.join("resources").join("app").join("extensions");
    if direto.is_dir() {
        return Some(direto);
    }
    let mut achadas: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(raiz)
        .ok()?
        .flatten()
        .map(|e| e.path().join("resources").join("app").join("extensions"))
        .filter(|p| p.is_dir())
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
        .collect();
    achadas.sort();
    achadas.pop().map(|(_, p)| p)
}

/// As instalações achadas, a do VS Code primeiro.
pub fn instalacoes() -> Vec<Instalacao> {
    let casa = PathBuf::from(nucleo::caminhos::casa());
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
    // (nome, pasta de dados do usuário, pasta das extensões do usuário, instalações possíveis)
    let mut candidatos: Vec<(&'static str, PathBuf, PathBuf, Vec<PathBuf>)> = Vec::new();
    #[cfg(windows)]
    {
        let dados = var("APPDATA").unwrap_or_else(|| casa.join("AppData").join("Roaming"));
        let local = var("LOCALAPPDATA").unwrap_or_else(|| casa.join("AppData").join("Local"));
        let programas: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|k| var(k)).collect();
        let em = |nome: &str| -> Vec<PathBuf> { std::iter::once(local.join("Programs").join(nome)).chain(programas.iter().map(|p| p.join(nome))).collect() };
        candidatos.push(("VS Code", dados.join("Code"), casa.join(".vscode").join("extensions"), em("Microsoft VS Code")));
        candidatos.push(("VSCodium", dados.join("VSCodium"), casa.join(".vscode-oss").join("extensions"), em("VSCodium")));
        candidatos.push(("Cursor", dados.join("Cursor"), casa.join(".cursor").join("extensions"), vec![local.join("Programs").join("cursor"), local.join("Programs").join("Cursor")]));
    }
    #[cfg(target_os = "macos")]
    {
        let sup = casa.join("Library").join("Application Support");
        let app = |n: &str| vec![PathBuf::from(format!("/Applications/{n}.app/Contents")), casa.join(format!("Applications/{n}.app/Contents"))];
        candidatos.push(("VS Code", sup.join("Code"), casa.join(".vscode").join("extensions"), app("Visual Studio Code")));
        candidatos.push(("VSCodium", sup.join("VSCodium"), casa.join(".vscode-oss").join("extensions"), app("VSCodium")));
        candidatos.push(("Cursor", sup.join("Cursor"), casa.join(".cursor").join("extensions"), app("Cursor")));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let cfg = var("XDG_CONFIG_HOME").unwrap_or_else(|| casa.join(".config"));
        let p = |s: &str| PathBuf::from(s);
        candidatos.push((
            "VS Code",
            cfg.join("Code"),
            casa.join(".vscode").join("extensions"),
            vec![p("/usr/share/code"), p("/opt/visual-studio-code"), p("/usr/lib/code"), p("/snap/code/current/usr/share/code"), p("/var/lib/flatpak/app/com.visualstudio.code/current/active/files/extra/vscode")],
        ));
        candidatos.push(("VSCodium", cfg.join("VSCodium"), casa.join(".vscode-oss").join("extensions"), vec![p("/usr/share/codium"), p("/opt/vscodium-bin"), p("/usr/lib/codium")]));
        candidatos.push(("Cursor", cfg.join("Cursor"), casa.join(".cursor").join("extensions"), vec![p("/opt/Cursor"), p("/usr/share/cursor")]));
    }
    let _ = &var;
    candidatos
        .into_iter()
        .filter_map(|(nome, dados, extensoes, raizes)| {
            // `/usr/lib/code` (o code do Arch) tem `extensions` direto
            let embutidas = raizes.iter().find_map(|r| extensoes_embutidas(r).or_else(|| Some(r.join("extensions")).filter(|p| p.join("theme-defaults").is_dir())))?;
            Some(Instalacao { nome, settings: dados.join("User").join("settings.json"), embutidas, extensoes })
        })
        .collect()
}

impl Instalacao {
    /// Todos os temas: os embutidos e os das extensões do usuário.
    pub fn temas(&self) -> Vec<TemaInstalado> {
        let mut v = temas_da_pasta(&self.embutidas, true);
        v.extend(temas_da_pasta(&self.extensoes, false));
        v
    }

    pub fn ler_settings(&self) -> Map<String, Value> {
        std::fs::read_to_string(&self.settings).ok().and_then(|t| ler_jsonc(t.trim_start_matches('\u{feff}'))).and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }
}

/// O tema que o VS Code mostra (ou `forcado`, a chave de um tema da lista), lido e com as personalizações.
pub fn carregar(lista: &[TemaInstalado], settings: &Map<String, Value>, forcado: Option<&str>) -> Option<(TemaLido, TemaInstalado)> {
    let nome = forcado.map(String::from).or_else(|| settings.get("workbench.colorTheme").and_then(Value::as_str).map(String::from));
    let escolhido = nome.as_deref().and_then(|n| escolher(lista, n)).or_else(|| PADRAO_DO_VSCODE.iter().find_map(|n| escolher(lista, n)))?;
    let mut lido = match ler_tema(&escolhido.caminho, escolhido.tipo) {
        Ok(l) => l,
        Err(e) => {
            log::warn!("tema do VS Code: {e}");
            return None;
        }
    };
    aplicar_personalizacoes(&mut lido, settings, &[escolhido.id.as_str(), escolhido.rotulo.as_str()]);
    if lido.nome.is_empty() {
        lido.nome = escolhido.rotulo.clone();
    }
    Some((lido, escolhido.clone()))
}

// ---------------------------------------------------------------- a fonte do editor

/// A fonte do editor no `settings.json` do VS Code (com os padrões dele).
#[derive(Clone, Debug, PartialEq)]
pub struct FonteDoEditor {
    /// As famílias de `editor.fontFamily` (a lista do CSS, sem aspas), na ordem.
    pub familias: Vec<String>,
    pub tamanho: f32,
    /// A altura da linha em pixels.
    pub altura_linha: f32,
    /// `editor.fontLigatures`: falso desliga as ligaduras (o padrão do VS Code).
    pub ligaduras: bool,
}

pub fn fonte_do_editor(settings: &Map<String, Value>) -> FonteDoEditor {
    let padrao = if cfg!(windows) {
        "Consolas, 'Courier New', monospace"
    } else if cfg!(target_os = "macos") {
        "Menlo, Monaco, 'Courier New', monospace"
    } else {
        "'Droid Sans Mono', 'monospace', monospace"
    };
    let familia = settings.get("editor.fontFamily").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(padrao);
    let familias = familia.split(',').map(|f| f.trim().trim_matches(|c| c == '\'' || c == '"').trim().to_string()).filter(|f| !f.is_empty()).collect();
    let num = |k: &str| settings.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).map(|x| x as f32);
    let tamanho = num("editor.fontSize").filter(|x| *x >= 6.0 && *x <= 100.0).unwrap_or(if cfg!(target_os = "macos") { 12.0 } else { 14.0 });
    // o cálculo do VS Code: 0 = automático (1,5 no macOS; 1,35 nos outros), menor que 8 = multiplicador, senão pixels
    let altura = num("editor.lineHeight").unwrap_or(0.0);
    let altura_linha = if altura <= 0.0 {
        (tamanho * if cfg!(target_os = "macos") { 1.5 } else { 1.35 }).round()
    } else if altura < 8.0 {
        (tamanho * altura).round()
    } else {
        altura
    }
    .max(8.0);
    let ligaduras = match settings.get("editor.fontLigatures") {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.trim().is_empty() && s.trim() != "false",
        _ => false,
    };
    FonteDoEditor { familias, tamanho, altura_linha, ligaduras }
}

// ---------------------------------------------------------------- o mapa para o app

/// Os nomes de captura do realce do gpui-kit (os de `HIGHLIGHT_NAMES`) e os escopos TextMate que os representam, do
/// mais provável ao menos. Fica o primeiro escopo para o qual alguma regra do tema diz algo; sem nenhum, a captura fica
/// sem estilo (o gpui-kit cai no nome antes do primeiro ponto e, sem ele, no texto do editor).
pub const CAPTURAS: &[(&str, &[&str])] = &[
    ("attribute", &["entity.other.attribute-name"]),
    ("boolean", &["constant.language.boolean", "constant.language"]),
    ("comment", &["comment"]),
    ("comment.doc", &["comment.block.documentation", "comment.line.documentation"]),
    ("constant", &["variable.other.constant", "constant.other", "constant.language"]),
    ("constructor", &["entity.name.type.class", "entity.name.type", "support.class", "entity.name.function"]),
    ("embedded", &["meta.embedded"]),
    ("emphasis", &["markup.italic"]),
    ("emphasis.strong", &["markup.bold"]),
    // nenhuma consulta embutida usa `@enum`: o app manda para ele os tipos embutidos (`@type.builtin`; ver
    // `tema::consulta_ajustada`)
    ("enum", &["support.type.primitive", "support.type", "entity.name.type"]),
    ("function", &["entity.name.function", "support.function", "meta.function-call"]),
    ("keyword", &["keyword", "storage.type", "storage.modifier"]),
    ("label", &["entity.name.type.lifetime", "storage.modifier.lifetime", "entity.name.label"]),
    ("link_text", &["string.other.link", "markup.underline.link"]),
    ("link_uri", &["markup.underline.link", "string.other.link"]),
    ("number", &["constant.numeric"]),
    ("operator", &["keyword.operator"]),
    ("property", &["variable.other.property", "variable.other.object.property", "support.type.property-name", "meta.object-literal.key", "variable.other.member"]),
    ("punctuation", &["punctuation"]),
    ("punctuation.bracket", &["punctuation.section", "punctuation.definition.block", "meta.brace"]),
    ("punctuation.delimiter", &["punctuation.separator", "punctuation.terminator"]),
    ("punctuation.list_marker", &["punctuation.definition.list.begin.markdown", "markup.list"]),
    ("punctuation.special", &["punctuation.definition.template-expression", "punctuation.section.embedded"]),
    ("string", &["string"]),
    ("string.escape", &["constant.character.escape"]),
    ("string.regex", &["string.regexp"]),
    ("string.special", &["string.other", "constant.other.symbol"]),
    ("string.special.symbol", &["constant.other.symbol", "string.other.symbol"]),
    ("tag", &["entity.name.tag"]),
    ("tag.doctype", &["meta.tag.metadata.doctype", "entity.name.tag.doctype"]),
    ("text.code.span", &["markup.inline.raw"]),
    ("text.literal", &["markup.fenced_code.block", "markup.raw"]),
    ("title", &["markup.heading", "entity.name.section"]),
    ("type", &["entity.name.type", "support.type", "support.class", "storage.type"]),
    ("variable", &["variable.other.readwrite", "variable"]),
    ("variable.special", &["variable.language"]),
    ("variant", &["variable.other.enummember"]),
    // as palavras de controle (if, return, match…), que o app separa das outras palavras-chave nas consultas do
    // tree-sitter (ver `tema::separar_controle`)
    ("keyword.control", &["keyword.control"]),
    // as palavras de declaração (const, function, class, struct, def…), que as gramáticas do VS Code marcam como
    // `storage.type` (ver `tema::DECLARACAO`)
    ("storage.type", &["storage.type"]),
];

/// `#rrggbbaa`.
pub fn hex(c: Hsla) -> String {
    let r: Rgba = c.into();
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", b(r.r), b(r.g), b(r.b), b(r.a))
}

/// `frente` pintada sobre `fundo` (a transparência resolvida): opaca quando o fundo é opaco.
pub fn sobre(frente: Hsla, fundo: Hsla) -> Hsla {
    let (f, b): (Rgba, Rgba) = (frente.into(), fundo.into());
    let a = f.a + b.a * (1.0 - f.a);
    if a <= 0.0 {
        return Hsla::default();
    }
    let m = |x: f32, y: f32| (x * f.a + y * b.a * (1.0 - f.a)) / a;
    Rgba { r: m(f.r, b.r), g: m(f.g, b.g), b: m(f.b, b.b), a }.into()
}

/// Luminância relativa (WCAG).
fn luminancia(c: Hsla) -> f32 {
    let r: Rgba = c.into();
    let l = |x: f32| if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    0.2126 * l(r.r) + 0.7152 * l(r.g) + 0.0722 * l(r.b)
}

/// O contraste (WCAG, de 1 a 21) entre duas cores opacas.
pub fn contraste(a: Hsla, b: Hsla) -> f32 {
    let (x, y) = (luminancia(a), luminancia(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn estilo_json(e: &Estilo) -> Value {
    let mut m = Map::new();
    if let Some(c) = e.cor {
        m.insert("color".into(), Value::String(hex(c)));
    }
    if let Some(f) = e.fonte {
        // o gpui-kit não desenha sublinhado nem riscado no realce
        m.insert("font_style".into(), Value::String(if f.italico { "italic" } else { "normal" }.into()));
        m.insert("font_weight".into(), Value::from(if f.negrito { 700 } else { 400 }));
    }
    Value::Object(m)
}

/// Os estilos de cada captura (os nomes de [`CAPTURAS`]) que o tema define.
pub fn estilos_das_capturas(l: &TemaLido) -> Vec<(&'static str, Estilo)> {
    CAPTURAS.iter().filter_map(|(nome, escopos)| escopos.iter().map(|s| l.estilo(&[s])).find(|e| !e.vazio()).map(|e| (*nome, e))).collect()
}

/// O tema de realce do gpui-kit (o formato de tema do Zed que ele lê): as cores do editor e da sintaxe.
pub fn realce_json(l: &TemaLido) -> Value {
    let mut syntax = Map::new();
    let estilos = estilos_das_capturas(l);
    for (nome, e) in &estilos {
        // `keyword.control` não é um nome do gpui-kit: vai em `preproc` (ver `tema::separar_controle`)
        // nem `storage.type`: vai em `primary`
        let (nome, e) = match *nome {
            "keyword.control" | "storage.type" => {
                // uma regra só de estilo (itálico, sem cor) fica com a cor das outras palavras-chave
                let cor = e.cor.or_else(|| estilos.iter().find(|(n, _)| *n == "keyword").and_then(|(_, k)| k.cor));
                (if *nome == "keyword.control" { "preproc" } else { "primary" }, Estilo { cor, ..*e })
            }
            n => (n, *e),
        };
        syntax.insert(nome.into(), estilo_json(&e));
    }
    // sem regra própria, as palavras de controle e as de declaração seguem as outras palavras-chave
    for nome in ["preproc", "primary"] {
        if !syntax.contains_key(nome)
            && let Some(k) = syntax.get("keyword").cloned()
        {
            syntax.insert(nome.into(), k);
        }
    }
    if let Some(c) = l.cor("editorInlayHint.foreground") {
        syntax.insert("hint".into(), estilo_json(&Estilo { cor: Some(c), fonte: None }));
    }
    if let Some(c) = l.cor("editorGhostText.foreground") {
        syntax.insert("predictive".into(), estilo_json(&Estilo { cor: Some(c), fonte: None }));
    }
    let escuro = l.tipo.escuro();
    let base = if escuro { cor("#000000") } else { cor("#ffffff") }.unwrap_or_default();
    let fundo = sobre(l.cor("editor.background").unwrap_or(base), base);
    let mut style = Map::new();
    let mut por = |k: &str, c: Option<Hsla>| {
        if let Some(c) = c {
            style.insert(k.into(), Value::String(hex(c)));
        }
    };
    por("editor.background", Some(fundo));
    por("editor.foreground", l.cor("editor.foreground"));
    // o VS Code desenha a linha atual com uma borda quando o tema não dá fundo; aqui vira o fundo (sem os de alto
    // contraste, em que a borda é forte demais para fundo)
    let linha_atual = l.cor("editor.lineHighlightBackground").or_else(|| l.cor("editor.lineHighlightBorder").filter(|_| !l.tipo.contraste()));
    por("editor.active_line.background", linha_atual);
    por("editor.line_number", l.cor("editorLineNumber.foreground"));
    por("editor.active_line_number", l.cor("editorLineNumber.activeForeground"));
    por("editor.invisible", l.cor("editorWhitespace.foreground"));
    por("editor.gutter.background", l.cor("editorGutter.background").map(|c| sobre(c, fundo)));
    por("error", l.cor("editorError.foreground"));
    por("warning", l.cor("editorWarning.foreground"));
    por("info", l.cor("editorInfo.foreground"));
    por("hint", l.cor("editorHint.foreground").or_else(|| l.cor("editorInfo.foreground")));
    por("created", l.cor("editorGutter.addedBackground"));
    por("modified", l.cor("editorGutter.modifiedBackground"));
    por("deleted", l.cor("editorGutter.deletedBackground"));
    style.insert("syntax".into(), Value::Object(syntax));
    serde_json::json!({ "name": l.nome, "appearance": if escuro { "dark" } else { "light" }, "style": style })
}

/// As 16 cores ANSI do terminal (`terminal.ansiBlack`… `terminal.ansiBrightWhite`).
const ANSI: [&str; 16] = [
    "terminal.ansiBlack",
    "terminal.ansiRed",
    "terminal.ansiGreen",
    "terminal.ansiYellow",
    "terminal.ansiBlue",
    "terminal.ansiMagenta",
    "terminal.ansiCyan",
    "terminal.ansiWhite",
    "terminal.ansiBrightBlack",
    "terminal.ansiBrightRed",
    "terminal.ansiBrightGreen",
    "terminal.ansiBrightYellow",
    "terminal.ansiBrightBlue",
    "terminal.ansiBrightMagenta",
    "terminal.ansiBrightCyan",
    "terminal.ansiBrightWhite",
];

/// As cores do terminal do app a partir do tema.
pub fn cores_do_terminal(l: &TemaLido) -> terminal::Cores {
    let mut c = terminal::Cores::default();
    let base = if l.tipo.escuro() { cor("#000000") } else { cor("#ffffff") }.unwrap_or_default();
    let fundo = sobre(l.cor("terminal.background").or_else(|| l.cor("editor.background")).unwrap_or(base), base);
    let texto = sobre(l.cor("terminal.foreground").unwrap_or(c.texto), fundo);
    for (i, k) in ANSI.iter().enumerate() {
        if let Some(x) = l.cor(k) {
            c.ansi[i] = sobre(x, fundo);
        }
    }
    c.texto = texto;
    c.fundo = fundo;
    c.cursor = l.cor("terminalCursor.foreground").unwrap_or(texto);
    c.cursor_texto = l.cor("terminalCursor.background").unwrap_or(fundo);
    if let Some(s) = l.cor("terminal.selectionBackground") {
        c.selecao = s;
    }
    c.selecao_texto = l.cor("terminal.selectionForeground");
    if let Some(b) = l.cor("scrollbarSlider.background") {
        c.barra = b;
    }
    if let Some(b) = l.cor("scrollbarSlider.hoverBackground") {
        c.barra_hover = b;
    }
    c
}

/// As cores do app (as da interface, as do editor e as do terminal) a partir do tema do VS Code.
pub fn montar(l: &TemaLido, fontes: Fontes) -> Tema {
    let escuro = l.tipo.escuro();
    let base = if escuro { cor("#000000") } else { cor("#ffffff") }.unwrap_or_default();
    let k = |chaves: &[&str]| chaves.iter().find_map(|c| l.cor(c));
    let editor_fundo = sobre(k(&["editor.background"]).unwrap_or(base), base);
    let janela = editor_fundo;
    let editor_texto = sobre(k(&["editor.foreground"]).unwrap_or(if escuro { Hsla::white() } else { Hsla::black() }), editor_fundo);
    // texto da interface: o `foreground` do tema, se tiver contraste com o fundo; senão o do editor
    let legivel = |c: Option<Hsla>, minimo: f32| c.map(|c| sobre(c, janela)).filter(|c| contraste(*c, janela) >= minimo);
    let texto = legivel(k(&["foreground"]), 3.0).unwrap_or(editor_texto);
    let apagado = legivel(k(&["descriptionForeground"]), 2.2).unwrap_or_else(|| crate::tema::misturar(texto, janela, 0.7));
    let fraco = legivel(k(&["input.placeholderForeground", "disabledForeground"]), 1.8).unwrap_or_else(|| crate::tema::misturar(texto, janela, 0.5));
    let destaque = legivel(k(&["textLink.foreground"]), 2.0).or_else(|| legivel(k(&["focusBorder", "button.background"]), 1.5)).unwrap_or(texto);
    let texto_fraco = |a: f32| Hsla { a, ..texto };
    let fundo_de_botao = |chave: &str| l.cor(chave).filter(|c| contraste(texto, sobre(*c, janela)) >= 4.5);
    let erro = k(&["errorForeground", "editorError.foreground"]).unwrap_or(destaque);
    let aviso = k(&["editorWarning.foreground", "charts.yellow"]).unwrap_or(destaque);
    let info = k(&["editorInfo.foreground", "charts.blue"]).unwrap_or(destaque);
    let sucesso = k(&["charts.green", "gitDecoration.addedResourceForeground"]).unwrap_or(destaque);
    let vc_modificado = k(&["gitDecoration.modifiedResourceForeground"]).unwrap_or(aviso);
    let editor_selecao = k(&["editor.selectionBackground"]).unwrap_or(Hsla { a: 0.3, ..destaque });
    // as caixas por cima do editor, como o hover do VS Code (opacas: o fundo resolvido sobre o do editor)
    let caixa_fundo = sobre(k(&["editorHoverWidget.background"]).unwrap_or(editor_fundo), editor_fundo);
    let caixa_texto = sobre(k(&["editorHoverWidget.foreground"]).unwrap_or(editor_texto), caixa_fundo);
    let caixa = crate::tema::CoresCaixa {
        fundo: caixa_fundo,
        borda: sobre(k(&["editorHoverWidget.border"]).unwrap_or(texto_fraco(0.25)), caixa_fundo),
        texto: caixa_texto,
        fraco: crate::tema::misturar(caixa_texto, caixa_fundo, 0.65),
        erro: k(&["editorError.foreground"]).unwrap_or(erro),
        aviso: k(&["editorWarning.foreground"]).unwrap_or(aviso),
        info: k(&["editorInfo.foreground"]).unwrap_or(info),
        dica: k(&["editorHint.foreground", "editorInfo.foreground"]).unwrap_or(info),
    };
    Tema {
        escuro,
        fontes,
        janela,
        titulo: sobre(k(&["titleBar.activeBackground"]).unwrap_or(janela), base),
        elevado: sobre(k(&["editorWidget.background", "menu.background", "dropdown.background"]).unwrap_or(janela), base),
        texto,
        apagado,
        fraco,
        destaque,
        icone: legivel(k(&["icon.foreground"]), 2.0).unwrap_or(texto),
        linha: k(&["panel.border", "editorGroup.border", "contrastBorder"]).unwrap_or(texto_fraco(0.12)),
        linha_forte: k(&["editorWidget.border", "contrastBorder", "editorGroup.border"]).unwrap_or(texto_fraco(0.25)),
        hover: k(&["list.hoverBackground"]).unwrap_or(texto_fraco(0.08)),
        selecionado: k(&["list.inactiveSelectionBackground", "list.activeSelectionBackground"]).unwrap_or(texto_fraco(0.16)),
        // o fundo dos botões leva o texto da interface por cima: o secundário do tema só se o texto for legível nele
        // (no Light+ ele é cinza-escuro, feito para texto branco)
        el_fundo: fundo_de_botao("button.secondaryBackground").unwrap_or(texto_fraco(0.08)),
        el_hover: fundo_de_botao("button.secondaryHoverBackground").or_else(|| k(&["list.hoverBackground"])).unwrap_or(texto_fraco(0.14)),
        sucesso,
        aviso,
        info,
        erro,
        st_trabalhando: sucesso,
        st_esperando: aviso,
        st_shell: k(&["terminal.ansiCyan"]).unwrap_or(info),
        st_pronto: destaque,
        st_ocioso: apagado,
        st_offline: apagado,
        vc_criado: k(&["gitDecoration.untrackedResourceForeground", "gitDecoration.addedResourceForeground"]).unwrap_or(sucesso),
        vc_modificado,
        vc_apagado: k(&["gitDecoration.deletedResourceForeground"]).unwrap_or(erro),
        vc_conflito: k(&["gitDecoration.conflictingResourceForeground"]).unwrap_or(erro),
        vc_ignorado: k(&["gitDecoration.ignoredResourceForeground"]).unwrap_or(fraco),
        painel: sobre(k(&["sideBar.background"]).unwrap_or(janela), base),
        abas: sobre(k(&["editorGroupHeader.tabsBackground"]).unwrap_or(janela), base),
        aba_ativa: sobre(k(&["tab.activeBackground"]).unwrap_or(janela), base),
        foco: k(&["focusBorder"]).unwrap_or(destaque),
        editor: crate::tema::CoresEditor {
            texto: editor_texto,
            numero: sobre(k(&["editorLineNumber.foreground"]).unwrap_or(apagado), editor_fundo),
            numero_atual: sobre(k(&["editorLineNumber.activeForeground"]).unwrap_or(editor_texto), editor_fundo),
            selecao: editor_selecao,
            cursor: k(&["editorCursor.foreground"]).unwrap_or(editor_texto),
            achado: k(&["editor.findMatchHighlightBackground"]).unwrap_or(Hsla { a: 0.3, ..aviso }),
            achado_atual: k(&["editor.findMatchBackground"]).unwrap_or(editor_selecao),
            achado_escopo: k(&["editor.findRangeHighlightBackground"]).unwrap_or(Hsla { a: 0.25, ..editor_selecao }),
        },
        caixa,
        terminal: Some(cores_do_terminal(l)),
    }
}

// ---------------------------------------------------------------- os padrões do VS Code

/// As cores padrão do VS Code (as do `colorRegistry`) para o que o app usa: (chave, escuro, claro, alto contraste
/// escuro, alto contraste claro). Vazio = sem cor; `=outra` = a cor de outra chave; `=outra*0.5` = com a
/// transparência multiplicada.
#[rustfmt::skip]
pub const PADROES: &[(&str, &str, &str, &str, &str)] = &[
    ("foreground", "#CCCCCC", "#616161", "#FFFFFF", "#292929"),
    ("descriptionForeground", "=foreground*0.7", "#717171", "=foreground*0.7", "=foreground*0.7"),
    ("disabledForeground", "#CCCCCC80", "#61616180", "#A5A5A5", "#7F7F7F"),
    ("errorForeground", "#F48771", "#A1260D", "#F48771", "#B5200D"),
    ("icon.foreground", "#C5C5C5", "#424242", "#FFFFFF", "#292929"),
    ("focusBorder", "#007FD4", "#0090F1", "#F38518", "#006BBD"),
    ("contrastBorder", "", "", "#6FC3DF", "#0F4A85"),
    ("contrastActiveBorder", "", "", "#F38518", "#006BBD"),
    ("textLink.foreground", "#3794FF", "#006AB1", "#21A6FF", "#0F4A85"),
    ("editor.background", "#1E1E1E", "#FFFFFF", "#000000", "#FFFFFF"),
    ("editor.foreground", "#BBBBBB", "#333333", "#FFFFFF", "#292929"),
    ("editor.selectionBackground", "#264F78", "#ADD6FF", "#F3F518", "#0F4A85"),
    ("editor.findMatchBackground", "#515C6A", "#A8AC94", "", ""),
    ("editor.findMatchHighlightBackground", "#EA5C0055", "#EA5C0055", "", ""),
    ("editor.findRangeHighlightBackground", "#3A3D4166", "#B4B4B44D", "", ""),
    ("editor.lineHighlightBorder", "#282828", "#EEEEEE", "#F38518", "#0F4A85"),
    ("editorLineNumber.foreground", "#858585", "#237893", "#FFFFFF", "#292929"),
    ("editorLineNumber.activeForeground", "#C6C6C6", "#0B216F", "=contrastActiveBorder", "=contrastActiveBorder"),
    ("editorCursor.foreground", "#AEAFAD", "#000000", "#FFFFFF", "#0F4A85"),
    ("editorWhitespace.foreground", "#E3E4E229", "#33333333", "#E3E4E229", "#CCCCCC"),
    ("editorGutter.background", "=editor.background", "=editor.background", "=editor.background", "=editor.background"),
    ("editorError.foreground", "#F14C4C", "#E51400", "#F48771", "#B5200D"),
    ("editorWarning.foreground", "#CCA700", "#BF8803", "#FFD370", "#895503"),
    ("editorInfo.foreground", "#3794FF", "#1A85FF", "#3794FF", "#1A85FF"),
    ("editorHint.foreground", "#EEEEEEB3", "#6C6C6C", "", ""),
    ("editorInlayHint.foreground", "#969696", "#969696", "#FFFFFF", "#292929"),
    ("editorGhostText.foreground", "#FFFFFF56", "#0007", "#FFFFFF80", "#00000080"),
    ("editorWidget.background", "#252526", "#F3F3F3", "#0C141F", "#FFFFFF"),
    ("editorWidget.border", "#454545", "#C8C8C8", "=contrastBorder", "=contrastBorder"),
    ("editorWidget.foreground", "=foreground", "=foreground", "=foreground", "=foreground"),
    ("editorHoverWidget.background", "=editorWidget.background", "=editorWidget.background", "=editorWidget.background", "=editorWidget.background"),
    ("editorHoverWidget.foreground", "=editorWidget.foreground", "=editorWidget.foreground", "=editorWidget.foreground", "=editorWidget.foreground"),
    ("editorHoverWidget.border", "#454545", "#C8C8C8", "=contrastBorder", "=contrastBorder"),
    ("editorGroup.border", "#444444", "#E7E7E7", "=contrastBorder", "=contrastBorder"),
    ("editorGroupHeader.tabsBackground", "#252526", "#F3F3F3", "", ""),
    ("editorGutter.modifiedBackground", "#1B81A8", "#2090D3", "#1B81A8", "#2090D3"),
    ("editorGutter.addedBackground", "#487E02", "#48985D", "#487E02", "#48985D"),
    ("editorGutter.deletedBackground", "=editorError.foreground", "=editorError.foreground", "=editorError.foreground", "=editorError.foreground"),
    ("tab.activeBackground", "=editor.background", "=editor.background", "=editor.background", "=editor.background"),
    ("tab.inactiveBackground", "#2D2D2D", "#ECECEC", "", ""),
    ("tab.activeForeground", "#FFFFFF", "#333333", "#FFFFFF", "#292929"),
    ("tab.border", "#252526", "#F3F3F3", "=contrastBorder", "=contrastBorder"),
    ("sideBar.background", "#252526", "#F3F3F3", "#000000", "#FFFFFF"),
    ("activityBar.background", "#333333", "#2C2C2C", "#000000", "#FFFFFF"),
    ("titleBar.activeBackground", "#3C3C3C", "#DDDDDD", "#000000", "#FFFFFF"),
    ("titleBar.activeForeground", "#CCCCCC", "#333333", "#FFFFFF", "#292929"),
    ("statusBar.background", "#007ACC", "#007ACC", "", ""),
    ("panel.background", "=editor.background", "=editor.background", "=editor.background", "=editor.background"),
    ("panel.border", "#80808059", "#80808059", "=contrastBorder", "=contrastBorder"),
    ("list.hoverBackground", "#2A2D2E", "#E8E8E8", "", ""),
    ("list.activeSelectionBackground", "#04395E", "#0060C0", "", ""),
    ("list.inactiveSelectionBackground", "#37373D", "#E4E6F1", "", ""),
    ("input.background", "#3C3C3C", "#FFFFFF", "#000000", "#FFFFFF"),
    ("input.placeholderForeground", "=foreground*0.5", "=foreground*0.5", "=foreground*0.7", "=foreground*0.7"),
    ("button.background", "#0E639C", "#007ACC", "", "#0F4A85"),
    ("button.secondaryBackground", "#3A3D41", "#5F6A79", "", "#FFFFFF"),
    ("button.secondaryHoverBackground", "#45494E", "#4C5561", "", ""),
    ("dropdown.background", "#3C3C3C", "#FFFFFF", "#000000", "#FFFFFF"),
    ("scrollbarSlider.background", "#79797966", "#64646466", "=contrastBorder*0.6", "=contrastBorder*0.4"),
    ("scrollbarSlider.hoverBackground", "#646464B3", "#646464B3", "=contrastBorder*0.8", "=contrastBorder*0.8"),
    ("gitDecoration.addedResourceForeground", "#81B88B", "#587C0C", "#A1E3AD", "#374E06"),
    ("gitDecoration.modifiedResourceForeground", "#E2C08D", "#895503", "#E2C08D", "#895503"),
    ("gitDecoration.deletedResourceForeground", "#C74E39", "#AD0707", "#C74E39", "#AD0707"),
    ("gitDecoration.untrackedResourceForeground", "#73C991", "#007100", "#73C991", "#007100"),
    ("gitDecoration.ignoredResourceForeground", "#8C8C8C", "#8E8E90", "#A7A7A7", "#8E8E90"),
    ("gitDecoration.conflictingResourceForeground", "#E4676B", "#AD0707", "#C74E39", "#AD0707"),
    ("charts.green", "#89D185", "#388A34", "#89D185", "#374E06"),
    ("charts.yellow", "#CCA700", "#BF8803", "#FFD370", "#895503"),
    ("charts.blue", "#3794FF", "#1A85FF", "#3794FF", "#1A85FF"),
    ("terminal.background", "=panel.background", "=panel.background", "=panel.background", "=panel.background"),
    ("terminal.foreground", "#CCCCCC", "#333333", "#FFFFFF", "#292929"),
    ("terminal.selectionBackground", "=editor.selectionBackground", "=editor.selectionBackground", "=editor.selectionBackground", "=editor.selectionBackground"),
    ("terminal.ansiBlack", "#000000", "#000000", "#000000", "#292929"),
    ("terminal.ansiRed", "#CD3131", "#CD3131", "#CD0000", "#CD3131"),
    ("terminal.ansiGreen", "#0DBC79", "#107C10", "#00CD00", "#136C13"),
    ("terminal.ansiYellow", "#E5E510", "#949800", "#CDCD00", "#949800"),
    ("terminal.ansiBlue", "#2472C8", "#0451A5", "#0000EE", "#0451A5"),
    ("terminal.ansiMagenta", "#BC3FBC", "#BC05BC", "#CD00CD", "#BC05BC"),
    ("terminal.ansiCyan", "#11A8CD", "#0598BC", "#00CDCD", "#0598BC"),
    ("terminal.ansiWhite", "#E5E5E5", "#555555", "#E5E5E5", "#555555"),
    ("terminal.ansiBrightBlack", "#666666", "#666666", "#7F7F7F", "#666666"),
    ("terminal.ansiBrightRed", "#F14C4C", "#CD3131", "#FF0000", "#CD3131"),
    ("terminal.ansiBrightGreen", "#23D18B", "#14CE14", "#00FF00", "#00BC00"),
    ("terminal.ansiBrightYellow", "#F5F543", "#B5BA00", "#FFFF00", "#B5BA00"),
    ("terminal.ansiBrightBlue", "#3B8EEA", "#0451A5", "#5C5CFF", "#0451A5"),
    ("terminal.ansiBrightMagenta", "#D670D6", "#BC05BC", "#FF00FF", "#BC05BC"),
    ("terminal.ansiBrightCyan", "#29B8DB", "#0598BC", "#00FFFF", "#0598BC"),
    ("terminal.ansiBrightWhite", "#E5E5E5", "#A5A5A5", "#FFFFFF", "#A5A5A5"),
];

#[cfg(test)]
mod testes {
    use super::*;

    fn h(c: Option<Hsla>) -> String {
        c.map(hex).unwrap_or_default()
    }

    fn regras(json: &str) -> TemaLido {
        let mut t = TemaLido::default();
        juntar_regras(&mut t, ler_jsonc(json).unwrap().as_array().unwrap());
        t
    }

    #[test]
    fn jsonc_com_include_relativo() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("sub")).unwrap();
        std::fs::write(
            d.path().join("sub/base.json"),
            r##"{ // a base
              "name": "Base",
              "colors": { "editor.background": "#101010", "editor.foreground": "#eee", },
              "tokenColors": [ { "scope": "string", "settings": { "foreground": "#aa0000" } }, ],
              "semanticHighlighting": true,
              "semanticTokenColors": { "parameter": "#123456" }
            }"##,
        )
        .unwrap();
        std::fs::write(
            d.path().join("filho.json"),
            r##"{ "name": "Filho", "include": "./sub/base.json", /* por cima */
              "colors": { "editor.background": "#202020" },
              "tokenColors": [ { "scope": "string", "settings": { "foreground": "#00bb00" } } ],
              "semanticTokenColors": { "parameter": { "foreground": "#654321", "italic": true } } }"##,
        )
        .unwrap();
        let t = ler_tema(&d.path().join("filho.json"), TipoUi::Escuro).unwrap();
        assert_eq!(t.nome, "Filho");
        assert_eq!(h(t.cor("editor.background")), "#202020ff");
        assert_eq!(h(t.cor("editor.foreground")), "#eeeeeeff");
        // as regras do incluído vêm antes: no empate, a do filho vence
        assert_eq!(h(t.estilo(&["string.quoted.double"]).cor), "#00bb00ff");
        assert_eq!(t.regras.len(), 2);
        assert!(t.semantico());
        let (_, e) = t.semanticas.iter().find(|(k, _)| k == "parameter").unwrap();
        assert_eq!(h(e.cor), "#654321ff");
        assert!(e.fonte.unwrap().italico);
        // include que não existe é erro
        std::fs::write(d.path().join("ruim.json"), r#"{"include": "nada.json"}"#).unwrap();
        assert!(ler_tema(&d.path().join("ruim.json"), TipoUi::Escuro).is_err());
    }

    #[test]
    fn include_em_circulo_para() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.json"), r#"{"include": "b.json"}"#).unwrap();
        std::fs::write(d.path().join("b.json"), r#"{"include": "a.json"}"#).unwrap();
        assert!(ler_tema(&d.path().join("a.json"), TipoUi::Escuro).is_err());
    }

    #[test]
    fn seletores_especificidade_e_virgula() {
        let t = regras(
            r##"[
              { "scope": "keyword", "settings": { "foreground": "#000001" } },
              { "scope": "keyword.control, storage", "settings": { "foreground": "#000002" } },
              { "scope": ["keyword.control.flow"], "settings": { "fontStyle": "italic bold" } },
              { "scope": "source.css entity.name.tag", "settings": { "foreground": "#000003" } },
              { "scope": "entity.name.tag", "settings": { "foreground": "#000004" } },
              { "scope": "keyword - keyword.operator", "settings": { "fontStyle": "underline" } },
              { "scope": "keyword.controlx", "settings": { "foreground": "#000005" } }
            ]"##,
        );
        // o mais específico vence; a fonte vem de outra regra, a mais específica que diz fonte
        let e = t.estilo(&["keyword.control.flow.rust"]);
        assert_eq!(h(e.cor), "#000002ff");
        assert_eq!(e.fonte, Some(Fonte { italico: true, negrito: true, ..Default::default() }));
        assert_eq!(h(t.estilo(&["keyword.other"]).cor), "#000001ff");
        assert_eq!(h(t.estilo(&["storage.type.rust"]).cor), "#000002ff");
        // prefixo por partes inteiras
        assert_eq!(h(t.estilo(&["keyword.controlx.y"]).cor), "#000005ff");
        assert_eq!(h(t.estilo(&["keywordx"]).cor), "");
        // seletor com pai: só casa com o pai na pilha, e então vence o sem pai
        assert_eq!(h(t.estilo(&["entity.name.tag.html"]).cor), "#000004ff");
        assert_eq!(h(t.estilo(&["source.css", "meta.selector", "entity.name.tag.css"]).cor), "#000003ff");
        // exclusão
        assert_eq!(t.estilo(&["keyword.other"]).fonte.map(|f| f.sublinhado), Some(true));
        assert_eq!(t.estilo(&["keyword.operator.plus"]).fonte, None);
    }

    #[test]
    fn empate_a_regra_de_depois_vence() {
        let t = regras(r##"[ { "scope": "string", "settings": { "foreground": "#000001" } }, { "scope": "string", "settings": { "foreground": "#000002" } } ]"##);
        assert_eq!(h(t.estilo(&["string"]).cor), "#000002ff");
        // fontStyle vazio desliga
        let t = regras(r##"[ { "scope": "comment", "settings": { "fontStyle": "italic" } }, { "scope": "comment.line", "settings": { "fontStyle": "" } } ]"##);
        assert_eq!(t.estilo(&["comment.line.double-slash"]).fonte, Some(Fonte::default()));
    }

    #[test]
    fn regra_global_vira_texto_e_fundo_do_editor() {
        let t = regras(r##"[ { "settings": { "foreground": "#111111", "background": "#222222" } } ]"##);
        assert_eq!(h(t.cor("editor.foreground")), "#111111ff");
        assert_eq!(h(t.cor("editor.background")), "#222222ff");
        assert!(t.regras.is_empty());
    }

    #[test]
    fn personalizacoes_do_usuario() {
        let mut t = regras(r##"[ { "scope": "comment", "settings": { "foreground": "#000001" } }, { "scope": "string", "settings": { "foreground": "#000002" } } ]"##);
        t.cores.insert("editor.background".into(), cor("#1e1e1e").unwrap());
        let s = ler_jsonc(
            r##"{
              "workbench.colorCustomizations": { "editor.background": "#000000", "sideBar.background": "#010101",
                "[Dark+]": { "editor.background": "#111111" }, "[Outro]": { "editor.background": "#222222" },
                "[Light*][Dark Mod*]": { "focusBorder": "#333333" } },
              "editor.tokenColorCustomizations": { "comments": "#ff0000",
                "[Default Dark+]": { "textMateRules": [ { "scope": "string", "settings": { "foreground": "#00ff00", "fontStyle": "bold" } } ] },
                "[Outro]": { "strings": "#0000ff" } },
              "editor.semanticTokenColorCustomizations": { "enabled": true, "rules": { "parameter": "#abcdef" } }
            }"##,
        )
        .unwrap();
        aplicar_personalizacoes(&mut t, s.as_object().unwrap(), &["Default Dark+", "Dark+"]);
        assert_eq!(h(t.cor("editor.background")), "#111111ff");
        assert_eq!(h(t.cor("sideBar.background")), "#010101ff");
        assert!(!t.cores.contains_key("focusBorder"));
        assert_eq!(h(t.estilo(&["comment.line"]).cor), "#ff0000ff");
        let e = t.estilo(&["string.quoted"]);
        assert_eq!(h(e.cor), "#00ff00ff");
        assert!(e.fonte.unwrap().negrito);
        assert!(t.semantico());
        assert!(t.semanticas.iter().any(|(k, e)| k == "parameter" && h(e.cor) == "#abcdefff"));
        // o coringa
        let mut t2 = TemaLido::default();
        aplicar_personalizacoes(&mut t2, s.as_object().unwrap(), &["Dark Modern"]);
        assert_eq!(h(t2.cores.get("focusBorder").copied()), "#333333ff");
        // "keywords" não pega os operadores (keyword - keyword.operator)
        let mut t3 = TemaLido::default();
        aplicar_personalizacoes(&mut t3, ler_jsonc(r##"{"editor.tokenColorCustomizations": {"keywords": "#123123"}}"##).unwrap().as_object().unwrap(), &[]);
        assert_eq!(h(t3.estilo(&["keyword.other"]).cor), "#123123ff");
        assert_eq!(h(t3.estilo(&["keyword.operator"]).cor), "");
        assert_eq!(h(t3.estilo(&["storage.modifier"]).cor), "#123123ff");
    }

    #[test]
    fn cores_com_alfa_e_padroes() {
        assert_eq!(hex(cor("#f008").unwrap()), "#ff000088");
        assert_eq!(hex(cor("#12345678").unwrap()), "#12345678");
        // 50% de branco sobre preto
        assert_eq!(hex(sobre(cor("#ffffff80").unwrap(), cor("#000000").unwrap())), "#808080ff");
        let mut t = TemaLido { tipo: TipoUi::Escuro, ..Default::default() };
        t.cores.insert("editor.background".into(), cor("#102030").unwrap());
        // padrão que aponta para outra chave (a do tema)
        assert_eq!(h(t.cor("tab.activeBackground")), "#102030ff");
        // padrão com transparência
        assert_eq!(h(t.cor("descriptionForeground")), "#ccccccb3");
        assert_eq!(h(t.cor("sideBar.background")), "#252526ff");
        let claro = TemaLido { tipo: TipoUi::Claro, ..Default::default() };
        assert_eq!(h(claro.cor("sideBar.background")), "#f3f3f3ff");
        let hc = TemaLido { tipo: TipoUi::ContrasteEscuro, ..Default::default() };
        assert_eq!(h(hc.cor("panel.border")), "#6fc3dfff");
        assert_eq!(h(hc.cor("list.hoverBackground")), "");
    }

    #[test]
    fn montar_resolve_alfa_e_contraste() {
        let mut t = TemaLido { tipo: TipoUi::Escuro, nome: "X".into(), ..Default::default() };
        t.cores.insert("editor.background".into(), cor("#20202080").unwrap());
        // um foreground ilegível (igual ao fundo) cai no texto do editor
        t.cores.insert("foreground".into(), cor("#101010").unwrap());
        t.cores.insert("editor.foreground".into(), cor("#dddddd").unwrap());
        let fontes = Fontes { editor: "Lilex".into(), editor_tamanho: 14., ui: "IBM Plex Sans".into(), ui_tamanho: 16., editor_altura_linha: None, editor_ligaduras: None };
        let m = montar(&t, fontes);
        // fundo com alfa misturado sobre preto: opaco
        assert_eq!(hex(m.janela), "#101010ff");
        assert_eq!(hex(m.texto), "#ddddddff");
        assert!(contraste(m.apagado, m.janela) > 2.0);
        assert_eq!(hex(m.painel), "#252526ff");
        let term = m.terminal.unwrap();
        assert_eq!(hex(term.ansi[1]), "#cd3131ff");
        assert_eq!(hex(term.fundo), "#101010ff");
    }

    #[test]
    fn tmtheme_em_plist() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join("t.tmTheme"),
            r##"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>name</key><string>Velho</string>
  <!-- comentário com > dentro -->
  <key>settings</key>
  <array>
    <dict><key>settings</key><dict><key>background</key><string>#272822</string><key>foreground</key><string>#F8F8F2</string></dict></dict>
    <dict><key>name</key><string>Keyword</string><key>scope</key><string>keyword, storage &amp; x</string>
      <key>settings</key><dict><key>foreground</key><string>#F92672</string><key>fontStyle</key><string>italic</string></dict></dict>
    <dict><key>scope</key><string>string</string><key>settings</key><dict/></dict>
  </array>
  <key>uuid</key><integer>3</integer><key>bom</key><true/>
</dict></plist>"##,
        )
        .unwrap();
        std::fs::write(d.path().join("tema.json"), r##"{"name": "Novo", "tokenColors": "./t.tmTheme", "colors": {"focusBorder": "#ff0000"}}"##).unwrap();
        let t = ler_tema(&d.path().join("tema.json"), TipoUi::Escuro).unwrap();
        assert_eq!(t.nome, "Novo");
        assert_eq!(h(t.cor("editor.background")), "#272822ff");
        let e = t.estilo(&["keyword.control"]);
        assert_eq!(h(e.cor), "#f92672ff");
        assert!(e.fonte.unwrap().italico);
        assert_eq!(h(t.estilo(&["storage.type"]).cor), "");
        assert_eq!(h(t.estilo(&["storage"]).cor), "");
        let v = ler_plist("<plist><dict><key>a</key><array><string>x</string><false/></array></dict></plist>").unwrap();
        assert_eq!(v["a"][0], "x");
        assert_eq!(v["a"][1], false);
    }

    #[test]
    fn catalogo_das_extensoes() {
        let d = tempfile::tempdir().unwrap();
        let ext = d.path().join("pub.tema-1.0.0");
        std::fs::create_dir_all(ext.join("themes")).unwrap();
        std::fs::write(
            ext.join("package.json"),
            r#"{"name": "tema", "contributes": {"themes": [
                {"id": "Meu Escuro", "label": "%rotulo%", "uiTheme": "vs-dark", "path": "./themes/e.json"},
                {"label": "Meu Claro", "uiTheme": "vs", "path": "./themes/c.json"},
                {"label": "Contraste", "uiTheme": "hc-black", "path": "./themes/h.json"} ]}}"#,
        )
        .unwrap();
        std::fs::write(ext.join("package.nls.json"), r#"{"rotulo": "Meu Escuro Bonito"}"#).unwrap();
        // uma versão velha que o VS Code marcou como obsoleta
        let velha = d.path().join("pub.tema-0.9.0");
        std::fs::create_dir_all(&velha).unwrap();
        std::fs::copy(ext.join("package.json"), velha.join("package.json")).unwrap();
        std::fs::write(d.path().join(".obsolete"), r#"{"pub.tema-0.9.0": true}"#).unwrap();
        let l = temas_da_pasta(d.path(), false);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].rotulo, "Meu Escuro Bonito");
        assert_eq!(l[0].chave(), "Meu Escuro");
        assert_eq!(l[1].chave(), "Meu Claro");
        assert_eq!(l[1].tipo, TipoUi::Claro);
        assert_eq!(l[2].tipo, TipoUi::ContrasteEscuro);
        assert!(l[0].caminho.ends_with("themes/e.json"));
        // com o extensions.json, só as que ele lista
        std::fs::write(d.path().join("extensions.json"), r#"[{"identifier": {"id": "pub.tema"}, "relativeLocation": "pub.tema-0.9.0"}]"#).unwrap();
        let l = temas_da_pasta(d.path(), false);
        assert!(l.iter().all(|t| t.caminho.starts_with(&velha)));
        // escolher: id, rótulo, sem diferença de maiúsculas
        std::fs::remove_dir_all(&velha).unwrap();
        let l = temas_da_pasta(d.path(), true);
        assert_eq!(escolher(&l, "Meu Escuro").unwrap().rotulo, "Meu Escuro Bonito");
        assert_eq!(escolher(&l, "Meu Escuro Bonito").unwrap().id, "Meu Escuro");
        assert_eq!(escolher(&l, "meu claro").unwrap().rotulo, "Meu Claro");
        assert!(escolher(&l, "Nenhum").is_none());
    }

    #[test]
    fn fonte_do_editor_com_os_padroes() {
        let f = fonte_do_editor(&Map::new());
        assert!(!f.familias.is_empty());
        assert!(!f.ligaduras);
        let s = ler_jsonc(r#"{"editor.fontFamily": "'Fira Code', Consolas, \"Courier New\", monospace", "editor.fontSize": 16, "editor.lineHeight": 1.5, "editor.fontLigatures": true}"#).unwrap();
        let f = fonte_do_editor(s.as_object().unwrap());
        assert_eq!(f.familias, vec!["Fira Code", "Consolas", "Courier New", "monospace"]);
        assert_eq!(f.tamanho, 16.0);
        assert_eq!(f.altura_linha, 24.0);
        assert!(f.ligaduras);
        let s = ler_jsonc(r#"{"editor.fontSize": 14, "editor.lineHeight": 22, "editor.fontLigatures": "'ss01', 'calt'"}"#).unwrap();
        let f = fonte_do_editor(s.as_object().unwrap());
        assert_eq!(f.altura_linha, 22.0);
        assert!(f.ligaduras);
    }

    /// O Dark+ de verdade desta máquina (pula se o VS Code não estiver instalado).
    #[test]
    fn dark_plus_desta_maquina() {
        let Some(inst) = instalacoes().into_iter().find(|i| i.nome == "VS Code") else {
            eprintln!("sem VS Code: teste pulado");
            return;
        };
        let lista = inst.temas();
        assert!(lista.iter().any(|t| t.embutido && t.chave() == "Dark+"), "o Dark+ embutido não apareceu");
        let (l, escolhido) = carregar(&lista, &Map::new(), Some("Dark+")).unwrap();
        assert_eq!(escolhido.rotulo, "Dark+");
        assert_eq!(l.tipo, TipoUi::Escuro);
        let c = |esc: &str| h(l.estilo(&[esc]).cor);
        assert_eq!(c("keyword.control.rust"), "#c586c0ff");
        assert_eq!(c("keyword.other.fn.rust"), "#569cd6ff");
        assert_eq!(c("string.quoted.double.rust"), "#ce9178ff");
        assert_eq!(c("entity.name.function.rust"), "#dcdcaaff");
        assert_eq!(c("entity.name.type.rust"), "#4ec9b0ff");
        assert_eq!(c("comment.line.double-slash.rust"), "#6a9955ff");
        assert_eq!(c("variable.other.rust"), "#9cdcfeff");
        assert_eq!(c("constant.numeric.decimal"), "#b5cea8ff");
        assert_eq!(c("variable.other.constant"), "#4fc1ffff");
        assert_eq!(h(l.cor("editor.background")), "#1e1e1eff");
        assert_eq!(h(l.cor("editor.foreground")), "#d4d4d4ff");
        assert!(l.semantico());
        let j = realce_json(&l);
        let s = &j["style"]["syntax"];
        assert_eq!(s["keyword"]["color"], "#569cd6ff");
        assert_eq!(s["string"]["color"], "#ce9178ff");
        assert_eq!(s["function"]["color"], "#dcdcaaff");
        assert_eq!(s["type"]["color"], "#4ec9b0ff");
        assert_eq!(s["comment"]["color"], "#6a9955ff");
        assert_eq!(s["variable"]["color"], "#9cdcfeff");
        assert_eq!(s["number"]["color"], "#b5cea8ff");
        assert_eq!(j["style"]["editor.background"], "#1e1e1eff");
        // o gpui-kit aceita o tema
        let tema: gpui_kit::component::highlighter::HighlightTheme = serde_json::from_value(j).unwrap();
        assert!(tema.style.syntax.keyword.is_some());
        let estilos = estilos_das_capturas(&l);
        assert!(estilos.iter().any(|(n, e)| *n == "keyword.control" && h(e.cor) == "#c586c0ff"));
        // os outros temas embutidos também abrem
        for t in lista.iter().filter(|t| t.embutido) {
            let r = ler_tema(&t.caminho, t.tipo);
            assert!(r.is_ok(), "{}: {:?}", t.rotulo, r.err());
            let j = realce_json(&r.unwrap());
            assert!(serde_json::from_value::<gpui_kit::component::highlighter::HighlightTheme>(j).is_ok(), "{}", t.rotulo);
        }
        // o Light+ e o Monokai
        let (claro, _) = carregar(&lista, &Map::new(), Some("Light+")).unwrap();
        assert_eq!(claro.tipo, TipoUi::Claro);
        assert_eq!(h(claro.estilo(&["keyword.control"]).cor), "#af00dbff");
        assert_eq!(h(claro.cor("editor.background")), "#ffffffff");
        let tc = montar(&claro, Fontes::default());
        // o botão secundário do Light+ (#5F6A79, para texto branco) não serve de fundo para o texto escuro
        assert!(contraste(tc.texto, sobre(tc.el_fundo, tc.janela)) >= 4.5);
        assert_eq!(h(Some(tc.editor.numero)), "#237893ff");
        assert_eq!(h(Some(tc.editor.numero_atual)), "#0b216fff");
        assert_eq!(h(Some(tc.fraco)), "#767676ff");
        // o terminal: as 16 cores ANSI do tema (o vermelho e o azul claro do Light+) e o fundo do editor
        let term = tc.terminal.expect("terminal");
        assert_eq!(h(Some(term.ansi[1])), "#cd3131ff");
        assert_eq!(h(Some(term.ansi[12])), "#0451a5ff");
        assert_eq!(h(Some(term.fundo)), "#ffffffff");
        if let Some((m, _)) = carregar(&lista, &Map::new(), Some("Monokai")) {
            assert_eq!(h(m.cor("editor.background")), "#272822ff");
            // o Monokai pinta as palavras de declaração (`storage.type`, em itálico) de outra cor que as outras
            let j = realce_json(&m);
            assert_eq!(j["style"]["syntax"]["keyword"]["color"], "#f92672ff");
            assert_eq!(j["style"]["syntax"]["primary"]["color"], "#66d9efff");
            assert_eq!(j["style"]["syntax"]["primary"]["font_style"], "italic");
            // e os tipos embutidos (`support.type`) de outra cor que os declarados
            assert_eq!(j["style"]["syntax"]["type"]["color"], "#a6e22eff");
            assert_eq!(j["style"]["syntax"]["enum"]["color"], "#66d9efff");
        }
    }
}
