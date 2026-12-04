//! "Mandar mensagem" na gaveta do agente (port de `client/src/ui/composer.ts` e `composer-model.ts`): o texto vai para a
//! fila da portinha (`plugins.rs`), o plugin escritorio-mensagens da sessão busca e entrega como se você tivesse
//! digitado. Enter manda, Shift+Enter quebra a linha; a linha de baixo acompanha a entrega. O rascunho de cada agente
//! fica guardado (só na memória) ao trocar de agente.

use super::*;
use crate::plugins::Situacao;
use gpui_kit::component::input::{Textarea, TextareaState};

/// "Entregue" some sozinho depois deste tempo; erros ficam até o próximo envio.
const ENTREGUE_MS: i64 = 12_000;
/// Até quando acompanhar a entrega (a fila desiste em 60 s + 30 s sem confirmação).
const ACOMPANHAR_MS: i64 = 120_000;

pub(super) struct CaixaMensagem {
    agente: String,
    campo: Entity<TextareaState>,
    _sub: Subscription,
}

#[derive(Clone, Debug)]
pub(super) enum Fase {
    Situacao(Situacao),
    Recusada,
}

#[derive(Clone, Debug)]
pub(super) struct EstadoEnvio {
    fase: Fase,
    erro: Option<String>,
    em: i64,
}

fn texto_da_situacao(e: &EstadoEnvio, agora: i64) -> Option<(String, bool)> {
    let erro = e.erro.clone().unwrap_or_else(|| tr!("erro desconhecido").into());
    Some(match e.fase {
        Fase::Situacao(Situacao::Fila) => (tr!("Na fila: esperando a sessão buscar a mensagem…").into(), false),
        Fase::Situacao(Situacao::Enviada) => (tr!("Entregando à sessão…").into(), false),
        Fase::Situacao(Situacao::Entregue) => {
            if agora - e.em >= ENTREGUE_MS {
                return None;
            }
            (tr!("Entregue ✓ (se o agente estiver ocupado, entra quando ele terminar)").into(), false)
        }
        Fase::Situacao(Situacao::Falhou) => (trf!("Não foi entregue: {erro}", erro), true),
        Fase::Recusada => (trf!("Não foi possível mandar: {erro}", erro), true),
    })
}

impl Principal {
    /// A caixa do agente aberto na gaveta (`None` = a seção some: subagente, sessão encerrada, sem a portinha).
    pub(super) fn caixa_mensagem(&mut self, a: &AgentInfo, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if a.kind != AgentKind::Main || matches!(a.status, AgentStatus::Offline | AgentStatus::Done) || a.id.starts_with("demo:") {
            return None;
        }
        self.escritorio.read(cx).portinha.as_ref()?;
        let t = Tema::global(cx).clone();
        if !a.can_message {
            return Some(
                div()
                    .text_size(px(12.))
                    .text_color(t.apagado)
                    .child(tr!("Para mandar mensagens daqui, a sessão precisa ter sido aberta pelo Escritório e ter o plugin escritorio-mensagens do Claude Code (o instalador oferece: instalar.sh --plugins)."))
                    .into_any_element(),
            );
        }
        // a caixa é de um agente: trocando, o rascunho do anterior fica guardado
        if self.caixa_msg.as_ref().is_none_or(|c| c.agente != a.id) {
            if let Some(c) = self.caixa_msg.take() {
                let v = c.campo.read(cx).value().to_string();
                if v.is_empty() {
                    self.rascunhos.remove(&c.agente);
                } else {
                    self.rascunhos.insert(c.agente, v);
                }
            }
            let rascunho = self.rascunhos.get(&a.id).cloned().unwrap_or_default();
            let campo = cx.new(|cx| {
                let mut c = TextareaState::new(window, cx).submit_on_enter(true).auto_grow(1, 6).placeholder(tr!("Escreva para o agente…"));
                if !rascunho.is_empty() {
                    c.set_value(&rascunho, window, cx);
                }
                c
            });
            let sub = cx.subscribe_in(&campo, window, |this: &mut Principal, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { shift: false, secondary: false } = ev {
                    this.mandar_mensagem(window, cx);
                }
            });
            self.caixa_msg = Some(CaixaMensagem { agente: a.id.clone(), campo, _sub: sub });
        }
        let campo = self.caixa_msg.as_ref().map(|c| c.campo.clone())?;
        let agora = crate::escritorio::agora_ms();
        let situacao = self.envios.get(&a.id).and_then(|e| texto_da_situacao(e, agora));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().px(px(8.)).py(px(5.)).rounded(px(6.)).border_1().border_color(t.linha).child(Textarea::new(&campo).appearance(false).bordered(false)))
                        .child(
                            div()
                                .id("msg-enviar")
                                .flex_none()
                                .h(px(30.))
                                .px(px(12.))
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .bg(t.selecionado)
                                .hover(|d| d.bg(t.el_hover))
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .on_click(cx.listener(|this, _, window, cx| this.mandar_mensagem(window, cx)))
                                .child(tr!("Enviar")),
                        ),
                )
                .children(situacao.map(|(s, erro)| div().text_size(px(12.)).text_color(if erro { t.erro } else { t.apagado }).child(s)))
                .child(div().text_size(px(11.5)).text_color(t.fraco).child(tr!("Entra na sessão como se você tivesse digitado. Enter manda; Shift+Enter quebra a linha.")))
                .into_any_element(),
        )
    }

    fn mandar_mensagem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(caixa) = self.caixa_msg.as_ref() else { return };
        let (id_agente, campo) = (caixa.agente.clone(), caixa.campo.clone());
        // o texto como foi digitado, sem os espaços e linhas em branco do fim
        let texto = campo.read(cx).value().trim_end().to_string();
        if texto.trim().is_empty() {
            return;
        }
        let (portinha, agente) = {
            let e = self.escritorio.read(cx);
            (e.portinha.clone(), e.snapshot.agents.iter().find(|a| a.id == id_agente).cloned())
        };
        let (Some(pt), Some(agente)) = (portinha, agente) else { return };
        let agora = crate::escritorio::agora_ms();
        let r = pt.mensagens.lock().map_err(|_| tr!("a fila está indisponível").to_string()).and_then(|mut m| m.mandar(&agente, &texto, agora));
        match r {
            Ok(envio) => {
                campo.update(cx, |c, cx| c.set_value("", window, cx));
                self.rascunhos.remove(&id_agente);
                self.envios.insert(id_agente.clone(), EstadoEnvio { fase: Fase::Situacao(envio.situacao), erro: None, em: agora });
                // acompanha a entrega até ela se resolver
                let id_msg = envio.id.clone();
                cx.spawn(async move |this, cx| loop {
                    let decorrido = crate::escritorio::agora_ms() - agora;
                    cx.background_executor().timer(Duration::from_millis(if decorrido < 10_000 { 700 } else { 1_500 })).await;
                    let s = pt.mensagens.lock().ok().and_then(|m| m.situacao(&id_msg));
                    let seguir = this
                        .update(cx, |p: &mut Principal, cx| {
                            let agora = crate::escritorio::agora_ms();
                            let fim = match &s {
                                Some(e) => {
                                    p.envios.insert(id_agente.clone(), EstadoEnvio { fase: Fase::Situacao(e.situacao), erro: e.erro.clone(), em: e.em });
                                    matches!(e.situacao, Situacao::Entregue | Situacao::Falhou)
                                }
                                None => {
                                    p.envios.insert(id_agente.clone(), EstadoEnvio { fase: Fase::Situacao(Situacao::Falhou), erro: Some(tr!("o Escritório não conhece mais esta mensagem").into()), em: agora });
                                    true
                                }
                            };
                            let tarde = !fim && agora - p.envios.get(&id_agente).map(|e| e.em).unwrap_or(agora) > ACOMPANHAR_MS;
                            if tarde {
                                p.envios.insert(id_agente.clone(), EstadoEnvio { fase: Fase::Situacao(Situacao::Falhou), erro: Some(tr!("sem notícia da entrega: confira no terminal do Claude Code").into()), em: agora });
                            }
                            cx.notify();
                            !(fim || tarde)
                        })
                        .unwrap_or(false);
                    if !seguir {
                        // "Entregue" some sozinho: um último desenho depois do prazo
                        cx.background_executor().timer(Duration::from_millis(ENTREGUE_MS as u64 + 100)).await;
                        let _ = this.update(cx, |_: &mut Principal, cx| cx.notify());
                        break;
                    }
                })
                .detach();
            }
            Err(e) => {
                self.envios.insert(id_agente, EstadoEnvio { fase: Fase::Recusada, erro: Some(e), em: agora });
            }
        }
        cx.notify();
    }
}
