//! A fila do Bullpen na conversa nativa: o que você manda com o Claude trabalhando fica aqui, no app, e só vai para o
//! Claude Code quando o turno acaba (uma de cada vez, na ordem). Enquanto espera, cada mensagem tem três botões: mandar
//! agora (vai já para o Claude Code, que a lê no meio do trabalho, como antes), editar (volta para a caixa e sai da fila)
//! e tirar da fila.
//!
//! Por que no app: o que é escrito na entrada do Claude Code (stream-json) não volta mais; o modo estruturado não tem
//! como tirar ou trocar uma mensagem já entregue. As que já foram para ele aparecem como antes (⏳, sem botões), até ele
//! ler.
//!
//! Cada mensagem guarda a sessão (o pty) para onde vai: a conversa pode passar a mostrar outro agente (o painel de
//! baixo) e a mensagem continua indo para a sessão certa, sem aparecer na do outro.

use super::{Conversa, CoresTerm};
use crate::tema::Tema;
use gpui::{div, px, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nucleo::tipos::NativoEstado;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Depois de entregar uma, quanto esperar o Claude aparecer trabalhando antes de mandar a próxima.
const ESPERA_ENTREGA: Duration = Duration::from_secs(5);
/// De quanto em quanto tempo a fila confere se o turno acabou.
const PASSO: Duration = Duration::from_millis(400);

/// Uma mensagem segura no app: a sessão (o id do pty), o texto e as imagens (com a miniatura, que volta para a caixa
/// ao editar).
pub struct Segurada {
    pub id: u64,
    pub pty: String,
    pub texto: String,
    pub anexos: Vec<(sessoes::Imagem, Arc<gpui::Image>)>,
}

#[derive(Default)]
pub struct FilaLocal {
    pub itens: Vec<Segurada>,
    seq: u64,
    /// Quando a última saiu daqui para o Claude: a próxima espera ele aparecer trabalhando (ou `ESPERA_ENTREGA`).
    entregue_em: Option<Instant>,
    /// O vigia que entrega quando o turno acaba (vive enquanto houver mensagem esperando).
    tarefa: Option<gpui::Task<()>>,
}

impl FilaLocal {
    pub fn segurar(&mut self, pty: &str, texto: String, anexos: Vec<(sessoes::Imagem, Arc<gpui::Image>)>) -> u64 {
        self.seq += 1;
        self.itens.push(Segurada { id: self.seq, pty: pty.to_string(), texto, anexos });
        self.seq
    }

    /// Tira a mensagem `id` da fila (para mandar agora, editar ou só tirar).
    pub fn tirar(&mut self, id: u64) -> Option<Segurada> {
        let i = self.itens.iter().position(|s| s.id == id)?;
        Some(self.itens.remove(i))
    }

    /// Volta para a frente da fila (a entrega não deu certo).
    pub fn devolver(&mut self, s: Segurada) {
        self.itens.insert(0, s);
    }

    /// Há mensagem esperando para esta sessão?
    pub fn tem_da(&self, pty: &str) -> bool {
        self.itens.iter().any(|s| s.pty == pty)
    }

    /// A próxima a entregar (a primeira da fila), com a sessão dela `ociosa` agora. Depois de uma entrega, espera ele
    /// aparecer trabalhando (o estado chega um pouco depois) antes de soltar a seguinte.
    pub fn proxima(&mut self, ociosa: bool, agora: Instant) -> Option<Segurada> {
        if !ociosa {
            self.entregue_em = None;
            return None;
        }
        if self.entregue_em.is_some_and(|t| agora.duration_since(t) < ESPERA_ENTREGA) || self.itens.is_empty() {
            return None;
        }
        self.entregue_em = Some(agora);
        Some(self.itens.remove(0))
    }
}

/// O Claude está livre para a próxima mensagem: sem turno em andamento, sem nada na fila dele e a sessão viva.
pub fn ocioso(est: &NativoEstado) -> bool {
    !est.ocupado && est.fila.is_empty() && est.encerrado.is_none()
}

/// A mensagem nova para a sessão `pty` fica na fila do app? Com ele trabalhando, ou com outras dela já esperando (a
/// ordem fica).
pub fn segura(est: Option<&NativoEstado>, fila: &FilaLocal, pty: &str) -> bool {
    let viva = est.is_some_and(|e| e.encerrado.is_none());
    viva && (fila.tem_da(pty) || est.is_some_and(|e| e.ocupado))
}

impl Conversa {
    /// A sessão nativa viva desta conversa (o id do pty).
    fn pty_nativo(&self) -> Option<String> {
        self.pty.as_ref().filter(|p| p.nativo && p.exited_at.is_none()).map(|p| p.id.clone())
    }

    /// Com o Claude trabalhando, a mensagem da caixa (e as imagens) fica na fila do app e a caixa esvazia. `false`: não
    /// segurou (manda como sempre).
    pub(super) fn segurar_se_ocupado(&mut self, texto: &str, caixa: &gpui::Entity<gpui_kit::component::input::TextareaState>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pty) = self.pty_nativo() else { return false };
        if !segura(self.estado.as_ref(), &self.fila_local, &pty) {
            return false;
        }
        let anexos = std::mem::take(&mut self.anexos);
        caixa.update(cx, |c, cx| c.set_value("", window, cx));
        self.guardar_no_historico(texto);
        self.fila_local.segurar(&pty, texto.to_string(), anexos);
        self.vigiar_fila(cx);
        cx.notify();
        true
    }

    /// Manda um prompt pronto (o "Corrigir com o Claude" da IDE) a esta sessão: com ele trabalhando, para a fila do
    /// app; senão, já. `false`: não há sessão nativa viva aqui.
    pub fn mandar_prompt(&mut self, texto: String, cx: &mut Context<Self>) -> bool {
        let Some(pty) = self.pty_nativo() else { return false };
        if segura(self.estado.as_ref(), &self.fila_local, &pty) {
            self.fila_local.segurar(&pty, texto, Vec::new());
            self.vigiar_fila(cx);
        } else {
            self.entregar(Segurada { id: 0, pty, texto, anexos: Vec::new() }, cx);
        }
        cx.notify();
        true
    }

    /// O estado vivo da sessão `pty`: o do escritório (atualizado mesmo com a conversa fora da tela) ou, se é a desta
    /// conversa, o último que ela viu.
    fn estado_de(&self, pty: &str, cx: &gpui::App) -> Option<NativoEstado> {
        let do_escritorio = self.escritorio.as_ref().and_then(|e| e.read(cx).nativos.get(pty).cloned());
        do_escritorio.or_else(|| self.estado.clone().filter(|_| self.pty.as_ref().is_some_and(|p| p.id == pty)))
    }

    /// Liga o vigia: a cada passo, se o turno acabou, entrega a próxima. Para sozinho com a fila vazia ou a sessão
    /// encerrada (as mensagens ficam, com os botões).
    fn vigiar_fila(&mut self, cx: &mut Context<Self>) {
        if self.fila_local.tarefa.is_some() {
            return;
        }
        self.fila_local.tarefa = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PASSO).await;
                let continua = this.update(cx, |c: &mut Conversa, cx| c.tentar_entregar(cx)).unwrap_or(false);
                if !continua {
                    break;
                }
            }
            let _ = this.update(cx, |c: &mut Conversa, _| c.fila_local.tarefa = None);
        }));
    }

    /// Entrega a próxima se a sessão dela estiver livre. `false`: o vigia pode parar.
    fn tentar_entregar(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pty) = self.fila_local.itens.first().map(|s| s.pty.clone()) else { return false };
        let Some(est) = self.estado_de(&pty, cx) else { return false };
        if est.encerrado.is_some() {
            return false;
        }
        if let Some(s) = self.fila_local.proxima(ocioso(&est), Instant::now()) {
            self.entregar(s, cx);
            cx.notify();
        }
        !self.fila_local.itens.is_empty()
    }

    /// Manda a mensagem ao Claude Code (à sessão dela); não indo, ela volta para a frente da fila com o erro embaixo.
    fn entregar(&mut self, s: Segurada, cx: &mut Context<Self>) {
        let Some(sessoes) = self.sessoes.clone().or_else(|| self.escritorio.as_ref().and_then(|e| e.read(cx).sessoes())) else {
            self.fila_local.devolver(s);
            return;
        };
        let (pty, texto, imagens) = (s.pty.clone(), s.texto.clone(), s.anexos.iter().map(|(i, _)| i.clone()).collect::<Vec<_>>());
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { sessoes.nativo_enviar(&pty, &texto, imagens) }).await;
            if let Err(e) = r {
                let _ = this.update(cx, |c: &mut Conversa, cx| {
                    c.erro = Some(e.mensagem.clone());
                    c.fila_local.devolver(s);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// "Mandar agora": vai já para o Claude Code, que a lê no meio do trabalho.
    pub(super) fn mandar_da_fila(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(s) = self.fila_local.tirar(id) {
            self.entregar(s, cx);
        }
        cx.notify();
    }

    /// "Editar": o texto volta para a caixa (antes do que estiver nela) e as imagens para os anexos; sai da fila.
    pub(super) fn editar_da_fila(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.fila_local.tirar(id) else { return };
        if let Some(caixa) = self.caixa.clone() {
            caixa.update(cx, |c, cx| {
                let atual = c.value().to_string();
                let novo = if atual.trim().is_empty() { s.texto.clone() } else { format!("{}\n{atual}", s.texto) };
                c.set_value(novo, window, cx);
                c.focus(window, cx);
            });
        }
        let mut anexos = s.anexos;
        anexos.append(&mut self.anexos);
        self.anexos = anexos;
        cx.notify();
    }

    pub(super) fn tirar_da_fila(&mut self, id: u64, cx: &mut Context<Self>) {
        self.fila_local.tirar(id);
        cx.notify();
    }

    /// As mensagens seguras no app para a sessão à vista, cada uma com mandar agora, editar e tirar.
    pub(super) fn fila_local_el(&self, t: &Tema, c: &CoresTerm, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(pty) = self.pty.as_ref().map(|p| p.id.clone()) else { return Vec::new() };
        let botao = |id: String, icone: &'static str, dica: &'static str| {
            let sel = id.clone();
            div()
                .id(SharedString::from(id))
                .debug_selector(move || sel.clone())
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .hover(|d| d.bg(t.hover))
                .tooltip(crate::dica::dica(dica))
                .child(gpui::svg().path(SharedString::from(format!("icons/{icone}.svg"))).size(px(13.)).text_color(c.dim))
        };
        self.fila_local
            .itens
            .iter()
            .filter(|s| s.pty == pty)
            .map(|s| {
                let id = s.id;
                let texto = if s.anexos.is_empty() { s.texto.clone() } else { format!("{} {}", s.texto, trn!(s.anexos.len(), "[{n} imagem]", "[{n} imagens]")) };
                div()
                    .id(SharedString::from(format!("fila-local:{id}")))
                    .px(px(16.))
                    .pt(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(c.dim)
                    .child(gpui::svg().path("icons/pause.svg").flex_none().size(px(13.)).text_color(c.dim))
                    .child(div().id(SharedString::from(format!("fila-texto:{id}"))).flex_1().min_w_0().truncate().tooltip(crate::dica::dica(tr!("Na fila do Bullpen: vai para o Claude quando ele terminar o turno"))).child(texto))
                    .child(botao(format!("fila-mandar:{id}"), "arrow-up", tr!("Mandar agora (ele lê no meio do trabalho)")).on_click(cx.listener(move |this, _, _, cx| this.mandar_da_fila(id, cx))))
                    .child(botao(format!("fila-editar:{id}"), "pencil", tr!("Editar (volta para a caixa)")).on_click(cx.listener(move |this, _, window, cx| this.editar_da_fila(id, window, cx))))
                    .child(botao(format!("fila-tirar:{id}"), "x", tr!("Tirar da fila")).on_click(cx.listener(move |this, _, _, cx| this.tirar_da_fila(id, cx))))
                    .into_any_element()
            })
            .collect()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn est(ocupado: bool) -> NativoEstado {
        NativoEstado { ocupado, ..Default::default() }
    }

    #[test]
    fn segura_com_ele_trabalhando_e_mantem_a_ordem() {
        let mut f = FilaLocal::default();
        assert!(!segura(Some(&est(false)), &f, "p1"));
        assert!(segura(Some(&est(true)), &f, "p1"));
        // sem sessão ou com ela encerrada, nada fica preso aqui
        assert!(!segura(None, &f, "p1"));
        assert!(!segura(Some(&NativoEstado { ocupado: true, encerrado: Some(0), ..Default::default() }), &f, "p1"));
        // com uma esperando, a seguinte da mesma sessão espera também (mesmo com ele parado); a de outra sessão, não
        f.segurar("p1", "a".into(), Vec::new());
        assert!(segura(Some(&est(false)), &f, "p1"));
        assert!(!segura(Some(&est(false)), &f, "p2"));
    }

    #[test]
    fn tirar_editar_e_devolver() {
        let mut f = FilaLocal::default();
        let a = f.segurar("p1", "a".into(), Vec::new());
        let b = f.segurar("p1", "b".into(), Vec::new());
        let c = f.segurar("p1", "c".into(), Vec::new());
        assert_eq!(f.tirar(b).map(|s| s.texto), Some("b".into()));
        assert!(f.tirar(b).is_none());
        assert_eq!(f.itens.iter().map(|s| s.id).collect::<Vec<_>>(), [a, c]);
        let s = f.tirar(c).unwrap();
        f.devolver(s);
        assert_eq!(f.itens.iter().map(|s| s.texto.as_str()).collect::<Vec<_>>(), ["c", "a"]);
    }

    #[test]
    fn entrega_uma_de_cada_vez_quando_ele_fica_livre() {
        let mut f = FilaLocal::default();
        f.segurar("p1", "a".into(), Vec::new());
        f.segurar("p1", "b".into(), Vec::new());
        let t0 = Instant::now();
        // trabalhando: nada sai
        assert!(f.proxima(false, t0).is_none());
        // livre: sai a primeira
        assert_eq!(f.proxima(true, t0).map(|s| s.texto), Some("a".into()));
        // o estado ainda não mostrou ele trabalhando: a segunda espera
        assert!(f.proxima(true, t0 + Duration::from_secs(1)).is_none());
        // ele trabalhou e terminou: sai a segunda
        assert!(f.proxima(false, t0 + Duration::from_secs(2)).is_none());
        assert_eq!(f.proxima(true, t0 + Duration::from_secs(3)).map(|s| s.texto), Some("b".into()));
        assert!(f.proxima(true, t0 + Duration::from_secs(60)).is_none());
        // sem ver ele trabalhar (um comando local que acaba na hora), a próxima sai depois da espera
        f.segurar("p1", "c".into(), Vec::new());
        assert!(f.proxima(true, t0 + Duration::from_secs(4)).is_none());
        let depois = t0 + Duration::from_secs(3) + ESPERA_ENTREGA;
        assert_eq!(f.proxima(true, depois).map(|s| s.texto), Some("c".into()));
    }

    #[test]
    fn livre_so_sem_turno_sem_fila_do_cli_e_vivo() {
        assert!(ocioso(&est(false)));
        assert!(!ocioso(&est(true)));
        let com_fila = NativoEstado { fila: vec![nucleo::tipos::NativoNaFila { id: "f1".into(), texto: "x".into(), imagens: 0 }], ..Default::default() };
        assert!(!ocioso(&com_fila));
        assert!(!ocioso(&NativoEstado { encerrado: Some(0), ..Default::default() }));
    }
}
