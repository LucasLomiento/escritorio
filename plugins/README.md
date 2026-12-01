# Plugins do Escritório para o Claude Code

Opcionais. O Escritório funciona sem eles; com eles, ganha três coisas:

- **`escritorio`**: grava o uso do plano (limite de 5 horas e da semana) em `~/.escritorio/usage/<conta>.json`, que o
  app mostra nos cartões da barra de cima; mostra embaixo do prompt quando outra sessão precisa de você
  (`🏢 Valentina precisa de você em loja-virtual`); e adiciona o comando `/escritorio` (resumo do escritório, sem chamar
  o modelo).
- **`escritorio-mensagens`**: a caixa "Mandar mensagem" do painel do agente. O que você digita ali entra na sessão
  como se você tivesse digitado no terminal.

Os dois falam só com o Escritório desta máquina (`127.0.0.1:$ESCRITORIO_PORT`, padrão 4747) e não leem a conversa.
São mods do Claude Code (hooks em TypeScript carregados pelo próprio Claude Code): precisam do Claude Code 2.1.287 ou
mais novo.

## Instalar

Pelo instalador do Escritório: `./instalar.sh --plugins` (ou responda "s" quando ele perguntar). À mão:

```bash
claude plugin marketplace add ~/.local/lib/escritorio-rs/plugins   # ou a pasta plugins/ deste repositório
claude plugin install escritorio@escritorio-rs
claude plugin install escritorio-mensagens@escritorio-rs
```

Com mais de uma conta do Claude Code, repita com `CLAUDE_CONFIG_DIR=~/.claude-outra` na frente de cada comando.

## O que cada um acessa

Saída de `claude plugin validate --strict` (a análise estática que o Claude Code faz antes de carregar o módulo):

```
escritorio
❯ ./register.ts hooks: session.start, session.measure, command.run{command=escritorio}
❯ ./register.ts calls: $.clock.after, $.clock.every, $.clock.now, $.command.register, $.env.get, $.fs.write,
                       $.http.fetch, $.session.id, $.session.surfaces, $.session.usage, $.ui.status
❯ ./register.ts env reads: CLAUDE_CONFIG_DIR, ESCRITORIO_PORT, ESCRITORIO_USAGE_DIR, HOME, USERPROFILE

escritorio-mensagens
❯ ./register.ts hooks: session.start
❯ ./register.ts calls: $.clock.after, $.clock.every, $.env.get, $.http.fetch, $.prompt.submit, $.session.id,
                       $.session.surfaces
❯ ./register.ts env reads: CLAUDE_CODE_ENTRYPOINT, CLAUDE_CONFIG_DIR, ESCRITORIO_PORT, HOME, USERPROFILE
```

## Desenvolver

```bash
claude --plugin-dir plugins/escritorio                  # carrega numa sessão, sem instalar
cd plugins/escritorio && claude plugin test             # testes (sem sessão, login nem rede)
cd plugins/escritorio-mensagens && claude plugin test
claude plugin validate --strict plugins/escritorio
```

Derivados dos plugins do [Habblaud](https://github.com/marmottajr/habblaud), de Márcio Junior (licença MIT).
