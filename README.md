<p align="center">
  <img src="crates/app/assets/brand/homeplate-512.png" width="96" alt="Bullpen">
</p>

<h1 align="center">Bullpen</h1>

<p align="center">
  <b>Os seus agentes do Claude Code num escritório em pixel art</b>, com uma IDE e o terminal de cada sessão na mesma janela.<br>
  O nome vem do <i>bullpen</i> do beisebol: a sala onde a equipe trabalha junta e onde os reservas esperam para entrar.<br>
  Nativo para Linux (e, em teste, Windows), escrito em Rust. Nada sai do seu computador.
</p>

<p align="center">
  <a href="#instalar">Instalar</a> ·
  <a href="#o-que-ele-faz">O que ele faz</a> ·
  <a href="#privacidade">Privacidade</a> ·
  <a href="#compilar">Compilar</a> ·
  <a href="#english">English</a>
</p>

<p align="center">
  <img src="docs/imagens/escritorio.png" alt="O Bullpen: a barra lateral com os projetos e os agentes, a IDE com o projeto aberto e o terminal do Claude Code trabalhando">
</p>

Cada projeto (uma pasta) fica na barra lateral e cada sessão do Claude Code vira um **personagem** que diz, em
palavras, o que está fazendo: trabalhando, rodando os testes, esperando o shell, precisando de você. Clique num agente e
o projeto dele abre no centro, numa IDE de verdade, com o terminal do Claude ao lado. Você acompanha cinco agentes em
três projetos e duas contas sem trocar de janela, e sabe na hora quem está parado esperando uma resposta sua.

## O que ele faz

### Todos os agentes, de relance

<img src="docs/imagens/barra-lateral.png" width="300" align="right" alt="A barra lateral com projetos, agentes e um subagente">

- **Projetos e agentes** lidos direto do `~/.claude`: o nome de cada agente é o título da conversa, e o estado vem em
  palavras ("trabalhando · Rodando testes", "precisa de você · aprovar uma permissão", "esperando o shell 0:47").
- **Subagentes em árvore**, embaixo de quem os chamou, com o que cada um está fazendo.
- **Quem precisa de você** fica destacado, sobe na contagem da barra de cima, toca um sino e vira notificação do
  sistema; quando um agente responde, um estalo (e, com a janela em segundo plano, também uma notificação; tudo se
  desliga nas Configurações). `P` leva direto ao próximo
  pedido.
- **Várias contas** do Claude Code (`~/.claude`, `~/.claude-trabalho`…), cada uma com a sua cor e os cartões de uso do
  plano (limite de 5 horas e da semana) na barra de cima.
- **Grupos dentro do projeto**, para separar conversas de trabalhos diferentes na mesma pasta, e busca por agente,
  projeto, grupo ou conta (`/`).
- **Projetos fixos**: o `+` ao lado da busca (**Adicionar projeto…**) escolhe uma pasta qualquer, que fica na barra
  lateral mesmo sem nenhuma sessão, para cuidar de vários projetos em paralelo. O botão direito no projeto tem **Fixar
  projeto** e **Desafixar projeto**; o fixo vazio mostra "Nenhuma sessão" e, com um clique, abre a IDE na pasta e o
  painel com **Nova sessão**.
- **Subprojetos**: o projeto cuja pasta fica dentro da de outro aparece dentro dele na barra lateral (Modelos ▸ 3D,
  2D), com seta para recolher; recolhido, o de cima mostra quem precisa de você nos de dentro. O agente aberto em
  Modelos enxerga as duas pastas; o aberto em Modelos/3D fica no 3D. **Adicionar subpasta…** (botão direito no
  projeto) escolhe uma pasta dentro dele, e **Mostrar como projeto separado** tira um subprojeto de dentro.

<br clear="right">

### O Claude Code de verdade, com filtros

Toda sessão aberta pelo Bullpen roda no Claude Code de verdade, num terminal do próprio app: permissões, perguntas,
planos, `/config`, `Shift+Tab`, `Ctrl+V` de imagem, tudo funciona como no seu terminal. Por cima dele, os filtros
**Só prompts** e **Sem ferramentas** mostram a conversa limpa (lida do transcript) e deixam embaixo só a caixa de
digitar do Claude.

<p align="center">
  <img src="docs/imagens/filtros.png" alt="O mesmo terminal em Tudo e em Sem ferramentas">
</p>

- A conversa filtrada também se seleciona e copia (`Ctrl+C`), sem interromper o Claude.
- Caminhos de arquivo no terminal viram link: o clique abre o arquivo na IDE, já na linha.
- Selecionar com o mouse e `Ctrl+C` copiam, mesmo com o Claude pedindo o mouse.
- Arrastar um arquivo (da IDE ou do gerenciador de arquivos) para o terminal cola o caminho.
- `Ctrl+F` busca no terminal, como no VS Code (também no histórico): a caixa no canto de cima mostra "N de M", com
  maiúsculas e minúsculas e regex; `Enter` vai ao próximo (para cima, do mais recente ao mais antigo), `Shift+Enter` ao
  anterior e `Esc` fecha. Como no VS Code, o `Ctrl+F` fica com a busca e não chega ao programa do terminal. Com um
  filtro ligado na tela do Claude, o `Ctrl+F` busca na conversa filtrada.
- Os terminais sobrevivem ao app fechar: abra de novo e eles voltam, com a tela.
- **Acesso pelo celular:** com a opção ligada (nas Configurações, ou no Novo agente para uma sessão só), as sessões
  abrem com o Remote Control do Claude Code
  (`--remote-control`) e a conversa continua pelo app Claude no celular ou em claude.ai/code, com o título que o
  próprio Claude Code dá a ela (ou o nome que você deu ao agente no app). Quem conecta é o Claude Code, na sua conta;
  o Bullpen só passa a opção.
- **Outras IAs (opcional):** em Configurações > Outras IAs, o Claude Code pode pedir ajuda ao ChatGPT (o seu Codex
  CLI) e ao Gemini (o seu Antigravity CLI, o `agy`; sem ele, o Gemini CLI, que desde junho de 2026 só funciona com uma
  chave da API), se estiverem instalados: o Gemini para ler muita coisa de uma vez (um repositório inteiro, logs
  enormes, PDFs longos), imagem e vídeo e informação atual da web; o ChatGPT para uma segunda opinião numa revisão ou
  decisão difícil. Para o Gemini com a conta pessoal do Google, instale o Antigravity CLI
  (https://antigravity.google/docs/install/) e rode `agy` uma vez no terminal para entrar. Cada IA fica Desligada (o padrão), "Só quando eu pedir" ou Automática, com
  um limite de chamadas por dia; elas só leem os arquivos do projeto, cada chamada passa pela permissão do Claude Code
  e fica anotada num registro. O Bullpen entrega ao Claude Code um servidor MCP próprio (`--mcp-config`) e um guia de
  quando delegar, sem mexer no `~/.claude`.
- **Nemotron da NVIDIA (opcional, nas mesmas Configurações):** um terceiro ajudante para trabalho em volume ou
  mecânico (resumir logs longos e a saída de testes e builds, traduzir, extrair, rascunhar mensagens de commit), pelo
  seu Codex CLI apontado para a API da NVIDIA (`codex exec --ephemeral` com `-c model_provider=nvidia` e o provedor só
  daquela chamada; nada vai para o `~/.codex/config.toml`). Crie uma chave em https://build.nvidia.com/ e guarde-a como
  variável de ambiente do seu usuário (no Windows, `setx NVIDIA_API_KEY "nvapi-..."` num terminal, e reabra o
  Bullpen): o Bullpen só confere se a variável existe, nunca lê nem guarda o valor; quem a usa é o Codex. O modelo se
  escolhe nas Configurações (o padrão é o `nvidia/nemotron-3.5-super-vl-120b-a12b`, ou outro que a API sirva). O
  Codex 0.174 com o Responses API (`wire_api = "responses"`) e esse modelo foi conferido respondendo de verdade; os
  outros modelos, não. Com o Codex do npm, o Bullpen roda o `codex.exe` do pacote direto (os argumentos não passam
  pelo cmd.exe).
- **O modelo de cada IA:** nas mesmas Configurações, o ChatGPT e o Gemini (pelo `agy`) têm um seletor de modelo:
  "Padrão do Codex"/"Padrão do Antigravity" (o programa escolhe), os modelos da documentação de cada um (os que o seu
  plano não inclui aparecem marcados) ou "Outro", um id livre. O escolhido vai como `-m` ao Codex e `--model` ao `agy`
  (não ao gerar imagem) e é dito ao Claude no guia.
- **Suas IAs (opcional):** em Configurações > Outras IAs > Suas IAs, "Adicionar IA" cadastra outro serviço que fale a
  Responses API da OpenAI (`/v1/responses`): o nome, o endereço `https://…/v1`, a variável de ambiente com a chave, o
  modelo, se aceita imagens e para que serve. Cada uma vira a ferramenta `pedir_ao_<id>`, que roda o seu Codex CLI
  com o provedor só daquela chamada, como o Nemotron, e entra em Quem faz o quê só se você escolher. Guarde a chave
  com `setx NOME "valor"` num terminal e reabra o Bullpen; o Bullpen só confere se a variável existe. O pedido e os
  arquivos lidos vão para esse serviço. Serviços que só oferecem o Chat Completions não funcionam (o Codex não o usa
  mais). Nenhum serviço de terceiros foi conferido de verdade por esse caminho.
- **Uma sessão com outra IA (opcional):** no painel do projeto (a setinha do "Nova sessão" troca a IA do botão: Claude Code, ChatGPT, Gemini, Nemotron ou uma cadastrada) e no
  menu do projeto na barra lateral, uma sessão que roda o programa da outra IA no terminal, na pasta do projeto, no
  lugar do Claude Code: o `codex` (ChatGPT), o `agy` (Gemini), o `codex` com o provedor da NVIDIA (Nemotron) ou o
  de uma IA que você cadastrou, cada uma com o modelo das Configurações. Só aparecem as prontas: o Codex achado, o
  `agy` achado, o Codex e a variável da chave (`NVIDIA_API_KEY` ou a da cadastrada; o Bullpen só confere se ela
  existe). É o programa de verdade, com a sua conta e as aprovações dele
  (o Bullpen nunca passa opção que pule as aprovações). No escritório, o agente veste a camisa do outro time (verde do
  ChatGPT, azul do Gemini, verde-amarelado da NVIDIA) e trabalha enquanto o terminal escreve. Fechado o app, a sessão
  continua; depois de reiniciar o computador, volta nova, na mesma pasta (com "Restaurar terminais ao abrir o app"),
  sem retomar a conversa de antes. Não há nela o que é do Claude Code: filtros e transcript, histórico da pasta,
  retomar e bifurcar, trocar de modo, a conversa nativa, a fila, os pedidos de permissão do app, o Remote Control e o
  aviso de "concluiu".
- **O cabeçalho do projeto na barra lateral:** com o mouse em cima, o "+" (Nova conversa neste projeto: o Claude Code
  numa sessão nova na pasta) e o "⋯", que abre o mesmo menu do botão direito: Nova conversa, Nova sessão com (as IAs
  prontas), Abrir na IDE, Abrir pasta no Explorador de Arquivos, Abrir terminal na pasta, Git (num repositório),
  Copiar caminho e os de antes (recolher, renomear, grupos, fixar).
- **Ferramentas de imagem locais:** do mesmo servidor, o Claude Code ganha `pixelizar_imagem` (deixa uma imagem, um
  rascunho gerado por IA ou um pixel art ampliado, em pixel art limpo: acha a grade sozinho ou usa o tamanho dado, fica
  com a cor dominante de cada célula, passa para uma paleta `.gpl`/`.hex`/de imagem ou reduz a N cores e tira o fundo)
  e `comparar_imagens` (o que mudou entre duas capturas de tela: a porcentagem, as regiões e uma imagem da diferença).
  Rodam só no seu computador, sem IA nenhuma e sem limite do dia, gravam só na pasta da sessão e nunca por cima da
  imagem de entrada. Vêm ligadas; para desligar, Configurações > Outras IAs > Ferramentas de imagem locais.
- **Conversa, como a extensão do VS Code (opcional):** em Configurações > Sessões, "Abrir sessões em: Conversa" abre
  as sessões novas numa conversa do próprio app, ligada ao mesmo Claude Code pelo modo SDK: o prompt numa caixa, cada
  ferramenta numa linha que abre com a entrada e a saída, as edições com o diff colorido, e embaixo da caixa anexar,
  o menu de comandos com "/" (os que o Claude Code informa, com a descrição; `/model` abre o seletor), o anel do
  contexto, o tempo que falta para o cache do prompt esfriar, os subagentes rodando, o modelo com o esforço, o
  Remote Control (com o link da sessão), o modo e o microfone do ditado (Ctrl+D; sem o Whisper, mostra o que falta e
  como instalar). "Abrir no
  terminal" e "Abrir na conversa" trocam a mesma conversa de um jeito para o outro. Os comandos de tela cheia
  (`/config`, `/resume`…) só existem no terminal. Depois de cada resposta, a caixa vazia mostra apagado o próximo
  pedido que o Claude Code prevê, e o Tab o põe na caixa (Configurações > Sessões > "Sugestões de próximo pedido";
  gasta um pouco da cota do plano).
- As conversas novas abrem com o modo de permissão, o modelo e o esforço escolhidos em Configurações > Sessões ("Modo
  de permissão inicial", "Modelo inicial" e "Esforço inicial"; no padrão, vale o do Claude Code). Uma conversa
  retomada volta com o que tinha.
- O terminal comum abre o shell escolhido em Configurações > Terminal (no Windows: PowerShell 7, Windows PowerShell,
  Prompt de Comando, Git Bash ou WSL, os que houver). O "+" do painel de baixo abre um na pasta do projeto, e a setinha
  ao lado dele, com outro desses shells.
- **Terminal dividido**, como no VS Code: o botão das colunas ao lado do "+", "Dividir terminal" no botão direito da
  aba ou `Ctrl+Shift+5` abre outro terminal ao lado do ativo, na mesma pasta e na mesma aba. A divisória entre eles se
  arrasta; o clique num deles o faz ativo; fechar um deixa os outros. O botão da setinha na barra do painel (ou o
  clique duplo na barra) maximiza o painel por cima do editor e volta à altura de antes. Com muitas abas, a faixa do
  painel rola com a roda do mouse, com a aba ativa à vista.
- **Terminal no editor**, como o "Move Terminal into Editor Area" do VS Code: arraste a aba de um terminal comum do
  painel para a área dos editores (ou "Mover para o editor" no botão direito) e ele vira uma aba ao lado dos arquivos,
  com o histórico e o processo; "Mover para o painel" (ou arrastar de volta) o devolve. Num grupo dividido, vai só o
  terminal ativo. As abas de terminal ficam lembradas com o projeto enquanto o shell existir. `Ctrl+Shift+T` reabre a
  última aba fechada do editor (o arquivo no mesmo lugar, a conversa do agente, ou um terminal novo na mesma pasta,
  com o mesmo nome e o mesmo shell); com o teclado num terminal do painel, o último terminal fechado ali.
- **Terminais que voltam**, como o "persistent sessions" do VS Code: fechar o app deixa os shells rodando, e eles
  voltam com a tela ao reabrir. O que não existir mais (o computador reiniciou, o shell caiu com o app fechado) volta
  como um terminal novo no mesmo lugar (a aba do painel, o grupo dividido, a aba do editor), na pasta em que abriu, com
  o nome, o shell, a cor e o ícone, e uma linha discreta "Sessão restaurada" em cima; as últimas linhas do de antes
  aparecem em cinza acima do prompt. Desligue em Configurações > Terminal > "Restaurar terminais ao abrir o app".
- **Cor e ícone por aba**: "Mudar cor…" e "Mudar ícone…" no botão direito da aba de um terminal comum (no painel ou no
  editor) pintam o ícone e uma risca na aba; ficam guardados com o nome.
- **Botão direito nas abas**, como no VS Code. Na de um terminal comum: Renomear…, Mudar cor…, Mudar ícone…, Dividir terminal, Limpar terminal,
  Copiar caminho da pasta, Mover para o editor e Fechar (numa aba dividida, também Fechar o grupo), Fechar as outras, Fechar as da direita, Fechar todos os terminais. Na de uma sessão do Claude (no
  painel ou no editor): Mover para, Abrir na conversa / Abrir no terminal, Renomear sessão…, Bifurcar, Continuar
  conversa ou Encerrar sessão (com a confirmação), Copiar id da sessão, Revelar no escritório, Fechar aba (a sessão
  continua) e Fechar as outras abas. Em todas, "Reabrir aba fechada" quando há uma.
- **Onde cada conversa fica**, como na extensão do VS Code: cada sessão do Claude numa aba do editor da IDE (várias,
  em qualquer grupo, ao lado dos arquivos), numa aba do painel de baixo (junto dos terminais comuns) ou numa janela
  solta por cima da IDE. Abrir um agente que já está aberto o traz para a frente onde ele está; os novos abrem onde
  as Configurações dizem (Terminal > "Onde as conversas do Claude abrem"). Troque uma sessão de lugar pelo botão
  "Mover para" na barra dela ou arrastando a aba: do painel para a área dos editores vira aba (ou divide o editor), do
  editor para o painel volta ao painel. `Ctrl+J` ou ``Ctrl+` `` abre e fecha só o painel de baixo. As abas do editor de
  cada projeto ficam guardadas com ele.

### Uma IDE em cada projeto, e o painel de cada agente

<p align="center">
  <img src="docs/imagens/painel-e-diff.png" alt="As alterações do git lado a lado e o painel do agente com a linha do tempo">
</p>

- **IDE**: árvore com as cores do git (o que mudou, o que é novo, o que foi apagado), editor com realce de sintaxe,
  **Alterações** lado a lado, **Histórico** de commits, `Ctrl+P` para buscar arquivo, `Ctrl+F`, salvar, lixeira,
  prévia de Markdown e "abrir no editor" (Zed, VS Code, Cursor, Windsurf ou outro, nas Configurações). Mande um trecho do código para o terminal com `Ctrl+>`.
  `Ctrl+Shift+Enter` (ou "Rodar no terminal" no menu do editor) roda a seleção, ou a linha do cursor, no terminal
  comum do painel de baixo, como o "Run Selected Text in Active Terminal" do VS Code (abre o painel, e um terminal na
  pasta do projeto se não houver; nunca vai para uma sessão do Claude).
- **As cores do seu editor**: o app segue o tema de cores do VS Code (o do `settings.json`, com as suas
  personalizações, e a fonte, o tamanho, a altura da linha e as ligaduras do editor) ou o do Zed, na interface, no
  realce do código e nas 16 cores do terminal. Em Configurações > Aparência dá para escolher outro tema instalado no
  VS Code (os embutidos e os das extensões) ou o padrão do app; trocar o tema no VS Code muda o app na hora. Ali também
  fica o logo do app: o campo de beisebol (o padrão) ou o home plate com o `>_`.
  Com o tema do VS Code, o editor também tem o realce semântico dos servidores de linguagem (rust-analyzer,
  TypeScript…), com as mesmas cores que o VS Code daria.
- **Painel do agente** (botão direito num agente): o que ele está fazendo agora, a linha do tempo, os subagentes, os
  tokens e as linhas mexidas, e a caixa **Mandar mensagem**, que entra na sessão como se você tivesse digitado.
- **Tarefas** de cada projeto, numa aba da IDE: seções, checkpoints, prazos em palavras ("amanhã", "sexta") e
  repetição. Ficam num Markdown fora do repositório, no formato do Tasks do Obsidian, e o Claude das sessões abertas
  pelo Bullpen sabe onde está a lista e marca o que fez. Um botão na barra de cima junta as de todos os projetos, por
  prazo, e as Feitas mostram o que foi feito em cada dia.
- **Bifurcar**, **Assumir daqui** e **Encerrar** uma conversa; **Continuar** a última sessão do projeto. Com mais de um
  terminal no projeto (uma bifurcação, por exemplo), cada um ganha uma aba na janela.

### Meu dia

<p align="center">
  <img src="docs/imagens/meu-dia.png" alt="Meu dia: quanto tempo os agentes esperaram por você, hora a hora e por projeto">
</p>

Quanto tempo os agentes trabalharam, quanto ficaram **esperando você**, hora a hora e por projeto, as maiores esperas,
os pedidos, as ferramentas e os tokens. Tecla `D`.

### Personagens e novos agentes

<table>
  <tr>
    <td width="50%"><img src="docs/imagens/personagem.png" alt="O editor de personagem"></td>
    <td width="50%" valign="top">
      <img src="docs/imagens/novo-agente.png" alt="O Novo agente: escolher o projeto e escrever o pedido">
      <p>
        <b>Editor de personagem</b>: pele, cabelo, barba, olhos e roupa de cada agente (ou "Sortear").<br><br>
        <b>Novo agente</b>: escolha o projeto, escreva o pedido, anexe arquivos ou dite por voz (com o
        <code>whisper-cli</code> instalado, tudo local) e o Claude Code já começa trabalhando.
      </p>
    </td>
  </tr>
</table>

### Leve

Um binário nativo (GPUI, o motor do Zed, desenhando direto na GPU), sem navegador embutido nem servidor. Abre em
fração de segundo mostrando a última tela enquanto lê as sessões, e fica em poucos por cento de CPU parado.

## Instalar

```bash
curl -fsSL https://raw.githubusercontent.com/LucasLomiento/escritorio/main/instalar.sh | sh
```

O instalador baixa a última versão, confere o sha256 e instala **só para o seu usuário**, sem sudo: o programa em
`~/.local/lib/escritorio-rs`, o comando `escritorio-rs` em `~/.local/bin` e o atalho no menu de aplicativos. No fim,
ele confere o que falta na máquina e pergunta se você quer os plugins do Claude Code (opcionais, veja abaixo).

Para atualizar, rode de novo. Para desinstalar: `~/.local/lib/escritorio-rs/instalar.sh --remover` (os seus dados, em
`~/.local/share/escritorio-rs`, ficam).

**Requisitos**

- Linux x86_64 (glibc 2.35 ou mais nova), Wayland ou X11. Testado no Ubuntu 24.04, no Fedora 45 e no Arch.
- Um driver Vulkan recente (`mesa-vulkan-drivers`, `vulkan-radeon`, `vulkan-intel`, `nvidia-utils`). Com o Mesa
  (Intel e AMD), use o Mesa 24 ou mais novo: no Ubuntu 22.04 e no Debian 12, com o Mesa que vem neles, a janela pode
  abrir preta (visto nos testes com o renderizador por software).
- O [Claude Code](https://github.com/anthropics/claude-code) instalado (o comando `claude`).
- Opcionais: `git` (cores e histórico na IDE), `notify-send` (notificações), `pw-play` ou `paplay` (sons), `gio`
  (lixeira), `whisper-cli` (ditado).

Outra arquitetura, musl ou glibc mais velha? [Compile do código](#compilar). A janela não abriu ou ficou preta? Rode
`ESCRITORIO_RS_LOG=info escritorio-rs` num terminal e [abra uma issue](https://github.com/LucasLomiento/escritorio/issues)
com a saída.

### Plugins do Claude Code (opcionais)

Em [`plugins/`](plugins/), dois plugins pequenos que ligam as sessões ao Bullpen: o uso do plano (5 h e semana) nos
cartões da barra de cima, um aviso embaixo do prompt quando outra sessão precisa de você, e a caixa **Mandar mensagem**
do painel do agente. Falam só com o Bullpen da sua máquina (`127.0.0.1`) e não leem a conversa. O instalador oferece;
à mão:

```bash
claude plugin marketplace add ~/.local/lib/escritorio-rs/plugins
claude plugin install escritorio@escritorio-rs
claude plugin install escritorio-mensagens@escritorio-rs
```

### Contas

As contas do Claude Code são achadas sozinhas (`~/.claude` e as pastas `~/.claude-*`). Para escolher quais aparecem, e
o nome, a letra e a cor de cada uma, crie `~/.config/escritorio-rs/ambiente`:

```sh
export ESCRITORIO_CLAUDE_DIRS="$HOME/.claude,$HOME/.claude-trabalho"
export ESCRITORIO_ACCOUNTS='[{"id":".claude","name":"Pessoal","short":"P","color":"#8b7cf6"},
                             {"id":".claude-trabalho","name":"Trabalho","short":"T","color":"#f08a3c"}]'
```

## Atalhos

| Tecla | O que faz |
| --- | --- |
| `/` | Buscar agente, projeto, grupo ou conta |
| `T` | Abrir ou esconder o terminal do agente |
| `P` | Ir ao próximo agente que precisa de você |
| `D` | Meu dia |
| `[` `]` | Barra lateral, feed de atividade |
| `Ctrl+P` / `Ctrl+F` | Buscar arquivo / buscar no arquivo |
| `Ctrl+F` no terminal | Buscar no terminal (`Enter` próximo, `Shift+Enter` anterior, `Alt+C` maiúsculas, `Alt+R` regex, `Esc` fecha) |
| `Ctrl+Shift+Enter` no editor | Rodar a seleção (ou a linha) no terminal do painel |
| `Ctrl+Shift+T` | Reabrir a última aba fechada (no painel, o último terminal fechado ali) |
| `Ctrl+W` | Fechar a aba do editor (com o foco fora do terminal; a de um terminal encerra o shell) |
| `?` | Ajuda |

## Privacidade

- **Não há servidor nem conta.** A interface e a leitura das sessões rodam dentro do app, no seu computador. Sem
  telemetria, sem checagem de versão, sem login.
- **O `~/.claude` só é lido**, nunca escrito, e o app não instala hook nenhum no Claude Code. Os dados do próprio app
  ficam em `~/.local/share/escritorio-rs`.
- **As pastas do VS Code e do Zed também só são lidas** (o tema, as fontes e as extensões de tema), nunca escritas.
- A única porta aberta é a dos plugins, só em `127.0.0.1`, e recusa pedidos vindos de navegador. No Windows, o clique
  numa notificação chega ao app aberto por um cano local (named pipe) que recusa conexões de outras máquinas.
- O acesso pelo celular (Remote Control) vem desligado. Ligado, quem fala com a Anthropic é o próprio Claude Code.
- As outras IAs vêm desligadas. Ligadas, quem fala com a OpenAI e o Google são o Codex CLI e o Antigravity CLI (ou o
  Gemini CLI) instalados por você, com as suas contas, e só quando o Claude Code chama a ferramenta (com a permissão
  dele). O Nemotron também vai pelo seu Codex CLI, para a API da NVIDIA, com a chave da sua variável de ambiente
  (que o Bullpen não lê nem guarda): o pedido e os arquivos lidos vão para os servidores da NVIDIA. As IAs que você
  cadastrar em Suas IAs vão do mesmo jeito para o endereço que você deu, com a chave da variável que você escolheu.
- As ferramentas de imagem locais (pixelizar e comparar imagens) não falam com nada: leem e gravam arquivos neste
  computador.

## Compilar

Precisa do Rust (estável) e das bibliotecas de desenvolvimento do X11/Wayland (`libxkbcommon-dev`,
`libxkbcommon-x11-dev`, `libxcb1-dev`, `libwayland-dev`, `libvulkan-dev`, `libfontconfig1-dev` ou equivalentes).

```bash
git clone https://github.com/LucasLomiento/escritorio
cd escritorio
./instalar.sh --compilar     # compila e instala, como o instalador normal
# ou, para desenvolver:
cargo build && cargo run -p escritorio   # o cargo build compila também o escritorio-ias (Outras IAs)
```

`ferramentas/empacotar.sh` gera o pacote de lançamento num Ubuntu 22.04 (via Docker), para a glibc mínima ficar baixa.
Como o código está organizado em [`docs/PLANO.md`](docs/PLANO.md).

### Windows (em teste)

O Bullpen também roda no Windows 10 (1809 ou mais novo) e no Windows 11 (x64). Precisa do Claude Code (o
`claude.exe` do instalador nativo, em `~\.local\bin`, ou o do npm; outro lugar: `ESCRITORIO_CLAUDE_BIN`) e, para
compilar, do Rust (estável, com as ferramentas de build do Visual Studio).

```powershell
git clone https://github.com/LucasLomiento/escritorio
cd escritorio
cargo build    # compila também o escritorio-ias (o servidor das Outras IAs)
cargo run -p escritorio
```

**Instalador.** Com o [Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`winget install --id JRSoftware.InnoSetup -e`), gere o `target\pacote\Escritorio-<versão>-setup.exe` (e o `.sha256`):

```powershell
powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1               # compila e gera
powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1 -SemCompilar  # só gera, com o .exe já compilado
powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1 -SubirVersao patch  # sobe a versão e gera
powershell -ExecutionPolicy Bypass -File pacote\windows\gerar.ps1 -Distribuicao # executável ~4% menor (abaixo)
```

O `gerar.ps1` compila com o perfil `release` (recompila em cerca de 1 min depois de mudar o código). Com
`-Distribuicao`, usa o perfil `distribuicao` do `Cargo.toml` (o `release` com LTO completo e uma unidade de código só):
o executável sai uns 4% menor, mas cada compilação refaz o LTO inteiro (uns 6 a 9 min).

O instalador não pede administrador: põe o Bullpen só para o seu usuário em `%LOCALAPPDATA%\Programs\Escritorio`
(um executável só, com o runtime do C embutido, e as licenças), com atalho no menu Iniciar e, se você marcar, na área
de trabalho e "Abrir o Bullpen com o Windows". Desinstala por Configurações > Aplicativos (ou "Adicionar ou remover
programas"), que pergunta antes de apagar os seus dados. Os plugins do Claude Code são uma opção desmarcada: o
instalador só os copia para `plugins\` e mostra os comandos `claude plugin …` para instalá-los, sem tocar no
`~\.claude`. Sem janelas: `Escritorio-<versão>-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER` (e
`/TASKS="areadetrabalho,abrircomwindows,plugins"` para marcar as opções); desinstalar:
`& "$env:LOCALAPPDATA\Programs\Escritorio\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES` (assim, os dados ficam).

**Atualizar a partir de uma pasta.** O app não procura versões na internet: em Configurações > Atualizações você
escolhe uma pasta (por exemplo o `target\pacote` do seu clone) e ele olha ali, ao abrir e a cada 30 minutos (ou em
"Procurar agora"), o `Escritorio-<versão>-setup.exe` mais novo que a versão instalada. Só oferece um instalador com o
`.sha256` ao lado e que confira com ele. O ciclo:

1. mude o código;
2. `gerar.ps1 -SubirVersao patch` (ou `minor`, `major`): sobe a `version` de `[workspace.package]` no `Cargo.toml`
   da raiz (o `Cargo.lock` acompanha na compilação) e gera o instalador. Sem `-SubirVersao`, a versão fica a mesma e o
   app instalado não vê o instalador novo como atualização (o `gerar.ps1` avisa quando já existe um da mesma versão);
3. o app avisa no canto de baixo: "Versão X disponível", com Instalar e Depois (Depois: não avisa de novo dessa versão
   até o app fechar);
4. Instalar: com sessões abertas, pede confirmação; depois abre o instalador calado
   (`/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER /NORESTART /REABRIR=1`, fora do Job Object do app) e fecha o app. As
   sessões seguem rodando (o guardião roda de uma cópia do programa) e voltam quando o instalador, no fim, abre o app de
   novo (o `/REABRIR=1`).

No Windows, as sessões rodam num pseudoconsole (ConPTY) dentro de um Job Object, e o terminal comum abre o PowerShell
(o `pwsh`, se tiver; senão o Windows PowerShell), ou o shell escolhido nas Configurações. Os dados ficam em `%USERPROFILE%\.local\share\escritorio-rs` e os
guardiões das sessões em `%TEMP%\escritorio-rs`. O app abre sem console; para ver as mensagens de diagnóstico, rode-o
de um terminal depois de `$env:ESCRITORIO_RS_LOG = "warn"`. Copiar um arquivo na árvore da IDE (Ctrl+C ou Copiar
arquivo) e colar no Explorador, no Slack ou num e-mail cola o próprio arquivo; o contrário também: arquivos copiados no
Explorador e colados na árvore vão para a pasta, e um print vira `image.png`, como no VS Code. No terminal, o Ctrl+V
cola como no VS Code: arquivos copiados viram os caminhos, e um print vira um arquivo em `colagens` (na pasta de dados),
cujo caminho vai colado, e o Claude Code anexa a imagem. Com a janela sem foco ou minimizada,
"precisa de você" e "concluiu" viram notificações do Windows (clicar traz a janela e mostra o agente, mesmo com o app
já fechado: a notificação abre o endereço `escritorio-rs://agente/…`, e o programa aberto por ele entrega o clique ao
app aberto, por um cano local, ou abre o app); o app se registra como "Bullpen" em
`HKCU\Software\Classes\AppUserModelId\Escritorio.EscritorioRs` e o esquema em `HKCU\Software\Classes\escritorio-rs`
(nada em HKLM; o desinstalador tira os dois; um Bullpen de teste, com outro `XDG_DATA_HOME`, usa
`Escritorio.EscritorioRs.Teste` e `escritorio-rs-teste:`), e elas se desligam
nas Configurações do app ou em Configurações > Sistema > Notificações do Windows (o "Não incomodar" do Windows também
as segura). Ainda faltam as funções do Hyprland. Opcionais: `git`, e `ffmpeg` com o `whisper-cli` para o ditado.

Os erros sublinhados, o autocompletar (com import automático), o "ir para a definição" e o renomear (F2) da IDE vêm
dos servidores de linguagem instalados no computador (o app não baixa nenhum): `rustup component add rust-analyzer`
para Rust e, para JavaScript/TypeScript e Python, `npm i -g typescript-language-server typescript@5 basedpyright` (o
TypeScript 7, nativo, ainda não traz o `tsserver` que o typescript-language-server usa). Para Python o app prefere o
basedpyright (o pyright com o realce semântico, como o Pylance do VS Code) e, sem ele, usa o `pyright` (`npm i -g
pyright`), que também serve; os dois seguem a checagem de tipos do VS Code (desligada, se o `settings.json` não diz
outra coisa). O pacote do basedpyright também instala os comandos `pyright` e `pyright-langserver`: com o pyright já
instalado, o npm recusa (desinstale o pyright antes, ou instale com `--force`, que troca os comandos do pyright pelos
do basedpyright). Outros servidores entram em `linguagens.json`, na pasta de dados; as Configurações mostram quais
foram achados, onde e qual o app usa.

## Créditos

O Bullpen é uma reescrita, do zero e em Rust, do [**Habblaud**](https://github.com/marmottajr/habblaud), de
**Márcio Junior**: a ideia, o desenho do escritório, os personagens em pixel art (aqui redesenhados por código) e os
plugins do Claude Code vêm de lá. Interface em [GPUI](https://github.com/zed-industries/zed) com o
[gpui-component](https://github.com/longbridge/gpui-kit), terminal com o `alacritty_terminal`, fontes IBM Plex
Sans, Lilex e Noto Sans Symbols, ícones de arquivos do
[Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) (MIT). Detalhes em
[`NOTICE.md`](NOTICE.md).

Até a versão 0.1.19 o app se chamava Escritório. O nome que aparece mudou; o resto ficou, para quem já usa não
perder nada: o programa (`escritorio-rs`), a pasta de dados (`~/.local/share/escritorio-rs`), as variáveis
`ESCRITORIO_*`, os plugins (`escritorio`, `escritorio-mensagens`), a pasta de instalação e o nome do instalador no
Windows (`Escritorio-<versão>-setup.exe`).

O Bullpen não é afiliado à Anthropic. "Claude" e "Claude Code" são marcas da Anthropic.

## Licença

[MIT](LICENSE).

---

## English

**Bullpen** (named after the baseball bullpen, where the team works together and the relievers wait to go in; it used
to be called Escritório) is a native Linux app that shows your Claude Code agents as pixel-art characters in an office:
each project (a folder) sits in the sidebar, each session is a character that tells you in plain words what it is
doing (working, running tests, waiting on a shell, **waiting for you**). Click an agent and its project opens in a built-in IDE (git colors,
side-by-side diffs, commit history, quick open, per-project task lists) next to the real Claude Code running in the app's own terminal, with
optional filters that show the clean conversation from the transcript. Pin any folder as a project (the `+` next to the search) to keep it in
the sidebar with no session open. It also tracks subagents, multiple accounts with
plan usage (5-hour and weekly limits), a "My day" report of how long agents waited for you, desktop notifications and a
character editor. The UI, the code highlighting and the terminal follow your VS Code color theme (or Zed's), read-only.
Written in Rust with GPUI; no server, no telemetry, `~/.claude` is only ever read.

Install (x86_64, glibc 2.35+, a recent Vulkan driver such as Mesa 24+, Claude Code):

```bash
curl -fsSL https://raw.githubusercontent.com/LucasLomiento/escritorio/main/instalar.sh | sh
```

Windows 10 (1809+) and 11 are supported from source for now (`cargo run -p escritorio`, or build a per-user installer
with Inno Setup 6: `pacote\windows\gerar.ps1`); see [Windows](#windows-em-teste).

The UI is in English or Brazilian Portuguese (Settings > Language; "Automatic" follows the system). A from-scratch Rust rewrite of [Habblaud](https://github.com/marmottajr/habblaud)
by Márcio Junior. MIT licensed.
