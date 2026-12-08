//! Os pedidos da IDE para o Claude ("Corrigir com o Claude", "Resolver conflitos com o Claude"): a janela principal
//! escolhe a conversa nativa viva da pasta e manda o prompt (`pedir_ao_claude`). A escolhida é a que está à vista (a
//! conversa onde você está), depois a da pasta mais perto do arquivo e, empatadas, a mais nova. Sem conversa nativa no
//! projeto, um aviso: as sessões no terminal não recebem prompt pronto (o texto iria digitado na tela do Claude Code).

use super::Principal;
use crate::pedir_ao_claude::Pedido;
use gpui::Context;
use std::path::Path;

/// Uma sessão nativa viva da sala, candidata a receber o pedido.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidata {
    pub pty: String,
    pub agente: String,
    pub cwd: String,
    pub inicio: i64,
    pub a_vista: bool,
}

/// A candidata para um pedido da pasta `pasta`: a à vista, depois a de pasta mais funda que contém `pasta`, depois a
/// mais nova.
pub fn escolher<'a>(cands: &'a [Candidata], pasta: &Path) -> Option<&'a Candidata> {
    let fundura = |c: &Candidata| if !c.cwd.is_empty() && pasta.starts_with(&c.cwd) { Path::new(&c.cwd).components().count() } else { 0 };
    cands.iter().max_by_key(|c| (c.a_vista, fundura(c), c.inicio))
}

fn sem_conversa() -> String {
    tr!("Nenhuma conversa nativa aberta neste projeto: abra uma (Abrir sessões em: Conversa) e tente de novo.").to_string()
}

impl Principal {
    /// As sessões nativas vivas da sala da pasta, com a marca das que estão à vista (`vistas`: os agentes à vista).
    fn candidatas(&self, pasta: &Path, vistas: &[String], cx: &gpui::App) -> Vec<Candidata> {
        let snap = &self.escritorio.read(cx).snapshot;
        let Some(sala) = snap.rooms.iter().filter(|r| !r.path.is_empty() && pasta.starts_with(&r.path)).max_by_key(|r| r.path.len()) else { return Vec::new() };
        snap.ptys
            .iter()
            .filter(|p| p.nativo && !p.shell && p.exited_at.is_none())
            .filter(|p| snap.agents.iter().any(|a| a.id == p.agent_id && a.room_id == sala.id))
            .map(|p| Candidata {
                pty: p.id.clone(),
                agente: p.agent_id.clone(),
                cwd: if p.cwd.is_empty() { sala.path.clone() } else { p.cwd.clone() },
                inicio: p.started_at,
                a_vista: vistas.contains(&p.agent_id),
            })
            .collect()
    }

    /// Manda o pedido para a conversa nativa da pasta. `Err`: o porquê de não ter ido (a IDE mostra num aviso). Vem de
    /// dentro da IDE (o clique é dela, que não pode ser lida agora): aqui só se confere que há para onde mandar;
    /// escolher a conversa e mandar ficam para logo depois.
    pub(super) fn pedir_ao_claude(&mut self, p: Pedido, cx: &mut Context<Self>) -> Result<(), String> {
        if self.candidatas(p.pasta(), &[], cx).is_empty() {
            return Err(sem_conversa());
        }
        let eu = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = eu.update(cx, |pr: &mut Principal, cx| {
                if let Err(e) = pr.mandar_pedido(p, cx) {
                    pr.avisar(e, cx);
                }
            });
        });
        Ok(())
    }

    /// Escolhe a conversa e manda o prompt; a conversa aparece (onde ela já está, ou no lugar das Configurações).
    fn mandar_pedido(&mut self, p: Pedido, cx: &mut Context<Self>) -> Result<(), String> {
        let vistas: Vec<String> = self.conversas_para_o_foco(cx).into_iter().filter(|(_, _, v)| *v).filter_map(|(c, _, _)| c.read(cx).agente_id.clone()).collect();
        let cands = self.candidatas(p.pasta(), &vistas, cx);
        let c = escolher(&cands, p.pasta()).cloned().ok_or_else(sem_conversa)?;
        let texto = p.texto(Path::new(&c.cwd));
        // aberta em algum lugar: a conversa manda (com ele trabalhando, vai para a fila do app); senão, direto à sessão
        let aberta = self.conversa_do_agente(&c.agente, cx);
        let foi = aberta.is_some_and(|conv| conv.update(cx, |conv, cx| conv.mandar_prompt(texto.clone(), cx)));
        if !foi {
            let s = self.escritorio.read(cx).sessoes().ok_or_else(sem_conversa)?;
            let pty = c.pty.clone();
            cx.spawn(async move |this, cx| {
                let r = cx.background_executor().spawn(async move { s.nativo_enviar(&pty, &texto, Vec::new()) }).await;
                if let Err(e) = r {
                    let _ = this.update(cx, |p: &mut Principal, cx| p.avisar(trf!("Não deu: {erro}", erro = e.mensagem), cx));
                }
            })
            .detach();
        }
        self.abrir_agente(c.agente, None, cx);
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn c(pty: &str, cwd: &str, inicio: i64, a_vista: bool) -> Candidata {
        Candidata { pty: pty.into(), agente: format!("a-{pty}"), cwd: cwd.into(), inicio, a_vista }
    }

    #[test]
    fn a_vista_depois_a_pasta_mais_perto_depois_a_mais_nova() {
        let pasta = Path::new("/proj/web/src");
        // a mais nova, sem nada mais
        let v = [c("p1", "/proj", 1, false), c("p2", "/proj", 2, false)];
        assert_eq!(escolher(&v, pasta).unwrap().pty, "p2");
        // a da subpasta do arquivo passa na frente da mais nova
        let v = [c("p1", "/proj/web", 1, false), c("p2", "/proj", 2, false), c("p3", "/proj/api", 3, false)];
        assert_eq!(escolher(&v, pasta).unwrap().pty, "p1");
        // a à vista passa na frente de todas
        let v = [c("p1", "/proj/web", 1, false), c("p2", "/proj", 2, true)];
        assert_eq!(escolher(&v, pasta).unwrap().pty, "p2");
        assert!(escolher(&[], pasta).is_none());
    }
}
