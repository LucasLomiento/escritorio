//! O que o ▶ da IDE tem rodando, de todos os projetos: os scripts (cada um com o seu terminal) e os servidores ao vivo.
//! Fica fora da `Ide`, que nasce de novo a cada troca de projeto: um servidor continua no ar enquanto se olha outro.
//! Tudo acaba com o app.

use super::ao_vivo::Servidor;
use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use futures::StreamExt as _;
use gpui::{App, AppContext as _, BorrowAppContext as _, Entity, Global};
use sessoes::execucao::{Execucao, Pedido};
use sessoes::Saida;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use terminal::{EventoTerminal, TerminalView};

pub const ALTURA_PADRAO: f32 = 220.;
pub const ALTURA_MIN: f32 = 90.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    Rodando,
    /// Acabou sozinho, com o código de saída.
    Acabou(i32),
    /// Encerrado pelo usuário.
    Parado,
    /// Não deu para abrir o programa.
    Falhou,
}

/// Um script rodando (ou que já rodou) e a saída dele.
pub struct Item {
    pub id: u64,
    /// A pasta da sala de onde ele foi pedido.
    pub sala: PathBuf,
    /// O que ele roda: pedir o mesmo de novo usa a mesma aba.
    pub chave: String,
    pub nome: String,
    pub vista: Entity<TerminalView>,
    pub estado: Estado,
    pedido: Pedido,
    inicio: Instant,
    /// Qual das vezes em que rodou: a saída atrasada de uma anterior não entra nesta.
    vez: u64,
    /// O processo ainda não acabou (encerrar leva um instante); nos testes não há processo.
    rodando: bool,
    processo: Option<Execucao>,
    /// Encerrando para rodar de novo: começa quando a vez de antes acabar (ela pode segurar uma porta ou um arquivo).
    de_novo: bool,
}

/// Um servidor ao vivo: a sala, a pasta servida e ele.
pub struct AoVivo {
    pub sala: PathBuf,
    pub pasta: PathBuf,
    pub servidor: Servidor,
}

#[derive(Default)]
pub struct Execucoes {
    pub itens: Vec<Item>,
    pub servidores: Vec<AoVivo>,
    /// A saída à vista em cada sala e as salas com o painel recolhido.
    ativa: HashMap<PathBuf, u64>,
    recolhidas: HashSet<PathBuf>,
    altura: Option<f32>,
    proximo: u64,
}

impl Global for Execucoes {}

impl Execucoes {
    pub fn da_sala<'a, 'b>(&'a self, sala: &'b Path) -> impl DoubleEndedIterator<Item = &'a Item> + use<'a, 'b> {
        self.itens.iter().filter(move |i| i.sala == sala)
    }

    /// A saída à vista na sala: a escolhida ou a última aberta.
    pub fn ativa<'a>(&'a self, sala: &Path) -> Option<&'a Item> {
        let id = self.ativa.get(sala);
        self.da_sala(sala).find(|i| Some(&i.id) == id).or_else(|| self.da_sala(sala).last())
    }

    pub fn recolhida(&self, sala: &Path) -> bool {
        self.recolhidas.contains(sala)
    }

    pub fn altura(&self) -> f32 {
        self.altura.unwrap_or(ALTURA_PADRAO)
    }

    fn item(&mut self, id: u64) -> Option<&mut Item> {
        self.itens.iter_mut().find(|i| i.id == id)
    }
}

/// Muda o que está rodando (e redesenha quem mostra).
fn mudar<R>(cx: &mut App, f: impl FnOnce(&mut Execucoes) -> R) -> R {
    cx.default_global::<Execucoes>();
    cx.update_global::<Execucoes, R>(|e, _| f(e))
}

/// Roda o pedido na sala. O mesmo (pela `chave`) já rodando: encerra e começa de novo.
pub fn rodar(sala: &Path, chave: String, nome: String, pedido: Pedido, cx: &mut App) {
    let existe = mudar(cx, |e| {
        e.recolhidas.remove(sala);
        let i = e.itens.iter_mut().find(|i| i.sala == sala && i.chave == chave)?;
        i.pedido = pedido.clone();
        Some(i.id)
    });
    let id = match existe {
        Some(id) => id,
        None => {
            let vista = criar_vista(&pedido.pasta, cx);
            mudar(cx, |e| {
                e.proximo += 1;
                let id = e.proximo;
                e.itens.push(Item {
                    id,
                    sala: sala.to_path_buf(),
                    chave,
                    nome,
                    vista: vista.clone(),
                    estado: Estado::Parado,
                    pedido,
                    inicio: Instant::now(),
                    vez: 0,
                    rodando: false,
                    processo: None,
                    de_novo: false,
                });
                id
            })
        }
    };
    mudar(cx, |e| e.ativa.insert(sala.to_path_buf(), id));
    rodar_de_novo(id, cx);
}

/// Roda outra vez o que está na aba (encerrando antes, se ainda estiver rodando).
pub fn rodar_de_novo(id: u64, cx: &mut App) {
    let rodando = mudar(cx, |e| {
        let i = e.item(id)?;
        if i.rodando {
            i.de_novo = true;
            if let Some(p) = &i.processo {
                p.encerrar();
            }
            return Some(true);
        }
        Some(false)
    });
    if rodando == Some(false) {
        comecar(id, cx);
    }
}

/// Encerra o programa da aba (a saída fica).
pub fn parar(id: u64, cx: &mut App) {
    mudar(cx, |e| {
        if let Some(i) = e.item(id).filter(|i| i.rodando) {
            i.de_novo = false;
            i.estado = Estado::Parado;
            if let Some(p) = &i.processo {
                p.encerrar();
            }
        }
    });
}

/// Tira a aba, encerrando o programa.
pub fn fechar(id: u64, cx: &mut App) {
    // soltar o item encerra o processo dele
    mudar(cx, |e| e.itens.retain(|i| i.id != id));
}

pub fn mostrar(sala: &Path, id: u64, cx: &mut App) {
    mudar(cx, |e| {
        e.ativa.insert(sala.to_path_buf(), id);
        e.recolhidas.remove(sala);
    });
}

pub fn alternar_recolhida(sala: &Path, cx: &mut App) {
    mudar(cx, |e| {
        if !e.recolhidas.remove(sala) {
            e.recolhidas.insert(sala.to_path_buf());
        }
    });
}

pub fn mudar_altura(altura: f32, cx: &mut App) {
    mudar(cx, |e| e.altura = Some(altura));
}

/// O endereço do arquivo (`rel`, relativo à pasta) no servidor ao vivo da pasta, que é aberto se ainda não estiver.
pub fn endereco_ao_vivo(sala: &Path, pasta: &Path, rel: &str, cx: &mut App) -> std::io::Result<String> {
    mudar(cx, |e| {
        if let Some(s) = e.servidores.iter().find(|s| s.pasta == pasta) {
            return Ok(s.servidor.endereco(rel));
        }
        let servidor = Servidor::abrir(pasta)?;
        let endereco = servidor.endereco(rel);
        e.servidores.push(AoVivo { sala: sala.to_path_buf(), pasta: pasta.to_path_buf(), servidor });
        Ok(endereco)
    })
}

pub fn parar_servidor(pasta: &Path, cx: &mut App) {
    let parados: Vec<AoVivo> = mudar(cx, |e| e.servidores.extract_if(.., |s| s.pasta == pasta).collect());
    // soltar conecta no próprio servidor para acordá-lo: fora da thread da janela
    std::thread::spawn(move || drop(parados));
}

/// O terminal da saída, com as cores do app e os caminhos (relativos à pasta em que roda) virando links.
fn criar_vista(pasta: &Path, cx: &mut App) -> Entity<TerminalView> {
    let cores = crate::terminal_ui::cores(crate::tema::Tema::global(cx));
    let (p1, p2) = (pasta.to_path_buf(), pasta.to_path_buf());
    let vista = cx.new(|cx| {
        let mut v = TerminalView::new(cx, cores);
        cx.observe_global::<crate::tema::Tema>(|v: &mut TerminalView, cx| {
            let c = crate::terminal_ui::cores(crate::tema::Tema::global(cx));
            v.definir_cores(c, cx);
        })
        .detach();
        v.validar_caminho = Some(std::rc::Rc::new(move |texto: &str| crate::links_ui::caminho_valido(texto, &p1).is_some()));
        v
    });
    cx.subscribe(&vista, move |vista, ev: &EventoTerminal, cx| match ev {
        EventoTerminal::Entrada(texto) => com_processo(&vista, cx, |p| p.escrever(texto)),
        EventoTerminal::Tamanho { cols, rows } => com_processo(&vista, cx, |p| p.redimensionar(*cols, *rows)),
        EventoTerminal::Link { texto, web } => crate::links_ui::abrir(texto, *web, Some(&p2), cx),
        _ => {}
    })
    .detach();
    vista
}

/// Só lê o global: cada tecla não redesenha a IDE.
fn com_processo(vista: &Entity<TerminalView>, cx: &App, f: impl FnOnce(&Execucao)) {
    if let Some(p) = cx.try_global::<Execucoes>().and_then(|e| e.itens.iter().find(|i| i.vista == *vista)).and_then(|i| i.processo.as_ref()) {
        f(p);
    }
}

/// Abre o programa da aba e liga a saída dele ao terminal.
fn comecar(id: u64, cx: &mut App) {
    let Some((vista, mut pedido)) = mudar(cx, |e| e.item(id).map(|i| (i.vista.clone(), i.pedido.clone()))) else { return };
    // já no tamanho do terminal à vista: a primeira linha longa não quebra no lugar errado
    let (cols, rows) = vista.read(cx).tamanho();
    (pedido.cols, pedido.rows) = (cols.max(20), rows.max(5));
    vista.update(cx, |v, cx| v.limpar(cx));
    let (processo, mut saida) = match abrir(&pedido) {
        Ok(x) => x,
        Err(erro) => {
            log::warn!("não abriu {}: {erro}", pedido.programa.display());
            let texto = trf!("Não deu para rodar: {erro}", erro = erro.to_string());
            vista.update(cx, |v, cx| v.alimentar(format!("\x1b[31m{texto}\x1b[0m\r\n").as_bytes(), cx));
            mudar(cx, |e| e.item(id).map(|i| i.estado = Estado::Falhou));
            return;
        }
    };
    let Some(vez) = mudar(cx, |e| {
        let i = e.item(id)?;
        i.vez += 1;
        i.inicio = Instant::now();
        i.estado = Estado::Rodando;
        i.processo = processo;
        i.rodando = true;
        i.de_novo = false;
        Some(i.vez)
    }) else {
        return;
    };
    let fraca = vista.downgrade();
    cx.spawn(async move |cx| {
        while let Some(primeira) = saida.next().await {
            // junta o que mais tiver chegado (um desenho só para uma rajada de saída)
            let (mut dados, mut fim) = (String::new(), None);
            let mut agora = Some(primeira);
            while let Some(s) = agora {
                match s {
                    Saida::Dados(d) => dados.push_str(&d),
                    Saida::Fim(c) => fim = Some(c),
                }
                agora = if fim.is_none() { saida.try_recv().ok() } else { None };
            }
            let vivo = cx.update(|cx| {
                let atual = cx.try_global::<Execucoes>().is_some_and(|e| e.itens.iter().any(|i| i.id == id && i.vez == vez));
                let Some(v) = fraca.upgrade().filter(|_| atual) else { return false };
                if !dados.is_empty() {
                    v.update(cx, |v, cx| v.alimentar(dados.as_bytes(), cx));
                }
                if let Some(code) = fim {
                    acabou(id, code, cx);
                }
                true
            });
            if !vivo || fim.is_some() {
                break;
            }
        }
    })
    .detach();
}

/// O programa acabou: a última linha diz como, e ele começa de novo se foi isso que pediram.
fn acabou(id: u64, code: i32, cx: &mut App) {
    let Some((vista, estado, tempo, de_novo)) = mudar(cx, |e| {
        let i = e.item(id)?;
        i.processo = None;
        i.rodando = false;
        if i.estado == Estado::Rodando {
            i.estado = Estado::Acabou(code);
        }
        Some((i.vista.clone(), i.estado, i.inicio.elapsed(), std::mem::take(&mut i.de_novo)))
    }) else {
        return;
    };
    if de_novo {
        comecar(id, cx);
        return;
    }
    let tempo = duracao(tempo);
    let (cor, texto) = match estado {
        Estado::Acabou(0) => (2, trf!("Terminou em {tempo}", tempo)),
        Estado::Acabou(codigo) => (31, trf!("Terminou com o código {codigo} em {tempo}", codigo, tempo)),
        _ => (2, trf!("Encerrado depois de {tempo}", tempo)),
    };
    vista.update(cx, |v, cx| v.alimentar(format!("\r\n\x1b[0m\x1b[{cor}m[{texto}]\x1b[0m\r\n").as_bytes(), cx));
}

/// "0,4 s", "12 s", "3 min 05 s", "2 h 04 min".
fn duracao(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..10 => traducao::decimal(format!("{:.1} s", d.as_secs_f64())),
        10..60 => format!("{s} s"),
        60..3600 => format!("{} min {:02} s", s / 60, s % 60),
        _ => format!("{} h {:02} min", s / 3600, s % 3600 / 60),
    }
}

/// Abre o programa e passa a saída dele para um canal que a interface espera sem prender nenhuma thread dela.
fn abrir(pedido: &Pedido) -> std::io::Result<(Option<Execucao>, UnboundedReceiver<Saida>)> {
    let (tx, rx) = unbounded();
    #[cfg(test)]
    {
        testes::FALSAS.with(|f| f.borrow_mut().push((pedido.clone(), tx)));
        Ok((None, rx))
    }
    #[cfg(not(test))]
    {
        let (x, saida) = sessoes::execucao::rodar(pedido)?;
        std::thread::spawn(move || {
            for s in saida {
                if tx.unbounded_send(s).is_err() {
                    break;
                }
            }
        });
        Ok((Some(x), rx))
    }
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use futures::channel::mpsc::UnboundedSender;
    use std::cell::RefCell;

    thread_local! {
        /// Nos testes nada roda: o pedido fica aqui, com por onde mandar a saída.
        pub(super) static FALSAS: RefCell<Vec<(Pedido, UnboundedSender<Saida>)>> = const { RefCell::new(Vec::new()) };
    }

    /// Os pedidos feitos até agora nesta thread (e por onde mandar a saída de cada um).
    pub fn pedidos() -> Vec<(Pedido, UnboundedSender<Saida>)> {
        FALSAS.with(|f| std::mem::take(&mut *f.borrow_mut()))
    }

    #[test]
    fn as_duracoes() {
        assert_eq!(duracao(Duration::from_millis(1240)).replace(',', "."), "1.2 s");
        assert_eq!(duracao(Duration::from_secs(42)), "42 s");
        assert_eq!(duracao(Duration::from_secs(185)), "3 min 05 s");
        assert_eq!(duracao(Duration::from_secs(7440)), "2 h 04 min");
    }
}
