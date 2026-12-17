//! O terminal sem a interface: o `Term` do alacritty, o leitor de sequências e as respostas às perguntas que o programa
//! faz ao terminal (posição do cursor, atributos, cores, tamanho). O `sessoes::tela` do guardião não responde a nada
//! ("quem responde é o terminal da interface"): quem responde é este.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::{Config, Osc52, Term};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, NamedColor, Processor, Rgb, StdSyncHandler};
use gpui::{Hsla, Rgba};

use crate::cores::Cores;
use grade::Grade;

/// Linhas de histórico (as do app original: `scrollback: 10000`).
pub const HISTORICO: usize = 10_000;

/// Recebe os eventos do `Term` enquanto ele lê a saída; o motor os trata depois.
#[derive(Clone, Default)]
pub struct Ouvinte(Rc<RefCell<Vec<Event>>>);

impl EventListener for Ouvinte {
    fn send_event(&self, evento: Event) {
        self.0.borrow_mut().push(evento);
    }
}

pub(crate) struct Tamanho {
    pub cols: usize,
    pub linhas: usize,
}

impl Dimensions for Tamanho {
    fn total_lines(&self) -> usize {
        self.linhas
    }
    fn screen_lines(&self) -> usize {
        self.linhas
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// O que o terminal tem a dizer para fora depois de ler a saída do programa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aviso {
    /// Resposta a mandar ao programa.
    Entrada(String),
    /// Título pedido pelo programa (vazio: voltar ao padrão).
    Titulo(String),
    Sino,
    /// O programa pediu para copiar (OSC 52; ex.: o /copy do Claude Code).
    Copiar(String),
}

pub struct Motor {
    pub(crate) term: Term<Ouvinte>,
    parser: Processor<StdSyncHandler>,
    ouvinte: Ouvinte,
    /// Tamanho da célula em pixels (para quem pergunta o tamanho da área em pixels).
    pub(crate) celula_px: (u16, u16),
}

fn config() -> Config {
    Config {
        scrolling_history: HISTORICO,
        // cursor em bloco sem piscar (o do app original); o programa pode trocar (DECSCUSR)
        default_cursor_style: CursorStyle { shape: CursorShape::Block, blinking: false },
        // sem o teclado do kitty (o Claude Code usa o comum, com Shift+Enter em CSI-u); OSC 52 só para copiar (o /copy
        // do Claude Code): ler a área de transferência pelo terminal fica de fora
        kitty_keyboard: false,
        osc52: Osc52::OnlyCopy,
        ..Config::default()
    }
}

fn para_rgb(c: Hsla) -> Rgb {
    let r: Rgba = c.into();
    let canal = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb { r: canal(r.r), g: canal(r.g), b: canal(r.b) }
}

impl Motor {
    pub fn novo(cols: u16, linhas: u16) -> Motor {
        let ouvinte = Ouvinte::default();
        let tamanho = Tamanho { cols: cols.max(2) as usize, linhas: linhas.max(1) as usize };
        Motor { term: Term::new(config(), &tamanho, ouvinte.clone()), parser: Processor::new(), ouvinte, celula_px: (7, 20) }
    }

    pub fn cols(&self) -> u16 {
        self.term.columns() as u16
    }

    pub fn linhas(&self) -> u16 {
        self.term.screen_lines() as u16
    }

    /// Lê a saída do programa e devolve as respostas e avisos que ela gerou.
    pub fn alimentar(&mut self, dados: &[u8], cores: &Cores) -> Vec<Aviso> {
        // atualização sincronizada que passou do prazo: o que ficou guardado entra antes do que chegou agora
        if self.prazo_sync().is_some_and(|p| p <= Instant::now()) {
            self.parser.stop_sync(&mut Grade(&mut self.term));
        }
        // pelo meio da `Grade`: o ⚠ com o seletor de emoji (⚠️) fica com duas colunas, como o programa conta
        self.parser.advance(&mut Grade(&mut self.term), dados);
        self.avisos(cores)
    }

    /// Fim do prazo da atualização sincronizada aberta (`CSI ? 2026 h` sem o `l`), se houver uma.
    pub fn prazo_sync(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    /// Fecha a atualização sincronizada que passou do prazo (o programa não fechou a tempo).
    pub fn vencer_sync(&mut self, cores: &Cores) -> Vec<Aviso> {
        if self.prazo_sync().is_some_and(|p| p <= Instant::now()) {
            self.parser.stop_sync(&mut Grade(&mut self.term));
        }
        self.avisos(cores)
    }

    fn avisos(&mut self, cores: &Cores) -> Vec<Aviso> {
        let eventos = std::mem::take(&mut *self.ouvinte.0.borrow_mut());
        let mut out = Vec::new();
        for e in eventos {
            match e {
                Event::PtyWrite(s) => out.push(Aviso::Entrada(s)),
                Event::ColorRequest(i, formato) => out.push(Aviso::Entrada(formato(self.cor_do_indice(i, cores)))),
                Event::TextAreaSizeRequest(formato) => {
                    let (l, a) = self.celula_px;
                    let tamanho = WindowSize { num_lines: self.linhas(), num_cols: self.cols(), cell_width: l, cell_height: a };
                    out.push(Aviso::Entrada(formato(tamanho)));
                }
                Event::Title(t) => out.push(Aviso::Titulo(t)),
                Event::ResetTitle => out.push(Aviso::Titulo(String::new())),
                Event::Bell => out.push(Aviso::Sino),
                Event::ClipboardStore(alacritty_terminal::term::ClipboardType::Clipboard, t) => out.push(Aviso::Copiar(t)),
                _ => {}
            }
        }
        out
    }

    /// A cor que o programa vê ao perguntar (OSC 4, 10, 11, 12): a que ele mesmo trocou, ou a do tema.
    fn cor_do_indice(&self, i: usize, cores: &Cores) -> Rgb {
        if let Some(c) = self.term.colors()[i.min(alacritty_terminal::term::color::COUNT - 1)] {
            return c;
        }
        let c = match i {
            0..=255 => cores.indice(i as u8),
            _ if i == NamedColor::Background as usize => cores.fundo,
            _ if i == NamedColor::Cursor as usize => cores.cursor,
            _ => cores.texto,
        };
        para_rgb(c)
    }

    pub fn redimensionar(&mut self, cols: u16, linhas: u16) {
        if cols.max(2) == self.cols() && linhas.max(1) == self.linhas() {
            return;
        }
        self.term.resize(Tamanho { cols: cols.max(2) as usize, linhas: linhas.max(1) as usize });
    }

    /// Volta ao terminal novo do mesmo tamanho (sem histórico, modos nem cores trocadas), como o `reset()` do xterm.js.
    pub fn limpar(&mut self) {
        let (cols, linhas) = (self.cols(), self.linhas());
        let celula = self.celula_px;
        *self = Motor::novo(cols, linhas);
        self.celula_px = celula;
    }

    /// "Limpar terminal", como o do VS Code (o `clear()` do xterm.js): o histórico e a tela somem, menos a linha do
    /// cursor (o prompt), que sobe para o alto com o cursor onde estava. O programa não fica sabendo.
    pub fn limpar_tela(&mut self) {
        let linha = self.term.grid().cursor.point.line.0.max(0);
        if linha > 0 {
            // CSI n S: rola a tela n linhas para cima (o que sai vai para o histórico, apagado logo abaixo)
            self.parser.advance(&mut self.term, format!("\x1b[{linha}S").as_bytes());
            let col = self.term.grid().cursor.point.column.0;
            self.parser.advance(&mut self.term, format!("\x1b[1;{}H", col + 1).as_bytes());
        }
        self.term.grid_mut().clear_history();
        self.term.scroll_display(alacritty_terminal::grid::Scroll::Bottom);
    }

    /// O texto colado como o xterm.js manda: quebras de linha viram CR e, se o programa pediu, vai entre colchetes
    /// (`CSI 200~` … `CSI 201~`).
    pub fn colagem(&self, texto: &str) -> String {
        let texto = texto.replace("\r\n", "\r").replace('\n', "\r");
        if self.term.mode().contains(alacritty_terminal::term::TermMode::BRACKETED_PASTE) {
            // o fim da colagem dentro do texto encerraria a colagem antes da hora
            let texto = texto.replace("\x1b[201~", "");
            format!("\x1b[200~{texto}\x1b[201~")
        } else {
            texto
        }
    }

    /// O texto para rodar no programa (o "Rodar no terminal" do editor): a colagem dele, sem as quebras de linha do fim,
    /// e o Enter. Com a colagem entre colchetes, as várias linhas entram juntas e o Enter roda tudo.
    pub fn para_rodar(&self, texto: &str) -> String {
        format!("{}\r", self.colagem(texto.trim_end_matches(['\n', '\r'])))
    }

    /// O texto de uma linha da tela visível (0 = a de cima), sem os espaços do fim.
    pub fn linha_visivel(&self, i: usize) -> String {
        let grade = self.term.grid();
        if i >= grade.screen_lines() {
            return String::new();
        }
        self.texto_da_linha(Line(i as i32 - grade.display_offset() as i32))
    }

    /// As últimas `n` linhas de texto (o histórico e a tela, sem as cores), sem as linhas em branco do fim. Na tela
    /// alternativa (um programa de tela cheia), a dele.
    pub fn ultimas_linhas(&self, n: usize) -> Vec<String> {
        let grade = self.term.grid();
        let (topo, fundo) = (grade.topmost_line().0, grade.bottommost_line().0);
        let mut v: Vec<String> = Vec::new();
        let mut l = fundo;
        // de baixo para cima, até juntar `n` (as em branco do fim não contam)
        while l >= topo && v.len() < n + grade.screen_lines() {
            v.push(self.texto_da_linha(Line(l)));
            l -= 1;
        }
        v.reverse();
        while v.last().is_some_and(|x| x.is_empty()) {
            v.pop();
        }
        let tirar = v.len().saturating_sub(n);
        v.drain(..tirar);
        v
    }

    fn texto_da_linha(&self, linha: Line) -> String {
        let grade = self.term.grid();
        let row = &grade[linha];
        let mut s = String::new();
        for c in 0..grade.columns() {
            let celula = &row[Column(c)];
            if celula.flags.intersects(
                alacritty_terminal::term::cell::Flags::WIDE_CHAR_SPACER | alacritty_terminal::term::cell::Flags::LEADING_WIDE_CHAR_SPACER,
            ) {
                continue;
            }
            s.push(celula.c);
            if let Some(z) = celula.zerowidth() {
                s.extend(z.iter());
            }
        }
        s.trim_end().to_string()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn entradas(avisos: Vec<Aviso>) -> Vec<String> {
        avisos
            .into_iter()
            .filter_map(|a| match a {
                Aviso::Entrada(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn ultimas_linhas_do_historico_e_da_tela() {
        let mut m = Motor::novo(20, 3);
        let cores = Cores::default();
        m.alimentar(b"um\r\ndois\r\ntres\r\nquatro\r\ncinco", &cores);
        // "um" e "dois" já subiram para o histórico
        assert_eq!(m.ultimas_linhas(10), vec!["um", "dois", "tres", "quatro", "cinco"]);
        assert_eq!(m.ultimas_linhas(2), vec!["quatro", "cinco"]);
        // as em branco do fim não contam
        let mut m = Motor::novo(20, 5);
        m.alimentar(b"a\r\n\r\nb\r\n", &cores);
        assert_eq!(m.ultimas_linhas(10), vec!["a", "", "b"]);
        assert!(Motor::novo(20, 5).ultimas_linhas(10).is_empty());
    }

    #[test]
    fn escreve_e_responde_a_posicao_do_cursor() {
        let mut m = Motor::novo(20, 5);
        let cores = Cores::default();
        let r = m.alimentar(b"ola\r\nmundo\x1b[6n", &cores);
        assert_eq!(entradas(r), vec!["\x1b[2;6R".to_string()]);
        assert_eq!(m.linha_visivel(0), "ola");
        assert_eq!(m.linha_visivel(1), "mundo");
    }

    #[test]
    fn responde_as_cores_do_tema() {
        let mut m = Motor::novo(20, 5);
        let cores = Cores::do_texto_foot("[colors-dark]\nforeground=fafcfb\nbackground=0c0b0c\nregular1=c38b7b\n", false).unwrap();
        let r = entradas(m.alimentar(b"\x1b]11;?\x1b\\\x1b]10;?\x07\x1b]4;1;?\x07", &cores));
        assert_eq!(r[0], "\x1b]11;rgb:0c0c/0b0b/0c0c\x1b\\");
        assert_eq!(r[1], "\x1b]10;rgb:fafa/fcfc/fbfb\x07");
        assert_eq!(r[2], "\x1b]4;1;rgb:c3c3/8b8b/7b7b\x07");
    }

    #[test]
    fn titulo_e_sino() {
        let mut m = Motor::novo(20, 5);
        let r = m.alimentar(b"\x1b]0;meu titulo\x07\x07", &Cores::default());
        assert_eq!(r, vec![Aviso::Titulo("meu titulo".into()), Aviso::Sino]);
    }

    #[test]
    fn osc52_so_copia() {
        let mut m = Motor::novo(20, 5);
        // "olá" em base64; pedir a área de transferência (?) não responde nada
        let r = m.alimentar("\x1b]52;c;b2zDoQ==\x07\x1b]52;c;?\x07".as_bytes(), &Cores::default());
        assert_eq!(r, vec![Aviso::Copiar("olá".into())]);
    }

    #[test]
    fn colagem_com_e_sem_colchetes() {
        let mut m = Motor::novo(20, 5);
        assert_eq!(m.colagem("a\nb\r\nc"), "a\rb\rc");
        m.alimentar(b"\x1b[?2004h", &Cores::default());
        assert_eq!(m.colagem("x\ny"), "\x1b[200~x\ry\x1b[201~");
        assert_eq!(m.colagem("x\x1b[201~y"), "\x1b[200~xy\x1b[201~");
    }

    #[test]
    fn rodar_cola_e_manda_o_enter() {
        let mut m = Motor::novo(20, 5);
        assert_eq!(m.para_rodar("ls -la\n"), "ls -la\r");
        m.alimentar(b"\x1b[?2004h", &Cores::default());
        assert_eq!(m.para_rodar("ls"), "\x1b[200~ls\x1b[201~\r");
        assert_eq!(m.para_rodar("cd /tmp\r\nls\r\n\n"), "\x1b[200~cd /tmp\rls\x1b[201~\r");
    }

    #[test]
    fn historico_e_caracteres_largos() {
        let mut m = Motor::novo(10, 3);
        let cores = Cores::default();
        for i in 0..20 {
            m.alimentar(format!("linha {i}\r\n").as_bytes(), &cores);
        }
        m.alimentar("漢字😀".as_bytes(), &cores);
        assert_eq!(m.term.grid().history_size(), 18);
        assert_eq!(m.linha_visivel(2), "漢字😀");
        m.term.scroll_display(alacritty_terminal::grid::Scroll::Delta(5));
        assert_eq!(m.linha_visivel(0), "linha 13");
    }

    #[test]
    fn limpar_mantem_o_tamanho() {
        let mut m = Motor::novo(30, 8);
        m.alimentar(b"texto\x1b[?2004h", &Cores::default());
        m.limpar();
        assert_eq!((m.cols(), m.linhas()), (30, 8));
        assert_eq!(m.linha_visivel(0), "");
        assert_eq!(m.colagem("a"), "a");
    }

    #[test]
    fn limpar_tela_deixa_so_a_linha_do_cursor_no_alto() {
        let mut m = Motor::novo(20, 4);
        let cores = Cores::default();
        for i in 0..10 {
            m.alimentar(format!("saida {i}\r\n").as_bytes(), &cores);
        }
        m.alimentar(b"PS C:\\> dir", &cores);
        assert!(m.term.grid().history_size() > 0);
        m.limpar_tela();
        assert_eq!(m.term.grid().history_size(), 0);
        assert_eq!((0..4).map(|i| m.linha_visivel(i)).collect::<Vec<_>>(), ["PS C:\\> dir", "", "", ""]);
        // o cursor continua no fim do que foi digitado: o que vier depois segue na mesma linha
        m.alimentar(b" /w", &cores);
        assert_eq!(m.linha_visivel(0), "PS C:\\> dir /w");
        // com o cursor já no alto, só o histórico sai
        let mut m = Motor::novo(20, 4);
        m.alimentar(b"$ ", &cores);
        m.limpar_tela();
        assert_eq!(m.linha_visivel(0), "$");
    }

    #[test]
    fn atualizacao_sincronizada_espera_o_fim() {
        let mut m = Motor::novo(20, 3);
        let cores = Cores::default();
        m.alimentar(b"\x1b[?2026hquadro", &cores);
        assert_eq!(m.linha_visivel(0), "");
        assert!(m.prazo_sync().is_some());
        m.alimentar(b" inteiro\x1b[?2026l", &cores);
        assert_eq!(m.linha_visivel(0), "quadro inteiro");
        assert!(m.prazo_sync().is_none());
    }
}
