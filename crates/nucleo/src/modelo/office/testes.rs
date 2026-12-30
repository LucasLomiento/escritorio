//! Testes do Office: port de `server/model/model.test.ts` (parte do Office), `guardados.test.ts`, `projetos.test.ts`,
//! `visibilidade.test.ts` e `pinned-rooms.test.ts` (o que depende do demo, de permissões, de mensagens e do editor de
//! personagem ficou de fora, como esses recursos).

use super::*;
use crate::modelo::guardados::AgentesGuardados;
use crate::modelo::projetos::Projetos;
use crate::modelo::salas_fixas::PinnedRoom;
use crate::modelo::sessoes_de_fora::SessoesDeFora;
use crate::modelo::titulos::{TitulosProprios, limpar_titulo};
use crate::testes::PastaTemp;
use crate::tipos::{AccountInfo, UsageStatus};

const T: Ms = 1_000_000;

fn conta_c() -> AccountInfo {
    AccountInfo {
        id: "acc".into(),
        provider: None,
        short: "C".into(),
        name: "Conta C".into(),
        email: None,
        organization: None,
        plan: None,
        color: "#f08a3c".into(),
        config_dir: "/x".into(),
        sessions: 0,
        usage: None,
        usage_status: UsageStatus::Disabled,
    }
}

fn make_office() -> Office {
    let mut o = Office::new(OfficeDeps::simples(T));
    o.set_contas(vec![conta_c()]);
    o
}

fn advance(o: &mut Office, ms: Ms) {
    let n = o.now() + ms;
    o.set_now(n);
}

fn main_in(id: &str, account: &str, session: &str, cwd: &str, status: AgentStatus, now: Ms) -> MainInput {
    MainInput {
        id: id.into(),
        provider: None,
        account: account.into(),
        session_id: session.into(),
        cwd: cwd.into(),
        role: "Agente principal".into(),
        started_at: now,
        status,
        waiting_for: None,
    }
}

fn sub_in(id: &str, parent: &str, session: &str, role: &str, title: Option<&str>, background: bool, now: Ms) -> SubInput {
    SubInput { id: id.into(), parent_id: parent.into(), session_id: session.into(), role: role.into(), title: title.map(Into::into), background, started_at: now, fork: false }
}

fn act(id: &str, at: Ms, kind: ActivityKind) -> Activity {
    Activity { id: id.into(), kind, icon: "📖".into(), text: "Lendo x".into(), detail: None, tool: None, at, duration_ms: None, error: false, questions: Vec::new() }
}

fn textos(r: &CommitResult) -> Vec<String> {
    r.notices.iter().map(|n| n.text.clone()).collect()
}

fn job(id: &str, label: &str, command: Option<&str>, started_at: Ms, background: bool) -> ShellJob {
    ShellJob { id: id.into(), label: label.into(), command: command.map(Into::into), started_at, background, kind: ShellKind::Shell, output: None }
}

// ---------------------------------------------------------------- model.test.ts: Office

#[test]
fn avisos_com_dedupe_de_10_s_e_feed_em_lote() {
    let mut o = make_office();
    let now = o.now();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/loja/", AgentStatus::Working, now));
    o.add_activity("acc:1", act("a1", now, ActivityKind::Read), true, Opcoes::default());
    let r = o.commit();
    assert!(r.changed);
    // sem título ainda: o aviso diz só onde a sessão começou
    assert_eq!(textos(&r), ["🏗️ Novo projeto: loja", "👋 Sessão nova em loja (Conta C)"]);
    assert_eq!(r.feed.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["a1"]);
    assert_eq!(o.snapshot().accounts[0].sessions, 1);
    o.set_status("acc:1", AgentStatus::Waiting, Some("aprovar uma permissão"));
    o.set_status("acc:1", AgentStatus::Working, None);
    o.set_status("acc:1", AgentStatus::Waiting, Some("aprovar uma permissão"));
    let r = o.commit();
    assert_eq!(r.notices.iter().filter(|n| n.level == NoticeLevel::Alert).count(), 1);
    advance(&mut o, 11_000);
    o.set_status("acc:1", AgentStatus::Working, None);
    o.set_status("acc:1", AgentStatus::Waiting, Some("aprovar uma permissão"));
    assert_eq!(o.commit().notices.iter().filter(|n| n.level == NoticeLevel::Alert).count(), 1);
}

#[test]
fn feed_traz_a_conta_e_o_snapshot_leva_so_as_ultimas_atividades() {
    let mut o = make_office();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Working, T));
    for i in 0..20 {
        advance(&mut o, 1_000);
        let now = o.now();
        o.add_activity("acc:1", act(&format!("a{i}"), now, ActivityKind::Read), true, Opcoes::default());
    }
    let r = o.commit();
    assert!(r.feed.iter().all(|f| f.account.as_deref() == Some("acc")));
    let snap = &o.snapshot().agents[0];
    let esperado: Vec<String> = (20 - SNAPSHOT_RECENT..20).map(|i| format!("a{i}")).collect();
    assert_eq!(snap.recent.iter().map(|a| a.id.clone()).collect::<Vec<_>>(), esperado);
    assert_eq!(snap.activity.as_ref().map(|a| a.id.as_str()), Some("a19"));
    assert_eq!(o.detail("acc:1").unwrap().history.len(), 20);
    // Atividades antigas (começo do transcript) entram só no histórico, em ordem e sem duplicar.
    let now = o.now();
    o.merge_history("acc:1", &[act("velha-1", 10, ActivityKind::Read), act("velha-2", 20, ActivityKind::Read), act("a0", now, ActivityKind::Read)]);
    let h = o.detail("acc:1").unwrap().history;
    assert_eq!(h[..3].iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["velha-1", "velha-2", "a0"]);
    assert_eq!(h.len(), 22);
    assert!(o.commit().feed.is_empty());
}

#[test]
fn boot_com_o_agente_esperando_voce_balao_sem_aviso_nem_feed() {
    let mut o = make_office();
    o.begin_boot();
    o.add_main(MainInput { waiting_for: Some("responder uma pergunta".into()), ..main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Waiting, T) });
    o.add_activity("acc:1", Activity { kind: ActivityKind::Delegate, text: "Orquestrando um workflow".into(), ..act("w1", T, ActivityKind::Read) }, true, Opcoes::default());
    o.end_boot();
    let r = o.commit();
    let a = o.snapshot().agents[0].activity.clone().unwrap();
    assert_eq!((a.kind, a.text.as_str()), (ActivityKind::Wait, "Precisa de você: responder uma pergunta"));
    assert!(r.notices.is_empty());
    // O feed do boot vai para quem conectar (recent_feed), sem a espera sintetizada.
    assert_eq!(o.recent_feed(10).iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["w1"]);
    // Respondeu: volta a mostrar o que fazia.
    o.set_status("acc:1", AgentStatus::Working, None);
    assert_eq!(o.get("acc:1").unwrap().activity.as_ref().map(|a| a.id.as_str()), Some("w1"));
}

#[test]
fn boot_contado_o_escritorio_so_fica_pronto_quando_a_ultima_fonte_termina() {
    let mut o = make_office();
    assert!(!o.is_booting());
    o.begin_boot();
    o.begin_boot();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Working, T));
    o.add_activity("acc:1", act("a-late", T - 1_000, ActivityKind::Read), true, Opcoes::default());
    o.end_boot();
    assert!(o.is_booting());
    o.add_main(MainInput {
        provider: Some(Provider::Codex),
        waiting_for: Some("aprovar um comando".into()),
        ..main_in(".codex:t1", ".codex", "t1", "/p/a", AgentStatus::Waiting, T)
    });
    o.add_activity(".codex:t1", act("b-early", T - 5_000, ActivityKind::Read), true, Opcoes::default());
    let r = o.commit();
    assert!(r.notices.is_empty() && r.feed.is_empty());
    assert!(o.recent_feed(10).is_empty());
    o.end_boot();
    assert!(!o.is_booting());
    assert_eq!(o.recent_feed(10).iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["b-early", "a-late"]);
    let r = o.commit();
    assert!(r.notices.is_empty());
    let snap = o.snapshot();
    let codex = snap.agents.iter().find(|a| a.id == ".codex:t1").unwrap();
    assert_eq!(codex.activity.as_ref().map(|a| a.kind), Some(ActivityKind::Wait));
    assert_eq!(codex.provider, Some(Provider::Codex));
    assert_eq!(snap.agents.iter().find(|a| a.id == "acc:1").unwrap().provider, None);
    // end_boot a mais é ignorado.
    o.end_boot();
    o.begin_boot();
    assert!(o.is_booting());
    o.end_boot();
    assert!(!o.is_booting());
    advance(&mut o, 1_000);
    o.set_status("acc:1", AgentStatus::Waiting, Some("aprovar uma permissão"));
    assert!(!o.commit().notices.is_empty());
}

#[test]
fn subagente_herda_a_ferramenta_do_principal() {
    let mut o = make_office();
    o.add_main(MainInput { provider: Some(Provider::Codex), ..main_in(".codex:t1", ".codex", "t1", "/p/a", AgentStatus::Working, T) });
    assert!(o.add_sub(sub_in(".codex:t2", ".codex:t1", "t2", "worker", None, false, T)));
    let s = o.get(".codex:t2").unwrap();
    assert_eq!((s.provider, s.account.as_str(), s.parent_id.as_deref()), (Some(Provider::Codex), ".codex", Some(".codex:t1")));
    o.add_main(MainInput { provider: Some(Provider::Claude), ..main_in("acc:9", "acc", "s9", "/p/a", AgentStatus::Working, T) });
    assert_eq!(o.get("acc:9").unwrap().provider, None);
}

#[test]
fn rev_so_muda_quando_algo_mudou() {
    let mut o = make_office();
    o.commit();
    let rev = o.snapshot().rev;
    assert!(!o.commit().changed);
    assert_eq!(o.snapshot().rev, rev);
}

#[test]
fn concluiu_do_transcript_substitui_o_sintetizado() {
    let mut o = make_office();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Working, T));
    o.add_activity("acc:1", act("a1", T, ActivityKind::Read), true, Opcoes::default());
    advance(&mut o, 30_000);
    o.set_status("acc:1", AgentStatus::Idle, None);
    let synth = o.get("acc:1").unwrap().activity.clone().unwrap();
    assert_eq!((synth.kind, synth.duration_ms), (ActivityKind::Done, Some(30_000)));
    let now = o.now();
    o.add_activity("acc:1", Activity { text: "Concluiu em 29s".into(), duration_ms: Some(29_000), ..act("real", now, ActivityKind::Done) }, true, Opcoes::default());
    let a = o.get("acc:1").unwrap();
    assert_eq!((a.activity.as_ref().unwrap().id.as_str(), a.activity.as_ref().unwrap().text.as_str()), (synth.id.as_str(), "Concluiu em 29s"));
    assert_eq!(a.recent.iter().filter(|x| x.kind == ActivityKind::Done).count(), 1);
}

#[test]
fn ocupado_com_concluiu_antigo_mostra_que_acompanha_os_subagentes() {
    let mut o = make_office();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Working, T));
    o.add_activity("acc:1", Activity { text: "Concluiu em 3s".into(), ..act("fim", T, ActivityKind::Done) }, true, Opcoes::default());
    o.commit();
    o.fill_working_activity("acc:1");
    assert_eq!(o.get("acc:1").unwrap().activity.as_ref().unwrap().id, "fim");
    advance(&mut o, 20_000);
    let now = o.now();
    o.add_sub(sub_in("s1:x", "acc:1", "s1", "Workflow", None, false, now));
    o.fill_working_activity("acc:1");
    let a = o.get("acc:1").unwrap().activity.clone().unwrap();
    assert_eq!((a.kind, a.text.as_str()), (ActivityKind::Delegate, "Acompanhando os subagentes"));
    assert!(o.commit().feed.is_empty());
}

#[test]
fn comando_em_primeiro_plano_pendente_nao_vira_pensando() {
    let mut o = make_office();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Working, T));
    o.add_activity("acc:1", Activity { text: "Concluiu em 3s".into(), ..act("fim", T, ActivityKind::Done) }, true, Opcoes::default());
    o.set_shells("acc:1", &[job("fg", "Instalar as dependências", None, T, false)]);
    advance(&mut o, 20_000);
    o.fill_working_activity("acc:1");
    assert_eq!(o.get("acc:1").unwrap().activity.as_ref().unwrap().id, "fim");
    o.set_shells("acc:1", &[]);
    assert!(o.get("acc:1").unwrap().shells.is_empty());
    o.fill_working_activity("acc:1");
    assert_eq!(o.get("acc:1").unwrap().activity.as_ref().unwrap().text, "Pensando…");
}

#[test]
fn status_shell_balao_aviso_no_maximo_a_cada_10_min_e_shell_done_com_aviso() {
    let mut o = make_office();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/loja", AgentStatus::Working, T));
    let name = o.nome_exibido(o.get("acc:1").unwrap());
    o.commit();
    let j = job("b1", "Build de produção", Some("npm run build"), T, true);
    o.set_shells("acc:1", &[j.clone(), ShellJob { id: "b2".into(), label: "Migração".into(), started_at: T + 5, ..j.clone() }]);
    advance(&mut o, 1_000);
    o.set_status("acc:1", AgentStatus::Shell, None);
    o.fill_shell_activity("acc:1");
    let a = o.get("acc:1").unwrap().activity.clone().unwrap();
    assert_eq!((a.text.as_str(), a.detail.as_deref(), a.tool.as_deref()), ("Esperando 2 shells: Build de produção", Some("npm run build"), Some("ShellWait")));
    // O "Concluiu" do transcript chega depois: o balão continua na espera.
    advance(&mut o, 500);
    let now = o.now();
    o.add_activity("acc:1", Activity { text: "Concluiu em 3s".into(), ..act("fim", now, ActivityKind::Done) }, true, Opcoes::default());
    o.fill_shell_activity("acc:1");
    assert_eq!(o.get("acc:1").unwrap().activity.as_ref().unwrap().tool.as_deref(), Some("ShellWait"));
    let r = o.commit();
    assert_eq!(textos(&r), [format!("⏳ {name} está esperando o shell em loja: Build de produção")]);
    assert_eq!(r.feed.iter().map(|f| f.activity.text.as_str()).collect::<Vec<_>>(), ["Esperando 2 shells: Build de produção", "Concluiu em 3s"]);
    // Volta a trabalhar e a esperar dentro de 10 min: sem aviso repetido.
    o.set_status("acc:1", AgentStatus::Working, None);
    advance(&mut o, 60_000);
    o.set_status("acc:1", AgentStatus::Shell, None);
    assert!(o.commit().notices.is_empty());
    // Fim de um dos shells.
    let entrada = ShellDoneInput { id: "b1".into(), label: "Build de produção".into(), started_at: T, command: Some("npm run build".into()) };
    let fim = o.now() + 1_000;
    o.shell_done("acc:1", &entrada, ShellOutcome::Ok, fim, true, None);
    let r = o.commit();
    let a = o.snapshot().agents[0].activity.clone().unwrap();
    assert_eq!((a.tool.as_deref(), a.text.as_str()), (Some("ShellDone"), "Shell terminou: Build de produção (1min 3s)"));
    assert_eq!(r.notices.iter().map(|n| (n.level, n.text.clone())).collect::<Vec<_>>(), [(NoticeLevel::Success, format!("✅ {name}: shell terminou em loja — Build de produção"))]);
    // Releitura não duplica; outro shell no mesmo segundo ainda avisa.
    o.shell_done("acc:1", &entrada, ShellOutcome::Ok, fim, true, None);
    o.shell_done("acc:1", &ShellDoneInput { id: "b2".into(), label: "Migração".into(), ..entrada.clone() }, ShellOutcome::Failed, fim, true, None);
    let r = o.commit();
    assert_eq!(r.notices.iter().map(|n| (n.level, n.text.clone())).collect::<Vec<_>>(), [(NoticeLevel::Warn, format!("❌ {name}: shell falhou em loja — Migração"))]);
    assert_eq!(o.detail("acc:1").unwrap().history.iter().filter(|a| a.tool.as_deref() == Some("ShellDone")).count(), 2);
}

#[test]
fn subagente_concluir_ou_fechar_a_sessao_limpa_os_shells() {
    let mut o = make_office();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Working, T));
    o.add_sub(sub_in("s1:x", "acc:1", "s1", "Explore", None, false, T));
    let j = job("fg", "x", None, T, false);
    o.set_shells("acc:1", std::slice::from_ref(&j));
    o.set_shells("s1:x", std::slice::from_ref(&j));
    o.complete_sub("s1:x", true);
    assert!(o.get("s1:x").unwrap().shells.is_empty());
    o.set_shells("s1:x", std::slice::from_ref(&j));
    assert!(o.get("s1:x").unwrap().shells.is_empty());
    o.close_main("acc:1");
    assert!(o.get("acc:1").unwrap().shells.is_empty());
}

#[test]
fn principal_que_saiu_com_a_conversa_continuando_noutro_processo_some_na_hora() {
    let mut o = make_office();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Working, T));
    o.close_main("acc:1");
    o.tick();
    assert!(o.get("acc:1").is_some());
    o.add_main(main_in("acc:2", "acc", "s1", "/p/a", AgentStatus::Idle, T));
    o.tick();
    assert!(o.get("acc:1").is_none());
    assert_eq!(o.get("acc:2").map(|a| a.status), Some(AgentStatus::Idle));
}

#[test]
fn subagente_concluido_fica_25_s_principal_offline_fica_20_s_e_leva_a_sala() {
    let mut o = make_office();
    o.add_main(main_in("acc:1", "acc", "s1", "/p/a", AgentStatus::Working, T));
    o.add_sub(sub_in("s1:x", "acc:1", "s1", "Explore", Some("Mapear"), false, T));
    o.add_sub(sub_in("s1:y", "acc:1", "s1", "Plan", None, true, T));
    o.complete_sub("s1:x", true);
    let r = o.commit();
    assert!(r.notices.last().unwrap().text.contains("entregou “Mapear” para"));
    advance(&mut o, DONE_GRACE_MS + 1);
    o.tick();
    assert!(!o.has("s1:x"));
    o.close_main("acc:1");
    assert_eq!(o.get("s1:y").unwrap().status, AgentStatus::Done);
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    o.commit();
    assert!(o.snapshot().agents.is_empty());
    assert!(o.snapshot().rooms.is_empty());
}

#[test]
fn meta_terminal_so_com_o_terminal_ligado() {
    let mut o = make_office();
    o.commit();
    assert!(!o.snapshot().meta.terminal);
    let mut ligado = Office::new(OfficeDeps { terminal: true, casa: Some("/home/x".into()), ..OfficeDeps::simples(0) });
    ligado.commit();
    assert!(ligado.snapshot().meta.terminal);
    assert_eq!(ligado.snapshot().meta.casa.as_deref(), Some("/home/x"));
}

// ---------------------------------------------------------------- pinned-rooms.test.ts

fn com_fixas(pinned: Vec<PinnedRoom>) -> Office {
    let mut o = Office::new(OfficeDeps { pinned_rooms: pinned, ..OfficeDeps::simples(T) });
    o.set_contas(vec![conta_c()]);
    o
}

fn pin(path: &str, name: Option<&str>, account: Option<&str>) -> PinnedRoom {
    PinnedRoom { path: path.into(), name: name.map(Into::into), account: account.map(Into::into) }
}

#[test]
fn salas_fixas_ficam_nas_primeiras_vagas_vazias_e_nao_sao_desmontadas() {
    let mut o = com_fixas(vec![pin("/p/fixa", None, Some("acc")), pin("/p/outra", None, None)]);
    o.commit();
    let rooms: Vec<(String, u32, bool, Option<String>)> = o.snapshot().rooms.iter().map(|r| (r.path.clone(), r.slot, r.pinned, r.account.clone())).collect();
    assert_eq!(rooms, [("/p/fixa".to_string(), 0, true, Some("acc".to_string())), ("/p/outra".to_string(), 1, true, None)]);
    assert!(o.snapshot().agents.is_empty());
    o.add_main(main_in("acc:1", "acc", "s1", "/p/fixa/", AgentStatus::Working, T));
    o.add_main(main_in("acc:2", "acc", "s2", "/p/loja", AgentStatus::Working, T));
    o.commit();
    assert_eq!(o.snapshot().rooms.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["/p/fixa", "/p/outra", "/p/loja"]);
    assert_eq!(o.snapshot().agents.iter().find(|a| a.id == "acc:1").map(|a| a.room_id.as_str()), Some("/p/fixa"));
    o.close_main("acc:1");
    o.close_main("acc:2");
    advance(&mut o, OFFLINE_GRACE_MS.max(DONE_GRACE_MS) + 1);
    o.tick();
    o.commit();
    assert!(o.snapshot().agents.is_empty());
    assert_eq!(o.snapshot().rooms.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["/p/fixa", "/p/outra"]);
}

#[test]
fn remover_sala_fixa_sai_do_escritorio() {
    let mut o = com_fixas(vec![pin("/p/a", Some("A"), None), pin("/p/b", None, None)]);
    assert_eq!(o.remover_sala("/p/a"), Ok(()));
    o.commit();
    assert_eq!(o.snapshot().rooms.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["/p/b"]);
}

#[test]
fn fixar_e_desafixar_na_hora() {
    let mut o = com_fixas(vec![pin("/p/a", None, None)]);
    o.commit();
    // a pasta nova entra vazia, fixa, na próxima vaga, com o nome da pasta
    assert_eq!(o.fixar(pin("/p/nova/", None, Some("acc"))), "/p/nova");
    o.commit();
    let r = o.snapshot().rooms.iter().find(|r| r.id == "/p/nova").cloned().expect("a sala nova");
    assert_eq!((r.name.as_str(), r.pinned, r.slot, r.account.as_deref()), ("nova", true, 1, Some("acc")));
    assert!(r.projects.is_empty() && o.snapshot().agents.is_empty());
    // fixar de novo não repete
    o.fixar(pin("/p/nova", None, Some("acc")));
    o.commit();
    assert_eq!(o.snapshot().rooms.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["/p/a", "/p/nova"]);
    // a sala com sessão só passa a ser fixa: fica depois que a sessão sai
    o.add_main(main_in("acc:1", "acc", "s1", "/p/loja", AgentStatus::Working, T));
    o.commit();
    assert!(!o.snapshot().rooms.iter().find(|r| r.id == "/p/loja").unwrap().pinned);
    o.fixar(pin("/p/loja", None, None));
    o.commit();
    assert!(o.snapshot().rooms.iter().find(|r| r.id == "/p/loja").unwrap().pinned);
    o.close_main("acc:1");
    advance(&mut o, OFFLINE_GRACE_MS.max(DONE_GRACE_MS) + 1);
    o.tick();
    o.commit();
    assert!(o.snapshot().agents.is_empty());
    assert_eq!(o.snapshot().rooms.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["/p/a", "/p/nova", "/p/loja"]);
    // desafixar a vazia: sai; a outra continua
    assert!(o.desafixar("/p/nova"));
    assert!(!o.desafixar("/p/nova"));
    o.commit();
    assert_eq!(o.snapshot().rooms.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["/p/a", "/p/loja"]);
    // desafixar a que tem alguém: fica enquanto houver sessão, sem a marca de fixa
    o.add_main(main_in("acc:2", "acc", "s2", "/p/a", AgentStatus::Working, T));
    assert!(o.desafixar("/p/a"));
    o.commit();
    let a = o.snapshot().rooms.iter().find(|r| r.id == "/p/a").cloned().expect("com a sessão, fica");
    assert!(!a.pinned);
}

// ---------------------------------------------------------------- guardados.test.ts

const SID: &str = "6f1c2d3e-0000-4000-8000-00000000abcd";
const SID2: &str = "7a1c2d3e-0000-4000-8000-00000000abcd";

fn com_guardados(arquivo: &std::path::Path) -> Office {
    Office::new(OfficeDeps { guardados: Some(AgentesGuardados::new(Some(arquivo.to_path_buf()))), ..OfficeDeps::simples(T) })
}

fn vivo(o: &mut Office, id: &str, session: &str, cwd: &str) {
    o.add_main(main_in(id, "acc", session, cwd, AgentStatus::Working, T));
    // o transcript dela existe (quem lê o ~/.claude avisa)
    o.conversa_gravada(id);
}

#[test]
fn sessao_que_acaba_antes_da_primeira_mensagem_nao_fica_parada_nem_guardada() {
    let tmp = PastaTemp::nova();
    let arquivo = tmp.dir.join("g.json");
    let mut o = com_guardados(&arquivo);
    o.add_main(main_in("acc:100", "acc", SID, "/p/loja", AgentStatus::Idle, T));
    o.tick();
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID).is_none());
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    assert!(!o.has("acc:100"));
    assert!(!o.has(&id_guardado("acc", SID)));
    o.commit();
    assert!(o.snapshot().agents.is_empty());
    assert!(!o.snapshot().rooms.iter().any(|r| r.id == "/p/loja"));
    // com a primeira mensagem (o transcript apareceu), passa a ser guardada; depois do /clear, a sessão nova não
    o.add_main(main_in("acc:200", "acc", SID2, "/p/loja", AgentStatus::Working, T));
    o.tick();
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID2).is_none());
    o.conversa_gravada("acc:200");
    o.tick();
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID2).is_some());
    o.switch_session("acc:200", SID);
    o.tick();
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID).is_none());
}

#[test]
fn a_conversa_ja_guardada_retomada_continua_sendo_atualizada() {
    let tmp = PastaTemp::nova();
    let mut o = com_guardados(&tmp.dir.join("g.json"));
    vivo(&mut o, "acc:100", SID, "/p/loja");
    o.tick();
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    // retomada noutro processo, antes de o transcript ser achado de novo: o guardado segue o vivo
    o.add_main(main_in("acc:300", "acc", SID, "/p/loja", AgentStatus::Working, T + 5_000));
    o.tick();
    assert_eq!(o.deps.guardados.as_ref().unwrap().get("acc", SID).map(|g| g.started_at), Some(T + 5_000));
}

fn flush_guardados(o: &mut Office) {
    o.deps.guardados.as_mut().unwrap().flush();
}

#[test]
fn quem_sai_fica_parado_na_sala_com_o_nome_e_volta_parado_depois_de_um_reinicio() {
    let tmp = PastaTemp::nova();
    let arquivo = tmp.dir.join("agentes-guardados.json");
    let mut o = com_guardados(&arquivo);
    o.begin_boot();
    o.end_boot();
    vivo(&mut o, "acc:100", SID, "/p/loja");
    o.tick();
    let nome = o.get("acc:100").unwrap().name.clone();
    assert_eq!(o.deps.guardados.as_ref().unwrap().get("acc", SID).map(|g| g.name.clone()), Some(nome.clone()));
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    let parado = o.get(&id_guardado("acc", SID)).unwrap().clone();
    assert!(!o.has("acc:100"));
    assert_eq!((parado.name.as_str(), parado.status, parado.guardado, parado.room_id.as_str()), (nome.as_str(), AgentStatus::Offline, true, "/p/loja"));
    o.commit();
    assert!(o.snapshot().rooms.iter().any(|r| r.id == "/p/loja"));
    // reinício: outro escritório, o mesmo arquivo; a sessão não está viva
    flush_guardados(&mut o);
    let mut depois = com_guardados(&arquivo);
    depois.begin_boot();
    depois.end_boot();
    let g = depois.get(&id_guardado("acc", SID)).unwrap();
    assert_eq!((g.name.as_str(), g.guardado), (nome.as_str(), true));
    assert!(depois.is_parked(&id_guardado("acc", SID)));
}

#[test]
fn a_conversa_retomada_volta_viva_e_o_parado_sai_sem_aviso_de_saida() {
    let tmp = PastaTemp::nova();
    let mut o = com_guardados(&tmp.dir.join("g.json"));
    vivo(&mut o, "acc:100", SID, "/p/loja");
    o.tick();
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    assert!(o.has(&id_guardado("acc", SID)));
    o.commit();
    vivo(&mut o, "acc:200", SID, "/p/loja");
    assert!(!o.has(&id_guardado("acc", SID)));
    assert_eq!(o.get("acc:200").map(|a| a.status), Some(AgentStatus::Working));
    assert!(!o.commit().notices.iter().any(|n| n.text.contains("encerrou a sessão")));
}

#[test]
fn remover_tira_do_escritorio_e_da_lista_a_sala_vazia_sai_quem_trabalha_nao_sai() {
    let tmp = PastaTemp::nova();
    let mut o = com_guardados(&tmp.dir.join("g.json"));
    vivo(&mut o, "acc:100", SID, "/p/loja");
    o.tick();
    assert!(!o.forget("acc:100"));
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    let id = id_guardado("acc", SID);
    assert!(o.forget(&id));
    assert!(!o.has(&id));
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID).is_none());
    o.commit();
    assert!(!o.snapshot().rooms.iter().any(|r| r.id == "/p/loja"));
    assert!(!o.forget(&id));
}

#[test]
fn removido_enquanto_saia_nao_volta_parado() {
    let tmp = PastaTemp::nova();
    let mut o = com_guardados(&tmp.dir.join("g.json"));
    vivo(&mut o, "acc:100", SID, "/p/loja");
    o.tick();
    o.close_main("acc:100");
    assert!(o.forget("acc:100"));
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    assert!(!o.has(&id_guardado("acc", SID)));
}

#[test]
fn a_aparencia_segue_a_conversa_retomada_noutro_processo() {
    let tmp = PastaTemp::nova();
    let mut o = com_guardados(&tmp.dir.join("g.json"));
    vivo(&mut o, "acc:100", SID, "/p/loja");
    o.tick();
    let antes = o.get("acc:100").unwrap().seed;
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    vivo(&mut o, "acc:200", SID, "/p/loja");
    assert_eq!(o.get("acc:200").unwrap().seed, antes);
}

#[test]
fn demitir_sai_na_hora_nao_fica_parado_nem_guardado_e_o_processo_nao_volta() {
    let tmp = PastaTemp::nova();
    let mut o = com_guardados(&tmp.dir.join("g.json"));
    vivo(&mut o, "acc:100", SID, "/p/loja");
    o.tick();
    assert!(o.dismiss("acc:100"));
    assert!(!o.has("acc:100"));
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID).is_none());
    vivo(&mut o, "acc:100", SID, "/p/loja");
    o.tick();
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    assert!(!o.has("acc:100"));
    assert!(!o.has(&id_guardado("acc", SID)));
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID).is_none());
    vivo(&mut o, "acc:300", SID, "/p/loja");
    o.tick();
    assert!(o.has("acc:300"));
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID).is_some());
}

// ---------------------------------------------------------------- projetos.test.ts

const SALA: &str = "/p/gitbook";

fn montar(dir: &std::path::Path) -> Office {
    let mut projetos = Projetos::new(Some(dir.join("projetos.json")));
    projetos.set_agora(T);
    Office::new(OfficeDeps { guardados: Some(AgentesGuardados::new(Some(dir.join("guardados.json")))), projetos: Some(projetos), ..OfficeDeps::simples(T) })
}

fn proj(o: &mut Office) -> &mut Projetos {
    o.deps.projetos.as_mut().unwrap()
}

fn projeto_de(o: &Office, id: &str) -> Option<String> {
    o.snapshot().agents.iter().find(|a| a.id == id).and_then(|a| a.project.clone())
}

#[test]
fn projetos_vao_no_snapshot_com_a_sala_na_ordem_de_criacao() {
    let mut p = Projetos::new(None);
    let a = p.criar(SALA, "  Oasis  ", Some("oasis")).unwrap();
    let b = p.criar(&format!("{SALA}/"), "Palo   Alto", None).unwrap();
    let infos: Vec<_> = p.da_sala(SALA).iter().map(Projetos::info).collect();
    assert_eq!(infos.iter().map(|i| (i.id.clone(), i.name.clone(), i.folder.clone())).collect::<Vec<_>>(), [
        (a.id.clone(), "Oasis".to_string(), Some("oasis".to_string())),
        (b.id.clone(), "Palo Alto".to_string(), None)
    ]);
    assert!(p.criar(SALA, "   ", None).is_err());
    assert_eq!(p.editar(&b.id, None, Some("palo")).unwrap().unwrap().pasta.as_deref(), Some("palo"));
    assert_eq!(p.editar(&b.id, None, Some("")).unwrap().unwrap().pasta, None);
}

#[test]
fn a_conversa_fica_no_projeto_pela_sessao_parada_retomada_e_depois_de_reiniciar() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:100", SID, SALA);
    o.tick();
    let oasis = proj(&mut o).criar(SALA, "Oasis", None).unwrap();
    o.projetos_mudaram(Some(SALA));
    proj(&mut o).atribuir("acc:100", Some("acc"), Some(SID), Some(&oasis.id)).unwrap();
    o.mark_dirty();
    o.commit();
    let sala = o.snapshot().rooms.iter().find(|r| r.id == SALA).unwrap().clone();
    assert_eq!(sala.projects.iter().map(|p| (p.id.clone(), p.name.clone())).collect::<Vec<_>>(), [(oasis.id.clone(), "Oasis".to_string())]);
    assert_eq!(projeto_de(&o, "acc:100"), Some(oasis.id.clone()));
    // parada
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    o.commit();
    assert_eq!(projeto_de(&o, &id_guardado("acc", SID)), Some(oasis.id.clone()));
    // retomada noutro processo
    vivo(&mut o, "acc:200", SID, SALA);
    o.tick();
    o.commit();
    assert_eq!(projeto_de(&o, "acc:200"), Some(oasis.id.clone()));
    // reinício
    proj(&mut o).flush();
    flush_guardados(&mut o);
    let mut depois = montar(&tmp.dir);
    depois.begin_boot();
    depois.end_boot();
    depois.commit();
    assert_eq!(depois.snapshot().rooms.iter().find(|r| r.id == SALA).and_then(|r| r.projects.first()).map(|p| p.name.as_str()), Some("Oasis"));
    assert_eq!(projeto_de(&depois, &id_guardado("acc", SID)), Some(oasis.id.clone()));
}

#[test]
fn terminal_novo_do_projeto_entra_pelo_id_do_agente() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:50", SID2, SALA);
    let oasis = proj(&mut o).criar(SALA, "Oasis", None).unwrap();
    o.projetos_mudaram(Some(SALA));
    // o terminal abriu agora: o agente ainda não existe
    proj(&mut o).atribuir("acc:300", None, None, Some(&oasis.id)).unwrap();
    vivo(&mut o, "acc:300", SID, SALA);
    o.tick();
    o.commit();
    assert_eq!(projeto_de(&o, "acc:300"), Some(oasis.id.clone()));
    proj(&mut o).soltar_agente("acc:300");
    assert_eq!(proj(&mut o).do_agente("acc:999", "acc", SID), Some(oasis.id.clone()));
    o.mark_dirty();
    o.commit();
    assert_eq!(projeto_de(&o, "acc:50"), None);
}

#[test]
fn apagar_devolve_as_conversas_e_a_sala_com_projeto_fica_mesmo_vazia() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:100", SID, SALA);
    o.tick();
    let oasis = proj(&mut o).criar(SALA, "Oasis", None).unwrap();
    o.projetos_mudaram(Some(SALA));
    proj(&mut o).atribuir("acc:100", Some("acc"), Some(SID), Some(&oasis.id)).unwrap();
    assert!(o.dismiss("acc:100"));
    o.commit();
    assert!(o.snapshot().rooms.iter().any(|r| r.id == SALA));
    assert!(proj(&mut o).apagar(&oasis.id));
    o.projetos_mudaram(None);
    o.commit();
    assert!(!o.snapshot().rooms.iter().any(|r| r.id == SALA));
    assert_eq!(proj(&mut o).do_agente("acc:100", "acc", SID), None);
}

#[test]
fn remover_sala_recusada_com_alguem_vivo_depois_esquece_os_parados_e_apaga_os_projetos() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:100", SID, SALA);
    o.tick();
    let oasis = proj(&mut o).criar(SALA, "Oasis", None).unwrap();
    proj(&mut o).criar(SALA, "Palo Alto", None).unwrap();
    o.projetos_mudaram(Some(SALA));
    assert_eq!(o.remover_sala(SALA), Err(RemoverSala::TemAgentes));
    assert_eq!(o.remover_sala("/p/nenhuma"), Err(RemoverSala::NaoExiste));
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    assert!(o.get(&id_guardado("acc", SID)).is_some_and(|a| a.guardado));
    assert_eq!(o.remover_sala(SALA), Ok(()));
    o.commit();
    assert!(!o.snapshot().rooms.iter().any(|r| r.id == SALA));
    assert!(o.snapshot().agents.is_empty());
    assert!(o.deps.guardados.as_ref().unwrap().get("acc", SID).is_none());
    assert!(proj(&mut o).da_sala(SALA).is_empty());
    assert!(proj(&mut o).get(&oasis.id).is_none());
    // uma sessão nova na pasta traz a sala de volta (vazia de projetos)
    vivo(&mut o, "acc:300", SID2, SALA);
    o.tick();
    o.commit();
    assert!(o.snapshot().rooms.iter().find(|r| r.id == SALA).unwrap().projects.is_empty());
}

#[test]
fn projeto_de_outra_sala_nao_vale_para_a_conversa() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:100", SID, SALA);
    o.tick();
    let outro = proj(&mut o).criar("/p/outra", "Outro", None).unwrap();
    proj(&mut o).atribuir("acc:100", Some("acc"), Some(SID), Some(&outro.id)).unwrap();
    o.mark_dirty();
    o.commit();
    assert_eq!(projeto_de(&o, "acc:100"), None);
}

// ---------------------------------------------------------------- visibilidade.test.ts

fn com_visibilidade(daqui: &[&str]) -> Office {
    let mut o = Office::new(OfficeDeps {
        titulos: Some(TitulosProprios::new(None)),
        visibilidade: Some(Visibilidade { daqui: daqui.iter().map(|s| s.to_string()).collect(), fora: SessoesDeFora::new(None) }),
        ..OfficeDeps::simples(T)
    });
    o.set_contas(vec![conta_c()]);
    o
}

#[test]
fn sessao_de_fora_nao_aparece_ate_importar_a_daqui_aparece() {
    let mut o = com_visibilidade(&["acc:1"]);
    o.add_main(main_in("acc:1", "acc", "s1", "/p/loja/", AgentStatus::Working, T));
    o.add_main(main_in("acc:2", "acc", "s2", "/p/outra/", AgentStatus::Waiting, T));
    o.add_activity("acc:2", act("x", T, ActivityKind::Read), true, Opcoes::default());
    let r = o.commit();
    let snap = o.snapshot();
    assert_eq!(snap.agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["acc:1"]);
    assert_eq!(snap.rooms.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["loja"]);
    let e = &snap.externos[0];
    assert_eq!((snap.externos.len(), e.id.as_str(), e.status, e.path.as_str(), e.room_name.as_str()), (1, "acc:2", AgentStatus::Waiting, "/p/outra", "outra"));
    assert_eq!(snap.meta.externos_mostrar_todas, Some(false));
    assert!(!r.notices.iter().any(|n| n.agent_id.as_deref() == Some("acc:2")));
    assert!(!r.feed.iter().any(|f| f.agent_id == "acc:2"));
    // a contagem de sessões da conta continua com todas
    assert_eq!(snap.accounts[0].sessions, 2);
    assert_eq!(o.importar_externo("acc:2"), Ok(()));
    o.commit();
    let mut ids: Vec<&str> = o.snapshot().agents.iter().map(|a| a.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["acc:1", "acc:2"]);
    assert!(o.snapshot().externos.is_empty());
    // importada vale para a conversa: outro processo com a mesma sessão também aparece
    o.add_main(main_in("acc:3", "acc", "s2", "/p/outra/", AgentStatus::Working, T));
    o.commit();
    assert!(o.snapshot().agents.iter().any(|a| a.id == "acc:3"));
}

#[test]
fn ignorar_tira_da_contagem_e_mostrar_todas_volta_ao_jeito_antigo() {
    let mut o = com_visibilidade(&[]);
    o.add_main(main_in("acc:2", "acc", "s2", "/p/outra/", AgentStatus::Working, T));
    assert_eq!(o.ignorar_externo("acc:2"), Ok(()));
    o.commit();
    assert_eq!(o.snapshot().externos.iter().map(|e| (e.id.as_str(), e.ignorada)).collect::<Vec<_>>(), [("acc:2", true)]);
    o.configurar_externos(true);
    o.commit();
    let snap = o.snapshot();
    assert_eq!(snap.agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["acc:2"]);
    assert!(snap.externos.is_empty());
    assert_eq!(snap.meta.externos_mostrar_todas, Some(true));
}

#[test]
fn a_escondida_nao_fica_parada_na_sala_quando_acaba() {
    let mut o = com_visibilidade(&[]);
    o.add_main(main_in("acc:2", "acc", "s2", "/p/outra/", AgentStatus::Working, T));
    assert!(o.oculto_id("acc:2"));
    o.definir_daqui(["acc:2".to_string()].into());
    assert!(!o.oculto_id("acc:2"));
}

#[test]
fn nome_exibido_e_o_titulo_o_personagem_vai_a_parte_e_renomear_passa_na_frente() {
    let mut o = com_visibilidade(&["acc:1"]);
    o.add_main(main_in("acc:1", "acc", "s1", "/p/loja/", AgentStatus::Working, T));
    o.commit();
    let a = o.snapshot().agents[0].clone();
    assert_eq!(a.name, "Nova conversa");
    assert!(a.personagem.is_some_and(|p| !p.is_empty()));
    o.apply_transcript("acc:1", &TranscriptSummary { title: Some("Hotel de projetos da Ana".into()), ..TranscriptSummary::default() });
    o.commit();
    let a = o.snapshot().agents[0].clone();
    assert_eq!(a.name, "Hotel de projetos da Ana");
    assert!(!a.nome_proprio);
    assert_eq!(o.renomear("acc:1", "  Hotel   de projetos "), Ok(()));
    o.commit();
    let a = o.snapshot().agents[0].clone();
    assert_eq!((a.name.as_str(), a.nome_proprio), ("Hotel de projetos", true));
    assert_eq!(o.detail("acc:1").unwrap().agent.name, "Hotel de projetos");
    // os avisos usam o nome da conversa
    o.set_status("acc:1", AgentStatus::Waiting, Some("aprovar uma permissão"));
    assert!(textos(&o.commit()).contains(&"✋ Hotel de projetos precisa de você em loja: aprovar uma permissão".to_string()));
    // vazio volta ao título
    o.renomear("acc:1", "").unwrap();
    o.commit();
    assert_eq!(o.snapshot().agents[0].name, "Hotel de projetos da Ana");
    assert!(o.renomear("nao:existe", "x").is_err());
}

#[test]
fn titulo_limpo_e_cortado() {
    assert_eq!(limpar_titulo("  a \n b  "), "a b");
    assert_eq!(limpar_titulo(&"x".repeat(200)).len(), 80);
}

// ---------------------------------------------------------------- levar a conversa para outra sala

const LOJA: &str = "/p/loja";

fn agente<'a>(o: &'a Office, id: &str) -> Option<&'a AgentInfo> {
    o.snapshot().agents.iter().find(|a| a.id == id)
}

fn salas_de(o: &Office) -> Vec<String> {
    o.snapshot().rooms.iter().map(|r| r.id.clone()).collect()
}

#[test]
fn levada_para_outra_sala_a_conversa_mantem_a_pasta_parada_retomada_e_depois_de_reiniciar() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:100", SID, &format!("{SALA}/"));
    vivo(&mut o, "acc:50", SID2, LOJA);
    o.add_sub(sub_in("sub-1", "acc:100", SID, "Explorar", Some("ler o código"), false, T));
    o.commit();
    assert_eq!(o.mover_para_sala("acc:100", &format!("{LOJA}/")), Ok(()));
    o.commit();
    let a = agente(&o, "acc:100").unwrap();
    assert_eq!((a.room_id.as_str(), a.cwd.as_deref()), (LOJA, Some("/p/gitbook/")));
    // o subagente vai junto; a sala que ficou vazia sai
    assert_eq!(agente(&o, "sub-1").unwrap().room_id, LOJA);
    assert_eq!(salas_de(&o), [LOJA]);
    // parada: fica na sala nova, guardada com a pasta dela
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    o.commit();
    let parado = id_guardado("acc", SID);
    assert_eq!(agente(&o, &parado).map(|a| a.room_id.as_str()), Some(LOJA));
    assert_eq!(o.deps.guardados.as_ref().unwrap().get("acc", SID).map(|g| g.cwd.as_str()), Some("/p/gitbook/"));
    // reinício: continua na sala nova
    proj(&mut o).flush();
    flush_guardados(&mut o);
    let mut depois = montar(&tmp.dir);
    depois.begin_boot();
    depois.end_boot();
    depois.commit();
    assert_eq!(agente(&depois, &parado).map(|a| (a.room_id.as_str(), a.cwd.as_deref())), Some((LOJA, Some("/p/gitbook/"))));
    assert_eq!(salas_de(&depois), [LOJA]);
    // retomada noutro processo (na pasta dela): aparece na sala nova
    vivo(&mut depois, "acc:200", SID, SALA);
    depois.commit();
    assert_eq!(agente(&depois, "acc:200").map(|a| a.room_id.as_str()), Some(LOJA));
    // de volta à sala da pasta, mesmo ela não estando mais no escritório
    assert_eq!(depois.mover_para_sala("acc:200", SALA), Ok(()));
    depois.commit();
    assert_eq!(agente(&depois, "acc:200").map(|a| a.room_id.as_str()), Some(SALA));
    assert_eq!(proj(&mut depois).sala_da_sessao("acc", SID), None);
}

#[test]
fn mover_de_sala_recusa_subagente_e_sala_que_nao_existe_e_tira_do_projeto_antigo() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:100", SID, SALA);
    vivo(&mut o, "acc:50", SID2, LOJA);
    o.add_sub(sub_in("sub-1", "acc:100", SID, "Explorar", None, false, T));
    let oasis = proj(&mut o).criar(SALA, "Oasis", None).unwrap();
    o.projetos_mudaram(Some(SALA));
    proj(&mut o).atribuir("acc:100", Some("acc"), Some(SID), Some(&oasis.id)).unwrap();
    o.commit();
    assert_eq!(projeto_de(&o, "acc:100"), Some(oasis.id.clone()));
    assert!(o.mover_para_sala("sub-1", LOJA).is_err());
    assert!(o.mover_para_sala("acc:100", "/p/nenhuma").is_err());
    assert!(o.mover_para_sala("nao:existe", LOJA).is_err());
    assert_eq!(o.mover_para_sala("acc:100", LOJA), Ok(()));
    o.commit();
    assert_eq!(projeto_de(&o, "acc:100"), None);
    assert_eq!(proj(&mut o).do_agente("acc:100", "acc", SID), None);
    // a sala com projeto fica, mesmo vazia
    assert!(salas_de(&o).contains(&SALA.to_string()));
}

#[test]
fn terminal_sem_sessao_levado_para_outra_sala_passa_para_a_sessao_e_remover_a_sala_devolve() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:50", SID2, LOJA);
    vivo(&mut o, "acc:300", "", SALA);
    o.commit();
    assert_eq!(o.mover_para_sala("acc:300", LOJA), Ok(()));
    o.commit();
    // a sessão apareceu (o mesmo processo): a sala vai junto para ela
    o.switch_session("acc:300", SID);
    o.commit();
    assert_eq!(proj(&mut o).sala_da_sessao("acc", SID).as_deref(), Some(LOJA));
    // demitir esquece a sala levada
    o.dismiss("acc:300");
    assert_eq!(proj(&mut o).sala_da_sessao("acc", SID), None);
    // remover a sala: as conversas levadas para ela voltam para a pasta delas
    proj(&mut o).levar_para_sala("acc:9", Some("acc"), Some(SID), Some(LOJA));
    o.close_main("acc:50");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    o.commit();
    assert_eq!(o.remover_sala(LOJA), Ok(()));
    assert_eq!(proj(&mut o).sala_da_sessao("acc", SID), None);
}

#[test]
fn sala_fixada_fica_quando_o_ultimo_agente_sai_e_solta_ela_vai_embora() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:100", SID, SALA);
    vivo(&mut o, "acc:50", SID2, LOJA);
    o.commit();
    o.fixar(PinnedRoom { path: SALA.into(), name: None, account: None });
    o.commit();
    assert!(o.snapshot().rooms.iter().any(|r| r.id == SALA && r.pinned));
    assert_eq!(o.mover_para_sala("acc:100", LOJA), Ok(()));
    o.commit();
    assert!(salas_de(&o).contains(&SALA.to_string()));
    assert!(o.desafixar(SALA));
    o.commit();
    assert!(!salas_de(&o).contains(&SALA.to_string()));
    assert!(!o.desafixar("/p/nenhuma"));
}

const SID3: &str = "8b1c2d3e-0000-4000-8000-00000000abcd";

#[test]
fn id_que_saiu_nao_traz_a_sala_antiga_de_volta() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:100", SID, SALA);
    vivo(&mut o, "acc:50", SID2, LOJA);
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    o.commit();
    // a conversa parada vai para a loja, é retomada lá, volta para a pasta dela e para de novo
    let parado = id_guardado("acc", SID);
    assert_eq!(o.mover_para_sala(&parado, LOJA), Ok(()));
    o.commit();
    vivo(&mut o, "acc:200", SID, SALA);
    o.commit();
    assert_eq!(agente(&o, "acc:200").map(|a| a.room_id.as_str()), Some(LOJA));
    assert_eq!(o.mover_para_sala("acc:200", SALA), Ok(()));
    o.commit();
    o.close_main("acc:200");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    o.commit();
    assert_eq!(agente(&o, &parado).map(|a| a.room_id.as_str()), Some(SALA));
    assert_eq!(proj(&mut o).sala_da_sessao("acc", SID), None);
    // e depois de reiniciar também
    proj(&mut o).flush();
    flush_guardados(&mut o);
    let mut depois = montar(&tmp.dir);
    depois.begin_boot();
    depois.end_boot();
    depois.commit();
    assert_eq!(agente(&depois, &parado).map(|a| a.room_id.as_str()), Some(SALA));
}

#[test]
fn pid_reaproveitado_nao_herda_a_sala_do_processo_antigo() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:50", SID2, LOJA);
    vivo(&mut o, "acc:100", SID, SALA);
    o.commit();
    assert_eq!(o.mover_para_sala("acc:100", LOJA), Ok(()));
    o.commit();
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    o.commit();
    // outro processo com o mesmo pid, outra conversa, na pasta do gitbook
    vivo(&mut o, "acc:100", SID3, SALA);
    o.commit();
    assert_eq!(agente(&o, "acc:100").map(|a| a.room_id.as_str()), Some(SALA));
    assert_eq!(proj(&mut o).sala_da_sessao("acc", SID3), None);
    // a conversa antiga continua na loja
    assert_eq!(proj(&mut o).sala_da_sessao("acc", SID).as_deref(), Some(LOJA));
}

#[test]
fn resume_no_mesmo_processo_mostra_a_conversa_na_sala_dela_e_clear_mantem() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:50", SID2, LOJA);
    vivo(&mut o, "acc:300", SID3, SALA);
    o.commit();
    // a conversa SID foi levada para a loja antes (noutro processo, que já saiu)
    proj(&mut o).levar_para_sala("acc:1", Some("acc"), Some(SID), Some(LOJA));
    proj(&mut o).soltar_agente("acc:1");
    // /resume dela neste terminal: ela aparece na loja, e a sala do gitbook (vazia) sai
    o.switch_session("acc:300", SID);
    o.commit();
    assert_eq!(agente(&o, "acc:300").map(|a| a.room_id.as_str()), Some(LOJA));
    assert_eq!(salas_de(&o), [LOJA]);
    // arrastar de volta para a pasta funciona (antes, a sala mostrada já era a da pasta e nada mudava)
    assert_eq!(o.mover_para_sala("acc:300", SALA), Ok(()));
    o.commit();
    assert_eq!(agente(&o, "acc:300").map(|a| a.room_id.as_str()), Some(SALA));
    assert_eq!(proj(&mut o).sala_da_sessao("acc", SID), None);
    // levada de novo e depois /clear: a conversa nova continua na loja
    assert_eq!(o.mover_para_sala("acc:300", LOJA), Ok(()));
    o.switch_session("acc:300", SID3);
    o.commit();
    assert_eq!(agente(&o, "acc:300").map(|a| a.room_id.as_str()), Some(LOJA));
    assert_eq!(proj(&mut o).sala_da_sessao("acc", SID3).as_deref(), Some(LOJA));
}

#[test]
fn personagem_da_pasta_vai_junto_para_a_outra_sala() {
    let tmp = PastaTemp::nova();
    let mut o = montar(&tmp.dir);
    vivo(&mut o, "acc:50", SID2, LOJA);
    vivo(&mut o, "acc:100", SID, SALA);
    o.commit();
    assert_eq!(o.set_character("acc:100", "Ana", 7, None), Ok(()));
    assert_eq!(o.mover_para_sala("acc:100", LOJA), Ok(()));
    o.commit();
    // retomada noutro processo: continua a Ana (o personagem é do projeto da pasta)
    o.close_main("acc:100");
    advance(&mut o, OFFLINE_GRACE_MS + 1);
    o.tick();
    vivo(&mut o, "acc:200", SID, SALA);
    o.commit();
    let a = agente(&o, "acc:200").unwrap();
    assert_eq!((a.room_id.as_str(), a.personagem.as_deref(), a.custom), (LOJA, Some("Ana"), true));
}
