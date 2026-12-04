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

/// Divide os agentes da sala pelos projetos dela; sem projetos, uma seção só ("Sem projeto", sem cabeçalho).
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
        if filtrando && nos.is_empty() {
            continue;
        }
        grupos.push(GrupoSala { sala: sala.clone(), nos, agentes });
    }
    grupos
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

    #[test]
    fn shell_em_primeiro_plano_so_conta_depois_de_10_s() {
        let job = ShellJob { id: "t".into(), label: "npm test".into(), command: None, started_at: 0, background: false, kind: ShellKind::Shell };
        assert!(shell_wait(AgentStatus::Working, std::slice::from_ref(&job), 0, 5_000).is_none());
        let w = shell_wait(AgentStatus::Working, std::slice::from_ref(&job), 0, 12_000).unwrap();
        assert!(w.foreground);
        assert_eq!(shell_line(&w, 12_000).time, "0:12");
    }
}
