# Inventário: o que o app original tem e o estado no Rust

Lista de conferência da reescrita (fonte: a ajuda e os módulos da interface do app original em TypeScript + Electron). `[x]` feito e conferido por foto; `[~]` parcial; `[ ]` falta.

## Janela principal e barra de cima
- [x] Marca, ponto de conexão, contadores (somem conforme a largura), "precisa de você"
- [x] Painel lateral (botão e `[`)
- [x] Meu dia (estatísticas do dia) — botão de gráfico, tecla `D`, importa o histórico do app original (só leitura)
- [x] Histórico de sessões — botão de relógio, busca, conversa só leitura
- [x] Sessões de fora (importar, não importar, importar todas, mostrar sempre)
- [x] Novo agente (pasta, outra pasta, pedido, Começar)
- [x] Anexos (Anexar, soltar arquivos; até 8, de até 15 MB, copiados para `~/.local/share/escritorio-rs/anexos`) e ditado no Novo agente (Whisper local; o botão só aparece com o whisper-cli instalado, como no app original)
- [x] Feed de atividade (botão e `]`)
- [x] Configurações (barra de cima, barra lateral, aparência, editor, avisos, sons, idioma, sobre)
- [x] Ajuda (`?`)
- [x] Uso das contas (cartões, opção nas configurações; cache do .claude.json + tap de statusline)
- [x] Avisos (toasts) e notificações do sistema (notify-send em segundo plano, "precisa de você" e "concluiu"); sons (sino e estalo, pw-play), ligados de saída e tocando também com a janela sem foco; título "(N) Escritório"
- [x] Atalhos globais: `/` busca, `T` terminal, `P` próximo pedido, `D` meu dia, Esc em cascata

## Barra lateral
- [x] Busca (agente, projeto, conta)
- [x] Salas, agentes, subagentes em árvore, estado em palavras, espera de shell, avatares
- [x] Projetos dentro da sala (cabeçalho, recolher)
- [x] Recolher sala (seta), guardado entre aberturas
- [x] Ícone de terminal vivo na linha do agente (aparece com o mouse; aceso com o terminal aberto; pisca esperando você)
- [x] Menu da sala: Recolher, Renomear sala, Novo projeto…, Remover sala… (+ botão de novo projeto no cabeçalho)
- [x] Menu do agente: Renomear…, Bifurcar conversa, Abrir em outra janela, Novo projeto com esta conversa…, mover para projeto
- [x] Projetos: criar, renomear/subpasta, apagar, "+" nova sessão, "⋯", arrastar conversa para o projeto, nome leva a IDE à subpasta
- [x] Ponto piscando na sala recolhida com alguém esperando você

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
- [x] Árvore, abas, editor com as cores do VS Code ou do Zed, salvar, prévia do Markdown, barra de status, dica sem arquivo
- [x] Cores do git na árvore (mudou, novo, apagado riscado no fim, pasta com mudança, ignorados esmaecidos)
- [x] Alterações (diff lado a lado / coluna, linhas iguais recolhidas) e Histórico (branches, commits, arquivos do commit)
- [x] Ctrl+P buscar arquivo; Ctrl+F no arquivo
- [x] Menu da árvore: novo arquivo/pasta, renomear (F2), recortar/colar, lixeira (com confirmação), copiar arquivo/caminho, mandar para o terminal, mostrar na pasta; seleção com Ctrl/Shift
- [x] Arquivo mudou no disco: sem mudança aqui acompanha; com mudança, aviso (salvar o meu / ficar com o do disco); salvar confere a versão
- [x] Abrir no editor externo (Zed, VS Code, Cursor, Windsurf ou outro, nas Configurações), atualizar, branch no cabeçalho
- [x] Mandar trecho para o terminal (Ctrl+> e menu do editor: @arquivo#L1-5 na caixa da sessão do projeto)
- [x] Arrastar da árvore (e das Alterações) para outro programa: saindo da janela vira arrasto do sistema (Wayland, `external_drag_payload` do GPUI); com seleção, vão todos (não dá para conferir no Xvfb)
- [x] Ícones coloridos por tipo de arquivo e de pasta (subconjunto do Material Icon Theme, MIT, embutido; `ide/icones.rs`), na árvore, nas abas, no Ctrl+P e nas Alterações
- [x] Visor 3D de STL (binário e ASCII), 3MF (transformações, componentes, unidades, cores do padrão e da Bambu/Orca) e OBJ (crate `modelo3d`, desenho na CPU em várias threads): girar, zoom no mouse, mover, vistas Frente/Topo/Lado/Iso, arestas, medidas em mm; 7,4 milhões de triângulos em ~1,3 s de leitura e ~25 ms por quadro
- [x] Servidores de linguagem (LSP, crate `linguagens`): erros sublinhados e contados na barra de baixo, autocompletar, hover, ir para a definição (F12, Ctrl+clique) e ações de código (Ctrl+.); usa só o que já está instalado (rust-analyzer, typescript-language-server, pyright/pylsp, gopls, clangd e outros em `linguagens.json`); no Windows, cada servidor num Job Object
- [x] Aba provisória (a "de prévia" do VS Code; `ide/vista/provisoria.rs`): um clique na árvore, o Ctrl+P, as Alterações, o Histórico, os links do terminal e o F12 abrem o arquivo (ou o diff, a imagem, o modelo 3D) numa aba de nome em itálico que o próximo clique reaproveita (a antiga fecha como no "×", soltando o editor e o LSP); fica fixa com clique duplo no arquivo ou na aba, ao editar ou ao salvar; arquivo novo abre fixo
- [x] Botão do meio do mouse fecha a aba (no soltar, sobre a mesma aba), como o "×" (com mudança sem salvar, pergunta)
- [x] Abas que se arrastam e editor dividido (`ide/vista/grupos.rs`): arrastar uma aba muda a ordem (uma risca marca onde ela cai; arrastar fixa a aba provisória); "Dividir à direita" (o botão na barra das abas ou Ctrl+\) leva a aba ativa para um grupo novo à direita, cada grupo com as suas abas, a sua ativa e a sua aba provisória; arrastar uma aba para o outro grupo (na barra ou no conteúdo) a move, e para a metade da direita do editor, divide; fechar a última aba de um grupo fecha o grupo; a árvore, o Ctrl+P e os links abrem no grupo em foco (o último clicado). Um arquivo fica aberto num grupo só (não há duas vistas do mesmo arquivo); as abas da IDE não são guardadas ao fechar o app
- [x] Visor 3D: cores do OBJ (a difusa `Kd` do `.mtl` de `mtllib`/`usemtl`, relativo ao `.obj`, e a cor por vértice do MeshLab; texturas `map_Kd` ficam de fora), cor por triângulo do STL binário (VisCAM/SolidView: bit 15 e RGB 5-5-5; Materialise Magics: `COLOR=`/`MATERIAL=` no cabeçalho, ordem invertida e bit 15 = cor do objeto) e placas do Bambu Studio/Orca separadas: seletor "Todas · Placa 1 · Placa 2 …" na barra do visor (as vazias apagadas), cada placa de volta à cama com as medidas e o nome dela; o que vai em cada placa vem do `<plate>` do `Metadata/model_settings.config` (objeto e instância) e, sem ele, da posição do objeto na grade de placas (cama do `printable_area`, ⌈√n⌉ colunas, 1/5 de vão)
- [x] LSP: edições em vários arquivos (`WorkspaceEdit` das ações de código, do renomear e do `workspace/applyEdit`, com criar/renomear/apagar arquivo): o arquivo aberto muda no editor (um Ctrl+Z desfaz), o fechado muda no disco (UTF-8, mantendo o fim de linha; só dentro da sala; o servidor fica sabendo pelo `didChangeWatchedFiles`; apagar vai para a lixeira); renomear símbolo (F2, com `prepareRename`); auto-import (as `additionalTextEdits` do item aceito, resolvidas com `completionItem/resolve` quando o servidor pede, e o comando do item); snippets (`linguagens::snippet`) entram sem as marcas, com o cursor no primeiro campo; seção "Servidores de linguagem" nas Configurações (achado ou não, onde, e o caminho do `linguagens.json`)
- [ ] LSP: Tab entre os campos de um snippet (o editor do gpui-kit não tem); resolver o item do autocompletar antes de aceitar (a documentação dele no menu)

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
- [x] Acesso pelo celular (04/12/2026): o Remote Control do Claude Code (`--remote-control=<nome do agente ou da sala>`), desligado de saída; o padrão nas Configurações (seção Celular) vale para Continuar conversa, Nova sessão, retomar, bifurcar e assumir, e o Novo agente tem o interruptor para a sessão dele; só nas sessões no terminal (a conversa nativa, `-p`, não tem). Quem conecta é o Claude Code
- [x] Sessão encerrada antes da primeira mensagem (sem `<sessão>.jsonl`) não fica parada na sala: só é guardado quem tem a conversa gravada (o observador avisa o modelo ao achar o transcript, e procura de novo ao ver a sessão acabar); ao abrir, saem dos guardados os sem conversa (só lendo o `~/.claude`); retomar um parado sem conversa abre uma sessão nova
- [~] Pedido de permissão das sessões no terminal: fica na tela do Claude (o hook do plugin escritorio-permissoes recebe `skip`); o cartão na gaveta é só das conversas nativas antigas

## Terminal do Claude (01/12/2026)
- [x] Com o Claude pedindo o mouse: arrastar seleciona aqui (Ctrl+Shift+C copia), clique duplo/triplo seleciona palavra/linha, clique num link abre o link, clique simples no resto vai ao Claude; roda e botão direito vão ao Claude
- [x] Caminhos clicáveis em qualquer lugar do sistema: dentro de uma sala, na IDE dela; fora, numa aba avulsa da IDE (só a aba sai da sala; criar/renomear/apagar/mover continuam presos a ela); pasta de fora, no gerenciador de arquivos
- [x] Texto da conversa filtrada (Só prompts / Sem ferramentas) selecionável: arrastar atravessa as linhas, Ctrl+C copia sem interromper o Claude (`app/src/selecao.rs`, a seleção da janela do gpui_base)
- [x] Mouse com filtro ligado: a linha mandada ao Claude é a da tela dele (antes, com linhas em branco embaixo da pergunta, a opção marcada ficava abaixo do ponteiro)
- [x] Abas na barra da janela do terminal: os terminais da sala (a bifurcação com o mesmo título ganha um número) e o "›_ Terminal"

## Terminal encaixado embaixo (03/12/2026)
- [x] Painel embaixo da IDE, como o do VS Code (padrão; Configurações > Terminal ou o botão de soltar/encaixar na barra dele volta à janela flutuante): a mesma vista da conversa, da largura da área central, sem cobrir o editor; a borda de cima muda a altura (guardada no `interface.json`), o botão de maximizar ocupa a área central toda
- [x] Abas do painel (`app/src/painel.rs`): as sessões do Claude abertas nele (boneco, ponto do estado, "precisa de você" na dica), de qualquer sala, e os terminais comuns; "×" tira a sessão do Claude do painel (ela continua) ou encerra o shell; `exit` fecha a aba; "+" abre um shell na pasta do projeto aberto na IDE (sem agente; sem projeto, na pasta pessoal); o botão do meio do mouse numa aba faz o mesmo que o "×"
- [x] Ctrl+` (no ABNT2, Ctrl e a tecla à esquerda do 1) ou Ctrl+J, como no VS Code, abre e fecha o terminal de qualquer foco (editor, árvore, o próprio terminal: a tecla não vai ao programa); sem terminal, abre um shell
- [x] Os shells do painel sobrevivem ao app fechar e voltam como abas (os ids ficam no `interface.json`; os que não reaparecem em 20 s saem)
- [x] Shell do terminal comum em Configurações > Terminal (`sessoes/src/shells.rs`): Automático (o de antes), PowerShell 7, Windows PowerShell, Prompt de Comando, Git Bash (`--login -i`) e WSL (só com uma distribuição instalada), só os achados (PATH e os lugares de instalação); no Linux, os de `/etc/shells`; um que sumiu volta ao Automático
- [x] As abas do painel se arrastam para mudar a ordem (uma risca marca onde caem; a ordem fica no `interface.json`)

## Tarefas dos projetos (01/12/2026)
- [x] Aba Tarefas na IDE (ao lado de Arquivos), com o número de abertas (vermelho com atrasada ou para hoje): seções (`## Área`), checkpoints, notas, prazo em palavras, repetição (todo dia, toda semana, todo mês: a feita gera a próxima), "anotada há…" / "feita…", mostrar ou esconder as feitas, "Abrir o .md"
- [x] Caixa de tarefa nova com `#seção`, `@prazo` (hoje, amanhã, sexta, +3, 05/12) e `!semana`; clique duplo edita; + junta checkpoint; botão direito / ⋯: editar, checkpoint, repetir, apagar; menu de prazo (hoje, amanhã, sexta, segunda, uma semana, outra data)
- [x] Um Markdown por projeto em `~/.local/share/escritorio-rs/tarefas` (fora do repositório), no formato do plugin Tasks do Obsidian (📅 ➕ ✅ 🔁, 🤖 = feito pelo Claude); relido a cada 1 s (o Claude edita) e regravado linha a linha
- [x] O Claude das sessões abertas pelo app recebe `--add-dir` da pasta das tarefas e `--append-system-prompt` com o arquivo, o formato, como marcar/anotar e as abertas (sem hook, nada instalado no Claude Code)
- [x] Tarefas de todos os projetos (botão de lista na barra de cima, com o número de atrasadas e de hoje): por prazo, marcar direto, o projeto leva à aba dele
- [x] Abertas | Feitas (na aba e na visão de todos): as feitas separadas por dia (Hoje, Ontem, "sexta, 27/11"), com quantas foram pelo Claude; dentro do dia, por projeto (na visão de todos) e por seção, cada checkpoint embaixo da tarefa dele; o clique na caixa desmarca

## Windows (branch `windows`, 03/12/2026)
- [x] Compila e roda no Windows 10/11 (GPUI com DirectX); `cargo build`, `cargo test` e `cargo clippy` passam lá; `nucleo` e `sessoes` conferidos também para Linux (`--target x86_64-unknown-linux-gnu`)
- [x] Sessões: ConPTY próprio (`sessoes/src/filho_windows.rs`, sem herdar o cursor), processo suspenso até entrar num Job Object (cair o guardião encerra tudo, o papel do SIGHUP); Encerrar fecha o pseudoconsole primeiro (CTRL_CLOSE_EVENT: o Claude sai sozinho e apaga o registro) e encerra o job 3 s depois; socket AF_UNIX (`uds_windows`) em `%TEMP%\escritorio-rs`; o guardião sai do job do app (sobrevive ao app fechar) e o app reconecta
- [x] O guardião roda de uma cópia do programa (`%TEMP%\escritorio-rs\guardiao-<versão>.exe`): o `escritorio-rs.exe` pode ser trocado (atualizar, recompilar) com sessões abertas; as cópias de versões sem uso são apagadas
- [x] Ícone do programa (a logo, `assets/brand/escritorio.ico`, gerado por `ferramentas/icone-windows.ps1`) no executável, na janela e na barra de tarefas, com nome e versão ("Escritório") nas propriedades do arquivo (`crates/app/build.rs`)
- [x] Conferido por foto: Novo agente com o Claude Code de verdade (pergunta de confiança, teclado, pedido com aspas, acento, `&` e `%` chegando intacto), Claude trabalhando com ferramenta, título e "Concluiu em 5s" lidos do transcript, conversa filtrada (marca ⏺ em preto e branco), sala e agente na barra lateral, avisos, Encerrar, terminal comum (PowerShell 7), reconexão a uma sessão do Claude e a um shell depois de fechar o app, IDE com a árvore e o git (ramo, Alterações, arquivo novo)
- [x] Leitura do `~/.claude` no Windows: `%USERPROFILE%`, PID vivo (OpenProcess), `procStart` em FILETIME, caminhos `C:\` (salas, projetos, links do terminal, `file:///C:/`), sessões de fora (VS Code) aparecem para importar
- [x] `claude.exe` do PATH ou de `~\.local\bin`; o `claude.cmd` do npm vira o `claude.exe` do pacote (sem `cmd.exe`)
- [x] Shell: `pwsh`, Windows PowerShell, `COMSPEC`; abrir no sistema pelo `ShellExecuteW`; lixeira do Windows; Explorador com o item selecionado; sons pelo `PlaySoundW`; ditado com o ffmpeg (DirectShow); Zed em `%APPDATA%\Zed`; fontes do terminal do sistema (Cascadia/Consolas, Segoe UI Symbol e Segoe UI Emoji)
- [x] Programa de janela (`windows_subsystem = "windows"`): abrir o app não abre um console junto, e os programas de console que ele chama (git, ffmpeg, o editor, `claude` para parar o trabalho em segundo plano) rodam com `CREATE_NO_WINDOW` (`sessoes::sem_janela`); com `ESCRITORIO_RS_LOG`, as mensagens vão para o terminal de onde o app foi aberto
- [x] Copiar arquivos como arquivos: Copiar arquivo e Ctrl+C na árvore põem um `CF_HDROP` com "Preferred DropEffect" de cópia (`terminal/src/area_de_transferencia.rs`), para colar no Explorador, na área de trabalho, no Slack ou num e-mail
- [x] Notificações do sistema (`app/src/notificacoes.rs`): com a janela sem foco ou minimizada, "precisa de você" (e o pedido de permissão) e "concluiu" viram um toast do Windows (`Windows.UI.Notifications`, numa thread própria; título: o nome do agente; corpo: o texto do aviso da janela; sem som, o app toca o dele); uma por agente (a nova substitui a anterior), o mesmo evento não repete em 30 s, até 4 por minuto e três ou mais de uma vez num resumo ("2 precisam de você, 1 concluiu"); clicar (o `Activated` do toast, mandado à interface por um canal) traz a janela para a frente (restaura a minimizada) e seleciona o agente; somem ao voltar à janela e, a de "precisa de você", quando ele deixa de esperar. AppUserModelID `Escritorio.EscritorioRs` no processo e registrado em `HKCU\Software\Classes\AppUserModelId` (nome e ícone, gravado na pasta de dados), para funcionar sem o atalho do instalador; `ESCRITORIO_RS_NOTIFICAR_TESTE=<segundos>` manda uma de teste. O clique só funciona com o app aberto (sem ativador COM, o clique numa notificação antiga da central depois de fechar o app não abre nada)
- [x] Instalador e pacote de lançamento: Inno Setup 6 (`pacote/windows/escritorio.iss`), gerado por `pacote/windows/gerar.ps1` (`cargo build --release` com `crt-static`, sem depender do `vcruntime140.dll`, e o ISCC) em `target\pacote\Escritorio-<versão>-setup.exe` + `.sha256`; só para o usuário, sem administrador, em `%LOCALAPPDATA%\Programs\Escritorio`; atalho no menu Iniciar com o AppUserModelID `Escritorio.EscritorioRs` (o das notificações), opcionais desmarcados: área de trabalho, "Abrir o Escritório com o Windows" (`HKCU\...\Run`) e os plugins (só copiados para `plugins\`, com os comandos `claude plugin …` na última página: o instalador não escreve no `~\.claude`); desinstala por "Adicionar ou remover programas", pede para fechar o app aberto e pergunta antes de apagar a pasta de dados (calado, não apaga); textos em português
- [x] Atualização a partir de uma pasta (`app/src/atualizacao.rs`, `principal/atualizacao_ui.rs`; só no Windows): nada vai à internet. Configurações > Atualizações mostra a versão atual e a pasta (`pastaAtualizacoes` nas preferências; Escolher pasta…, com o seletor de pastas do sistema, e Limpar), "Procurar agora" e o resultado (na versão mais nova, versão X disponível, nenhum instalador, a versão que não será instalada e por quê, erro). A procura roda numa thread de fundo ao abrir o app e a cada 30 min: pega o `Escritorio-<x.y.z>-setup.exe` mais novo maior que a versão atual (comparada número a número; outros nomes ficam de fora) e confere o SHA-256 dele com o `.sha256` ao lado (o do `gerar.ps1`); sem `.sha256` ou com hash diferente, não oferece. Achando, um aviso no canto de baixo ("Versão X disponível · Depois · Instalar"; Depois cala essa versão até o app fechar). Instalar: com sessões ou terminais abertos, pede confirmação; confere o hash de novo, abre o instalador com `/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER /NORESTART /REABRIR=1` desligado do app (`DETACHED_PROCESS`, grupo próprio e `CREATE_BREAKAWAY_FROM_JOB`, como o guardião) e fecha o app; as sessões seguem com os guardiões. O `escritorio.iss` abre o app no fim com `/REABRIR=1`, mesmo calado; `gerar.ps1 -SubirVersao patch|minor|major` sobe a versão do workspace antes de compilar e avisa quando já existe um instalador da mesma versão. Conferido com um instalador falso (grava os argumentos e o PID do pai): rodou com os argumentos certos, sobreviveu ao app fechar (e ao job do app, com o app dentro de um job que deixa sair), e o app fechou; hash errado e instalador trocado depois da procura não instalam
- [ ] Atualização com o app dentro de um job que não deixa sair (`JOB_OBJECT_LIMIT_BREAKAWAY_OK` desligado): o instalador fica no job e morre se o job fechar antes de ele terminar (o mesmo limite do guardião); aberto pelo menu Iniciar não há job

## Temas de cores do VS Code (branch `windows-temas`, 04/12/2026)
- [x] Leitor de temas (`app/src/tema_vscode.rs`; só lê as pastas do VS Code, VSCodium e Cursor): JSONC (comentários, vírgula sobrando), `include` recursivo (até 8 níveis, sem laço), `tokenColors` em lista ou num `.tmTheme` (plist), `colors`, `semanticHighlighting`/`semanticTokenColors`; cores `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`; os padrões de cor do VS Code para escuro, claro e alto contraste (claro e escuro) quando o tema não diz
- [x] Personalizações do `settings.json` do usuário: `workbench.colorCustomizations`, `editor.tokenColorCustomizations` (grupos `comments`, `strings`, `keywords`… e `textMateRules`) e `editor.semanticTokenColorCustomizations`, gerais e por tema (`[Nome]`, com `*`)
- [x] Temas instalados: os embutidos e os das extensões do usuário (filtradas pelo `extensions.json`; rótulos `%chave%` pelo `package.nls.json`); o `workbench.colorTheme` (sem ele, Dark Modern); tema que não existe cai no padrão
- [x] Sintaxe: seletores do TextMate (prefixo por pontos, especificidade, vírgula, pais, exclusão `-`, empate fica com a regra de depois; cor e `fontStyle` resolvidos à parte) para os 41 nomes de captura do gpui-kit; consultas do tree-sitter ajustadas às gramáticas do VS Code: palavras de controle (`keyword.control`, roxo no Dark+) separadas das outras, palavras de declaração (`storage.type`: const, function, class, struct, def…), tipos embutidos (`support.type`), números do Rust, true/false/None, self/this, regex, e as convenções de nome (constantes em maiúsculas, classes do Python) na frente (no gpui-kit a primeira captura é a que vale)
- [x] Interface: as `colors` do tema nas cores do app (fundo, barras, painéis, abas, listas, bordas, foco, botões, git, avisos), com alfa composto sobre o fundo e contraste mínimo para o texto (o `foreground` ilegível cai no do editor; o botão secundário só se o texto for legível nele); editor: fundo, linha atual, seleção, cursor, números das linhas (normal e atual)
- [x] Terminal: as 16 cores ANSI, fundo, texto, cursor e seleção do tema; os terminais abertos mudam na hora
- [x] Fonte do editor do VS Code: `editor.fontFamily` (a primeira instalada da lista), `fontSize`, `lineHeight` (0 = automático, menor que 8 = multiplicador) e `fontLigatures`
- [x] Configurações > Aparência "Tema de cores": Seguir o VS Code (o padrão com o VS Code instalado e sem o Zed), Seguir o Zed (o padrão com o Zed), Padrão do app e a lista dos temas instalados no VS Code (escuros primeiro); aplica na hora; o `settings.json` (e o tema escolhido) é relido quando muda (a cada 2 s)
- [x] Conferido por foto (app de teste com pasta de dados própria), cor a cor contra o JSON do tema: Dark+ (Rust e Python), Light+ (Rust e TypeScript), Monokai (TypeScript) e Solarized Light (Python)
- [~] Aproximações: só os 41 nomes de captura do gpui-kit (sem `entity.name.namespace`, `meta.function-call` de classe, parâmetros, membros de enum…); sublinhado e riscado do `fontStyle` não aparecem; sem colorir pares de colchetes; a linha atual só com borda (`editor.lineHighlightBorder`) vira fundo; vários fundos translúcidos fixos do app ainda supõem tema escuro
- [x] Realce semântico pelo LSP (branch `windows-semantico`): o cliente (`linguagens/src/semantico.rs`, `servidor.rs`) anuncia `textDocument.semanticTokens` (inteiro, delta e faixa; tipos e modificadores padrão; formato relativo; sem sobreposição nem várias linhas; `augmentsSyntaxTokens`) e `workspace.semanticTokens.refreshSupport`, guarda a legenda do servidor, pede com delta quando dá (inteiro se o servidor não tem, faixa do documento todo se só tem faixa; delta que não cabe ou erro pede inteiro de novo), cancela o pedido anterior (`$/cancelRequest`) e decodifica as 5-tuplas relativas na codificação negociada (UTF-16 por padrão; corta no fim da linha, emoji e acentos em bytes do editor). A IDE (`ide/vista/lsp.rs`) pede ao abrir, ~300 ms depois de cada mudança e no `workspace/semanticTokens/refresh`; os tokens viram decorações do gpui-base sobre o tree-sitter (as antigas ficam até chegarem as novas e acompanham a edição: sem piscar); resposta de um texto que já mudou é descartada; servidor parado ou sem suporte limpa
- [x] Cores como no VS Code (`app/src/tema_semantico.rs`): `semanticTokenColors` do tema e `editor.semanticTokenColorCustomizations` do usuário (seletores `tipo.mod:ling`, `*.mod`; pontuação 100 − nível na hierarquia de tipos, +100 por modificador, +10 pela linguagem; empate fica com a de depois; cor, negrito, itálico, sublinhado e riscado à parte); sem regra, os escopos TextMate padrão do VS Code (a tabela embutida e os `semanticTokenTypes`/`semanticTokenScopes` das extensões instaladas, lidos dos `package.json`) pelo tema; o rust-analyzer tem uma tabela própria (a extensão dele não está instalada aqui). Só com `semanticHighlighting` do tema ou `editor.semanticHighlighting.enabled` (o `false` desliga); Configurações > Aparência mostra se está ligado e por quê
- [x] Conferido por foto (app de teste com pasta de dados própria, Dark+): Rust (namespace #4EC9B0, membro de enum #4FC1FF, parâmetros e variáveis #9CDCFE, static #9CDCFE, `println!` #569CD6, `{total}` no formato #9CDCFE, lifetime #569CD6, mutáveis sublinhados) e TypeScript (membro de enum, propriedade `readonly` e `const` #4FC1FF, parâmetros #9CDCFE, `console`/`Math` #9CDCFE)
- [~] Aproximações do realce semântico: a tabela do rust-analyzer é a da extensão de memória (sem ela instalada para ler); lê todas as extensões instaladas, mesmo as desativadas; só temas do VS Code (seguindo o Zed ou o padrão do app, não há realce semântico); o pyright não manda tokens; logo depois de digitar, o trecho novo fica só com o tree-sitter até a resposta (~300 ms + o servidor)

## Outros
- [x] Entregas: não se aplica (no app original só aparece na página do celular, com o acesso remoto)
- [ ] Codex
- [ ] Traduções (en/es/fr): ficam para depois, (o app original também nasceu em português)
