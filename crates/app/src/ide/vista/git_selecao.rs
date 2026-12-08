//! Vários arquivos selecionados na lista de Alterações, como na árvore: Ctrl junta ou tira um, Shift pega o intervalo;
//! o clique sem nada abre o diff (e seleciona só ele). O botão direito num arquivo da seleção vale para todos: incluir ou
//! tirar do commit, descartar, ignorar, copiar os caminhos.

use super::*;
use crate::ide::git_acoes as ga;

impl Ide {
    /// O arquivo está na seleção de vários (com dois ou mais, a lista os marca).
    pub(super) fn selecionado_no_git(&self, caminho: &str) -> bool {
        self.gp.extra.selecao.len() > 1 && self.gp.extra.selecao.contains(caminho)
    }

    /// As mudanças selecionadas (na ordem da lista; as que sumiram do status ficam de fora).
    pub(super) fn mudancas_selecionadas(&self) -> Vec<Mudanca> {
        self.mudancas_do_foco().into_iter().filter(|m| self.gp.extra.selecao.contains(&m.caminho)).collect()
    }

    /// Clique num arquivo da lista: Ctrl junta ou tira; Shift, o intervalo desde o último; sem nada, abre o diff (o
    /// conflito abre o arquivo) e fica só ele selecionado.
    pub(super) fn clique_mudanca(&mut self, m: &Mudanca, ev: &gpui::ClickEvent, cx: &mut Context<Self>) {
        let mods = ev.modifiers();
        let (ctrl, shift) = (mods.control || mods.platform, mods.shift);
        let ex = &mut self.gp.extra;
        if ctrl {
            if !ex.selecao.remove(&m.caminho) {
                ex.selecao.insert(m.caminho.clone());
            }
            ex.ancora = Some(m.caminho.clone());
        } else if shift && ex.ancora.is_some() {
            let ordem: Vec<String> = self.mudancas_do_foco().into_iter().map(|m| m.caminho).collect();
            let ex = &mut self.gp.extra;
            let a = ex.ancora.clone().unwrap_or_default();
            if let (Some(i), Some(j)) = (ordem.iter().position(|x| *x == a), ordem.iter().position(|x| *x == m.caminho)) {
                let (i, j) = (i.min(j), i.max(j));
                ex.selecao = ordem[i..=j].iter().cloned().collect();
            }
        } else {
            ex.selecao = HashSet::from([m.caminho.clone()]);
            ex.ancora = Some(m.caminho.clone());
            if m.tipo == TipoGit::Conflito {
                // o conflito abre no editor, para resolver
                self.abrir_caminho(&m.caminho, None, cx);
            } else {
                self.abrir_diff(m, None, ev.click_count() < 2, cx);
            }
        }
        cx.notify();
    }

    /// Botão direito: num arquivo da seleção (com vários), o menu dela; senão, só ele fica selecionado e o menu é o dele.
    pub(super) fn clique_direito_mudanca(&mut self, m: Mudanca, x: f32, y: f32, cx: &mut Context<Self>) {
        if self.selecionado_no_git(&m.caminho) {
            let sel = self.mudancas_selecionadas();
            if sel.len() > 1 {
                self.menu_selecao_git(sel, x, y, cx);
                return;
            }
        }
        self.gp.extra.selecao = HashSet::from([m.caminho.clone()]);
        self.gp.extra.ancora = Some(m.caminho.clone());
        self.menu_mudanca(m, x, y, cx);
    }

    /// O menu de vários arquivos.
    fn menu_selecao_git(&mut self, sel: Vec<Mudanca>, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let ocupado = self.gp.ocupado.is_some();
        let n = sel.len();
        let normais: Vec<Mudanca> = sel.iter().filter(|m| m.tipo != TipoGit::Conflito).cloned().collect();
        let fora: Vec<Mudanca> = normais.iter().filter(|m| git_painel::marca_de(m) != git_painel::Marca::Sim).cloned().collect();
        let dentro: Vec<Mudanca> = normais.iter().filter(|m| m.indice).cloned().collect();
        let caminhos: Vec<String> = sel.iter().map(|m| m.caminho.clone()).collect();
        let acao = |f: AcaoNaIde| {
            let fraca = fraca.clone();
            move |w: &mut Window, cx: &mut App| {
                let _ = fraca.update(cx, |ide, cx| f(ide, w, cx));
            }
        };
        let (f1, f2, f3, f4) = (fora.clone(), dentro.clone(), normais.clone(), normais.clone());
        let (c1, c2) = (caminhos.clone(), caminhos);
        let itens = vec![
            ItemMenu::novo(trn!(fora.len(), "Incluir {n} arquivo no commit", "Incluir {n} arquivos no commit"), acao(Box::new(move |ide, _, cx| ide.incluir(f1.clone(), true, cx)))).desativado(ocupado || fora.is_empty()),
            ItemMenu::novo(trn!(dentro.len(), "Tirar {n} arquivo do commit", "Tirar {n} arquivos do commit"), acao(Box::new(move |ide, _, cx| ide.incluir(f2.clone(), false, cx)))).desativado(ocupado || dentro.is_empty()),
            ItemMenu::Sep,
            ItemMenu::novo(trn!(normais.len(), "Descartar alterações em {n} arquivo…", "Descartar alterações em {n} arquivos…"), acao(Box::new(move |ide, _, cx| ide.pedir_descartar(f3.clone(), cx)))).desativado(ocupado || normais.is_empty()),
            ItemMenu::novo(trn!(n, "Ignorar {n} arquivo (.gitignore)", "Ignorar {n} arquivos (.gitignore)"), acao(Box::new(move |ide, _, cx| ide.ignorar_varios(f4.iter().map(|m| m.caminho.clone()).collect(), cx)))).desativado(ocupado || normais.is_empty()),
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Copiar caminhos"), acao(Box::new(move |ide, _, cx| ide.copiar_caminhos(&c1, false, cx)))),
            ItemMenu::novo(tr!("Copiar caminhos relativos"), acao(Box::new(move |ide, _, cx| ide.copiar_caminhos(&c2, true, cx)))),
        ];
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// Ignora vários arquivos de uma vez (uma linha para cada no `.gitignore` da pasta da sala).
    fn ignorar_varios(&mut self, caminhos: Vec<String>, cx: &mut Context<Self>) {
        let n = caminhos.len();
        self.operar(
            tr!("Ignorando…").into(),
            move |raiz| {
                for c in &caminhos {
                    ga::ignorar(raiz, &ga::padrao_do_gitignore(c))?;
                }
                Ok(())
            },
            move |ide, r, _| match r {
                Ok(()) => {
                    ide.gp.extra.selecao.clear();
                    ide.nota(trn!(n, "{n} arquivo entrou no .gitignore.", "{n} arquivos entraram no .gitignore."));
                }
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }
}
