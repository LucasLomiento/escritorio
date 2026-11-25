# Novidades

O que mudou no Escritório. Começou como um fork do Habblaud 1.0.3 (o histórico dele está no repositório original).

## [Não lançado]

### Novo

- **Instalar em outro computador**: `./instalar.sh` confere as dependências (sem sudo), compila, cria os scripts de
  subida em `~/.escritorio` sem sobrescrever os que existem, põe o app no menu e pergunta pelo serviço e pelos plugins.
  O app sobe o servidor sozinho mesmo sem os scripts e sem o serviço, e o lançador acha o `electron43` ou o `electron`
  do sistema (`ESCRITORIO_ELECTRON` escolhe outro).
- **Cores do terminal de quem usa**: além do tema do Omarchy, lê ghostty, kitty, alacritty, foot e konsole (`$TERMINAL`
  primeiro; `ESCRITORIO_TERMINAL_TEMA` escolhe).
- **Rodapé de verdade na conversa** (Tudo / Só prompts / Sem ferramentas), para sessões que rodam aqui: no lugar da
  caixa de mensagem, a parte de baixo do terminal do Claude Code, com a caixa de digitar, o menu do `/` e do `@`, o
  modo (Shift+Tab: manual, accept edits, plan, auto), o atalho do artefato e os pedidos de permissão. O terminal fica
  com a altura cheia e só a parte de baixo aparece; a altura acompanha o que o Claude desenha (V23 em `visual.css`).
  Sem caixa: fundo transparente como o da conversa, alinhado com ela, sem o status do app (o Claude mostra o dele)
  e com o texto desenhado pelo navegador.
- A conversa de uma sessão ainda sem nenhum prompt abre vazia e carrega quando o primeiro prompt criar o transcript
  (antes dava "Não foi possível abrir o terminal").
- **Terminais que sobrevivem ao servidor**: cada terminal interativo fica com um guardião (`server/pty/guardiao.ts`),
  um processo à parte que segura o Claude Code e a tela; reiniciar ou derrubar o servidor não fecha mais as sessões,
  que voltam com o mesmo id e a mesma tela (`server/pty/guardado.ts`, `PtyManager.adopt`). Sockets em
  `/run/user/<uid>/escritorio/`. `ESCRITORIO_GUARDIAO=0` volta ao jeito antigo.
- **Serviço do sistema** (`app/escritorio.service`): o servidor sobe com a sessão gráfica e volta sozinho se cair;
  `KillMode=process` para não levar os guardiões junto.
- **Soltar arquivo no terminal**: escreve o caminho para o Claude (dentro do projeto, `@caminho`; imagem, o caminho
  completo, que ele anexa). Do gerenciador de arquivos ou da árvore da IDE.
- **Mandar trecho do editor para o terminal**: Ctrl+> (como no Zed) ou o botão direito no editor escrevem
  `@arquivo#L12-20` no terminal da sessão do projeto (abre o terminal se estiver fechado); a árvore ganhou
  "Mandar para o terminal" e o editor, "Copiar referência".
- **Caminhos clicáveis também na conversa** (Tudo / Só prompts / Sem ferramentas): sublinham ao passar o mouse e abrem
  na IDE, sem mexer no texto da conversa (destaque do navegador; `client/src/ui/caminhos-conversa.ts`).
- **Terminal integrado ao app** (V21 em `visual.css`): o terminal interativo usa a fonte do editor (Lilex) no mesmo
  tamanho da conversa, fundo transparente como o terminal do Zed, o mesmo espaçamento e o cursor e a seleção do tema;
  a paleta das cores do Claude (Omarchy) e as teclas do foot continuam. Os dois modos mostram o mesmo cabeçalho (nome e
  assunto da conversa); sem o fio tracejado sob o cabeçalho, o contorno de foco em volta da conversa e a seta da barra
  de rolagem nativa que aparecia dentro do xterm.
- **Caminhos clicáveis no terminal interativo**: um caminho de arquivo ou pasta do projeto que aparece no terminal
  (relativo, completo, com `~/` ou com `:linha:coluna`) vira link e abre na IDE do centro, na linha certa, com a
  árvore aberta até ele. Só vira link o que existe dentro da pasta da sala (`client/src/ui/ptylinks.ts`).
- **Terminal / Tudo / Só prompts / Sem ferramentas também no terminal interativo**: troca entre digitar no Claude e
  ler a conversa filtrada, no mesmo lugar; na conversa, "Terminal" volta ao interativo (e "Assumir daqui" some para
  sessões que já rodam aqui).
- **Levar arquivos da IDE para outros programas** sem abrir o gerenciador de arquivos: arrastar da árvore (ou das
  Alterações) para o Slack, o Nautilus etc.; Ctrl+C copia o arquivo em si para colar lá; Ctrl+Alt+C e Ctrl+Alt+Shift+C
  copiam o caminho e o caminho relativo; botão direito com Copiar, Copiar caminho e Mostrar na pasta. Ctrl+clique e
  Shift+clique selecionam vários. A página só passa a sala e o caminho relativo: o app pergunta ao servidor o caminho
  real (`GET /api/ide/absoluto`, que recusa o que estiver fora da pasta da sala) e entrega o arquivo pela ponte
  `app/preload.cjs`. No Wayland a cópia vai pelo `wl-copy` (text/uri-list). A IDE continua sem gravar nada.
- **Continuar conversa** nos detalhes da sala: retoma a última conversa do Claude Code naquela pasta (`claude --resume`)
  num terminal interativo. Só aparece quando há uma conversa anterior que não esteja aberta agora.
- **Quebra de linha automática** no editor, ligada por padrão: linhas compridas continuam embaixo, alinhadas ao recuo
  delas, em vez de rolar para o lado. Liga e desliga pelo botão no rodapé do editor, por Alt+Z (como no Zed com o
  teclado do VSCode) ou nas Configurações, em Editor.

### Mudado

- **Sem a aba Terminal**: sessões abertas aqui são vistas na conversa (Tudo / Só prompts / Sem ferramentas) com o
  rodapé de verdade do terminal. A janela de terminal completa virou só a tela de abertura (pergunta de confiança da
  pasta, login) e passa sozinha para a conversa assim que o agente aparece. Painéis de tela cheia do Claude (como
  `/config`, reconhecidos por não terem as réguas da caixa de digitar) ocupam a janela enquanto estão abertos; pedidos
  altos podem usar até 85% da altura.
- **Visual minimalista no estilo do Zed em todo o app** (`client/src/ui/visual.css`, um bloco por item da revisão,
  V1 a V19): painéis encaixados e alinhados (barra de título de 40 px, cabeçalhos de 36 px, linhas de 1 px, sem
  cartões flutuando), uma barra de status só (Atividade à esquerda, arquivo aberto à direita), IBM Plex Sans em tudo
  no lugar da fonte pixelada, cores de estado do tema, contadores em texto, ícones de traço (Lucide), salas e agentes
  como linhas lisas, painel de detalhes e janelas sem cartões coloridos. O selo da conta some quando há uma conta só.
- Configurações: "Sons de aviso" no lugar dos sons do prédio, e a dica do idioma sem ESCRITORIO_LANG.
- Bordas que sobraram do visual antigo (V20 em `visual.css`): fio cinza na tarefa do agente, fio amarelo nos pedidos e
  em "Esperando o shell", fio laranja por conta no Meu dia, faixa e halo piscando nos avisos, faixa nas Entregas novas.
- Janela estreita: abaixo de 1200 px os ícones da barra de cima sumiam (a regra antiga do grupo da câmera passou a
  pegar o dos painéis) e, abaixo de 1040 px, o ponto de conexão cobria o logo; a árvore de arquivos agora encolhe.

- **A IDE do centro com o visual do Zed desta máquina**: tema lido ao vivo de `~/.config/zed` (com os
  `theme_overrides`), fontes do Zed (Lilex no código, IBM Plex Sans na interface) e altura de linha, cores de sintaxe e
  de diff do tema, ícones por tipo de arquivo, guias de indentação, marcas do git na margem, arquivos do .gitignore
  esmaecidos, posição do cursor na barra de status e, no app, a janela transparente do tema (o Hyprland desfoca o fundo).
  A barra lateral e a gaveta usam a mesma paleta.
- **Configurações** sem modo demonstração, sem os sons da vista do prédio e sem a consulta de versão; o app abre em
  português.
- **Ajuda reescrita** para o app de agora: barra lateral, arquivos do projeto, terminal, atalhos e privacidade.
- **Configurações** sem as opções da vista do prédio (tema, balões, movimento, dia/noite, nomes) e sem o acesso pelo
  celular.

### Removido

- O código do World (cidade online), da vista de cima do prédio (desenho, câmera, timelapse, vida social), do acesso
  pelo celular e do Docker. Cerca de 230 arquivos.

## [0.1.0] - 2026-11-24

### Mudado (fork pessoal: nada sai do computador)

- **Trava de rede no servidor** (`server/net-lock.ts`, ligada antes de qualquer outro código): toda conexão de saída
  que não seja com o próprio computador (TCP, TLS, fetch, WebSocket, UDP/multicast e DNS) é recusada e registrada no
  log. Os programas que o Escritório abre (claude, git, codex) não passam por ela.
- **Sem Escritório World**: sem conta, login, envio do prédio nem cidade; o servidor não monta mais essas peças e
  nenhuma variável religa.
- **Sem consulta de versão nova** (era um GET em api.github.com a cada 6 h).
- **Sem porta remota** (celular com login) e **sempre em 127.0.0.1**: `ESCRITORIO_HOST` fora do loopback é ignorado.
- Saíram os comandos que falavam com a internet (`release`, `docker:*`, `remote:*`) e o gerador de arte
  (`scripts/assets/generate.mjs`, que chamava a openrouter.ai).

### Novo

- **IDE só de leitura no centro, no lugar da vista de cima do prédio.** O projeto da sala (ou do agente) escolhido na
  barra lateral abre com árvore de arquivos (alterações coloridas), Alterações (git status com +/−), Histórico
  (branches, commits e os arquivos de cada commit), abas com o código colorido (CodeMirror) e diff lado a lado ou numa
  coluna, busca rápida (Ctrl+P) e botão para abrir a pasta no Zed. O git é relido a cada 4 s: quando um agente mexe nos
  arquivos, a árvore, as alterações e a aba aberta se atualizam sozinhas. API em `/api/ide/*`, só GET (mais o
  "abrir no Zed"), presa à pasta da sala e com a trava do terminal.
- **Nova marca: Escritório** (nome, logotipo, ícones, textos, variáveis `ESCRITORIO_*`, pasta `~/.escritorio`).

- **Opção para esconder o uso das contas** (Configurações › Escritório › Mostrar uso das contas): os cartões de
  uso de 5 horas e da semana na barra de cima ficam escondidos por padrão neste fork.
- **Salas fixas.** Pastas listadas em `~/.escritorio/pinned-rooms.json` ficam no prédio mesmo sem sessão aberta,
  nas primeiras vagas, na ordem do arquivo (`{ "rooms": [{ "path": "/projeto", "name": "Nome", "account":
  ".claude-empresa" }] }`). O nome vale como padrão (renomear continua valendo) e, com a sala vazia, o **Nova sessão**
  abre na conta dela. Sala fixa sem ninguém não vira andar no Escritório World: os andares continuam saindo só das salas
  com agentes.
