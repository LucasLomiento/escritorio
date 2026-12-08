# Conversa nativa: o protocolo do SDK (estudo)

Resumo do que a extensão do Claude Code para o VS Code (2.1.337) faz e do que o Claude Code instalado (2.1.332)
responde, conferido numa pasta temporária com `claude -p` em stream-json. Só o protocolo e a ideia da interface: nada
da extensão foi copiado.

## Como abrir

A extensão abre o Claude Code pelo SDK, que monta:

```text
claude --output-format stream-json --verbose --input-format stream-json [--include-partial-messages]
       [--permission-prompt-tool stdio] [--permission-mode <modo>] [--model <m>] [--resume <id> [--fork-session]] …
```

com `CLAUDE_CODE_ENTRYPOINT=claude-vscode` no ambiente (sem `CLAUDECODE` e as outras variáveis de uma sessão-mãe). O
Escritório usa os mesmos argumentos (`nativo/protocolo.rs`, `ARGS_NATIVO`), mais `-p` e `--replay-user-messages`.

## initialize

O primeiro pedido: `{"type":"control_request","request_id":…,"request":{"subtype":"initialize","hooks":null}}`. Volta
antes de qualquer mensagem, como `control_response` com:

- `commands`: `{name, description, argumentHint, aliases?, builtin?}` — os comandos com "/" que valem no modo SDK, já
  sem os de tela cheia do terminal (`/vim`, `/login`, `/resume`…): os embutidos (`compact`, `clear`, `model`,
  `context`, `usage`, `rename`, `config`…), as skills e os comandos de plugins (`plugin:nome`);
- `models` (`value`, `displayName`, `description`, `resolvedModel`, `supportedEffortLevels`…), `agents`,
  `output_style`, `available_output_styles`, `account`, `pid`, `claude_code_version`, `current_permission_mode`;
- o Remote Control: `remote_control_available`, `remote_control_auto_enable`, `remote_control_auto_connect_default`.

A lista muda durante a sessão: chega `{"type":"system","subtype":"commands_changed","commands":[…]}` (o SDK guarda
como `latestCommands`). O `system`/`init` vem a cada turno e traz `slash_commands` (só os nomes) e
`terminal_slash_commands`.

## Comandos com "/"

São mandados como **mensagem do usuário** com o texto (`/compact`, `/model sonnet`, `/rename nome`), não como pedido
de controle. O menu da extensão mostra os `commands` com nome e descrição, filtra enquanto se digita e põe `/nome ` na
caixa; alguns ela mesma trata (`/model` abre o seletor, `/remote-control` liga e desliga, `/clear` abre uma sessão
nova, `/fork`, `/plan`, `/skills`, `/export`, `/status`), e junta ações da interface no mesmo menu (anexar arquivo,
trocar modelo, MCP, permissões…).

Um comando local não gasta modelo e não volta como replay. Chegam: o `system`/`init`, um `assistant` sintético
(`"model":"<synthetic>"`, com `local_command_source`) com a saída em texto, e um `result` com `num_turns: 0`. No
transcript ficam o `<command-name>` como mensagem do usuário e um `system`/`local_command` com a saída. O `/clear`
manda `{"type":"conversation_reset","new_conversation_id":…}` e a sessão passa a ter outro `session_id` (o transcript
novo leva um `derived-from` com `"via":"clear"`).

## Pedidos de controle

`{"type":"control_request","request_id":…,"request":{"subtype":…}}`, resposta `control_response` com
`subtype: "success"` (e `response`) ou `"error"` (e `error`):

| subtype | parâmetros | resposta |
|---|---|---|
| `interrupt` | — | `{still_queued: […]}`; o turno acaba com `[Request interrupted by user]` |
| `set_permission_mode` | `mode` | `{mode}` (o que valeu: `manual` vira `default`), mais um `system`/`status` com o `permissionMode`; um modo desconhecido volta `error` ("must be one of acceptEdits, auto, bypassPermissions, default, dontAsk, plan") |
| `set_model` | `model` | — |
| `get_settings` | — | `{effective, sources, applied:{model, effort}}`; o app lê o `applied.effort` (ao abrir e depois de trocar modelo ou esforço) |
| `apply_flag_settings` | `settings:{effortLevel}` | — (o esforço só desta sessão, como o `--settings`; nada vai para o `~/.claude`) |
| `remote_control` | `enabled`, `name?` | ligado: `{session_url, connect_url, environment_id, bridge_epoch, bridge_session_id}`; desligado: nada |
| `rename_session` | `title`, `source:"host"` | — (o próprio `/rename` faz o mesmo e emite `session_title_changed`); com o Remote Control ligado, troca o título no celular |
| `reload_skills`, `reload_plugins`, `rewind_files`, `get_context_usage`, `mcp_*`… | | (não usados aqui) |

O Claude pede ao app: `can_use_tool` (`tool_name`, `input`, `permission_suggestions`, `tool_use_id`, `description`) e
cancela com `control_cancel_request`. A resposta é `{behavior:"allow", updatedInput, updatedPermissions?}` ou
`{behavior:"deny", message, interrupt?}`.

Os modelos do initialize trazem `resolvedModel`, `supportsEffort` e `supportedEffortLevels` (low, medium, high,
xhigh, max): o chip mostra o modelo servido (o `message.model` da resposta) e o esforço, e o seletor só oferece os
níveis do modelo escolhido.

## Modo, modelo e esforço ao abrir

O Claude Code não guarda na conversa o modo, o modelo nem o esforço: um `--resume` volta no padrão (o `defaultMode`
das configurações dele, ou "default"). Conferido no 2.1.332, só com pedidos de controle (initialize, get_settings,
set_permission_mode), sem mensagem nenhuma ao modelo:

- `--permission-mode auto` abre com `current_permission_mode: "auto"` no initialize; `--permission-mode default` e
  `manual` (o nome novo que o `--help` mostra) abrem em `"default"`; `--effort low --model sonnet` aparecem no
  `get_settings` (`applied: {model: "claude-sonnet-5-5", effort: "low"}`);
- `set_permission_mode` aceita `auto`, `default`, `manual` (responde `{mode: "default"}`), `acceptEdits`, `plan` e
  `dontAsk`, cada um com um `system`/`status` trazendo o `permissionMode` novo.

O Escritório lembra esses ajustes por conversa na pasta de dados dele (`sessoes/src/memoria.rs`) e passa de novo
(`--permission-mode`, `--model`, `--effort`) ao retomar, no terminal e aqui; o Remote Control, pelo pedido
`remote_control` logo depois do initialize. A extensão tem o `initialPermissionMode` para as conversas novas; aqui é a
preferência "Modo de permissão inicial".

## Cache do prompt (o "59m" da extensão)

O relógio ao lado do anel do contexto é o tempo que falta para o cache do prompt esfriar. O `usage` de cada
`assistant` traz `cache_creation.ephemeral_1h_input_tokens` e `ephemeral_5m_input_tokens`: com escrita de 1 h, o
cache dura 1 h a partir do último pedido; senão, 5 minutos. O app ancora a contagem no momento do pedido (não na
resposta) e o marca frio quando o tempo passa ou depois de um `/compact` (`compact_boundary`), quando a próxima
mensagem relê a conversa inteira sem desconto.

## Remote Control

`remote_control` com `enabled: true` (e o nome da sessão) liga a ponte com claude.ai/code: o próprio Claude Code
conecta, a resposta traz `session_url` (o link da sessão) e chegam
`{"type":"system","subtype":"bridge_state","state":"ready"|"connected"|"failed"|"policy_disabled",…,"bridge_epoch":n}`.
`enabled: false` desliga. A extensão mostra uma pílula "Remote Control" (conectando, ligado com o link, erro), escreve
na conversa uma linha "continue aqui, no celular ou em claude.ai/code" e volta para desligado quando chega `failed` ou
`policy_disabled` da mesma `bridge_epoch`. O Escritório não escreve a linha: ligado, só a pílula verde, e o link fica no
menu dela (copiar, desligar); o erro aparece acima da caixa. Conferido no 2.1.332: liga, devolve o link e desliga.

### O título da sessão no celular

Lido no Claude Code 2.1.332 (o `claude.exe` traz o JS embutido), sem abrir sessão remota nenhuma:

- O nome do `--remote-control <nome>` (terminal) e o `name` do pedido `remote_control` (nativa) são a mesma coisa: o
  `initialName` da ponte, que vira o `title` da sessão criada em claude.ai/code (`POST /v1/code/sessions`, com
  `bridge: {}`). Não é um nome de ambiente: é o título que o app do celular mostra na lista.
- Com um nome dado, o Claude Code **para de dar título sozinho** àquela sessão remota: o título automático das
  primeiras mensagens e o `ai-title` não entram mais; só um rename (abaixo) troca.
- Sem nome, o título começa pelo nome da conversa (`custom-title`: `/rename` ou `-n`), senão o `ai-title`, senão a
  última mensagem do usuário, senão um provisório `<prefixo>-<algo>` (o prefixo é o nome do computador, ou o
  `--remote-control-session-name-prefix` / `CLAUDE_REMOTE_CONTROL_SESSION_NAME_PREFIX`, que o Claude Code deixa só com
  `a-z0-9` e `-`). Depois ele mesmo gera o título pela 1ª mensagem e de novo na 3ª, e adota o `ai-title` novo da
  conversa, enquanto ninguém deu nome (o `skipAutoTitle` da nativa depende de uma flag do serviço, desligada por
  padrão).
- Renomear: `/rename` (no terminal ou como mensagem na nativa) e o pedido `rename_session` com `source: "host"` gravam o
  `custom-title` no transcript (quem grava é o Claude Code) e mandam o nome à ponte (`titleWriter.update`): o título
  no celular muda. Com `source` `"remote"` ou sem ele, grava mas não manda à ponte. Um rename feito no celular volta
  ao Claude Code (vira o `custom-title` da conversa).
- Reatar uma sessão remota que já existia (`reattach_session_id`, o ponteiro de recuperação do terminal) não manda o
  título de novo: fica o que estava lá.

O Bullpen mandava sempre um nome: o do agente ou o da sala. Numa conversa sem título ainda, o nome do agente é o
"Nova conversa" do próprio app, e com nome dado o Claude Code nunca mais trocava: no celular ficava tudo "Nova
conversa". Agora (`escritorio.rs` `nome_remoto`): só vai nome quando o usuário deu um ao agente (Renomear… no app) ou
à sessão nova (`-n` do Novo agente); senão, o título fica com o Claude Code, como no `claude --remote-control` do
shell. O provisório antes da 1ª mensagem leva o nome do projeto (`CLAUDE_REMOTE_CONTROL_SESSION_NAME_PREFIX` no
ambiente das sessões, sem acentos; o que o usuário já tiver posto no ambiente vale). Renomear o agente no app com a
conversa nativa aberta e o Remote Control ligado manda o `rename_session` (o título muda no celular; o Claude Code
também grava o nome na conversa, como faria o `/rename`). No terminal não há canal para isso: o nome novo chega quando
a sessão é reaberta (ou com um `/rename` digitado nele). Esvaziar o nome no app não desfaz o título remoto (o
`rename_session` não aceita vazio).

## O que o Escritório já fazia e o que faltava

`protocolo.rs`/`sessao.rs` já tinham o initialize (comandos e modelos), a mensagem com imagens, a fila, o interromper,
o modo, o modelo, o `can_use_tool` (permissão, AskUserQuestion, ExitPlanMode) e o fim do turno com o contexto. Faltava:
seguir o `commands_changed`, tirar da fila o comando local mandado com ele trabalhando (não volta como replay), o
`remote_control` e o `bridge_state`, e tratar no app os comandos que têm equivalente (`/model` sem argumento abre o
seletor; `/remote-control` liga e desliga).
