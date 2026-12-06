//! "Rodar no terminal" (Ctrl+Shift+Enter e o menu do editor), como o "Terminal: Run Selected Text in Active Terminal"
//! do VS Code: o trecho selecionado, ou a linha do cursor sem seleção, vai para o terminal comum ativo do painel de
//! baixo (quem leva é a principal, pelo `ao_rodar`), colado e com o Enter.

use super::*;

/// O texto que vai para o terminal: a seleção ou, sem ela, a linha `linha_cursor` (contada do 0) do documento; sem as
/// quebras de linha do fim. `None` se não há nada além de espaços.
pub(super) fn texto_para_rodar(selecionado: &str, documento: &str, linha_cursor: usize) -> Option<String> {
    let t = if selecionado.is_empty() { documento.split('\n').nth(linha_cursor)? } else { selecionado };
    let t = t.trim_end_matches(['\n', '\r']);
    (!t.trim().is_empty()).then(|| t.to_string())
}

impl Ide {
    /// O que vai para o terminal do editor ativo (a seleção ou a linha do cursor); `None` sem editor ou sem texto.
    pub(super) fn texto_do_editor_para_rodar(&self, cx: &App) -> Option<String> {
        let a = self.ativa().and_then(|i| self.abas.get(i))?;
        let (Vista::Editor(ed), None) = (&a.vista, &a.diff) else { return None };
        let st = ed.read(cx);
        texto_para_rodar(&st.selected_text().to_string(), &st.value(), st.cursor_position().line as usize)
    }

    /// O foco está no editor da aba ativa (o atalho não vale na árvore, na busca nem num terminal)?
    pub(super) fn editor_em_foco(&self, window: &Window, cx: &App) -> bool {
        let Some(a) = self.ativa().and_then(|i| self.abas.get(i)) else { return false };
        let Vista::Editor(ed) = &a.vista else { return false };
        gpui::Focusable::focus_handle(ed.read(cx), cx).contains_focused(window, cx)
    }

    /// Ctrl+Shift+Enter no editor: a seleção (ou a linha do cursor) para o terminal.
    pub(super) fn rodar_selecao(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.texto_do_editor_para_rodar(cx) {
            Some(t) => self.rodar_no_terminal(t, window, cx),
            None => self.aviso(tr!("Selecione um trecho ou ponha o cursor numa linha com texto para rodar no terminal.").into()),
        }
    }

    /// Manda o texto para o terminal comum do painel de baixo (a principal o abre, e abre um shell se não houver).
    pub(super) fn rodar_no_terminal(&mut self, texto: String, window: &mut Window, cx: &mut Context<Self>) {
        let ok = self.ao_rodar.clone().is_some_and(|f| f(texto, window, cx));
        if !ok {
            self.aviso(tr!("Não deu para abrir o terminal do painel.").into());
        }
    }
}

#[cfg(test)]
impl Ide {
    /// O editor da aba ativa (os testes põem o foco e a seleção nele).
    pub(crate) fn editor_ativo_de_teste(&self) -> Option<Entity<EditorState>> {
        match &self.abas.get(self.ativa()?)?.vista {
            Vista::Editor(ed) => Some(ed.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::texto_para_rodar;

    #[test]
    fn a_selecao_vai_como_esta() {
        let doc = "echo um\necho dois\n";
        assert_eq!(texto_para_rodar("echo dois", doc, 0).as_deref(), Some("echo dois"));
        // a quebra de linha do fim sai: o Enter vem depois da colagem
        assert_eq!(texto_para_rodar("echo um\n", doc, 0).as_deref(), Some("echo um"));
    }

    #[test]
    fn sem_selecao_vai_a_linha_do_cursor() {
        let doc = "echo um\r\n  echo dois\r\n";
        assert_eq!(texto_para_rodar("", doc, 0).as_deref(), Some("echo um"));
        // o recuo fica (o shell não liga; um bloco do Python precisa dele)
        assert_eq!(texto_para_rodar("", doc, 1).as_deref(), Some("  echo dois"));
        // linha vazia, ou depois do fim: nada
        assert_eq!(texto_para_rodar("", doc, 2), None);
        assert_eq!(texto_para_rodar("", doc, 9), None);
        assert_eq!(texto_para_rodar("   ", "x", 0).as_deref(), None);
    }

    #[test]
    fn varias_linhas_vao_juntas() {
        let sel = "cd /tmp\nls -la\n\n";
        assert_eq!(texto_para_rodar(sel, "", 0).as_deref(), Some("cd /tmp\nls -la"));
    }
}
