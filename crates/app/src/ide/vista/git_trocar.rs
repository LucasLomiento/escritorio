//! Trocar de branch com alterações, como no GitHub Desktop: uma pergunta com duas saídas. "Levar as alterações para
//! <branch>" (stash, troca, stash pop; o conflito no pop é avisado) ou "Deixar em <branch atual>" (um stash marcado com a
//! branch: ao voltar a ela, o painel oferece "Restaurar as alterações deixadas aqui").

use super::*;
use crate::ide::git_acoes::{BranchRef, Stash};
use crate::ide::git_remotos as gr;

impl Ide {
    /// As branches locais (para a troca para uma do remoto achar a local de mesmo nome).
    fn locais(&self) -> Vec<String> {
        self.gp.branches.clone().unwrap_or_default().into_iter().filter(|x| !x.remota).map(|x| x.nome).collect()
    }

    /// Há alterações que a troca levaria ou deixaria? (o seletor pergunta antes de trocar)
    pub(super) fn tem_alteracoes(&self) -> bool {
        self.git.as_ref().is_some_and(|g| !g.mudancas.is_empty())
    }

    /// A pergunta antes de trocar com alterações: levar para a outra branch ou deixar nesta (sem branch atual, só levar).
    pub(super) fn perguntar_troca(&mut self, b: BranchRef, cx: &mut Context<Self>) {
        self.gp.seletor = false;
        self.menu = None;
        let destino = b.nome.split_once('/').filter(|_| b.remota).map(|(_, n)| n.to_string()).unwrap_or_else(|| b.nome.clone());
        let atual = self.git.as_ref().and_then(|g| g.branch.clone());
        let b1 = b.clone();
        let outra: Option<(String, AcaoConfirmada)> = atual.clone().map(|a| {
            let b2 = b.clone();
            let a2 = a.clone();
            let acao: AcaoConfirmada = Rc::new(move |ide: &mut Ide, cx: &mut Context<Ide>| ide.deixar_e_trocar(a2.clone(), b2.clone(), cx));
            (trf!("Deixar em {atual}", atual = a), acao)
        });
        let texto = match &atual {
            Some(a) => trf!("Levar: as alterações vão junto para {destino} (se derem conflito lá, você resolve). Deixar: elas ficam guardadas em {atual} (num stash) e o painel oferece restaurá-las quando você voltar a ela.", destino = destino.clone(), atual = a.clone()),
            None => trf!("As alterações vão junto para {destino} (se derem conflito lá, você resolve).", destino = destino.clone()),
        };
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Você tem alterações. O que fazer com elas ao trocar para {destino}?", destino = destino.clone()),
            texto,
            botao: trf!("Levar as alterações para {destino}", destino),
            acao: Rc::new(move |ide, cx| ide.levar_e_trocar(b1.clone(), cx)),
            outra,
            nao_perguntar: None,
            neutro: true,
        });
        cx.notify();
    }

    fn levar_e_trocar(&mut self, b: BranchRef, cx: &mut Context<Self>) {
        let locais = self.locais();
        let nome = b.nome.clone();
        self.operar(
            trf!("Trocando para {nome}…", nome),
            move |raiz| gr::levar_alteracoes(raiz, &b, &locais),
            move |ide, r, cx| match r {
                Ok(None) => ide.nota(trf!("Agora em {nome}, com as suas alterações.", nome)),
                Ok(Some(saida)) => {
                    ide.gp.erro = Some(git_painel::ErroGit {
                        titulo: trf!("Agora em {nome}, mas as alterações trazidas deram conflito: resolva os arquivos marcados com ! (o stash continua na lista, em Histórico > Stashes).", nome),
                        saida,
                        acao: None,
                        outra: None,
                    });
                    cx.notify();
                }
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    fn deixar_e_trocar(&mut self, atual: String, b: BranchRef, cx: &mut Context<Self>) {
        let locais = self.locais();
        let nome = b.nome.clone();
        let a2 = atual.clone();
        self.operar(
            trf!("Trocando para {nome}…", nome),
            move |raiz| gr::deixar_alteracoes(raiz, &a2, &b, &locais),
            move |ide, r, _| match r {
                Ok(()) => ide.nota(trf!("Agora em {nome}. As alterações ficaram guardadas em {atual}.", nome, atual)),
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// O stash das alterações deixadas na branch atual, se houver.
    pub(super) fn deixadas_aqui(&self) -> Option<Stash> {
        let b = self.git.as_ref()?.branch.clone()?;
        let info = self.gp.info.as_ref()?;
        gr::stash_deixado(&info.stashes, &b).cloned()
    }

    pub(super) fn restaurar_deixadas(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.deixadas_aqui() else { return };
        self.operar(
            tr!("Restaurando as alterações…").into(),
            move |raiz| gr::restaurar_deixadas(raiz, &s.nome),
            |ide, r, _| match r {
                Ok(()) => ide.nota(tr!("Alterações restauradas.").into()),
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// No topo do painel, ao voltar à branch onde as alterações foram deixadas: "Restaurar as alterações deixadas aqui".
    pub(super) fn deixadas_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.deixadas_aqui()?;
        let ocupado = self.gp.ocupado.is_some();
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .border_1()
                .border_color(t.foco.opacity(0.5))
                .text_size(px(t.fontes.ui_tamanho * 0.8125))
                .child(svg().path("icons/archive-restore.svg").flex_none().size(px(13.)).text_color(t.apagado))
                .child(div().flex_1().min_w_0().text_color(t.texto).child(trf!("Há alterações deixadas nesta branch ({quando}).", quando = quando(s.em))))
                .child(
                    div()
                        .id("git-restaurar-deixadas")
                        .debug_selector(|| "git-restaurar-deixadas".into())
                        .flex_none()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(t.el_fundo)
                        .text_color(t.texto)
                        .hover(|d| d.bg(t.el_hover))
                        .when(!ocupado, |d| d.on_click(cx.listener(|this, _, _, cx| this.restaurar_deixadas(cx))))
                        .child(tr!("Restaurar as alterações deixadas aqui")),
                )
                .into_any_element(),
        )
    }
}
