//! Os terminais comuns na área dos editores, como o "Move Terminal into Editor Area" do VS Code, e "Reabrir aba
//! fechada" (Ctrl+Shift+T). O terminal muda de lugar inteiro (a vista, com o histórico, e o processo): do painel de
//! baixo para uma aba do editor (arrastando a aba, ou "Mover para o editor" no botão direito) e de volta (arrastando a
//! aba do editor para o painel, ou "Mover para o painel"). Num grupo dividido, só o terminal ativo vai. As abas de
//! terminal do editor ficam lembradas por sala com as outras (`ide/vista/lembrar.rs`) e voltam enquanto o shell
//! existir. "Rodar no terminal" continua mirando o terminal do painel (`rodar_no_painel`).

use super::lugares::criar_terminal_do_editor;
use super::*;
use crate::conversa::Conversa;
use crate::ide::Fechada;
use crate::painel::{Aba, TerminalGuardado};

impl Principal {
    /// "Mover para o editor" (do painel) e "Mover para o painel" (da aba do editor), no botão direito da aba do terminal.
    pub(super) fn mover_terminal(&mut self, pty: String, lugar: Lugar, cx: &mut Context<Self>) {
        match lugar {
            Lugar::Editor => self.terminal_para_o_editor(pty, None, cx),
            Lugar::Embaixo => self.terminal_para_o_painel(pty, None, cx),
            // o terminal comum não vai para a janela solta
            Lugar::Janela => {}
        }
    }

    /// O terminal do painel (na aba dividida, o ativo dela) vira uma aba da área dos editores: no grupo e na ordem
    /// `pos` (o lugar onde a aba foi solta) ou no fim do grupo em foco, à frente e com o teclado nele. O painel que fica
    /// sem aba nenhuma fecha.
    pub(super) fn terminal_para_o_editor(&mut self, pty: String, pos: Option<(usize, usize)>, cx: &mut Context<Self>) {
        let Some((_, ide)) = self.ide.clone() else { return };
        let Some(m) = self.painel.update(cx, |c, cx| c.soltar_shell(&pty, cx)) else { return };
        let c = criar_terminal_do_editor(self.escritorio.clone(), self.eu.clone(), cx);
        c.update(cx, |c, cx| c.receber_shell(m, None, cx));
        ide.update(cx, |i, cx| i.abrir_terminal(c, pos, cx));
        if !self.painel.read(cx).tem_terminal(cx) {
            self.painel_aberto = false;
        }
        cx.notify();
    }

    /// O terminal da aba do editor volta para o painel, antes da aba `antes` (`None`: no fim), à vista. O painel abre.
    pub(super) fn terminal_para_o_painel(&mut self, pty: String, antes: Option<Aba>, cx: &mut Context<Self>) {
        let Some((_, ide)) = self.ide.clone() else { return };
        let Some(c) = ide.update(cx, |i, cx| i.tirar_terminal(&pty, cx)) else { return };
        let Some(m) = c.update(cx, |c, cx| c.soltar_shell(&pty, cx)) else { return };
        self.painel_aberto = true;
        self.painel.update(cx, |p, cx| p.receber_shell(m, antes, cx));
        cx.notify();
    }

    /// A conversa para a aba guardada de um terminal comum que volta com as abas da sala, com o que se guardou dele:
    /// ela espera o shell aparecer vivo na lista ou, se ele não existir mais, abre um novo igual no lugar
    /// (`conversa/restaurar.rs`). `None` (não volta): o terminal está no painel de baixo, ou não existe mais (a lista já
    /// veio) com "Restaurar terminais ao abrir o app" desligado. A IDE pede no desenho dela: aqui não se mexe nela.
    pub(super) fn terminal_guardado_para_o_editor(&mut self, pty: String, g: TerminalGuardado, cx: &mut Context<Self>) -> Option<Entity<Conversa>> {
        let painel = self.painel.read(cx);
        if crate::painel::todos_os_terminais(&painel.painel, &painel.divisoes).contains(&pty) {
            return None;
        }
        let pronta = self.escritorio.read(cx).terminais_prontos || !painel.recem_aberta();
        let vivo = self.escritorio.read(cx).snapshot.ptys.iter().any(|p| p.id == pty && p.shell && p.exited_at.is_none());
        if crate::painel::decidir(vivo, pronta, crate::preferencias::Preferencias::global(cx).restaurar_terminais) == crate::painel::Decisao::Sai {
            return None;
        }
        let c = criar_terminal_do_editor(self.escritorio.clone(), self.eu.clone(), cx);
        // nos testes, o terminal novo nasce sem processo, com o próximo número dos do painel
        #[cfg(test)]
        self.numerar_terminal_de_teste(&c, cx);
        c.update(cx, |c, cx| c.esperar_shell(pty, g, cx));
        Some(c)
    }

    /// Ao fechar o app: as últimas linhas dos terminais abertos (no painel e nas abas do editor da sala), para um que
    /// não existir mais ao reabrir mostrar o fim do de antes.
    pub(super) fn guardar_telas_dos_terminais(&self, cx: &gpui::App) {
        let mut telas: std::collections::HashMap<String, Vec<String>> = self.painel.read(cx).telas_dos_terminais(cx).into_iter().collect();
        if let Some((_, ide)) = &self.ide {
            for (_, c) in ide.read(cx).terminais() {
                telas.extend(c.read(cx).telas_dos_terminais(cx));
            }
        }
        crate::conversa::restaurar::guardar_telas(&telas);
    }

    /// O terminal da aba do editor saiu (`exit`) ou o guardado não voltou: a aba sai.
    pub(super) fn terminal_do_editor_saiu(&mut self, c: gpui::WeakEntity<Conversa>, cx: &mut Context<Self>) {
        if let (Some(c), Some((_, ide))) = (c.upgrade(), self.ide.clone()) {
            ide.update(cx, |i, cx| i.tirar_vista(&c, cx));
        }
        cx.notify();
    }

    /// Ctrl+Shift+T (de qualquer foco da janela, como no VS Code): com o teclado num terminal do painel aberto (ou sem a
    /// IDE), o último terminal fechado no painel volta, novo; senão, a última aba fechada do editor.
    pub(super) fn reabrir_aba_fechada(&mut self, window: &Window, cx: &mut Context<Self>) {
        let no_painel = self.painel_aberto && self.painel.read(cx).terminal_em_foco(window, cx);
        if no_painel || self.ide.is_none() {
            if self.painel.update(cx, |c, cx| c.reabrir_fechado(cx)) {
                self.painel_aberto = true;
            }
            cx.notify();
            return;
        }
        self.reabrir_no_editor(cx);
    }

    /// A última aba fechada do editor volta no grupo e na posição de antes: o arquivo (o que sumiu do disco é pulado);
    /// a conversa do agente, se a sessão ainda existir (vinda de onde estiver); o terminal, um novo na mesma pasta, com
    /// o mesmo nome e o mesmo shell.
    pub(super) fn reabrir_no_editor(&mut self, cx: &mut Context<Self>) {
        let Some((_, ide)) = self.ide.clone() else { return };
        while let Some(f) = ide.update(cx, |i, _| i.tirar_fechada()) {
            match f {
                Fechada::Arquivo { .. } => {
                    if ide.update(cx, |i, cx| i.reabrir_arquivo(f, cx)) {
                        break;
                    }
                }
                Fechada::Conversa { agente, grupo, posicao } => {
                    if !self.escritorio.read(cx).snapshot.agents.iter().any(|a| a.id == agente) {
                        continue;
                    }
                    self.selecionado = Some(agente.clone());
                    if self.onde_esta(&agente, cx) == Some(Lugar::Editor) {
                        self.abrir_agente(agente, None, cx);
                    } else {
                        self.tirar(&agente, cx);
                        self.colocar(agente, Lugar::Editor, Some((grupo, posicao)), cx);
                    }
                    break;
                }
                Fechada::Terminal { terminal, grupo, posicao } => {
                    self.novo_terminal_no_editor(terminal, Some((grupo, posicao)), cx);
                    break;
                }
            }
        }
        cx.notify();
    }

    /// Um terminal novo numa aba do editor (o reaberto): na pasta, com a conta, o nome e o shell do que fechou.
    fn novo_terminal_no_editor(&mut self, t: TerminalGuardado, pos: Option<(usize, usize)>, cx: &mut Context<Self>) {
        let Some((_, ide)) = self.ide.clone() else { return };
        let c = criar_terminal_do_editor(self.escritorio.clone(), self.eu.clone(), cx);
        // nos testes, o terminal nasce sem processo, com o próximo número dos do painel
        #[cfg(test)]
        self.numerar_terminal_de_teste(&c, cx);
        c.update(cx, |c, cx| c.abrir_shell_reaberto(t, cx));
        ide.update(cx, |i, cx| i.abrir_terminal(c, pos, cx));
    }

    /// Nos testes: o terminal novo da aba do editor nasce sem processo, com o próximo número dos do painel (`teste-N`).
    #[cfg(test)]
    fn numerar_terminal_de_teste(&mut self, c: &Entity<Conversa>, cx: &mut Context<Self>) {
        let n = self.painel.update(cx, |p, _| {
            let n = p.shells_de_teste;
            p.shells_de_teste = n.map(|n| n + 1);
            n
        });
        c.update(cx, |c, _| c.shells_de_teste = n);
    }
}
