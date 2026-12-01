//! Modelo do escritório (port de `server/model/`): salas, nomes, títulos, projetos, agentes guardados, sessões de
//! fora e o [`office::Office`], que junta tudo e monta o [`crate::tipos::OfficeSnapshot`].
//!
//! Os arquivos ficam na pasta de dados DESTE app (`~/.local/share/escritorio-rs` por padrão), nunca na do app original
//! nem em `~/.claude*`. No TS as gravações saem com atraso (timers); aqui quem chama decide quando gravar
//! (a fachada grava o que estiver pendente no fim do ciclo de leitura).

pub mod apelidos;
pub mod guardados;
pub mod nomes;
pub mod office;
pub mod projetos;
pub mod salas;
pub mod salas_fixas;
pub mod sessoes_de_fora;
pub mod titulos;

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde_json::Value;

/// Lê um JSON. `Ok(None)` = o arquivo não existe; `Err` = existe mas está ilegível (texto do erro).
pub(crate) fn ler_json(caminho: &Path) -> Result<Option<Value>, String> {
    match fs::read(caminho) {
        Ok(b) => serde_json::from_str(&String::from_utf8_lossy(&b)).map(Some).map_err(|e| e.to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Grava por cima de forma atômica (arquivo temporário + rename), criando a pasta. `privado` = permissão 0600.
pub(crate) fn gravar_atomico(caminho: &Path, texto: &str, privado: bool) -> io::Result<()> {
    if let Some(pasta) = caminho.parent() {
        fs::create_dir_all(pasta)?;
    }
    let nome = caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = caminho.with_file_name(format!("{nome}.{}.tmp", std::process::id()));
    let mut op = fs::OpenOptions::new();
    op.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if privado {
        use std::os::unix::fs::OpenOptionsExt;
        op.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = privado;
    let mut f = op.open(&tmp)?;
    f.write_all(texto.as_bytes())?;
    drop(f);
    fs::rename(&tmp, caminho)
}

/// `JSON.stringify(v, null, n)` com recuo de `n` espaços (1 ou 2, como nos arquivos do app original).
pub(crate) fn json_recuado(v: &Value, n: usize) -> String {
    let recuo = " ".repeat(n);
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(recuo.as_bytes());
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(v, &mut ser).expect("JSON sempre serializa");
    String::from_utf8(buf).unwrap_or_default()
}

/// `s.replace(/\s+/g, ' ').trim().slice(0, max)` (o corte conta em UTF-16, como no JS).
pub(crate) fn limpar_e_cortar(s: &str, max: usize) -> String {
    let mut out = String::with_capacity(s.len());
    let mut espaco = false;
    for c in s.chars() {
        if crate::js::e_espaco(c) {
            espaco = true;
        } else {
            if espaco && !out.is_empty() {
                out.push(' ');
            }
            espaco = false;
            out.push(c);
        }
    }
    crate::js::corta16(&out, max).to_string()
}
