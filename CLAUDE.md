# Office (antes Crew e Escritório) em Rust — para agentes de IA

O Office (antes Crew e Escritório): um escritório em pixel art com os agentes do Claude Code, uma IDE e o terminal de cada
sessão na mesma janela. Interface em GPUI + gpui-kit; terminal com `alacritty_terminal`. As sessões abrem só no terminal
(o Claude Code de verdade). Como é feito em `docs/PLANO.md`; o que já existe e o que falta em `docs/INVENTARIO.md`. O
nome que aparece é Office; o interno (`escritorio-rs`, `ESCRITORIO_*`, as pastas de dados, os plugins) ficou.

Regras:

- **`~/.claude` só é lido.** Nunca escrever nem apagar nada lá; o app não instala hook no Claude Code (os plugins de
  `plugins/` são opcionais e o instalador só os oferece).
- **Sem telemetria nem login.** O atualizador consulta a release pública do Office no GitHub ao abrir e a cada
  30 minutos (desligável nas Configurações) ou por clique. Sem dados de projetos, sessões ou contas. Só baixa e
  instala após aceite, com verificação de SHA-256. A pasta de atualizações do Windows, se escolhida, é uma segunda
  fonte (a versão mais nova das duas é oferecida).
- Fora das atualizações, o acesso aos serviços continua sob controle do usuário. O git
  com o remoto do usuário (clonar, push, pull, fetch, publicar branch) e o `gh` do usuário (pull requests, issues,
  checks do CI; o programa e a conta dele, se estiver instalado) quando ele pede, com um clique; nunca sozinho em
  segundo plano. O app não guarda token nem faz login: quem autentica é o git e o `gh` do usuário. Outras IAs (o Codex
  CLI e o Antigravity CLI (ou o Gemini CLI) do usuário, e o Nemotron da NVIDIA e as IAs que o usuário cadastrar, pelo
  Codex CLI dele, com a chave numa variável de ambiente que o app não lê nem guarda, se instalados e ligados nas
  Configurações) só pelas ferramentas que o app oferece ao Claude Code (cada chamada passa pela permissão do Claude
  Code) ou numa sessão que o usuário abre com o programa dela; sempre com os programas e as contas do usuário.
- Dados do app em `~/.local/share/escritorio-rs` e `$XDG_RUNTIME_DIR/escritorio-rs`; nos testes, uma pasta de dados
  separada (`XDG_DATA_HOME=target/teste/...`).
- Processo se encerra só pelo PID, nunca por nome ou padrão de texto.
- Texto visível em português dentro de `tr!`/`trf!`/`trn!` (ou `tm!` numa tabela, traduzido com `traducao::traduzir` ao
  mostrar), com a tradução inglesa no catálogo `crates/traducao/en/*.toml` (o teste `cargo test -p traducao` confere).
  Logs, comandos, chaves e textos que o app compara ficam fora.
- Antes de terminar: `cargo build`, `cargo test` e `cargo clippy` sem erro.
