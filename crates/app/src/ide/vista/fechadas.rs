//! "Reabrir aba fechada" (Ctrl+Shift+T), como no VS Code: as últimas abas fechadas do editor desta sala (até
//! `painel::MAX_FECHADAS`), com o que é preciso para reabrir cada uma. O arquivo volta no grupo e na posição de antes;
//! a conversa do Claude volta numa aba, se a sessão ainda existir; o terminal comum (o shell foi encerrado ao fechar)
//! volta novo, na mesma pasta, com o mesmo nome e o mesmo shell. Quem reabre a conversa e o terminal é a principal
//! (`principal/terminais.rs`); o arquivo, a IDE no desenho seguinte (o editor precisa da janela). A pilha é da IDE da
//! sala aberta: trocar de sala começa outra.

use super::grupos;
use super::{Aba, Ide, Vista};
use crate::menu::{ItemMenu, Menu};
use crate::painel::TerminalGuardado;
use gpui::{App, Context, Window};

/// Uma aba fechada do editor. `grupo` e `posicao`: onde ela estava (a ordem entre as abas do grupo).
#[derive(Clone, Debug, PartialEq)]
pub enum Fechada {
    /// Um arquivo (ou o diff dele: a referência e o caminho antigo, como na aba).
    Arquivo { caminho: String, diff: Option<(Option<String>, Option<String>)>, grupo: usize, posicao: usize },
    /// A conversa de um agente (a sessão continuou rodando).
    Conversa { agente: String, grupo: usize, posicao: usize },
    /// Um terminal comum (encerrado ao fechar).
    Terminal { terminal: TerminalGuardado, grupo: usize, posicao: usize },
}

impl Fechada {
    /// O que guardar da aba `i` ao fechá-la (`None`: não volta, como a "Comparar" do texto não salvo).
    pub fn da_aba(abas: &[Aba], i: usize, terminal: Option<TerminalGuardado>) -> Option<Fechada> {
        let a = abas.get(i)?;
        let (grupo, posicao) = (a.grupo, grupos::posicao_no_grupo(abas, i).unwrap_or(0));
        // pelo id: "conversa:<agente>" e "shell:<pty>" (as de arquivo começam com "arquivo:" ou "diff:")
        if let Some(agente) = super::agente_do_id(&a.id) {
            return Some(Fechada::Conversa { agente: agente.to_string(), grupo, posicao });
        }
        if super::terminal_do_id(&a.id).is_some() {
            return terminal.map(|terminal| Fechada::Terminal { terminal, grupo, posicao });
        }
        if a.diff.as_ref().is_some_and(|(r, _)| r.as_deref() == Some(super::nao_salvos::COMPARAR)) {
            return None;
        }
        // a aba Git não volta por aqui (abre de novo pelo painel do git)
        if matches!(a.vista, Vista::Git) {
            return None;
        }
        Some(Fechada::Arquivo { caminho: a.caminho.clone(), diff: a.diff.clone(), grupo, posicao })
    }

    /// O id da aba do arquivo (`arquivo:caminho` ou `diff:ref:caminho`, como as guardadas).
    fn id_do_arquivo(caminho: &str, diff: &Option<(Option<String>, Option<String>)>) -> String {
        match diff {
            None => format!("arquivo:{caminho}"),
            Some((r, _)) => format!("diff:{}:{caminho}", r.clone().unwrap_or_default()),
        }
    }
}

impl Ide {
    /// Guarda a aba que fechou (a mais antiga sai passando de `MAX_FECHADAS`).
    pub(super) fn guardar_fechada(&mut self, f: Option<Fechada>) {
        if let Some(f) = f {
            crate::painel::guardar_fechada(&mut self.fechadas, f);
        }
    }

    /// Há aba fechada para reabrir?
    pub fn tem_fechada(&self) -> bool {
        !self.fechadas.is_empty()
    }

    /// Tira a última aba fechada da pilha (quem chama a reabre).
    pub fn tirar_fechada(&mut self) -> Option<Fechada> {
        self.fechadas.pop()
    }

    /// Reabre o arquivo fechado no desenho seguinte (o editor precisa da janela). `false`: ele não existe mais (o diff
    /// de um commit não precisa do arquivo no disco).
    pub fn reabrir_arquivo(&mut self, f: Fechada, cx: &mut Context<Self>) -> bool {
        let Fechada::Arquivo { caminho, diff, .. } = &f else { return false };
        let existe = crate::ide::resolver_aba(&self.raiz, caminho).is_some_and(|p| p.is_file());
        let de_commit = diff.as_ref().is_some_and(|(r, _)| r.as_deref().is_some_and(|r| !r.is_empty()));
        if !existe && !de_commit {
            return false;
        }
        self.reabrir_pendente = Some(f);
        cx.notify();
        true
    }

    /// No desenho: o arquivo reaberto entra no grupo e na posição de antes (o grupo que fechou volta, se ainda cabe), à
    /// frente. Já aberto ali, só vem para a frente.
    pub(super) fn reabrir_o_pendente(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Fechada::Arquivo { caminho, diff, grupo, posicao }) = self.reabrir_pendente.take() else { return };
        let id = Fechada::id_do_arquivo(&caminho, &diff);
        let (g, novo) = grupos::grupo_de_entrada(grupo, self.grupos, self.grupo_foco);
        if let Some(i) = self.abas.iter().position(|a| a.id == id && a.grupo == g) {
            self.ativar_aba(i, cx);
            return;
        }
        if novo {
            self.grupos += 1;
            self.proporcao = grupos::PROPORCAO_PADRAO;
            self.ativas[g] = None;
        }
        let mut aba = Aba::vazia(id, caminho.clone());
        aba.grupo = g;
        let eh_diff = diff.is_some();
        match diff {
            Some(d) => {
                aba.diff = Some(d);
                aba.vista = Vista::Aviso("…".into());
            }
            None => {
                aba.tamanho = crate::ide::resolver_aba(&self.raiz, &caminho).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0);
                self.encher_arquivo(&mut aba, window, cx);
            }
        }
        let i = grupos::indice_para(&self.abas, g, posicao);
        self.abas.insert(i, aba);
        self.ativar_aba(i, cx);
        if eh_diff {
            self.preencher_diff(i, cx);
        }
    }

    /// Botão direito na aba de um arquivo: Fechar, Fechar as outras abas (as do grupo) e Reabrir aba fechada.
    pub(super) fn menu_da_aba_de_arquivo(&mut self, id_aba: String, g: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        if !self.abas.iter().any(|a| a.id == id_aba && a.grupo == g) {
            return;
        }
        let outras = self.abas.iter().filter(|a| a.grupo == g).count() > 1;
        let fraca = cx.entity().downgrade();
        let mut itens = Vec::new();
        {
            let (f, id) = (fraca.clone(), id_aba.clone());
            itens.push(
                ItemMenu::novo(tr!("Fechar"), move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| {
                        if let Some(i) = ide.abas.iter().position(|a| a.id == id && a.grupo == g) {
                            ide.fechar_aba(i, false, x, y, cx);
                        }
                    });
                })
                .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::FecharAba)),
            );
        }
        if outras {
            let (f, id) = (fraca.clone(), id_aba.clone());
            itens.push(ItemMenu::novo(tr!("Fechar as outras abas"), move |_, cx| {
                let _ = f.update(cx, |ide: &mut Ide, cx| ide.fechar_outras_do_grupo(&id, g, cx));
            }));
        }
        // a aba de um modelo 3D: abrir no Bambu Studio
        if let Some(b) = id_aba.strip_prefix("arquivo:").and_then(|c| self.item_bambu_studio(&[c.to_string()], cx)) {
            itens.push(ItemMenu::Sep);
            itens.push(b);
        }
        // a aba de um arquivo: o histórico e o blame dele (na aba Git)
        if let Some(c) = id_aba.strip_prefix("arquivo:") {
            let extra = self.itens_git_do_arquivo(c, cx);
            if !extra.is_empty() {
                itens.push(ItemMenu::Sep);
                itens.extend(extra);
            }
        }
        if let Some(r) = self.item_reabrir(cx) {
            itens.push(ItemMenu::Sep);
            itens.push(r);
        }
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// "Reabrir aba fechada" para os menus das abas (só com alguma fechada): a principal reabre (a conversa e o
    /// terminal precisam dela).
    pub(super) fn item_reabrir(&self, cx: &App) -> Option<ItemMenu> {
        if self.fechadas.is_empty() {
            return None;
        }
        let f = self.ao_conversa.clone()?;
        Some(
            ItemMenu::novo(tr!("Reabrir aba fechada"), move |_, cx| {
                let f = f.clone();
                cx.defer(move |cx| f(super::PedidoConversa::Reabrir, cx));
            })
            .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ReabrirAba)),
        )
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::painel::{guardar_fechada, MAX_FECHADAS};

    fn arquivo(caminho: &str, grupo: usize) -> Aba {
        let mut a = Aba::vazia(format!("arquivo:{caminho}"), caminho.into());
        a.grupo = grupo;
        a
    }

    #[test]
    fn guarda_o_grupo_e_a_posicao_de_cada_tipo() {
        let mut diff = Aba::vazia("diff::b.rs".into(), "b.rs".into());
        diff.diff = Some((None, Some("velho.rs".into())));
        diff.grupo = 1;
        let mut comparar = Aba::vazia("diff:~comparar:c.rs".into(), "c.rs".into());
        comparar.diff = Some((Some(super::super::nao_salvos::COMPARAR.into()), None));
        let abas = vec![arquivo("a.rs", 0), arquivo("x.rs", 1), diff, arquivo("d.rs", 0), comparar];
        // a d.rs é a segunda do grupo 0
        assert_eq!(Fechada::da_aba(&abas, 3, None), Some(Fechada::Arquivo { caminho: "d.rs".into(), diff: None, grupo: 0, posicao: 1 }));
        // o diff guarda a referência e o caminho antigo
        assert_eq!(Fechada::da_aba(&abas, 2, None), Some(Fechada::Arquivo { caminho: "b.rs".into(), diff: Some((None, Some("velho.rs".into()))), grupo: 1, posicao: 1 }));
        assert_eq!(Fechada::id_do_arquivo("b.rs", &Some((None, None))), "diff::b.rs");
        assert_eq!(Fechada::id_do_arquivo("b.rs", &Some((Some("abc".into()), None))), "diff:abc:b.rs");
        assert_eq!(Fechada::id_do_arquivo("a.rs", &None), "arquivo:a.rs");
        // a "Comparar" (o disco x o não salvo) não volta
        assert_eq!(Fechada::da_aba(&abas, 4, None), None);
        assert_eq!(Fechada::da_aba(&abas, 9, None), None);
    }

    #[test]
    fn conversa_guarda_o_agente_e_o_terminal_o_que_reabre_um_novo() {
        let mut conversa = Aba::vazia("conversa:ag1".into(), String::new());
        conversa.grupo = 1;
        let mut terminal = Aba::vazia("shell:p7".into(), String::new());
        terminal.grupo = 1;
        let abas = vec![arquivo("a.rs", 0), conversa, terminal];
        assert_eq!(Fechada::da_aba(&abas, 1, None), Some(Fechada::Conversa { agente: "ag1".into(), grupo: 1, posicao: 0 }));
        // o terminal: a pasta, a conta, o nome dado e o shell (para abrir um novo igual)
        let t = TerminalGuardado { cwd: "/projeto".into(), conta: Some("acc".into()), nome: Some("servidor".into()), shell: Some(("/bin/bash".into(), vec!["-l".into()])), ..Default::default() };
        assert_eq!(Fechada::da_aba(&abas, 2, Some(t.clone())), Some(Fechada::Terminal { terminal: t, grupo: 1, posicao: 1 }));
        // sem a pasta (o guardado que nem voltou), não há o que reabrir
        assert_eq!(Fechada::da_aba(&abas, 2, None), None);
    }

    #[test]
    fn pilha_das_abas_do_editor() {
        let mut p: Vec<Fechada> = Vec::new();
        for i in 0..(MAX_FECHADAS + 3) {
            guardar_fechada(&mut p, Fechada::Conversa { agente: format!("ag{i}"), grupo: 0, posicao: 0 });
        }
        assert_eq!(p.len(), MAX_FECHADAS);
        assert_eq!(p.pop(), Some(Fechada::Conversa { agente: format!("ag{}", MAX_FECHADAS + 2), grupo: 0, posicao: 0 }));
    }
}
