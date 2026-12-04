//! As Configurações (port de `client/src/ui/settings.ts` e `settings-sound.ts`): um painel ancorado no canto de cima,
//! à direita, com as seções Barra de cima, Barra lateral, Aparência, Editor, Terminal, Avisos, Sons, Idioma, Servidores de
//! linguagem, Atualizações (só no Windows) e Sobre.

use crate::preferencias::Preferencias;
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, px, svg, AnyElement, App, AppContext, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::slider::SliderState;

/// O interruptor (como os do app original: trilho 36×20, bolinha à direita quando ligado).
pub fn interruptor(id: &str, ligado: bool, t: &Tema, ao: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    trilho(ligado, t).id(SharedString::from(format!("sw:{id}"))).on_click(move |_, w, cx| ao(w, cx))
}

/// O desenho do interruptor, sem o clique (para quem trata o clique na linha inteira).
pub fn trilho(ligado: bool, t: &Tema) -> gpui::Div {
    div()
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .p(px(2.))
        .rounded(px(6.))
        .border_1()
        .border_color(if ligado { t.destaque } else { t.linha_forte })
        .bg(if ligado { gpui::Hsla { a: 0.55, ..t.destaque } } else { t.el_fundo })
        .flex()
        .when(ligado, |d| d.justify_end())
        .child(div().size(px(14.)).rounded(px(4.)).bg(if ligado { t.texto } else { t.apagado }))
}

fn linha(id: &str, titulo: &str, texto: &str, ligado: bool, t: &Tema, ao: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(titulo.to_string()))
                .child(div().text_size(px(11.5)).text_color(t.apagado).child(texto.to_string())),
        )
        .child(interruptor(id, ligado, t, ao))
}

fn secao(t: &Tema, nome: &str, primeira: bool) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(16.))
        .py(px(14.))
        .when(!primeira, |d| d.border_t_1().border_color(t.linha))
        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(nome.to_string()))
}

/// Botões lado a lado, um aceso (o idioma, o editor externo).
fn escolhas(t: &Tema, grupo: &str, opcoes: &[(&str, &str)], atual: &str, ao: impl Fn(&str, &mut App) + Clone + 'static) -> impl IntoElement {
    div().flex().flex_wrap().gap(px(2.)).p(px(2.)).rounded(px(6.)).border_1().border_color(t.linha).children(opcoes.iter().map(|(k, nome)| {
        let ativo = atual == *k;
        let (k2, ao) = (k.to_string(), ao.clone());
        div()
            .id(SharedString::from(format!("{grupo}:{k}")))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(4.))
            .when(ativo, |d| d.bg(t.selecionado).font_weight(FontWeight::SEMIBOLD))
            .hover(|d| d.bg(t.hover))
            .text_color(if ativo { t.texto } else { t.apagado })
            .on_click(move |_, _, cx| ao(&k2, cx))
            .child(nome.to_string())
    }))
}

/// Embaixo da escolha do editor: com que programa o botão da IDE abre (ou por que não abre).
fn dica_do_editor(editor: crate::editor_externo::Editor, livre: &str) -> String {
    use crate::editor_externo as ee;
    let s = ee::Sistema::deste_computador();
    if let Some(v) = ee::da_variavel(&s) {
        return format!("A variável ESCRITORIO_EDITOR ({}) está definida e vale no lugar desta escolha.", v.trim());
    }
    match ee::comando(editor, livre, &s) {
        None => "O comando do editor; a pasta vai no fim. Ex.: subl -n".into(),
        Some(c) if c.achado => format!("O botão da barra da IDE abre a pasta com {}.", c.programa.display()),
        Some(_) if editor == ee::Editor::Outro => "Não achei esse programa: confira o comando.".into(),
        Some(_) => format!("Não achei o {} neste computador: instale ou escolha outro.", editor.nome()),
    }
}

/// Os shells do terminal comum achados neste computador (procurados uma vez: o painel pergunta a cada desenho).
fn shells_achados() -> &'static [sessoes::shells::OpcaoShell] {
    static ACHADOS: std::sync::OnceLock<Vec<sessoes::shells::OpcaoShell>> = std::sync::OnceLock::new();
    ACHADOS.get_or_init(|| sessoes::shells::opcoes(&sessoes::shells::Sistema::deste_computador()))
}

/// Embaixo da escolha do shell: o que o Automático abre, ou com que programa abre o escolhido.
fn dica_do_shell(chave: &str) -> String {
    match shells_achados().iter().find(|o| o.chave == chave) {
        Some(o) => format!("Abre {}{}.", o.programa.display(), if o.args.is_empty() { String::new() } else { format!(" {}", o.args.join(" ")) }),
        None if cfg!(windows) => "Automático: o PowerShell 7, se houver; senão o Windows PowerShell ou o Prompt de Comando. Vale para os terminais abertos depois.".into(),
        None => "Automático: o shell da variável SHELL (senão o bash). Vale para os terminais abertos depois.".into(),
    }
}

/// Aparência: de onde vêm as cores (o VS Code, o Zed, as do app ou um tema do VS Code escolhido aqui).
fn secao_aparencia(t: &Tema, p: &Preferencias, cx: &App) -> gpui::Div {
    use crate::tema::{EstadoDoTema, Origem};
    let e = cx.try_global::<EstadoDoTema>().cloned().unwrap_or_default();
    let pequeno = |texto: String| div().text_size(px(11.5)).text_color(t.apagado).child(texto);
    // a escolha gravada; vazia = a do automático
    let atual = Origem::da_preferencia(&p.tema).or(e.automatica.clone());
    let opcao = |id: String, nome: String, detalhe: String, origem: Origem| {
        let ativo = atual.as_ref() == Some(&origem);
        div()
            .id(SharedString::from(format!("tema:{id}")))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(5.))
            .when(ativo, |d| d.bg(t.selecionado))
            .hover(|d| d.bg(t.hover))
            .cursor_pointer()
            .on_click(move |_, _, cx| crate::tema::escolher(Some(origem.clone()), cx))
            .child(div().flex_none().size(px(7.)).rounded(px(4.)).when(ativo, |d| d.bg(t.destaque)).when(!ativo, |d| d.border_1().border_color(t.linha_forte)))
            .child(div().flex_1().min_w_0().truncate().text_color(if ativo { t.texto } else { t.apagado }).when(ativo, |d| d.font_weight(FontWeight::SEMIBOLD)).child(nome))
            .child(div().flex_none().text_size(px(11.)).text_color(t.fraco).child(detalhe))
    };
    let padrao = |o: Origem| if e.automatica.as_ref() == Some(&o) { "padrão".to_string() } else { String::new() };
    let mut s = secao(t, "Aparência", false).child(div().font_weight(FontWeight::SEMIBOLD).child("Tema de cores"));
    let mut lista = div().flex().flex_col().gap(px(1.));
    if let Some(inst) = &e.vscode {
        let nome = match &e.tema_do_vscode {
            Some(n) => format!("Seguir o {} ({n})", inst.nome),
            None => format!("Seguir o {}", inst.nome),
        };
        lista = lista.child(opcao("vscode".into(), nome, padrao(Origem::VsCode(None)), Origem::VsCode(None)));
    }
    if e.tem_zed {
        lista = lista.child(opcao("zed".into(), "Seguir o Zed".into(), padrao(Origem::Zed), Origem::Zed));
    }
    lista = lista.child(opcao("app".into(), "Padrão do app".into(), padrao(Origem::App), Origem::App));
    s = s.child(lista);
    if !e.temas_vscode.is_empty() {
        let nome_do_editor = e.vscode.as_ref().map(|i| i.nome).unwrap_or("VS Code");
        s = s.child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(format!("Temas instalados no {nome_do_editor}")));
        let mut temas = e.temas_vscode.clone();
        // os claros e os escuros juntos, e por nome
        temas.sort_by(|a, b| a.tipo.escuro().cmp(&b.tipo.escuro()).reverse().then_with(|| a.rotulo.to_lowercase().cmp(&b.rotulo.to_lowercase())));
        let mut vistos = std::collections::HashSet::new();
        s = s.child(div().flex().flex_col().gap(px(1.)).children(temas.into_iter().filter(|x| vistos.insert(x.chave().to_string())).map(|x| {
            let detalhe = if x.embutido { x.tipo.nome().to_string() } else { format!("{} · extensão", x.tipo.nome()) };
            opcao(format!("vscode:{}", x.chave()), x.rotulo.clone(), detalhe, Origem::VsCode(Some(x.chave().to_string())))
        })));
    }
    let dica = match e.origem {
        Some(Origem::VsCode(_)) => "As cores da interface, do editor e do terminal, a fonte e a altura da linha do editor vêm do VS Code (com as personalizações do settings.json dele). Mudou lá, muda aqui.",
        Some(Origem::Zed) => "As cores e as fontes vêm do settings.json do Zed. Mudou lá, muda aqui.",
        _ => "As cores do Escritório.",
    };
    let s = s.child(pequeno(dica.into()));
    // o realce semântico (as cores do servidor de linguagem por cima do realce de sintaxe) segue o VS Code
    match e.semantico.filter(|_| matches!(e.origem, Some(Origem::VsCode(_)))) {
        Some(texto) => s.child(pequeno(format!("{texto} (as cores que o servidor de linguagem dá a parâmetros, propriedades, constantes…, como no VS Code)."))),
        None => s,
    }
}

/// Os servidores de linguagem (a procura roda numa thread; a tela mostra o último resultado) e o `linguagens.json`.
static SERVIDORES: std::sync::Mutex<Option<(std::path::PathBuf, Vec<linguagens::servidores::Situacao>)>> = std::sync::Mutex::new(None);

/// Procura de novo os servidores de linguagem instalados (no começo do app e no botão da seção).
pub fn procurar_servidores(cx: &mut App) {
    cx.spawn(async move |cx| {
        let r = cx
            .background_spawn(async move {
                let arquivo = nucleo::Config::padrao().dados.join("linguagens.json");
                let (defs, _) = linguagens::servidores::carregar(&arquivo);
                (arquivo, linguagens::servidores::situacao(&defs))
            })
            .await;
        if let Ok(mut s) = SERVIDORES.lock() {
            *s = Some(r);
        }
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

fn secao_linguagens(t: &Tema, p: &Preferencias) -> gpui::Div {
    let achados = SERVIDORES.lock().ok().and_then(|s| s.clone());
    let pequeno = |texto: String| div().text_size(px(11.5)).text_color(t.apagado).child(texto);
    let s = secao(t, "Servidores de linguagem", false).child(pequeno(
        "Os erros sublinhados, o autocompletar, o ir para a definição e o renomear (F2) da IDE vêm destes programas, quando estão instalados no computador (o app não baixa nenhum).".into(),
    ));
    // o rigor da checagem de tipos do Python: o do VS Code (como o Pylance) ou um escolhido aqui
    let do_vscode = crate::ide::rigor_python_do_vscode();
    let nome = |r: &str| match r {
        "off" => "desligado",
        "basic" => "básico",
        "standard" => "padrão",
        "strict" => "rigoroso",
        _ => "?",
    };
    let estado = if p.rigor_python.is_empty() {
        format!("segue o VS Code ({})", nome(&do_vscode))
    } else {
        format!("escolhido aqui: {} (no VS Code: {})", nome(&p.rigor_python), nome(&do_vscode))
    };
    let opcoes = [("", "Seguir o VS Code"), ("off", "Desligado"), ("basic", "Básico"), ("standard", "Padrão"), ("strict", "Rigoroso")];
    let s = s.child(
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(format!("Python: rigor da checagem de tipos — {estado}")))
            .child(escolhas(t, "rigor-python", &opcoes, &p.rigor_python, crate::ide::mudar_rigor_python))
            .child(pequeno(
                "Os erros de tipo do basedpyright ou do pyright (sobrecarga que não casa, valor que pode ser None…). O VS Code (Pylance) vem desligado; o básico, o padrão e o rigoroso mostram cada vez mais. Um pyrightconfig.json ou o [tool.pyright] (ou [tool.basedpyright]) do pyproject.toml do projeto vale por cima.".into(),
            )),
    );
    let Some((arquivo, lista)) = achados else { return s.child(pequeno("Procurando…".into())) };
    s.children(lista.into_iter().map(|x| {
        let exts = x.extensoes.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ");
        let (cor, onde) = match &x.achado {
            // o programa que vai rodar (o primeiro da lista que existe: no Python, o basedpyright ou o pyright)
            Some((prog, p)) if x.programas.len() > 1 => (t.apagado, format!("usa o {prog}: {}", p.display())),
            Some((_, p)) => (t.apagado, p.display().to_string()),
            None => (t.aviso, format!("não encontrado ({})", x.programas.join(", "))),
        };
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(x.nome))
                    .child(div().min_w_0().truncate().text_color(t.apagado).child(exts)),
            )
            .child(div().text_size(px(11.)).text_color(cor).child(onde))
    }))
    .child(pequeno(format!("Para trocar, desligar ou juntar outros servidores: {}", arquivo.display())))
    .child(div().id("config-procurar-lsp").text_color(t.texto).hover(|d| d.underline()).cursor_pointer().on_click(|_, _, cx| procurar_servidores(cx)).child("Procurar de novo"))
}

/// Só no Windows: a atualização a partir de uma pasta (`crate::atualizacao`). `ao_instalar` segue para o aviso da
/// janela principal (que pede confirmação com sessões abertas).
fn secao_atualizacoes(t: &Tema, p: &Preferencias, ao_instalar: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> gpui::Div {
    use crate::principal::atualizacao_ui as au;
    let pequeno = |texto: String| div().text_size(px(11.5)).text_color(t.apagado).child(texto);
    let link = |id: &str, texto: &str| div().id(SharedString::from(format!("config-atualizacao-{id}"))).text_color(t.texto).hover(|d| d.underline()).cursor_pointer().child(texto.to_string());
    let pasta = p.pasta_atualizacoes.trim().to_string();
    let ligada = !pasta.is_empty();
    let s = secao(t, "Atualizações", false)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Versão atual: {}", env!("CARGO_PKG_VERSION"))))
        .child(pequeno(
            "O app não procura versões na internet: ele olha esta pasta (por exemplo target\\pacote do seu clone, onde o pacote\\windows\\gerar.ps1 deixa o instalador). Ao abrir e a cada 30 minutos.".into(),
        ))
        .child(div().text_size(px(11.5)).text_color(if ligada { t.texto } else { t.apagado }).child(if ligada { pasta } else { "Nenhuma pasta escolhida: desligado.".into() }))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(14.))
                .child(link("escolher", "Escolher pasta…").on_click(|_, _, cx| {
                    let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Escolher".into()) });
                    cx.spawn(async move |cx| {
                        // cancelar o diálogo não muda nada
                        let Ok(Ok(Some(pastas))) = escolha.await else { return };
                        let Some(pasta) = pastas.into_iter().next() else { return };
                        cx.update(|cx| au::mudar_pasta(pasta.display().to_string(), cx));
                    })
                    .detach();
                }))
                .when(ligada, |d| {
                    d.child(link("limpar", "Limpar").on_click(|_, _, cx| au::mudar_pasta(String::new(), cx)))
                        .child(link("procurar", "Procurar agora").on_click(|_, _, cx| au::procurar(cx)))
                }),
        );
    if !ligada {
        return s;
    }
    if au::procurando(cx) {
        return s.child(pequeno("Procurando…".into()));
    }
    let Some(r) = au::resultado(cx) else { return s };
    let cor = match &r {
        crate::atualizacao::Resultado::Disponivel(_) => t.destaque,
        crate::atualizacao::Resultado::Recusado { .. } | crate::atualizacao::Resultado::Erro(_) => t.erro,
        _ => t.apagado,
    };
    let disponivel = matches!(r, crate::atualizacao::Resultado::Disponivel(_));
    s.child(div().text_size(px(11.5)).text_color(cor).child(r.texto()))
        .when(disponivel, |d| d.child(link("instalar", "Instalar").on_click(move |_, w, cx| ao_instalar(w, cx))))
}

/// O painel. `mostrar_todas` = as sessões de fora entram sozinhas (fica no núcleo; `ao_mostrar_todas` muda lá).
#[allow(clippy::too_many_arguments)]
pub fn render(
    t: &Tema,
    p: &Preferencias,
    mostrar_todas: Option<bool>,
    volume: &Entity<SliderState>,
    comando_editor: &Entity<InputState>,
    ao_fechar: impl Fn(&mut Window, &mut App) + 'static,
    ao_mostrar_todas: impl Fn(&mut Window, &mut App) + 'static,
    ao_instalar: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let editor = crate::editor_externo::Editor::escolhido(&p.editor);
    let idiomas = [("auto", "Automático"), ("pt", "Português"), ("en", "English"), ("es", "Español"), ("fr", "Français")];
    div()
        .id("configuracoes")
        .absolute()
        .top(px(46.))
        .right(px(34.))
        .w(px(330.))
        .max_h(px(880.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .rounded(px(8.))
        .border_1()
        .border_color(t.linha_forte)
        .bg(t.elevado)
        .shadow_lg()
        .text_size(px(12.5))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .px(px(16.))
                .pt(px(14.))
                .child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::BOLD).child("Configurações"))
                .child(
                    div()
                        .id("config-fechar")
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .hover(|d| d.bg(t.hover))
                        .on_click(move |_, w, cx| ao_fechar(w, cx))
                        .child(svg().path("icons/x.svg").size(px(14.)).text_color(t.fraco)),
                ),
        )
        .child(secao(t, "Barra de cima", true).child(linha(
            "uso",
            "Mostrar uso das contas",
            "Cartões com o uso de 5 horas e da semana de cada conta, na barra de cima.",
            p.mostrar_uso,
            t,
            |_, cx| Preferencias::mudar(cx, |p| p.mostrar_uso = !p.mostrar_uso),
        )))
        .when_some(mostrar_todas, |d, todas| {
            d.child(secao(t, "Barra lateral", false).child(linha(
                "fora",
                "Mostrar sempre as sessões de fora",
                "Sessões do Claude abertas fora do Escritório (num terminal do sistema) entram sozinhas na barra lateral. Desligado, elas esperam no ícone do canto de cima, que pergunta se importa.",
                todas,
                t,
                ao_mostrar_todas,
            )))
        })
        .child(secao_aparencia(t, p, cx))
        .child(
            secao(t, "Editor", false)
                .child(linha(
                    "quebra",
                    "Quebra de linha automática",
                    "Linhas compridas continuam embaixo, no mesmo recuo, em vez de rolar para o lado. Alt+Z liga e desliga.",
                    p.quebra_de_linha,
                    t,
                    |_, cx| Preferencias::mudar(cx, |p| p.quebra_de_linha = !p.quebra_de_linha),
                ))
                .child(linha(
                    "nao-salvos",
                    "Guardar alterações não salvas ao fechar (como o VS Code)",
                    "O texto das abas com mudança sem salvar fica guardado na pasta de dados do app e volta, com o ● de modificado, quando a sala abre de novo (também depois de uma queda). Desligado, fechar a janela pergunta se salva.",
                    p.guardar_nao_salvos,
                    t,
                    |_, cx| Preferencias::mudar(cx, |p| p.guardar_nao_salvos = !p.guardar_nao_salvos),
                ))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Editor externo"))
                .child(escolhas(t, "editor", crate::editor_externo::Editor::TODOS.map(|e| (e.chave(), e.nome())).as_slice(), editor.chave(), |k, cx| {
                    let k = k.to_string();
                    Preferencias::mudar(cx, move |p| p.editor = k)
                }))
                .when(editor == crate::editor_externo::Editor::Outro, |d| d.child(Input::new(comando_editor)))
                .child(div().text_size(px(11.5)).text_color(t.apagado).child(dica_do_editor(editor, &p.editor_comando))),
        )
        .child({
            // a escolha gravada que sumiu do computador aparece como Automático (é o que abre)
            let shell = if shells_achados().iter().any(|o| o.chave == p.shell) { p.shell.as_str() } else { "" };
            let opcoes: Vec<(&str, &str)> = std::iter::once(("", "Automático")).chain(shells_achados().iter().map(|o| (o.chave.as_str(), o.nome.as_str()))).collect();
            secao(t, "Terminal", false)
                .child(linha(
                    "terminal-embaixo",
                    "Terminal encaixado embaixo da IDE",
                    "Como no VS Code: um painel embaixo do editor, com uma aba para cada terminal. Desligado, o terminal abre numa janela flutuante por cima da IDE. Ctrl+` ou Ctrl+J abre e fecha.",
                    p.terminal_embaixo,
                    t,
                    |_, cx| Preferencias::mudar(cx, |p| p.terminal_embaixo = !p.terminal_embaixo),
                ))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Shell do terminal"))
                .child(escolhas(t, "shell", &opcoes, shell, |k, cx| {
                    let k = k.to_string();
                    Preferencias::mudar(cx, move |p| p.shell = k)
                }))
                .child(div().text_size(px(11.5)).text_color(t.apagado).child(dica_do_shell(shell)))
        })
        .child(secao(t, "Celular", false).child(linha(
            "controle-remoto",
            "Acesso pelo celular (Remote Control)",
            "Abre as sessões com o Remote Control do Claude Code: dá para continuar a conversa pelo app Claude no celular ou em claude.ai/code. Quem conecta é o Claude Code, não o Escritório. Vale para as sessões abertas depois, no terminal (o Novo agente também tem a opção).",
            p.controle_remoto,
            t,
            |_, cx| Preferencias::mudar(cx, |p| p.controle_remoto = !p.controle_remoto),
        )))
        .child(secao(t, "Avisos", false).child(linha(
            "notif",
            "Notificações do sistema",
            "Avisa quando alguém precisa de você ou conclui e a janela do Escritório está em segundo plano.",
            p.notificacoes,
            t,
            |_, cx| Preferencias::mudar(cx, |p| p.notificacoes = !p.notificacoes),
        )))
        .child(
            secao(t, "Sons", false)
                .child(linha("sons", "Sons de aviso", "Um sino quando alguém precisa de você e um estalo quando uma tarefa termina.", p.sons, t, |_, cx| {
                    Preferencias::mudar(cx, |p| p.sons = !p.sons)
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .when(!p.sons, |d| d.opacity(0.5))
                        .child(div().text_color(t.apagado).child("Volume"))
                        .child(div().flex_1().child(Slider::new(volume)))
                        .child(div().w(px(34.)).text_color(t.apagado).child(format!("{}%", p.volume))),
                ),
        )
        .child(
            secao(t, "Idioma", false)
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Idioma da interface"))
                .child(escolhas(t, "idioma", &idiomas, &p.idioma, |k, cx| {
                    let k = k.to_string();
                    Preferencias::mudar(cx, move |p| p.idioma = k)
                }))
                .child(div().text_size(px(11.5)).text_color(t.apagado).child("Vale para os menus e botões.")),
        )
        .child(secao_linguagens(t, p))
        .when(cfg!(windows), |d| d.child(secao_atualizacoes(t, p, ao_instalar, cx)))
        .child(
            secao(t, "Sobre", false)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Escritório v{}", env!("CARGO_PKG_VERSION"))))
                .child(div().text_size(px(11.5)).text_color(t.apagado).child("Uso pessoal: roda só neste computador e não fala com nenhum serviço de fora.")),
        )
        .into_any_element()
}
