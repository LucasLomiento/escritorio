//! As sessões de outras IAs no escritório (o ChatGPT, o Gemini, o Nemotron num terminal daqui, ver `sessoes`): cada
//! uma vira um agente principal "do outro time" na sala da pasta dela, com o nome da IA, a camisa na cor dela e o
//! estado que o app tira da saída do terminal (saída nos últimos segundos: trabalhando; senão, pronto).
//!
//! Sem transcript nem registro do Claude Code: nada aqui lê o `~/.claude`. Não pega o personagem do projeto, não grava
//! nome sorteado, não fica parado na sala quando acaba e não dá os avisos de "concluiu" (a saída de um terminal não diz
//! quando a IA terminou uma resposta: o estalo a cada tecla seria ruído).

use super::*;
use crate::tipos::OutraIa;

/// Uma sessão de outra IA aberta aqui, como o app vê agora.
#[derive(Clone, Debug, PartialEq)]
pub struct SessaoDeOutraIa {
    /// O id do agente (o `agent_id` do terminal, `outra-ia:<ia>:<pid>`).
    pub agente: String,
    pub conta: String,
    pub cwd: String,
    pub ia: OutraIa,
    pub inicio: Ms,
    /// Saiu algo no terminal nos últimos segundos (que não foi o eco do que a pessoa digitou).
    pub trabalhando: bool,
}

/// O boneco da IA: a camisa (e o boné do time) na cor dela, com o detalhe em branco.
pub fn pecas_da_ia(ia: &OutraIa) -> serde_json::Value {
    serde_json::json!({ "top": ia.cor, "topAccent": "#ffffff" })
}

impl Office {
    /// Acerta os agentes das outras IAs com as sessões vivas: as novas entram, as que continuam mudam de estado, as que
    /// sumiram (ou saíram) encerram e saem da sala depois do período de graça, como as do Claude Code.
    pub fn sincronizar_outras_ias(&mut self, vivas: &[SessaoDeOutraIa]) {
        let now = self.now;
        for s in vivas {
            // demitido (encerrando): não volta enquanto o processo sai
            if !crate::tipos::e_de_outra_ia(&s.agente) || self.demitidos_ids.contains(&s.agente) {
                continue;
            }
            let status = if s.trabalhando { AgentStatus::Working } else { AgentStatus::Idle };
            match self.agents.get_mut(&s.agente) {
                Some(rec) if rec.info.status != AgentStatus::Offline => {
                    if rec.info.status != status {
                        rec.info.status = status;
                        rec.info.status_since = now;
                        if status == AgentStatus::Working {
                            rec.info.last_event_at = now;
                        }
                        self.mark_dirty();
                    }
                }
                Some(_) => {}
                None => self.add_outra_ia(s, status),
            }
        }
        let sairam: Vec<String> = self
            .agents
            .values()
            .filter(|r| r.info.outra_ia.is_some() && r.info.status != AgentStatus::Offline && !vivas.iter().any(|s| s.agente == r.info.id))
            .map(|r| r.info.id.clone())
            .collect();
        for id in sairam {
            self.close_main(&id);
        }
    }

    fn add_outra_ia(&mut self, s: &SessaoDeOutraIa, status: AgentStatus) {
        let now = self.now;
        let room_id = normalize_cwd(&s.cwd);
        self.ensure_room(&room_id, now);
        let seed = hash32(&s.agente);
        let info = AgentInfo {
            id: s.agente.clone(),
            kind: AgentKind::Main,
            provider: None,
            parent_id: None,
            room_id: room_id.clone(),
            // a pasta da sessão (a do terminal da IA)
            cwd: Some(s.cwd.clone()),
            // o nome do personagem é o da IA (não sorteia nem grava um nome de pessoa para esta sessão)
            name: s.ia.nome.clone(),
            personagem: None,
            nome_proprio: false,
            look: if seed.is_multiple_of(2) { 'f' } else { 'm' },
            role: tm!("Agente do outro time").to_string(),
            title: Some(s.ia.nome.clone()),
            // uma sessão só desta janela: nada do Claude Code tem este id
            session_id: s.agente.clone(),
            account: s.conta.clone(),
            status,
            waiting_for: None,
            activity: None,
            recent: Vec::new(),
            tasks: Vec::new(),
            shells: Vec::new(),
            model: None,
            git_branch: None,
            permission_mode: None,
            started_at: s.inicio,
            last_event_at: s.inicio,
            status_since: now,
            stats: AgentStats::default(),
            seed,
            parts: Some(pecas_da_ia(&s.ia)),
            custom: false,
            background: false,
            fork: false,
            permission: None,
            guardado: false,
            project: None,
            can_message: false,
            outra_ia: Some(s.ia.clone()),
        };
        self.agents.insert(s.agente.clone(), AgentRecord::new(info));
        let room = self.room_name(&room_id);
        let t = s.ia.nome.clone();
        let conta = String::new();
        self.notice(NoticeKind::Arrive, &s.agente, NoticeLevel::Info, trf!("👋 {t} chegou em {room}{conta}", t, room, conta), Some(&room_id), None, None);
        self.mark_dirty();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const T: Ms = 1_000_000;

    fn chatgpt() -> OutraIa {
        OutraIa { id: "chatgpt".into(), nome: "ChatGPT".into(), cor: "#10a37f".into() }
    }

    fn sessao(trabalhando: bool) -> SessaoDeOutraIa {
        SessaoDeOutraIa { agente: "outra-ia:chatgpt:4242".into(), conta: "acc".into(), cwd: "/p/loja".into(), ia: chatgpt(), inicio: T, trabalhando }
    }

    fn office() -> Office {
        let mut o = Office::new(OfficeDeps::simples(T));
        o.set_now(T);
        o
    }

    #[test]
    fn a_sessao_de_outra_ia_vira_um_agente_do_outro_time_e_sai_quando_acaba() {
        let mut o = office();
        o.sincronizar_outras_ias(&[sessao(false)]);
        let a = o.get("outra-ia:chatgpt:4242").unwrap().clone();
        assert_eq!((a.kind, a.status, a.title.as_deref(), a.name.as_str()), (AgentKind::Main, AgentStatus::Idle, Some("ChatGPT"), "ChatGPT"));
        assert_eq!(a.outra_ia, Some(chatgpt()));
        assert!(!a.do_claude());
        assert_eq!(a.room_id, normalize_cwd("/p/loja"));
        // a camisa na cor da IA (o editor de personagem lê as peças daqui)
        assert_eq!(a.parts.as_ref().and_then(|p| p["top"].as_str()), Some("#10a37f"));
        // nenhum nome de pessoa guardado para esta sessão
        assert!(o.deps.names.get("outra-ia:chatgpt:4242").is_none());
        // trabalhando pela saída do terminal, e de volta (sem o "concluiu")
        o.set_now(T + 1_000);
        o.sincronizar_outras_ias(&[sessao(true)]);
        assert_eq!(o.get("outra-ia:chatgpt:4242").unwrap().status, AgentStatus::Working);
        o.set_now(T + 9_000);
        o.sincronizar_outras_ias(&[sessao(false)]);
        assert_eq!(o.get("outra-ia:chatgpt:4242").unwrap().status, AgentStatus::Idle);
        let r = o.commit();
        assert!(r.notices.iter().all(|n| !n.text.contains("concluiu")), "{:?}", r.notices);
        // a sessão acabou: encerra e, depois do período de graça, sai (não fica parada na sala)
        o.sincronizar_outras_ias(&[]);
        assert_eq!(o.get("outra-ia:chatgpt:4242").unwrap().status, AgentStatus::Offline);
        o.set_now(T + 9_000 + OFFLINE_GRACE_MS + 1);
        o.tick();
        assert!(o.get("outra-ia:chatgpt:4242").is_none());
    }

    #[test]
    fn so_entram_ids_de_outra_ia() {
        let mut o = office();
        o.sincronizar_outras_ias(&[SessaoDeOutraIa { agente: "acc:1".into(), ..sessao(false) }]);
        assert!(o.get("acc:1").is_none());
    }
}
