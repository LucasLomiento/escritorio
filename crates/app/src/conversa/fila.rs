//! A fila do Office na conversa nativa: o que você manda com o Claude trabalhando fica aqui, no app, e só vai para o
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
//!
//! A fila é do app ([`Filas`], uma só), não da vista: trocar de projeto desmonta as abas do editor (a conversa à vista
//! some e volta outra ao reabrir), e a mensagem que esperava continua esperando, é entregue com a aba fechada e
//! aparece de novo na conversa da sessão dela.

use super::{Conversa, CoresTerm};
use crate::escritorio::Escritorio;
use crate::tema::Tema;
use gpui::{div, px, AnyElement, App, Context, Global, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window};
use nucleo::tipos::NativoEstado;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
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
    /// Quando a última de cada sessão saiu daqui para o Claude: a próxima dela espera ele aparecer trabalhando (ou
    /// `ESPERA_ENTREGA`).
    entregue_em: HashMap<String, Instant>,
    /// O vigia que entrega quando o turno acaba está rodando (até a fila esvaziar).
    vigiando: bool,
    /// De onde vêm o estado e as sessões de cada pty (a última conversa que segurou uma mensagem para ele).
    origens: HashMap<String, Origem>,
}

/// O que o vigia precisa para entregar a mensagem de uma sessão sem a conversa que a segurou.
#[derive(Clone)]
struct Origem {
    conversa: WeakEntity<Conversa>,
    escritorio: Option<WeakEntity<Escritorio>>,
    sessoes: Option<sessoes::Sessoes>,
}

/// A fila do app (uma para todas as conversas).
#[derive(Default)]
pub struct Filas(pub Rc<RefCell<FilaLocal>>);

impl Global for Filas {}

/// A fila do app (criada na primeira vez).
pub fn do_app(cx: &mut App) -> Rc<RefCell<FilaLocal>> {
    cx.default_global::<Filas>().0.clone()
}

/// Há mensagem na fila do app para a sessão `pty`? (Sem a fila criada: não.)
pub fn tem_da(cx: &App, pty: &str) -> bool {
    cx.try_global::<Filas>().is_some_and(|f| f.0.borrow().tem_da(pty))
}

/// O que está escrito na caixa de cada sessão (pelo agente), ainda sem mandar: a conversa nova da mesma sessão (a aba
/// que volta depois de trocar de projeto) começa com ele.
#[derive(Default)]
pub struct Rascunhos(HashMap<String, String>);

impl Global for Rascunhos {}

/// Guarda (vazio: esquece) o rascunho da caixa da sessão do agente.
pub fn guardar_rascunho(cx: &mut App, agente: &str, texto: &str) {
    let r = &mut cx.default_global::<Rascunhos>().0;
    if texto.is_empty() {
        r.remove(agente);
    } else {
        r.insert(agente.to_string(), texto.to_string());
    }
}

/// O rascunho guardado da sessão do agente.
pub fn rascunho(cx: &App, agente: &str) -> Option<String> {
    cx.try_global::<Rascunhos>().and_then(|r| r.0.get(agente).cloned())
}

/// Os textos na fila do app, na ordem (os testes).
#[cfg(test)]
pub fn textos(cx: &App) -> Vec<String> {
    cx.try_global::<Filas>().map(|f| f.0.borrow().itens.iter().map(|s| s.texto.clone()).collect()).unwrap_or_default()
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

    /// A próxima a entregar à sessão `pty` (a primeira dela na fila), com a sessão `ociosa` agora. Depois de uma
    /// entrega, espera ele aparecer trabalhando (o estado chega um pouco depois) antes de soltar a seguinte. Cada
    /// sessão anda sozinha: a de outra sessão ocupada (ou encerrada) na frente não segura esta.
    pub fn proxima(&mut self, pty: &str, ociosa: bool, agora: Instant) -> Option<Segurada> {
        if !ociosa {
            self.entregue_em.remove(pty);
            return None;
        }
        if self.entregue_em.get(pty).is_some_and(|t| agora.duration_since(*t) < ESPERA_ENTREGA) {
            return None;
        }
        let i = self.itens.iter().position(|s| s.pty == pty)?;
        self.entregue_em.insert(pty.to_string(), agora);
        Some(self.itens.remove(i))
    }

    /// As sessões com mensagem esperando, na ordem da primeira de cada uma.
    fn sessoes_na_fila(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for s in &self.itens {
            if !v.contains(&s.pty) {
                v.push(s.pty.clone());
            }
        }
        v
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

    /// Guarda na fila do app e lembra de onde vêm o estado e as sessões desta sessão (para o vigia entregar sem esta
    /// conversa, se ela for desmontada).
    fn segurar_no_app(&mut self, pty: &str, texto: String, anexos: Vec<(sessoes::Imagem, Arc<gpui::Image>)>, cx: &mut Context<Self>) {
        let fila = do_app(cx);
        let origem = Origem { conversa: cx.entity().downgrade(), escritorio: self.escritorio.as_ref().map(|e| e.downgrade()), sessoes: self.sessoes_para_entregar(cx) };
        {
            let mut f = fila.borrow_mut();
            f.origens.insert(pty.to_string(), origem);
            f.segurar(pty, texto, anexos);
        }
        vigiar(cx);
    }

    /// Com o Claude trabalhando, a mensagem da caixa (e as imagens) fica na fila do app e a caixa esvazia. `false`: não
    /// segurou (manda como sempre).
    pub(super) fn segurar_se_ocupado(&mut self, texto: &str, caixa: &gpui::Entity<gpui_kit::component::input::TextareaState>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pty) = self.pty_nativo() else { return false };
        if !segura(self.estado.as_ref(), &do_app(cx).borrow(), &pty) {
            return false;
        }
        let anexos = std::mem::take(&mut self.anexos);
        caixa.update(cx, |c, cx| c.set_value("", window, cx));
        self.guardar_no_historico(texto);
        self.segurar_no_app(&pty, texto.to_string(), anexos, cx);
        cx.notify();
        true
    }

    /// Manda um prompt pronto (o "Corrigir com o Claude" da IDE) a esta sessão: com ele trabalhando, para a fila do
    /// app; senão, já. `false`: não há sessão nativa viva aqui.
    pub fn mandar_prompt(&mut self, texto: String, cx: &mut Context<Self>) -> bool {
        let Some(pty) = self.pty_nativo() else { return false };
        if segura(self.estado.as_ref(), &do_app(cx).borrow(), &pty) {
            self.segurar_no_app(&pty, texto, Vec::new(), cx);
        } else {
            let sessoes = self.sessoes_para_entregar(cx);
            entregar(Segurada { id: 0, pty, texto, anexos: Vec::new() }, sessoes, Some(cx.entity().downgrade()), cx);
        }
        cx.notify();
        true
    }

    /// As sessões do app por onde a mensagem vai: as desta conversa ou as do escritório.
    fn sessoes_para_entregar(&self, cx: &App) -> Option<sessoes::Sessoes> {
        self.sessoes.clone().or_else(|| self.escritorio.as_ref().and_then(|e| e.read(cx).sessoes()))
    }

    /// "Mandar agora": vai já para o Claude Code, que a lê no meio do trabalho.
    pub(super) fn mandar_da_fila(&mut self, id: u64, cx: &mut Context<Self>) {
        let s = do_app(cx).borrow_mut().tirar(id);
        if let Some(s) = s {
            let sessoes = self.sessoes_para_entregar(cx);
            entregar(s, sessoes, Some(cx.entity().downgrade()), cx);
        }
        cx.notify();
    }

    /// "Editar": o texto volta para a caixa (antes do que estiver nela) e as imagens para os anexos; sai da fila.
    pub(super) fn editar_da_fila(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let s = do_app(cx).borrow_mut().tirar(id);
        let Some(s) = s else { return };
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
        do_app(cx).borrow_mut().tirar(id);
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
        let Some(fila) = cx.try_global::<Filas>().map(|f| f.0.clone()) else { return Vec::new() };
        // há mensagem desta sessão esperando: o vigia tem de estar ligado (ele se desligaria com a sessão encerrada)
        if fila.borrow().tem_da(&pty) && self.estado.as_ref().is_some_and(|e| e.encerrado.is_none()) {
            vigiar(cx);
        }
        let fila = fila.borrow();
        fila.itens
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
                    .child(div().id(SharedString::from(format!("fila-texto:{id}"))).flex_1().min_w_0().truncate().tooltip(crate::dica::dica(tr!("Na fila do Office: vai para o Claude quando ele terminar o turno"))).child(texto))
                    .child(botao(format!("fila-mandar:{id}"), "arrow-up", tr!("Mandar agora (ele lê no meio do trabalho)")).on_click(cx.listener(move |this, _, _, cx| this.mandar_da_fila(id, cx))))
                    .child(botao(format!("fila-editar:{id}"), "pencil", tr!("Editar (volta para a caixa)")).on_click(cx.listener(move |this, _, window, cx| this.editar_da_fila(id, window, cx))))
                    .child(botao(format!("fila-tirar:{id}"), "x", tr!("Tirar da fila")).on_click(cx.listener(move |this, _, _, cx| this.tirar_da_fila(id, cx))))
                    .into_any_element()
            })
            .collect()
    }
}

/// O estado vivo da sessão `pty`: o do escritório (atualizado mesmo com a conversa fora da tela) ou o último que a
/// conversa que segurou a mensagem viu (sem escritório: os testes).
fn estado_de(o: &Origem, pty: &str, cx: &App) -> Option<NativoEstado> {
    let do_escritorio = o.escritorio.as_ref().and_then(|e| e.upgrade()).and_then(|e| e.read(cx).nativos.get(pty).cloned());
    do_escritorio.or_else(|| {
        let c = o.conversa.upgrade()?;
        let c = c.read(cx);
        c.estado.clone().filter(|_| c.pty.as_ref().is_some_and(|p| p.id == pty))
    })
}

/// Liga o vigia do app: a cada passo, se o turno acabou, entrega a próxima. Para sozinho com a fila vazia ou só com
/// mensagens de sessões encerradas (elas ficam, com os botões). Não depende de conversa nenhuma à vista.
pub(super) fn vigiar(cx: &mut App) {
    let fila = do_app(cx);
    if std::mem::replace(&mut fila.borrow_mut().vigiando, true) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(PASSO).await;
            let continua = cx.update(tentar_entregar);
            if !continua {
                break;
            }
        }
        fila.borrow_mut().vigiando = false;
    })
    .detach();
}

/// Entrega a próxima de cada sessão que estiver livre. `false`: o vigia pode parar (a fila vazia, ou só com mensagens
/// de sessões encerradas). Um passo sem o estado da sessão (o do escritório é relido a cada segundo, a conversa pode
/// estar mostrando outro agente) não desliga o vigia: a mensagem ficaria parada com ele já livre.
fn tentar_entregar(cx: &mut App) -> bool {
    let fila = do_app(cx);
    let ptys = fila.borrow().sessoes_na_fila();
    let mut continua = false;
    for pty in ptys {
        let Some(origem) = fila.borrow().origens.get(&pty).cloned() else { continue };
        let Some(est) = estado_de(&origem, &pty, cx) else {
            continua = true;
            continue;
        };
        if est.encerrado.is_some() {
            continue;
        }
        continua = true;
        let proxima = fila.borrow_mut().proxima(&pty, ocioso(&est), Instant::now());
        if let Some(s) = proxima {
            let sessoes = origem.sessoes.clone().or_else(|| origem.escritorio.as_ref().and_then(|e| e.upgrade()).and_then(|e| e.read(cx).sessoes()));
            entregar(s, sessoes, Some(origem.conversa.clone()), cx);
            if let Some(c) = origem.conversa.upgrade() {
                c.update(cx, |_, cx| cx.notify());
            }
        }
    }
    continua && !fila.borrow().itens.is_empty()
}

/// Manda a mensagem ao Claude Code (à sessão dela); não indo, ela volta para a frente da fila, com o erro embaixo na
/// conversa (se ainda estiver aberta).
fn entregar(s: Segurada, sessoes: Option<sessoes::Sessoes>, conversa: Option<WeakEntity<Conversa>>, cx: &mut App) {
    let fila = do_app(cx);
    let Some(sessoes) = sessoes else {
        fila.borrow_mut().devolver(s);
        return;
    };
    let (pty, texto, imagens) = (s.pty.clone(), s.texto.clone(), s.anexos.iter().map(|(i, _)| i.clone()).collect::<Vec<_>>());
    cx.spawn(async move |cx| {
        let r = cx.background_executor().spawn(async move { sessoes.nativo_enviar(&pty, &texto, imagens) }).await;
        if let Err(e) = r {
            fila.borrow_mut().devolver(s);
            cx.update(|cx| {
                if let Some(c) = conversa.and_then(|c| c.upgrade()) {
                    c.update(cx, |c, cx| {
                        c.erro = Some(e.mensagem.clone());
                        cx.notify();
                    });
                }
            });
        }
    })
    .detach();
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
        assert!(f.proxima("p1", false, t0).is_none());
        // livre: sai a primeira
        assert_eq!(f.proxima("p1", true, t0).map(|s| s.texto), Some("a".into()));
        // o estado ainda não mostrou ele trabalhando: a segunda espera
        assert!(f.proxima("p1", true, t0 + Duration::from_secs(1)).is_none());
        // ele trabalhou e terminou: sai a segunda
        assert!(f.proxima("p1", false, t0 + Duration::from_secs(2)).is_none());
        assert_eq!(f.proxima("p1", true, t0 + Duration::from_secs(3)).map(|s| s.texto), Some("b".into()));
        assert!(f.proxima("p1", true, t0 + Duration::from_secs(60)).is_none());
        // sem ver ele trabalhar (um comando local que acaba na hora), a próxima sai depois da espera
        f.segurar("p1", "c".into(), Vec::new());
        assert!(f.proxima("p1", true, t0 + Duration::from_secs(4)).is_none());
        let depois = t0 + Duration::from_secs(3) + ESPERA_ENTREGA;
        assert_eq!(f.proxima("p1", true, depois).map(|s| s.texto), Some("c".into()));
    }

    #[test]
    fn cada_sessao_anda_sozinha() {
        let mut f = FilaLocal::default();
        f.segurar("p1", "da um".into(), Vec::new());
        f.segurar("p2", "da dois".into(), Vec::new());
        f.segurar("p1", "outra da um".into(), Vec::new());
        assert_eq!(f.sessoes_na_fila(), ["p1", "p2"]);
        let t0 = Instant::now();
        // a p1 trabalhando (ou encerrada) na frente não segura a p2
        assert!(f.proxima("p1", false, t0).is_none());
        assert_eq!(f.proxima("p2", true, t0).map(|s| s.texto), Some("da dois".into()));
        assert!(f.proxima("p2", true, t0).is_none());
        // a entrega da p2 não faz a p1 esperar
        assert_eq!(f.proxima("p1", true, t0).map(|s| s.texto), Some("da um".into()));
        assert_eq!(f.itens.iter().map(|s| s.texto.as_str()).collect::<Vec<_>>(), ["outra da um"]);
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
