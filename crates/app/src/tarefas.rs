//! As tarefas de cada projeto: um Markdown por sala em `<dados>/tarefas` (fora do repositório: a equipe e o cliente não
//! veem), que a pessoa mantém pelo app e o Claude lê e marca enquanto trabalha (as sessões abertas aqui recebem o
//! caminho e o formato, ver [`args_do_claude`]).
//!
//! O formato é o de listas de tarefas do Markdown, com os marcadores do plugin Tasks do Obsidian (que o Claude conhece):
//!
//! ```text
//! # Tarefas · gitbook
//! ## Semanal
//! - [ ] Entregar o relatório 📅 2026-12-05 🔁 toda semana ➕ 2026-12-01
//!   - [x] Juntar os números ✅ 2026-12-02 🤖
//!   - uma observação qualquer
//! ```
//!
//! `## Seção` agrupa por área; itens recuados são checkpoints (ou notas) da tarefa de cima; 📅 prazo, ➕ criada,
//! ✅ concluída, 🔁 repetição, 🤖 (depois da data) foi o Claude. Tudo o que não é tarefa fica como está: o arquivo é
//! editado linha a linha.

pub mod vista;

use chrono::{Datelike, Duration, Months, NaiveDate, Weekday};
use std::path::{Path, PathBuf};

const PRAZO: char = '📅';
const CRIADA: char = '➕';
const FEITA: char = '✅';
const REPETE: char = '🔁';
const CLAUDE: char = '🤖';
const MARCAS: [char; 4] = [PRAZO, CRIADA, FEITA, REPETE];

/// Abertas que vão no contexto do Claude ao abrir uma sessão.
const MAX_NO_CONTEXTO: usize = 30;

// ------------------------------------------------------------------ datas

pub fn hoje() -> NaiveDate {
    chrono::Local::now().date_naive()
}

fn data(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

// em português e em inglês (a sintaxe de prazo vale nos dois idiomas)
const DIAS: [(&str, Weekday); 28] = [
    ("seg", Weekday::Mon),
    ("segunda", Weekday::Mon),
    ("ter", Weekday::Tue),
    ("terca", Weekday::Tue),
    ("qua", Weekday::Wed),
    ("quarta", Weekday::Wed),
    ("qui", Weekday::Thu),
    ("quinta", Weekday::Thu),
    ("sex", Weekday::Fri),
    ("sexta", Weekday::Fri),
    ("sab", Weekday::Sat),
    ("sabado", Weekday::Sat),
    ("dom", Weekday::Sun),
    ("domingo", Weekday::Sun),
    ("mon", Weekday::Mon),
    ("monday", Weekday::Mon),
    ("tue", Weekday::Tue),
    ("tuesday", Weekday::Tue),
    ("wed", Weekday::Wed),
    ("wednesday", Weekday::Wed),
    ("thu", Weekday::Thu),
    ("thursday", Weekday::Thu),
    ("fri", Weekday::Fri),
    ("friday", Weekday::Fri),
    ("sat", Weekday::Sat),
    ("saturday", Weekday::Sat),
    ("sun", Weekday::Sun),
    ("sunday", Weekday::Sun),
];

fn sem_acento(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// Uma data digitada: hoje, amanhã, o dia da semana (o próximo, hoje incluído), +3 (dias), 05/12, 05/12/2026 ou
/// 2026-12-05 (também today, tomorrow e os dias da semana em inglês).
pub fn ler_data(s: &str, hoje: NaiveDate) -> Option<NaiveDate> {
    let s = sem_acento(s.trim()).replace("-feira", "");
    if s.is_empty() {
        return None;
    }
    match s.as_str() {
        "hoje" | "today" => return Some(hoje),
        "amanha" | "tomorrow" => return Some(hoje + Duration::days(1)),
        _ => {}
    }
    if let Some(n) = s.strip_prefix('+').and_then(|n| n.parse::<i64>().ok()) {
        return Some(hoje + Duration::days(n));
    }
    if let Some((_, dia)) = DIAS.iter().find(|(n, _)| *n == s) {
        let falta = (dia.num_days_from_monday() as i64 - hoje.weekday().num_days_from_monday() as i64).rem_euclid(7);
        return Some(hoje + Duration::days(falta));
    }
    if let Some(d) = data(&s) {
        return Some(d);
    }
    let partes: Vec<&str> = s.split('/').collect();
    let num = |i: usize| partes.get(i).and_then(|p| p.parse::<u32>().ok());
    match partes.len() {
        2 => {
            let (d, m) = (num(0)?, num(1)?);
            let neste = NaiveDate::from_ymd_opt(hoje.year(), m, d)?;
            // 05/01 digitado em dezembro é o do ano que vem
            if neste < hoje - Duration::days(60) { NaiveDate::from_ymd_opt(hoje.year() + 1, m, d) } else { Some(neste) }
        }
        3 => {
            let a = num(2)? as i32;
            NaiveDate::from_ymd_opt(if a < 100 { 2000 + a } else { a }, num(1)?, num(0)?)
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgencia {
    Atrasada,
    Hoje,
    Semana,
    Depois,
}

const NOMES_DOS_DIAS: [&str; 7] = [tm!("segunda"), tm!("terça"), tm!("quarta"), tm!("quinta"), tm!("sexta"), tm!("sábado"), tm!("domingo")];

fn nome_do_dia(d: NaiveDate) -> &'static str {
    traducao::traduzir(NOMES_DOS_DIAS[d.weekday().num_days_from_monday() as usize])
}

/// A data curta no idioma da interface ("28/11" ou "Nov 28"), com o ano se não for o de `hoje`.
fn data_curta(d: NaiveDate, hoje: NaiveDate) -> String {
    let dm = traducao::dia_mes(d.day(), d.month());
    match (d.year() == hoje.year(), traducao::ingles()) {
        (true, _) => dm,
        (false, true) => format!("{dm}, {}", d.year()),
        (false, false) => format!("{dm}/{}", d.year()),
    }
}

/// O prazo em palavras ("hoje", "amanhã", "sexta", "05/12", "atrasada · 28/11") e a urgência.
pub fn rotulo_prazo(prazo: NaiveDate, hoje: NaiveDate) -> (String, Urgencia) {
    let dias = (prazo - hoje).num_days();
    match dias {
        d if d < 0 => (trf!("atrasada · {data}", data = data_curta(prazo, hoje)), Urgencia::Atrasada),
        0 => (tr!("hoje").into(), Urgencia::Hoje),
        1 => (tr!("amanhã").into(), Urgencia::Semana),
        2..=6 => (nome_do_dia(prazo).into(), Urgencia::Semana),
        _ => (data_curta(prazo, hoje), Urgencia::Depois),
    }
}

/// "hoje", "ontem", "há 3 dias", "28/11".
pub fn rotulo_dia_passado(d: NaiveDate, hoje: NaiveDate) -> String {
    match (hoje - d).num_days() {
        ..=0 => tr!("hoje").into(),
        1 => tr!("ontem").into(),
        n @ 2..=6 => trf!("há {n} dias", n),
        _ => traducao::dia_mes(d.day(), d.month()),
    }
}

/// O título de um dia na lista das feitas: "Hoje", "Ontem", "sexta, 28/11" (com o ano, se for outro).
pub fn rotulo_dia(d: NaiveDate, hoje: NaiveDate) -> String {
    match (hoje - d).num_days() {
        0 => tr!("Hoje").into(),
        1 => tr!("Ontem").into(),
        _ => trf!("{dia_da_semana}, {data}", dia_da_semana = nome_do_dia(d), data = data_curta(d, hoje)),
    }
}

/// As feitas agrupadas pelo dia em que foram feitas (✅), do dia mais novo para o mais velho, na ordem do arquivo dentro
/// do dia; as marcadas sem data ficam num grupo `None` no fim.
pub fn feitas_por_dia<'a, K>(itens: impl IntoIterator<Item = (K, &'a Tarefa)>) -> Vec<(Option<NaiveDate>, Vec<K>)> {
    let mut grupos: Vec<(Option<NaiveDate>, Vec<K>)> = Vec::new();
    for (k, t) in itens.into_iter().filter(|(_, t)| t.feita) {
        let d = t.campos.concluida;
        match grupos.iter_mut().find(|(g, _)| *g == d) {
            Some(g) => g.1.push(k),
            None => grupos.push((d, vec![k])),
        }
    }
    grupos.sort_by_key(|(d, _)| (d.is_none(), std::cmp::Reverse(*d)));
    grupos
}

/// Uma tarefa de primeiro nível na lista das feitas de um dia, com os checkpoints dela feitos no mesmo dia.
#[derive(Clone, Debug, PartialEq)]
pub struct Bloco {
    pub tarefa: usize,
    /// A própria tarefa foi feita no dia (senão ela só agrupa os checkpoints).
    pub no_dia: bool,
    pub filhos: Vec<usize>,
}

/// As feitas de um dia separadas por seção (na ordem do arquivo, as soltas primeiro), cada checkpoint embaixo da
/// tarefa dele.
pub fn por_secao(lista: &Lista, itens: &[usize]) -> Vec<(Option<String>, Vec<Bloco>)> {
    let mut ordem: Vec<usize> = itens.to_vec();
    ordem.sort_by_key(|i| lista.tarefas[*i].linha);
    let mut grupos: Vec<(Option<String>, Vec<Bloco>)> = Vec::new();
    for i in ordem {
        let mut topo = i;
        while let Some(p) = lista.tarefas[topo].pai {
            topo = p;
        }
        let secao = lista.tarefas[topo].secao.clone();
        let g = match grupos.iter().position(|(s, _)| *s == secao) {
            Some(k) => k,
            None => {
                grupos.push((secao, Vec::new()));
                grupos.len() - 1
            }
        };
        let blocos = &mut grupos[g].1;
        let b = match blocos.iter().position(|b| b.tarefa == topo) {
            Some(k) => k,
            None => {
                blocos.push(Bloco { tarefa: topo, no_dia: false, filhos: Vec::new() });
                blocos.len() - 1
            }
        };
        if i == topo {
            blocos[b].no_dia = true;
        } else {
            blocos[b].filhos.push(i);
        }
    }
    // as seções na ordem do arquivo (as soltas antes de todas)
    grupos.sort_by_key(|(s, _)| s.as_ref().map(|s| lista.secoes.iter().position(|x| x == s).map(|p| p + 1).unwrap_or(usize::MAX)).unwrap_or(0));
    grupos
}

/// O tipo de uma feita, pelo começo do texto ("Adicionado: …"): os quatro primeiros mudam o produto, os outros não.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Adicionado,
    Alterado,
    Corrigido,
    Removido,
    Publicado,
    Testado,
    Conferido,
    Aprovado,
}

impl Tipo {
    /// Na ordem em que aparecem nas feitas.
    pub const TODOS: [Tipo; 8] = [Tipo::Adicionado, Tipo::Alterado, Tipo::Corrigido, Tipo::Removido, Tipo::Publicado, Tipo::Testado, Tipo::Conferido, Tipo::Aprovado];

    /// O título do grupo.
    pub fn rotulo(self) -> &'static str {
        match self {
            Tipo::Adicionado => "Adicionados",
            Tipo::Alterado => "Alterados",
            Tipo::Corrigido => "Corrigidos",
            Tipo::Removido => "Removidos",
            Tipo::Publicado => "Publicados",
            Tipo::Testado => "Testados",
            Tipo::Conferido => "Conferidos",
            Tipo::Aprovado => "Aprovados",
        }
    }

    /// O tipo e o resto do texto (com a primeira letra maiúscula), quando o texto começa por um tipo e dois-pontos
    /// ("Corrigido: …", "corrigida: …", "Corrigidos: …").
    pub fn do_texto(texto: &str) -> Option<(Tipo, String)> {
        let (cabeca, resto) = texto.split_once(':')?;
        let palavra = cabeca.trim().to_lowercase();
        let raiz = palavra.strip_suffix('s').unwrap_or(&palavra);
        let raiz = raiz.strip_suffix(['o', 'a']).unwrap_or(raiz);
        let tipo = match raiz {
            "adicionad" | "nov" | "criad" => Tipo::Adicionado,
            "alterad" | "mudad" => Tipo::Alterado,
            "corrigid" | "consertad" => Tipo::Corrigido,
            "removid" | "apagad" => Tipo::Removido,
            "publicad" => Tipo::Publicado,
            "testad" => Tipo::Testado,
            "conferid" | "verificad" => Tipo::Conferido,
            "aprovad" => Tipo::Aprovado,
            _ => return None,
        };
        let resto = resto.trim();
        let mut letras = resto.chars();
        let primeira = letras.next()?;
        Some((tipo, primeira.to_uppercase().chain(letras).collect()))
    }
}

/// Um tipo e as feitas dele: o índice da tarefa e o texto sem o tipo.
pub type GrupoDoTipo = (Tipo, Vec<(usize, String)>);

/// As feitas de um dia separadas por tipo (na ordem de [`Tipo::TODOS`], cada grupo na ordem do arquivo), com o texto sem
/// o tipo e sem repetir a mesma frase (a mesma feita anotada em duas seções); e as que não começam por um tipo.
pub fn por_tipo(lista: &Lista, itens: &[usize]) -> (Vec<GrupoDoTipo>, Vec<usize>) {
    let mut ordem: Vec<usize> = itens.to_vec();
    ordem.sort_by_key(|i| lista.tarefas[*i].linha);
    let mut grupos: Vec<GrupoDoTipo> = Vec::new();
    let mut sem_tipo = Vec::new();
    for i in ordem {
        let Some((tipo, texto)) = Tipo::do_texto(lista.tarefas[i].texto()) else {
            sem_tipo.push(i);
            continue;
        };
        let g = match grupos.iter().position(|(t, _)| *t == tipo) {
            Some(g) => g,
            None => {
                grupos.push((tipo, Vec::new()));
                grupos.len() - 1
            }
        };
        if !grupos[g].1.iter().any(|(_, t)| t.to_lowercase() == texto.to_lowercase()) {
            grupos[g].1.push((i, texto));
        }
    }
    grupos.sort_by_key(|(t, _)| Tipo::TODOS.iter().position(|x| x == t));
    (grupos, sem_tipo)
}

// ------------------------------------------------------------------ repetição

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeticao {
    Dia,
    Semana,
    Mes,
}

impl Repeticao {
    pub const TODAS: [Repeticao; 3] = [Repeticao::Dia, Repeticao::Semana, Repeticao::Mes];

    /// Como fica gravado no arquivo (sempre em português: é o que `ler` reconhece).
    pub fn texto(self) -> &'static str {
        match self {
            Repeticao::Dia => tm!("todo dia"),
            Repeticao::Semana => tm!("toda semana"),
            Repeticao::Mes => tm!("todo mês"),
        }
    }

    /// Para mostrar, no idioma da interface.
    pub fn rotulo(self) -> &'static str {
        traducao::traduzir(self.texto())
    }

    fn ler(s: &str) -> Option<Repeticao> {
        let s = sem_acento(s);
        if s.contains("semana") || s.contains("week") || s.contains("seman") {
            Some(Repeticao::Semana)
        } else if s.contains("mes") || s.contains("month") || s.contains("mensal") {
            Some(Repeticao::Mes)
        } else if s.contains("dia") || s.contains("day") || s.contains("diari") {
            Some(Repeticao::Dia)
        } else {
            None
        }
    }

    pub fn proxima(self, d: NaiveDate) -> NaiveDate {
        match self {
            Repeticao::Dia => d + Duration::days(1),
            Repeticao::Semana => d + Duration::days(7),
            Repeticao::Mes => d.checked_add_months(Months::new(1)).unwrap_or(d + Duration::days(30)),
        }
    }
}

// ------------------------------------------------------------------ o documento

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Campos {
    pub texto: String,
    pub prazo: Option<NaiveDate>,
    pub criada: Option<NaiveDate>,
    pub concluida: Option<NaiveDate>,
    pub repete: Option<Repeticao>,
    pub criada_pelo_claude: bool,
    pub feita_pelo_claude: bool,
}

impl Campos {
    /// O texto da tarefa com os marcadores, na ordem do Obsidian (prazo, repetição, criada, concluída).
    fn montar(&self) -> String {
        let mut s = self.texto.trim().to_string();
        if let Some(d) = self.prazo {
            s += &format!(" {PRAZO} {}", iso(d));
        }
        if let Some(r) = self.repete {
            s += &format!(" {REPETE} {}", r.texto());
        }
        if let Some(d) = self.criada {
            s += &format!(" {CRIADA} {}", iso(d));
            if self.criada_pelo_claude {
                s += &format!(" {CLAUDE}");
            }
        }
        if let Some(d) = self.concluida {
            s += &format!(" {FEITA} {}", iso(d));
            if self.feita_pelo_claude {
                s += &format!(" {CLAUDE}");
            }
        }
        s
    }
}

/// Lê o texto de uma tarefa: a descrição (antes do primeiro marcador) e os marcadores.
fn ler_campos(resto: &str) -> Campos {
    let marcas: Vec<(usize, char)> = resto.char_indices().filter(|(_, c)| MARCAS.contains(c)).collect();
    let fim_texto = marcas.first().map(|(i, _)| *i).unwrap_or(resto.len());
    let mut c = Campos::default();
    let texto = &resto[..fim_texto];
    if texto.contains(CLAUDE) {
        c.criada_pelo_claude = true;
    }
    c.texto = texto.replace(CLAUDE, "").trim().to_string();
    for (k, (i, m)) in marcas.iter().enumerate() {
        let ini = i + m.len_utf8();
        let fim = marcas.get(k + 1).map(|(j, _)| *j).unwrap_or(resto.len());
        let valor = resto[ini..fim].trim();
        let do_claude = valor.contains(CLAUDE);
        match *m {
            PRAZO => c.prazo = data(valor),
            CRIADA => {
                c.criada = data(valor);
                c.criada_pelo_claude |= do_claude;
            }
            FEITA => {
                c.concluida = data(valor);
                c.feita_pelo_claude = do_claude;
            }
            REPETE => c.repete = Repeticao::ler(valor),
            _ => {}
        }
    }
    c
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tarefa {
    /// A linha no arquivo.
    pub linha: usize,
    /// O começo da linha até o `[` (recuo e marcador da lista), para reescrever igual.
    prefixo: String,
    pub recuo: usize,
    pub feita: bool,
    pub campos: Campos,
    pub secao: Option<String>,
    /// A tarefa de cima (índice em `tarefas`), quando é um checkpoint.
    pub pai: Option<usize>,
    /// As linhas recuadas embaixo dela que não são tarefa: (linha, texto sem o marcador de lista).
    pub notas: Vec<(usize, String)>,
}

impl Tarefa {
    pub fn texto(&self) -> &str {
        &self.campos.texto
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lista {
    pub linhas: Vec<String>,
    pub tarefas: Vec<Tarefa>,
    /// As seções, na ordem do arquivo.
    pub secoes: Vec<String>,
}

fn recuo_de(linha: &str) -> usize {
    let mut n = 0;
    for c in linha.chars() {
        match c {
            ' ' => n += 1,
            '\t' => n += 4,
            _ => break,
        }
    }
    n
}

fn titulo_de(linha: &str) -> Option<(usize, &str)> {
    let t = linha.trim_start();
    let n = t.chars().take_while(|c| *c == '#').count();
    (n > 0 && t[n..].starts_with(' ')).then(|| (n, t[n..].trim()))
}

/// `(prefixo, feita, resto)` de uma linha de tarefa (`- [ ] …`, `* [x] …`).
fn ler_tarefa(linha: &str) -> Option<(String, bool, &str)> {
    let ini = linha.len() - linha.trim_start().len();
    let t = &linha[ini..];
    let b = t.as_bytes();
    if b.len() < 5 || !matches!(b[0], b'-' | b'*' | b'+') || b[1] != b' ' || b[2] != b'[' || b[4] != b']' {
        return None;
    }
    let feita = match b[3] {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    if b.len() > 5 && b[5] != b' ' {
        return None;
    }
    Some((linha[..ini + 2].to_string(), feita, t[5..].trim()))
}

impl Lista {
    pub fn ler(texto: &str) -> Lista {
        Lista::de_linhas(texto.lines().map(String::from).collect())
    }

    fn de_linhas(linhas: Vec<String>) -> Lista {
        let mut tarefas: Vec<Tarefa> = Vec::new();
        let mut secoes = Vec::new();
        let mut secao: Option<String> = None;
        // as tarefas abertas acima, do recuo menor para o maior (o pai de um item recuado)
        let mut pilha: Vec<(usize, usize)> = Vec::new();
        for (i, l) in linhas.iter().enumerate() {
            if let Some((nivel, nome)) = titulo_de(l) {
                pilha.clear();
                if nivel >= 2 {
                    secao = Some(nome.to_string());
                    secoes.push(nome.to_string());
                }
                continue;
            }
            if l.trim().is_empty() {
                continue;
            }
            let recuo = recuo_de(l);
            while pilha.last().is_some_and(|(r, _)| *r >= recuo) {
                pilha.pop();
            }
            if let Some((prefixo, feita, resto)) = ler_tarefa(l) {
                let pai = pilha.last().map(|(_, k)| *k);
                tarefas.push(Tarefa { linha: i, prefixo, recuo, feita, campos: ler_campos(resto), secao: secao.clone(), pai, notas: Vec::new() });
                pilha.push((recuo, tarefas.len() - 1));
            } else if let Some((_, k)) = pilha.last() {
                let t = l.trim();
                let t = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).unwrap_or(t);
                tarefas[*k].notas.push((i, t.to_string()));
            } else {
                pilha.clear();
            }
        }
        Lista { linhas, tarefas, secoes }
    }

    fn reler(&mut self) {
        *self = Lista::de_linhas(std::mem::take(&mut self.linhas));
    }

    /// O nome no título da lista (`# Tarefas · Sales System` → "Sales System").
    pub fn titulo(&self) -> Option<String> {
        let (_, t) = self.linhas.iter().find_map(|l| titulo_de(l).filter(|(n, _)| *n == 1))?;
        let nome = t.strip_prefix("Tarefas").map(|r| r.trim_start_matches([' ', '·', '-', '—', ':']).trim()).unwrap_or(t);
        (!nome.is_empty()).then(|| nome.to_string())
    }

    pub fn texto(&self) -> String {
        let mut s = self.linhas.join("\n");
        s.push('\n');
        s
    }

    /// A última linha da tarefa com os checkpoints e as notas dela.
    fn fim_do_bloco(&self, i: usize) -> usize {
        let t = &self.tarefas[i];
        let mut fim = t.linha;
        for (j, l) in self.linhas.iter().enumerate().skip(t.linha + 1) {
            if l.trim().is_empty() || recuo_de(l) <= t.recuo || titulo_de(l).is_some() {
                break;
            }
            fim = j;
        }
        fim
    }

    fn reescrever(&mut self, i: usize) {
        let t = &self.tarefas[i];
        self.linhas[t.linha] = format!("{}[{}] {}", t.prefixo, if t.feita { 'x' } else { ' ' }, t.campos.montar());
    }

    /// Os filhos diretos de uma tarefa (os checkpoints).
    pub fn filhos(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.tarefas.iter().enumerate().filter(move |(_, t)| t.pai == Some(i)).map(|(k, _)| k)
    }

    /// Onde entra uma tarefa nova da seção (no fim dela, antes das linhas em branco); `None`: a seção não existe.
    fn fim_da_secao(&self, secao: Option<&str>) -> Option<usize> {
        let comparar = |a: &str, b: &str| sem_acento(a.trim()) == sem_acento(b.trim());
        let (ini, fim) = match secao {
            Some(s) => {
                let h = self.linhas.iter().position(|l| titulo_de(l).is_some_and(|(n, nome)| n >= 2 && comparar(nome, s)))?;
                let fim = self.linhas.iter().skip(h + 1).position(|l| titulo_de(l).is_some()).map(|k| h + 1 + k).unwrap_or(self.linhas.len());
                (h, fim)
            }
            // sem seção: antes da primeira seção (depois do título), ou no fim
            None => {
                let fim = self.linhas.iter().position(|l| titulo_de(l).is_some_and(|(n, _)| n >= 2)).unwrap_or(self.linhas.len());
                (0, fim)
            }
        };
        let mut p = fim;
        while p > ini + 1 && self.linhas[p - 1].trim().is_empty() {
            p -= 1;
        }
        Some(p.max(ini + 1).min(self.linhas.len()))
    }

    /// Uma tarefa nova (na seção, criando a seção no fim se não existe).
    pub fn adicionar(&mut self, secao: Option<&str>, campos: Campos) {
        let linha = format!("- [ ] {}", campos.montar());
        match self.fim_da_secao(secao) {
            Some(p) => self.linhas.insert(p, linha),
            None => {
                while self.linhas.last().is_some_and(|l| l.trim().is_empty()) {
                    self.linhas.pop();
                }
                self.linhas.push(String::new());
                self.linhas.push(format!("## {}", secao.unwrap_or("").trim()));
                self.linhas.push(linha);
            }
        }
        self.reler();
    }

    /// Um checkpoint (tarefa recuada) no fim da tarefa `i`.
    pub fn adicionar_checkpoint(&mut self, i: usize, campos: Campos) {
        let t = &self.tarefas[i];
        let recuo = " ".repeat(t.recuo + 2);
        let p = self.fim_do_bloco(i) + 1;
        self.linhas.insert(p, format!("{recuo}- [ ] {}", campos.montar()));
        self.reler();
    }

    /// Marca ou desmarca (a data de hoje no ✅).
    pub fn alternar(&mut self, i: usize, hoje: NaiveDate) {
        let t = &mut self.tarefas[i];
        t.feita = !t.feita;
        if t.feita {
            t.campos.concluida = Some(hoje);
            t.campos.feita_pelo_claude = false;
        } else {
            t.campos.concluida = None;
            t.campos.feita_pelo_claude = false;
        }
        self.reescrever(i);
        self.rolar_repeticoes(hoje);
    }

    pub fn editar(&mut self, i: usize, texto: &str) {
        self.tarefas[i].campos.texto = texto.trim().to_string();
        self.reescrever(i);
    }

    pub fn definir_prazo(&mut self, i: usize, prazo: Option<NaiveDate>) {
        self.tarefas[i].campos.prazo = prazo;
        self.reescrever(i);
    }

    pub fn definir_repeticao(&mut self, i: usize, r: Option<Repeticao>) {
        self.tarefas[i].campos.repete = r;
        self.reescrever(i);
    }

    /// Tira a tarefa com os checkpoints e as notas dela.
    pub fn apagar(&mut self, i: usize) {
        let (ini, fim) = (self.tarefas[i].linha, self.fim_do_bloco(i));
        self.linhas.drain(ini..=fim);
        self.reler();
    }

    /// Uma tarefa com 🔁 feita (aqui ou pelo Claude) ganha a próxima, aberta, logo embaixo, com os checkpoints
    /// desmarcados; a feita perde o 🔁 (assim só rola uma vez). `true` se mudou algo.
    pub fn rolar_repeticoes(&mut self, hoje: NaiveDate) -> bool {
        let mut mudou = false;
        while let Some(i) = self.tarefas.iter().position(|t| t.feita && t.campos.repete.is_some() && t.pai.is_none()) {
            let t = self.tarefas[i].clone();
            let r = t.campos.repete.unwrap_or(Repeticao::Semana);
            // o próximo prazo: a partir do prazo (ou de hoje), sempre no futuro
            let mut prazo = r.proxima(t.campos.prazo.unwrap_or(hoje));
            while prazo <= hoje {
                prazo = r.proxima(prazo);
            }
            let fim = self.fim_do_bloco(i);
            let mut novas = vec![format!("{}[ ] {}", t.prefixo, Campos { prazo: Some(prazo), repete: Some(r), criada: Some(hoje), concluida: None, criada_pelo_claude: false, feita_pelo_claude: false, ..t.campos.clone() }.montar())];
            for l in &self.linhas[t.linha + 1..=fim] {
                novas.push(match ler_tarefa(l) {
                    Some((pre, _, resto)) => {
                        let c = ler_campos(resto);
                        format!("{pre}[ ] {}", Campos { concluida: None, feita_pelo_claude: false, ..c }.montar())
                    }
                    None => l.clone(),
                });
            }
            self.tarefas[i].campos.repete = None;
            self.reescrever(i);
            self.linhas.splice(fim + 1..fim + 1, novas);
            self.reler();
            mudou = true;
        }
        mudou
    }

    /// Acha de novo uma tarefa depois de reler o arquivo (o Claude pode ter mexido): a mesma linha, senão a linha igual
    /// mais perto.
    pub fn achar(&self, linha: usize, texto_da_linha: &str) -> Option<usize> {
        let por_linha = |l: usize| self.tarefas.iter().position(|t| t.linha == l);
        if self.linhas.get(linha).is_some_and(|l| l == texto_da_linha) {
            return por_linha(linha);
        }
        let mais_perto = self.linhas.iter().enumerate().filter(|(_, l)| *l == texto_da_linha).min_by_key(|(k, _)| k.abs_diff(linha)).map(|(k, _)| k)?;
        por_linha(mais_perto)
    }
}

// ------------------------------------------------------------------ o que se digita na caixa

/// O que se digita na caixa de tarefa nova: o texto e, opcionais, `#Seção`, `@prazo` e `!semana` (ou `!dia`, `!mes`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pedido {
    pub texto: String,
    pub secao: Option<String>,
    pub prazo: Option<NaiveDate>,
    pub repete: Option<Repeticao>,
}

pub fn ler_pedido(s: &str, secoes: &[String], hoje: NaiveDate) -> Pedido {
    let mut p = Pedido::default();
    let mut palavras = Vec::new();
    for w in s.split_whitespace() {
        if let Some(sec) = w.strip_prefix('#').filter(|x| !x.is_empty() && !x.chars().all(|c| c.is_ascii_digit())) {
            let alvo = sem_acento(&sec.replace(['_', '-'], " "));
            p.secao = Some(secoes.iter().find(|x| sem_acento(x) == alvo).cloned().unwrap_or_else(|| sec.replace('_', " ")));
            continue;
        }
        if let Some(d) = w.strip_prefix('@').and_then(|x| ler_data(x, hoje)) {
            p.prazo = Some(d);
            continue;
        }
        if let Some(r) = w.strip_prefix('!').filter(|x| x.len() >= 3).and_then(Repeticao::ler) {
            p.repete = Some(r);
            continue;
        }
        palavras.push(w);
    }
    p.texto = palavras.join(" ");
    p
}

// ------------------------------------------------------------------ arquivos

pub fn pasta() -> PathBuf {
    nucleo::Config::padrao().dados.join("tarefas")
}

/// FNV-1a de 32 bits (estável entre versões, ao contrário do hasher da biblioteca padrão).
fn fnv(s: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for b in s.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

/// O arquivo de tarefas de uma sala: `<nome da pasta>-<hash do caminho>.md`.
pub fn arquivo_em(pasta: &Path, sala: &Path) -> PathBuf {
    let caminho = sala.to_string_lossy();
    let caminho = caminho.trim_end_matches(nucleo::caminhos::SEPARADORES);
    let nome: String = sala.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "raiz".into()).chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' }).collect();
    pasta.join(format!("{nome}-{:08x}.md", fnv(caminho)))
}

pub fn arquivo_da_sala(sala: &Path) -> PathBuf {
    arquivo_em(&pasta(), sala)
}

/// O começo de um arquivo novo: o título e, num comentário, o projeto e o formato (para quem abrir o arquivo solto).
fn cabecalho(sala: &Path, nome: &str) -> Vec<String> {
    vec![
        format!("# Tarefas · {nome}"),
        format!(
            "<!-- Projeto: {}. Lista do Escritório, mantida pela pessoa e pelo Claude. \"- [ ]\" aberta, \"- [x]\" feita, \"## Seção\" agrupa, itens recuados são checkpoints; {PRAZO} prazo, {REPETE} repetição, {CRIADA} criada, {FEITA} concluída, {CLAUDE} feito pelo Claude. -->",
            sala.display()
        ),
        String::new(),
    ]
}

/// O projeto de um arquivo (o comentário do cabeçalho).
pub fn projeto_do_arquivo(texto: &str) -> Option<PathBuf> {
    let i = texto.find("<!-- Projeto: ")? + "<!-- Projeto: ".len();
    let resto = &texto[i..];
    let fim = resto.find(". Lista do Escritório")?;
    Some(PathBuf::from(&resto[..fim]))
}

pub fn ler(arquivo: &Path) -> Lista {
    std::fs::read_to_string(arquivo).map(|t| Lista::ler(&t)).unwrap_or_default()
}

/// Lê de novo (o arquivo pode ter mudado), aplica a mudança, rola as repetições e grava (de uma vez, pelo rename).
pub fn mudar(arquivo: &Path, sala: &Path, nome: &str, f: impl FnOnce(&mut Lista) -> bool) -> std::io::Result<Lista> {
    let mut l = ler(arquivo);
    if l.linhas.is_empty() {
        l = Lista::de_linhas(cabecalho(sala, nome));
    }
    if !f(&mut l) {
        return Ok(l);
    }
    l.rolar_repeticoes(hoje());
    gravar(arquivo, &l)?;
    Ok(l)
}

pub fn gravar(arquivo: &Path, l: &Lista) -> std::io::Result<()> {
    if let Some(p) = arquivo.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = arquivo.with_extension("md.tmp");
    std::fs::write(&tmp, l.texto())?;
    std::fs::rename(&tmp, arquivo)
}

/// Todos os arquivos de tarefas: (projeto, arquivo, lista).
pub fn todos() -> Vec<(PathBuf, PathBuf, Lista)> {
    let Ok(rd) = std::fs::read_dir(pasta()) else { return Vec::new() };
    let mut out: Vec<(PathBuf, PathBuf, Lista)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .filter_map(|p| {
            let texto = std::fs::read_to_string(&p).ok()?;
            let projeto = projeto_do_arquivo(&texto)?;
            Some((projeto, p, Lista::ler(&texto)))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

// ------------------------------------------------------------------ o Claude

/// O arquivo de tarefas de uma sessão aberta na pasta `cwd`: o da própria pasta ou o de uma pasta de cima que já tenha
/// tarefas (uma sessão numa subpasta do projeto); senão, o da própria pasta (o Claude cria quando pedirem).
pub fn arquivo_da_sessao(pasta_tarefas: &Path, cwd: &Path) -> PathBuf {
    cwd.ancestors().map(|a| arquivo_em(pasta_tarefas, a)).find(|f| f.exists()).unwrap_or_else(|| arquivo_em(pasta_tarefas, cwd))
}

/// O que vai no prompt de sistema das sessões: onde fica a lista, o formato, como marcar e as abertas agora.
pub fn contexto(arquivo: &Path, lista: &Lista, cwd: &Path) -> String {
    let mut s = format!(
        "Tarefas deste projeto: a pessoa mantém a lista de tarefas de {} no arquivo {} (fora do repositório; ela vê e marca pelo Office). \
Formato: \"- [ ] tarefa\" aberta, \"- [x] tarefa\" feita, \"## Seção\" agrupa por área, itens recuados embaixo de uma tarefa são checkpoints dela; \
{PRAZO} AAAA-MM-DD é o prazo, {CRIADA} a data em que entrou, {FEITA} a data em que foi feita, {REPETE} a repetição (todo dia, toda semana, todo mês). \
Leia o arquivo quando precisar saber o que falta neste projeto. Quando concluir algo que está na lista (ou um checkpoint), marque [x] e acrescente \
\"{FEITA} AAAA-MM-DD {CLAUDE}\" com a data de hoje. Quando a pessoa pedir para anotar uma tarefa, acrescente \"- [ ] texto {CRIADA} AAAA-MM-DD {CLAUDE}\" \
na seção certa (com {PRAZO} se houver prazo; se o arquivo não existir, crie com \"# Tarefas\" no topo). Não apague nem reescreva tarefas sem ela pedir, \
e leia o arquivo de novo antes de editar (ele muda pelo app). \
Como escrever: a lista é lida de relance, como um resumo do que mudou no produto, então cada tarefa (e cada checkpoint) é uma frase curta, \
de até uns 80 caracteres, em português simples, dizendo o que muda para quem usa o sistema e não como foi feito. Nada de hash de commit, \
nome de arquivo, função, tabela ou migração, ID, número de testes ou jargão técnico (isso fica no commit). As feitas começam pelo tipo: \
\"Adicionado: …\", \"Corrigido: …\", \"Removido: …\" ou \"Alterado: …\" quando mudam o produto, e \"Testado: …\", \"Conferido: …\", \
\"Aprovado: …\" ou \"Publicado: …\" quando não mudam (ex.: \"Corrigido: telas do CRM que não carregavam\", \"Adicionado: botão para \
enriquecer a pessoa com o Apollo\", \"Publicado: a Etapa 4 no site\"). As abertas começam pelo que falta fazer (ex.: \"Rodar a atualização dos emails \
no banco\"). Ao marcar como feita uma tarefa que você mesmo anotou ({CLAUDE}), reescreva o texto nesse formato.",
        cwd.display(),
        arquivo.display()
    );
    let abertas: Vec<(usize, &Tarefa)> = lista.tarefas.iter().enumerate().filter(|(_, t)| !t.feita && t.pai.is_none()).collect();
    if abertas.is_empty() {
        s += " Agora não há tarefas abertas.";
        return s;
    }
    s += &format!(" Abertas agora ({}):", abertas.len());
    for (i, t) in abertas.iter().take(MAX_NO_CONTEXTO) {
        let mut l = format!("\n- {}", t.texto().chars().take(140).collect::<String>());
        if let Some(sec) = &t.secao {
            l += &format!(" [{sec}]");
        }
        if let Some(p) = t.campos.prazo {
            l += &format!(" ({PRAZO} {})", iso(p));
        }
        let filhos: Vec<usize> = lista.filhos(*i).collect();
        if !filhos.is_empty() {
            l += &format!(" — checkpoints {}/{}", filhos.iter().filter(|k| lista.tarefas[**k].feita).count(), filhos.len());
        }
        s += &l;
    }
    if abertas.len() > MAX_NO_CONTEXTO {
        s += &format!("\n… e mais {} (no arquivo).", abertas.len() - MAX_NO_CONTEXTO);
    }
    s
}

/// Os argumentos a mais do `claude` numa sessão aberta pelo app: a permissão de ler e editar a pasta das tarefas e o
/// contexto delas.
pub fn args_do_claude(cwd: &str) -> Vec<String> {
    let pasta_tarefas = pasta();
    let cwd = Path::new(cwd);
    let arquivo = arquivo_da_sessao(&pasta_tarefas, cwd);
    let lista = ler(&arquivo);
    let sala = arquivo.exists().then(|| projeto_do_arquivo(&lista.texto())).flatten().unwrap_or_else(|| cwd.to_path_buf());
    let _ = std::fs::create_dir_all(&pasta_tarefas);
    vec!["--settings".into(), permissao_das_tarefas(&pasta_tarefas), "--append-system-prompt".into(), contexto(&arquivo, &lista, &sala)]
}

/// As regras de permissão (só desta sessão, pelo `--settings`; nada é gravado no `~/.claude`) para o Claude ler, editar e
/// criar as listas da pasta das tarefas sem perguntar. Não é `--add-dir`: o Claude Code pede para confiar numa pasta a
/// mais toda vez que a sessão abre ("Adding a new directory"). "//" é o caminho absoluto nas regras dele.
fn permissao_das_tarefas(pasta: &Path) -> String {
    let p = pasta.to_string_lossy();
    let p = p.trim_end_matches('/');
    serde_json::json!({ "permissions": { "allow": [format!("Read(/{p}/**)"), format!("Edit(/{p}/**)")] } }).to_string()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        data(s).unwrap()
    }

    const EXEMPLO: &str = "# Tarefas · gitbook
<!-- Projeto: /p/gitbook. Lista do Escritório, mantida pela pessoa e pelo Claude. -->

- [ ] Solta no topo ➕ 2026-11-30

## Semanal
- [ ] Entregar o relatório 📅 2026-12-05 🔁 toda semana ➕ 2026-12-01
  - [x] Juntar os números ✅ 2026-12-02 🤖
  - [ ] Mandar para o cliente
  - lembrar do gráfico
- [x] Reunião ✅ 2026-12-01

## Documentação
- [ ] Seção de SSO 📅 2026-12-10 ➕ 2026-11-28 🤖
";

    #[test]
    fn le_tarefas_secoes_checkpoints_e_notas() {
        let l = Lista::ler(EXEMPLO);
        assert_eq!(l.secoes, ["Semanal", "Documentação"]);
        assert_eq!(l.titulo().as_deref(), Some("gitbook"));
        assert_eq!(Lista::ler("# Tarefas\n").titulo(), None);
        assert_eq!(Lista::ler("# Sales System\n").titulo().as_deref(), Some("Sales System"));
        assert_eq!(l.tarefas.len(), 6);
        let rel = &l.tarefas[1];
        assert_eq!(rel.texto(), "Entregar o relatório");
        assert_eq!(rel.campos.prazo, Some(d("2026-12-05")));
        assert_eq!(rel.campos.repete, Some(Repeticao::Semana));
        assert_eq!(rel.campos.criada, Some(d("2026-12-01")));
        assert_eq!(rel.secao.as_deref(), Some("Semanal"));
        assert_eq!(rel.notas, [(9, "lembrar do gráfico".to_string())]);
        let num = &l.tarefas[2];
        assert!(num.feita && num.campos.feita_pelo_claude && num.pai == Some(1));
        assert_eq!(l.tarefas[3].pai, Some(1));
        assert_eq!(l.tarefas[4].pai, None);
        assert!(l.tarefas[5].campos.criada_pelo_claude);
        assert_eq!(l.tarefas[0].secao, None);
        assert_eq!(l.filhos(1).collect::<Vec<_>>(), [2, 3]);
    }

    #[test]
    fn regravar_uma_linha_nao_mexe_no_resto() {
        let mut l = Lista::ler(EXEMPLO);
        l.editar(5, "Seção de SSO e SAML");
        assert_eq!(l.linhas[13], "- [ ] Seção de SSO e SAML 📅 2026-12-10 ➕ 2026-11-28 🤖");
        let antes = Lista::ler(EXEMPLO);
        for (i, (a, b)) in antes.linhas.iter().zip(&l.linhas).enumerate() {
            if i != 13 {
                assert_eq!(a, b);
            }
        }
    }

    #[test]
    fn adicionar_na_secao_no_topo_e_numa_secao_nova() {
        let mut l = Lista::ler(EXEMPLO);
        l.adicionar(Some("semanal"), Campos { texto: "Planilha".into(), criada: Some(d("2026-12-03")), ..Default::default() });
        let i = l.linhas.iter().position(|x| x.contains("Planilha")).unwrap();
        assert_eq!(l.linhas[i - 1], "- [x] Reunião ✅ 2026-12-01", "no fim da seção, antes da linha em branco");
        l.adicionar(None, Campos { texto: "Sem seção".into(), ..Default::default() });
        let j = l.linhas.iter().position(|x| x.contains("Sem seção")).unwrap();
        assert!(l.linhas[j - 1].contains("Solta no topo"));
        l.adicionar(Some("Site"), Campos { texto: "Página de preços".into(), prazo: Some(d("2026-12-20")), ..Default::default() });
        assert_eq!(&l.linhas[l.linhas.len() - 2..], ["## Site", "- [ ] Página de preços 📅 2026-12-20"]);
        assert_eq!(l.secoes.last().map(String::as_str), Some("Site"));
    }

    #[test]
    fn marcar_desmarcar_e_checkpoint() {
        let mut l = Lista::ler(EXEMPLO);
        l.alternar(3, d("2026-12-03"));
        assert_eq!(l.linhas[8], "  - [x] Mandar para o cliente ✅ 2026-12-03");
        l.alternar(3, d("2026-12-03"));
        assert_eq!(l.linhas[8], "  - [ ] Mandar para o cliente");
        l.adicionar_checkpoint(1, Campos { texto: "Revisar".into(), ..Default::default() });
        assert_eq!(l.linhas[10], "  - [ ] Revisar", "depois das notas da tarefa");
        assert_eq!(l.tarefas.iter().find(|t| t.texto() == "Revisar").unwrap().pai, Some(1));
    }

    #[test]
    fn repeticao_cria_a_proxima_com_os_checkpoints_desmarcados() {
        let mut l = Lista::ler(EXEMPLO);
        l.alternar(1, d("2026-12-05"));
        assert_eq!(l.linhas[6], "- [x] Entregar o relatório 📅 2026-12-05 ➕ 2026-12-01 ✅ 2026-12-05", "a feita perde o 🔁");
        assert_eq!(l.linhas[10], "- [ ] Entregar o relatório 📅 2026-12-12 🔁 toda semana ➕ 2026-12-05");
        assert_eq!(l.linhas[11], "  - [ ] Juntar os números");
        assert_eq!(l.linhas[13], "  - lembrar do gráfico");
        assert!(!l.rolar_repeticoes(d("2026-12-05")), "só rola uma vez");
    }

    #[test]
    fn repeticao_marcada_pelo_claude_rola_ao_ler() {
        let texto = "## A\n- [x] Backup 📅 2026-11-01 🔁 todo mês ✅ 2026-12-02 🤖\n";
        let mut l = Lista::ler(texto);
        assert!(l.rolar_repeticoes(d("2026-12-02")));
        assert_eq!(l.linhas[2], "- [ ] Backup 📅 2027-01-01 🔁 todo mês ➕ 2026-12-02", "o próximo prazo fica no futuro");
    }

    #[test]
    fn apagar_leva_checkpoints_e_notas() {
        let mut l = Lista::ler(EXEMPLO);
        l.apagar(1);
        assert!(!l.linhas.iter().any(|x| x.contains("Juntar") || x.contains("gráfico")));
        assert_eq!(l.tarefas.len(), 3);
    }

    #[test]
    fn achar_depois_de_mudar_o_arquivo() {
        let l = Lista::ler(EXEMPLO);
        let linha = l.linhas[13].clone();
        let mut outro: Vec<String> = l.linhas.clone();
        outro.insert(3, "- [ ] nova do Claude ➕ 2026-12-03 🤖".into());
        let l2 = Lista::de_linhas(outro);
        let i = l2.achar(13, &linha).unwrap();
        assert_eq!(l2.tarefas[i].texto(), "Seção de SSO");
        assert_eq!(l2.achar(13, "- [ ] não existe"), None);
    }

    #[test]
    fn datas_digitadas() {
        let h = d("2026-12-01"); // terça
        assert_eq!(ler_data("hoje", h), Some(h));
        assert_eq!(ler_data("amanhã", h), Some(d("2026-12-02")));
        assert_eq!(ler_data("sexta", h), Some(d("2026-12-04")));
        assert_eq!(ler_data("terça-feira", h), Some(h));
        assert_eq!(ler_data("seg", h), Some(d("2026-12-07")));
        assert_eq!(ler_data("+10", h), Some(d("2026-12-11")));
        assert_eq!(ler_data("05/12", h), Some(d("2026-12-05")));
        assert_eq!(ler_data("05/01", h), Some(d("2027-01-05")));
        assert_eq!(ler_data("5/1/27", h), Some(d("2027-01-05")));
        assert_eq!(ler_data("2026-12-24", h), Some(d("2026-12-24")));
        assert_eq!(ler_data("qualquer", h), None);
        assert_eq!(rotulo_prazo(d("2026-12-04"), h), ("sexta".into(), Urgencia::Semana));
        assert_eq!(rotulo_prazo(d("2026-11-28"), h).1, Urgencia::Atrasada);
        assert_eq!(rotulo_prazo(d("2026-12-20"), h), ("20/12".into(), Urgencia::Depois));
    }

    #[test]
    fn feitas_separadas_por_dia() {
        let h = d("2026-12-01");
        assert_eq!(rotulo_dia(h, h), "Hoje");
        assert_eq!(rotulo_dia(d("2026-11-30"), h), "Ontem");
        assert_eq!(rotulo_dia(d("2026-11-27"), h), "sexta, 27/11");
        assert_eq!(rotulo_dia(d("2025-12-31"), h), "quarta, 31/12/2025");
        let l = Lista::ler("- [x] a ✅ 2026-11-30\n- [ ] b\n- [x] c ✅ 2026-12-01 🤖\n  - [x] c1 ✅ 2026-11-30\n- [x] sem data\n");
        let g = feitas_por_dia(l.tarefas.iter().enumerate());
        assert_eq!(g, vec![(Some(h), vec![2]), (Some(d("2026-11-30")), vec![0, 3]), (None, vec![4])]);
    }

    #[test]
    fn feitas_do_dia_por_secao_com_os_checkpoints_embaixo() {
        let l = Lista::ler("- [x] solta ✅ 2026-11-30\n## B\n- [ ] pai\n  - [x] c1 ✅ 2026-11-30\n  - [x] c2 ✅ 2026-11-30\n## A\n- [x] feita ✅ 2026-11-30\n  - [x] dela ✅ 2026-11-30\n");
        let feitas: Vec<usize> = (0..l.tarefas.len()).filter(|i| l.tarefas[*i].feita).collect();
        let g = por_secao(&l, &feitas);
        assert_eq!(g.len(), 3);
        assert_eq!(g[0], (None, vec![Bloco { tarefa: 0, no_dia: true, filhos: vec![] }]));
        assert_eq!(g[1], (Some("B".into()), vec![Bloco { tarefa: 1, no_dia: false, filhos: vec![2, 3] }]));
        assert_eq!(g[2], (Some("A".into()), vec![Bloco { tarefa: 4, no_dia: true, filhos: vec![5] }]));
    }

    #[test]
    fn feitas_do_dia_por_tipo_sem_repetir_e_as_sem_tipo_a_parte() {
        assert_eq!(Tipo::do_texto("Corrigido: telas que não carregavam"), Some((Tipo::Corrigido, "Telas que não carregavam".into())));
        assert_eq!(Tipo::do_texto("adicionada: a tela nova"), Some((Tipo::Adicionado, "A tela nova".into())));
        assert_eq!(Tipo::do_texto("Removidos: dois botões"), Some((Tipo::Removido, "Dois botões".into())));
        assert_eq!(Tipo::do_texto("D21: só o email ligado"), None);
        assert_eq!(Tipo::do_texto("Testado:"), None);
        let l = Lista::ler(
            "## A\n- [x] Removido: o botão velho ✅ 2026-12-01\n- [x] Adicionado: a tela nova ✅ 2026-12-01\n- [ ] pai\n  - [x] Testado: a tela ✅ 2026-12-01\n  - [x] Mandar ao cliente ✅ 2026-12-01\n## B\n- [x] adicionado: A tela nova ✅ 2026-12-01\n- [x] Adicionado: o filtro ✅ 2026-12-01\n",
        );
        let feitas: Vec<usize> = (0..l.tarefas.len()).filter(|i| l.tarefas[*i].feita).collect();
        let (tipos, sem_tipo) = por_tipo(&l, &feitas);
        assert_eq!(
            tipos,
            vec![
                (Tipo::Adicionado, vec![(1, "A tela nova".into()), (6, "O filtro".into())]),
                (Tipo::Removido, vec![(0, "O botão velho".into())]),
                (Tipo::Testado, vec![(3, "A tela".into())]),
            ]
        );
        assert_eq!(sem_tipo, vec![4]);
    }

    #[test]
    fn caixa_de_tarefa_nova() {
        let h = d("2026-12-01");
        let secoes = vec!["Documentação".to_string()];
        let p = ler_pedido("Revisar o PR #42 da seção #documentacao @sexta !semanal", &secoes, h);
        assert_eq!(p.texto, "Revisar o PR #42 da seção");
        assert_eq!(p.secao.as_deref(), Some("Documentação"));
        assert_eq!(p.prazo, Some(d("2026-12-04")));
        assert_eq!(p.repete, Some(Repeticao::Semana));
        let p = ler_pedido("Falar com ana@exemplo.com #Site_novo", &secoes, h);
        assert_eq!(p.texto, "Falar com ana@exemplo.com");
        assert_eq!(p.secao.as_deref(), Some("Site novo"));
    }

    #[test]
    fn arquivo_e_contexto() {
        let a = arquivo_em(Path::new("/t"), Path::new("/home/x/Work/gitbook"));
        let nome = a.file_name().unwrap().to_string_lossy();
        assert!(a.parent() == Some(Path::new("/t")) && nome.starts_with("gitbook-") && nome.ends_with(".md"), "{}", a.display());
        assert_eq!(a, arquivo_em(Path::new("/t"), Path::new("/home/x/Work/gitbook/")));
        let cab = cabecalho(Path::new("/p/sales system"), "sales system").join("\n");
        assert_eq!(projeto_do_arquivo(&cab), Some(PathBuf::from("/p/sales system")));
        let l = Lista::ler(EXEMPLO);
        let c = contexto(Path::new("/t/gitbook.md"), &l, Path::new("/p/gitbook"));
        assert!(c.contains("/t/gitbook.md"));
        assert!(c.contains("Abertas agora (3)"), "{c}");
        assert!(c.contains("- Entregar o relatório [Semanal] (📅 2026-12-05) — checkpoints 1/2"));
        assert!(!c.contains("Reunião"));
        // o jeito de escrever vai junto: tipo da mudança no começo, sem detalhe técnico
        assert!(c.contains("\"Adicionado: …\", \"Corrigido: …\", \"Removido: …\""), "{c}");
        assert!(c.contains("Nada de hash de commit"));
        // a pasta entra por regras de permissão (sem o --add-dir, que pede confirmação a cada sessão)
        let regras: serde_json::Value = serde_json::from_str(&permissao_das_tarefas(Path::new("/home/x/.local/share/escritorio-rs/tarefas/"))).unwrap();
        assert_eq!(regras["permissions"]["allow"], serde_json::json!(["Read(//home/x/.local/share/escritorio-rs/tarefas/**)", "Edit(//home/x/.local/share/escritorio-rs/tarefas/**)"]));
    }

    #[test]
    fn sessao_numa_subpasta_usa_as_tarefas_do_projeto() {
        let base = std::env::temp_dir().join(format!("escritorio-rs-tarefas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let proj = Path::new("/p/sales");
        let f = arquivo_em(&base, proj);
        std::fs::write(&f, "# Tarefas\n").unwrap();
        assert_eq!(arquivo_da_sessao(&base, Path::new("/p/sales/crm")), f);
        assert_eq!(arquivo_da_sessao(&base, Path::new("/p/outro")), arquivo_em(&base, Path::new("/p/outro")));
        let _ = std::fs::remove_dir_all(&base);
    }
}
