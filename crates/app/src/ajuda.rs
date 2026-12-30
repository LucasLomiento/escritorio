//! A ajuda ("?"), port de `client/src/ui/help.ts`: o que a barra lateral mostra, as atividades, a IDE, o terminal, os
//! atalhos e a privacidade. Os textos são os do app original; a privacidade diz o que vale aqui (não há servidor).

use crate::atalhos::Acao;
use crate::tema::Tema;
use gpui::{div, px, svg, AnyElement, App, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};

const STATUS: [(&str, &str, &str); 6] = [
    ("trabalhando", tm!("Trabalhando"), tm!("Processando um pedido: lendo, editando, rodando comandos.")),
    ("precisa", tm!("Precisa de você"), tm!("Precisa de você: uma permissão, uma pergunta ou uma escolha no terminal.")),
    ("shell", tm!("Esperando o shell"), tm!("Terminou o turno, mas deixou um comando rodando (testes, build…); o cronômetro mostra há quanto tempo.")),
    ("ocioso", tm!("Ocioso"), tm!("Terminou e espera a próxima instrução.")),
    ("concluido", tm!("Concluído"), tm!("Subagente que concluiu e entregou o resultado.")),
    ("saindo", tm!("Saindo"), tm!("A sessão foi fechada.")),
];

const ICONES: [(&str, &str); 16] = [
    ("📨", tm!("Recebeu um pedido")),
    ("💭", tm!("Pensando")),
    ("📖", tm!("Lendo arquivo")),
    ("🔎", tm!("Buscando no código")),
    ("✏️", tm!("Editando")),
    ("📝", tm!("Escrevendo arquivo")),
    ("💻", tm!("Comando no terminal")),
    ("⏳", tm!("Esperando um shell")),
    ("🧪", tm!("Rodando testes")),
    ("🌐", tm!("Pesquisando na web")),
    ("🗒️", tm!("Organizando tarefas")),
    ("👥", tm!("Chamando subagentes")),
    ("✋", tm!("Precisa de você")),
    ("✅", tm!("Concluiu")),
    ("❌", tm!("Shell falhou")),
    ("⚠️", tm!("Algo deu errado")),
];

const INTRO: &str = tm!("À esquerda, os projetos (cada um uma pasta) e, dentro de cada um, as sessões do Claude Code, cada uma um personagem, com o que está fazendo agora e os subagentes logo abaixo. No centro, os arquivos do projeto escolhido; à direita, os detalhes do projeto ou do agente. Tudo roda neste computador.");

const IDE: [&str; 15] = [
    tm!("Clique num projeto ou num agente para abrir a pasta no centro. Clicar num agente abre também o terminal dele; o botão direito mostra os detalhes à direita."),
    tm!("Arquivos: a árvore do projeto. Amarelo mudou, verde é novo, riscado em vermelho foi apagado; pastas com alteração ganham um ponto."),
    tm!("Alterações: o painel do git, como o GitHub Desktop. Em cima, a branch (clique para trocar, criar, renomear ou apagar) e o botão de sincronizar (Publicar branch, Push, Pull ou Buscar; o app só fala com o remoto quando você clica). No meio, o que mudou desde o último commit: a caixa de cada arquivo o inclui no commit, o clique mostra o diff e o botão direito descarta (vai para a lixeira), ignora ou mostra na pasta. Embaixo, o resumo, a descrição e o botão de commit (ou {git_commit}), com Amend e Desfazer."),
    tm!("Histórico: os branches, os stashes e os commits recentes. Clique num commit para ver os arquivos dele e o diff de cada um; o botão direito copia o SHA, reverte, cria uma branch a partir dele ou faz checkout."),
    tm!("{ide_quick_open} busca um arquivo pelo nome; dentro de um arquivo, {editor_find} procura no texto."),
    tm!("O ▶ na barra das abas ({ide_run_file}) roda o arquivo aberto (Python, JavaScript, TypeScript, shell, PowerShell…), com a saída embaixo dos editores; clique nela para digitar no programa. Numa página HTML, o botão abre o navegador, e a página recarrega quando você salva. No package.json, ele lista os scripts do projeto."),
    tm!("Buscar (ou {ide_find_in_files}, que já traz o texto selecionado no editor) procura em todos os arquivos do projeto, como no VS Code: Aa diferencia maiúsculas, ab só a palavra inteira, .* usa expressão regular; em “…”, os arquivos a incluir e a excluir (ex.: *.rs, src/**). O .gitignore vale, e binários e arquivos grandes ficam de fora. Clique num resultado para abrir o arquivo com o termo selecionado. A seta à esquerda mostra o Substituir ($1, $2… no modo regex): os arquivos abertos mudam no editor (Ctrl+Z desfaz) e os outros no disco, sempre depois de confirmar."),
    tm!("Para mandar um arquivo para outro programa (Slack, gerenciador de arquivos), arraste da árvore para lá, ou selecione e use {tree_copy} e cole no outro programa. Ctrl+clique e Shift+clique selecionam vários; o botão direito tem Copiar caminho e Mostrar na pasta."),
    tm!("O arquivo aberto é editável: {ide_save} salva (a aba com ● tem mudança sem salvar). Se um agente mexer no arquivo enquanto você edita, a aba avisa e você escolhe com qual ficar. Sem mudança sua, ela acompanha o disco sozinha."),
    tm!("Como no VS Code, um clique na árvore (ou o {ide_quick_open}, as Alterações e os links do terminal) abre o arquivo numa aba provisória, de nome em itálico, que o próximo clique reaproveita. Ela fica quando você edita ou salva, ou com clique duplo no arquivo ou na própria aba. O botão do meio do mouse numa aba a fecha, como o “×”."),
    tm!("Na árvore, o botão direito cria arquivos e pastas, renomeia ({tree_rename}), recorta e cola para mover ({tree_cut}, {tree_paste}) e manda para a lixeira ({tree_delete}). Nada é apagado de vez."),
    tm!("Num .md, o botão Prévia, no canto das abas, mostra o texto formatado ao lado enquanto você escreve."),
    tm!("Arraste as abas para mudar a ordem. O botão de colunas no canto das abas (ou {ide_split_editor}) divide o editor: a aba ativa vai para um grupo à direita, cada um com as suas abas; arraste uma aba de um grupo para o outro, ou para a metade da direita do editor. Fechar a última aba de um grupo fecha o grupo; a árvore abre o arquivo no grupo em que você clicou por último."),
    tm!("Tarefas: cada projeto tem a aba Tarefas na IDE (ao lado de Arquivos). Escreva e aperte Enter; #seção agrupa por área, @sexta (ou @05/12, @amanhã, @+3) põe prazo e !semana repete (também !dia e !mes). Clique duplo edita, o + junta checkpoints, o botão direito tem o resto. O botão de lista na barra de cima mostra as de todos os projetos por prazo; em Feitas (lá e na aba), o que foi feito em cada dia (hoje, ontem e antes), separado pelo tipo: adicionado, alterado, corrigido, removido, publicado, testado, conferido, aprovado."),
    tm!("O Claude das sessões abertas pelo Office recebe a lista do projeto: lê o que falta, anota quando você pedir (“anota como tarefa…”) e marca o que terminar (aparece com o ícone de robô). A lista é um Markdown em ~/.local/share/escritorio-rs/tarefas, fora do repositório."),
];

const TERMINAL: [&str; 22] = [
    tm!("Nos detalhes de um projeto, “Nova sessão” abre um Claude Code novo na pasta e “Continuar conversa” retoma a última conversa dele."),
    tm!("Nos detalhes de um agente, “Abrir terminal” (ou a tecla {app_toggle_agent_terminal}) mostra o terminal. Nas sessões abertas aqui, ele é o Claude Code de verdade: dá para digitar e responder."),
    tm!("Sessão aberta em outro terminal: “Assumir daqui” fecha a sessão lá e continua a mesma conversa aqui."),
    tm!("As teclas são as do foot: Shift+Enter quebra a linha, {terminal_copy} copia, {terminal_paste} cola, Esc interrompe o Claude."),
    tm!("Fechar a janela do terminal não encerra a sessão; “Encerrar sessão”, no ⋯ da barra do terminal, encerra (a conversa fica salva)."),
    tm!("O painel de baixo fica encaixado embaixo da IDE, como no VS Code: uma aba para cada sessão do Claude posta nele, com o boneco e o estado. A borda de cima muda a altura; o botão de maximizar ocupa a área toda. O “×” da aba (ou o botão do meio do mouse nela) só tira a sessão do painel: ela continua."),
    tm!("{panel_toggle} (no teclado ABNT2, a tecla do ` é a da esquerda do 1) abre e fecha o painel de baixo de qualquer lugar, até de dentro dele. O botão de soltar, na barra do terminal, volta à janela flutuante por cima da IDE (e o de encaixar, nela, traz de volta); fica gravado em Configurações > Terminal."),
    tm!("Os agentes ficam no projeto depois que a sessão acaba (inclusive depois de reiniciar o computador), parados. Clique num deles: “Continuar conversa” retoma de onde parou. “Demitir”, no topo do painel do agente, tira do escritório (se ele estiver trabalhando, encerra a sessão antes; a conversa continua salva)."),
    tm!("Grupos: separe as conversas de trabalhos diferentes que partem do mesmo projeto. O ícone de pasta com + no nome do projeto (ou o botão direito nele) cria um, com uma subpasta opcional. Arraste um agente para o grupo (ou use o botão direito nele); o + do grupo abre uma sessão nova já dentro dele, na pasta do projeto. Clicar no grupo abre a IDE na subpasta dele; o ▾ recolhe. Apagar um grupo não apaga nenhuma conversa."),
    tm!("Arrastar organiza a barra lateral: solte um agente em outro projeto (ou num grupo de outro projeto) para ele aparecer lá; a pasta dele não muda, ele continua trabalhando e é retomado onde começou (o botão direito tem também Mover para outro projeto…, que a tecla {app_move_agent} abre). Arraste o nome de um projeto ou de um grupo para mudar a ordem; Esc cancela o arrasto. O projeto que fica sem ninguém sai do escritório, a não ser que esteja fixado (botão direito nele, Fixar projeto)."),
    tm!("“Levar para uma janela separada”, no ⋯ da barra do terminal, leva o terminal para uma janela separada, que dá para arrastar pela barra para qualquer lugar (até outro monitor); as próximas conversas abrem lá também (com mais de uma janela aberta, na última que você usou), até o botão de voltar para dentro."),
    tm!("Solte um arquivo no terminal (do gerenciador de arquivos ou da árvore) para mandar o caminho ao Claude; imagem vai anexada."),
    tm!("No editor, selecione linhas e use {editor_mention_selection} (ou o botão direito, Mandar para o terminal) para escrever a menção do trecho no terminal da sessão do projeto."),
    tm!("Fechar o Office não fecha os terminais abertos aqui: eles voltam sozinhos, com a tela."),
    tm!("No terminal interativo, um caminho de arquivo ou pasta do projeto (relativo, completo ou com :linha) vira link: clique para abrir na IDE, já na linha."),
    tm!("Endereços da web na conversa e no terminal (https://…, localhost:3000) também viram link: o clique abre no seu navegador."),
    tm!("Sessões do Claude abertas fora do Office (num terminal do sistema) não entram sozinhas na barra lateral: o ícone no canto de cima, à direita, mostra quantas há e pergunta se importa cada uma. Configurações > Barra lateral volta ao jeito antigo."),
    tm!("O nome de cada agente é o da conversa (o título que o Claude dá). Para trocar: botão direito no agente, Renomear…, ou clique duplo no nome no painel do agente."),
    tm!("Quando outro terminal precisa de você, um sino aparece no canto de cima da janela de terminal: o clique leva até ele, na janela em que ele já está aberto; se ele é uma das abas da sua, ela só troca de aba. \"Abrir em outra janela\", no ⋯ da barra do terminal (ou no botão direito do agente), abre mais uma janela de terminal. O botão do terminal, ao lado do ⋯, abre um terminal na pasta da sessão, para rodar comandos sem o Claude: numa janela de terminal, numa aba ao lado da sessão (fechar a janela o encerra); na janela principal, o do sistema."),
    tm!("Com mais de uma sessão no projeto (uma bifurcação, por exemplo), a barra da janela ganha uma aba para cada uma."),
    tm!("As sessões abertas aqui rodam no Claude Code de verdade, num terminal do Office: a tela dele aparece inteira (permissões, perguntas, planos, /config, /usage, Shift+Tab para o modo, Esc para interromper, Ctrl+V cola imagem). Só prompts e Sem ferramentas mostram a conversa filtrada em cima (dá para selecionar e copiar com Ctrl+C) e, embaixo, a caixa de digitar do Claude; Tudo volta à tela inteira."),
    tm!("Quando o limite de 5 horas ou da semana acaba, a sessão no terminal continua aberta: assim que o limite renova, é só mandar a próxima mensagem nela."),
];

const PRIVACIDADE: [&str; 3] = [
    tm!("A interface e a leitura das sessões rodam neste computador. Em Configurações > Atualizações você controla a consulta ao GitHub. O Office só baixa uma atualização se você aceitar."),
    tm!("As sessões do Claude são só lidas (~/.claude); os dados do Office ficam em ~/.local/share/escritorio-rs."),
    tm!("Sem conta, login ou telemetria. A IDE fica na pasta do projeto e manda os arquivos excluídos para a lixeira."),
];

/// Uma linha da tabela de atalhos: a ação, com a tecla configurada (Configurações > Atalhos de teclado), ou uma tecla
/// fixa (as setas, o Esc em cascata).
enum Linha {
    A(Acao),
    Fixa(&'static str, &'static str),
}

const ATALHOS: [Linha; 17] = [
    Linha::A(Acao::BuscarAgente),
    Linha::Fixa("↑ ↓", tm!("Andar pelos agentes da barra lateral (Enter abre o terminal); num menu, marcar um item (Enter escolhe)")),
    Linha::A(Acao::MoverAgente),
    Linha::A(Acao::TerminalDoAgente),
    Linha::A(Acao::AlternarPainel),
    Linha::A(Acao::BuscarArquivo),
    Linha::A(Acao::BuscarNosArquivos),
    Linha::A(Acao::BuscarNoArquivo),
    Linha::A(Acao::TerminalBuscar),
    Linha::A(Acao::QuebraDeLinha),
    Linha::A(Acao::MencionarSelecao),
    Linha::A(Acao::ProximoPedido),
    Linha::A(Acao::MeuDia),
    Linha::Fixa("Esc", tm!("Fechar a busca do terminal, depois o terminal flutuante; depois, a gaveta e a seleção")),
    Linha::A(Acao::AlternarLateral),
    Linha::A(Acao::AlternarFeed),
    Linha::A(Acao::Ajuda),
];

fn cor_do_status(t: &Tema, s: &str) -> Hsla {
    match s {
        "trabalhando" => t.st_trabalhando,
        "precisa" => t.st_esperando,
        "shell" => t.st_shell,
        "concluido" => t.st_pronto,
        _ => t.st_ocioso,
    }
}

fn titulo(t: &Tema, s: &str) -> impl IntoElement {
    div().mb(px(10.)).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(s.to_string())
}

/// Os parágrafos, com as `{id_da_acao}` trocadas pela tecla configurada.
fn lista(t: &Tema, itens: &[&str], cx: &App) -> impl IntoElement {
    div().flex().flex_col().gap(px(8.)).children(itens.iter().map(|x| {
        div()
            .flex()
            .gap(px(8.))
            .child(div().flex_none().mt(px(7.)).size(px(4.)).bg(t.destaque))
            .child(div().flex_1().min_w_0().text_color(t.texto).child(crate::atalhos::trocar_marcadores(traducao::traduzir(x), cx)))
    }))
}

/// O diálogo da ajuda, no meio da janela (com o fundo escurecido); `ao_fechar` fecha.
pub fn render(t: &Tema, ao_fechar: impl Fn(&mut Window, &mut App) + Clone + 'static, cx: &App) -> AnyElement {
    let f2 = ao_fechar.clone();
    let status = div().flex().flex_col().gap(px(10.)).children(STATUS.iter().map(|(k, nome, texto)| {
        div()
            .flex()
            .gap(px(12.))
            .w_full()
            .child(div().flex_none().mt(px(7.)).size(px(7.)).rounded_full().bg(cor_do_status(t, k)))
            .child(div().flex_1().min_w_0().flex().flex_col().child(div().font_weight(FontWeight::SEMIBOLD).child(traducao::traduzir(nome).to_string())).child(div().text_color(t.apagado).child(traducao::traduzir(texto).to_string())))
    }));
    let icones = div().flex().flex_wrap().children(ICONES.iter().map(|(i, x)| {
        div().w_1_2().flex().items_center().gap(px(10.)).h(px(24.)).child(div().flex().flex_none().w(px(18.)).children(crate::icone_emoji::icone(i, 14., t.texto, t))).child(traducao::traduzir(x).to_string())
    }));
    let atalhos = div().flex().flex_col().gap(px(6.)).children(ATALHOS.iter().map(|a| {
        let (tecla, texto) = match a {
            Linha::A(a) => (crate::atalhos::rotulo(cx, *a), a.def().nome().to_string()),
            Linha::Fixa(tecla, texto) => (tecla.to_string(), traducao::traduzir(texto).to_string()),
        };
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div().flex_none().w(px(120.)).flex().child(
                    div()
                        .px(px(6.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(t.linha)
                        .font_family("Lilex")
                        .text_size(px(11.5))
                        .text_color(t.apagado)
                        .child(if tecla.is_empty() { tr!("sem tecla").to_string() } else { tecla }),
                ),
            )
            .child(div().flex_1().min_w_0().text_color(t.texto).child(texto))
    }))
    .child(div().pt(px(4.)).text_size(px(12.)).text_color(t.apagado).child(tr!("Para trocar as teclas: Configurações > Atalhos de teclado.")));
    let coluna = || div().flex_1().min_w_0().flex().flex_col();
    div()
        .id("ajuda-fundo")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::hsla(0., 0., 0., 0.55))
        .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| f2(w, cx))
        .child(
            div()
                .id("ajuda")
                .w(px(760.))
                .max_h(px(860.))
                .flex()
                .flex_col()
                .rounded(px(10.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.elevado)
                .shadow_lg()
                .text_size(px(13.))
                .line_height(gpui::relative(1.45))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(52.))
                        .px(px(22.))
                        .border_b_1()
                        .border_color(t.linha)
                        .child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr!("Como usar o Office")))
                        .child(
                            div()
                                .id("ajuda-fechar")
                                .size(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .border_1()
                                .border_color(t.linha)
                                .hover(|d| d.bg(t.hover))
                                .on_click(move |_, w, cx| ao_fechar(w, cx))
                                .child(svg().path("icons/x.svg").size(px(14.)).text_color(t.apagado)),
                        ),
                )
                .child(
                    div()
                        .id("ajuda-corpo")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(22.))
                        .py(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(26.))
                        .child(div().max_w(px(560.)).text_size(px(13.5)).child(traducao::traduzir(INTRO)))
                        .child(div().flex().gap(px(28.)).child(coluna().child(titulo(t, tr!("Status dos agentes"))).child(status)).child(coluna().child(titulo(t, tr!("Atividades"))).child(icones)))
                        .child(div().flex().gap(px(28.)).child(coluna().child(titulo(t, tr!("Arquivos do projeto"))).child(lista(t, &IDE, cx))).child(coluna().child(titulo(t, tr!("Terminal"))).child(lista(t, &TERMINAL, cx))))
                        .child(div().flex().gap(px(28.)).child(coluna().child(titulo(t, tr!("Atalhos"))).child(atalhos)).child(coluna().child(titulo(t, tr!("Privacidade"))).child(lista(t, &PRIVACIDADE, cx)))),
                ),
        )
        .into_any_element()
}
