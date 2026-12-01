//! Avisos na saída de erro (o `server/log.ts` do app original, no mínimo): `aviso` sempre, `aviso_uma_vez` uma vez por
//! chave (até `esquecer`). Sem conteúdo de transcript nem credenciais nos textos.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

static AVISADOS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub(crate) fn aviso(texto: &str) {
    eprintln!("[escritorio] {texto}");
}

/// Escreve o aviso uma vez só por chave.
pub(crate) fn aviso_uma_vez(chave: &str, texto: &str) {
    let mut vistos = AVISADOS.lock().unwrap_or_else(|e| e.into_inner());
    if vistos.insert(chave.to_string()) {
        aviso(texto);
    }
}

/// Permite que a chave volte a ser avisada (o problema foi resolvido).
pub(crate) fn esquecer(chave: &str) {
    AVISADOS.lock().unwrap_or_else(|e| e.into_inner()).remove(chave);
}

#[cfg(test)]
pub(crate) fn foi_avisado(chave: &str) -> bool {
    AVISADOS.lock().unwrap_or_else(|e| e.into_inner()).contains(chave)
}
