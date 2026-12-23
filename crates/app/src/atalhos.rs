//! Os atalhos de teclado do app num registro só, como o "Keyboard Shortcuts" do VS Code: cada ação tem um id estável
//! (em inglês, sem acento: é o que fica no arquivo), o nome visível, a categoria, onde vale e as teclas padrão. As
//! teclas trocadas em Configurações > Atalhos de teclado (`editor.rs`) ficam em `<dados>/atalhos.json`, só as que
//! diferem do padrão (`[{"acao": "panel.toggle", "tecla": "ctrl-shift-j"}]`; `"tecla": ""` = sem tecla), e valem na
//! hora.
//!
//! Dois jeitos de a tecla chegar à ação, como antes:
//! - à mão (`Tipo::Manual`): quem já tratava a tecla (o `on_key_down` da janela e da IDE, os `intercept_keystrokes`
//!   do painel e da caixa da conversa, o terminal) pergunta ao registro com [`bate`], no mesmo lugar e na mesma ordem
//!   de antes (a ordem importa: o Ctrl+J passa na frente do terminal, o Ctrl+D do microfone grava enquanto a tecla
//!   fica apertada);
//! - pelas ações da GPUI (`Tipo::Gpui`): as do editor (as do servidor de linguagem e as do próprio editor do gpui-kit),
//!   religadas no keymap a cada mudança (as do app com uma marca; as do gpui-kit trocadas com um `Unbind` da padrão).
//!
//! As teclas que vão ao programa do terminal (o Claude Code, o shell) não entram: o terminal manda para o PTY tudo o
//! que não for atalho daqui.

pub mod editor;
#[cfg(test)]
mod testes;

use gpui::{Action, App, Global, KeyBinding, KeyBindingContextPredicate, KeyBindingMetaIndex, Keystroke};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

// ---------------------------------------------------------------- as ações

/// Cada atalho do app.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Acao {
    BuscarAgente,
    Ajuda,
    AlternarLateral,
    AlternarFeed,
    MeuDia,
    TerminalDoAgente,
    MoverAgente,
    ProximoPedido,
    AlternarPainel,
    ReabrirAba,
    TerminalBuscar,
    TerminalCopiar,
    TerminalColar,
    TerminalPaginaAcima,
    TerminalPaginaAbaixo,
    Salvar,
    FecharAba,
    BuscarArquivo,
    BuscarNosArquivos,
    DividirEditor,
    ProximaAba,
    AbaAnterior,
    QuebraDeLinha,
    MencionarSelecao,
    BuscarNoArquivo,
    SubstituirNoArquivo,
    IrParaDefinicao,
    Sugestoes,
    MostrarHover,
    RenomearSimbolo,
    AcoesDeCodigo,
    AlternarComentario,
    MoverLinhaAcima,
    MoverLinhaAbaixo,
    CopiarLinhaAcima,
    CopiarLinhaAbaixo,
    ApagarLinha,
    SelecionarLinha,
    InserirLinhaAbaixo,
    InserirLinhaAcima,
    ProximaOcorrencia,
    TodasAsOcorrencias,
    IrParaColchete,
    IrParaLinha,
    FormatarDocumento,
    SimbolosDoArquivo,
    MostrarAssinatura,
    ArvoreDesfazer,
    ArvoreRenomear,
    ArvoreLixeira,
    ArvoreRecortar,
    ArvoreColar,
    ArvoreCopiar,
    ArvoreCopiarCaminho,
    ArvoreCopiarRelativo,
    Commit,
    AbrirGit,
    AutorDasLinhas,
    RodarArquivo,
    ConversaBuscar,
    TrocarModo,
    Microfone,
    Interromper,
    PromptAnterior,
    ProximoPrompt,
    FocarCaixa,
    NovaSessao,
}

/// Onde a tecla vale (o "When" do VS Code, em palavras).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Contexto {
    /// Em qualquer lugar da janela, até num terminal (a tecla não chega ao programa).
    Global,
    /// Na janela principal, fora de campos de texto e de terminais.
    Janela,
    /// Na IDE (o editor, a árvore, os painéis).
    Ide,
    /// No editor de texto da IDE.
    Editor,
    /// Na árvore de arquivos da IDE.
    Arvore,
    /// Na mensagem do commit (o painel Alterações).
    Commit,
    /// Num terminal (os comuns e o do Claude).
    Terminal,
    /// Na conversa (a lida, a filtrada e a caixa da conversa nativa).
    Conversa,
}

impl Contexto {
    pub fn nome(self) -> &'static str {
        match self {
            Contexto::Global => tr!("Em qualquer lugar"),
            Contexto::Janela => tr!("Janela (fora de campos e terminais)"),
            Contexto::Ide => tr!("IDE"),
            Contexto::Editor => tr!("Editor"),
            Contexto::Arvore => tr!("Árvore de arquivos"),
            Contexto::Commit => tr!("Mensagem do commit"),
            Contexto::Terminal => tr!("Terminal"),
            Contexto::Conversa => tr!("Conversa"),
        }
    }

    /// As duas valem ao mesmo tempo em algum lugar (a mesma tecla nas duas seria um conflito)? A janela trata as
    /// teclas que a IDE deixa passar (a árvore não é campo); a IDE, as do editor, da árvore e da mensagem do commit.
    pub fn sobrepoe(self, outro: Contexto) -> bool {
        use Contexto::*;
        if self == outro || self == Global || outro == Global {
            return true;
        }
        let par = |a: Contexto, b: Contexto| (self == a && outro == b) || (self == b && outro == a);
        par(Janela, Ide) || par(Janela, Arvore) || par(Ide, Editor) || par(Ide, Arvore) || par(Ide, Commit)
    }
}

/// O grupo na lista das Configurações.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Categoria {
    Geral,
    Painel,
    Terminal,
    Ide,
    Editor,
    Arvore,
    Git,
    Conversa,
}

impl Categoria {
    pub fn nome(self) -> &'static str {
        match self {
            Categoria::Geral => tr!("Geral"),
            Categoria::Painel => tr!("Painel de baixo"),
            Categoria::Terminal => tr!("Terminal"),
            Categoria::Ide => tr!("IDE"),
            Categoria::Editor => tr!("Editor"),
            Categoria::Arvore => tr!("Árvore de arquivos"),
            Categoria::Git => tr!("Git"),
            Categoria::Conversa => tr!("Conversa"),
        }
    }
}

/// Uma tecla padrão. `tolera`: os modificadores que a tecla de antes também aceitava (o Shift+F2 renomeava como o F2,
/// por exemplo); vale só enquanto a ação está no padrão. `oculta`: a variante que não aparece nas dicas e na Ajuda (o
/// Ctrl+' é o Ctrl+` do teclado ABNT2).
pub struct Padrao {
    pub tecla: &'static str,
    pub tolera: &'static str,
    pub oculta: bool,
}

const fn p(tecla: &'static str) -> Padrao {
    Padrao { tecla, tolera: "", oculta: false }
}

const fn pt(tecla: &'static str, tolera: &'static str) -> Padrao {
    Padrao { tecla, tolera, oculta: false }
}

/// Como chega à ação.
#[derive(Clone, Copy)]
pub enum Tipo {
    /// Quem trata a tecla pergunta ao registro ([`bate`]).
    Manual,
    /// Uma ação da GPUI ligada no keymap, no contexto dado. `do_kit`: a tecla padrão é ligada pelo gpui-kit (trocar
    /// desliga a dele com um `Unbind`); senão o registro liga a padrão também.
    Gpui { acao: fn() -> Box<dyn Action>, contexto: &'static str, do_kit: bool },
}

pub struct Def {
    pub acao: Acao,
    /// O id estável (o do arquivo), como os do VS Code.
    pub id: &'static str,
    /// O nome visível (`tm!`: traduzido ao mostrar).
    pub nome: &'static str,
    pub categoria: Categoria,
    pub contexto: Contexto,
    pub padrao: &'static [Padrao],
    pub tipo: Tipo,
}

impl Def {
    pub fn nome(&self) -> &'static str {
        traducao::traduzir(self.nome)
    }
}

fn ir_para_definicao() -> Box<dyn Action> {
    Box::new(gpui_kit::component::input::GoToDefinition)
}
fn sugestoes() -> Box<dyn Action> {
    Box::new(gpui_kit::component::input::ShowCompletions)
}
fn mostrar_hover() -> Box<dyn Action> {
    Box::new(gpui_kit::component::input::ShowHover)
}
fn renomear_simbolo() -> Box<dyn Action> {
    Box::new(crate::ide::RenomearSimbolo)
}
fn buscar_no_arquivo() -> Box<dyn Action> {
    Box::new(gpui_kit::component::input::Search)
}
fn substituir_no_arquivo() -> Box<dyn Action> {
    Box::new(gpui_kit::component::input::Replace)
}
fn acoes_de_codigo() -> Box<dyn Action> {
    Box::new(gpui_kit::component::input::ToggleCodeActions)
}

/// Os comandos de edição do VS Code que o app soma ao editor (`ide::vista::comandos_editor`).
mod do_editor {
    use crate::ide::comandos as c;
    use gpui::Action;
    pub fn comentar() -> Box<dyn Action> {
        Box::new(c::AlternarComentario)
    }
    pub fn mover_acima() -> Box<dyn Action> {
        Box::new(c::MoverLinhaAcima)
    }
    pub fn mover_abaixo() -> Box<dyn Action> {
        Box::new(c::MoverLinhaAbaixo)
    }
    pub fn copiar_acima() -> Box<dyn Action> {
        Box::new(c::CopiarLinhaAcima)
    }
    pub fn copiar_abaixo() -> Box<dyn Action> {
        Box::new(c::CopiarLinhaAbaixo)
    }
    pub fn apagar() -> Box<dyn Action> {
        Box::new(c::ApagarLinha)
    }
    pub fn selecionar() -> Box<dyn Action> {
        Box::new(c::SelecionarLinha)
    }
    pub fn inserir_abaixo() -> Box<dyn Action> {
        Box::new(c::InserirLinhaAbaixo)
    }
    pub fn inserir_acima() -> Box<dyn Action> {
        Box::new(c::InserirLinhaAcima)
    }
    pub fn proxima() -> Box<dyn Action> {
        Box::new(c::ProximaOcorrencia)
    }
    pub fn todas() -> Box<dyn Action> {
        Box::new(c::TodasAsOcorrencias)
    }
    pub fn colchete() -> Box<dyn Action> {
        Box::new(c::IrParaColchete)
    }
    pub fn linha() -> Box<dyn Action> {
        Box::new(c::IrParaLinha)
    }
    pub fn formatar() -> Box<dyn Action> {
        Box::new(c::FormatarDocumento)
    }
    pub fn simbolos() -> Box<dyn Action> {
        Box::new(c::SimbolosDoArquivo)
    }
    pub fn assinatura() -> Box<dyn Action> {
        Box::new(crate::ide::MostrarAssinatura)
    }
}

/// O contexto das ações do editor da IDE (o `Input` do gpui-kit no modo editor).
const NO_EDITOR: &str = "Input && mode == editor";
/// O das teclas que o gpui-kit liga em todo campo de texto.
const NO_CAMPO: &str = "Input";

macro_rules! def {
    ($acao:ident, $id:literal, $nome:expr, $cat:ident, $ctx:ident, [$($p:expr),* $(,)?]) => {
        Def { acao: Acao::$acao, id: $id, nome: $nome, categoria: Categoria::$cat, contexto: Contexto::$ctx, padrao: &[$($p),*], tipo: Tipo::Manual }
    };
    ($acao:ident, $id:literal, $nome:expr, $cat:ident, $ctx:ident, [$($p:expr),* $(,)?], $f:expr, $gctx:expr, $kit:expr) => {
        Def { acao: Acao::$acao, id: $id, nome: $nome, categoria: Categoria::$cat, contexto: Contexto::$ctx, padrao: &[$($p),*], tipo: Tipo::Gpui { acao: $f, contexto: $gctx, do_kit: $kit } }
    };
}

/// No Windows, Ctrl+V também cola no terminal (como no Terminal do Windows e no VS Code).
const COLAR_NO_TERMINAL: &[Padrao] = if cfg!(windows) { &[p("ctrl-shift-v"), p("ctrl-v"), pt("shift-insert", "alt")] } else { &[p("ctrl-shift-v"), pt("shift-insert", "alt")] };

/// Todos os atalhos, na ordem da lista das Configurações.
pub const DEFS: &[Def] = &[
    def!(BuscarAgente, "app.focus_search", tm!("Buscar agente, projeto, grupo ou conta"), Geral, Janela, [p("/")]),
    def!(TerminalDoAgente, "app.toggle_agent_terminal", tm!("Abrir ou fechar o terminal do agente selecionado"), Geral, Janela, [p("t")]),
    def!(MoverAgente, "app.move_agent", tm!("Mover o agente selecionado para outro projeto"), Geral, Janela, [p("m")]),
    def!(ProximoPedido, "app.next_request", tm!("Ir até o próximo pedido de permissão ou pergunta"), Geral, Janela, [p("p")]),
    def!(MeuDia, "app.toggle_my_day", tm!("Meu dia: para onde foi o tempo (trabalhando, esperando você...)"), Geral, Janela, [p("d")]),
    def!(AlternarLateral, "app.toggle_sidebar", tm!("Mostrar ou ocultar o painel lateral"), Geral, Janela, [p("[")]),
    def!(AlternarFeed, "app.toggle_feed", tm!("Mostrar ou ocultar o feed de atividade"), Geral, Janela, [p("]")]),
    def!(Ajuda, "app.toggle_help", tm!("Abrir ou fechar a ajuda"), Geral, Janela, [p("?")]),
    def!(NovaSessao, "session.new", tm!("Nova sessão do Claude no projeto aberto na IDE (ou na sala do agente selecionado)"), Geral, Global, [p("ctrl-shift-n")]),
    def!(
        AlternarPainel,
        "panel.toggle",
        tm!("Abrir ou fechar o painel de baixo, com as sessões do Claude"),
        Painel,
        Global,
        [pt("ctrl-`", "shift"), Padrao { tecla: "ctrl-'", tolera: "shift", oculta: true }, p("ctrl-j")]
    ),
    def!(ReabrirAba, "tab.reopen_closed", tm!("Reabrir a aba fechada"), Painel, Global, [p("ctrl-shift-t")]),
    def!(TerminalBuscar, "terminal.find", tm!("Buscar no terminal"), Terminal, Terminal, [p("ctrl-f")]),
    def!(TerminalCopiar, "terminal.copy", tm!("Copiar a seleção do terminal"), Terminal, Terminal, [p("ctrl-shift-c"), pt("ctrl-insert", "alt")]),
    Def { acao: Acao::TerminalColar, id: "terminal.paste", nome: tm!("Colar no terminal"), categoria: Categoria::Terminal, contexto: Contexto::Terminal, padrao: COLAR_NO_TERMINAL, tipo: Tipo::Manual },
    def!(TerminalPaginaAcima, "terminal.scroll_page_up", tm!("Rolar o terminal uma página para cima"), Terminal, Terminal, [pt("shift-pageup", "ctrl-alt")]),
    def!(TerminalPaginaAbaixo, "terminal.scroll_page_down", tm!("Rolar o terminal uma página para baixo"), Terminal, Terminal, [pt("shift-pagedown", "ctrl-alt")]),
    def!(Salvar, "ide.save", tm!("Salvar o arquivo"), Ide, Ide, [pt("ctrl-s", "cmd")]),
    def!(FecharAba, "ide.close_tab", tm!("Fechar a aba"), Ide, Ide, [pt("ctrl-w", "cmd")]),
    def!(BuscarArquivo, "ide.quick_open", tm!("Buscar um arquivo do projeto aberto no centro"), Ide, Ide, [pt("ctrl-p", "cmd")]),
    def!(BuscarNosArquivos, "ide.find_in_files", tm!("Buscar e substituir nos arquivos do projeto (com o texto selecionado)"), Ide, Ide, [pt("ctrl-shift-f", "cmd")]),
    def!(DividirEditor, "ide.split_editor", tm!("Dividir o editor à direita"), Ide, Ide, [pt("ctrl-\\", "cmd")]),
    def!(ProximaAba, "ide.next_tab", tm!("Ir para a próxima aba do grupo"), Ide, Ide, [pt("ctrl-tab", "cmd")]),
    def!(AbaAnterior, "ide.previous_tab", tm!("Ir para a aba anterior do grupo"), Ide, Ide, [pt("ctrl-shift-tab", "cmd")]),
    def!(RodarArquivo, "ide.run_file", tm!("Rodar o arquivo aberto (uma página HTML abre no navegador)"), Ide, Ide, [pt("ctrl-f5", "cmd")]),
    def!(QuebraDeLinha, "editor.toggle_word_wrap", tm!("Ligar ou desligar a quebra de linha do editor"), Editor, Ide, [pt("alt-z", "cmd")]),
    def!(MencionarSelecao, "editor.mention_selection", tm!("Mandar o trecho selecionado no editor para o terminal da sessão"), Editor, Ide, [pt("ctrl-shift-.", "alt-cmd")]),
    def!(BuscarNoArquivo, "editor.find", tm!("Buscar no arquivo aberto"), Editor, Editor, [p("ctrl-f")], buscar_no_arquivo, NO_CAMPO, true),
    def!(SubstituirNoArquivo, "editor.replace", tm!("Substituir no arquivo aberto"), Editor, Editor, [p("ctrl-h")], substituir_no_arquivo, NO_CAMPO, true),
    def!(AcoesDeCodigo, "editor.code_actions", tm!("Mostrar as ações de código"), Editor, Editor, [p("ctrl-.")], acoes_de_codigo, NO_CAMPO, true),
    def!(IrParaDefinicao, "editor.go_to_definition", tm!("Ir para a definição"), Editor, Editor, [p("f12")], ir_para_definicao, NO_EDITOR, false),
    def!(Sugestoes, "editor.show_completions", tm!("Mostrar as sugestões do autocompletar"), Editor, Editor, [p("ctrl-space")], sugestoes, NO_EDITOR, false),
    def!(MostrarHover, "editor.show_hover", tm!("Mostrar a informação do símbolo"), Editor, Editor, [p("ctrl-k ctrl-i")], mostrar_hover, NO_EDITOR, false),
    def!(RenomearSimbolo, "editor.rename_symbol", tm!("Renomear o símbolo"), Editor, Editor, [p("f2")], renomear_simbolo, NO_EDITOR, false),
    def!(AlternarComentario, "editor.toggle_line_comment", tm!("Comentar ou descomentar as linhas"), Editor, Editor, [p("ctrl-/")], do_editor::comentar, NO_EDITOR, false),
    def!(MoverLinhaAcima, "editor.move_lines_up", tm!("Mover as linhas para cima"), Editor, Editor, [p("alt-up")], do_editor::mover_acima, NO_EDITOR, false),
    def!(MoverLinhaAbaixo, "editor.move_lines_down", tm!("Mover as linhas para baixo"), Editor, Editor, [p("alt-down")], do_editor::mover_abaixo, NO_EDITOR, false),
    def!(CopiarLinhaAcima, "editor.copy_lines_up", tm!("Copiar as linhas para cima"), Editor, Editor, [p("alt-shift-up")], do_editor::copiar_acima, NO_EDITOR, false),
    def!(CopiarLinhaAbaixo, "editor.copy_lines_down", tm!("Copiar as linhas para baixo"), Editor, Editor, [p("alt-shift-down")], do_editor::copiar_abaixo, NO_EDITOR, false),
    def!(ApagarLinha, "editor.delete_lines", tm!("Apagar as linhas (no VS Code, Ctrl+Shift+K, que aqui vai para a caixa da conversa)"), Editor, Editor, [p("ctrl-alt-k")], do_editor::apagar, NO_EDITOR, false),
    def!(SelecionarLinha, "editor.expand_line_selection", tm!("Selecionar a linha (de novo: mais uma)"), Editor, Editor, [p("ctrl-l")], do_editor::selecionar, NO_EDITOR, false),
    def!(InserirLinhaAbaixo, "editor.insert_line_below", tm!("Inserir uma linha abaixo"), Editor, Editor, [p("ctrl-enter")], do_editor::inserir_abaixo, NO_EDITOR, false),
    def!(InserirLinhaAcima, "editor.insert_line_above", tm!("Inserir uma linha acima"), Editor, Editor, [p("ctrl-shift-enter"), p("ctrl-alt-enter")], do_editor::inserir_acima, NO_EDITOR, false),
    def!(ProximaOcorrencia, "editor.add_selection_to_next_match", tm!("Mais um cursor na próxima ocorrência"), Editor, Editor, [p("ctrl-d")], do_editor::proxima, NO_EDITOR, false),
    def!(TodasAsOcorrencias, "editor.select_all_matches", tm!("Um cursor em cada ocorrência"), Editor, Editor, [p("ctrl-shift-l")], do_editor::todas, NO_EDITOR, false),
    def!(IrParaColchete, "editor.jump_to_bracket", tm!("Ir para o par do colchete"), Editor, Editor, [p("ctrl-shift-\\")], do_editor::colchete, NO_EDITOR, false),
    def!(IrParaLinha, "editor.go_to_line", tm!("Ir para a linha"), Editor, Editor, [p("ctrl-g")], do_editor::linha, NO_EDITOR, false),
    def!(SimbolosDoArquivo, "editor.go_to_symbol", tm!("Ir para um símbolo do arquivo (função, classe…)"), Editor, Editor, [p("ctrl-shift-o")], do_editor::simbolos, NO_EDITOR, false),
    def!(FormatarDocumento, "editor.format_document", tm!("Formatar o arquivo (pelo servidor de linguagem)"), Editor, Editor, [p("alt-shift-f")], do_editor::formatar, NO_EDITOR, false),
    def!(MostrarAssinatura, "editor.trigger_parameter_hints", tm!("Mostrar os parâmetros da função"), Editor, Editor, [p("ctrl-shift-space")], do_editor::assinatura, NO_EDITOR, false),
    def!(ArvoreDesfazer, "tree.undo", tm!("Desfazer o último mover, renomear, colar ou mandar para a lixeira"), Arvore, Arvore, [pt("ctrl-z", "cmd")]),
    def!(ArvoreRenomear, "tree.rename", tm!("Renomear o arquivo ou a pasta"), Arvore, Arvore, [pt("f2", "shift-alt-cmd")]),
    def!(ArvoreLixeira, "tree.delete", tm!("Mandar para a lixeira"), Arvore, Arvore, [pt("delete", "shift-alt-cmd")]),
    def!(ArvoreRecortar, "tree.cut", tm!("Recortar"), Arvore, Arvore, [pt("ctrl-x", "alt-cmd")]),
    def!(ArvoreColar, "tree.paste", tm!("Colar"), Arvore, Arvore, [pt("ctrl-v", "cmd")]),
    def!(ArvoreCopiar, "tree.copy", tm!("Copiar os arquivos"), Arvore, Arvore, [pt("ctrl-c", "cmd")]),
    def!(ArvoreCopiarCaminho, "tree.copy_path", tm!("Copiar caminho"), Arvore, Arvore, [pt("ctrl-alt-c", "cmd")]),
    def!(ArvoreCopiarRelativo, "tree.copy_relative_path", tm!("Copiar caminho relativo"), Arvore, Arvore, [pt("ctrl-alt-shift-c", "cmd")]),
    def!(Commit, "git.commit", tm!("Fazer o commit"), Git, Commit, [p("ctrl-enter")]),
    def!(AbrirGit, "git.open_tab", tm!("Abrir a aba Git (histórico em grafo, comparar branches, blame)"), Git, Ide, [pt("ctrl-shift-g", "cmd")]),
    def!(AutorDasLinhas, "editor.toggle_line_blame", tm!("Mostrar ou esconder o autor da linha do cursor no editor"), Editor, Ide, [pt("alt-b", "cmd")]),
    def!(ConversaBuscar, "conversation.find", tm!("Buscar na conversa"), Conversa, Conversa, [pt("ctrl-f", "alt-cmd")]),
    def!(TrocarModo, "conversation.cycle_mode", tm!("Trocar o modo de permissão (conversa nativa)"), Conversa, Conversa, [pt("shift-tab", "alt-cmd")]),
    def!(Microfone, "conversation.dictate", tm!("Ditar com o microfone (segurando, grava enquanto segura)"), Conversa, Conversa, [p("ctrl-d")]),
    def!(Interromper, "conversation.interrupt", tm!("Interromper o Claude (conversa nativa)"), Conversa, Conversa, [pt("escape", "shift-alt-cmd")]),
    def!(PromptAnterior, "conversation.previous_prompt", tm!("Rolar a conversa até o seu prompt anterior"), Conversa, Conversa, [p("ctrl-alt-up")]),
    def!(ProximoPrompt, "conversation.next_prompt", tm!("Rolar a conversa até o seu próximo prompt"), Conversa, Conversa, [p("ctrl-alt-down")]),
    def!(FocarCaixa, "conversation.focus_input", tm!("Ir para a caixa da conversa (de qualquer lugar)"), Conversa, Global, [p("ctrl-shift-k")]),
];

impl Acao {
    pub fn def(self) -> &'static Def {
        DEFS.iter().find(|d| d.acao == self).expect("toda ação tem a sua definição")
    }

    pub fn do_id(id: &str) -> Option<Acao> {
        DEFS.iter().find(|d| d.id == id).map(|d| d.acao)
    }
}

// ---------------------------------------------------------------- as teclas

/// Uma combinação: os modificadores e a tecla (o nome da GPUI, em minúsculas: "j", "f2", "enter", "`").
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Combinacao {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// A tecla do Windows (a Super no Linux, a Cmd no Mac).
    pub plataforma: bool,
    pub tecla: String,
}

/// Uma tecla: uma combinação, ou uma sequência delas (o Ctrl+K Ctrl+I do editor).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Tecla(pub Vec<Combinacao>);

/// Os símbolos que o Shift faz nas teclas do teclado americano (o Windows já entrega o símbolo, sem o Shift: o
/// Ctrl+Shift+5 chega como Ctrl+%).
const COM_SHIFT: [(&str, &str); 21] = [
    ("`", "~"),
    ("1", "!"),
    ("2", "@"),
    ("3", "#"),
    ("4", "$"),
    ("5", "%"),
    ("6", "^"),
    ("7", "&"),
    ("8", "*"),
    ("9", "("),
    ("0", ")"),
    ("-", "_"),
    ("=", "+"),
    ("[", "{"),
    ("]", "}"),
    ("\\", "|"),
    (";", ":"),
    ("'", "\""),
    (",", "<"),
    (".", ">"),
    ("/", "?"),
];

/// Os nomes de tecla que valem além de um caractere só.
const NOMES: [&str; 26] = [
    "escape", "enter", "tab", "space", "backspace", "delete", "insert", "home", "end", "pageup", "pagedown", "up", "down", "left", "right", "menu", "printscreen", "pause",
    "capslock", "numlock", "scrolllock", "copy", "paste", "cut", "back", "forward",
];

/// As teclas que só mudam as outras (apertadas sozinhas, não formam combinação).
pub fn so_modificador(tecla: &str) -> bool {
    matches!(tecla, "shift" | "control" | "ctrl" | "alt" | "platform" | "function" | "fn" | "cmd" | "super" | "win")
}

fn nome_valido(tecla: &str) -> bool {
    if tecla.chars().count() == 1 {
        return !tecla.chars().next().is_some_and(|c| c.is_whitespace() || c.is_control());
    }
    if let Some(n) = tecla.strip_prefix('f') {
        return n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n));
    }
    NOMES.contains(&tecla)
}

impl Combinacao {
    /// Lê "ctrl-shift-5", "alt-z", "?", "ctrl--" (o hífen). Os modificadores valem em qualquer ordem, sem diferença
    /// de maiúscula; a tecla fica em minúsculas (uma letra maiúscula sozinha vira Shift + a letra, como na GPUI).
    pub fn ler(texto: &str) -> Option<Combinacao> {
        let mut c = Combinacao::default();
        let mut resto = texto.trim();
        while let Some((cabeca, cauda)) = resto.split_once('-') {
            if cauda.is_empty() {
                break;
            }
            match cabeca.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => c.ctrl = true,
                "alt" => c.alt = true,
                "shift" => c.shift = true,
                "cmd" | "super" | "win" | "platform" => c.plataforma = true,
                _ => return None,
            }
            resto = cauda;
        }
        if resto.is_empty() {
            return None;
        }
        let tecla = if resto.chars().count() == 1 && resto.chars().next().is_some_and(|ch| ch.is_ascii_uppercase()) {
            c.shift = true;
            resto.to_ascii_lowercase()
        } else if resto.chars().count() == 1 {
            resto.to_string()
        } else {
            resto.to_ascii_lowercase()
        };
        if !nome_valido(&tecla) || so_modificador(&tecla) {
            return None;
        }
        c.tecla = tecla;
        Some(c)
    }

    /// Como fica no arquivo e no keymap da GPUI: "ctrl-alt-shift-cmd-tecla".
    pub fn texto(&self) -> String {
        let mut s = String::new();
        for (sim, nome) in [(self.ctrl, "ctrl-"), (self.alt, "alt-"), (self.shift, "shift-"), (self.plataforma, "cmd-")] {
            if sim {
                s.push_str(nome);
            }
        }
        s.push_str(&self.tecla);
        s
    }

    /// Como aparece na tela: "Ctrl+Shift+5", "Alt+Z", "?", "F12".
    pub fn mostrar(&self) -> String {
        let mut partes: Vec<String> = Vec::new();
        if self.ctrl {
            partes.push("Ctrl".into());
        }
        if self.alt {
            partes.push("Alt".into());
        }
        if self.shift {
            partes.push("Shift".into());
        }
        if self.plataforma {
            partes.push(if cfg!(windows) { "Win" } else if cfg!(target_os = "macos") { "Cmd" } else { "Super" }.into());
        }
        partes.push(mostrar_tecla(&self.tecla));
        partes.join("+")
    }

    /// A combinação do evento de tecla, do jeito que fica guardada: o símbolo que o Windows entrega com Ctrl ou Alt
    /// volta a ser Shift + a tecla (Ctrl+% é Ctrl+Shift+5); sozinho, fica o símbolo ("?").
    pub fn do_evento(k: &Keystroke) -> Combinacao {
        let m = &k.modifiers;
        let c = Combinacao { ctrl: m.control, alt: m.alt, shift: m.shift, plataforma: m.platform, tecla: k.key.to_lowercase() };
        c.para_guardar()
    }

    /// A forma de comparar: Shift + tecla de símbolo vira o símbolo, sem o Shift ("ctrl-shift-5" e "ctrl-%" são iguais).
    fn canonica(&self) -> Combinacao {
        if self.shift
            && let Some((_, s)) = COM_SHIFT.iter().find(|(b, _)| *b == self.tecla)
        {
            return Combinacao { shift: false, tecla: s.to_string(), ..self.clone() };
        }
        self.clone()
    }

    /// A forma de guardar e mostrar: com Ctrl, Alt ou a tecla do Windows, o símbolo volta a ser Shift + a tecla.
    fn para_guardar(&self) -> Combinacao {
        let c = self.canonica();
        if (c.ctrl || c.alt || c.plataforma)
            && let Some((b, _)) = COM_SHIFT.iter().find(|(_, s)| *s == c.tecla)
        {
            return Combinacao { shift: true, tecla: b.to_string(), ..c };
        }
        c
    }

    fn sem_ctrl_alt(&self) -> bool {
        !self.ctrl && !self.alt && !self.plataforma
    }
}

fn mostrar_tecla(t: &str) -> String {
    match t {
        "escape" => "Esc".into(),
        "enter" => "Enter".into(),
        "tab" => "Tab".into(),
        "space" => "Space".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Delete".into(),
        "insert" => "Insert".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "printscreen" => "PrintScreen".into(),
        _ if t.starts_with('f') && t.len() > 1 && t[1..].chars().all(|c| c.is_ascii_digit()) => t.to_uppercase(),
        _ if t.chars().count() == 1 => t.to_uppercase(),
        _ => {
            let mut c = t.chars();
            c.next().map(|p| p.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}

impl Tecla {
    /// Lê uma tecla ("ctrl-j") ou uma sequência ("ctrl-k ctrl-i").
    pub fn ler(texto: &str) -> Option<Tecla> {
        let v: Option<Vec<Combinacao>> = texto.split_whitespace().map(Combinacao::ler).collect();
        v.filter(|v| !v.is_empty()).map(|v| Tecla(v.into_iter().map(|c| c.para_guardar()).collect()))
    }

    pub fn uma(c: Combinacao) -> Tecla {
        Tecla(vec![c.para_guardar()])
    }

    pub fn texto(&self) -> String {
        self.0.iter().map(|c| c.texto()).collect::<Vec<_>>().join(" ")
    }

    pub fn mostrar(&self) -> String {
        self.0.iter().map(|c| c.mostrar()).collect::<Vec<_>>().join(" ")
    }

    /// As duas pegam a mesma tecla? Compara pela forma canônica; uma tecla sem Ctrl nem Alt também pega a mesma com
    /// Shift (a janela olha a letra digitada: o "d" pega o "D").
    pub fn colide(&self, outra: &Tecla) -> bool {
        if self.0.len() != outra.0.len() {
            return false;
        }
        self.0.iter().zip(&outra.0).all(|(a, b)| {
            let (a, b) = (a.canonica(), b.canonica());
            a == b || (a.sem_ctrl_alt() && b.sem_ctrl_alt() && a.tecla == b.tecla)
        })
    }
}

/// Os modificadores que uma tecla padrão também aceita ("shift-alt-cmd").
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Tolera {
    ctrl: bool,
    alt: bool,
    shift: bool,
    plataforma: bool,
}

impl Tolera {
    fn ler(s: &str) -> Tolera {
        let tem = |n: &str| s.split('-').any(|x| x == n);
        Tolera { ctrl: tem("ctrl"), alt: tem("alt"), shift: tem("shift"), plataforma: tem("cmd") }
    }
}

/// A tecla `t` (uma combinação; sequências não passam por aqui) pega o evento `k`? Os modificadores têm de ser os
/// mesmos (fora os tolerados), e o símbolo vale com ou sem o Shift que o faz. Sem Ctrl nem Alt, vale também pela letra
/// digitada, como a janela sempre fez (o "d" pega o "D" do Caps Lock e do Shift; o "[" do teclado ABNT2).
pub fn bate_tecla(t: &Tecla, tolera: Tolera, k: &Keystroke) -> bool {
    let [d] = t.0.as_slice() else { return false };
    let bruta = Combinacao { ctrl: k.modifiers.control, alt: k.modifiers.alt, shift: k.modifiers.shift, plataforma: k.modifiers.platform, tecla: k.key.to_lowercase() };
    let igual = |a: bool, b: bool, tol: bool| tol || a == b;
    let bate = |d: &Combinacao, e: &Combinacao| {
        d.tecla == e.tecla && igual(d.ctrl, e.ctrl, tolera.ctrl) && igual(d.alt, e.alt, tolera.alt) && igual(d.shift, e.shift, tolera.shift) && igual(d.plataforma, e.plataforma, tolera.plataforma)
    };
    // Com o Shift tolerado, a tecla como veio também vale (Ctrl+Shift+` chega como "`" com Shift, não como "~").
    if bate(&d.canonica(), &bruta.canonica()) || (tolera.shift && bate(d, &bruta)) {
        return true;
    }
    let d = d.canonica();
    let e = bruta.canonica();
    if d.sem_ctrl_alt() && !d.shift && e.sem_ctrl_alt()
        && let Some(ch) = k.key_char.as_deref().filter(|c| c.chars().count() == 1)
    {
        return ch.to_lowercase() == d.tecla;
    }
    false
}

// ---------------------------------------------------------------- o que está valendo

/// Os atalhos trocados (só os que diferem do padrão) e o arquivo onde ficam. Um global da GPUI.
#[derive(Clone, Default)]
pub struct Atalhos {
    mudadas: HashMap<Acao, Vec<Tecla>>,
    /// `<dados>/atalhos.json` (nos testes, uma pasta temporária; `None`: não grava).
    arquivo: Option<PathBuf>,
    /// O que deu errado ao ler o arquivo (aparece em Configurações > Atalhos de teclado).
    pub aviso: Option<String>,
    /// A tela de trocar a tecla está esperando uma combinação: nenhum atalho dispara.
    pub capturando: bool,
}

impl Global for Atalhos {}

fn padrao_vazio() -> &'static Atalhos {
    static P: std::sync::OnceLock<Atalhos> = std::sync::OnceLock::new();
    P.get_or_init(Atalhos::default)
}

/// O arquivo de verdade: `<dados>/atalhos.json`.
pub fn arquivo_padrao() -> PathBuf {
    nucleo::Config::padrao().dados.join("atalhos.json")
}

impl Atalhos {
    /// Os atalhos do arquivo (ilegível: o padrão, com o aviso).
    pub fn do_arquivo(arquivo: PathBuf) -> Atalhos {
        let (mudadas, aviso) = ler(&arquivo);
        Atalhos { mudadas, arquivo: Some(arquivo), aviso, capturando: false }
    }

    /// As teclas padrão da ação.
    pub fn padrao(a: Acao) -> Vec<Tecla> {
        a.def().padrao.iter().filter_map(|p| Tecla::ler(p.tecla)).collect()
    }

    /// As teclas que valem agora para a ação, cada uma com o que ela tolera (só as padrão toleram).
    fn valendo(&self, a: Acao) -> Vec<(Tecla, Tolera, bool)> {
        match self.mudadas.get(&a) {
            Some(v) => v.iter().map(|t| (t.clone(), Tolera::default(), false)).collect(),
            None => a.def().padrao.iter().filter_map(|p| Some((Tecla::ler(p.tecla)?, Tolera::ler(p.tolera), p.oculta))).collect(),
        }
    }

    pub fn teclas(&self, a: Acao) -> Vec<Tecla> {
        match self.mudadas.get(&a) {
            Some(v) => v.clone(),
            None => Self::padrao(a),
        }
    }

    pub fn mudou(&self, a: Acao) -> bool {
        self.mudadas.contains_key(&a)
    }

    pub fn alguma_mudou(&self) -> bool {
        !self.mudadas.is_empty()
    }

    pub fn bate(&self, a: Acao, k: &Keystroke) -> bool {
        !self.capturando && self.valendo(a).iter().any(|(t, tol, _)| bate_tecla(t, *tol, k))
    }

    /// As teclas para mostrar ("Ctrl+` ou Ctrl+J"); vazio sem tecla.
    pub fn rotulo(&self, a: Acao) -> String {
        let v: Vec<String> = self.valendo(a).into_iter().filter(|(_, _, oculta)| !oculta).map(|(t, _, _)| t.mostrar()).collect();
        match v.as_slice() {
            [] => String::new(),
            [um] => um.clone(),
            [resto @ .., ultimo] => trf!("{teclas} ou {ultima}", teclas = resto.join(", "), ultima = ultimo),
        }
    }

    /// Troca as teclas da ação (igual ao padrão: volta ao padrão).
    pub fn definir(&mut self, a: Acao, teclas: Vec<Tecla>) {
        let mut vistas: Vec<Tecla> = Vec::new();
        for t in teclas {
            if !vistas.contains(&t) {
                vistas.push(t);
            }
        }
        if vistas == Self::padrao(a) {
            self.mudadas.remove(&a);
        } else {
            self.mudadas.insert(a, vistas);
        }
    }

    pub fn voltar_ao_padrao(&mut self, a: Acao) {
        self.mudadas.remove(&a);
    }

    pub fn voltar_todos(&mut self) {
        self.mudadas.clear();
    }

    /// As outras ações que já pegam a tecla `t` onde a ação `a` vale.
    pub fn conflitos(&self, a: Acao, t: &Tecla) -> Vec<Acao> {
        let ctx = a.def().contexto;
        DEFS.iter().filter(|d| d.acao != a && d.contexto.sobrepoe(ctx) && self.teclas(d.acao).iter().any(|x| x.colide(t))).map(|d| d.acao).collect()
    }

    /// Tira a tecla `t` da ação (a que estava em conflito).
    pub fn tirar_tecla(&mut self, a: Acao, t: &Tecla) {
        let v: Vec<Tecla> = self.teclas(a).into_iter().filter(|x| !x.colide(t)).collect();
        self.definir(a, v);
    }

    /// Grava o arquivo (só o que difere do padrão; sem nada, apaga o arquivo).
    pub fn gravar(&self) -> std::io::Result<()> {
        let Some(arq) = &self.arquivo else { return Ok(()) };
        gravar(arq, &self.mudadas)
    }
}

// ---------------------------------------------------------------- o arquivo

#[derive(serde::Serialize, serde::Deserialize)]
struct Entrada {
    acao: String,
    #[serde(default)]
    tecla: String,
}

/// Lê o arquivo: as teclas de cada ação mudada e o aviso do que não deu para ler. Sem arquivo: nada mudado, sem aviso.
/// JSON inválido: tudo no padrão, com o aviso. Uma entrada com ação ou tecla desconhecida fica de fora (com o aviso).
pub fn ler(arquivo: &Path) -> (HashMap<Acao, Vec<Tecla>>, Option<String>) {
    let Ok(texto) = std::fs::read_to_string(arquivo) else { return (HashMap::new(), None) };
    ler_texto(&texto, &arquivo.display().to_string())
}

pub fn ler_texto(texto: &str, nome: &str) -> (HashMap<Acao, Vec<Tecla>>, Option<String>) {
    if texto.trim().is_empty() {
        return (HashMap::new(), None);
    }
    let entradas: Vec<Entrada> = match serde_json::from_str(texto) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("atalhos: {nome} inválido ({e}); valem os padrão");
            return (HashMap::new(), Some(trf!("O arquivo {arquivo} não é válido ({erro}): valem os atalhos padrão.", arquivo = nome, erro = e)));
        }
    };
    let mut mudadas: HashMap<Acao, Vec<Tecla>> = HashMap::new();
    let mut ruins = Vec::new();
    for e in entradas {
        let Some(a) = Acao::do_id(e.acao.trim()) else {
            ruins.push(e.acao.clone());
            continue;
        };
        let lista = mudadas.entry(a).or_default();
        if e.tecla.trim().is_empty() {
            continue;
        }
        match Tecla::ler(&e.tecla) {
            // as feitas à mão pegam uma combinação só; as sequências ficam para as do editor
            Some(t) if t.0.len() == 1 || matches!(a.def().tipo, Tipo::Gpui { .. }) => {
                if !lista.contains(&t) {
                    lista.push(t);
                }
            }
            _ => ruins.push(format!("{} = {}", e.acao, e.tecla)),
        }
    }
    let aviso = (!ruins.is_empty()).then(|| {
        log::warn!("atalhos: entradas ignoradas em {nome}: {ruins:?}");
        trf!("Entradas ignoradas em {arquivo}: {entradas}", arquivo = nome, entradas = ruins.join(", "))
    });
    (mudadas, aviso)
}

/// O texto do arquivo: uma entrada por tecla, na ordem da lista; a ação sem tecla, com `"tecla": ""`.
pub fn texto_do_arquivo(mudadas: &HashMap<Acao, Vec<Tecla>>) -> String {
    let mut v = Vec::new();
    for d in DEFS {
        let Some(teclas) = mudadas.get(&d.acao) else { continue };
        if teclas.is_empty() {
            v.push(Entrada { acao: d.id.into(), tecla: String::new() });
        }
        for t in teclas {
            v.push(Entrada { acao: d.id.into(), tecla: t.texto() });
        }
    }
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| "[]".into())
}

/// Grava de uma vez (temporário + rename); sem nada mudado, apaga o arquivo.
pub fn gravar(arquivo: &Path, mudadas: &HashMap<Acao, Vec<Tecla>>) -> std::io::Result<()> {
    if mudadas.is_empty() {
        return match std::fs::remove_file(arquivo) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(d) = arquivo.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = arquivo.with_extension("json.tmp");
    std::fs::write(&tmp, texto_do_arquivo(mudadas))?;
    std::fs::rename(&tmp, arquivo)
}

// ---------------------------------------------------------------- para quem usa

/// Os atalhos de agora (sem o global, os padrão).
pub fn de(cx: &App) -> &Atalhos {
    cx.try_global::<Atalhos>().unwrap_or_else(|| padrao_vazio())
}

/// A tecla do evento é a da ação?
pub fn bate(cx: &App, a: Acao, k: &Keystroke) -> bool {
    de(cx).bate(a, k)
}

/// As teclas da ação para mostrar ("Ctrl+Shift+5"; vazio sem tecla).
pub fn rotulo(cx: &App, a: Acao) -> String {
    de(cx).rotulo(a)
}

/// O texto com a tecla entre parênteses no fim ("Abrir o Git (Ctrl+Shift+G)"); sem tecla, só o texto.
pub fn com_tecla(cx: &App, texto: &str, a: Acao) -> String {
    match rotulo(cx, a) {
        r if r.is_empty() => texto.to_string(),
        r => format!("{texto} ({r})"),
    }
}

/// A tecla para pôr no meio de um texto ("{tecla} liga e desliga"): sem tecla, "sem tecla".
pub fn tecla_no_texto(cx: &App, a: Acao) -> String {
    match rotulo(cx, a) {
        r if r.is_empty() => tr!("(sem tecla)").to_string(),
        r => r,
    }
}

/// Troca os `{id_da_acao}` do texto (com `_` no lugar do ponto: `{ide_quick_open}`) pela tecla de agora.
pub fn trocar_marcadores(texto: &str, cx: &App) -> String {
    if !texto.contains('{') {
        return texto.to_string();
    }
    let mut s = texto.to_string();
    for d in DEFS {
        let marca = format!("{{{}}}", d.id.replace('.', "_"));
        if s.contains(&marca) {
            s = s.replace(&marca, &tecla_no_texto(cx, d.acao));
        }
    }
    s
}

/// O microfone grava enquanto a tecla dele fica apertada: soltar esta tecla para?
pub fn solta_a_do_microfone(cx: &App, tecla_solta: &str) -> bool {
    de(cx).valendo(Acao::Microfone).iter().any(|(t, _, _)| t.0.last().is_some_and(|c| c.tecla == tecla_solta.to_lowercase()))
}

/// Liga o registro: lê `<dados>/atalhos.json`, passa os atalhos do terminal ao terminal e liga as ações do editor.
/// Chamar uma vez, depois do `gpui_kit::init`.
pub fn iniciar(cx: &mut App) {
    iniciar_com(Atalhos::do_arquivo(arquivo_padrao()), cx);
}

/// Como `iniciar`, com os atalhos dados (os testes usam um arquivo numa pasta temporária).
pub fn iniciar_com(atalhos: Atalhos, cx: &mut App) {
    cx.set_global(atalhos);
    cx.set_global(terminal::AtalhosDoTerminal(Rc::new(|k, cx| {
        use terminal::teclas::Atalho;
        let a = de(cx);
        if a.bate(Acao::TerminalBuscar, k) {
            Some(Atalho::Buscar)
        } else if a.bate(Acao::TerminalCopiar, k) {
            Some(Atalho::Copiar)
        } else if a.bate(Acao::TerminalColar, k) {
            Some(Atalho::Colar)
        } else if a.bate(Acao::TerminalPaginaAcima, k) {
            Some(Atalho::PaginaAcima)
        } else if a.bate(Acao::TerminalPaginaAbaixo, k) {
            Some(Atalho::PaginaAbaixo)
        } else if a.capturando {
            None
        } else {
            terminal::teclas::atalho_fixo(k)
        }
    })));
    aplicar_no_keymap(cx);
}

/// Muda os atalhos (pela tela das Configurações): grava, religa as do editor e redesenha as janelas (as dicas e a
/// Ajuda mostram a tecla nova). Sem o global (testes que não ligaram), liga um sem arquivo.
pub fn mudar(cx: &mut App, f: impl FnOnce(&mut Atalhos)) {
    let mut a = de(cx).clone();
    f(&mut a);
    if let Err(e) = a.gravar() {
        log::warn!("atalhos: não gravou {:?}: {e}", a.arquivo);
        a.aviso = Some(trf!("Não deu para gravar os atalhos: {erro}", erro = e));
    }
    cx.set_global(a);
    aplicar_no_keymap(cx);
    cx.refresh_windows();
}

/// Liga a captura (nenhum atalho dispara enquanto a tela espera a combinação) ou desliga.
pub fn capturar(cx: &mut App, sim: bool) {
    if de(cx).capturando != sim {
        let mut a = de(cx).clone();
        a.capturando = sim;
        cx.set_global(a);
    }
}

/// A marca das ligações do registro no keymap da GPUI (para tirar e pôr de novo a cada mudança).
const MARCA: KeyBindingMetaIndex = KeyBindingMetaIndex(0x0E5C_A7A1);

/// Põe no keymap as ações da GPUI com as teclas de agora: tira as que o registro ligou antes e liga de novo; para as do
/// gpui-kit que mudaram, desliga a padrão dele (`Unbind`).
fn aplicar_no_keymap(cx: &mut App) {
    let atalhos = de(cx).clone();
    let mut novas: Vec<KeyBinding> = Vec::new();
    for d in DEFS {
        let Tipo::Gpui { acao, contexto, do_kit } = d.tipo else { continue };
        let pred = KeyBindingContextPredicate::parse(contexto).ok().map(Rc::new);
        let mudou = atalhos.mudou(d.acao);
        if do_kit && !mudou {
            continue;
        }
        if do_kit {
            let nome = acao().name();
            for p in d.padrao {
                novas.push(KeyBinding::new(p.tecla, gpui::Unbind(nome.into()), Some(contexto)).with_meta(MARCA));
            }
        }
        for t in atalhos.teclas(d.acao) {
            match KeyBinding::load(&t.texto(), acao(), pred.clone(), false, None, cx) {
                Ok(b) => novas.push(b.with_meta(MARCA)),
                Err(e) => log::warn!("atalhos: {} não liga {}: {e:?}", d.id, t.texto()),
            }
        }
    }
    let keymap = cx.key_bindings();
    {
        let mut km = keymap.borrow_mut();
        let resto: Vec<KeyBinding> = km.bindings().filter(|b| b.meta() != Some(MARCA)).cloned().collect();
        km.clear();
        km.add_bindings(resto);
        km.add_bindings(novas);
    }
    cx.refresh_windows();
}

// ---------------------------------------------------------------- o que não dá para usar

/// Por que a combinação não pode ser atalho da ação (o sistema a pega antes, ou ela escreveria texto num campo, ou o
/// Ctrl+C de interromper o programa do terminal deixaria de chegar a ele); `None`: pode.
pub fn reservada(t: &Tecla, a: Acao) -> Option<&'static str> {
    let ctx = a.def().contexto;
    let [c] = t.0.as_slice() else { return None };
    let c = c.canonica();
    if c.plataforma {
        return Some(tr!("o sistema usa as combinações com a tecla do Windows."));
    }
    let sistema = ["alt-f4", "alt-tab", "alt-shift-tab", "ctrl-alt-delete", "ctrl-escape", "ctrl-shift-escape", "alt-escape", "alt-space", "printscreen"];
    if sistema.iter().filter_map(|s| Combinacao::ler(s)).any(|s| s.canonica() == c) {
        return Some(tr!("o sistema pega esta combinação antes do app."));
    }
    if matches!(ctx, Contexto::Global | Contexto::Terminal | Contexto::Conversa) && c.ctrl && !c.alt && !c.shift && c.tecla == "c" {
        return Some(tr!("o Ctrl+C vai ao programa do terminal (interromper) e copia a seleção."));
    }
    // sem Ctrl nem Alt, uma tecla que escreve só serve na janela (fora de campos)
    let escreve = c.tecla.chars().count() == 1 || c.tecla == "space";
    if !c.ctrl && !c.alt && escreve && ctx != Contexto::Janela {
        return Some(tr!("sem Ctrl ou Alt, esta tecla escreveria texto; só as da janela (fora de campos) podem."));
    }
    None
}

/// A tecla deixaria de ir ao programa do terminal (o Claude Code, o shell) com o foco num terminal?
pub fn tira_do_terminal(t: &Tecla, a: Acao) -> bool {
    let ctx = a.def().contexto;
    let [c] = t.0.as_slice() else { return false };
    matches!(ctx, Contexto::Global | Contexto::Terminal) && (c.ctrl || c.alt) && !(c.tecla.starts_with('f') && c.tecla.len() > 1)
}
