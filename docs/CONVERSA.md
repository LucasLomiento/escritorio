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
| `set_permission_mode` | `mode` | — |
| `set_model` | `model` | — |
| `remote_control` | `enabled`, `name?` | ligado: `{session_url, connect_url, environment_id, bridge_epoch, bridge_session_id}`; desligado: nada |
| `rename_session` | `title`, `source:"host"` | — (o próprio `/rename` faz o mesmo e emite `session_title_changed`) |
| `reload_skills`, `reload_plugins`, `rewind_files`, `get_context_usage`, `mcp_*`… | | (não usados aqui) |

O Claude pede ao app: `can_use_tool` (`tool_name`, `input`, `permission_suggestions`, `tool_use_id`, `description`) e
cancela com `control_cancel_request`. A resposta é `{behavior:"allow", updatedInput, updatedPermissions?}` ou
`{behavior:"deny", message, interrupt?}`.

## Remote Control

`remote_control` com `enabled: true` (e o nome da sessão) liga a ponte com claude.ai/code: o próprio Claude Code
conecta, a resposta traz `session_url` (o link da sessão) e chegam
`{"type":"system","subtype":"bridge_state","state":"ready"|"connected"|"failed"|"policy_disabled",…,"bridge_epoch":n}`.
`enabled: false` desliga. A extensão mostra uma pílula "Remote Control" (conectando, ligado com o link, erro), escreve
na conversa uma linha "continue aqui, no celular ou em claude.ai/code" e volta para desligado quando chega `failed` ou
`policy_disabled` da mesma `bridge_epoch`. Conferido no 2.1.332: liga, devolve o link e desliga.

## O que o Escritório já fazia e o que faltava

`protocolo.rs`/`sessao.rs` já tinham o initialize (comandos e modelos), a mensagem com imagens, a fila, o interromper,
o modo, o modelo, o `can_use_tool` (permissão, AskUserQuestion, ExitPlanMode) e o fim do turno com o contexto. Faltava:
seguir o `commands_changed`, tirar da fila o comando local mandado com ele trabalhando (não volta como replay), o
`remote_control` e o `bridge_state`, e tratar no app os comandos que têm equivalente (`/model` sem argumento abre o
seletor; `/remote-control` liga e desliga).
