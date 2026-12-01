//! Avisos das sessões para a interface (o `onChange`/`markDirty`, o `estado` por SSE e as atividades/avisos dos pedidos de
//! permissão do app original). Cada [`Eventos::assinar`] devolve um canal próprio; quem largou o receptor sai da lista.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use nucleo::tipos::Activity;

#[derive(Clone, Debug, PartialEq)]
pub enum Evento {
    /// A lista de sessões mudou (abriu, saiu, adotou, fechou): o `onChange` do app original.
    Lista,
    /// O estado de uma sessão nativa mudou (resposta ao vivo, fila, fase, modo...): peça [`crate::Sessoes::estado`].
    Estado { id: String },
    /// Os pedidos de permissão mudaram (novo, respondido, cancelado): peça [`crate::Sessoes::pedidos`].
    Pedidos,
    /// Atividade para a linha do tempo do agente (pedido de permissão, aprovado, recusado, respondido), que não vira a
    /// atividade atual dele (o `addActivity(id, a, false)` do app original).
    Atividade { agente: String, atividade: Activity },
    /// Aviso "pede permissão" (`pergunta: false`) ou "tem uma pergunta" (`pergunta: true`): o `noticePermission`.
    Aviso { agente: String, texto: String, pergunta: bool },
}

#[derive(Clone, Default)]
pub struct Eventos {
    assinantes: Arc<Mutex<Vec<Sender<Evento>>>>,
}

impl Eventos {
    pub fn novo() -> Eventos {
        Eventos::default()
    }

    pub fn assinar(&self) -> Receiver<Evento> {
        let (tx, rx) = mpsc::channel();
        self.assinantes.lock().unwrap_or_else(|e| e.into_inner()).push(tx);
        rx
    }

    pub fn emitir(&self, e: Evento) {
        let mut lista = self.assinantes.lock().unwrap_or_else(|e| e.into_inner());
        lista.retain(|tx| tx.send(e.clone()).is_ok());
    }
}
