# Escritório — para agentes de IA

Projeto pessoal (fork do Habblaud, MIT): barra lateral com os projetos e agentes do Claude Code e uma IDE só de leitura
no centro. Servidor Node sem dependências de runtime (`server/`), página (`client/`, Vite) e código comum (`shared/`).

Regras:

- **Nada sai do computador.** O servidor só escuta em 127.0.0.1 e a trava de rede (`server/net-lock.ts`, primeiro
  import de `server/index.ts`) recusa conexões de saída. Não adicione chamadas a serviços externos, telemetria,
  checagem de versão nem login. Dependência nova de cliente é empacotada pelo Vite (nada de CDN).
- **A IDE só lê.** Toda rota `/api/ide/*` parte de uma sala (`room`) e passa por `resolveInside`/`safeRelative`
  (`server/ide/workspace.ts`); a trava fica em `server/http/app.ts`. Não crie rota que escreva no disco ou rode
  comando arbitrário.
- Todo texto visível passa por `tr('texto em PT')`, com as traduções em `shared/locales/` (`npm run i18n:check`).
- Mudança visível entra em "Não lançado" no `CHANGELOG.md`.
- Antes de terminar: `npm run typecheck`, `npm test` e `npm run build`.
- O antigo "World" (cidade online) e a vista de cima do prédio foram apagados; não traga de volta.
