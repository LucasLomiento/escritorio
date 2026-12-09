//! O que os testes da janela (`principal/testes_busca.rs`) precisam mexer por dentro da conversa.

use super::*;

impl Conversa {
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
