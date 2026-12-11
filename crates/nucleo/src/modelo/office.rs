//! Modelo do escritório: agentes, salas, feed e avisos. Port de `server/model/office.ts`.
//!
//! O observador do Claude Code ([`crate::watcher::ClaudeWatcher`]) chama os métodos de mutação; quem desenha chama
//! [`Office::commit`] para obter o snapshot novo, o feed e os avisos pendentes.
//!
//! Fora deste port (ver o relatório): o demo, os pedidos de permissão, as mensagens pelo escritório, os efeitos do
//! GitHub nas salas, os terminais (ptys) e o editor de personagem. O relógio vem de fora (`set_now`), já que o TS
//! chamava `now()` a cada passo e aqui um ciclo inteiro usa o mesmo instante.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use super::apelidos::RoomAliases;
use super::guardados::{AgentesGuardados, Guardado, PREFIXO_GUARDADO, de_agente, id_guardado};
use super::nomes::{NameStore, NomesUsados, StoredCharacter, hash32, name_key};
use super::projetos::Projetos;
use super::salas::{SlotAllocator, normalize_cwd, room_display_names};
use super::salas_fixas::PinnedRoom;
use super::sessoes_de_fora::SessoesDeFora;
use super::titulos::TitulosProprios;
use crate::atividade::{ActivityDescription, MarkedDescription, SHELL_WAIT_TOOL, ShellOutcome, special};
use crate::tipos::{
    AccountInfo, Activity, ActivityKind, AgentInfo, AgentKind, AgentStats, AgentStatus, ExternoInfo, FeedItem, Ms, Notice, NoticeLevel, OfficeSnapshot, Provider,
    RoomInfo, ShellJob, ShellKind, SnapshotMeta, SourceInfo, TaskItem,
};

pub const OFFLINE_GRACE_MS: Ms = 20_000;
pub const DONE_GRACE_MS: Ms = 25_000;
pub const SLOT_COOLDOWN_MS: Ms = 30_000;
pub const NOTICE_DEDUPE_MS: Ms = 10_000;
/// Aviso "está esperando o shell": no máximo um a cada 10 min por agente.
pub const SHELL_NOTICE_DEDUPE_MS: Ms = 600_000;
const RECENT_LIMIT: usize = 30;
/// Atividades de cada agente que vão no snapshot (a linha do tempo longa vem de [`Office::detail`]).
pub const SNAPSHOT_RECENT: usize = 8;
const HISTORY_LIMIT: usize = 200;
const FEED_LIMIT: usize = 200;

/// Sessões de fora: `daqui` = agentes abertos por este app (sempre aparecem); `fora` = importadas, ignoradas e a
/// opção "mostrar todas".
#[derive(Debug, Default)]
pub struct Visibilidade {
    pub daqui: HashSet<String>,
    pub fora: SessoesDeFora,
}

/// O que o Office usa de fora (o `OfficeDeps` do TS, sem os recursos que ficaram para depois).
#[derive(Debug)]
pub struct OfficeDeps {
    pub names: NameStore,
    /// Nomes de sala escolhidos pelo usuário (e os padrões das salas fixas).
    pub apelidos: Option<RoomAliases>,
    pub version: String,
    pub started_at: Ms,
    /// Terminal ligado (meta.terminal; com ele, meta.casa).
    pub terminal: bool,
    /// Pasta pessoal (meta.casa, só com o terminal).
    pub casa: Option<String>,
    pub pinned_rooms: Vec<PinnedRoom>,
    pub guardados: Option<AgentesGuardados>,
    pub projetos: Option<Projetos>,
    pub titulos: Option<TitulosProprios>,
    /// Ausente = toda sessão aparece.
    pub visibilidade: Option<Visibilidade>,
    pub now: Ms,
}

impl OfficeDeps {
    /// Só o essencial, tudo em memória (testes).
    pub fn simples(now: Ms) -> Self {
        Self {
            names: NameStore::new(None),
            apelidos: None,
            version: "teste".into(),
            started_at: now,
            terminal: false,
            casa: None,
            pinned_rooms: Vec::new(),
            guardados: None,
            projetos: None,
            titulos: None,
            visibilidade: None,
            now,
        }
    }
}

/// O que o transcript sabe sobre o agente (aplicado de uma vez).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptSummary {
    pub title: Option<String>,
    pub tasks: Vec<TaskItem>,
    pub stats: AgentStats,
    pub model: Option<String>,
    pub git_branch: Option<String>,
    pub permission_mode: Option<String>,
    /// Primeiro evento conhecido (subagentes: o início real, depois de ler o começo do arquivo).
    pub first_at: Option<Ms>,
    pub last_at: Option<Ms>,
}

#[derive(Clone, Debug)]
pub struct MainInput {
    pub id: String,
    /// Ausente = Claude Code. Os subagentes herdam a do principal.
    pub provider: Option<Provider>,
    pub account: String,
    pub session_id: String,
    pub cwd: String,
    pub role: String,
    pub started_at: Ms,
    pub status: AgentStatus,
    pub waiting_for: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SubInput {
    pub id: String,
    pub parent_id: String,
    pub session_id: String,
    pub role: String,
    pub title: Option<String>,
    pub background: bool,
    pub started_at: Ms,
    /// Fork da conversa: fica na lista depois de responder.
    pub fork: bool,
}

/// O que terminou (para a atividade 'ShellDone' e o aviso).
#[derive(Clone, Debug)]
pub struct ShellDoneInput {
    /// Id do job: torna a atividade idempotente numa releitura.
    pub id: String,
    pub label: String,
    pub started_at: Ms,
    pub command: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CommitResult {
    pub changed: bool,
    pub feed: Vec<FeedItem>,
    pub notices: Vec<Notice>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentDetail {
    pub agent: AgentInfo,
    pub history: Vec<Activity>,
}

/// Opções de [`Office::add_activity`]: `feed: false` = só histórico; `filler` = só preenche o balão (nunca vai ao feed).
#[derive(Clone, Copy, Debug)]
pub struct Opcoes {
    pub feed: bool,
    pub filler: bool,
}

impl Default for Opcoes {
    fn default() -> Self {
        Self { feed: true, filler: false }
    }
}

/// Por que a sala não foi removida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoverSala {
    NaoExiste,
    TemAgentes,
}

#[derive(Clone, Debug)]
struct Sintetizada {
    id: String,
    prev: Option<Activity>,
}

#[derive(Clone, Debug)]
struct AgentRecord {
    info: AgentInfo,
    history: Vec<Activity>,
    remove_at: Option<Ms>,
    /// Início do turno atual (para "Concluiu em X").
    turn_start: Option<Ms>,
    /// "Concluiu" sintetizado pela mudança de status (substituído pelo do transcript, se vier).
    synth_done: Option<(String, Ms)>,
    /// "Precisa de você" sintetizado; ao sair da espera, a atividade anterior volta a ser a atual.
    synth_wait: Option<Sintetizada>,
    /// Balão "Esperando o shell" deste episódio do status 'shell' (e a atividade que ele cobriu).
    shell_wait: Option<Sintetizada>,
}

impl AgentRecord {
    fn new(info: AgentInfo) -> Self {
        Self { info, history: Vec::new(), remove_at: None, turn_start: None, synth_done: None, synth_wait: None, shell_wait: None }
    }
}

#[derive(Clone, Debug)]
struct Sala {
    path: String,
    created_at: Ms,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoticeKind {
    Arrive,
    Room,
    Wait,
    Deliver,
    Done,
    Leave,
    Shell,
    ShellDone,
    Character,
}

impl NoticeKind {
    fn nome(self) -> &'static str {
        match self {
            NoticeKind::Arrive => "arrive",
            NoticeKind::Room => "room",
            NoticeKind::Wait => "wait",
            NoticeKind::Deliver => "deliver",
            NoticeKind::Done => "done",
            NoticeKind::Leave => "leave",
            NoticeKind::Shell => "shell",
            NoticeKind::ShellDone => "shellDone",
            NoticeKind::Character => "character",
        }
    }
}

/// Atividade a partir de uma descrição (`{ id, at, ...desc }` no TS).
pub fn atividade(id: String, at: Ms, d: ActivityDescription) -> Activity {
    Activity { id, kind: d.kind, icon: d.icon.into(), text: d.text, detail: d.detail, tool: None, at, duration_ms: None, error: false, questions: d.questions }
}

/// Atividade de uma descrição marcada (`tool` e, quando houver, `error`).
pub fn atividade_marcada(id: String, at: Ms, d: MarkedDescription) -> Activity {
    let mut a = atividade(id, at, d.desc);
    a.tool = Some(d.tool.into());
    a.error = d.error;
    a
}

/// Pergunta ainda sem resposta (o balão dela já diz que o agente espera você).
fn is_open_question(a: Option<&Activity>) -> bool {
    a.is_some_and(|a| a.kind == ActivityKind::Ask && a.text != special::answered(None).text)
}

fn is_demo_id(id: &str) -> bool {
    id.starts_with("demo:")
}

fn by_start(a: &ShellJob, b: &ShellJob) -> std::cmp::Ordering {
    a.started_at.cmp(&b.started_at).then_with(|| crate::js::compara_como_locale(&a.id, &b.id))
}

/// A pasta da conversa (sem barra final).
fn rec_cwd(info: &AgentInfo) -> Option<String> {
    info.cwd.as_deref().map(normalize_cwd)
}

/// A sala dona do personagem da conversa: a da pasta dela, mesmo levada para outra sala (o personagem é do projeto).
fn casa_de(info: &AgentInfo) -> String {
    rec_cwd(info).unwrap_or_else(|| info.room_id.clone())
}

fn chave_sessao(account: &str, session_id: &str) -> String {
    format!("{account}\n{session_id}")
}

pub struct Office {
    agents: IndexMap<String, AgentRecord>,
    /// Demitidos: o processo não volta para a lista enquanto sai; a sessão não é guardada nem parada.
    demitidos_ids: HashSet<String>,
    demitidas_sessoes: HashSet<String>,
    /// Sessões com a conversa gravada pelo Claude Code (o transcript existe; ver [`Office::conversa_gravada`]). Só
    /// estas ficam guardadas: a que acaba antes da primeira mensagem não deixa conversa para continuar.
    com_conversa: HashSet<String>,
    rooms: IndexMap<String, Sala>,
    /// Salas fixas por id (cwd normalizado): nunca são desmontadas.
    pinned: IndexMap<String, PinnedRoom>,
    slots: SlotAllocator,
    room_names: HashMap<String, String>,
    feed: Vec<FeedItem>,
    pending_feed: Vec<FeedItem>,
    pending_notices: Vec<Notice>,
    notice_at: IndexMap<String, Ms>,
    rev: u64,
    dirty: bool,
    last: Option<OfficeSnapshot>,
    booting: bool,
    boot_depth: u32,
    boot_feed: Vec<FeedItem>,
    seq: u64,
    now: Ms,
    /// Contas (o `accounts(sessions)` do TS: `sessions` é preenchido no build).
    contas: Vec<AccountInfo>,
    sources: Vec<SourceInfo>,
    pub deps: OfficeDeps,
}

impl Office {
    pub fn new(deps: OfficeDeps) -> Self {
        let now = deps.now;
        let mut o = Self {
            agents: IndexMap::new(),
            demitidos_ids: HashSet::new(),
            demitidas_sessoes: HashSet::new(),
            com_conversa: HashSet::new(),
            rooms: IndexMap::new(),
            pinned: IndexMap::new(),
            slots: SlotAllocator::new(SLOT_COOLDOWN_MS),
            room_names: HashMap::new(),
            feed: Vec::new(),
            pending_feed: Vec::new(),
            pending_notices: Vec::new(),
            notice_at: IndexMap::new(),
            rev: 0,
            dirty: true,
            last: None,
            booting: false,
            boot_depth: 0,
            boot_feed: Vec::new(),
            seq: 0,
            now,
            contas: Vec::new(),
            sources: Vec::new(),
            deps,
        };
        o.set_now(now);
        // Salas fixas entram antes de qualquer sessão: ficam com as primeiras vagas, na ordem do arquivo.
        for r in o.deps.pinned_rooms.clone() {
            let id = normalize_cwd(&r.path);
            o.pinned.insert(id.clone(), r);
            o.rooms.insert(id.clone(), Sala { path: id, created_at: now });
        }
        // Salas com projetos também ficam (a pessoa abre a conversa nova pelo projeto, mesmo sem ninguém na sala).
        for id in o.deps.projetos.as_ref().map(|p| p.salas()).unwrap_or_default() {
            if !o.rooms.contains_key(&id) {
                o.rooms.insert(id.clone(), Sala { path: id, created_at: now });
            }
        }
        if !o.rooms.is_empty() {
            o.recompute_room_names();
        }
        o
    }

    /// O relógio deste ciclo (o `now()` do TS); repassado às lojas que marcam datas.
    pub fn set_now(&mut self, now: Ms) {
        self.now = now;
        self.deps.names.set_now(now);
        if let Some(p) = &mut self.deps.projetos {
            p.set_agora(now);
        }
        if let Some(v) = &mut self.deps.visibilidade {
            v.fora.set_agora(now);
        }
    }

    pub fn now(&self) -> Ms {
        self.now
    }

    /// Contas (sem a contagem de sessões, que sai do próprio escritório).
    pub fn set_contas(&mut self, contas: Vec<AccountInfo>) {
        if self.contas != contas {
            self.contas = contas;
            self.mark_dirty();
        }
    }

    /// As fontes (meta.sources). Como no TS, só entram no próximo snapshot que sair por outra mudança (o TS lia
    /// `sources()` ao montar o snapshot, e a contagem de sessões sozinha não o marcava como mudado).
    pub fn set_sources(&mut self, sources: Vec<SourceInfo>) {
        self.sources = sources;
    }

    fn account_name(&self, id: &str) -> Option<String> {
        self.contas.iter().find(|c| c.id == id).map(|c| c.name.clone())
    }

    /// A sala fica no escritório mesmo vazia: fixa ou com projetos.
    fn fica_vazia(&self, room_id: &str) -> bool {
        self.pinned.contains_key(room_id) || self.deps.projetos.as_ref().is_some_and(|p| !p.da_sala(room_id).is_empty())
    }

    /// Um projeto foi criado, mudado ou apagado: a sala vazia sem projetos sai; a lista é refeita.
    pub fn projetos_mudaram(&mut self, room_id: Option<&str>) {
        if let Some(room) = room_id
            && !self.rooms.contains_key(room)
            && self.deps.projetos.as_ref().is_some_and(|p| !p.da_sala(room).is_empty())
        {
            self.rooms.insert(room.to_string(), Sala { path: room.to_string(), created_at: self.now });
        }
        self.limpar_salas_vazias();
        self.recompute_room_names();
        self.mark_dirty();
    }

    /// A sala da pasta fica no escritório mesmo sem sessões (Adicionar sala, Fixar sala): a que já existe só passa a
    /// ser fixa; a nova entra na próxima vaga. Devolve o id da sala.
    pub fn fixar(&mut self, room: PinnedRoom) -> String {
        let id = normalize_cwd(&room.path);
        if !self.rooms.contains_key(&id) {
            self.rooms.insert(id.clone(), Sala { path: id.clone(), created_at: self.now });
        }
        if let (Some(n), Some(apelidos)) = (&room.name, &mut self.deps.apelidos) {
            apelidos.set_default(&id, n);
        }
        let path = self.rooms[&id].path.clone();
        self.pinned.insert(id.clone(), PinnedRoom { path, ..room });
        self.recompute_room_names();
        self.mark_dirty();
        id
    }

    /// Desafixar: a sala volta a sair quando não tiver sessões nem projetos (nada é apagado). false se não era fixa.
    pub fn desafixar(&mut self, room_id: &str) -> bool {
        if self.pinned.shift_remove(room_id).is_none() {
            return false;
        }
        self.limpar_salas_vazias();
        self.recompute_room_names();
        self.mark_dirty();
        true
    }

    fn limpar_salas_vazias(&mut self) {
        let occupied: HashSet<String> = self.agents.values().map(|r| r.info.room_id.clone()).collect();
        let ids: Vec<String> = self.rooms.keys().cloned().collect();
        for id in ids {
            if !occupied.contains(&id) && !self.fica_vazia(&id) {
                self.rooms.shift_remove(&id);
            }
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    // ---------------------------------------------------------------- boot

    /// Durante o boot: sem avisos; o feed é montado em ordem cronológica no final. Contado (várias fontes).
    pub fn begin_boot(&mut self) {
        self.boot_depth += 1;
        if self.boot_depth > 1 {
            return;
        }
        self.booting = true;
        self.boot_feed.clear();
    }

    pub fn end_boot(&mut self) {
        if self.boot_depth == 0 {
            return;
        }
        self.boot_depth -= 1;
        if self.boot_depth > 0 {
            return;
        }
        self.booting = false;
        // As sessões que estavam abertas já voltaram: as outras voltam paradas.
        for g in self.deps.guardados.as_ref().map(|g| g.all()).unwrap_or_default() {
            self.estacionar(&g);
        }
        let mut sorted: Vec<FeedItem> = std::mem::take(&mut self.boot_feed).into_iter().filter(|item| !self.oculto_id(&item.agent_id)).collect();
        sorted.sort_by_key(|i| i.activity.at);
        if sorted.len() > FEED_LIMIT {
            sorted.drain(..sorted.len() - FEED_LIMIT);
        }
        self.feed.extend(sorted);
        if self.feed.len() > FEED_LIMIT {
            self.feed.drain(..self.feed.len() - FEED_LIMIT);
        }
        // Quem já estava esperando por você ganha o balão "Precisa de você" (sem aviso, porque não é novidade).
        let esperando: Vec<String> = self
            .agents
            .values()
            .filter(|r| r.info.status == AgentStatus::Waiting && r.synth_wait.is_none() && !is_open_question(r.info.activity.as_ref()))
            .map(|r| r.info.id.clone())
            .collect();
        for id in esperando {
            let (prev, since, reason) = {
                let info = &self.agents[&id].info;
                (info.activity.clone(), info.status_since, info.waiting_for.clone())
            };
            self.seq += 1;
            let act = atividade(format!("{id}#wait:{}", self.seq), since, special::waiting(reason.as_deref()));
            let act_id = act.id.clone();
            self.add_activity(&id, act, true, Opcoes { feed: false, filler: false });
            if let Some(rec) = self.agents.get_mut(&id) {
                rec.synth_wait = Some(Sintetizada { id: act_id, prev });
            }
        }
        self.mark_dirty();
    }

    /// Alguma fonte ainda está bootando.
    pub fn is_booting(&self) -> bool {
        self.booting
    }

    // ---------------------------------------------------------------- consultas

    pub fn has(&self, id: &str) -> bool {
        self.agents.contains_key(id)
    }

    pub fn get(&self, id: &str) -> Option<&AgentInfo> {
        self.agents.get(id).map(|r| &r.info)
    }

    /// Agentes reais presentes (inclusive em período de graça).
    pub fn list(&self) -> Vec<&AgentInfo> {
        self.agents.values().map(|r| &r.info).collect()
    }

    /// Pasta do projeto da sala (cwd original, sem normalizar).
    pub fn room_path(&self, room_id: &str) -> Option<&str> {
        self.rooms.get(room_id).map(|r| r.path.as_str())
    }

    pub fn room_name(&self, room_id: &str) -> String {
        if let Some(n) = self.room_names.get(room_id) {
            return n.clone();
        }
        room_id.split(crate::js::SEPARADORES).rfind(|s| !s.is_empty()).unwrap_or(room_id).to_string()
    }

    /// O agente (com o nome exibido) e a linha do tempo longa.
    pub fn detail(&mut self, id: &str) -> Option<AgentDetail> {
        let rec = self.agents.get(id)?;
        let mut agent = rec.info.clone();
        let history = rec.history.clone();
        self.exibir(&mut agent);
        Some(AgentDetail { agent, history })
    }

    pub fn recent_feed(&self, n: usize) -> Vec<FeedItem> {
        self.feed[self.feed.len().saturating_sub(n)..].to_vec()
    }

    // ---------------------------------------------------------------- agentes principais

    pub fn add_main(&mut self, p: MainInput) {
        let now = self.now;
        if self.agents.contains_key(&p.id) {
            // Sessão que voltou durante o período de graça.
            self.agents[&p.id].remove_at = None;
            self.set_status(&p.id, p.status, p.waiting_for.as_deref());
            return;
        }
        // Demitido, ainda saindo: não volta.
        if self.demitidos_ids.contains(&p.id) {
            return;
        }
        // A sessão voltou: o agente parado dela dá lugar ao vivo, sem aviso de saída. O id dele sai também do que ficou
        // preso a ele (sala e projeto valem pela sessão): senão, parado de novo, o valor velho voltaria por cima.
        let parado = id_guardado(&p.account, &p.session_id);
        self.agents.shift_remove(&parado);
        if let Some(pj) = &mut self.deps.projetos {
            pj.soltar_agente(&parado);
        }
        self.demitidas_sessoes.remove(&chave_sessao(&p.account, &p.session_id));
        // A aparência segue a conversa (como o nome): retomada noutro processo, o personagem é o mesmo.
        let salvo_seed = self.deps.guardados.as_ref().and_then(|g| g.get(&p.account, &p.session_id)).map(|g| g.seed);
        let room_id = self.sala_da_conversa(&p.id, &p.account, &p.session_id, &p.cwd);
        self.ensure_room(&room_id, now);
        let chosen = self.room_character(&normalize_cwd(&p.cwd), &p.id, &p.session_id);
        let (name, look) = match &chosen {
            Some(c) => (c.name.clone(), c.look),
            None => {
                let used = self.taken_names(None, Some(&p.session_id));
                let person = self.deps.names.assign(&p.session_id, &used);
                (person.name, person.look)
            }
        };
        let mut info = AgentInfo {
            id: p.id.clone(),
            kind: AgentKind::Main,
            provider: p.provider.filter(|x| *x != Provider::Claude),
            parent_id: None,
            room_id: room_id.clone(),
            cwd: Some(p.cwd.clone()),
            name,
            personagem: None,
            nome_proprio: false,
            look,
            role: p.role.clone(),
            title: None,
            session_id: p.session_id.clone(),
            account: p.account.clone(),
            status: p.status,
            waiting_for: None,
            activity: None,
            recent: Vec::new(),
            tasks: Vec::new(),
            shells: Vec::new(),
            model: None,
            git_branch: None,
            permission_mode: None,
            started_at: p.started_at,
            last_event_at: p.started_at,
            status_since: now,
            stats: AgentStats::default(),
            seed: chosen.as_ref().map(|c| c.seed).or(salvo_seed).unwrap_or_else(|| hash32(&p.id)),
            parts: None,
            custom: false,
            background: false,
            fork: false,
            permission: None,
            guardado: false,
            project: None,
            can_message: false,
            outra_ia: None,
        };
        if let Some(c) = &chosen {
            info.custom = true;
            info.parts = c.parts.clone().map(serde_json::Value::Object);
        }
        if p.status == AgentStatus::Waiting {
            info.waiting_for = Some(p.waiting_for.clone().unwrap_or_else(|| tr!("responder no terminal").into()));
        }
        let mut rec = AgentRecord::new(info);
        if p.status == AgentStatus::Working {
            rec.turn_start = Some(now);
        }
        self.agents.insert(p.id.clone(), rec);
        let acc = self.account_name(&p.account);
        // sessão nova ainda não tem título: o aviso diz só onde ela começou
        let titulo = self.deps.titulos.as_ref().and_then(|t| t.get(&p.account, &p.session_id)).map(String::from).filter(|t| !t.is_empty());
        let room = self.room_name(&room_id);
        let conta = acc.map(|a| format!(" ({a})")).unwrap_or_default();
        let texto = match titulo {
            Some(t) => trf!("👋 {t} chegou em {room}{conta}", t, room, conta),
            None => trf!("👋 Sessão nova em {room}{conta}", room, conta),
        };
        self.notice(NoticeKind::Arrive, &p.id, NoticeLevel::Info, texto, Some(&room_id), None, None);
        self.mark_dirty();
    }

    /// Mesmo processo, sessão nova (/clear, /resume): o personagem continua, tarefas e números zeram.
    pub fn switch_session(&mut self, id: &str, session_id: &str) {
        let Some(rec) = self.agents.get(id) else { return };
        if rec.info.session_id == session_id {
            return;
        }
        let (custom, casa, old_session, name, look) = (rec.info.custom, casa_de(&rec.info), rec.info.session_id.clone(), rec.info.name.clone(), rec.info.look);
        let (account, atual, cwd) = (rec.info.account.clone(), rec.info.room_id.clone(), rec.info.cwd.clone());
        // Personagem do projeto: o nome escolhido não vira o nome sorteado da sessão nova, e a sessão nova vira a dona.
        if custom {
            let owner = self.deps.names.character(&casa).and_then(|c| c.owner);
            if owner.is_none() || owner.as_deref() == Some(old_session.as_str()) {
                self.deps.names.claim_character(&casa, session_id);
            }
        } else {
            self.deps.names.remember(session_id, &super::nomes::PersonName { name, look });
        }
        let info = &mut self.agents[id].info;
        info.session_id = session_id.to_string();
        info.tasks.clear();
        info.stats = AgentStats::default();
        info.title = None;
        self.seq += 1;
        let act = atividade(format!("{id}#clear:{}", self.seq), self.now, special::cleared());
        self.add_activity(id, act, true, Opcoes::default());
        // /resume de uma conversa levada para outra sala: ela aparece lá (depois de um /clear, a sala desta continua)
        let nova = self.sala_da_conversa(id, &account, session_id, cwd.as_deref().unwrap_or(&atual));
        if nova != atual {
            self.trocar_de_sala(id, &atual, &nova);
        }
        self.mark_dirty();
    }

    pub fn set_status(&mut self, id: &str, status: AgentStatus, waiting_for: Option<&str>) {
        let Some(rec) = self.agents.get(id) else { return };
        let prev = rec.info.status;
        let reason: Option<String> = (status == AgentStatus::Waiting).then(|| waiting_for.unwrap_or(tr!("responder no terminal")).to_string());
        if prev == status && rec.info.waiting_for == reason {
            return;
        }
        let now = self.now;
        let booting = self.booting;
        {
            let rec = &mut self.agents[id];
            if prev != status {
                rec.info.status = status;
                rec.info.status_since = now;
            }
            rec.info.waiting_for = reason.clone();
            if status == AgentStatus::Working && (matches!(prev, AgentStatus::Idle | AgentStatus::Shell) || rec.turn_start.is_none()) {
                rec.turn_start = Some(now);
            }
        }
        let room_id = self.agents[id].info.room_id.clone();
        let room = self.room_name(&room_id);
        let nome = self.nome_exibido(&self.agents[id].info);

        if status == AgentStatus::Shell && prev != AgentStatus::Shell {
            // Terminou o turno com shell(s) rodando: o balão e o aviso falam da espera, não de "concluiu".
            let label = self.shell_summary(id).0;
            let sufixo = label.map(|l| format!(": {l}")).unwrap_or_default();
            self.notice(NoticeKind::Shell, id, NoticeLevel::Info, trf!("⏳ {nome} está esperando o shell em {room}{sufixo}", nome, room, sufixo), Some(&room_id), None, Some(SHELL_NOTICE_DEDUPE_MS));
        }
        if prev == AgentStatus::Shell && status != AgentStatus::Shell {
            let rec = &mut self.agents[id];
            if let Some(sw) = rec.shell_wait.take()
                && rec.info.activity.as_ref().map(|a| &a.id) == Some(&sw.id)
                && let Some(p) = sw.prev
            {
                // Saiu da espera sem nada novo no transcript: volta a mostrar o que estava antes do balão sintetizado.
                rec.info.activity = Some(p);
            }
        }
        if status == AgentStatus::Waiting && prev != AgentStatus::Waiting {
            if !booting && !is_open_question(self.agents[id].info.activity.as_ref()) {
                let prev_activity = self.agents[id].info.activity.clone();
                self.seq += 1;
                let act = atividade(format!("{id}#wait:{}", self.seq), now, special::waiting(reason.as_deref()));
                let act_id = act.id.clone();
                self.add_activity(id, act, true, Opcoes::default());
                self.agents[id].synth_wait = Some(Sintetizada { id: act_id, prev: prev_activity });
            }
            let r = reason.clone().unwrap_or_default();
            self.notice(NoticeKind::Wait, id, NoticeLevel::Alert, trf!("✋ {nome} precisa de você em {room}: {r}", nome, room, r), Some(&room_id), None, None);
        }
        if prev == AgentStatus::Waiting && status != AgentStatus::Waiting {
            let rec = &mut self.agents[id];
            if let Some(sw) = rec.synth_wait.take()
                && rec.info.activity.as_ref().map(|a| &a.id) == Some(&sw.id)
                && let Some(p) = sw.prev
            {
                // Saiu da espera sem nada novo no transcript: volta a mostrar o que estava fazendo.
                rec.info.activity = Some(p);
            }
        }
        if prev == AgentStatus::Working && status == AgentStatus::Idle {
            let cur = self.agents[id].info.activity.clone();
            let interrupted = cur.as_ref().is_some_and(|c| c.kind == ActivityKind::Wait && c.text == special::interrupted().text);
            if !booting && cur.as_ref().map(|c| c.kind) != Some(ActivityKind::Done) && !interrupted {
                let turn_start = self.agents[id].turn_start;
                self.seq += 1;
                let dur = turn_start.map(|t| now - t).filter(|d| *d != 0);
                let mut act = atividade(format!("{id}#done:{}", self.seq), now, special::turn_done(dur.map(|d| d as f64)));
                if turn_start.is_some() {
                    act.duration_ms = turn_start.map(|t| now - t);
                }
                let act_id = act.id.clone();
                self.add_activity(id, act, true, Opcoes::default());
                self.agents[id].synth_done = Some((act_id, now));
            }
            self.notice(NoticeKind::Done, id, NoticeLevel::Success, trf!("✅ {nome} concluiu em {room}", nome, room), Some(&room_id), None, None);
        }
        self.mark_dirty();
    }

    /// Ocupado, mas o transcript não diz nada novo há um tempo: mostra algo coerente com "trabalhando".
    pub fn fill_working_activity(&mut self, id: &str) {
        let Some(rec) = self.agents.get(id) else { return };
        if rec.info.status != AgentStatus::Working {
            return;
        }
        let now = self.now;
        if let Some(cur) = &rec.info.activity
            && (cur.kind != ActivityKind::Done || now - cur.at < 15_000)
        {
            return;
        }
        // Parado num comando em primeiro plano (sem resultado ainda): está esperando o comando.
        if rec.info.shells.iter().any(|j| !j.background) {
            return;
        }
        let busy_subs = self.agents.values().any(|r| r.info.parent_id.as_deref() == Some(id) && r.info.status == AgentStatus::Working);
        let desc = if busy_subs { special::supervising() } else { special::think() };
        self.seq += 1;
        let act = atividade(format!("{id}#busy:{}", self.seq), now, desc);
        self.add_activity(id, act, true, Opcoes { feed: true, filler: true });
    }

    // ---------------------------------------------------------------- shells

    /// Shells que o agente está esperando (lista vazia = nenhum).
    pub fn set_shells(&mut self, id: &str, jobs: &[ShellJob]) {
        let Some(rec) = self.agents.get_mut(id) else { return };
        let info = &mut rec.info;
        let mut next: Vec<ShellJob> = if info.status == AgentStatus::Offline || (info.kind == AgentKind::Sub && info.status == AgentStatus::Done) { Vec::new() } else { jobs.to_vec() };
        next.sort_by(by_start);
        if info.shells == next {
            return;
        }
        info.shells = next;
        self.mark_dirty();
    }

    /// Status 'shell': o balão mostra "Esperando o shell: <rótulo>" — nunca o "Concluiu em …" do fim do turno.
    pub fn fill_shell_activity(&mut self, id: &str) {
        let Some(rec) = self.agents.get(id) else { return };
        if rec.info.status != AgentStatus::Shell {
            return;
        }
        let (label, count, detail) = self.shell_summary(id);
        let desc = special::waiting_shell(label.as_deref(), count, detail.as_deref());
        let rec = &self.agents[id];
        let cur = rec.info.activity.clone();
        let mine = cur.as_ref().is_some_and(|c| c.tool.as_deref() == Some(SHELL_WAIT_TOOL));
        if mine && cur.as_ref().is_some_and(|c| c.text == desc.desc.text) {
            return;
        }
        if let Some(c) = &cur
            && !mine
            && c.kind != ActivityKind::Done
            && c.at > rec.info.status_since
        {
            return;
        }
        let now = self.now;
        self.seq += 1;
        let act = atividade_marcada(format!("{id}#shell-wait:{}", self.seq), now.max(rec.info.status_since), desc);
        let first = rec.shell_wait.is_none();
        let prev = if mine { rec.shell_wait.as_ref().and_then(|s| s.prev.clone()) } else { cur };
        let act_id = act.id.clone();
        let filler = !first || self.booting;
        self.add_activity(id, act, true, Opcoes { feed: true, filler });
        if let Some(rec) = self.agents.get_mut(id) {
            rec.shell_wait = Some(Sintetizada { id: act_id, prev });
        }
    }

    /// Um shell em segundo plano terminou: atividade 'ShellDone' e aviso. `live: false` = releitura do passado.
    pub fn shell_done(&mut self, id: &str, job: &ShellDoneInput, outcome: ShellOutcome, at: Ms, live: bool, summary: Option<&str>) {
        if !self.agents.contains_key(id) {
            return;
        }
        let ms = (at - job.started_at).max(0);
        let detalhe = summary.map(String::from).or_else(|| job.command.clone());
        let mut act = atividade_marcada(format!("{id}#shell-done:{}", job.id), at, special::shell_done(Some(&job.label), outcome, Some(ms as f64), detalhe.as_deref()));
        if outcome == ShellOutcome::Ok {
            act.duration_ms = Some(ms);
        }
        self.add_activity(id, act, true, Opcoes { feed: live, filler: false });
        if !live || outcome == ShellOutcome::Killed {
            return;
        }
        let info = &self.agents[id].info;
        let room_id = info.room_id.clone();
        let room = self.room_name(&room_id);
        let nome = self.nome_exibido(info);
        let (texto, nivel) = if outcome == ShellOutcome::Ok {
            (trf!("✅ {nome}: shell terminou em {room} — {rotulo}", nome, room, rotulo = job.label), NoticeLevel::Success)
        } else {
            (trf!("❌ {nome}: shell falhou em {room} — {rotulo}", nome, room, rotulo = job.label), NoticeLevel::Warn)
        };
        let chave = format!("{id}|shellDone|{}", job.id);
        self.notice(NoticeKind::ShellDone, id, nivel, texto, Some(&room_id), Some(chave), None);
    }

    /// Rótulo do shell mais antigo (Bash antes de Monitor), quantos são e o detalhe (comando).
    fn shell_summary(&self, id: &str) -> (Option<String>, u32, Option<String>) {
        let Some(rec) = self.agents.get(id) else { return (None, 0, None) };
        let mut jobs: Vec<ShellJob> = rec.info.shells.clone();
        if jobs.is_empty() {
            // Sem shells próprios conhecidos: algum subagente pode ter disparado o comando.
            jobs = self.descendants(id).iter().flat_map(|d| self.agents[d].info.shells.clone()).filter(|j| j.background).collect();
            jobs.sort_by(by_start);
        }
        let shells: Vec<&ShellJob> = jobs.iter().filter(|j| j.kind == ShellKind::Shell && j.background).collect();
        let main = shells.first().copied().or_else(|| jobs.iter().find(|j| j.kind == ShellKind::Shell)).or_else(|| jobs.first());
        let Some(main) = main else { return (None, 0, None) };
        // "Esperando 2 shells": conta os Bash em segundo plano (monitores só se não houver nenhum).
        let count = if shells.is_empty() { jobs.len() } else { shells.len() } as u32;
        (Some(main.label.clone()), count, main.command.clone())
    }

    pub fn close_main(&mut self, id: &str) {
        let Some(rec) = self.agents.get_mut(id) else { return };
        if rec.info.status == AgentStatus::Offline {
            return;
        }
        let now = self.now;
        rec.info.status = AgentStatus::Offline;
        rec.info.status_since = now;
        rec.info.waiting_for = None;
        // Os shells morrem com a sessão.
        rec.info.shells.clear();
        rec.shell_wait = None;
        let remove_at = now + OFFLINE_GRACE_MS;
        rec.remove_at = Some(remove_at);
        // Subagentes ainda presentes saem junto.
        for sub in self.descendants(id) {
            let s = &mut self.agents[&sub];
            s.info.shells.clear();
            if s.info.status != AgentStatus::Done {
                s.info.status = AgentStatus::Done;
                s.info.status_since = now;
            }
            s.remove_at = Some(s.remove_at.unwrap_or(Ms::MAX).min(remove_at));
        }
        let info = &self.agents[id].info;
        let room_id = info.room_id.clone();
        let nome = self.nome_exibido(info);
        self.notice(NoticeKind::Leave, id, NoticeLevel::Info, trf!("🚪 {nome} encerrou a sessão", nome), Some(&room_id), None, None);
        self.mark_dirty();
    }

    // ---------------------------------------------------------------- subagentes

    pub fn add_sub(&mut self, p: SubInput) -> bool {
        let Some(parent) = self.agents.get(&p.parent_id) else { return false };
        let (room_id, cwd, account, provider) = (parent.info.room_id.clone(), parent.info.cwd.clone(), parent.info.account.clone(), parent.info.provider);
        if self.agents.contains_key(&p.id) {
            self.reactivate_sub(&p.id);
            return true;
        }
        let now = self.now;
        let used = self.taken_names(None, None);
        let person = self.deps.names.assign(&p.id, &used);
        let info = AgentInfo {
            id: p.id.clone(),
            kind: AgentKind::Sub,
            provider,
            parent_id: Some(p.parent_id.clone()),
            room_id,
            cwd,
            name: person.name,
            personagem: None,
            nome_proprio: false,
            look: person.look,
            role: p.role,
            title: p.title.filter(|t| !t.is_empty()),
            session_id: p.session_id,
            account,
            status: AgentStatus::Working,
            waiting_for: None,
            activity: None,
            recent: Vec::new(),
            tasks: Vec::new(),
            shells: Vec::new(),
            model: None,
            git_branch: None,
            permission_mode: None,
            started_at: p.started_at,
            last_event_at: p.started_at,
            status_since: now,
            stats: AgentStats::default(),
            seed: hash32(&p.id),
            parts: None,
            custom: false,
            background: p.background,
            fork: p.fork,
            permission: None,
            guardado: false,
            project: None,
            can_message: false,
            outra_ia: None,
        };
        let mut rec = AgentRecord::new(info);
        rec.turn_start = Some(now);
        self.agents.insert(p.id, rec);
        self.mark_dirty();
        true
    }

    pub fn complete_sub(&mut self, id: &str, notify: bool) {
        let Some(rec) = self.agents.get_mut(id) else { return };
        if rec.info.kind != AgentKind::Sub || matches!(rec.info.status, AgentStatus::Done | AgentStatus::Offline) {
            return;
        }
        let now = self.now;
        rec.info.status = AgentStatus::Done;
        rec.info.status_since = now;
        rec.info.shells.clear();
        // o fork fica na lista (pode receber outra mensagem); sai com a conversa principal
        if !rec.info.fork {
            rec.remove_at = Some(now + DONE_GRACE_MS);
        }
        if !self.booting && rec.info.activity.as_ref().map(|a| a.kind) != Some(ActivityKind::Done) {
            let ms = now - rec.info.started_at;
            self.seq += 1;
            let mut act = atividade(format!("{id}#done:{}", self.seq), now, special::turn_done(Some(ms as f64)));
            act.duration_ms = Some(ms);
            self.add_activity(id, act, true, Opcoes::default());
        }
        if notify {
            let info = &self.agents[id].info;
            let parent = info.parent_id.as_ref().and_then(|p| self.agents.get(p)).map(|r| self.nome_exibido(&r.info));
            let what = info.title.as_ref().map_or(tr!("o trabalho").to_string(), |t| format!("“{t}”"));
            let pai = parent.unwrap_or_else(|| tr!("o agente principal").into());
            let texto = trf!("📦 {nome} entregou {what} para {pai}", nome = self.nome_exibido(info), what, pai);
            let room_id = info.room_id.clone();
            self.notice(NoticeKind::Deliver, id, NoticeLevel::Success, texto, Some(&room_id), None, None);
        }
        self.mark_dirty();
    }

    /// Subagente concluído voltou a escrever (ex.: recebeu nova mensagem): volta ao trabalho.
    pub fn reactivate_sub(&mut self, id: &str) {
        let Some(rec) = self.agents.get(id) else { return };
        if rec.info.kind != AgentKind::Sub || rec.info.status != AgentStatus::Done {
            return;
        }
        let parent_ok = rec.info.parent_id.as_ref().and_then(|p| self.agents.get(p)).is_some_and(|p| p.info.status != AgentStatus::Offline);
        if !parent_ok {
            return;
        }
        let now = self.now;
        let rec = &mut self.agents[id];
        rec.info.status = AgentStatus::Working;
        rec.info.status_since = now;
        rec.remove_at = None;
        self.mark_dirty();
    }

    pub fn is_sub_done(&self, id: &str) -> bool {
        matches!(self.agents.get(id).map(|r| r.info.status), Some(AgentStatus::Done | AgentStatus::Offline))
    }

    // ---------------------------------------------------------------- dados do transcript

    pub fn apply_transcript(&mut self, id: &str, t: &TranscriptSummary) {
        let Some(rec) = self.agents.get_mut(id) else { return };
        let info = &mut rec.info;
        let mut changed = false;
        fn set<T: PartialEq + Clone>(campo: &mut T, v: &T, changed: &mut bool) {
            if campo != v {
                *campo = v.clone();
                *changed = true;
            }
        }
        if info.kind == AgentKind::Main {
            set(&mut info.title, &t.title, &mut changed);
        }
        set(&mut info.tasks, &t.tasks, &mut changed);
        set(&mut info.stats, &t.stats, &mut changed);
        set(&mut info.model, &t.model, &mut changed);
        set(&mut info.git_branch, &t.git_branch, &mut changed);
        set(&mut info.permission_mode, &t.permission_mode, &mut changed);
        if info.kind == AgentKind::Sub
            && let Some(f) = t.first_at
            && f < info.started_at
        {
            info.started_at = f;
            changed = true;
        }
        if let Some(l) = t.last_at
            && l > info.last_event_at
        {
            info.last_event_at = l;
            changed = true;
        }
        if changed {
            self.mark_dirty();
        }
    }

    /// Registra uma atividade. `feed: false` = só histórico (releitura do passado, não é novidade para o feed).
    pub fn add_activity(&mut self, id: &str, activity: Activity, current: bool, opts: Opcoes) {
        let booting = self.booting;
        let Some(rec) = self.agents.get_mut(id) else { return };
        // "Concluiu" vindo do transcript substitui o que sintetizamos pela mudança de status.
        if activity.kind == ActivityKind::Done
            && let Some((synth_id, synth_at)) = rec.synth_done.clone()
            && activity.at - synth_at < 60_000
        {
            let replaced = Activity { id: synth_id.clone(), ..activity };
            for a in rec.info.recent.iter_mut().chain(rec.history.iter_mut()) {
                if a.id == synth_id {
                    *a = replaced.clone();
                }
            }
            if rec.info.activity.as_ref().map(|a| &a.id) == Some(&synth_id) {
                rec.info.activity = Some(replaced);
            }
            rec.synth_done = None;
            self.mark_dirty();
            return;
        }
        // Releitura de um transcript regravado: não duplica o que já está no histórico.
        if rec.info.recent.iter().any(|a| a.id == activity.id) {
            return;
        }
        if activity.kind != ActivityKind::Done {
            rec.synth_done = None;
        }
        rec.info.recent.push(activity.clone());
        if rec.info.recent.len() > RECENT_LIMIT {
            rec.info.recent.drain(..rec.info.recent.len() - RECENT_LIMIT);
        }
        rec.history.push(activity.clone());
        if rec.history.len() > HISTORY_LIMIT {
            rec.history.drain(..rec.history.len() - HISTORY_LIMIT);
        }
        if current || rec.info.activity.is_none() {
            rec.info.activity = Some(activity.clone());
        }
        if activity.at > rec.info.last_event_at {
            rec.info.last_event_at = activity.at;
        }
        // Uma instrução nova começa um turno (base do "Concluiu em X").
        if activity.kind == ActivityKind::Prompt {
            rec.turn_start = Some(activity.at);
        }
        if !opts.filler {
            let info = &self.agents[id].info;
            let room_id = info.room_id.clone();
            let item = FeedItem {
                id: activity.id.clone(),
                agent_id: id.to_string(),
                room_id: room_id.clone(),
                agent_name: self.nome_exibido(info),
                room_name: self.room_name(&room_id),
                account: Some(info.account.clone()),
                activity,
            };
            if booting {
                self.boot_feed.push(item);
            } else if opts.feed && !self.oculto(info) {
                self.push_feed(vec![item]);
            }
        }
        self.mark_dirty();
    }

    /// Atividades anteriores à janela lida (do começo do transcript): entram só no histórico longo.
    pub fn merge_history(&mut self, id: &str, older: &[Activity]) {
        let Some(rec) = self.agents.get_mut(id) else { return };
        if older.is_empty() {
            return;
        }
        let seen: HashSet<&str> = rec.history.iter().map(|a| a.id.as_str()).collect();
        let add: Vec<Activity> = older.iter().filter(|a| !seen.contains(a.id.as_str())).cloned().collect();
        if add.is_empty() {
            return;
        }
        let mut all = add;
        all.append(&mut rec.history);
        all.sort_by_key(|a| a.at);
        if all.len() > HISTORY_LIMIT {
            all.drain(..all.len() - HISTORY_LIMIT);
        }
        rec.history = all;
    }

    // ---------------------------------------------------------------- relógio

    /// Remove quem já cumpriu o período de graça e guarda os principais vivos. Chamar a cada ciclo.
    pub fn tick(&mut self) {
        let now = self.now;
        self.guardar_vivos();
        let mut removed = false;
        // Conversa que continua noutro processo: o principal que saiu some na hora.
        let vivas: HashSet<String> = self
            .agents
            .values()
            .filter(|r| r.info.kind == AgentKind::Main && r.remove_at.is_none() && r.info.status != AgentStatus::Offline && !r.info.guardado)
            .map(|r| chave_sessao(&r.info.account, &r.info.session_id))
            .collect();
        let ids: Vec<String> = self.agents.keys().cloned().collect();
        let mut estacionar: Vec<Guardado> = Vec::new();
        for id in ids {
            let rec = &self.agents[&id];
            let continua = rec.info.kind == AgentKind::Main && rec.remove_at.is_some() && vivas.contains(&chave_sessao(&rec.info.account, &rec.info.session_id));
            if continua {
                let rec = self.agents.shift_remove(&id).expect("existe");
                self.soltar_id(&rec.info);
                removed = true;
                continue;
            }
            if rec.remove_at.is_some_and(|r| now >= r) {
                let rec = self.agents.shift_remove(&id).expect("existe");
                self.soltar_id(&rec.info);
                removed = true;
                // principal que saiu: fica parado na sala (se não foi removido nem voltou vivo)
                if rec.info.kind == AgentKind::Main
                    && let Some(g) = self.deps.guardados.as_ref().and_then(|g| g.get(&rec.info.account, &rec.info.session_id))
                {
                    estacionar.push(g.clone());
                }
            }
        }
        for g in estacionar {
            self.estacionar(&g);
        }
        if removed {
            self.limpar_salas_vazias();
            self.recompute_room_names();
            self.mark_dirty();
        }
    }

    // ---------------------------------------------------------------- agentes guardados

    /// O Claude Code gravou a conversa da sessão atual do agente (quem lê o `~/.claude` achou o transcript). Sem isto, o
    /// agente não é guardado: encerrado antes da primeira mensagem, ele sai da sala em vez de ficar parado.
    pub fn conversa_gravada(&mut self, id: &str) {
        if let Some(r) = self.agents.get(id) {
            self.com_conversa.insert(chave_sessao(&r.info.account, &r.info.session_id));
        }
    }

    /// Guarda os principais do Claude Code presentes que já têm conversa gravada (a loja só marca para gravar o que
    /// mudou; quem já estava guardado continua sendo atualizado).
    fn guardar_vivos(&mut self) {
        if self.deps.guardados.is_none() {
            return;
        }
        let mut novos = Vec::new();
        for r in self.agents.values() {
            let info = &r.info;
            if info.kind != AgentKind::Main || info.guardado || info.provider.is_some_and(|p| p != Provider::Claude) || info.outra_ia.is_some() {
                continue;
            }
            // sessão de fora não importada não fica parada na sala depois que acaba
            let chave = chave_sessao(&info.account, &info.session_id);
            if self.oculto(info) || self.demitidas_sessoes.contains(&chave) {
                continue;
            }
            let ja_guardado = self.deps.guardados.as_ref().is_some_and(|g| g.get(&info.account, &info.session_id).is_some());
            if !ja_guardado && !self.com_conversa.contains(&chave) {
                continue;
            }
            // a pasta da conversa (levada para outra sala, ela continua a mesma)
            let cwd = info.cwd.clone().unwrap_or_else(|| self.rooms.get(&info.room_id).map_or(info.room_id.clone(), |s| s.path.clone()));
            novos.push(de_agente(info, &cwd));
        }
        if let Some(g) = &mut self.deps.guardados {
            for x in novos {
                g.upsert(x);
            }
        }
    }

    /// O agente guardado entra parado na sala dele, se a sessão não estiver viva (aqui ou saindo).
    fn estacionar(&mut self, g: &Guardado) {
        if self.demitidas_sessoes.contains(&chave_sessao(&g.account, &g.session_id)) {
            return;
        }
        let id = id_guardado(&g.account, &g.session_id);
        if self.agents.contains_key(&id) {
            return;
        }
        if self.agents.values().any(|r| r.info.kind == AgentKind::Main && r.info.account == g.account && r.info.session_id == g.session_id) {
            return;
        }
        let room_id = match self.deps.projetos.as_ref().and_then(|p| p.sala_da_sessao(&g.account, &g.session_id)) {
            Some(levada) => levada,
            None => normalize_cwd(&g.cwd),
        };
        if !self.rooms.contains_key(&room_id) {
            let path = if room_id == normalize_cwd(&g.cwd) { g.cwd.clone() } else { room_id.clone() };
            self.rooms.insert(room_id.clone(), Sala { path, created_at: self.now });
            self.recompute_room_names();
        }
        let info = AgentInfo {
            id: id.clone(),
            kind: AgentKind::Main,
            provider: None,
            parent_id: None,
            room_id,
            cwd: Some(g.cwd.clone()),
            name: g.name.clone(),
            personagem: None,
            nome_proprio: false,
            look: g.look,
            role: g.role.clone(),
            title: g.title.clone(),
            session_id: g.session_id.clone(),
            account: g.account.clone(),
            status: AgentStatus::Offline,
            waiting_for: None,
            activity: Some(Activity {
                id: format!("{id}#parado"),
                kind: ActivityKind::Wait,
                icon: "💤".into(),
                text: tr!("Parado: clique para continuar a conversa").into(),
                detail: None,
                tool: None,
                at: g.last_event_at,
                duration_ms: None,
                error: false,
                questions: Vec::new(),
            }),
            recent: g.activity.clone().into_iter().collect(),
            tasks: g.tasks.clone(),
            shells: Vec::new(),
            model: g.model.clone(),
            git_branch: None,
            permission_mode: None,
            started_at: g.started_at,
            last_event_at: g.last_event_at,
            status_since: g.last_event_at,
            stats: g.stats.clone().unwrap_or_default(),
            seed: g.seed,
            parts: g.parts.clone(),
            custom: g.custom,
            background: false,
            fork: false,
            permission: None,
            guardado: true,
            project: None,
            can_message: false,
            outra_ia: None,
        };
        self.agents.insert(id, AgentRecord::new(info));
        self.mark_dirty();
    }

    /// Tira o agente do escritório e da lista dos guardados (Remover). Só para os parados ou saindo.
    pub fn forget(&mut self, id: &str) -> bool {
        let Some(rec) = self.agents.get(id) else { return false };
        if rec.info.kind != AgentKind::Main || (!rec.info.guardado && rec.info.status != AgentStatus::Offline) {
            return false;
        }
        let (account, session, room) = (rec.info.account.clone(), rec.info.session_id.clone(), rec.info.room_id.clone());
        if let Some(g) = &mut self.deps.guardados {
            g.remove(&account, &session);
        }
        if let Some(p) = &mut self.deps.projetos {
            p.esquecer_sala(id, &account, &session);
            p.soltar_agente(id);
        }
        self.agents.shift_remove(id);
        let occupied = self.agents.values().any(|r| r.info.room_id == room);
        if !occupied && !self.fica_vazia(&room) {
            self.rooms.shift_remove(&room);
        }
        self.recompute_room_names();
        self.mark_dirty();
        true
    }

    /// Demitir um agente vivo (a sessão já foi encerrada por quem chamou): sai agora, sem ficar parado nem guardado.
    /// Salva o personagem do projeto (a sala) a partir de um agente principal presente: nome, seed e peças. Erro com o
    /// motivo (nome em uso, agente não encontrado).
    pub fn set_character(&mut self, id: &str, name: &str, seed: u32, parts: Option<serde_json::Map<String, serde_json::Value>>) -> Result<(), String> {
        let Some(rec) = self.agents.get(id).filter(|r| r.info.kind == AgentKind::Main && r.remove_at.is_none()) else { return Err(tr!("agente não encontrado").into()) };
        let (room, casa, session, look) = (rec.info.room_id.clone(), casa_de(&rec.info), rec.info.session_id.clone(), rec.info.look);
        // quem está saindo conta aqui: ao reabrir dentro do período de graça, ele volta com o nome dele
        if let Some(c) = self.name_conflict(name, id, &casa, true) {
            return Err(c);
        }
        let parts = parts.filter(|p| !p.is_empty());
        // outro principal da sala que estava com o personagem continua com o nome atual, agora guardado como o da
        // sessão dele: depois de um reinício, cada sessão volta quem era
        let outros: Vec<(String, String, char)> = self
            .agents
            .values()
            .filter(|r| r.info.id != id && r.info.kind == AgentKind::Main && casa_de(&r.info) == casa && r.info.custom)
            .map(|r| (r.info.id.clone(), r.info.session_id.clone(), r.info.look))
            .collect();
        for (oid, osess, olook) in outros {
            let nome = self.agents[&oid].info.name.clone();
            self.deps.names.remember(&osess, &super::nomes::PersonName { name: nome, look: olook });
            if let Some(r) = self.agents.get_mut(&oid) {
                r.info.custom = false;
            }
        }
        self.deps.names.set_character(&casa, StoredCharacter { name: name.to_string(), look, seed, parts: parts.clone(), owner: Some(session), at: self.now });
        if let Some(rec) = self.agents.get_mut(id) {
            rec.info.name = name.to_string();
            rec.info.seed = seed;
            rec.info.parts = parts.map(serde_json::Value::Object);
            rec.info.custom = true;
        }
        let info = self.agents[id].info.clone();
        let texto = trf!("✏️ {nome} mudou de visual em {sala}", nome = self.nome_exibido(&info), sala = self.room_name(&room));
        self.notice(NoticeKind::Character, id, NoticeLevel::Info, texto, Some(&room), None, Some(0));
        self.mark_dirty();
        Ok(())
    }

    /// "Voltar ao sorteio": o agente volta ao nome da sessão e à seed do id; a sala só perde o personagem se ele for
    /// desta sessão.
    pub fn reset_character(&mut self, id: &str) -> bool {
        let Some(rec) = self.agents.get(id).filter(|r| r.info.kind == AgentKind::Main && r.remove_at.is_none()) else { return false };
        let (casa, session, custom) = (casa_de(&rec.info), rec.info.session_id.clone(), rec.info.custom);
        let dona = self.deps.names.character(&casa).and_then(|c| c.owner);
        if dona.is_none() || dona.as_deref() == Some(session.as_str()) {
            self.deps.names.clear_character(&casa);
        }
        if custom {
            let usados = self.taken_names(Some(id), None);
            let pessoa = self.deps.names.assign(&session, &usados);
            if let Some(rec) = self.agents.get_mut(id) {
                rec.info.name = pessoa.name;
                rec.info.look = pessoa.look;
                rec.info.seed = hash32(id);
                rec.info.parts = None;
                rec.info.custom = false;
            }
        }
        self.mark_dirty();
        true
    }

    pub fn dismiss(&mut self, id: &str) -> bool {
        let Some(rec) = self.agents.get(id) else { return false };
        if rec.info.kind != AgentKind::Main {
            return false;
        }
        if rec.info.guardado {
            return self.forget(id);
        }
        let (account, session, room) = (rec.info.account.clone(), rec.info.session_id.clone(), rec.info.room_id.clone());
        self.demitidos_ids.insert(id.to_string());
        self.demitidas_sessoes.insert(chave_sessao(&account, &session));
        if let Some(g) = &mut self.deps.guardados {
            g.remove(&account, &session);
        }
        if let Some(p) = &mut self.deps.projetos {
            p.esquecer_sala(id, &account, &session);
            p.soltar_agente(id);
        }
        for sub in self.descendants(id) {
            self.agents.shift_remove(&sub);
        }
        self.agents.shift_remove(id);
        let occupied = self.agents.values().any(|r| r.info.room_id == room);
        if !occupied && !self.fica_vazia(&room) {
            self.rooms.shift_remove(&room);
        }
        self.recompute_room_names();
        self.mark_dirty();
        true
    }

    /// Remover a sala: só sem agente vivo nela. Os parados são esquecidos, os projetos dela apagados e ela deixa de ser
    /// fixa (quem chama tira do arquivo das fixas).
    pub fn remover_sala(&mut self, room_id: &str) -> Result<(), RemoverSala> {
        if !self.rooms.contains_key(room_id) {
            return Err(RemoverSala::NaoExiste);
        }
        let principais: Vec<String> = self.agents.values().filter(|r| r.info.room_id == room_id && r.info.kind == AgentKind::Main).map(|r| r.info.id.clone()).collect();
        if principais.iter().any(|id| {
            let i = &self.agents[id].info;
            !i.guardado && i.status != AgentStatus::Offline
        }) {
            return Err(RemoverSala::TemAgentes);
        }
        for id in principais {
            let (account, session) = (self.agents[&id].info.account.clone(), self.agents[&id].info.session_id.clone());
            if let Some(g) = &mut self.deps.guardados {
                g.remove(&account, &session);
            }
            for sub in self.descendants(&id) {
                self.agents.shift_remove(&sub);
            }
            self.agents.shift_remove(&id);
        }
        if let Some(p) = &mut self.deps.projetos {
            for proj in p.da_sala(room_id) {
                p.apagar(&proj.id);
            }
            p.soltar_sala(room_id);
        }
        self.pinned.shift_remove(room_id);
        self.rooms.shift_remove(room_id);
        self.recompute_room_names();
        self.mark_dirty();
        Ok(())
    }

    /// É um agente guardado (parado).
    pub fn is_parked(&self, id: &str) -> bool {
        id.starts_with(PREFIXO_GUARDADO) && self.agents.get(id).is_some_and(|r| r.info.guardado)
    }

    /// Fecha uma revisão: o snapshot (novo, se algo mudou; ver [`Office::snapshot`]), o feed e os avisos pendentes.
    pub fn commit(&mut self) -> CommitResult {
        let feed = std::mem::take(&mut self.pending_feed);
        let notices = std::mem::take(&mut self.pending_notices);
        if !self.dirty && self.last.is_some() {
            return CommitResult { changed: false, feed, notices };
        }
        self.rev += 1;
        self.dirty = false;
        let snap = self.build();
        self.last = Some(snap);
        CommitResult { changed: true, feed, notices }
    }

    /// O último snapshot (vazio antes do primeiro commit).
    pub fn snapshot(&self) -> &OfficeSnapshot {
        static VAZIO: std::sync::LazyLock<OfficeSnapshot> = std::sync::LazyLock::new(OfficeSnapshot::default);
        self.last.as_ref().unwrap_or(&VAZIO)
    }

    // ---------------------------------------------------------------- nomes e sessões de fora

    /// Nome exibido: o escolhido no Escritório, o título da conversa ou, no subagente, a tarefa.
    pub fn nome_exibido(&self, info: &AgentInfo) -> String {
        if info.kind == AgentKind::Main {
            if let Some(t) = self.deps.titulos.as_ref().and_then(|t| t.get(&info.account, &info.session_id)) {
                return t.to_string();
            }
            let t = info.title.as_deref().map(crate::js::trim).unwrap_or("");
            return if t.is_empty() { tr!("Nova conversa").into() } else { t.to_string() };
        }
        let t = info.title.as_deref().map(crate::js::trim).unwrap_or("");
        // o papel guardado pode estar em português ("Agente principal"): traduzido na hora de mostrar
        if t.is_empty() { traducao::traduzir(&info.role).to_string() } else { t.to_string() }
    }

    /// O agente com o nome exibido no lugar do nome de personagem (que vai para `personagem`).
    fn exibir(&self, a: &mut AgentInfo) {
        a.personagem = Some(a.name.clone());
        a.name = self.nome_exibido(a);
        if a.kind == AgentKind::Main && self.deps.titulos.as_ref().is_some_and(|t| t.get(&a.account, &a.session_id).is_some()) {
            a.nome_proprio = true;
        }
    }

    /// Renomeia a conversa de um agente principal (vazio volta ao título automático). Ok ou o erro.
    pub fn renomear(&mut self, id: &str, titulo: &str) -> Result<(), String> {
        let rec = self.agents.get(id).filter(|r| r.info.kind == AgentKind::Main && !is_demo_id(id)).ok_or(tr!("agente não encontrado"))?;
        let (account, session) = (rec.info.account.clone(), rec.info.session_id.clone());
        let now = self.now;
        let t = self.deps.titulos.as_mut().ok_or(tr!("renomear está desligado"))?;
        t.set(&account, &session, titulo, now);
        self.mark_dirty();
        Ok(())
    }

    /// O principal de um agente (ele mesmo, ou o de cima de um subagente).
    fn principal_de<'a>(&'a self, info: &'a AgentInfo) -> Option<&'a AgentInfo> {
        let mut cur = Some(info);
        for _ in 0..10 {
            match cur {
                Some(c) if c.kind != AgentKind::Main => cur = c.parent_id.as_ref().and_then(|p| self.agents.get(p)).map(|r| &r.info),
                _ => break,
            }
        }
        cur.filter(|c| c.kind == AgentKind::Main)
    }

    /// Sessão aberta fora do Escritório e não importada: não aparece nem avisa (fica na lista à parte).
    fn oculto(&self, info: &AgentInfo) -> bool {
        let Some(v) = &self.deps.visibilidade else { return false };
        if v.fora.mostrar_todas() {
            return false;
        }
        let Some(main) = self.principal_de(info) else { return false };
        // a sessão de outra IA só existe aberta aqui
        if main.outra_ia.is_some() || main.guardado || is_demo_id(&main.id) || v.daqui.contains(&main.id) {
            return false;
        }
        !v.fora.importada(&main.account, &main.session_id)
    }

    /// O agente está escondido (sessão de fora não importada)?
    pub fn oculto_id(&self, id: &str) -> bool {
        self.agents.get(id).is_some_and(|r| self.oculto(&r.info))
    }

    /// Agentes abertos por este app (sempre aparecem).
    pub fn definir_daqui(&mut self, daqui: HashSet<String>) {
        if let Some(v) = &mut self.deps.visibilidade
            && v.daqui != daqui
        {
            v.daqui = daqui;
            self.mark_dirty();
        }
    }

    /// Importa uma sessão de fora: ela passa a aparecer (e vale para a mesma conversa).
    pub fn importar_externo(&mut self, id: &str) -> Result<(), String> {
        let rec = self.agents.get(id).filter(|r| r.info.kind == AgentKind::Main).ok_or(tr!("sessão não encontrada"))?;
        let (account, session) = (rec.info.account.clone(), rec.info.session_id.clone());
        let fora = self.deps.visibilidade.as_mut().map(|v| &mut v.fora).ok_or(tr!("sessão não encontrada"))?;
        fora.importar(&account, &session);
        self.mark_dirty();
        Ok(())
    }

    /// "Não importar": a sessão sai da contagem (continua na lista, para mudar de ideia).
    pub fn ignorar_externo(&mut self, id: &str) -> Result<(), String> {
        let rec = self.agents.get(id).filter(|r| r.info.kind == AgentKind::Main).ok_or(tr!("sessão não encontrada"))?;
        let (account, session) = (rec.info.account.clone(), rec.info.session_id.clone());
        let fora = self.deps.visibilidade.as_mut().map(|v| &mut v.fora).ok_or(tr!("sessão não encontrada"))?;
        fora.ignorar(&account, &session);
        self.mark_dirty();
        Ok(())
    }

    /// Mostrar todas as sessões de fora sozinhas (o jeito antigo) ou só as importadas.
    pub fn configurar_externos(&mut self, mostrar_todas: bool) {
        if let Some(v) = &mut self.deps.visibilidade {
            v.fora.set_mostrar_todas(mostrar_todas);
        }
        self.mark_dirty();
    }

    fn externo(&self, info: &AgentInfo) -> ExternoInfo {
        ExternoInfo {
            id: info.id.clone(),
            name: self.nome_exibido(info),
            account: info.account.clone(),
            provider: info.provider.filter(|p| *p != Provider::Claude),
            path: self.room_path(&info.room_id).unwrap_or(&info.room_id).to_string(),
            room_name: self.room_name(&info.room_id),
            status: info.status,
            status_since: info.status_since,
            started_at: info.started_at,
            waiting_for: info.waiting_for.clone(),
            activity: info.activity.as_ref().map(|a| a.text.clone()).filter(|t| !t.is_empty()),
            ignorada: self.deps.visibilidade.as_ref().is_some_and(|v| v.fora.ignorada(&info.account, &info.session_id)),
        }
    }

    // ---------------------------------------------------------------- internos

    fn build(&mut self) -> OfficeSnapshot {
        let now = self.now;
        let visiveis: Vec<String> = self.agents.values().filter(|r| !self.oculto(&r.info)).map(|r| r.info.id.clone()).collect();
        // sala só com sessões de fora escondidas não aparece (as fixas e as com projetos ficam)
        let ocupadas: HashSet<String> = visiveis.iter().map(|id| self.agents[id].info.room_id.clone()).collect();
        let entries: Vec<(String, Sala)> = self
            .rooms
            .iter()
            .filter(|(id, _)| ocupadas.contains(*id) || self.fica_vazia(id) || !self.agents.values().any(|r| &r.info.room_id == *id))
            .map(|(id, s)| (id.clone(), s.clone()))
            .collect();
        self.slots.sync(entries.iter().map(|(id, _)| id.as_str()), now);
        let mut rooms: Vec<RoomInfo> = entries
            .iter()
            .map(|(id, r)| {
                let pin = self.pinned.get(id);
                let projects = self.deps.projetos.as_ref().map(|p| p.da_sala(&r.path).iter().map(Projetos::info).collect()).unwrap_or_default();
                RoomInfo {
                    id: id.clone(),
                    name: self.room_name(id),
                    path: r.path.clone(),
                    slot: self.slots.slot_of(id).unwrap_or(0),
                    seed: hash32(id),
                    created_at: r.created_at,
                    pinned: pin.is_some(),
                    account: pin.and_then(|p| p.account.clone()),
                    projects,
                }
            })
            .collect();
        rooms.sort_by_key(|r| r.slot);
        let mut real: Vec<AgentInfo> = visiveis.iter().map(|id| self.agents[id].info.clone()).collect();
        // o nome exibido é o da conversa; o do personagem fica para o editor
        for a in &mut real {
            self.exibir(a);
        }
        // Projeto de cada conversa (só principais).
        if let Some(projetos) = &mut self.deps.projetos {
            let da_sala: HashMap<String, HashSet<String>> = rooms.iter().map(|r| (r.id.clone(), r.projects.iter().map(|p| p.id.clone()).collect())).collect();
            for a in &mut real {
                if a.kind != AgentKind::Main {
                    continue;
                }
                // a sala para onde foi levada passa do id do agente para a sessão (terminal novo, /clear)
                let _ = projetos.sala_do_agente(&a.id, &a.account, &a.session_id);
                if let Some(p) = projetos.do_agente(&a.id, &a.account, &a.session_id)
                    && da_sala.get(&a.room_id).is_some_and(|s| s.contains(&p))
                {
                    a.project = Some(p);
                }
            }
        }
        for a in &mut real {
            if a.recent.len() > SNAPSHOT_RECENT {
                a.recent.drain(..a.recent.len() - SNAPSHOT_RECENT);
            }
        }
        let mut sessions: HashMap<String, u32> = HashMap::new();
        for r in self.agents.values() {
            if r.info.kind == AgentKind::Main && r.info.status != AgentStatus::Offline {
                *sessions.entry(r.info.account.clone()).or_default() += 1;
            }
        }
        let accounts: Vec<AccountInfo> = self.contas.iter().map(|c| AccountInfo { sessions: sessions.get(&c.id).copied().unwrap_or(0), ..c.clone() }).collect();
        let vis = self.deps.visibilidade.as_ref();
        let externos: Vec<ExternoInfo> = match vis {
            Some(v) if !v.fora.mostrar_todas() => self
                .agents
                .values()
                .filter(|r| r.info.kind == AgentKind::Main && r.info.status != AgentStatus::Offline && self.oculto(&r.info))
                .map(|r| self.externo(&r.info))
                .collect(),
            _ => Vec::new(),
        };
        OfficeSnapshot {
            rev: self.rev,
            server_time: now,
            rooms,
            agents: real,
            ptys: Vec::new(),
            externos,
            accounts,
            meta: SnapshotMeta {
                sources: self.sources.clone(),
                started_at: self.deps.started_at,
                version: self.deps.version.clone(),
                terminal: self.deps.terminal,
                // a pasta pessoal: ~/ nos caminhos clicáveis da conversa (só com o terminal)
                casa: if self.deps.terminal { self.deps.casa.clone() } else { None },
                externos_mostrar_todas: vis.map(|v| v.fora.mostrar_todas()),
            },
        }
    }

    /// Nomes que o sorteio não pode dar: os de quem está no escritório (menos `except_id` e os principais da sessão
    /// `except_session`) e os escolhidos para as salas.
    fn taken_names(&self, except_id: Option<&str>, except_session: Option<&str>) -> NomesUsados {
        let mut used = NomesUsados::new();
        for r in self.agents.values() {
            if Some(r.info.id.as_str()) == except_id || (except_session.is_some_and(|s| !s.is_empty()) && r.info.kind == AgentKind::Main && Some(r.info.session_id.as_str()) == except_session) {
                continue;
            }
            used.add(&r.info.name);
        }
        for n in self.deps.names.reserved_names(None).keys() {
            used.add(n);
        }
        used
    }

    /// Personagem escolhido para a sala, se o nome dele estiver livre; quem o recebe vira a dona.
    fn room_character(&mut self, room_id: &str, id: &str, session_id: &str) -> Option<StoredCharacter> {
        let c = self.deps.names.character(room_id)?;
        if c.owner.as_deref().is_some_and(|o| o != session_id) && self.deps.names.get(session_id).is_some() {
            return None;
        }
        if self.name_conflict(&c.name, id, room_id, false).is_some() {
            return None;
        }
        self.deps.names.claim_character(room_id, session_id);
        Some(c)
    }

    /// Por que `name` não pode ser o personagem de `id` na sala `room_id` (None = pode).
    fn name_conflict(&self, name: &str, id: &str, room_id: &str, leaving: bool) -> Option<String> {
        let key = name_key(name);
        for r in self.agents.values() {
            if r.info.id == id || (r.remove_at.is_some() && !leaving) || name_key(&r.info.name) != key {
                continue;
            }
            return Some(trf!("{nome} já está no escritório em {sala}", nome = r.info.name, sala = self.room_name(&r.info.room_id)));
        }
        for (n, room) in self.deps.names.reserved_names(Some(room_id)) {
            if name_key(&n) == key {
                return Some(trf!("{nome} já é o personagem de {sala}", nome = n, sala = self.room_name(&room)));
            }
        }
        None
    }

    fn descendants(&self, id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut queue = std::collections::VecDeque::from([id.to_string()]);
        while let Some(cur) = queue.pop_front() {
            for r in self.agents.values() {
                if r.info.parent_id.as_deref() == Some(cur.as_str()) {
                    out.push(r.info.id.clone());
                    queue.push_back(r.info.id.clone());
                }
            }
        }
        out
    }

    /// A sala de uma conversa: a para onde a pessoa a levou ou, se não, a da pasta dela.
    fn sala_da_conversa(&mut self, id: &str, account: &str, session_id: &str, cwd: &str) -> String {
        self.deps.projetos.as_mut().and_then(|p| p.sala_do_agente(id, account, session_id)).unwrap_or_else(|| normalize_cwd(cwd))
    }

    /// Leva a conversa principal (e os subagentes dela) para outra sala. A pasta não muda: a conversa continua rodando
    /// e é retomada onde começou; ela só passa a aparecer na outra sala, fora de qualquer projeto. Voltar para a sala da
    /// própria pasta vale mesmo se ela não estiver mais no escritório (ela volta).
    pub fn mover_para_sala(&mut self, id: &str, sala: &str) -> Result<(), String> {
        let sala = normalize_cwd(sala);
        let Some(rec) = self.agents.get(id) else { return Err(tr!("agente não encontrado").into()) };
        if rec.info.kind != AgentKind::Main {
            return Err(tr!("só a conversa principal muda de projeto (os subagentes vão junto)").into());
        }
        let antiga = rec.info.room_id.clone();
        let casa = rec.info.cwd.as_deref().map(normalize_cwd).unwrap_or_else(|| antiga.clone());
        let (account, session) = (rec.info.account.clone(), rec.info.session_id.clone());
        if !self.rooms.contains_key(&sala) && sala != casa {
            return Err(tr!("projeto não encontrado").into());
        }
        if antiga == sala {
            return Ok(());
        }
        if let Some(p) = &mut self.deps.projetos {
            p.levar_para_sala(id, Some(&account), Some(&session), (sala != casa).then_some(sala.as_str()));
            // o projeto era da sala antiga
            p.atribuir(id, Some(&account), Some(&session), None)?;
        }
        let now = self.now;
        if sala == casa {
            let path = rec_cwd(&self.agents[id].info).unwrap_or_else(|| sala.clone());
            if !self.rooms.contains_key(&sala) {
                self.rooms.insert(sala.clone(), Sala { path, created_at: now });
            }
        }
        for sub in std::iter::once(id.to_string()).chain(self.descendants(id)) {
            if let Some(r) = self.agents.get_mut(&sub) {
                r.info.room_id = sala.clone();
            }
        }
        // a sala que ficou vazia sai (como quando o último agente vai embora)
        let ocupada = self.agents.values().any(|r| r.info.room_id == antiga);
        if !ocupada && !self.fica_vazia(&antiga) {
            self.rooms.shift_remove(&antiga);
        }
        self.recompute_room_names();
        self.mark_dirty();
        Ok(())
    }

    /// Põe a conversa (e os subagentes dela) noutra sala já decidida, criando a sala se precisar; a antiga, vazia, sai.
    fn trocar_de_sala(&mut self, id: &str, antiga: &str, nova: &str) {
        let now = self.now;
        self.ensure_room(nova, now);
        for sub in std::iter::once(id.to_string()).chain(self.descendants(id)) {
            if let Some(r) = self.agents.get_mut(&sub) {
                r.info.room_id = nova.to_string();
            }
        }
        let ocupada = self.agents.values().any(|r| r.info.room_id == antiga);
        if !ocupada && !self.fica_vazia(antiga) {
            self.rooms.shift_remove(antiga);
        }
        self.recompute_room_names();
    }

    /// O processo do agente saiu: a sala e o projeto presos ao id passam para a sessão (se ainda não passaram) e o id é
    /// esquecido. Um id que ficasse lá voltaria depois por cima da sessão (o mesmo id parado, ou um pid reaproveitado).
    fn soltar_id(&mut self, info: &AgentInfo) {
        if info.kind != AgentKind::Main {
            return;
        }
        if let Some(p) = &mut self.deps.projetos {
            let _ = p.sala_do_agente(&info.id, &info.account, &info.session_id);
            let _ = p.do_agente(&info.id, &info.account, &info.session_id);
            p.soltar_agente(&info.id);
        }
    }

    fn ensure_room(&mut self, room_id: &str, now: Ms) {
        if self.rooms.contains_key(room_id) {
            return;
        }
        self.rooms.insert(room_id.to_string(), Sala { path: room_id.to_string(), created_at: now });
        self.recompute_room_names();
        let texto = trf!("🏗️ Novo projeto: {sala}", sala = self.room_name(room_id));
        self.notice(NoticeKind::Room, room_id, NoticeLevel::Info, texto, Some(room_id), None, None);
    }

    fn recompute_room_names(&mut self) {
        let paths: IndexMap<String, String> = self.rooms.iter().map(|(id, r)| (id.clone(), r.path.clone())).collect();
        self.room_names = room_display_names(&paths);
        if let Some(apelidos) = &self.deps.apelidos {
            for (id, path) in &paths {
                if let Some(alias) = apelidos.get(path) {
                    self.room_names.insert(id.clone(), alias);
                }
            }
        }
    }

    /// Um nome de sala mudou (renomear): recalcula.
    pub fn refresh_room_names(&mut self) {
        self.recompute_room_names();
        self.mark_dirty();
    }

    fn push_feed(&mut self, items: Vec<FeedItem>) {
        self.pending_feed.extend(items.iter().cloned());
        self.feed.extend(items);
        if self.feed.len() > FEED_LIMIT {
            self.feed.drain(..self.feed.len() - FEED_LIMIT);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn notice(&mut self, kind: NoticeKind, key: &str, level: NoticeLevel, text: String, room_id: Option<&str>, dedupe_key: Option<String>, dedupe_ms: Option<Ms>) {
        if self.booting {
            return;
        }
        // sessão de fora não importada: nada de aviso
        if kind != NoticeKind::Room && self.oculto_id(key) {
            return;
        }
        let now = self.now;
        let k = dedupe_key.unwrap_or_else(|| format!("{key}|{}", kind.nome()));
        let window = dedupe_ms.unwrap_or(NOTICE_DEDUPE_MS);
        if let Some(last) = self.notice_at.get(&k)
            && now - last < window
        {
            return;
        }
        self.notice_at.insert(k, now);
        if self.notice_at.len() > 2_000 {
            // Só esquece o que já passou da janela mais longa (a do aviso de shell).
            let limite = NOTICE_DEDUPE_MS.max(SHELL_NOTICE_DEDUPE_MS);
            self.notice_at.retain(|_, t| now - *t <= limite);
        }
        self.seq += 1;
        self.pending_notices.push(Notice {
            id: format!("n-{}-{}", crate::js::base36(now), self.seq),
            level,
            text,
            agent_id: (kind != NoticeKind::Room).then(|| key.to_string()),
            room_id: room_id.map(String::from),
            at: now,
        });
    }
}

// as sessões de outras IAs (o ChatGPT, o Gemini, o Nemotron num terminal daqui) como agentes do outro time
mod outras_ias;
pub use outras_ias::{SessaoDeOutraIa, pecas_da_ia};

#[cfg(test)]
mod testes;
