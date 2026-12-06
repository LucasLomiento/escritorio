//! A IDE lembra o que estava aberto em cada projeto (como o VS Code): as abas na ordem, a ativa de cada grupo, quais
//! são provisórias, o editor dividido, o cursor e a rolagem de cada editor, o painel da esquerda (Arquivos,
//! Alterações...) e as pastas abertas na árvore. Fica em `<dados>/ide-abas.json`, um registro por pasta de sala (os 50
//! usados por último). Grava ~1 s depois de mudar, ao trocar de sala e ao fechar o app; lê ao abrir a sala na IDE.
//! O texto não salvo fica à parte, em `nao_salvos.rs` (a aba dele volta mesmo sem registro aqui, e com o arquivo
//! sumido); fora isso, arquivo que sumiu é pulado; arquivo corrompido é ignorado.

use super::{Aba, Ide, Painel, Vista, MAX_GRUPOS};
use gpui::{App, Context, Window};
use gpui_kit::component::input::{Position, RopeExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Quantos projetos ficam guardados (os usados por último).
pub const MAX_PROJETOS: usize = 50;
/// Quantas pastas abertas da árvore ficam guardadas por projeto.
const MAX_PASTAS: usize = 300;
const ARQUIVO: &str = "ide-abas.json";

/// Uma aba guardada.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AbaGuardada {
    /// Relativo à raiz da sala, com "/" (ou absoluto, a aba avulsa de um arquivo de fora).
    pub caminho: String,
    /// É o diff do arquivo: `Some(ref)` ("" = o último commit x o disco; senão, o commit).
    pub diff: Option<String>,
    /// O caminho antigo de um arquivo renomeado (o diff compara com ele).
    pub orig: Option<String>,
    pub grupo: usize,
    pub provisoria: bool,
    /// A prévia do Markdown aberta ao lado.
    pub previa: bool,
    /// Linha e coluna do cursor (a partir de 0).
    pub cursor: Option<(u32, u32)>,
    /// A rolagem vertical do editor (em pixels, <= 0).
    pub rolagem: Option<f64>,
    /// É a aba da conversa (`conversa_aba.rs`; sem caminho): volta só se a conversa estiver aberta no editor.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conversa: bool,
}

impl AbaGuardada {
    /// O id da aba na IDE ("arquivo:caminho", "diff:ref:caminho" ou "conversa").
    pub fn id(&self) -> String {
        if self.conversa {
            return super::ID_CONVERSA.to_string();
        }
        match &self.diff {
            None => format!("arquivo:{}", self.caminho),
            Some(r) => format!("diff:{r}:{}", self.caminho),
        }
    }
}

/// O que fica guardado de um projeto.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Registro {
    /// A pasta da sala (a chave; `chave()`).
    pub raiz: String,
    /// Quando foi usado por último (ms): os mais antigos saem quando passa de `MAX_PROJETOS`.
    pub em: i64,
    pub abas: Vec<AbaGuardada>,
    /// O id da aba ativa de cada grupo.
    pub ativas: Vec<Option<String>>,
    pub grupos: usize,
    pub grupo_foco: usize,
    /// O painel da esquerda ("Arquivos", "Alteracoes"...).
    pub painel: String,
    /// As pastas abertas na árvore.
    pub pastas: Vec<String>,
    /// A largura do grupo da esquerda (fração), com o editor dividido (None: metade).
    pub proporcao: Option<f32>,
}

impl Registro {
    /// O mesmo estado (sem olhar a hora).
    fn igual(&self, outro: &Registro) -> bool {
        Registro { em: 0, ..self.clone() } == Registro { em: 0, ..outro.clone() }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Arquivo {
    versao: u32,
    projetos: Vec<Registro>,
}

/// A chave de um projeto: a pasta com "/", sem a barra do fim (no Windows, sem diferença de maiúsculas).
pub fn chave(raiz: &Path) -> String {
    let s = raiz.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/');
    let s = if s.is_empty() { "/" } else { s };
    if cfg!(windows) { s.to_lowercase() } else { s.to_string() }
}

/// Lê os registros (arquivo que não existe ou corrompido: nenhum).
pub fn ler_de(texto: &str) -> Vec<Registro> {
    serde_json::from_str::<Arquivo>(texto).map(|a| a.projetos).unwrap_or_default()
}

/// Põe (ou troca) o registro do projeto, como o mais recente, e deixa só os `MAX_PROJETOS` usados por último.
pub fn juntar(mut todos: Vec<Registro>, novo: Registro) -> Vec<Registro> {
    todos.retain(|r| r.raiz != novo.raiz);
    todos.push(novo);
    todos.sort_by_key(|r| std::cmp::Reverse(r.em));
    todos.truncate(MAX_PROJETOS);
    todos
}

pub fn escrever_em(todos: Vec<Registro>) -> String {
    serde_json::to_string_pretty(&Arquivo { versao: 1, projetos: todos }).unwrap_or_default()
}

impl super::grupos::NoGrupo for AbaGuardada {
    fn grupo(&self) -> usize {
        self.grupo
    }
    fn mudar_grupo(&mut self, g: usize) {
        self.grupo = g;
    }
}

/// A conversa fechada continua com o lugar dela guardado: uma aba "fantasma" na posição em que ela volta (sem a
/// conversa aberta, ela não volta; o lugar sim).
pub fn com_lugar_da_conversa(mut abas: Vec<AbaGuardada>, pos: Option<(usize, usize)>) -> Vec<AbaGuardada> {
    if let Some((g, k)) = pos.filter(|_| !abas.iter().any(|a| a.conversa)) {
        let i = super::grupos::indice_para(&abas, g, k);
        abas.insert(i, AbaGuardada { grupo: g, conversa: true, ..Default::default() });
    }
    abas
}

/// O grupo e a ordem no grupo da aba da conversa guardada (é onde ela volta quando abrir).
pub fn posicao_da_conversa(r: &Registro) -> Option<(usize, usize)> {
    let i = r.abas.iter().position(|a| a.conversa)?;
    let g = r.abas[i].grupo;
    Some((g, r.abas[..i].iter().filter(|a| a.grupo == g).count()))
}

/// Tira as abas cujo arquivo sumiu (`existe` diz se ainda está lá) e as repetidas; o grupo que ficou sem abas por isso
/// fecha (o da direita passa para a esquerda), como quando se fecha a última aba dele. Arruma a ativa e o foco.
pub fn filtrar(mut r: Registro, existe: impl Fn(&AbaGuardada) -> bool) -> Registro {
    let grupos_antes = r.grupos.clamp(1, MAX_GRUPOS);
    let tinha: Vec<bool> = (0..grupos_antes).map(|g| r.abas.iter().any(|a| a.grupo == g)).collect();
    let mut vistos = std::collections::HashSet::new();
    // a mesma aba pode estar nos dois grupos (o mesmo arquivo dos dois lados), não duas vezes no mesmo
    r.abas.retain(|a| a.grupo < grupos_antes && vistos.insert((a.id(), a.grupo)) && existe(a));
    // os grupos que ficam: os que ainda têm abas e os que já eram vazios (o editor dividido à espera de um arquivo)
    let fica: Vec<bool> = (0..grupos_antes).map(|g| !tinha[g] || r.abas.iter().any(|a| a.grupo == g)).collect();
    let mut novo = vec![0usize; grupos_antes];
    let mut n = 0;
    for g in 0..grupos_antes {
        novo[g] = n;
        if fica[g] {
            n += 1;
        }
    }
    let grupos = n.max(1);
    for a in r.abas.iter_mut() {
        a.grupo = novo[a.grupo];
    }
    let mut ativas: Vec<Option<String>> = vec![None; grupos];
    for (g, id) in r.ativas.iter().enumerate().take(grupos_antes) {
        if fica[g] && novo[g] < grupos {
            ativas[novo[g]] = id.clone().filter(|id| r.abas.iter().any(|a| a.grupo == novo[g] && &a.id() == id));
        }
    }
    let foco = r.grupo_foco.min(grupos_antes - 1);
    r.grupo_foco = if fica[foco] { novo[foco] } else { novo[foco].min(grupos - 1) };
    r.grupos = grupos;
    r.ativas = ativas;
    r
}

/// O painel pelo nome guardado (o que não se conhece volta para Arquivos).
fn painel_de(nome: &str) -> Painel {
    match nome {
        "Alteracoes" => Painel::Alteracoes,
        "Historico" => Painel::Historico,
        "Tarefas" => Painel::Tarefas,
        _ => Painel::Arquivos,
    }
}

/// O estado da memória das abas de uma IDE.
pub struct Lembrar {
    arquivo: PathBuf,
    chave: String,
    /// As abas a reabrir no primeiro desenho (o editor precisa da janela); até lá nada é gravado.
    pendente: Option<Registro>,
    /// A rolagem guardada dos editores que ainda não foram desenhados (sem isso, voltaria a 0 na próxima gravação).
    rolagem: HashMap<String, f64>,
    /// O último registro gravado (só grava de novo se mudar).
    gravado: Option<Registro>,
}

impl Lembrar {
    /// Lê o registro do projeto (as abas ficam para o primeiro desenho).
    pub fn novo(raiz: &Path) -> Lembrar {
        let arquivo = nucleo::Config::padrao().dados.join(ARQUIVO);
        let chave = chave(raiz);
        let texto = std::fs::read_to_string(&arquivo).unwrap_or_default();
        let r = ler_de(&texto).into_iter().find(|r| r.raiz == chave);
        // sem registro, um vazio: as abas com texto não salvo guardado voltam assim mesmo
        let pendente = Some(r.clone().unwrap_or_else(|| Registro { raiz: chave.clone(), grupos: 1, ..Default::default() }));
        Lembrar { arquivo, chave, pendente, rolagem: HashMap::new(), gravado: r }
    }

    /// A chave da sala (a pasta; `chave()`).
    pub fn chave(&self) -> &str {
        &self.chave
    }

    fn gravar(&mut self, r: Registro) {
        if self.gravado.as_ref().is_some_and(|g| g.igual(&r)) {
            return;
        }
        let todos = ler_de(&std::fs::read_to_string(&self.arquivo).unwrap_or_default());
        let texto = escrever_em(juntar(todos, r.clone()));
        if let Some(d) = self.arquivo.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = self.arquivo.with_extension("json.tmp");
        if std::fs::write(&tmp, texto).is_ok() && std::fs::rename(&tmp, &self.arquivo).is_ok() {
            self.gravado = Some(r);
        }
    }
}

impl Ide {
    /// As abas guardadas já voltaram (até o primeiro desenho, não)?
    pub(super) fn lembrar_pronto(&self) -> bool {
        self.lembrar.pendente.is_none()
    }

    /// Ao abrir a sala: o painel e as pastas abertas voltam já (as abas, no primeiro desenho); daí em diante grava
    /// ~1 s depois de mudar, ao trocar de sala (a IDE sai) e ao fechar o app.
    pub(super) fn lembrar_inicio(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = self.lembrar.pendente.clone() {
            self.painel = painel_de(&r.painel);
            if self.painel == Painel::Historico {
                self.carregar_historico(cx);
            }
            for p in &r.pastas {
                if super::resolver_dentro(&self.raiz, p).is_some_and(|x| x.is_dir()) && self.abertas.insert(p.clone()) {
                    self.carregar_pasta(p, cx);
                }
            }
        }
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(1_000)).await;
            let r = this.update(cx, |ide: &mut Ide, cx| {
                ide.guardar_abas(cx);
                // o texto não salvo, ~1,5 s depois da última tecla (`nao_salvos.rs`)
                ide.guardar_nao_salvos(false, cx);
            });
            if r.is_err() {
                break;
            }
        })
        .detach();
        // ao trocar de sala (a IDE sai) e ao fechar o app, o texto não salvo também fica guardado
        cx.on_release(|ide: &mut Ide, cx| {
            ide.guardar_abas(cx);
            ide.guardar_nao_salvos(true, cx);
        })
        .detach();
        cx.on_app_quit(|ide: &mut Ide, cx| {
            ide.guardar_abas(cx);
            ide.guardar_nao_salvos(true, cx);
            async {}
        })
        .detach();
    }

    /// Reabre as abas guardadas (antes de desenhar: o editor precisa da janela).
    pub(super) fn lembrar_abas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut r) = self.lembrar.pendente.take() else { return };
        let raiz = self.raiz.clone();
        // o texto não salvo guardado: a aba dele volta mesmo que não estivesse lembrada
        let guardados: HashMap<String, super::nao_salvos::Guardado> = self.guardados_da_sala().into_iter().map(|g| (g.caminho.clone(), g)).collect();
        let mut extras: Vec<&String> = guardados.keys().filter(|c| !r.abas.iter().any(|a| a.diff.is_none() && &a.caminho == *c)).collect();
        extras.sort();
        for c in extras {
            r.abas.push(AbaGuardada { caminho: c.clone(), grupo: r.grupo_foco.min(r.grupos.clamp(1, MAX_GRUPOS) - 1), ..Default::default() });
        }
        // a aba da conversa volta onde estava se a conversa estiver aberta no editor; senão o lugar fica guardado (o
        // grupo que só tinha ela fecha) para quando ela abrir
        let com_conversa = self.conversa.is_some();
        if let Some(p) = posicao_da_conversa(&r) {
            self.pos_conversa = Some(p);
        }
        let r = filtrar(r, |a| match (&a.diff, super::resolver_aba(&raiz, &a.caminho)) {
            _ if a.conversa => com_conversa,
            // a aba "Comparar" (o disco x o não salvo) não volta (o grupo que só tinha ela fecha)
            (Some(r), _) if r == super::nao_salvos::COMPARAR => false,
            // com texto não salvo, volta até se o arquivo sumiu (salvar cria de novo)
            (None, _) if guardados.contains_key(&a.caminho) => true,
            (_, Some(p)) => p.is_file(),
            // o diff de um commit não precisa do arquivo no disco
            (Some(r), None) => !r.is_empty(),
            (None, None) => false,
        });
        let mut abas: Vec<Aba> = Vec::new();
        let mut diffs = Vec::new();
        let mut contadas = 0;
        for g in r.abas.iter() {
            // no máximo `MAX_ABAS`, fora as com texto não salvo (essas nunca ficam de fora)
            let guardado = if g.diff.is_none() { guardados.get(&g.caminho) } else { None };
            if guardado.is_none() {
                if contadas >= super::MAX_ABAS {
                    continue;
                }
                contadas += 1;
            }
            if g.conversa {
                if let Some(c) = self.conversa.clone() {
                    let mut aba = Aba::vazia(g.id(), String::new());
                    aba.vista = Vista::Conversa(c);
                    aba.grupo = g.grupo;
                    abas.push(aba);
                    self.pos_conversa = None;
                }
                continue;
            }
            let mut aba = Aba::vazia(g.id(), g.caminho.clone());
            aba.grupo = g.grupo;
            aba.provisoria = g.provisoria;
            aba.previa = g.previa;
            match &g.diff {
                Some(rf) => {
                    aba.diff = Some(((!rf.is_empty()).then(|| rf.clone()), g.orig.clone()));
                    aba.vista = Vista::Aviso("…".into());
                    diffs.push(aba.id.clone());
                }
                None => {
                    aba.tamanho = super::resolver_aba(&raiz, &g.caminho).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0);
                    // o mesmo arquivo já voltou no outro grupo: esta é a cópia dele (o texto acompanha; `espelho.rs`)
                    let gemea = abas.iter().position(|x| x.id == aba.id && x.diff.is_none());
                    let copia = gemea.and_then(|j| {
                        self.abas.push(std::mem::replace(&mut abas[j], Aba::vazia(String::new(), String::new())));
                        let n = self.abas.len() - 1;
                        let c = self.criar_gemea(n, g.grupo, window, cx);
                        let original = self.abas.pop();
                        if let Some(o) = original {
                            abas[j] = o;
                        }
                        c
                    });
                    match copia {
                        Some(c) => aba = Aba { provisoria: g.provisoria, ..c },
                        None => {
                            self.encher_arquivo(&mut aba, window, cx);
                            if let Some(gd) = guardado {
                                self.recuperar_nao_salvo(&mut aba, gd, window, cx);
                            }
                        }
                    }
                    if let Vista::Editor(ed) = &aba.vista {
                        ed.update(cx, |e, cx| {
                            if let Some((l, c)) = g.cursor {
                                // sem pôr o foco (o editor ainda não está na tela)
                                let off = e.text().position_to_offset(&Position::new(l, c));
                                e.set_selected_range(off..off, cx);
                            }
                            if let Some(y) = g.rolagem {
                                e.set_scroll_y_f64(y, cx);
                            }
                        });
                        if let Some(y) = g.rolagem {
                            self.lembrar.rolagem.insert(aba.id.clone(), y);
                        }
                    }
                }
            }
            abas.push(aba);
        }
        // o que já estava aberto (não deve haver: o arquivo pedido abre depois) fica depois das guardadas
        for mut a in std::mem::take(&mut self.abas) {
            if !abas.iter().any(|x| x.id == a.id) {
                a.grupo = a.grupo.min(r.grupos - 1);
                abas.push(a);
            }
        }
        self.abas = abas;
        self.grupos = r.grupos.clamp(1, MAX_GRUPOS);
        self.ativas = Default::default();
        for (g, id) in r.ativas.iter().enumerate().take(MAX_GRUPOS) {
            self.ativas[g] = id.clone();
        }
        self.grupo_foco = r.grupo_foco.min(self.grupos - 1);
        self.proporcao = super::grupos::proporcao_valida(r.proporcao);
        for id in diffs {
            if let Some(i) = self.abas.iter().position(|a| a.id == id) {
                self.preencher_diff(i, cx);
            }
        }
        cx.notify();
    }

    /// O estado de agora, para guardar (None: as guardadas ainda não foram reabertas).
    fn registro(&self, cx: &App) -> Option<Registro> {
        if self.lembrar.pendente.is_some() {
            return None;
        }
        let abas = self
            .abas
            .iter()
            .map(|a| {
                if a.eh_conversa() {
                    return AbaGuardada { grupo: a.grupo, conversa: true, ..Default::default() };
                }
                let (diff, orig) = match &a.diff {
                    Some((r, o)) => (Some(r.clone().unwrap_or_default()), o.clone()),
                    None => (None, None),
                };
                let (cursor, rolagem) = match &a.vista {
                    Vista::Editor(ed) => {
                        let e = ed.read(cx);
                        let p = e.cursor_position();
                        // o editor que ainda não foi desenhado fica com a rolagem guardada
                        let rolagem = if e.visible_row_range().is_some() { Some(e.scroll_y_f64()) } else { self.lembrar.rolagem.get(&a.id).copied() };
                        (Some((p.line, p.character)), rolagem.filter(|y| *y < 0.))
                    }
                    _ => (None, None),
                };
                AbaGuardada { caminho: a.caminho.clone(), diff, orig, grupo: a.grupo, provisoria: a.provisoria, previa: a.previa, cursor, rolagem, conversa: false }
            })
            .collect();
        let abas = com_lugar_da_conversa(abas, self.pos_conversa);
        let mut pastas: Vec<String> = self.abertas.iter().cloned().collect();
        pastas.sort();
        pastas.truncate(MAX_PASTAS);
        Some(Registro {
            raiz: self.lembrar.chave.clone(),
            em: crate::escritorio::agora_ms(),
            abas,
            ativas: self.ativas[..self.grupos].to_vec(),
            grupos: self.grupos,
            grupo_foco: self.grupo_foco,
            painel: format!("{:?}", self.painel),
            pastas,
            // metade a metade não precisa ser escrito
            proporcao: (self.proporcao != super::grupos::PROPORCAO_PADRAO).then_some(self.proporcao),
        })
    }

    /// Grava o estado das abas, se mudou desde a última vez.
    pub fn guardar_abas(&mut self, cx: &App) {
        if let Some(r) = self.registro(cx) {
            self.lembrar.gravar(r);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn aba(c: &str, g: usize) -> AbaGuardada {
        AbaGuardada { caminho: c.into(), grupo: g, ..Default::default() }
    }

    fn reg(raiz: &str, em: i64) -> Registro {
        Registro { raiz: raiz.into(), em, grupos: 1, ..Default::default() }
    }

    #[test]
    fn ida_e_volta() {
        let mut r = reg("/home/eu/proj", 5);
        r.abas = vec![
            AbaGuardada { cursor: Some((10, 4)), rolagem: Some(-320.5), ..aba("src/a.rs", 0) },
            AbaGuardada { diff: Some(String::new()), provisoria: true, ..aba("b.rs", 1) },
            AbaGuardada { diff: Some("abc123".into()), orig: Some("velho.rs".into()), ..aba("novo.rs", 1) },
            AbaGuardada { previa: true, ..aba("LEIA.md", 0) },
        ];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:src/a.rs".into()), Some("diff::b.rs".into())];
        r.grupo_foco = 1;
        r.painel = "Alteracoes".into();
        r.pastas = vec!["src".into()];
        r.proporcao = Some(0.35);
        let texto = escrever_em(vec![r.clone()]);
        assert_eq!(ler_de(&texto), vec![r.clone()]);
        assert_eq!(r.abas[1].id(), "diff::b.rs");
        assert_eq!(r.abas[2].id(), "diff:abc123:novo.rs");
        assert_eq!(painel_de(&r.painel), Painel::Alteracoes);
        assert_eq!(painel_de("Busca que ainda não existe"), Painel::Arquivos);
    }

    #[test]
    fn arquivo_corrompido_ou_antigo_nao_quebra() {
        assert!(ler_de("").is_empty());
        assert!(ler_de("{ isto não é json").is_empty());
        assert!(ler_de("[1, 2, 3]").is_empty());
        // campos que faltam ficam com o padrão; os que sobram são ignorados
        let r = ler_de(r#"{"projetos":[{"raiz":"/x","abas":[{"caminho":"a.rs","futuro":1}]}]}"#);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].abas[0].caminho, "a.rs");
        assert_eq!(r[0].abas[0].cursor, None);
    }

    #[test]
    fn guarda_so_os_mais_recentes() {
        let mut todos = Vec::new();
        for i in 0..(MAX_PROJETOS as i64 + 5) {
            todos = juntar(todos, reg(&format!("/p{i}"), i));
        }
        assert_eq!(todos.len(), MAX_PROJETOS);
        assert_eq!(todos[0].raiz, format!("/p{}", MAX_PROJETOS + 4));
        assert!(!todos.iter().any(|r| r.raiz == "/p0"));
        // usar de novo um projeto o traz para o começo, sem repetir
        let todos = juntar(todos, reg("/p10", 1_000));
        assert_eq!(todos[0].raiz, "/p10");
        assert_eq!(todos.iter().filter(|r| r.raiz == "/p10").count(), 1);
    }

    #[test]
    fn pula_os_que_sumiram() {
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), aba("sumiu.rs", 0), aba("a.rs", 0), aba("c.rs", 0)];
        r.ativas = vec![Some("arquivo:sumiu.rs".into())];
        let r = filtrar(r, |a| a.caminho != "sumiu.rs");
        let nomes: Vec<&str> = r.abas.iter().map(|a| a.caminho.as_str()).collect();
        assert_eq!(nomes, vec!["a.rs", "c.rs"]);
        // a ativa sumiu: a IDE mostra a primeira do grupo
        assert_eq!(r.ativas, vec![None]);
    }

    #[test]
    fn grupo_que_ficou_vazio_fecha() {
        // todas as do grupo da esquerda sumiram: o da direita passa a ser o único
        let mut r = reg("/x", 1);
        r.abas = vec![aba("sumiu.rs", 0), aba("b.rs", 1), aba("c.rs", 1)];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:sumiu.rs".into()), Some("arquivo:c.rs".into())];
        r.grupo_foco = 1;
        let r = filtrar(r, |a| a.caminho != "sumiu.rs");
        assert_eq!(r.grupos, 1);
        assert!(r.abas.iter().all(|a| a.grupo == 0));
        assert_eq!(r.ativas, vec![Some("arquivo:c.rs".into())]);
        assert_eq!(r.grupo_foco, 0);
        // as do grupo da direita sumiram
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), aba("sumiu.rs", 1)];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:a.rs".into()), Some("arquivo:sumiu.rs".into())];
        r.grupo_foco = 1;
        let r = filtrar(r, |a| a.caminho != "sumiu.rs");
        assert_eq!((r.grupos, r.grupo_foco), (1, 0));
        assert_eq!(r.ativas, vec![Some("arquivo:a.rs".into())]);
    }

    #[test]
    fn grupo_vazio_de_proposito_fica() {
        // dividido sem nada à direita ainda (à espera de um arquivo): continua dividido
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0)];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:a.rs".into()), None];
        r.grupo_foco = 1;
        let r = filtrar(r, |_| true);
        assert_eq!((r.grupos, r.grupo_foco), (2, 1));
        // número de grupos impossível ou aba num grupo que não existe
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), aba("b.rs", 7)];
        r.grupos = 9;
        r.grupo_foco = 5;
        let r = filtrar(r, |_| true);
        assert_eq!(r.grupos, 2);
        assert_eq!(r.abas.len(), 1);
        assert!(r.grupo_foco < r.grupos);
    }

    #[test]
    fn aba_da_conversa_guarda_o_lugar() {
        let conversa = |g| AbaGuardada { grupo: g, conversa: true, ..Default::default() };
        // a conversa dividida à direita, depois de um arquivo
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), aba("b.rs", 1), conversa(1)];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:a.rs".into()), Some("conversa".into())];
        // vai e volta do arquivo sem caminho (e sem a chave nas abas comuns)
        let texto = escrever_em(vec![r.clone()]);
        assert_eq!(texto.matches("\"conversa\": true").count(), 1);
        assert_eq!(ler_de(&texto), vec![r.clone()]);
        assert_eq!(r.abas[2].id(), "conversa");
        assert_eq!(posicao_da_conversa(&r), Some((1, 1)));
        // com a conversa aberta no editor, ela volta (a ativa também)
        let aberta = filtrar(r.clone(), |_| true);
        assert_eq!(aberta.abas.len(), 3);
        assert_eq!(aberta.ativas[1].as_deref(), Some("conversa"));
        // fechada, ela não volta; o grupo continua (tem outro arquivo)
        let fechada = filtrar(r.clone(), |a| !a.conversa);
        assert_eq!((fechada.abas.len(), fechada.grupos), (2, 2));
        assert_eq!(fechada.ativas[1], None);
        // sozinha no grupo da direita e fechada: o grupo fecha (o lugar fica guardado à parte)
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), conversa(1)];
        r.grupos = 2;
        assert_eq!(posicao_da_conversa(&r), Some((1, 0)));
        let fechada = filtrar(r, |a| !a.conversa);
        assert_eq!(fechada.grupos, 1);
        // fechada antes de gravar: o lugar entra como a aba fantasma, no grupo e na posição dela
        let abas = com_lugar_da_conversa(vec![aba("a.rs", 0), aba("b.rs", 0), aba("c.rs", 1)], Some((0, 1)));
        let ids: Vec<String> = abas.iter().map(|a| a.id()).collect();
        assert_eq!(ids, vec!["arquivo:a.rs", "conversa", "arquivo:b.rs", "arquivo:c.rs"]);
        // já aberta (ou sem lugar guardado): nada muda
        let ja = vec![aba("a.rs", 0), conversa(0)];
        assert_eq!(com_lugar_da_conversa(ja.clone(), Some((1, 0))), ja);
        assert_eq!(com_lugar_da_conversa(vec![aba("a.rs", 0)], None).len(), 1);
    }

    #[test]
    fn chave_da_pasta() {
        assert_eq!(chave(Path::new("/home/eu/proj/")), "/home/eu/proj");
        assert_eq!(chave(Path::new("/")), "/");
        if cfg!(windows) {
            assert_eq!(chave(Path::new(r"C:\Users\Eu\Proj")), "c:/users/eu/proj");
        }
    }

    #[test]
    fn so_grava_quando_muda() {
        let dir = std::env::temp_dir().join(format!("escritorio-rs-lembrar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut l = Lembrar { arquivo: dir.join(ARQUIVO), chave: "/x".into(), pendente: None, rolagem: HashMap::new(), gravado: None };
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(ARQUIVO), "lixo corrompido").unwrap();
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0)];
        l.gravar(r.clone());
        let lido = ler_de(&std::fs::read_to_string(dir.join(ARQUIVO)).unwrap());
        assert_eq!(lido, vec![r.clone()]);
        assert!(!dir.join("ide-abas.json.tmp").exists());
        // o mesmo estado (outra hora) não grava de novo
        std::fs::write(dir.join(ARQUIVO), "").unwrap();
        l.gravar(Registro { em: 99, ..r });
        assert_eq!(std::fs::read_to_string(dir.join(ARQUIVO)).unwrap(), "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
