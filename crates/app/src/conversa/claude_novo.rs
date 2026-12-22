//! O aviso de Claude Code atualizado: o executável mudou (`npm install -g`, `claude update`) depois que a sessão
//! nativa à vista abriu. Ela continua com a versão de antes (os modelos novos não aparecem no seletor) até abrir de
//! novo: "Reabrir agora" reabre a mesma conversa com a versão nova; "Agora não" esconde o aviso desta sessão.

use super::{botao_do_aviso, Conversa};
use crate::tema::Tema;
use gpui::{div, px, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled};
use std::time::{Duration, Instant};

/// De quanto em quanto tempo a data do executável é conferida (é só ler a data do arquivo).
const PASSO: Duration = Duration::from_secs(15);

/// O que a conversa sabe do executável para a sessão à vista: o pty, quando conferiu e se ele mudou depois dela.
#[derive(Default)]
pub(super) struct ClaudeNovo {
    conferido: Option<(String, Instant, bool)>,
    /// A sessão em que você disse "Agora não".
    dispensado: Option<String>,
}

impl Conversa {
    /// O Claude Code mudou depois que a sessão nativa à vista abriu? (Confere a data do executável a cada `PASSO`.)
    pub(super) fn claude_atualizado(&mut self) -> bool {
        let Some((id, s)) = self.nativa() else { return false };
        if self.claude_novo.dispensado.as_deref() == Some(id.as_str()) {
            return false;
        }
        if let Some((p, quando, mudou)) = &self.claude_novo.conferido
            && *p == id
            && quando.elapsed() < PASSO
        {
            return *mudou;
        }
        let desde = self.pty.as_ref().map(|p| p.started_at).unwrap_or(0);
        let mudou = desde > 0 && s.claude_mudou_depois(desde);
        self.claude_novo.conferido = Some((id, Instant::now(), mudou));
        mudou
    }

    /// O aviso, em cima da caixa, com "Reabrir agora" e "Agora não".
    pub(super) fn aviso_claude_novo(&mut self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.claude_atualizado() {
            return None;
        }
        Some(
            div()
                .debug_selector(|| "aviso-claude-novo".into())
                .px(px(16.))
                .pt(px(6.))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .text_color(t.st_esperando)
                .child(tr!("O Claude Code foi atualizado depois que esta sessão abriu. Reabra para usar a versão nova (com os modelos novos)."))
                .child(botao_do_aviso("nat-claude-novo", tr!("Reabrir agora"), t).on_click(cx.listener(|this, _, _, cx| {
                    this.claude_novo.conferido = None;
                    this.abrir_de_novo(|s, id| s.reabrir(id), cx);
                })))
                .child(botao_do_aviso("nat-claude-novo-depois", tr!("Agora não"), t).on_click(cx.listener(|this, _, _, cx| {
                    this.claude_novo.dispensado = this.pty.as_ref().map(|p| p.id.clone());
                    cx.notify();
                })))
                .into_any_element(),
        )
    }
}
