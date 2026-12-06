//! Onde as sessões do Claude (o terminal do Claude ou a conversa nativa) abrem na janela, como a extensão do Claude
//! no VS Code: uma aba na área dos editores da IDE, uma aba do painel embaixo da IDE ou uma janela solta por cima dela
//! (os terminais comuns ficam sempre no painel). Só a lógica: a escolha guardada nas preferências (com a de antes,
//! `terminalEmbaixo`, valendo enquanto não houver a nova) e o lugar de fato (a aba do editor precisa da IDE aberta).
//! Onde cada sessão está fica com a principal (`principal/lugares.rs`).

/// O lugar de uma sessão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lugar {
    /// Uma aba na área dos editores da IDE (em qualquer grupo).
    Editor,
    /// Uma aba do painel embaixo da IDE, junto dos terminais comuns (como o painel do VS Code).
    Embaixo,
    /// A janela solta por cima da IDE (móvel, redimensionável e maximizável; uma sessão por vez).
    Janela,
}

impl Lugar {
    /// Na ordem do menu "Mover para" e das Configurações.
    pub const TODOS: [Lugar; 3] = [Lugar::Editor, Lugar::Embaixo, Lugar::Janela];

    /// A chave gravada nas preferências.
    pub fn chave(self) -> &'static str {
        match self {
            Lugar::Editor => "editor",
            Lugar::Embaixo => "embaixo",
            Lugar::Janela => "janela",
        }
    }

    pub fn de_chave(s: &str) -> Option<Lugar> {
        Lugar::TODOS.into_iter().find(|l| l.chave() == s)
    }

    /// O nome no menu e nas Configurações.
    pub fn nome(self) -> &'static str {
        match self {
            Lugar::Editor => tr!("Aba do editor"),
            Lugar::Embaixo => tr!("Painel de baixo"),
            Lugar::Janela => tr!("Janela solta"),
        }
    }

    /// O ícone (do gpui-kit) do lugar.
    pub fn icone(self) -> &'static str {
        match self {
            Lugar::Editor => "panels-top-left",
            Lugar::Embaixo => "panel-bottom",
            Lugar::Janela => "picture-in-picture-2",
        }
    }
}

/// O lugar guardado: a chave nova (`lugarConversa`); sem ela ou com uma que esta versão não conhece, o da preferência
/// de antes (`terminalEmbaixo`: o painel embaixo ou a janela solta), para ninguém perder a escolha ao atualizar.
pub fn do_guardado(chave: &str, terminal_embaixo: bool) -> Lugar {
    Lugar::de_chave(chave).unwrap_or(if terminal_embaixo { Lugar::Embaixo } else { Lugar::Janela })
}

/// O valor da preferência de antes que combina com o lugar (uma versão antiga, lendo o arquivo, abre a aba do editor
/// no painel embaixo, o mais parecido).
pub fn terminal_embaixo(l: Lugar) -> bool {
    l != Lugar::Janela
}

/// Onde a conversa fica de fato: na aba do editor só com a IDE aberta (sem nenhuma sala escolhida, no painel embaixo).
pub fn efetivo(escolhido: Lugar, com_ide: bool) -> Lugar {
    if escolhido == Lugar::Editor && !com_ide { Lugar::Embaixo } else { escolhido }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn chave_ida_e_volta() {
        for l in Lugar::TODOS {
            assert_eq!(Lugar::de_chave(l.chave()), Some(l));
        }
        assert_eq!(Lugar::de_chave(""), None);
        assert_eq!(Lugar::de_chave("outro"), None);
    }

    #[test]
    fn preferencia_de_antes_continua_valendo() {
        // sem a chave nova (as preferências de uma versão anterior): o que estava no terminalEmbaixo
        assert_eq!(do_guardado("", true), Lugar::Embaixo);
        assert_eq!(do_guardado("", false), Lugar::Janela);
        // uma chave que esta versão não conhece também
        assert_eq!(do_guardado("lateral", false), Lugar::Janela);
        // com a chave nova, ela manda
        assert_eq!(do_guardado("editor", false), Lugar::Editor);
        assert_eq!(do_guardado("janela", true), Lugar::Janela);
        // e a de antes acompanha (a aba do editor vira o painel embaixo numa versão antiga)
        assert!(terminal_embaixo(Lugar::Editor));
        assert!(terminal_embaixo(Lugar::Embaixo));
        assert!(!terminal_embaixo(Lugar::Janela));
    }

    #[test]
    fn aba_do_editor_precisa_da_ide() {
        assert_eq!(efetivo(Lugar::Editor, true), Lugar::Editor);
        assert_eq!(efetivo(Lugar::Editor, false), Lugar::Embaixo);
        assert_eq!(efetivo(Lugar::Janela, false), Lugar::Janela);
        assert_eq!(efetivo(Lugar::Embaixo, true), Lugar::Embaixo);
    }
}
