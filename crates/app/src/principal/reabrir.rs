//! "Reabrir aba fechada" (Ctrl+Shift+T), como no VS Code: a última aba fechada do editor volta no grupo e na posição de
//! antes (as abas fechadas ficam na IDE, `ide/vista/fechadas.rs`).

use super::*;
use crate::ide::Fechada;

impl Principal {
    /// Ctrl+Shift+T (de qualquer foco da janela, como no VS Code): a última aba fechada do editor.
    pub(super) fn reabrir_aba_fechada(&mut self, cx: &mut Context<Self>) {
        self.reabrir_no_editor(cx);
    }

    /// A última aba fechada do editor volta no grupo e na posição de antes: o arquivo (o que sumiu do disco é pulado) e
    /// a conversa do agente, se a sessão ainda existir (vinda de onde estiver).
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
            }
        }
        cx.notify();
    }
}
