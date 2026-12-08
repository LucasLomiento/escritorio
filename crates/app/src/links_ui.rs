//! Links na interface (port de `client/src/ui/caminhos-conversa.ts` e `ptylinks.ts`): endereços da web abrem no
//! navegador do sistema; caminhos de arquivo ou pasta que existem abrem na IDE do centro (a janela principal atende).
//! Na conversa, o trecho vira link ao passar o mouse (sublinhado); no terminal, também.

use gpui::{App, Global, Window};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Abre um caminho absoluto na IDE, com a linha e a coluna; `false` se não é de nenhuma sala.
pub type AbreCaminho = Rc<dyn Fn(PathBuf, Option<(u32, u32)>, &mut App) -> bool>;

/// Quem abre um caminho (absoluto) na IDE, com a linha e a coluna: a janela principal. `false` se não é de nenhuma
/// sala.
pub struct AbrirNaIde(pub AbreCaminho);

impl Global for AbrirNaIde {}

pub fn abrir_caminho(abs: PathBuf, pos: Option<(u32, u32)>, cx: &mut App) -> bool {
    match cx.try_global::<AbrirNaIde>().map(|g| g.0.clone()) {
        Some(f) => f(abs, pos, cx),
        None => false,
    }
}

/// Quem abre o diff do git de um arquivo (absoluto) na IDE, como o clique numa edição da conversa: a janela principal.
/// Sem diff, abre o arquivo na linha e coluna. `false` se não abriu.
pub struct AbrirDiffNaIde(pub AbreCaminho);

impl Global for AbrirDiffNaIde {}

/// Abre o diff do arquivo na IDE (sem quem atenda o diff, abre o arquivo).
pub fn abrir_diff(abs: PathBuf, pos: Option<(u32, u32)>, cx: &mut App) -> bool {
    match cx.try_global::<AbrirDiffNaIde>().map(|g| g.0.clone()) {
        Some(f) => f(abs, pos, cx),
        None => abrir_caminho(abs, pos, cx),
    }
}

pub fn casa() -> Option<PathBuf> {
    Some(PathBuf::from(nucleo::caminhos::casa()))
}

thread_local! {
    /// Se o caminho existe (e se é pasta), com a hora da consulta: a conversa redesenha muito.
    static EXISTE: RefCell<HashMap<PathBuf, (Option<bool>, Instant)>> = RefCell::new(HashMap::new());
    /// O link sob o mouse na conversa: (id do texto, índice do trecho).
    static SOB_MOUSE: RefCell<Option<(u64, usize)>> = const { RefCell::new(None) };
}

/// O caminho existe? Some(true) = pasta. Guardado por 5 s.
pub fn existe(p: &Path) -> Option<bool> {
    EXISTE.with(|m| {
        let mut m = m.borrow_mut();
        if let Some((v, em)) = m.get(p)
            && em.elapsed() < Duration::from_secs(5) {
                return *v;
            }
        if m.len() > 4000 {
            m.clear();
        }
        let v = std::fs::metadata(p).ok().map(|x| x.is_dir());
        m.insert(p.to_path_buf(), (v, Instant::now()));
        v
    })
}

/// Um caminho escrito (relativo a `cwd`, absoluto ou com ~/) que existe, em qualquer lugar do sistema: dentro de uma
/// sala abre na IDE dela; fora, numa aba avulsa (pasta, no gerenciador de arquivos).
pub fn caminho_valido(texto: &str, cwd: &Path) -> Option<(PathBuf, Option<(u32, u32)>)> {
    let casa = casa();
    let (abs, pos) = terminal::links::resolver(texto, cwd, casa.as_deref())?;
    // a raiz sozinha ("/") não vale como link
    abs.parent()?;
    existe(&abs)?;
    Some((abs, pos))
}

/// Abre o que foi clicado: endereço no navegador; caminho na IDE.
pub fn abrir(texto: &str, web: bool, cwd: Option<&Path>, cx: &mut App) {
    if web {
        abrir_endereco(texto);
        return;
    }
    if let Some((abs, pos)) = cwd.and_then(|c| caminho_valido(texto, c)) {
        abrir_caminho(abs, pos, cx);
    }
}

#[cfg(test)]
thread_local! {
    /// Nos testes, os endereços "abertos" ficam aqui: o navegador nunca abre.
    pub static ABERTOS_NO_TESTE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Abre o endereço no navegador fora do clique (veja `terminal::links::abrir_url_em_fundo`).
fn abrir_endereco(u: &str) {
    #[cfg(test)]
    ABERTOS_NO_TESTE.with(|a| a.borrow_mut().push(u.to_string()));
    #[cfg(not(test))]
    terminal::links::abrir_url_em_fundo(u);
}

pub fn sob_mouse() -> Option<(u64, usize)> {
    SOB_MOUSE.with(|s| *s.borrow())
}

/// Muda o link sob o mouse; redesenha a janela se mudou (o sublinhado acompanha).
pub fn definir_sob_mouse(v: Option<(u64, usize)>, window: &mut Window) {
    let mudou = SOB_MOUSE.with(|s| {
        let mut s = s.borrow_mut();
        let m = *s != v;
        *s = v;
        m
    });
    if mudou {
        window.refresh();
    }
}
