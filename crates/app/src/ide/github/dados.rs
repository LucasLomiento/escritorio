//! O que o `gh` responde em JSON (`--json campos`) e os filtros das listas. Os campos que o GitHub manda como `null`
//! viram o valor vazio.

use serde::{Deserialize, Deserializer};

/// `null` (ou o campo ausente) vira o padrão do tipo.
fn nulo<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Pessoa {
    #[serde(deserialize_with = "nulo")]
    pub login: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Rotulo {
    #[serde(deserialize_with = "nulo")]
    pub name: String,
}

/// Um comentário (de pull request ou issue).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Comentario {
    #[serde(rename = "author", deserialize_with = "nulo")]
    pub autor: Pessoa,
    #[serde(rename = "body", deserialize_with = "nulo")]
    pub corpo: String,
    #[serde(rename = "createdAt", deserialize_with = "nulo")]
    pub em: String,
}

/// Uma revisão de pull request (`APPROVED`, `CHANGES_REQUESTED`, `COMMENTED`...).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Revisao {
    #[serde(rename = "author", deserialize_with = "nulo")]
    pub autor: Pessoa,
    #[serde(rename = "body", deserialize_with = "nulo")]
    pub corpo: String,
    #[serde(rename = "state", deserialize_with = "nulo")]
    pub estado: String,
    #[serde(rename = "submittedAt", deserialize_with = "nulo")]
    pub em: String,
}

/// Um pull request: a lista traz só o resumo; o `pr view` traz o resto.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Pr {
    #[serde(rename = "number", deserialize_with = "nulo")]
    pub numero: u64,
    #[serde(rename = "title", deserialize_with = "nulo")]
    pub titulo: String,
    #[serde(rename = "author", deserialize_with = "nulo")]
    pub autor: Pessoa,
    #[serde(rename = "headRefName", deserialize_with = "nulo")]
    pub branch: String,
    #[serde(rename = "baseRefName", deserialize_with = "nulo")]
    pub base: String,
    #[serde(rename = "isDraft", deserialize_with = "nulo")]
    pub rascunho: bool,
    /// `OPEN`, `CLOSED` ou `MERGED`.
    #[serde(rename = "state", deserialize_with = "nulo")]
    pub estado: String,
    #[serde(rename = "body", deserialize_with = "nulo")]
    pub corpo: String,
    #[serde(deserialize_with = "nulo")]
    pub url: String,
    #[serde(rename = "createdAt", deserialize_with = "nulo")]
    pub criado: String,
    #[serde(rename = "updatedAt", deserialize_with = "nulo")]
    pub atualizado: String,
    #[serde(rename = "comments", deserialize_with = "nulo")]
    pub comentarios: Vec<Comentario>,
    #[serde(rename = "reviews", deserialize_with = "nulo")]
    pub revisoes: Vec<Revisao>,
    /// `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED` ou vazio.
    #[serde(rename = "reviewDecision", deserialize_with = "nulo")]
    pub decisao: String,
    /// `MERGEABLE`, `CONFLICTING` ou `UNKNOWN`.
    #[serde(rename = "mergeable", deserialize_with = "nulo")]
    pub mesclavel: String,
    #[serde(rename = "additions", deserialize_with = "nulo")]
    pub mais: u64,
    #[serde(rename = "deletions", deserialize_with = "nulo")]
    pub menos: u64,
    #[serde(rename = "changedFiles", deserialize_with = "nulo")]
    pub arquivos: u64,
    #[serde(rename = "labels", deserialize_with = "nulo")]
    pub rotulos: Vec<Rotulo>,
}

impl Pr {
    pub fn aberto(&self) -> bool {
        self.estado == "OPEN"
    }

    pub fn mesclado(&self) -> bool {
        self.estado == "MERGED"
    }
}

/// Uma issue: a lista traz só o resumo; o `issue view` traz o resto.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Issue {
    #[serde(rename = "number", deserialize_with = "nulo")]
    pub numero: u64,
    #[serde(rename = "title", deserialize_with = "nulo")]
    pub titulo: String,
    #[serde(rename = "author", deserialize_with = "nulo")]
    pub autor: Pessoa,
    /// `OPEN` ou `CLOSED`.
    #[serde(rename = "state", deserialize_with = "nulo")]
    pub estado: String,
    #[serde(rename = "body", deserialize_with = "nulo")]
    pub corpo: String,
    #[serde(deserialize_with = "nulo")]
    pub url: String,
    #[serde(rename = "createdAt", deserialize_with = "nulo")]
    pub criado: String,
    #[serde(rename = "updatedAt", deserialize_with = "nulo")]
    pub atualizado: String,
    #[serde(rename = "labels", deserialize_with = "nulo")]
    pub rotulos: Vec<Rotulo>,
    #[serde(rename = "comments", deserialize_with = "nulo")]
    pub comentarios: Vec<Comentario>,
    #[serde(rename = "assignees", deserialize_with = "nulo")]
    pub responsaveis: Vec<Pessoa>,
}

impl Issue {
    pub fn aberta(&self) -> bool {
        self.estado == "OPEN"
    }
}

/// O estado de um check (ou de uma execução do Actions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoCheck {
    Passou,
    Falhou,
    Pendente,
    Pulado,
    Cancelado,
}

/// Um check do CI, do `gh pr checks` ou do `gh run list`.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub nome: String,
    pub estado: EstadoCheck,
    /// Onde ver no site.
    pub link: String,
    /// A execução do Actions (para o log da falha e o rodar de novo); `None` num CI de fora.
    pub run: Option<u64>,
    pub descricao: String,
}

/// Os checks da branch atual: os do pull request dela ou, sem pull request, as últimas execuções na branch.
#[derive(Clone, Debug, PartialEq)]
pub struct ChecksDaBranch {
    pub checks: Vec<Check>,
    pub do_pr: bool,
}

impl ChecksDaBranch {
    /// O resultado de todos: falhou se algum falhou; senão pendente se algum está rodando; senão passou.
    pub fn resumo(&self) -> Option<EstadoCheck> {
        resumo_checks(&self.checks)
    }
}

pub fn resumo_checks(v: &[Check]) -> Option<EstadoCheck> {
    let tem = |e| v.iter().any(|c| c.estado == e);
    if tem(EstadoCheck::Falhou) {
        Some(EstadoCheck::Falhou)
    } else if tem(EstadoCheck::Pendente) {
        Some(EstadoCheck::Pendente)
    } else if tem(EstadoCheck::Passou) {
        Some(EstadoCheck::Passou)
    } else if tem(EstadoCheck::Cancelado) {
        Some(EstadoCheck::Cancelado)
    } else if v.is_empty() {
        None
    } else {
        Some(EstadoCheck::Pulado)
    }
}

/// O id da execução num link do Actions (`.../actions/runs/123/job/456`).
pub fn run_do_link(link: &str) -> Option<u64> {
    let resto = link.split("/actions/runs/").nth(1)?;
    resto.split(['/', '?', '#']).next()?.parse().ok()
}

/// O que o `gh pr checks --json` responde.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CheckDoPr {
    #[serde(deserialize_with = "nulo")]
    pub name: String,
    #[serde(deserialize_with = "nulo")]
    pub state: String,
    /// `pass`, `fail`, `pending`, `skipping` ou `cancel`.
    #[serde(deserialize_with = "nulo")]
    pub bucket: String,
    #[serde(deserialize_with = "nulo")]
    pub link: String,
    #[serde(deserialize_with = "nulo")]
    pub workflow: String,
    #[serde(deserialize_with = "nulo")]
    pub description: String,
}

impl CheckDoPr {
    pub fn check(self) -> Check {
        let estado = match self.bucket.as_str() {
            "pass" => EstadoCheck::Passou,
            "fail" => EstadoCheck::Falhou,
            "skipping" => EstadoCheck::Pulado,
            "cancel" => EstadoCheck::Cancelado,
            _ => EstadoCheck::Pendente,
        };
        let nome = if self.workflow.is_empty() || self.workflow == self.name { self.name } else { format!("{} / {}", self.workflow, self.name) };
        Check { nome, estado, run: run_do_link(&self.link), link: self.link, descricao: self.description }
    }
}

/// Uma execução do Actions (`gh run list --json`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Run {
    #[serde(rename = "databaseId", deserialize_with = "nulo")]
    pub id: u64,
    #[serde(deserialize_with = "nulo")]
    pub name: String,
    #[serde(rename = "workflowName", deserialize_with = "nulo")]
    pub workflow: String,
    #[serde(rename = "displayTitle", deserialize_with = "nulo")]
    pub titulo: String,
    /// `queued`, `in_progress`, `completed`...
    #[serde(deserialize_with = "nulo")]
    pub status: String,
    /// `success`, `failure`, `cancelled`, `skipped`...
    #[serde(deserialize_with = "nulo")]
    pub conclusion: String,
    #[serde(deserialize_with = "nulo")]
    pub url: String,
    #[serde(rename = "headSha", deserialize_with = "nulo")]
    pub sha: String,
}

impl Run {
    pub fn estado(&self) -> EstadoCheck {
        if self.status != "completed" {
            return EstadoCheck::Pendente;
        }
        match self.conclusion.as_str() {
            "success" => EstadoCheck::Passou,
            "failure" | "timed_out" | "startup_failure" => EstadoCheck::Falhou,
            "cancelled" => EstadoCheck::Cancelado,
            "action_required" => EstadoCheck::Pendente,
            _ => EstadoCheck::Pulado,
        }
    }
}

/// A execução mais nova de cada workflow (o `run list` vem da mais nova para a mais antiga).
pub fn ultimas_por_workflow(runs: Vec<Run>) -> Vec<Check> {
    let mut vistos = std::collections::HashSet::new();
    runs.into_iter()
        .filter(|r| vistos.insert(if r.workflow.is_empty() { r.name.clone() } else { r.workflow.clone() }))
        .map(|r| {
            let nome = if r.workflow.is_empty() { r.name.clone() } else { r.workflow.clone() };
            Check { nome, estado: r.estado(), link: r.url.clone(), run: Some(r.id).filter(|i| *i > 0), descricao: r.titulo.clone() }
        })
        .collect()
}

/// Pull request ou issue (os comandos `comment`, `close` e `reopen` são iguais nos dois).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TipoItem {
    Pr,
    Issue,
}

impl TipoItem {
    pub fn comando(self) -> &'static str {
        match self {
            TipoItem::Pr => "pr",
            TipoItem::Issue => "issue",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoRevisao {
    Aprovar,
    PedirMudancas,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JeitoMerge {
    Merge,
    Squash,
    Rebase,
}

/// As listas de pull requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FiltroPr {
    #[default]
    Abertos,
    Meus,
    RevisaoPedida,
    Fechados,
}

impl FiltroPr {
    pub const TODOS: [FiltroPr; 4] = [FiltroPr::Abertos, FiltroPr::Meus, FiltroPr::RevisaoPedida, FiltroPr::Fechados];

    pub fn args(self) -> Vec<&'static str> {
        match self {
            FiltroPr::Abertos => vec!["--state", "open"],
            FiltroPr::Meus => vec!["--state", "open", "--author", "@me"],
            FiltroPr::RevisaoPedida => vec!["--state", "open", "--search", "review-requested:@me"],
            FiltroPr::Fechados => vec!["--state", "closed"],
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            FiltroPr::Abertos => tr!("Abertos"),
            FiltroPr::Meus => tr!("Meus"),
            FiltroPr::RevisaoPedida => tr!("Revisão pedida a mim"),
            FiltroPr::Fechados => tr!("Fechados"),
        }
    }

    pub fn chave(self) -> &'static str {
        match self {
            FiltroPr::Abertos => "abertos",
            FiltroPr::Meus => "meus",
            FiltroPr::RevisaoPedida => "revisao",
            FiltroPr::Fechados => "fechados",
        }
    }
}

/// As listas de issues.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FiltroIssue {
    #[default]
    Abertas,
    Minhas,
    Atribuidas,
}

impl FiltroIssue {
    pub const TODOS: [FiltroIssue; 3] = [FiltroIssue::Abertas, FiltroIssue::Minhas, FiltroIssue::Atribuidas];

    pub fn args(self) -> Vec<&'static str> {
        match self {
            FiltroIssue::Abertas => vec!["--state", "open"],
            FiltroIssue::Minhas => vec!["--state", "open", "--author", "@me"],
            FiltroIssue::Atribuidas => vec!["--state", "open", "--assignee", "@me"],
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            FiltroIssue::Abertas => tr!("Abertas"),
            FiltroIssue::Minhas => tr!("Minhas"),
            FiltroIssue::Atribuidas => tr!("Atribuídas a mim"),
        }
    }

    pub fn chave(self) -> &'static str {
        match self {
            FiltroIssue::Abertas => "abertas",
            FiltroIssue::Minhas => "minhas",
            FiltroIssue::Atribuidas => "atribuidas",
        }
    }
}
