# escritorio (plugin do Claude Code)

Liga cada sessão do Claude Code ao Escritório, sem ler a conversa: grava o uso do plano (5 horas e semana) em
`~/.escritorio/usage/<conta>.json` para os cartões de uso do app, mostra embaixo do prompt quando outra sessão precisa
de você e adiciona o comando `/escritorio`, um resumo do escritório respondido pelo próprio plugin (não chama o modelo).
Fala só com `127.0.0.1:$ESCRITORIO_PORT` (padrão 4747). Detalhes e instalação em [../README.md](../README.md).
