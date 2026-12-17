//! A vista do terminal: recebe a saída do programa, desenha a grade e devolve as teclas, a colagem, o mouse e o tamanho
//! como eventos para o dono mandar ao processo.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as PontoGrade, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use alacritty_terminal::term::search::Match;
use gpui::{
    AnyElement, AnyView, App, AppContext, BorderStyle, Bounds, ClipboardItem, ContentMask, Context, Corners, CursorStyle,
    DispatchPhase, Edges, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, InteractiveElement, IntoElement, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, ScrollDelta, ScrollEvent, ShapedLine,
    SharedString, StatefulInteractiveElement, StrikethroughStyle, Style, Styled, Subscription, Task, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, div, fill, point, px, quad, relative, size, svg, transparent_black,
};
use gpui::prelude::FluentBuilder;
use gpui_kit::component::input::{Input, InputEvent, InputState};

use crate::busca::{Busca, Opcoes};
use crate::caixas::{self, Canto, Peca};
use crate::colagem::Colagem;
use crate::cores::{Cores, com_alfa};
use crate::metricas::{self, BARRA_ROLAGEM, Celula};
use crate::motor::{Aviso, Motor};
use crate::mouse::{self, Acao, Botao};
use crate::teclas::{self, Atalho};

/// Espera antes de avisar o tamanho novo (o app original espera 120 ms para mandar ao servidor).
const ESPERA_TAMANHO: Duration = Duration::from_millis(120);
/// Linhas por linha de rolagem do GPUI (xterm.js `scrollSensitivity: 2.3`, perto do `multiplier=7.0` do foot: uma volta
/// da roda são 3 linhas do GPUI, ≈ 7 do terminal).
const SENSIBILIDADE_RODA: f32 = 2.3;
/// Menor altura da alça da barra de rolagem.
const ALCA_MINIMA: f32 = 20.0;
/// Espera antes de procurar de novo depois de saída nova (com a caixa da busca aberta): uma rajada de saída procura
/// uma vez só.
const ESPERA_BUSCA: Duration = Duration::from_millis(150);

/// O que o terminal avisa ao dono.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventoTerminal {
    /// Mandar ao processo (teclas, colagem, mouse e respostas às perguntas do programa).
    Entrada(String),
    /// Colunas e linhas que cabem agora (avisado 120 ms depois da última mudança).
    Tamanho { cols: u16, rows: u16 },
    /// Título pedido pelo programa (vazio: voltar ao padrão).
    Titulo(String),
    Sino,
    /// Clique num link: o texto (endereço da web ou caminho) e se é da web.
    Link { texto: String, web: bool },
    /// No modo "só a parte viva": quantas linhas ela tem mudou (`None` = sem parte viva: a tela aparece inteira). A
    /// altura em pixels sai de [`TerminalView::altura_viva`].
    ParteViva(Option<usize>),
}

/// A fonte do terminal. O app registra a família (a Lilex vem embutida no app); as reservas cobrem os símbolos que ela
/// não tem (o app original usa a JetBrainsMono Nerd Font).
#[derive(Clone, Debug, PartialEq)]
pub struct Fonte {
    pub familia: SharedString,
    pub tamanho: f32,
    /// Múltiplo da altura da letra (como o `lineHeight` do xterm.js).
    pub altura_linha: f32,
    pub reservas: Vec<String>,
}

impl Default for Fonte {
    fn default() -> Self {
        Fonte {
            familia: "Lilex".into(),
            tamanho: 13.0,
            altura_linha: 1.2,
            // depois da JetBrains, os símbolos do Claude Code (⏺ ⎿ ✻ ✳ ⏵ ⏸ ❯) em fontes de texto: sem elas, o substituto
            // automático pega a fonte de emoji e o ⏺ vira o ícone colorido de "gravar"
            // (no Windows, as do sistema: a Segoe UI Symbol tem as marcas em preto e branco)
            #[cfg(not(windows))]
            reservas: ["JetBrainsMono Nerd Font", "JetBrainsMono NF", "JetBrains Mono", "Adwaita Mono", "Noto Sans Symbols 2", "Noto Sans Symbols", "DejaVu Sans Mono"].map(String::from).to_vec(),
            #[cfg(windows)]
            reservas: ["JetBrainsMono Nerd Font", "JetBrainsMono NF", "JetBrains Mono", "Cascadia Mono", "Consolas", "Segoe UI Symbol"].map(String::from).to_vec(),
        }
    }
}

impl Fonte {
    fn font(&self, negrito: bool, italico: bool) -> Font {
        Font {
            family: self.familia.clone(),
            // a Lilex tem as ligaduras no `calt`; o xterm.js do app original não liga ligaduras
            features: FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)])),
            fallbacks: Some(FontFallbacks::from_fonts(self.reservas.clone())),
            weight: if negrito { FontWeight::BOLD } else { FontWeight::NORMAL },
            style: if italico { FontStyle::Italic } else { FontStyle::Normal },
        }
    }
}

/// Medidas do último quadro desenhado (para o mouse e o IME).
#[derive(Clone, Copy)]
struct Layout {
    area: Bounds<Pixels>,
    celula: Celula,
}

/// Diz se um texto da tela é um caminho que existe.
pub type ValidarCaminho = std::rc::Rc<dyn Fn(&str) -> bool>;

/// Grava a imagem colada (Ctrl+V com um print e sem texto) num arquivo e devolve o caminho dele, que vai colado no
/// terminal; None se não deu (o dono registra o erro). O dono escolhe a pasta.
pub type GravarImagem = std::rc::Rc<dyn Fn(&gpui::Image, &mut App) -> Option<std::path::PathBuf>>;

pub struct TerminalView {
    motor: Motor,
    cores: Cores,
    fonte: Fonte,
    foco: FocusHandle,
    layout: Option<Layout>,
    /// Tamanho já avisado ao dono (ou agendado).
    avisado: Option<(u16, u16)>,
    tarefa_tamanho: Option<Task<()>>,
    tarefa_sync: Option<Task<()>>,
    focado: bool,
    selecionando: bool,
    /// Botão apertado que foi relatado ao programa (o soltar vai também).
    botao_relatado: Option<Botao>,
    ultima_celula_mouse: Option<(usize, usize)>,
    resto_roda: f32,
    /// Arrastando a alça da barra de rolagem: distância do mouse ao topo da alça.
    arrasto_barra: Option<f32>,
    sobre: bool,
    sobre_barra: bool,
    /// Texto em composição no IME (Mozc, teclas mortas).
    marcado: Option<String>,
    /// O link sob o mouse: linha da tela, colunas (início e fim, inclusive), o texto e se é da web.
    link: Option<(usize, usize, usize, String, bool)>,
    /// Confere se um caminho escrito no terminal existe (o dono sabe a pasta da sessão); sem isso, só endereços.
    pub validar_caminho: Option<ValidarCaminho>,
    /// Grava a imagem colada; sem isso, colar uma imagem sozinha não faz nada.
    pub gravar_imagem: Option<GravarImagem>,
    /// Só a parte viva da tela do Claude Code (ver `claude.rs`), encostada embaixo; o resto da vista fica vazio (a
    /// conversa filtrada aparece ali). As linhas dela (refeitas a cada quadro) e a altura avisada ao dono.
    so_viva: bool,
    viva: Option<(usize, usize)>,
    altura_viva_avisada: Option<Option<usize>>,
    /// A resposta que o Claude está escrevendo, quando a parte viva começa nela (a primeira linha, sem o `● `).
    resposta_viva: Option<String>,
    /// A conversa filtrada já mostra o plano que espera aprovação: a caixa do plano sai da parte viva.
    sem_plano: bool,
    /// Com o programa pedindo o mouse (o Claude Code pede): o botão esquerdo apertado, ainda sem saber se é clique
    /// (vai ao programa, ou abre o link) ou arrasto (seleciona aqui). Célula, lado e quantos cliques.
    clique_pendente: Option<(usize, usize, Side, usize)>,
    /// A busca (Ctrl+F): o campo da caixa (criado na primeira vez e guardado com o último texto), se ela está aberta, as
    /// opções, os achados e a espera para procurar de novo depois da saída nova.
    campo_busca: Option<(Entity<InputState>, Subscription)>,
    busca_aberta: bool,
    opcoes_busca: Opcoes,
    busca: Busca,
    tarefa_busca: Option<Task<()>>,
}

impl EventEmitter<EventoTerminal> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}

impl TerminalView {
    pub fn new(cx: &mut Context<Self>, cores: Cores) -> Self {
        TerminalView {
            motor: Motor::novo(80, 24),
            cores,
            fonte: Fonte::default(),
            foco: cx.focus_handle(),
            layout: None,
            avisado: None,
            tarefa_tamanho: None,
            tarefa_sync: None,
            focado: false,
            selecionando: false,
            botao_relatado: None,
            ultima_celula_mouse: None,
            resto_roda: 0.0,
            arrasto_barra: None,
            so_viva: false,
            viva: None,
            altura_viva_avisada: None,
            resposta_viva: None,
            sem_plano: false,
            clique_pendente: None,
            sobre: false,
            sobre_barra: false,
            marcado: None,
            link: None,
            validar_caminho: None,
            gravar_imagem: None,
            campo_busca: None,
            busca_aberta: false,
            opcoes_busca: Opcoes::default(),
            busca: Busca::default(),
            tarefa_busca: None,
        }
    }

    // ------------------------------------------------------------------ API

    /// Saída do programa.
    pub fn alimentar(&mut self, dados: &[u8], cx: &mut Context<Self>) {
        let avisos = self.motor.alimentar(dados, &self.cores);
        self.tratar_avisos(avisos, cx);
        self.agendar_sync(cx);
        self.agendar_busca(cx);
        cx.notify();
    }

    /// Muda o tamanho da grade agora (por exemplo para o da sessão, antes de reproduzir a tela dela). No próximo quadro
    /// a grade volta a acompanhar o espaço do elemento e o tamanho é avisado de novo, mesmo que seja o mesmo.
    pub fn redimensionar_para(&mut self, cols: u16, rows: u16, cx: &mut Context<Self>) {
        self.motor.redimensionar(cols, rows);
        self.avisado = None;
        cx.notify();
    }

    /// Terminal novo, do mesmo tamanho (sem histórico nem modos), como o `reset()` do xterm.js.
    pub fn limpar(&mut self, cx: &mut Context<Self>) {
        self.motor.limpar();
        self.tarefa_sync = None;
        self.selecionando = false;
        self.botao_relatado = None;
        self.marcado = None;
        if self.busca_aberta {
            self.busca.refazer(&self.motor.term);
        }
        cx.notify();
    }

    /// "Limpar terminal" (o menu da aba): o histórico e a tela somem, menos a linha do prompt (ver
    /// [`crate::motor::Motor::limpar_tela`]).
    pub fn limpar_tela(&mut self, cx: &mut Context<Self>) {
        self.motor.limpar_tela();
        self.selecionando = false;
        self.marcado = None;
        cx.notify();
    }

    /// Cola como se fosse colado no terminal (entre colchetes quando o programa pediu).
    pub fn colar(&mut self, texto: &str, cx: &mut Context<Self>) {
        if texto.is_empty() {
            return;
        }
        let s = self.motor.colagem(texto);
        self.mandar_do_usuario(s, cx);
    }

    /// Roda o texto no programa, como o "Run Selected Text in Active Terminal" do VS Code: vai colado (entre colchetes
    /// quando o programa pediu, então as várias linhas entram juntas) e depois o Enter.
    pub fn rodar(&mut self, texto: &str, cx: &mut Context<Self>) {
        let s = self.motor.para_rodar(texto);
        self.mandar_do_usuario(s, cx);
    }

    /// Cola o que a área de transferência tem (ver [`crate::colagem`]): arquivos copiados viram os caminhos, texto vai
    /// como está e uma imagem sozinha é gravada pelo dono e vai o caminho. Falso se não colou nada.
    pub fn colar_da_area(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else { return false };
        let texto = match crate::colagem::o_que_colar(&item) {
            Colagem::Caminhos(c) => crate::colagem::texto_dos_caminhos(&c),
            Colagem::Texto(t) => t,
            Colagem::Imagem(img) => {
                let Some(gravar) = self.gravar_imagem.clone() else { return false };
                let Some(p) = gravar(&img, cx) else { return false };
                crate::colagem::texto_dos_caminhos(&[p])
            }
            Colagem::Nada => return false,
        };
        self.colar(&texto, cx);
        true
    }

    pub fn definir_cores(&mut self, cores: Cores, cx: &mut Context<Self>) {
        self.cores = cores;
        cx.notify();
    }

    pub fn cores(&self) -> &Cores {
        &self.cores
    }

    pub fn definir_fonte(&mut self, fonte: Fonte, cx: &mut Context<Self>) {
        self.fonte = fonte;
        cx.notify();
    }

    pub fn fonte(&self) -> &Fonte {
        &self.fonte
    }

    /// Colunas e linhas atuais da grade.
    pub fn tamanho(&self) -> (u16, u16) {
        (self.motor.cols(), self.motor.linhas())
    }

    /// Texto de uma linha da tela visível (0 = a de cima).
    pub fn linha_visivel(&self, i: usize) -> String {
        self.motor.linha_visivel(i)
    }

    /// As últimas `n` linhas de texto (o histórico e a tela, sem as cores e sem as em branco do fim).
    pub fn ultimas_linhas(&self, n: usize) -> Vec<String> {
        self.motor.ultimas_linhas(n)
    }

    /// A tela visível tem algum texto (o shell já escreveu o prompt)?
    pub fn tem_texto(&self) -> bool {
        (0..self.motor.linhas() as usize).any(|i| !self.motor.linha_visivel(i).is_empty())
    }

    pub fn texto_selecionado(&self) -> Option<String> {
        self.motor.term.selection_to_string().filter(|s| !s.is_empty())
    }

    /// Os modos que o programa ligou (colagem entre colchetes, mouse, tela alternativa…).
    pub fn modo(&self) -> TermMode {
        *self.motor.term.mode()
    }

    pub fn focar(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.foco, cx);
    }

    /// Mostra só a parte viva da tela do Claude Code, encostada embaixo (o dono põe a conversa filtrada por cima do
    /// resto). O tamanho do terminal não muda: o Claude não redesenha nada ao trocar de modo.
    pub fn so_parte_viva(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.so_viva != on {
            self.so_viva = on;
            self.motor.term.selection = None;
            self.motor.term.scroll_display(Scroll::Bottom);
            self.viva = if on { crate::claude::parte_viva_com(&self.motor.term, self.sem_plano) } else { None };
            self.altura_viva_avisada = None;
            self.resposta_viva = None;
            cx.notify();
        }
    }

    /// A conversa filtrada mostra (ou deixou de mostrar) o plano que espera aprovação: com ele lá, a parte viva fica só
    /// com a pergunta e as opções do Claude.
    pub fn plano_na_conversa(&mut self, sim: bool, cx: &mut Context<Self>) {
        if self.sem_plano != sim {
            self.sem_plano = sim;
            cx.notify();
        }
    }

    /// A resposta que o Claude está escrevendo e que a parte viva mostra (a primeira linha dela, sem o `● `): a conversa
    /// filtrada esconde a mesma resposta do transcript enquanto ela aparece aqui.
    pub fn resposta_ao_vivo(&self) -> Option<&str> {
        self.resposta_viva.as_deref().filter(|_| self.so_viva)
    }

    /// A altura da parte viva em pixels (no modo "só a parte viva"; `None` sem ela).
    /// É a distância do topo dela até o fim da vista: as linhas dela mais a sobra de baixo (a vista quase nunca é um
    /// número inteiro de linhas, e as linhas vivas ficam encostadas na última linha inteira, não no fim da vista).
    pub fn altura_viva(&self) -> Option<f32> {
        let (a, b) = self.viva?;
        let l = self.layout?;
        let linhas = self.motor.linhas() as usize;
        let n = (b + 1 - a).min(linhas);
        Some(f32::from(l.area.size.height) - (linhas - n) as f32 * l.celula.altura)
    }

    /// As linhas da vista que aparecem (as de cima ficam vazias no modo "só a parte viva").
    fn faixa_viva(&self) -> Option<(usize, usize, usize)> {
        let (a, b) = self.viva.filter(|_| self.so_viva)?;
        let linhas = self.motor.linhas() as usize;
        let n = (b + 1 - a).min(linhas);
        Some((a, n, linhas - n))
    }

    /// A linha da grade que aparece na linha `linha` da vista.
    fn linha_grade(&self, linha: usize) -> Option<Line> {
        match self.faixa_viva() {
            Some((a, n, desloc)) => (linha >= desloc && linha - desloc < n).then(|| Line((a + linha - desloc) as i32)),
            None => Some(Line(linha as i32 - self.motor.term.grid().display_offset() as i32)),
        }
    }

    /// Em que linha da vista aparece a linha `l` da grade.
    fn vista_da_linha(&self, l: Line) -> Option<usize> {
        let linhas = self.motor.linhas() as usize;
        match self.faixa_viva() {
            Some((a, n, desloc)) => (l.0 >= a as i32 && ((l.0 as usize) - a) < n).then(|| desloc + l.0 as usize - a),
            None => {
                let v = l.0 + self.motor.term.grid().display_offset() as i32;
                (v >= 0 && (v as usize) < linhas).then_some(v as usize)
            }
        }
    }

    /// Quanto dá para rolar acima do fim e quanto está rolado (nada no modo "só a parte viva").
    fn rolagem(&self) -> (usize, usize) {
        if self.faixa_viva().is_some() {
            return (0, 0);
        }
        let g = self.motor.term.grid();
        (g.history_size(), g.display_offset())
    }

    /// Rola `n` linhas (positivo = para cima, para o histórico).
    fn rolar(&mut self, n: i32) {
        if self.faixa_viva().is_none() {
            self.motor.term.scroll_display(Scroll::Delta(n));
        }
    }

    // ------------------------------------------------------------------ busca (Ctrl+F)

    /// A caixa da busca está aberta?
    pub fn busca_aberta(&self) -> bool {
        self.busca_aberta
    }

    /// "N de M" da busca aberta (ver [`Busca::contagem`]).
    pub fn contagem_busca(&self) -> Option<(usize, usize, bool)> {
        self.busca.contagem().filter(|_| self.busca_aberta)
    }

    /// Abre a caixa da busca no canto de cima, com o foco no campo e o texto dele selecionado. A seleção de uma linha
    /// só no terminal vira o texto procurado, como no VS Code. Aberta, procura de novo.
    pub fn abrir_busca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let campo = match &self.campo_busca {
            Some((c, _)) => c.clone(),
            None => {
                let campo = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Buscar")));
                let sub = cx.subscribe_in(&campo, window, |v: &mut Self, c, ev: &InputEvent, _, cx| match ev {
                    // só o texto novo procura de novo (o Enter também avisa mudança, com o mesmo texto)
                    InputEvent::Change if c.read(cx).value().as_ref() != v.busca.termo() => v.buscar_de_novo(cx),
                    InputEvent::PressEnter { shift, .. } => v.ir_ao_achado(!*shift, cx),
                    _ => {}
                });
                self.campo_busca = Some((campo.clone(), sub));
                campo
            }
        };
        if let Some(s) = self.texto_selecionado().filter(|s| !s.contains('\n') && !s.trim().is_empty()) {
            campo.update(cx, |c, cx| c.set_value(s, window, cx));
        }
        campo.update(cx, |c, cx| {
            c.focus(window, cx);
            c.select_all(window, cx);
        });
        self.busca_aberta = true;
        self.buscar_de_novo(cx);
    }

    /// Abre a caixa da busca já procurando `termo` (o exemplo usa, para a foto).
    pub fn buscar(&mut self, termo: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.abrir_busca(window, cx);
        if let Some((c, _)) = &self.campo_busca {
            c.update(cx, |c, cx| c.set_value(termo.to_string(), window, cx));
        }
        self.buscar_de_novo(cx);
    }

    /// Fecha a caixa e devolve o foco ao terminal (o texto fica para a próxima vez).
    pub fn fechar_busca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busca_aberta = false;
        self.busca.limpar();
        self.tarefa_busca = None;
        window.focus(&self.foco, cx);
        cx.notify();
    }

    /// O texto do campo ou as opções mudaram: procura de novo a partir da parte à vista.
    fn buscar_de_novo(&mut self, cx: &mut Context<Self>) {
        let termo = self.campo_busca.as_ref().map(|(c, _)| c.read(cx).value().to_string()).unwrap_or_default();
        self.busca.definir(&termo, self.opcoes_busca, &self.motor.term);
        self.mostrar_achado();
        cx.notify();
    }

    fn alternar_opcao(&mut self, regex: bool, cx: &mut Context<Self>) {
        if regex {
            self.opcoes_busca.regex = !self.opcoes_busca.regex;
        } else {
            self.opcoes_busca.maiusculas = !self.opcoes_busca.maiusculas;
        }
        self.buscar_de_novo(cx);
    }

    /// Enter (o próximo, para cima) e Shift+Enter (o anterior, para baixo); rola até ele.
    fn ir_ao_achado(&mut self, proximo: bool, cx: &mut Context<Self>) {
        if proximo {
            self.busca.proximo();
        } else {
            self.busca.anterior();
        }
        self.mostrar_achado();
        cx.notify();
    }

    /// Rola o histórico até o achado atual, no meio da vista, se ele não aparece inteiro.
    fn mostrar_achado(&mut self) {
        if self.faixa_viva().is_some() {
            return;
        }
        let Some(m) = self.busca.atual().cloned() else { return };
        let linhas = self.motor.linhas() as i32;
        let g = self.motor.term.grid();
        let desloc = g.display_offset() as i32;
        let a_vista = |l: Line| (0..linhas).contains(&(l.0 + desloc));
        if a_vista(m.start().line) && a_vista(m.end().line) {
            return;
        }
        let alvo = (linhas / 2 - m.start().line.0).clamp(0, g.history_size() as i32);
        self.motor.term.scroll_display(Scroll::Delta(alvo - desloc));
    }

    /// Saída nova (ou tamanho novo) com a caixa aberta: procura de novo depois de um respiro, ficando no mesmo achado.
    fn agendar_busca(&mut self, cx: &mut Context<Self>) {
        if !self.busca_aberta || self.busca.termo().is_empty() || self.tarefa_busca.is_some() {
            return;
        }
        self.tarefa_busca = Some(cx.spawn(async move |este, cx| {
            cx.background_executor().timer(ESPERA_BUSCA).await;
            let _ = este.update(cx, |v, cx| {
                v.tarefa_busca = None;
                if v.busca_aberta {
                    v.busca.refazer(&v.motor.term);
                    cx.notify();
                }
            });
        }));
    }

    /// Os achados que aparecem nas linhas `topo..=base` da grade e se cada um é o atual.
    fn achados_a_vista(&self, topo: Line, base: Line) -> Vec<(Match, bool)> {
        if !self.busca_aberta || self.faixa_viva().is_some() {
            return Vec::new();
        }
        let atual = self.busca.atual();
        self.busca.achados().iter().filter(|m| m.end().line >= topo && m.start().line <= base).map(|m| (m.clone(), Some(m) == atual)).collect()
    }

    // ------------------------------------------------------------------ por dentro

    fn tratar_avisos(&mut self, avisos: Vec<Aviso>, cx: &mut Context<Self>) {
        for a in avisos {
            cx.emit(match a {
                Aviso::Entrada(s) => EventoTerminal::Entrada(s),
                Aviso::Titulo(t) => EventoTerminal::Titulo(t),
                Aviso::Sino => EventoTerminal::Sino,
                Aviso::Copiar(t) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                    continue;
                }
            });
        }
    }

    /// Atualização sincronizada aberta: se o programa não fechar até o prazo, o que chegou aparece assim mesmo.
    fn agendar_sync(&mut self, cx: &mut Context<Self>) {
        let Some(prazo) = self.motor.prazo_sync() else {
            self.tarefa_sync = None;
            return;
        };
        if self.tarefa_sync.is_some() {
            return;
        }
        let espera = prazo.saturating_duration_since(Instant::now()) + Duration::from_millis(1);
        self.tarefa_sync = Some(cx.spawn(async move |este, cx| {
            cx.background_executor().timer(espera).await;
            let _ = este.update(cx, |v, cx| {
                v.tarefa_sync = None;
                let avisos = v.motor.vencer_sync(&v.cores);
                v.tratar_avisos(avisos, cx);
                v.agendar_sync(cx);
                cx.notify();
            });
        }));
    }

    /// Entrada do usuário (tecla, colagem, IME): apaga a seleção e volta ao fim do histórico, como o xterm.js.
    fn mandar_do_usuario(&mut self, s: String, cx: &mut Context<Self>) {
        if s.is_empty() {
            return;
        }
        self.motor.term.selection = None;
        self.motor.term.scroll_display(Scroll::Bottom);
        cx.emit(EventoTerminal::Entrada(s));
        cx.notify();
    }

    fn tecla(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let t = &e.keystroke;
        let m = &t.modifiers;
        // os atalhos do terminal (os configurados no app; sem ele, os padrão)
        let atalho = match cx.try_global::<crate::AtalhosDoTerminal>().map(|a| a.0.clone()) {
            Some(f) => f(t, cx),
            None => teclas::atalho(t),
        };
        // Ctrl+F abre a busca, como no VS Code (que também toma o Ctrl+F do terminal: o programa não recebe o ^F; o
        // Ctrl+B, o Ctrl+→ e as setas andam igual no shell). Mostrando só a parte viva do Claude, a tela não aparece
        // inteira: o Ctrl+F segue para o dono (a busca da conversa filtrada, que está por cima)
        if atalho == Some(Atalho::Buscar) {
            if self.faixa_viva().is_none() {
                self.abrir_busca(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        // Esc com a caixa da busca aberta (e o foco no terminal) fecha a caixa; o Esc seguinte vai ao programa
        if t.key == "escape" && self.busca_aberta && !m.control && !m.shift && !m.alt {
            self.fechar_busca(window, cx);
            cx.stop_propagation();
            return;
        }
        // Ctrl+C com texto selecionado copia (como no VS Code); sem seleção, segue para o programa (interromper)
        if t.key == "c" && m.control && !m.shift && !m.alt && !m.platform
            && let Some(s) = self.texto_selecionado()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(s));
            self.motor.term.selection = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if let Some(a) = atalho {
            match a {
                Atalho::Buscar => {}
                Atalho::Copiar => {
                    if let Some(s) = self.texto_selecionado() {
                        cx.write_to_clipboard(ClipboardItem::new_string(s));
                    }
                }
                Atalho::Colar => {
                    // Ctrl+V (no Windows) sem nada que colar segue para o programa, como no VS Code
                    if !self.colar_da_area(cx) && t.key == "v" && !m.shift {
                        self.mandar_do_usuario("\x16".into(), cx);
                    }
                }
                Atalho::PaginaAcima => self.rolar(self.motor.linhas() as i32 - 1),
                Atalho::PaginaAbaixo => self.rolar(-(self.motor.linhas() as i32 - 1)),
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.marcado.is_some() {
            return;
        }
        if let Some(s) = teclas::sequencia(t, *self.motor.term.mode()) {
            self.mandar_do_usuario(s, cx);
            cx.stop_propagation();
        }
    }

    /// Célula (coluna, linha da tela visível) sob o ponto, presa à grade, e o lado da célula.
    fn celula_em(&self, pos: Point<Pixels>) -> Option<(usize, usize, Side)> {
        let l = self.layout?;
        let x = f32::from(pos.x - l.area.origin.x) / l.celula.largura;
        let y = f32::from(pos.y - l.area.origin.y) / l.celula.altura;
        let cols = self.motor.cols() as usize;
        let linhas = self.motor.linhas() as usize;
        let col = (x.floor().max(0.0) as usize).min(cols.saturating_sub(1));
        let linha = (y.floor().max(0.0) as usize).min(linhas.saturating_sub(1));
        let lado = if x < 0.0 {
            Side::Left
        } else if x >= cols as f32 || x.fract() >= 0.5 {
            Side::Right
        } else {
            Side::Left
        };
        Some((col, linha, lado))
    }

    /// O texto de uma linha da tela e, para cada byte dele, a coluna da célula (os caracteres largos ocupam duas).
    fn texto_da_linha(&self, linha: usize) -> (String, Vec<usize>) {
        let grade = self.motor.term.grid();
        let Some(linha_grade) = self.linha_grade(linha) else { return (String::new(), Vec::new()) };
        let mut texto = String::new();
        let mut cols = Vec::new();
        for col in 0..grade.columns() {
            let cel = &grade[linha_grade][Column(col)];
            if cel.flags.contains(Flags::WIDE_CHAR_SPACER) || cel.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let c = if cel.c == '\0' { ' ' } else { cel.c };
            let ini = texto.len();
            texto.push(c);
            cols.extend(std::iter::repeat_n(col, texto.len() - ini));
        }
        (texto, cols)
    }

    /// O link sob o mouse (endereço da web, ou caminho que existe), com as colunas dele.
    fn link_em(&self, col: usize, linha: usize) -> Option<(usize, usize, usize, String, bool)> {
        if let Some(l) = self.link_osc8(col, linha) {
            return Some(l);
        }
        let (texto, cols) = self.texto_da_linha(linha);
        let byte = cols.iter().position(|c| *c == col)?;
        let a = crate::links::achados(&texto).into_iter().find(|a| byte >= a.ini && byte < a.fim)?;
        if !a.web && !self.validar_caminho.as_ref().is_some_and(|v| v(&a.texto)) {
            return None;
        }
        Some((linha, *cols.get(a.ini)?, *cols.get(a.fim.saturating_sub(1))?, a.texto, a.web))
    }

    /// Link OSC 8 (o programa marcou o texto com o endereço): `file://` vira caminho (abre na IDE, se for do
    /// projeto), `http(s)://` abre no navegador. O link cobre as células vizinhas com o mesmo endereço.
    fn link_osc8(&self, col: usize, linha: usize) -> Option<(usize, usize, usize, String, bool)> {
        let grade = self.motor.term.grid();
        let linha_grade = self.linha_grade(linha)?;
        let cols = grade.columns();
        let h = grade[linha_grade][Column(col)].hyperlink()?;
        let mesmo = |c: usize| grade[linha_grade][Column(c)].hyperlink().as_ref() == Some(&h);
        let (mut ini, mut fim) = (col, col);
        while ini > 0 && mesmo(ini - 1) {
            ini -= 1;
        }
        while fim + 1 < cols && mesmo(fim + 1) {
            fim += 1;
        }
        let uri = h.uri();
        if let Some(resto) = uri.strip_prefix("file://") {
            // file://máquina/caminho ou file:///caminho
            let caminho = if resto.starts_with('/') { resto } else { &resto[resto.find('/')?..] };
            let mut caminho = crate::links::decodificar_url(caminho);
            // file:///C:/x no Windows: o caminho é C:/x
            if cfg!(windows) && caminho.as_bytes().get(2) == Some(&b':') && caminho.starts_with('/') {
                caminho.remove(0);
            }
            if !self.validar_caminho.as_ref().is_some_and(|v| v(&caminho)) {
                return None;
            }
            return Some((linha, ini, fim, caminho, false));
        }
        (uri.starts_with("http://") || uri.starts_with("https://")).then(|| (linha, ini, fim, uri.to_string(), true))
    }

    fn ponto_da_grade(&self, col: usize, linha: usize) -> PontoGrade {
        // sem linha ali (a lista filtrada é mais curta que a tela): a última que aparece
        let l = self.linha_grade(linha).or_else(|| (0..linha).rev().find_map(|i| self.linha_grade(i))).unwrap_or(Line(0));
        PontoGrade::new(l, Column(col))
    }

    /// Geometria da barra de rolagem: (topo da alça, altura da alça, altura da trilha), em pixels a partir do topo.
    fn alca(&self) -> Option<(f32, f32, f32)> {
        let l = self.layout?;
        let (historico, desloc) = self.rolagem();
        if historico == 0 {
            return None;
        }
        let linhas = self.motor.linhas() as usize;
        let trilha = f32::from(l.area.size.height);
        let total = (historico + linhas) as f32;
        let altura = (linhas as f32 / total * trilha).max(ALCA_MINIMA).min(trilha);
        let fracao = (historico - desloc) as f32 / historico as f32;
        Some((fracao * (trilha - altura), altura, trilha))
    }

    fn na_barra(&self, pos: Point<Pixels>) -> bool {
        let Some(l) = self.layout else { return false };
        self.alca().is_some() && pos.x >= l.area.origin.x + l.area.size.width - px(BARRA_ROLAGEM) && l.area.contains(&pos)
    }

    fn arrastar_barra(&mut self, y: Pixels, desde: f32) {
        let (Some(l), Some((_, altura, trilha))) = (self.layout, self.alca()) else { return };
        let (hist, atual) = self.rolagem();
        let historico = hist as f32;
        let topo = (f32::from(y - l.area.origin.y) - desde).clamp(0.0, (trilha - altura).max(0.0));
        let fracao = if trilha > altura { topo / (trilha - altura) } else { 1.0 };
        let alvo = (historico - (fracao * historico).round()).clamp(0.0, historico) as i32;
        self.rolar(alvo - atual as i32);
    }

    /// Manda o mouse ao programa. `linha` é a linha da VISTA; o programa conta as linhas da tela dele: no modo "só a parte
    /// viva" a vista mostra um pedaço da tela encostado embaixo (as linhas em branco de baixo da tela não aparecem), e
    /// rolado para o histórico a vista começa acima da tela. Sem converter, o Claude marcava a opção abaixo do ponteiro.
    fn relatar(&mut self, botao: Botao, acao: Acao, col: usize, linha: usize, mods: gpui::Modifiers, cx: &mut Context<Self>) {
        let linha = self.ponto_da_grade(col, linha).line.0.max(0) as usize;
        if let Some(s) = mouse::relato(botao, acao, col, linha, mods, *self.motor.term.mode()) {
            cx.emit(EventoTerminal::Entrada(s));
        }
    }

    fn mouse_baixo(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.foco, cx);
        // botão do meio não cola nem vai ao programa (foot: primary-paste=none; o app original o engole)
        if e.button == MouseButton::Middle {
            return;
        }
        if e.button == MouseButton::Left && self.na_barra(e.position) {
            let (Some(l), Some((topo, altura, _))) = (self.layout, self.alca()) else { return };
            let y = f32::from(e.position.y - l.area.origin.y);
            let desde = if y >= topo && y <= topo + altura { y - topo } else { altura / 2.0 };
            self.arrasto_barra = Some(desde);
            self.arrastar_barra(e.position.y, desde);
            cx.notify();
            return;
        }
        let Some((col, linha, lado)) = self.celula_em(e.position) else { return };
        let modo = *self.motor.term.mode();
        // com o programa pedindo o mouse, o esquerdo fica indeciso: arrastar seleciona aqui, clicar num link abre o link,
        // clicar no resto vai ao programa (no soltar); clique duplo/triplo seleciona a palavra/linha aqui
        if mouse::relatando(modo) && !e.modifiers.shift && e.button == MouseButton::Left {
            if e.click_count >= 2 {
                let tipo = if e.click_count == 2 { SelectionType::Semantic } else { SelectionType::Lines };
                self.motor.term.selection = Some(Selection::new(tipo, self.ponto_da_grade(col, linha), lado));
                self.selecionando = true;
                self.clique_pendente = None;
            } else {
                self.motor.term.selection = None;
                self.clique_pendente = Some((col, linha, lado, 1));
            }
            cx.notify();
            return;
        }
        if mouse::relatando(modo) && !e.modifiers.shift {
            let botao = match e.button {
                MouseButton::Right => Botao::Direito,
                _ => return,
            };
            self.botao_relatado = Some(botao);
            self.ultima_celula_mouse = Some((col, linha));
            self.relatar(botao, Acao::Aperta, col, linha, e.modifiers, cx);
            return;
        }
        if e.button != MouseButton::Left {
            return;
        }
        let tipo = match e.click_count {
            0 | 1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        let ponto = self.ponto_da_grade(col, linha);
        self.motor.term.selection = Some(Selection::new(tipo, ponto, lado));
        self.selecionando = true;
        cx.notify();
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, sobre: bool, cx: &mut Context<Self>) {
        let sobre_barra = sobre && self.na_barra(e.position);
        if sobre != self.sobre || sobre_barra != self.sobre_barra {
            self.sobre = sobre;
            self.sobre_barra = sobre_barra;
            cx.notify();
        }
        if let Some(desde) = self.arrasto_barra {
            self.arrastar_barra(e.position.y, desde);
            cx.notify();
            return;
        }
        if let Some((col0, linha0, lado0, _)) = self.clique_pendente
            && e.pressed_button == Some(MouseButton::Left)
            && self.celula_em(e.position).is_some_and(|(c, l, _)| (c, l) != (col0, linha0))
        {
            self.clique_pendente = None;
            self.motor.term.selection = Some(Selection::new(SelectionType::Simple, self.ponto_da_grade(col0, linha0), lado0));
            self.selecionando = true;
        }
        if self.selecionando {
            let Some(l) = self.layout else { return };
            // arrastando para fora da grade: rola junto
            if e.position.y < l.area.origin.y {
                self.rolar(1);
            } else if e.position.y > l.area.origin.y + l.area.size.height {
                self.rolar(-1);
            }
            if let Some((col, linha, lado)) = self.celula_em(e.position) {
                let ponto = self.ponto_da_grade(col, linha);
                if let Some(s) = self.motor.term.selection.as_mut() {
                    s.update(ponto, lado);
                }
            }
            cx.notify();
            return;
        }
        let modo = *self.motor.term.mode();
        // o link sob o mouse (sublinhado; o clique nele abre, mesmo com o programa pedindo o mouse)
        let novo = if sobre && !sobre_barra {
            self.celula_em(e.position).and_then(|(col, linha, _)| self.link_em(col, linha))
        } else {
            None
        };
        if novo != self.link {
            self.link = novo;
            cx.notify();
        }
        if !mouse::relatando(modo) || !sobre {
            return;
        }
        let Some((col, linha, _)) = self.celula_em(e.position) else { return };
        if self.ultima_celula_mouse == Some((col, linha)) {
            return;
        }
        self.ultima_celula_mouse = Some((col, linha));
        let botao = self.botao_relatado.unwrap_or(Botao::Nenhum);
        self.relatar(botao, Acao::Move, col, linha, e.modifiers, cx);
    }

    fn mouse_cima(&mut self, e: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.arrasto_barra.take().is_some() {
            cx.notify();
            return;
        }
        if let Some((col, linha, _, _)) = self.clique_pendente.take()
            && e.button == MouseButton::Left
        {
            // clique sem arrastar: num link, abre; no resto, vai ao programa (aperta e solta)
            if let Some((_, _, _, texto, web)) = self.link_em(col, linha) {
                cx.emit(EventoTerminal::Link { texto, web });
            } else {
                self.relatar(Botao::Esquerdo, Acao::Aperta, col, linha, e.modifiers, cx);
                self.relatar(Botao::Esquerdo, Acao::Solta, col, linha, e.modifiers, cx);
            }
            cx.notify();
            return;
        }
        if self.selecionando && e.button == MouseButton::Left {
            self.selecionando = false;
            let vazia = self.motor.term.selection.as_ref().is_none_or(|s| s.is_empty());
            if vazia {
                self.motor.term.selection = None;
                // clique (sem arrastar) num link: abre
                let sob = self.celula_em(e.position).and_then(|(col, linha, _)| self.link_em(col, linha));
                if let Some((_, _, _, texto, web)) = sob {
                    cx.emit(EventoTerminal::Link { texto, web });
                }
            }
            cx.notify();
            return;
        }
        if let Some(botao) = self.botao_relatado.take() {
            let (col, linha) = self.celula_em(e.position).map(|(c, l, _)| (c, l)).or(self.ultima_celula_mouse).unwrap_or((0, 0));
            self.relatar(botao, Acao::Solta, col, linha, e.modifiers, cx);
        }
    }

    fn roda(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(l) = self.layout else { return };
        let linhas = match e.delta {
            ScrollDelta::Lines(p) => p.y * SENSIBILIDADE_RODA,
            ScrollDelta::Pixels(p) => f32::from(p.y) / l.celula.altura * SENSIBILIDADE_RODA,
        };
        if e.modifiers.shift {
            return;
        }
        self.resto_roda += linhas;
        let n = self.resto_roda.trunc();
        self.resto_roda -= n;
        let n = n as i32;
        if n == 0 {
            return;
        }
        let modo = *self.motor.term.mode();
        if mouse::relatando(modo) {
            let Some((col, linha, _)) = self.celula_em(e.position) else { return };
            let botao = if n > 0 { Botao::RodaCima } else { Botao::RodaBaixo };
            for _ in 0..n.unsigned_abs().min(50) {
                self.relatar(botao, Acao::Aperta, col, linha, e.modifiers, cx);
            }
            return;
        }
        if modo.contains(TermMode::ALT_SCREEN) && modo.contains(TermMode::ALTERNATE_SCROLL) {
            // tela alternativa sem mouse (sem histórico): a roda vira setas, como no xterm.js
            let letra = if n > 0 { 'A' } else { 'B' };
            let seta = if modo.contains(TermMode::APP_CURSOR) { format!("\x1bO{letra}") } else { format!("\x1b[{letra}") };
            cx.emit(EventoTerminal::Entrada(seta.repeat(n.unsigned_abs().min(200) as usize)));
            return;
        }
        self.rolar(n);
        cx.notify();
    }

    // ------------------------------------------------------------------ cores

    fn cor_nomeada(&self, n: NamedColor, cores_term: &Colors) -> Hsla {
        if let Some(rgb) = cores_term[n] {
            return de_rgb(rgb);
        }
        let i = n as usize;
        if i < 16 {
            return self.cores.ansi[i];
        }
        match n {
            NamedColor::Background => self.cores.fundo,
            NamedColor::Cursor => self.cores.cursor,
            NamedColor::DimBlack => self.cores.ansi[0],
            NamedColor::DimRed => self.cores.ansi[1],
            NamedColor::DimGreen => self.cores.ansi[2],
            NamedColor::DimYellow => self.cores.ansi[3],
            NamedColor::DimBlue => self.cores.ansi[4],
            NamedColor::DimMagenta => self.cores.ansi[5],
            NamedColor::DimCyan => self.cores.ansi[6],
            NamedColor::DimWhite => self.cores.ansi[7],
            _ => self.cores.texto,
        }
    }

    fn cor(&self, c: Color, cores_term: &Colors) -> Hsla {
        match c {
            Color::Named(n) => self.cor_nomeada(n, cores_term),
            Color::Indexed(i) => cores_term[i as usize].map(de_rgb).unwrap_or_else(|| self.cores.indice(i)),
            Color::Spec(rgb) => de_rgb(rgb),
        }
    }

    /// Cor do texto e do fundo (`None`: fundo transparente) de uma célula.
    fn cores_da_celula(&self, c: &Cell, cores_term: &Colors) -> (Hsla, Option<Hsla>) {
        let mut fg = self.cor(c.fg, cores_term);
        let mut bg = match c.bg {
            Color::Named(NamedColor::Background) => None,
            outra => Some(self.cor(outra, cores_term)),
        };
        if c.flags.contains(Flags::INVERSE) {
            let novo_fg = bg.unwrap_or(self.cores.fundo);
            bg = Some(fg);
            fg = novo_fg;
        }
        let apagado = c.flags.contains(Flags::DIM)
            || matches!(c.fg, Color::Named(n) if matches!(n, NamedColor::DimForeground | NamedColor::DimBlack | NamedColor::DimRed | NamedColor::DimGreen | NamedColor::DimYellow | NamedColor::DimBlue | NamedColor::DimMagenta | NamedColor::DimCyan | NamedColor::DimWhite));
        if apagado {
            // xterm.js: o texto apagado é desenhado com metade da opacidade
            fg = com_alfa(fg, fg.a * 0.5);
        }
        (fg, bg)
    }

    // ------------------------------------------------------------------ quadro

    fn montar_quadro(&mut self, bounds: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, cx: &mut Context<Self>) -> Quadro {
        let escala = window.scale_factor();
        let tamanho_fonte = px(self.fonte.tamanho);
        let sistema = window.text_system().clone();
        // regular, negrito, itálico, negrito itálico
        let fontes = [self.fonte.font(false, false), self.fonte.font(true, false), self.fonte.font(false, true), self.fonte.font(true, true)];
        let id = sistema.resolve_font(&fontes[0]);
        let avanco = sistema.advance(id, tamanho_fonte, 'W').map(|s| f32::from(s.width)).unwrap_or(self.fonte.tamanho * 0.6);
        let ascendente = f32::from(sistema.ascent(id, tamanho_fonte));
        let descendente = f32::from(sistema.descent(id, tamanho_fonte)).abs();
        let celula = metricas::celula(avanco, ascendente, descendente, self.fonte.altura_linha, escala);
        self.layout = Some(Layout { area: bounds, celula });
        crate::guardar_largura_celula(celula.largura);
        self.motor.celula_px = ((celula.largura * escala).round() as u16, (celula.altura * escala).round() as u16);

        // tamanho: a grade acompanha o espaço; o dono fica sabendo depois de um respiro
        if let Some((cols, rows)) = metricas::grade(f32::from(bounds.size.width), f32::from(bounds.size.height), &celula) {
            let antes = (self.motor.cols(), self.motor.linhas());
            self.motor.redimensionar(cols, rows);
            // as linhas quebram de novo no tamanho novo: os achados mudam de lugar
            if (self.motor.cols(), self.motor.linhas()) != antes {
                self.agendar_busca(cx);
            }
            if self.avisado != Some((cols, rows)) {
                self.avisado = Some((cols, rows));
                self.tarefa_tamanho = Some(cx.spawn(async move |este, cx| {
                    cx.background_executor().timer(ESPERA_TAMANHO).await;
                    let _ = este.update(cx, |_, cx| cx.emit(EventoTerminal::Tamanho { cols, rows }));
                }));
            }
        }

        let largura = celula.largura;
        let altura = celula.altura;
        // a linha de base onde o xterm.js põe a letra, menos onde o GPUI poria numa linha da altura da célula
        let base_xterm = celula.topo_letra + celula.altura_letra - descendente;
        let base_gpui = (altura - ascendente - descendente) / 2.0 + ascendente;
        let desloc_y = base_xterm - base_gpui;
        let origem = bounds.origin;
        let pos = |col: usize, linha: usize| point(origem.x + px(col as f32 * largura), origem.y + px(linha as f32 * altura));

        let focado = self.focado;
        let mut q = Quadro {
            hitbox,
            fundos_px: Vec::new(),
            achados_px: Vec::new(),
            selecao_px: Vec::new(),
            contorno_atual: Vec::new(),
            cursor: None,
            textos: Vec::new(),
            caixas: Vec::new(),
            marcado: None,
            barra: None,
            cor_cursor: self.cores.cursor,
            altura_linha: px(altura),
            relatando: mouse::relatando(*self.motor.term.mode()),
            link: self.link.as_ref().map(|(linha, ini, fim, _, _)| {
                let o = pos(*ini, *linha);
                (Bounds::new(point(o.x, o.y + px(altura - 2.0)), size(px((fim + 1 - ini) as f32 * largura), px(1.0))), self.cores.texto)
            }),
        };
        let cor_selecao = if self.cores.selecao.a >= 1.0 { com_alfa(self.cores.selecao, 0.3) } else { self.cores.selecao };
        // os achados da busca na cor da seleção: os outros mais claros, o atual mais forte e com o contorno da cor cheia
        let selecao_cheia = Hsla { a: 1.0, ..self.cores.selecao };
        let (cor_achado, cor_atual) = (com_alfa(selecao_cheia, 0.3), com_alfa(selecao_cheia, 0.65));

        // só a parte viva do Claude: as linhas dela, refeitas a cada quadro (a tela muda o tempo todo); a altura vai ao
        // dono quando muda (ele encaixa a conversa filtrada em cima)
        if self.so_viva {
            self.viva = crate::claude::parte_viva_com(&self.motor.term, self.sem_plano);
            let altura = self.viva.map(|(a, b)| b + 1 - a);
            let resposta = self.viva.and_then(|(a, _)| crate::claude::resposta_ao_vivo(&self.motor.term, a));
            if self.altura_viva_avisada != Some(altura) || self.resposta_viva != resposta {
                self.altura_viva_avisada = Some(altura);
                self.resposta_viva = resposta;
                cx.emit(EventoTerminal::ParteViva(altura));
            }
        }
        let term = &self.motor.term;
        let conteudo = term.renderable_content();
        let cursor = conteudo.cursor;
        let cursor_vista = self.vista_da_linha(cursor.point.line).map_or(-1, |v| v as i32);
        let linhas_tela = term.screen_lines() as i32;
        let grade = term.grid();
        let cols_grade = grade.columns();
        let linhas_da_vista: Vec<(i32, Line)> = (0..linhas_tela).filter_map(|v| self.linha_grade(v as usize).map(|l| (v, l))).collect();
        let mostra_cursor = cursor.shape != CursorShape::Hidden && (0..linhas_tela).contains(&cursor_vista) && self.marcado.is_none();
        let bloco_cheio = mostra_cursor && focado && cursor.shape == CursorShape::Block;
        let selecao = conteudo.selection;
        let cores_term = conteudo.colors;
        let achados = match (linhas_da_vista.first(), linhas_da_vista.last()) {
            (Some((_, topo)), Some((_, base))) => self.achados_a_vista(*topo, *base),
            _ => Vec::new(),
        };

        let mut fundos: Vec<Faixa> = Vec::new();
        let mut achado_faixas: Vec<Faixa> = Vec::new();
        let mut atual_faixas: Vec<Faixa> = Vec::new();
        let mut selecao_faixas: Vec<Faixa> = Vec::new();
        let mut lote: Option<Lote> = None;
        let mut linha_atual = -1;
        let mut largura_cursor = 1;
        for (linha_vista, linha_grade) in linhas_da_vista {
            for col in 0..cols_grade {
                let ponto = PontoGrade::new(linha_grade, Column(col));
                if linha_vista != linha_atual {
                    if let Some(l) = lote.take() {
                        l.fechar(&fontes, tamanho_fonte, largura, desloc_y, &pos, window, &mut q);
                    }
                    linha_atual = linha_vista;
                }
                let linha = linha_vista as usize;
                let c: &Cell = &grade[linha_grade][Column(col)];
                let flags = c.flags;
                if flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                let largo = flags.contains(Flags::WIDE_CHAR);
                let celulas = if largo { 2 } else { 1 };
                let (mut fg, bg) = self.cores_da_celula(c, cores_term);
                let selecionada = selecao.is_some_and(|s| s.contains(ponto));
                if selecionada && let Some(t) = self.cores.selecao_texto {
                    fg = t;
                }
                let no_cursor = mostra_cursor && linha_vista == cursor_vista && col == cursor.point.column.0;
                if no_cursor {
                    largura_cursor = celulas;
                    if bloco_cheio {
                        fg = self.cores.cursor_texto;
                    }
                }
                if let Some(bg) = bg {
                    juntar(&mut fundos, linha, col, celulas, bg);
                }
                if selecionada {
                    juntar(&mut selecao_faixas, linha, col, celulas, cor_selecao);
                }
                match achados.iter().find(|(m, _)| m.contains(&ponto)) {
                    Some((_, true)) => {
                        juntar(&mut achado_faixas, linha, col, celulas, cor_atual);
                        juntar(&mut atual_faixas, linha, col, celulas, selecao_cheia);
                        if let Some(t) = self.cores.selecao_texto {
                            fg = t;
                        }
                    }
                    Some((_, false)) => juntar(&mut achado_faixas, linha, col, celulas, cor_achado),
                    None => {}
                }
                if flags.intersects(Flags::HIDDEN | Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                let decorada = flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT);
                let zero = c.zerowidth().filter(|z| !z.is_empty());
                if (c.c == ' ' || c.c == '\t') && zero.is_none() && !decorada {
                    // espaço sem enfeite: entra no lote aberto (mantém as posições) sem quebrá-lo
                    if let Some(l) = lote.as_mut()
                        && l.col_fim() == col
                    {
                        l.texto.push(' ');
                        l.cols += 1;
                    }
                    continue;
                }
                let estilo = Estilo {
                    cor: fg,
                    negrito: flags.contains(Flags::BOLD),
                    italico: flags.contains(Flags::ITALIC),
                    sublinhado: if flags.contains(Flags::UNDERCURL) {
                        Some(true)
                    } else if flags.intersects(Flags::ALL_UNDERLINES) {
                        Some(false)
                    } else {
                        None
                    },
                    cor_sublinhado: c.underline_color().map(|u| self.cor(u, cores_term)),
                    riscado: flags.contains(Flags::STRIKEOUT),
                };
                if let Some(pecas) = caixas::pecas(c.c, largura, altura, escala) {
                    if let Some(l) = lote.take() {
                        l.fechar(&fontes, tamanho_fonte, largura, desloc_y, &pos, window, &mut q);
                    }
                    let o = pos(col, linha);
                    for p in pecas {
                        q.caixas.push((o, p, fg));
                    }
                    continue;
                }
                let continua = lote.as_ref().is_some_and(|l| !largo && l.estilo == estilo && l.col_fim() == col && !l.largo);
                if !continua {
                    if let Some(l) = lote.take() {
                        l.fechar(&fontes, tamanho_fonte, largura, desloc_y, &pos, window, &mut q);
                    }
                    lote = Some(Lote { linha, col, cols: 0, texto: String::new(), estilo, largo });
                }
                let l = lote.as_mut().expect("lote aberto");
                l.texto.push(c.c);
                if let Some(z) = zero {
                    l.texto.extend(z.iter());
                }
                l.cols += celulas;
                if largo {
                    // caractere largo: sozinho, na posição dele (sem forçar a largura de uma célula)
                    if let Some(l) = lote.take() {
                        l.fechar(&fontes, tamanho_fonte, largura, desloc_y, &pos, window, &mut q);
                    }
                }
            }
        }
        if let Some(l) = lote.take() {
            l.fechar(&fontes, tamanho_fonte, largura, desloc_y, &pos, window, &mut q);
        }

        // cursor
        if mostra_cursor {
            let o = pos(cursor.point.column.0, cursor_vista as usize);
            let l = px(largura * largura_cursor as f32);
            let a = px(altura);
            let fino = px(1.0 / escala.max(1.0) * escala.round().max(1.0));
            let caixa = Bounds::new(o, size(l, a));
            q.cursor = Some(if !focado || cursor.shape == CursorShape::HollowBlock {
                CursorPintura::Contorno(caixa, fino)
            } else {
                match cursor.shape {
                    CursorShape::Beam => CursorPintura::Cheio(Bounds::new(o, size(fino, a))),
                    CursorShape::Underline => CursorPintura::Cheio(Bounds::new(point(o.x, o.y + a - fino), size(l, fino))),
                    _ => CursorPintura::Cheio(caixa),
                }
            });
        }

        // composição do IME, sublinhada, na posição do cursor
        if let Some(texto) = self.marcado.clone().filter(|t| !t.is_empty()) {
            let linha = cursor_vista.clamp(0, linhas_tela - 1) as usize;
            let o = pos(cursor.point.column.0, linha);
            let run = TextRun {
                len: texto.len(),
                font: self.fonte.font(false, false),
                color: self.cores.texto,
                background_color: None,
                underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(self.cores.texto), wavy: false }),
                strikethrough: None,
            };
            let forma = window.text_system().shape_line(texto.into(), tamanho_fonte, &[run], None);
            q.marcado = Some((point(o.x, o.y + px(desloc_y)), forma));
        }

        // barra de rolagem: só quando dá para rolar e com o mouse em cima (ou fora do fim)
        if let Some((topo, alt, _)) = self.alca() {
            let visivel = self.sobre || self.arrasto_barra.is_some() || self.rolagem().1 > 0;
            if visivel {
                let x = bounds.origin.x + bounds.size.width - px(BARRA_ROLAGEM);
                let caixa = Bounds::new(point(x, bounds.origin.y + px(topo)), size(px(BARRA_ROLAGEM), px(alt)));
                let cor = if self.sobre_barra || self.arrasto_barra.is_some() { self.cores.barra_hover } else { self.cores.barra };
                q.barra = Some((caixa, cor));
            }
        }

        // fundos e seleção: das colunas/linhas para pixels
        let para_px = |v: &[Faixa]| {
            v.iter()
                .map(|f| (Bounds::new(pos(f.col, f.linha), size(px(largura * f.cols as f32), px(altura))), f.cor))
                .collect::<Vec<_>>()
        };
        q.fundos_px = para_px(&fundos);
        q.selecao_px = para_px(&selecao_faixas);
        q.achados_px = para_px(&achado_faixas);
        q.contorno_atual = para_px(&atual_faixas);
        q
    }
}

fn de_rgb(rgb: alacritty_terminal::vte::ansi::Rgb) -> Hsla {
    crate::cores::rgb(((rgb.r as u32) << 16) | ((rgb.g as u32) << 8) | rgb.b as u32)
}

/// Um pedaço de fundo (ou de seleção) numa linha, em células.
struct Faixa {
    linha: usize,
    col: usize,
    cols: usize,
    cor: Hsla,
}

fn juntar(v: &mut Vec<Faixa>, linha: usize, col: usize, cols: usize, cor: Hsla) {
    if let Some(f) = v.last_mut()
        && f.linha == linha
        && f.col + f.cols == col
        && f.cor == cor
    {
        f.cols += cols;
        return;
    }
    v.push(Faixa { linha, col, cols, cor });
}

#[derive(Clone, PartialEq)]
struct Estilo {
    cor: Hsla,
    negrito: bool,
    italico: bool,
    /// `Some(ondulado)`.
    sublinhado: Option<bool>,
    cor_sublinhado: Option<Hsla>,
    riscado: bool,
}

/// Células seguidas de uma linha com o mesmo estilo, desenhadas de uma vez.
struct Lote {
    linha: usize,
    col: usize,
    cols: usize,
    texto: String,
    estilo: Estilo,
    largo: bool,
}

/// Emoji de apresentação colorida (Emoji_Presentation=Yes: ✅ ❌ ⏳ 🔐…), sempre de largura dupla. Esses vão para a
/// fonte de emoji; os símbolos de texto (⏺ ⎿ ✻ ⏵ ❯), para as fontes de texto das reservas.
pub fn emoji_colorido(c: char) -> bool {
    let u = c as u32;
    if (0x1F000..=0x1FAFF).contains(&u) {
        // fora os blocos de letras e setas que não são emoji
        return !(0x1F100..=0x1F18D).contains(&u) && !(0x1F650..=0x1F67F).contains(&u) && !(0x1F700..=0x1F8FF).contains(&u);
    }
    matches!(
        u,
        0x231A..=0x231B
            | 0x23E9..=0x23EC
            | 0x23F0
            | 0x23F3
            | 0x25FD..=0x25FE
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267F
            | 0x2693
            | 0x26A1
            | 0x26AA..=0x26AB
            | 0x26BD..=0x26BE
            | 0x26C4..=0x26C5
            | 0x26CE
            | 0x26D4
            | 0x26EA
            | 0x26F2..=0x26F3
            | 0x26F5
            | 0x26FA
            | 0x26FD
            | 0x2705
            | 0x270A..=0x270B
            | 0x2728
            | 0x274C
            | 0x274E
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27B0
            | 0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
    )
}

impl Lote {
    fn col_fim(&self) -> usize {
        self.col + self.cols
    }

    #[allow(clippy::too_many_arguments)]
    fn fechar(
        mut self,
        fontes: &[Font; 4],
        tamanho: Pixels,
        largura: f32,
        desloc_y: f32,
        pos: &dyn Fn(usize, usize) -> Point<Pixels>,
        window: &mut Window,
        q: &mut Quadro,
    ) {
        let fim = self.texto.trim_end_matches(' ').len();
        if fim == 0 {
            return;
        }
        self.texto.truncate(fim);
        let e = &self.estilo;
        let mut font = fontes[e.negrito as usize + 2 * e.italico as usize].clone();
        if self.largo && crate::emoji::com_fonte_de_emoji(&self.texto) {
            // Pedir a Noto Color Emoji não a escolhe de fato: o GPUI só aceita como principal uma fonte com "m" e cai na
            // fonte padrão, mas SEM as reservas do terminal (que têm versões sem cor do ✅ e do ⚠; com elas, o ⚠️ sairia
            // sem cor). O que a padrão não tem vem da reserva do cosmic-text, que com o FE0F escolhe a fonte de emoji
            // colorida; para ℹ © ™ ▶ ela prefere uma fonte de texto (conferido em 04/12/2026: ver INVENTARIO).
            let mut lista = vec![font.family.to_string()];
            lista.extend(font.fallbacks.as_ref().map(|f| f.fallback_list().to_vec()).unwrap_or_default());
            font.family = if cfg!(windows) { "Segoe UI Emoji" } else { "Noto Color Emoji" }.into();
            font.fallbacks = Some(FontFallbacks::from_fonts(lista));
        }
        let run = TextRun {
            len: self.texto.len(),
            font,
            color: e.cor,
            background_color: None,
            underline: e.sublinhado.map(|ondulado| UnderlineStyle {
                thickness: px(1.0),
                color: Some(e.cor_sublinhado.unwrap_or(e.cor)),
                wavy: ondulado,
            }),
            strikethrough: e.riscado.then_some(StrikethroughStyle { thickness: px(1.0), color: Some(e.cor) }),
        };
        // cada letra numa célula (as das fontes de reserva também); o caractere largo fica com a largura dele
        let forcar = if self.largo { None } else { Some(px(largura)) };
        let forma = window.text_system().shape_line(self.texto.into(), tamanho, &[run], forcar);
        let o = pos(self.col, self.linha);
        q.textos.push((point(o.x, o.y + px(desloc_y)), forma));
    }
}

enum CursorPintura {
    Cheio(Bounds<Pixels>),
    Contorno(Bounds<Pixels>, Pixels),
}

/// Tudo que um quadro desenha, montado no `prepaint`.
struct Quadro {
    hitbox: Hitbox,
    fundos_px: Vec<(Bounds<Pixels>, Hsla)>,
    selecao_px: Vec<(Bounds<Pixels>, Hsla)>,
    /// Os achados da busca (o atual mais forte) e o contorno do atual.
    achados_px: Vec<(Bounds<Pixels>, Hsla)>,
    contorno_atual: Vec<(Bounds<Pixels>, Hsla)>,
    cursor: Option<CursorPintura>,
    textos: Vec<(Point<Pixels>, ShapedLine)>,
    caixas: Vec<(Point<Pixels>, Peca, Hsla)>,
    marcado: Option<(Point<Pixels>, ShapedLine)>,
    barra: Option<(Bounds<Pixels>, Hsla)>,
    cor_cursor: Hsla,
    altura_linha: Pixels,
    relatando: bool,
    /// O sublinhado do link sob o mouse.
    link: Option<(Bounds<Pixels>, Hsla)>,
}

impl Quadro {
    fn pintar(&self, window: &mut Window, cx: &mut App) {
        for (b, cor) in self.fundos_px.iter().chain(self.achados_px.iter()).chain(self.selecao_px.iter()) {
            window.paint_quad(fill(*b, *cor));
        }
        if let Some(CursorPintura::Cheio(b)) = &self.cursor {
            window.paint_quad(fill(*b, self.cor_cursor));
        }
        for (o, forma) in &self.textos {
            let _ = forma.paint(*o, self.altura_linha, TextAlign::Left, None, window, cx);
        }
        for (o, peca, cor) in &self.caixas {
            pintar_peca(*o, peca, *cor, window);
        }
        for (b, cor) in &self.contorno_atual {
            window.paint_quad(quad(*b, px(2.0), transparent_black(), px(1.0), *cor, BorderStyle::Solid));
        }
        if let Some(CursorPintura::Contorno(b, fino)) = &self.cursor {
            window.paint_quad(quad(*b, px(0.0), transparent_black(), *fino, self.cor_cursor, BorderStyle::Solid));
        }
        if let Some((o, forma)) = &self.marcado {
            let _ = forma.paint(*o, self.altura_linha, TextAlign::Left, None, window, cx);
        }
        if let Some((b, cor)) = self.barra {
            window.paint_quad(quad(b, px(4.0), cor, px(0.0), transparent_black(), BorderStyle::Solid));
        }
        if let Some((b, cor)) = self.link {
            window.paint_quad(fill(b, cor));
        }
    }
}

fn pintar_peca(o: Point<Pixels>, peca: &Peca, cor: Hsla, window: &mut Window) {
    match *peca {
        Peca::Ret { x, y, l, a, alfa } => {
            let cor = if alfa < 1.0 { com_alfa(cor, cor.a * alfa) } else { cor };
            window.paint_quad(fill(Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(l), px(a))), cor));
        }
        Peca::Arco { x, y, l, a, espessura, raio, canto } => {
            let t = px(espessura);
            let z = px(0.0);
            let (bordas, cantos) = match canto {
                Canto::SupEsq => (
                    Edges { top: t, left: t, right: z, bottom: z },
                    Corners { top_left: px(raio), top_right: z, bottom_left: z, bottom_right: z },
                ),
                Canto::SupDir => (
                    Edges { top: t, right: t, left: z, bottom: z },
                    Corners { top_right: px(raio), top_left: z, bottom_left: z, bottom_right: z },
                ),
                Canto::InfDir => (
                    Edges { bottom: t, right: t, left: z, top: z },
                    Corners { bottom_right: px(raio), top_left: z, top_right: z, bottom_left: z },
                ),
                Canto::InfEsq => (
                    Edges { bottom: t, left: t, right: z, top: z },
                    Corners { bottom_left: px(raio), top_left: z, top_right: z, bottom_right: z },
                ),
            };
            let b = Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(l), px(a)));
            window.paint_quad(quad(b, cantos, transparent_black(), bordas, cor, BorderStyle::Solid));
        }
    }
}

// ---------------------------------------------------------------------- elemento

/// O elemento que ocupa o espaço todo do pai e desenha a grade.
struct Grade {
    vista: Entity<TerminalView>,
}

impl Element for Grade {
    type RequestLayoutState = ();
    type PrepaintState = Option<Quadro>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut estilo = Style::default();
        estilo.size.width = relative(1.0).into();
        estilo.size.height = relative(1.0).into();
        (window.request_layout(estilo, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Quadro> {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        Some(self.vista.update(cx, |v, cx| v.montar_quadro(bounds, hitbox, window, cx)))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        quadro: &mut Option<Quadro>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(q) = quadro.take() else { return };
        let hitbox = q.hitbox.clone();
        let cursor = if q.link.is_some() {
            CursorStyle::PointingHand
        } else if q.relatando {
            CursorStyle::Arrow
        } else {
            CursorStyle::IBeam
        };
        window.set_cursor_style(cursor, &hitbox);
        window.with_content_mask(Some(ContentMask { bounds }), |window| q.pintar(window, cx));

        let foco = self.vista.read(cx).foco.clone();
        window.handle_input(&foco, ElementInputHandler::new(bounds, self.vista.clone()), cx);

        let v = self.vista.clone();
        let hb = hitbox.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, fase, window, cx| {
            if fase == DispatchPhase::Bubble && hb.is_hovered(window) {
                v.update(cx, |v, cx| v.mouse_baixo(e, window, cx));
                // o botão direito segue para o dono (menu de contexto)
                if e.button == MouseButton::Left {
                    cx.stop_propagation();
                }
            }
        });
        let v = self.vista.clone();
        let hb = hitbox.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, fase, window, cx| {
            if fase == DispatchPhase::Bubble {
                let sobre = hb.is_hovered(window);
                v.update(cx, |v, cx| v.mouse_move(e, sobre, cx));
            }
        });
        let v = self.vista.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, fase, _window, cx| {
            if fase == DispatchPhase::Bubble {
                v.update(cx, |v, cx| v.mouse_cima(e, cx));
            }
        });
        let v = self.vista.clone();
        let hb = hitbox;
        window.on_mouse_event(move |e: &ScrollEvent, fase, window, cx| {
            if fase == DispatchPhase::Bubble && hb.should_handle_scroll(window) {
                v.update(cx, |v, cx| v.roda(e, cx));
                cx.stop_propagation();
            }
        });
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focado = self.foco.is_focused(window);
        if focado != self.focado {
            self.focado = focado;
            if self.motor.term.mode().contains(TermMode::FOCUS_IN_OUT) {
                cx.emit(EventoTerminal::Entrada(if focado { "\x1b[I" } else { "\x1b[O" }.into()));
            }
        }
        // a caixa da busca fica ao lado da grade, e não dentro dela: as teclas do campo não passam pelo terminal
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("terminal")
                    .size_full()
                    .track_focus(&self.foco)
                    .key_context("Terminal")
                    .on_action(cx.listener(|v, _: &crate::TabNoTerminal, _, cx| v.mandar_do_usuario("\t".into(), cx)))
                    .on_action(cx.listener(|v, _: &crate::TabParaTrasNoTerminal, _, cx| v.mandar_do_usuario("\x1b[Z".into(), cx)))
                    .on_key_down(cx.listener(Self::tecla))
                    .child(Grade { vista: cx.entity() }),
            )
            .children(self.caixa_busca(cx))
    }
}

impl TerminalView {
    /// A caixa da busca, como a do VS Code: flutuando no canto de cima à direita, com o campo, "N de M", próximo,
    /// anterior, maiúsculas e minúsculas, regex e fechar. Nas cores do terminal.
    fn caixa_busca(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.busca_aberta || self.faixa_viva().is_some() {
            return None;
        }
        let (campo, _) = self.campo_busca.as_ref()?;
        let c = &self.cores;
        let fundo = Hsla { a: 1.0, ..c.fundo };
        let texto = c.texto;
        let apagado = com_alfa(texto, texto.a * 0.65);
        let hover = com_alfa(texto, 0.1);
        let borda = com_alfa(texto, 0.18);
        let ligado = com_alfa(Hsla { a: 1.0, ..c.selecao }, 0.45);
        let dicas = CoresDica { fundo, texto, borda };
        let (contagem, sem): (SharedString, bool) = match self.busca.contagem() {
            _ if self.busca.invalida() => (tr!("Regex inválida").into(), true),
            Some((i, n, true)) => (trf!("{i} de {n}+", i, n).into(), false),
            Some((i, n, false)) => (trf!("{i} de {n}", i, n).into(), false),
            None if self.busca.termo().is_empty() => ("".into(), true),
            None => (tr!("Sem resultados").into(), true),
        };
        let botao = |id: &'static str, dica: SharedString| {
            div().id(id).flex_none().h(px(22.)).min_w(px(22.)).px(px(3.)).flex().items_center().justify_center().rounded(px(4.)).cursor_pointer().hover(move |d| d.bg(hover)).tooltip(dicas.dica(dica))
        };
        let icone = |nome: &str| svg().path(SharedString::from(format!("icons/{nome}.svg"))).size(px(14.)).text_color(apagado);
        let opcao = |id: &'static str, rotulo: &'static str, dica: SharedString, on: bool| {
            botao(id, dica).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(if on { texto } else { apagado }).when(on, |d| d.bg(ligado)).child(rotulo)
        };
        Some(
            div()
                .id("busca-terminal")
                .absolute()
                .top(px(2.))
                .right(px(BARRA_ROLAGEM + 8.))
                .w(px(330.))
                .max_w_full()
                .occlude()
                .flex()
                .items_center()
                .gap(px(2.))
                .py(px(3.))
                .pl(px(8.))
                .pr(px(3.))
                .rounded(px(6.))
                .bg(fundo)
                .border_1()
                .border_color(borda)
                .shadow(vec![gpui::BoxShadow { color: gpui::hsla(0., 0., 0., 0.35), offset: point(px(0.), px(2.)), blur_radius: px(8.), spread_radius: px(0.), inset: false }])
                // a letra do terminal (a caixa é dele; e assim não depende da letra da janela em volta)
                .font_family(self.fonte.familia.clone())
                .text_color(texto)
                .text_size(px(12.5))
                .on_key_down(cx.listener(|v, e: &KeyDownEvent, window, cx| {
                    let k = &e.keystroke;
                    let m = &k.modifiers;
                    let sem_mods = !m.control && !m.alt && !m.shift && !m.platform;
                    if k.key == "escape" && sem_mods {
                        v.fechar_busca(window, cx);
                    } else if k.key == "enter" {
                        // o campo já tratou (próximo ou anterior); o Enter não segue adiante
                    } else if k.key == "f3" && !m.control && !m.alt {
                        v.ir_ao_achado(!m.shift, cx);
                    } else if m.alt && !m.control && !m.shift && k.key == "c" {
                        v.alternar_opcao(false, cx);
                    } else if m.alt && !m.control && !m.shift && k.key == "r" {
                        v.alternar_opcao(true, cx);
                    } else if m.control && !m.alt && !m.shift && k.key == "f" {
                        if let Some(c) = v.campo_busca.as_ref().map(|(c, _)| c.clone()) {
                            c.update(cx, |c, cx| c.select_all(window, cx));
                        }
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                }))
                // o clique na caixa não chega à grade (nem seleciona nem vai ao programa)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().flex_1().min_w(px(60.)).child(Input::new(campo).appearance(false).bordered(false).text_size(px(12.5)).text_color(texto)))
                .child(div().flex_none().px(px(4.)).text_size(px(11.5)).text_color(if sem { apagado } else { texto }).whitespace_nowrap().child(contagem))
                .child(opcao("busca-maiusculas", "Aa", tr!("Diferenciar maiúsculas e minúsculas (Alt+C)").into(), self.opcoes_busca.maiusculas).on_click(cx.listener(|v, _, _, cx| v.alternar_opcao(false, cx))))
                .child(opcao("busca-regex", ".*", tr!("Usar expressão regular (Alt+R)").into(), self.opcoes_busca.regex).on_click(cx.listener(|v, _, _, cx| v.alternar_opcao(true, cx))))
                .child(botao("busca-proximo", tr!("Próximo, mais acima (Enter)").into()).child(icone("chevron-up")).on_click(cx.listener(|v, _, _, cx| v.ir_ao_achado(true, cx))))
                .child(botao("busca-anterior", tr!("Anterior, mais abaixo (Shift+Enter)").into()).child(icone("chevron-down")).on_click(cx.listener(|v, _, _, cx| v.ir_ao_achado(false, cx))))
                .child(botao("busca-fechar", tr!("Fechar (Esc)").into()).child(icone("x")).on_click(cx.listener(|v, _, window, cx| v.fechar_busca(window, cx))))
                .into_any_element(),
        )
    }
}

/// As cores da dica dos botões da caixa da busca (as do terminal: o crate não conhece o tema do app).
#[derive(Clone, Copy)]
struct CoresDica {
    fundo: Hsla,
    texto: Hsla,
    borda: Hsla,
}

impl CoresDica {
    fn dica(self, texto: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| cx.new(|_| Dica { texto: texto.clone(), cores: self }).into()
    }
}

/// A dica que aparece com o mouse parado num botão da caixa da busca.
struct Dica {
    texto: SharedString,
    cores: CoresDica,
}

impl Render for Dica {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.cores;
        div().px(px(8.)).py(px(4.)).rounded(px(6.)).bg(c.fundo).border_1().border_color(c.borda).text_size(px(12.)).text_color(c.texto).child(self.texto.clone())
    }
}

// ---------------------------------------------------------------------- IME

impl EntityInputHandler for TerminalView {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marcado.as_ref().map(|m| 0..m.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marcado = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, texto: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.marcado = None;
        self.mandar_do_usuario(texto.to_string(), cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        texto: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marcado = Some(texto.to_string()).filter(|t| !t.is_empty());
        cx.notify();
    }

    fn bounds_for_range(&mut self, _: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let l = self.layout?;
        let p = self.motor.term.grid().cursor.point;
        let linha = self.vista_da_linha(p.line).unwrap_or(0) as f32;
        let o = point(l.area.origin.x + px(p.column.0 as f32 * l.celula.largura), l.area.origin.y + px(linha * l.celula.altura));
        Some(Bounds::new(o, size(px(l.celula.largura), px(l.celula.altura))))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
