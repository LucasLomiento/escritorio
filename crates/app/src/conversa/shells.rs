//! Os terminais comuns do painel de baixo, como o terminal integrado do VS Code: o shell do sistema na pasta do
//! projeto, numa aba ao lado das sessões do Claude. O "+" da barra abre mais um; o Ctrl+J com o painel vazio abre o
//! primeiro. O "×" (ou o `exit`) encerra o shell, pelo id do pty no guardião dele.
//!
//! Numa janela de conversa (`janela_conversa.rs`), o botão do terminal da barra abre um na pasta da sessão, numa aba ao
//! lado dela. Fechar a janela encerra os dela; fechar o app, não: eles voltam na próxima janela da pasta.

use super::Conversa;
use crate::painel::Aba;
use gpui::{Context, Entity, Window};
use terminal::TerminalView;

/// Um terminal comum aberto no painel (ou numa janela de conversa).
pub(super) struct ShellAberto {
    pub id: String,
    pub vista: Entity<TerminalView>,
    pub cwd: String,
    /// Já apareceu vivo na lista dos terminais: daí em diante, sumir dela (ou sair) fecha a aba, como o `exit`.
    pub visto: bool,
}

impl Conversa {
    /// O terminal comum à vista (a aba dele escolhida).
    pub(super) fn shell_visto(&self) -> Option<&ShellAberto> {
        let id = self.shell_atual.as_deref()?;
        self.shells.iter().find(|s| s.id == id)
    }

    /// O nome da aba de um terminal comum: a pasta em que ele abriu.
    pub(super) fn nome_do_shell(&self, id: &str, cx: &gpui::App) -> String {
        let cwd = self.shells.iter().find(|s| s.id == id).map(|s| s.cwd.clone()).or_else(|| {
            let esc = self.escritorio.as_ref()?;
            esc.read(cx).snapshot.ptys.iter().find(|p| p.id == id).map(|p| p.cwd.clone())
        });
        cwd.map(|c| crate::painel::nome_da_pasta(&c)).filter(|n| !n.is_empty()).unwrap_or_else(|| "terminal".into())
    }

    /// A pasta do terminal à vista (a dica da aba).
    pub(super) fn pasta_do_shell(&self, id: &str) -> Option<String> {
        self.shells.iter().find(|s| s.id == id).map(|s| s.cwd.clone())
    }

    /// O "+" do painel e o Ctrl+J com o painel vazio: um terminal novo na pasta do projeto aberto na IDE (sem projeto,
    /// na pasta pessoal). Não precisa de agente.
    pub fn novo_shell_no_projeto(&mut self, cx: &mut Context<Self>) {
        let (cwd, conta) = match self.pasta_nova.clone() {
            Some(f) => f(cx),
            None => (nucleo::caminhos::casa(), None),
        };
        self.novo_shell(cwd, conta, cx);
    }

    /// Um terminal novo na pasta dada, à vista.
    pub fn novo_shell(&mut self, cwd: String, conta: Option<String>, cx: &mut Context<Self>) {
        let Some(s) = self.sessoes_do_app(cx) else {
            self.msg = Some((tr!("O terminal só abre com o app lendo o ~/.claude (sem os modos de desenvolvimento).").into(), true));
            cx.notify();
            return;
        };
        let pasta = self.pasta_da_janela();
        cx.spawn(async move |this, cx| {
            let s2 = s.clone();
            let r = cx.background_executor().spawn(async move { s2.criar_shell(&cwd, conta.as_deref(), None, None) }).await;
            // a janela fechou antes de o terminal abrir: ele não fica rodando sem lugar
            if pasta.is_some() && this.upgrade().is_none() {
                if let Ok(p) = r {
                    let _ = s.fechar(&p.id);
                }
                return;
            }
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                match r {
                    Ok(p) => {
                        c.msg = None;
                        if let Some(pasta) = &pasta {
                            crate::janela_conversa::guardar_shell(&p.id, pasta, cx.entity().downgrade(), cx);
                        }
                        let vista = crate::terminal_ui::abrir(s, p.id.clone(), Some(p.cwd.clone()), cx);
                        c.shells.push(ShellAberto { id: p.id.clone(), vista, cwd: p.cwd.clone(), visto: false });
                        c.abrir_aba(Aba::Shell(p.id.clone()), cx);
                        c.shell_atual = Some(p.id);
                        c.focar_pendente = true;
                    }
                    Err(e) => c.msg = Some((trf!("O terminal não abriu: {e}", e = e.mensagem), true)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Numa janela de conversa, a pasta da conversa dela (por ela, os terminais comuns voltam depois de o app fechar).
    fn pasta_da_janela(&self) -> Option<String> {
        self.fora?;
        self.agente.as_ref().map(crate::modelo::pasta_do_agente)
    }

    /// Os terminais comuns da pasta que estavam numa janela quando o app fechou ganham a aba nesta (a sessão continua à
    /// vista).
    fn retomar_shells_da_pasta(&mut self, cx: &mut Context<Self>) {
        let Some(pasta) = self.pasta_da_janela() else { return };
        for id in crate::janela_conversa::shells_sem_janela(&pasta, cx) {
            self.garantir_vista_do_shell(&id, cx);
            if self.shells.iter().any(|s| s.id == id) {
                crate::janela_conversa::guardar_shell(&id, &pasta, cx.entity().downgrade(), cx);
                self.abrir_aba(Aba::Shell(id), cx);
            }
        }
    }

    /// A janela de conversa fechou: os terminais comuns dela acabam junto (com o app fechando, continuam).
    pub fn encerrar_shells_da_janela(&mut self, cx: &mut gpui::App) {
        if self.shells.is_empty() || crate::janela_conversa::saindo(cx) {
            return;
        }
        let sessoes = self.sessoes_do_app(cx);
        for s in std::mem::take(&mut self.shells) {
            crate::janela_conversa::esquecer_shell(&s.id, cx);
            if let Some(x) = &sessoes {
                // aqui mesmo: sem a bandeja, a última janela fechada fecha o app em seguida
                let _ = x.fechar(&s.id);
            }
        }
    }

    /// A vista de um terminal que já roda (um guardado de antes do app fechar), se ele está vivo na lista.
    pub(super) fn garantir_vista_do_shell(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.shells.iter().any(|s| s.id == id) {
            return;
        }
        let Some(esc) = self.escritorio.clone() else { return };
        let Some(p) = esc.read(cx).snapshot.ptys.iter().find(|p| p.id == id && p.shell && p.exited_at.is_none()).cloned() else { return };
        let Some(s) = self.sessoes_do_app(cx) else { return };
        let vista = crate::terminal_ui::abrir(s, p.id.clone(), Some(p.cwd.clone()), cx);
        self.shells.push(ShellAberto { id: p.id.clone(), vista, cwd: p.cwd, visto: true });
    }

    /// Encerra o shell (pelo id do pty, no guardião dele) e tira a vista e a aba.
    pub(super) fn encerrar_shell(&mut self, id: &str, cx: &mut Context<Self>) {
        self.shells.retain(|s| s.id != id);
        self.painel.retain(|a| *a != Aba::Shell(id.to_string()));
        if self.shell_atual.as_deref() == Some(id) {
            self.shell_atual = None;
        }
        if self.fora.is_some() {
            crate::janela_conversa::esquecer_shell(id, cx);
        }
        if let Some(s) = self.sessoes_do_app(cx) {
            let id = id.to_string();
            cx.background_executor()
                .spawn(async move {
                    let _ = s.fechar(&id);
                })
                .detach();
        }
    }

    /// Acompanha os terminais comuns na lista dos terminais: o que saiu (`exit`) fecha a aba; os guardados de antes do
    /// app fechar ganham a vista quando aparecem vivos, e os que não aparecem em 20 s saem das abas.
    pub(super) fn sincronizar_shells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fora.is_some() {
            self.retomar_shells_da_pasta(cx);
        } else if !self.encaixada() {
            return;
        }
        let Some(esc) = self.escritorio.clone() else { return };
        let ptys = esc.read(cx).snapshot.ptys.clone();
        let mut sairam = Vec::new();
        for s in &mut self.shells {
            match ptys.iter().find(|p| p.id == s.id) {
                Some(p) if p.exited_at.is_none() => s.visto = true,
                Some(_) => sairam.push(s.id.clone()),
                None if s.visto => sairam.push(s.id.clone()),
                None => {}
            }
        }
        for id in sairam {
            self.fechar_aba(Aba::Shell(id), window, cx);
        }
        let guardados: Vec<String> = self
            .painel
            .iter()
            .filter_map(|a| if let Aba::Shell(id) = a { Some(id.clone()) } else { None })
            .filter(|id| !self.shells.iter().any(|s| s.id == *id))
            .collect();
        let mut mudou = false;
        for id in guardados {
            if ptys.iter().any(|p| p.id == id && p.shell && p.exited_at.is_none()) {
                self.garantir_vista_do_shell(&id, cx);
            } else if self.nasceu.elapsed() > std::time::Duration::from_secs(20) {
                self.painel.retain(|a| *a != Aba::Shell(id.clone()));
                mudou = true;
            }
        }
        if mudou {
            self.avisar_mudanca(cx);
        }
    }

    /// Para os testes: põe um terminal comum (sem processo) no painel (ou na janela de conversa), à vista.
    #[cfg(test)]
    pub fn por_shell_de_teste(&mut self, id: String, vista: Entity<TerminalView>, cx: &mut Context<Self>) {
        if let Some(pasta) = self.pasta_da_janela() {
            crate::janela_conversa::guardar_shell(&id, &pasta, cx.entity().downgrade(), cx);
        }
        self.shells.push(ShellAberto { id: id.clone(), vista, cwd: "/tmp/projeto".into(), visto: false });
        self.abrir_aba(Aba::Shell(id.clone()), cx);
        self.shell_atual = Some(id);
        cx.notify();
    }
}
