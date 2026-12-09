//! A tecla que envia na caixa da conversa nativa (Configurações > Sessões > Tecla de enviar), como o
//! `useCtrlEnterToSend` da extensão do VS Code: com o Enter (o padrão), o Shift+Enter quebra a linha; com o Ctrl+Enter,
//! o Enter quebra a linha. O Ctrl+Enter envia nos dois. A caixa continua com o `submit_on_enter`: com o Ctrl+Enter
//! escolhido, a quebra do Enter é posta aqui (como a do ditado).

use gpui::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AoEnter {
    Enviar,
    NovaLinha,
}

/// O que o Enter (`ctrl`: com o Ctrl) faz, com o Ctrl+Enter escolhido para enviar ou não.
pub fn ao_enter(ctrl: bool, ctrl_envia: bool) -> AoEnter {
    if ctrl || !ctrl_envia { AoEnter::Enviar } else { AoEnter::NovaLinha }
}

/// A preferência agora.
pub fn ctrl_envia(cx: &App) -> bool {
    crate::preferencias::Preferencias::global(cx).enviar_com_ctrl_enter
}

/// A dica do botão de enviar.
pub fn dica_enviar(ctrl_envia: bool) -> &'static str {
    if ctrl_envia { tr!("Enviar (Ctrl+Enter) · Enter quebra a linha") } else { tr!("Enviar (Enter) · Shift+Enter quebra a linha") }
}

/// O nome da tecla que envia, para as outras dicas.
pub fn tecla(ctrl_envia: bool) -> &'static str {
    if ctrl_envia { "Ctrl+Enter" } else { "Enter" }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn enter_envia_ou_quebra_a_linha_conforme_a_preferencia() {
        // o padrão: o Enter e o Ctrl+Enter enviam
        assert_eq!(ao_enter(false, false), AoEnter::Enviar);
        assert_eq!(ao_enter(true, false), AoEnter::Enviar);
        // com o Ctrl+Enter: o Enter quebra a linha
        assert_eq!(ao_enter(false, true), AoEnter::NovaLinha);
        assert_eq!(ao_enter(true, true), AoEnter::Enviar);
        assert_eq!(tecla(true), "Ctrl+Enter");
        assert_eq!(dica_enviar(false), "Enviar (Enter) · Shift+Enter quebra a linha");
    }
}
