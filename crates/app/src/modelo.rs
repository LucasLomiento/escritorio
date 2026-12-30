//! Modelo de apresentação (port de `client/src/ui/model.ts` e de partes de `format.ts`): agrupamento salas ->
//! agentes -> subagentes, filtros, contadores e rótulos. Funções puras, testadas aqui.

use nucleo::tipos::{AccountInfo, AgentInfo, AgentKind, AgentStatus, OfficeSnapshot, PermissionRequestInfo, ProjectInfo, RoomInfo, ShellJob, ShellKind};
use std::collections::{HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

pub type Ms = i64;

const SEGUNDO: Ms = 1_000;
const MINUTO: Ms = 60_000;
const HORA: Ms = 3_600_000;
const DIA: Ms = 86_400_000;

pub fn status_label(s: AgentStatus) -> &'static str {
    match s {
        AgentStatus::Working => tr!("Trabalhando"),
        AgentStatus::Waiting => tr!("Precisa de você"),
        AgentStatus::Shell => tr!("Esperando o shell"),
        AgentStatus::Idle => tr!("Ocioso"),
        AgentStatus::Done => tr!("Concluído"),
        AgentStatus::Offline => tr!("Saindo"),
    }
}

/// Texto da linha de atividade quando o agente ainda não tem nenhuma.
pub fn activity_fallback(a: &AgentInfo) -> String {
    match a.status {
        AgentStatus::Working => tr!("Trabalhando…").into(),
        AgentStatus::Waiting => match &a.waiting_for {
            Some(w) => trf!("Precisa de você: {w}", w),
            None => tr!("Precisa de você").into(),
        },
        AgentStatus::Shell => tr!("Esperando o shell terminar").into(),
        AgentStatus::Done => tr!("Concluiu a tarefa").into(),
        AgentStatus::Offline => tr!("Saindo do escritório").into(),
        AgentStatus::Idle => tr!("Aguardando instruções").into(),
    }
}

/// Selo de papel: "Agente principal" ou o tipo do subagente.
pub fn role_label(a: &AgentInfo) -> String {
    if !a.role.is_empty() {
        // o núcleo guarda "Agente principal" e "Subagente" em português (vão para os guardados): traduz ao mostrar
        return traducao::traduzir(&a.role).to_string();
    }
    match a.kind {
        AgentKind::Main => tr!("Agente principal").into(),
        AgentKind::Sub => tr!("Subagente").into(),
    }
}

pub fn is_present(a: &AgentInfo) -> bool {
    a.status != AgentStatus::Offline
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contadores {
    pub salas: usize,
    pub agentes: usize,
    pub trabalhando: usize,
    pub subagentes: usize,
    pub esperando: usize,
    pub shells: usize,
}

pub fn contadores(snap: &OfficeSnapshot, now: Ms) -> Contadores {
    let mut c = Contadores { salas: snap.rooms.len(), ..Default::default() };
    for a in &snap.agents {
        if !is_present(a) {
            continue;
        }
        c.agentes += 1;
        if let Some(w) = shell_wait_in(a, &snap.agents, now) {
            c.shells += w.jobs.len().max(1);
        } else if a.status == AgentStatus::Working {
            c.trabalhando += 1;
        }
        if a.status == AgentStatus::Waiting {
            c.esperando += 1;
        }
        if a.kind == AgentKind::Sub && a.status != AgentStatus::Done {
            c.subagentes += 1;
        }
    }
    c
}

// ---------------------------------------------------------------- esperando o shell

/// Um comando em primeiro plano só conta como "esperando o shell" depois deste tempo.
pub const FOREGROUND_WAIT_MS: Ms = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub struct ShellWait {
    pub jobs: Vec<ShellJob>,
    pub main: Option<ShellJob>,
    pub since: Ms,
    pub foreground: bool,
}

fn por_inicio(a: &ShellJob, b: &ShellJob) -> std::cmp::Ordering {
    a.started_at.cmp(&b.started_at).then_with(|| a.id.cmp(&b.id))
}

pub fn shell_wait(status: AgentStatus, shells: &[ShellJob], status_since: Ms, now: Ms) -> Option<ShellWait> {
    let mut jobs: Vec<ShellJob> = match status {
        AgentStatus::Shell => shells.to_vec(),
        AgentStatus::Working => shells.iter().filter(|j| !j.background && now - j.started_at >= FOREGROUND_WAIT_MS).cloned().collect(),
        _ => return None,
    };
    jobs.sort_by(por_inicio);
    if status == AgentStatus::Working && jobs.is_empty() {
        return None;
    }
    let main = jobs.iter().find(|j| j.kind == ShellKind::Shell).or(jobs.first()).cloned();
    let since = main.as_ref().map(|m| m.started_at).unwrap_or(status_since).min(now);
    Some(ShellWait { jobs, main, since, foreground: status == AgentStatus::Working })
}

fn shells_descendentes(id: &str, agents: &[AgentInfo]) -> Vec<ShellJob> {
    let mut out = Vec::new();
    let mut vistos: HashSet<&str> = HashSet::from([id]);
    let mut fila = vec![id.to_string()];
    while let Some(pai) = fila.pop() {
        for a in agents {
            if a.parent_id.as_deref() != Some(pai.as_str()) || vistos.contains(a.id.as_str()) {
                continue;
            }
            vistos.insert(&a.id);
            fila.push(a.id.clone());
            out.extend(a.shells.iter().filter(|j| j.background).cloned());
        }
    }
    out
}

/// Como `shell_wait`, olhando o escritório todo (shells que um subagente deixou rodando contam para o principal).
pub fn shell_wait_in(a: &AgentInfo, agents: &[AgentInfo], now: Ms) -> Option<ShellWait> {
    if a.status == AgentStatus::Shell && a.shells.is_empty() {
        let herdados = shells_descendentes(&a.id, agents);
        if !herdados.is_empty() {
            return shell_wait(a.status, &herdados, a.status_since, now);
        }
    }
    shell_wait(a.status, &a.shells, a.status_since, now)
}

pub struct ShellLine {
    pub label: String,
    pub time: String,
}

pub fn shell_line(w: &ShellWait, now: Ms) -> ShellLine {
    let label = w
        .main
        .as_ref()
        .map(|m| m.label.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| if w.foreground { tr!("Esperando o comando terminar").into() } else { tr!("Esperando o shell terminar").into() });
    ShellLine { label, time: format_elapsed(now - w.since) }
}

// ---------------------------------------------------------------- formatação

pub fn format_duration(ms: Ms) -> String {
    let v = ms.max(0);
    if v < MINUTO {
        return format!("{} s", v / SEGUNDO);
    }
    if v < HORA {
        return format!("{} min", v / MINUTO);
    }
    if v < DIA {
        let (h, m) = (v / HORA, (v % HORA) / MINUTO);
        return if m > 0 { format!("{h} h {m} min") } else { format!("{h} h") };
    }
    let (d, h) = (v / DIA, (v % DIA) / HORA);
    if h > 0 { format!("{d} d {h} h") } else { format!("{d} d") }
}

pub fn format_elapsed(ms: Ms) -> String {
    let v = ms.max(0);
    if v >= DIA {
        return format_duration(v);
    }
    let total = v / SEGUNDO;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Sem acentos, minúsculas, sem espaços nas pontas.
pub fn normalize_search(s: &str) -> String {
    s.nfd().filter(|c| !('\u{0300}'..='\u{036f}').contains(c)).collect::<String>().to_lowercase().trim().to_string()
}

// ---------------------------------------------------------------- agrupamento e filtros

#[derive(Clone, Debug, Default)]
pub struct Filtro {
    pub consulta: String,
    pub contas_ocultas: HashSet<String>,
}

#[derive(Clone, Debug)]
pub struct No {
    pub agente: AgentInfo,
    pub subs: Vec<AgentInfo>,
    pub sub_total: usize,
}

#[derive(Clone, Debug)]
pub struct GrupoSala {
    pub sala: RoomInfo,
    pub nos: Vec<No>,
    pub agentes: Vec<AgentInfo>,
}

pub struct SecaoProjeto<'a> {
    pub projeto: Option<&'a ProjectInfo>,
    pub nos: Vec<&'a No>,
}

/// Divide os agentes da sala pelos projetos dela; sem projetos, uma seção só ("Sem grupo", sem cabeçalho).
pub fn secoes_da_sala<'a>(projetos: &'a [ProjectInfo], nos: &'a [No], filtrando: bool) -> Vec<SecaoProjeto<'a>> {
    if projetos.is_empty() {
        return vec![SecaoProjeto { projeto: None, nos: nos.iter().collect() }];
    }
    let mut por: HashMap<&str, Vec<&No>> = projetos.iter().map(|p| (p.id.as_str(), Vec::new())).collect();
    let mut sem = Vec::new();
    for n in nos {
        match n.agente.project.as_deref().and_then(|p| por.get_mut(p)) {
            Some(lista) => lista.push(n),
            None => sem.push(n),
        }
    }
    let mut secoes: Vec<SecaoProjeto> = projetos
        .iter()
        .map(|p| SecaoProjeto { projeto: Some(p), nos: por.remove(p.id.as_str()).unwrap_or_default() })
        .filter(|s| !filtrando || !s.nos.is_empty())
        .collect();
    secoes.push(SecaoProjeto { projeto: None, nos: sem });
    secoes
}

fn texto_da_conta(c: Option<&AccountInfo>) -> String {
    let Some(c) = c else { return String::new() };
    let codex = if c.provider == Some(nucleo::tipos::Provider::Codex) { "Codex" } else { "" };
    [c.short.as_str(), c.name.as_str(), c.email.as_deref().unwrap_or(""), c.id.as_str(), codex].join(" ")
}

/// Verdadeiro se o agente bate com a busca (sem acentos, sem diferenciar maiúsculas).
pub fn bate_com_busca(a: &AgentInfo, sala: Option<&RoomInfo>, conta: Option<&AccountInfo>, consulta: &str) -> bool {
    let q = normalize_search(consulta);
    if q.is_empty() {
        return true;
    }
    let projeto = a
        .project
        .as_deref()
        .and_then(|p| sala.and_then(|s| s.projects.iter().find(|x| x.id == p)))
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let mut partes = vec![
        a.name.clone(),
        role_label(a),
        a.title.clone().unwrap_or_default(),
        sala.map(|s| s.name.clone()).unwrap_or_default(),
        sala.map(|s| s.path.clone()).unwrap_or_default(),
        projeto,
        texto_da_conta(conta),
        a.activity.as_ref().map(|x| x.text.clone()).unwrap_or_default(),
        if a.status == AgentStatus::Shell { status_label(AgentStatus::Shell).to_string() } else { String::new() },
    ];
    partes.extend(a.shells.iter().map(|j| format!("shell {}", j.label)));
    let palheiro = normalize_search(&partes.join(" \u{1} "));
    q.split_whitespace().all(|t| palheiro.contains(t))
}

fn por_chegada(a: &AgentInfo, b: &AgentInfo) -> std::cmp::Ordering {
    a.started_at.cmp(&b.started_at).then_with(|| a.id.cmp(&b.id))
}

/// O agente principal da conversa de `id`: ele mesmo ou, de um subagente, quem o chamou (o terminal é o dele).
pub fn principal_da_conversa<'a>(id: &str, agentes: &'a [AgentInfo]) -> Option<&'a AgentInfo> {
    let achar = |id: &str| agentes.iter().find(|a| a.id == id);
    let mut a = achar(id)?;
    // um `parent_id` em círculo não prende a procura
    for _ in 0..10 {
        if a.kind == AgentKind::Main {
            return Some(a);
        }
        a = a.parent_id.as_deref().and_then(achar)?;
    }
    None
}

/// A pasta onde a conversa roda, sem barra final (a de onde começou, mesmo levada para outra sala; sem ela, a da sala).
pub fn pasta_do_agente(a: &AgentInfo) -> String {
    a.cwd.as_deref().map(nucleo::modelo::salas::normalize_cwd).unwrap_or_else(|| a.room_id.clone())
}

/// Agrupa o snapshot em salas (pela vaga) -> principais -> subagentes.
pub fn agrupar_salas(snap: &OfficeSnapshot, filtro: &Filtro) -> Vec<GrupoSala> {
    let contas: HashMap<&str, &AccountInfo> = snap.accounts.iter().map(|a| (a.id.as_str(), a)).collect();
    let consulta = filtro.consulta.trim();
    let filtrando = !consulta.is_empty() || !filtro.contas_ocultas.is_empty();

    let mut por_sala: HashMap<&str, Vec<&AgentInfo>> = HashMap::new();
    for a in &snap.agents {
        por_sala.entry(a.room_id.as_str()).or_default().push(a);
    }
    let mut salas: Vec<&RoomInfo> = snap.rooms.iter().collect();
    salas.sort_by_key(|r| r.slot);

    let mut grupos = Vec::new();
    for sala in salas {
        let mut agentes: Vec<AgentInfo> = por_sala.get(sala.id.as_str()).map(|v| v.iter().map(|a| (*a).clone()).collect()).unwrap_or_default();
        agentes.sort_by(por_chegada);
        let visivel = |a: &AgentInfo| !filtro.contas_ocultas.contains(&a.account) && bate_com_busca(a, Some(sala), contas.get(a.account.as_str()).copied(), consulta);
        let ids: HashSet<&str> = agentes.iter().map(|a| a.id.as_str()).collect();
        let mut subs_de: HashMap<String, Vec<AgentInfo>> = HashMap::new();
        let mut topo = Vec::new();
        for a in &agentes {
            match (&a.kind, &a.parent_id) {
                (AgentKind::Sub, Some(p)) if ids.contains(p.as_str()) => subs_de.entry(p.clone()).or_default().push(a.clone()),
                _ => topo.push(a.clone()),
            }
        }
        let mut nos = Vec::new();
        for a in topo {
            let subs = subs_de.remove(&a.id).unwrap_or_default();
            let ele = visivel(&a);
            let subs_visiveis: Vec<AgentInfo> = if ele {
                subs.iter().filter(|s| !filtro.contas_ocultas.contains(&s.account)).cloned().collect()
            } else {
                subs.iter().filter(|s| visivel(s)).cloned().collect()
            };
            if !ele && subs_visiveis.is_empty() {
                continue;
            }
            nos.push(No { agente: a, sub_total: subs.len(), subs: subs_visiveis });
        }
        // buscando, a sala fica com alguma conversa que bate ou com o nome (ou a pasta) batendo: um subprojeto vazio
        // também se acha pelo nome
        if filtrando && nos.is_empty() && !(!consulta.is_empty() && sala_bate_com_busca(sala, consulta)) {
            continue;
        }
        grupos.push(GrupoSala { sala: sala.clone(), nos, agentes });
    }
    grupos
}

/// O nome ou a pasta da sala batem com a busca (sem acentos, sem diferenciar maiúsculas, todos os termos)?
fn sala_bate_com_busca(sala: &RoomInfo, consulta: &str) -> bool {
    let q = normalize_search(consulta);
    let palheiro = normalize_search(&format!("{} \u{1} {}", sala.name, sala.path));
    !q.is_empty() && q.split_whitespace().all(|t| palheiro.contains(t))
}

/// Uma sala na barra lateral com os subprojetos dela: as salas cuja pasta fica dentro da dela.
#[derive(Clone, Debug)]
pub struct SalaArvore {
    pub grupo: GrupoSala,
    pub filhos: Vec<SalaArvore>,
    /// Os nomes das salas-mães, de cima para baixo (buscando, a lista fica plana e cada sala mostra o caminho delas).
    pub acima: Vec<String>,
}

impl SalaArvore {
    /// Os agentes presentes (não desligados) nela e nos subprojetos.
    pub fn presentes_com_filhos(&self) -> usize {
        self.grupo.agentes.iter().filter(|a| a.status != AgentStatus::Offline).count() + self.filhos.iter().map(Self::presentes_com_filhos).sum::<usize>()
    }

    /// Alguém precisando de você nela ou num subprojeto.
    pub fn alguem_esperando(&self) -> bool {
        self.grupo.agentes.iter().any(|a| a.status == AgentStatus::Waiting) || self.filhos.iter().any(Self::alguem_esperando)
    }
}

/// A pasta abriga subprojetos? Além da raiz do disco (o núcleo já tira), a pasta pessoal não: uma sessão aberta nela
/// juntaria quase todos os projetos.
pub fn abriga_subprojetos(pasta: &str, casa: Option<&str>) -> bool {
    !casa.is_some_and(|c| !c.is_empty() && nucleo::modelo::salas::mesma_pasta(pasta, c))
}

/// A raiz do repositório git da pasta: ela mesma ou a primeira de cima com um `.git` (pasta, ou arquivo nos worktrees e
/// submódulos). A pasta pessoal e a raiz do disco não contam: um repositório nelas (o dos dotfiles, por exemplo) faria
/// de quase tudo um projeto só.
pub fn raiz_do_repositorio(pasta: &str, casa: Option<&str>) -> Option<String> {
    for a in std::path::Path::new(pasta).ancestors() {
        let texto = a.to_string_lossy();
        if a.parent().is_none() || casa.is_some_and(|c| !c.is_empty() && nucleo::modelo::salas::mesma_pasta(&texto, c)) {
            return None;
        }
        if a.join(".git").exists() {
            return Some(texto.into_owned());
        }
    }
    None
}

/// As salas que ficam no primeiro nível mesmo com a pasta dentro da de outra: as `soltas` ("Mostrar como projeto
/// separado") e as que não são do mesmo repositório git da mãe (outro repositório, ou pasta fora de um: `~/Work` com
/// os projetos dentro não vira um projeto só). Dentro de um repositório, a subpasta fica dentro da sala da raiz sem
/// ninguém pedir; fora, só as de `dentro` ("Mostrar dentro de …", "Adicionar subpasta…"). `raiz`: a raiz do
/// repositório de uma pasta ([`raiz_do_repositorio`], guardada pelo app).
pub fn soltas_pela_pasta(snap: &OfficeSnapshot, casa: Option<&str>, soltas: &HashSet<String>, dentro: &HashSet<String>, raiz: impl Fn(&str) -> Option<String>) -> HashSet<String> {
    let pasta: HashMap<&str, &str> = snap.rooms.iter().map(|r| (r.id.as_str(), r.path.as_str())).collect();
    let mut r = soltas.clone();
    for (filha, mae) in maes(snap, casa, &HashSet::new()) {
        if r.contains(&filha) || dentro.contains(&filha) {
            continue;
        }
        let (Some(pf), Some(pm)) = (pasta.get(filha.as_str()), pasta.get(mae.as_str())) else { continue };
        let mesmo = match (raiz(pf), raiz(pm)) {
            // a filha que é a raiz de um repositório é outro projeto, mesmo dentro da pasta de um
            (Some(a), Some(b)) => nucleo::modelo::salas::mesma_pasta(&a, &b) && !nucleo::modelo::salas::mesma_pasta(&a, pf),
            _ => false,
        };
        if !mesmo {
            r.insert(filha);
        }
    }
    r
}

pub(crate) fn maes(snap: &OfficeSnapshot, casa: Option<&str>, soltas: &HashSet<String>) -> HashMap<String, String> {
    let todas: Vec<(&str, &str)> = snap.rooms.iter().map(|r| (r.id.as_str(), r.path.as_str())).collect();
    nucleo::modelo::salas::maes_por_pasta(&todas, soltas, |p| abriga_subprojetos(p, casa))
}

/// As salas da barra lateral em árvore pela pasta (`Modelos` com `Modelos/3D` e `Modelos/2D` dentro), na ordem das
/// vagas entre irmãs. `soltas`: as que ficam separadas mesmo dentro de outra ("Mostrar como projeto separado").
/// Buscando, a lista fica plana (cada sala que bate, com o caminho das mães em `acima`).
pub fn arvore_de_salas(snap: &OfficeSnapshot, filtro: &Filtro, casa: Option<&str>, soltas: &HashSet<String>) -> Vec<SalaArvore> {
    let grupos = agrupar_salas(snap, filtro);
    let maes = maes(snap, casa, soltas);
    let filtrando = !filtro.consulta.trim().is_empty() || !filtro.contas_ocultas.is_empty();
    if filtrando {
        let nomes: HashMap<&str, &str> = snap.rooms.iter().map(|r| (r.id.as_str(), r.name.as_str())).collect();
        return grupos
            .into_iter()
            .map(|g| {
                let mut acima = Vec::new();
                let mut id = g.sala.id.as_str();
                while let Some(m) = maes.get(id) {
                    acima.insert(0, nomes.get(m.as_str()).copied().unwrap_or(m.as_str()).to_string());
                    id = m;
                }
                SalaArvore { grupo: g, filhos: Vec::new(), acima }
            })
            .collect();
    }
    let presentes: HashSet<String> = grupos.iter().map(|g| g.sala.id.clone()).collect();
    let mut filhos_de: HashMap<String, Vec<GrupoSala>> = HashMap::new();
    let mut raizes = Vec::new();
    for g in grupos {
        // a mãe que não aparece não esconde a filha
        match maes.get(&g.sala.id).filter(|m| presentes.contains(*m)) {
            Some(m) => filhos_de.entry(m.clone()).or_default().push(g),
            None => raizes.push(g),
        }
    }
    fn montar(g: GrupoSala, filhos_de: &mut HashMap<String, Vec<GrupoSala>>) -> SalaArvore {
        let filhos = filhos_de.remove(&g.sala.id).unwrap_or_default().into_iter().map(|f| montar(f, filhos_de)).collect();
        SalaArvore { grupo: g, filhos, acima: Vec::new() }
    }
    raizes.into_iter().map(|g| montar(g, &mut filhos_de)).collect()
}

/// As salas-mães da sala, da mais perto para a mais longe (para abrir as recolhidas ao revelar um agente).
pub fn maes_da_sala(snap: &OfficeSnapshot, sala: &str, casa: Option<&str>, soltas: &HashSet<String>) -> Vec<String> {
    let maes = maes(snap, casa, soltas);
    let mut v: Vec<String> = Vec::new();
    let mut id = sala;
    while let Some(m) = maes.get(id) {
        if v.contains(m) {
            break;
        }
        v.push(m.clone());
        id = m;
    }
    v
}

/// A sala dentro da qual esta fica pela pasta, ignorando "Mostrar como projeto separado" (o menu oferece separar ou
/// juntar de novo).
pub fn mae_pela_pasta(snap: &OfficeSnapshot, sala: &str, casa: Option<&str>) -> Option<String> {
    maes(snap, casa, &HashSet::new()).remove(sala)
}

// ------------------------------------------------------------------ nome da conversa e estado na lista

/// Assunto da conversa ao lado do nome: o título, quando difere do nome (vazio se repete o nome ou se o nome foi
/// escolhido no Escritório).
#[cfg(test)]
pub fn assunto_de(a: &AgentInfo) -> String {
    if a.nome_proprio {
        return String::new();
    }
    let t = a.title.as_deref().unwrap_or("").trim();
    if !t.is_empty() && t != a.name.trim() { t.to_string() } else { String::new() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoEstado {
    Trabalhando,
    Precisa,
    Pronto,
    Shell,
    Parado,
    Entregue,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EstadoLinha {
    pub tipo: TipoEstado,
    pub texto: String,
    pub dica: String,
}

fn minutos(ms: Ms) -> String {
    let m = ms / MINUTO;
    if m < 60 {
        return format!("{m} min");
    }
    let h = m / 60;
    if m % 60 > 0 { format!("{h} h {} min", m % 60) } else { format!("{h} h") }
}

/// O estado de um agente na lista, num rótulo curto e claro.
pub fn estado_da_linha(a: &AgentInfo, status: AgentStatus, now: Ms) -> EstadoLinha {
    let desde = if a.status_since != 0 { (now - a.status_since).max(0) } else { 0 };
    let tempo = if desde >= MINUTO { minutos(desde) } else { String::new() };
    let e = |tipo, texto: String, dica: &str| EstadoLinha { tipo, texto, dica: dica.to_string() };
    match status {
        AgentStatus::Working => e(TipoEstado::Trabalhando, if tempo.is_empty() { tr!("trabalhando").into() } else { trf!("trabalhando · {tempo}", tempo) }, tr!("Trabalhando agora")),
        AgentStatus::Waiting => EstadoLinha {
            tipo: TipoEstado::Precisa,
            texto: tr!("precisa de você").into(),
            dica: a.waiting_for.as_ref().map(|w| trf!("Precisa de você: {w}", w)).unwrap_or_else(|| tr!("Precisa de você").into()),
        },
        AgentStatus::Shell => e(TipoEstado::Shell, tr!("esperando o shell").into(), tr!("Esperando um comando em segundo plano terminar")),
        AgentStatus::Idle => e(TipoEstado::Pronto, if tempo.is_empty() { tr!("pronto").into() } else { trf!("pronto · {tempo}", tempo) }, tr!("Terminou de responder; esperando a próxima mensagem")),
        AgentStatus::Done => e(TipoEstado::Entregue, tr!("entregue").into(), tr!("Entregou a tarefa ao agente principal")),
        AgentStatus::Offline => e(TipoEstado::Parado, tr!("parado").into(), if a.guardado { tr!("A sessão acabou; dá para continuar a conversa") } else { tr!("A sessão acabou") }),
    }
}

/// O que ele espera de você, sem repetir o "precisa de você" do rótulo.
pub fn motivo_da_espera(permissao: Option<&PermissionRequestInfo>, waiting_for: Option<&str>, atividade: Option<&str>) -> String {
    if let Some(p) = permissao {
        if let Some(q) = p.questions.first() {
            return trf!("responder: {pergunta}", pergunta = q.question);
        }
        return if p.tool == "ExitPlanMode" { tr!("aprovar o plano").into() } else { trf!("aprovar: {acao}", acao = p.text) };
    }
    let texto = waiting_for.or(atividade).unwrap_or("");
    // o "precisa de você" do começo, nos dois idiomas (a atividade pode ter sido montada antes de trocar o idioma)
    let prefixos = [regex::escape("Precisa de você"), regex::escape(traducao::em_ingles("Precisa de você"))].join("|");
    let re = regex::Regex::new(&format!(r"(?i)^(✋\s*)?({prefixos}):?\s*")).expect("regex fixa");
    let limpo = re.replace(texto, "").into_owned();
    if limpo.is_empty() { tr!("responder no terminal").into() } else { limpo }
}

/// Encurta caminhos da pasta pessoal com "~".
pub fn caminho_curto(caminho: &str, casa: Option<&str>) -> String {
    match casa {
        Some(c) if !c.is_empty() && (caminho == c || caminho.strip_prefix(c).is_some_and(|r| r.starts_with(nucleo::caminhos::SEPARADORES))) => format!("~{}", &caminho[c.len()..]),
        _ => caminho.to_string(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn agente(id: &str) -> AgentInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": "main", "roomId": "/p", "name": "Conversa", "look": "f", "role": "Agente principal",
            "sessionId": "s1", "account": "acc", "status": "idle", "statusSince": 0, "startedAt": 0, "lastEventAt": 0,
            "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
        }))
        .unwrap()
    }

    #[test]
    fn estado_em_palavras_com_tempo_a_partir_de_um_minuto() {
        let now = 10 * MINUTO;
        let mut a = agente("a");
        a.status_since = now - 5_000;
        assert_eq!(estado_da_linha(&a, AgentStatus::Working, now).texto, "trabalhando");
        a.status_since = now - 3 * MINUTO;
        assert_eq!(estado_da_linha(&a, AgentStatus::Working, now).texto, "trabalhando · 3 min");
        a.status_since = now - 75 * MINUTO;
        assert_eq!(estado_da_linha(&a, AgentStatus::Idle, now).texto, "pronto · 1 h 15 min");
        a.waiting_for = Some("aprovar uma permissão".into());
        let e = estado_da_linha(&a, AgentStatus::Waiting, now);
        assert_eq!((e.tipo, e.dica.as_str()), (TipoEstado::Precisa, "Precisa de você: aprovar uma permissão"));
    }

    #[test]
    fn assunto_some_quando_repete_ou_quando_o_nome_foi_escolhido() {
        let mut a = agente("a");
        a.name = "Hotel da Ana".into();
        a.title = Some("Hotel da Ana".into());
        assert_eq!(assunto_de(&a), "");
        a.name = "Hotel".into();
        assert_eq!(assunto_de(&a), "Hotel da Ana");
        a.nome_proprio = true;
        assert_eq!(assunto_de(&a), "");
    }

    #[test]
    fn motivo_sem_repetir_precisa_de_voce() {
        assert_eq!(motivo_da_espera(None, Some("aprovar uma permissão"), None), "aprovar uma permissão");
        assert_eq!(motivo_da_espera(None, None, Some("Precisa de você: escolher")), "escolher");
        assert_eq!(motivo_da_espera(None, None, None), "responder no terminal");
    }

    #[test]
    fn tempos() {
        assert_eq!(format_elapsed(42_000), "0:42");
        assert_eq!(format_elapsed(HORA + 2 * MINUTO + 10_000), "1:02:10");
        assert_eq!(format_duration(90 * MINUTO), "1 h 30 min");
        assert_eq!(normalize_search("  Migração "), "migracao");
    }

    #[test]
    fn busca_por_termos() {
        let mut a = agente("a");
        a.name = "Migração de páginas".into();
        assert!(bate_com_busca(&a, None, None, "migracao pag"));
        assert!(!bate_com_busca(&a, None, None, "crm"));
    }

    fn snap_com(salas: &[(&str, &str)], agentes: &[(&str, &str, AgentStatus)]) -> OfficeSnapshot {
        let mut s: OfficeSnapshot = serde_json::from_value(serde_json::json!({ "meta": {} })).unwrap();
        for (i, (id, path)) in salas.iter().enumerate() {
            let nome = path.rsplit(['/', '\\']).next().unwrap_or(path);
            s.rooms.push(serde_json::from_value(serde_json::json!({ "id": id, "name": nome, "path": path, "slot": i, "account": null })).unwrap());
        }
        for (id, sala, st) in agentes {
            let mut a = agente(id);
            a.room_id = sala.to_string();
            a.name = format!("Conversa {id}");
            a.status = *st;
            s.agents.push(a);
        }
        s
    }

    fn nomes(v: &[SalaArvore]) -> Vec<String> {
        v.iter()
            .map(|s| {
                let f = nomes(&s.filhos);
                if f.is_empty() { s.grupo.sala.id.clone() } else { format!("{}[{}]", s.grupo.sala.id, f.join(",")) }
            })
            .collect()
    }

    #[test]
    fn arvore_de_salas_por_pasta_na_ordem_das_vagas() {
        let snap = snap_com(
            &[("m2", "/p/Modelos2"), ("3d", "/p/Modelos/3D"), ("m", "/p/Modelos"), ("2d", "/p/Modelos/2D"), ("pecas", "/p/Modelos/3D/pecas"), ("casa", "/home/eu"), ("x", "/home/eu/x")],
            &[("a", "m", AgentStatus::Idle), ("b", "pecas", AgentStatus::Waiting), ("c", "2d", AgentStatus::Working), ("d", "2d", AgentStatus::Offline)],
        );
        let soltas = HashSet::new();
        let arv = arvore_de_salas(&snap, &Filtro::default(), Some("/home/eu"), &soltas);
        // Modelos2 é irmã (não aninha); a pasta pessoal não abriga
        assert_eq!(nomes(&arv), ["m2", "m[3d[pecas],2d]", "casa", "x"]);
        let m = &arv[1];
        assert_eq!(m.presentes_com_filhos(), 3, "a, b e c (o d está desligado)");
        assert!(m.alguem_esperando(), "o b, lá no 3D/peças, espera você");
        assert!(!arv[0].alguem_esperando());
        assert_eq!(maes_da_sala(&snap, "pecas", Some("/home/eu"), &soltas), ["3d", "m"]);
        assert_eq!(mae_pela_pasta(&snap, "3d", None).as_deref(), Some("m"));
        // a solta vai para o primeiro nível, com a filha dela dentro
        let soltas: HashSet<String> = ["3d".to_string()].into();
        assert_eq!(nomes(&arvore_de_salas(&snap, &Filtro::default(), Some("/home/eu"), &soltas)), ["m2", "3d[pecas]", "m[2d]", "casa", "x"]);
    }

    #[test]
    fn so_a_subpasta_do_mesmo_repositorio_fica_dentro_sem_ninguem_pedir() {
        // ~/Work (sem git) com dois repositórios e uma pasta solta dentro; o repositório "loja" com a subpasta "api" e um
        // repositório próprio dentro dele ("vendor/lib")
        let snap = snap_com(
            &[
                ("work", "/home/eu/Work"),
                ("loja", "/home/eu/Work/loja"),
                ("api", "/home/eu/Work/loja/api"),
                ("lib", "/home/eu/Work/loja/vendor/lib"),
                ("site", "/home/eu/Work/site"),
                ("docs", "/home/eu/Work/docs"),
            ],
            &[],
        );
        let raiz = |p: &str| -> Option<String> {
            ["/home/eu/Work/loja/vendor/lib", "/home/eu/Work/loja", "/home/eu/Work/site"].iter().find(|r| p == **r || p.starts_with(&format!("{r}/"))).map(|r| r.to_string())
        };
        let casa = Some("/home/eu");
        let nenhuma = HashSet::new();
        let ef = soltas_pela_pasta(&snap, casa, &nenhuma, &nenhuma, raiz);
        let mut v: Vec<&str> = ef.iter().map(String::as_str).collect();
        v.sort();
        // a api (subpasta do repositório da loja) fica; os repositórios e a pasta fora de um saem do ~/Work; a lib,
        // repositório próprio, sai da loja
        assert_eq!(v, ["docs", "lib", "loja", "site"]);
        assert_eq!(nomes(&arvore_de_salas(&snap, &Filtro::default(), casa, &ef)), ["work", "loja[api]", "lib", "site", "docs"]);
        // "Mostrar dentro de …" põe de volta; "Mostrar como projeto separado" tira até a do mesmo repositório
        let dentro: HashSet<String> = ["site".to_string()].into();
        let soltas: HashSet<String> = ["api".to_string()].into();
        let ef = soltas_pela_pasta(&snap, casa, &soltas, &dentro, raiz);
        assert_eq!(nomes(&arvore_de_salas(&snap, &Filtro::default(), casa, &ef)), ["work[site]", "loja", "api", "lib", "docs"]);
    }

    #[test]
    fn raiz_do_repositorio_para_na_pasta_pessoal() {
        let base = tempfile::tempdir().unwrap();
        let casa = base.path().join("eu");
        let repo = casa.join("Work").join("loja");
        std::fs::create_dir_all(repo.join("api")).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        // um repositório na pasta pessoal (os dotfiles) não conta
        std::fs::create_dir_all(casa.join(".git")).unwrap();
        let c = casa.to_string_lossy().to_string();
        let texto = |p: &std::path::Path| p.to_string_lossy().to_string();
        assert_eq!(raiz_do_repositorio(&texto(&repo.join("api")), Some(&c)), Some(texto(&repo)));
        assert_eq!(raiz_do_repositorio(&texto(&repo), Some(&c)), Some(texto(&repo)));
        assert_eq!(raiz_do_repositorio(&texto(&casa.join("Work")), Some(&c)), None);
        assert_eq!(raiz_do_repositorio(&c, Some(&c)), None);
    }

    #[test]
    fn busca_acha_subprojetos_com_o_caminho_da_mae() {
        let snap = snap_com(&[("m", "/p/Modelos"), ("3d", "/p/Modelos/3D"), ("2d", "/p/Modelos/2D"), ("o", "/p/Outro")], &[("a", "m", AgentStatus::Idle), ("b", "2d", AgentStatus::Idle)]);
        let busca = |q: &str| arvore_de_salas(&snap, &Filtro { consulta: q.into(), ..Default::default() }, None, &HashSet::new());
        // o 3D, sem sessão, se acha pelo nome; a lista fica plana, com o caminho
        let r = busca("3d");
        assert_eq!(nomes(&r), ["3d"]);
        assert_eq!(r[0].acima, ["Modelos"]);
        // a conversa do 2D
        let r = busca("conversa b");
        assert_eq!((nomes(&r), r[0].acima.clone()), (vec!["2d".to_string()], vec!["Modelos".to_string()]));
        // "modelos" bate com a pasta de todos de dentro
        assert_eq!(nomes(&busca("modelos")), ["m", "3d", "2d"]);
        assert!(busca("nada-disso").is_empty());
    }

    #[test]
    fn shell_em_primeiro_plano_so_conta_depois_de_10_s() {
        let job = ShellJob { id: "t".into(), label: "npm test".into(), command: None, started_at: 0, background: false, kind: ShellKind::Shell, output: None };
        assert!(shell_wait(AgentStatus::Working, std::slice::from_ref(&job), 0, 5_000).is_none());
        let w = shell_wait(AgentStatus::Working, std::slice::from_ref(&job), 0, 12_000).unwrap();
        assert!(w.foreground);
        assert_eq!(shell_line(&w, 12_000).time, "0:12");
    }
}
