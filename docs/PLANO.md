# Office (antes Crew e Escritório) em Rust: como é feito

Reescrita, do zero e em Rust, de um app em TypeScript + Electron (baseado no Habblaud, de Márcio Junior). A ideia
continua a mesma: um escritório em pixel art com os agentes do Claude Code, uma IDE e o terminal de cada sessão na mesma
janela, lendo tudo direto do `~/.claude`, sem servidor próprio.

## Base

- **Interface:** GPUI (o motor do Zed) com o gpui-kit (componentes, editor com tree-sitter, ícones Lucide). Desenha
  direto na GPU (Vulkan), sem navegador; roda no Wayland e no X11.
- **Terminal:** `alacritty_terminal` (o mesmo que o Zed usa) desenhado pelo GPUI.
- **Um processo para o app:** a interface e a lógica moram juntas (sem servidor HTTP). Os terminais ficam em processos
  guardiões separados (o mesmo binário, `escritorio-rs guardiao`), que sobrevivem ao app fechar; ao abrir de novo, o
  app reencontra os guardiões e retoma a tela.
- **Abertura instantânea:** a última tela fica guardada (`ultima-tela.json`) e é desenhada já; o leitor das sessões
  nasce numa thread de fundo e assume em seguida.

## Crates

| Crate | O que faz |
| --- | --- |
| `app` | A janela: barra lateral, IDE, terminal, painéis, configurações, a portinha dos plugins |
| `nucleo` | Lê o `~/.claude*` (sessões, transcripts, subagentes, shells, uso) e monta o escritório |
| `sessoes` | Abre e guarda as sessões: guardião, pty, retomar, bifurcar, encerrar |
| `terminal` | O terminal (`alacritty_terminal` + GPUI), links, seleção, a parte viva da tela do Claude |
| `grade` | A grade do terminal com o ⚠️ (símbolo + seletor de emoji) em 2 colunas, como o Claude conta; usada pelo `terminal` e pelo guardião (`sessoes`) |
| `arte` | Os bonecos e a mobília em pixel art, desenhados por código |

## Regras

- Pastas próprias: dados em `~/.local/share/escritorio-rs`, guardiões em `$XDG_RUNTIME_DIR/escritorio-rs`.
- `~/.claude` só é lido (sessões, transcripts), nunca escrito nem apagado; o app não instala hook no Claude Code.
- Sem telemetria nem login. O Office consulta a release estável no GitHub sem enviar dados dos projetos ou sessões.
  A busca automática pode ser desligada. O pacote só é baixado depois do aceite, com verificação de SHA-256.
  A portinha dos plugins só atende em 127.0.0.1 e recusa pedidos vindos de navegador.

## Sessões só no terminal

Toda sessão abre no Claude Code de verdade, num terminal do app, e a tela dele ocupa a janela. Os filtros da conversa
("Só prompts", "Sem ferramentas") mostram a conversa filtrada, lida do transcript, em cima, e embaixo só a parte viva da
tela do Claude (`crates/terminal/src/claude.rs`: "trabalhando…", caixa de digitar, perguntas, pedidos de permissão). O
Claude Code 2.1 roda na tela alternativa, então o terminal não guarda o histórico para filtrar: por isso o filtro vem do
transcript. Painéis de tela cheia (como o `/config`) aparecem inteiros.

## Plugins do Claude Code (opcionais)

Em `plugins/`, num catálogo próprio (`escritorio-rs`): o uso do plano (5 h e semana) para os cartões da barra de cima, o
aviso embaixo do prompt quando outra sessão precisa de você, a caixa "Mandar mensagem" do painel do agente e o hook de
permissões (que, nas sessões abertas pelo app, devolve `skip`: o pedido fica no próprio terminal). Eles falam com
`127.0.0.1:$ESCRITORIO_PORT` (padrão 4747); as sessões abertas pelo app levam a porta que a janela conseguiu abrir.

## Desenvolvimento

- `cargo run -p escritorio` (ou `bin/escritorio-rs`, que prefere o `target/release`).
- `cargo test`, `cargo clippy`.
- Telas fixas para fotos: `ESCRITORIO_RS_SNAPSHOT=<snapshot.json>` e `ESCRITORIO_RS_CONVERSA=<conversa.json>`;
  `ESCRITORIO_RS_ABRIR=<agente>`, `ESCRITORIO_RS_ARQUIVO=<arquivo>` e `ESCRITORIO_RS_GAVETA=1` abrem telas ao iniciar.
- Ferramentas de teste em `ferramentas/`: `xtest.c` (clique, arrasto, digitação, tamanho e fechar a janela num Xvfb),
  `claude-tui-falso.mjs` (a tela do Claude Code, falsa, com o plugin de mensagens), `claude-sem-rede.sh` (o Claude Code
  de verdade sem rede), `api-falsa.mjs` (uma API da Anthropic local que responde uma conversa pronta, para ver a tela
  real do Claude: respostas, plano, perguntas) e `ditado-falso/`. Dados de teste em `target/teste/`.
- Mundo de demonstração: `ferramentas/demo/rodar.sh :143 <binário release>` (casa falsa em /home/ana, sem rede);
  `CLAUDE_REAL=1 PEDIDO=...` usa o Claude Code de verdade com a API falsa (`ferramentas/demo/roteiro-api.mjs`: "plano",
  "pergunta", "longa"); `DEMO_PASTA=outra` roda um segundo mundo ao mesmo tempo; `ferramentas/demo/parar.sh` encerra.
- Uma pasta de dados separada para testar sem mexer na sua: `XDG_DATA_HOME=target/teste/dados`.

## Andamento

- **30/11/2026:** base GPUI, barra lateral, avatares em pixel art, conversa, IDE, painel do agente; leitor das sessões
  portado (crate `nucleo`).
- **30/11/2026 (tarde e noite):** terminal de verdade, Novo agente, sessões de fora, projetos, sino, várias janelas, IDE
  com git e diff, Ctrl+P, Meu dia, Histórico de sessões, uso das contas, anexos e ditado (Whisper local), "Mandar
  mensagem".
- **01/12/2026:** sessões só no terminal, filtros sobre a tela do Claude, seleção e links com o Claude pedindo o mouse,
  Ctrl+C copia com seleção, caminhos clicáveis em qualquer lugar, arrastar da IDE para outros programas, abertura
  instantânea, instalador e primeira versão pública (0.1.0).
- **01/12/2026 (0.1.1):** tarefas por projeto (aba Tarefas na IDE, Markdown fora do repositório no formato do Tasks do
  Obsidian, o Claude das sessões abertas aqui sabe da lista), abas dos terminais da sala na janela, seleção e cópia da
  conversa filtrada, e o mouse com filtro ligado mandando ao Claude a linha certa.
- **01/12/2026 (0.1.2):** sons e notificações ligados de saída (o sino e a notificação de "precisa de você", o estalo
  quando um agente responde), tocando também com a janela sem foco; nas Tarefas, as Feitas agrupadas por dia.
- **03-04/12/2026 (0.1.3):** arrastar e soltar na barra lateral (conversa para outra sala ou projeto, sem mudar a pasta;
  reordenar salas e projetos; fixar sala), tecla M e menus pelo teclado, barra lateral com largura ajustável, tema claro
  na conversa, ⚠️ com 2 colunas no terminal (crate `grade`) e o ícone na bandeja do sistema (abrir, fechar deixando as
  sessões rodando ou encerrando tudo).

O que falta está em `docs/INVENTARIO.md` (`[ ]` e `[~]`).
