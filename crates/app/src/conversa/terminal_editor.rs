//! O terminal comum numa aba da área dos editores, como o "Move Terminal into Editor Area" do VS Code: o mesmo
//! terminal (a vista, com o histórico, e o processo) sai do painel de baixo e vira uma aba do editor, e volta. A aba do
//! editor é uma conversa só com aquele terminal (`so_terminal`), sem barra: as opções ficam no botão direito da aba
//! (`ide/vista/conversa_aba.rs`). E as abas fechadas do painel, para "Reabrir aba fechada" (Ctrl+Shift+T).
//!
//! Num grupo dividido, mover leva só o terminal ativo do grupo (como no VS Code): no editor, cada terminal fica numa
//! aba, e os outros do grupo continuam no painel.

use super::*;
use crate::menu::{Acao, ItemMenu};
use crate::painel::{self, Aba, Opcao, TerminalGuardado};

/// Depois de quanto tempo o app deixa de ser "recém-aberto" (os terminais de antes ainda podem aparecer na lista).
const ESPERA_DO_GUARDADO: std::time::Duration = std::time::Duration::from_secs(20);

/// Um terminal comum mudando de lugar (do painel para uma aba do editor, ou de volta): a vista (o mesmo terminal, com o
/// histórico e o processo) e o nome dado a ele em "Renomear…".
pub struct ShellMovido {
    aberto: ShellAberto,
    nome: Option<String>,
    marca: Option<painel::Marca>,
    guardado: Option<TerminalGuardado>,
}

impl Conversa {
    /// O que fica do terminal para reabri-lo depois de fechado (ou para ele voltar novo ao reabrir o app, sem o shell):
    /// a pasta, a conta, o nome dado, o shell, a cor e o ícone. O que não está aqui (o guardado que ainda não voltou)
    /// vem do que foi lido do disco.
    pub(super) fn terminal_fechado(&self, id: &str, cx: &App) -> Option<TerminalGuardado> {
        let antes = self.guardados.get(id);
        let cwd = self.pasta_do_shell(id, cx).filter(|c| !c.is_empty()).or_else(|| antes.map(|g| g.cwd.clone()).filter(|c| !c.is_empty()))?;
        let aberto = self.shells.iter().find(|s| s.id == id);
        let conta = aberto
            .and_then(|s| s.conta.clone())
            .or_else(|| self.pty_do_shell(id, cx).map(|p| p.account).filter(|a| !a.is_empty()))
            .or_else(|| antes.and_then(|g| g.conta.clone()));
        let shell = aberto.and_then(|s| s.programa.clone()).or_else(|| antes.and_then(|g| g.shell.clone()));
        let marca = self.marcas_shell.get(id).copied().unwrap_or_default();
        Some(TerminalGuardado { cwd, conta, nome: self.nomes_shell.get(id).cloned(), shell, cor: marca.cor, icone: marca.icone })
    }

    /// O terminal sai daqui sem ser encerrado (vai para outro lugar). No painel, a aba dele sai (na aba dividida, só o
    /// ativo sai do grupo, os outros ficam) e a vizinha aparece; o que aparecer é mostrado aqui mesmo, sem passar pela
    /// principal (que está mexendo no painel). `None`: o terminal não está aqui.
    pub fn soltar_shell(&mut self, id: &str, cx: &mut Context<Self>) -> Option<ShellMovido> {
        // a aba dividida (o id dela é o do primeiro): sai o ativo do grupo
        let id = match painel::grupo_de(&self.divisoes, id) {
            Some(g) if g.cabeca() == id => g.ativo().to_string(),
            _ => id.to_string(),
        };
        if !self.shells.iter().any(|s| s.id == id) {
            return None;
        }
        if self.renomeando.as_ref().is_some_and(|(r, _, _)| *r == id) {
            self.renomeando = None;
        }
        if self.encaixada() {
            if let Some(g) = painel::grupo_de(&self.divisoes, &id) {
                let k = g.terminais.iter().position(|t| *t == id).unwrap_or(0);
                let vizinho = g.terminais[if k > 0 { k - 1 } else { 1 }].clone();
                let estava = self.shell_atual.as_deref() == Some(id.as_str());
                self.tirar_do_grupo(&id);
                if estava {
                    self.mostrar_aba_de_shell(&vizinho, cx);
                }
            } else {
                let aba = Aba::Shell(id.clone());
                let visiveis = self.abas_visiveis(cx);
                let atual = self.aba_ativa();
                let proxima = painel::depois_de_fechar(&visiveis, &aba, atual.as_ref());
                self.painel.retain(|a| *a != aba);
                if atual.as_ref() == Some(&aba) || atual.is_none() {
                    match proxima {
                        Some(Aba::Shell(s)) => self.mostrar_aba_de_shell(&s, cx),
                        Some(Aba::Claude(c)) => {
                            self.shell_atual = None;
                            if self.agente_id.as_deref() != Some(c.as_str()) {
                                self.seguir(c, cx);
                            }
                        }
                        None => self.shell_atual = None,
                    }
                }
            }
            self.avisar_mudanca(cx);
        }
        let i = self.shells.iter().position(|s| s.id == id)?;
        let aberto = self.shells.remove(i);
        let nome = self.nomes_shell.remove(&id);
        let marca = self.marcas_shell.remove(&id);
        let guardado = self.guardados.remove(&id);
        if self.shell_atual.as_deref() == Some(id.as_str()) {
            self.shell_atual = None;
        }
        cx.notify();
        Some(ShellMovido { aberto, nome, marca, guardado })
    }

    /// Recebe o terminal vindo de outro lugar: no painel, na aba dele antes da aba `antes` (`None`: no fim); na aba do
    /// editor, é o terminal dela. Fica à vista, com o teclado nele.
    pub fn receber_shell(&mut self, m: ShellMovido, antes: Option<Aba>, cx: &mut Context<Self>) {
        let ShellMovido { aberto, nome, marca, guardado } = m;
        let id = aberto.id.clone();
        if let Some(n) = nome {
            self.nomes_shell.insert(id.clone(), n);
        }
        if let Some(m) = marca {
            self.marcas_shell.insert(id.clone(), m);
        }
        if let Some(g) = guardado {
            self.guardados.insert(id.clone(), g);
        }
        self.shells.retain(|s| s.id != id);
        self.shells.push(aberto);
        if self.encaixada() {
            let aba = Aba::Shell(id.clone());
            if !self.painel.contains(&aba) {
                self.painel.push(aba.clone());
            }
            painel::mover(&mut self.painel, &aba, &painel::Alvo { antes });
            self.avisar_mudanca(cx);
        } else {
            self.shell_esperado = None;
        }
        self.shell_atual = Some(id);
        self.focar_pendente = true;
        cx.notify();
    }

    /// A aba do editor de um terminal guardado (de antes do app fechar, ou da sala que voltou), com o que foi guardado
    /// dele (o nome, a cor, o ícone, a pasta e o shell): o terminal aparece quando estiver vivo na lista; se ele não
    /// existir mais, abre um novo igual no lugar (ou, com "Restaurar terminais ao abrir o app" desligado, a aba fecha).
    pub fn esperar_shell(&mut self, id: String, g: TerminalGuardado, cx: &mut Context<Self>) {
        if let Some(n) = g.nome.clone() {
            self.nomes_shell.insert(id.clone(), n);
        }
        if !g.marca().vazia() {
            self.marcas_shell.insert(id.clone(), g.marca());
        }
        self.guardados.insert(id.clone(), g);
        self.shell_esperado = Some(id.clone());
        self.garantir_vista_do_shell(&id, cx);
        if self.shells.iter().any(|s| s.id == id) {
            self.shell_atual = Some(id);
            self.shell_esperado = None;
        }
        cx.notify();
    }

    /// A cada desenho da aba do editor: o terminal guardado que ficou vivo aparece; o que não existe mais (a lista dos
    /// guardiões achados já veio) volta novo no lugar ou, com a preferência desligada, fecha a aba (pela principal, como
    /// o `exit`).
    pub(super) fn esperar_o_shell_do_editor(&mut self, ptys: &[PtyInfo], window: &mut Window, cx: &mut Context<Self>) {
        if !self.so_terminal {
            return;
        }
        if std::mem::take(&mut self.fechar_aba_pendente) {
            self.fechar_janela(window, cx);
            return;
        }
        let Some(id) = self.shell_esperado.clone().filter(|id| !self.restaurando.contains(id)) else { return };
        let existe = ptys.iter().any(|p| p.id == id && p.shell && p.exited_at.is_none());
        match painel::decidir(existe, self.lista_pronta(cx), crate::preferencias::Preferencias::global(cx).restaurar_terminais) {
            painel::Decisao::Volta => {
                self.garantir_vista_do_shell(&id, cx);
                if self.shells.iter().any(|s| s.id == id) {
                    self.shell_atual = Some(id);
                    self.shell_esperado = None;
                }
            }
            painel::Decisao::Esperar => {}
            painel::Decisao::Novo => self.restaurar_guardado(&id, cx),
            painel::Decisao::Sai => {
                self.shell_esperado = None;
                self.fechar_janela(window, cx);
            }
        }
    }

    /// Um terminal novo nesta aba do editor (o reaberto: na pasta, com a conta, o nome, o shell, a cor e o ícone do que
    /// fechou).
    pub fn abrir_shell_reaberto(&mut self, f: TerminalGuardado, cx: &mut Context<Self>) {
        self.cwd = Some(f.cwd.clone());
        let extra = Extra { nome: f.nome.clone(), marca: f.marca(), ..Default::default() };
        self.novo_shell_em(f.cwd, f.conta, f.shell, extra, cx);
    }

    /// O terminal da aba do editor (o pty), aberto ou esperando voltar.
    pub fn terminal_do_editor(&self) -> Option<String> {
        if !self.so_terminal {
            return None;
        }
        self.shells.first().map(|s| s.id.clone()).or_else(|| self.shell_esperado.clone())
    }

    /// O terminal da aba do editor está aberto aqui (com a tela)?
    pub fn com_tela(&self) -> bool {
        self.so_terminal && !self.shells.is_empty()
    }

    /// A aba do editor fechou (Ctrl+W, o "×", o botão do meio, o menu): o shell é encerrado, como o "×" do painel.
    /// Devolve o que guardar para reabrir.
    pub fn encerrar_terminal_do_editor(&mut self, cx: &mut Context<Self>) -> Option<TerminalGuardado> {
        let id = self.terminal_do_editor()?;
        let f = self.terminal_fechado(&id, cx);
        self.shell_esperado = None;
        self.encerrar_shell(&id, cx);
        cx.notify();
        f
    }

    /// O nome dado ao terminal em "Renomear…" (`None`: o da pasta).
    pub fn nome_dado(&self, id: &str) -> Option<String> {
        self.nomes_shell.get(id).cloned()
    }

    /// Dá (ou tira, com `None` ou o nome da pasta) o nome do terminal.
    pub fn dar_nome(&mut self, id: &str, nome: Option<String>, cx: &mut Context<Self>) {
        let pasta = self.shells.iter().find(|s| s.id == id).map(|s| s.nome.clone());
        match nome.filter(|n| Some(n) != pasta.as_ref()) {
            Some(n) => self.nomes_shell.insert(id.to_string(), n),
            None => self.nomes_shell.remove(id),
        };
        self.avisar_mudanca(cx);
        cx.notify();
    }

    /// O nome do terminal à vista (o dado ou o da pasta), para o campo de renomear.
    pub fn nome_do_terminal(&self, id: &str, cx: &App) -> String {
        self.nome_do_shell(id, cx)
    }

    /// "Reabrir aba fechada" no painel (Ctrl+Shift+T com o foco nele): o último terminal fechado volta, novo, na mesma
    /// pasta, com o mesmo nome e o mesmo shell, à vista. `false`: nenhum fechado.
    pub fn reabrir_fechado(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(f) = self.fechados.pop() else { return false };
        let extra = Extra { nome: f.nome.clone(), marca: f.marca(), ..Default::default() };
        self.novo_shell_em(f.cwd, f.conta, f.shell, extra, cx);
        true
    }

    /// O painel acabou de abrir? (Os terminais de antes do app fechar ainda podem aparecer na lista.)
    pub fn recem_aberta(&self) -> bool {
        self.nasceu.elapsed() < ESPERA_DO_GUARDADO
    }

    /// Os itens do menu do botão direito na aba do editor de um terminal comum (a IDE abre o menu e dá o fechar, o
    /// fechar as outras abas, o reabrir e como mostrar outro menu no mesmo ponto, o das cores e o dos ícones).
    #[allow(clippy::too_many_arguments)]
    pub fn itens_do_terminal_no_editor(
        este: WeakEntity<Conversa>,
        id: &str,
        x: f32,
        y: f32,
        opcoes: Vec<Opcao>,
        fechar: Acao,
        fechar_outras: Option<Acao>,
        reabrir: Option<Acao>,
        outro_menu: AbrirMenu,
        cx: &App,
    ) -> Vec<ItemMenu> {
        let pasta = este.upgrade().and_then(|c| c.read(cx).pasta_do_shell(id, cx));
        let (mudar_cor, mudar_icone) = Conversa::itens_de_marca(este.clone(), id, outro_menu);
        let com = |f: fn(&mut Conversa, &str, &mut Window, &mut Context<Conversa>)| {
            let (este, id) = (este.clone(), id.to_string());
            move |w: &mut Window, cx: &mut App| {
                let _ = este.update(cx, |c, cx| f(c, &id, w, cx));
            }
        };
        opcoes
            .into_iter()
            .filter_map(|o| {
                Some(match o {
                    Opcao::Sep => ItemMenu::Sep,
                    Opcao::Renomear => {
                        let (este, id) = (este.clone(), id.to_string());
                        ItemMenu::novo(tr!("Renomear…"), move |w, cx| {
                            let f = este.upgrade().and_then(|c| c.read(cx).ao_renomear_terminal.clone());
                            if let Some(f) = f {
                                f(id.clone(), x, y, w, cx);
                            }
                        })
                    }
                    Opcao::MudarCor => mudar_cor.clone(),
                    Opcao::MudarIcone => mudar_icone.clone(),
                    Opcao::Limpar => ItemMenu::novo(tr!("Limpar terminal"), com(|c, id, _, cx| c.limpar_shell(id, cx))),
                    Opcao::CopiarPasta => {
                        let p = pasta.clone();
                        ItemMenu::novo(tr!("Copiar caminho da pasta"), move |_, cx| {
                            if let Some(p) = &p {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(p.clone()));
                            }
                        })
                        .dica(pasta.clone())
                    }
                    Opcao::MoverParaPainel => {
                        let (este, id) = (este.clone(), id.to_string());
                        ItemMenu::novo(tr!("Mover para o painel"), move |_, cx| {
                            let f = este.upgrade().and_then(|c| c.read(cx).ao_mover_terminal.clone());
                            if let Some(f) = f {
                                let id = id.clone();
                                cx.defer(move |cx| f(id, Lugar::Embaixo, cx));
                            }
                        })
                    }
                    Opcao::Fechar => {
                        let fechar = fechar.clone();
                        ItemMenu::novo(tr!("Fechar"), move |w, cx| fechar(w, cx)).dica(Some(tr!("Encerra o shell").to_string()))
                    }
                    Opcao::FecharOutrasAbas => {
                        let f = fechar_outras.clone()?;
                        ItemMenu::novo(tr!("Fechar as outras abas"), move |w, cx| f(w, cx))
                    }
                    Opcao::Reabrir => {
                        let f = reabrir.clone()?;
                        ItemMenu::novo(tr!("Reabrir aba fechada"), move |w, cx| f(w, cx)).atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ReabrirAba))
                    }
                    _ => return None,
                })
            })
            .collect()
    }
}
