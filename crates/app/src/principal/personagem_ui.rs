//! O editor de personagem no painel do agente: abrir pelo lápis, escolher peças, sortear, salvar e voltar ao sorteio.

use super::*;
use crate::personagem::{AcoesPersonagem, EditorPersonagem};

impl Principal {
    /// O lápis: abre o editor (ou fecha, se já estava aberto para este agente).
    pub(super) fn alternar_personagem(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.personagem.as_ref().is_some_and(|e| e.agente == id) {
            self.personagem = None;
        } else if let Some(a) = self.escritorio.read(cx).snapshot.agents.iter().find(|a| a.id == id).cloned() {
            self.personagem = Some(EditorPersonagem::abrir(&a, window, cx));
        }
        cx.notify();
    }

    pub(super) fn acoes_personagem(&self) -> AcoesPersonagem {
        let fraca = self.eu.clone();
        AcoesPersonagem {
            escolher: std::rc::Rc::new(move |chave, v, _, cx| {
                let _ = fraca.update(cx, |this, cx| {
                    if let Some(e) = this.personagem.as_mut() {
                        e.escolher(chave, &v);
                        cx.notify();
                    }
                });
            }),
            sortear: Box::new(self.agir(|this, _, cx| {
                if let Some(e) = this.personagem.as_mut() {
                    e.sortear();
                    cx.notify();
                }
            })),
            salvar: Box::new(self.agir(|this, _, cx| this.salvar_personagem(cx))),
            cancelar: Box::new(self.agir(|this, _, cx| {
                this.personagem = None;
                cx.notify();
            })),
            reset: Box::new(self.agir(|this, _, cx| this.personagem_ao_sorteio(cx))),
        }
    }

    fn salvar_personagem(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.personagem.as_mut() else { return };
        if e.ocupado {
            return;
        }
        let (nome, seed, parts) = e.pedido(cx);
        if nome.is_empty() {
            e.erro = Some(tr!("Dê um nome ao personagem.").into());
            cx.notify();
            return;
        }
        e.ocupado = true;
        e.erro = None;
        let id = e.agente.clone();
        let t = self.escritorio.read(cx).com_nucleo(cx, move |n| n.salvar_personagem(&id, &nome, seed, Some(parts)));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = t.await.unwrap_or(Err(tr!("o Escritório não respondeu").into()));
            let _ = this.update(cx, |p: &mut Principal, cx| {
                match r {
                    Ok(()) => p.personagem = None,
                    Err(m) => {
                        if let Some(e) = p.personagem.as_mut() {
                            e.ocupado = false;
                            e.erro = Some(m);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Voltar ao sorteio": o primeiro clique pede confirmação.
    fn personagem_ao_sorteio(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.personagem.as_mut() else { return };
        if e.ocupado {
            return;
        }
        if !e.confirmar_reset {
            e.confirmar_reset = true;
            cx.notify();
            return;
        }
        e.ocupado = true;
        let id = e.agente.clone();
        let t = self.escritorio.read(cx).com_nucleo(cx, move |n| n.personagem_sorteado(&id));
        cx.spawn(async move |this, cx| {
            let r = t.await.unwrap_or(Err(tr!("o Escritório não respondeu").into()));
            let _ = this.update(cx, |p: &mut Principal, cx| {
                match r {
                    Ok(()) => p.personagem = None,
                    Err(m) => {
                        if let Some(e) = p.personagem.as_mut() {
                            e.ocupado = false;
                            e.erro = Some(m);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
