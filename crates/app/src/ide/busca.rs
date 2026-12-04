//! Buscar nos arquivos (o Ctrl+Shift+F do VS Code), a parte sem interface: montar a busca a partir das opções
//! (diferenciar maiúsculas, palavra inteira, expressão regular), os globs de incluir e excluir (`*.rs, src/**`), achar
//! as ocorrências num texto (linha, coluna e o trecho para mostrar), percorrer a pasta respeitando o `.gitignore` e o
//! `.ignore` (pulando binários e arquivos grandes demais) e a substituição (com os grupos `$1` no modo regex, mantendo
//! o fim de linha do arquivo). A vista fica em `vista/buscar.rs`.

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use regex::{Captures, Regex, RegexBuilder};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// Até quantas ocorrências a busca junta (depois disso para e avisa).
pub const MAX_RESULTADOS: usize = 10_000;
/// Arquivos maiores que isto ficam de fora (os mesmos que o editor não abre).
pub const MAX_BYTES: u64 = super::MAX_TEXT_BYTES;
/// Quantos caracteres do começo da linha ficam antes do termo quando a linha é comprida.
const CONTEXTO_ANTES: usize = 14;
/// Até quantos bytes do trecho vão depois do termo (a vista corta o resto com reticências).
const CONTEXTO_DEPOIS: usize = 200;

/// O que a pessoa pediu no painel Buscar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opcoes {
    pub texto: String,
    /// Diferenciar maiúsculas e minúsculas (Aa).
    pub maiusculas: bool,
    /// Só a palavra inteira (ab).
    pub palavra: bool,
    /// Expressão regular (.*).
    pub regex: bool,
    /// Globs separados por vírgula: só os arquivos que casam com algum.
    pub incluir: String,
    /// Globs separados por vírgula: os arquivos e pastas que casam ficam de fora.
    pub excluir: String,
    /// Buscar também nos ignorados (`.gitignore`, `.ignore`) e nos ocultos.
    pub ignorados: bool,
}

/// A busca já montada (a expressão e a regra da palavra inteira).
#[derive(Clone, Debug)]
pub struct Busca {
    re: Regex,
    palavra: bool,
    regex: bool,
}

/// A mensagem do erro da expressão (a última linha do texto do `regex`, sem o "error:").
fn erro_de_regex(e: regex::Error) -> String {
    match e {
        regex::Error::Syntax(s) => {
            let linha = s.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            let linha = linha.strip_prefix("error:").unwrap_or(linha).trim();
            trf!("Expressão regular inválida: {linha}", linha)
        }
        regex::Error::CompiledTooBig(_) => tr!("Expressão regular grande demais.").into(),
        _ => tr!("Expressão regular inválida.").into(),
    }
}

fn e_de_palavra(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// O trecho `a..b` não está colado a uma letra, número ou `_` de fora (como o `\b`, também quando o termo começa ou
/// termina com pontuação: aí a borda daquele lado não conta).
fn palavra_inteira(texto: &str, a: usize, b: usize) -> bool {
    let (antes, depois) = (texto[..a].chars().next_back(), texto[b..].chars().next());
    let termo = &texto[a..b];
    let (primeiro, ultimo) = (termo.chars().next(), termo.chars().next_back());
    !(e_de_palavra(antes) && e_de_palavra(primeiro)) && !(e_de_palavra(depois) && e_de_palavra(ultimo))
}

/// O byte logo depois do caractere em `i` (no fim do texto, um além, para o laço parar).
fn depois_do_char(texto: &str, i: usize) -> usize {
    texto[i..].chars().next().map(|c| i + c.len_utf8()).unwrap_or(texto.len() + 1)
}

impl Busca {
    /// Monta a busca; erro se o texto estiver vazio ou a expressão não valer.
    pub fn nova(op: &Opcoes) -> Result<Busca, String> {
        if op.texto.is_empty() {
            return Err(tr!("Digite o que buscar.").into());
        }
        let padrao = if op.regex { op.texto.clone() } else { regex::escape(&op.texto) };
        // `^` e `$` valem por linha (também antes de um \r\n), como no VS Code
        let re = RegexBuilder::new(&padrao).case_insensitive(!op.maiusculas).multi_line(true).crlf(true).size_limit(1 << 24).build().map_err(erro_de_regex)?;
        Ok(Busca { re, palavra: op.palavra, regex: op.regex })
    }

    /// As ocorrências no texto (bytes), na ordem, sem as vazias, até `max`.
    pub fn achar(&self, texto: &str, max: usize) -> Vec<Range<usize>> {
        let mut v = Vec::new();
        let mut pos = 0;
        while pos <= texto.len() && v.len() < max {
            let Some(m) = self.re.find_at(texto, pos) else { break };
            if m.start() == m.end() {
                pos = depois_do_char(texto, m.end());
                continue;
            }
            if self.palavra && !palavra_inteira(texto, m.start(), m.end()) {
                // a próxima pode começar dentro desta (ex.: "ab" em "aab ab")
                pos = depois_do_char(texto, m.start());
                continue;
            }
            v.push(m.range());
            pos = m.end();
        }
        v
    }

    /// O texto que entra no lugar da ocorrência `faixa` (os grupos só no modo regex).
    pub fn troca_de(&self, texto: &str, faixa: &Range<usize>, modelo: &str) -> String {
        if !self.regex {
            return modelo.to_string();
        }
        match self.re.captures_at(texto, faixa.start).filter(|c| c.get(0).is_some_and(|m| m.range() == *faixa)) {
            Some(c) => expandir(modelo, &c),
            None => expandir_sem_grupos(modelo, &texto[faixa.clone()]),
        }
    }

    /// A prévia da troca de um termo já recortado (a vista mostra riscado o termo e, ao lado, o que entra).
    pub fn previa_da_troca(&self, termo: &str, modelo: &str) -> String {
        if !self.regex {
            return modelo.to_string();
        }
        match self.re.captures(termo) {
            Some(c) => expandir(modelo, &c),
            None => expandir_sem_grupos(modelo, termo),
        }
    }
}

/// Expande o modelo da substituição no modo regex, como no VS Code: `$1`…`$99`, `${nome}`, `$&` e `$0` (a ocorrência
/// inteira), `$$` (um cifrão); `\n`, `\t` e `\\`. Grupo que não existe (ou não casou) entra vazio.
pub fn expandir(modelo: &str, caps: &Captures) -> String {
    expandir_com(modelo, |nome| match nome {
        Grupo::Num(n) => caps.get(n).map(|m| m.as_str().to_string()),
        Grupo::Nome(s) => caps.name(s).map(|m| m.as_str().to_string()),
    }, |n| n < caps.len())
}

fn expandir_sem_grupos(modelo: &str, inteira: &str) -> String {
    expandir_com(modelo, |g| match g {
        Grupo::Num(0) => Some(inteira.to_string()),
        _ => None,
    }, |n| n == 0)
}

enum Grupo<'a> {
    Num(usize),
    Nome(&'a str),
}

fn expandir_com<'a>(modelo: &'a str, valor: impl Fn(Grupo<'a>) -> Option<String>, existe: impl Fn(usize) -> bool) -> String {
    let b = modelo.as_bytes();
    let mut out = String::with_capacity(modelo.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'$' if i + 1 < b.len() => {
                let c = b[i + 1];
                if c == b'$' {
                    out.push('$');
                    i += 2;
                } else if c == b'&' {
                    out.push_str(&valor(Grupo::Num(0)).unwrap_or_default());
                    i += 2;
                } else if c.is_ascii_digit() {
                    // dois dígitos se esse grupo existe ($12); senão um ($1 seguido de "2")
                    let dois = (i + 2 < b.len() && b[i + 2].is_ascii_digit()).then(|| ((c - b'0') * 10 + (b[i + 2] - b'0')) as usize).filter(|n| existe(*n));
                    let (n, passo) = match dois {
                        Some(n) => (n, 3),
                        None => ((c - b'0') as usize, 2),
                    };
                    out.push_str(&valor(Grupo::Num(n)).unwrap_or_default());
                    i += passo;
                } else if c == b'{' {
                    match modelo[i + 2..].find('}') {
                        Some(f) => {
                            let nome = &modelo[i + 2..i + 2 + f];
                            let g = match nome.parse::<usize>() {
                                Ok(n) => Grupo::Num(n),
                                Err(_) => Grupo::Nome(nome),
                            };
                            out.push_str(&valor(g).unwrap_or_default());
                            i += 3 + f;
                        }
                        None => {
                            out.push('$');
                            i += 1;
                        }
                    }
                } else {
                    out.push('$');
                    i += 1;
                }
            }
            b'\\' if i + 1 < b.len() && matches!(b[i + 1], b'n' | b't' | b'\\') => {
                out.push(match b[i + 1] {
                    b'n' => '\n',
                    b't' => '\t',
                    _ => '\\',
                });
                i += 2;
            }
            _ => {
                // copia o caractere inteiro (pode ter mais de um byte)
                let ch = modelo[i..].chars().next().unwrap_or('\u{FFFD}');
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    out
}

/// O fim de linha do arquivo: o que mais aparece (um arquivo LF com um CRLF perdido continua LF), como no VS Code.
pub fn fim_de_linha(texto: &str) -> &'static str {
    let crlf = texto.matches("\r\n").count();
    let lf = texto.bytes().filter(|b| *b == b'\n').count() - crlf;
    if crlf > lf { "\r\n" } else { "\n" }
}

/// Troca todas as ocorrências no texto; devolve o texto novo e quantas foram. O que entra com quebra de linha ganha o
/// fim de linha do arquivo (CRLF num arquivo CRLF).
pub fn substituir(texto: &str, busca: &Busca, modelo: &str) -> (String, usize) {
    let faixas = busca.achar(texto, usize::MAX);
    if faixas.is_empty() {
        return (texto.to_string(), 0);
    }
    let fim = fim_de_linha(texto);
    let mut out = String::with_capacity(texto.len());
    let mut pos = 0;
    for f in &faixas {
        out.push_str(&texto[pos..f.start]);
        let novo = busca.troca_de(texto, f, modelo);
        if novo.contains('\n') {
            out.push_str(&linguagens::edicao::com_fim_de_linha(&novo, fim));
        } else {
            out.push_str(&novo);
        }
        pos = f.end;
    }
    out.push_str(&texto[pos..]);
    (out, faixas.len())
}

/// O trecho que mudou entre dois textos (bytes do de antes) e o que entra no lugar: uma troca só no editor (um
/// Ctrl+Z desfaz tudo) sem mexer no resto. None se são iguais.
pub fn diferenca<'a>(antes: &str, depois: &'a str) -> Option<(Range<usize>, &'a str)> {
    if antes == depois {
        return None;
    }
    let (a, d) = (antes.as_bytes(), depois.as_bytes());
    let mut ini = a.iter().zip(d).take_while(|(x, y)| x == y).count();
    while !antes.is_char_boundary(ini) || !depois.is_char_boundary(ini) {
        ini -= 1;
    }
    let max_fim = (a.len() - ini).min(d.len() - ini);
    let mut fim = a.iter().rev().zip(d.iter().rev()).take(max_fim).take_while(|(x, y)| x == y).count();
    while !antes.is_char_boundary(a.len() - fim) || !depois.is_char_boundary(d.len() - fim) {
        fim -= 1;
    }
    Some((ini..a.len() - fim, &depois[ini..d.len() - fim]))
}

// ------------------------------------------------------------------ ocorrências com linha e trecho

/// Uma ocorrência para a lista: a linha (0..), as colunas em bytes dentro dela (o fim pode passar da linha numa
/// ocorrência de várias linhas) e o trecho para mostrar, com o termo em `realce`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Achado {
    pub linha: u32,
    pub coluna: usize,
    pub fim: usize,
    pub trecho: String,
    pub realce: Range<usize>,
}

fn char_antes(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// As ocorrências com a linha e o trecho (as faixas em ordem, como o `achar` devolve).
pub fn achados(texto: &str, faixas: &[Range<usize>]) -> Vec<Achado> {
    let mut out = Vec::with_capacity(faixas.len());
    let (mut pos, mut linha, mut ini_linha) = (0usize, 0u32, 0usize);
    for f in faixas {
        let seg = &texto[pos..f.start];
        linha += seg.bytes().filter(|b| *b == b'\n').count() as u32;
        if let Some(i) = seg.rfind('\n') {
            ini_linha = pos + i + 1;
        }
        pos = f.start;
        let fim_linha = texto[f.start..].find('\n').map(|i| f.start + i).unwrap_or(texto.len());
        let fim_linha = if fim_linha > ini_linha && texto.as_bytes()[fim_linha - 1] == b'\r' { fim_linha - 1 } else { fim_linha };
        let l = &texto[ini_linha..fim_linha.max(ini_linha)];
        let (col, col_fim) = (f.start - ini_linha, f.end - ini_linha);
        let col_fim_l = col_fim.min(l.len()).max(col.min(l.len()));
        // o recuo do começo da linha sai; numa linha comprida, só um pouco antes do termo
        let recuo = l.len() - l.trim_start().len();
        let mut ini = if recuo <= col { recuo } else { col.min(l.len()) };
        let mut prefixo = "";
        if l[ini..col.min(l.len())].chars().count() > CONTEXTO_ANTES + 6 {
            ini = l[..col].char_indices().rev().nth(CONTEXTO_ANTES - 1).map(|(i, _)| i).unwrap_or(ini);
            prefixo = "…";
        }
        let fim_trecho = char_antes(l, (col_fim_l + CONTEXTO_DEPOIS).min(l.len()));
        let corpo = &l[ini..fim_trecho.max(ini)];
        let trecho = format!("{prefixo}{corpo}");
        let base = prefixo.len();
        let realce = (base + col.min(l.len()) - ini)..(base + col_fim_l - ini);
        out.push(Achado { linha, coluna: col, fim: col_fim, trecho, realce });
    }
    out
}

/// O byte onde começa a linha `linha` (0..) do texto (no fim do texto, se ela não existe).
pub fn inicio_da_linha(texto: &str, linha: u32) -> usize {
    let mut ini = 0;
    for _ in 0..linha {
        match texto[ini..].find('\n') {
            Some(i) => ini += i + 1,
            None => return texto.len(),
        }
    }
    ini
}

/// A faixa (bytes) de uma ocorrência no texto atual, para selecionar ao abrir; presa ao texto.
pub fn faixa_no_texto(texto: &str, a: &Achado) -> Range<usize> {
    let l = inicio_da_linha(texto, a.linha);
    let ini = char_antes(texto, (l + a.coluna).min(texto.len()));
    let fim = char_antes(texto, (l + a.fim).min(texto.len())).max(ini);
    ini..fim
}

// ------------------------------------------------------------------ incluir e excluir

/// Os globs de incluir e excluir, como no VS Code: separados por vírgula; sem `/` no começo, valem em qualquer
/// pasta (`*.rs` é `**/*.rs`); `./src` só na pasta de cima; uma pasta vale com tudo dentro (`src` e `src/**`).
#[derive(Clone, Debug, Default)]
pub struct Filtro {
    incluir: Option<GlobSet>,
    excluir: Option<GlobSet>,
}

/// Separa por vírgula, menos dentro de chaves (`*.{rs,toml}` fica inteiro).
fn padroes(s: &str) -> Vec<String> {
    let (mut v, mut atual, mut nivel) = (Vec::new(), String::new(), 0i32);
    for c in s.chars() {
        match c {
            '{' => nivel += 1,
            '}' => nivel -= 1,
            ',' if nivel <= 0 => {
                v.push(std::mem::take(&mut atual));
                continue;
            }
            _ => {}
        }
        atual.push(c);
    }
    v.push(atual);
    v.into_iter().map(|p| p.trim().replace('\\', "/")).filter(|p| !p.is_empty()).collect()
}

fn conjunto(s: &str) -> Result<Option<GlobSet>, String> {
    let ps = padroes(s);
    if ps.is_empty() {
        return Ok(None);
    }
    let mut b = GlobSetBuilder::new();
    for p in ps {
        let base = if let Some(r) = p.strip_prefix("./") {
            r.to_string()
        } else if let Some(r) = p.strip_prefix('/') {
            r.to_string()
        } else if p.starts_with("**/") || p == "**" {
            p.clone()
        } else {
            format!("**/{p}")
        };
        let base = base.trim_end_matches('/');
        if base.is_empty() {
            continue;
        }
        for g in [base.to_string(), format!("{base}/**")] {
            let glob = GlobBuilder::new(&g).literal_separator(true).case_insensitive(cfg!(windows)).build().map_err(|e| trf!("Padrão inválido ({p}): {erro}", p, erro = e.kind()))?;
            b.add(glob);
        }
    }
    b.build().map(Some).map_err(|e| trf!("Padrão inválido: {e}", e))
}

impl Filtro {
    pub fn novo(incluir: &str, excluir: &str) -> Result<Filtro, String> {
        Ok(Filtro { incluir: conjunto(incluir)?, excluir: conjunto(excluir)? })
    }

    /// O arquivo (caminho relativo à pasta da busca, com "/") entra na busca.
    pub fn aceita_arquivo(&self, rel: &str) -> bool {
        !self.excluir.as_ref().is_some_and(|g| g.is_match(rel)) && self.incluir.as_ref().is_none_or(|g| g.is_match(rel))
    }

    /// A pasta fica de fora inteira (só o excluir corta pastas; o incluir vale para os arquivos).
    pub fn pula_pasta(&self, rel: &str) -> bool {
        self.excluir.as_ref().is_some_and(|g| g.is_match(rel))
    }
}

// ------------------------------------------------------------------ percorrer a pasta

/// O que a busca manda para a vista enquanto anda.
#[derive(Debug)]
pub enum Msg {
    /// Um arquivo com ocorrências (caminho relativo à sala, com "/").
    Arquivo { caminho: String, achados: Vec<Achado> },
    /// Acabou: `limitado` se parou no `MAX_RESULTADOS`.
    Fim { limitado: bool },
}

/// Uma busca para rodar fora da thread da janela.
pub struct Trabalho {
    /// A pasta da sala (os caminhos dos resultados são relativos a ela).
    pub sala: PathBuf,
    /// A subpasta onde buscar ('' = a sala inteira).
    pub pasta: String,
    pub opcoes: Opcoes,
    /// O texto dos arquivos abertos nas abas (o do editor vale mais que o do disco, como no VS Code).
    pub abertos: HashMap<String, String>,
}

/// O caminho com "/" relativo a `base` (None se está fora).
fn relativo(base: &Path, p: &Path) -> Option<String> {
    let r = p.strip_prefix(base).ok()?;
    let s: Vec<String> = r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(s.join("/"))
}

/// Lê um arquivo para buscar: None se é grande demais, binário ou não dá para ler.
fn ler_para_buscar(p: &Path) -> Option<String> {
    let meta = std::fs::metadata(p).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let buf = std::fs::read(p).ok()?;
    if buf.is_empty() || super::parece_binario(&buf) {
        return None;
    }
    Some(match String::from_utf8(buf) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    })
}

/// Percorre a pasta (em várias threads) e manda cada arquivo com ocorrências por `enviar`; para quando `cancelar`
/// liga, quando `enviar` devolve `false` (ninguém mais escuta) ou no limite de resultados. Termina com `Msg::Fim`
/// (menos quando cancelada). Não segue links e não entra no `.git`.
pub fn rodar(t: Trabalho, cancelar: &AtomicBool, enviar: &(dyn Fn(Msg) -> bool + Sync)) {
    let (busca, filtro) = match (Busca::nova(&t.opcoes), Filtro::novo(&t.opcoes.incluir, &t.opcoes.excluir)) {
        (Ok(b), Ok(f)) => (b, Arc::new(f)),
        _ => {
            enviar(Msg::Fim { limitado: false });
            return;
        }
    };
    let raiz = if t.pasta.is_empty() { t.sala.clone() } else { t.sala.join(&t.pasta) };
    let padrao = !t.opcoes.ignorados;
    let mut wb = ignore::WalkBuilder::new(&raiz);
    wb.standard_filters(padrao).hidden(padrao).require_git(false).follow_links(false).threads(std::thread::available_parallelism().map(|n| n.get().min(6)).unwrap_or(2));
    // o .gitignore vale também fora de um repositório (ripgrep sem --no-require-git não leria) e o .git nunca entra
    let (raiz_f, filtro_f) = (raiz.clone(), filtro.clone());
    wb.filter_entry(move |e| {
        if e.file_name() == ".git" {
            return false;
        }
        if e.file_type().is_some_and(|ft| ft.is_dir())
            && let Some(r) = relativo(&raiz_f, e.path()).filter(|r| !r.is_empty())
        {
            return !filtro_f.pula_pasta(&r);
        }
        true
    });
    let total = AtomicUsize::new(0);
    let limitado = AtomicBool::new(false);
    wb.build_parallel().run(|| {
        let (busca, filtro, raiz, sala, abertos, total, limitado) = (&busca, &filtro, &raiz, &t.sala, &t.abertos, &total, &limitado);
        Box::new(move |r| {
            use ignore::WalkState;
            if cancelar.load(Ordering::Relaxed) || limitado.load(Ordering::Relaxed) {
                return WalkState::Quit;
            }
            let Ok(e) = r else { return WalkState::Continue };
            if !e.file_type().is_some_and(|ft| ft.is_file()) {
                return WalkState::Continue;
            }
            let (Some(rel_busca), Some(rel_sala)) = (relativo(raiz, e.path()), relativo(sala, e.path())) else { return WalkState::Continue };
            if !filtro.aceita_arquivo(&rel_busca) {
                return WalkState::Continue;
            }
            let texto = match abertos.get(&rel_sala) {
                Some(t) => t.clone(),
                None => match ler_para_buscar(e.path()) {
                    Some(t) => t,
                    None => return WalkState::Continue,
                },
            };
            let resta = MAX_RESULTADOS.saturating_sub(total.load(Ordering::Relaxed));
            if resta == 0 {
                limitado.store(true, Ordering::Relaxed);
                return WalkState::Quit;
            }
            let faixas = busca.achar(&texto, resta + 1);
            if faixas.is_empty() {
                return WalkState::Continue;
            }
            // reserva a parte deste arquivo no total (as outras threads podem ter achado ao mesmo tempo)
            let antes = total.fetch_add(faixas.len(), Ordering::Relaxed);
            let cabe = MAX_RESULTADOS.saturating_sub(antes).min(faixas.len());
            if cabe < faixas.len() {
                limitado.store(true, Ordering::Relaxed);
            }
            if cabe == 0 {
                return WalkState::Quit;
            }
            let achados = achados(&texto, &faixas[..cabe]);
            if !enviar(Msg::Arquivo { caminho: rel_sala, achados }) {
                cancelar.store(true, Ordering::Relaxed);
                return WalkState::Quit;
            }
            if limitado.load(Ordering::Relaxed) { WalkState::Quit } else { WalkState::Continue }
        })
    });
    if !cancelar.load(Ordering::Relaxed) {
        enviar(Msg::Fim { limitado: limitado.load(Ordering::Relaxed) });
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::Mutex;

    fn op(texto: &str) -> Opcoes {
        Opcoes { texto: texto.into(), ..Default::default() }
    }

    fn achar(o: &Opcoes, texto: &str) -> Vec<String> {
        let b = Busca::nova(o).unwrap();
        b.achar(texto, usize::MAX).into_iter().map(|r| texto[r].to_string()).collect()
    }

    #[test]
    fn maiusculas_palavra_e_regex() {
        let t = "Foo foo food _foo foo_bar (foo)";
        assert_eq!(achar(&op("foo"), t).len(), 6);
        assert_eq!(achar(&Opcoes { maiusculas: true, ..op("Foo") }, t), vec!["Foo"]);
        // palavra inteira: nem "food", nem "_foo", nem "foo_bar"
        assert_eq!(achar(&Opcoes { palavra: true, ..op("foo") }, t), vec!["Foo", "foo", "foo"]);
        // o texto literal não é expressão: o ponto é ponto
        assert!(achar(&op("f.o"), t).is_empty());
        assert_eq!(achar(&Opcoes { regex: true, ..op("f.o") }, t).len(), 6);
        assert_eq!(achar(&Opcoes { regex: true, maiusculas: true, ..op(r"\(\w+\)") }, t), vec!["(foo)"]);
        // a palavra inteira acha a segunda mesmo com a primeira colada ("ab" em "aab ab")
        assert_eq!(achar(&Opcoes { palavra: true, ..op("ab") }, "aab ab"), vec!["ab"]);
        // termo que começa com pontuação: a borda desse lado não conta
        assert_eq!(achar(&Opcoes { palavra: true, ..op("-x") }, "a-x b-xy"), vec!["-x"]);
        assert!(Busca::nova(&Opcoes { regex: true, ..op("(") }).unwrap_err().starts_with("Expressão regular inválida"));
        assert!(Busca::nova(&op("")).is_err());
    }

    #[test]
    fn regex_por_linha_e_sem_ocorrencia_vazia() {
        let t = "abc\r\nabd\nxab";
        // ^ e $ por linha, também antes do \r\n
        assert_eq!(achar(&Opcoes { regex: true, ..op("^ab.$") }, t), vec!["abc", "abd"]);
        // o vazio não conta (e não trava)
        assert_eq!(achar(&Opcoes { regex: true, ..op("x*") }, t), vec!["x"]);
        // acentos e maiúsculas fora do ASCII
        assert_eq!(achar(&op("ação"), "AÇÃO e ação"), vec!["AÇÃO", "ação"]);
    }

    #[test]
    fn linhas_colunas_e_trecho() {
        let t = "primeira\r\n    let x = foo(1); // foo\nfim foo";
        let b = Busca::nova(&op("foo")).unwrap();
        let a = achados(t, &b.achar(t, usize::MAX));
        assert_eq!(a.len(), 3);
        assert_eq!((a[0].linha, a[0].coluna, a[0].fim), (1, 12, 15));
        // o recuo sai do trecho e o realce acompanha
        assert_eq!(a[0].trecho, "let x = foo(1); // foo");
        assert_eq!(&a[0].trecho[a[0].realce.clone()], "foo");
        assert_eq!(&a[1].trecho[a[1].realce.clone()], "foo");
        assert_eq!((a[2].linha, a[2].coluna), (2, 4));
        // a faixa no texto (para selecionar ao abrir)
        assert_eq!(&t[faixa_no_texto(t, &a[1])], "foo");
        assert_eq!(&t[faixa_no_texto(t, &a[2])], "foo");
        // linha comprida: o trecho começa perto do termo, com reticências
        let longa = format!("{}alvo e o resto", "á".repeat(100));
        let a = achados(&longa, &Busca::nova(&op("alvo")).unwrap().achar(&longa, 10));
        assert!(a[0].trecho.starts_with('…'));
        assert_eq!(&a[0].trecho[a[0].realce.clone()], "alvo");
        assert_eq!(a[0].trecho.chars().count(), 1 + CONTEXTO_ANTES + "alvo e o resto".chars().count());
        // ocorrência de várias linhas: o realce vai até o fim da primeira
        let t = "um\ndois\ntrês";
        let a = achados(t, &Busca::nova(&Opcoes { regex: true, ..op(r"is\ntr") }).unwrap().achar(t, 10));
        assert_eq!((a[0].linha, &a[0].trecho[a[0].realce.clone()]), (1, "is"));
        assert_eq!(&t[faixa_no_texto(t, &a[0])], "is\ntr");
    }

    #[test]
    fn globs_de_incluir_e_excluir() {
        let f = Filtro::novo("*.rs, src/**", "").unwrap();
        assert!(f.aceita_arquivo("main.rs"));
        assert!(f.aceita_arquivo("a/b/c.rs"));
        assert!(f.aceita_arquivo("src/x.toml"));
        assert!(f.aceita_arquivo("crates/app/src/x.toml"));
        assert!(!f.aceita_arquivo("Cargo.toml"));
        // ./ prende na pasta de cima; pasta vale com tudo dentro; chaves com vírgula
        let f = Filtro::novo("./docs, *.{md,txt}", "").unwrap();
        assert!(f.aceita_arquivo("docs/a/b.png"));
        assert!(!f.aceita_arquivo("x/docs/b.png"));
        assert!(f.aceita_arquivo("x/LEIAME.txt"));
        let f = Filtro::novo("", "node_modules, *.min.js").unwrap();
        assert!(f.pula_pasta("node_modules"));
        assert!(f.pula_pasta("web/node_modules"));
        assert!(!f.pula_pasta("src"));
        assert!(!f.aceita_arquivo("web/app.min.js"));
        assert!(f.aceita_arquivo("web/app.js"));
        assert!(Filtro::novo("a[", "").is_err());
        assert!(Filtro::novo(" , ", "").unwrap().aceita_arquivo("qualquer"));
    }

    #[test]
    fn substituicao_com_grupos_e_crlf() {
        let b = Busca::nova(&Opcoes { regex: true, ..op(r"(\w+)=(\d+)") }).unwrap();
        assert_eq!(substituir("a=1, bb=22", &b, "$2:$1"), ("1:a, 22:bb".into(), 2));
        assert_eq!(substituir("a=1", &b, "$$1 $& ${1} $0 $9"), ("$1 a=1 a a=1 ".into(), 1));
        // $1 seguido de dígito: o grupo 12 não existe, então é o 1 e o "2"
        assert_eq!(substituir("a=1", &b, "$12"), ("a2".into(), 1));
        let b = Busca::nova(&Opcoes { regex: true, ..op(r"(?P<k>\w+)=") }).unwrap();
        assert_eq!(substituir("chave=", &b, "${k}:"), ("chave:".into(), 1));
        // \n no modelo vira o fim de linha do arquivo
        let b = Busca::nova(&Opcoes { regex: true, ..op(";") }).unwrap();
        assert_eq!(substituir("a;b\r\nc", &b, r"\n"), ("a\r\nb\r\nc".into(), 1));
        assert_eq!(substituir("a;b\nc", &b, r"\n\t\\"), ("a\n\t\\b\nc".into(), 1));
        // arquivo misturado: vale o fim de linha que mais aparece
        assert_eq!(substituir("a;b\nc\nd\r\n", &b, r"\n"), ("a\nb\nc\nd\r\n".into(), 1));
        assert_eq!(fim_de_linha("x\r\ny\r\nz\n"), "\r\n");
        assert_eq!(fim_de_linha("sem quebra"), "\n");
        // sem regex, o modelo entra como está
        let b = Busca::nova(&op("x")).unwrap();
        assert_eq!(substituir("x-x\r\n", &b, "$1\\n"), ("$1\\n-$1\\n\r\n".into(), 2));
        // a palavra inteira também vale na troca
        let b = Busca::nova(&Opcoes { palavra: true, ..op("id") }).unwrap();
        assert_eq!(substituir("id idade _id id", &b, "ID"), ("ID idade _id ID".into(), 2));
        // a prévia da vista
        let b = Busca::nova(&Opcoes { regex: true, ..op(r"(\d+)") }).unwrap();
        assert_eq!(b.previa_da_troca("42", "<$1>"), "<42>");
    }

    #[test]
    fn diferenca_minima() {
        assert_eq!(diferenca("abc", "abc"), None);
        assert_eq!(diferenca("um foo dois", "um bar dois"), Some((3..6, "bar")));
        assert_eq!(diferenca("aaa", "aaaa"), Some((3..3, "a")));
        // não corta um caractere de vários bytes ao meio
        assert_eq!(diferenca("é", "è"), Some((0..2, "è")));
        let (r, novo) = diferenca("xçy", "xçzy").unwrap();
        assert_eq!((r, novo), (3..3, "z"));
    }

    fn rodar_em(dir: &Path, o: Opcoes) -> (Vec<(String, usize)>, bool) {
        let v = Mutex::new(Vec::new());
        let lim = Mutex::new(None);
        rodar(Trabalho { sala: dir.to_path_buf(), pasta: String::new(), opcoes: o, abertos: HashMap::from([("aberto.txt".to_string(), "alvo alvo".to_string())]) }, &AtomicBool::new(false), &|m| {
            match m {
                Msg::Arquivo { caminho, achados } => v.lock().unwrap().push((caminho, achados.len())),
                Msg::Fim { limitado } => *lim.lock().unwrap() = Some(limitado),
            }
            true
        });
        let mut v = v.into_inner().unwrap();
        v.sort();
        (v, lim.into_inner().unwrap().expect("sem Fim"))
    }

    #[test]
    fn percorre_respeitando_o_gitignore() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        std::fs::create_dir_all(d.join("src/sub")).unwrap();
        std::fs::create_dir_all(d.join("alvo_ignorado")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::write(d.join(".gitignore"), "alvo_ignorado/\n*.log\n").unwrap();
        std::fs::write(d.join("src/a.rs"), "alvo\nalvo e alvo\n").unwrap();
        std::fs::write(d.join("src/sub/b.txt"), "nada\r\nalvo").unwrap();
        std::fs::write(d.join("alvo_ignorado/c.txt"), "alvo").unwrap();
        std::fs::write(d.join("x.log"), "alvo").unwrap();
        std::fs::write(d.join(".git/config"), "alvo").unwrap();
        std::fs::write(d.join("bin.dat"), b"alvo\0\x01\x02alvo").unwrap();
        std::fs::write(d.join("grande.txt"), "alvo ".repeat((MAX_BYTES / 5) as usize + 1)).unwrap();
        std::fs::write(d.join("aberto.txt"), "nada no disco").unwrap();
        let (v, lim) = rodar_em(d, op("alvo"));
        assert_eq!(v, vec![("aberto.txt".into(), 2), ("src/a.rs".into(), 3), ("src/sub/b.txt".into(), 1)]);
        assert!(!lim);
        // com os ignorados: entram o .gitignore, o x.log e a pasta ignorada (nunca o .git, o binário ou o grande)
        let (v, _) = rodar_em(d, Opcoes { ignorados: true, ..op("alvo") });
        let nomes: Vec<&str> = v.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(nomes, vec![".gitignore", "aberto.txt", "alvo_ignorado/c.txt", "src/a.rs", "src/sub/b.txt", "x.log"]);
        // incluir e excluir
        let (v, _) = rodar_em(d, Opcoes { incluir: "*.rs".into(), ..op("alvo") });
        assert_eq!(v, vec![("src/a.rs".into(), 3)]);
        let (v, _) = rodar_em(d, Opcoes { excluir: "src".into(), ..op("alvo") });
        assert_eq!(v, vec![("aberto.txt".into(), 2)]);
        // o limite de resultados
        std::fs::write(d.join("muitos.txt"), "alvo\n".repeat(MAX_RESULTADOS + 5)).unwrap();
        let (v, lim) = rodar_em(d, op("alvo"));
        assert!(lim);
        assert!(v.iter().map(|(_, n)| n).sum::<usize>() <= MAX_RESULTADOS);
    }
}
