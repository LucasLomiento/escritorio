//! Os panics do app ficam em `<dados>/panico.txt` (a mensagem, o lugar, a thread e o backtrace, com data e hora),
//! anexados, com o arquivo limitado em tamanho. No Windows, um panic dentro do wndproc da GPUI não desenrola pela FFI
//! e vira um abort (0xc0000409) sem mensagem nenhuma: este arquivo é o que sobra para saber onde foi. Nada sai do
//! computador. Depois de gravar, o hook anterior (o padrão, que escreve no stderr) roda como sempre.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Passou disso, o arquivo fica só com a metade mais nova antes de anexar.
const LIMITE: u64 = 512 * 1024;

/// O arquivo dos panics na pasta de dados do app.
pub fn arquivo() -> PathBuf {
    nucleo::Config::padrao().dados.join("panico.txt")
}

/// Liga o registro (logo no começo do `main`, antes de qualquer thread).
pub fn instalar() {
    let arquivo = arquivo();
    let anterior = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let msg = payload.downcast_ref::<&str>().copied().or_else(|| payload.downcast_ref::<String>().map(String::as_str)).unwrap_or("(sem mensagem)");
        let local = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "(sem local)".into());
        let thread = std::thread::current();
        let data = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f %z").to_string();
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let texto = relato(&data, thread.name().unwrap_or("(sem nome)"), msg, &local, &bt);
        // um erro ao gravar não pode virar outro panic aqui dentro
        let _ = gravar(&arquivo, &texto, LIMITE);
        anterior(info);
    }));
}

/// Um registro do arquivo.
fn relato(data: &str, thread: &str, msg: &str, local: &str, backtrace: &str) -> String {
    format!(
        "=== {data} · escritorio-rs {} · pid {} · thread {thread}\n{msg}\nem {local}\n{}\n\n",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        backtrace.trim_end()
    )
}

/// Anexa `texto` ao arquivo; se passaria de `limite`, antes guarda só a metade final (a partir de um registro inteiro).
fn gravar(arquivo: &Path, texto: &str, limite: u64) -> std::io::Result<()> {
    if let Some(p) = arquivo.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tamanho = std::fs::metadata(arquivo).map(|m| m.len()).unwrap_or(0);
    if tamanho + texto.len() as u64 > limite {
        let antigo = std::fs::read(arquivo).unwrap_or_default();
        let corte = antigo.len().saturating_sub((limite / 2) as usize);
        // do próximo registro em diante (o "===" no começo da linha); sem nenhum, fica vazio
        let resto = antigo[corte..].windows(4).position(|w| w == b"\n===").map(|i| &antigo[corte + i + 1..]).unwrap_or(&[]);
        std::fs::write(arquivo, resto)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(arquivo)?;
    f.write_all(texto.as_bytes())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn relato_com_mensagem_local_e_backtrace() {
        let r = relato("2026-12-07 10:00:00.000 -0300", "main", "byte index 3 is not a char boundary", "crates/app/src/x.rs:1:2", "0: a\n1: b\n");
        assert!(r.starts_with("=== 2026-12-07 10:00:00.000 -0300 · escritorio-rs "));
        assert!(r.contains("thread main\nbyte index 3 is not a char boundary\nem crates/app/src/x.rs:1:2\n0: a\n1: b\n\n"));
    }

    #[test]
    fn anexa_e_limita_o_tamanho() {
        let d = tempfile::tempdir().unwrap();
        let arq = d.path().join("sub").join("panico.txt");
        let um = |n: usize| relato("data", "t", &format!("panic {n}"), "x.rs:1:1", &"quadro\n".repeat(20));
        gravar(&arq, &um(1), 4096).unwrap();
        gravar(&arq, &um(2), 4096).unwrap();
        let s = std::fs::read_to_string(&arq).unwrap();
        assert!(s.contains("panic 1") && s.contains("panic 2"));
        for n in 3..60 {
            gravar(&arq, &um(n), 4096).unwrap();
        }
        let s = std::fs::read_to_string(&arq).unwrap();
        assert!(s.len() as u64 <= 4096, "{}", s.len());
        // começa num registro inteiro e o último está lá; os primeiros saíram
        assert!(s.starts_with("=== "));
        assert!(s.contains("panic 59") && !s.contains("panic 1\n"));
    }
}
