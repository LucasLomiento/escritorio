//! A aba Git: uma aba grande na área dos editores (uma por sala, lembrada com as outras), com
//!
//! - o histórico em grafo: os commits de todas as branches (ou só da atual), com as linhas das branches à esquerda
//!   (calculadas em `ide/git_grafo.rs`), as branches, as tags e o HEAD, o autor, a data e a mensagem; a lista é
//!   virtual e carrega em lotes (dezenas de milhares de commits); busca por mensagem, autor ou SHA; o clique num commit
//!   mostra à direita os arquivos e o diff;
//! - comparar duas branches: os commits que só uma tem e o diff total (`git diff a...b`);
//! - o histórico de um arquivo (`git log --follow`), com o diff de cada versão;
//! - o blame de um arquivo (o clique numa linha leva ao commit no grafo); no editor, "Mostrar autor das linhas" põe o
//!   autor da linha do cursor no fim dela, apagado, como o GitLens (`blame.rs`);
//! - juntar branches (botão direito numa branch): merge (com commit ou fast-forward), squash e merge, rebase;
//! - reescrever os commits locais (juntar com o de baixo, editar a mensagem, apagar, reordenar arrastando), com o
//!   "Desfazer" (`ide/git_reescrever.rs`);
//! - cherry-pick: arrastar um commit até uma branch, ou o botão direito no commit.
//!
//! As operações rodam pelo `operar` do painel do git (o indicador, o erro, o merge ou rebase parado e a releitura de
//! tudo no fim); conflito cai no fluxo de operação parada do painel, mostrado também aqui.

use super::*;
use crate::ide::git_acoes::{self as ga, BranchRef};
use crate::ide::git_grafo::{self as gg, CommitG, Comparacao, Detalhe, LinhaBlame, LinhaGrafo, Rotulo, Trilhos, VersaoArquivo};
use crate::ide::git_reescrever::{self as gr, Juntar, Livres, Parada, Reescrita};
use gpui::{ScrollStrategy, UniformListScrollHandle};
use gpui_kit::component::input::{InputEvent, TextareaState};
use std::collections::HashMap;

mod blame;
mod desenho;
#[cfg(test)]
mod testes;

/// O id da aba (uma só por sala).
pub(super) const ID_ABA: &str = "git";
/// Quantos lotes a aba carrega sozinha atrás de um commit pedido (o clique numa linha do blame).
const MAX_LOTES_ATRAS: usize = 50;
/// Espera depois da última tecla na busca.
const ESPERA_BUSCA_MS: u64 = 300;

/// O que a aba mostra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Modo {
    #[default]
    Grafo,
    Comparar,
    Arquivo,
    Blame,
}

/// Um commit arrastado no grafo: até uma branch (cherry-pick) ou até outro commit da branch atual (reordenar).
#[derive(Clone, Debug)]
pub struct ArrastoCommit {
    pub sha: String,
    pub assunto: String,
}

/// Um diff mostrado à direita (de um commit, da comparação, de uma versão do arquivo), ou por que não.
pub(super) enum DiffAberto {
    Pronto(Entity<DiffState>),
    Aviso(String),
}

/// A caixa de editar a mensagem de um commit.
pub(super) struct Reword {
    pub sha: String,
    pub resumo: Entity<InputState>,
    pub descricao: Entity<TextareaState>,
    /// A mensagem atual, para pôr nos campos no próximo desenho (precisa da janela).
    preencher: Option<(String, String)>,
    _subs: Vec<Subscription>,
}

/// A comparação de duas branches já lida.
pub(super) struct Comparado {
    pub a: String,
    pub b: String,
    pub dados: Comparacao,
    pub diff: DiffAberto,
}

#[derive(Default)]
pub(super) struct EstadoGit {
    pub modo: Modo,
    /// Só a branch atual (senão, todas as branches, as do remoto e as tags).
    pub so_atual: bool,
    /// As pontas de onde o grafo saiu (os lotes seguintes andam pelo mesmo histórico).
    pontas: Vec<String>,
    pub commits: Vec<CommitG>,
    pub linhas: Vec<LinhaGrafo>,
    trilhos: Trilhos,
    /// Quantas colunas o grafo usa, no máximo, entre os commits carregados.
    pub colunas: usize,
    /// Não há mais commits para carregar.
    pub fim: bool,
    pub carregando: bool,
    /// Cada releitura do grafo: as respostas de uma anterior são jogadas fora.
    geracao: u64,
    /// O grafo já foi lido (ou está sendo) desde que a aba abriu.
    pub iniciado: bool,
    pub erro: Option<String>,
    pub rolagem: UniformListScrollHandle,
    /// O commit pedido (o clique no blame) que ainda não apareceu na lista e quantos lotes já vieram atrás dele.
    procurando: Option<(String, usize)>,
    // ---------------------------------------------------------------- busca
    pub campo_busca: Option<Entity<InputState>>,
    pub achados: Option<Vec<CommitG>>,
    pub buscando: bool,
    geracao_busca: u64,
    /// Limpar o campo da busca no próximo desenho (precisa da janela).
    limpar_busca: bool,
    // ---------------------------------------------------------------- o commit aberto
    pub sel: Option<String>,
    pub detalhe: Option<(Detalhe, DiffAberto)>,
    geracao_detalhe: u64,
    // ---------------------------------------------------------------- reescrever
    pub livres: Livres,
    /// O HEAD de antes da última reescrita (o "Desfazer") e a branch dela.
    pub seguranca: Option<(String, Option<String>)>,
    /// O "Desfazer" fechado (o x) para este SHA.
    pub seguranca_fechada: Option<String>,
    pub reword: Option<Reword>,
    // ---------------------------------------------------------------- branches e comparar
    pub branches: Vec<BranchRef>,
    pub cmp: (Option<String>, Option<String>),
    pub comparacao: Option<Result<Comparado, String>>,
    pub comparando: bool,
    geracao_cmp: u64,
    // ---------------------------------------------------------------- histórico do arquivo
    pub arquivo: Option<String>,
    pub versoes: Option<Result<Vec<VersaoArquivo>, String>>,
    pub versao: Option<usize>,
    pub versao_diff: Option<(DiffAberto, String, String)>,
    geracao_arquivo: u64,
    // ---------------------------------------------------------------- blame
    pub blame_de: Option<String>,
    pub blame: Option<Result<Vec<LinhaBlame>, String>>,
    pub rolagem_blame: UniformListScrollHandle,
    // ---------------------------------------------------------------- arrastando um commit
    /// Onde o commit arrastado cairia agora (o SHA de um commit ou o nome de uma branch), para marcar.
    pub alvo_arrasto: Option<String>,
    // ---------------------------------------------------------------- o autor das linhas no editor
    pub autor_linhas: bool,
    blame_editor: HashMap<String, blame::NoEditor>,
    blame_pedido: Option<(String, blame::Chave)>,
    _subs: Vec<Subscription>,
}

/// O diff de um patch (vários arquivos) para o componente do kit.
fn diff_do_patch(patch: &str, grande: bool, modo: DiffMode, cx: &mut Context<Ide>) -> DiffAberto {
    if grande {
        return DiffAberto::Aviso(tr!("Diferença grande demais para mostrar aqui.").into());
    }
    if patch.trim().is_empty() {
        return DiffAberto::Aviso(tr!("Nenhuma diferença.").into());
    }
    match DiffFile::parse(patch) {
        Ok(v) if !v.is_empty() => {
            let v: Vec<DiffFile> = v
                .into_iter()
                .map(|f| {
                    let l = linguagem(f.path().as_ref());
                    f.with_language(l)
                })
                .collect();
            DiffAberto::Pronto(cx.new(|cx| DiffState::new(v, cx).with_mode(modo).with_context_lines(Some(3)).with_min_collapsed_lines(8)))
        }
        _ => DiffAberto::Aviso(tr!("Não deu para mostrar a diferença.").into()),
    }
}

/// O diff de uma versão de um arquivo (os dois lados inteiros, como as abas de diff).
fn diff_dos_lados(caminho: &str, lados: Option<git::Lados>, modo: DiffMode, cx: &mut Context<Ide>) -> (DiffAberto, String, String) {
    match lados {
        Some(git::Lados::Texto { antes, depois, rotulo_antes, rotulo_depois }) => {
            let file = DiffFile::parse(&patch(caminho, &antes, &depois)).ok().and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)));
            match file {
                Some(f) => {
                    let f = f.with_language(linguagem(caminho));
                    (DiffAberto::Pronto(cx.new(|cx| DiffState::new([f], cx).with_mode(modo).with_context_lines(Some(3)).with_min_collapsed_lines(8))), rotulo_antes, rotulo_depois)
                }
                None => (DiffAberto::Aviso(tr!("Não deu para mostrar a diferença.").into()), String::new(), String::new()),
            }
        }
        Some(git::Lados::Grande) => (DiffAberto::Aviso(tr!("Arquivo grande demais para comparar.").into()), String::new(), String::new()),
        Some(git::Lados::Binario) => (DiffAberto::Aviso(tr!("Arquivo binário: não dá para mostrar a diferença.").into()), String::new(), String::new()),
        None => (DiffAberto::Aviso(tr!("Não deu para ler as versões do arquivo.").into()), String::new(), String::new()),
    }
}

fn curto(sha: &str) -> String {
    sha.chars().take(8).collect()
}

impl Ide {
    // ------------------------------------------------------------ abrir

    /// A aba Git está aberta (em algum grupo)?
    pub(super) fn tem_aba_git(&self) -> bool {
        self.abas.iter().any(|a| matches!(a.vista, Vista::Git))
    }

    /// Abre a aba Git no grupo em foco (já aberta, só vem para a frente).
    pub(super) fn abrir_aba_git(&mut self, cx: &mut Context<Self>) {
        match self.abas.iter().position(|a| matches!(a.vista, Vista::Git)) {
            Some(i) => self.ativar_aba(i, cx),
            None => {
                let mut aba = Aba::vazia(ID_ABA.into(), String::new());
                aba.vista = Vista::Git;
                self.empurrar_aba(aba);
            }
        }
        if !self.ga.iniciado {
            self.ga_recarregar(cx);
        }
        cx.notify();
    }

    /// "Histórico do arquivo": a aba Git com as versões do arquivo.
    pub(super) fn abrir_historico_do_arquivo(&mut self, rel: String, cx: &mut Context<Self>) {
        self.abrir_aba_git(cx);
        self.ga.modo = Modo::Arquivo;
        self.ga.arquivo = Some(rel.clone());
        self.ga.versoes = None;
        self.ga.versao = None;
        self.ga.versao_diff = None;
        self.ga.geracao_arquivo += 1;
        let g = self.ga.geracao_arquivo;
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { gg::historico_arquivo(&raiz, &rel) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.geracao_arquivo != g {
                    return;
                }
                let vazio = r.as_ref().map(|v| v.is_empty()).unwrap_or(true);
                ide.ga.versoes = Some(r.map_err(|e| e.titulo()));
                if !vazio {
                    ide.ga_ver_versao(0, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// "Blame": a aba Git com o autor de cada linha do arquivo.
    pub(super) fn abrir_blame(&mut self, rel: String, cx: &mut Context<Self>) {
        self.abrir_aba_git(cx);
        self.ga.modo = Modo::Blame;
        self.ga.blame_de = Some(rel.clone());
        self.ga.blame = None;
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let r2 = rel.clone();
            let r = cx.background_executor().spawn(async move { gg::blame(&raiz, &r2, None) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.blame_de.as_deref() == Some(rel.as_str()) {
                    ide.ga.blame = Some(r.map_err(|e| e.titulo()));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Antes de desenhar: os campos (precisam da janela), a primeira leitura da aba que voltou guardada e o blame do
    /// editor.
    pub(super) fn preparar_aba_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preparar_autor_das_linhas(cx);
        if let Some(r) = self.ga.reword.as_mut()
            && let Some((resumo, descricao)) = r.preencher.take()
        {
            r.resumo.update(cx, |c, cx| c.set_value(resumo, window, cx));
            r.descricao.update(cx, |c, cx| c.set_value(descricao, window, cx));
        }
        if !self.tem_aba_git() {
            return;
        }
        if self.ga.campo_busca.is_none() {
            let campo = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Buscar por mensagem, autor ou SHA")));
            self.ga._subs.push(cx.subscribe_in(&campo, window, |this: &mut Ide, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => this.ga_agendar_busca(cx),
                InputEvent::PressEnter { .. } => this.ga_buscar_agora(cx),
                _ => {}
            }));
            self.ga.campo_busca = Some(campo);
        }
        if std::mem::take(&mut self.ga.limpar_busca)
            && let Some(c) = &self.ga.campo_busca
        {
            c.update(cx, |c, cx| c.set_value("", window, cx));
        }
        if !self.ga.iniciado {
            self.ga_recarregar(cx);
        }
    }

    /// O git mudou (uma operação, um commit de um agente): o grafo aberto é relido; fechado, é lido ao abrir.
    pub(super) fn aba_git_ao_mudar(&mut self, cx: &mut Context<Self>) {
        if !self.tem_aba_git() {
            self.ga.iniciado = false;
            return;
        }
        if self.ga.iniciado {
            self.ga_recarregar(cx);
        }
        if self.ga.modo == Modo::Comparar
            && let (Some(a), Some(b)) = self.ga.cmp.clone()
        {
            self.ga_comparar(a, b, cx);
        }
    }

    // ------------------------------------------------------------ o grafo

    /// Lê o grafo de novo, do começo (as pontas de agora, o primeiro lote, os commits que se reescrevem, as branches).
    pub(super) fn ga_recarregar(&mut self, cx: &mut Context<Self>) {
        self.ga.iniciado = true;
        self.ga.geracao += 1;
        let g = self.ga.geracao;
        self.ga.carregando = true;
        let (raiz, todas) = (self.raiz.clone(), !self.ga.so_atual);
        cx.spawn(async move |this, cx| {
            let (pontas, lote, livres, seguranca, branches) = cx
                .background_executor()
                .spawn(async move {
                    let pontas = gg::pontas(&raiz, todas);
                    let lote = gg::lote(&raiz, &pontas, 0, gg::LOTE);
                    let livres = gr::livres(&raiz);
                    let seguranca = gr::ref_de_seguranca(&raiz).map(|s| (s, gr::branch_da_reescrita(&raiz)));
                    (pontas, lote, livres, seguranca, ga::branches(&raiz))
                })
                .await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.geracao != g {
                    return;
                }
                let e = &mut ide.ga;
                e.carregando = false;
                e.pontas = pontas;
                e.livres = livres;
                e.seguranca = seguranca;
                e.branches = branches;
                e.commits.clear();
                e.linhas.clear();
                e.trilhos = Trilhos::default();
                e.colunas = 0;
                match lote {
                    Ok(v) => {
                        e.fim = v.len() < gg::LOTE;
                        e.erro = None;
                        ide.ga_juntar(v);
                    }
                    Err(f) => {
                        e.fim = true;
                        e.erro = Some(f.titulo());
                    }
                }
                ide.ga_depois_do_lote(cx);
                if ide.ga.achados.is_some() {
                    ide.ga_buscar_agora(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn ga_juntar(&mut self, v: Vec<CommitG>) {
        for c in v {
            let l = self.ga.trilhos.linha(&c.sha, &c.pais);
            self.ga.colunas = self.ga.colunas.max(l.largura);
            self.ga.linhas.push(l);
            self.ga.commits.push(c);
        }
    }

    /// O lote seguinte (a lista chegou perto do fim).
    pub(super) fn ga_mais(&mut self, cx: &mut Context<Self>) {
        if self.ga.carregando || self.ga.fim || !self.ga.iniciado {
            return;
        }
        self.ga.carregando = true;
        let g = self.ga.geracao;
        let (raiz, pontas, pular) = (self.raiz.clone(), self.ga.pontas.clone(), self.ga.commits.len());
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { gg::lote(&raiz, &pontas, pular, gg::LOTE) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.geracao != g {
                    return;
                }
                ide.ga.carregando = false;
                match r {
                    Ok(v) => {
                        ide.ga.fim = v.len() < gg::LOTE;
                        ide.ga_juntar(v);
                    }
                    Err(f) => {
                        ide.ga.fim = true;
                        ide.ga.erro = Some(f.titulo());
                    }
                }
                ide.ga_depois_do_lote(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Depois de cada lote: o commit pedido aparece à vista; ainda não veio, mais um lote.
    fn ga_depois_do_lote(&mut self, cx: &mut Context<Self>) {
        let Some((sha, n)) = self.ga.procurando.clone() else { return };
        if let Some(i) = self.ga.commits.iter().position(|c| c.sha == sha) {
            self.ga.procurando = None;
            self.ga.rolagem.scroll_to_item(i, ScrollStrategy::Center);
        } else if !self.ga.fim && n < MAX_LOTES_ATRAS {
            self.ga.procurando = Some((sha, n + 1));
            self.ga_mais(cx);
        } else {
            self.ga.procurando = None;
        }
    }

    /// Todas as branches ou só a atual.
    pub(super) fn ga_alternar_so_atual(&mut self, cx: &mut Context<Self>) {
        self.ga.so_atual = !self.ga.so_atual;
        self.ga_recarregar(cx);
    }

    pub(super) fn ga_trocar_modo(&mut self, m: Modo, cx: &mut Context<Self>) {
        self.ga.modo = m;
        if m == Modo::Comparar && self.ga.cmp.0.is_none() {
            self.ga.cmp.0 = self.git.as_ref().and_then(|g| g.branch.clone());
        }
        cx.notify();
    }

    /// Lado a lado ou numa coluna (todos os diffs da IDE, os daqui também).
    pub(super) fn ga_trocar_modo_diff(&mut self, cx: &mut Context<Self>) {
        self.trocar_modo_diff(cx);
        let modo = self.modo_diff;
        let mut estados: Vec<Entity<DiffState>> = Vec::new();
        if let Some((_, DiffAberto::Pronto(st))) = &self.ga.detalhe {
            estados.push(st.clone());
        }
        if let Some(Ok(Comparado { diff: DiffAberto::Pronto(st), .. })) = &self.ga.comparacao {
            estados.push(st.clone());
        }
        if let Some((DiffAberto::Pronto(st), _, _)) = &self.ga.versao_diff {
            estados.push(st.clone());
        }
        for st in estados {
            st.update(cx, |s, cx| s.set_mode(modo, cx));
        }
        cx.notify();
    }

    // ------------------------------------------------------------ um commit

    /// Mostra o commit à direita (os arquivos e o diff).
    pub(super) fn ga_selecionar(&mut self, sha: String, cx: &mut Context<Self>) {
        if self.ga.sel.as_deref() == Some(sha.as_str()) && self.ga.detalhe.as_ref().is_some_and(|(d, _)| d.sha == sha) {
            return;
        }
        self.ga.sel = Some(sha.clone());
        self.ga.detalhe = None;
        self.ga.geracao_detalhe += 1;
        let g = self.ga.geracao_detalhe;
        let (raiz, modo) = (self.raiz.clone(), self.modo_diff);
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { gg::detalhe(&raiz, &sha) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.geracao_detalhe != g {
                    return;
                }
                match r {
                    Ok(d) => {
                        let diff = diff_do_patch(&d.patch, d.grande, modo, cx);
                        ide.ga.detalhe = Some((d, diff));
                    }
                    Err(_) => ide.aviso(tr!("Não deu para ler o commit.").into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn ga_fechar_detalhe(&mut self, cx: &mut Context<Self>) {
        self.ga.sel = None;
        self.ga.detalhe = None;
        self.ga.geracao_detalhe += 1;
        cx.notify();
    }

    /// O clique num arquivo do commit: o diff rola até ele.
    pub(super) fn ga_ir_ao_arquivo(&mut self, caminho: String, cx: &mut Context<Self>) {
        let st = match self.ga.modo {
            Modo::Comparar => match &self.ga.comparacao {
                Some(Ok(Comparado { diff: DiffAberto::Pronto(st), .. })) => Some(st.clone()),
                _ => None,
            },
            _ => match &self.ga.detalhe {
                Some((_, DiffAberto::Pronto(st))) => Some(st.clone()),
                _ => None,
            },
        };
        if let Some(st) = st {
            st.update(cx, |s, cx| s.scroll_to_file(&caminho, cx));
        }
    }

    /// Leva ao commit no grafo (do blame, da comparação, de um pai): seleciona e rola até ele, carregando mais lotes se
    /// ainda não chegou.
    pub(super) fn ga_ir_ao_commit(&mut self, sha: String, cx: &mut Context<Self>) {
        self.ga.modo = Modo::Grafo;
        if self.ga.achados.take().is_some() {
            self.ga.limpar_busca = true;
        }
        self.ga_selecionar(sha.clone(), cx);
        match self.ga.commits.iter().position(|c| c.sha == sha) {
            Some(i) => self.ga.rolagem.scroll_to_item(i, ScrollStrategy::Center),
            None => {
                self.ga.procurando = Some((sha, 0));
                self.ga_mais(cx);
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------------ busca

    fn ga_agendar_busca(&mut self, cx: &mut Context<Self>) {
        self.ga.geracao_busca += 1;
        let g = self.ga.geracao_busca;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ESPERA_BUSCA_MS)).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.geracao_busca == g {
                    ide.ga_buscar_agora(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn ga_buscar_agora(&mut self, cx: &mut Context<Self>) {
        let q = self.ga.campo_busca.as_ref().map(|c| c.read(cx).value().trim().to_string()).unwrap_or_default();
        self.ga.geracao_busca += 1;
        if q.is_empty() {
            self.ga.achados = None;
            self.ga.buscando = false;
            cx.notify();
            return;
        }
        let g = self.ga.geracao_busca;
        self.ga.buscando = true;
        let (raiz, pontas) = (self.raiz.clone(), self.ga.pontas.clone());
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { gg::buscar(&raiz, &pontas, &q) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.geracao_busca != g {
                    return;
                }
                ide.ga.buscando = false;
                ide.ga.achados = Some(r.unwrap_or_default());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------ comparar

    pub(super) fn ga_comparar(&mut self, a: String, b: String, cx: &mut Context<Self>) {
        self.abrir_aba_git(cx);
        self.ga.modo = Modo::Comparar;
        self.ga.cmp = (Some(a.clone()), Some(b.clone()));
        self.ga.comparando = true;
        self.ga.geracao_cmp += 1;
        let g = self.ga.geracao_cmp;
        let (raiz, modo) = (self.raiz.clone(), self.modo_diff);
        cx.spawn(async move |this, cx| {
            let (a2, b2) = (a.clone(), b.clone());
            let r = cx.background_executor().spawn(async move { gg::comparar(&raiz, &a2, &b2) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.geracao_cmp != g {
                    return;
                }
                ide.ga.comparando = false;
                ide.ga.comparacao = Some(match r {
                    Ok(dados) => {
                        let diff = diff_do_patch(&dados.patch, dados.grande, modo, cx);
                        Ok(Comparado { a, b, dados, diff })
                    }
                    Err(f) => Err(if f.saida.trim().is_empty() { f.titulo() } else { f.saida.trim().to_string() }),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Escolhe uma das branches da comparação (`lado` 0: a base; 1: a outra).
    pub(super) fn ga_menu_escolher_branch(&mut self, lado: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let mut nomes: Vec<(String, bool)> = self.ga.branches.iter().map(|b| (b.nome.clone(), b.remota)).collect();
        // as locais primeiro
        nomes.sort_by_key(|(_, remota)| *remota);
        let itens: Vec<ItemMenu> = nomes
            .into_iter()
            .map(|(nome, _)| {
                let f = fraca.clone();
                let n = nome.clone();
                ItemMenu::novo(nome, move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| {
                        if lado == 0 {
                            ide.ga.cmp.0 = Some(n.clone());
                        } else {
                            ide.ga.cmp.1 = Some(n.clone());
                        }
                        match ide.ga.cmp.clone() {
                            (Some(a), Some(b)) if a != b => ide.ga_comparar(a, b, cx),
                            _ => cx.notify(),
                        }
                    });
                })
            })
            .collect();
        if itens.is_empty() {
            return;
        }
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    pub(super) fn ga_inverter_comparacao(&mut self, cx: &mut Context<Self>) {
        let (a, b) = self.ga.cmp.clone();
        self.ga.cmp = (b.clone(), a.clone());
        if let (Some(b), Some(a)) = (b, a) {
            self.ga_comparar(b, a, cx);
        }
        cx.notify();
    }

    // ------------------------------------------------------------ histórico do arquivo

    pub(super) fn ga_ver_versao(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(v) = self.ga.versoes.as_ref().and_then(|r| r.as_ref().ok()).and_then(|v| v.get(i)).cloned() else { return };
        self.ga.versao = Some(i);
        self.ga.versao_diff = None;
        let g = self.ga.geracao_arquivo;
        let (raiz, modo) = (self.raiz.clone(), self.modo_diff);
        cx.spawn(async move |this, cx| {
            let v2 = v.clone();
            let lados = cx.background_executor().spawn(async move { git::lados(&raiz, &v2.caminho, v2.orig.as_deref(), Some(&v2.commit.sha)) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.ga.geracao_arquivo != g || ide.ga.versao != Some(i) {
                    return;
                }
                ide.ga.versao_diff = Some(diff_dos_lados(&v.caminho, lados, modo, cx));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------ os menus

    /// O nome da branch atual (None: HEAD destacado ou sem repositório).
    fn branch_atual(&self) -> Option<String> {
        self.git.as_ref().and_then(|g| g.branch.clone())
    }

    /// Botão direito num commit do grafo: o menu do Histórico (copiar, criar branch, checkout, reverter) e, aqui, o
    /// cherry-pick e o que reescreve.
    pub(super) fn ga_menu_commit(&mut self, c: CommitG, x: f32, y: f32, cx: &mut Context<Self>) {
        self.menu_commit(c.como_commit(), x, y, cx);
        let extra = self.ga_itens_do_commit(&c, cx);
        if let Some(m) = self.menu.as_mut() {
            m.itens.extend(extra);
        }
        cx.notify();
    }

    fn ga_itens_do_commit(&self, c: &CommitG, cx: &mut Context<Self>) -> Vec<ItemMenu> {
        let fraca = cx.entity().downgrade();
        let ocupado = self.gp.ocupado.is_some();
        let atual = self.branch_atual();
        let mut itens = vec![ItemMenu::Sep];
        {
            let (f, sha, assunto) = (fraca.clone(), c.sha.clone(), c.assunto.clone());
            let rotulo = match &atual {
                Some(a) => trf!("Cherry-pick em {a}…", a),
                None => tr!("Cherry-pick…").to_string(),
            };
            itens.push(
                ItemMenu::novo(rotulo, move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.ga_pedir_cherry_pick(sha.clone(), assunto.clone(), None, cx));
                })
                .desativado(ocupado || atual.is_none())
                .dica(atual.is_none().then(|| tr!("O HEAD está destacado: troque para uma branch antes.").to_string())),
            );
        }
        itens.push(ItemMenu::Sep);
        let travado = self.ga_motivo_travado(&c.sha);
        let travado_juntar = travado.clone().or_else(|| (!self.ga_pode_juntar(&c.sha)).then(|| tr!("O commit de baixo não pode ser reescrito (já foi enviado, é um merge ou não existe).").to_string()));
        for (rotulo, como) in [(tr!("Juntar com o de baixo (squash)…"), Juntar::Squash), (tr!("Juntar com o de baixo, sem esta mensagem (fixup)…"), Juntar::Fixup)] {
            let (f, sha) = (fraca.clone(), c.sha.clone());
            itens.push(
                ItemMenu::novo(rotulo, move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.ga_pedir_reescrita(Reescrita::Juntar { sha: sha.clone(), como }, cx));
                })
                .desativado(ocupado || travado_juntar.is_some())
                .dica(travado_juntar.clone()),
            );
        }
        {
            let (f, sha) = (fraca.clone(), c.sha.clone());
            itens.push(
                ItemMenu::novo(tr!("Editar a mensagem…"), move |w, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.ga_pedir_mensagem(sha.clone(), w, cx));
                })
                .desativado(ocupado || travado.is_some())
                .dica(travado.clone()),
            );
        }
        {
            let (f, sha) = (fraca, c.sha.clone());
            itens.push(
                ItemMenu::novo(tr!("Apagar o commit…"), move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.ga_pedir_reescrita(Reescrita::Apagar { sha: sha.clone() }, cx));
                })
                .desativado(ocupado || travado.is_some())
                .dica(travado),
            );
        }
        itens
    }

    /// Botão direito numa branch (ou tag) do grafo ou da comparação.
    pub(super) fn ga_menu_rotulo(&mut self, r: Rotulo, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let atual = self.branch_atual();
        let ocupado = self.gp.ocupado.is_some();
        let nome = r.nome().to_string();
        let mut itens = Vec::new();
        let outra_branch = matches!(&r, Rotulo::Local(_, false) | Rotulo::Remota(_));
        if outra_branch {
            let (f, remota, n) = (fraca.clone(), matches!(r, Rotulo::Remota(_)), nome.clone());
            itens.push(
                ItemMenu::novo(tr!("Trocar para esta branch"), move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| {
                        if ide.gp.branches.is_none() {
                            ide.gp.branches = Some(ide.ga.branches.clone());
                        }
                        ide.trocar_branch(BranchRef { nome: n.clone(), remota, upstream: None, em: 0, atual: false }, cx);
                    });
                })
                .desativado(ocupado),
            );
            let sem_atual = atual.is_none().then(|| tr!("O HEAD está destacado: troque para uma branch antes.").to_string());
            let a = atual.clone().unwrap_or_default();
            itens.push(ItemMenu::Sep);
            let (f, n) = (fraca.clone(), nome.clone());
            itens.push(
                ItemMenu::novo(trf!("Merge em {a}…", a), move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.ga_pedir_merge(n.clone(), cx));
                })
                .desativado(ocupado || atual.is_none())
                .dica(sem_atual.clone()),
            );
            let (f, n) = (fraca.clone(), nome.clone());
            itens.push(
                ItemMenu::novo(trf!("Squash e merge em {a}…", a), move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.ga_pedir_squash(n.clone(), cx));
                })
                .desativado(ocupado || atual.is_none())
                .dica(sem_atual.clone()),
            );
            let (f, n) = (fraca.clone(), nome.clone());
            itens.push(
                ItemMenu::novo(trf!("Rebase de {a} sobre {b}…", a, b = nome.clone()), move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.ga_pedir_rebase(n.clone(), cx));
                })
                .desativado(ocupado || atual.is_none())
                .dica(sem_atual),
            );
        }
        if let Some(a) = atual.clone().filter(|a| *a != nome) {
            let (f, n) = (fraca.clone(), nome.clone());
            itens.push(ItemMenu::Sep);
            itens.push(ItemMenu::novo(trf!("Comparar com {a}", a = a.clone()), move |_, cx| {
                let _ = f.update(cx, |ide: &mut Ide, cx| ide.ga_comparar(a.clone(), n.clone(), cx));
            }));
        }
        if !itens.is_empty() {
            itens.push(ItemMenu::Sep);
        }
        let f = fraca;
        itens.push(ItemMenu::novo(tr!("Copiar o nome"), move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(nome.clone()));
            let _ = f.update(cx, |ide: &mut Ide, cx| {
                ide.nota(trf!("Copiado: {nome}", nome = nome.clone()));
                cx.notify();
            });
        }));
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    // ------------------------------------------------------------ juntar branches

    pub(super) fn ga_pedir_merge(&mut self, branch: String, cx: &mut Context<Self>) {
        let Some(atual) = self.branch_atual() else { return };
        let b2 = branch.clone();
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Merge de {branch} em {atual}?", branch = branch.clone(), atual),
            texto: tr!("Com commit, sempre cria o commit de merge (--no-ff), que guarda no histórico que a branch existiu. Fast-forward só avança a branch quando dá, sem commit novo (quando não dá, faz o commit de merge). Conflito deixa o merge parado no painel do git.").into(),
            botao: tr!("Merge com commit").into(),
            acao: Rc::new(move |ide, cx| ide.ga_merge(branch.clone(), false, cx)),
            outra: Some((tr!("Fast-forward").into(), Rc::new(move |ide, cx| ide.ga_merge(b2.clone(), true, cx)))),
            nao_perguntar: None,
            neutro: true,
        });
        cx.notify();
    }

    fn ga_merge(&mut self, branch: String, ff: bool, cx: &mut Context<Self>) {
        let atual = self.branch_atual().unwrap_or_default();
        let b2 = branch.clone();
        self.operar(
            trf!("Merge de {branch}…", branch = branch.clone()),
            move |raiz| gr::merge(raiz, &b2, ff),
            move |ide, r, _| match r {
                Ok(()) => ide.nota(trf!("{branch} entrou em {atual}.", branch, atual)),
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    pub(super) fn ga_pedir_squash(&mut self, branch: String, cx: &mut Context<Self>) {
        let Some(atual) = self.branch_atual() else { return };
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Squash e merge de {branch} em {atual}?", branch = branch.clone(), atual = atual.clone()),
            texto: trf!("As mudanças da branch entram em {atual} como um commit só: ficam preparadas e a mensagem vai para a caixa de commit do painel do git, para você conferir e fazer o commit.", atual),
            botao: tr!("Squash e merge").into(),
            acao: Rc::new(move |ide, cx| {
                let b = branch.clone();
                ide.operar(
                    trf!("Squash de {branch}…", branch = b.clone()),
                    move |raiz| gr::merge_squash(raiz, &b),
                    |ide, r, cx| match r {
                        Ok(msg) => {
                            ide.gp.preencher = Some(msg);
                            ide.trocar_painel(Painel::Alteracoes, cx);
                            ide.nota(tr!("Mudanças preparadas: confira a mensagem e faça o commit no painel do git.").into());
                        }
                        Err(e) => ide.mostrar_falha(e),
                    },
                    cx,
                );
            }),
            outra: None,
            nao_perguntar: None,
            neutro: true,
        });
        cx.notify();
    }

    pub(super) fn ga_pedir_rebase(&mut self, branch: String, cx: &mut Context<Self>) {
        let Some(atual) = self.branch_atual() else { return };
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Rebase de {atual} sobre {branch}?", atual = atual.clone(), branch = branch.clone()),
            texto: trf!("Os commits de {atual} que {branch} não tem são refeitos em cima dela (ganham SHAs novos; se já foram enviados, o próximo push terá de ser forçado). Conflito deixa o rebase parado no painel do git.", atual, branch = branch.clone()),
            botao: tr!("Rebase").into(),
            acao: Rc::new(move |ide, cx| {
                let b = branch.clone();
                ide.operar(
                    trf!("Rebase sobre {branch}…", branch = b.clone()),
                    move |raiz| gr::rebase_sobre(raiz, &b),
                    |ide, r, _| match r {
                        Ok(()) => ide.nota(tr!("Rebase feito.").into()),
                        Err(e) => ide.mostrar_falha(e),
                    },
                    cx,
                );
            }),
            outra: None,
            nao_perguntar: None,
            neutro: true,
        });
        cx.notify();
    }

    // ------------------------------------------------------------ cherry-pick

    /// Cherry-pick do commit na branch `em` (None: a atual), com a confirmação. Em outra branch, troca para ela antes
    /// e, com alterações aqui, pergunta se guarda num stash ou leva junto.
    pub(super) fn ga_pedir_cherry_pick(&mut self, sha: String, assunto: String, em: Option<String>, cx: &mut Context<Self>) {
        let atual = self.branch_atual();
        let Some(destino) = em.clone().or(atual.clone()) else {
            self.aviso(tr!("O HEAD está destacado: troque para uma branch antes.").into());
            cx.notify();
            return;
        };
        let c = curto(&sha);
        let titulo = trf!("Cherry-pick de {c} em {destino}?", c, destino = destino.clone());
        let na_atual = atual.as_deref() == Some(destino.as_str());
        let tem_mudancas = self.git.as_ref().is_some_and(|g| g.mudancas.iter().any(|m| m.tipo != TipoGit::Novo));
        let (s1, s2, d1, d2) = (sha.clone(), sha.clone(), destino.clone(), destino.clone());
        self.confirmacao = Some(if na_atual {
            Confirmacao {
                titulo,
                texto: assunto,
                botao: tr!("Cherry-pick").into(),
                acao: Rc::new(move |ide, cx| ide.ga_cherry_pick(s1.clone(), None, false, cx)),
                outra: None,
                nao_perguntar: None,
                neutro: true,
            }
        } else if tem_mudancas {
            Confirmacao {
                titulo,
                texto: trf!("Troca para {destino} e aplica o commit lá. Há alterações aqui: guarde-as num stash antes de trocar, ou leve-as junto (o git recusa se elas esbarrarem nos arquivos de {destino}).", destino),
                botao: tr!("Guardar alterações e aplicar").into(),
                acao: Rc::new(move |ide, cx| ide.ga_cherry_pick(s1.clone(), Some(d1.clone()), true, cx)),
                outra: Some((tr!("Levar as alterações junto").into(), Rc::new(move |ide, cx| ide.ga_cherry_pick(s2.clone(), Some(d2.clone()), false, cx)))),
                nao_perguntar: None,
                neutro: true,
            }
        } else {
            Confirmacao {
                titulo,
                texto: trf!("Troca para {destino} e aplica o commit lá.", destino),
                botao: tr!("Trocar e aplicar").into(),
                acao: Rc::new(move |ide, cx| ide.ga_cherry_pick(s1.clone(), Some(d1.clone()), false, cx)),
                outra: None,
                nao_perguntar: None,
                neutro: true,
            }
        });
        cx.notify();
    }

    fn ga_cherry_pick(&mut self, sha: String, em: Option<String>, guardar: bool, cx: &mut Context<Self>) {
        self.operar(
            tr!("Cherry-pick…").into(),
            move |raiz| match &em {
                Some(b) => gr::cherry_pick_em(raiz, b, &sha, guardar),
                None => gr::cherry_pick(raiz, &sha),
            },
            move |ide, r, _| match r {
                Ok(()) => ide.nota(if guardar { tr!("Commit aplicado. As alterações ficaram guardadas no stash.").into() } else { tr!("Commit aplicado.").into() }),
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    // ------------------------------------------------------------ arrastar um commit

    /// O commit arrastado caiu numa branch: cherry-pick nela.
    pub(super) fn ga_soltar_na_branch(&mut self, branch: String, a: &ArrastoCommit, cx: &mut Context<Self>) {
        self.ga.alvo_arrasto = None;
        self.ga_pedir_cherry_pick(a.sha.clone(), a.assunto.clone(), Some(branch), cx);
    }

    /// O commit arrastado caiu em outro commit: reordenar (os dois têm de poder ser reescritos).
    pub(super) fn ga_soltar_no_commit(&mut self, alvo: String, a: &ArrastoCommit, cx: &mut Context<Self>) {
        self.ga.alvo_arrasto = None;
        if alvo == a.sha {
            cx.notify();
            return;
        }
        if let Some(m) = self.ga_motivo_travado(&a.sha).or_else(|| self.ga_motivo_travado(&alvo)) {
            self.aviso(m);
            cx.notify();
            return;
        }
        self.ga_pedir_reescrita(Reescrita::Mover { sha: a.sha.clone(), alvo }, cx);
    }

    // ------------------------------------------------------------ reescrever

    /// O commit está na linha da branch atual (pelo primeiro pai, a partir do HEAD, entre os já carregados)?
    fn ga_na_linha_do_head(&self, sha: &str) -> bool {
        let Some(head) = self.ga.pontas.first() else { return false };
        let pais: HashMap<&str, Option<&str>> = self.ga.commits.iter().map(|c| (c.sha.as_str(), c.pais.first().map(String::as_str))).collect();
        let mut atual = Some(head.as_str());
        while let Some(s) = atual {
            if s == sha {
                return true;
            }
            atual = pais.get(s).copied().flatten();
        }
        false
    }

    /// Por que o commit não pode ser reescrito daqui (None: pode).
    pub(super) fn ga_motivo_travado(&self, sha: &str) -> Option<String> {
        let l = &self.ga.livres;
        if l.branch.is_none() {
            return Some(tr!("O HEAD está destacado: troque para uma branch antes de reescrever.").into());
        }
        if l.contem(sha) {
            return None;
        }
        let na_linha = self.ga_na_linha_do_head(sha);
        Some(
            match (na_linha, l.parada) {
                (false, _) => tr!("Só os commits da branch atual podem ser reescritos daqui."),
                (true, Some(Parada::Merge)) => tr!("Há um merge entre este commit e o HEAD: reescrever desfaria o merge."),
                (true, Some(Parada::Limite)) => tr!("Longe demais do HEAD para reescrever daqui."),
                (true, _) => tr!("Já foi enviado (está numa branch do remoto): reescrever exigiria um push forçado."),
            }
            .into(),
        )
    }

    /// Há um commit reescrevível logo abaixo deste?
    fn ga_pode_juntar(&self, sha: &str) -> bool {
        let c = &self.ga.livres.commits;
        c.iter().position(|(s, _)| s == sha).is_some_and(|i| i + 1 < c.len())
    }

    fn ga_assunto(&self, sha: &str) -> String {
        self.ga.commits.iter().find(|c| c.sha == sha).map(|c| c.assunto.clone()).unwrap_or_default()
    }

    /// Pergunta antes de reescrever (juntar, apagar, mover).
    pub(super) fn ga_pedir_reescrita(&mut self, r: Reescrita, cx: &mut Context<Self>) {
        let c = curto(r.sha());
        let assunto = self.ga_assunto(r.sha());
        let (titulo, texto, botao, perigo) = match &r {
            Reescrita::Juntar { como: Juntar::Squash, .. } => (trf!("Juntar {c} com o commit de baixo?", c), tr!("Os dois viram um commit só, com as duas mensagens."), tr!("Juntar"), false),
            Reescrita::Juntar { como: Juntar::Fixup, .. } => (trf!("Juntar {c} com o commit de baixo?", c), tr!("Os dois viram um commit só, com a mensagem do de baixo (a deste se perde)."), tr!("Juntar"), false),
            Reescrita::Apagar { .. } => (trf!("Apagar o commit {c}?", c), tr!("As mudanças dele saem da branch; os commits de cima são refeitos sem ele (se dependerem dele, o rebase para num conflito)."), tr!("Apagar"), true),
            Reescrita::Mover { alvo, .. } => (trf!("Mover {c} para o lugar de {alvo}?", c, alvo = curto(alvo)), tr!("Os commits entre os dois são refeitos na ordem nova (se um depender do outro, o rebase para num conflito)."), tr!("Mover"), false),
            Reescrita::Mensagem { .. } => (trf!("Editar a mensagem de {c}?", c), "", tr!("Salvar"), false),
        };
        let texto = format!("{assunto}\n\n{texto}\n\n{}", tr!("Os commits reescritos ganham SHAs novos. O estado de antes fica guardado: “Desfazer” volta a ele."));
        self.confirmacao = Some(Confirmacao {
            titulo,
            texto: texto.trim().to_string(),
            botao: botao.into(),
            acao: Rc::new(move |ide, cx| ide.ga_reescrever(r.clone(), cx)),
            outra: None,
            nao_perguntar: None,
            neutro: !perigo,
        });
        cx.notify();
    }

    fn ga_reescrever(&mut self, r: Reescrita, cx: &mut Context<Self>) {
        self.operar(
            tr!("Reescrevendo o histórico…").into(),
            move |raiz| gr::reescrever(raiz, &r),
            |ide, res, _| match res {
                Ok(_) => {
                    ide.ga.seguranca_fechada = None;
                    ide.nota(tr!("Histórico reescrito. “Desfazer” na aba Git volta ao de antes.").into());
                }
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// "Editar a mensagem…": a caixa com o resumo e a descrição de agora.
    pub(super) fn ga_pedir_mensagem(&mut self, sha: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.ga_motivo_travado(&sha) {
            self.aviso(m);
            cx.notify();
            return;
        }
        let resumo = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Resumo (obrigatório)")));
        let descricao = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 10).placeholder(tr!("Descrição")));
        let subs = vec![cx.subscribe_in(&resumo, window, |this: &mut Ide, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.ga_responder_reword(true, cx);
            }
        })];
        resumo.update(cx, |c, cx| c.focus(window, cx));
        self.ga.reword = Some(Reword { sha: sha.clone(), resumo, descricao, preencher: None, _subs: subs });
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let s2 = sha.clone();
            let m = cx.background_executor().spawn(async move { gg::mensagem(&raiz, &s2) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if let (Some(r), Ok(m)) = (ide.ga.reword.as_mut(), m)
                    && r.sha == sha
                {
                    r.preencher = Some(ga::separar_mensagem(&m));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn ga_responder_reword(&mut self, sim: bool, cx: &mut Context<Self>) {
        let Some(r) = self.ga.reword.take() else { return };
        if !sim {
            cx.notify();
            return;
        }
        let resumo = r.resumo.read(cx).value().trim().to_string();
        let descricao = r.descricao.read(cx).value().trim().to_string();
        if resumo.is_empty() {
            self.ga.reword = Some(r);
            self.aviso(tr!("O resumo não pode ficar vazio.").into());
            cx.notify();
            return;
        }
        let mensagem = if descricao.is_empty() { resumo } else { format!("{resumo}\n\n{descricao}") };
        self.ga_reescrever(Reescrita::Mensagem { sha: r.sha, mensagem }, cx);
    }

    /// O "Desfazer" está à vista (há reescrita guardada, na branch atual, e não foi fechado)?
    pub(super) fn ga_desfazer_visivel(&self) -> Option<String> {
        let (sha, branch) = self.ga.seguranca.clone()?;
        if self.ga.seguranca_fechada.as_deref() == Some(sha.as_str()) {
            return None;
        }
        if branch.is_some_and(|b| Some(b) != self.branch_atual()) {
            return None;
        }
        Some(sha)
    }

    pub(super) fn ga_pedir_desfazer(&mut self, cx: &mut Context<Self>) {
        let Some(sha) = self.ga_desfazer_visivel() else { return };
        let c = curto(&sha);
        self.confirmacao = Some(Confirmacao {
            titulo: tr!("Desfazer a última reescrita?").into(),
            texto: trf!("A branch volta para {c}, como estava antes de reescrever (git reset --hard). Só com a árvore limpa: alterações ainda sem commit impedem.", c),
            botao: tr!("Desfazer").into(),
            acao: Rc::new(|ide, cx| {
                ide.operar(
                    tr!("Desfazendo…").into(),
                    gr::desfazer,
                    |ide, r, _| match r {
                        Ok(()) => ide.nota(tr!("A reescrita foi desfeita.").into()),
                        Err(e) => ide.mostrar_falha(e),
                    },
                    cx,
                );
            }),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    pub(super) fn ga_fechar_desfazer(&mut self, cx: &mut Context<Self>) {
        self.ga.seguranca_fechada = self.ga.seguranca.as_ref().map(|(s, _)| s.clone());
        cx.notify();
    }

    // ------------------------------------------------------------ os itens dos menus de arquivo

    /// Os itens do menu do editor: o autor das linhas (liga e desliga), o histórico e o blame do arquivo.
    pub(super) fn itens_git_do_editor(&self, caminho: &str, cx: &mut Context<Self>) -> Vec<ItemMenu> {
        if self.git.is_none() || relativo_seguro(caminho).is_none() {
            return Vec::new();
        }
        let f = cx.entity().downgrade();
        let rotulo = if self.ga.autor_linhas { tr!("Esconder o autor das linhas") } else { tr!("Mostrar autor das linhas") };
        let mut v = vec![
            ItemMenu::Sep,
            ItemMenu::novo(rotulo, move |_, cx| {
                let _ = f.update(cx, |ide: &mut Ide, cx| ide.alternar_autor_das_linhas(cx));
            })
            .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::AutorDasLinhas)),
        ];
        v.extend(self.itens_git_do_arquivo(caminho, cx));
        v
    }

    /// "Histórico do arquivo" e "Blame" (os menus da árvore e da aba do arquivo).
    pub(super) fn itens_git_do_arquivo(&self, caminho: &str, cx: &mut Context<Self>) -> Vec<ItemMenu> {
        if self.git.is_none() || caminho.is_empty() {
            return Vec::new();
        }
        let fraca = cx.entity().downgrade();
        let (f1, f2) = (fraca.clone(), fraca);
        let (c1, c2) = (caminho.to_string(), caminho.to_string());
        vec![
            ItemMenu::novo(tr!("Histórico do arquivo"), move |_, cx| {
                let _ = f1.update(cx, |ide: &mut Ide, cx| ide.abrir_historico_do_arquivo(c1.clone(), cx));
            }),
            ItemMenu::novo(tr!("Blame (quem mudou cada linha)"), move |_, cx| {
                let _ = f2.update(cx, |ide: &mut Ide, cx| ide.abrir_blame(c2.clone(), cx));
            }),
        ]
    }
}
