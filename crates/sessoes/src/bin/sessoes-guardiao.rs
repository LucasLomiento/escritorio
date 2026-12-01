//! Guardião para os testes de integração do crate (no app, o próprio `escritorio-rs guardiao ...`).

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    sessoes::guardiao::rodar(&args);
}
