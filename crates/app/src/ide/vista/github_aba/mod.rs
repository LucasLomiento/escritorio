//! A aba GitHub da IDE (uma por sala, aberta pelo botão "GitHub" no topo do painel do git): pull requests e issues pelo
//! `gh` do usuário (`ide/github.rs`). À esquerda a lista (abertos, meus, revisão pedida a mim, fechados; nas issues,
//! abertas, minhas, atribuídas a mim); à direita o detalhe: a descrição em Markdown, as revisões e os comentários, os
//! checks e os arquivos mudados (no componente de diff), com as ações (trocar para a branch, comentar, aprovar, pedir
//! mudanças, merge com confirmação, fechar, reabrir, marcar como pronto; criar issue, trabalhar nela). O log da falha
//! de um check abre numa aba de texto (`ConteudoGitHub::Log`).
//!
//! Nada roda sozinho: abrir a aba, trocar de filtro, abrir um item, "Atualizar" e cada ação são cliques. O que veio fica
//! só na memória (por filtro e por número) até o próximo "Atualizar". O desenho fica em `desenho.rs`; o que fica no
//! painel lateral do git (os checks da branch, criar pull request, "Abrir no GitHub"), em `../github_lateral.rs`.

mod desenho;
#[cfg(test)]
mod testes;

pub(super) use desenho::{botao, erro_el, girando, glifo, ico};

use super::*;
use crate::ide::github::{self as gh, Check, ChecksDaBranch, FalhaGh, FiltroIssue, FiltroPr, Gh, Issue, JeitoMerge, Pr, Repo, RepoLocal, TipoFalhaGh, TipoItem, TipoRevisao};
use gpui_kit::component::input::TextareaState;

/// O id da aba GitHub (uma por sala).
pub const ID_ABA: &str = "github:";

/// O que uma aba do GitHub mostra: o painel (pull requests e issues) ou o texto de um log.
pub enum ConteudoGitHub {
    Painel,
    Log(Entity<EditorState>),
}

/// Algo pedido ao `gh`: carregando, o que veio ou o erro.
pub(super) enum Carga<T> {
    Carregando,
    Pronto(T),
    Erro(FalhaGh),
}

impl<T> Carga<T> {
    pub fn pronto(&self) -> Option<&T> {
        match self {
            Carga::Pronto(v) => Some(v),
            _ => None,
        }
    }
}

fn carga<T>(r: Result<T, FalhaGh>) -> Carga<T> {
    match r {
        Ok(v) => Carga::Pronto(v),
        Err(e) => Carga::Erro(e),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Secao {
    #[default]
    Prs,
    Issues,
}

/// O que está aberto à direita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Aberto {
    Pr(u64),
    Issue(u64),
    NovaIssue,
}

/// A parte do pull request à vista.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ParteDoPr {
    #[default]
    Conversa,
    Arquivos,
    Checks,
}

/// Os campos da issue nova.
pub(super) struct CamposIssue {
    pub titulo: Entity<InputState>,
    pub corpo: Entity<TextareaState>,
    pub rotulos: Entity<InputState>,
}

/// O formulário de criar pull request (por cima da IDE).
pub(super) struct FormPr {
    pub branch: String,
    pub publicada: bool,
    pub bases: Vec<String>,
    pub base: Option<String>,
    pub rascunho: bool,
    pub carregando: bool,
    pub titulo: Option<Entity<InputState>>,
    pub corpo: Option<Entity<TextareaState>>,
    /// O título e a descrição sugeridos (vão aos campos no próximo desenho).
    pub preencher: Option<(String, String)>,
    pub erro: Option<FalhaGh>,
}

#[derive(Default)]
pub(super) struct EstadoGitHub {
    /// O `gh` achado no PATH (`Some(None)`: não está instalado; `None`: ainda não procurou).
    pub programa: Option<Option<Gh>>,
    /// O repositório local e o GitHub dele (lido do git, sem rede).
    pub local: Option<RepoLocal>,
    lendo_local: bool,
    reler_local: bool,
    pub secao: Secao,
    pub filtro_pr: FiltroPr,
    pub filtro_issue: FiltroIssue,
    pub prs: HashMap<FiltroPr, Carga<Vec<Pr>>>,
    pub issues: HashMap<FiltroIssue, Carga<Vec<Issue>>>,
    pub aberto: Option<Aberto>,
    pub parte: ParteDoPr,
    pub pr: HashMap<u64, Carga<Pr>>,
    pub checks_pr: HashMap<u64, Carga<Vec<Check>>>,
    pub diff_pr: HashMap<u64, Carga<Entity<DiffState>>>,
    pub issue: HashMap<u64, Carga<Issue>>,
    /// A ação do `gh` em andamento (o texto do indicador; as outras esperam).
    pub ocupado: Option<String>,
    /// O erro da última ação (o título e a saída do `gh`).
    pub erro: Option<FalhaGh>,
    /// A caixa de comentário do item aberto (criada no desenho: precisa da janela) e o pedido de esvaziá-la.
    pub comentario: Option<Entity<TextareaState>>,
    limpar_comentario: bool,
    pub nova_issue: Option<CamposIssue>,
    /// Os checks da branch atual (o indicador do painel lateral) e a lista aberta.
    pub checks: Option<Carga<ChecksDaBranch>>,
    pub checks_abertos: bool,
    pub form_pr: Option<FormPr>,
    /// Logs que esperam a janela para virar aba (o id, o nome da aba e o texto).
    log_pendente: Vec<(String, String, String)>,
    _subs: Vec<Subscription>,
}

/// O que uma ação do `gh` recebe na tarefa de fundo.
pub(super) struct CtxGh {
    pub gh: Gh,
    pub raiz: PathBuf,
    pub repo: Repo,
    pub local: RepoLocal,
}

impl Ide {
    // ------------------------------------------------------------ o repositório e o gh

    /// Relê o repositório local (o remoto do GitHub, a branch, a base) numa tarefa de fundo, sem rede.
    pub(super) fn ler_repo_github(&mut self, cx: &mut Context<Self>) {
        if self.gh.lendo_local {
            self.gh.reler_local = true;
            return;
        }
        self.gh.lendo_local = true;
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let l = cx.background_executor().spawn(async move { gh::ler_repo_local(&raiz) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                ide.gh.lendo_local = false;
                // outra branch: os checks de antes não valem mais
                if ide.gh.local.as_ref().map(|x| (&x.branch, &x.head)) != l.as_ref().map(|x| (&x.branch, &x.head)) {
                    ide.gh.checks = None;
                    ide.gh.checks_abertos = false;
                }
                ide.gh.local = l;
                if std::mem::take(&mut ide.gh.reler_local) {
                    ide.ler_repo_github(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// O repositório do github.com desta pasta (None: sem remoto do GitHub; as opções não aparecem).
    pub(super) fn repo_github(&self) -> Option<&Repo> {
        self.gh.local.as_ref()?.repo.as_ref()
    }

    /// O `gh` (procurado no PATH na primeira vez que o usuário pede algo).
    fn programa_gh(&mut self) -> Option<Gh> {
        if self.gh.programa.is_none() {
            self.gh.programa = Some(Gh::achar());
        }
        self.gh.programa.clone().flatten()
    }

    /// O `gh` está instalado? (procura se ainda não procurou)
    pub(super) fn gh_instalado(&mut self) -> bool {
        self.programa_gh().is_some()
    }

    fn ctx_gh(&mut self) -> Option<CtxGh> {
        let gh = self.programa_gh()?;
        let local = self.gh.local.clone()?;
        let repo = local.repo.clone()?;
        Some(CtxGh { gh, raiz: self.raiz.clone(), repo, local })
    }

    /// Roda algo do `gh` numa tarefa de fundo; com `ocupado`, é uma ação (uma por vez, com o indicador). `false` se
    /// não há `gh` ou repositório do GitHub.
    pub(super) fn rodar_gh<T: Send + 'static>(
        &mut self,
        ocupado: Option<String>,
        f: impl FnOnce(&CtxGh) -> Result<T, FalhaGh> + Send + 'static,
        depois: impl FnOnce(&mut Ide, Result<T, FalhaGh>, &mut Context<Ide>) + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        let acao = ocupado.is_some();
        if acao && self.gh.ocupado.is_some() {
            return false;
        }
        let Some(c) = self.ctx_gh() else {
            cx.notify();
            return false;
        };
        if acao {
            self.gh.ocupado = ocupado;
            self.gh.erro = None;
            self.menu = None;
        }
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { f(&c) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if acao {
                    ide.gh.ocupado = None;
                }
                depois(ide, r, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        true
    }

    /// Uma ação que, dando certo, mostra a nota e relê o item aberto (e a lista); dando errado, mostra o erro.
    fn acao_gh(&mut self, rotulo: String, ok: String, f: impl FnOnce(&CtxGh) -> Result<(), FalhaGh> + Send + 'static, cx: &mut Context<Self>) {
        self.rodar_gh(
            Some(rotulo),
            f,
            move |ide, r, cx| match r {
                Ok(()) => {
                    ide.nota(ok);
                    ide.recarregar_aberto(cx);
                }
                Err(e) => ide.gh.erro = Some(e),
            },
            cx,
        );
    }

    /// Abre o endereço no navegador (fora da thread da interface; nos testes, só anota).
    pub(super) fn abrir_no_navegador(&mut self, url: &str, cx: &mut Context<Self>) {
        crate::links_ui::abrir(url, true, None, cx);
    }

    // ------------------------------------------------------------ a aba

    /// Abre (ou mostra) a aba GitHub da sala e carrega a lista da seção (o clique no botão "GitHub").
    pub(super) fn abrir_github(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.abas.iter().position(|a| a.id == ID_ABA) {
            self.ativar_indice(i);
        } else {
            let mut aba = Aba::vazia(ID_ABA.to_string(), "GitHub".into());
            aba.vista = Vista::GitHub(ConteudoGitHub::Painel);
            self.empurrar_aba(aba);
        }
        if self.gh_instalado() {
            self.carregar_secao(false, cx);
        }
        cx.notify();
    }

    /// Carrega a lista da seção e do filtro de agora (`forcar`: de novo, mesmo já carregada).
    fn carregar_secao(&mut self, forcar: bool, cx: &mut Context<Self>) {
        match self.gh.secao {
            Secao::Prs => {
                let f = self.gh.filtro_pr;
                if forcar || !self.gh.prs.contains_key(&f) {
                    self.carregar_prs(f, cx);
                }
            }
            Secao::Issues => {
                let f = self.gh.filtro_issue;
                if forcar || !self.gh.issues.contains_key(&f) {
                    self.carregar_issues(f, cx);
                }
            }
        }
    }

    fn carregar_prs(&mut self, f: FiltroPr, cx: &mut Context<Self>) {
        let pediu = self.rodar_gh(None, move |c| gh::listar_prs(&c.gh, &c.raiz, &c.repo, f), move |ide, r, _| {
            ide.gh.prs.insert(f, carga(r));
        }, cx);
        if pediu {
            self.gh.prs.insert(f, Carga::Carregando);
        }
    }

    fn carregar_issues(&mut self, f: FiltroIssue, cx: &mut Context<Self>) {
        let pediu = self.rodar_gh(None, move |c| gh::listar_issues(&c.gh, &c.raiz, &c.repo, f), move |ide, r, _| {
            ide.gh.issues.insert(f, carga(r));
        }, cx);
        if pediu {
            self.gh.issues.insert(f, Carga::Carregando);
        }
    }

    pub(super) fn escolher_secao(&mut self, s: Secao, cx: &mut Context<Self>) {
        self.gh.secao = s;
        self.carregar_secao(false, cx);
        cx.notify();
    }

    pub(super) fn escolher_filtro_pr(&mut self, f: FiltroPr, cx: &mut Context<Self>) {
        self.gh.filtro_pr = f;
        self.carregar_secao(false, cx);
        cx.notify();
    }

    pub(super) fn escolher_filtro_issue(&mut self, f: FiltroIssue, cx: &mut Context<Self>) {
        self.gh.filtro_issue = f;
        self.carregar_secao(false, cx);
        cx.notify();
    }

    /// "Atualizar": a lista à vista e o item aberto, de novo.
    pub(super) fn atualizar_github(&mut self, cx: &mut Context<Self>) {
        self.gh.erro = None;
        self.carregar_secao(true, cx);
        if let Some(a) = self.gh.aberto {
            match a {
                Aberto::Pr(n) => {
                    self.gh.diff_pr.remove(&n);
                    self.carregar_pr(n, cx);
                    if self.gh.parte == ParteDoPr::Arquivos {
                        self.carregar_diff(n, cx);
                    }
                }
                Aberto::Issue(n) => self.carregar_issue(n, cx),
                Aberto::NovaIssue => {}
            }
        }
        cx.notify();
    }

    /// Depois de uma ação: o item aberto e a lista à vista são relidos.
    fn recarregar_aberto(&mut self, cx: &mut Context<Self>) {
        match self.gh.aberto {
            Some(Aberto::Pr(n)) => self.carregar_pr(n, cx),
            Some(Aberto::Issue(n)) => self.carregar_issue(n, cx),
            _ => {}
        }
        // as outras listas ficam velhas: voltam a carregar quando o usuário for a elas
        let (fp, fi) = (self.gh.filtro_pr, self.gh.filtro_issue);
        self.gh.prs.retain(|f, _| *f == fp);
        self.gh.issues.retain(|f, _| *f == fi);
        self.carregar_secao(true, cx);
    }

    // ------------------------------------------------------------ pull requests

    pub(super) fn abrir_pr(&mut self, n: u64, cx: &mut Context<Self>) {
        if self.gh.aberto != Some(Aberto::Pr(n)) {
            self.gh.limpar_comentario = true;
            self.gh.parte = ParteDoPr::Conversa;
        }
        self.gh.aberto = Some(Aberto::Pr(n));
        self.gh.erro = None;
        if !self.gh.pr.contains_key(&n) {
            self.carregar_pr(n, cx);
        }
        cx.notify();
    }

    /// O detalhe e os checks do pull request.
    fn carregar_pr(&mut self, n: u64, cx: &mut Context<Self>) {
        let pediu = self.rodar_gh(
            None,
            move |c| {
                let pr = gh::ver_pr(&c.gh, &c.raiz, &c.repo, n);
                let checks = if pr.is_ok() { Some(gh::checks_do_pr(&c.gh, &c.raiz, &c.repo, &n.to_string())) } else { None };
                Ok((pr, checks))
            },
            move |ide, r: Result<_, FalhaGh>, _| {
                if let Ok((pr, checks)) = r {
                    ide.gh.pr.insert(n, carga(pr));
                    match checks {
                        Some(c) => {
                            ide.gh.checks_pr.insert(n, carga(c));
                        }
                        None => {
                            ide.gh.checks_pr.remove(&n);
                        }
                    }
                }
            },
            cx,
        );
        if pediu {
            self.gh.pr.insert(n, Carga::Carregando);
        }
    }

    pub(super) fn ver_parte_do_pr(&mut self, p: ParteDoPr, cx: &mut Context<Self>) {
        self.gh.parte = p;
        if let (ParteDoPr::Arquivos, Some(Aberto::Pr(n))) = (p, self.gh.aberto)
            && !self.gh.diff_pr.contains_key(&n)
        {
            self.carregar_diff(n, cx);
        }
        cx.notify();
    }

    /// Os arquivos mudados (`gh pr diff`), no componente de diff.
    fn carregar_diff(&mut self, n: u64, cx: &mut Context<Self>) {
        let modo = self.modo_diff;
        let pediu = self.rodar_gh(None, move |c| gh::diff_do_pr(&c.gh, &c.raiz, &c.repo, n), move |ide, r, cx| {
            let c = match r {
                Ok(patch) => match DiffFile::parse(&patch) {
                    Ok(arquivos) => {
                        let arquivos: Vec<DiffFile> = arquivos.into_iter().map(|f| {
                            let lang = linguagem(f.path().as_ref());
                            f.with_language(lang)
                        }).collect();
                        Carga::Pronto(cx.new(|cx| DiffState::new(arquivos, cx).with_mode(modo).with_context_lines(Some(3)).with_min_collapsed_lines(8)))
                    }
                    Err(e) => Carga::Erro(FalhaGh::outra(e.to_string())),
                },
                Err(e) => Carga::Erro(e),
            };
            ide.gh.diff_pr.insert(n, c);
        }, cx);
        if pediu {
            self.gh.diff_pr.insert(n, Carga::Carregando);
        }
    }

    /// "Trocar para esta branch" (`gh pr checkout`): depois, o git é relido.
    pub(super) fn checkout_do_pr(&mut self, n: u64, cx: &mut Context<Self>) {
        self.rodar_gh(
            Some(trf!("Trocando para a branch do #{n}…", n)),
            move |c| gh::checkout_do_pr(&c.gh, &c.raiz, &c.repo, n),
            move |ide, r, cx| {
                match r {
                    Ok(()) => ide.nota(trf!("Agora na branch do #{n}.", n)),
                    Err(e) => ide.gh.erro = Some(e),
                }
                ide.depois_de_operar(cx);
            },
            cx,
        );
    }

    /// O texto da caixa de comentário.
    fn texto_do_comentario(&self, cx: &App) -> String {
        self.gh.comentario.as_ref().map(|c| c.read(cx).value().to_string()).unwrap_or_default()
    }

    /// "Comentar" (pull request ou issue).
    pub(super) fn comentar(&mut self, tipo: TipoItem, n: u64, cx: &mut Context<Self>) {
        let texto = self.texto_do_comentario(cx);
        if texto.trim().is_empty() {
            return;
        }
        self.rodar_gh(
            Some(tr!("Comentando…").into()),
            move |c| gh::comentar(&c.gh, &c.raiz, &c.repo, tipo, n, &texto),
            |ide, r, cx| match r {
                Ok(()) => {
                    ide.gh.limpar_comentario = true;
                    ide.nota(tr!("Comentário enviado.").into());
                    ide.recarregar_aberto(cx);
                }
                Err(e) => ide.gh.erro = Some(e),
            },
            cx,
        );
    }

    /// Aprovar ou pedir mudanças (o texto da caixa vai junto; pedir mudanças pede texto).
    pub(super) fn revisar(&mut self, n: u64, tipo: TipoRevisao, cx: &mut Context<Self>) {
        let texto = self.texto_do_comentario(cx);
        if tipo != TipoRevisao::Aprovar && texto.trim().is_empty() {
            self.aviso(tr!("Escreva na caixa o que precisa mudar.").into());
            cx.notify();
            return;
        }
        let (rotulo, ok) = match tipo {
            TipoRevisao::Aprovar => (tr!("Aprovando…"), tr!("Pull request aprovado.")),
            TipoRevisao::PedirMudancas => (tr!("Pedindo mudanças…"), tr!("Mudanças pedidas.")),
        };
        self.rodar_gh(
            Some(rotulo.into()),
            move |c| gh::revisar(&c.gh, &c.raiz, &c.repo, n, tipo, &texto),
            move |ide, r, cx| match r {
                Ok(()) => {
                    ide.gh.limpar_comentario = true;
                    ide.nota(ok.into());
                    ide.recarregar_aberto(cx);
                }
                Err(e) => ide.gh.erro = Some(e),
            },
            cx,
        );
    }

    /// O menu do "Merge…": merge, squash ou rebase (cada um pergunta antes).
    pub(super) fn menu_merge(&mut self, n: u64, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let item = |rotulo: &'static str, dica: &'static str, jeito: JeitoMerge| {
            let fraca = fraca.clone();
            ItemMenu::novo(rotulo, move |_, cx| {
                let _ = fraca.update(cx, |ide: &mut Ide, cx| ide.pedir_merge(n, jeito, cx));
            })
            .dica(Some(dica.to_string()))
        };
        self.menu = Some(Menu::novo(
            x,
            y,
            vec![
                item(tr!("Merge commit"), tr!("Junta todos os commits com um commit de merge"), JeitoMerge::Merge),
                item(tr!("Squash e merge"), tr!("Junta tudo num commit só"), JeitoMerge::Squash),
                item(tr!("Rebase e merge"), tr!("Põe os commits em cima da base, um a um"), JeitoMerge::Rebase),
            ],
        ));
        cx.notify();
    }

    fn pedir_merge(&mut self, n: u64, jeito: JeitoMerge, cx: &mut Context<Self>) {
        let (base, branch) = self.gh.pr.get(&n).and_then(Carga::pronto).map(|p| (p.base.clone(), p.branch.clone())).unwrap_or_default();
        let titulo = match jeito {
            JeitoMerge::Merge => trf!("Fazer o merge do #{n} em {base}?", n, base),
            JeitoMerge::Squash => trf!("Fazer squash e merge do #{n} em {base}?", n, base),
            JeitoMerge::Rebase => trf!("Fazer rebase e merge do #{n} em {base}?", n, base),
        };
        self.menu = None;
        self.confirmacao = Some(Confirmacao {
            titulo,
            texto: trf!("Os commits de {branch} entram em {base} no GitHub (gh pr merge). Isso não se desfaz daqui.", branch, base),
            botao: tr!("Fazer o merge").into(),
            acao: Rc::new(move |ide, cx| {
                ide.acao_gh(tr!("Fazendo o merge…").into(), trf!("#{n} juntado.", n), move |c| gh::merge(&c.gh, &c.raiz, &c.repo, n, jeito), cx);
            }),
            outra: None,
            nao_perguntar: None,
            neutro: true,
        });
        cx.notify();
    }

    /// Fechar ou reabrir (pull request ou issue).
    pub(super) fn fechar_ou_reabrir(&mut self, tipo: TipoItem, n: u64, fechar: bool, cx: &mut Context<Self>) {
        let (rotulo, ok) = if fechar { (tr!("Fechando…"), trf!("#{n} fechado.", n)) } else { (tr!("Reabrindo…"), trf!("#{n} reaberto.", n)) };
        self.acao_gh(rotulo.into(), ok, move |c| gh::fechar_ou_reabrir(&c.gh, &c.raiz, &c.repo, tipo, n, fechar), cx);
    }

    /// Tira do rascunho.
    pub(super) fn marcar_pronto(&mut self, n: u64, cx: &mut Context<Self>) {
        self.acao_gh(tr!("Marcando como pronto…").into(), trf!("#{n} saiu do rascunho.", n), move |c| gh::marcar_pronto(&c.gh, &c.raiz, &c.repo, n), cx);
    }

    // ------------------------------------------------------------ issues

    pub(super) fn abrir_issue(&mut self, n: u64, cx: &mut Context<Self>) {
        if self.gh.aberto != Some(Aberto::Issue(n)) {
            self.gh.limpar_comentario = true;
        }
        self.gh.aberto = Some(Aberto::Issue(n));
        self.gh.erro = None;
        if !self.gh.issue.contains_key(&n) {
            self.carregar_issue(n, cx);
        }
        cx.notify();
    }

    fn carregar_issue(&mut self, n: u64, cx: &mut Context<Self>) {
        let pediu = self.rodar_gh(None, move |c| gh::ver_issue(&c.gh, &c.raiz, &c.repo, n), move |ide, r, _| {
            ide.gh.issue.insert(n, carga(r));
        }, cx);
        if pediu {
            self.gh.issue.insert(n, Carga::Carregando);
        }
    }

    /// "Nova issue": o formulário à direita (os campos nascem no desenho seguinte).
    pub(super) fn nova_issue(&mut self, cx: &mut Context<Self>) {
        self.gh.aberto = Some(Aberto::NovaIssue);
        self.gh.erro = None;
        cx.notify();
    }

    pub(super) fn criar_issue(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &self.gh.nova_issue else { return };
        let titulo = c.titulo.read(cx).value().trim().to_string();
        let corpo = c.corpo.read(cx).value().to_string();
        let rotulos: Vec<String> = c.rotulos.read(cx).value().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        if titulo.is_empty() {
            self.aviso(tr!("A issue precisa de um título.").into());
            cx.notify();
            return;
        }
        self.rodar_gh(
            Some(tr!("Criando a issue…").into()),
            move |c| gh::criar_issue(&c.gh, &c.raiz, &c.repo, &titulo, &corpo, &rotulos),
            |ide, r, cx| match r {
                Ok(url) => {
                    ide.gh.nova_issue = None;
                    ide.gh.aberto = None;
                    ide.nota(trf!("Issue criada: {url}", url));
                    ide.gh.issues.clear();
                    ide.carregar_secao(true, cx);
                }
                Err(e) => ide.gh.erro = Some(e),
            },
            cx,
        );
    }

    /// "Trabalhar nesta issue": uma branch com o número e o título (pelo `gh issue develop`, ou local).
    pub(super) fn trabalhar_na_issue(&mut self, n: u64, titulo: String, cx: &mut Context<Self>) {
        let nome = gh::branch_da_issue(n, &titulo);
        let n2 = nome.clone();
        self.rodar_gh(
            Some(trf!("Criando a branch {nome}…", nome)),
            move |c| gh::trabalhar_na_issue(&c.gh, &c.raiz, &c.repo, n, &n2),
            move |ide, r, cx| {
                match r {
                    Ok(_) => ide.nota(trf!("Agora em {nome}.", nome)),
                    Err(e) => ide.gh.erro = Some(e),
                }
                ide.depois_de_operar(cx);
            },
            cx,
        );
    }

    // ------------------------------------------------------------ o desenho pede a janela

    /// Antes de desenhar (com a janela): cria as caixas de texto que faltam, esvazia a do comentário, põe a sugestão no
    /// formulário do pull request e abre as abas de log que chegaram.
    pub(super) fn github_antes_de_desenhar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let aberto = self.gh.aberto;
        if matches!(aberto, Some(Aberto::Pr(_) | Aberto::Issue(_))) && self.gh.comentario.is_none() {
            let c = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 10).placeholder(tr!("Escreva um comentário (Markdown)")));
            self.gh._subs.push(cx.observe(&c, |_, _, cx| cx.notify()));
            self.gh.comentario = Some(c);
        }
        if std::mem::take(&mut self.gh.limpar_comentario)
            && let Some(c) = &self.gh.comentario
        {
            c.update(cx, |c, cx| c.set_value("", window, cx));
        }
        if aberto == Some(Aberto::NovaIssue) && self.gh.nova_issue.is_none() {
            let titulo = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Título")));
            titulo.update(cx, |t, cx| t.focus(window, cx));
            let corpo = cx.new(|cx| TextareaState::new(window, cx).auto_grow(6, 16).placeholder(tr!("Descrição (Markdown)")));
            let rotulos = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Rótulos, separados por vírgula")));
            for e in [&titulo, &rotulos] {
                self.gh._subs.push(cx.observe(e, |_, _, cx| cx.notify()));
            }
            self.gh.nova_issue = Some(CamposIssue { titulo, corpo, rotulos });
        }
        if let Some(f) = self.gh.form_pr.as_mut() {
            if f.titulo.is_none() {
                let t = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Título")));
                self.gh._subs.push(cx.observe(&t, |_, _, cx| cx.notify()));
                f.titulo = Some(t);
                f.corpo = Some(cx.new(|cx| TextareaState::new(window, cx).auto_grow(6, 14).placeholder(tr!("Descrição (Markdown)"))));
            }
            if let Some((titulo, corpo)) = f.preencher.take() {
                if let Some(t) = &f.titulo {
                    t.update(cx, |t, cx| {
                        t.set_value(titulo, window, cx);
                        t.focus(window, cx);
                    });
                }
                if let Some(c) = &f.corpo {
                    c.update(cx, |c, cx| c.set_value(corpo, window, cx));
                }
            }
        }
        for (id, caminho, texto) in std::mem::take(&mut self.gh.log_pendente) {
            let ed = cx.new(|cx| EditorState::new(window, cx).line_number(true).soft_wrap(false).default_value(texto));
            match self.abas.iter().position(|a| a.id == id) {
                Some(i) => {
                    self.abas[i].vista = Vista::GitHub(ConteudoGitHub::Log(ed));
                    self.ativar_indice(i);
                }
                None => {
                    let mut aba = Aba::vazia(id, caminho);
                    aba.vista = Vista::GitHub(ConteudoGitHub::Log(ed));
                    self.empurrar_aba(aba);
                }
            }
        }
    }

    /// A aba de log (o nome do check e o texto) entra no próximo desenho.
    pub(super) fn abrir_log(&mut self, run: u64, nome: String, texto: String, cx: &mut Context<Self>) {
        let caminho = format!("{} #{run}.log", nome.replace(['/', '\\'], "-"));
        self.gh.log_pendente.push((format!("github-log:{run}"), caminho, texto));
        cx.notify();
    }

    /// O nome e o ícone da aba do GitHub na barra.
    pub(super) fn aba_do_github(c: &ConteudoGitHub, caminho: &str, on: bool, t: &Tema) -> (AnyElement, String) {
        let (icone, nome) = match c {
            ConteudoGitHub::Painel => ("github", "GitHub".to_string()),
            ConteudoGitHub::Log(_) => ("scroll-text", caminho.to_string()),
        };
        (svg().path(SharedString::from(format!("icons/{icone}.svg"))).flex_none().size(px(14.)).text_color(if on { t.texto } else { t.apagado }).into_any_element(), nome)
    }

    /// Para os testes: o `gh` (o falso) que a IDE usa.
    #[cfg(test)]
    pub fn usar_gh_de_teste(&mut self, gh: Option<Gh>) {
        self.gh.programa = Some(gh);
    }
}

/// O falhou do `gh` vira o erro mostrado (o título e a saída).
pub(super) fn titulo_e_saida(e: &FalhaGh) -> (String, String) {
    (e.titulo(), if e.tipo == TipoFalhaGh::NaoInstalado { String::new() } else { e.saida.clone() })
}
