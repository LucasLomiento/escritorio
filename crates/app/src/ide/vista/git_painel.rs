//! O painel do git (a aba Alterações), no espírito do GitHub Desktop e do Source Control do VS Code: a branch com o
//! seletor (trocar, criar, renomear, apagar), o botão de sincronizar (Publicar branch, Push ↑N, Pull ↓M, Buscar),
//! a lista de alterações com a caixa de incluir no commit (o índice do git), o menu de cada arquivo (descartar,
//! ignorar, abrir, mostrar na pasta, copiar caminho), a caixa de commit (resumo, descrição, amend, Ctrl+Enter) com o
//! "Desfazer", o merge em andamento (conflitos, abortar, concluir), o stash e o `git init`. O desenho fica em
//! `git_desenho.rs`; os comandos em `ide/git_acoes.rs`.
//!
//! Cada operação roda numa tarefa de fundo (a interface não trava; o painel mostra o que está rodando e os botões ficam
//! parados até acabar) e, no fim, o git, o painel, a árvore e o histórico são relidos. Push, pull, fetch e publicar só
//! rodam pelo clique: nada fala com o remoto sozinho (a releitura de 4 s é só o `git status` local).

use super::*;
use crate::ide::git_acoes::{self as ga, BranchRef, Falha, Info, Operacao, TipoFalha};
use gpui_kit::component::input::TextareaState;

/// O que roda com o nome confirmado.
pub(super) type AcaoNome = Rc<dyn Fn(&mut Ide, String, &mut Context<Ide>)>;

/// O que a caixa do nome pergunta: o título, o valor inicial, a dica do campo, o botão e se aceita vazio.
pub(super) struct Pergunta {
    titulo: String,
    valor: String,
    dica: &'static str,
    botao: String,
    vazio_vale: bool,
}

/// Um nome pedido numa caixa (nova branch, renomear, mensagem do stash).
pub(super) struct PedidoNome {
    pub titulo: String,
    pub campo: Entity<InputState>,
    pub botao: String,
    /// Aceita vazio (a mensagem do stash é opcional).
    pub vazio_vale: bool,
    pub acao: AcaoNome,
    _sub: Subscription,
}

/// Um erro do git no painel: o título legível, a saída do git e, às vezes, o que fazer a seguir.
pub(super) struct ErroGit {
    pub titulo: String,
    pub saida: String,
    pub acao: Option<(String, AcaoConfirmada)>,
    /// Um segundo botão (o push forçado, no push recusado por divergência).
    pub outra: Option<(String, AcaoConfirmada)>,
}

#[derive(Default)]
pub(super) struct PainelGit {
    pub info: Option<Info>,
    lendo_info: bool,
    reler_info: bool,
    /// A operação em andamento (o texto do indicador).
    pub ocupado: Option<String>,
    pub erro: Option<ErroGit>,
    pub resumo: Option<Entity<InputState>>,
    pub descricao: Option<Entity<TextareaState>>,
    /// Textos para pôr nos campos no próximo desenho (precisa da janela).
    pub preencher: Option<(String, String)>,
    pub amend: bool,
    /// O commit feito por aqui que ainda pode ser desfeito (o sha).
    pub feito_aqui: Option<String>,
    /// A mensagem do merge já foi posta na caixa.
    merge_preenchido: bool,
    /// O seletor de branch aberto (no lugar da lista de alterações), o filtro e as branches.
    pub seletor: bool,
    pub filtro: Option<Entity<InputState>>,
    pub branches: Option<Vec<BranchRef>>,
    pub pedido: Option<PedidoNome>,
    /// A seção dos stashes aberta no Histórico.
    pub stashes_abertos: bool,
    /// O que entrou depois (seleção de vários, remotos, tags; `git_extra.rs`).
    pub extra: super::git_extra::Extra,
    _subs: Vec<Subscription>,
}

/// O estado da caixa de um arquivo: dentro do commit (no índice), fora, ou em parte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Marca {
    Sim,
    Nao,
    Parte,
}

pub(super) fn marca_de(m: &Mudanca) -> Marca {
    match (m.indice, m.disco) {
        _ if m.tipo == TipoGit::Conflito => Marca::Nao,
        (true, false) => Marca::Sim,
        (true, true) => Marca::Parte,
        _ => Marca::Nao,
    }
}

/// O que o botão de sincronizar faz agora.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Sincronia {
    /// Sem nenhum remoto configurado.
    SemRemoto,
    Publicar(String),
    Pull(u32),
    Push(u32),
    Buscar(String),
}

impl Ide {
    // ------------------------------------------------------------ leitura

    /// As mudanças da pasta em foco.
    pub(super) fn mudancas_do_foco(&self) -> Vec<Mudanca> {
        let foco = self.pasta_foco();
        self.git.as_ref().map(|g| g.mudancas.iter().filter(|m| na_pasta(&foco, &m.caminho)).cloned().collect()).unwrap_or_default()
    }

    /// Relê o que o painel mostra além do status (merge em andamento, remotos, autor, último commit, stashes).
    pub(super) fn ler_info_git(&mut self, cx: &mut Context<Self>) {
        if self.gp.lendo_info {
            self.gp.reler_info = true;
            return;
        }
        if self.git.is_none() {
            self.gp.info = None;
            return;
        }
        self.gp.lendo_info = true;
        let raiz = self.raiz.clone();
        let branch = self.git.as_ref().and_then(|g| g.branch.clone());
        cx.spawn(async move |this, cx| {
            let info = cx.background_executor().spawn(async move { ga::info(&raiz, branch.as_deref()) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                ide.gp.lendo_info = false;
                // a caixa de commit recebe a mensagem do merge parado (uma vez)
                if info.operacao == Some(Operacao::Merge) && !ide.gp.merge_preenchido {
                    ide.gp.merge_preenchido = true;
                    if let Some(m) = &info.msg_merge {
                        ide.gp.preencher = Some(ga::separar_mensagem(m));
                    }
                } else if info.operacao.is_none() {
                    ide.gp.merge_preenchido = false;
                }
                // o commit feito aqui que foi enviado (ou não é mais o último) não se desfaz mais
                if ide.gp.feito_aqui.as_ref().is_some_and(|s| info.ultimo.as_ref().is_none_or(|u| u.sha != *s || u.enviado)) {
                    ide.gp.feito_aqui = None;
                }
                if info.ultimo.as_ref().is_none_or(|u| u.enviado) {
                    ide.gp.amend = false;
                }
                ide.gp.info = Some(info);
                if std::mem::take(&mut ide.gp.reler_info) {
                    ide.ler_info_git(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Depois de cada leitura do status: com o painel do git (ou o histórico) à vista, relê o resto quando mudou.
    pub(super) fn depois_do_status(&mut self, mudou: bool, cx: &mut Context<Self>) {
        // o remoto do GitHub, a branch e a base (local) para o "Abrir no GitHub" e o painel
        if mudou || self.gh.local.is_none() {
            self.ler_repo_github(cx);
        }
        if mudou {
            self.gp.branches = None;
            if self.gp.seletor {
                self.carregar_branches(cx);
            }
        }
        let a_vista = matches!(self.painel, Painel::Alteracoes | Painel::Historico);
        if a_vista && (mudou || self.gp.info.is_none()) {
            self.ler_info_git(cx);
        }
    }

    pub(super) fn carregar_branches(&mut self, cx: &mut Context<Self>) {
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let b = cx.background_executor().spawn(async move { ga::branches(&raiz) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                ide.gp.branches = Some(b);
                cx.notify();
            });
        })
        .detach();
    }

    /// O que o botão de sincronizar faz, pelo status e pelos remotos.
    pub(super) fn sincronia(&self) -> Option<Sincronia> {
        let g = self.git.as_ref()?;
        let info = self.gp.info.as_ref()?;
        let remoto = ga::remoto_padrao(info);
        let Some(remoto) = remoto else { return Some(Sincronia::SemRemoto) };
        // HEAD destacado: nada a sincronizar
        g.branch.as_ref()?;
        if g.upstream.is_none() || info.remoto_da_branch.is_none() {
            return Some(Sincronia::Publicar(remoto));
        }
        let (a, b) = (g.a_frente.unwrap_or(0), g.atras.unwrap_or(0));
        Some(if b > 0 {
            Sincronia::Pull(b)
        } else if a > 0 {
            Sincronia::Push(a)
        } else {
            Sincronia::Buscar(remoto)
        })
    }

    // ------------------------------------------------------------ rodar uma operação

    /// Roda uma operação do git numa tarefa de fundo, com o indicador; no fim, `depois` com o resultado e tudo relido.
    pub(super) fn operar<T: Send + 'static>(
        &mut self,
        rotulo: String,
        f: impl FnOnce(&Path) -> Result<T, Falha> + Send + 'static,
        depois: impl FnOnce(&mut Ide, Result<T, Falha>, &mut Context<Ide>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.gp.ocupado.is_some() {
            return;
        }
        self.gp.ocupado = Some(rotulo);
        self.gp.erro = None;
        self.menu = None;
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { f(&raiz) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                ide.gp.ocupado = None;
                depois(ide, r, cx);
                ide.depois_de_operar(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A operação acabou: relê o git (status, painel, árvore, histórico, branches).
    pub(super) fn depois_de_operar(&mut self, cx: &mut Context<Self>) {
        self.historico = None;
        self.commit_aberto = None;
        self.gp.branches = None;
        self.reler_git(cx);
        self.ler_info_git(cx);
        self.ler_repo_github(cx);
        if self.painel == Painel::Historico {
            self.carregar_historico(cx);
        }
        if self.gp.seletor {
            self.carregar_branches(cx);
        }
        self.esquecer_tags();
        // a aba Git relê o grafo (as branches podem ter mudado sem o status mudar)
        self.aba_git_ao_mudar(cx);
    }

    /// Mostra a falha no painel (o título legível e a saída do git).
    pub(super) fn mostrar_falha(&mut self, f: Falha) {
        self.gp.erro = Some(ErroGit { titulo: f.titulo(), saida: f.saida, acao: None, outra: None });
    }

    /// Operação simples: dá certo (com uma nota) ou mostra o erro.
    fn operar_simples(&mut self, rotulo: String, ok: Option<String>, f: impl FnOnce(&Path) -> Result<(), Falha> + Send + 'static, cx: &mut Context<Self>) {
        self.operar(
            rotulo,
            f,
            move |ide, r, _| match r {
                Ok(()) => {
                    if let Some(n) = ok {
                        ide.nota(n);
                    }
                }
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    // ------------------------------------------------------------ incluir no commit

    /// A caixa de um arquivo: marcado sai do commit; desmarcado (ou em parte) entra. No conflito, marca como resolvido.
    pub(super) fn alternar_no_commit(&mut self, caminho: &str, cx: &mut Context<Self>) {
        let Some(m) = self.git.as_ref().and_then(|g| g.mudancas.iter().find(|m| m.caminho == caminho)).cloned() else { return };
        let entrar = marca_de(&m) != Marca::Sim;
        self.incluir(vec![m], entrar, cx);
    }

    /// "Selecionar todos": todos entram (se algum está fora) ou todos saem. Os conflitos ficam como estão.
    pub(super) fn alternar_todos(&mut self, cx: &mut Context<Self>) {
        let ms: Vec<Mudanca> = self.mudancas_do_foco().into_iter().filter(|m| m.tipo != TipoGit::Conflito).collect();
        if ms.is_empty() {
            return;
        }
        let entrar = ms.iter().any(|m| marca_de(m) != Marca::Sim);
        self.incluir(ms, entrar, cx);
    }

    /// Ao abrir a aba Alterações com nada incluído no commit: tudo entra (como no GitHub Desktop), e o "todos" vem
    /// marcado. Se algum arquivo já está incluído, a escolha feita fica como está. Os conflitos ficam de fora.
    pub(super) fn incluir_todos_ao_abrir(&mut self, cx: &mut Context<Self>) {
        let ms: Vec<Mudanca> = self.mudancas_do_foco().into_iter().filter(|m| m.tipo != TipoGit::Conflito).collect();
        if ms.is_empty() || ms.iter().any(|m| marca_de(m) != Marca::Nao) {
            return;
        }
        self.incluir(ms, true, cx);
    }

    pub(super) fn incluir(&mut self, ms: Vec<Mudanca>, entrar: bool, cx: &mut Context<Self>) {
        if self.gp.ocupado.is_some() {
            return;
        }
        let tem_head = self.git.as_ref().is_some_and(|g| g.head.is_some());
        let caminhos: Vec<String> = ms.iter().flat_map(ga::caminhos_de).collect();
        // a caixa muda na hora; o status relido confirma
        if let Some(g) = self.git.as_mut() {
            for m in g.mudancas.iter_mut().filter(|m| ms.iter().any(|x| x.caminho == m.caminho)) {
                m.indice = entrar;
                m.disco = !entrar;
            }
        }
        let rotulo = if entrar { tr!("Incluindo no commit…") } else { tr!("Tirando do commit…") };
        self.operar_simples(rotulo.into(), None, move |raiz| if entrar { ga::preparar(raiz, &caminhos) } else { ga::tirar(raiz, &caminhos, tem_head) }, cx);
    }

    // ------------------------------------------------------------ commit

    pub(super) fn texto_do_commit(&self, cx: &App) -> (String, String) {
        let r = self.gp.resumo.as_ref().map(|c| c.read(cx).value().to_string()).unwrap_or_default();
        let d = self.gp.descricao.as_ref().map(|c| c.read(cx).value().to_string()).unwrap_or_default();
        (r, d)
    }

    /// Dá para fazer o commit agora? (com o motivo quando não)
    pub(super) fn pode_commitar(&self, cx: &App) -> bool {
        let Some(g) = self.git.as_ref() else { return false };
        if self.gp.ocupado.is_some() || self.texto_do_commit(cx).0.trim().is_empty() {
            return false;
        }
        if g.mudancas.iter().any(|m| m.tipo == TipoGit::Conflito) {
            return false;
        }
        let merge = self.gp.info.as_ref().is_some_and(|i| i.operacao == Some(Operacao::Merge));
        self.gp.amend || merge || g.mudancas.iter().any(|m| m.indice)
    }

    /// Faz o commit (botão ou Ctrl+Enter).
    pub(super) fn commitar(&mut self, cx: &mut Context<Self>) {
        if !self.pode_commitar(cx) {
            return;
        }
        let (resumo, descricao) = self.texto_do_commit(cx);
        let amend = self.gp.amend;
        let rotulo = if amend { tr!("Refazendo o último commit…") } else { tr!("Fazendo o commit…") };
        self.operar(
            rotulo.into(),
            move |raiz| {
                ga::commit(raiz, &resumo, &descricao, amend)?;
                Ok(ga::info(raiz, None).ultimo.map(|u| u.sha))
            },
            |ide, r, _| match r {
                Ok(sha) => {
                    ide.gp.preencher = Some((String::new(), String::new()));
                    ide.gp.amend = false;
                    ide.gp.feito_aqui = sha;
                }
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// Liga ou desliga o amend: ligado, a caixa recebe a mensagem do último commit.
    pub(super) fn alternar_amend(&mut self, cx: &mut Context<Self>) {
        let Some(u) = self.gp.info.as_ref().and_then(|i| i.ultimo.clone()) else { return };
        if u.enviado && !self.gp.amend {
            self.aviso(tr!("O último commit já foi enviado: refazê-lo exigiria um push forçado.").into());
            cx.notify();
            return;
        }
        self.gp.amend = !self.gp.amend;
        self.gp.preencher = Some(if self.gp.amend { (u.resumo, u.descricao) } else { (String::new(), String::new()) });
        cx.notify();
    }

    /// "Desfazer": o último commit (feito aqui e não enviado) volta a ser alterações no índice; a mensagem volta à caixa.
    pub(super) fn desfazer_commit(&mut self, cx: &mut Context<Self>) {
        let Some(u) = self.gp.info.as_ref().and_then(|i| i.ultimo.clone()) else { return };
        if u.enviado {
            self.aviso(tr!("O commit já foi enviado: não dá para desfazer daqui.").into());
            return;
        }
        self.operar(
            tr!("Desfazendo o commit…").into(),
            move |raiz| ga::desfazer_commit(raiz, &u),
            |ide, r, _| match r {
                Ok(msg) => {
                    ide.gp.feito_aqui = None;
                    ide.gp.preencher = Some(msg);
                }
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// Põe nos campos o texto pendente (precisa da janela) e cria os campos na primeira vez.
    pub(super) fn preparar_campos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gp.resumo.is_none() {
            let resumo = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Resumo (obrigatório)")));
            let descricao = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6).placeholder(tr!("Descrição")));
            let ev = |_: &mut Ide, ev: &InputEvent, cx: &mut Context<Ide>| {
                if let InputEvent::Change = ev {
                    cx.notify();
                }
            };
            self.gp._subs.push(cx.subscribe_in(&resumo, window, move |this: &mut Ide, _, e: &InputEvent, _, cx| ev(this, e, cx)));
            self.gp._subs.push(cx.subscribe_in(&descricao, window, move |this: &mut Ide, _, e: &InputEvent, _, cx| ev(this, e, cx)));
            // Ctrl+Enter (Configurações > Atalhos de teclado) com o teclado no resumo ou na descrição: o commit. Pego
            // antes do campo, que faria da tecla uma quebra de linha
            let focos = [gpui::Focusable::focus_handle(resumo.read(cx), cx), gpui::Focusable::focus_handle(descricao.read(cx), cx)];
            let fraca = cx.entity().downgrade();
            self.gp._subs.push(cx.intercept_keystrokes(move |ev, window, cx| {
                if !focos.iter().any(|f| f.is_focused(window)) || !crate::atalhos::bate(cx, crate::atalhos::Acao::Commit, &ev.keystroke) {
                    return;
                }
                let _ = fraca.update(cx, |this: &mut Ide, cx| this.commitar(cx));
                cx.stop_propagation();
            }));
            self.gp.resumo = Some(resumo);
            self.gp.descricao = Some(descricao);
        }
        if let Some((r, d)) = self.gp.preencher.take() {
            if let Some(c) = &self.gp.resumo {
                c.update(cx, |c, cx| c.set_value(r, window, cx));
            }
            if let Some(c) = &self.gp.descricao {
                c.update(cx, |c, cx| c.set_value(d, window, cx));
            }
        }
    }

    // ------------------------------------------------------------ o menu de um arquivo

    pub(super) fn menu_mudanca(&mut self, m: Mudanca, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let acao = |f: AcaoNaIde| {
            let fraca = fraca.clone();
            move |w: &mut Window, cx: &mut App| {
                let _ = fraca.update(cx, |ide, cx| f(ide, w, cx));
            }
        };
        let conflito = m.tipo == TipoGit::Conflito;
        let existe = m.tipo != TipoGit::Apagado;
        let nome = nome_de(&m.caminho);
        let ext = nome.rsplit_once('.').map(|(_, e)| e.to_string()).filter(|e| !e.is_empty() && !nome.starts_with('.'));
        let mut itens = Vec::new();
        if conflito {
            let c = m.caminho.clone();
            itens.push(ItemMenu::novo(tr!("Marcar como resolvido"), acao(Box::new(move |ide, _, cx| ide.alternar_no_commit(&c, cx)))));
        }
        let (m1, c1, c2, c3, c4, c5) = (m.clone(), m.caminho.clone(), m.caminho.clone(), m.caminho.clone(), m.caminho.clone(), m.caminho.clone());
        itens.push(ItemMenu::novo(tr!("Descartar alterações…"), acao(Box::new(move |ide, _, cx| ide.pedir_descartar(vec![m1.clone()], cx)))).desativado(conflito));
        itens.push(ItemMenu::novo(tr!("Ignorar o arquivo (.gitignore)"), acao(Box::new(move |ide, _, cx| ide.ignorar(ga::padrao_do_gitignore(&c1), cx)))));
        if let Some(e) = ext {
            let rot = trf!("Ignorar todos os .{e}", e);
            itens.push(ItemMenu::novo(rot, acao(Box::new(move |ide, _, cx| ide.ignorar(format!("*.{}", ga::padrao_do_gitignore(&e)), cx)))));
        }
        itens.push(ItemMenu::Sep);
        itens.push(ItemMenu::novo(tr!("Abrir o arquivo"), acao(Box::new(move |ide, _, cx| ide.abrir_caminho(&c2, None, cx)))).desativado(!existe));
        itens.push(ItemMenu::novo(tr!("Mostrar na pasta"), acao(Box::new(move |ide, _, _| ide.mostrar_na_pasta(&c3)))).desativado(!existe));
        itens.push(ItemMenu::novo(tr!("Copiar caminho"), acao(Box::new(move |ide, _, cx| ide.copiar_caminhos(std::slice::from_ref(&c4), false, cx)))));
        itens.push(ItemMenu::novo(tr!("Copiar caminho relativo"), acao(Box::new(move |ide, _, cx| ide.copiar_caminhos(std::slice::from_ref(&c5), true, cx)))));
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// O menu "…" da lista: descartar tudo, guardar no stash.
    pub(super) fn menu_alteracoes(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let (f1, f2) = (fraca.clone(), fraca);
        let ms: Vec<Mudanca> = self.mudancas_do_foco().into_iter().filter(|m| m.tipo != TipoGit::Conflito).collect();
        let vazio = ms.is_empty();
        self.menu = Some(Menu::novo(
            x,
            y,
            vec![
                ItemMenu::novo(tr!("Guardar alterações (stash)…"), move |w, cx| {
                    let _ = f1.update(cx, |ide: &mut Ide, cx| ide.pedir_stash(w, cx));
                })
                .desativado(vazio),
                ItemMenu::novo(tr!("Descartar todas as alterações…"), move |_, cx| {
                    let _ = f2.update(cx, |ide: &mut Ide, cx| ide.pedir_descartar(ms.clone(), cx));
                })
                .desativado(vazio),
            ],
        ));
        cx.notify();
    }

    /// Descartar pergunta antes (o que está no disco vai para a lixeira).
    pub(super) fn pedir_descartar(&mut self, ms: Vec<Mudanca>, cx: &mut Context<Self>) {
        let ms: Vec<Mudanca> = ms.into_iter().filter(|m| m.tipo != TipoGit::Conflito).collect();
        if ms.is_empty() {
            return;
        }
        let titulo = if ms.len() == 1 { trf!("Descartar as alterações em {nome}?", nome = nome_de(&ms[0].caminho)) } else { trf!("Descartar as alterações em {n} arquivos?", n = ms.len()) };
        self.menu = None;
        self.confirmacao = Some(Confirmacao {
            titulo,
            texto: tr!("O arquivo volta a ser o do último commit; o que está no disco vai para a lixeira (dá para recuperar por lá). Arquivo novo vai para a lixeira.").into(),
            botao: tr!("Descartar").into(),
            acao: Rc::new(move |ide, cx| {
                let ms = ms.clone();
                let tem_head = ide.git.as_ref().is_some_and(|g| g.head.is_some());
                ide.operar_simples(tr!("Descartando…").into(), Some(tr!("Alterações descartadas.").into()), move |raiz| ga::descartar(raiz, &ms, tem_head), cx);
            }),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    fn ignorar(&mut self, padrao: String, cx: &mut Context<Self>) {
        let p2 = padrao.clone();
        self.operar_simples(tr!("Ignorando…").into(), Some(trf!("{padrao} entrou no .gitignore.", padrao)), move |raiz| ga::ignorar(raiz, &p2), cx);
    }

    // ------------------------------------------------------------ sincronizar (só pelo clique)

    pub(super) fn sincronizar(&mut self, cx: &mut Context<Self>) {
        let (Some(s), Some(info)) = (self.sincronia(), self.gp.info.clone()) else { return };
        let branch = self.git.as_ref().and_then(|g| g.branch.clone()).unwrap_or_default();
        match s {
            // sem remoto: a caixa dos remotos, para adicionar um (`git_remotos_ui.rs`)
            Sincronia::SemRemoto => self.abrir_remotos(cx),
            Sincronia::Publicar(r) => {
                let b = branch.clone();
                self.operar_simples(trf!("Publicando {branch}…", branch), Some(tr!("Branch publicada.").into()), move |raiz| ga::publicar(raiz, &r, &b), cx)
            }
            Sincronia::Push(_) => self.operar(
                tr!("Enviando (push)…").into(),
                move |raiz| ga::push(raiz, &info),
                |ide, r, cx| match r {
                    Ok(()) => ide.nota(tr!("Enviado.").into()),
                    Err(e) => {
                        let rejeitado = e.tipo == TipoFalha::Rejeitado;
                        let divergiu = rejeitado && ide.divergiu(&e.saida);
                        ide.mostrar_falha(e);
                        // recusado por faltar commits do remoto: o próximo passo é o pull
                        if rejeitado && let Some(err) = ide.gp.erro.as_mut() {
                            err.acao = Some((tr!("Fazer pull").into(), Rc::new(|ide: &mut Ide, cx: &mut Context<Ide>| ide.puxar(cx))));
                            // os dois lados andaram: o push forçado (com a confirmação) também serve
                            if divergiu {
                                err.outra = Some((tr!("Push forçado…").into(), Rc::new(|ide: &mut Ide, cx: &mut Context<Ide>| ide.pedir_push_forcado(cx))));
                            }
                        }
                        cx.notify();
                    }
                },
                cx,
            ),
            Sincronia::Pull(_) => self.puxar(cx),
            Sincronia::Buscar(r) => self.buscar_remoto(r, cx),
        }
    }

    pub(super) fn puxar(&mut self, cx: &mut Context<Self>) {
        self.operar_simples(tr!("Trazendo (pull)…").into(), Some(tr!("Atualizado com o remoto.").into()), ga::pull, cx);
    }

    pub(super) fn buscar_remoto(&mut self, remoto: String, cx: &mut Context<Self>) {
        self.operar_simples(trf!("Buscando {remoto}…", remoto), None, move |raiz| ga::fetch(raiz, &remoto), cx);
    }

    // ------------------------------------------------------------ branches

    pub(super) fn alternar_seletor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gp.seletor = !self.gp.seletor;
        if self.gp.seletor {
            let filtro = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Filtrar branches")));
            filtro.update(cx, |f, cx| f.focus(window, cx));
            self.gp._subs.push(cx.subscribe_in(&filtro, window, |_: &mut Ide, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    cx.notify();
                }
            }));
            self.gp.filtro = Some(filtro);
            self.carregar_branches(cx);
        } else {
            self.gp.filtro = None;
        }
        cx.notify();
    }

    /// As branches que o filtro deixa (locais primeiro).
    pub(super) fn branches_filtradas(&self, cx: &App) -> Vec<BranchRef> {
        let q = self.gp.filtro.as_ref().map(|f| f.read(cx).value().trim().to_lowercase()).unwrap_or_default();
        let mut v: Vec<BranchRef> = self.gp.branches.clone().unwrap_or_default().into_iter().filter(|b| q.is_empty() || b.nome.to_lowercase().contains(&q)).collect();
        v.sort_by_key(|b| (b.remota, !b.atual));
        v
    }

    pub(super) fn trocar_branch(&mut self, b: BranchRef, cx: &mut Context<Self>) {
        if b.atual {
            self.gp.seletor = false;
            cx.notify();
            return;
        }
        // com alterações, pergunta antes: levar para a outra branch ou deixar nesta (`git_trocar.rs`)
        if self.tem_alteracoes() {
            self.perguntar_troca(b, cx);
            return;
        }
        let locais: Vec<String> = self.gp.branches.clone().unwrap_or_default().into_iter().filter(|x| !x.remota).map(|x| x.nome).collect();
        let nome = b.nome.clone();
        self.gp.seletor = false;
        let b2 = b.clone();
        self.operar(
            trf!("Trocando para {nome}…", nome),
            move |raiz| ga::trocar_branch(raiz, &b2, &locais),
            move |ide, r, cx| match r {
                Ok(()) => ide.nota(trf!("Agora em {nome}.", nome = b.nome)),
                // o status ainda não tinha as alterações: a mesma pergunta
                Err(e) if e.tipo == TipoFalha::AlteracoesImpedem => ide.perguntar_troca(b.clone(), cx),
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// Pede um nome numa caixa (nova branch, renomear, mensagem do stash).
    pub(super) fn pedir_nome(&mut self, p: Pergunta, acao: AcaoNome, window: &mut Window, cx: &mut Context<Self>) {
        let Pergunta { titulo, valor, dica, botao, vazio_vale } = p;
        let campo = cx.new(|cx| {
            let mut c = InputState::new(window, cx).placeholder(dica);
            c.set_value(valor, window, cx);
            c.focus(window, cx);
            c
        });
        let sub = cx.subscribe_in(&campo, window, |this: &mut Ide, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => this.responder_pedido(true, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.menu = None;
        self.gp.pedido = Some(PedidoNome { titulo, campo, botao, vazio_vale, acao, _sub: sub });
        cx.notify();
    }

    pub(super) fn responder_pedido(&mut self, sim: bool, cx: &mut Context<Self>) {
        let Some(p) = self.gp.pedido.take() else { return };
        if sim {
            let valor = p.campo.read(cx).value().trim().to_string();
            if valor.is_empty() && !p.vazio_vale {
                self.gp.pedido = Some(p);
                return;
            }
            (p.acao)(self, valor, cx);
        }
        cx.notify();
    }

    /// Nova branch a partir da atual (ou de um commit), já trocando para ela.
    pub(super) fn pedir_nova_branch(&mut self, de: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let titulo = match &de {
            Some(s) => trf!("Nova branch a partir de {sha}", sha = s.chars().take(8).collect::<String>()),
            None => {
                let atual = self.git.as_ref().and_then(|g| g.branch.clone()).unwrap_or_else(|| "HEAD".into());
                trf!("Nova branch a partir de {atual}", atual)
            }
        };
        self.gp.seletor = false;
        self.pedir_nome(
            Pergunta { titulo, valor: String::new(), dica: tr!("nome-da-branch"), botao: tr!("Criar branch").into(), vazio_vale: false },
            Rc::new(move |ide, nome, cx| {
                let de = de.clone();
                let n2 = nome.clone();
                ide.operar(
                    trf!("Criando {nome}…", nome),
                    move |raiz| {
                        if !ga::nome_de_branch_valido(raiz, &n2) {
                            return Err(Falha { tipo: TipoFalha::Outro, saida: trf!("“{nome}” não vale como nome de branch.", nome = n2) });
                        }
                        ga::criar_branch(raiz, &n2, de.as_deref())
                    },
                    move |ide, r, _| match r {
                        Ok(()) => ide.nota(trf!("Agora em {nome}.", nome)),
                        Err(e) => ide.mostrar_falha(e),
                    },
                    cx,
                );
            }),
            window,
            cx,
        );
    }

    pub(super) fn pedir_renomear_branch(&mut self, de: String, window: &mut Window, cx: &mut Context<Self>) {
        self.gp.seletor = false;
        let d2 = de.clone();
        self.pedir_nome(
            Pergunta { titulo: trf!("Renomear a branch {de}", de), valor: de, dica: tr!("nome-da-branch"), botao: tr!("Renomear").into(), vazio_vale: false },
            Rc::new(move |ide, nome, cx| {
                let (de, para) = (d2.clone(), nome.clone());
                ide.operar(
                    tr!("Renomeando a branch…").into(),
                    move |raiz| {
                        if !ga::nome_de_branch_valido(raiz, &para) {
                            return Err(Falha { tipo: TipoFalha::Outro, saida: trf!("“{nome}” não vale como nome de branch.", nome = para) });
                        }
                        ga::renomear_branch(raiz, &de, &para)
                    },
                    |ide, r, _| {
                        if let Err(e) = r {
                            ide.mostrar_falha(e);
                        }
                    },
                    cx,
                );
            }),
            window,
            cx,
        );
    }

    pub(super) fn pedir_apagar_branch(&mut self, nome: String, cx: &mut Context<Self>) {
        self.gp.seletor = false;
        self.menu = None;
        let n2 = nome.clone();
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Apagar a branch {nome}?", nome),
            texto: tr!("Só a branch local; a do remoto, se houver, fica.").into(),
            botao: tr!("Apagar").into(),
            acao: Rc::new(move |ide, cx| ide.apagar_branch(n2.clone(), false, cx)),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    fn apagar_branch(&mut self, nome: String, forcar: bool, cx: &mut Context<Self>) {
        let n2 = nome.clone();
        self.operar(
            trf!("Apagando {nome}…", nome),
            move |raiz| ga::apagar_branch(raiz, &n2, forcar),
            move |ide, r, cx| match r {
                Ok(()) => ide.nota(trf!("Branch {nome} apagada.", nome)),
                Err(e) if e.tipo == TipoFalha::NaoMesclada => {
                    // tem commits que só ela tem: pergunta de novo, para forçar
                    let n3 = nome.clone();
                    ide.confirmacao = Some(Confirmacao {
                        titulo: trf!("{nome} tem commits que não estão em nenhuma outra branch. Apagar mesmo assim?", nome),
                        texto: e.saida,
                        botao: tr!("Apagar mesmo assim").into(),
                        acao: Rc::new(move |ide, cx| ide.apagar_branch(n3.clone(), true, cx)),
                        outra: None,
                        nao_perguntar: None,
                        neutro: false,
                    });
                    cx.notify();
                }
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// O menu de uma branch do seletor (botão direito).
    pub(super) fn menu_branch(&mut self, b: BranchRef, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let (f1, f2, f3, f4) = (fraca.clone(), fraca.clone(), fraca.clone(), fraca);
        let (b1, n2, n3) = (b.clone(), b.nome.clone(), b.nome.clone());
        let mut itens = vec![ItemMenu::novo(tr!("Trocar para esta branch"), move |_, cx| {
            let _ = f1.update(cx, |ide: &mut Ide, cx| ide.trocar_branch(b1.clone(), cx));
        })
        .desativado(b.atual)];
        if !b.remota {
            itens.push(ItemMenu::novo(tr!("Renomear…"), move |w, cx| {
                let _ = f2.update(cx, |ide: &mut Ide, cx| ide.pedir_renomear_branch(n2.clone(), w, cx));
            }));
            itens.push(
                ItemMenu::novo(tr!("Apagar…"), move |_, cx| {
                    let _ = f3.update(cx, |ide: &mut Ide, cx| ide.pedir_apagar_branch(n3.clone(), cx));
                })
                .desativado(b.atual),
            );
        }
        // apagar a branch do remoto (`git_forcar.rs`)
        itens.extend(self.itens_branch_remota(&b, cx));
        let nome = b.nome.clone();
        itens.push(ItemMenu::novo(tr!("Copiar o nome"), move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(nome.clone()));
            let _ = f4.update(cx, |ide: &mut Ide, cx| {
                ide.nota(trf!("Copiado: {nome}", nome = nome.clone()));
                cx.notify();
            });
        }));
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    // ------------------------------------------------------------ histórico: o menu de um commit

    pub(super) fn menu_commit(&mut self, c: git::Commit, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let (f1, f2, f3, f4) = (fraca.clone(), fraca.clone(), fraca.clone(), fraca);
        let (s1, s2, s3, s4) = (c.sha.clone(), c.sha.clone(), c.sha.clone(), c.sha.clone());
        let ocupado = self.gp.ocupado.is_some();
        let github = self.item_github_commit(&c.sha, cx);
        let mut itens = vec![
            ItemMenu::novo(tr!("Copiar SHA"), move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(s1.clone()));
                let _ = f1.update(cx, |ide: &mut Ide, cx| {
                    ide.nota(trf!("Copiado: {sha}", sha = s1.clone()));
                    cx.notify();
                });
            }),
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Criar branch a partir deste commit…"), move |w, cx| {
                let _ = f2.update(cx, |ide: &mut Ide, cx| ide.pedir_nova_branch(Some(s2.clone()), w, cx));
            })
            .desativado(ocupado),
            ItemMenu::novo(tr!("Fazer checkout deste commit…"), move |_, cx| {
                let _ = f3.update(cx, |ide: &mut Ide, cx| ide.pedir_checkout(s3.clone(), cx));
            })
            .desativado(ocupado),
            ItemMenu::novo(tr!("Reverter este commit…"), move |_, cx| {
                let _ = f4.update(cx, |ide: &mut Ide, cx| ide.pedir_reverter(s4.clone(), cx));
            })
            .desativado(ocupado),
        ];
        if let Some(g) = github {
            itens.insert(1, g);
        }
        // a tag no commit (`git_tags.rs`)
        itens.push(ItemMenu::Sep);
        itens.push(self.item_criar_tag(c.sha.clone(), cx));
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    fn pedir_checkout(&mut self, sha: String, cx: &mut Context<Self>) {
        let curto: String = sha.chars().take(8).collect();
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Fazer checkout de {curto}?", curto),
            texto: tr!("O repositório fica sem branch (HEAD destacado): commits feitos assim só ficam se você criar uma branch para eles. Para voltar, troque de branch no painel do git.").into(),
            botao: tr!("Fazer checkout").into(),
            acao: Rc::new(move |ide, cx| {
                let s = sha.clone();
                ide.operar_simples(tr!("Fazendo checkout…").into(), None, move |raiz| ga::checkout_commit(raiz, &s), cx);
            }),
            outra: None,
            nao_perguntar: None,
            neutro: true,
        });
        cx.notify();
    }

    fn pedir_reverter(&mut self, sha: String, cx: &mut Context<Self>) {
        let curto: String = sha.chars().take(8).collect();
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Reverter o commit {curto}?", curto),
            texto: tr!("Cria um commit novo que desfaz as mudanças dele (o histórico fica como está).").into(),
            botao: tr!("Reverter").into(),
            acao: Rc::new(move |ide, cx| {
                let s = sha.clone();
                ide.operar_simples(tr!("Revertendo…").into(), Some(tr!("Commit revertido.").into()), move |raiz| ga::reverter(raiz, &s), cx);
            }),
            outra: None,
            nao_perguntar: None,
            neutro: true,
        });
        cx.notify();
    }

    // ------------------------------------------------------------ stash

    pub(super) fn pedir_stash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pedir_nome(
            Pergunta { titulo: tr!("Guardar as alterações (stash)").into(), valor: String::new(), dica: tr!("Mensagem (opcional)"), botao: tr!("Guardar").into(), vazio_vale: true },
            Rc::new(|ide, msg, cx| {
                ide.operar_simples(tr!("Guardando…").into(), Some(tr!("Alterações guardadas no stash.").into()), move |raiz| ga::guardar(raiz, &msg), cx);
            }),
            window,
            cx,
        );
    }

    pub(super) fn aplicar_stash(&mut self, nome: String, remover: bool, cx: &mut Context<Self>) {
        self.operar_simples(tr!("Aplicando o stash…").into(), Some(tr!("Stash aplicado.").into()), move |raiz| ga::aplicar_stash(raiz, &nome, remover), cx);
    }

    pub(super) fn pedir_descartar_stash(&mut self, s: ga::Stash, cx: &mut Context<Self>) {
        let nome = s.nome.clone();
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Descartar {nome}?", nome),
            texto: s.mensagem,
            botao: tr!("Descartar").into(),
            acao: Rc::new(move |ide, cx| {
                let n = nome.clone();
                ide.operar_simples(tr!("Descartando o stash…").into(), None, move |raiz| ga::descartar_stash(raiz, &n), cx);
            }),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    pub(super) fn menu_stash(&mut self, s: ga::Stash, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let (f1, f2, f3) = (fraca.clone(), fraca.clone(), fraca);
        let (n1, n2, s3) = (s.nome.clone(), s.nome.clone(), s.clone());
        self.menu = Some(Menu::novo(
            x,
            y,
            vec![
                ItemMenu::novo(tr!("Aplicar"), move |_, cx| {
                    let _ = f1.update(cx, |ide: &mut Ide, cx| ide.aplicar_stash(n1.clone(), false, cx));
                }),
                ItemMenu::novo(tr!("Aplicar e remover da lista"), move |_, cx| {
                    let _ = f2.update(cx, |ide: &mut Ide, cx| ide.aplicar_stash(n2.clone(), true, cx));
                }),
                ItemMenu::Sep,
                ItemMenu::novo(tr!("Descartar…"), move |_, cx| {
                    let _ = f3.update(cx, |ide: &mut Ide, cx| ide.pedir_descartar_stash(s3.clone(), cx));
                }),
            ],
        ));
        cx.notify();
    }

    // ------------------------------------------------------------ merge parado, init

    pub(super) fn pedir_abortar(&mut self, op: Operacao, cx: &mut Context<Self>) {
        self.confirmacao = Some(Confirmacao {
            titulo: tr!("Abortar e voltar ao estado de antes?").into(),
            texto: tr!("As resoluções de conflito feitas até agora se perdem.").into(),
            botao: tr!("Abortar").into(),
            acao: Rc::new(move |ide, cx| ide.operar_simples(tr!("Abortando…").into(), None, move |raiz| ga::abortar(raiz, op), cx)),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    /// Continua o rebase, o cherry-pick ou o revert depois de resolver (o merge conclui pela caixa de commit).
    pub(super) fn continuar_operacao(&mut self, op: Operacao, cx: &mut Context<Self>) {
        self.operar_simples(tr!("Continuando…").into(), None, move |raiz| ga::continuar(raiz, op), cx);
    }

    /// "Resolver conflitos com o Claude": a lista dos arquivos em conflito vai para a conversa nativa do projeto.
    pub(super) fn resolver_conflitos_com_o_claude(&mut self, op: Operacao, arquivos: Vec<String>, cx: &mut Context<Self>) {
        let operacao = match op {
            Operacao::Merge => "merge",
            Operacao::Rebase => "rebase",
            Operacao::CherryPick => "cherry-pick",
            Operacao::Revert => "revert",
        };
        let pedido = crate::pedir_ao_claude::Pedido::Conflitos { raiz: self.raiz.clone(), arquivos, operacao };
        match crate::pedir_ao_claude::pedir(pedido, cx) {
            Ok(()) => self.nota(tr!("Pedido mandado para a conversa do Claude.").into()),
            Err(e) => self.aviso(e),
        }
        cx.notify();
    }

    pub(super) fn iniciar_repositorio(&mut self, cx: &mut Context<Self>) {
        self.operar_simples(tr!("Iniciando o repositório…").into(), Some(tr!("Repositório git criado.").into()), ga::iniciar, cx);
    }
}
