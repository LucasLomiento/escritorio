//! A IDE do centro (port de `client/src/ide/ide.ts` e `server/ide/workspace.ts`): a leitura da pasta da sala (listar,
//! ler, a trava de caminho), o git (`git.rs`), a escrita (`escrita.rs`) e a vista (`vista.rs`).
//! Tudo preso à pasta da sala: nada abre ou grava fora dela.

use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, svg, AnyElement, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// Texto até este tamanho abre no editor; acima, só o aviso (como no app original).
pub const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;
/// Entradas por pasta (acima disso a lista vem cortada).
pub const MAX_DIR_ENTRIES: usize = 5000;
/// Pastas que não valem a pena abrir sozinhas: aparecem esmaecidas e fechadas.
pub const HEAVY_DIRS: [&str; 16] =
    ["node_modules", ".venv", "venv", "__pycache__", "dist", "build", "target", ".next", ".nuxt", ".cache", "coverage", ".turbo", ".svelte-kit", "vendor", ".gradle", ".idea"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Pasta,
    Arquivo,
    Link,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entrada {
    pub nome: String,
    /// Caminho relativo à raiz, com "/".
    pub caminho: String,
    pub tipo: Tipo,
    pub pesada: bool,
}

/// Caminho relativo seguro: sem NUL, sem absoluto, sem sair da raiz.
pub fn relativo_seguro(rel: &str) -> Option<String> {
    if rel.contains('\0') {
        return None;
    }
    let r = rel.replace('\\', "/");
    let r = r.trim_start_matches("./");
    if r.is_empty() || r == "." {
        return Some(String::new());
    }
    if Path::new(r).is_absolute() {
        return None;
    }
    let mut partes: Vec<&str> = Vec::new();
    for c in Path::new(r).components() {
        match c {
            Component::Normal(p) => partes.push(p.to_str()?),
            Component::CurDir => {}
            Component::ParentDir => {
                partes.pop()?;
            }
            _ => return None,
        }
    }
    Some(partes.join("/"))
}

fn dentro(raiz: &Path, p: &Path) -> bool {
    p == raiz || p.starts_with(raiz)
}

/// Caminho real de algo dentro da raiz (seguindo links, que também precisam ficar dentro).
/// O arquivo de uma aba: dentro da sala (relativo, com a trava de sempre) ou avulso (caminho absoluto de um arquivo que
/// existe, aberto por um link de fora da sala). Só a aba usa isto (ler, salvar, a versão no disco); criar, renomear,
/// apagar e mover continuam presos à pasta da sala.
pub fn resolver_aba(raiz: &Path, caminho: &str) -> Option<PathBuf> {
    if nucleo::caminhos::e_absoluto(caminho) && !caminho.contains('\0') {
        let real = std::fs::canonicalize(caminho).ok()?;
        return real.is_file().then_some(real);
    }
    resolver_dentro(raiz, caminho)
}

pub fn resolver_dentro(raiz: &Path, rel: &str) -> Option<PathBuf> {
    let r = relativo_seguro(rel)?;
    let raiz_real = std::fs::canonicalize(raiz).ok()?;
    let real = std::fs::canonicalize(raiz_real.join(&r)).ok()?;
    dentro(&raiz_real, &real).then_some(real)
}

/// Comparação de nomes como o `Intl.Collator('pt-BR', { numeric: true, sensitivity: 'base' })`.
pub fn comparar_nomes(a: &str, b: &str) -> std::cmp::Ordering {
    let chave = |s: &str| -> Vec<(u8, String, u64)> {
        let base = crate::modelo::normalize_search(s);
        let mut out = Vec::new();
        let mut num = String::new();
        let mut txt = String::new();
        for ch in base.chars() {
            if ch.is_ascii_digit() {
                if !txt.is_empty() {
                    out.push((1, std::mem::take(&mut txt), 0));
                }
                num.push(ch);
            } else {
                if !num.is_empty() {
                    out.push((0, String::new(), num.parse().unwrap_or(u64::MAX)));
                    num.clear();
                }
                txt.push(ch);
            }
        }
        if !txt.is_empty() {
            out.push((1, txt, 0));
        }
        if !num.is_empty() {
            out.push((0, String::new(), num.parse().unwrap_or(u64::MAX)));
        }
        out
    };
    chave(a).cmp(&chave(b))
}

/// As entradas de uma pasta: pastas primeiro, nomes em ordem natural, sem `.git`.
pub fn listar(raiz: &Path, rel: &str) -> Option<(Vec<Entrada>, bool)> {
    let real = resolver_dentro(raiz, rel)?;
    let raiz_real = std::fs::canonicalize(raiz).ok()?;
    let base = relativo_seguro(rel)?;
    let mut out = Vec::new();
    for d in std::fs::read_dir(&real).ok()?.flatten() {
        let nome = d.file_name().to_string_lossy().to_string();
        if nome == ".git" {
            continue;
        }
        let caminho = if base.is_empty() { nome.clone() } else { format!("{base}/{nome}") };
        let Ok(ft) = d.file_type() else { continue };
        let mut tipo = if ft.is_dir() { Tipo::Pasta } else { Tipo::Arquivo };
        if ft.is_symlink() {
            tipo = match std::fs::canonicalize(d.path()) {
                Ok(alvo) if dentro(&raiz_real, &alvo) => {
                    if alvo.is_dir() {
                        Tipo::Pasta
                    } else {
                        Tipo::Arquivo
                    }
                }
                _ => Tipo::Link,
            };
        } else if !ft.is_dir() && !ft.is_file() {
            continue;
        }
        let pesada = tipo == Tipo::Pasta && HEAVY_DIRS.contains(&nome.as_str());
        out.push(Entrada { nome, caminho, tipo, pesada });
    }
    out.sort_by(|a, b| match ((a.tipo == Tipo::Pasta), (b.tipo == Tipo::Pasta)) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => comparar_nomes(&a.nome, &b.nome),
    });
    let cortada = out.len() > MAX_DIR_ENTRIES;
    out.truncate(MAX_DIR_ENTRIES);
    Some((out, cortada))
}

/// Conteúdo vira texto se não tiver NUL no começo e for UTF-8 quase todo válido.
pub fn parece_binario(buf: &[u8]) -> bool {
    let n = buf.len().min(8000);
    if buf[..n].contains(&0) {
        return true;
    }
    let txt = String::from_utf8_lossy(&buf[..n]);
    let ruins = txt.chars().filter(|&c| c == '\u{FFFD}').count();
    ruins > n / 50
}

pub fn tamanho(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let kb = n as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{kb:.1} KB");
    }
    format!("{:.1} MB", kb / 1024.0)
}

pub enum Conteudo {
    Texto(String),
    Grande(u64),
    Binario(u64),
}

pub fn ler(raiz: &Path, rel: &str) -> Option<Conteudo> {
    let real = resolver_aba(raiz, rel)?;
    let meta = std::fs::metadata(&real).ok()?;
    if meta.len() > MAX_TEXT_BYTES {
        return Some(Conteudo::Grande(meta.len()));
    }
    let buf = std::fs::read(&real).ok()?;
    if parece_binario(&buf) {
        return Some(Conteudo::Binario(meta.len()));
    }
    Some(Conteudo::Texto(String::from_utf8_lossy(&buf).into_owned()))
}

/// Nome da linguagem para o realce (pela extensão ou pelo nome do arquivo).
pub fn linguagem(caminho: &str) -> &'static str {
    let nome = caminho.rsplit('/').next().unwrap_or(caminho).to_lowercase();
    match nome.as_str() {
        "makefile" | "gnumakefile" => return "make",
        "dockerfile" => return "bash",
        "cargo.lock" => return "toml",
        _ => {}
    }
    let ext = nome.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "json" | "jsonc" | "json5" => "json",
        "md" | "markdown" | "mdx" => "markdown",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "sh" | "bash" | "zsh" => "bash",
        "py" => "python",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "cc" | "hpp" | "cxx" => "cpp",
        "css" | "scss" => "css",
        "html" | "htm" => "html",
        "sql" => "sql",
        "lua" => "lua",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "rb" => "ruby",
        "php" => "php",
        "swift" => "swift",
        "zig" => "zig",
        "diff" | "patch" => "diff",
        "gd" => "text",
        _ => "text",
    }
}

pub fn nome_da_linguagem(l: &str) -> &'static str {
    match l {
        "rust" => "Rust",
        "typescript" => "TypeScript",
        "tsx" => "TSX",
        "javascript" => "JavaScript",
        "json" => "JSON",
        "markdown" => "Markdown",
        "toml" => "TOML",
        "yaml" => "YAML",
        "bash" => "Shell",
        "python" => "Python",
        "go" => "Go",
        "css" => "CSS",
        "html" => "HTML",
        "sql" => "SQL",
        _ => tr!("Texto"),
    }
}

// ---------------------------------------------------------------- a vista

// o ▶: o que roda cada arquivo, o que está rodando e o servidor ao vivo das páginas
mod ao_vivo;
pub mod busca;
pub mod escrita;
pub mod execucoes;
pub mod git;
pub mod git_acoes;
pub mod git_clonar;
pub mod git_remotos;
pub mod github;
// a aba Git: as leituras (o grafo, a busca, comparar, o histórico do arquivo, o blame) e o que reescreve
pub mod git_grafo;
pub mod git_reescrever;
pub mod git_trechos;
pub mod historico_local;
pub mod icones;
pub mod rodar;
pub mod visor3d;
pub(crate) mod vista;
#[cfg(test)]
pub(crate) use vista::testes_arrasto;

pub use vista::{agente_do_id, id_da_conversa, iniciar_linguagens, MostrarAssinatura, RenomearSimbolo, mudar_rigor_python, pontuar, rigor_python_do_vscode, texto_da_mencao, ArrastoAba, Fechada, Ide, PedidoConversa, DE_FORA, DE_PAINEL};
pub(crate) use vista::comandos_editor as comandos;
pub use vista::esquecer_projeto;

/// Um arquivo da árvore sendo arrastado (para o terminal: o caminho vai colado nele).
#[derive(Clone, Debug)]
pub struct ArrastoArquivo {
    pub caminho: std::path::PathBuf,
    /// Saindo da janela vira um arrasto do sistema (Nautilus, Slack…) com estes arquivos: a seleção, se o item faz
    /// parte dela; senão, só ele.
    pub todos: Vec<std::path::PathBuf>,
    /// Arrastado da árvore da IDE: a pasta da sala e os itens (relativos a ela), para mover ou copiar soltando numa
    /// pasta da mesma árvore (`ide/vista/arvore_arrasto.rs`). Das Alterações, None.
    pub da_arvore: Option<(std::path::PathBuf, Vec<String>)>,
}

/// O que segue o mouse durante o arrasto: o nome do arquivo.
pub struct FantasmaArquivo {
    pub nome: String,
}

impl gpui::Render for FantasmaArquivo {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{div, px, ParentElement, Styled};
        let t = cx.global::<crate::tema::Tema>();
        div().px(px(10.)).py(px(4.)).rounded(px(6.)).bg(t.elevado).opacity(0.9).text_size(px(12.5)).text_color(t.texto).child(self.nome.clone())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn caminho_seguro() {
        assert_eq!(relativo_seguro("a/./b").as_deref(), Some("a/b"));
        assert_eq!(relativo_seguro("a/../b").as_deref(), Some("b"));
        assert_eq!(relativo_seguro("../fora"), None);
        assert_eq!(relativo_seguro("/etc/passwd"), None);
        assert_eq!(relativo_seguro("").as_deref(), Some(""));
    }

    #[test]
    fn ordem_natural_e_pastas_primeiro() {
        let dir = std::env::temp_dir().join(format!("escritorio-rs-ide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        for f in ["arq10.txt", "arq2.txt", "Ábaco.md"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let (l, cortada) = listar(&dir, "").unwrap();
        let nomes: Vec<&str> = l.iter().map(|e| e.nome.as_str()).collect();
        assert_eq!(nomes, vec!["node_modules", "src", "Ábaco.md", "arq2.txt", "arq10.txt"]);
        assert!(l[0].pesada);
        assert!(!cortada);
        assert!(listar(&dir, "../").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn binario_e_tamanho() {
        assert!(parece_binario(b"abc\0def"));
        assert!(!parece_binario("olá, mundo".as_bytes()));
        assert_eq!(tamanho(1024 + 512), "1.5 KB");
        assert_eq!(linguagem("src/main.rs"), "rust");
        assert_eq!(linguagem("Makefile"), "make");
    }
}
