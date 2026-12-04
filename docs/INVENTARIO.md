# Inventário: o que o app original tem e o estado no Rust

Lista de conferência da reescrita (fonte: a ajuda e os módulos da interface do app original em TypeScript + Electron). `[x]` feito e conferido por foto; `[~]` parcial; `[ ]` falta.

## Janela principal e barra de cima
- [x] Marca, ponto de conexão, contadores (somem conforme a largura), "precisa de você"
- [x] Painel lateral (botão e `[`)
- [x] Centro sem nada aberto (03/12/2026): as salas na ordem da barra lateral, com a cor delas, e o clique abre a sala; sem nenhuma sala, "Seu escritório está vazio" com o botão Novo agente
- [x] Meu dia (estatísticas do dia) — botão de gráfico, tecla `D`, importa o histórico do app original (só leitura)
- [x] Histórico de sessões — botão de relógio, busca, conversa só leitura
- [x] Sessões de fora (importar, não importar, importar todas, mostrar sempre)
- [x] Novo agente (pasta, outra pasta, pedido, Começar)
- [x] Anexos (Anexar, soltar arquivos; até 8, de até 15 MB, copiados para `~/.local/share/escritorio-rs/anexos`) e ditado no Novo agente (Whisper local; o botão só aparece com o whisper-cli instalado, como no app original)
- [x] Feed de atividade (botão e `]`)
- [x] Configurações (barra de cima, barra lateral, editor, avisos, sons, idioma, sobre)
- [x] Ajuda (`?`)
- [x] Ícone na bandeja do sistema (04/12/2026): o clique traz a janela principal (no Hyprland, pelo foco dele) e a reabre se ela foi fechada com outra janela aberta; o menu mostra quantas sessões e terminais estão abertos e fecha o app deixando-os rodando ou encerrando tudo antes (espera até 5 s). StatusNotifierItem pelo D-Bus da sessão (crate `ksni`); sem barra que mostre a bandeja, segue sem o ícone, e ele volta sozinho quando a barra reinicia. Teste: `ferramentas/bandeja-falsa.py` com `ferramentas/dbus-teste.conf` e `DBUS_DEMO` no `rodar.sh`
- [x] Uso das contas (cartões, opção nas configurações; cache do .claude.json + tap de statusline)
- [x] Avisos (toasts) e notificações do sistema (notify-send em segundo plano); sons (sino e estalo, pw-play), ligados de saída e tocando também com a janela sem foco; título "(N) Escritório"
- [x] Atalhos globais: `/` busca, `T` terminal, `P` próximo pedido, `D` meu dia, Esc em cascata; ↑ ↓ andam pelos agentes da barra lateral na ordem dela (sem as salas recolhidas e os projetos fechados; a lista rola até o escolhido, com o nome da sala à vista) e Enter abre o terminal (03/12/2026); `M` abre o "Mover para outra sala" do agente selecionado ao lado dele. Nos menus de contexto, ↑ ↓ marcam um item e Enter escolhe; o item desativado diz o porquê com o mouse em cima (a dica existia e não aparecia)

## Barra lateral
- [x] Busca (agente, projeto, conta)
- [x] Salas, agentes, subagentes em árvore, estado em palavras, espera de shell, avatares
- [x] Projetos dentro da sala (cabeçalho, recolher)
- [x] Recolher sala (seta), guardado entre aberturas
- [x] Ícone de terminal vivo na linha do agente (aparece com o mouse; aceso com o terminal aberto; pisca esperando você)
- [x] Menu da sala: Recolher, Nova sessão na sala (03/12/2026), Renomear sala, Novo projeto…, Fixar a sala / Deixar de fixar (fica mesmo vazia; `pinned-rooms.json` nos dados do app, alfinete ao lado do nome, e vazia diz "arraste uma conversa para cá"; 03/12/2026), Remover sala… (+ botão de novo projeto no cabeçalho)
- [x] Menu do agente: Renomear…, Bifurcar conversa, Abrir em outra janela, Novo projeto com esta conversa…, mover para projeto
- [x] Projetos: criar, renomear/subpasta, apagar, "+" nova sessão, "⋯", arrastar conversa para o projeto, nome leva a IDE à subpasta
- [x] Ponto piscando na sala recolhida com alguém esperando você
- [x] Barra lateral com largura ajustável (03/12/2026): puxar a borda (220 a 560 px), clique duplo nela volta aos 300; guardada em `interface.json`
- [x] Arrastar e soltar (03/12/2026): a conversa vai para outra sala (a sala de destino se tinge com a cor dela) ou para um projeto de outra sala (a seção do projeto se tinge); a pasta não muda (`cwd` do agente: roda, é guardada e retomada lá; a IDE e o "Mandar para o terminal" seguem a pasta; o painel do agente mostra "Pasta" quando ela não é a da sala). A sala para onde foi levada fica presa à conta + sessão em `projetos.json` (`salas`), vale parada, retomada noutro processo, depois de /clear e de reiniciar; a sala que fica vazia sai, e "Voltar para <pasta>" a traz de volta; remover a sala devolve as conversas levadas para ela. Menu do agente: Mover para outra sala…. Salas e projetos mudam de ordem arrastando o nome (linha de onde vai entrar), guardado em `interface.json`. Arrastando perto da borda de cima ou de baixo da lista, ela rola sozinha (mais rápido quanto mais perto); Esc cancela o arrasto (sem chegar ao Claude, mesmo com o terminal em foco). /resume no mesmo terminal de uma conversa levada mostra ela na sala dela (o /clear mantém a sala do terminal); a conversa parada abre pelo transcript da pasta; o personagem é o da pasta, não o da sala para onde foi levada; o id do processo que saiu é esquecido (um pid reaproveitado não herda a sala)

## Conversa (janela do terminal)
- [x] Conversa do transcript, filtros, Markdown, ferramentas, perguntas marcadas, recolher longos
- [x] Conversa nativa: caixa, fila, interromper, modo (Shift+Tab), permissões, perguntas, plano, ditado
- [x] Terminal comum (aba), Claude no modo terminal (rodapé)
- [x] Bifurcar, Assumir daqui, Encerrar (confirmação), Continuar conversa
- [x] Menus de modo e de modelo (clique no chip)
- [x] "/" comandos e "@" arquivos (↑ ↓ Tab Enter Esc); colar imagem (Ctrl+V) e soltar arquivos (imagem vira anexo, o resto @caminho), com miniaturas
- [x] "Abrir no terminal" / "Abrir na conversa nativa"
- [x] Busca na conversa (lupa, Ctrl+F) com contador (refaz ao trocar o filtro)
- [x] Copiar (prompt, resposta, comando, resultado)
- [x] Maximizar, mover pela barra, redimensionar pelas bordas, clique duplo devolve, janela separada (voltar para dentro), várias janelas; no Hyprland flutua e volta ao lugar
- [x] Sino (outro terminal precisa de você), com lista quando são vários
- [x] Links (web e caminhos de arquivo) na conversa e no terminal: sublinhado com o mouse em cima, caminho abre na IDE na linha certa

## IDE
- [x] Árvore, abas, editor com cores do Zed, salvar, prévia do Markdown, barra de status, dica sem arquivo
- [x] Cores do git na árvore (mudou, novo, apagado riscado no fim, pasta com mudança, ignorados esmaecidos)
- [x] Alterações (diff lado a lado / coluna, linhas iguais recolhidas) e Histórico (branches, commits, arquivos do commit)
- [x] Ctrl+P buscar arquivo; Ctrl+F no arquivo
- [x] Menu da árvore: novo arquivo/pasta, renomear (F2), recortar/colar, lixeira (com confirmação), copiar arquivo/caminho, mandar para o terminal, mostrar na pasta; seleção com Ctrl/Shift
- [x] Arquivo mudou no disco: sem mudança aqui acompanha; com mudança, aviso (salvar o meu / ficar com o do disco); salvar confere a versão
- [x] Zed (abrir no Zed), atualizar, branch no cabeçalho
- [x] Mandar trecho para o terminal (Ctrl+> e menu do editor: @arquivo#L1-5 na caixa da sessão do projeto)
- [x] Arrastar da árvore (e das Alterações) para outro programa: saindo da janela vira arrasto do sistema (Wayland, `external_drag_payload` do GPUI); com seleção, vão todos (não dá para conferir no Xvfb)

## Painéis à direita
- [x] Painel do agente (boneco, conta, sala, estado, Abrir terminal, Agora, subagentes, linha do tempo, números)
- [x] Painel da sala (Continuar conversa, Nova sessão, agentes, atividade recente)
- [x] Demitir (confirmação; trabalhando encerra a sessão)
- [x] Renomear (clique duplo no nome) e editor de personagem (lápis: peças, prévia, sortear, salvar, voltar ao sorteio)
- [x] Mandar mensagem: a portinha dos plugins (127.0.0.1:4747, ou a seguinte livre), `ESCRITORIO_PORT` nas sessões abertas aqui, fila com presença, entrega e confirmação, atividade "Mensagem pelo Escritório"; `/api/mod/summary` para o aviso embaixo do prompt

## Sessões só no terminal (decisão de 30/11/2026)
- [x] Todas as sessões (Novo agente, Nova sessão, Continuar, Bifurcar, Assumir, "+" do projeto) abrem no Claude Code de verdade, num terminal daqui; a conversa nativa não abre mais (as que já rodavam seguem, com "Abrir no terminal")
- [x] A tela do Claude ocupa a janela e recebe o foco sozinha. Filtros: "Tudo" = a tela inteira do Claude; "Só prompts" e "Sem ferramentas" = a conversa filtrada (do transcript) em cima e, embaixo, só a parte viva da tela do Claude (`terminal/src/claude.rs`: "trabalhando…", ferramenta rodando, caixa de digitar, perguntas); o Claude Code 2.1 roda na tela alternativa, então o terminal não tem o histórico para filtrar. Painel de tela cheia (/config) aparece inteiro
- [x] Teclas: Tab e Shift+Tab chegam ao Claude (a interface não pula de campo), Shift+Enter, Esc, Ctrl+V (imagem pelo próprio Claude), colagem entre colchetes, roda do mouse
- [x] Símbolos do Claude (⏺ ⎿ ✻ ⏵ ❯) em fonte de texto; emoji colorido (✅ 🔐) na fonte de emoji
- [x] Links OSC 8 (file:// abre na IDE, http(s) no navegador) além dos caminhos e endereços achados no texto
- [x] Soltar arquivo na tela do Claude (do gerenciador de arquivos ou arrastando da árvore da IDE): o caminho vai colado
- [~] Pedido de permissão das sessões no terminal: fica na tela do Claude (o hook do plugin escritorio-permissoes recebe `skip`); o cartão na gaveta é só das conversas nativas antigas

## Terminal do Claude (01/12/2026)
- [x] Com o Claude pedindo o mouse: arrastar seleciona aqui (Ctrl+Shift+C copia), clique duplo/triplo seleciona palavra/linha, clique num link abre o link, clique simples no resto vai ao Claude; roda e botão direito vão ao Claude
- [x] Caminhos clicáveis em qualquer lugar do sistema: dentro de uma sala, na IDE dela; fora, numa aba avulsa da IDE (só a aba sai da sala; criar/renomear/apagar/mover continuam presos a ela); pasta de fora, no gerenciador de arquivos
- [x] Texto da conversa filtrada (Só prompts / Sem ferramentas) selecionável: arrastar atravessa as linhas, Ctrl+C copia sem interromper o Claude (`app/src/selecao.rs`, a seleção da janela do gpui_base)
- [x] Mouse com filtro ligado: a linha mandada ao Claude é a da tela dele (antes, com linhas em branco embaixo da pergunta, a opção marcada ficava abaixo do ponteiro)
- [x] Abas na barra da janela do terminal: os terminais da sala (a bifurcação com o mesmo título ganha um número) e o "›_ Terminal"
- [x] Conversa filtrada (Só prompts / Sem ferramentas): o plano aparece como mensagem ("Plano" e o estado: esperando você aprovar, aprovado, recusado com o seu pedido), e a caixa do plano na tela do Claude sai da parte viva (fica só a pergunta de aprovar); as perguntas respondidas aparecem com a resposta (→); a resposta chegando aparece embaixo enquanto o Claude escreve (ele só grava no transcript no fim), sem repetir a do transcript; a frase do Claude colada em cima de uma pergunta não aparece duas vezes
- [x] Markdown da conversa: código com linha comprida quebra (antes sumia na borda), tabela sem grade (linha entre as fileiras, coluna na largura do conteúdo), `- [x]` / `- [ ]` com ✓ e ○
- [x] Barra de cima em janela estreita: os cartões de uso encolhem (sem a pasta e o "↻ em …"; mais estreita, só as porcentagens) em vez de ficar por cima dos botões; Configurações rolam por dentro numa janela baixa; a IDE não passa por baixo da gaveta da Sala
- [x] ⚠️ (com o seletor de emoji) no terminal: o símbolo de texto seguido do FE0F (⚠️ ✔️ ❤️ ☀️ ℹ️ ▶️…) ocupa 2 colunas na grade, como o Claude conta, e sai com a fonte de emoji colorida em vez do ▲ de texto (crate `grade`: entre o leitor de sequências e o `Term`, refaz a célula como caractere largo; o terminal da interface e a tela do guardião passam por ela, então a tela refeita ao reconectar sai igual; 03/12/2026)
- [ ] ℹ️ ©️ ™️ ▶️ ocupam as 2 colunas certas mas saem com a fonte de texto (o ⚠️ ✔️ ❤️ ☀️ ✅ saem coloridos). Causa (04/12/2026, conferido com um programa de teste): o GPUI só aceita como fonte principal, ou na lista de reservas, uma fonte que tenha "m", então a Noto Color Emoji nunca é pedida; o emoji colorido só entra pela reserva do próprio cosmic-text, que para esses quatro prefere uma fonte de texto do sistema. Testado e sem efeito: uma fonte principal só com o "m". Corrigir pede desenhar esses emoji à mão ou mudar o GPUI
- [x] Cores da conversa no tema claro (03/12/2026): saem do texto e do apagado do tema (prompt, ferramentas, resultado, Markdown, código), e os véus fixos brancos (realce do prompt, faixas, barras de uso, arrastar por cima) viram um véu que segue o tema (`Tema::tinta`: branco no escuro, preto no claro); sem tema do Zed, a paleta padrão conta como escura. A tela do Claude em si (as cores do diff) segue o tema escolhido no próprio Claude Code (/theme)

## Tarefas dos projetos (01/12/2026)
- [x] Aba Tarefas na IDE (ao lado de Arquivos), com o número de abertas (vermelho com atrasada ou para hoje): seções (`## Área`), checkpoints, notas, prazo em palavras, repetição (todo dia, toda semana, todo mês: a feita gera a próxima), "anotada há…" / "feita…", mostrar ou esconder as feitas, "Abrir o .md"
- [x] Caixa de tarefa nova com `#seção`, `@prazo` (hoje, amanhã, sexta, +3, 05/12) e `!semana`; clique duplo edita; + junta checkpoint; botão direito / ⋯: editar, checkpoint, repetir, apagar; menu de prazo (hoje, amanhã, sexta, segunda, uma semana, outra data)
- [x] Um Markdown por projeto em `~/.local/share/escritorio-rs/tarefas` (fora do repositório), no formato do plugin Tasks do Obsidian (📅 ➕ ✅ 🔁, 🤖 = feito pelo Claude); relido a cada 1 s (o Claude edita) e regravado linha a linha
- [x] O Claude das sessões abertas pelo app recebe a permissão de ler e editar a pasta das tarefas (regras `Read`/`Edit` pelo `--settings`, só da sessão; não `--add-dir`, que no Claude Code 2.1.33x pede para confiar na pasta toda vez) e `--append-system-prompt` com o arquivo, o formato, como marcar/anotar, o jeito de escrever (frase curta e simples; as feitas começam por "Adicionado:", "Corrigido:", "Removido:" ou "Alterado:" e, quando não mudam o produto, "Testado:", "Conferido:", "Aprovado:" ou "Publicado:"; sem hash nem nome de arquivo) e as abertas (sem hook, nada instalado no Claude Code)
- [x] Tarefas de todos os projetos (botão de lista na barra de cima, com o número de atrasadas e de hoje): por prazo, marcar direto, o projeto leva à aba dele
- [x] Abertas | Feitas (na aba e na visão de todos): as feitas separadas por dia (Hoje, Ontem, "sexta, 27/11"), com quantas foram pelo Claude; dentro do dia, por projeto (na visão de todos) e pelo tipo, com uma cor para cada (Adicionados, Alterados, Corrigidos, Removidos, Publicados; Testados, Conferidos e Aprovados apagados), o texto sem o tipo e a mesma frase uma vez só; as sem tipo por seção, cada checkpoint embaixo da tarefa dele; o clique na caixa desmarca

## Outros
- [x] Entregas: não se aplica (no app original só aparece na página do celular, com o acesso remoto)
- [ ] Codex
- [ ] Traduções (en/es/fr): ficam para depois, (o app original também nasceu em português). O seletor de idioma das Configurações só guarda a escolha (o texto embaixo dele avisa)
