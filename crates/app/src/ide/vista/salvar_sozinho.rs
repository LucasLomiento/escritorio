//! Salvar sozinho e formatar, como no VS Code (`files.autoSave`, `editor.formatOnSave`, Shift+Alt+F).
//!
//! O salvar sozinho (Configurações > Editor) tem os modos do VS Code: depois de uma pausa (1 s sem digitar), ao sair do
//! editor (trocar de aba, clicar fora dele) ou ao sair da janela do app. Fica de fora a aba em conflito com o disco
//! (o arquivo mudou lá enquanto havia mudança aqui), a que recuperou texto não salvo sobre um arquivo que mudou e a de
//! um arquivo que sumiu do disco: essas esperam o Ctrl+S, que pergunta.
//!
//! Formatar o documento (Shift+Alt+F, o menu do editor) pede a formatação ao servidor de linguagem do arquivo; com
//! "Formatar ao salvar" ligado, o Ctrl+S formata antes de gravar (o salvar sozinho não formata, como no VS Code). Se o
//! servidor demorar, o arquivo é salvo sem formatar.

use super::lsp::estrutura as lsp_estrutura;
use super::*;
use crate::preferencias::{Preferencias, SalvarSozinho};
use std::cell::Cell;

/// O salvar sozinho "depois de uma pausa" espera isto depois da última tecla (o `files.autoSaveDelay` padrão).
pub const PAUSA: Duration = Duration::from_millis(1_000);
/// O Ctrl+S com "Formatar ao salvar" espera o servidor no máximo isto.
const ESPERA_FORMATAR: Duration = Duration::from_millis(1_500);

/// A aba pode ser salva sozinha agora (`agora`: quando, `pausa`: só depois da pausa desde a última mudança).
pub(crate) fn pode_salvar_sozinha(a: &Aba, agora: Instant, pausa: Option<Duration>) -> bool {
    let editor = a.diff.is_none() && matches!(a.vista, Vista::Editor(_));
    let parada = match (pausa, a.mudou) {
        (Some(p), Some(t)) => agora.saturating_duration_since(t) >= p,
        (Some(_), None) => false,
        (None, _) => true,
    };
    editor && a.sujo && !a.conflito && !a.recuperado && parada
}

impl Ide {
    /// Salva as abas que podem ser salvas sozinhas (cada arquivo uma vez). `pausa`: só as paradas há tanto tempo.
    fn salvar_as_paradas(&mut self, pausa: Option<Duration>, so: Option<&str>, cx: &mut Context<Self>) {
        let agora = Instant::now();
        let mut vistos = HashSet::new();
        let alvos: Vec<usize> = self
            .abas
            .iter()
            .enumerate()
            .filter(|(_, a)| so.is_none_or(|id| a.id == id))
            .filter(|(_, a)| pode_salvar_sozinha(a, agora, pausa))
            // o arquivo precisa existir (o que sumiu espera o Ctrl+S)
            .filter(|(_, a)| nucleo::caminhos::e_absoluto(&a.caminho) || resolver_dentro(&self.raiz, &a.caminho).is_some_and(|p| p.is_file()))
            .filter(|(_, a)| vistos.insert(a.caminho.clone()))
            .map(|(i, _)| i)
            .collect();
        for i in alvos {
            self.salvar_aba(i, false, cx);
        }
    }

    /// A cada segundo: no modo "depois de uma pausa", as abas paradas há 1 s.
    pub(super) fn salvar_sozinho_na_pausa(&mut self, cx: &mut Context<Self>) {
        if Preferencias::global(cx).salvar_sozinho() == SalvarSozinho::Pausa {
            self.salvar_as_paradas(Some(PAUSA), None, cx);
        }
    }

    /// O editor perdeu o foco ou a aba deixou de ser a ativa: no modo "ao sair do editor", salva a aba `id`.
    pub(super) fn salvar_sozinho_ao_sair(&mut self, id: &str, cx: &mut Context<Self>) {
        if Preferencias::global(cx).salvar_sozinho() == SalvarSozinho::Foco {
            self.salvar_as_paradas(None, Some(id), cx);
        }
    }

    /// A janela perdeu o foco: nos modos "ao sair do editor" e "ao sair da janela", salva todas.
    pub(super) fn salvar_sozinho_ao_sair_da_janela(&mut self, cx: &mut Context<Self>) {
        if matches!(Preferencias::global(cx).salvar_sozinho(), SalvarSozinho::Foco | SalvarSozinho::Janela) {
            self.salvar_as_paradas(None, None, cx);
        }
    }

    /// Antes de desenhar: a aba ativa de um grupo mudou (a de antes sai: no modo "ao sair do editor", salva) e, na
    /// primeira vez, liga o aviso de a janela perder o foco.
    pub(super) fn conferir_saidas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ativacao_ligada {
            self.ativacao_ligada = true;
            cx.observe_window_activation(window, |this: &mut Ide, window, cx| {
                if !window.is_window_active() {
                    this.salvar_sozinho_ao_sair_da_janela(cx);
                }
            })
            .detach();
        }
        let agora = self.ativas.clone();
        let antes = std::mem::replace(&mut self.ativas_antes, agora.clone());
        for (g, id) in antes.iter().enumerate() {
            if let Some(id) = id
                && !agora.contains(&Some(id.clone()))
                && g < MAX_GRUPOS
            {
                self.salvar_sozinho_ao_sair(id, cx);
            }
        }
    }

    /// Ctrl+S: salva a aba ativa; com "Formatar ao salvar" e um servidor que formata, formata antes.
    pub(super) fn salvar_com_formatar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.ativa() else { return };
        let formatar = Preferencias::global(cx).formatar_ao_salvar;
        let ed = match &self.abas[i].vista {
            Vista::Editor(ed) if formatar && self.abas[i].diff.is_none() && lsp_estrutura::formata(ed, cx) => ed.clone(),
            _ => {
                self.salvar_aba(i, false, cx);
                return;
            }
        };
        let id = self.abas[i].id.clone();
        let feito = Rc::new(Cell::new(false));
        let ide = cx.entity().downgrade();
        // salva uma vez só: quando o servidor responder ou quando a espera acabar
        let salvar = {
            let (feito, ide, id) = (feito.clone(), ide.clone(), id.clone());
            move |cx: &mut App| {
                if feito.replace(true) {
                    return;
                }
                let _ = ide.update(cx, |ide: &mut Ide, cx| {
                    if let Some(i) = ide.abas.iter().position(|a| a.id == id) {
                        // formatar sem mudar nada não deixa a aba suja: o Ctrl+S grava mesmo assim (o arquivo pode ter
                        // mudado no disco por fora)
                        ide.salvar_aba(i, false, cx);
                    }
                });
            }
        };
        let salvar2 = salvar.clone();
        let pedido = lsp_estrutura::formatar(&ed, window, cx, move |_, _, cx| salvar(cx));
        if !pedido {
            salvar2(cx);
            return;
        }
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(ESPERA_FORMATAR).await;
            cx.update(|cx| salvar2(cx));
        })
        .detach();
    }

    /// Shift+Alt+F: formata o arquivo aberto pelo servidor de linguagem dele.
    pub(super) fn formatar_documento(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ed, caminho)) = self.editor_ativo() else { return };
        let ide = cx.entity().downgrade();
        let nome = nome_de(&caminho);
        let pedido = lsp_estrutura::formatar(&ed, window, cx, move |r, _, cx| {
            if let Err(e) = r {
                let _ = ide.update(cx, |ide: &mut Ide, cx| {
                    ide.aviso(trf!("Não formatou {nome}: {e}", nome, e));
                    cx.notify();
                });
            }
        });
        if !pedido {
            self.nota(tr!("Sem servidor de linguagem que formate este arquivo.").into());
            cx.notify();
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_a_parada_sem_conflito() {
        let mut a = Aba::vazia("arquivo:a.txt".into(), "a.txt".into());
        let agora = Instant::now();
        // sem editor: não
        a.sujo = true;
        a.mudou = Some(agora - Duration::from_secs(2));
        assert!(!pode_salvar_sozinha(&a, agora, Some(PAUSA)));
    }
}
