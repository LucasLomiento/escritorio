//! O que os testes da janela (`principal/testes_busca.rs`) precisam mexer por dentro da conversa.

use super::*;

impl Conversa {
    /// Um terminal comum (sem processo) nas abas do painel; à vista ou não.
    pub fn por_shell_de_teste(&mut self, id: &str, vista: Entity<TerminalView>, a_vista: bool, cx: &mut Context<Self>) {
        self.shells.push(ShellAberto { id: id.into(), vista, nome: "teste".into(), cwd: String::new(), conta: None, visto: false, programa: None, restaurado: false });
        self.abrir_aba(crate::painel::Aba::Shell(id.into()), cx);
        if a_vista {
            self.shell_atual = Some(id.into());
        }
        cx.notify();
    }

    /// A aba do editor de um terminal comum (sem processo), com a vista dada, na pasta `cwd`.
    pub fn terminal_do_editor_de_teste(&mut self, id: &str, cwd: &str, vista: Entity<TerminalView>) {
        self.lugar = Lugar::Editor;
        self.so_terminal = true;
        self.shells.push(ShellAberto { id: id.into(), vista, nome: crate::painel::nome_da_pasta(cwd), cwd: cwd.into(), conta: None, visto: false, programa: None, restaurado: false });
        self.shell_atual = Some(id.into());
    }

    /// O shell à vista (`None`: a sessão do Claude).
    pub fn shell_atual_de_teste(&self) -> Option<String> {
        self.shell_atual.clone()
    }

    /// Liga o filtro "Só prompts": a tela do Claude mostra só a parte viva, com a conversa filtrada por cima.
    pub fn filtrar_de_teste(&mut self, cx: &mut Context<Self>) {
        self.filtro = Filtro::Prompts;
        self.aplicar_filtro_no_claude(cx);
        cx.notify();
    }

    /// A busca da conversa (a da lista, não a do terminal) está aberta?
    pub fn busca_aberta_de_teste(&self) -> bool {
        self.busca_aberta
    }
}
