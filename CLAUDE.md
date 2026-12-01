# Escritório em Rust — para agentes de IA

O Escritório: um escritório em pixel art com os agentes do Claude Code, uma IDE e o terminal de cada sessão na mesma
janela. Interface em GPUI + gpui-kit; terminal com `alacritty_terminal`. As sessões abrem só no terminal (o Claude Code
de verdade). Como é feito em `docs/PLANO.md`; o que já existe e o que falta em `docs/INVENTARIO.md`.

Regras:

- **`~/.claude` só é lido.** Nunca escrever nem apagar nada lá; o app não instala hook no Claude Code (os plugins de
  `plugins/` são opcionais e o instalador só os oferece).
- **Nada sai do computador.** Sem chamadas a serviços externos, telemetria, checagem de versão nem login.
- Dados do app em `~/.local/share/escritorio-rs` e `$XDG_RUNTIME_DIR/escritorio-rs`; nos testes, uma pasta de dados
  separada (`XDG_DATA_HOME=target/teste/...`).
- Processo se encerra só pelo PID, nunca por nome ou padrão de texto.
- Texto visível em português (as traduções vêm depois).
- Antes de terminar: `cargo build`, `cargo test` e `cargo clippy` sem erro.
