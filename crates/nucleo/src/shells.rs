//! Shells que os agentes de uma sessão estão esperando: Bash em segundo plano (run_in_background, ou
//! mandado para o fundo no meio da execução), Bash em primeiro plano ainda sem resultado e Monitor.
//! Port de `server/sources/shells.ts`.
//!
//! Um rastreador por sessão (principal + subagentes): a notificação de término de um shell disparado
//! por um subagente pode chegar no transcript do principal, e vice-versa. Os jobs são indexados pelo
//! id do tool_use; o id da tarefa em segundo plano ("bo0ov3q3l") chega no tool_result.
//!
//! Término: `<task-notification>` (queue-operation 'enqueue', mensagem user ou anexo) casando task-id
//! ou tool-use-id; TaskStop/KillShell/KillBash com o id; fim de turno/interrupção (só os em primeiro
//! plano); /clear ou sessão encerrada (rastreador descartado); idade.

use std::collections::HashMap;
use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;

use crate::atividade::ShellOutcome;
use crate::js::{self, re};
use crate::tipos::{Ms, ShellJob, ShellKind};

/// Jobs mais velhos que isso são descartados (o processo certamente já morreu ou a notificação se perdeu).
pub const SHELL_MAX_AGE_MS: Ms = 24 * 3_600_000;
/// Registro "idle" + shell em segundo plano sem notificação há menos disso = status 'shell' (CLIs antigas).
pub const SHELL_FALLBACK_MAX_AGE_MS: Ms = 12 * 3_600_000;
/// Monitor: expira sozinho depois do timeout_ms (padrão 5 min, teto 1 h) + esta folga.
const MONITOR_DEFAULT_TIMEOUT_MS: f64 = 300_000.0;
const MONITOR_MAX_TIMEOUT_MS: f64 = 3_600_000.0;
const EXPIRY_GRACE_MS: f64 = 60_000.0;
/// Tolerância entre o relógio do transcript e o início do processo no registro.
const PROCESS_START_SLACK_MS: Ms = 2_000;
/// Ids já encerrados guardados (para não ressuscitar um job ao reler o transcript ou mesclar o começo do arquivo).
const MAX_ENDED: usize = 2_000;
/// Uma notificação repetida (fila -> mensagem) até este tempo depois do fim ainda é "do mesmo término".
const RECENT_END_MS: Ms = 120_000;
/// Teto dos lançamentos órfãos e dos términos informados guardados.
const MAX_LEMBRADOS: usize = 256;

/// Início de um Bash/Monitor visto no transcript.
#[derive(Clone, Debug, PartialEq)]
pub struct ShellStart {
    pub tool_use_id: String,
    pub label: String,
    pub command: Option<String>,
    /// run_in_background (Bash) ou Monitor.
    pub background: bool,
    pub kind: ShellKind,
    /// Epoch ms do tool_use.
    pub at: Ms,
    /// timeout_ms do Monitor (expiração).
    pub timeout_ms: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackedShell {
    pub owner: String,
    pub tool_use_id: String,
    pub task_id: Option<String>,
    pub label: String,
    pub command: Option<String>,
    pub background: bool,
    pub kind: ShellKind,
    /// Início mostrado (o lançamento real, quando o tool_result de um job em segundo plano chega).
    pub started_at: Ms,
    /// Quando o tool_use foi escrito (base do filtro "anterior ao processo atual").
    pub requested_at: Ms,
    pub timeout_ms: Option<f64>,
    /// Primeiro plano esperando aprovação: não aparece e o relógio dele não anda.
    pub held: bool,
    /// O arquivo da saída (em segundo plano).
    pub output: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShellFinish {
    pub job: TrackedShell,
    pub outcome: ShellOutcome,
    pub at: Ms,
    pub summary: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellRef {
    pub tool_use_id: Option<String>,
    pub task_id: Option<String>,
}

static OK: LazyLock<Regex> = LazyLock::new(|| re(r"^(completed?|success|succeeded|done|finished|exited)$", "i"));
static FAILED: LazyLock<Regex> = LazyLock::new(|| re(r"^(failed|failure|error|errored|timeout|timed[_ -]?out)$", "i"));
static KILLED: LazyLock<Regex> = LazyLock::new(|| re(r"^(killed|stopped|cancell?ed|aborted|interrupted|terminated)$", "i"));
static EXIT_CODE: LazyLock<Regex> = LazyLock::new(|| re(r"exit code (-?\d+)", "i"));
static RESUMO_MORTO: LazyLock<Regex> = LazyLock::new(|| re(r"\b(killed|stopped|interrupted|cancell?ed)\b", "i"));
static RESUMO_FALHOU: LazyLock<Regex> = LazyLock::new(|| re(r"\bfailed\b", "i"));

/// Resultado de uma notificação: None = não terminal (ex.: evento de um Monitor). Sem status,
/// um shell (Bash) só manda uma notificação — a do fim; um Monitor manda uma por evento.
pub fn notification_outcome(kind: ShellKind, status: Option<&str>, summary: Option<&str>) -> Option<ShellOutcome> {
    let s = status.map(js::trim).filter(|s| !s.is_empty());
    let summary = summary.filter(|s| !s.is_empty());
    let exit = summary.and_then(|x| EXIT_CODE.captures(x)).map(|c| c[1].to_string());
    let falhou_pela_saida = exit.as_deref().is_some_and(|e| e != "0");
    if let Some(s) = s {
        if OK.is_match(s) {
            return Some(if falhou_pela_saida { ShellOutcome::Failed } else { ShellOutcome::Ok });
        }
        if FAILED.is_match(s) {
            return Some(ShellOutcome::Failed);
        }
        if KILLED.is_match(s) {
            return Some(ShellOutcome::Killed);
        }
        return None;
    }
    if kind == ShellKind::Monitor {
        return None;
    }
    if summary.is_some_and(|x| RESUMO_MORTO.is_match(x)) {
        return Some(ShellOutcome::Killed);
    }
    if summary.is_some_and(|x| RESUMO_FALHOU.is_match(x)) {
        return Some(ShellOutcome::Failed);
    }
    Some(if falhou_pela_saida { ShellOutcome::Failed } else { ShellOutcome::Ok })
}

#[derive(Clone, Debug)]
struct OrphanLaunch {
    task_id: Option<String>,
    output: Option<String>,
    at: Ms,
}

#[derive(Debug, Default)]
pub struct ShellTracker {
    jobs: IndexMap<String, TrackedShell>,
    task_to_tool: HashMap<String, String>,
    /// tool_use id / task id já encerrados -> quando.
    ended: IndexMap<String, Ms>,
    /// Lançamentos cujo tool_use não está na janela lida (casados ao mesclar o começo do arquivo).
    orphan_launches: IndexMap<String, OrphanLaunch>,
    /// Ids de shells cujo término já foi informado (notificação/TaskStop) -> quando.
    reported: IndexMap<String, Ms>,
}

impl ShellTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn size(&self) -> usize {
        self.jobs.len()
    }

    /// Bash/Monitor chamado. Ignora o que já terminou (releitura do transcript).
    pub fn start(&mut self, owner: &str, s: &ShellStart) {
        if self.jobs.contains_key(&s.tool_use_id) || self.ended.contains_key(&s.tool_use_id) {
            return;
        }
        let job = TrackedShell {
            owner: owner.to_string(),
            tool_use_id: s.tool_use_id.clone(),
            task_id: None,
            label: s.label.clone(),
            command: s.command.clone().filter(|c| !c.is_empty()),
            background: s.background,
            kind: s.kind,
            started_at: s.at,
            requested_at: s.at,
            timeout_ms: s.timeout_ms,
            held: false,
            output: None,
        };
        self.jobs.insert(s.tool_use_id.clone(), job);
        if let Some(orphan) = self.orphan_launches.shift_remove(&s.tool_use_id) {
            self.launch(&s.tool_use_id, orphan.task_id, orphan.output, orphan.at);
        }
    }

    /// tool_result do Bash/Monitor. Com id de tarefa em segundo plano (ou se já era em segundo plano), o job
    /// passa a esperar a notificação; senão (primeiro plano terminou, erro, recusa) sai da lista.
    pub fn result(&mut self, tool_use_id: &str, task_id: Option<&str>, error: bool, at: Ms) {
        self.result_com_saida(tool_use_id, task_id, error, None, at);
    }

    /// Como `result`, com o arquivo da saída da tarefa em segundo plano.
    pub fn result_com_saida(&mut self, tool_use_id: &str, task_id: Option<&str>, error: bool, output: Option<&str>, at: Ms) {
        let task_id = task_id.filter(|t| !t.is_empty());
        let output = output.filter(|o| !o.is_empty()).map(String::from);
        let Some(job) = self.jobs.get(tool_use_id) else {
            if task_id.is_some() && !error && !self.ended.contains_key(tool_use_id) {
                self.orphan_launches.insert(tool_use_id.to_string(), OrphanLaunch { task_id: task_id.map(String::from), output, at });
                if self.orphan_launches.len() > MAX_LEMBRADOS {
                    self.orphan_launches.shift_remove_index(0);
                }
            }
            return;
        };
        if error || (!job.background && task_id.is_none()) {
            self.remove(tool_use_id, at);
            return;
        }
        self.launch(tool_use_id, task_id.map(String::from), output, at);
    }

    fn launch(&mut self, tool_use_id: &str, task_id: Option<String>, output: Option<String>, at: Ms) {
        if let Some(t) = &task_id
            && self.ended.contains_key(t)
        {
            self.remove(tool_use_id, at);
            return;
        }
        let Some(job) = self.jobs.get_mut(tool_use_id) else { return };
        // Pedido em segundo plano: começa de fato no lançamento (depois de uma eventual aprovação). Mandado
        // para o fundo no meio da execução (primeiro plano): continua contando desde o início.
        if job.background {
            job.started_at = job.started_at.max(at);
        }
        job.background = true;
        job.held = false;
        if output.is_some() {
            job.output = output;
        }
        if let Some(t) = task_id {
            job.task_id = Some(t.clone());
            self.task_to_tool.insert(t, tool_use_id.to_string());
        }
    }

    fn find(&self, r: &ShellRef) -> Option<String> {
        if let Some(id) = r.tool_use_id.as_deref().filter(|i| !i.is_empty())
            && self.jobs.contains_key(id)
        {
            return Some(id.to_string());
        }
        let task = r.task_id.as_deref().filter(|t| !t.is_empty())?;
        let tool = self.task_to_tool.get(task)?;
        self.jobs.contains_key(tool).then(|| tool.clone())
    }

    fn mark_ended(&mut self, id: Option<&str>, at: Ms) {
        let Some(id) = id.filter(|i| !i.is_empty()) else { return };
        self.ended.shift_remove(id);
        self.ended.insert(id.to_string(), at);
        if self.ended.len() > MAX_ENDED {
            self.ended.shift_remove_index(0);
        }
    }

    fn remove(&mut self, tool_use_id: &str, at: Ms) -> Option<TrackedShell> {
        let job = self.jobs.shift_remove(tool_use_id)?;
        if let Some(t) = &job.task_id {
            self.task_to_tool.remove(t);
        }
        self.mark_ended(Some(&job.tool_use_id), at);
        self.mark_ended(job.task_id.as_deref(), at);
        Some(job)
    }

    /// `<task-notification>`: devolve o término (uma vez só) de um job conhecido.
    pub fn notify(&mut self, r: &ShellRef, status: Option<&str>, summary: Option<&str>, at: Ms) -> Option<ShellFinish> {
        let Some(id) = self.find(r) else {
            // Desconhecido (subagente, ou o tool_use ficou antes da janela lida): lembra para não ressuscitar.
            if status.is_none_or(|s| s.is_empty() || OK.is_match(s) || FAILED.is_match(s) || KILLED.is_match(s)) {
                self.mark_ended(r.tool_use_id.as_deref(), at);
                self.mark_ended(r.task_id.as_deref(), at);
            }
            return None;
        };
        let outcome = notification_outcome(self.jobs[&id].kind, status, summary)?;
        let job = self.remove(&id, at)?;
        self.mark_reported(&job, at);
        Some(ShellFinish { job, outcome, at, summary: summary.filter(|s| !s.is_empty()).map(String::from) })
    }

    fn mark_reported(&mut self, job: &TrackedShell, at: Ms) {
        for id in [Some(&job.tool_use_id), job.task_id.as_ref()].into_iter().flatten() {
            if id.is_empty() {
                continue;
            }
            self.reported.insert(id.clone(), at);
            if self.reported.len() > MAX_LEMBRADOS {
                self.reported.shift_remove_index(0);
            }
        }
    }

    /// TaskStop/KillShell/KillBash aceito.
    pub fn stop(&mut self, task_id: &str, at: Ms) -> Option<ShellFinish> {
        let r = ShellRef { tool_use_id: Some(task_id.to_string()), task_id: Some(task_id.to_string()) };
        let Some(id) = self.find(&r) else {
            self.mark_ended(Some(task_id), at);
            return None;
        };
        let job = self.remove(&id, at)?;
        self.mark_reported(&job, at);
        Some(ShellFinish { job, outcome: ShellOutcome::Killed, at, summary: None })
    }

    /// Fim de turno ou interrupção: nenhum comando em primeiro plano continua rodando.
    pub fn end_foreground(&mut self, owner: Option<&str>, at: Ms) {
        let ids: Vec<String> =
            self.jobs.values().filter(|j| !j.background && owner.is_none_or(|o| j.owner == o)).map(|j| j.tool_use_id.clone()).collect();
        for id in ids {
            self.remove(&id, at);
        }
    }

    /// A sessão espera aprovação (registro 'waiting'): comandos em primeiro plano ainda não começaram —
    /// somem da lista e o relógio deles recomeça quando a espera acabar.
    pub fn hold_foreground(&mut self, waiting: bool, now: Ms) {
        for job in self.jobs.values_mut() {
            if job.background {
                continue;
            }
            if waiting {
                job.held = true;
                job.started_at = job.started_at.max(now);
            } else {
                job.held = false;
            }
        }
    }

    /// O término deste shell já foi informado há pouco (ex.: a fila avisou e agora a mesma notificação é
    /// entregue ao agente)? Só vale para shells rastreados (não para subagentes).
    pub fn reported_recently(&self, r: &ShellRef, at: Ms) -> bool {
        [r.tool_use_id.as_deref(), r.task_id.as_deref()]
            .into_iter()
            .flatten()
            .filter(|id| !id.is_empty())
            .any(|id| self.reported.get(id).is_some_and(|t| (at - t).abs() <= RECENT_END_MS))
    }

    /// Descarta o que não pode estar rodando: mais de 24 h, anterior ao processo atual do Claude Code
    /// (shells morrem com ele — ex.: sessão retomada) e monitores além do próprio timeout.
    pub fn prune(&mut self, now: Ms, process_start: Option<Ms>) -> bool {
        let ids: Vec<String> = self
            .jobs
            .values()
            .filter(|job| {
                let mut drop = now - job.requested_at > SHELL_MAX_AGE_MS;
                if process_start.is_some_and(|p| job.requested_at < p - PROCESS_START_SLACK_MS) {
                    drop = true;
                }
                if job.kind == ShellKind::Monitor {
                    let limit = job.timeout_ms.unwrap_or(MONITOR_DEFAULT_TIMEOUT_MS).min(MONITOR_MAX_TIMEOUT_MS);
                    if (now - job.started_at) as f64 > limit + EXPIRY_GRACE_MS {
                        drop = true;
                    }
                }
                drop
            })
            .map(|j| j.tool_use_id.clone())
            .collect();
        for id in &ids {
            self.remove(id, now);
        }
        !ids.is_empty()
    }

    /// Há Bash em segundo plano rodando (iniciado há menos de `max_age_ms`, padrão
    /// [`SHELL_FALLBACK_MAX_AGE_MS`])? Monitores não contam (como no Claude Code).
    pub fn has_background_shell(&self, now: Ms, max_age_ms: Option<Ms>) -> bool {
        let max = max_age_ms.unwrap_or(SHELL_FALLBACK_MAX_AGE_MS);
        self.jobs.values().any(|j| j.background && j.kind == ShellKind::Shell && now - j.started_at < max)
    }

    /// Jobs visíveis (sem os em primeiro plano aguardando aprovação), do mais antigo para o mais novo.
    pub fn list(&self) -> Vec<TrackedShell> {
        let mut out: Vec<TrackedShell> = self.jobs.values().filter(|j| !j.held).cloned().collect();
        out.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| js::compara_como_locale(&a.tool_use_id, &b.tool_use_id)));
        out
    }

    /// Jobs em segundo plano que ficaram abertos no começo do arquivo (lido depois da janela do fim): entram,
    /// a não ser que a janela já tenha mostrado o término deles.
    pub fn merge(&mut self, jobs: &[TrackedShell]) -> bool {
        let mut changed = false;
        for j in jobs {
            if !j.background
                || self.jobs.contains_key(&j.tool_use_id)
                || self.ended.contains_key(&j.tool_use_id)
                || j.task_id.as_ref().is_some_and(|t| !t.is_empty() && self.ended.contains_key(t))
            {
                continue;
            }
            self.jobs.insert(j.tool_use_id.clone(), j.clone());
            if let Some(orphan) = self.orphan_launches.shift_remove(&j.tool_use_id) {
                self.launch(&j.tool_use_id, orphan.task_id, orphan.output, orphan.at);
            } else if let Some(t) = j.task_id.as_ref().filter(|t| !t.is_empty()) {
                self.task_to_tool.insert(t.clone(), j.tool_use_id.clone());
            }
            changed = true;
        }
        changed
    }

    /// O agente `owner` tem shell em segundo plano rodando (um subagente que terminou o turno esperando por ele volta
    /// quando ele acabar).
    pub fn tem_em_segundo_plano(&self, owner: &str) -> bool {
        self.jobs.values().any(|j| j.background && j.owner == owner)
    }

    /// Jobs em segundo plano ainda abertos (para mesclar o começo do arquivo).
    pub fn open_background(&self) -> Vec<TrackedShell> {
        self.jobs.values().filter(|j| j.background).cloned().collect()
    }
}

/// ShellJob publicado (sem os campos internos).
pub fn to_shell_job(j: &TrackedShell) -> ShellJob {
    ShellJob {
        id: j.task_id.clone().unwrap_or_else(|| j.tool_use_id.clone()),
        label: j.label.clone(),
        command: j.command.clone().filter(|c| !c.is_empty()),
        started_at: j.started_at,
        background: j.background,
        kind: j.kind,
        output: j.output.clone(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn t0() -> Ms {
        js::data_para_ms("2026-10-07T08:50:00Z").unwrap()
    }

    fn bash(tool_use_id: &str, at: Ms) -> ShellStart {
        ShellStart {
            tool_use_id: tool_use_id.into(),
            label: "Rodar a suíte completa".into(),
            command: Some("vendor/bin/phpunit".into()),
            background: true,
            kind: ShellKind::Shell,
            at,
            timeout_ms: None,
        }
    }

    fn fg(tool_use_id: &str, at: Ms) -> ShellStart {
        ShellStart { background: false, ..bash(tool_use_id, at) }
    }

    fn task(id: &str) -> ShellRef {
        ShellRef { tool_use_id: None, task_id: Some(id.into()) }
    }

    fn ids(s: &ShellTracker) -> Vec<String> {
        s.list().into_iter().map(|j| j.tool_use_id).collect()
    }

    #[test]
    fn notification_outcome_status_do_claude_code_e_sem_ele_o_resumo() {
        use ShellOutcome::*;
        assert_eq!(notification_outcome(ShellKind::Shell, Some("completed"), Some("Background command \"x\" completed (exit code 0)")), Some(Ok));
        assert_eq!(notification_outcome(ShellKind::Shell, Some("completed"), Some("Background command \"x\" completed (exit code 2)")), Some(Failed));
        assert_eq!(notification_outcome(ShellKind::Shell, Some("failed"), None), Some(Failed));
        assert_eq!(notification_outcome(ShellKind::Shell, Some("killed"), None), Some(Killed));
        assert_eq!(notification_outcome(ShellKind::Shell, None, Some("Background command \"x\" failed with exit code 1")), Some(Failed));
        assert_eq!(notification_outcome(ShellKind::Shell, None, None), Some(Ok));
        // Monitor: cada evento é uma notificação; só um status terminal encerra.
        assert_eq!(notification_outcome(ShellKind::Monitor, None, Some("linha de log")), None);
        assert_eq!(notification_outcome(ShellKind::Monitor, Some("running"), None), None);
        assert_eq!(notification_outcome(ShellKind::Monitor, Some("completed"), None), Some(Ok));
    }

    #[test]
    fn segundo_plano_lancamento_troca_o_id_e_a_notificacao_encerra_uma_vez_so() {
        let t0 = t0();
        let mut s = ShellTracker::new();
        s.start("main", &bash("toolu_1", t0));
        assert_eq!(
            s.list().iter().map(to_shell_job).collect::<Vec<_>>(),
            [ShellJob {
                id: "toolu_1".into(),
                label: "Rodar a suíte completa".into(),
                command: Some("vendor/bin/phpunit".into()),
                started_at: t0,
                background: true,
                kind: ShellKind::Shell,
                output: None,
            }]
        );
        // O comando começa de fato no lançamento (depois de uma eventual aprovação); o arquivo da saída vem junto.
        s.result_com_saida("toolu_1", Some("bo0ov3q3l"), false, Some("/tmp/tasks/bo0ov3q3l.output"), t0 + 4_000);
        let j = to_shell_job(&s.list()[0]);
        assert_eq!((j.id.as_str(), j.started_at, j.output.as_deref()), ("bo0ov3q3l", t0 + 4_000, Some("/tmp/tasks/bo0ov3q3l.output")));
        assert!(s.has_background_shell(t0 + 60_000, None));
        let fin = s.notify(&task("bo0ov3q3l"), Some("completed"), Some("ok (exit code 0)"), t0 + 480_000).unwrap();
        assert_eq!((fin.outcome, fin.at, fin.job.owner.as_str(), fin.job.label.as_str()), (ShellOutcome::Ok, t0 + 480_000, "main", "Rodar a suíte completa"));
        assert!(s.list().is_empty());
        // A mesma notificação entregue de novo (fila -> mensagem) não encerra outra vez.
        let r = ShellRef { tool_use_id: Some("toolu_1".into()), task_id: Some("bo0ov3q3l".into()) };
        assert_eq!(s.notify(&r, Some("completed"), None, t0 + 481_000), None);
        assert!(s.reported_recently(&ShellRef { tool_use_id: Some("toolu_1".into()), task_id: None }, t0 + 481_000));
        // Releitura do transcript não ressuscita o job.
        s.start("main", &bash("toolu_1", t0));
        assert_eq!(s.size(), 0);
    }

    #[test]
    fn primeiro_plano_sai_no_resultado_mandado_para_o_fundo_vira_segundo_plano_sem_perder_o_inicio() {
        let t0 = t0();
        let mut s = ShellTracker::new();
        s.start("main", &fg("fg1", t0));
        s.start("main", &fg("fg2", t0 + 1_000));
        assert_eq!(
            s.list().into_iter().map(|j| (j.tool_use_id, j.background)).collect::<Vec<_>>(),
            [("fg1".to_string(), false), ("fg2".to_string(), false)]
        );
        assert!(!s.has_background_shell(t0 + 2_000, None));
        s.result("fg1", None, false, t0 + 30_000);
        s.result("fg2", Some("bmanual1"), false, t0 + 40_000);
        let jobs: Vec<ShellJob> = s.list().iter().map(to_shell_job).collect();
        assert_eq!(jobs.len(), 1);
        assert_eq!((jobs[0].id.as_str(), jobs[0].background, jobs[0].started_at), ("bmanual1", true, t0 + 1_000));
    }

    #[test]
    fn erro_no_tool_result_fim_de_turno_e_interrupcao_encerram_sem_notificacao() {
        let t0 = t0();
        let mut s = ShellTracker::new();
        s.start("main", &bash("b1", t0));
        s.result("b1", Some("bx"), true, t0 + 1);
        s.start("main", &fg("f1", t0));
        s.start("sub", &fg("f2", t0));
        s.end_foreground(Some("main"), t0 + 2);
        assert_eq!(ids(&s), ["f2"]);
    }

    #[test]
    fn taskstop_killshell_mata_pelo_id_da_tarefa() {
        let t0 = t0();
        let mut s = ShellTracker::new();
        s.start("main", &bash("b1", t0));
        s.result("b1", Some("bkill"), false, t0);
        let fin = s.stop("bkill", t0 + 9_000).unwrap();
        assert_eq!((fin.outcome, fin.job.tool_use_id.as_str()), (ShellOutcome::Killed, "b1"));
        assert_eq!(s.size(), 0);
        // A notificação "killed" que vem depois é ignorada.
        assert_eq!(s.notify(&task("bkill"), Some("killed"), None, t0 + 9_500), None);
    }

    #[test]
    fn descarta_o_que_nao_pode_estar_rodando() {
        let t0 = t0();
        let mut s = ShellTracker::new();
        s.start("main", &bash("velho", t0 - 60_000));
        s.start("main", &bash("novo", t0 + 1_000));
        s.start("main", &ShellStart { kind: ShellKind::Monitor, timeout_ms: Some(60_000.0), ..bash("mon", t0 + 1_000) });
        assert!(s.prune(t0 + 2_000, Some(t0)));
        assert_eq!(ids(&s), ["mon", "novo"]);
        s.prune(t0 + 1_000 + 60_000 + 61_000, None);
        assert_eq!(ids(&s), ["novo"]);
        s.prune(t0 + 1_000 + SHELL_MAX_AGE_MS + 1, None);
        assert_eq!(s.size(), 0);
    }

    #[test]
    fn aprovacao_pendente_esconde_o_comando_em_primeiro_plano_e_zera_o_relogio_dele() {
        let t0 = t0();
        let mut s = ShellTracker::new();
        s.start("main", &fg("f1", t0));
        s.hold_foreground(true, t0 + 60_000);
        assert!(s.list().is_empty());
        s.hold_foreground(false, t0 + 61_000);
        let j = &s.list()[0];
        assert_eq!((j.tool_use_id.as_str(), j.started_at), ("f1", t0 + 60_000));
    }

    #[test]
    fn mescla_o_comeco_do_arquivo_sem_ressuscitar_o_que_a_janela_ja_viu_terminar() {
        let t0 = t0();
        let mut s = ShellTracker::new();
        // Janela do fim: término de um shell cujo início ficou no começo do arquivo, e o lançamento de outro.
        s.notify(&ShellRef { tool_use_id: Some("antigo".into()), task_id: Some("bant".into()) }, Some("completed"), None, t0 + 10);
        s.result("rodando", Some("brod"), false, t0 + 5);
        let mut older = ShellTracker::new();
        older.start("main", &bash("antigo", t0));
        older.start("main", &bash("rodando", t0));
        older.start("main", &fg("fg", t0));
        assert!(s.merge(&older.open_background()));
        let jobs: Vec<ShellJob> = s.list().iter().map(to_shell_job).collect();
        assert_eq!(jobs.len(), 1);
        assert_eq!((jobs[0].id.as_str(), jobs[0].started_at), ("brod", t0 + 5));
        assert_eq!(s.notify(&task("brod"), Some("failed"), None, t0 + 20).map(|f| f.outcome), Some(ShellOutcome::Failed));
    }
}
