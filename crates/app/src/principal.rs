//! A janela principal: barra de cima, barra lateral (salas e agentes), o centro e a barra de atividade de baixo.
//! Medidas e cores tiradas do app original (client/src/ui/visual.css e companhia), em pixels lógicos.

pub(crate) mod atualizacao_ui;
#[cfg(test)]
mod testes_arrasto;
#[cfg(test)]
mod testes_shells;
#[cfg(test)]
mod testes_ide_arvore;
#[cfg(test)]
mod testes_guardados;
#[cfg(test)]
mod testes_menu_abas;
#[cfg(test)]
mod testes_busca;
#[cfg(test)]
mod testes_salas_fixas;
#[cfg(test)]
mod testes_subprojetos;
#[cfg(test)]
mod testes_larguras;
#[cfg(test)]
mod testes_jogadores;
#[cfg(test)]
mod testes_subagentes;
#[cfg(test)]
mod testes_ordem;
#[cfg(test)]
mod testes_atalhos;
#[cfg(test)]
mod testes_historico_pasta;
#[cfg(test)]
mod testes_vazios;
#[cfg(test)]
mod testes_clonar;
#[cfg(test)]
mod testes_janela_fechada;
#[cfg(test)]
mod testes_janelas_de_conversa;
mod avisos_ui;
// a janela fechada e aberta de novo volta como estava
mod como_estava;
pub(crate) use como_estava::fechou_com_o_terminal_separado;
// os atalhos de qualquer lugar para a conversa: o foco na caixa e a sessão nova
mod atalhos_conversa;
// "Clonar repositório…" no "+" da barra lateral e no menu do projeto vazio
mod clonar;
// os pedidos da IDE para o Claude (corrigir um erro, resolver os conflitos)
mod pedidos_claude;
// o clique numa edição da conversa: o diff do arquivo na IDE
mod abrir_diff;
mod fechar_ui;
mod historico_ui;
mod larguras;
mod lugares;
mod menus;
mod reabrir;
mod uso_ui;
mod mensagem_ui;
mod meu_dia_ui;
mod tarefas_ui;
mod personagem_ui;
mod vazios;
// as sessões de outras IAs (Nova sessão com o ChatGPT, o Gemini, o Nemotron) e o "+" e o "⋯" do cabeçalho do projeto
mod outras_ias_ui;
#[cfg(test)]
mod testes_outras_ias;

use crate::escritorio::Escritorio;
use crate::janela_movel::Caixa;
use crate::lugar_conversa::Lugar;
use crate::modelo::{self, GrupoSala, No, TipoEstado};
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, px, svg, Animation, AnimationExt, AnyElement, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui::KeyDownEvent;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable, Size};
use nucleo::tipos::{AgentInfo, AgentKind, AgentStatus, OfficeSnapshot};
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

const ALTURA_TOPO: f32 = 40.0;
const ALTURA_RODAPE: f32 = 28.0;
/// O feed de atividade aberto (acima da barra de atividade).
const ALTURA_FEED: f32 = 220.0;

/// As cores das salas (o quadradinho ao lado do nome), na ordem de `client/src/art/theme.ts`.
const CORES_DAS_SALAS: [&str; 10] = ["#3f7fd8", "#ec8a3c", "#4cae6a", "#8d66cf", "#e2604f", "#36b0b0", "#f2c14e", "#e47aa8", "#5b8fe0", "#c9713f"];

pub fn cor_da_sala(seed: u32) -> Hsla {
    crate::tema::cor(CORES_DAS_SALAS[(seed as usize) % CORES_DAS_SALAS.len()]).unwrap_or_default()
}

fn icone(nome: &str) -> gpui::Svg {
    svg().path(SharedString::from(format!("icons/{nome}.svg")))
}

/// Mistura uma cor com transparência (o `color-mix(in srgb, X N%, transparent)` do CSS).
fn com_alfa(c: Hsla, a: f32) -> Hsla {
    Hsla { a: c.a * a, ..c }
}

/// Tira `de` da lista e põe no lugar de `para` (vindo de cima, fica depois; de baixo, antes). None se nada muda.
fn mover_na_lista(mut lista: Vec<String>, de: &str, para: &str) -> Option<Vec<String>> {
    let i = lista.iter().position(|x| x == de)?;
    let j = lista.iter().position(|x| x == para)?;
    if i == j {
        return None;
    }
    let x = lista.remove(i);
    lista.insert(j, x);
    Some(lista)
}

/// Enquanto arrasta uma sala (ou um projeto) por cima de outra: a linha de onde ela vai entrar, embaixo se vem de cima e
/// em cima se vem de baixo.
fn linha_de_soltar(s: gpui::StyleRefinement, ordem: &[String], de: &str, alvo: &str, pode: bool, cor: Hsla) -> gpui::StyleRefinement {
    let (Some(i), Some(j)) = (ordem.iter().position(|x| x == de), ordem.iter().position(|x| x == alvo)) else { return s };
    if !pode || i == j {
        return s;
    }
    let s = if i < j { s.border_b_2() } else { s.border_t_2() };
    // reta (sem o canto arredondado do bloco, que viraria uma caixa)
    s.border_color(cor).rounded_none()
}

/// Uma conversa arrastada na barra lateral: para um projeto, para outra sala ou para um projeto de outra sala (a pasta
/// dela não muda).
#[derive(Clone)]
pub struct ArrastoAgente {
    pub id: String,
    pub sala: String,
}

/// Um projeto arrastado dentro da sala dele (para mudar a ordem).
#[derive(Clone)]
pub struct ArrastoProjeto {
    pub sala: String,
    pub id: String,
}

/// O que acompanha o mouse enquanto arrasta: o nome da conversa, da sala ou do projeto.
struct FantasmaAgente {
    nome: String,
}

impl Render for FantasmaAgente {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx);
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(6.))
            .border_1()
            .border_color(t.linha_forte)
            .bg(t.elevado)
            .opacity(0.9)
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.texto)
            .child(self.nome.clone())
    }
}

/// O que fica guardado da interface (`<dados>/interface.json`).
#[derive(Clone, Default)]
struct Interface {
    recolhidas: HashSet<String>,
    /// As salas mostradas como projeto separado mesmo com a pasta dentro da de outra.
    soltas: HashSet<String>,
    /// As salas mostradas dentro da de cima mesmo sem ser do mesmo repositório git ("Mostrar dentro de …").
    dentro: HashSet<String>,
    secoes_fechadas: HashSet<String>,
    feed_aberto: bool,
    terminal_separado: bool,
    caixa_terminal: Option<crate::janela_movel::Caixa>,
    ordem_salas: Vec<String>,
    ordem_projetos: BTreeMap<String, Vec<String>>,
    /// O terminal encaixado embaixo: a altura e as abas abertas nele.
    altura_painel: Option<f32>,
    painel: Vec<crate::painel::Aba>,
    /// A largura da barra lateral e a do painel da esquerda da IDE (a mesma em todos os projetos), puxadas pela borda.
    largura_lateral: Option<f32>,
    largura_arvore: Option<f32>,
    /// A ordem das conversas de cada projeto, dada arrastando na barra lateral (`ordem_lateral`).
    ordem_agentes: Vec<String>,
}

pub struct Principal {
    escritorio: Entity<Escritorio>,
    busca: Entity<InputState>,
    consulta: String,
    recolhidas: HashSet<String>,
    /// Os subagentes de cada agente abertos (`true`) ou fechados (`false`) com um clique na legenda; sem escolha, ver
    /// [`Principal::subs_abertos`]. Só enquanto o app está aberto.
    subs_escolhidos: std::collections::HashMap<String, bool>,
    /// Os subprojetos mostrados como projeto separado (no primeiro nível, mesmo com a pasta dentro da de outro projeto;
    /// `salasSoltas` no interface.json).
    soltas: HashSet<String>,
    /// Os projetos mostrados dentro do de cima sem ser do mesmo repositório git ("Mostrar dentro de …", "Adicionar
    /// subpasta…"; `salasDentro` no interface.json). Ver [`modelo::soltas_pela_pasta`].
    dentro: HashSet<String>,
    /// A raiz do repositório git de cada pasta de sala, olhada no disco uma vez por pasta.
    raizes_git: std::cell::RefCell<std::collections::HashMap<String, Option<String>>>,
    /// Os projetos vazios (só nome, sem pasta) com os projetos postos neles (`projetos-vazios.json`, `vazios.rs`).
    vazios: Vec<crate::vazios::Vazio>,
    /// Projetos fechados dentro das salas ("<sala>\n<projeto>").
    secoes_fechadas: HashSet<String>,
    /// A ordem das salas na barra lateral escolhida arrastando (as que não estão aqui vêm depois, na ordem de chegada).
    ordem_salas: Vec<String>,
    /// A ordem dos projetos de cada sala escolhida arrastando (sala -> projetos).
    ordem_projetos: BTreeMap<String, Vec<String>>,
    selecionado: Option<String>,
    lateral_aberta: bool,
    avatares: crate::avatar::Avatares,
    /// O painel de baixo (as abas das sessões do Claude, como o painel do VS Code) e a janela
    /// solta por cima da IDE (uma sessão), e se estão abertos. As sessões nas abas do editor ficam com a IDE
    /// (`lugares.rs`).
    painel: Entity<crate::conversa::Conversa>,
    painel_aberto: bool,
    solta: Entity<crate::conversa::Conversa>,
    solta_aberta: bool,
    /// Terminal em janela separada ligado (as conversas abrem lá até "Voltar para dentro do Escritório").
    terminal_separado: bool,
    /// A janela que recebeu a última conversa aberta por aqui (se ainda aberta) e as outras janelas de conversa.
    separada: Option<(gpui::AnyWindowHandle, gpui::WeakEntity<crate::conversa::Conversa>)>,
    extras: Vec<gpui::AnyWindowHandle>,
    /// O projeto escolhido pelo nome na barra lateral (sala, projeto): o cabeçalho dele fica marcado.
    projeto_ativo: Option<(String, String)>,
    /// O histórico de sessões aberto (o popover do relógio).
    historico: Option<historico_ui::HistoricoAberto>,
    /// O histórico de conversas da pasta aberto pelo painel do projeto (`historico_ui.rs`).
    historico_pasta: Option<(Entity<crate::historico_pasta::HistoricoPasta>, Subscription)>,
    /// A janela "Meu dia" aberta (e o estado dela).
    meu_dia: Option<meu_dia_ui::MeuDia>,
    /// As tarefas de todos os projetos (o botão de lista) e quantas estão atrasadas ou são para hoje.
    todas_tarefas: Option<tarefas_ui::TodasTarefas>,
    tarefas_urgentes: usize,
    /// O editor de personagem (lápis do painel do agente) aberto.
    personagem: Option<crate::personagem::EditorPersonagem>,
    /// A jogada do jogador de corpo inteiro que a gaveta mostrou por último e quando (`animar_jogador`).
    jogador_visto: Option<(arte::Jogada, std::time::Instant)>,
    /// O timer que anda os quadros do jogador (some quando a gaveta para de aparecer).
    animacao_jogador: Option<gpui::Task<()>>,
    /// A caixa guardada da janela da conversa solta (arrastada ou redimensionada).
    caixa_salva: Option<crate::janela_movel::Caixa>,
    /// O terminal encaixado embaixo da IDE: a altura escolhida, o arrasto da borda de cima (y do mouse e altura no
    /// começo), a altura da área central no último quadro e as abas como foram guardadas.
    altura_painel: f32,
    pegada_painel: Option<(f32, f32)>,
    altura_central: f32,
    painel_salvo: Vec<crate::painel::Aba>,
    /// A barra lateral (`larguras.rs`): a largura escolhida, o arrasto da borda (onde o botão desceu e a largura no
    /// começo), o x onde ele desceu e a largura da janela no último quadro. E a largura do painel da esquerda da IDE
    /// (`None`: a padrão), que vai para cada IDE nova.
    largura_lateral: f32,
    pegada_lateral: Option<(f32, f32)>,
    x_apertou_lateral: f32,
    largura_janela: f32,
    largura_arvore: Option<f32>,
    /// A ordem das conversas de cada projeto, dada arrastando na barra lateral (`ordem_lateral`).
    ordem_agentes: Vec<String>,
    /// A mãe de cada projeto na barra lateral do último desenho (`""` no primeiro nível): só troca de lugar quem tem a
    /// mesma.
    maes_lateral: std::cell::RefCell<std::rc::Rc<std::collections::HashMap<String, String>>>,
    /// Onde a interface fica guardada (`<dados>/interface.json`; nos testes, uma pasta temporária).
    arquivo_interface: std::path::PathBuf,
    /// O painel do agente à direita (id do agente) e o estado dele.
    gaveta: Option<String>,
    estado_gaveta: crate::gaveta::EstadoGaveta,
    /// O painel da sala (id da sala) e o último erro de "Nova sessão"/"Continuar conversa".
    gaveta_sala: Option<String>,
    erro_sala: Option<String>,
    /// A IA do botão "Nova sessão" do painel do projeto (`None`: o Claude Code, o padrão a cada abertura do app),
    /// trocada pela setinha dele.
    ia_da_nova_sessao: Option<ponte_ias::Ia>,
    /// O popover das sessões de fora (ícone de importar) aberto.
    externos_aberto: bool,
    /// O foco da janela (os atalhos de uma tecla só valem fora dos campos de texto e do terminal).
    foco: gpui::FocusHandle,
    /// A ajuda (`?`) aberta.
    ajuda_aberta: bool,
    /// As Configurações abertas e o volume (o controle deslizante delas).
    config_aberta: bool,
    volume: Entity<gpui_kit::component::slider::SliderState>,
    /// O comando do editor externo "Outro", nas Configurações.
    comando_editor: Entity<InputState>,
    /// Os campos de Configurações > Outras IAs (o limite do dia de cada uma e o guia).
    campos_outras_ias: crate::outras_ias::Campos,
    /// A categoria escolhida na barra lateral das Configurações e o campo de busca delas.
    config_categoria: crate::configuracoes::Categoria,
    config_busca: Entity<InputState>,
    /// Configurações > Atalhos de teclado (a lista e a captura da tecla).
    editor_atalhos: Entity<crate::atalhos::editor::EditorAtalhos>,
    /// O idioma dos textos de exemplo (placeholder) dos campos que vivem com a janela: trocar o idioma os refaz.
    idioma_campos: traducao::Idioma,
    /// O feed de atividade aberto (embaixo, acima da barra de atividade), a rolagem dele e quantos eventos tinha.
    feed_aberto: bool,
    feed_rolagem: gpui::ScrollHandle,
    /// A rolagem da lista de salas, e a velocidade com que ela rola sozinha durante um arrasto perto da borda (0 = parada).
    lateral_rolagem: gpui::ScrollHandle,
    /// Onde cada agente da barra lateral foi desenhado no último quadro: as setas rolam a lista até o escolhido.
    linhas_lateral: Rc<std::cell::RefCell<std::collections::HashMap<String, gpui::Bounds<gpui::Pixels>>>>,
    /// A rolagem dos Guardados (fixos embaixo da barra lateral) e os agentes que estão neles no último quadro.
    guardados_rolagem: gpui::ScrollHandle,
    agentes_guardados: std::cell::RefCell<HashSet<String>>,
    rolagem_no_arrasto: f32,
    rolando_no_arrasto: bool,
    feed_visto: std::cell::Cell<usize>,
    /// O painel "Novo agente" aberto.
    novo: Option<crate::novo_agente::NovoAgente>,
    /// A caixa "Mandar mensagem" da gaveta, os rascunhos por agente e a situação do último envio de cada um.
    caixa_msg: Option<mensagem_ui::CaixaMensagem>,
    rascunhos: std::collections::HashMap<String, String>,
    envios: std::collections::HashMap<String, mensagem_ui::EstadoEnvio>,
    /// A IDE da sala selecionada (id da sala, vista).
    ide: Option<(String, Entity<crate::ide::Ide>)>,
    /// Fechando a janela com abas não salvas (e a opção de guardá-las desligada): os nomes, para a pergunta.
    pergunta_fechar: Option<Vec<String>>,
    /// Escala da tela (o avatar é desenhado já nela).
    escala_tela: f32,
    /// Esta vista (para os menus e campos chamarem de volta).
    eu: gpui::WeakEntity<Principal>,
    /// O menu de contexto aberto e o campo flutuante (renomear, projeto).
    menu: Option<crate::menu::Menu>,
    form: Option<menus::Form>,
    /// A caixa de clonar um repositório (`principal/clonar.rs`).
    clonar: Option<clonar::Clonar>,
    /// Os avisos no canto, o agendador dos sons e o título da janela.
    toasts: crate::avisos::Toasts,
    agendador: crate::avisos::Agendador,
    /// O limite das notificações do sistema e as que estão na tela (etiqueta → tipo), para tirar as que já não valem.
    limite_notificacoes: crate::notificacoes::Limite,
    notificadas: std::collections::HashMap<String, crate::notificacoes::Tipo>,
    titulo: String,
    /// As pastas que iriam para as salas fixas (os testes não têm núcleo).
    /// O cabeçalho de projeto com o mouse em cima (o "+" e o "⋯" dele aparecem).
    sala_com_mouse: Option<String>,
    #[cfg(test)]
    fixadas_no_teste: Vec<String>,
    /// Nos testes: as pastas de projeto que foram para a lixeira (Remover projeto com a pasta).
    #[cfg(test)]
    lixeira_no_teste: Vec<String>,
    /// As sessões pedidas nos testes (sem sessões de verdade): a sala e a IA.
    #[cfg(test)]
    sessoes_pedidas_no_teste: Vec<outras_ias_ui::PedidoDeSessao>,
    _subs: Vec<Subscription>,
}

/// Os ids dos agentes de uma sala da barra lateral e dos subprojetos dela.
fn agentes_da_arvore(s: &modelo::SalaArvore) -> Vec<String> {
    s.grupo.agentes.iter().map(|a| a.id.clone()).chain(s.filhos.iter().flat_map(agentes_da_arvore)).collect()
}

impl Principal {
    pub fn novo(escritorio: Entity<Escritorio>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let busca = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Agente, projeto, grupo ou conta")));
        let subs = vec![
            cx.observe(&escritorio, |_, _, cx| cx.notify()),
            cx.subscribe_in(&escritorio, window, |this: &mut Principal, _, ev: &crate::escritorio::AvisosNovos, window, cx| this.receber_avisos(&ev.0, window, cx)),
            cx.subscribe(&busca, |this: &mut Principal, input, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    this.consulta = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
        ];
        let interface = Self::ler_interface(&Self::arquivo_interface_padrao());
        let fraca = cx.entity().downgrade();
        let painel = lugares::criar_conversa(Lugar::Embaixo, escritorio.clone(), fraca.clone(), cx);
        painel.update(cx, |c, _| c.painel = interface.painel.clone());
        let solta = lugares::criar_conversa(Lugar::Janela, escritorio.clone(), fraca.clone(), cx);
        solta.update(cx, |c, _| c.solta = interface.caixa_terminal);
        // Ctrl+` (ou Ctrl+J) abre e fecha o painel de baixo, com o foco em qualquer lugar da janela (no editor, na árvore ou
        // no próprio terminal: a tecla não chega ao programa). No teclado ABNT2, a tecla à esquerda do 1 é a do apóstrofo.
        let janela = window.window_handle();
        let sub_teclas = cx.intercept_keystrokes(move |ev, window, cx| {
            use crate::atalhos::{bate, Acao};
            let k = &ev.keystroke;
            if window.window_handle() != janela {
                return;
            }
            // Ctrl+Shift+T (o do VS Code): reabre a última aba fechada do editor, de qualquer foco: a tecla não chega ao
            // programa
            if bate(cx, Acao::ReabrirAba, k) {
                let _ = fraca.update(cx, |p: &mut Principal, cx| p.reabrir_aba_fechada(cx));
                cx.stop_propagation();
                return;
            }
            // a caixa da conversa e a sessão nova, de qualquer foco (`principal/atalhos_conversa.rs`)
            if bate(cx, Acao::FocarCaixa, k) {
                let _ = fraca.update(cx, |p: &mut Principal, cx| p.focar_caixa_da_conversa(window, cx));
                cx.stop_propagation();
                return;
            }
            if bate(cx, Acao::NovaSessao, k) {
                let _ = fraca.update(cx, |p: &mut Principal, cx| p.nova_sessao_pelo_atalho(cx));
                cx.stop_propagation();
                return;
            }
            // Ctrl+` e Ctrl+J, os dois do VS Code (no ABNT2 a tecla do ` chega como ')
            if !bate(cx, Acao::AlternarPainel, k) {
                return;
            }
            let _ = fraca.update(cx, |p: &mut Principal, cx| p.alternar_painel(window, cx));
            cx.stop_propagation();
        });
        let Interface { recolhidas, soltas, dentro, secoes_fechadas, feed_aberto, terminal_separado, ordem_salas, ordem_projetos, .. } = interface.clone();
        let vol_inicial = crate::preferencias::Preferencias::global(cx).volume as f32;
        let volume = cx.new(|_| gpui_kit::component::slider::SliderState::new().min(0.).max(100.).step(5.).default_value(vol_inicial));
        let sub_volume = cx.subscribe(&volume, |_, _, ev: &gpui_kit::component::slider::SliderEvent, cx| {
            if let gpui_kit::component::slider::SliderEvent::Change(v) = ev {
                let n = v.start().round().clamp(0., 100.) as u8;
                crate::preferencias::Preferencias::mudar(cx, |p| p.volume = n);
            }
        });
        let cmd_inicial = crate::preferencias::Preferencias::global(cx).editor_comando.clone();
        let comando_editor = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Comando do editor, ex.: subl -n")).default_value(cmd_inicial));
        let sub_editor = cx.subscribe(&comando_editor, |_, campo, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                let v = campo.read(cx).value().to_string();
                crate::preferencias::Preferencias::mudar(cx, |p| p.editor_comando = v);
            }
        });
        let (campos_outras_ias, subs_outras_ias) = crate::outras_ias::Campos::novo(window, cx);
        let config_busca = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Pesquisar configurações")));
        let sub_config_busca = cx.subscribe(&config_busca, |_, _, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        });
        // fechar a janela: o texto não salvo da IDE fica guardado (ou, com a opção desligada, ela pergunta antes)
        {
            let f = cx.entity().downgrade();
            window.on_window_should_close(cx, move |_, cx| f.update(cx, |p: &mut Principal, cx| p.pode_fechar(cx)).unwrap_or(true));
        }
        // caminhos clicados na conversa e nos terminais abrem na IDE (a da sala onde o caminho fica)
        {
            let f = cx.entity().downgrade();
            cx.set_global(crate::links_ui::AbrirNaIde(std::rc::Rc::new(move |abs, pos, cx| f.update(cx, |p: &mut Principal, cx| p.abrir_na_ide(&abs, pos, cx)).unwrap_or(false))));
        }
        // e as edições da conversa abrem o diff do arquivo
        {
            let f = cx.entity().downgrade();
            cx.set_global(crate::links_ui::AbrirDiffNaIde(std::rc::Rc::new(move |abs, pos, cx| f.update(cx, |p: &mut Principal, cx| p.abrir_diff_na_ide(&abs, pos, cx)).unwrap_or(false))));
        }
        // "Corrigir com o Claude" e "Resolver conflitos com o Claude" da IDE vão para a conversa nativa da pasta
        {
            let f = cx.entity().downgrade();
            cx.set_global(crate::pedir_ao_claude::PedirAoClaude(std::rc::Rc::new(move |pedido, cx| {
                f.update(cx, |p: &mut Principal, cx| p.pedir_ao_claude(pedido, cx)).unwrap_or_else(|_| Err(String::new()))
            })));
        }
        // desenvolvimento: abre a conversa de um agente ao iniciar (para as fotos de comparação)
        let abrir = std::env::var("ESCRITORIO_RS_ABRIR").ok();
        let mut p = Principal {
            escritorio,
            busca,
            consulta: String::new(),
            recolhidas,
            subs_escolhidos: std::collections::HashMap::new(),
            soltas,
            dentro,
            raizes_git: Default::default(),
            vazios: crate::vazios::ler(&Self::arquivo_interface_padrao().with_file_name(crate::vazios::ARQUIVO)),
            secoes_fechadas,
            ordem_salas,
            ordem_projetos,
            selecionado: None,
            lateral_aberta: true,
            avatares: Default::default(),
            painel,
            painel_aberto: false,
            solta,
            solta_aberta: false,
            terminal_separado,
            separada: None,
            extras: Vec::new(),
            caixa_salva: interface.caixa_terminal,
            altura_painel: interface.altura_painel.unwrap_or(crate::painel::ALTURA_PADRAO),
            pegada_painel: None,
            altura_central: 800.,
            painel_salvo: interface.painel.clone(),
            largura_lateral: interface.largura_lateral.unwrap_or(larguras::LATERAL_PADRAO),
            pegada_lateral: None,
            x_apertou_lateral: 0.,
            largura_janela: f32::from(window.viewport_size().width),
            largura_arvore: interface.largura_arvore,
            ordem_agentes: interface.ordem_agentes.clone(),
            maes_lateral: Default::default(),
            arquivo_interface: Self::arquivo_interface_padrao(),
            projeto_ativo: None,
            personagem: None,
            jogador_visto: None,
            animacao_jogador: None,
            meu_dia: None,
            todas_tarefas: None,
            tarefas_urgentes: 0,
            historico: None,
            historico_pasta: None,
            gaveta: None,
            estado_gaveta: Default::default(),
            gaveta_sala: None,
            erro_sala: None,
            ia_da_nova_sessao: None,
            externos_aberto: false,
            foco: cx.focus_handle(),
            ajuda_aberta: false,
            config_aberta: false,
            volume,
            comando_editor,
            campos_outras_ias,
            config_categoria: Default::default(),
            config_busca,
            editor_atalhos: cx.new(|cx| crate::atalhos::editor::EditorAtalhos::novo(window, cx)),
            idioma_campos: traducao::idioma(),
            feed_aberto,
            feed_rolagem: gpui::ScrollHandle::new(),
            lateral_rolagem: gpui::ScrollHandle::new(),
            linhas_lateral: Rc::default(),
            guardados_rolagem: gpui::ScrollHandle::new(),
            agentes_guardados: Default::default(),
            rolagem_no_arrasto: 0.,
            rolando_no_arrasto: false,
            feed_visto: std::cell::Cell::new(0),
            novo: None,
            caixa_msg: None,
            rascunhos: Default::default(),
            envios: Default::default(),
            ide: None,
            pergunta_fechar: None,
            escala_tela: window.scale_factor(),
            eu: cx.entity().downgrade(),
            menu: None,
            form: None,
            clonar: None,
            toasts: Default::default(),
            agendador: Default::default(),
            limite_notificacoes: Default::default(),
            notificadas: Default::default(),
            titulo: String::new(),
            sala_com_mouse: None,
            #[cfg(test)]
            fixadas_no_teste: Vec::new(),
            #[cfg(test)]
            lixeira_no_teste: Vec::new(),
            #[cfg(test)]
            sessoes_pedidas_no_teste: Vec::new(),
            _subs: { let mut subs = subs; subs.push(sub_volume); subs.push(sub_editor); subs.push(sub_config_busca); subs.push(sub_teclas); subs.extend(subs_outras_ias); subs },
        };
        p.vigiar_tarefas(cx);
        p.ligar_notificacoes(window, cx);
        // a bandeja, o clique numa notificação e um segundo Office aberto pelo menu trazem esta janela; fechada (o app
        // continua na bandeja), a próxima volta como esta estava
        crate::janela_principal::registrar(window.window_handle(), cx.entity().downgrade(), cx);
        Self::lembrar_ao_fechar(cx);
        p.voltar_como_estava(cx);
        // desenvolvimento: uma sessão nova ao iniciar, só na primeira janela (a reaberta pela bandeja não abre outra)
        static NOVA_FEITA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let nova = std::env::var("ESCRITORIO_RS_NOVA").ok().filter(|_| !NOVA_FEITA.swap(true, std::sync::atomic::Ordering::Relaxed));
        if let Some(sala) = nova {
            let fraca = cx.entity().downgrade();
            cx.spawn(async move |_, cx| {
                // espera o núcleo achar a sala (com a conta dela), até 15 s
                for _ in 0..30 {
                    cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                    let achou = fraca.update(cx, |p: &mut Principal, cx| p.escritorio.read(cx).snapshot.rooms.iter().any(|r| r.id == sala || r.path == sala)).unwrap_or(false);
                    if achou {
                        break;
                    }
                }
                let _ = fraca.update(cx, |p: &mut Principal, cx| p.sessao_na_sala(sala, false, cx));
            })
            .detach();
        }
        if let Some(id) = abrir {
            p.selecionado = Some(id);
            p.abrir_ide_do_selecionado(cx);
            if std::env::var_os("ESCRITORIO_RS_GAVETA").is_some() {
                p.gaveta = p.selecionado.clone();
            } else if std::env::var_os("ESCRITORIO_RS_ARQUIVO").is_none() {
                p.abrir_conversa(cx);
            }
        }
        p
    }

    // ------------------------------------------------------------------ barra de cima

    fn topo(&self, snap: &OfficeSnapshot, agora: i64, largura: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx).clone();
        let c = modelo::contadores(snap, agora);
        // como no app original: até 1380 px somem "salas" e "subagentes"; até 900 px, "agentes"
        let (mostra_salas, mostra_agentes) = (largura > 1380., largura > 900.);
        let contador = |valor: usize, rotulo: &str, cor_valor: Hsla, cor_rotulo: Hsla| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(7.))
                .py(px(3.))
                .rounded(px(6.))
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(cor_valor).child(valor.to_string()))
                .child(div().text_size(px(12.5)).text_color(cor_rotulo).child(rotulo.to_string()))
        };
        let botao = |id: &'static str, nome: &str, ativo: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .when(ativo, |d| d.bg(t.selecionado))
                .hover(|d| d.bg(t.hover))
                .child(icone(nome).size(px(16.)).text_color(if ativo { t.texto } else { t.fraco }))
        };
        let esperando = c.esperando;
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(ALTURA_TOPO))
            .px(px(6.))
            .bg(t.titulo)
            .border_b_1()
            .border_color(t.linha)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(botao("lateral", "panel-left", self.lateral_aberta).tooltip(crate::dica::dica(crate::atalhos::com_tecla(cx, tr!("Painel lateral"), crate::atalhos::Acao::AlternarLateral))).on_click(cx.listener(|this, _, _, cx| {
                        this.lateral_aberta = !this.lateral_aberta;
                        cx.notify();
                    })))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .pr(px(2.))
                            .child(img(crate::marca::imagem()).size(px(22.)))
                            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child("Office")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .ml(px(14.))
                    .when(mostra_agentes, |d| d.child(contador(c.agentes, if c.agentes == 1 { tr!("agente") } else { tr!("agentes") }, t.texto, t.apagado)))
                    .child(contador(c.trabalhando, tr!("trabalhando"), t.texto, t.apagado))
                    .when(mostra_salas, |d| d.child(contador(c.subagentes, if c.subagentes == 1 { tr!("subagente") } else { tr!("subagentes") }, t.texto, t.apagado)))
                    .when(c.shells > 0, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .px(px(7.))
                                .py(px(3.))
                                .child(icone("hourglass").size(px(14.)).text_color(t.st_shell))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(4.))
                                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(t.st_shell).child(c.shells.to_string()))
                                        .child(div().text_size(px(12.5)).text_color(t.st_shell).child(if c.shells == 1 { "shell" } else { "shells" })),
                                ),
                        )
                    })
                    .child({
                        let ativo = esperando > 0;
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .px(px(7.))
                            .py(px(3.))
                            .rounded(px(6.))
                            // como os outros contadores (o número e a palavra), na cor de quem espera você
                            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(if ativo { t.st_esperando } else { t.fraco }).child(esperando.to_string()))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(if ativo { t.st_esperando } else { t.apagado })
                                    .child(if esperando == 1 { tr!("precisa de você") } else { tr!("precisam de você") }),
                            )
                    }),
            )
            .child(div().flex_1())
            .children(self.cartoes_de_uso(&snap.accounts, largura, &t, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        botao("tarefas", "list-checks", self.todas_tarefas.is_some())
                            .relative()
                            .tooltip(crate::dica::dica(tr!("Tarefas de todos os projetos")))
                            .on_click(cx.listener(|this, _, _, cx| this.alternar_todas_tarefas(cx)))
                            .when(self.tarefas_urgentes > 0, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(1.))
                                        .right(px(0.))
                                        .min_w(px(14.))
                                        .h(px(14.))
                                        .px(px(3.))
                                        .rounded(px(7.))
                                        .bg(t.erro)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.elevado)
                                        .child(self.tarefas_urgentes.to_string()),
                                )
                            }),
                    )
                    .child(botao("estatisticas", "chart-column", self.meu_dia.is_some()).tooltip(crate::dica::dica(crate::atalhos::com_tecla(cx, tr!("Meu dia: para onde foi o tempo"), crate::atalhos::Acao::MeuDia))).on_click(cx.listener(|this, _, _, cx| this.alternar_meu_dia(cx))))
                    .child(botao("historico", "rotate-ccw-clock", self.historico.is_some()).tooltip(crate::dica::dica(tr!("Histórico de sessões"))).on_click(cx.listener(|this, _, window, cx| this.alternar_historico(window, cx))))
                    .children(self.botao_externos(snap, &t, cx))
                    .child(botao("novo-agente", "user-plus", self.novo.is_some()).tooltip(crate::dica::dica(tr!("Novo agente: começa uma sessão do Claude Code"))).on_click(cx.listener(|this, _, _, cx| {
                        this.novo = if this.novo.is_some() { None } else { Some(crate::novo_agente::NovoAgente::novo()) };
                        this.externos_aberto = false;
                        cx.notify();
                    })))
                    .child(botao("feed", "panel-bottom", self.feed_aberto).tooltip(crate::dica::dica(crate::atalhos::com_tecla(cx, tr!("Feed de atividade"), crate::atalhos::Acao::AlternarFeed))).on_click(cx.listener(|this, _, _, cx| this.alternar_feed(cx))))
                    .child(botao("configuracoes", "settings", self.config_aberta).tooltip(crate::dica::dica(tr!("Configurações"))).on_click(cx.listener(|this, _, window, cx| {
                        this.config_aberta = !this.config_aberta;
                        if this.config_aberta {
                            // abre com a busca vazia e o cursor nela, como no VS Code
                            this.config_busca.update(cx, |c, cx| {
                                c.set_value("", window, cx);
                                c.focus(window, cx);
                            });
                        }
                        cx.notify();
                    })))
                    .child(botao("ajuda", "circle-question-mark", self.ajuda_aberta).tooltip(crate::dica::dica(crate::atalhos::com_tecla(cx, tr!("Ajuda"), crate::atalhos::Acao::Ajuda))).on_click(cx.listener(|this, _, _, cx| {
                        this.ajuda_aberta = !this.ajuda_aberta;
                        cx.notify();
                    }))),
            )
    }

    /// O ícone das sessões abertas fora do Escritório (com o número das que pedem resposta).
    fn botao_externos(&self, snap: &OfficeSnapshot, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        snap.meta.externos_mostrar_todas?;
        let n = snap.externos.iter().filter(|e| !e.ignorada).count();
        if snap.externos.is_empty() && !self.externos_aberto {
            return None;
        }
        let espera = snap.externos.iter().any(|e| !e.ignorada && e.status == AgentStatus::Waiting);
        let cor = if espera { t.st_esperando } else if n > 0 { t.destaque } else { t.fraco };
        Some(
            div()
                .id("externos")
                .relative()
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .when(self.externos_aberto, |d| d.bg(t.selecionado))
                .hover(|d| d.bg(t.hover))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.externos_aberto = !this.externos_aberto;
                    cx.notify();
                }))
                .child(icone("import").size(px(16.)).text_color(cor))
                .when(n > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(1.))
                            .right_0()
                            .min_w(px(14.))
                            .h(px(14.))
                            .px(px(3.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .bg(cor)
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.elevado)
                            .child(n.to_string()),
                    )
                })
                .into_any_element(),
        )
    }

    /// A lista das sessões de fora: importar, não importar, importar todas, mostrar sempre.
    fn popover_externos(&self, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> AnyElement {
        let t = Tema::global(cx).clone();
        let mut lista: Vec<&nucleo::tipos::ExternoInfo> = snap.externos.iter().collect();
        lista.sort_by(|a, b| a.ignorada.cmp(&b.ignorada).then(b.started_at.cmp(&a.started_at)));
        let pendentes = lista.iter().filter(|e| !e.ignorada).count();
        let mostrar_todas = snap.meta.externos_mostrar_todas.unwrap_or(false);
        let botao = |id: String, rotulo: &'static str, destaque: bool| {
            div()
                .id(SharedString::from(id))
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(if destaque { t.selecionado } else { t.el_fundo })
                .hover(|d| d.bg(t.el_hover))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.texto)
                .child(rotulo)
        };
        let itens: Vec<AnyElement> = lista
            .iter()
            .map(|e| {
                let estado = match e.status {
                    AgentStatus::Working => tr!("trabalhando"),
                    AgentStatus::Waiting => tr!("precisa de você"),
                    AgentStatus::Shell => tr!("esperando o shell"),
                    AgentStatus::Offline => tr!("parado"),
                    _ => tr!("pronto"),
                };
                let desde = if agora - e.status_since >= 60_000 { format!(" · {}", modelo::format_duration(agora - e.status_since)) } else { String::new() };
                let atividade = e.activity.as_ref().map(|a| format!(" · {a}")).unwrap_or_default();
                let (id1, id2) = (e.id.clone(), e.id.clone());
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(8.))
                    .rounded(px(6.))
                    .hover(|d| d.bg(t.hover))
                    .when(e.ignorada, |d| d.opacity(0.6))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(e.name.clone()))
                            .child(div().truncate().text_size(px(12.)).text_color(t.apagado).child(e.room_name.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(if e.status == AgentStatus::Waiting { t.st_esperando } else { t.apagado })
                                    .child(format!("{estado}{desde}{atividade}")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(6.))
                            .child(botao(format!("imp:{}", e.id), tr!("Importar"), true).on_click(cx.listener(move |this, _, _, cx| {
                                let id = id1.clone();
                                this.escritorio.read(cx).no_nucleo(move |n| {
                                    let _ = n.importar_externo(&id);
                                });
                            })))
                            .when(!e.ignorada, |d| {
                                d.child(botao(format!("ign:{}", e.id), tr!("Não importar"), false).on_click(cx.listener(move |this, _, _, cx| {
                                    let id = id2.clone();
                                    this.escritorio.read(cx).no_nucleo(move |n| {
                                        let _ = n.ignorar_externo(&id);
                                    });
                                })))
                            }),
                    )
                    .into_any_element()
            })
            .collect();
        let ids: Vec<String> = lista.iter().filter(|e| !e.ignorada).map(|e| e.id.clone()).collect();
        div()
            .id("externos-pop")
            .absolute()
            .top(px(ALTURA_TOPO + 6.))
            .right(px(6.))
            .w(px(460.))
            .max_h(px(560.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(t.linha_forte)
            .bg(t.elevado)
            .shadow_lg()
            .text_size(px(13.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(px(14.))
                    .pt(px(12.))
                    .pb(px(8.))
                    .child(div().font_weight(FontWeight::BOLD).child(tr!("Sessões abertas fora do Office")))
                    .child(div().text_size(px(12.)).text_color(t.apagado).child(tr!("Importar para a barra lateral? Elas aparecem lá como as abertas aqui."))),
            )
            .child(div().flex().flex_col().px(px(6.)).children(itens))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(t.linha)
                    .when(pendentes >= 2, |d| {
                        d.child(botao("imp-todas".into(), tr!("Importar todas"), false).on_click(cx.listener(move |this, _, _, cx| {
                            let ids = ids.clone();
                            this.escritorio.read(cx).no_nucleo(move |n| {
                                for id in ids {
                                    let _ = n.importar_externo(&id);
                                }
                            });
                        })))
                    })
                    .child(
                        div()
                            .id("mostrar-todas")
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .text_size(px(12.5))
                            .text_color(t.apagado)
                            .hover(|d| d.text_color(t.texto))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.escritorio.read(cx).no_nucleo(move |n| n.configurar_externos(!mostrar_todas));
                            }))
                            .child(
                                div()
                                    .size(px(14.))
                                    .rounded(px(3.))
                                    .border_1()
                                    .border_color(t.linha_forte)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(mostrar_todas, |d| d.bg(t.destaque).child(icone("check").size(px(11.)).text_color(t.elevado))),
                            )
                            .child(tr!("Mostrar sempre (sem perguntar)")),
                    ),
            )
            .into_any_element()
    }

    // ------------------------------------------------------------------ barra lateral

    fn lateral(&self, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> impl IntoElement {
        // as linhas se medem de novo neste quadro (as que sumiram, de sala recolhida ou fechada, saem)
        self.linhas_lateral.borrow_mut().clear();
        let t = Tema::global(cx).clone();
        let filtro = modelo::Filtro { consulta: self.consulta.clone(), ..Default::default() };
        // os subprojetos (as salas com a pasta dentro da de outra) ficam dentro dela; os projetos vazios em cima
        let mut itens = self.itens_da_lateral(snap, &filtro);
        *self.maes_lateral.borrow_mut() = std::rc::Rc::new(crate::ordem_lateral::maes(&itens));
        // os Guardados saem da lista: ficam fixos embaixo (`painel_guardados`)
        let guardados = itens
            .iter()
            .position(|i| matches!(i, crate::vazios::ItemLateral::Vazio(v) if v.id == crate::vazios::GUARDADOS))
            .map(|i| itens.remove(i))
            .and_then(|i| if let crate::vazios::ItemLateral::Vazio(v) = i { Some(v) } else { None });
        *self.agentes_guardados.borrow_mut() = guardados.as_ref().map(|v| v.filhos.iter().flat_map(agentes_da_arvore).collect()).unwrap_or_default();
        let salas: Vec<AnyElement> = itens.iter().map(|i| self.item_da_lateral(i, snap, agora, cx)).collect();
        let guardados = guardados.map(|v| self.painel_guardados(&v, snap, agora, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .relative()
            .debug_selector(|| "lateral".into())
            .w(px(self.lateral_px()))
            .h_full()
            .border_r_1()
            .border_color(t.linha)
            .child(
                // busca
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(36.))
                    .pl(px(12.))
                    .pr(px(8.))
                    .gap(px(8.))
                    .child(icone("search").size(px(14.)).text_color(t.apagado))
                    .child(
                        div().flex_1().min_w_0().text_size(px(13.)).child(Input::new(&self.busca).appearance(false).bordered(false).with_size(Size::Size(px(13. / 0.875)))),
                    )
                    // o "+": Adicionar projeto… (uma pasta qualquer vira sala fixa, que fica mesmo sem sessão) e Adicionar
                    // projeto vazio… (só o nome, para juntar projetos)
                    .child(
                        div()
                            .id("adicionar-sala")
                            .debug_selector(|| "adicionar-sala".into())
                            .flex_none()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .hover(|d| d.bg(t.el_hover))
                            .on_click(cx.listener(|this, e: &gpui::ClickEvent, _, cx| {
                                let p = e.position();
                                this.menu_da_lateral(f32::from(p.x) - 10., f32::from(p.y) + 12., cx);
                            }))
                            .tooltip(crate::dica::dica(tr!("Adicionar projeto…")))
                            .child(icone("plus").size(px(14.)).text_color(t.apagado)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(5.))
                            .h(px(18.))
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(t.linha)
                            .font_family("Lilex")
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.apagado)
                            .child("/"),
                    ),
            )
            .child(div().relative().flex_1().min_h_0().child(
                div()
                    .id("lista-de-salas")
                    .debug_selector(|| "lista-de-salas".into())
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.lateral_rolagem)
                    // arrastando perto da borda de cima ou de baixo, a lista rola sozinha (para alcançar a sala fora da vista)
                    .on_drag_move::<ArrastoAgente>(cx.listener(|this, e: &gpui::DragMoveEvent<ArrastoAgente>, _, cx| this.rolar_no_arrasto(e.event.position, e.bounds, cx)))
                    .on_drag_move::<vazios::ArrastoSala>(cx.listener(|this, e: &gpui::DragMoveEvent<vazios::ArrastoSala>, _, cx| this.rolar_no_arrasto(e.event.position, e.bounds, cx)))
                    .on_drag_move::<ArrastoProjeto>(cx.listener(|this, e: &gpui::DragMoveEvent<ArrastoProjeto>, _, cx| this.rolar_no_arrasto(e.event.position, e.bounds, cx)))
                    .pt(px(6.))
                    .px(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_h_full()
                            .child(div().flex().flex_col().gap(px(6.)).children(salas))
                            // o espaço vazio embaixo das salas: o botão direito oferece Adicionar projeto…; soltar um
                            // projeto arrastado aqui o tira do projeto vazio
                            .child(
                                div()
                                    .id("lateral-vazio")
                                    .debug_selector(|| "lateral-vazio".into())
                                    .flex_1()
                                    .min_h(px(36.))
                                    .rounded(px(6.))
                                    .drag_over::<vazios::ArrastoSala>(move |s, _, _, _| s.bg(t.selecionado))
                                    .on_drop(cx.listener(|this, a: &vazios::ArrastoSala, _, cx| this.mover_sala_para_vazio(a.id.clone(), None, cx)))
                                    .on_mouse_down(gpui::MouseButton::Right, cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                                        this.menu_da_lateral(f32::from(e.position.x), f32::from(e.position.y), cx);
                                    })),
                            ),
                    ),
            )
            // a barra de rolagem à vista (aparece com o mouse em cima ou rolando), que também se arrasta
            .child(div().absolute().inset_0().child(
                gpui_kit::component::scroll::Scrollbar::vertical(&self.lateral_rolagem)
                    .id("lista-de-salas-barra")
                    .mode(gpui_kit::component::scroll::ScrollbarMode::Hover)
                    .viewport_from_layout(),
            )))
            .children(guardados)
            // a borda direita puxa a largura (guardada ao soltar)
            .child(self.alca_lateral(&t, cx))
    }

    /// Rola a lista de salas o mínimo para o agente ficar à vista (com folga), pelo lugar dele no último quadro.
    fn revelar_na_lateral(&self, id: &str) {
        let Some(linha) = self.linhas_lateral.borrow().get(id).copied() else { return };
        // o agente nos Guardados rola a lista deles
        let r = if self.agentes_guardados.borrow().contains(id) { &self.guardados_rolagem } else { &self.lateral_rolagem };
        let lista = r.bounds();
        // em cima, a folga deixa à vista o nome da sala do primeiro agente dela
        let (topo, fundo) = (f32::from(lista.top()) + 44., f32::from(lista.bottom()) - 12.);
        let delta = if f32::from(linha.top()) < topo {
            topo - f32::from(linha.top())
        } else if f32::from(linha.bottom()) > fundo {
            fundo - f32::from(linha.bottom())
        } else {
            return;
        };
        let mut o = r.offset();
        let max = f32::from(r.max_offset().y);
        o.y = px((f32::from(o.y) + delta).clamp(-max, 0.));
        r.set_offset(o);
    }

    /// O mouse arrastando algo na lista de salas: perto da borda de cima ou de baixo (na faixa de 48 px), a lista rola
    /// sozinha, mais rápido quanto mais perto; fora da faixa (ou fora da lista), para. A rolagem segue a cada quadro
    /// enquanto o arrasto dura, mesmo com o mouse parado.
    fn rolar_no_arrasto(&mut self, mouse: gpui::Point<gpui::Pixels>, lista: gpui::Bounds<gpui::Pixels>, cx: &mut Context<Self>) {
        const FAIXA: f32 = 48.;
        const MAXIMA: f32 = 14.;
        let (x, y) = (f32::from(mouse.x), f32::from(mouse.y));
        let (topo, fundo) = (f32::from(lista.top()), f32::from(lista.bottom()));
        let dentro = x >= f32::from(lista.left()) && x <= f32::from(lista.right()) && y >= topo - FAIXA && y <= fundo + FAIXA;
        self.rolagem_no_arrasto = if !dentro {
            0.
        } else if y < topo + FAIXA {
            -MAXIMA * ((topo + FAIXA - y) / FAIXA).min(1.)
        } else if y > fundo - FAIXA {
            MAXIMA * ((y - (fundo - FAIXA)) / FAIXA).min(1.)
        } else {
            0.
        };
        if self.rolagem_no_arrasto == 0. || self.rolando_no_arrasto {
            return;
        }
        self.rolando_no_arrasto = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let seguir = this
                    .update(cx, |p: &mut Principal, cx| {
                        if p.rolagem_no_arrasto == 0. || !cx.has_active_drag() {
                            p.rolando_no_arrasto = false;
                            return false;
                        }
                        let r = &p.lateral_rolagem;
                        let mut o = r.offset();
                        let max = f32::from(r.max_offset().y);
                        o.y = px((f32::from(o.y) - p.rolagem_no_arrasto).clamp(-max, 0.));
                        r.set_offset(o);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !seguir {
                    break;
                }
            }
        })
        .detach();
    }

    /// A pasta pessoal (não abriga subprojetos).
    fn casa(snap: &OfficeSnapshot) -> Option<String> {
        snap.meta.casa.clone().or_else(|| Some(nucleo::caminhos::casa()))
    }

    /// As salas que ficam no primeiro nível da barra lateral mesmo com a pasta dentro da de outra: as separadas à mão
    /// e as que não são do mesmo repositório git da de cima, menos as postas dentro à mão
    /// ([`modelo::soltas_pela_pasta`]).
    pub(crate) fn soltas_pela_pasta(&self, snap: &OfficeSnapshot) -> HashSet<String> {
        let casa = Self::casa(snap);
        let raiz = |p: &str| -> Option<String> {
            if let Some(r) = self.raizes_git.borrow().get(p) {
                return r.clone();
            }
            let r = modelo::raiz_do_repositorio(p, casa.as_deref());
            self.raizes_git.borrow_mut().insert(p.to_string(), r.clone());
            r
        };
        modelo::soltas_pela_pasta(snap, casa.as_deref(), &self.soltas, &self.dentro, raiz)
    }

    /// Uma sala na barra lateral e, embaixo das conversas dela, os subprojetos (um degrau para dentro).
    fn sala(&self, s: &modelo::SalaArvore, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> AnyElement {
        let g: &GrupoSala = &s.grupo;
        let t = Tema::global(cx).clone();
        let id = g.sala.id.clone();
        let recolhida = self.recolhidas.contains(&id);
        let cor = cor_da_sala(g.sala.seed);
        // recolhida, a contagem e o ponto de espera contam os subprojetos também
        let presentes = if recolhida { s.presentes_com_filhos() } else { g.agentes.iter().filter(|a| a.status != AgentStatus::Offline).count() };
        let esperando = recolhida && s.alguem_esperando();
        // ninguém ligado (contando os subprojetos): o nome apagado, como as conversas paradas
        let adormecida = s.presentes_com_filhos() == 0;
        let filtrando = !self.consulta.trim().is_empty();
        let com_projetos = !g.sala.projects.is_empty();
        let projetos = self.projetos_em_ordem(&g.sala);
        let ordem_proj: Rc<Vec<String>> = Rc::new(projetos.iter().map(|p| p.id.clone()).collect());
        let mut corpo: Vec<AnyElement> = Vec::new();
        if !recolhida {
            for secao in modelo::secoes_da_sala(&projetos, &g.nos, filtrando) {
                let mut itens: Vec<AnyElement> = Vec::new();
                let chave = format!("{}\n{}", id, secao.projeto.map(|p| p.id.as_str()).unwrap_or(""));
                let fechada = com_projetos && self.secoes_fechadas.contains(&chave);
                // "Sem grupo" vazio não aparece; sem projetos na sala, a seção não tem cabeçalho
                if com_projetos && !(secao.projeto.is_none() && secao.nos.is_empty()) {
                    let nome = secao.projeto.map(|p| p.name.clone()).unwrap_or_else(|| tr!("Sem grupo").into());
                    let pasta = secao.projeto.and_then(|p| p.folder.clone()).map(|f| format!("{f}/")).unwrap_or_default();
                    let n = secao.nos.len();
                    let sem = secao.projeto.is_none();
                    let (ch, ch2) = (chave.clone(), chave.clone());
                    let grupo = SharedString::from(format!("proj:{chave}"));
                    let projeto = secao.projeto.cloned();
                    let ativo = projeto.as_ref().is_some_and(|p| self.projeto_ativo.as_ref() == Some(&(id.clone(), p.id.clone())) && self.gaveta_sala.as_deref() == Some(id.as_str()));
                    let (sala_n, sala_m) = (id.clone(), id.clone());
                    let (proj_n, proj_m) = (projeto.clone(), projeto.clone());
                    let botao = |bid: String, nome_icone: &'static str| {
                        div()
                            .id(SharedString::from(bid))
                            .flex_none()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .opacity(0.)
                            .group_hover(grupo.clone(), |s| s.opacity(1.))
                            .hover(|d| d.bg(t.el_hover))
                            .child(icone(nome_icone).size(px(14.)).text_color(t.apagado))
                    };
                    itens.push(
                        div()
                            .id(SharedString::from(format!("projh:{chave}")))
                            .group(grupo.clone())
                            .flex()
                            .items_center()
                            .h(px(26.))
                            .px(px(4.))
                            .rounded(px(6.))
                            .when(ativo, |d| d.bg(t.selecionado))
                            .hover(|d| d.bg(t.hover))
                            // o projeto muda de lugar arrastando pelo cabeçalho (dentro da sala dele)
                            .when_some(projeto.clone(), |d, p| {
                                let arrasto = ArrastoProjeto { sala: id.clone(), id: p.id.clone() };
                                d.on_drag(arrasto, move |_, _, _, cx| cx.new(|_| FantasmaAgente { nome: p.name.clone() }))
                            })
                            .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                if let Some(p) = &proj_m {
                                    this.menu_do_projeto(&sala_m, &p.id, n, f32::from(e.position.x), f32::from(e.position.y), cx);
                                }
                            }))
                            .child(
                                div()
                                    .id(SharedString::from(format!("projseta:{chave}")))
                                    .flex_none()
                                    .size(px(20.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.secoes_fechadas.remove(&ch) {
                                            this.secoes_fechadas.insert(ch.clone());
                                        }
                                        this.gravar_interface();
                                        cx.notify();
                                    }))
                                    .child(icone(if fechada { "chevron-right" } else { "chevron-down" }).size(px(14.)).text_color(t.apagado)),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("projnome:{chave}")))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .px(px(2.))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    // clique: a IDE vai para a subpasta do projeto; duplo: recolhe
                                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                        if e.click_count() >= 2 {
                                            if !this.secoes_fechadas.remove(&ch2) {
                                                this.secoes_fechadas.insert(ch2.clone());
                                            }
                                            this.gravar_interface();
                                        } else {
                                            this.focar_projeto(&sala_n, proj_n.as_ref(), cx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(div().min_w_0().truncate().text_color(if sem { t.apagado } else { t.texto }).child(nome))
                                    .when(n > 0, |d| d.child(div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(n.to_string())))
                                    .when(!pasta.is_empty(), |d| {
                                        d.child(div().min_w_0().truncate().font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(11.)).text_color(t.apagado).opacity(0.75).child(pasta))
                                    }),
                            )
                            .when_some(projeto.clone(), |d, p| {
                                let (s1, p1, s2, p2) = (id.clone(), p.id.clone(), id.clone(), p.id.clone());
                                d.child(botao(format!("projnova:{chave}"), "plus").on_click(cx.listener(move |this, _, _, cx| this.nova_sessao_no_projeto(s1.clone(), Some(p1.clone()), cx))))
                                    .child(botao(format!("projmais:{chave}"), "ellipsis").on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                        let pos = e.position();
                                        this.menu_do_projeto(&s2, &p2, n, f32::from(pos.x) - 10., f32::from(pos.y) + 12., cx);
                                    })))
                            })
                            .into_any_element(),
                    );
                }
                if !fechada {
                    for no in secao.nos {
                        let linha = self.no(no, snap, agora, cx).into_any_element();
                        // as conversas do projeto ficam um degrau para dentro, alinhadas com o nome dele
                        itens.push(if com_projetos { div().pl(px(12.)).child(linha).into_any_element() } else { linha });
                    }
                }
                if !com_projetos {
                    corpo.extend(itens);
                    continue;
                }
                // a seção inteira (cabeçalho e conversas) recebe o que se solta nela: a conversa entra no projeto (de
                // outra sala, ela muda de sala, a pasta não); o projeto arrastado vai para o lugar deste
                let proj_id = secao.projeto.map(|p| p.id.clone());
                let (sala_c, proj_c, sala_r, proj_r, sala_o, proj_o, ordem_o) = (id.clone(), proj_id.clone(), id.clone(), proj_id.clone(), id.clone(), proj_id.clone(), ordem_proj.clone());
                corpo.push(
                    div()
                        .id(SharedString::from(format!("secao:{chave}")))
                        .flex()
                        .flex_col()
                        .rounded(px(6.))
                        .drag_over::<ArrastoAgente>(move |s, _, _, _| s.bg(com_alfa(cor, 0.12)))
                        .on_drop(cx.listener(move |this, a: &ArrastoAgente, _, cx| {
                            if a.sala == sala_c {
                                this.mover_para_projeto(a.id.clone(), proj_c.clone(), cx);
                            } else {
                                this.mover_para_sala(a.id.clone(), sala_c.clone(), proj_c.clone(), cx);
                            }
                        }))
                        .when(proj_id.is_some(), |d| {
                            d.drag_over::<ArrastoProjeto>(move |s, a, _, _| {
                                let Some(alvo) = proj_o.as_deref() else { return s };
                                linha_de_soltar(s, &ordem_o, &a.id, alvo, a.sala == sala_o, t.destaque)
                            })
                            .on_drop(cx.listener(move |this, a: &ArrastoProjeto, _, cx| {
                                if let Some(alvo) = &proj_r
                                    && a.sala == sala_r
                                {
                                    this.reordenar_projeto(&sala_r, &a.id, alvo, cx);
                                }
                            }))
                        })
                        .children(itens)
                        .into_any_element(),
                );
            }
        }
        // a sala sem nenhuma sessão nem projeto (a fixa, que fica mesmo vazia): o aviso apagado, que abre a sala
        if !recolhida && g.agentes.is_empty() && !com_projetos && s.filhos.is_empty() {
            let abrir = id.clone();
            corpo.push(
                div()
                    .id(SharedString::from(format!("sala-vazia:{id}")))
                    .debug_selector(|| format!("sala-vazia:{id}"))
                    .pl(px(24.))
                    .pr(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.apagado)
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.abrir_sala(&abrir, cx);
                        cx.notify();
                    }))
                    .child(tr!("Nenhuma sessão. Clique para abrir a IDE ou comece uma Nova sessão."))
                    .into_any_element(),
            );
        }
        let (alternar, alternar2) = (id.clone(), id.clone());
        let (menu_sala, novo_proj) = (id.clone(), id.clone());
        let (nova_conversa, menu_mais, sob_mouse) = (id.clone(), id.clone(), id.clone());
        let com_mouse = self.sala_com_mouse.as_deref() == Some(id.as_str());
        let (arrasto, nome_arrasto) = (vazios::ArrastoSala { id: id.clone() }, g.sala.name.clone());
        let maes = self.maes_lateral.borrow().clone();
        let grupo = SharedString::from(format!("sala-g:{id}"));
        let (sala_a, sala_b, sala_o, sala_r) = (id.clone(), id.clone(), id.clone(), id.clone());
        let ordem_o = Rc::new(self.salas_em_ordem(snap));
        div()
            .id(SharedString::from(format!("bloco-sala:{id}")))
            .flex()
            .flex_col()
            .rounded(px(8.))
            // uma conversa de outro projeto solta aqui passa a aparecer neste (a pasta dela não muda)
            .drag_over::<ArrastoAgente>(move |s, a, _, _| if a.sala != sala_a { s.bg(com_alfa(cor, 0.12)) } else { s })
            .on_drop(cx.listener(move |this, a: &ArrastoAgente, _, cx| {
                if a.sala != sala_b {
                    this.mover_para_sala(a.id.clone(), sala_b.clone(), None, cx);
                }
            }))
            // o projeto arrastado vai para o lugar deste (entre irmãos: os subprojetos do mesmo projeto, os do mesmo projeto
            // vazio ou os de fora deles)
            .drag_over::<vazios::ArrastoSala>(move |s, a, _, _| linha_de_soltar(s, &ordem_o, &a.id, &sala_o, maes.get(&a.id) == maes.get(&sala_o), t.destaque))
            .on_drop(cx.listener(move |this, a: &vazios::ArrastoSala, _, cx| this.reordenar_sala(&a.id, &sala_r, cx)))
            .child(
                div()
                    .id(SharedString::from(format!("sala:{id}")))
                    .debug_selector(|| format!("sala:{id}"))
                    .group(grupo.clone())
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .pl(px(24.))
                    .pr(px(8.))
                    .rounded(px(6.))
                    .hover(|d| d.bg(t.hover))
                    // arrastar o cabeçalho leva o projeto para dentro de um projeto vazio (`vazios.rs`) ou, solto noutro
                    // do mesmo nível, muda a ordem (o bloco da sala, acima)
                    .on_drag(arrasto, move |_, _, _, cx| cx.new(|_| FantasmaAgente { nome: nome_arrasto.clone() }))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        if ev.click_count() >= 2 {
                            this.alternar_sala(&alternar);
                        } else {
                            this.abrir_sala(&alternar, cx);
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                        this.menu_da_sala(&menu_sala, f32::from(e.position.x), f32::from(e.position.y), cx);
                    }))
                    .on_hover(cx.listener(move |this, sim: &bool, _, cx| {
                        let agora = sim.then(|| sob_mouse.clone());
                        if *sim || this.sala_com_mouse.as_deref() == Some(sob_mouse.as_str()) {
                            this.sala_com_mouse = agora;
                            cx.notify();
                        }
                    }))
                    // à direita do nome, aparecem com o mouse em cima do cabeçalho: "Novo grupo neste projeto", o "+" (Nova
                    // conversa: o Claude Code na pasta) e o "⋯" (o mesmo menu do botão direito)
                    .when(com_mouse, |d| d.child(
                        div()
                            .id(SharedString::from(format!("sala-mais:{id}")))
                            .debug_selector(|| format!("sala-mais:{id}"))
                            .absolute()
                            .top(px(4.))
                            .right(px(4.))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .hover(|d| d.bg(t.el_hover))
                            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let p = e.position();
                                this.menu_da_sala(&menu_mais, f32::from(p.x), f32::from(p.y) + 10., cx);
                            }))
                            .tooltip(crate::dica::dica(tr!("Mais ações do projeto")))
                            .child(icone("ellipsis").size(px(14.)).text_color(t.apagado)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("sala-nova-conversa:{id}")))
                            .debug_selector(|| format!("sala-nova-conversa:{id}"))
                            .absolute()
                            .top(px(4.))
                            .right(px(30.))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .hover(|d| d.bg(t.el_hover))
                            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.nova_conversa_na_sala(nova_conversa.clone(), cx);
                                cx.notify();
                            }))
                            .tooltip(crate::dica::dica(tr!("Nova conversa neste projeto")))
                            .child(icone("plus").size(px(14.)).text_color(t.apagado)),
                    ))
                    .child(
                        div()
                            .id(SharedString::from(format!("sala-novo-proj:{id}")))
                            .absolute()
                            .top(px(4.))
                            .right(px(56.))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .opacity(0.)
                            .group_hover(grupo.clone(), |s| s.opacity(1.))
                            .hover(|d| d.bg(t.el_hover))
                            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                                cx.stop_propagation();
                                let sala = this.escritorio.read(cx).snapshot.rooms.iter().find(|r| r.id == novo_proj).cloned();
                                if let Some(sala) = sala {
                                    let p = e.position();
                                    this.abrir_projeto(menus::ModoProjeto::Criar { sala, agente: None }, f32::from(p.x) - 120., f32::from(p.y) + 14., window, cx);
                                }
                            }))
                            .tooltip(crate::dica::dica(tr!("Novo grupo neste projeto")))
                            .child(icone("folder-plus").size(px(14.)).text_color(t.apagado)),
                    )
                    // o quadradinho da cor da sala; com o mouse em cima (ou recolhida), a setinha que recolhe no lugar dele
                    .when(!recolhida, |d| d.child(div().absolute().left(px(10.)).top(px(12.)).size(px(7.)).rounded(px(2.)).bg(cor).group_hover(grupo.clone(), |s| s.opacity(0.))))
                    .child(
                        div()
                            .id(SharedString::from(format!("sala-seta:{id}")))
                            .debug_selector(|| format!("sala-seta:{id}"))
                            .absolute()
                            .left(px(4.))
                            .top(px(6.))
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .when(!recolhida, |d| d.opacity(0.).group_hover(grupo.clone(), |s| s.opacity(1.)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.alternar_sala(&alternar2);
                                cx.notify();
                            }))
                            .child(icone(if recolhida { "chevron-right" } else { "chevron-down" }).size(px(14.)).text_color(if recolhida { cor } else { t.apagado })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .min_w_0()
                            .line_height(px(18.))
                            // buscando, o subprojeto mostra o caminho das salas-mães antes do nome
                            .when(!s.acima.is_empty(), |d| {
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("sala-caminho:{id}")))
                                        .debug_selector(|| format!("sala-caminho:{id}"))
                                        .flex_shrink(1.)
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(t.apagado)
                                        .child(format!("{} /", s.acima.join(" / "))),
                                )
                            })
                            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(if adormecida { t.apagado } else { t.texto }).truncate().child(g.sala.name.clone()))
                            // fixa: o alfinete discreto (fica mesmo sem sessão)
                            .when(g.sala.pinned, |d| d.child(div().id(SharedString::from(format!("sala-fixa:{id}"))).debug_selector(|| format!("sala-fixa:{id}")).flex_none().child(icone("pin").size(px(11.)).text_color(t.fraco))))
                            // (meio pixel abaixo: a letra menor que o nome fica com a base na mesma linha)
                            .child(div().mt(px(1.)).text_size(px(12.)).text_color(t.apagado).child(presentes.to_string()))
                            // recolhida com alguém esperando você dentro: o ponto piscando
                            .when(esperando, |d| {
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("sala-espera:{id}")))
                                        .debug_selector(|| format!("sala-espera:{id}"))
                                        .flex_none()
                                        // no meio das letras minúsculas, não no meio da caixa da linha (um pouco acima)
                                        .mt(px(2.))
                                        .size(px(6.))
                                        .rounded_full()
                                        .bg(t.st_esperando)
                                        .with_animation(SharedString::from(format!("espera-sala:{id}")), Animation::new(Duration::from_millis(1400)).repeat(), |d, delta| {
                                            let x = (delta * std::f32::consts::TAU).cos() * 0.5 + 0.5;
                                            d.opacity(0.35 + 0.65 * x)
                                        }),
                                )
                            }),
                    ),
            )
            .child(div().flex().flex_col().pb(px(2.)).children(corpo))
            // os subprojetos, um degrau para dentro (somem com a sala recolhida)
            .when(!recolhida && !s.filhos.is_empty(), |d| {
                let filhos: Vec<AnyElement> = s.filhos.iter().map(|f| self.sala(f, snap, agora, cx)).collect();
                d.child(div().debug_selector(|| format!("subprojetos:{id}")).flex().flex_col().gap(px(6.)).pl(px(14.)).children(filhos))
            })
            .into_any_element()
    }

    /// Os agentes (principais e subagentes) na ordem em que aparecem na barra lateral, sem os das salas recolhidas e dos
    /// projetos fechados: o caminho das setas.
    fn agentes_na_lateral(&self, snap: &OfficeSnapshot) -> Vec<String> {
        let filtro = modelo::Filtro { consulta: self.consulta.clone(), ..Default::default() };
        let filtrando = !self.consulta.trim().is_empty();
        fn sala(p: &Principal, s: &modelo::SalaArvore, filtrando: bool, ids: &mut Vec<String>) {
            let g = &s.grupo;
            if p.recolhidas.contains(&g.sala.id) {
                return;
            }
            let projetos = p.projetos_em_ordem(&g.sala);
            for secao in modelo::secoes_da_sala(&projetos, &g.nos, filtrando) {
                let chave = format!("{}\n{}", g.sala.id, secao.projeto.map(|p| p.id.as_str()).unwrap_or(""));
                if !projetos.is_empty() && p.secoes_fechadas.contains(&chave) {
                    continue;
                }
                for no in secao.nos {
                    ids.push(no.agente.id.clone());
                    ids.extend(no.subs.iter().map(|s| s.id.clone()));
                }
            }
            for f in &s.filhos {
                sala(p, f, filtrando, ids);
            }
        }
        let mut ids = Vec::new();
        for item in self.itens_da_lateral(snap, &filtro) {
            match &item {
                crate::vazios::ItemLateral::Sala(s) => sala(self, s, filtrando, &mut ids),
                crate::vazios::ItemLateral::Vazio(v) if !self.recolhidas.contains(&v.id) => {
                    for s in &v.filhos {
                        sala(self, s, filtrando, &mut ids);
                    }
                }
                crate::vazios::ItemLateral::Vazio(_) => {}
            }
        }
        ids
    }

    /// O snapshot com a vaga de cada sala trocada pela posição dela na ordem escolhida arrastando: a árvore da barra
    /// lateral (os projetos vazios, os subprojetos) põe os irmãos na ordem das vagas.
    pub(super) fn snap_na_ordem(&self, snap: &OfficeSnapshot) -> OfficeSnapshot {
        let ordem = self.salas_em_ordem(snap);
        let mut s = snap.clone();
        for r in &mut s.rooms {
            r.slot = ordem.iter().position(|x| *x == r.id).unwrap_or(usize::MAX) as _;
        }
        s
    }

    /// As salas na ordem da barra lateral: a escolhida arrastando e, depois, as outras na ordem de chegada.
    fn salas_em_ordem(&self, snap: &OfficeSnapshot) -> Vec<String> {
        let mut salas: Vec<&nucleo::tipos::RoomInfo> = snap.rooms.iter().collect();
        salas.sort_by_key(|r| (self.ordem_salas.iter().position(|x| *x == r.id).unwrap_or(usize::MAX), r.slot));
        salas.into_iter().map(|r| r.id.clone()).collect()
    }

    /// Os projetos da sala na ordem escolhida arrastando (os novos no fim, na ordem de criação).
    fn projetos_em_ordem(&self, sala: &nucleo::tipos::RoomInfo) -> Vec<nucleo::tipos::ProjectInfo> {
        let mut v = sala.projects.clone();
        if let Some(ordem) = self.ordem_projetos.get(&sala.id) {
            v.sort_by_key(|p| ordem.iter().position(|x| *x == p.id).unwrap_or(usize::MAX));
        }
        v
    }

    /// A sala `de` vai para o lugar de `para` (vinda de cima, fica depois dela; de baixo, antes).
    fn reordenar_sala(&mut self, de: &str, para: &str, cx: &mut Context<Self>) {
        // só entre irmãos: um subprojeto solto num projeto de outro nível não muda nada
        let maes = self.maes_lateral.borrow().clone();
        if maes.get(de) != maes.get(para) {
            return;
        }
        let snap = self.escritorio.read(cx).snapshot.clone();
        if let Some(ordem) = mover_na_lista(self.salas_em_ordem(&snap), de, para) {
            self.ordem_salas = ordem;
            self.gravar_interface();
            cx.notify();
        }
    }

    /// O projeto `de` vai para o lugar de `para`, dentro da sala.
    fn reordenar_projeto(&mut self, sala: &str, de: &str, para: &str, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some(r) = snap.rooms.iter().find(|r| r.id == sala) else { return };
        let atual: Vec<String> = self.projetos_em_ordem(r).into_iter().map(|p| p.id).collect();
        if let Some(ordem) = mover_na_lista(atual, de, para) {
            self.ordem_projetos.insert(sala.to_string(), ordem);
            self.gravar_interface();
            cx.notify();
        }
    }

    /// Os subagentes de um agente aparecem? Buscando, sempre; com um clique na legenda, como a pessoa deixou; sem isso,
    /// só se algum está trabalhando, precisa de você ou está selecionado (os entregues ficam recolhidos).
    fn subs_abertos(&self, no: &No) -> bool {
        if !self.consulta.trim().is_empty() {
            return true;
        }
        if let Some(&v) = self.subs_escolhidos.get(&no.agente.id) {
            return v;
        }
        no.subs.iter().any(|s| matches!(s.status, AgentStatus::Working | AgentStatus::Shell | AgentStatus::Waiting) || self.selecionado.as_deref() == Some(s.id.as_str()))
    }

    fn alternar_sala(&mut self, id: &str) {
        if !self.recolhidas.remove(id) {
            self.recolhidas.insert(id.to_string());
        }
        self.gravar_interface();
    }

    /// Salas recolhidas e projetos fechados ficam guardados (`<dados>/interface.json`), como no app original.
    fn gravar_interface(&self) {
        let mut salas: Vec<&String> = self.recolhidas.iter().collect();
        salas.sort();
        let mut secoes: Vec<&String> = self.secoes_fechadas.iter().collect();
        secoes.sort();
        let mut soltas: Vec<&String> = self.soltas.iter().collect();
        soltas.sort();
        let mut dentro: Vec<&String> = self.dentro.iter().collect();
        dentro.sort();
        let v = serde_json::json!({
            "salasRecolhidas": salas,
            "salasSoltas": soltas,
            "salasDentro": dentro,
            "secoesFechadas": secoes,
            "feedAberto": self.feed_aberto,
            "terminalSeparado": self.terminal_separado,
            "caixaTerminal": self.caixa_salva,
            "ordemDasSalas": self.ordem_salas,
            "ordemDosProjetos": self.ordem_projetos,
            "alturaPainel": self.altura_painel,
            "painel": self.painel_salvo,
            "larguraLateral": self.largura_lateral,
            "larguraArvore": self.largura_arvore,
            "ordemAgentes": self.ordem_agentes,
        });
        let arq = &self.arquivo_interface;
        if let Some(d) = arq.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = arq.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(&v).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, arq);
        }
    }

    #[cfg(not(test))]
    fn arquivo_interface_padrao() -> std::path::PathBuf {
        nucleo::Config::padrao().dados.join("interface.json")
    }

    /// Nos testes, cada janela com o seu arquivo numa pasta temporária: os testes rodam juntos e um não pode ler o que
    /// o outro gravou (nem os dados de verdade, se faltar o `XDG_DATA_HOME`).
    #[cfg(test)]
    fn arquivo_interface_padrao() -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("escritorio-teste-{}-{n}", std::process::id())).join("interface.json")
    }

    fn ler_interface(arq: &std::path::Path) -> Interface {
        let v: serde_json::Value = std::fs::read_to_string(arq).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let lista_em_ordem = |k: &str| -> Vec<String> { v.get(k).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
        let lista = |k: &str| -> HashSet<String> { v.get(k).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
        Interface {
            recolhidas: lista("salasRecolhidas"),
            soltas: lista("salasSoltas"),
            dentro: lista("salasDentro"),
            secoes_fechadas: lista("secoesFechadas"),
            feed_aberto: v.get("feedAberto").and_then(|x| x.as_bool()).unwrap_or(false),
            terminal_separado: v.get("terminalSeparado").and_then(|x| x.as_bool()).unwrap_or(false),
            caixa_terminal: v.get("caixaTerminal").and_then(|x| serde_json::from_value(x.clone()).ok()),
            // a do branch do Windows (`ordemLateral`, com os projetos vazios junto) serve quando não há a daqui
            ordem_salas: v.get("ordemDasSalas").and_then(|x| serde_json::from_value(x.clone()).ok()).unwrap_or_else(|| lista_em_ordem("ordemLateral")),
            ordem_projetos: v.get("ordemDosProjetos").and_then(|x| serde_json::from_value(x.clone()).ok()).unwrap_or_default(),
            altura_painel: v.get("alturaPainel").and_then(|x| x.as_f64()).map(|x| x as f32),
            // os terminais comuns das versões que os tinham saem; as sessões ficam
            painel: v.get("painel").map(crate::painel::abas_guardadas).unwrap_or_default(),
            largura_lateral: v.get("larguraLateral").and_then(|x| x.as_f64()).map(|x| x as f32).filter(|x| x.is_finite()),
            largura_arvore: v.get("larguraArvore").and_then(|x| x.as_f64()).map(|x| x as f32).filter(|x| x.is_finite()),
            ordem_agentes: lista_em_ordem("ordemAgentes"),
        }
    }

    fn no(&self, no: &No, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx).clone();
        let mut el = div().flex().flex_col().child(self.linha_agente(&no.agente, false, snap, agora, cx));
        if !no.subs.is_empty() {
            let ultimo = no.subs.len() - 1;
            let subs: Vec<AnyElement> = no
                .subs
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    div()
                        .relative()
                        // a árvore: um traço vertical (até o meio da linha no último) e um horizontal até o avatar
                        .child(div().absolute().left(px(-12.)).top_0().w(px(1.)).when(i < ultimo, |d| d.bottom_0()).when(i == ultimo, |d| d.h(px(21.))).bg(t.linha))
                        .child(div().absolute().left(px(-12.)).top(px(21.)).w(px(9.)).h(px(1.)).bg(t.linha))
                        .child(self.linha_agente(s, true, snap, agora, cx))
                        .into_any_element()
                })
                .collect();
            let aberto = self.subs_abertos(no);
            let legenda = trn!(no.sub_total, "{n} subagente", "{n} subagentes");
            // fechados: quantos trabalham e quantos precisam de você, para não sumir o que importa
            let trabalhando = no.subs.iter().filter(|s| matches!(s.status, AgentStatus::Working | AgentStatus::Shell)).count();
            let precisam = no.subs.iter().filter(|s| s.status == AgentStatus::Waiting).count();
            let id = no.agente.id.clone();
            el = el.child(
                div()
                    .flex()
                    .flex_col()
                    .pl(px(36.))
                    .child(
                        div()
                            .id(SharedString::from(format!("subs:{}", no.agente.id)))
                            .debug_selector({
                                let id = no.agente.id.clone();
                                move || format!("subs:{id}")
                            })
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .pt(px(1.))
                            .pb(px(2.))
                            .pl(px(2.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|d| d.text_color(t.texto))
                            .text_size(px(11.5))
                            .text_color(t.apagado)
                            .tooltip(crate::dica::dica(if aberto { tr!("Recolher os subagentes") } else { tr!("Mostrar os subagentes") }))
                            // o contrário do que aparece agora
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.subs_escolhidos.insert(id.clone(), !aberto);
                                cx.notify();
                            }))
                            .child(icone(if aberto { "chevron-down" } else { "chevron-right" }).size(px(12.)).text_color(t.apagado))
                            .child(legenda)
                            .when(!aberto && trabalhando > 0, |d| d.child(div().text_color(t.st_trabalhando).child(trf!("· {n} trabalhando", n = trabalhando))))
                            .when(!aberto && precisam > 0, |d| d.child(div().text_color(t.st_esperando).child(trn!(precisam, "· {n} precisa de você", "· {n} precisam de você")))),
                    )
                    .when(aberto, |d| d.child(div().flex().flex_col().children(subs))),
            );
        }
        el
    }

    fn linha_agente(&self, a: &AgentInfo, sub: bool, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx).clone();
        let espera_shell = modelo::shell_wait_in(a, &snap.agents, agora);
        let status = if espera_shell.is_some() { AgentStatus::Shell } else { a.status };
        let estado = modelo::estado_da_linha(a, status, agora);
        let cor_estado = match estado.tipo {
            TipoEstado::Trabalhando => t.st_trabalhando,
            TipoEstado::Precisa => t.st_esperando,
            TipoEstado::Pronto => t.st_pronto,
            TipoEstado::Shell => t.st_shell,
            TipoEstado::Parado | TipoEstado::Entregue => t.st_offline,
        };
        let selecionado = self.selecionado.as_deref() == Some(a.id.as_str());
        let esperando = status == AgentStatus::Waiting;
        let apagado = a.status == AgentStatus::Offline;
        let tamanho_avatar = if sub { 30.0 } else { 36.0 };

        // 2ª linha: o estado em palavras e o que ele está fazendo
        let marca: Option<AnyElement> = match estado.tipo {
            TipoEstado::Trabalhando => Some(
                div()
                    .size(px(6.))
                    .rounded_full()
                    .bg(cor_estado)
                    .with_animation(
                        SharedString::from(format!("pulsa:{}", a.id)),
                        Animation::new(Duration::from_millis(1200)).repeat(),
                        |d, delta| {
                            let x = (delta * std::f32::consts::TAU).cos() * -0.5 + 0.5;
                            d.opacity(0.55 + 0.45 * x)
                        },
                    )
                    .into_any_element(),
            ),
            TipoEstado::Precisa => Some(div().text_size(px(11.5)).child("●").into_any_element()),
            TipoEstado::Pronto => Some(div().text_size(px(11.5)).child("✓").into_any_element()),
            _ => None,
        };
        let rotulo_estado = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .text_size(px(11.5))
            .font_weight(if esperando { FontWeight(650.) } else { FontWeight::SEMIBOLD })
            .text_color(cor_estado)
            .children(marca)
            .child(estado.texto.clone());

        let tam_ativ = if sub { 11.5 } else { 12.0 };
        let atividade: AnyElement = if let Some(w) = &espera_shell {
            let l = modelo::shell_line(w, agora);
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .min_w_0()
                .flex_1()
                .text_size(px(12.))
                .children(crate::icone_emoji::icone("⏳", 12., t.st_shell, &t))
                .child(div().min_w_0().truncate().text_color(cor_ciano(&t)).child(l.label))
                .child(div().flex_none().text_color(t.apagado).child("·"))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.st_shell).child(l.time))
                .into_any_element()
        } else {
            let (icone_at, texto) = if esperando {
                (String::new(), modelo::motivo_da_espera(a.permission.as_ref(), a.waiting_for.as_deref(), a.activity.as_ref().map(|x| x.text.as_str())))
            } else {
                match &a.activity {
                    Some(x) => (x.icon.clone(), x.text.clone()),
                    None => (String::new(), modelo::activity_fallback(a)),
                }
            };
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .min_w_0()
                .flex_1()
                .text_size(px(tam_ativ))
                .text_color(if esperando { t.st_esperando } else { t.apagado })
                .children(crate::icone_emoji::icone(&icone_at, 12., t.apagado, &t))
                .child(div().min_w_0().truncate().child(texto))
                .into_any_element()
        };

        let id = a.id.clone();
        let id_direito = a.id.clone();
        // o botão do terminal, sobre a ponta direita: aparece com o mouse em cima e fica aceso com o terminal do agente
        // aberto; com o Claude rodando num terminal daqui, fica à vista (pisca se ele espera você)
        let grupo = SharedString::from(format!("linha:{}", a.id));
        let botao_terminal = (!sub && a.status != AgentStatus::Offline).then(|| {
            let aberto = self.a_vista(&a.id, cx);
            let vivo = snap.ptys.iter().any(|p| p.agent_id == a.id && !p.shell && p.exited_at.is_none());
            let id_t = a.id.clone();
            let cor_vivo = crate::tema::misturar(t.st_trabalhando, t.apagado, 0.7);
            let b = div()
                .id(SharedString::from(format!("term:{}", a.id)))
                .absolute()
                .right(px(4.))
                .top(px(11.))
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .tooltip(crate::dica::dica(if esperando { tr!("Terminal: precisa de você") } else { "Terminal" }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.alternar_agente(id_t.clone(), cx);
                    cx.notify();
                }));
            let icone_t = |cor: Hsla| icone("square-terminal").size(px(15.)).text_color(cor);
            if aberto {
                b.bg(crate::tema::misturar(t.destaque, t.elevado, 0.32)).border_1().border_color(t.destaque).child(icone_t(gpui::white())).into_any_element()
            } else if vivo && esperando {
                b.hover(|d| d.bg(t.el_hover))
                    .child(icone_t(t.st_esperando).with_animation(SharedString::from(format!("pisca-term:{}", a.id)), Animation::new(Duration::from_millis(1400)).repeat(), |d, delta| {
                        let x = (delta * std::f32::consts::TAU).cos() * 0.5 + 0.5;
                        d.opacity(0.35 + 0.65 * x)
                    }))
                    .into_any_element()
            } else if vivo {
                b.hover(|d| d.bg(t.el_hover)).child(icone_t(cor_vivo)).into_any_element()
            } else {
                b.bg(t.elevado).opacity(0.).group_hover(grupo.clone(), |d| d.opacity(1.)).hover(|d| d.bg(t.el_hover)).child(icone_t(t.apagado)).into_any_element()
            }
        });
        let arrasto = ArrastoAgente { id: a.id.clone(), sala: a.room_id.clone() };
        let nome_arrasto = a.name.clone();
        // guarda onde a linha ficou (para as setas rolarem a lista até ela)
        let (linhas, id_linha) = (self.linhas_lateral.clone(), a.id.clone());
        let medida = gpui::canvas(
            move |b, _, _| {
                linhas.borrow_mut().insert(id_linha, b);
            },
            |_, _, _, _| {},
        ).absolute().top_0().left_0().size_full();
        div()
            .id(SharedString::from(format!("agente:{}", a.id)))
            .child(medida)
            .debug_selector(|| format!("agente:{}", a.id))
            .group(grupo.clone())
            .when(!sub, |d| d.on_drag(arrasto, move |_, _, _, cx| cx.new(|_| FantasmaAgente { nome: nome_arrasto.clone() })))
            // soltar outra conversa da mesma sala aqui muda a ordem (e, de outro grupo, a põe no grupo desta)
            .when(!sub, |d| {
                let (sala_a, id_a, sala_b, id_b, proj) = (a.room_id.clone(), a.id.clone(), a.room_id.clone(), a.id.clone(), a.project.clone());
                d.drag_over::<ArrastoAgente>(move |s, x, _, _| if x.sala == sala_a && x.id != id_a { s.bg(t.selecionado) } else { s })
                    .on_drop(cx.listener(move |this, x: &ArrastoAgente, _, cx| {
                        if x.sala == sala_b && x.id != id_b {
                            this.reordenar_agente(&x.id, &id_b, &sala_b, proj.clone(), cx);
                        }
                    }))
            })
            .relative()
            .flex()
            .items_center()
            .gap(px(if sub { 8. } else { 10. }))
            .when(sub, |d| d.h(px(43.)).py(px(3.)).pl(px(4.)).pr(px(8.)))
            .when(!sub, |d| d.h(px(48.)).py(px(5.)).pl(px(8.)).pr(px(18.)))
            .rounded(px(6.))
            .when(esperando, |d| d.bg(com_alfa(t.st_esperando, 0.08)))
            .when(selecionado, |d| d.bg(t.selecionado))
            .hover(move |d| d.bg(if esperando { com_alfa(t.st_esperando, 0.13) } else { t.hover }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selecionado = Some(id.clone());
                this.abrir_ide_do_selecionado(cx);
                this.abrir_conversa(cx);
                cx.notify();
            }))
            // botão direito: o painel do agente à direita e, no menu, renomear, bifurcar, outra janela e os projetos
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                this.selecionar_e_mostrar(&id_direito, cx);
                this.menu_do_agente(&id_direito, f32::from(e.position.x), f32::from(e.position.y), cx);
                cx.stop_propagation();
            }))
            .when(esperando, |d| d.child(div().absolute().left_0().top(px(7.)).bottom(px(7.)).w(px(2.)).rounded(px(1.)).bg(t.st_esperando)))
            .child({
                // o boneco de corpo inteiro na ação do estado (sentado, digitando, rebatendo…), no maior tamanho nítido que
                // cabe na moldura; nos subagentes (moldura menor) os pés ficam de fora
                let (escala, w, h) = crate::avatar::escala_do_corpo(36.0, self.escala_tela);
                div()
                    .flex_none()
                    .size(px(tamanho_avatar))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .flex()
                    .when(sub, |d| d.items_start())
                    .when(!sub, |d| d.items_end())
                    .justify_center()
                    .bg(t.el_fundo)
                    .when(apagado, |d| d.opacity(0.6))
                    .child(img(self.avatares.pose(a, status, escala)).flex_none().w(px(w)).h(px(h)))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(if sub { 12.5 } else { 13.5 }))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.texto)
                                    .when(apagado, |d| d.opacity(0.6))
                                    .child(a.name.clone()),
                            )
                            .when(sub, |d| d.child(div().flex_none().max_w(px(60.)).truncate().text_size(px(12.)).text_color(t.apagado).child(modelo::role_label(a)))),
                    )
                    .child(div().flex().items_center().gap(px(6.)).min_w_0().child(rotulo_estado).child(atividade)),
            )
            .children(botao_terminal)
    }

    /// A IDE no centro abre a pasta da sala do agente selecionado (a mesma sala mantém as abas).
    fn abrir_ide_do_selecionado(&mut self, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some(a) = snap.agents.iter().find(|a| Some(&a.id) == self.selecionado.as_ref()) else { return };
        let Some(sala) = snap.rooms.iter().find(|r| r.id == a.room_id) else { return };
        // a IDE fica na subpasta do projeto da conversa (o subagente vai com o principal)
        let principal = if a.kind == AgentKind::Sub { a.parent_id.as_ref().and_then(|p| snap.agents.iter().find(|x| &x.id == p)).unwrap_or(a) } else { a };
        let foco = principal.project.as_ref().and_then(|p| sala.projects.iter().find(|x| &x.id == p)).and_then(|p| p.folder.clone().map(|f| (f, p.name.clone())));
        // levada para outra sala, a conversa continua mexendo na pasta dela: a IDE abre lá (os arquivos, as alterações e
        // as tarefas que o Claude marca)
        let pasta = modelo::pasta_do_agente(principal);
        if pasta != sala.id && pasta.starts_with('/') {
            let lugar = snap.rooms.iter().find(|r| r.id == pasta).cloned().unwrap_or_else(|| nucleo::tipos::RoomInfo {
                id: pasta.clone(),
                name: pasta.rsplit('/').find(|s| !s.is_empty()).unwrap_or(&pasta).to_string(),
                path: principal.cwd.clone().unwrap_or_else(|| pasta.clone()),
                slot: 0,
                seed: sala.seed,
                created_at: 0,
                pinned: false,
                account: None,
                projects: Vec::new(),
            });
            self.garantir_ide(&lugar, &snap, cx);
            if let Some((_, ide)) = &self.ide {
                ide.update(cx, |i, cx| {
                    i.focar(None);
                    cx.notify();
                });
            }
            return;
        }
        self.garantir_ide(sala, &snap, cx);
        if let Some((_, ide)) = &self.ide {
            ide.update(cx, |i, cx| {
                i.focar(foco);
                cx.notify();
            });
        }
    }

    /// A IDE da sala no centro (a mesma sala mantém as abas).
    fn garantir_ide(&mut self, sala: &nucleo::tipos::RoomInfo, snap: &OfficeSnapshot, cx: &mut Context<Self>) {
        if self.ide.as_ref().is_some_and(|(id, _)| *id == sala.id) {
            return;
        }
        // as abas da sala que sai ficam guardadas (voltam quando ela voltar)
        if let Some((_, velha)) = &self.ide {
            velha.update(cx, |i, cx| {
                i.guardar_abas(cx);
                // o texto não salvo também (os editores saem com a IDE; voltam quando a sala voltar)
                i.guardar_nao_salvos(true, cx);
            });
        }
        let casa = snap.meta.casa.clone().or_else(|| Some(nucleo::caminhos::casa()));
        let curto = modelo::caminho_curto(&sala.path, casa.as_deref());
        let (raiz, nome) = (std::path::PathBuf::from(&sala.path), sala.name.clone());
        let ide = cx.new(|cx| crate::ide::Ide::nova(raiz, nome, curto, cx));
        // a largura do painel da esquerda é a mesma em todos os projetos
        self.ligar_largura_da_ide(&ide, cx);
        // "Mandar para o terminal": a menção vai para a sessão deste projeto (uma aba do editor, o painel, a janela solta
        // ou a de um agente vivo)
        let (fraca, sala_id) = (self.eu.clone(), sala.id.clone());
        ide.update(cx, |i, _| {
            i.ao_mencionar = Some(std::rc::Rc::new(move |texto, _, cx| fraca.update(cx, |p, cx| p.mencionar_na_sala(&sala_id, texto, cx)).unwrap_or(false)));
            // as abas das sessões (guardadas, fechadas, arrastadas)
            self.ligar_ide_as_conversas(i);
        });
        self.ide = Some((sala.id.clone(), ide));
    }

    /// Abre um caminho (absoluto) na IDE: a sala é a de pasta mais longa que o contém.
    fn abrir_na_ide(&mut self, abs: &std::path::Path, pos: Option<(u32, u32)>, cx: &mut Context<Self>) -> bool {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let sala = snap.rooms.iter().filter(|r| !r.path.is_empty() && abs.starts_with(&r.path)).max_by_key(|r| r.path.len()).cloned();
        let Some(sala) = sala else {
            // fora de todas as salas: pasta no gerenciador de arquivos; arquivo numa aba avulsa da IDE aberta (ou da sala
            // do agente selecionado)
            if abs.is_dir() {
                return terminal::links::abrir_no_sistema_em_fundo(abs.as_os_str().to_owned());
            }
            if self.ide.is_none() {
                let sala_do_agente = self.selecionado.as_ref().and_then(|id| snap.agents.iter().find(|a| &a.id == id)).and_then(|a| snap.rooms.iter().find(|r| r.id == a.room_id)).cloned();
                if let Some(s) = sala_do_agente.or_else(|| snap.rooms.iter().find(|r| !r.path.is_empty()).cloned()) {
                    self.garantir_ide(&s, &snap, cx);
                }
            }
            let Some((_, ide)) = &self.ide else { return false };
            let caminho = abs.to_string_lossy().to_string();
            ide.update(cx, |i, cx| i.abrir_caminho(&caminho, pos, cx));
            cx.notify();
            return true;
        };
        let rel = abs.strip_prefix(&sala.path).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        self.garantir_ide(&sala, &snap, cx);
        if let Some((_, ide)) = &self.ide {
            ide.update(cx, |i, cx| i.abrir_caminho(&rel, pos, cx));
        }
        cx.notify();
        true
    }

    /// Clique no nome de um projeto: a IDE vai para a subpasta dele ("Sem grupo": a sala inteira).
    fn focar_projeto(&mut self, sala_id: &str, projeto: Option<&nucleo::tipos::ProjectInfo>, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some(sala) = snap.rooms.iter().find(|r| r.id == sala_id).cloned() else { return };
        self.abrir_sala(sala_id, cx);
        self.garantir_ide(&sala, &snap, cx);
        let foco = projeto.and_then(|p| p.folder.clone().map(|f| (f, p.name.clone())));
        if let Some((_, ide)) = &self.ide {
            ide.update(cx, |i, cx| {
                i.focar(foco);
                cx.notify();
            });
        }
        self.projeto_ativo = projeto.map(|p| (sala_id.to_string(), p.id.clone()));
        cx.notify();
    }

    /// Mostra o agente nas janelas de conversa: na que já o mostra ou, sem uma, na última usada (as outras continuam como
    /// estão); com todas fechadas, abre a separada. `false` se não deu para abrir.
    fn mostrar_na_janela_da_vez(&mut self, id: String, cx: &mut Context<Self>) -> bool {
        let Some((janela, conversa)) = crate::janela_conversa::da_vez(&id, cx) else { return self.abrir_a_separada(id, cx) };
        // com a separada fechada, a que recebe a conversa fica no lugar dela (com o botão de voltar para dentro)
        let vira_a_separada = !crate::janela_conversa::tem_a_separada(cx);
        let endereco = conversa.update(cx, |c, cx| {
            if vira_a_separada {
                c.fora = Some(crate::conversa::Fora::Separada);
            }
            c.seguir(id, cx);
            c.endereco_hypr.clone()
        });
        self.separada = Some((janela, conversa.downgrade()));
        crate::janela_conversa::trazer(janela, endereco, cx);
        true
    }

    /// Abre a janela separada, já no agente; `false` se não deu para abrir.
    fn abrir_a_separada(&mut self, id: String, cx: &mut Context<Self>) -> bool {
        let fraca = cx.entity().downgrade();
        match crate::janela_conversa::abrir(self.escritorio.clone(), id, crate::conversa::Fora::Separada, 0., fraca, cx) {
            Some(j) => {
                self.separada = Some(j);
                true
            }
            None => false,
        }
    }

    /// Mais uma janela de conversa, já no agente (as outras continuam como estão), um pouco deslocada.
    pub(crate) fn abrir_outra_janela(&mut self, id: String, cx: &mut Context<Self>) {
        self.extras.retain(|h| h.update(cx, |_, _, _| ()).is_ok());
        let deslocar = 40. * ((self.extras.len() % 6) + 1) as f64;
        let fraca = cx.entity().downgrade();
        if let Some((h, _)) = crate::janela_conversa::abrir(self.escritorio.clone(), id, crate::conversa::Fora::Extra, deslocar, fraca, cx) {
            self.extras.push(h);
        }
    }

    /// A sala no centro (IDE) e o painel dela à direita.
    fn abrir_sala(&mut self, sala_id: &str, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some(sala) = snap.rooms.iter().find(|r| r.id == sala_id) else { return };
        self.gaveta = None;
        self.gaveta_sala = Some(sala.id.clone());
        self.erro_sala = None;
        self.projeto_ativo = None;
        let sala = sala.clone();
        self.garantir_ide(&sala, &snap, cx);
        // a IDE (os arquivos do projeto) fica à vista: a conversa maximizada, no painel de baixo ou na janela, volta ao
        // tamanho dela (sem isso, o clique no projeto não mostrava nada)
        for c in [self.painel.clone(), self.solta.clone()] {
            c.update(cx, |c, cx| {
                if c.max {
                    c.max = false;
                    cx.notify();
                }
            });
        }
        // a sala escolhida pelo nome: a sala inteira
        if let Some((_, ide)) = &self.ide {
            ide.update(cx, |i, _| i.focar(None));
        }
    }

    /// "Nova sessão" (`continuar: false`) ou "Continuar conversa" numa sala: abre o Claude Code num terminal e o mostra.
    fn sessao_na_sala(&mut self, sala_id: String, continuar: bool, cx: &mut Context<Self>) {
        self.abrir_sessao_na_sala(sala_id, continuar, None, cx);
    }

    /// Como [`Self::sessao_na_sala`], com o modo e o lugar pedidos (`None`: os das Configurações).
    fn abrir_sessao_na_sala(&mut self, sala_id: String, continuar: bool, como: Option<(sessoes::ModoSessao, Lugar)>, cx: &mut Context<Self>) {
        let (snap, s) = {
            let e = self.escritorio.read(cx);
            (e.snapshot.clone(), e.sessoes())
        };
        let Some(s) = s else {
            self.erro_sala = Some(tr!("As sessões só abrem com o app lendo o ~/.claude (sem os modos de desenvolvimento).").into());
            return;
        };
        // a sala pelo id (ou, no desenvolvimento, uma pasta qualquer)
        let (caminho, conta) = match snap.rooms.iter().find(|r| r.id == sala_id || r.path == sala_id) {
            Some(r) => (r.path.clone(), r.account.clone()),
            None if std::path::Path::new(&sala_id).is_dir() => (sala_id.clone(), None),
            None => return,
        };
        let prompt = std::env::var("ESCRITORIO_RS_PROMPT").ok().filter(|_| !continuar);
        self.erro_sala = None;
        let (modo, lugar) = como.unzip();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    if continuar {
                        s.continuar_ultima(&caminho, conta.as_deref(), sessoes::Abrir::default())
                    } else {
                        s.criar(sessoes::NovaSessao { cwd: caminho.clone(), conta, prompt, modo, ..Default::default() })
                    }
                })
                .await;
            let _ = this.update(cx, |p: &mut Principal, cx| {
                match r {
                    Ok(pty) => {
                        p.gaveta_sala = None;
                        p.mostrar_sessao_nova(pty.agent_id.clone(), &sala_id, lugar, cx);
                    }
                    Err(e) => {
                        // pedida do painel de baixo, o painel do projeto (onde o erro aparece) pode estar fechado
                        if lugar.is_some() {
                            p.avisar(trf!("Não deu: {erro}", erro = e.mensagem), cx);
                        }
                        p.erro_sala = Some(e.mensagem);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Começar" do Novo agente: o Claude Code num terminal na pasta escolhida, já com o pedido (e os anexos, copiados para a
    /// pasta dos anexos e listados no fim do pedido).
    fn comecar_novo(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(novo) = self.novo.as_mut() else { return };
        if novo.ocupado {
            return;
        }
        if novo.gravando.is_some() || novo.transcrevendo {
            novo.status = Some((tr!("Espere o ditado terminar.").into(), true));
            cx.notify();
            return;
        }
        let Some((pasta, pedido)) = novo.pedido(cx) else {
            novo.status = Some((tr!("Escolha o projeto.").into(), true));
            cx.notify();
            return;
        };
        if !std::path::Path::new(&pasta).is_dir() {
            novo.status = Some((trf!("Não abriu: a pasta {pasta} não existe.", pasta), true));
            cx.notify();
            return;
        }
        let Some(s) = self.escritorio.read(cx).sessoes() else {
            novo.status = Some((tr!("As sessões só abrem com o app lendo o ~/.claude (sem os modos de desenvolvimento).").into(), true));
            cx.notify();
            return;
        };
        let arquivos: Vec<std::path::PathBuf> = novo.anexos.iter().map(|a| a.caminho.clone()).collect();
        let controle_remoto = Some(novo.controle_remoto.unwrap_or(crate::preferencias::Preferencias::global(cx).controle_remoto));
        novo.ocupado = true;
        novo.status = Some((
            match arquivos.len() {
                0 => tr!("Abrindo…").to_string(),
                1 => tr!("Guardando o anexo…").to_string(),
                n => trf!("Guardando os anexos ({n})…", n),
            },
            false,
        ));
        cx.notify();
        let agora = crate::escritorio::agora_ms();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let id: String = format!("{:x}", agora ^ (std::process::id() as i64)).chars().rev().take(8).collect();
                    let caminhos = crate::novo_agente::gravar_anexos(&crate::novo_agente::pasta_dos_anexos(), &format!("{}-{id}", crate::novo_agente::carimbo(agora)), &arquivos).map_err(|e| trf!("Não abriu: os anexos não foram guardados ({e})", e))?;
                    let pedido = match (pedido, caminhos.is_empty()) {
                        (p, true) => p,
                        (p, false) => Some(crate::novo_agente::pedido_com_anexos(p.as_deref().unwrap_or(""), &caminhos)),
                    };
                    s.criar(sessoes::NovaSessao { cwd: pasta, prompt: pedido, controle_remoto, ..Default::default() }).map_err(|e| trf!("Não abriu: {erro}", erro = e.mensagem))
                })
                .await;
            let _ = this.update(cx, |p: &mut Principal, cx| {
                match r {
                    Ok(pty) => {
                        p.novo = None;
                        p.mostrar_sessao_nova(pty.agent_id.clone(), &pty.cwd, None, cx);
                    }
                    Err(e) => {
                        if let Some(n) = p.novo.as_mut() {
                            n.ocupado = false;
                            n.status = Some((e, true));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Os botões do Novo agente: Anexar (escolher arquivos), tirar um anexo, Ditar / Parar.
    fn acao_do_novo(&mut self, acao: crate::novo_agente::AcaoNovo, window: &mut Window, cx: &mut Context<Self>) {
        use crate::novo_agente::AcaoNovo;
        let Some(novo) = self.novo.as_mut() else { return };
        match acao {
            AcaoNovo::ControleRemoto => {
                let padrao = crate::preferencias::Preferencias::global(cx).controle_remoto;
                novo.controle_remoto = Some(!novo.controle_remoto.unwrap_or(padrao));
            }
            AcaoNovo::Tirar(i) => {
                if i < novo.anexos.len() {
                    novo.anexos.remove(i);
                }
            }
            AcaoNovo::Anexar => {
                let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(tr!("Anexar").into()) });
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(caminhos))) = escolha.await else { return };
                    let _ = this.update(cx, |p: &mut Principal, cx| {
                        if let Some(n) = p.novo.as_mut() {
                            n.status = None;
                            n.juntar(&caminhos);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            AcaoNovo::Procurar => {
                let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr!("Escolher").into()) });
                cx.spawn_in(window, async move |this, cx| {
                    // cancelar o diálogo não muda nada
                    let Ok(Ok(Some(pastas))) = escolha.await else { return };
                    let Some(pasta) = pastas.into_iter().next() else { return };
                    let _ = this.update_in(cx, |p: &mut Principal, window, cx| {
                        if let Some(n) = p.novo.as_mut() {
                            n.usar_pasta(&pasta, window, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            AcaoNovo::Ditar => {
                if novo.transcrevendo {
                    return;
                }
                if let Some(g) = novo.gravando.take() {
                    let Some(w) = novo.whisper.clone() else { return };
                    novo.transcrevendo = true;
                    novo.status = Some((tr!("Transcrevendo…").into(), false));
                    cx.spawn_in(window, async move |this, cx| {
                        let r = cx
                            .background_executor()
                            .spawn(async move {
                                let (arquivo, pasta) = g.parar()?;
                                let r = crate::ditado::transcrever(&w, &arquivo, &pasta);
                                let _ = std::fs::remove_dir_all(&pasta);
                                r
                            })
                            .await;
                        let _ = this.update_in(cx, |p: &mut Principal, window, cx| {
                            if let Some(n) = p.novo.as_mut() {
                                n.transcrevendo = false;
                                match r {
                                    Ok((texto, _)) if texto.trim().is_empty() => n.status = Some((tr!("Não entendi nada na gravação.").into(), true)),
                                    Ok((texto, idioma)) => {
                                        n.inserir_ditado(&texto, window, cx);
                                        n.status = Some((crate::ditado::aviso_pronto(&idioma).into(), false));
                                    }
                                    Err(e) => n.status = Some((trf!("O ditado não saiu: {e}", e), true)),
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                } else {
                    match crate::ditado::Gravacao::comecar() {
                        Ok(g) => {
                            novo.gravando = Some(g);
                            novo.status = Some((tr!("Gravando: fale e clique em Parar.").into(), false));
                            // o relógio do botão e o limite de 3 minutos
                            cx.spawn_in(window, async move |this, cx| loop {
                                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                                let seguir = this
                                    .update_in(cx, |p: &mut Principal, window, cx| {
                                        let Some(n) = p.novo.as_ref() else { return false };
                                        let Some(g) = n.gravando.as_ref() else { return false };
                                        if g.inicio.elapsed() >= crate::ditado::MAX_GRAVACAO {
                                            p.acao_do_novo(AcaoNovo::Ditar, window, cx);
                                            return false;
                                        }
                                        cx.notify();
                                        true
                                    })
                                    .unwrap_or(false);
                                if !seguir {
                                    break;
                                }
                            })
                            .detach();
                        }
                        Err(e) => novo.status = Some((trf!("O ditado não saiu: {e}", e), true)),
                    }
                }
            }
        }
        cx.notify();
    }

    fn render_gaveta(&mut self, snap: &OfficeSnapshot, agora: i64, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(sid) = &self.gaveta_sala {
            let sala = snap.rooms.iter().find(|r| &r.id == sid)?;
            let t = Tema::global(cx).clone();
            let fraca = cx.entity().downgrade();
            let (f1, f2, f3, f4, f5) = (fraca.clone(), fraca.clone(), fraca.clone(), fraca.clone(), fraca);
            let (s2, s3, s4) = (sid.clone(), sid.clone(), sid.clone());
            return Some(crate::gaveta::render_sala(
                sala,
                snap,
                agora,
                &self.avatares,
                self.escala_tela,
                &t,
                self.erro_sala.clone(),
                move |_, cx| {
                    let _ = f1.update(cx, |this: &mut Principal, cx| {
                        this.gaveta_sala = None;
                        cx.notify();
                    });
                },
                move |_, cx| {
                    let s2 = s2.clone();
                    let _ = f2.update(cx, |this: &mut Principal, cx| this.sessao_na_sala(s2, true, cx));
                },
                move |_, cx| {
                    let s3 = s3.clone();
                    let _ = f3.update(cx, |this: &mut Principal, cx| this.nova_sessao_escolhida(s3, cx));
                },
                move |pos, w, cx| {
                    let s4 = s4.clone();
                    let _ = f4.update(cx, |this: &mut Principal, cx| this.alternar_historico_pasta(&s4, pos, w, cx));
                },
                self.ia_escolhida(),
                !crate::outras_ias::sessoes_prontas().is_empty(),
                move |(x, y), _, cx| {
                    let _ = f5.update(cx, |this: &mut Principal, cx| this.escolher_ia_da_nova_sessao(x, y, cx));
                },
            ));
        }
        let id = self.gaveta.as_ref()?;
        let a = snap.agents.iter().find(|a| &a.id == id)?;
        let t = Tema::global(cx).clone();
        let historia = self.escritorio.read(cx).historia.clone();
        // o jogador de corpo inteiro na jogada do estado (o mesmo que a barra lateral mostra), animado
        let status = if modelo::shell_wait_in(a, &snap.agents, agora).is_some() { AgentStatus::Shell } else { a.status };
        let jogo = self.avatares.jogadores().then(|| (crate::avatar::jogada(status), crate::avatar::relogio_ms()));
        if let Some((j, _)) = jogo {
            self.animar_jogador(j, cx);
        }
        let (id1, id2) = (a.id.clone(), a.id.clone());
        let acoes = crate::gaveta::AcoesGaveta {
            fechar: Box::new(self.agir(|this, _, cx| {
                this.gaveta = None;
                cx.notify();
            })),
            detalhes: Box::new(self.agir(|this, _, cx| {
                this.estado_gaveta.detalhes_abertos = !this.estado_gaveta.detalhes_abertos;
                cx.notify();
            })),
            mais: Box::new(self.agir(|this, _, cx| {
                this.estado_gaveta.linhas_do_tempo += 15;
                cx.notify();
            })),
            terminal: Box::new(self.agir(|this, _, cx| {
                this.abrir_conversa(cx);
                cx.notify();
            })),
            demitir: Box::new(self.agir(move |this, _, cx| this.demitir(id1.clone(), cx))),
            renomear: Box::new({
                let fraca = self.eu.clone();
                move |x, y, w, cx| {
                    let id = id2.clone();
                    let _ = fraca.update(cx, |this, cx| this.abrir_renomear_conversa(&id, x, y, w, cx));
                }
            }),
            personagem: Box::new({
                let id = a.id.clone();
                self.agir(move |this, w, cx| this.alternar_personagem(&id, w, cx))
            }),
        };
        let editor = self.personagem.as_ref().filter(|e| e.agente == a.id).map(|e| crate::personagem::render(e, a.custom, jogo, &t, self.acoes_personagem()));
        let a = a.clone();
        let caixa = self.caixa_mensagem(&a, window, cx);
        Some(crate::gaveta::render(&a, snap, &historia, agora, &self.estado_gaveta, &self.avatares, self.escala_tela, &t, acoes, editor, caixa))
    }

    /// Demitir (no topo do painel): o primeiro clique pede confirmação (3,5 s); o segundo, parado ou guardado, tira do
    /// escritório; trabalhando, encerra a sessão e tira (a conversa continua salva no Claude Code).
    fn demitir(&mut self, id: String, cx: &mut Context<Self>) {
        let agora = std::time::Instant::now();
        if !self.estado_gaveta.confirmar_demitir.is_some_and(|ate| agora < ate) {
            self.estado_gaveta.confirmar_demitir = Some(agora + crate::gaveta::CONFIRMAR_DEMITIR);
            self.estado_gaveta.erro_demitir = None;
            cx.notify();
            // a confirmação some sozinha
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(crate::gaveta::CONFIRMAR_DEMITIR).await;
                let _ = this.update(cx, |_: &mut Principal, cx| cx.notify());
            })
            .detach();
            return;
        }
        self.estado_gaveta.confirmar_demitir = None;
        self.estado_gaveta.demitindo = true;
        cx.notify();
        let (snap, s) = {
            let e = self.escritorio.read(cx);
            (e.snapshot.clone(), e.sessoes())
        };
        let Some(a) = snap.agents.iter().find(|x| x.id == id).cloned() else { return };
        let nucleo_fonte = match &self.escritorio.read(cx).fonte {
            crate::escritorio::Fonte::Nucleo(n, _, _) => Some(n.clone()),
            _ => None,
        };
        let nome = a.name.clone();
        let t = cx.background_executor().spawn(async move {
            let n = nucleo_fonte.ok_or(tr!("as sessões só abrem com o app lendo o ~/.claude"))?;
            if a.guardado || a.status == AgentStatus::Offline {
                let ok = n.lock().map_err(|_| tr!("o núcleo travou"))?.remover(&id);
                return if ok { Ok(()) } else { Err(tr!("agente não encontrado").to_string()) };
            }
            let s = s.ok_or(tr!("para demitir um agente trabalhando, o terminal precisa estar ligado"))?;
            s.encerrar_agente(&id).map_err(|e| e.mensagem)?;
            n.lock().map_err(|_| tr!("o núcleo travou"))?.demitido(&id);
            Ok::<(), String>(())
        });
        cx.spawn(async move |this, cx| {
            let r = t.await;
            let _ = this.update(cx, |p: &mut Principal, cx| {
                p.estado_gaveta.demitindo = false;
                match r {
                    Ok(()) => {
                        let _ = &nome;
                        p.gaveta = None;
                    }
                    Err(e) => p.estado_gaveta.erro_demitir = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------------ centro e rodapé

    fn centro(&self, snap: &OfficeSnapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx).clone();
        let casa = snap.meta.casa.clone().or_else(|| Some(nucleo::caminhos::casa()));
        // os projetos na ordem da barra lateral; o clique abre o projeto (a IDE e o painel dele)
        let linhas: Vec<AnyElement> = self
            .salas_em_ordem(snap)
            .into_iter()
            .filter_map(|id| snap.rooms.iter().find(|r| r.id == id))
            .map(|r| {
                let (seletor, id) = (format!("centro-sala:{}", r.id), r.id.clone());
                div()
                    .id(SharedString::from(seletor.clone()))
                    .debug_selector(move || seletor)
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.abrir_sala(&id, cx);
                        cx.notify();
                    }))
                    .child(div().flex_none().size(px(8.)).rounded(px(2.)).bg(cor_da_sala(r.seed)))
                    .child(div().flex_none().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(r.name.clone()))
                    .child(div().flex_1().min_w_0().truncate().text_right().text_size(px(12.)).text_color(t.apagado).child(modelo::caminho_curto(&r.path, casa.as_deref())))
                    .into_any_element()
            })
            .collect();
        let vazio = linhas.is_empty();
        let (titulo, texto) = if vazio {
            (
                tr!("Seu escritório está vazio"),
                tr!("Cada sessão do Claude Code vira um agente aqui, no projeto da pasta dele. Comece uma pelo Novo agente ou rode claude num terminal: ela aparece sozinha."),
            )
        } else {
            (tr!("Escolha um projeto"), tr!("Clique num projeto ou num agente na barra lateral para ver os arquivos, as alterações e o histórico."))
        };
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(px(32.))
            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(titulo))
            .child(div().mt(px(10.)).max_w(px(460.)).text_center().text_size(px(16.)).line_height(px(24.)).text_color(t.apagado).child(texto))
            .when(vazio, |d| {
                d.child(
                    div()
                        .id("vazio-novo-agente")
                        .mt(px(22.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .h(px(34.))
                        .px(px(14.))
                        .rounded(px(6.))
                        .bg(t.selecionado)
                        .hover(|d| d.bg(t.el_hover))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.texto)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.novo = Some(crate::novo_agente::NovoAgente::novo());
                            this.externos_aberto = false;
                            cx.notify();
                        }))
                        .child(icone("user-plus").size(px(15.)).text_color(t.texto))
                        .child(tr!("Novo agente")),
                )
            })
            .when(!vazio, |d| d.child(div().mt(px(22.)).w(px(560.)).max_w_full().flex().flex_col().gap(px(2.)).children(linhas)))
    }

    /// Os atalhos do app original: [ ] / ? T P e Esc em cascata.
    fn atalho(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt;
        use crate::atalhos::{bate, Acao};
        let k = &e.keystroke;
        let m = &k.modifiers;
        let sem_mod = !m.control && !m.alt && !m.platform;
        let em_campo = window.focused_input(cx).is_some() || self.terminal_em_foco(window, cx);
        // menu aberto: ↑ ↓ marcam um item, Enter escolhe (a ação roda depois, fora deste update)
        if sem_mod && let Some(menu) = self.menu.as_mut() {
            match k.key.as_str() {
                "up" | "down" => {
                    menu.mover(if k.key == "down" { 1 } else { -1 });
                    cx.notify();
                    return;
                }
                "enter" => {
                    if let Some(acao) = menu.acao_ativa() {
                        self.menu = None;
                        window.defer(cx, move |w, cx| acao(w, cx));
                    }
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }
        if k.key == "escape" && sem_mod {
            // Esc em cascata: os painéis por cima, a conversa, o painel da direita, a seleção
            if self.menu.is_some() {
                self.menu = None;
            } else if self.meu_dia.as_ref().is_some_and(|m| m.menu_dias) {
                if let Some(m) = self.meu_dia.as_mut() {
                    m.menu_dias = false;
                }
            } else if self.meu_dia.is_some() {
                self.meu_dia = None;
            } else if self.todas_tarefas.is_some() {
                self.todas_tarefas = None;
            } else if self.historico_pasta.is_some() {
                self.historico_pasta = None;
            } else if self.historico.is_some() {
                if !self.limpar_busca_do_historico(window, cx) {
                    self.historico = None;
                }
            } else if self.form.is_some() {
                self.form = None;
            } else if self.novo.is_some() {
                self.novo = None;
            } else if self.externos_aberto {
                self.externos_aberto = false;
            } else if self.ajuda_aberta {
                self.ajuda_aberta = false;
            } else if self.config_aberta {
                // com texto na busca, o Esc limpa a busca; o próximo fecha (antes, o menu e a confirmação dos atalhos)
                if !self.editor_atalhos.update(cx, |e, cx| e.fechar_por_cima(cx)) {
                    if self.config_busca.read(cx).value().is_empty() {
                        self.config_aberta = false;
                    } else {
                        self.config_busca.update(cx, |c, cx| c.set_value("", window, cx));
                    }
                }
            } else if em_campo {
                window.focus(&self.foco, cx);
            } else if self.solta_aberta {
                // o painel embaixo e a aba do editor não saem com Esc (como no VS Code): Ctrl+`, Ctrl+W ou o "×"
                self.fechar_solta(cx);
            } else if self.gaveta.is_some() || self.gaveta_sala.is_some() {
                self.gaveta = None;
                self.gaveta_sala = None;
            } else {
                self.selecionado = None;
            }
            cx.notify();
            return;
        }
        if em_campo {
            return;
        }
        // ↑ ↓ andam pelos agentes da barra lateral (como aparecem nela); Enter abre o terminal do escolhido
        match k.key.as_str() {
            _ if !sem_mod => {}
            "up" | "down" => {
                let snap = self.escritorio.read(cx).snapshot.clone();
                let ids = self.agentes_na_lateral(&snap);
                let atual = self.selecionado.as_ref().and_then(|s| ids.iter().position(|x| x == s));
                let prox = match (atual, k.key.as_str()) {
                    (None, "down") => Some(0),
                    (None, _) => ids.len().checked_sub(1),
                    (Some(i), "down") => Some((i + 1).min(ids.len().saturating_sub(1))),
                    (Some(i), _) => Some(i.saturating_sub(1)),
                };
                // o terminal do anterior à vista no painel de baixo (ou na janela solta) passa a mostrar o novo; as abas do
                // editor não (cada seta abriria mais uma)
                let seguir = self.selecionado.as_ref().is_some_and(|s| matches!(self.onde_esta(s, cx), Some(Lugar::Embaixo | Lugar::Janela)) && self.a_vista(s, cx));
                if let Some(id) = prox.and_then(|i| ids.get(i)).cloned() {
                    self.revelar_na_lateral(&id);
                    self.selecionar_e_mostrar(&id, cx);
                    if seguir {
                        self.abrir_conversa(cx);
                    }
                }
                cx.notify();
                return;
            }
            "enter" if self.selecionado.is_some() => {
                self.abrir_conversa(cx);
                cx.notify();
                return;
            }
            _ => {}
        }
        // as teclas da janela (Configurações > Atalhos de teclado), fora de campos e terminais
        if bate(cx, Acao::AlternarLateral, k) {
            self.lateral_aberta = !self.lateral_aberta;
        } else if bate(cx, Acao::AlternarFeed, k) {
            self.alternar_feed(cx);
            return;
        } else if bate(cx, Acao::BuscarAgente, k) {
            self.busca.update(cx, |b, cx| b.focus(window, cx));
        } else if bate(cx, Acao::Ajuda, k) {
            self.ajuda_aberta = !self.ajuda_aberta;
        } else if bate(cx, Acao::MeuDia, k) {
            self.alternar_meu_dia(cx);
            return;
        } else if bate(cx, Acao::TerminalDoAgente, k) {
            if let Some(id) = self.selecionado.clone() {
                self.alternar_agente(id, cx);
            }
        } else if bate(cx, Acao::ProximoPedido, k) {
            // o próximo pedido de permissão ou pergunta (o que espera há mais tempo)
            let snap = self.escritorio.read(cx).snapshot.clone();
            let mut esperando: Vec<_> = snap.agents.iter().filter(|a| a.status == AgentStatus::Waiting && a.kind == nucleo::tipos::AgentKind::Main).collect();
            esperando.sort_by_key(|a| a.status_since);
            let atual = self.selecionado.clone();
            let prox = esperando.iter().position(|a| Some(&a.id) == atual.as_ref()).map(|i| (i + 1) % esperando.len()).unwrap_or(0);
            if let Some(a) = esperando.get(prox) {
                self.selecionado = Some(a.id.clone());
                self.abrir_ide_do_selecionado(cx);
                self.atender(a.id.clone(), None, cx);
            }
        } else if bate(cx, Acao::MoverAgente, k) {
            // mover o agente escolhido para outro projeto: o menu abre ao lado da linha dele, já com o teclado
            let Some(id) = self.selecionado.clone() else { return };
            let principal = self.escritorio.read(cx).snapshot.agents.iter().any(|a| a.id == id && a.kind == nucleo::tipos::AgentKind::Main);
            if !principal {
                return;
            }
            self.revelar_na_lateral(&id);
            let linha = self.linhas_lateral.borrow().get(&id).copied();
            let (x, y) = linha.map(|b| (f32::from(b.left()) + 56., f32::from(b.bottom()))).unwrap_or((80., 120.));
            self.menu_mover_para_sala(&id, x, y, cx);
            if let Some(m) = self.menu.as_mut() {
                m.mover(1);
            }
        } else {
            return;
        }
        cx.notify();
    }

    fn alternar_feed(&mut self, cx: &mut Context<Self>) {
        self.feed_aberto = !self.feed_aberto;
        self.feed_visto.set(0);
        self.gravar_interface();
        cx.notify();
    }

    /// O feed de atividade: um evento por linha (hora, boneco, agente, sala, ícone e texto), o mais novo embaixo.
    fn painel_feed(&self, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx).clone();
        let feed = self.escritorio.read(cx).feed.clone();
        let escala = (self.escala_tela).round().max(1.) as u32;
        let linhas: Vec<AnyElement> = feed
            .iter()
            .rev()
            .take(50)
            .rev()
            .map(|f| {
                let agente = snap.agents.iter().find(|a| a.id == f.agent_id);
                let hora = chrono::DateTime::from_timestamp_millis(f.activity.at)
                    .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
                    .unwrap_or_default();
                let id = f.agent_id.clone();
                div()
                    .id(SharedString::from(format!("feed:{}", f.id)))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(26.))
                    .px(px(10.))
                    .rounded(px(5.))
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selecionado = Some(id.clone());
                        this.abrir_ide_do_selecionado(cx);
                        this.abrir_conversa(cx);
                        cx.notify();
                    }))
                    .child(div().flex_none().w(px(58.)).font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(11.5)).text_color(t.fraco).child(hora))
                    .child(
                        div()
                            .flex_none()
                            .size(px(20.))
                            .rounded(px(4.))
                            .overflow_hidden()
                            .bg(t.el_fundo)
                            .children(agente.map(|a| img(self.avatares.de(a, escala)).size(px(20.)))),
                    )
                    // o nome de agora (a conversa pode ter ganho título ou sido renomeada depois do evento)
                    .child(div().flex_none().max_w(px(220.)).truncate().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(agente.map(|a| a.name.clone()).unwrap_or_else(|| f.agent_name.clone())))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(160.))
                            .truncate()
                            .text_color(t.apagado)
                            .child(snap.rooms.iter().find(|r| r.id == f.room_id).map(|r| r.name.clone()).unwrap_or_else(|| f.room_name.clone())),
                    )
                    .child(div().flex().flex_none().w(px(18.)).items_center().children(crate::icone_emoji::icone(&f.activity.icon, 13., t.apagado, &t)))
                    .child(div().flex_1().min_w_0().truncate().text_color(if f.activity.error { t.erro } else { t.texto }).child(f.activity.text.clone()))
                    .child(div().flex_none().text_size(px(11.)).text_color(t.fraco).child(crate::gaveta::tempo_relativo(f.activity.at, agora)))
                    .into_any_element()
            })
            .collect();
        let vazio = linhas.is_empty();
        // evento novo: o feed rola até o fim (o mais novo à vista)
        if feed.len() != self.feed_visto.get() {
            self.feed_visto.set(feed.len());
            self.feed_rolagem.scroll_to_bottom();
        }
        div()
            .id("feed")
            .track_scroll(&self.feed_rolagem)
            .flex()
            .flex_col()
            .flex_none()
            .h(px(ALTURA_FEED))
            .when(self.lateral_aberta, |d| d.ml(px(self.lateral_px())))
            .border_t_1()
            .border_color(t.linha)
            .overflow_y_scroll()
            .py(px(4.))
            .px(px(6.))
            .text_size(px(12.5))
            .when(vazio, |d| d.child(div().p(px(12.)).text_color(t.apagado).child(tr!("Os eventos dos agentes aparecem aqui assim que acontecem."))))
            .children(linhas)
    }

    fn rodape(&self, snap: &OfficeSnapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx).clone();
        // o evento mais recente do feed (sem feed, a atividade mais recente de todos os agentes)
        let ultima = self.escritorio.read(cx).feed.last().map(|f| (f.agent_name.clone(), f.activity.icon.clone(), f.activity.text.clone())).or_else(|| {
            snap.agents
                .iter()
                .filter_map(|a| a.activity.as_ref().map(|x| (a, x)))
                .max_by_key(|(_, x)| x.at)
                .map(|(a, x)| (a.name.clone(), x.icon.clone(), x.text.clone()))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(ALTURA_RODAPE))
            .px(px(14.))
            .bg(t.titulo)
            .border_t_1()
            .border_color(t.linha)
            .text_size(px(12.5))
            .child(
                div()
                    .id("atividade-titulo")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.texto)
                    .on_click(cx.listener(|this, _, _, cx| this.alternar_feed(cx)))
                    .child(tr!("Atividade")),
            )
            .child(
                div()
                    .id("rodape-ultima")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(5.))
                    .text_color(t.apagado)
                    .when_some(ultima, |d, (nome, icone, texto)| {
                        d.child(div().flex_none().child(format!("{nome}:")))
                            .children(crate::icone_emoji::icone(&icone, 12., t.apagado, &t))
                            .child(div().min_w_0().truncate().child(texto))
                    }),
            )
            .children(self.ide.as_ref().and_then(|(_, ide)| ide.read(cx).status(cx)).map(|st| {
                let quebra = crate::preferencias::Preferencias::global(cx).quebra_de_linha;
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .text_color(t.texto)
                    .child(st.caminho)
                    .children(st.cursor.map(|c| div().text_color(t.apagado).child(c)))
                    .children(st.linhas.map(|l| div().text_color(t.apagado).child(l)))
                    .child(div().text_color(t.apagado).child(st.info))
                    .children(st.lsp.map(|l| l.desenhar(&t)))
                    .when(st.sujo, |d| d.child(div().text_color(t.vc_modificado).child(trf!("não salvo · {tecla}", tecla = crate::atalhos::tecla_no_texto(cx, crate::atalhos::Acao::Salvar)))))
                    .when(st.somente_leitura, |d| d.child(div().text_color(t.apagado).child(tr!("somente leitura"))))
                    .when(st.editor, |d| {
                        d.child(
                            div()
                                .id("quebra-de-linha")
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .hover(|d| d.bg(t.hover))
                                .on_click(|_, _, cx| crate::preferencias::Preferencias::mudar(cx, |p| p.quebra_de_linha = !p.quebra_de_linha))
                                .child(icone("text-wrap").size(px(14.)).text_color(if quebra { t.destaque } else { t.apagado })),
                        )
                    })
            }))
    }
}

/// O texto do comando que o agente espera (no app original, um ciano claro tirado do tema).
fn cor_ciano(t: &Tema) -> Hsla {
    crate::tema::cor("#bdeeea").map(|c| if t.escuro { c } else { t.info }).unwrap_or(t.info)
}

impl Render for Principal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.escala_tela = window.scale_factor();
        self.avatares.definir_estilo(cx.try_global::<crate::preferencias::Preferencias>().is_none_or(|p| p.jogadores()));
        let janela = window.viewport_size();
        self.largura_janela = f32::from(janela.width);
        self.fim_do_arrasto_lateral(cx);
        let t = Tema::global(cx).clone();
        let (snap, agora) = {
            let e = self.escritorio.read(cx);
            (e.snapshot.clone(), e.agora)
        };
        self.atualizar_titulo(&snap, window);
        if self.idioma_campos != traducao::idioma() {
            self.idioma_campos = traducao::idioma();
            self.busca.update(cx, |c, cx| c.set_placeholder(tr!("Agente, projeto, grupo ou conta"), window, cx));
            self.comando_editor.update(cx, |c, cx| c.set_placeholder(tr!("Comando do editor, ex.: subl -n"), window, cx));
            self.config_busca.update(cx, |c, cx| c.set_placeholder(tr!("Pesquisar configurações"), window, cx));
        }
        self.limpar_notificacoes(window.is_window_active(), cx);
        let toasts = self.render_toasts(&snap, cx);
        let form = self.render_form(window, cx);
        let clonar = self.render_clonar(window, cx);
        let menu = self.render_menu(window, cx);
        let meu_dia = self.render_meu_dia(window, cx);
        let todas_tarefas = self.render_todas_tarefas(window, cx);
        let historico = self.render_historico(window, cx);
        // as sessões nas abas do editor ficam com a IDE (`lugares.rs`); ela sabe se o painel de baixo está aberto (é ele
        // que recebe a aba arrastada; fechado, aparece a faixa "Painel de baixo")
        if let Some((_, ide)) = &self.ide
            && ide.read(cx).painel_aberto != self.painel_aberto
        {
            let aberto = self.painel_aberto;
            ide.update(cx, |i, cx| {
                i.painel_aberto = aberto;
                cx.notify();
            });
        }
        // o painel encaixado embaixo da IDE, e a janela solta: no lugar (no meio da área livre, até 920×719, encolhendo
        // com a janela), solta (arrastada ou redimensionada; pode ir por cima da barra lateral) ou na tela toda (abaixo
        // da barra de cima)
        self.altura_central = f32::from(janela.height) - ALTURA_TOPO - ALTURA_RODAPE - if self.feed_aberto { ALTURA_FEED } else { 0. };
        let painel = self.painel_aberto.then(|| (crate::painel::limitar_altura(self.altura_painel, self.altura_central), self.painel.read(cx).max));
        let caixa_conversa = self.solta_aberta.then(|| {
            let (largura, altura) = (f32::from(janela.width), f32::from(janela.height));
            let (max, solta) = {
                let c = self.solta.read(cx);
                (c.max, c.solta)
            };
            let caixa = if max {
                Caixa { x: 0., y: ALTURA_TOPO, w: largura, h: altura - ALTURA_TOPO }
            } else if let Some(b) = solta {
                crate::janela_movel::limitar(b, largura, altura, ALTURA_TOPO)
            } else {
                let lateral = if self.lateral_aberta { self.lateral_px() } else { 0. };
                let gaveta = if self.gaveta.is_some() || self.gaveta_sala.is_some() { crate::gaveta::LARGURA } else { 0. };
                let livre_w = (largura - lateral - gaveta).max(320.);
                let livre_h = (altura - ALTURA_TOPO - ALTURA_RODAPE).max(240.);
                let w = (livre_w - 32.).min(920.);
                let h = (livre_h - 32.).min(719.);
                Caixa { x: lateral + (livre_w - w) / 2., y: ALTURA_TOPO + ((livre_h - h) / 2.).min(120.), w, h }
            };
            self.solta.update(cx, |c, _| c.caixa_atual = caixa);
            (caixa, max)
        });
        // as Configurações fecharam com a captura de uma tecla (ou o menu dos atalhos) aberta: fecha junto
        if !self.config_aberta {
            self.editor_atalhos.update(cx, |e, cx| e.fechar_tudo(cx));
        }
        div()
            .track_focus(&self.foco)
            // Esc durante um arrasto cancela o arrasto: na captura, antes do terminal em foco (que mandaria o Esc ao Claude)
            .capture_key_down(cx.listener(|_, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && cx.has_active_drag() {
                    cx.stop_active_drag(window);
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.atalho(e, window, cx)))
            // arrastando a janela da conversa (pela barra ou por uma borda)
            .on_drag_move::<crate::janela_movel::Arrasto>(cx.listener(|this, e: &gpui::DragMoveEvent<crate::janela_movel::Arrasto>, window, cx| {
                let Some(p) = this.solta.read(cx).pegada else { return };
                let v = window.viewport_size();
                let caixa = crate::janela_movel::arrastar(&p, e.event.position, f32::from(v.width), f32::from(v.height), ALTURA_TOPO);
                this.solta.update(cx, |c, cx| {
                    c.solta = Some(caixa);
                    cx.notify();
                });
                cx.notify();
            }))
            // puxando a borda direita da barra lateral
            .on_drag_move::<larguras::ArrastoLateral>(cx.listener(|this, e: &gpui::DragMoveEvent<larguras::ArrastoLateral>, _, cx| this.puxar_lateral(e, cx)))
            // puxando a borda de cima do terminal encaixado
            .on_drag_move::<crate::painel::ArrastoPainel>(cx.listener(|this, e: &gpui::DragMoveEvent<crate::painel::ArrastoPainel>, _, cx| {
                let Some((y0, h0)) = this.pegada_painel else { return };
                let dy = f32::from(e.event.position.y) - y0;
                this.altura_painel = crate::painel::limitar_altura(h0 - dy, this.altura_central);
                cx.notify();
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.pegada_painel.take().is_some() {
                        this.gravar_interface();
                    }
                    let (pegada, solta) = {
                        let c = this.solta.read(cx);
                        (c.pegada.is_some(), c.solta)
                    };
                    if pegada {
                        this.solta.update(cx, |c, _| c.pegada = None);
                        if solta != this.caixa_salva {
                            this.caixa_salva = solta;
                            this.gravar_interface();
                        }
                    }
                }),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.janela)
            .font_family(SharedString::from(t.fontes.ui.clone()))
            .text_size(px(13.))
            .line_height(gpui::relative(1.45))
            .text_color(t.texto)
            .child(self.topo(&snap, agora, f32::from(janela.width), cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.lateral_aberta, |d| d.child(self.lateral(&snap, agora, cx)))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            // a janela estreita: a IDE fica dentro do espaço dela, sem passar por baixo da gaveta
                            .overflow_hidden()
                            // a IDE em cima (some com o painel maximizado) e o terminal encaixado embaixo
                            .when(!painel.is_some_and(|(_, max)| max), |d| {
                                d.child(div().flex_1().min_h_0().w_full().flex().child(match &self.ide {
                                    Some((_, ide)) => div().flex_1().min_w_0().h_full().child(ide.clone()).into_any_element(),
                                    None => self.centro(&snap, cx).into_any_element(),
                                }))
                            })
                            .children(painel.map(|(h, max)| {
                                div()
                                    .relative()
                                    .w_full()
                                    .when(max, |d| d.flex_1().min_h_0())
                                    .when(!max, |d| d.flex_none().h(px(h)))
                                    .child(self.painel.clone())
                                    // a borda de cima puxa a altura (guardada ao soltar)
                                    .when(!max, |d| {
                                        d.child(
                                            div()
                                                .id("painel:alca")
                                                .absolute()
                                                .top(px(-3.))
                                                .left_0()
                                                .right_0()
                                                .h(px(6.))
                                                .cursor(gpui::CursorStyle::ResizeUpDown)
                                                .on_mouse_down(
                                                    gpui::MouseButton::Left,
                                                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                                        this.pegada_painel = Some((f32::from(e.position.y), h));
                                                        cx.stop_propagation();
                                                    }),
                                                )
                                                .on_drag(crate::painel::ArrastoPainel, |_, _, _, cx| cx.new(|_| crate::janela_movel::Nada)),
                                        )
                                    })
                            })),
                    )
                    .children(self.render_gaveta(&snap, agora, window, cx)),
            )
            .when(self.feed_aberto, |d| d.child(self.painel_feed(&snap, agora, cx)))
            .child(self.rodape(&snap, cx))
            .children(self.render_pergunta_fechar(&t, cx))
            // a janela da conversa, com as alças de redimensionar nas bordas (fora da tela toda)
            .children(caixa_conversa.map(|(b, max)| {
                let c = self.solta.clone();
                let ide = self.ide.as_ref().map(|(_, i)| i.downgrade());
                div()
                    .id("janela-conversa")
                    .absolute()
                    .left(px(b.x))
                    .top(px(b.y))
                    .w(px(b.w))
                    .h(px(b.h))
                    // por cima da IDE: o que fica embaixo não recebe o mouse (nem a conversa arrastada pela barra dela)
                    .occlude()
                    .on_drag_move(move |ev: &gpui::DragMoveEvent<crate::ide::ArrastoAba>, _, cx| {
                        if ev.bounds.contains(&ev.event.position)
                            && let Some(ide) = ide.as_ref()
                        {
                            let _ = ide.update(cx, |i, cx| i.limpar_alvo(cx));
                        }
                    })
                    .child(self.solta.clone())
                    .when(!max, |d| {
                        d.children(crate::janela_movel::alcas("conversa", move |borda, mouse, _, cx| {
                            c.update(cx, |c, _| c.pegada = Some(crate::janela_movel::Pegada { mouse, caixa: c.caixa_atual, borda: Some(borda) }));
                        }))
                    })
            }))
            // as Configurações, no meio da janela por cima de tudo (um clique fora fecha)
            .when(self.config_aberta, |d| {
                let (f1, f2, f3, f4) = (cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade());
                let prefs = crate::preferencias::Preferencias::global(cx).clone();
                let todas = snap.meta.externos_mostrar_todas;
                // a busca das Configurações filtra também a lista dos atalhos ("ctrl+j")
                let de_fora = crate::configuracoes::filtro_dos_atalhos(self.config_busca.read(cx).value().as_ref());
                if self.editor_atalhos.read(cx).de_fora != de_fora {
                    self.editor_atalhos.update(cx, |e, _| e.de_fora = de_fora);
                }
                d.child(crate::configuracoes::render(
                    &t,
                    &prefs,
                    todas,
                    self.config_categoria,
                    &self.config_busca,
                    &self.volume,
                    &self.comando_editor,
                    &self.campos_outras_ias,
                    &self.editor_atalhos,
                    move |_, cx| {
                        let _ = f1.update(cx, |p: &mut Principal, cx| {
                            p.config_aberta = false;
                            cx.notify();
                        });
                    },
                    // a categoria clicada na barra lateral (a busca se limpa)
                    move |c, w, cx| {
                        let _ = f4.update(cx, |p: &mut Principal, cx| {
                            p.config_categoria = c;
                            p.config_busca.update(cx, |b, cx| b.set_value("", w, cx));
                            cx.notify();
                        });
                    },
                    move |_, cx| {
                        let _ = f2.update(cx, |p: &mut Principal, cx| {
                            let nova = !todas.unwrap_or(false);
                            p.escritorio.read(cx).no_nucleo(move |n| n.configurar_externos(nova));
                        });
                    },
                    // "Instalar" em Atualizações: fecha as Configurações; a confirmação (se houver sessões) vai no aviso
                    move |_, cx| {
                        let _ = f3.update(cx, |p: &mut Principal, cx| {
                            p.config_aberta = false;
                            p.pedir_instalar(cx);
                            cx.notify();
                        });
                    },
                    cx,
                ))
            })
            // a ajuda, no meio da janela
            .when(self.ajuda_aberta, |d| {
                let fraca = cx.entity().downgrade();
                d.child(crate::ajuda::render(
                    &t,
                    move |_, cx| {
                        let _ = fraca.update(cx, |p: &mut Principal, cx| {
                            p.ajuda_aberta = false;
                            cx.notify();
                        });
                    },
                    cx,
                ))
            })
            // o painel do Novo agente por cima de tudo; um clique fora dele fecha
            .when(self.novo.is_some(), |d| {
                let painel = {
                    let t2 = t.clone();
                    let mut novo = self.novo.take().expect("aberto");
                    let el = novo.render(
                        &snap,
                        agora,
                        &t2,
                        window,
                        cx,
                        |p: &mut Principal, pasta, window, cx| {
                            if let Some(n) = p.novo.as_mut() {
                                n.outra = pasta.is_none();
                                if pasta.is_some() {
                                    n.escolhida = pasta;
                                } else {
                                    n.focar_caminho(window, cx);
                                }
                            }
                            cx.notify();
                        },
                        |p: &mut Principal, w, cx| p.comecar_novo(w, cx),
                        |p: &mut Principal, cx| {
                            p.novo = None;
                            cx.notify();
                        },
                        |p: &mut Principal, acao, w, cx| p.acao_do_novo(acao, w, cx),
                        |p: &mut Principal, caminhos, cx| {
                            if let Some(n) = p.novo.as_mut() {
                                n.status = None;
                                n.juntar(&caminhos);
                            }
                            cx.notify();
                        },
                    );
                    self.novo = Some(novo);
                    el
                };
                d.child(
                    div()
                        .absolute()
                        .top(px(ALTURA_TOPO))
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.novo = None;
                            cx.notify();
                        })),
                )
                .child(painel)
            })
            // o popover das sessões de fora fica por cima de tudo; um clique fora dele fecha
            .when(self.externos_aberto, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(ALTURA_TOPO))
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.externos_aberto = false;
                            cx.notify();
                        })),
                )
                .child(self.popover_externos(&snap, agora, cx))
            })
            .children(meu_dia)
            .children(todas_tarefas)
            .children(historico)
            .children(self.historico_pasta.as_ref().map(|(h, _)| h.clone()))
            .children(toasts)
            .children(form)
            .children(clonar)
            .children(menu)
    }
}
