//! O histórico de conversas de uma pasta, como o da extensão do VS Code (o relógio no topo da conversa): um popover com
//! "Buscar conversas…" e as conversas do Claude Code feitas na pasta e nas subpastas dela (a subpasta aparece ao lado do
//! título), abertas ou fechadas, da mais recente para a mais antiga, com há quanto tempo, a conta (com mais de uma) e a
//! conversa atual destacada. ↑ ↓ escolhem, Enter (ou o clique) retoma a conversa no lugar das Configurações ("Abrir
//! sessões em": terminal ou conversa) ou leva até ela se já está aberta; Esc limpa a busca e depois fecha. O botão
//! direito: retomar no terminal ou na conversa, bifurcar, ver (só leitura), copiar o id e renomear.
//!
//! A leitura (`nucleo::historico_pasta`) roda em segundo plano e fica guardada enquanto o app roda: reabrir mostra na
//! hora o que já se sabia e só relê os transcripts que mudaram. A lista é virtual (só as linhas à vista são montadas).
//! Quem abre o popover (a barra da conversa, o painel do projeto) recebe os [`PedidoHistorico`] que mexem fora dele.

use crate::escritorio::Escritorio;
use crate::menu::{ItemMenu, Menu};
use crate::modelo;
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, point, px, uniform_list, AnyElement, App, AppContext, Context, Entity, EventEmitter, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, UniformListScrollHandle, Window,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable, Size};
use nucleo::historico::SessaoRecente;
use nucleo::historico_pasta::{CachePasta, ConversaDaPasta, Listagem};
use nucleo::tipos::{AgentKind, AgentStatus, OfficeSnapshot};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

const LARGURA: f32 = 460.;
const ALTURA_MAX: f32 = 560.;
const LINHA: f32 = 30.;
/// Na primeira abertura de uma pasta, lê primeiro só estas (as mais recentes) e mostra; o resto vem depois.
const PRIMEIRAS: usize = 150;
/// Quantas pastas ficam com a última lista guardada (para reabrir na hora).
const PASTAS_GUARDADAS: usize = 40;

/// O que o popover pede a quem o abriu.
#[derive(Clone, Debug, PartialEq)]
pub enum PedidoHistorico {
    /// Mostrar o agente (a conversa retomada, bifurcada ou a que já estava aberta), no lugar dele ou no das Configurações.
    AbrirAgente(String),
    /// "Ver": a conversa só para ler, como no histórico de sessões.
    Ver(SessaoRecente),
    /// "Renomear…" do agente da conversa, com o campo no ponto do clique.
    Renomear { agente: String, x: f32, y: f32 },
    Fechar,
}

/// O jeito de retomar escolhido no menu (`None` = o das Configurações).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Acao {
    Retomar(Option<sessoes::ModoSessao>),
    Bifurcar,
    Ver,
    CopiarId,
    Renomear(f32, f32),
}

#[derive(Default)]
struct Guardado {
    cache: CachePasta,
    ultimas: HashMap<String, Vec<ConversaDaPasta>>,
}

/// O que já foi lido, para todos os popovers (a leitura é do disco; quem está aberta ou não vem do escritório na hora).
static GUARDADO: LazyLock<Mutex<Guardado>> = LazyLock::new(Default::default);

fn listar_guardando(contas: &[(String, PathBuf)], pasta: &str, limite: Option<usize>) -> Listagem {
    let mut g = GUARDADO.lock().unwrap_or_else(|e| e.into_inner());
    let l = nucleo::historico_pasta::listar(&mut g.cache, contas, &[], pasta, limite);
    if l.completa {
        if g.ultimas.len() >= PASTAS_GUARDADAS && !g.ultimas.contains_key(pasta) {
            g.ultimas.clear();
        }
        g.ultimas.insert(pasta.to_string(), l.conversas.clone());
    }
    l
}

/// Há quanto tempo, curto como na extensão: "agora", "5 min", "15 h", "3 d", "2 sem", "4 meses".
pub fn tempo_curto(at: i64, agora: i64) -> String {
    let d = (agora - at).max(0);
    const MIN: i64 = 60_000;
    const HORA: i64 = 60 * MIN;
    const DIA: i64 = 24 * HORA;
    if d < MIN {
        tr!("agora").into()
    } else if d < HORA {
        trf!("{n} min", n = d / MIN)
    } else if d < DIA {
        trf!("{n} h", n = d / HORA)
    } else if d < 7 * DIA {
        trf!("{n} d", n = d / DIA)
    } else if d < 60 * DIA {
        trf!("{n} sem", n = d / (7 * DIA))
    } else {
        let n = d / (30 * DIA);
        trn!(n, "{n} mês", "{n} meses")
    }
}

/// O nome da pasta do projeto da sessão (o fim do `cwd`; sem ele, a pasta em `projects/`).
pub fn nome_do_projeto(s: &SessaoRecente) -> String {
    match s.project.as_deref().map(|p| p.trim_end_matches(['/', '\\'])).filter(|p| !p.is_empty()) {
        Some(p) => p.rsplit(['/', '\\']).next().unwrap_or(p).to_string(),
        None => s.project_dir.clone(),
    }
}

/// A sessão do histórico para a conversa só de leitura.
pub fn sessao_historico(s: &SessaoRecente) -> crate::conversa::SessaoHistorico {
    crate::conversa::SessaoHistorico {
        titulo: s.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| tr!("Sessão sem título").into()),
        projeto: nome_do_projeto(s),
        inicio: s.first_at.unwrap_or(s.last_at),
        fim: s.last_at,
        caminho: s.caminho.clone(),
        cwd: s.project.clone(),
    }
}

struct Item {
    c: ConversaDaPasta,
    /// Título, subpasta, pedidos e id, sem acento e em minúsculas.
    busca: String,
}

impl Item {
    fn novo(c: ConversaDaPasta) -> Item {
        let busca = modelo::normalize_search(&format!("{} {} {} {}", c.sessao.title.as_deref().unwrap_or(""), c.relativo, c.pedidos.join(" "), c.sessao.session_id));
        Item { c, busca }
    }

    fn titulo(&self) -> String {
        self.c.sessao.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| tr!("Sessão sem título").into())
    }
}

/// O agente principal do escritório com essa conversa e se está aberto (não parado). A sessão retomada aqui que ainda não
/// apareceu no escritório conta como aberta (o terminal dela).
fn agente_da_conversa(snap: &OfficeSnapshot, c: &SessaoRecente) -> Option<(String, bool)> {
    if let Some(a) = snap.agents.iter().find(|a| a.kind == AgentKind::Main && a.account == c.account && a.session_id == c.session_id && a.status != AgentStatus::Offline) {
        return Some((a.id.clone(), true));
    }
    if let Some(p) = snap.ptys.iter().find(|p| !p.shell && p.exited_at.is_none() && p.resumed.as_deref() == Some(c.session_id.as_str())) {
        return Some((p.agent_id.clone(), true));
    }
    snap.agents.iter().find(|a| a.kind == AgentKind::Main && a.account == c.account && a.session_id == c.session_id).map(|a| (a.id.clone(), false))
}

pub struct HistoricoPasta {
    pasta: String,
    /// A conversa de onde o popover abriu (destacada).
    atual: Option<String>,
    escritorio: Entity<Escritorio>,
    /// As sessões do app (os testes trocam por um gerente com processos falsos).
    pub sessoes: Option<sessoes::Sessoes>,
    /// Quem abriu sabe renomear (o campo da barra lateral).
    pode_renomear: bool,
    /// Onde abriu (px da janela): o canto de cima à esquerda, ajustado para caber.
    pos: (f32, f32),
    campo: Entity<InputState>,
    itens: Option<Vec<Item>>,
    /// Índices de `itens` que casam com a busca, na ordem.
    filtrados: Vec<usize>,
    sel: usize,
    rolagem: UniformListScrollHandle,
    menu: Option<Menu>,
    /// "Abrindo…", "Id copiado", o erro.
    msg: Option<(String, bool)>,
    ocupado: bool,
    /// Ainda lendo o resto (depois das primeiras).
    lendo: bool,
    _sub: Subscription,
}

impl EventEmitter<PedidoHistorico> for HistoricoPasta {}

impl HistoricoPasta {
    /// Abre o popover da `pasta` em `pos`, com o teclado na busca, e começa a leitura.
    pub fn abrir(pasta: String, atual: Option<String>, escritorio: Entity<Escritorio>, pos: (f32, f32), pode_renomear: bool, window: &mut Window, cx: &mut App) -> Entity<HistoricoPasta> {
        cx.new(|cx| {
            let campo = cx.new(|cx| {
                let c = InputState::new(window, cx).placeholder(tr!("Buscar conversas…"));
                c.focus(window, cx);
                c
            });
            let sub = cx.subscribe(&campo, |this: &mut HistoricoPasta, _, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    this.filtrar(cx);
                }
            });
            let (sessoes, snap) = {
                let e = escritorio.read(cx);
                (e.sessoes(), e.snapshot.clone())
            };
            let ja = GUARDADO.lock().unwrap_or_else(|e| e.into_inner()).ultimas.get(&pasta).cloned();
            let mut h = HistoricoPasta {
                pasta: pasta.clone(),
                atual,
                escritorio,
                sessoes,
                pode_renomear,
                pos,
                campo,
                itens: None,
                filtrados: Vec::new(),
                sel: 0,
                rolagem: UniformListScrollHandle::new(),
                menu: None,
                msg: None,
                ocupado: false,
                lendo: true,
                _sub: sub,
            };
            let tinha = ja.is_some();
            if let Some(v) = ja {
                h.receber(v, cx);
            }
            let contas: Vec<(String, PathBuf)> = snap.accounts.iter().filter(|a| !a.config_dir.is_empty()).map(|a| (a.id.clone(), PathBuf::from(&a.config_dir))).collect();
            cx.spawn(async move |this, cx| {
                // a primeira vez na pasta: as mais recentes primeiro, para a lista aparecer logo
                let mut limite = (!tinha).then_some(PRIMEIRAS);
                loop {
                    let (c, p) = (contas.clone(), pasta.clone());
                    let l = cx.background_executor().spawn(async move { listar_guardando(&c, &p, limite) }).await;
                    let completa = l.completa;
                    let vivo = this
                        .update(cx, |h: &mut HistoricoPasta, cx| {
                            h.lendo = !completa;
                            h.receber(l.conversas, cx);
                        })
                        .is_ok();
                    if completa || !vivo || limite.is_none() {
                        break;
                    }
                    limite = None;
                }
            })
            .detach();
            h
        })
    }

    /// A lista nova (a ordem é a da leitura), mantendo a conversa escolhida.
    fn receber(&mut self, v: Vec<ConversaDaPasta>, cx: &mut Context<Self>) {
        let antes = self.escolhido().map(|i| i.c.sessao.caminho.clone());
        self.itens = Some(v.into_iter().map(Item::novo).collect());
        self.filtrar(cx);
        if let Some(c) = antes
            && let Some(k) = self.filtrados.iter().position(|&i| self.itens.as_ref().is_some_and(|v| v[i].c.sessao.caminho == c))
        {
            self.sel = k;
        }
    }

    fn escolhido(&self) -> Option<&Item> {
        let i = *self.filtrados.get(self.sel)?;
        self.itens.as_ref()?.get(i)
    }

    fn filtrar(&mut self, cx: &mut Context<Self>) {
        let q = self.campo.read(cx).value().to_string();
        let termos: Vec<String> = modelo::normalize_search(&q).split_whitespace().map(String::from).collect();
        self.filtrados = self.itens.as_ref().map(|v| v.iter().enumerate().filter(|(_, it)| termos.iter().all(|t| it.busca.contains(t.as_str()))).map(|(i, _)| i).collect()).unwrap_or_default();
        self.sel = 0;
        self.rolagem.scroll_to_item(0, gpui::ScrollStrategy::Top);
        cx.notify();
    }

    fn mover(&mut self, passo: isize, cx: &mut Context<Self>) {
        if self.filtrados.is_empty() {
            return;
        }
        let n = self.filtrados.len() as isize;
        self.sel = (self.sel as isize + passo).clamp(0, n - 1) as usize;
        self.rolagem.scroll_to_item(self.sel, gpui::ScrollStrategy::Nearest);
        cx.notify();
    }

    fn fechar(&mut self, cx: &mut Context<Self>) {
        cx.emit(PedidoHistorico::Fechar);
    }

    /// Esc: fecha o menu, depois limpa a busca, depois fecha o popover.
    fn esc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        } else if !self.campo.read(cx).value().is_empty() {
            self.campo.update(cx, |c, cx| c.set_value("", window, cx));
            self.filtrar(cx);
        } else {
            self.fechar(cx);
        }
    }

    fn tecla(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = &k.modifiers;
        if m.control || m.alt || m.platform || m.shift {
            return;
        }
        match k.key.as_str() {
            "escape" => self.esc(window, cx),
            "down" => self.mover(1, cx),
            "up" => self.mover(-1, cx),
            "pagedown" => self.mover(10, cx),
            "pageup" => self.mover(-10, cx),
            "enter" => {
                if let Some(&i) = self.filtrados.get(self.sel) {
                    self.executar(i, Acao::Retomar(None), cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Faz a ação com a conversa `i` (índice de `itens`).
    fn executar(&mut self, i: usize, acao: Acao, cx: &mut Context<Self>) {
        let Some(it) = self.itens.as_ref().and_then(|v| v.get(i)) else { return };
        let s = it.c.sessao.clone();
        let snap = self.escritorio.read(cx).snapshot.clone();
        let agente = agente_da_conversa(&snap, &s);
        self.menu = None;
        match acao {
            Acao::Ver => {
                cx.emit(PedidoHistorico::Ver(s));
                return;
            }
            Acao::CopiarId => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(s.session_id.clone()));
                self.msg = Some((tr!("Id da conversa copiado.").into(), false));
                cx.notify();
                return;
            }
            Acao::Renomear(x, y) => {
                if let Some((a, _)) = agente {
                    cx.emit(PedidoHistorico::Renomear { agente: a, x, y });
                }
                return;
            }
            // já aberta: leva até ela
            Acao::Retomar(_) if agente.as_ref().is_some_and(|(_, vivo)| *vivo) => {
                if let Some((a, _)) = agente {
                    cx.emit(PedidoHistorico::AbrirAgente(a));
                }
                return;
            }
            _ => {}
        }
        if self.ocupado {
            return;
        }
        let Some(sess) = self.sessoes.clone() else {
            self.msg = Some((tr!("As sessões só abrem com o app lendo o ~/.claude (sem os modos de desenvolvimento).").into(), true));
            cx.notify();
            return;
        };
        // a pasta onde a conversa foi feita (a subpasta, se for de uma)
        let cwd = s.project.clone().unwrap_or_else(|| self.pasta.clone());
        let parado = agente.filter(|(_, vivo)| !vivo).map(|(a, _)| a);
        self.ocupado = true;
        self.msg = Some((if acao == Acao::Bifurcar { tr!("Bifurcando…") } else { tr!("Continuando…") }.into(), false));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    match acao {
                        Acao::Bifurcar => sess.bifurcar_sessao(&cwd, Some(&s.account), &s.session_id, sessoes::Abrir::default()),
                        Acao::Retomar(modo) => {
                            let a = sessoes::Abrir { modo, ..Default::default() };
                            match parado {
                                // o agente parado no escritório: continua nele (como o Continuar conversa)
                                Some(ag) => sess.retomar(&ag, a),
                                None => sess.retomar_sessao(&cwd, Some(&s.account), &s.session_id, a),
                            }
                        }
                        _ => unreachable!(),
                    }
                })
                .await;
            let _ = this.update(cx, |h: &mut HistoricoPasta, cx| {
                h.ocupado = false;
                match r {
                    Ok(p) => {
                        h.msg = None;
                        cx.emit(PedidoHistorico::AbrirAgente(p.agent_id));
                    }
                    Err(e) => h.msg = Some((trf!("Não deu: {e}", e = e.mensagem), true)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn abrir_menu(&mut self, i: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(it) = self.itens.as_ref().and_then(|v| v.get(i)) else { return };
        if let Some(k) = self.filtrados.iter().position(|&f| f == i) {
            self.sel = k;
        }
        let snap = self.escritorio.read(cx).snapshot.clone();
        let agente = agente_da_conversa(&snap, &it.c.sessao);
        let vivo = agente.as_ref().is_some_and(|(_, v)| *v);
        let este = cx.entity().downgrade();
        let item = |rotulo: &str, acao: Acao| {
            let este = este.clone();
            ItemMenu::novo(rotulo, move |_, cx| {
                let _ = este.update(cx, |h: &mut HistoricoPasta, cx| h.executar(i, acao, cx));
            })
        };
        let mut itens = Vec::new();
        if vivo {
            itens.push(item(tr!("Ir para a conversa aberta"), Acao::Retomar(None)));
        } else {
            itens.push(item(tr!("Retomar no terminal"), Acao::Retomar(Some(sessoes::ModoSessao::Terminal))));
            itens.push(item(tr!("Retomar na conversa"), Acao::Retomar(Some(sessoes::ModoSessao::Nativo))));
        }
        itens.push(item(tr!("Bifurcar"), Acao::Bifurcar));
        itens.push(item(tr!("Ver (só leitura)"), Acao::Ver));
        itens.push(ItemMenu::Sep);
        itens.push(item(tr!("Copiar o id"), Acao::CopiarId));
        if self.pode_renomear && agente.is_some() {
            itens.push(item(tr!("Renomear…"), Acao::Renomear(x, y)));
        }
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// As linhas à vista (`faixa` dos filtrados).
    fn linhas(&mut self, faixa: std::ops::Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = Tema::global(cx).clone();
        let (snap, agora) = {
            let e = self.escritorio.read(cx);
            (e.snapshot.clone(), crate::escritorio::agora_ms())
        };
        let varias_contas = snap.accounts.len() > 1;
        let Some(itens) = self.itens.as_ref() else { return Vec::new() };
        let mut out = Vec::new();
        for k in faixa {
            let Some(&i) = self.filtrados.get(k) else { break };
            let it = &itens[i];
            let s = &it.c.sessao;
            let atual = self.atual.as_deref() == Some(s.session_id.as_str());
            let vivo = agente_da_conversa(&snap, s).is_some_and(|(_, v)| v);
            let escolhida = k == self.sel;
            let conta = snap.accounts.iter().find(|a| a.id == s.account);
            let sel_id = s.session_id.clone();
            out.push(
                div()
                    .id(SharedString::from(format!("hist-pasta:{}:{}", s.account, s.session_id)))
                    .debug_selector(move || format!("hist-pasta-item:{sel_id}"))
                    .relative()
                    .h(px(LINHA))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .when(escolhida, |d| d.bg(t.selecionado))
                    .when(!escolhida, |d| d.hover(|d| d.bg(t.hover)))
                    // a conversa de onde o popover abriu: a risca à esquerda e o título na cor de destaque
                    .when(atual, |d| {
                        let id = s.session_id.clone();
                        d.child(div().debug_selector(move || format!("hist-pasta-atual:{id}")).absolute().left(px(2.)).top(px(7.)).bottom(px(7.)).w(px(2.)).rounded(px(1.)).bg(t.destaque))
                    })
                    .when(varias_contas, |d| d.child(crate::gaveta::chip_da_conta(conta, "?", 15.)))
                    .when(vivo, |d| d.child(div().id(SharedString::from(format!("hist-pasta-viva:{}", s.session_id))).debug_selector({
                        let id = s.session_id.clone();
                        move || format!("hist-pasta-viva:{id}")
                    }).flex_none().size(px(6.)).rounded_full().bg(t.st_trabalhando).tooltip(crate::dica::dica(tr!("aberta")))))
                    .child(div().flex_1().min_w_0().truncate().when(atual, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(t.destaque)).child(it.titulo()))
                    .when(!it.c.relativo.is_empty(), |d| {
                        d.child(div().flex_none().max_w(px(150.)).truncate().px(px(5.)).rounded(px(4.)).bg(t.el_fundo).text_size(px(11.)).text_color(t.apagado).child(it.c.relativo.clone()))
                    })
                    .child(div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(tempo_curto(s.last_at, agora)))
                    .on_click(cx.listener(move |this, _, _, cx| this.executar(i, Acao::Retomar(None), cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.abrir_menu(i, f32::from(e.position.x), f32::from(e.position.y), cx);
                        }),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    #[cfg(test)]
    pub(crate) fn ids_mostrados(&self) -> Vec<String> {
        self.filtrados.iter().filter_map(|&i| self.itens.as_ref().map(|v| v[i].c.sessao.session_id.clone())).collect()
    }

    #[cfg(test)]
    pub(crate) fn escolhido_de_teste(&self) -> Option<String> {
        self.escolhido().map(|i| i.c.sessao.session_id.clone())
    }

    #[cfg(test)]
    pub(crate) fn rotulos_do_menu(&self) -> Option<Vec<String>> {
        self.menu.as_ref().map(|m| m.itens.iter().filter_map(|i| if let ItemMenu::Item { rotulo, .. } = i { Some(rotulo.clone()) } else { None }).collect())
    }

    #[cfg(test)]
    pub(crate) fn lendo_de_teste(&self) -> bool {
        self.lendo || self.itens.is_none()
    }
}

impl Render for HistoricoPasta {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tema::global(cx).clone();
        let v = window.viewport_size();
        let (vw, vh) = (f32::from(v.width), f32::from(v.height));
        let largura = LARGURA.min(vw - 16.).max(200.);
        let x = self.pos.0.min(vw - largura - 8.).max(8.);
        let y = self.pos.1.min(vh - 160.).max(8.);
        let alto = (vh - y - 12.).clamp(120., ALTURA_MAX);
        let nome = self.pasta.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(&self.pasta).to_string();
        let q = self.campo.read(cx).value().to_string();
        let total = self.itens.as_ref().map(|v| v.len()).unwrap_or(0);
        let n = self.filtrados.len();
        let estado = if self.itens.is_none() {
            Some(tr!("Carregando as conversas…").to_string())
        } else if total == 0 && !self.lendo {
            Some(tr!("Nenhuma conversa nesta pasta.").to_string())
        } else if n == 0 && !q.trim().is_empty() {
            Some(trf!("Nenhuma conversa encontrada para “{busca}”.", busca = q.trim()))
        } else {
            None
        };
        // o que sobra para a lista: o popover menos o cabeçalho, a busca e o rodapé
        let altura_lista = (n as f32 * LINHA + 8.).min(alto - 118.).max(LINHA);
        let rodape = if self.lendo && total > 0 {
            trf!("{n} conversas até agora · lendo o resto…", n = total)
        } else if q.trim().is_empty() {
            trn!(total, "{n} conversa", "{n} conversas")
        } else {
            trf!("{n} de {total}", n, total)
        };
        let menu = self.menu.as_ref().map(|m| {
            let fraca = cx.entity().downgrade();
            let el = crate::menu::render(m, &t, vw, vh, move |_, cx| {
                let f = fraca.clone();
                cx.defer(move |cx| {
                    let _ = f.update(cx, |h: &mut HistoricoPasta, cx| {
                        h.menu = None;
                        cx.notify();
                    });
                });
            });
            deferred(anchored().position(point(px(0.), px(0.))).child(div().size_full().child(el))).with_priority(4)
        });
        let caixa = div()
            .id("hist-pasta")
            .debug_selector(|| "hist-pasta".into())
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(largura))
            .max_h(px(alto))
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(t.linha_forte)
            .bg(t.elevado)
            .shadow_lg()
            .text_size(px(13.))
            .text_color(t.texto)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.tecla(e, window, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(14.))
                    .pt(px(12.))
                    .pb(px(6.))
                    .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::BOLD).child(trf!("Conversas em {pasta}", pasta = nome)))
                    .child(
                        div()
                            .id("hist-pasta-fechar")
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .hover(|d| d.bg(t.hover))
                            .tooltip(crate::dica::dica(tr!("Fechar")))
                            .on_click(cx.listener(|this, _, _, cx| this.fechar(cx)))
                            .child(gpui::svg().path("icons/x.svg").size(px(14.)).text_color(t.fraco)),
                    ),
            )
            .child(
                div()
                    .mx(px(10.))
                    .mb(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.linha)
                    .child(gpui::svg().path("icons/search.svg").size(px(14.)).text_color(t.apagado))
                    .child(div().flex_1().debug_selector(|| "hist-pasta-busca".into()).child(Input::new(&self.campo).appearance(false).with_size(Size::Size(px(13. / 0.875))))),
            )
            .children(estado.map(|e| div().px(px(16.)).py(px(16.)).flex().justify_center().text_size(px(12.5)).text_color(t.fraco).child(e)))
            .when(n > 0, |d| {
                d.child(
                    uniform_list("hist-pasta-lista", n, cx.processor(|this: &mut HistoricoPasta, faixa: std::ops::Range<usize>, _, cx| this.linhas(faixa, cx)))
                        .track_scroll(&self.rolagem)
                        .h(px(altura_lista))
                        .px(px(6.))
                        .pb(px(4.)),
                )
            })
            .children(self.msg.clone().map(|(m, erro)| div().px(px(14.)).py(px(6.)).text_size(px(12.)).text_color(if erro { t.erro } else { t.apagado }).child(m)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(14.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(t.linha)
                    .text_size(px(11.5))
                    .text_color(t.apagado)
                    .child(div().flex_1().min_w_0().truncate().child(rodape))
                    .child(div().flex_none().child(tr!("↑↓ Enter · botão direito: mais"))),
            );
        div()
            .child(
                deferred(
                    anchored().position(point(px(0.), px(0.))).child(
                        div()
                            .id("hist-pasta-fundo")
                            .w(v.width)
                            .h(v.height)
                            .occlude()
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.fechar(cx)))
                            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| this.fechar(cx)))
                            .child(caixa),
                    ),
                )
                .with_priority(3),
            )
            .children(menu)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tempo_curto_como_na_extensao() {
        assert_eq!(tempo_curto(0, 30_000), "agora");
        assert_eq!(tempo_curto(0, 5 * 60_000), "5 min");
        assert_eq!(tempo_curto(0, 15 * 3_600_000), "15 h");
        assert_eq!(tempo_curto(0, 3 * 86_400_000), "3 d");
        assert_eq!(tempo_curto(0, 15 * 86_400_000), "2 sem");
        assert_eq!(tempo_curto(0, 95 * 86_400_000), "3 meses");
        assert_eq!(tempo_curto(0, 40 * 86_400_000), "5 sem");
    }
}
