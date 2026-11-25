# Escritório

Os seus projetos e os agentes do Claude Code num lugar só. Na barra lateral, cada projeto é uma sala e cada sessão é
um personagem em pixel art que mostra o que está fazendo (lendo, editando, rodando um comando, esperando você), com os
subagentes logo abaixo. No centro, uma IDE só de leitura do projeto escolhido: árvore de arquivos, alterações com diff,
histórico de commits, branches e busca rápida (Ctrl+P). Clique num agente para abrir o terminal dele.

Projeto pessoal, para uso próprio. Tudo roda neste computador.

## Privacidade

- O servidor escuta só em `127.0.0.1` e nenhuma variável muda isso.
- **Trava de rede** (`server/net-lock.ts`): toda conexão de saída que não seja com o próprio computador (TCP, TLS,
  fetch, WebSocket, UDP/multicast e DNS) é recusada e registrada no log. Os programas que ele abre (claude, git) não
  passam por ela.
- Sem conta, login, telemetria, consulta de versão ou acesso remoto.
- A IDE só lê: a pasta da sala é o limite (nada de `..`, caminho absoluto ou link simbólico para fora) e as rotas
  `/api/ide/*` têm a mesma trava do terminal (servidor local e endereço local).

## Rodar

```bash
npm install                 # o npm bloqueia os scripts do esbuild e do node-pty: rode-os na mão
(cd node_modules/esbuild && node install.js)
(cd node_modules/node-pty && npx node-gyp rebuild)
npm run build
~/.escritorio/iniciar.sh    # sobe em http://127.0.0.1:4747 (terminal interativo ligado)
```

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
plugins do Escritório na conta do Claude: `npm run mod:install -- --conta ~/.claude-empresa` (só falam com
127.0.0.1; com o Escritório fechado, saem na hora e vale o terminal). `npm run mod:status` confere.

## Salas fixas

`~/.escritorio/pinned-rooms.json` lista as pastas que ficam sempre no prédio, mesmo sem sessão aberta:

```json
{ "rooms": [{ "path": "/home/eu/projeto", "name": "Projeto", "account": ".claude-empresa" }] }
```

## Desenvolvimento

- `npm run dev` (servidor + Vite com recarga), `npm test`, `npm run typecheck`, `npm run i18n:check`.
- Servidor: `server/` (Node, sem dependências de runtime). Página: `client/`. Comum: `shared/`.
- IDE: `server/ide/` + `server/http/ide.ts` (API) e `client/src/ide/` (interface, CodeMirror).

## Créditos

Baseado no [Habblaud](https://github.com/marmottajr/habblaud), de Márcio Junior, sob a licença MIT (ver
[`LICENSE`](LICENSE), que precisa continuar junto do código).
