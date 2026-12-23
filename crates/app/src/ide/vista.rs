//! A vista da IDE (port de `client/src/ide/ide.ts`): à esquerda Arquivos (a árvore com as cores do git), Alterações (o painel
//! do git, `git_painel.rs`) e Histórico (branches e commits); no meio, abas com o código (editável: Ctrl+S salva) ou o diff
//! (lado a lado ou numa coluna), e a prévia nos .md. Na árvore, o botão direito cria, renomeia (F2), recorta e cola
//! (move) e manda para a lixeira (Delete). Ctrl+P abre a busca rápida de arquivos. O git é relido a cada 4 s: quando um
//! agente mexe nos arquivos, a árvore, as alterações e a aba aberta se atualizam sozinhas (com mudança sem salvar aqui,
//! a aba avisa em vez de trocar o texto).

mod arvore_arrasto;
mod buscar;
mod cartao;
pub(crate) mod comandos_editor;
mod conversa_aba;
mod desenho;
// o clique numa edição da conversa abre o diff do arquivo (ou o arquivo)
mod desfazer_arvore;
mod diff_pela_conversa;
mod espelho;
mod estrutura;
mod fechadas;
// a aba Git (o grafo, comparar branches, o histórico do arquivo, o blame, juntar e reescrever)
mod git_aba;
mod git_desenho;
mod git_extra;
mod git_forcar;
mod git_painel;
mod git_remotos_ui;
mod git_selecao;
mod git_tags;
mod git_trocar;
mod git_trechos_ui;
// o GitHub pelo gh do usuário: a aba (pull requests e issues) e o que fica no painel do git
mod github_aba;
mod github_lateral;
mod grupos;
mod historico_local;
mod lado;
mod lembrar;
pub(crate) mod localizar;
mod lsp;
mod nao_salvos;
mod provisoria;
// o ▶ (rodar o arquivo) e a página no navegador: os botões, os menus e o painel da saída
mod rodar;
mod salvar_sozinho;
mod snippet_ativo;
#[cfg(test)]
pub(crate) mod testes_arrasto;
#[cfg(test)]
mod testes_arvore;
#[cfg(test)]
mod testes_rolagem_arvore;
#[cfg(test)]
mod testes_comandos;
#[cfg(test)]
mod testes_localizar;
#[cfg(test)]
mod testes_git;
#[cfg(test)]
mod testes_git_mais;
#[cfg(test)]
mod testes_novidades;

pub use conversa_aba::{agente_do_id, id_da_conversa, AoConversa, NovaConversa, PedidoConversa, DE_FORA, DE_PAINEL};
pub use fechadas::Fechada;
pub use lembrar::esquecer_projeto;
pub use lsp::{iniciar as iniciar_linguagens, mudar_rigor_python, rigor_python_do_vscode, RenomearSimbolo, StatusLsp};
pub use lsp::estrutura::MostrarAssinatura;
pub(crate) use nao_salvos::nome_do_arquivo as nome_do_guardado;
use grupos::{Alvo, NoGrupo, MAX_GRUPOS};
use provisoria::Destino;

use super::escrita::{self, Salvar};
use super::git::{self, Mudanca, Tipo as TipoGit};
use super::*;
use crate::menu::{ItemMenu, Menu};
use gpui::{anchored, deferred, img, point, App, ClipboardItem, MouseButton};
use gpui_kit::component::diff::{Diff, DiffFile, DiffMode, DiffState};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Sizable, Size};
use std::rc::Rc;
use std::time::{Duration, Instant};

const RELER_MS: u64 = 4_000;
const MAX_ABAS: usize = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Painel {
    Arquivos,
    Alteracoes,
    Historico,
    /// As tarefas do projeto (ocupa a IDE inteira, no lugar da árvore e do editor).
    Tarefas,
    /// Buscar nos arquivos (Ctrl+Shift+F; `vista/buscar.rs`).
    Buscar,
}

pub enum Vista {
    Editor(Entity<EditorState>),
    Diff(Entity<DiffState>, String, String),
    Imagem(PathBuf),
    /// STL, 3MF e OBJ (`visor3d.rs`).
    Modelo3d(Entity<super::visor3d::Visor3d>),
    Aviso(String),
    /// A sessão de um agente (o terminal do Claude ou a conversa nativa) numa aba, como a extensão do Claude no VS Code
    /// (`conversa_aba.rs`). Uma aba por agente, nunca nos dois grupos ao mesmo tempo.
    Conversa(Entity<crate::conversa::Conversa>),
    /// A aba Git (`git_aba.rs`): uma por sala; o estado fica em `Ide::ga`.
    Git,
    /// A aba GitHub (pull requests e issues, `github_aba`) ou o log de um check.
    GitHub(github_aba::ConteudoGitHub),
}

pub struct Aba {
    /// "arquivo:caminho" ou "diff:ref:caminho".
    pub id: String,
    pub caminho: String,
    pub diff: Option<(Option<String>, Option<String>)>,
    pub vista: Vista,
    pub texto_salvo: String,
    /// A versão do disco que o editor abriu ou salvou por último.
    pub versao: Option<String>,
    /// A prévia do Markdown ao lado do editor (não confundir com `provisoria`).
    pub previa: bool,
    /// A aba de um clique só (título em itálico): o próximo arquivo aberto com um clique entra no lugar dela.
    pub provisoria: bool,
    pub sujo: bool,
    /// O arquivo mudou no disco enquanto havia mudança sem salvar aqui.
    pub conflito: bool,
    pub tamanho: u64,
    /// Linha e coluna para onde ir assim que o editor nascer.
    pub ir_para: Option<(u32, u32)>,
    /// O grupo do editor onde a aba está (0: o da esquerda; 1: o da direita, com o editor dividido).
    pub grupo: usize,
    /// A última edição ainda não guardada em `nao-salvos` (`nao_salvos.rs`).
    pub editado: Option<Instant>,
    /// Há texto não salvo guardado desta aba.
    pub guardado: bool,
    /// O texto não salvo voltou ao reabrir e o arquivo tinha mudado no disco (muda o texto do aviso).
    pub recuperado: bool,
    /// A última mudança no texto (o salvar sozinho depois de uma pausa; `salvar_sozinho.rs`).
    pub mudou: Option<Instant>,
    _sub: Option<Subscription>,
}

impl NoGrupo for Aba {
    fn grupo(&self) -> usize {
        self.grupo
    }
    fn mudar_grupo(&mut self, g: usize) {
        self.grupo = g;
    }
}

/// A divisória entre os dois grupos sendo puxada.
#[derive(Clone, Debug)]
pub struct ArrastoDivisoria;

/// Uma aba do editor sendo arrastada (para outra posição na barra ou para o outro grupo).
#[derive(Clone, Debug)]
pub struct ArrastoAba {
    pub id: String,
    /// O grupo de onde ela sai (o mesmo arquivo pode estar aberto nos dois).
    pub grupo: usize,
}

impl Aba {
    /// É a aba da conversa (e não de um arquivo)?
    pub fn eh_conversa(&self) -> bool {
        matches!(self.vista, Vista::Conversa(_))
    }

    /// A aba ainda sem conteúdo (o editor, o diff... entram depois).
    fn vazia(id: String, caminho: String) -> Aba {
        Aba { id, caminho, diff: None, vista: Vista::Aviso(String::new()), texto_salvo: String::new(), versao: None, previa: false, provisoria: false, sujo: false, conflito: false, tamanho: 0, ir_para: None, grupo: 0, editado: None, guardado: false, recuperado: false, mudou: None, _sub: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TipoEdicao {
    Arquivo,
    Pasta,
    Renomear,
}

/// O que o Colar da árvore faz: move os recortados, copia os arquivos da área de transferência ou cria a imagem dela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColarNaArvore {
    Mover,
    Copiar,
    Imagem,
}

/// Nome sendo digitado na árvore: arquivo ou pasta novos dentro de `dir`, ou o nome novo de `caminho`.
struct Edicao {
    tipo: TipoEdicao,
    dir: String,
    caminho: Option<String>,
    campo: Entity<InputState>,
    ocupado: bool,
    _sub: Subscription,
}

/// A busca rápida (Ctrl+P).
struct Busca {
    campo: Entity<InputState>,
    sel: usize,
    _sub: Subscription,
}

/// O que roda se a pergunta for confirmada.
type AcaoConfirmada = Rc<dyn Fn(&mut Ide, &mut Context<Ide>)>;

/// Pergunta antes de algo que não dá para desfazer daqui.
struct Confirmacao {
    titulo: String,
    texto: String,
    botao: String,
    acao: AcaoConfirmada,
    /// Um segundo botão entre o Cancelar e o principal ("Manter os dois" no nome repetido).
    outra: Option<(String, AcaoConfirmada)>,
    /// A caixa "Não perguntar de novo" (marcada ou não) e o que confirmar com ela marcada faz.
    nao_perguntar: Option<(bool, AcaoConfirmada)>,
    /// O botão principal não leva a cor de perigo (mover, substituir não apagam de vez).
    neutro: bool,
}

/// Manda a menção (@arquivo#L1-5) para uma sessão; `false` se não havia.
pub type AoMencionar = Rc<dyn Fn(String, &mut Window, &mut App) -> bool>;

/// Uma ação do menu de arquivos, já com a IDE e a janela à mão.
type AcaoNaIde = Box<dyn Fn(&mut Ide, &mut Window, &mut Context<Ide>)>;

pub struct Ide {
    pub raiz: PathBuf,
    pub nome: String,
    pub caminho_curto: String,
    painel: Painel,
    abertas: HashSet<String>,
    listas: HashMap<String, Vec<Entrada>>,
    /// As abas de todos os grupos, na ordem da barra (cada uma sabe o seu grupo; `grupos.rs`).
    abas: Vec<Aba>,
    /// A aba ativa de cada grupo (o id), quantos grupos há (1 ou 2: o editor dividido) e o grupo em foco (onde abre o
    /// arquivo pedido pela árvore, pelo Ctrl+P...).
    ativas: [Option<String>; MAX_GRUPOS],
    grupos: usize,
    grupo_foco: usize,
    /// Arrastando uma aba: qual (o id) e onde ela cai se soltar agora.
    arrasto: Option<(String, usize)>,
    /// Arrastando itens da árvore (`arvore_arrasto.rs`): onde eles cairiam e a pasta fechada que abre se o mouse parar.
    arrasto_arvore: arvore_arrasto::Estado,
    alvo: Option<Alvo>,
    foco: FocusHandle,
    /// Arquivo para abrir no próximo desenho (o editor precisa da janela para nascer).
    pendente: Option<(String, Option<(u32, u32)>)>,
    /// A quebra de linha aplicada nos editores abertos (segue as preferências).
    quebra: Option<bool>,
    /// O projeto em foco (subpasta da sala e o nome dele): a árvore, as alterações e a busca ficam nela.
    foco_proj: Option<(String, String)>,
    /// O git da pasta (None: não é repositório ou ainda não leu).
    git: Option<git::Status>,
    git_lido: bool,
    ignorados: HashSet<String>,
    historico: Option<(Vec<git::Branch>, Vec<git::Commit>)>,
    branches_abertos: bool,
    commit_aberto: Option<(String, Vec<Mudanca>)>,
    /// Itens selecionados na árvore (Ctrl+clique e Shift+clique juntam vários) e a ordem em que aparecem.
    selecao: HashSet<String>,
    ancora: Option<String>,
    ordem: Vec<String>,
    edicao: Option<Edicao>,
    /// O Ctrl+D em andamento (as ocorrências já com cursor) e a seleção em coluna com o botão do meio
    /// (`comandos_editor.rs`).
    ocorrencias: Option<comandos_editor::Ocorrencias>,
    /// A busca no arquivo (Ctrl+F, Ctrl+H).
    localizar: Option<localizar::Localizar>,
    coluna: Option<comandos_editor::Coluna>,
    recortados: Option<Vec<String>>,
    busca: Option<Busca>,
    arquivos: Option<Vec<String>>,
    modo_diff: DiffMode,
    menu: Option<Menu>,
    confirmacao: Option<Confirmacao>,
    /// Aviso curto no canto (texto, é erro, até quando).
    nota: Option<(String, bool, Instant)>,
    /// Manda a menção (@arquivo#L1-5) para o terminal interativo de uma sessão deste projeto; `false` se não havia.
    pub ao_mencionar: Option<AoMencionar>,
    /// O git está sendo relido (não começa outra leitura) e pediram outra leitura enquanto isso (roda ao acabar).
    lendo_git: bool,
    reler_git_depois: bool,
    /// O painel do git (a aba Alterações; `git_painel.rs`).
    gp: git_painel::PainelGit,
    /// A aba Git (`git_aba.rs`).
    ga: git_aba::EstadoGit,
    /// O GitHub (a aba e o que fica no painel do git; `github_aba`).
    gh: github_aba::EstadoGitHub,
    /// Abas que mudaram no disco sem nada digitado aqui: recarregam no próximo desenho (precisa da janela).
    pendente_recarga: Vec<String>,
    /// As tarefas do projeto (a aba Tarefas).
    pub tarefas: Entity<crate::tarefas::vista::VistaTarefas>,
    _subs_tarefas: Vec<gpui::Subscription>,
    /// As abas guardadas deste projeto (`lembrar.rs`): reabrem ao abrir a sala e são gravadas quando mudam.
    lembrar: lembrar::Lembrar,
    /// O painel Buscar (criado na primeira vez que abre: os campos precisam da janela).
    procura: Option<buscar::Procura>,
    /// Onde fica o texto não salvo guardado (`nao_salvos.rs`).
    guarda: nao_salvos::Guarda,
    /// Respondeu "Não salvar" ao fechar a janela: nada mais é guardado.
    nao_guardar: bool,
    /// A rolagem da barra de abas de cada grupo e a aba até onde ela rolou por último (rola só quando a ativa muda).
    rolagem_abas: [gpui::ScrollHandle; MAX_GRUPOS],
    /// A rolagem do painel do lado (a árvore), com a barra à vista.
    pub(crate) rolagem_lado: gpui::ScrollHandle,
    /// O arquivo aberto por um link, a mostrar na árvore: rola até ele quando a linha dele aparecer (as pastas até ele
    /// carregam depois), como o "revelar" do VS Code.
    revelar: Option<String>,
    /// A posição da linha de `revelar` no último desenho da árvore.
    revelar_em: std::cell::Cell<Option<usize>>,
    rolada: [Option<String>; MAX_GRUPOS],
    largura_abas: [f32; MAX_GRUPOS],
    /// A largura do grupo da esquerda (fração da área), com o editor dividido.
    proporcao: f32,
    /// A largura do painel da esquerda (`lado.rs`; a mesma em todos os projetos, guardada pela principal), o arrasto da
    /// borda dele, onde o botão desceu nela e quem guarda a largura nova.
    largura_lado: f32,
    pegada_lado: Option<lado::Pegada>,
    x_apertou_lado: f32,
    pub ao_mudar_largura: Option<lado::AoMudarLargura>,
    /// As conversas pedidas pela principal antes de as abas guardadas voltarem (o agente, a conversa e onde entra;
    /// `conversa_aba.rs`), o que as abas delas pedem à principal (fechou, ir para o painel, vir para cá) e quem cria a
    /// conversa de uma aba guardada que volta.
    conversas_pendentes: Vec<conversa_aba::Pendente>,
    pub ao_conversa: Option<AoConversa>,
    pub nova_conversa: Option<NovaConversa>,
    /// O painel de baixo está aberto (é ele que recebe a aba da conversa arrastada; fechado, a faixa "Painel de
    /// baixo" aparece).
    pub painel_aberto: bool,
    /// Arrastando a aba da conversa, o mouse está sobre a faixa "Painel de baixo".
    alvo_embaixo: bool,
    /// As últimas abas fechadas, para "Reabrir aba fechada" (`fechadas.rs`; a última no fim) e o arquivo reaberto,
    /// que entra no desenho seguinte (o editor precisa da janela).
    fechadas: Vec<Fechada>,
    reabrir_pendente: Option<Fechada>,
    /// O que está rodando mudou (`execucoes.rs`): redesenha.
    _sub_execucoes: Subscription,
    /// A aba ativa de cada grupo no último desenho (a que saiu é salva sozinha, se pedido) e se o aviso de a janela
    /// perder o foco já está ligado (`salvar_sozinho.rs`).
    ativas_antes: [Option<String>; MAX_GRUPOS],
    ativacao_ligada: bool,
    /// As últimas operações da árvore, para o Ctrl+Z nela (`desfazer_arvore.rs`).
    feitos: Vec<desfazer_arvore::Feito>,
    /// A lista do histórico local aberta e a versão restaurada que entra no editor no próximo desenho
    /// (`historico_local.rs`).
    historico_aberto: Option<historico_local::Aberto>,
    restaurar_pendente: Option<(usize, String)>,
    /// Os trechos (do disco e preparados) de cada arquivo com a aba de diferença aberta e se a lista está aberta
    /// (`git_trechos_ui.rs`).
    trechos: HashMap<String, (crate::ide::git_trechos::Diferencas, crate::ide::git_trechos::Diferencas)>,
    trechos_abertos: bool,
}

fn pai(c: &str) -> String {
    c.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default()
}

fn nome_de(c: &str) -> String {
    c.rsplit('/').next().unwrap_or(c).to_string()
}

fn eh_markdown(c: &str) -> bool {
    let l = c.to_lowercase();
    [".md", ".markdown", ".mdx", ".mdown"].iter().any(|e| l.ends_with(e))
}

fn eh_imagem(c: &str) -> bool {
    let l = c.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp", ".ico"].iter().any(|e| l.ends_with(e))
}

/// Está dentro da subpasta em foco ('' = tudo).
fn na_pasta(foco: &str, c: &str) -> bool {
    foco.is_empty() || c == foco || c.starts_with(&format!("{foco}/"))
}

fn quando(em: i64) -> String {
    let s = ((crate::escritorio::agora_ms() - em) / 1000).max(0);
    if s < 60 {
        tr!("agora").into()
    } else if s < 3600 {
        trf!("há {n} min", n = s / 60)
    } else if s < 86_400 {
        trf!("há {n} h", n = s / 3600)
    } else if s < 86_400 * 30 {
        trf!("há {n} d", n = s / 86_400)
    } else {
        let formato = if traducao::ingles() { "%b %-d, %Y" } else { "%d/%m/%Y" };
        chrono::DateTime::from_timestamp_millis(em).map(|d| d.with_timezone(&chrono::Local).format(formato).to_string()).unwrap_or_default()
    }
}

/// Busca aproximada (o `pontuar` do app original): as letras na ordem; pontua sequência, começo de palavra e nome.
pub fn pontuar(alvo: &str, q: &str) -> f64 {
    if q.is_empty() {
        return 1.;
    }
    let a: Vec<char> = alvo.to_lowercase().chars().collect();
    let nome_ini = a.iter().rposition(|c| *c == '/').map(|i| i + 1).unwrap_or(0);
    let (mut i, mut pontos, mut seguida) = (0usize, 0f64, 0f64);
    for ch in q.to_lowercase().chars() {
        if ch == ' ' {
            continue;
        }
        let Some(j) = (i..a.len()).find(|&k| a[k] == ch) else { return 0. };
        seguida = if j == i { seguida + 1. } else { 0. };
        let comeco = j == 0 || "/._-".contains(a[j - 1]);
        pontos += 1. + seguida * 2. + if comeco { 3. } else { 0. } + if j >= nome_ini { 1. } else { 0. };
        i = j + 1;
    }
    let nome: String = a[nome_ini..].iter().collect();
    if nome.contains(&q.to_lowercase()) {
        pontos += 10.;
    }
    pontos - a.len() as f64 * 0.01
}

/// A menção que o Claude Code entende (o mesmo formato da extensão do VS Code): @caminho#L12-20.
pub fn texto_da_mencao(caminho: &str, linhas: Option<(usize, usize)>) -> String {
    let c = if caminho.chars().any(char::is_whitespace) { format!("\"{caminho}\"") } else { caminho.to_string() };
    match linhas {
        None => format!("@{c}"),
        Some((a, b)) if a == b => format!("@{c}#L{a}"),
        Some((a, b)) => format!("@{c}#L{a}-{b}"),
    }
}

/// O patch com o arquivo inteiro de contexto (o componente de diff recolhe o que não mudou).
fn patch(caminho: &str, antes: &str, depois: &str) -> String {
    let a: Vec<&str> = antes.split_inclusive('\n').collect();
    let b: Vec<&str> = depois.split_inclusive('\n').collect();
    let diff = similar::TextDiff::from_slices(&a, &b);
    let (de, para) = (if a.is_empty() { "/dev/null".to_string() } else { format!("a/{caminho}") }, if b.is_empty() { "/dev/null".to_string() } else { format!("b/{caminho}") });
    let mut p = format!("diff --git a/{caminho} b/{caminho}\n");
    if a.is_empty() {
        p.push_str("new file mode 100644\n");
    } else if b.is_empty() {
        p.push_str("deleted file mode 100644\n");
    }
    p.push_str(&format!("--- {de}\n+++ {para}\n"));
    if !a.is_empty() || !b.is_empty() {
        p.push_str(&format!("@@ -{},{} +{},{} @@\n", usize::from(!a.is_empty()), a.len(), usize::from(!b.is_empty()), b.len()));
        for op in diff.ops() {
            for ch in diff.iter_changes(op) {
                p.push(match ch.tag() {
                    similar::ChangeTag::Equal => ' ',
                    similar::ChangeTag::Delete => '-',
                    similar::ChangeTag::Insert => '+',
                });
                p.push_str(ch.value());
                if !ch.value().ends_with('\n') {
                    p.push_str("\n\\ No newline at end of file\n");
                }
            }
        }
    }
    p
}

impl Ide {
    pub fn nova(raiz: PathBuf, nome: String, caminho_curto: String, cx: &mut Context<Self>) -> Self {
        // desenvolvimento: ESCRITORIO_RS_ARQUIVO abre um arquivo ao iniciar (para as fotos de comparação)
        let pendente = std::env::var("ESCRITORIO_RS_ARQUIVO").ok().map(|a| (a, None));
        let tarefas = cx.new(|cx| crate::tarefas::vista::VistaTarefas::nova(raiz.clone(), nome.clone(), cx));
        let subs_tarefas = vec![
            cx.subscribe(&tarefas, |ide: &mut Ide, _, ev: &crate::tarefas::vista::EventoTarefas, cx| match ev {
                crate::tarefas::vista::EventoTarefas::AbrirArquivo(arq) => {
                    ide.painel = Painel::Arquivos;
                    ide.abrir_caminho(&arq.to_string_lossy(), None, cx);
                }
            }),
            cx.observe(&tarefas, |_, _, cx| cx.notify()),
        ];
        let lembrar = lembrar::Lembrar::novo(&raiz);
        let mut ide = Ide {
            raiz,
            nome,
            caminho_curto,
            painel: Painel::Arquivos,
            abertas: HashSet::new(),
            listas: HashMap::new(),
            abas: Vec::new(),
            ativas: Default::default(),
            grupos: 1,
            grupo_foco: 0,
            arrasto: None,
            arrasto_arvore: Default::default(),
            alvo: None,
            foco: cx.focus_handle(),
            pendente,
            quebra: None,
            foco_proj: None,
            git: None,
            git_lido: false,
            ignorados: HashSet::new(),
            historico: None,
            branches_abertos: false,
            commit_aberto: None,
            selecao: HashSet::new(),
            ancora: None,
            ordem: Vec::new(),
            edicao: None,
            ocorrencias: None,
            localizar: None,
            coluna: None,
            recortados: None,
            busca: None,
            arquivos: None,
            modo_diff: DiffMode::Split,
            menu: None,
            confirmacao: None,
            nota: None,
            ao_mencionar: None,
            lendo_git: false,
            reler_git_depois: false,
            gp: Default::default(),
            ga: Default::default(),
            gh: Default::default(),
            pendente_recarga: Vec::new(),
            tarefas,
            _subs_tarefas: subs_tarefas,
            lembrar,
            procura: None,
            guarda: nao_salvos::Guarda::nova(),
            nao_guardar: false,
            rolagem_abas: Default::default(),
            rolagem_lado: Default::default(),
            revelar: None,
            revelar_em: Default::default(),
            rolada: Default::default(),
            largura_abas: Default::default(),
            proporcao: grupos::PROPORCAO_PADRAO,
            largura_lado: lado::LARGURA_PADRAO,
            pegada_lado: None,
            x_apertou_lado: 0.,
            ao_mudar_largura: None,
            conversas_pendentes: Vec::new(),
            ao_conversa: None,
            nova_conversa: None,
            painel_aberto: false,
            alvo_embaixo: false,
            fechadas: Vec::new(),
            reabrir_pendente: None,
            ativas_antes: Default::default(),
            ativacao_ligada: false,
            feitos: Vec::new(),
            historico_aberto: None,
            restaurar_pendente: None,
            trechos: HashMap::new(),
            trechos_abertos: true,
            _sub_execucoes: cx.observe_global::<super::execucoes::Execucoes>(|_, cx| cx.notify()),
        };
        ide.carregar_pasta("", cx);
        ide.lembrar_inicio(cx);
        ide.reler_git(cx);
        // o git e os arquivos abertos são relidos a cada 4 s (um agente pode estar mexendo neles)
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(RELER_MS)).await;
            if this.update(cx, |ide: &mut Ide, cx| ide.reler_git(cx)).is_err() {
                break;
            }
        })
        .detach();
        ide
    }

    // ------------------------------------------------------------ projeto em foco

    /// Põe a IDE na subpasta de um projeto (None: a sala inteira).
    pub fn focar(&mut self, foco: Option<(String, String)>) {
        let foco = foco.filter(|(p, _)| !p.is_empty() && relativo_seguro(p).is_some());
        if foco == self.foco_proj {
            return;
        }
        if let Some((pasta, _)) = &foco {
            let partes: Vec<&str> = pasta.split('/').collect();
            for i in 1..=partes.len() {
                self.abertas.insert(partes[..i].join("/"));
            }
            if let Some((lista, _)) = listar(&self.raiz, pasta) {
                self.listas.insert(pasta.clone(), lista);
            }
        }
        self.selecao.clear();
        self.foco_proj = foco;
    }

    pub fn foco_atual(&self) -> Option<&(String, String)> {
        self.foco_proj.as_ref()
    }

    fn pasta_foco(&self) -> String {
        self.foco_proj.as_ref().map(|(p, _)| p.clone()).unwrap_or_default()
    }

    // ------------------------------------------------------------ árvore e git

    fn carregar_pasta(&mut self, rel: &str, cx: &mut Context<Self>) {
        let Some((lista, _)) = listar(&self.raiz, rel) else {
            self.listas.insert(rel.to_string(), Vec::new());
            return;
        };
        // os ignorados pelo .gitignore aparecem esmaecidos (o git responde numa thread)
        let caminhos: Vec<String> = lista.iter().map(|e| e.caminho.clone()).collect();
        self.listas.insert(rel.to_string(), lista);
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let ign = cx.background_executor().spawn(async move { git::ignorados(&raiz, &caminhos) }).await;
            if !ign.is_empty() {
                let _ = this.update(cx, |ide: &mut Ide, cx| {
                    ide.ignorados.extend(ign);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn alternar_pasta(&mut self, rel: &str, cx: &mut Context<Self>) {
        if !self.abertas.remove(rel) {
            self.abertas.insert(rel.to_string());
            if !self.listas.contains_key(rel) {
                self.carregar_pasta(rel, cx);
            }
        }
    }

    /// As pastas que a árvore mostra: a raiz, as expandidas e a do projeto em foco.
    fn pastas_a_vista(&self) -> Vec<String> {
        let mut pastas: Vec<String> = std::iter::once(String::new()).chain(self.abertas.iter().cloned()).collect();
        if let Some((p, _)) = &self.foco_proj {
            pastas.push(p.clone());
        }
        pastas
    }

    /// Relê as pastas abertas (a raiz e as expandidas).
    pub fn recarregar(&mut self, cx: &mut Context<Self>) {
        for p in self.pastas_a_vista() {
            if p.is_empty() || self.listas.contains_key(&p) || self.abertas.contains(&p) {
                self.carregar_pasta(&p, cx);
            }
        }
    }

    fn mudancas(&self) -> HashMap<String, Mudanca> {
        self.git.as_ref().map(|g| g.mudancas.iter().map(|m| (m.caminho.clone(), m.clone())).collect()).unwrap_or_default()
    }

    /// Relê o git numa thread; se mudou (depois da primeira leitura), relê as pastas, o histórico e as abas.
    fn reler_git(&mut self, cx: &mut Context<Self>) {
        if self.lendo_git {
            // a leitura em andamento pode ser de antes de uma operação: outra ao acabar
            self.reler_git_depois = true;
            return;
        }
        self.lendo_git = true;
        let raiz = self.raiz.clone();
        // as versões no disco das abas de arquivo (para ver se um agente mexeu nelas)
        // (os modelos 3D ficam de fora: são grandes para ler inteiros a cada vez; o visor confere tamanho e data)
        let abas: Vec<String> = self.abas.iter().filter(|a| a.diff.is_none() && !matches!(a.vista, Vista::Modelo3d(_) | Vista::Conversa(_) | Vista::GitHub(_) | Vista::Git)).map(|a| a.caminho.clone()).collect();
        for a in &self.abas {
            if let Vista::Modelo3d(v) = &a.vista {
                v.update(cx, |v, cx| v.conferir_disco(cx));
            }
        }
        // as pastas à vista, para comparar com o disco: o status do git nem sempre muda quando um agente cria arquivos
        // (dentro de uma pasta já nova ou ignorada, ou fora de um repositório)
        let vistas: Vec<String> = self.pastas_a_vista().into_iter().filter(|p| self.listas.contains_key(p)).collect();
        cx.spawn(async move |this, cx| {
            let raiz2 = raiz.clone();
            let (st, versoes, listadas) = cx
                .background_executor()
                .spawn(async move {
                    let st = git::status(&raiz2);
                    let v: Vec<(String, Option<String>)> = abas.into_iter().map(|c| (c.clone(), escrita::versao_no_disco(&raiz2, &c))).collect();
                    let l: Vec<(String, Option<Vec<Entrada>>)> = vistas.into_iter().map(|p| {
                        let lista = listar(&raiz2, &p).map(|(l, _)| l);
                        (p, lista)
                    }).collect();
                    (st, v, l)
                })
                .await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                ide.lendo_git = false;
                let mudou_git = ide.git != st;
                let primeira = !ide.git_lido;
                ide.git_lido = true;
                // uma pasta à vista mudou no disco sem o git mudar: relê só ela
                if !mudou_git || primeira {
                    for (p, lista) in listadas {
                        if ide.listas.get(&p).is_some_and(|atual| *atual != lista.unwrap_or_default()) {
                            ide.carregar_pasta(&p, cx);
                        }
                    }
                }
                if mudou_git {
                    ide.git = st;
                    if !primeira {
                        ide.historico = None;
                        ide.arquivos = None;
                        ide.recarregar(cx);
                        if ide.painel == Painel::Historico {
                            ide.carregar_historico(cx);
                        }
                        // as abas de diff do disco são refeitas
                        let diffs: Vec<usize> = ide.abas.iter().enumerate().filter(|(_, a)| matches!(&a.diff, Some((None, _)))).map(|(i, _)| i).collect();
                        for i in diffs {
                            ide.preencher_diff(i, cx);
                        }
                        // a aba Git relê o grafo
                        ide.aba_git_ao_mudar(cx);
                    }
                }
                // arquivo mudou no disco: sem nada digitado aqui, acompanha; com mudança sem salvar, avisa
                let mut recarregar = Vec::new();
                for (c, v) in versoes {
                    for a in ide.abas.iter_mut().filter(|a| a.diff.is_none() && a.caminho == c) {
                        if v.is_some() && v != a.versao {
                            if a.sujo {
                                a.conflito = true;
                            } else if !recarregar.contains(&c) {
                                recarregar.push(c.clone());
                            }
                        }
                    }
                }
                if !recarregar.is_empty() {
                    ide.pendente_recarga = recarregar;
                }
                // o painel do git relê o resto (branches, merge parado, stashes) quando o status muda
                ide.depois_do_status(mudou_git, cx);
                if std::mem::take(&mut ide.reler_git_depois) {
                    ide.reler_git(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn carregar_historico(&mut self, cx: &mut Context<Self>) {
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let h = cx.background_executor().spawn(async move { git::historico(&raiz) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                ide.historico = Some(h);
                cx.notify();
            });
        })
        .detach();
    }

    fn alternar_commit(&mut self, sha: String, cx: &mut Context<Self>) {
        if self.commit_aberto.as_ref().is_some_and(|(s, _)| *s == sha) {
            self.commit_aberto = None;
            cx.notify();
            return;
        }
        let raiz = self.raiz.clone();
        cx.spawn(async move |this, cx| {
            let s2 = sha.clone();
            let f = cx.background_executor().spawn(async move { git::arquivos_do_commit(&raiz, &s2) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                match f {
                    Some(f) => ide.commit_aberto = Some((sha, f)),
                    None => ide.aviso(tr!("Não deu para ler o commit.").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Mostra a aba Tarefas (a visão de todos os projetos leva até aqui).
    pub fn mostrar_tarefas(&mut self, cx: &mut Context<Self>) {
        self.trocar_painel(Painel::Tarefas, cx);
    }

    /// Mostra a árvore de arquivos do projeto ("Abrir na IDE" do menu do projeto na barra lateral).
    pub fn mostrar_arquivos(&mut self, cx: &mut Context<Self>) {
        self.trocar_painel(Painel::Arquivos, cx);
    }

    /// Abre (ou mostra) a aba Git do projeto (o "Git" do menu do projeto na barra lateral).
    pub fn abrir_git(&mut self, cx: &mut Context<Self>) {
        self.abrir_aba_git(cx);
    }

    fn trocar_painel(&mut self, p: Painel, cx: &mut Context<Self>) {
        let abriu_alteracoes = p == Painel::Alteracoes && self.painel != p;
        self.painel = p;
        if abriu_alteracoes {
            self.incluir_todos_ao_abrir(cx);
        }
        if p == Painel::Historico && self.historico.is_none() {
            self.carregar_historico(cx);
        }
        self.depois_do_status(false, cx);
        cx.notify();
    }

    /// O botão de reler: as pastas, o git e as abas.
    fn recarregar_tudo(&mut self, cx: &mut Context<Self>) {
        self.listas.clear();
        self.recarregar(cx);
        self.git_lido = false;
        self.git = None;
        self.historico = None;
        self.arquivos = None;
        self.gp.info = None;
        self.gp.branches = None;
        self.reler_git(cx);
        if self.painel == Painel::Historico {
            self.carregar_historico(cx);
        }
    }

    // ------------------------------------------------------------ abas

    /// Abre um arquivo (e vai para a linha, se pedido). Usado também pelos caminhos clicados na conversa.
    pub fn abrir_caminho(&mut self, rel: &str, ir_para: Option<(u32, u32)>, cx: &mut Context<Self>) {
        // arquivo avulso, de fora da sala (um link do terminal ou da conversa): abre numa aba, sem mexer na árvore
        if nucleo::caminhos::e_absoluto(rel) {
            if crate::ide::resolver_aba(&self.raiz, rel).is_some() {
                self.pendente = Some((rel.to_string(), ir_para));
                cx.notify();
            }
            return;
        }
        let Some(rel) = relativo_seguro(rel) else { return };
        // abre as pastas até ele na árvore (selecionado, como o "revelar" do Zed)
        let partes: Vec<&str> = rel.split('/').collect();
        for i in 1..partes.len() {
            let d = partes[..i].join("/");
            if self.abertas.insert(d.clone()) {
                self.carregar_pasta(&d, cx);
            }
        }
        self.selecao = HashSet::from([rel.clone()]);
        self.ancora = Some(rel.clone());
        self.revelar = Some(rel.clone());
        if resolver_dentro(&self.raiz, &rel).is_some_and(|p| p.is_dir()) {
            self.abertas.insert(rel.clone());
            self.carregar_pasta(&rel, cx);
            self.painel = Painel::Arquivos;
        } else {
            self.pendente = Some((rel, ir_para));
        }
        cx.notify();
    }

    /// Abre um arquivo numa aba. `provisoria`: aberto com um clique (entra no lugar da aba provisória, se houver).
    fn abrir_arquivo(&mut self, rel: &str, ir_para: Option<(u32, u32)>, provisoria: bool, window: &mut Window, cx: &mut Context<Self>) {
        let id = format!("arquivo:{rel}");
        let destino = self.destino(&id, provisoria);
        if let Destino::Ativar(i) = destino {
            self.ativar_aberta(i, provisoria);
            if let (Some((l, c)), Vista::Editor(ed)) = (ir_para, &self.abas[i].vista) {
                ed.update(cx, |e, cx| e.set_cursor_position(gpui_kit::component::input::Position::new(l.saturating_sub(1), c.saturating_sub(1)), window, cx));
            }
            return;
        }
        let mut aba = Aba::vazia(id, rel.to_string());
        aba.tamanho = crate::ide::resolver_aba(&self.raiz, rel).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0);
        aba.ir_para = ir_para;
        aba.provisoria = provisoria;
        self.encher_arquivo(&mut aba, window, cx);
        self.colocar_aba(aba, destino, cx);
    }

    /// Onde abrir a aba `id` (a provisória com mudança sem salvar não é reaproveitada).
    fn destino(&self, id: &str, provisoria: bool) -> Destino {
        // só a provisória do grupo em foco é reaproveitada (cada grupo tem a sua, como no VS Code)
        let g = self.grupo_foco;
        // aberto nos dois grupos: o do grupo em foco
        if let Some(i) = self.abas.iter().position(|a| a.id == id && a.grupo == g) {
            return Destino::Ativar(i);
        }
        provisoria::destino(self.abas.iter().map(|a| (a.id.as_str(), a.provisoria && !a.sujo && a.grupo == g)), id, provisoria)
    }

    /// Mostra a aba que já estava aberta; um pedido fixo (clique duplo) a fixa.
    fn ativar_aberta(&mut self, i: usize, provisoria: bool) {
        self.ativar_indice(i);
        let a = &mut self.abas[i];
        a.provisoria = provisoria::continua_provisoria(a.provisoria, provisoria);
    }

    /// Põe a aba nova no fim ou no lugar da provisória (que fecha como no "×": o editor e o servidor de linguagem
    /// dela se soltam).
    fn colocar_aba(&mut self, aba: Aba, destino: Destino, cx: &mut Context<Self>) {
        match destino {
            Destino::Trocar(i) if i < self.abas.len() => {
                let mut aba = aba;
                aba.grupo = self.abas[i].grupo;
                // a antiga sai daqui (o editor e o servidor de linguagem dela se soltam)
                drop(std::mem::replace(&mut self.abas[i], aba));
                self.ativar_indice(i);
            }
            _ => self.empurrar_aba(aba),
        }
        cx.notify();
    }

    /// Fixa a aba (clique duplo nela): o próximo clique na árvore não a reaproveita mais.
    fn fixar_aba(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(a) = self.abas.get_mut(i) {
            a.provisoria = false;
        }
        cx.notify();
    }

    /// Põe a aba no fim do grupo em foco.
    fn empurrar_aba(&mut self, mut aba: Aba) {
        // no máximo 14 abas: sai a mais antiga que não tem mudança sem salvar (a da conversa fica)
        if self.abas.len() >= MAX_ABAS
            && let Some(i) = self.abas.iter().position(|a| !a.sujo && !a.eh_conversa()) {
                self.tirar_aba(i);
            }
        aba.grupo = self.grupo_foco.min(self.grupos - 1);
        self.abas.push(aba);
        self.ativar_indice(self.abas.len() - 1);
    }

    // ------------------------------------------------------------ grupos do editor e arrastar abas

    /// A aba ativa do grupo em foco (o índice na lista de abas).
    fn ativa(&self) -> Option<usize> {
        self.ativa_do(self.grupo_foco)
    }

    /// A aba ativa do grupo `g` (sem a marcada, a primeira dele).
    fn ativa_do(&self, g: usize) -> Option<usize> {
        let id = self.ativas.get(g).and_then(|a| a.as_deref());
        id.and_then(|id| self.abas.iter().position(|a| a.grupo == g && a.id == id)).or_else(|| self.abas.iter().position(|a| a.grupo == g))
    }

    /// Ativa a aba `i` e põe o foco no grupo dela.
    fn ativar_indice(&mut self, i: usize) {
        if let Some(a) = self.abas.get(i) {
            self.grupo_foco = a.grupo;
            self.ativas[a.grupo] = Some(a.id.clone());
        }
    }

    /// Tira a aba da lista: se era a ativa do grupo, a vizinha (a da direita; na ponta, a da esquerda) fica no lugar;
    /// se era a última do grupo, o grupo fecha.
    fn tirar_aba(&mut self, i: usize) -> Option<Aba> {
        if i >= self.abas.len() {
            return None;
        }
        let g = self.abas[i].grupo;
        self.trocar_ativa_ao_sair(i);
        let a = self.abas.remove(i);
        self.fechar_grupo_vazio(g);
        Some(a)
    }

    /// A aba `i` vai sair do grupo dela: se era a ativa, passa para a vizinha.
    fn trocar_ativa_ao_sair(&mut self, i: usize) {
        let g = self.abas[i].grupo;
        if self.ativa_do(g) == Some(i) {
            let viz = grupos::seguinte(&self.abas, i).or_else(|| grupos::anterior(&self.abas, i));
            self.ativas[g] = viz.map(|j| self.abas[j].id.clone());
        }
    }

    /// O grupo `g` ficou sem abas: fecha (com o editor dividido); o outro fica com o lugar todo e o foco.
    fn fechar_grupo_vazio(&mut self, g: usize) {
        let antes = self.grupos;
        self.grupos = grupos::fechar_se_vazio(&mut self.abas, self.grupos, g);
        if self.grupos < antes {
            for x in g..MAX_GRUPOS - 1 {
                self.ativas[x] = self.ativas[x + 1].take();
            }
            for x in self.grupos..MAX_GRUPOS {
                self.ativas[x] = None;
            }
            self.grupo_foco = grupos::renumerar(self.grupo_foco, g).min(self.grupos - 1);
        }
    }

    /// Clique num grupo: o próximo arquivo aberto vai para ele.
    fn focar_grupo(&mut self, g: usize, cx: &mut Context<Self>) {
        if g < self.grupos && self.grupo_foco != g {
            self.grupo_foco = g;
            cx.notify();
        }
    }

    /// Divide o editor (Ctrl+\ ou o botão na barra das abas), como o "Dividir à direita" do VS Code: o arquivo ativo
    /// abre também no outro grupo (o mesmo texto nos dois; `espelho.rs`), criado à direita se ainda não houver. O diff,
    /// o modelo 3D e o aviso não se copiam: vão para o grupo novo (sozinhos no grupo, ele abre vazio).
    fn dividir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ativa = self.ativa();
        let destino = if self.grupos < MAX_GRUPOS { self.grupos } else { 1 - self.grupo_foco.min(1) };
        if let Some(i) = ativa
            && self.duplicar(i, destino, window, cx) {
                cx.notify();
                return;
            }
        if self.grupos >= MAX_GRUPOS {
            self.nota(tr!("O editor já está dividido.").into());
            cx.notify();
            return;
        }
        let novo = self.grupos;
        let no_grupo = self.abas.iter().filter(|a| a.grupo == self.grupo_foco).count();
        match ativa {
            Some(i) if no_grupo > 1 => self.mover_aba(i, Alvo { grupo: novo, antes: None }, cx),
            _ => {
                self.grupos += 1;
                self.proporcao = grupos::PROPORCAO_PADRAO;
                self.ativas[novo] = None;
                self.grupo_foco = novo;
            }
        }
        cx.notify();
    }

    /// Abre a aba `i` também no grupo `g` (`g == grupos`: um grupo novo à direita); se ela já está lá, só a mostra.
    /// `false` se não dá para copiar (diff, modelo 3D, aviso).
    fn duplicar(&mut self, i: usize, g: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if g > self.grupos || g >= MAX_GRUPOS || self.abas.get(i).is_none_or(|a| a.grupo == g) {
            return false;
        }
        let id = self.abas[i].id.clone();
        if let Some(j) = self.abas.iter().position(|a| a.id == id && a.grupo == g) {
            self.ativar_indice(j);
            return true;
        }
        let Some(nova) = self.criar_gemea(i, g, window, cx) else { return false };
        if g == self.grupos {
            self.grupos += 1;
            self.proporcao = grupos::PROPORCAO_PADRAO;
            self.ativas[g] = None;
        }
        // no fim do grupo
        let pos = self.abas.iter().rposition(|a| a.grupo == g).map(|p| p + 1).unwrap_or(self.abas.len());
        self.abas.insert(pos, nova);
        self.ativar_indice(pos);
        true
    }

    /// Puxando a divisória entre os grupos: `x` desde o começo da área dos grupos, de `largura` px.
    fn puxar_divisoria(&mut self, x: f32, largura: f32, cx: &mut Context<Self>) {
        let p = grupos::proporcao(x, largura);
        if (p - self.proporcao).abs() > f32::EPSILON {
            self.proporcao = p;
            cx.notify();
        }
    }

    /// Duplo clique na divisória: metade a metade de novo.
    fn igualar_grupos(&mut self, cx: &mut Context<Self>) {
        self.proporcao = grupos::PROPORCAO_PADRAO;
        cx.notify();
    }

    /// Fecha o grupo vazio (o botão no lugar do editor).
    fn fechar_grupo(&mut self, g: usize, cx: &mut Context<Self>) {
        self.fechar_grupo_vazio(g);
        cx.notify();
    }

    /// Leva a aba `de` para o alvo (outra posição na barra ou o outro grupo; `alvo.grupo == grupos` é um grupo novo à
    /// direita). Arrastar fixa a aba provisória, como no VS Code.
    fn mover_aba(&mut self, de: usize, alvo: Alvo, cx: &mut Context<Self>) {
        if de >= self.abas.len() || alvo.grupo > self.grupos || alvo.grupo >= MAX_GRUPOS {
            return;
        }
        self.abas[de].provisoria = false;
        if grupos::sem_efeito(&self.abas, de, alvo) {
            self.ativar_indice(de);
            cx.notify();
            return;
        }
        if alvo.grupo == self.grupos {
            self.grupos += 1;
            self.proporcao = grupos::PROPORCAO_PADRAO;
            self.ativas[alvo.grupo] = None;
        }
        let origem = self.abas[de].grupo;
        if origem != alvo.grupo {
            self.trocar_ativa_ao_sair(de);
        }
        let novo = grupos::mover(&mut self.abas, de, alvo);
        self.ativar_indice(novo);
        if origem != alvo.grupo {
            self.fechar_grupo_vazio(origem);
        }
        cx.notify();
    }

    /// Onde a aba arrastada cairia (o desenho mostra o marcador).
    fn definir_alvo(&mut self, alvo: Option<Alvo>, cx: &mut Context<Self>) {
        if self.alvo != alvo {
            self.alvo = alvo;
            cx.notify();
        }
    }

    /// Soltou a aba arrastada: vai para o último alvo marcado.
    /// Com Ctrl (ou Alt) para o outro grupo, copia (o mesmo arquivo nos dois) em vez de levar.
    fn soltar_aba(&mut self, a: &ArrastoAba, window: &mut Window, cx: &mut Context<Self>) {
        self.arrasto = None;
        let alvo = self.alvo.take();
        // a sessão vinda do painel de baixo ou da janela solta: vira uma aba ali
        if a.de_fora() {
            if let Some(alvo) = alvo {
                self.receber_de_fora(&a.id, alvo, cx);
            }
            cx.notify();
            return;
        }
        let de = self.abas.iter().position(|x| x.id == a.id && x.grupo == a.grupo);
        if let (Some(alvo), Some(de)) = (alvo, de) {
            let m = window.modifiers();
            let outro = alvo.grupo != self.abas[de].grupo;
            if outro && (m.control || m.alt) && self.duplicar(de, alvo.grupo, window, cx) {
                cx.notify();
                return;
            }
            // levar para o grupo onde o mesmo arquivo já está aberto: fica a de lá
            if outro && self.abas.iter().any(|x| x.id == a.id && x.grupo == alvo.grupo) {
                self.tirar_aba(de);
                let g = alvo.grupo.min(self.grupos - 1);
                if let Some(j) = self.abas.iter().position(|x| x.id == a.id && x.grupo == g) {
                    self.ativar_indice(j);
                }
                cx.notify();
                return;
            }
            self.mover_aba(de, alvo, cx);
        }
        cx.notify();
    }

    /// Lê o arquivo para a aba (texto no editor, imagem ou o aviso).
    fn encher_arquivo(&mut self, aba: &mut Aba, window: &mut Window, cx: &mut Context<Self>) {
        let rel = aba.caminho.clone();
        if eh_imagem(&rel)
            && let Some(p) = crate::ide::resolver_aba(&self.raiz, &rel) {
                aba.vista = Vista::Imagem(p);
                return;
            }
        if modelo3d::formato(&rel).is_some()
            && let Some(p) = crate::ide::resolver_aba(&self.raiz, &rel)
        {
            aba.vista = Vista::Modelo3d(cx.new(|cx| super::visor3d::Visor3d::novo(p, cx)));
            return;
        }
        match ler(&self.raiz, &rel) {
            Some(Conteudo::Texto(t)) => self.criar_editor(aba, t, true, window, cx),
            Some(Conteudo::Grande(n)) => aba.vista = Vista::Aviso(trf!("Arquivo grande demais para mostrar ({tamanho}).", tamanho = tamanho(n))),
            Some(Conteudo::Binario(n)) => aba.vista = Vista::Aviso(trf!("Arquivo binário ({tamanho}).", tamanho = tamanho(n))),
            None => aba.vista = Vista::Aviso(tr!("Não foi possível abrir o arquivo.").into()),
        }
    }

    /// O editor de texto da aba, com `t` (o texto do disco). `lsp`: liga ao servidor de linguagem (a cópia do mesmo
    /// arquivo no outro grupo fica sem; `espelho.rs`).
    fn criar_editor(&mut self, aba: &mut Aba, t: String, lsp: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rel = aba.caminho.clone();
        let lang = linguagem(&rel);
        let texto = t.clone();
        let quebra = crate::preferencias::Preferencias::global(cx).quebra_de_linha;
        let ed = cx.new(|cx| EditorState::new(window, cx).language(lang).line_number(true).folding(true).soft_wrap(quebra).indent_guides(true).searchable(false).default_value(texto));
        if let Some((l, c)) = aba.ir_para.take() {
            ed.update(cx, |e, cx| e.set_cursor_position(gpui_kit::component::input::Position::new(l.saturating_sub(1), c.saturating_sub(1)), window, cx));
        }
        aba._sub = Some(cx.subscribe_in(&ed, window, move |this: &mut Ide, ed, ev: &InputEvent, window, cx| {
            if let InputEvent::Change = ev {
                let valor = ed.read(cx).value();
                // a aba deste editor (pelo editor: o id muda ao renomear o arquivo)
                for a in this.abas.iter_mut().filter(|a| matches!(&a.vista, Vista::Editor(e) if e.entity_id() == ed.entity_id())) {
                    a.sujo = valor.as_ref() != a.texto_salvo.as_str();
                    // editar fixa a aba provisória (como no VS Code)
                    a.provisoria &= !a.sujo;
                    // o texto não salvo é guardado depois de uma pausa (`nao_salvos.rs`)
                    a.editado = Some(Instant::now());
                    // e o salvar sozinho espera a pausa a partir daqui (`salvar_sozinho.rs`)
                    a.mudou = Some(Instant::now());
                }
                // o mesmo arquivo aberto no outro grupo acompanha
                this.espelhar(ed.entity_id(), window, cx);
                cx.notify();
            } else if let InputEvent::Blur = ev {
                // saiu do editor: no modo "ao sair do editor", salva
                let id = this.abas.iter().find(|a| matches!(&a.vista, Vista::Editor(e) if e.entity_id() == ed.entity_id())).map(|a| a.id.clone());
                if let Some(id) = id {
                    this.salvar_sozinho_ao_sair(&id, cx);
                }
            }
        }));
        // o servidor de linguagem do arquivo, se houver (diagnósticos, autocompletar, definição…)
        if lsp {
            lsp::ligar(&self.raiz, &rel, &ed, &t, cx.entity().downgrade(), window, cx);
        }
        aba.versao = Some(escrita::versao_de(t.as_bytes()));
        aba.texto_salvo = t;
        aba.previa = eh_markdown(&rel) && aba.previa;
        aba.vista = Vista::Editor(ed);
    }

    /// O arquivo mudou no disco e a aba não tinha nada digitado: acompanha.
    fn recarregar_aba(&mut self, caminho: &str, window: &mut Window, cx: &mut Context<Self>) {
        // todas as abas do arquivo (ele pode estar aberto nos dois grupos)
        let todas: Vec<usize> = self.abas.iter().enumerate().filter(|(_, a)| a.diff.is_none() && a.caminho == caminho).map(|(i, _)| i).collect();
        for i in todas {
            self.recarregar_uma(i, caminho, window, cx);
        }
        // ficou com o do disco: o texto não salvo guardado não vale mais
        self.esquecer_nao_salvo(caminho);
    }

    fn recarregar_uma(&mut self, i: usize, caminho: &str, window: &mut Window, cx: &mut Context<Self>) {
        match ler(&self.raiz, caminho) {
            Some(Conteudo::Texto(t)) => {
                // o histórico local guarda o que chegou pelo disco (um agente, o git…) e o que havia antes
                let antes = self.abas[i].texto_salvo.clone();
                if antes != t && matches!(self.abas[i].vista, Vista::Editor(_)) {
                    self.guardar_versao(caminho, &t, crate::ide::historico_local::Origem::Disco, Some(antes.as_str()).filter(|a| !a.is_empty()), cx);
                }
                let a = &mut self.abas[i];
                if let Vista::Editor(ed) = &a.vista {
                    let pos = ed.read(cx).cursor_position();
                    let t2 = t.clone();
                    ed.update(cx, |e, cx| {
                        e.set_value(t2, window, cx);
                        e.set_cursor_position(pos, window, cx);
                    });
                }
                a.versao = Some(escrita::versao_de(t.as_bytes()));
                a.tamanho = t.len() as u64;
                a.texto_salvo = t;
                a.sujo = false;
                a.conflito = false;
                a.recuperado = false;
            }
            _ => {
                let mut a = std::mem::replace(&mut self.abas[i], Aba::vazia(String::new(), String::new()));
                self.encher_arquivo(&mut a, window, cx);
                self.abas[i] = a;
            }
        }
    }

    /// Abre o diff de uma mudança: sem `ref`, o último commit x o disco; com `ref`, o pai do commit x ele.
    /// `provisoria`: aberto com um clique (como os arquivos, reaproveita a aba provisória).
    fn abrir_diff(&mut self, m: &Mudanca, r: Option<String>, provisoria: bool, cx: &mut Context<Self>) {
        let id = format!("diff:{}:{}", r.as_deref().unwrap_or(""), m.caminho);
        let destino = self.destino(&id, provisoria);
        if let Destino::Ativar(i) = destino {
            self.ativar_aberta(i, provisoria);
            cx.notify();
            return;
        }
        let mut aba = Aba::vazia(id, m.caminho.clone());
        aba.diff = Some((r, m.orig.clone()));
        aba.vista = Vista::Aviso("…".into());
        aba.provisoria = provisoria;
        self.colocar_aba(aba, destino, cx);
        if let Some(i) = self.ativa() {
            self.preencher_diff(i, cx);
        }
        cx.notify();
    }

    fn preencher_diff(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(a) = self.abas.get(i) else { return };
        let Some((r, orig)) = a.diff.clone() else { return };
        let (raiz, caminho, id, modo) = (self.raiz.clone(), a.caminho.clone(), a.id.clone(), self.modo_diff);
        // o diff do disco: os trechos para incluir no commit um a um (`git_trechos_ui.rs`)
        if r.is_none() {
            self.carregar_trechos(&caminho, cx);
        }
        cx.spawn(async move |this, cx| {
            let c2 = caminho.clone();
            let lados = cx.background_executor().spawn(async move { git::lados(&raiz, &c2, orig.as_deref(), r.as_deref()) }).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                let Some(a) = ide.abas.iter_mut().find(|a| a.id == id) else { return };
                a.vista = match lados {
                    Some(git::Lados::Texto { antes, depois, rotulo_antes, rotulo_depois }) => {
                        let file = DiffFile::parse(&patch(&caminho, &antes, &depois)).ok().and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)));
                        match file {
                            Some(f) => {
                                let f = f.with_language(linguagem(&caminho));
                                let st = cx.new(|cx| DiffState::new([f], cx).with_mode(modo).with_context_lines(Some(3)).with_min_collapsed_lines(8));
                                Vista::Diff(st, rotulo_antes, rotulo_depois)
                            }
                            None => Vista::Aviso(tr!("Não deu para mostrar a diferença.").into()),
                        }
                    }
                    Some(git::Lados::Grande) => Vista::Aviso(tr!("Arquivo grande demais para comparar.").into()),
                    Some(git::Lados::Binario) => Vista::Aviso(tr!("Arquivo binário: não dá para mostrar a diferença.").into()),
                    None => Vista::Aviso(tr!("Não deu para ler as versões do arquivo.").into()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn trocar_modo_diff(&mut self, cx: &mut Context<Self>) {
        self.modo_diff = if self.modo_diff == DiffMode::Split { DiffMode::Unified } else { DiffMode::Split };
        let modo = self.modo_diff;
        for a in &self.abas {
            if let Vista::Diff(st, _, _) = &a.vista {
                st.update(cx, |s, cx| s.set_mode(modo, cx));
            }
        }
        cx.notify();
    }

    fn fechar_aba(&mut self, i: usize, sem_perguntar: bool, x: f32, y: f32, cx: &mut Context<Self>) {
        if i >= self.abas.len() {
            return;
        }
        // a da conversa fecha a conversa (a sessão continua), como o "×" do painel
        if self.abas[i].eh_conversa() {
            self.fechar_conversa(i, cx);
            return;
        }
        // a do GitHub (e a de um log) e a do Git só saem: não são arquivo para reabrir
        if matches!(self.abas[i].vista, Vista::GitHub(_) | Vista::Git) {
            self.tirar_aba(i);
            cx.notify();
            return;
        }
        // o mesmo arquivo continua aberto no outro grupo (com o texto): fecha sem perguntar, como no VS Code
        let gemea = self.abas[i].diff.is_none() && self.abas.iter().enumerate().any(|(j, b)| j != i && b.diff.is_none() && b.caminho == self.abas[i].caminho);
        if self.abas[i].sujo && !sem_perguntar && !gemea {
            // Salvar e fechar, Fechar sem salvar (menu junto da aba)
            let (id, g) = (self.abas[i].id.clone(), self.abas[i].grupo);
            let titulo = nome_de(&self.abas[i].caminho);
            let (id1, id2) = (id.clone(), id);
            let fraca = cx.entity().downgrade();
            let f2 = fraca.clone();
            self.menu = Some(Menu::novo(
                x,
                y,
                vec![
                    ItemMenu::novo(tr!("Salvar e fechar"), move |_, cx| {
                        let _ = fraca.update(cx, |ide: &mut Ide, cx| {
                            if let Some(i) = ide.abas.iter().position(|a| a.id == id1 && a.grupo == g) {
                                ide.salvar_aba(i, false, cx);
                                if !ide.abas.get(i).is_some_and(|a| a.sujo) {
                                    ide.fechar_aba(i, true, 0., 0., cx);
                                }
                            }
                        });
                    })
                    .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::Salvar)),
                    ItemMenu::novo(tr!("Fechar sem salvar"), move |_, cx| {
                        let _ = f2.update(cx, |ide: &mut Ide, cx| {
                            if let Some(i) = ide.abas.iter().position(|a| a.id == id2 && a.grupo == g) {
                                ide.fechar_aba(i, true, 0., 0., cx);
                            }
                        });
                    })
                    .dica(Some(trf!("O que foi digitado em {titulo} se perde", titulo))),
                ],
            ));
            cx.notify();
            return;
        }
        let caminho = self.abas[i].diff.is_none().then(|| self.abas[i].caminho.clone());
        // fica para "Reabrir aba fechada" (Ctrl+Shift+T)
        let fechada = Fechada::da_aba(&self.abas, i);
        self.guardar_fechada(fechada);
        self.tirar_aba(i);
        // fechou (sem salvar) a última aba do arquivo: o texto não salvo guardado sai junto
        if let Some(c) = caminho
            && !self.abas.iter().any(|a| a.diff.is_none() && a.caminho == c) {
                self.esquecer_nao_salvo(&c);
            }
        cx.notify();
    }

    /// Grava a aba no disco. `forcar`: por cima de uma versão do disco que mudou desde que abriu.
    fn salvar_aba(&mut self, i: usize, forcar: bool, cx: &mut Context<Self>) {
        let Some(a) = self.abas.get_mut(i) else { return };
        let Vista::Editor(ed) = &a.vista else { return };
        // salvar (até sem mudança) fixa a aba provisória
        a.provisoria = false;
        if !a.sujo && !forcar {
            cx.notify();
            return;
        }
        let ed = ed.clone();
        let texto = ed.read(cx).value().to_string();
        // o arquivo sumiu do disco (o texto não salvo voltou sem ele): salvar cria de novo
        let mut forcar = forcar;
        if !nucleo::caminhos::e_absoluto(&a.caminho) && resolver_dentro(&self.raiz, &a.caminho).is_none_or(|p| !p.is_file()) && escrita::criar(&self.raiz, &a.caminho, false).is_ok() {
            forcar = true;
        }
        let antes = a.texto_salvo.clone();
        match escrita::salvar(&self.raiz, &a.caminho, &texto, a.versao.as_deref(), forcar) {
            Ok(Salvar::Ok { versao }) => {
                lsp::salvo(&ed, cx);
                let caminho = a.caminho.clone();
                // o histórico local (`historico_local.rs`): a versão salva (e, na primeira, a de antes)
                self.guardar_versao(&caminho, &texto, crate::ide::historico_local::Origem::Salvo, Some(antes.as_str()).filter(|a| !a.is_empty()), cx);
                // o mesmo arquivo aberto no outro grupo fica salvo junto
                for a in self.abas.iter_mut().filter(|a| a.diff.is_none() && a.caminho == caminho) {
                    a.versao = Some(versao.clone());
                    a.texto_salvo = texto.clone();
                    a.tamanho = a.texto_salvo.len() as u64;
                    a.sujo = false;
                    a.conflito = false;
                    a.recuperado = false;
                    a.mudou = None;
                }
                self.esquecer_nao_salvo(&caminho);
                self.reler_git(cx);
            }
            Ok(Salvar::Mudou) => a.conflito = true,
            Err(e) => {
                let nome = nome_de(&a.caminho);
                self.aviso(trf!("Não salvou {nome}: {e}", nome, e));
            }
        }
        cx.notify();
    }

    /// Desiste das mudanças desta aba e fica com o arquivo como está no disco.
    fn descartar(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.abas.get(i).map(|a| a.caminho.clone()) else { return };
        self.recarregar_aba(&c, window, cx);
        cx.notify();
    }

    // ------------------------------------------------------------ mexer nos arquivos (árvore)

    /// A pasta onde criar ou colar: a do item (ou ele, se for pasta), senão a de cima (a do projeto em foco).
    fn pasta_de(&self, c: Option<&str>) -> String {
        match c {
            None => self.pasta_foco(),
            Some(c) => {
                if resolver_dentro(&self.raiz, c).is_some_and(|p| p.is_dir()) {
                    c.to_string()
                } else {
                    pai(c)
                }
            }
        }
    }

    fn iniciar_edicao(&mut self, tipo: TipoEdicao, dir: String, caminho: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if !dir.is_empty() && self.abertas.insert(dir.clone()) {
            self.carregar_pasta(&dir, cx);
        }
        let valor = caminho.as_ref().map(|c| nome_de(c)).unwrap_or_default();
        let campo = cx.new(|cx| {
            let mut c = InputState::new(window, cx).placeholder(match tipo {
                TipoEdicao::Arquivo => tr!("nome do arquivo"),
                TipoEdicao::Pasta => tr!("nome da pasta"),
                TipoEdicao::Renomear => "",
            });
            c.set_value(valor, window, cx);
            c.focus(window, cx);
            c.select_all(window, cx);
            c
        });
        let sub = cx.subscribe_in(&campo, window, |this: &mut Ide, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.confirmar_edicao(window, cx),
            InputEvent::Blur => {
                // sair do campo confirma (como no Zed)
                if this.edicao.as_ref().is_some_and(|e| !e.ocupado) {
                    this.confirmar_edicao(window, cx);
                }
            }
            _ => {}
        });
        self.menu = None;
        self.edicao = Some(Edicao { tipo, dir, caminho, campo, ocupado: false, _sub: sub });
        cx.notify();
    }

    fn confirmar_edicao(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.edicao.as_mut() else { return };
        if e.ocupado {
            return;
        }
        let nome = e.campo.read(cx).value().trim().to_string();
        let (tipo, dir, caminho) = (e.tipo, e.dir.clone(), e.caminho.clone());
        if nome.is_empty() || (tipo == TipoEdicao::Renomear && caminho.as_deref().map(nome_de).as_deref() == Some(nome.as_str())) {
            self.edicao = None;
            window.focus(&self.foco, cx);
            cx.notify();
            return;
        }
        e.ocupado = true;
        let alvo = if dir.is_empty() { nome.clone() } else { format!("{dir}/{nome}") };
        let r = match tipo {
            TipoEdicao::Arquivo => escrita::criar(&self.raiz, &alvo, false),
            TipoEdicao::Pasta => escrita::criar(&self.raiz, &alvo, true),
            TipoEdicao::Renomear => escrita::renomear(&self.raiz, caminho.as_deref().unwrap_or(""), &alvo),
        };
        match r {
            Ok(novo) => {
                self.edicao = None;
                // o foco volta para a árvore (F2, Delete e as setas continuam valendo)
                window.focus(&self.foco, cx);
                // o Ctrl+Z na árvore desfaz (`desfazer_arvore.rs`)
                match (tipo, caminho) {
                    (TipoEdicao::Renomear, Some(de)) => {
                        self.depois_de_mover(&[(de.clone(), novo.clone())], cx);
                        self.lembrar_feito(desfazer_arvore::Feito::Movidos(vec![(de, novo.clone())]));
                    }
                    (TipoEdicao::Renomear, None) => {}
                    _ => self.lembrar_feito(desfazer_arvore::Feito::Criados(vec![novo.clone()])),
                }
                self.carregar_pasta(&pai(&novo), cx);
                self.selecao = HashSet::from([novo.clone()]);
                self.ancora = Some(novo.clone());
                self.arquivos = None;
                if tipo == TipoEdicao::Arquivo {
                    // o arquivo novo abre fixo (vai ser escrito)
                    self.abrir_arquivo(&novo, None, false, window, cx);
                }
                self.reler_git(cx);
            }
            Err(m) => {
                if let Some(e) = self.edicao.as_mut() {
                    e.ocupado = false;
                }
                self.aviso(m);
            }
        }
        cx.notify();
    }

    /// Depois de renomear ou mover: as abas, a seleção e as pastas abertas seguem o caminho novo.
    fn depois_de_mover(&mut self, pares: &[(String, String)], cx: &mut Context<Self>) {
        let troca = |c: &str| -> Option<String> {
            for (de, para) in pares {
                if c == de {
                    return Some(para.clone());
                }
                if let Some(r) = c.strip_prefix(&format!("{de}/")) {
                    return Some(format!("{para}/{r}"));
                }
            }
            None
        };
        let mut movidos = Vec::new();
        for a in &mut self.abas {
            if let Some(n) = troca(&a.caminho) {
                if a.diff.is_none() {
                    a.id = format!("arquivo:{n}");
                    movidos.push((a.caminho.clone(), n.clone()));
                    // a imagem guarda o caminho do disco: lê de novo no lugar novo (o editor fica como está, com o
                    // texto não salvo)
                    if matches!(a.vista, Vista::Imagem(_)) && !self.pendente_recarga.contains(&n) {
                        self.pendente_recarga.push(n.clone());
                    }
                }
                a.caminho = n;
            }
        }
        // o texto não salvo guardado acompanha o arquivo
        for (de, para) in movidos {
            self.mover_nao_salvo(&de, &para);
        }
        // e o histórico local (o arquivo; uma pasta movida leva o dos arquivos abertos dela)
        for (de, para) in pares {
            self.mover_historico(de, para);
        }
        for id in self.ativas.iter_mut().flatten() {
            if let Some(n) = id.strip_prefix("arquivo:").and_then(troca) {
                *id = format!("arquivo:{n}");
            }
        }
        self.abertas = self.abertas.iter().map(|c| troca(c).unwrap_or_else(|| c.clone())).collect();
        self.selecao = self.selecao.iter().map(|c| troca(c).unwrap_or_else(|| c.clone())).collect();
        if let Some(r) = &mut self.recortados {
            for c in r.iter_mut() {
                if let Some(n) = troca(c) {
                    *c = n;
                }
            }
        }
        // as listas das pastas que mudaram de lugar são lidas de novo no lugar novo (as abertas continuam abertas)
        self.listas.retain(|k, _| troca(k).is_none());
        let reabrir: Vec<String> = self.abertas.iter().filter(|c| pares.iter().any(|(_, p)| *c == p || c.starts_with(&format!("{p}/")))).cloned().collect();
        for d in reabrir {
            self.carregar_pasta(&d, cx);
        }
        let antigos: HashSet<String> = pares.iter().map(|(de, _)| pai(de)).collect();
        for d in antigos {
            self.carregar_pasta(&d, cx);
        }
    }

    fn apagar_itens(&mut self, caminhos: Vec<String>, cx: &mut Context<Self>) {
        if caminhos.is_empty() {
            return;
        }
        let nome = if caminhos.len() == 1 { nome_de(&caminhos[0]) } else { trf!("{n} itens", n = caminhos.len()) };
        self.menu = None;
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Mandar {nome} para a lixeira?", nome),
            texto: tr!("Dá para recuperar pela lixeira do sistema (no gerenciador de arquivos).").into(),
            botao: tr!("Mandar para a lixeira").into(),
            acao: Rc::new(move |ide, cx| ide.apagar_de_vez(caminhos.clone(), cx)),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    fn apagar_de_vez(&mut self, caminhos: Vec<String>, cx: &mut Context<Self>) {
        let foram = match escrita::para_lixeira(&self.raiz, &caminhos) {
            Ok(f) => f,
            Err(e) => {
                self.aviso(e);
                return;
            }
        };
        self.esquecer_itens(&foram, cx);
        self.lembrar_feito(desfazer_arvore::Feito::Lixeira(foram.clone()));
        self.nota(if foram.len() == 1 { trf!("{nome} foi para a lixeira.", nome = nome_de(&foram[0])) } else { trf!("{n} itens foram para a lixeira.", n = foram.len()) });
        self.reler_git(cx);
    }

    /// Itens que saíram da sala (lixeira, substituídos): as abas deles sem mudança fecham; a seleção, as pastas abertas
    /// e os recortados os esquecem.
    fn esquecer_itens(&mut self, foram: &[String], cx: &mut Context<Self>) {
        let foi = |x: &str| foram.iter().any(|d| x == d || x.starts_with(&format!("{d}/")));
        let fechar: Vec<usize> = self.abas.iter().enumerate().filter(|(_, a)| a.diff.is_none() && foi(&a.caminho) && !a.sujo).map(|(i, _)| i).rev().collect();
        for i in fechar {
            self.fechar_aba(i, true, 0., 0., cx);
        }
        self.selecao.retain(|x| !foi(x));
        self.abertas.retain(|x| !foi(x));
        self.listas.retain(|k, _| !foi(k));
        if let Some(r) = &mut self.recortados {
            r.retain(|x| !foi(x));
        }
        self.arquivos = None;
        let pais: HashSet<String> = foram.iter().map(|c| pai(c)).collect();
        for d in pais {
            self.carregar_pasta(&d, cx);
        }
    }

    fn recortar(&mut self, caminhos: Vec<String>, cx: &mut Context<Self>) {
        if caminhos.is_empty() {
            return;
        }
        self.recortados = Some(caminhos);
        self.nota(trf!("Recortado: escolha a pasta e use Colar ({tecla}).", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::ArvoreColar)));
        cx.notify();
    }

    /// O que o Colar da árvore faria agora: mover os recortados; sem eles, o que a área de transferência tem (arquivos
    /// copiados no Explorador, ou um print). None: nada para colar.
    fn o_que_colar(&self, cx: &App) -> Option<ColarNaArvore> {
        if self.recortados.as_ref().is_some_and(|r| !r.is_empty()) {
            return Some(ColarNaArvore::Mover);
        }
        match terminal::colagem::o_que_colar(&cx.read_from_clipboard()?) {
            terminal::colagem::Colagem::Caminhos(_) => Some(ColarNaArvore::Copiar),
            terminal::colagem::Colagem::Imagem(_) => Some(ColarNaArvore::Imagem),
            _ => None,
        }
    }

    /// Colar em `dir`: move os itens recortados; sem recorte, copia os arquivos e pastas copiados (no Explorador, ou com
    /// Copiar arquivo) ou cria `image.png` com a imagem da área de transferência, como o VS Code. O texto não cola aqui.
    fn colar(&mut self, dir: String, cx: &mut Context<Self>) {
        if self.recortados.as_ref().is_some_and(|r| !r.is_empty()) {
            self.mover_recortados(dir, cx);
            return;
        }
        let mut novos = Vec::new();
        match cx.read_from_clipboard().map(|i| terminal::colagem::o_que_colar(&i)) {
            Some(terminal::colagem::Colagem::Caminhos(caminhos)) => {
                self.copiar_de_fora(caminhos.into_iter().collect(), dir, cx);
                return;
            }
            Some(terminal::colagem::Colagem::Imagem(img)) => {
                let criada = crate::colagem::para_gravar(&img).and_then(|(ext, bytes)| {
                    let nome = escrita::nome_livre_em(&self.raiz, &dir, &format!("image.{ext}"));
                    escrita::criar_com(&self.raiz, &if dir.is_empty() { nome } else { format!("{dir}/{nome}") }, &bytes)
                });
                match criada {
                    Ok(n) => novos.push(n),
                    Err(e) => self.aviso(trf!("Não colou a imagem: {e}", e)),
                }
            }
            _ => self.nota(tr!("Nada para colar: recorte itens, ou copie arquivos ou uma imagem.").into()),
        }
        self.mostrar_chegados(novos, dir, cx);
        cx.notify();
    }

    /// Copia arquivos e pastas de fora (os copiados no Explorador, ou os soltos na árvore) para dentro de `dir`, com
    /// um nome livre se o nome já existe lá; para no primeiro que falhar.
    fn copiar_de_fora(&mut self, caminhos: Vec<std::path::PathBuf>, dir: String, cx: &mut Context<Self>) {
        let mut novos = Vec::new();
        for p in caminhos {
            match escrita::copiar_para(&self.raiz, &p, &dir) {
                Ok(n) => novos.push(n),
                Err(e) => {
                    let nome = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string());
                    self.aviso(trf!("Não copiou {nome}: {e}", nome, e));
                    break;
                }
            }
        }
        self.mostrar_chegados(novos, dir, cx);
        cx.notify();
    }

    /// O que chegou em `dir` (colado ou solto) aparece: a pasta abre e os itens ficam selecionados.
    fn mostrar_chegados(&mut self, novos: Vec<String>, dir: String, cx: &mut Context<Self>) {
        if !novos.is_empty() {
            self.lembrar_feito(desfazer_arvore::Feito::Criados(novos.clone()));
            // a pasta abre para mostrar o que chegou, já selecionado
            if !dir.is_empty() {
                self.abertas.insert(dir.clone());
            }
            self.carregar_pasta(&dir, cx);
            self.selecao = novos.iter().cloned().collect();
            self.ancora = novos.first().cloned();
            self.arquivos = None;
            self.reler_git(cx);
        }
        cx.notify();
    }

    /// Move os itens recortados para dentro de `dir`.
    fn mover_recortados(&mut self, dir: String, cx: &mut Context<Self>) {
        let Some(itens) = self.recortados.clone() else { return };
        let mut pares = Vec::new();
        for de in itens {
            if pai(&de) == dir {
                continue;
            }
            if dir == de || dir.starts_with(&format!("{de}/")) {
                self.aviso(tr!("Não dá para mover uma pasta para dentro dela mesma.").into());
                break;
            }
            let para = if dir.is_empty() { nome_de(&de) } else { format!("{dir}/{}", nome_de(&de)) };
            match escrita::renomear(&self.raiz, &de, &para) {
                Ok(n) => pares.push((de, n)),
                Err(e) => {
                    self.aviso(e);
                    break;
                }
            }
        }
        self.recortados = None;
        if !pares.is_empty() {
            self.lembrar_feito(desfazer_arvore::Feito::Movidos(pares.clone()));
            self.depois_de_mover(&pares, cx);
            self.carregar_pasta(&dir, cx);
            self.selecao = pares.iter().map(|(_, p)| p.clone()).collect();
            self.reler_git(cx);
        }
        cx.notify();
    }

    fn copiar_caminhos(&mut self, caminhos: &[String], relativo: bool, cx: &mut Context<Self>) {
        let raiz = self.raiz.to_string_lossy().to_string();
        // os caminhos da sala vão com "/"; o absoluto sai com o separador do sistema
        let absoluto = |c: &str| self.raiz.join(c).to_string_lossy().replace('/', &nucleo::caminhos::SEP.to_string());
        let texto: Vec<String> = caminhos.iter().map(|c| if relativo { if c.is_empty() { ".".into() } else { c.clone() } } else if c.is_empty() { raiz.clone() } else { absoluto(c) }).collect();
        let texto = texto.join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(texto.clone()));
        self.nota(if caminhos.len() > 1 { trf!("{n} caminhos copiados.", n = caminhos.len()) } else { trf!("Caminho copiado: {texto}", texto) });
    }

    /// Copia o arquivo (para colar no Slack, no gerenciador de arquivos...): a lista de URIs no `wl-copy`; no Windows, o
    /// `CF_HDROP` como o Explorador de Arquivos põe. Sem isso, os caminhos vão como texto.
    #[cfg(windows)]
    fn copiar_arquivos(&mut self, caminhos: &[String], cx: &mut Context<Self>) {
        let lista: Vec<std::path::PathBuf> = caminhos.iter().filter_map(|c| resolver_dentro(&self.raiz, c)).collect();
        if lista.is_empty() {
            return;
        }
        // o prefixo \\?\ do canonicalize sai lá dentro (o Explorador não o aceita)
        if !terminal::area_de_transferencia::copiar_arquivos_para_o_clipboard(&lista) {
            self.copiar_caminhos(caminhos, false, cx);
            return;
        }
        let nome = nome_de(&caminhos[0]);
        self.nota(if caminhos.len() > 1 { trf!("{n} itens copiados: cole no Slack ou no gerenciador de arquivos.", n = caminhos.len()) } else { trf!("{nome} copiado: cole no Slack ou no gerenciador de arquivos.", nome) });
    }

    #[cfg(not(windows))]
    fn copiar_arquivos(&mut self, caminhos: &[String], cx: &mut Context<Self>) {
        let uris: Vec<String> = caminhos.iter().filter_map(|c| resolver_dentro(&self.raiz, c)).map(|p| format!("file://{}", p.to_string_lossy())).collect();
        if uris.is_empty() {
            return;
        }
        let ok = std::process::Command::new("wl-copy")
            .args(["--type", "text/uri-list"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .and_then(|mut f| {
                use std::io::Write;
                if let Some(mut e) = f.stdin.take() {
                    e.write_all(format!("{}\r\n", uris.join("\r\n")).as_bytes())?;
                }
                Ok(())
            })
            .is_ok();
        if !ok {
            self.copiar_caminhos(caminhos, false, cx);
            return;
        }
        let nome = nome_de(&caminhos[0]);
        self.nota(if caminhos.len() > 1 { trf!("{n} itens copiados: cole no Slack ou no gerenciador de arquivos.", n = caminhos.len()) } else { trf!("{nome} copiado: cole no Slack ou no gerenciador de arquivos.", nome) });
    }

    fn mencionar(&mut self, caminho: &str, linhas: Option<(usize, usize)>, window: &mut Window, cx: &mut Context<Self>) {
        let texto = format!("{} ", texto_da_mencao(caminho, linhas));
        // primeiro as sessões nas abas daqui (as à vista antes), depois as dos outros lugares (a principal)
        let mut daqui = self.conversas();
        daqui.sort_by_key(|(a, _)| !self.conversa_a_vista(a));
        if daqui.into_iter().any(|(_, c)| c.update(cx, |c, cx| c.colar(texto.clone(), cx))) {
            return;
        }
        let ok = self.ao_mencionar.clone().is_some_and(|f| f(texto, window, cx));
        if !ok {
            self.aviso(tr!("Nenhum terminal interativo aberto neste projeto: abra um com Nova sessão ou Continuar conversa.").into());
        }
    }

    /// Ctrl+>: o trecho selecionado (ou a linha do cursor) para o terminal.
    fn mencionar_selecao(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.ativa().and_then(|i| self.abas.get(i)) else {
            self.aviso(tr!("Abra um arquivo para mandar um trecho.").into());
            return;
        };
        let (Vista::Editor(ed), None) = (&a.vista, &a.diff) else {
            self.aviso(tr!("Abra um arquivo para mandar um trecho.").into());
            return;
        };
        let (caminho, linhas) = (a.caminho.clone(), linhas_selecionadas(ed, cx));
        self.mencionar(&caminho, Some(linhas), window, cx);
    }

    /// O botão da barra: a pasta (ou o projeto em foco) no editor escolhido nas Configurações.
    fn abrir_no_editor(&mut self, cx: &App) {
        use crate::editor_externo as ee;
        let p = crate::preferencias::Preferencias::global(cx);
        let (editor, livre) = (ee::Editor::escolhido(&p.editor), p.editor_comando.clone());
        let s = ee::Sistema::deste_computador();
        let nome = ee::rotulo(editor, &livre, &s);
        let Some(c) = ee::comando(editor, &livre, &s) else {
            self.aviso(tr!("Escreva o comando do editor nas Configurações, em Editor externo.").into());
            return;
        };
        let alvo = match &self.foco_proj {
            Some((p, _)) => self.raiz.join(p),
            None => self.raiz.clone(),
        };
        // sem o prefixo `\\?\` de um caminho canônico do Windows, que nem todo editor entende
        let alvo = alvo.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        let ok = sessoes::sem_janela(&mut std::process::Command::new(&c.programa)).args(&c.args).arg(&alvo).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok();
        if !ok {
            self.aviso(trf!("Não deu para abrir o {nome}. Escolha outro editor nas Configurações.", nome));
        }
    }

    /// "Abrir no Bambu Studio": só com ele instalado e com todos os itens sendo modelos que ele abre (3MF, STL, OBJ,
    /// STEP, AMF). Vários vão juntos, para a mesma mesa.
    pub(super) fn item_bambu_studio(&self, caminhos: &[String], cx: &mut Context<Self>) -> Option<ItemMenu> {
        if caminhos.is_empty() || !caminhos.iter().all(|c| crate::fatiador::e_modelo(c)) {
            return None;
        }
        let arquivos: Vec<PathBuf> = caminhos.iter().map(|c| resolver_dentro(&self.raiz, c).filter(|p| p.is_file())).collect::<Option<_>>()?;
        let programa = crate::fatiador::achar()?;
        let fraca = cx.entity().downgrade();
        Some(ItemMenu::novo(tr!("Abrir no Bambu Studio"), move |_, cx| {
            if !crate::fatiador::abrir(&programa, &arquivos) {
                let _ = fraca.update(cx, |ide: &mut Ide, cx| {
                    ide.aviso(tr!("Não deu para abrir o Bambu Studio.").into());
                    cx.notify();
                });
            }
        }))
    }

    /// No Windows: o Explorador de Arquivos com o item selecionado.
    #[cfg(windows)]
    fn mostrar_na_pasta(&mut self, caminho: &str) {
        use std::os::windows::process::CommandExt;
        let Some(p) = resolver_dentro(&self.raiz, caminho) else { return };
        // `/select,"C:\pasta com espaço\x"`: o Explorador quer as aspas só no caminho (um caminho do Windows não tem aspas)
        let p = p.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        let ok = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{p}\"")).spawn().is_ok();
        if !ok {
            terminal::links::abrir_no_sistema_em_fundo(std::path::Path::new(&p).parent().unwrap_or(std::path::Path::new(&p)).as_os_str().to_owned());
        }
    }

    #[cfg(not(windows))]
    fn mostrar_na_pasta(&mut self, caminho: &str) {
        let Some(p) = resolver_dentro(&self.raiz, caminho) else { return };
        let uri = format!("file://{}", p.to_string_lossy());
        // o gerenciador de arquivos com o item selecionado (ShowItems pelo D-Bus); sem ele, abre a pasta de cima
        let ok = std::process::Command::new("gdbus")
            .args(["call", "--session", "--dest", "org.freedesktop.FileManager1", "--object-path", "/org/freedesktop/FileManager1", "--method", "org.freedesktop.FileManager1.ShowItems", &format!("['{uri}']"), ""])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            terminal::links::abrir_no_sistema_em_fundo(p.parent().unwrap_or(&p).as_os_str().to_owned());
        }
    }

    // ------------------------------------------------------------ menus

    fn menu_arquivos(&mut self, caminhos: Vec<String>, x: f32, y: f32, na_arvore: bool, cx: &mut Context<Self>) {
        let um = caminhos.len() == 1;
        let fraca = cx.entity().downgrade();
        let acao = |f: AcaoNaIde| {
            let fraca = fraca.clone();
            move |w: &mut Window, cx: &mut App| {
                let _ = fraca.update(cx, |ide, cx| f(ide, w, cx));
            }
        };
        let mut itens = Vec::new();
        if na_arvore {
            let dir = self.pasta_de(if um { Some(caminhos[0].as_str()) } else { None });
            let (d1, d2, d3) = (dir.clone(), dir.clone(), dir.clone());
            let (c1, c2, c3) = (caminhos.clone(), caminhos.clone(), caminhos.clone());
            itens.push(ItemMenu::novo(tr!("Novo arquivo…"), acao(Box::new(move |ide, w, cx| ide.iniciar_edicao(TipoEdicao::Arquivo, d1.clone(), None, w, cx)))));
            itens.push(ItemMenu::novo(tr!("Nova pasta…"), acao(Box::new(move |ide, w, cx| ide.iniciar_edicao(TipoEdicao::Pasta, d2.clone(), None, w, cx)))));
            itens.push(ItemMenu::Sep);
            itens.push(
                ItemMenu::novo(tr!("Renomear…"), acao(Box::new(move |ide, w, cx| ide.iniciar_edicao(TipoEdicao::Renomear, pai(&c1[0]), Some(c1[0].clone()), w, cx))))
                    .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ArvoreRenomear))
                    .desativado(!um),
            );
            itens.push(ItemMenu::novo(tr!("Recortar"), acao(Box::new(move |ide, _, cx| ide.recortar(c2.clone(), cx)))).atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ArvoreRecortar)));
            let colar = self.o_que_colar(cx);
            let dica = colar.map(|c| match (c, dir.is_empty()) {
                (ColarNaArvore::Mover, true) => tr!("Move para a pasta do projeto").to_string(),
                (ColarNaArvore::Mover, false) => trf!("Move para {pasta}", pasta = dir),
                (ColarNaArvore::Copiar, true) => tr!("Copia os arquivos para a pasta do projeto").to_string(),
                (ColarNaArvore::Copiar, false) => trf!("Copia os arquivos para {pasta}", pasta = dir),
                (ColarNaArvore::Imagem, true) => tr!("Cria a imagem na pasta do projeto").to_string(),
                (ColarNaArvore::Imagem, false) => trf!("Cria a imagem em {pasta}", pasta = dir),
            });
            itens.push(
                ItemMenu::novo(tr!("Colar"), acao(Box::new(move |ide, _, cx| ide.colar(d3.clone(), cx))))
                    .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ArvoreColar))
                    .desativado(colar.is_none())
                    .dica(dica),
            );
            itens.push(ItemMenu::novo(tr!("Mandar para a lixeira"), acao(Box::new(move |ide, _, cx| ide.apagar_itens(c3.clone(), cx)))).atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ArvoreLixeira)));
            itens.push(ItemMenu::Sep);
        }
        let (c4, c5, c6) = (caminhos.clone(), caminhos.clone(), caminhos.clone());
        itens.push(ItemMenu::novo(if um { tr!("Copiar arquivo") } else { tr!("Copiar itens") }, acao(Box::new(move |ide, _, cx| ide.copiar_arquivos(&c4, cx)))).atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ArvoreCopiar)));
        itens.push(ItemMenu::novo(tr!("Copiar caminho"), acao(Box::new(move |ide, _, cx| ide.copiar_caminhos(&c5, false, cx)))).atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ArvoreCopiarCaminho)));
        itens.push(ItemMenu::novo(tr!("Copiar caminho relativo"), acao(Box::new(move |ide, _, cx| ide.copiar_caminhos(&c6, true, cx)))).atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ArvoreCopiarRelativo)));
        let bambu = self.item_bambu_studio(&caminhos, cx);
        if um {
            let (c7, c8) = (caminhos[0].clone(), caminhos[0].clone());
            itens.push(ItemMenu::Sep);
            itens.push(ItemMenu::novo(tr!("Mandar para o terminal"), acao(Box::new(move |ide, w, cx| ide.mencionar(&c7, None, w, cx)))));
            itens.push(ItemMenu::novo(tr!("Mostrar na pasta"), acao(Box::new(move |ide, _, _| ide.mostrar_na_pasta(&c8)))));
            itens.extend(bambu);
            itens.extend(self.itens_de_rodar(&caminhos[0], x, y, cx));
            // o histórico local (`historico_local.rs`), o histórico e o blame do arquivo (na aba Git)
            if resolver_dentro(&self.raiz, &caminhos[0]).is_some_and(|p| p.is_file()) {
                itens.push(ItemMenu::Sep);
                itens.push(self.item_historico_local(&caminhos[0], cx));
                itens.extend(self.itens_git_do_arquivo(&caminhos[0], cx));
            }
            itens.extend(self.item_github_arquivo(&caminhos[0], None, cx));
        } else if let Some(b) = bambu {
            itens.push(ItemMenu::Sep);
            itens.push(b);
        }
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// Botão direito no vazio da árvore: criar e colar na pasta de cima.
    fn menu_fundo(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let dir = self.pasta_foco();
        let fraca = cx.entity().downgrade();
        let (f1, f2, f3) = (fraca.clone(), fraca.clone(), fraca);
        let (d1, d2, d3) = (dir.clone(), dir.clone(), dir);
        let tem = self.o_que_colar(cx).is_some();
        self.menu = Some(Menu::novo(
            x,
            y,
            vec![
                ItemMenu::novo(tr!("Novo arquivo…"), move |w, cx| {
                    let _ = f1.update(cx, |ide: &mut Ide, cx| ide.iniciar_edicao(TipoEdicao::Arquivo, d1.clone(), None, w, cx));
                }),
                ItemMenu::novo(tr!("Nova pasta…"), move |w, cx| {
                    let _ = f2.update(cx, |ide: &mut Ide, cx| ide.iniciar_edicao(TipoEdicao::Pasta, d2.clone(), None, w, cx));
                }),
                ItemMenu::novo(tr!("Colar"), move |_, cx| {
                    let _ = f3.update(cx, |ide: &mut Ide, cx| ide.colar(d3.clone(), cx));
                })
                .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::ArvoreColar))
                .desativado(!tem),
            ],
        ));
        cx.notify();
    }

    /// Botão direito no editor: mandar o trecho, copiar a referência (arquivo:linhas) ou o texto.
    fn menu_editor(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(a) = self.ativa().and_then(|i| self.abas.get(i)) else { return };
        let (Vista::Editor(ed), None) = (&a.vista, &a.diff) else { return };
        let (ini, fim) = linhas_selecionadas(ed, cx);
        let referencia = if ini == fim { format!("{}:{ini}", a.caminho) } else { format!("{}:{ini}-{fim}", a.caminho) };
        let texto = ed.read(cx).selected_text().to_string();
        let caminho = a.caminho.clone();
        let a_caminho = a.caminho.clone();
        let fraca = cx.entity().downgrade();
        let (f1, f2) = (fraca.clone(), fraca);
        let r2 = referencia.clone();
        let github = self.item_github_arquivo(&caminho, Some((ini, fim)), cx);
        let mut itens = vec![
            ItemMenu::novo(tr!("Mandar para o terminal"), move |w, cx| {
                let _ = f1.update(cx, |ide: &mut Ide, cx| ide.mencionar(&caminho, Some((ini, fim)), w, cx));
            })
            .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::MencionarSelecao)),
            ItemMenu::novo(tr!("Copiar referência"), move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(r2.clone()));
                let _ = f2.update(cx, |ide: &mut Ide, cx| {
                    ide.nota(trf!("Copiado: {r2}", r2));
                    cx.notify();
                });
            })
            .dica(Some(referencia)),
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Copiar"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(texto.clone()))).atalho("Ctrl+C"),
        ];
        let rodar = self.itens_de_rodar(&a_caminho, x, y, cx);
        if !rodar.is_empty() {
            itens.push(ItemMenu::Sep);
            itens.extend(rodar);
        }
        if let Some(g) = github {
            itens.push(ItemMenu::Sep);
            itens.push(g);
        }
        // formatar e o histórico local (`salvar_sozinho.rs`, `historico_local.rs`)
        itens.push(ItemMenu::Sep);
        {
            let f = cx.entity().downgrade();
            itens.push(
                ItemMenu::novo(tr!("Formatar o arquivo"), move |w, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.formatar_documento(w, cx));
                })
                .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::FormatarDocumento))
                .desativado(!lsp::estrutura::formata(ed, cx)),
            );
            let f = cx.entity().downgrade();
            itens.push(
                ItemMenu::novo(tr!("Ir para um símbolo…"), move |w, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.simbolos_do_arquivo(w, cx));
                })
                .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::SimbolosDoArquivo)),
            );
        }
        itens.push(self.item_historico_local(&a_caminho, cx));
        // o autor das linhas, o histórico e o blame do arquivo (a aba Git)
        itens.extend(self.itens_git_do_editor(&a_caminho, cx));
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    // ------------------------------------------------------------ avisos

    /// Aviso neutro e curto (o `aviso` é para erros).
    fn nota(&mut self, texto: String) {
        self.nota = Some((texto, false, Instant::now() + Duration::from_millis(2_600)));
    }

    fn aviso(&mut self, texto: String) {
        self.nota = Some((texto, true, Instant::now() + Duration::from_millis(4_000)));
    }

    // ------------------------------------------------------------ busca rápida (Ctrl+P)

    fn abrir_busca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let campo = cx.new(|cx| {
            let c = InputState::new(window, cx).placeholder(tr!("Nome do arquivo… (\":\" vai para a linha, \"@\" para um símbolo)"));
            c.focus(window, cx);
            c
        });
        let sub = cx.subscribe_in(&campo, window, |this: &mut Ide, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                if let Some(b) = this.busca.as_mut() {
                    b.sel = 0;
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let q = this.busca.as_ref().map(|b| b.campo.read(cx).value().trim().to_string()).unwrap_or_default();
                // "@" (o Ctrl+Shift+O): um símbolo do arquivo aberto (`estrutura.rs`)
                if q.starts_with('@') {
                    let sel = this.busca.as_ref().map(|b| b.sel).unwrap_or(0);
                    if let Some(s) = this.simbolos_achados(&q, cx).get(sel).cloned() {
                        this.ir_ao_simbolo(&s, window, cx);
                    }
                    return;
                }
                // ":42" (o Ctrl+G): a linha no editor ativo
                if q.starts_with(':') {
                    if let Some((l, c)) = comandos_editor::linha_e_coluna(&q) {
                        this.busca = None;
                        let ed = this.ativa().and_then(|i| match &this.abas[i].vista {
                            Vista::Editor(ed) => Some(ed.clone()),
                            _ => None,
                        });
                        if let Some(ed) = ed {
                            this.levar_a_linha(&ed, l, c, window, cx);
                        }
                        cx.notify();
                    }
                    return;
                }
                let achados = this.achados(cx);
                let sel = this.busca.as_ref().map(|b| b.sel).unwrap_or(0);
                if let Some(f) = achados.get(sel).cloned() {
                    this.busca = None;
                    // "arquivo:42": abre na linha
                    this.abrir_arquivo(&f, linha_no_fim(&q), true, window, cx);
                    cx.notify();
                }
            }
            _ => {}
        });
        self.busca = Some(Busca { campo, sel: 0, _sub: sub });
        if self.arquivos.is_none() {
            let raiz = self.raiz.clone();
            cx.spawn(async move |this, cx| {
                let (f, _) = cx.background_executor().spawn(async move { git::arquivos(&raiz) }).await;
                let _ = this.update(cx, |ide: &mut Ide, cx| {
                    ide.arquivos = Some(f);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn achados(&self, cx: &App) -> Vec<String> {
        let (Some(b), Some(arq)) = (&self.busca, &self.arquivos) else { return Vec::new() };
        let q = b.campo.read(cx).value().trim().to_string();
        // ":42" vai para a linha (nenhum arquivo) e "@" lista os símbolos; "arquivo:42" procura o arquivo
        if q.starts_with(':') || q.starts_with('@') {
            return Vec::new();
        }
        let q = match q.rsplit_once(':') {
            Some((nome, n)) if comandos_editor::linha_e_coluna(n).is_some() => nome.to_string(),
            _ => q,
        };
        let foco = self.pasta_foco();
        let mut v: Vec<(&String, f64)> = arq.iter().filter(|f| na_pasta(&foco, f)).map(|f| (f, pontuar(f, &q))).filter(|(_, s)| *s > 0.).collect();
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        v.into_iter().take(60).map(|(f, _)| f.clone()).collect()
    }

    // ------------------------------------------------------------ teclas

    fn teclas(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        // o Esc do formulário e da caixa dos remotos do git (`git_extra.rs`)
        if self.teclas_git_extra(k, window, cx) {
            return;
        }
        if self.gp.pedido.is_some() {
            if k.key == "escape" {
                self.responder_pedido(false, cx);
                window.focus(&self.foco, cx);
            }
            return;
        }
        // Esc fecha o seletor de branch do painel do git
        if self.gp.seletor && k.key == "escape" && self.confirmacao.is_none() && self.menu.is_none() {
            self.alternar_seletor(window, cx);
            window.focus(&self.foco, cx);
            cx.stop_propagation();
            return;
        }
        if self.confirmacao.is_some() {
            if k.key == "escape" {
                self.confirmacao = None;
            } else if k.key == "enter" {
                self.responder_confirmacao(true, cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.menu.is_some() && k.key == "escape" {
            self.menu = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.edicao.is_some() && k.key == "escape" {
            self.edicao = None;
            window.focus(&self.foco, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // com o foco na árvore (a própria IDE, não o editor nem um campo): F2, Delete, Ctrl+X/V/C
        if self.painel == Painel::Arquivos && self.foco.is_focused(window)
            && self.teclas_arvore(e, window, cx) {
                return;
            }
        use crate::atalhos::{bate, Acao};
        if bate(cx, Acao::Salvar, k) {
            // com "Formatar ao salvar", formata antes (`salvar_sozinho.rs`)
            self.salvar_com_formatar(window, cx);
            cx.stop_propagation();
        } else if bate(cx, Acao::FecharAba, k) {
            // fecha a aba ativa do grupo em foco (a da conversa fecha a conversa; com mudança sem salvar, pergunta)
            if let Some(i) = self.ativa() {
                let p = window.mouse_position();
                self.fechar_aba(i, false, f32::from(p.x), f32::from(p.y), cx);
            }
            cx.stop_propagation();
        } else if bate(cx, Acao::BuscarArquivo, k) {
            self.abrir_busca(window, cx);
            cx.stop_propagation();
        } else if bate(cx, Acao::BuscarNosArquivos, k) {
            self.abrir_procura(true, window, cx);
            cx.stop_propagation();
        } else if bate(cx, Acao::MencionarSelecao, k) {
            self.mencionar_selecao(window, cx);
            cx.stop_propagation();
        } else if bate(cx, Acao::QuebraDeLinha, k) {
            crate::preferencias::Preferencias::mudar(cx, |p| p.quebra_de_linha = !p.quebra_de_linha);
            cx.stop_propagation();
        } else if bate(cx, Acao::RodarArquivo, k) {
            self.rodar_ativa(cx);
            cx.stop_propagation();
        } else if bate(cx, Acao::AbrirGit, k) {
            self.abrir_aba_git(cx);
            cx.stop_propagation();
        } else if bate(cx, Acao::AutorDasLinhas, k) {
            self.alternar_autor_das_linhas(cx);
            cx.stop_propagation();
        }
        cx.notify();
    }

    /// Ctrl+\ (antes do editor, que receberia o caractere): divide o editor. Ctrl+Tab e Ctrl+Shift+Tab (antes do
    /// terminal da aba da conversa, que mandaria um Tab): a aba seguinte e a anterior do grupo em foco.
    fn teclas_antes(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        // o menu aberto fecha com Esc mesmo com o teclado num terminal da IDE (a aba de uma conversa)
        if self.menu.is_some() && k.key == "escape" {
            self.menu = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // a lista do histórico local (antes do editor, que tem o foco e ficaria com o Esc e as setas): Esc fecha, ↑ ↓
        // andam, Enter compara
        if self.menu.is_none() && self.confirmacao.is_none() && let Some(h) = &self.historico_aberto {
            match k.key.as_str() {
                "escape" => {
                    self.fechar_historico_local(cx);
                    if let Some((ed, _)) = self.editor_ativo() {
                        ed.update(cx, |e, cx| e.focus(window, cx));
                    }
                }
                "down" => self.mover_historico_local(1, cx),
                "up" => self.mover_historico_local(-1, cx),
                "enter" => {
                    let (c, e) = (h.caminho.clone(), h.entradas.get(h.sel).cloned());
                    if let Some(e) = e {
                        self.comparar_versao(&c, &e, cx);
                    }
                }
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        use crate::atalhos::{bate, Acao};
        if bate(cx, Acao::DividirEditor, k) {
            self.dividir(window, cx);
            cx.stop_propagation();
        } else if bate(cx, Acao::ProximaAba, k) || bate(cx, Acao::AbaAnterior, k) {
            let frente = bate(cx, Acao::ProximaAba, k);
            if let Some(i) = self.ativa().and_then(|i| grupos::vizinha_em_volta(&self.abas, i, frente)) {
                self.ativar_aba(i, cx);
            }
            cx.stop_propagation();
        }
    }

    /// Teclas na árvore: F2 renomeia, Delete manda para a lixeira, Ctrl+X recorta, Ctrl+V cola, Ctrl+C copia.
    fn teclas_arvore(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.edicao.is_some() {
            return false;
        }
        use crate::atalhos::{bate, Acao};
        let k = &e.keystroke;
        let sel: Vec<String> = self.selecao.iter().cloned().collect();
        if bate(cx, Acao::ArvoreDesfazer, k) {
            self.desfazer_na_arvore(cx);
        } else if bate(cx, Acao::ArvoreRenomear, k) && sel.len() == 1 {
            self.iniciar_edicao(TipoEdicao::Renomear, pai(&sel[0]), Some(sel[0].clone()), window, cx);
        } else if bate(cx, Acao::ArvoreLixeira, k) && !sel.is_empty() {
            self.apagar_itens(sel, cx);
        } else if bate(cx, Acao::ArvoreRecortar, k) && !sel.is_empty() {
            self.recortar(sel, cx);
        } else if bate(cx, Acao::ArvoreColar, k) {
            let dir = self.pasta_de(sel.first().map(|s| s.as_str()).filter(|_| sel.len() == 1));
            self.colar(dir, cx);
        } else if bate(cx, Acao::ArvoreCopiarCaminho, k) && !sel.is_empty() {
            self.copiar_caminhos(&sel, false, cx);
        } else if bate(cx, Acao::ArvoreCopiarRelativo, k) && !sel.is_empty() {
            self.copiar_caminhos(&sel, true, cx);
        } else if bate(cx, Acao::ArvoreCopiar, k) && !sel.is_empty() {
            self.copiar_arquivos(&sel, cx);
        } else {
            return false;
        }
        cx.stop_propagation();
        cx.notify();
        true
    }

    // ------------------------------------------------------------ pequenas ações da vista

    /// Antes de cada desenho: o arquivo pedido (o editor precisa da janela), as abas que mudaram no disco, a quebra de
    /// linha das Configurações e o aviso vencido.
    fn antes_de_desenhar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // as abas guardadas deste projeto, no primeiro desenho
        self.lembrar_abas(window, cx);
        // a aba que deixou de ser a ativa e a janela que perde o foco (o salvar sozinho)
        self.conferir_saidas(window, cx);
        // a versão do histórico local restaurada num editor aberto; com a lista aberta, o foco na IDE (as teclas dela)
        self.restaurar_o_pendente(window, cx);
        if let Some(h) = self.historico_aberto.as_mut()
            && !std::mem::replace(&mut h.focado, true)
        {
            window.focus(&self.foco, cx);
        }
        // as conversas pedidas pela principal entram; a que passou a outro agente muda o id da aba
        self.sincronizar_conversas(cx);
        // os campos da aba GitHub e as abas de log que chegaram (precisam da janela)
        self.github_antes_de_desenhar(window, cx);
        // o arrasto acabou (soltou em outro lugar, no painel de baixo por exemplo): nada fica marcado
        if !cx.has_active_drag() && (self.arrasto.is_some() || self.alvo.is_some() || self.alvo_embaixo) {
            self.arrasto = None;
            self.alvo = None;
            self.alvo_embaixo = false;
        }
        if !cx.has_active_drag() {
            self.limpar_arrasto_arvore();
        }
        self.fim_do_arrasto_do_lado(cx);
        // o arquivo de "Reabrir aba fechada"
        self.reabrir_o_pendente(window, cx);
        // a aba Git (os campos, a primeira leitura) e o autor das linhas no editor
        self.preparar_aba_git(window, cx);
        if let Some((p, ir)) = self.pendente.take() {
            self.painel = Painel::Arquivos;
            // links do terminal, F12, tarefas: abrem como o clique na árvore (na aba provisória)
            self.abrir_arquivo(&p, ir, true, window, cx);
        }
        for c in std::mem::take(&mut self.pendente_recarga) {
            self.recarregar_aba(&c, window, cx);
        }
        // a barra de abas rola até a aba que ficou ativa (muitas abas: o resto rola com a roda do mouse)
        for g in 0..self.grupos {
            let ativa = self.ativa_do(g);
            let id = ativa.map(|i| self.abas[i].id.clone());
            // a barra mudou de largura (a divisória, a janela): a ativa volta a aparecer
            let largura = f32::from(self.rolagem_abas[g].bounds().size.width);
            let mudou = (largura - self.largura_abas[g]).abs() > 0.5;
            self.largura_abas[g] = largura;
            if (mudou || grupos::rolar_ate(id.as_deref(), self.rolada[g].as_deref()))
                && let Some(p) = ativa.and_then(|i| grupos::posicao_no_grupo(&self.abas, i)) {
                    self.rolagem_abas[g].scroll_to_item(p);
                }
            self.rolada[g] = id;
        }
        let quebra = crate::preferencias::Preferencias::global(cx).quebra_de_linha;
        if self.quebra != Some(quebra) {
            self.quebra = Some(quebra);
            for a in &self.abas {
                if let Vista::Editor(ed) = &a.vista {
                    ed.update(cx, |e, cx| e.set_soft_wrap(quebra, window, cx));
                }
            }
        }
        if self.nota.as_ref().is_some_and(|(_, _, ate)| Instant::now() >= *ate) {
            self.nota = None;
        }
        if let Some((_, _, ate)) = &self.nota {
            // o aviso some sozinho
            let falta = ate.saturating_duration_since(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(falta + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_: &mut Ide, cx| cx.notify());
            })
            .detach();
        }
    }

    fn nota_ativa(&self) -> Option<(String, bool)> {
        self.nota.as_ref().filter(|(_, _, ate)| Instant::now() < *ate).map(|(t, e, _)| (t.clone(), *e))
    }

    fn fechar_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    fn ativar_aba(&mut self, i: usize, cx: &mut Context<Self>) {
        self.ativar_indice(i);
        // a da conversa leva o teclado para o terminal (ou a caixa) dela
        if let Some(Vista::Conversa(c)) = self.abas.get(i).map(|a| &a.vista) {
            c.update(cx, |c, cx| c.pedir_foco(cx));
        }
        cx.notify();
    }

    fn alternar_previa(&mut self, cx: &mut Context<Self>) {
        if let Some(a) = self.ativa().and_then(|i| self.abas.get_mut(i)) {
            a.previa = !a.previa;
        }
        cx.notify();
    }

    fn alternar_branches(&mut self, cx: &mut Context<Self>) {
        self.branches_abertos = !self.branches_abertos;
        cx.notify();
    }

    fn fechar_busca(&mut self, cx: &mut Context<Self>) {
        self.busca = None;
        cx.notify();
    }

    fn mover_busca(&mut self, passo: isize, cx: &mut Context<Self>) {
        let q = self.busca.as_ref().map(|b| b.campo.read(cx).value().trim().to_string()).unwrap_or_default();
        let n = if q.starts_with('@') { self.simbolos_achados(&q, cx).len() } else { self.achados(cx).len() };
        if let Some(b) = self.busca.as_mut() {
            b.sel = (b.sel as isize + passo).clamp(0, n.saturating_sub(1) as isize) as usize;
        }
        cx.notify();
    }

    fn escolher_busca(&mut self, f: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.busca = None;
        self.abrir_arquivo(f, None, true, window, cx);
        cx.notify();
    }

    fn responder_confirmacao(&mut self, sim: bool, cx: &mut Context<Self>) {
        if let Some(c) = self.confirmacao.take()
            && sim {
                // "Não perguntar de novo" marcada: vale a partir desta resposta
                if let Some((true, f)) = &c.nao_perguntar {
                    f(self, cx);
                }
                (c.acao)(self, cx);
            }
        cx.notify();
    }

    /// O segundo botão da pergunta ("Manter os dois").
    fn responder_outra(&mut self, cx: &mut Context<Self>) {
        if let Some((_, f)) = self.confirmacao.take().and_then(|c| c.outra) {
            f(self, cx);
        }
        cx.notify();
    }

    fn alternar_nao_perguntar(&mut self, cx: &mut Context<Self>) {
        if let Some((marcada, _)) = self.confirmacao.as_mut().and_then(|c| c.nao_perguntar.as_mut()) {
            *marcada = !*marcada;
        }
        cx.notify();
    }

    /// Clique num item da árvore: Ctrl junta ou tira da seleção; Shift seleciona o intervalo; sem nada, abre (um
    /// clique na aba provisória; o segundo do clique duplo a fixa).
    fn clique_item(&mut self, c: &str, tipo: Tipo, ev: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = ev.modifiers();
        let (ctrl, shift, duplo) = (m.control || m.platform, m.shift, ev.click_count() >= 2);
        window.focus(&self.foco, cx);
        if ctrl {
            if !self.selecao.remove(c) {
                self.selecao.insert(c.to_string());
            }
            self.ancora = Some(c.to_string());
        } else if shift && self.ancora.is_some() {
            let a = self.ancora.clone().unwrap_or_default();
            let (i, j) = (self.ordem.iter().position(|x| *x == a), self.ordem.iter().position(|x| x == c));
            if let (Some(i), Some(j)) = (i, j) {
                let (i, j) = (i.min(j), i.max(j));
                self.selecao = self.ordem[i..=j].iter().cloned().collect();
            }
        } else {
            self.selecao = HashSet::from([c.to_string()]);
            self.ancora = Some(c.to_string());
            match tipo {
                Tipo::Pasta => self.alternar_pasta(c, cx),
                Tipo::Arquivo => self.abrir_arquivo(c, None, !duplo, window, cx),
                Tipo::Link => {}
            }
        }
        cx.notify();
    }

    /// Botão direito num item: o menu vale para a seleção (se ele faz parte dela) ou só para ele.
    fn clique_direito_item(&mut self, c: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        if !self.selecao.contains(c) {
            self.selecao = HashSet::from([c.to_string()]);
            self.ancora = Some(c.to_string());
        }
        let mut sel: Vec<String> = self.selecao.iter().cloned().collect();
        sel.sort();
        self.menu_arquivos(sel, x, y, true, cx);
    }

    // ------------------------------------------------------------ barra de status (no rodapé da janela)

    /// Itens da barra de status: o caminho, o cursor, as linhas, o tipo e se falta salvar.
    pub fn status(&self, cx: &App) -> Option<Status> {
        // a aba da conversa não tem arquivo: a barra de status fica sem nada da IDE
        let a = self.ativa().and_then(|i| self.abas.get(i)).filter(|a| !a.eh_conversa() && !matches!(a.vista, Vista::Git))?;
        let nome = a.caminho.clone();
        let (linhas, cursor) = match (&a.vista, &a.diff) {
            (Vista::Editor(e), None) => {
                let st = e.read(cx);
                let pos = st.cursor_position();
                (st.value().split('\n').count(), Some(format!("{}:{}", pos.line + 1, pos.character + 1)))
            }
            _ => (0, None),
        };
        let info = match (&a.vista, &a.diff) {
            (Vista::Diff(_, ra, rd), _) => format!("{ra} → {rd} · {}", nome_da_linguagem(linguagem(&a.caminho))),
            (Vista::Editor(_), None) => format!("{} · {}", nome_da_linguagem(linguagem(&a.caminho)), tamanho(a.tamanho)),
            (Vista::Modelo3d(v), _) => v.read(cx).resumo().map(|r| format!("{r} · {}", tamanho(a.tamanho))).unwrap_or_else(|| tamanho(a.tamanho)),
            _ => tamanho(a.tamanho),
        };
        let editavel = matches!((&a.vista, &a.diff), (Vista::Editor(_), None));
        let lsp = match (&a.vista, &a.diff) {
            (Vista::Editor(e), None) => lsp::status(e, cx),
            _ => None,
        };
        Some(Status { caminho: nome, cursor, linhas: (linhas > 0).then(|| trn!(linhas, "{n} linha", "{n} linhas")), info, sujo: a.sujo, somente_leitura: !editavel, editor: editavel, lsp })
    }
}

/// A barra de status da aba aberta.
pub struct Status {
    pub caminho: String,
    pub cursor: Option<String>,
    pub linhas: Option<String>,
    pub info: String,
    pub sujo: bool,
    pub somente_leitura: bool,
    /// Tem editor (o botão da quebra de linha aparece).
    pub editor: bool,
    /// O servidor de linguagem do arquivo (estado, erros e avisos).
    pub lsp: Option<StatusLsp>,
}

/// As linhas (1..) da seleção no editor, ou a do cursor.
/// A linha (e a coluna) no fim do que foi digitado na busca de arquivos ("main.rs:42", "main.rs:42:7").
fn linha_no_fim(q: &str) -> Option<(u32, u32)> {
    let (antes, ultimo) = q.rsplit_once(':')?;
    match antes.rsplit_once(':') {
        Some((_, l)) if l.trim().parse::<u32>().is_ok() => comandos_editor::linha_e_coluna(&format!("{l}:{ultimo}")),
        _ => comandos_editor::linha_e_coluna(ultimo),
    }
}

fn linhas_selecionadas(ed: &Entity<EditorState>, cx: &App) -> (usize, usize) {
    let st = ed.read(cx);
    let r = st.selected_range();
    let texto = st.value().to_string();
    let linha = |off: usize| texto[..off.min(texto.len())].matches('\n').count() + 1;
    if r.start == r.end {
        let p = st.cursor_position();
        let l = p.line as usize + 1;
        return (l, l);
    }
    // a seleção que termina no começo de uma linha não conta essa linha
    let fim = if r.end > 0 && texto.as_bytes().get(r.end - 1) == Some(&b'\n') { r.end - 1 } else { r.end };
    (linha(r.start), linha(fim.max(r.start)))
}
