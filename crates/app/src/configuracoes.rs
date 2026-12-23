//! As Configurações (port de `client/src/ui/settings.ts` e `settings-sound.ts`), no jeito das do VS Code: uma janela
//! grande no meio, com a busca em cima, as categorias à esquerda (Barra de cima, Barra lateral, Aparência, Editor,
//! Sessões, Outras IAs, Terminal, Atalhos de teclado, Celular, Avisos, Sons, Idioma, Servidores de linguagem, Atualizações e Sobre) e, à direita,
//! os itens da categoria escolhida: "Categoria: **Título**", a descrição e o controle. Com a busca preenchida, os itens
//! que batem (no título, na descrição ou no nome da categoria) de todas as categorias, agrupados.

use crate::preferencias::Preferencias;
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, px, relative, svg, AnyElement, App, AppContext, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use gpui_kit::component::input::{Input, InputState, Textarea};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::slider::SliderState;
use gpui_kit::component::{Sizable, Size};
use std::rc::Rc;

/// As categorias da barra lateral, na ordem em que aparecem.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Categoria {
    #[default]
    BarraDeCima,
    BarraLateral,
    Aparencia,
    Editor,
    Sessoes,
    OutrasIas,
    Terminal,
    Atalhos,
    Celular,
    Avisos,
    Sons,
    Idioma,
    Linguagens,
    Atualizacoes,
    Sobre,
}

impl Categoria {
    pub const TODAS: [Categoria; 15] = [
        Categoria::BarraDeCima,
        Categoria::BarraLateral,
        Categoria::Aparencia,
        Categoria::Editor,
        Categoria::Sessoes,
        Categoria::OutrasIas,
        Categoria::Terminal,
        Categoria::Atalhos,
        Categoria::Celular,
        Categoria::Avisos,
        Categoria::Sons,
        Categoria::Idioma,
        Categoria::Linguagens,
        Categoria::Atualizacoes,
        Categoria::Sobre,
    ];

    /// O nome mostrado, no idioma da interface (a busca compara com ele).
    pub fn nome(self) -> &'static str {
        match self {
            Categoria::BarraDeCima => tr!("Barra de cima"),
            Categoria::BarraLateral => tr!("Barra lateral"),
            Categoria::Aparencia => tr!("Aparência"),
            Categoria::Editor => tr!("Editor"),
            Categoria::Sessoes => tr!("Sessões"),
            Categoria::OutrasIas => tr!("Outras IAs"),
            Categoria::Terminal => tr!("Terminal"),
            Categoria::Atalhos => tr!("Atalhos de teclado"),
            Categoria::Celular => tr!("Celular"),
            Categoria::Avisos => tr!("Avisos"),
            Categoria::Sons => tr!("Sons"),
            Categoria::Idioma => tr!("Idioma"),
            Categoria::Linguagens => tr!("Servidores de linguagem"),
            Categoria::Atualizacoes => tr!("Atualizações"),
            Categoria::Sobre => tr!("Sobre"),
        }
    }
}

type Acao = Rc<dyn Fn(&mut Window, &mut App)>;

/// O controle embaixo da descrição: um interruptor (a linha da descrição liga e desliga, como a caixa de seleção do
/// VS Code), outro elemento qualquer ou nada.
enum Controle {
    Interruptor(bool, Acao),
    Outro(AnyElement),
    Nenhum,
}

/// Um item das Configurações: o que a busca filtra e o que a lista desenha.
struct Item {
    categoria: Categoria,
    titulo: String,
    descricao: String,
    controle: Controle,
    /// Mais texto onde a busca procura, sem aparecer (os nomes e as teclas dos atalhos).
    extra: String,
}

impl Item {
    fn novo(categoria: Categoria, titulo: impl Into<String>, descricao: impl Into<String>, controle: impl IntoElement) -> Item {
        Item { categoria, titulo: titulo.into(), descricao: descricao.into(), controle: Controle::Outro(controle.into_any_element()), extra: String::new() }
    }

    fn sim_nao(categoria: Categoria, titulo: &str, descricao: &str, ligado: bool, ao: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item { categoria, titulo: titulo.into(), descricao: descricao.into(), controle: Controle::Interruptor(ligado, Rc::new(ao)), extra: String::new() }
    }
}

/// Os termos da busca, sem acento e em minúsculas.
fn termos(consulta: &str) -> Vec<String> {
    crate::modelo::normalize_search(consulta).split_whitespace().map(String::from).collect()
}

/// Todos os termos aparecem no texto (sem diferença de acento nem de maiúscula).
fn bate(termos: &[String], texto: &str) -> bool {
    let texto = crate::modelo::normalize_search(texto);
    termos.iter().all(|t| texto.contains(t.as_str()))
}

/// O item de Atalhos de teclado (a tela dele é `atalhos::editor`).
const TITULO_ATALHOS: &str = tm!("Teclas de cada ação");
const DESCRICAO_ATALHOS: &str = tm!("Como o Keyboard Shortcuts do VS Code: troque a tecla de qualquer atalho do app. Vale na hora; só as teclas trocadas ficam gravadas, em atalhos.json na pasta de dados.");

/// A busca das Configurações vista pela lista dos atalhos: se ela bate com a categoria, o título ou a descrição, a lista
/// fica inteira (vazio); senão, filtra a lista ("ctrl+j" mostra só o atalho do painel).
pub fn filtro_dos_atalhos(consulta: &str) -> String {
    let termos = termos(consulta);
    let cabeca = format!("{} {} {}", Categoria::Atalhos.nome(), traducao::traduzir(TITULO_ATALHOS), traducao::traduzir(DESCRICAO_ATALHOS));
    if termos.is_empty() || bate(&termos, &cabeca) { String::new() } else { consulta.to_string() }
}

/// Texto pequeno e apagado, embaixo de um controle.
fn pequeno(t: &Tema, texto: impl Into<SharedString>) -> gpui::Div {
    div().text_size(px(12.)).text_color(t.apagado).child(texto.into())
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

/// Botões lado a lado, um aceso (o idioma, o editor externo).
fn escolhas(t: &Tema, grupo: &str, opcoes: &[(&str, &str)], atual: &str, ao: impl Fn(&str, &mut App) + Clone + 'static) -> impl IntoElement {
    // por fora, uma linha: a caixa fica do tamanho dos botões (e não da largura toda)
    div().flex().child(div().min_w_0().flex().flex_wrap().gap(px(2.)).p(px(2.)).rounded(px(6.)).border_1().border_color(t.linha).children(opcoes.iter().map(|(k, nome)| {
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
    })))
}

/// Embaixo da escolha do editor: com que programa o botão da IDE abre (ou por que não abre).
fn dica_do_editor(editor: crate::editor_externo::Editor, livre: &str) -> String {
    use crate::editor_externo as ee;
    let s = ee::Sistema::deste_computador();
    if let Some(v) = ee::da_variavel(&s) {
        return trf!("A variável ESCRITORIO_EDITOR ({v}) está definida e vale no lugar desta escolha.", v = v.trim());
    }
    match ee::comando(editor, livre, &s) {
        None => tr!("O comando do editor; a pasta vai no fim. Ex.: subl -n").into(),
        Some(c) if c.achado => trf!("O botão da barra da IDE abre a pasta com {programa}.", programa = c.programa.display()),
        Some(_) if editor == ee::Editor::Outro => tr!("Não achei esse programa: confira o comando.").into(),
        Some(_) => trf!("Não achei o {editor} neste computador: instale ou escolha outro.", editor = editor.nome()),
    }
}

/// Aparência: de onde vêm as cores (o VS Code, o Zed, as do app ou um tema do VS Code escolhido aqui).
fn item_tema(t: &Tema, p: &Preferencias, cx: &App) -> Item {
    use crate::tema::{EstadoDoTema, Origem};
    let e = cx.try_global::<EstadoDoTema>().cloned().unwrap_or_default();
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
    let padrao = |o: Origem| if e.automatica.as_ref() == Some(&o) { tr!("padrão").to_string() } else { String::new() };
    let mut s = div().flex().flex_col().gap(px(8.)).max_w(px(520.));
    let mut lista = div().flex().flex_col().gap(px(1.));
    if let Some(inst) = &e.vscode {
        let nome = match &e.tema_do_vscode {
            Some(n) => trf!("Seguir o {editor} ({tema})", editor = inst.nome, tema = n),
            None => trf!("Seguir o {editor}", editor = inst.nome),
        };
        lista = lista.child(opcao("vscode".into(), nome, padrao(Origem::VsCode(None)), Origem::VsCode(None)));
    }
    if e.tem_zed {
        lista = lista.child(opcao("zed".into(), tr!("Seguir o Zed").into(), padrao(Origem::Zed), Origem::Zed));
    }
    lista = lista.child(opcao("app".into(), tr!("Padrão do app").into(), padrao(Origem::App), Origem::App));
    s = s.child(lista);
    if !e.temas_vscode.is_empty() {
        let nome_do_editor = e.vscode.as_ref().map(|i| i.nome).unwrap_or("VS Code");
        s = s.child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(trf!("Temas instalados no {nome_do_editor}", nome_do_editor)));
        let mut temas = e.temas_vscode.clone();
        // os claros e os escuros juntos, e por nome
        temas.sort_by(|a, b| a.tipo.escuro().cmp(&b.tipo.escuro()).reverse().then_with(|| a.rotulo.to_lowercase().cmp(&b.rotulo.to_lowercase())));
        let mut vistos = std::collections::HashSet::new();
        s = s.child(div().flex().flex_col().gap(px(1.)).children(temas.into_iter().filter(|x| vistos.insert(x.chave().to_string())).map(|x| {
            let detalhe = if x.embutido { x.tipo.nome().to_string() } else { trf!("{tipo} · extensão", tipo = x.tipo.nome()) };
            opcao(format!("vscode:{}", x.chave()), x.rotulo.clone(), detalhe, Origem::VsCode(Some(x.chave().to_string())))
        })));
    }
    let dica = match e.origem {
        Some(Origem::VsCode(_)) => tr!("As cores da interface, do editor e do terminal, a fonte e a altura da linha do editor vêm do VS Code (com as personalizações do settings.json dele). Mudou lá, muda aqui."),
        Some(Origem::Zed) => tr!("As cores e as fontes vêm do settings.json do Zed. Mudou lá, muda aqui."),
        _ => tr!("As cores do Office."),
    };
    // o realce semântico (as cores do servidor de linguagem por cima do realce de sintaxe) segue o VS Code
    let s = s.when_some(e.semantico.filter(|_| matches!(e.origem, Some(Origem::VsCode(_)))), |s, texto| {
        s.child(pequeno(t, trf!("{texto} (as cores que o servidor de linguagem dá a parâmetros, propriedades, constantes…, como no VS Code).", texto)))
    });
    Item::novo(Categoria::Aparencia, tr!("Tema de cores"), dica, s)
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

/// Um botão pequeno (Procurar de novo, Escolher pasta…), como os das Configurações do VS Code.
fn botao(t: &Tema, id: &str, texto: &str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(format!("config-botao-{id}")))
        .debug_selector(|| format!("config-botao-{id}"))
        .flex_none()
        .px(px(10.))
        .py(px(3.))
        .rounded(px(4.))
        .border_1()
        .border_color(t.linha_forte)
        .bg(t.el_fundo)
        .hover(|d| d.bg(t.el_hover))
        .cursor_pointer()
        .text_color(t.texto)
        .child(texto.to_string())
}

/// Servidores de linguagem: os programas achados e o rigor da checagem de tipos do Python.
fn itens_linguagens(t: &Tema, p: &Preferencias, renomear: &str) -> Vec<Item> {
    let achados = SERVIDORES.lock().ok().and_then(|s| s.clone());
    let lista = match achados {
        None => div().child(pequeno(t, tr!("Procurando…"))),
        Some((arquivo, lista)) => div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(lista.into_iter().map(|x| {
                let exts = x.extensoes.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ");
                let (cor, onde) = match &x.achado {
                    // o programa que vai rodar (o primeiro da lista que existe: no Python, o basedpyright ou o pyright)
                    Some((prog, p)) if x.programas.len() > 1 => (t.apagado, trf!("usa o {prog}: {caminho}", prog, caminho = p.display())),
                    Some((_, p)) => (t.apagado, p.display().to_string()),
                    None => (t.aviso, trf!("não encontrado ({programas})", programas = x.programas.join(", "))),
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
                    .child(div().text_size(px(11.5)).text_color(cor).child(onde))
            }))
            .child(pequeno(t, trf!("Para trocar, desligar ou juntar outros servidores: {arquivo}", arquivo = arquivo.display())))
            .child(div().flex().child(botao(t, "procurar-lsp", tr!("Procurar de novo")).on_click(|_, _, cx| procurar_servidores(cx)))),
    };
    // o rigor da checagem de tipos do Python: o do VS Code (como o Pylance) ou um escolhido aqui
    let do_vscode = crate::ide::rigor_python_do_vscode();
    let nome = |r: &str| match r {
        "off" => tr!("desligado"),
        "basic" => tr!("básico"),
        "standard" => tr!("padrão"),
        "strict" => tr!("rigoroso"),
        _ => "?",
    };
    let estado = if p.rigor_python.is_empty() {
        trf!("Agora: segue o VS Code ({rigor}).", rigor = nome(&do_vscode))
    } else {
        trf!("Agora: escolhido aqui, {rigor} (no VS Code: {do_vscode}).", rigor = nome(&p.rigor_python), do_vscode = nome(&do_vscode))
    };
    let opcoes = [("", tr!("Seguir o VS Code")), ("off", tr!("Desligado")), ("basic", tr!("Básico")), ("standard", tr!("Padrão")), ("strict", tr!("Rigoroso"))];
    vec![
        Item::novo(
            Categoria::Linguagens,
            tr!("Servidores instalados"),
            trf!("Os erros sublinhados, o autocompletar, o ir para a definição e o renomear ({tecla}) da IDE vêm destes programas, quando estão instalados no computador (o app não baixa nenhum).", tecla = renomear),
            lista,
        ),
        Item::novo(
            Categoria::Linguagens,
            tr!("Python: rigor da checagem de tipos"),
            tr!("Os erros de tipo do basedpyright ou do pyright (sobrecarga que não casa, valor que pode ser None…). O VS Code (Pylance) vem desligado; o básico, o padrão e o rigoroso mostram cada vez mais. Um pyrightconfig.json ou o [tool.pyright] (ou [tool.basedpyright]) do pyproject.toml do projeto vale por cima."),
            div().flex().flex_col().gap(px(6.)).child(escolhas(t, "rigor-python", &opcoes, &p.rigor_python, crate::ide::mudar_rigor_python)).child(pequeno(t, estado)),
        ),
    ]
}

/// O GitHub é a fonte principal. A pasta do Windows é a segunda: com ela escolhida, as duas são vistas e a versão mais
/// nova é oferecida (o que se compila aqui continua chegando).
fn itens_atualizacoes(t: &Tema, p: &Preferencias, ao_instalar: Acao, cx: &App) -> Vec<Item> {
    use crate::atualizacao::{Origem, Resultado, github};
    use crate::principal::atualizacao_ui::{self as au, Etapa};

    let pasta = p.pasta_de_atualizacao();
    let local = !pasta.is_empty();
    let etapa = au::etapa(cx);
    let mut itens = Vec::new();
    let mut s = div().flex().flex_col().gap(px(8.));
    if local {
        s = s.child(div().child(pasta.to_owned()));
    }
    let mut acoes = div().flex().flex_wrap().gap(px(8.));
    if etapa == &Etapa::Procurando {
        s = s.child(pequeno(t, tr!("Procurando…")));
    } else if !etapa.ocupada() && etapa != &Etapa::Confirmar {
        acoes = acoes.child(botao(t, "atualizacao-procurar", tr!("Procurar agora")).on_click(|_, _, cx| au::procurar_agora(cx)));
    }
    if etapa != &Etapa::Procurando && let Some(r) = au::resultado(cx) {
        let cor = match r {
            _ if matches!(etapa, Etapa::Falha(_)) => t.erro,
            Resultado::Disponivel(_) => t.destaque,
            Resultado::Recusado { .. } | Resultado::Erro(_) => t.erro,
            _ => t.apagado,
        };
        let mut texto = r.texto();
        if let Resultado::Disponivel(i) = r {
            if let Some(estado) = etapa.texto(i.versao) {
                texto = estado;
            } else if let Origem::GitHub(pacote) = &i.origem {
                texto = format!("{texto}  {}", au::tamanho(pacote));
            }
            if matches!(etapa, Etapa::Livre | Etapa::Falha(_)) {
                let i = i.clone();
                acoes = acoes.child(botao(t, "atualizacao-instalar", i.acao()).on_click(move |_, w, cx| {
                    if au::oferta_atual(&i, cx) {
                        ao_instalar(w, cx);
                    }
                }));
            } else if matches!(etapa, Etapa::Baixando(_) | Etapa::Confirmar) {
                acoes = acoes.child(botao(t, "atualizacao-cancelar", tr!("Cancelar")).on_click(|_, _, cx| au::cancelar(cx)));
            }
        }
        s = s.child(div().text_size(px(12.)).text_color(cor).child(texto));
    }
    {
        let url = match au::resultado(cx) {
            Some(Resultado::Disponivel(i)) if let Origem::GitHub(pacote) = &i.origem => pacote.notas(),
            _ => github::RELEASES.to_owned(),
        };
        acoes = acoes.child(botao(t, "atualizacao-notas", tr!("Ver no GitHub")).on_click(move |_, _, cx| crate::links_ui::abrir(&url, true, None, cx)));
    }
    itens.push(Item::novo(
        Categoria::Atualizacoes,
        trf!("Versão atual: {versao}", versao = env!("CARGO_PKG_VERSION")),
        if local {
            tr!("O Office procura as versões estáveis no GitHub e os instaladores desta pasta ao abrir e a cada 30 minutos, e oferece a mais nova (com a mesma versão nas duas, a do GitHub). Se você aceitar, confere o SHA-256, instala e abre de novo.")
        } else {
            tr!("O Office consulta as versões estáveis no GitHub. Se você aceitar, ele baixa o pacote deste sistema, confere o SHA-256, instala e abre de novo.")
        },
        s.child(acoes),
    ));
    if !etapa.ocupada() && github::suportado() {
        itens.push(Item::sim_nao(
            Categoria::Atualizacoes,
            tr!("Procurar atualizações automaticamente"),
            tr!("Consultar o GitHub ao abrir o Office e a cada 30 minutos. Você pode usar “Procurar agora” mesmo com esta opção desligada."),
            p.consultar_github,
            |_, cx| au::configurar(cx, |p| p.consultar_github = !p.consultar_github),
        ));
    }
    if cfg!(windows) && !etapa.ocupada() {
        let botoes = div().flex().flex_wrap().gap(px(8.))
            .child(botao(t, "atualizacao-escolher", tr!("Escolher pasta…")).on_click(|_, _, cx| {
                let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr!("Escolher").into()) });
                cx.spawn(async move |cx| {
                    let Ok(Ok(Some(pastas))) = escolha.await else { return };
                    let Some(pasta) = pastas.into_iter().next() else { return };
                    cx.update(|cx| au::configurar(cx, |p| p.pasta_atualizacoes = pasta.display().to_string()));
                }).detach();
            }))
            .when(local, |d| d.child(botao(t, "atualizacao-limpar", tr!("Tirar a pasta")).on_click(|_, _, cx| {
                au::configurar(cx, |p| p.pasta_atualizacoes.clear());
            })));
        itens.push(Item::novo(
            Categoria::Atualizacoes,
            tr!("Pasta das atualizações"),
            tr!("Uma segunda fonte, além do GitHub: a pasta onde ficam o instalador Escritorio-<versão>-setup.exe e o arquivo .sha256 (o que você compila aqui, por exemplo)."),
            botoes,
        ));
    }
    itens
}

/// Outras IAs: como funciona, cada IA (o programa achado, o modo e o limite do dia) e o guia de quando delegar.
fn itens_outras_ias(t: &Tema, p: &Preferencias, campos: &crate::outras_ias::Campos) -> Vec<Item> {
    use ponte_ias::ajustes::Cli;
    use ponte_ias::{Ia, Modo};
    let registro = ponte_ias::registro::arquivo(&crate::outras_ias::pasta_de_dados());
    let mut v = vec![Item::novo(
        Categoria::OutrasIas,
        tr!("Como funciona"),
        tr!("O Claude Code ganha as ferramentas pedir_ao_chatgpt, pedir_ao_gemini, pedir_ao_nemotron e gerar_imagem (e uma pedir_ao_… para cada IA que você cadastrar em Suas IAs), de um servidor do Office. Elas rodam os programas instalados neste computador, com as suas contas. O Office não guarda senha nem chave e não fala diretamente com os serviços de IA (as chaves da NVIDIA e das suas IAs ficam em variáveis de ambiente suas, que só o Codex CLI lê). Cada chamada passa pela permissão do Claude Code. Desligadas ou sem o programa, o Claude Code abre como sempre. As mudanças valem para as próximas sessões."),
        pequeno(t, trf!("Cada chamada fica anotada em {arquivo}.", arquivo = registro.display())),
    )];
    v.push(item_planos(t, p));
    for ia in Ia::TODAS {
        let descricao = match ia {
            Ia::Chatgpt => tr!("Uma segunda opinião numa revisão de código ou numa decisão difícil, ou outra solução para comparar, e gerar imagem (do plano Go para cima). O Claude Code chama o codex exec do seu Codex CLI, com a sua conta, só lendo os arquivos (o sandbox read-only); a imagem fica na pasta do Codex e o Office a copia para a pasta da sessão."),
            Ia::Gemini => tr!("Ler muita coisa de uma vez (um repositório inteiro, logs enormes, PDFs longos), entender PDF, vídeo e áudio, buscar informação atual na web e gerar imagem. O Claude Code chama o agy -p do seu Antigravity CLI, com a sua conta do Google, no modo plan (só lendo: sem editar arquivos nem rodar comandos); para gerar imagem, sem o plan, mas com a escrita de arquivos, os comandos, a web e o MCP negados. Para entrar, rode agy uma vez no terminal. Sem o agy, vai pelo gemini -p do Gemini CLI, que hoje só funciona com uma chave da API (e não gera imagem)."),
            _ => tr!("Trabalho em volume, mecânico ou com muita entrada: resumir logs longos, a saída de testes e builds ou muitos arquivos, traduzir, extrair e classificar, rascunhar textos padrão e mensagens de commit, uma opinião extra barata. Não serve para decisões difíceis de arquitetura, bugs sutis nem código de qualidade. O Claude Code chama o codex exec do seu Codex CLI apontado para a API da NVIDIA (o sandbox read-only), com a sua chave: o pedido e os arquivos lidos vão para os servidores da NVIDIA."),
        };
        let achado = crate::outras_ias::achado(ia);
        let falta_a_chave = !crate::outras_ias::tem_chave(&p.outras_ias, ia);
        // o programa que vai rodar (sem nenhum, o principal da IA)
        let cli = achado.as_deref().map(|c| Cli::do_caminho(ia, c)).unwrap_or(ia.clis()[0]);
        let estado = match achado {
            // o Nemotron: o Codex e a chave; sem um deles, o que falta e como configurar
            caminho if ia == Ia::Nemotron && (caminho.is_none() || falta_a_chave) => {
                let var = ponte_ias::ajustes::VAR_CHAVE_NVIDIA;
                let mut faltas: Vec<String> = Vec::new();
                if caminho.is_none() {
                    faltas.push(tr!("Codex CLI não instalado").to_string());
                }
                if falta_a_chave {
                    faltas.push(trf!("Falta a variável de ambiente {var}", var));
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().text_color(t.aviso).child(faltas.join(" · ")))
                            .when(caminho.is_none(), |d| {
                                d.child(botao(t, "instalar-nemotron", tr!("Como instalar")).on_click(|_, _, cx| crate::links_ui::abrir(Cli::Codex.pagina_de_instalacao(), true, None, cx)))
                            })
                            .child(botao(t, "configurar-nemotron", tr!("Como configurar")).on_click(|_, _, cx| crate::links_ui::abrir(ponte_ias::ajustes::PAGINA_DA_NVIDIA, true, None, cx))),
                    )
                    .child(div().text_color(t.apagado).child(trf!(
                        "Crie uma chave da API em build.nvidia.com (entre com a sua conta da NVIDIA e gere uma chave, que começa com nvapi-). No Windows, guarde-a como variável de ambiente do seu usuário: num terminal, rode setx {var} \"nvapi-...\" e reabra o Office (a variável só chega aos programas abertos depois). O Office não lê nem guarda a chave: quem a usa é o Codex CLI.",
                        var
                    )))
            }
            Some(caminho) => {
                let qual = match cli {
                    Cli::GeminiCli => tr!("Gemini CLI (só com chave da API)").to_string(),
                    _ => format!("{} ({})", cli.nome(), cli.programa()),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(div().flex_none().text_color(t.destaque).child(tr!("Pronto")))
                            .child(div().flex_none().text_color(t.texto).child(qual))
                            .child(div().min_w_0().truncate().text_color(t.apagado).child(caminho.display().to_string())),
                    )
                    .when(cli == Cli::GeminiCli, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().text_color(t.aviso).child(tr!("O Gemini CLI não aceita mais a conta pessoal do Google. Com ela, instale o Antigravity CLI (agy), que passa a ser usado no lugar.")))
                                .child(botao(t, "instalar-agy", tr!("Como instalar")).on_click(|_, _, cx| crate::links_ui::abrir(Cli::Antigravity.pagina_de_instalacao(), true, None, cx))),
                        )
                    })
            }
            None => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().text_color(t.aviso).child(match ia {
                    Ia::Gemini => tr!("Não instalado: não achei o agy (Antigravity CLI) no PATH nem na pasta padrão dele.").to_string(),
                    _ => trf!("Não instalado: o {programa} não está no PATH.", programa = cli.programa()),
                }))
                .child(botao(t, &format!("instalar-{}", ia.chave()), tr!("Como instalar")).on_click(move |_, _, cx| crate::links_ui::abrir(ia.pagina_de_instalacao(), true, None, cx))),
        };
        let opcoes = [(Modo::Desligado.chave(), tr!("Desligado")), (Modo::Pedir.chave(), tr!("Só quando eu pedir")), (Modo::Auto.chave(), tr!("Automático"))];
        let modo = p.outras_ias.modo(ia);
        let limite = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_none().text_color(t.texto).child(tr!("Chamadas por dia")))
            .when_some(campos.limite(ia), |d, c| d.child(div().w(px(80.)).child(Input::new(c))))
            .child(pequeno(t, trf!("hoje: {n} · 0 = sem limite", n = crate::outras_ias::usadas_hoje(ia))));
        // o modelo do ChatGPT e do Gemini: o padrão do programa, os conhecidos ou outro
        let modelo_escolhido = matches!(ia, Ia::Chatgpt | Ia::Gemini).then(|| seletor_de_modelo(t, p, ia, campos, cli));
        // o modelo do Nemotron: os da NVIDIA, ou outro que a API sirva
        let modelo = (ia == Ia::Nemotron).then(|| {
            use crate::preferencias::MODELO_OUTRO;
            let mut opcoes: Vec<(&str, &str)> = ponte_ias::ajustes::MODELOS_NEMOTRON.to_vec();
            opcoes.push((MODELO_OUTRO, tr!("Outro")));
            let escolha = p.outras_ias.escolha_do_modelo();
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_none().text_color(t.texto).child(tr!("Modelo")))
                        .child(escolhas(t, "outras-ias-modelo-nemotron", &opcoes, escolha, |k, cx| {
                            let k = k.to_string();
                            Preferencias::mudar(cx, move |p| p.outras_ias.modelo_nemotron = k)
                        })),
                )
                .when(escolha == MODELO_OUTRO, |d| d.child(div().max_w(px(420.)).child(Input::new(&campos.modelo_nemotron))))
                .when(escolha == MODELO_OUTRO && !ponte_ias::ajustes::modelo_valido(&p.outras_ias.modelo_nemotron()), |d| d.child(div().text_size(px(12.)).text_color(t.aviso).child(tr!("Esse id não vale: use só letras, números e . _ - / :"))))
                .child(pequeno(t, trf!("Vai como {modelo}. Outro: qualquer modelo que a API da NVIDIA sirva, como aparece em build.nvidia.com (org/nome).", modelo = p.outras_ias.modelo_nemotron())))
        });
        let dica_do_modo = match modo {
            Modo::Desligado => tr!("Desligado: a ferramenta nem aparece para o Claude."),
            Modo::Pedir => tr!("Só quando eu pedir: o Claude chama só quando você pedir explicitamente (\"pergunte ao Gemini…\")."),
            Modo::Auto => tr!("Automático: o Claude chama quando achar que ajuda, seguindo o guia abaixo."),
        };
        v.push(Item::novo(
            Categoria::OutrasIas,
            format!("{} ({})", ia.nome(), cli.nome()),
            descricao,
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(estado)
                .child(escolhas(t, &format!("outras-ias-{}", ia.chave()), &opcoes, modo.chave(), move |k, cx| {
                    let k = k.to_string();
                    Preferencias::mudar(cx, move |p| {
                        if let Some(a) = p.outras_ias.da_mut(ia) {
                            a.modo = k;
                        }
                    })
                }))
                .child(pequeno(t, format!("{dica_do_modo} {}", tr!("Vale para as sessões abertas depois."))))
                .when(modo.ligado(), |d| d.child(limite))
                .when_some(modelo.filter(|_| modo.ligado()), |d, m| d.child(m))
                .when_some(modelo_escolhido.filter(|_| modo.ligado()), |d, m| d.child(m)),
        ));
    }
    v.push(item_suas_ias(t, p, campos));
    v.push(item_quem_faz_o_que(t, p));
    v.push(Item::sim_nao(
        Categoria::OutrasIas,
        tr!("Ferramentas de imagem locais (pixelizar e comparar imagens)"),
        tr!("O Claude Code ganha as ferramentas pixelizar_imagem (deixa uma imagem em pixel art limpo: a grade, a paleta e o fundo transparente) e comparar_imagens (acha o que mudou entre duas capturas de tela). Rodam só neste computador, sem nenhuma IA e sem contar nos limites do dia, e gravam só na pasta da sessão. Ligadas, o servidor do Office vai às sessões mesmo com as IAs desligadas. Vale para as sessões abertas depois."),
        p.outras_ias.imagens_locais(),
        |_, cx| Preferencias::mudar(cx, |p| p.outras_ias.imagens_locais = Some(!p.outras_ias.imagens_locais())),
    ));
    if ponte_ias::computador::disponivel() {
        v.push(Item::sim_nao(
            Categoria::OutrasIas,
            tr!("Controlar o computador (tela, mouse e teclado)"),
            tr!("O Claude Code ganha as ferramentas computer_*: vê a tela, move e clica o mouse, arrasta, rola, digita e aperta atalhos, para usar qualquer programa do computador. Cada ação passa pela permissão do Claude Code, como qualquer ferramenta (no modo que aprova sozinho, ele age sem perguntar). Roda só neste computador; nada sai dele. Vale para as sessões abertas depois."),
            p.outras_ias.controle_do_computador(),
            |_, cx| Preferencias::mudar(cx, |p| p.outras_ias.computador = Some(!p.outras_ias.controle_do_computador())),
        ));
    }
    let guia = campos.guia.clone();
    let ao_padrao = Rc::new(move |w: &mut Window, cx: &mut App| {
        guia.update(cx, |c, cx| c.set_value(ponte_ias::guia::GUIA_PADRAO, w, cx));
        Preferencias::mudar(cx, |p| p.outras_ias.guia = String::new());
    });
    v.push(Item::novo(
        Categoria::OutrasIas,
        tr!("Guia de quando delegar"),
        tr!("O começo do texto que vai para o Claude Code em cada sessão com uma IA ligada: quando vale a pena chamar outra IA. Fica em inglês, porque é para o Claude. Depois dele vão, gerados, a tabela de Quem faz o quê, o que dizer de cada IA no seu plano e as regras do modo de cada uma (no Só quando eu pedir, chamar só quando você pedir); o que você escrever aqui fica no lugar só desta introdução."),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .max_w(px(760.))
            .child(div().px(px(8.)).py(px(4.)).rounded(px(6.)).border_1().border_color(t.linha_forte).bg(t.el_fundo).child(Textarea::new(&campos.guia).appearance(false).bordered(false)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(botao(t, "outras-ias-guia-padrao", tr!("Voltar ao padrão")).on_click(move |_, w, cx| ao_padrao(w, cx)))
                    .when(p.outras_ias.guia.trim().is_empty(), |d| d.child(pequeno(t, tr!("Este é o guia padrão.")))),
            ),
    ));
    v
}

/// Uma linha com o rótulo à esquerda e o controle.
fn linha_rotulada(t: &Tema, rotulo: &str, controle: impl IntoElement) -> gpui::Div {
    div().flex().items_center().gap(px(8.)).child(div().flex_none().w(px(150.)).text_color(t.texto).child(rotulo.to_string())).child(controle)
}

/// O modelo do ChatGPT ou do Gemini: o padrão do programa (sem `-m`/`--model`), os conhecidos (os que não estão no plano,
/// marcados) e "Outro" (o campo).
fn seletor_de_modelo(t: &Tema, p: &Preferencias, ia: ponte_ias::Ia, campos: &crate::outras_ias::Campos, cli: ponte_ias::ajustes::Cli) -> gpui::Div {
    use crate::preferencias::MODELO_OUTRO;
    use ponte_ias::ajustes::{Cli, MODELOS_CHATGPT, MODELOS_GEMINI};
    use ponte_ias::roteamento::{modelo_chatgpt_no_plano, modelo_gemini_no_plano};
    use ponte_ias::Ia;
    let planos = crate::outras_ias::planos(&p.outras_ias);
    let o = &p.outras_ias;
    let (lista, escolha, valendo, padrao) = match ia {
        Ia::Chatgpt => (&MODELOS_CHATGPT[..], o.modelo_chatgpt.trim(), o.modelo_chatgpt(), tr!("Padrão do Codex")),
        _ => (&MODELOS_GEMINI[..], o.modelo_gemini.trim(), o.modelo_gemini(), tr!("Padrão do Antigravity")),
    };
    let rotulos: Vec<(String, String)> = lista
        .iter()
        .map(|m| {
            let no_plano = match ia {
                Ia::Chatgpt => modelo_chatgpt_no_plano(m.id, planos.chatgpt),
                _ => modelo_gemini_no_plano(m.id, planos.google),
            } != Some(false);
            let mut n = m.nome.to_string();
            if ia == Ia::Gemini && m.so_planos_altos {
                n.push_str(" (AI Pro/Ultra)");
            }
            if !no_plano {
                n = format!("{n} {}", tr!("(não incluído no seu plano)"));
            }
            (m.id.to_string(), n)
        })
        .collect();
    let mut opcoes: Vec<(&str, &str)> = vec![("", padrao)];
    opcoes.extend(rotulos.iter().map(|(k, n)| (k.as_str(), n.as_str())));
    opcoes.push((MODELO_OUTRO, tr!("Outro")));
    let grupo = format!("outras-ias-modelo-{}", ia.chave());
    let vai = if valendo.is_empty() {
        match ia {
            Ia::Chatgpt => tr!("Sem -m: o modelo padrão do seu Codex CLI.").to_string(),
            _ => tr!("Sem --model: o modelo padrão do seu Antigravity CLI.").to_string(),
        }
    } else {
        match ia {
            Ia::Chatgpt => trf!("Vai como codex exec -m {modelo}.", modelo = valendo),
            _ => trf!("Vai como agy --model {modelo} (o esforço faz parte do id).", modelo = valendo),
        }
    };
    let dica = match ia {
        Ia::Chatgpt => tr!("Os ids estão na página de modelos do Codex; em Outro, qualquer id que o seu Codex aceite."),
        _ => tr!("Para ver os ids da sua conta, rode agy models no terminal. Vale só pelo Antigravity CLI (o gerar_imagem usa a ferramenta de imagem do agy, sem este modelo)."),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div().flex().items_center().gap(px(8.)).child(div().flex_none().text_color(t.texto).child(tr!("Modelo"))).child(escolhas(t, &grupo, &opcoes, escolha, move |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| match ia {
                    Ia::Chatgpt => p.outras_ias.modelo_chatgpt = k,
                    _ => p.outras_ias.modelo_gemini = k,
                })
            })),
        )
        .when(escolha == MODELO_OUTRO, |d| d.when_some(campos.modelo_outro(ia), |d, c| d.child(div().max_w(px(420.)).child(Input::new(c)))))
        .when(!valendo.is_empty() && !ponte_ias::ajustes::modelo_valido(&valendo), |d| d.child(div().text_size(px(12.)).text_color(t.aviso).child(tr!("Esse id não vale: use só letras, números e . _ - / :"))))
        .when(ia == Ia::Gemini && cli == Cli::GeminiCli && !valendo.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t.aviso).child(tr!("Pelo Gemini CLI o modelo escolhido não vai (os ids são do agy)."))))
        .child(pequeno(t, format!("{vai} {dica}")))
}

/// Outras IAs > Suas IAs: as IAs cadastradas (cada uma com o estado, o modo, Editar e Remover) e o formulário de
/// Adicionar IA (o mesmo do Editar).
fn item_suas_ias(t: &Tema, p: &Preferencias, campos: &crate::outras_ias::Campos) -> Item {
    use ponte_ias::ajustes::{Cli, MAX_PROPRIAS};
    use ponte_ias::{Ia, Modo};
    let o = &p.outras_ias;
    let codex = crate::outras_ias::achado(Ia::Chatgpt);
    let rascunho = campos.rascunho.borrow().clone();
    let opcoes_do_modo = [(Modo::Desligado.chave(), tr!("Desligado")), (Modo::Pedir.chave(), tr!("Só quando eu pedir")), (Modo::Auto.chave(), tr!("Automático"))];
    let mut lista = div().flex().flex_col().gap(px(10.)).max_w(px(760.));
    for x in &o.proprias {
        let Some(ia) = Ia::da_chave(&x.id) else { continue };
        let cadastro = x.cadastro();
        let mut faltas: Vec<String> = Vec::new();
        if codex.is_none() {
            faltas.push(tr!("Codex CLI não instalado").to_string());
        }
        if let Err(e) = cadastro.conferir() {
            faltas.push(e);
        } else if !crate::outras_ias::tem_chave(o, ia) {
            faltas.push(trf!("Falta a variável de ambiente {var}", var = cadastro.variavel));
        }
        let modo = o.modo(ia);
        let estado = if faltas.is_empty() {
            div().text_color(t.destaque).child(tr!("Pronto"))
        } else {
            div().text_color(t.aviso).child(faltas.join(" · "))
        };
        let (id_editar, id_remover) = (x.id.clone(), x.id.clone());
        let (c_editar, c_remover) = (campos.clone(), campos.clone());
        let editar = x.clone();
        let detalhe = format!("{} · {} · {}{}", ia.ferramenta(), cadastro.modelo, cadastro.servidor(), if x.imagens { format!(" · {}", tr!("entende imagens")) } else { String::new() });
        lista = lista.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(10.))
                .rounded(px(6.))
                .border_1()
                .border_color(t.linha)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(x.nome.clone()))
                        .child(div().text_size(px(12.)).child(estado))
                        .child(div().flex_1())
                        .child(botao(t, &format!("outras-ias-editar-{id_editar}"), tr!("Editar")).on_click(move |_, w, cx| c_editar.abrir_formulario(Some(&editar), w, cx)))
                        .child(botao(t, &format!("outras-ias-remover-{id_remover}"), tr!("Remover")).on_click(move |_, _, cx| {
                            let id = id_remover.clone();
                            if c_remover.rascunho.borrow().editando.as_deref() == Some(id.as_str()) {
                                c_remover.fechar_formulario(cx);
                            }
                            Preferencias::mudar(cx, move |p| crate::outras_ias::remover_propria(&mut p.outras_ias, &id));
                        })),
                )
                .child(pequeno(t, detalhe))
                .when(!x.para_que.trim().is_empty(), |d| d.child(pequeno(t, trf!("Para que serve: {texto}", texto = x.para_que.trim()))))
                .child(escolhas(t, &format!("outras-ias-propria-{}", x.id), &opcoes_do_modo, modo.chave(), move |k, cx| {
                    let k = k.to_string();
                    Preferencias::mudar(cx, move |p| {
                        if let Some(a) = p.outras_ias.da_mut(ia) {
                            a.modo = k;
                        }
                    })
                }))
                .when(modo.ligado(), |d| {
                    d.child(pequeno(t, trf!("hoje: {n} · limite: {limite} por dia (0 = sem limite)", n = crate::outras_ias::usadas_hoje(ia), limite = x.ia.limite_diario)))
                }),
        );
    }
    if rascunho.aberto {
        let c = campos.clone();
        let (c_salvar, c_cancelar, c_imagens) = (c.clone(), c.clone(), c.clone());
        let titulo = if rascunho.editando.is_some() { tr!("Editar IA") } else { tr!("Adicionar IA") };
        let campo = |rotulo: &str, e: &Entity<InputState>| linha_rotulada(t, rotulo, div().flex_1().max_w(px(480.)).child(Input::new(e)));
        lista = lista.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(10.))
                .rounded(px(6.))
                .border_1()
                .border_color(t.linha_forte)
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(titulo))
                .child(campo(tr!("Nome"), &c.ia_nome))
                .child(campo(tr!("Endereço da API"), &c.ia_url))
                .child(campo(tr!("Variável da chave"), &c.ia_variavel))
                .child(campo(tr!("Modelo"), &c.ia_modelo))
                .child(campo(tr!("Para que serve"), &c.ia_para_que))
                .child(campo(tr!("Chamadas por dia"), &c.ia_limite))
                .child(
                    div()
                        .id("outras-ias-imagens")
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let mut r = c_imagens.rascunho.borrow_mut();
                            r.imagens = !r.imagens;
                            drop(r);
                            cx.refresh_windows();
                        })
                        .child(trilho(rascunho.imagens, t))
                        .child(div().text_color(t.texto).child(tr!("Entende imagens (as imagens dadas vão anexadas)"))),
                )
                .when_some(rascunho.erro.clone(), |d, e| d.child(div().text_size(px(12.)).text_color(t.erro).child(e)))
                .child(pequeno(
                    t,
                    tr!("O endereço é o da API do serviço, sem o /responses (por exemplo https://api.exemplo.com/v1). A variável é o nome de uma variável de ambiente sua com a chave (por exemplo DEEPSEEK_API_KEY): no Windows, rode num terminal setx DEEPSEEK_API_KEY \"sua-chave\" e reabra o Office. O nome da ferramenta (pedir_ao_…) sai do nome e não muda depois."),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(botao(t, "outras-ias-salvar", tr!("Salvar")).on_click(move |_, _, cx| c_salvar.salvar_formulario(cx)))
                        .child(botao(t, "outras-ias-cancelar", tr!("Cancelar")).on_click(move |_, _, cx| c_cancelar.fechar_formulario(cx))),
                ),
        );
    } else if o.proprias.len() < MAX_PROPRIAS {
        let c = campos.clone();
        lista = lista.child(div().flex().child(botao(t, "outras-ias-adicionar", tr!("Adicionar IA")).on_click(move |_, w, cx| c.abrir_formulario(None, w, cx))));
    } else {
        lista = lista.child(pequeno(t, trf!("No máximo {n} IAs cadastradas.", n = MAX_PROPRIAS)));
    }
    if codex.is_none() {
        lista = lista.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().text_color(t.aviso).child(tr!("Precisa do Codex CLI instalado.")))
                .child(botao(t, "instalar-codex-suas-ias", tr!("Como instalar")).on_click(|_, _, cx| crate::links_ui::abrir(Cli::Codex.pagina_de_instalacao(), true, None, cx))),
        );
    }
    Item::novo(
        Categoria::OutrasIas,
        tr!("Suas IAs"),
        tr!("Outras IAs pelo seu Codex CLI: qualquer serviço que ofereça a Responses API da OpenAI (/v1/responses), porque a chamada passa pelo Codex CLI (os que só têm o Chat Completions não funcionam). A chave fica numa variável de ambiente que você cria; o Office só confere se ela existe, sem ler nem guardar o valor. O pedido e os arquivos lidos vão para esse serviço. Cada uma vira uma ferramenta pedir_ao_… para o Claude Code, e em Quem faz o quê só entra se você escolher. Vale para as sessões abertas depois."),
        lista,
    )
}

/// Outras IAs > Seus planos: o plano do ChatGPT e o do Google (sem escolha, o automático: Gratuito com o programa
/// instalado) e a chave da NVIDIA (só se existe).
fn item_planos(t: &Tema, p: &Preferencias) -> Item {
    use ponte_ias::roteamento::{PlanoChatgpt, PlanoGoogle};
    let planos = crate::outras_ias::planos(&p.outras_ias);
    let op_chatgpt: Vec<(&str, &str)> = PlanoChatgpt::TODOS.iter().map(|x| (x.chave(), traducao::traduzir(x.nome()))).collect();
    let op_google: Vec<(&str, &str)> = PlanoGoogle::TODOS.iter().map(|x| (x.chave(), traducao::traduzir(x.nome()))).collect();
    let var = ponte_ias::ajustes::VAR_CHAVE_NVIDIA;
    let nvidia = if ponte_ias::ajustes::tem_chave_nvidia() {
        div().text_color(t.destaque).child(trf!("Chave encontrada ({var})", var))
    } else {
        div().text_color(t.aviso).child(trf!("Chave não encontrada ({var}): o Nemotron fica de fora.", var))
    };
    let automatico = p.outras_ias.plano_chatgpt.is_empty() || p.outras_ias.plano_google.is_empty();
    Item::novo(
        Categoria::OutrasIas,
        tr!("Seus planos"),
        tr!("O plano que você tem em cada serviço. Ele decide quem o Office recomenda para cada tarefa (em Quem faz o quê, mais abaixo) e o que o Claude fica sabendo de cada IA. Sem escolher, vale Gratuito se o programa está instalado e Nenhum se não está."),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(linha_rotulada(t, "ChatGPT", escolhas(t, "outras-ias-plano-chatgpt", &op_chatgpt, planos.chatgpt.chave(), |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.outras_ias.plano_chatgpt = k)
            })))
            .child(pequeno(t, tr!("Gratuito e Go: só o GPT-6 Luna pelo Codex (rápido, mas fraco em código); no Gratuito o Codex não gera imagem, e no Go não se sabe ao certo. Plus e Pro: o GPT-6.2 (Sol e Astra), de topo em código, e a geração de imagem (cada imagem gasta de 3 a 5 vezes a cota de um pedido).")))
            .child(linha_rotulada(t, "Google (Antigravity)", escolhas(t, "outras-ias-plano-google", &op_google, planos.google.chave(), |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.outras_ias.plano_google = k)
            })))
            .child(pequeno(t, tr!("Gratuito e AI Plus: só o Gemini 4 Hydrogen, com cota semanal. AI Pro e AI Ultra: mais cota (também de imagem) e, segundo fontes de terceiros, modelos mais fortes (Gemini 4 Carbon e Neon).")))
            .child(linha_rotulada(t, "NVIDIA", nvidia.text_size(px(12.))))
            .when(automatico, |d| d.child(pequeno(t, tr!("O que está aceso sem você ter escolhido é o automático.")))),
    )
}

/// Outras IAs > Quem faz o quê: para cada tipo de tarefa, a IA principal e a alternativa; o Recomendado (que segue os
/// planos e as IAs prontas) ou a escolha da pessoa (só ela fica gravada).
fn item_quem_faz_o_que(t: &Tema, p: &Preferencias) -> Item {
    use ponte_ias::roteamento::{self, Escolha, Tarefa};
    use ponte_ias::Ia;
    let s = crate::outras_ias::situacao(&p.outras_ias);
    let nome = |ia: Option<Ia>| ia.map(|i| s.nome(i).to_string()).unwrap_or_else(|| tr!("nenhuma").to_string());
    let linhas = Tarefa::TODAS.into_iter().map(|tarefa| {
        let rota = roteamento::rota(tarefa, &s, &p.outras_ias.quem_faz_o_que);
        let k = tarefa.chave();
        let mut d = div().flex().flex_col().gap(px(4.)).child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(traducao::traduzir(tarefa.nome()).to_string()));
        if rota.recomendada {
            let (pr, al) = (rota.principal, rota.alternativa);
            d = d
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().text_color(t.texto).child(trf!("Recomendado: {principal} · alternativa: {alternativa}", principal = nome(pr), alternativa = nome(al))))
                        .child(botao(t, &format!("outras-ias-mudar-{k}"), tr!("Mudar")).on_click(move |_, _, cx| {
                            Preferencias::mudar(cx, move |p| {
                                p.outras_ias.quem_faz_o_que.insert(k.to_string(), Escolha { principal: pr, alternativa: al });
                            })
                        })),
                )
                .child(pequeno(t, traducao::traduzir(rota.motivo).to_string()));
        } else {
            let e = p.outras_ias.quem_faz_o_que.get(k).copied().unwrap_or_default();
            let mut opcoes: Vec<(&str, &str)> = s.opcoes(tarefa).into_iter().map(|ia| (ia.chave(), s.nome(ia))).collect();
            opcoes.push(("nenhuma", tr!("nenhuma")));
            let chave = |ia: Option<Ia>| ia.map(|i| i.chave()).unwrap_or("nenhuma");
            // "nenhuma" é um id reservado: nunca o de uma cadastrada
            let da_chave = |k: &str| if k == "nenhuma" { None } else { Ia::da_chave(k) };
            d = d
                .child(linha_rotulada(t, tr!("Principal"), escolhas(t, &format!("outras-ias-principal-{k}"), &opcoes, chave(e.principal), move |c, cx| {
                    let ia = da_chave(c);
                    Preferencias::mudar(cx, move |p| p.outras_ias.quem_faz_o_que.entry(k.to_string()).or_default().principal = ia)
                })))
                .child(linha_rotulada(t, tr!("Alternativa"), escolhas(t, &format!("outras-ias-alternativa-{k}"), &opcoes, chave(e.alternativa), move |c, cx| {
                    let ia = da_chave(c);
                    Preferencias::mudar(cx, move |p| p.outras_ias.quem_faz_o_que.entry(k.to_string()).or_default().alternativa = ia)
                })))
                .children(e.principal.into_iter().chain(e.alternativa).filter(|ia| !s.pode(*ia, tarefa)).map(|ia| {
                    div().text_size(px(12.)).text_color(t.aviso).child(trf!("O {ia} não pode fazer isto agora (desligado, sem o programa ou fora do seu plano): vale a outra escolha.", ia = s.nome(ia)))
                }))
                .child(div().flex().items_center().gap(px(8.)).child(pequeno(t, trf!("Vale agora: {principal} · alternativa: {alternativa}", principal = nome(rota.principal), alternativa = nome(rota.alternativa)))).child(
                    botao(t, &format!("outras-ias-recomendado-{k}"), tr!("Voltar ao recomendado")).on_click(move |_, _, cx| {
                        Preferencias::mudar(cx, move |p| {
                            p.outras_ias.quem_faz_o_que.remove(k);
                        })
                    }),
                ));
        }
        for ia in rota.ordem() {
            if let Some(aviso) = s.aviso(ia, tarefa) {
                d = d.child(div().text_size(px(12.)).text_color(t.aviso).child(traducao::traduzir(aviso).to_string()));
            }
        }
        d
    });
    Item::novo(
        Categoria::OutrasIas,
        tr!("Quem faz o quê"),
        tr!("Para cada tipo de tarefa, a IA que o Claude chama primeiro e a alternativa, se a primeira falhar ou estiver sem cota, entre as ligadas e prontas. O Recomendado segue os seus planos e muda quando eles mudam; Mudar fixa a sua escolha. As IAs que você cadastrou só entram aqui pela sua escolha (nunca são recomendadas). A tabela vai ao Claude no guia, e a ferramenta gerar_imagem segue a linha Gerar imagem. Vale para as sessões abertas depois."),
        div().flex().flex_col().gap(px(12.)).max_w(px(760.)).children(linhas),
    )
}

/// Todos os itens, na ordem das categorias. Sem `mostrar_todas` (o núcleo não respondeu), sem a Barra lateral.
#[allow(clippy::too_many_arguments)]
fn itens(
    t: &Tema,
    p: &Preferencias,
    mostrar_todas: Option<bool>,
    volume: &Entity<SliderState>,
    comando_editor: &Entity<InputState>,
    outras_ias: &crate::outras_ias::Campos,
    editor_atalhos: &Entity<crate::atalhos::editor::EditorAtalhos>,
    ao_mostrar_todas: Acao,
    ao_instalar: Acao,
    cx: &App,
) -> Vec<Item> {
    use Categoria as C;
    let mut v = vec![Item::sim_nao(C::BarraDeCima, tr!("Mostrar uso das contas"), tr!("Cartões com o uso de 5 horas e da semana de cada conta, na barra de cima."), p.mostrar_uso, |_, cx| {
        Preferencias::mudar(cx, |p| p.mostrar_uso = !p.mostrar_uso)
    })];
    if let Some(todas) = mostrar_todas {
        v.push(Item::sim_nao(
            C::BarraLateral,
            tr!("Mostrar sempre as sessões de fora"),
            tr!("Sessões do Claude abertas fora do Office (num terminal do sistema) entram sozinhas na barra lateral. Desligado, elas esperam no ícone do canto de cima, que pergunta se importa."),
            todas,
            move |w, cx| ao_mostrar_todas(w, cx),
        ));
    }
    v.push(item_tema(t, p, cx));
    {
        let opcoes = [("pessoas", tr!("Pessoas")), ("jogadores", tr!("Jogadores"))];
        let atual = if p.jogadores() { "jogadores" } else { "pessoas" };
        v.push(Item::novo(
            C::Aparencia,
            tr!("Estilo dos agentes"),
            tr!("Como os agentes aparecem na barra lateral, no painel do agente e no editor do personagem. Jogadores: jogadores de beisebol com o boné na cor do estado e uma jogada para cada um (rebatendo trabalhando, correndo esperando o shell, pedindo tempo quando precisa de você, no banco parado). Pessoas: os bonecos do escritório. As peças escolhidas no editor valem nos dois."),
            escolhas(t, "estilo-agentes", &opcoes, atual, |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.estilo_agentes = k)
            }),
        ));
    }
    {
        // os nomes dos editores, iguais em todo idioma
        let opcoes = [("zed", "Zed"), ("vscode", "VS Code")];
        let atual = if p.icones_do_vscode() { "vscode" } else { "zed" };
        let tema_do_zed = cx.try_global::<crate::ide::icones::IconesDoZed>().and_then(|z| z.0.para(t.escuro)).map(|t| t.nome.clone());
        let descricao = match tema_do_zed {
            Some(nome) => trf!("Na árvore de arquivos, nas abas, na busca e nas alterações. Zed: o tema de ícones do seu Zed ({nome}). VS Code: os coloridos do Material Icon Theme.", nome = nome),
            None => tr!("Na árvore de arquivos, nas abas, na busca e nas alterações. Zed: ícones de uma cor só, na cor do tema, como os do Zed (com um tema de ícones de extensão escolhido no Zed, os dele). VS Code: os coloridos do Material Icon Theme.").to_string(),
        };
        v.push(Item::novo(
            C::Aparencia,
            tr!("Ícones dos arquivos"),
            &descricao,
            escolhas(t, "icones-arquivos", &opcoes, atual, |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.icones_arquivos = k)
            }),
        ));
    }
    v.push(Item::sim_nao(
        C::Editor,
        tr!("Quebra de linha automática"),
        &trf!("Linhas compridas continuam embaixo, no mesmo recuo, em vez de rolar para o lado. {tecla} liga e desliga.", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::QuebraDeLinha)),
        p.quebra_de_linha,
        |_, cx| Preferencias::mudar(cx, |p| p.quebra_de_linha = !p.quebra_de_linha),
    ));
    v.push(Item::sim_nao(
        C::Editor,
        tr!("Guardar alterações não salvas ao fechar (como o VS Code)"),
        tr!("O texto das abas com mudança sem salvar fica guardado na pasta de dados do app e volta, com o ● de modificado, quando o projeto abre de novo (também depois de uma queda). Desligado, fechar a janela pergunta se salva."),
        p.guardar_nao_salvos,
        |_, cx| Preferencias::mudar(cx, |p| p.guardar_nao_salvos = !p.guardar_nao_salvos),
    ));
    {
        // o salvar sozinho (o `files.autoSave` do VS Code; `ide/vista/salvar_sozinho.rs`)
        let opcoes = [("", tr!("Desligado")), ("pausa", tr!("Depois de uma pausa")), ("foco", tr!("Ao sair do editor")), ("janela", tr!("Ao sair da janela"))];
        let atual = match p.salvar_sozinho() {
            crate::preferencias::SalvarSozinho::Desligado => "",
            crate::preferencias::SalvarSozinho::Pausa => "pausa",
            crate::preferencias::SalvarSozinho::Foco => "foco",
            crate::preferencias::SalvarSozinho::Janela => "janela",
        };
        v.push(Item::novo(
            C::Editor,
            tr!("Salvar sozinho"),
            tr!("Como o Auto Save do VS Code: 1 s depois da última tecla, ao trocar de aba ou clicar fora do editor, ou quando a janela do app perde o foco. Um arquivo que mudou no disco enquanto havia mudança aqui espera o Ctrl+S."),
            escolhas(t, "salvar-sozinho", &opcoes, atual, |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.salvar_sozinho = k)
            }),
        ));
    }
    v.push(Item::sim_nao(
        C::Editor,
        tr!("Formatar ao salvar"),
        &trf!("O Ctrl+S formata o arquivo pelo servidor de linguagem dele antes de gravar (o salvar sozinho não formata). {tecla} formata quando quiser.", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::FormatarDocumento)),
        p.formatar_ao_salvar,
        |_, cx| Preferencias::mudar(cx, |p| p.formatar_ao_salvar = !p.formatar_ao_salvar),
    ));
    v.push(Item::sim_nao(
        C::Editor,
        tr!("Minimapa"),
        tr!("O arquivo inteiro em miniatura na direita do editor, com a parte à vista marcada; clicar ou arrastar nele rola."),
        p.minimapa,
        |_, cx| Preferencias::mudar(cx, |p| p.minimapa = !p.minimapa),
    ));
    v.push(Item::sim_nao(
        C::Editor,
        tr!("Linhas presas no alto ao rolar"),
        tr!("A linha da função, da classe ou do bloco em que você está fica presa no alto do editor enquanto rola (o Sticky Scroll do VS Code)."),
        p.linhas_presas,
        |_, cx| Preferencias::mudar(cx, |p| p.linhas_presas = !p.linhas_presas),
    ));
    v.push(Item::sim_nao(
        C::Editor,
        tr!("Histórico local dos arquivos"),
        tr!("Guarda uma cópia de cada versão salva e de cada mudança que chega pelo disco (de um agente, do git) nos arquivos abertos, na pasta de dados do app: Histórico local… no menu do arquivo compara e restaura, mesmo sem commit. Até 50 versões por arquivo, de até 256 KB."),
        p.historico_local,
        |_, cx| Preferencias::mudar(cx, |p| p.historico_local = !p.historico_local),
    ));
    v.push(Item::sim_nao(
        C::Editor,
        tr!("Perguntar antes de mover arrastando na árvore"),
        tr!("Soltar arquivos ou pastas numa pasta da árvore de arquivos pergunta antes de mover (com Ctrl, copia sem perguntar)."),
        p.confirmar_arrastar,
        |_, cx| Preferencias::mudar(cx, |p| p.confirmar_arrastar = !p.confirmar_arrastar),
    ));
    let editor = crate::editor_externo::Editor::escolhido(&p.editor);
    v.push(Item::novo(
        C::Editor,
        tr!("Editor externo"),
        tr!("Com que programa o botão da barra da IDE abre a pasta do projeto."),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(escolhas(t, "editor", crate::editor_externo::Editor::TODOS.map(|e| (e.chave(), e.nome())).as_slice(), editor.chave(), |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.editor = k)
            }))
            .when(editor == crate::editor_externo::Editor::Outro, |d| d.child(div().max_w(px(420.)).child(Input::new(comando_editor))))
            .child(pequeno(t, dica_do_editor(editor, &p.editor_comando))),
    ));
    {
        let opcoes = [("terminal", tr!("Terminal (o Claude Code inteiro)")), ("conversa", tr!("Conversa (como a extensão do VS Code)"))];
        let atual = if p.sessoes_na_conversa() { "conversa" } else { "terminal" };
        v.push(Item::novo(
            C::Sessoes,
            tr!("Abrir sessões em"),
            tr!("Onde as sessões do Claude abrem. No terminal, o Claude Code inteiro, com a tela e todos os comandos dele. Na conversa, uma conversa desenhada pelo Office, como a extensão do VS Code: caixa de mensagem, comandos com /, cartões de permissão, modo, modelo e acesso pelo celular. Vale para as sessões abertas depois; o botão \"Abrir no terminal\" / \"Abrir na conversa\" troca uma sessão aberta."),
            escolhas(t, "abrir-sessoes", &opcoes, atual, |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.abrir_sessoes = k)
            }),
        ));
    }
    {
        let opcoes = [
            ("", tr!("Padrão do Claude Code")),
            ("auto", tr!("Auto")),
            ("default", tr!("Pedir permissão")),
            ("acceptEdits", tr!("Aceitar edições")),
            ("plan", tr!("Planejar")),
        ];
        v.push(Item::novo(
            C::Sessoes,
            tr!("Modo de permissão inicial"),
            tr!("O modo das conversas novas (Novo agente, Nova sessão e o + do projeto), no terminal e na conversa. No padrão do Claude Code, vale o defaultMode das configurações dele. Uma conversa retomada volta com o modo, o Remote Control, o modelo e o esforço que tinha."),
            escolhas(t, "modo-inicial", &opcoes, p.modo_inicial(), |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.modo_inicial = k)
            }),
        ));
    }
    {
        let opcoes = [
            ("", tr!("Padrão do Claude Code")),
            ("fable", "Fable"),
            ("opus", "Opus"),
            ("opus[1m]", tr!("Opus (1M de contexto)")),
            ("sonnet", "Sonnet"),
            ("sonnet[1m]", tr!("Sonnet (1M de contexto)")),
            ("haiku", "Haiku"),
        ];
        v.push(Item::novo(
            C::Sessoes,
            tr!("Modelo inicial"),
            tr!("O modelo das conversas novas, no terminal e na conversa (o mais novo de cada família). No padrão do Claude Code, vale o model das configurações dele. Dá para trocar numa conversa aberta (/model ou o seletor da conversa); uma conversa retomada volta com o modelo que tinha."),
            escolhas(t, "modelo-inicial", &opcoes, p.modelo_inicial(), |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.modelo_inicial = k)
            }),
        ));
    }
    {
        let opcoes = [
            ("", tr!("Padrão do Claude Code")),
            ("low", tr!("Baixo")),
            ("medium", tr!("Médio")),
            ("high", tr!("Alto")),
            ("xhigh", tr!("Extra alto")),
            ("max", tr!("Máximo")),
        ];
        v.push(Item::novo(
            C::Sessoes,
            tr!("Esforço inicial"),
            tr!("Quanto o Claude pensa nas conversas novas (o --effort do Claude Code): mais esforço, respostas mais cuidadosas e mais lentas, gastando mais do plano. Uma conversa retomada volta com o esforço que tinha."),
            escolhas(t, "esforco-inicial", &opcoes, p.esforco_inicial(), |k, cx| {
                let k = k.to_string();
                Preferencias::mudar(cx, move |p| p.esforco_inicial = k)
            }),
        ));
        v.push(Item::sim_nao(
            C::Sessoes,
            tr!("Claude in Chrome"),
            tr!("As sessões abrem com o --chrome do Claude Code: o agente usa o seu Chrome (abre páginas, clica, preenche, lê o console), com a extensão Claude in Chrome instalada nele e a sua conta. Sem a extensão, nada muda. Vale para as sessões abertas depois."),
            p.chrome(),
            |_, cx| Preferencias::mudar(cx, |p| p.chrome = Some(!p.chrome())),
        ));
    }
    {
        let opcoes = [("enter", tr!("Enviar com Enter")), ("ctrl-enter", tr!("Enviar com Ctrl+Enter"))];
        let atual = if p.enviar_com_ctrl_enter { "ctrl-enter" } else { "enter" };
        v.push(Item::novo(
            C::Sessoes,
            tr!("Tecla de enviar"),
            tr!("Na caixa da conversa nativa, como na extensão do VS Code. Com Enter, o Shift+Enter quebra a linha. Com Ctrl+Enter, o Enter quebra a linha (bom para mensagens longas). O Ctrl+Enter envia nos dois."),
            escolhas(t, "tecla-enviar", &opcoes, atual, |k, cx| {
                let ctrl = k == "ctrl-enter";
                Preferencias::mudar(cx, move |p| p.enviar_com_ctrl_enter = ctrl)
            }),
        ));
    }
    v.push(Item::sim_nao(
        C::Sessoes,
        tr!("Sugestões de próximo pedido"),
        tr!("Na conversa nativa, depois de cada resposta o Claude Code prevê o seu próximo pedido, que aparece apagado na caixa vazia; o Tab põe ele na caixa (sem mandar). Gasta um pouco da cota do seu plano do Claude. Vale para as sessões abertas depois."),
        p.sugestoes_de_pedido,
        |_, cx| Preferencias::mudar(cx, |p| p.sugestoes_de_pedido = !p.sugestoes_de_pedido),
    ));
    v.extend(itens_outras_ias(t, p, outras_ias));
    {
        use crate::lugar_conversa::Lugar;
        let opcoes: Vec<(&str, &str)> = Lugar::TODOS.iter().map(|l| (l.chave(), l.nome())).collect();
        v.push(Item::novo(
            C::Terminal,
            tr!("Onde as conversas do Claude abrem"),
            trf!("Como no VS Code. Na aba do editor, cada sessão numa aba ao lado dos arquivos, em qualquer grupo (sem projeto aberto na IDE, no painel de baixo). No painel de baixo, embaixo do editor, numa aba, e o painel abre e fecha com {tecla}. Na janela solta, por cima da IDE. Uma sessão já aberta em algum lugar volta para a frente ali; \"Mover para\", no ⋯ da barra da conversa, e o arrastar da aba levam só ela para outro lugar.", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::AlternarPainel)),
            escolhas(t, "lugar-conversa", &opcoes, p.lugar().chave(), |k, cx| {
                if let Some(l) = Lugar::de_chave(k) {
                    Preferencias::mudar(cx, move |p| p.mudar_lugar(l));
                }
            }),
        ));
    }
    v.push(Item {
        categoria: C::Atalhos,
        titulo: traducao::traduzir(TITULO_ATALHOS).to_string(),
        descricao: traducao::traduzir(DESCRICAO_ATALHOS).to_string(),
        controle: Controle::Outro(editor_atalhos.clone().into_any_element()),
        extra: crate::atalhos::editor::texto_para_as_configuracoes(crate::atalhos::de(cx)),
    });
    v.push(Item::sim_nao(
        C::Celular,
        tr!("Acesso pelo celular (Remote Control)"),
        tr!("Abre as sessões com o Remote Control do Claude Code: dá para continuar a conversa pelo app Claude no celular ou em claude.ai/code. Quem conecta é o Claude Code, não o Office. Vale para as sessões abertas depois, no terminal e na conversa (o Novo agente também tem a opção; na conversa, o botão Remote Control embaixo da caixa liga e desliga)."),
        p.controle_remoto,
        |_, cx| Preferencias::mudar(cx, |p| p.controle_remoto = !p.controle_remoto),
    ));
    v.push(Item::sim_nao(
        C::Avisos,
        tr!("Notificações do sistema"),
        tr!("Avisa quando alguém precisa de você ou conclui e a janela do Office está em segundo plano."),
        p.notificacoes,
        |_, cx| Preferencias::mudar(cx, |p| p.notificacoes = !p.notificacoes),
    ));
    v.push(Item::sim_nao(C::Sons, tr!("Sons de aviso"), tr!("Um sino quando alguém precisa de você e um estalo quando uma tarefa termina."), p.sons, |_, cx| {
        Preferencias::mudar(cx, |p| p.sons = !p.sons)
    }));
    v.push(Item::novo(
        C::Sons,
        tr!("Volume"),
        tr!("O volume do sino e do estalo."),
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .max_w(px(360.))
            .when(!p.sons, |d| d.opacity(0.5))
            .child(div().flex_1().child(Slider::new(volume)))
            .child(div().w(px(40.)).text_color(t.apagado).child(format!("{}%", p.volume))),
    ));
    // os nomes dos idiomas ficam na língua deles; "es" e "fr" (de versões antigas) valem como o Automático
    let idiomas = [("auto", tr!("Automático")), ("pt", "Português"), ("en", "English")];
    let idioma = if matches!(p.idioma.as_str(), "pt" | "en") { p.idioma.as_str() } else { "auto" };
    v.push(Item::novo(
        C::Idioma,
        tr!("Idioma da interface"),
        tr!("O texto de todo o app. O Automático segue o idioma do sistema: português se ele estiver em português, senão inglês."),
        escolhas(t, "idioma", &idiomas, idioma, |k, cx| {
            let k = k.to_string();
            Preferencias::mudar(cx, move |p| p.idioma = k)
        }),
    ));
    v.extend(itens_linguagens(t, p, &crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::RenomearSimbolo)));
    v.extend(itens_atualizacoes(t, p, ao_instalar, cx));
    v.push(Item {
        categoria: C::Sobre,
        titulo: format!("Office v{}", env!("CARGO_PKG_VERSION")),
        descricao: tr!("O Office roda neste computador, sem conta nem telemetria. Você controla a consulta ao GitHub em Atualizações.").into(),
        controle: Controle::Nenhum,
        extra: String::new(),
    });
    v
}

/// Um item no jeito do VS Code: "Categoria: **Título**", a descrição embaixo e o controle embaixo dela. O mouse por
/// cima acende o fundo e a barrinha da esquerda.
fn desenhar_item(t: &Tema, n: usize, item: Item) -> AnyElement {
    let leve = gpui::Hsla { a: t.hover.a * 0.6, ..t.hover };
    let cabeca = div()
        .flex()
        .flex_wrap()
        .gap(px(4.))
        .text_size(px(13.5))
        .text_color(t.texto)
        .child(div().flex_none().child(format!("{}:", item.categoria.nome())))
        .child(div().font_weight(FontWeight::BOLD).child(item.titulo));
    let base = div()
        .id(SharedString::from(format!("config-item:{n}")))
        .flex()
        .flex_col()
        .gap(px(4.))
        .pl(px(14.))
        .pr(px(16.))
        .py(px(10.))
        .border_l_2()
        .border_color(gpui::transparent_black())
        .hover(|d| d.bg(leve).border_color(t.linha_forte))
        .child(cabeca);
    let descricao = |texto: String| div().text_size(px(12.5)).text_color(t.apagado).child(texto);
    let el = match item.controle {
        Controle::Interruptor(ligado, ao) => base.child(
            div()
                .id(SharedString::from(format!("config-sim-nao:{n}")))
                .flex()
                .items_start()
                .gap(px(10.))
                .mt(px(2.))
                .cursor_pointer()
                .on_click(move |_, w, cx| ao(w, cx))
                .child(trilho(ligado, t))
                .child(descricao(item.descricao).flex_1().min_w_0()),
        ),
        Controle::Outro(el) => base.child(descricao(item.descricao)).child(div().mt(px(4.)).child(el)),
        Controle::Nenhum => base.child(descricao(item.descricao)),
    };
    el.into_any_element()
}

/// As Configurações: o fundo escurecido (um clique nele fecha) e a janela no meio. `categoria` é a escolhida na barra
/// lateral; `busca`, o campo de cima. `mostrar_todas` = as sessões de fora entram sozinhas (fica no núcleo;
/// `ao_mostrar_todas` muda lá). `ao_categoria` escolhe uma categoria (e limpa a busca).
#[allow(clippy::too_many_arguments)]
pub fn render(
    t: &Tema,
    p: &Preferencias,
    mostrar_todas: Option<bool>,
    categoria: Categoria,
    busca: &Entity<InputState>,
    volume: &Entity<SliderState>,
    comando_editor: &Entity<InputState>,
    outras_ias: &crate::outras_ias::Campos,
    editor_atalhos: &Entity<crate::atalhos::editor::EditorAtalhos>,
    ao_fechar: impl Fn(&mut Window, &mut App) + 'static,
    ao_categoria: impl Fn(Categoria, &mut Window, &mut App) + 'static,
    ao_mostrar_todas: impl Fn(&mut Window, &mut App) + 'static,
    ao_instalar: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let consulta = busca.read(cx).value().to_string();
    let termos = termos(&consulta);
    let buscando = !termos.is_empty();
    let todos = itens(t, p, mostrar_todas, volume, comando_editor, outras_ias, editor_atalhos, Rc::new(ao_mostrar_todas), Rc::new(ao_instalar), cx);
    // as categorias que têm itens (a Barra lateral some sem o núcleo)
    let visiveis: Vec<Categoria> = Categoria::TODAS.into_iter().filter(|c| todos.iter().any(|i| i.categoria == *c)).collect();
    let categoria = if visiveis.contains(&categoria) { categoria } else { visiveis.first().copied().unwrap_or_default() };
    let mostrados: Vec<Item> = todos
        .into_iter()
        .filter(|i| if buscando { bate(&termos, &format!("{} {} {} {}", i.categoria.nome(), i.titulo, i.descricao, i.extra)) } else { i.categoria == categoria })
        .collect();
    let total = mostrados.len();
    let contagem = |c: Categoria| mostrados.iter().filter(|i| i.categoria == c).count();

    // a barra lateral: a categoria escolhida acesa; buscando, quantos itens cada uma tem (as sem resultado, apagadas)
    let ao_categoria = Rc::new(ao_categoria);
    let lateral = div()
        .id("config-categorias")
        .flex_none()
        .w(px(220.))
        .h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(1.))
        .px(px(8.))
        .py(px(12.))
        .border_r_1()
        .border_color(t.linha)
        .children(visiveis.iter().map(|&c| {
            let n = contagem(c);
            let acesa = !buscando && c == categoria;
            let apagada = buscando && n == 0;
            let ao = ao_categoria.clone();
            div()
                .id(SharedString::from(format!("config-categoria:{c:?}")))
                .debug_selector(move || format!("config-categoria:{c:?}"))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(4.))
                .cursor_pointer()
                .when(acesa, |d| d.bg(t.selecionado).text_color(t.texto).font_weight(FontWeight::SEMIBOLD))
                .when(!acesa, |d| d.text_color(if apagada { t.fraco } else { t.apagado }).hover(|d| d.bg(t.hover).text_color(t.texto)))
                .when(apagada, |d| d.opacity(0.6))
                .on_click(move |_, w, cx| ao(c, w, cx))
                .child(div().flex_1().min_w_0().truncate().child(c.nome()))
                .when(buscando && n > 0, |d| d.child(div().flex_none().text_size(px(11.)).text_color(t.fraco).child(n.to_string())))
        }));

    // à direita: o título da categoria e os itens dela; buscando, os achados de todas, agrupados
    let mut coluna = div().max_w(px(900.)).flex().flex_col().gap(px(2.));
    if buscando && total == 0 {
        coluna = coluna.child(div().pt(px(48.)).flex().justify_center().text_color(t.fraco).child(trf!("Nenhuma configuração encontrada para “{consulta}”.", consulta = consulta.trim())));
    }
    if !buscando {
        coluna = coluna.child(div().px(px(16.)).pb(px(8.)).text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(t.texto).child(categoria.nome()));
    }
    let mut ultima: Option<Categoria> = None;
    for (n, item) in mostrados.into_iter().enumerate() {
        if buscando && ultima != Some(item.categoria) {
            coluna = coluna.child(
                div()
                    .px(px(16.))
                    .pb(px(4.))
                    .when(ultima.is_some(), |d| d.pt(px(18.)))
                    .text_size(px(17.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.texto)
                    .child(item.categoria.nome()),
            );
            ultima = Some(item.categoria);
        }
        coluna = coluna.child(desenhar_item(t, n, item));
    }
    // um id por categoria (e um da busca): a rolagem volta ao topo ao trocar
    let id_conteudo = if buscando { "config-itens:busca".to_string() } else { format!("config-itens:{categoria:?}") };
    let conteudo = div().id(SharedString::from(id_conteudo)).flex_1().min_w_0().h_full().overflow_y_scroll().px(px(24.)).py(px(18.)).child(coluna);

    let ao_fechar = Rc::new(ao_fechar);
    let fechar_fora = ao_fechar.clone();
    let cabecalho = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(20.))
        .pt(px(14.))
        .pb(px(12.))
        .border_b_1()
        .border_color(t.linha)
        .child(
            div().flex().items_center().child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::BOLD).child(tr!("Configurações"))).child(
                div()
                    .id("config-fechar")
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .hover(|d| d.bg(t.hover))
                    .on_click(move |_, w, cx| ao_fechar(w, cx))
                    .child(svg().path("icons/x.svg").size(px(15.)).text_color(t.fraco)),
            ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .rounded(px(4.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.el_fundo)
                .child(svg().path("icons/search.svg").size(px(14.)).text_color(t.apagado))
                .child(div().flex_1().child(Input::new(busca).appearance(false).with_size(Size::Size(px(13. / 0.875)))))
                .when(buscando, |d| {
                    let rotulo = match total {
                        0 => tr!("Nenhum resultado").to_string(),
                        n => trn!(n, "{n} configuração encontrada", "{n} configurações encontradas"),
                    };
                    d.child(div().flex_none().text_size(px(12.)).text_color(t.fraco).child(rotulo))
                }),
        );

    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000066))
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| {
            cx.stop_propagation();
            fechar_fora(w, cx);
        })
        .child(
            div()
                .id("configuracoes")
                .w(relative(0.88))
                .max_w(px(1100.))
                .h(relative(0.86))
                .max_h(px(820.))
                .flex()
                .flex_col()
                .overflow_hidden()
                .rounded(px(8.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.elevado)
                .shadow_lg()
                .text_size(px(13.))
                .text_color(t.texto)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(cabecalho)
                .child(div().flex().flex_1().min_h_0().child(lateral).child(conteudo)),
        )
        .into_any_element()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_busca_ignora_acento_e_maiuscula_e_pede_todos_os_termos() {
        let texto = "Editor Quebra de linha automática Linhas compridas continuam embaixo";
        assert!(bate(&termos("automatica"), texto));
        assert!(bate(&termos("  QUEBRA   linha "), texto));
        assert!(bate(&termos("editor quebra"), texto));
        assert!(!bate(&termos("quebra volume"), texto));
        assert!(termos("   ").is_empty());
    }

    #[test]
    fn as_categorias_tem_nomes_diferentes() {
        let nomes: std::collections::HashSet<_> = Categoria::TODAS.iter().map(|c| c.nome()).collect();
        assert_eq!(nomes.len(), Categoria::TODAS.len());
        assert_eq!(Categoria::default(), Categoria::TODAS[0]);
    }
}
