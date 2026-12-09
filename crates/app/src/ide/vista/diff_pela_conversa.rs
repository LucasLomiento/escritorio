//! O clique numa edição da conversa (Edit, Write, MultiEdit, NotebookEdit): abre o diff do git do arquivo, como o
//! painel de alterações; sem mudança no git (ou fora de um repositório), o arquivo na linha do trecho.

use super::{git, Ide};
use gpui::Context;

impl Ide {
    /// Abre o diff do arquivo (`rel` à raiz da IDE) se ele tem mudança no git; senão, o arquivo em `pos`. Os conflitos e
    /// os apagados abrem como arquivo (o diff deles é o do painel do git).
    pub fn abrir_diff_ou_caminho(&mut self, rel: &str, pos: Option<(u32, u32)>, cx: &mut Context<Self>) {
        let mudanca = crate::ide::relativo_seguro(rel).filter(|r| !r.is_empty()).and_then(|r| {
            self.git
                .as_ref()?
                .mudancas
                .iter()
                .find(|m| m.caminho == r && !matches!(m.tipo, git::Tipo::Conflito | git::Tipo::Apagado))
                .cloned()
        });
        match mudanca {
            Some(m) => self.abrir_diff(&m, None, true, cx),
            None => self.abrir_caminho(rel, pos, cx),
        }
    }
}
