# Escritório

Os seus projetos e os agentes do Claude Code num lugar só. Na barra lateral, cada projeto é uma sala e cada sessão é
um personagem em pixel art que mostra o que está fazendo (lendo, editando, rodando um comando, esperando você), com os
subagentes logo abaixo. No centro, uma IDE só de leitura do projeto escolhido: árvore de arquivos, alterações com diff,
histórico de commits, branches e busca rápida (Ctrl+P). Clique num agente para abrir o terminal dele.

Projeto pessoal, feito a partir do [Habblaud](https://github.com/marmottajr/habblaud) (MIT). Tudo roda no seu
computador: nada sai dele.

## Instalar

Linux com systemd (testado no Arch e derivados, como o CachyOS e o Omarchy). Precisa do Node 22.12 ou mais novo, do
Electron 43, das ferramentas de compilação e do [Claude Code](https://claude.com/claude-code) logado na sua conta.

```bash
sudo pacman -S --needed nodejs npm electron43 base-devel python   # Arch/CachyOS
git clone https://github.com/LucasLomiento/escritorio.git
cd escritorio
./instalar.sh
```

O `instalar.sh` confere o que falta (sem rodar `sudo`: só mostra o comando), compila, cria os scripts de subida em
`~/.escritorio`, põe o Escritório no menu de apps e pergunta se instala o serviço do sistema e os plugins do Claude
Code. Pode rodar de novo quando quiser: o que já existe em `~/.escritorio` fica como está. Depois, é abrir pelo menu
de apps.

O que muda de um computador para outro:

- **Contas do Claude**: achadas sozinhas (`~/.claude` e outras pastas de configuração). Para escolher, edite
  `ESCRITORIO_CLAUDE_DIRS` em `~/.escritorio/servidor.sh` (várias pastas separadas por `:`).
- **Cores do terminal**: as do seu terminal. Lê o tema do Omarchy, o ghostty, o kitty, o alacritty, o foot e o konsole
  (o que estiver em `$TERMINAL` primeiro). Para escolher: `ESCRITORIO_TERMINAL_TEMA=kitty` no `servidor.sh`.
- **Visual da IDE**: copia o tema e as fontes do Zed (`~/.config/zed`), se você usar. Sem Zed, fica num tema escuro
  padrão.
- **Janela transparente com desfoque**: depende do compositor. No Hyprland, o fundo do tema do Zed fica transparente e
  o Hyprland desfoca; em outros (como o KDE Plasma), a janela fica opaca.
- **Atualizar**: `git pull && ./instalar.sh --sim --sem-plugins` e reinicie o servidor
  (`systemctl --user restart escritorio`; os terminais abertos no app continuam).

## Privacidade

- O servidor escuta só em `127.0.0.1` e nenhuma variável muda isso.
- **Trava de rede** (`server/net-lock.ts`): toda conexão de saída que não seja com o próprio computador (TCP, TLS,
  fetch, WebSocket, UDP/multicast e DNS) é recusada e registrada no log. Os programas que ele abre (claude, git) não
  passam por ela.
- Sem conta, login, telemetria, consulta de versão ou acesso remoto.
- A IDE só lê: a pasta da sala é o limite (nada de `..`, caminho absoluto ou link simbólico para fora) e as rotas
  `/api/ide/*` têm a mesma trava do terminal (servidor local e endereço local).

## Rodar na mão

O que o `instalar.sh` faz, passo a passo:

```bash
npm install                 # o npm bloqueia os scripts do esbuild e do node-pty: rode-os na mão
(cd node_modules/esbuild && node install.js)
(cd node_modules/node-pty && npx node-gyp rebuild)
npm run build
~/.escritorio/iniciar.sh    # sobe em http://127.0.0.1:4747 (terminal interativo ligado)
bin/escritorio              # abre o app (usa o electron43 do sistema; ESCRITORIO_ELECTRON escolhe outro)
```

Sem os scripts de `~/.escritorio` e sem o serviço, o app sobe o servidor sozinho ao abrir, com o padrão.

Dois scripts em `~/.escritorio` (fora do repositório, porque têm as suas contas):

- `servidor.sh` sobe o servidor: liga o terminal interativo (`ESCRITORIO_PTY=1`), escolhe a conta do Claude
  (`ESCRITORIO_CLAUDE_DIRS`) e grava o log em `~/.escritorio/servidor.log`;
- `iniciar.sh` garante o servidor no ar (o app chama quando não o acha): pede ao serviço, se ele estiver instalado,
  ou roda o `servidor.sh`.

### Serviço do sistema

O servidor roda como serviço do usuário: sobe com a sessão gráfica, com o mesmo ambiente dela, e volta sozinho se
cair.

```bash
cp app/escritorio.service ~/.config/systemd/user/ && systemctl --user daemon-reload
systemctl --user enable --now escritorio.service
systemctl --user restart escritorio.service   # depois de um npm run build do servidor
```

### Terminais que sobrevivem ao servidor

Cada terminal interativo fica com um guardião (`server/pty/guardiao.ts`, compilado em `dist/server/guardiao.js`):
um processo à parte que segura o Claude Code e a tela dele. Reiniciar, atualizar ou derrubar o servidor não fecha
as sessões: o servidor novo acha os guardiões e reconecta, com a mesma tela. Os sockets ficam em
`/run/user/<uid>/escritorio/` (só o seu usuário). O serviço usa `KillMode=process` por isso: parar o servidor não
pode levar os guardiões junto. `ESCRITORIO_GUARDIAO=0` volta ao jeito antigo (terminal filho do servidor).

### Responder e mandar mensagem pelo app

Aprovar ou recusar pedidos de permissão e mandar mensagem para uma sessão que roda noutro terminal precisam dos
plugins do Escritório na conta do Claude: `npm run mod:install` (todas as contas achadas) ou
`npm run mod:install -- --conta ~/.claude` (uma só). Eles só falam com 127.0.0.1; com o Escritório fechado, saem na
hora e vale o terminal. `npm run mod:status` confere.

## Salas fixas

`~/.escritorio/pinned-rooms.json` lista as pastas que ficam sempre no prédio, mesmo sem sessão aberta:

```json
{ "rooms": [{ "path": "/home/eu/projeto", "name": "Projeto", "account": ".claude" }] }
```

## Desenvolvimento

- `npm run dev` (servidor + Vite com recarga), `npm test`, `npm run typecheck`, `npm run i18n:check`.
- Servidor: `server/` (Node, sem dependências de runtime). Página: `client/`. Comum: `shared/`.
- IDE: `server/ide/` + `server/http/ide.ts` (API) e `client/src/ide/` (interface, CodeMirror).

## Créditos

Baseado no [Habblaud](https://github.com/marmottajr/habblaud), de Márcio Junior, sob a licença MIT (ver
[`LICENSE`](LICENSE), que precisa continuar junto do código).
