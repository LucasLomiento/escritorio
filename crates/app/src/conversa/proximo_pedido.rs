//! A sugestão de próximo pedido na caixa da conversa nativa (Configurações > Sessões > Sugestões de próximo pedido):
//! com o `--prompt-suggestions`, o Claude Code prevê, depois de cada turno, o que você vai pedir em seguida (o
//! `prompt_suggestion`, guardado no estado da sessão). Com a caixa vazia, ele parado e nenhum menu de "/" ou "@"
//! aberto, a caixa mostra a sugestão apagada no lugar do texto de sempre, com "Tab para usar"; o Tab a põe na caixa
//! (com o cursor no fim, sem mandar). Escrever qualquer coisa a esconde (a caixa deixa de estar vazia).
//!
//! Sai quando um turno começa, quando uma mensagem é mandada e quando a sessão acaba (`sessoes::nativo::protocolo`);
//! aqui, também o que você mandou pela caixa (até um comando que o app trata, como o `/model`) a dispensa.

use super::Conversa;
use gpui::{Context, Keystroke, Window};
use nucleo::tipos::NativoEstado;

/// Caracteres mostrados da sugestão no lugar do texto da caixa vazia (o Tab põe ela inteira).
const MOSTRAR_MAX: usize = 300;

/// O que a caixa vazia está vendo agora.
#[derive(Clone, Copy, Debug, Default)]
pub struct Caixa<'a> {
    /// A preferência ligada.
    pub ligada: bool,
    /// Nada digitado.
    pub vazia: bool,
    /// O menu de "/" ou de "@" aberto.
    pub menu_aberto: bool,
    /// Há mensagem desta sessão esperando na fila do app.
    pub segurando: bool,
    /// A sugestão que você já dispensou mandando outra coisa (até o estado dela sair).
    pub dispensada: Option<&'a str>,
}

/// A sugestão que a caixa mostra agora: com a preferência ligada, a caixa vazia, sem menu aberto, ele parado (sem
/// turno, sem nada na fila dele nem na do app) e a sessão viva.
pub fn visivel<'a>(est: Option<&'a NativoEstado>, c: Caixa<'_>) -> Option<&'a str> {
    let est = est?;
    if !c.ligada || !c.vazia || c.menu_aberto || c.segurando || est.ocupado || !est.fila.is_empty() || est.encerrado.is_some() {
        return None;
    }
    let s = est.sugestao.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
    (c.dispensada.map(str::trim) != Some(s)).then_some(s)
}

/// O Tab sozinho (sem Shift, Ctrl, Alt nem a tecla do sistema): o que aceita a sugestão.
pub fn tecla_aceita(k: &Keystroke) -> bool {
    k.key == "tab" && !k.modifiers.modified()
}

/// A sugestão numa linha só, para o lugar do texto da caixa vazia (as quebras viram espaço; comprida, cortada).
pub fn em_uma_linha(s: &str) -> String {
    let uma = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if uma.chars().count() <= MOSTRAR_MAX {
        return uma;
    }
    let mut c: String = uma.chars().take(MOSTRAR_MAX).collect();
    c.push('…');
    c
}

/// A posição do fim do texto (linha e coluna, em caracteres), para o cursor depois de aceitar.
pub fn fim_do_texto(s: &str) -> (u32, u32) {
    let linha = s.matches('\n').count() as u32;
    let coluna = s.rsplit('\n').next().unwrap_or("").chars().count() as u32;
    (linha, coluna)
}

/// O texto que o Tab põe na caixa: a sugestão (aparada), só com a caixa vazia.
pub fn aceitar(caixa: &str, sugestao: Option<&str>) -> Option<String> {
    let s = sugestao.map(str::trim).filter(|s| !s.is_empty())?;
    caixa.is_empty().then(|| s.to_string())
}

/// O estado novo da sessão: sem sugestão, a dispensada também sai (a próxima, mesmo igual, aparece).
pub fn dispensada_depois(dispensada: Option<String>, est: Option<&NativoEstado>) -> Option<String> {
    dispensada.filter(|_| est.is_some_and(|e| e.sugestao.is_some()))
}

impl Conversa {
    /// A sugestão que a caixa mostra agora (ver [`visivel`]).
    pub(super) fn proximo_pedido(&self, cx: &gpui::App) -> Option<String> {
        let caixa = self.caixa.as_ref()?;
        let pty = self.pty.as_ref().filter(|p| p.nativo && p.exited_at.is_none())?;
        let c = Caixa {
            ligada: crate::preferencias::Preferencias::global(cx).sugestoes_de_pedido,
            vazia: caixa.read(cx).value().is_empty(),
            menu_aberto: self.sug.is_some(),
            segurando: super::fila::tem_da(cx, &pty.id),
            dispensada: self.sugestao_dispensada.as_deref(),
        };
        visivel(self.estado.as_ref(), c).map(str::to_string)
    }

    /// Você mandou algo pela caixa: a sugestão de agora não aparece mais (até o Claude mandar outra).
    pub(super) fn dispensar_proximo_pedido(&mut self) {
        self.sugestao_dispensada = self.estado.as_ref().and_then(|e| e.sugestao.clone());
    }

    /// O Tab com a sugestão à vista: ela vai para a caixa, com o cursor no fim (não manda). `false`: não havia.
    pub(super) fn aceitar_proximo_pedido(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // a tecla do modo (se você pôs o Tab nela) continua trocando o modo
        if !tecla_aceita(k) || crate::atalhos::bate(cx, crate::atalhos::Acao::TrocarModo, k) {
            return false;
        }
        let Some(caixa) = self.caixa.clone() else { return false };
        let sugestao = self.proximo_pedido(cx);
        let atual = caixa.read(cx).value().to_string();
        let Some(texto) = aceitar(&atual, sugestao.as_deref()) else { return false };
        let (linha, coluna) = fim_do_texto(&texto);
        caixa.update(cx, |c, cx| {
            c.set_value(texto, window, cx);
            c.set_cursor_position(gpui_kit::component::input::Position::new(linha, coluna), window, cx);
        });
        cx.notify();
        true
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use nucleo::tipos::NativoNaFila;

    fn est(sugestao: Option<&str>) -> NativoEstado {
        NativoEstado { sugestao: sugestao.map(str::to_string), ..Default::default() }
    }

    fn pronta() -> Caixa<'static> {
        Caixa { ligada: true, vazia: true, ..Default::default() }
    }

    #[test]
    fn aparece_so_com_a_caixa_vazia_ele_parado_e_sem_menu() {
        let e = est(Some("  rode os testes "));
        assert_eq!(visivel(Some(&e), pronta()), Some("rode os testes"));
        // sem estado, sem sugestão, vazia ou só espaços
        assert_eq!(visivel(None, pronta()), None);
        assert_eq!(visivel(Some(&est(None)), pronta()), None);
        assert_eq!(visivel(Some(&est(Some("  "))), pronta()), None);
        // a preferência desligada, algo digitado, o menu de "/" ou "@" aberto, mensagem na fila do app
        assert_eq!(visivel(Some(&e), Caixa { ligada: false, ..pronta() }), None);
        assert_eq!(visivel(Some(&e), Caixa { vazia: false, ..pronta() }), None);
        assert_eq!(visivel(Some(&e), Caixa { menu_aberto: true, ..pronta() }), None);
        assert_eq!(visivel(Some(&e), Caixa { segurando: true, ..pronta() }), None);
        // ele trabalhando, com mensagem na fila dele, ou a sessão acabada
        assert_eq!(visivel(Some(&NativoEstado { ocupado: true, ..e.clone() }), pronta()), None);
        let fila = vec![NativoNaFila { id: "f1".into(), texto: "x".into(), imagens: 0 }];
        assert_eq!(visivel(Some(&NativoEstado { fila, ..e.clone() }), pronta()), None);
        assert_eq!(visivel(Some(&NativoEstado { encerrado: Some(0), ..e.clone() }), pronta()), None);
        // dispensada (você mandou outra coisa): só uma diferente aparece
        assert_eq!(visivel(Some(&e), Caixa { dispensada: Some("rode os testes"), ..pronta() }), None);
        assert_eq!(visivel(Some(&e), Caixa { dispensada: Some("outra"), ..pronta() }), Some("rode os testes"));
    }

    #[test]
    fn dispensada_sai_quando_a_sugestao_sai() {
        let d = Some("rode os testes".to_string());
        assert_eq!(dispensada_depois(d.clone(), Some(&est(Some("rode os testes")))), d);
        assert_eq!(dispensada_depois(d.clone(), Some(&est(None))), None);
        assert_eq!(dispensada_depois(d, None), None);
        assert_eq!(dispensada_depois(None, Some(&est(Some("x")))), None);
    }

    #[test]
    fn tab_sozinho_aceita_e_poe_a_sugestao_com_o_cursor_no_fim() {
        let t = |s: &'static str| Keystroke::parse(s).unwrap();
        assert!(tecla_aceita(&t("tab")));
        // o Shift+Tab (o modo), o Ctrl+Tab e o Alt+Tab ficam como estão; outras teclas também
        for outra in ["shift-tab", "ctrl-tab", "alt-tab", "enter", "right", "a"] {
            assert!(!tecla_aceita(&t(outra)), "{outra}");
        }
        assert_eq!(aceitar("", Some("  rode os testes\n")).as_deref(), Some("rode os testes"));
        // algo digitado, sem sugestão ou vazia: o Tab segue o caminho de sempre
        assert_eq!(aceitar("r", Some("rode os testes")), None);
        assert_eq!(aceitar("", None), None);
        assert_eq!(aceitar("", Some("   ")), None);
        assert_eq!(fim_do_texto("rode os testes"), (0, 14));
        assert_eq!(fim_do_texto("linha um\nação"), (1, 4));
        assert_eq!(fim_do_texto(""), (0, 0));
    }

    #[test]
    fn mostrada_numa_linha_e_cortada() {
        assert_eq!(em_uma_linha("rode\n  os   testes "), "rode os testes");
        let longa = "a".repeat(MOSTRAR_MAX + 10);
        let m = em_uma_linha(&longa);
        assert_eq!(m.chars().count(), MOSTRAR_MAX + 1);
        assert!(m.ends_with('…'));
    }
}
