//! "Rodar no terminal" do editor da IDE (como o "Run Selected Text in Active Terminal" do VS Code): o texto vai para o
//! terminal comum ativo do painel de baixo, nunca para uma sessão do Claude. Sem terminal comum, abre um na pasta do
//! projeto (como o "+") e manda lá quando o prompt aparecer.

use super::*;

/// De quanto em quanto tempo olhar se o shell novo já apareceu e escreveu o prompt.
const PASSO: std::time::Duration = std::time::Duration::from_millis(100);
/// Quantos passos esperar o shell novo aparecer (10 s) e, depois que ele aparece, o prompt (3 s; sem prompt, manda assim
/// mesmo: o shell lê o que chegou quando começar).
const PASSOS_SHELL: usize = 100;
const PASSOS_PROMPT: usize = 30;

impl Conversa {
    /// Manda o texto para o shell à vista no painel (ou, com uma sessão do Claude à vista, para o último shell aberto,
    /// que vem para a frente). O foco fica onde está (no editor).
    pub fn rodar_no_shell(&mut self, texto: String, cx: &mut Context<Self>) {
        let alvo = self.shell_atual.clone().filter(|id| self.shells.iter().any(|s| s.id == *id)).or_else(|| self.shells.last().map(|s| s.id.clone()));
        if let Some(id) = alvo {
            let focar = self.focar_pendente;
            self.ativar(crate::painel::Aba::Shell(id.clone()), cx);
            self.focar_pendente = focar;
            if let Some(s) = self.shells.iter().find(|s| s.id == id) {
                s.vista.update(cx, |v, cx| v.rodar(&texto, cx));
            }
            return;
        }
        let antes: Vec<String> = self.shells.iter().map(|s| s.id.clone()).collect();
        self.novo_shell_no_projeto(cx);
        cx.spawn(async move |this, cx| {
            let mut apareceu: Option<usize> = None;
            for passo in 0..PASSOS_SHELL + PASSOS_PROMPT {
                cx.background_executor().timer(PASSO).await;
                let Ok(feito) = this.update(cx, |c: &mut Conversa, cx| {
                    let Some(s) = c.shells.iter().find(|s| !antes.contains(&s.id)) else { return false };
                    let desde = *apareceu.get_or_insert(passo);
                    if !s.vista.read(cx).tem_texto() && passo - desde < PASSOS_PROMPT {
                        return false;
                    }
                    s.vista.update(cx, |v, cx| v.rodar(&texto, cx));
                    true
                }) else {
                    return;
                };
                if feito || (apareceu.is_none() && passo >= PASSOS_SHELL) {
                    return;
                }
            }
        })
        .detach();
    }
}
