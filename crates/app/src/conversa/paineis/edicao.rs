//! O que os painéis da conversa mudam: as escolhas de cada linha, os formulários (regra, hook, servidor MCP, loja, comando
//! fora do sandbox), os plugins das lojas e a volta a uma mensagem. Quem grava é sempre o Claude Code, num clique seu
//! (`sessoes::Edicao`, `sessoes::Pergunta`); o que ele só lê ao abrir ganha o botão de reabrir a sessão.

use super::*;
use crate::nativo_formas::{self as nf, Forma, Item as ItemForma, Valores};
use crate::nativo_paineis::{Acao, Opcao, Volta};
use gpui_kit::component::input::{Textarea, TextareaState};
use sessoes::Edicao;

/// Depois de uma mudança, o Claude Code da sessão leva um instante para ver o arquivo novo.
const RELER_A_MUDANCA: Duration = Duration::from_millis(1_200);
/// Quantos arquivos aparecem na prévia da volta.
const ARQUIVOS_A_VISTA: usize = 12;

/// O que falta para a mudança valer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Falta {
    /// Reabrir a sessão (um servidor MCP que entrou ou saiu).
    Reabrir,
    /// Recarregar os plugins.
    Plugins,
}

pub(super) enum Entrada {
    Linha(Entity<InputState>),
    Bloco(Entity<TextareaState>),
}

impl Entrada {
    fn texto(&self, cx: &App) -> String {
        match self {
            Entrada::Linha(c) => c.read(cx).value().to_string(),
            Entrada::Bloco(c) => c.read(cx).value().to_string(),
        }
    }
}

pub(super) struct FormaAberta {
    pub(super) qual: Forma,
    /// O que está escolhido e os textos com que ela abriu.
    valores: Valores,
    entradas: HashMap<&'static str, Entrada>,
    /// O Enter dos campos de uma linha.
    _subs: Vec<Subscription>,
}

/// A mensagem a que você quer voltar e o que mudaria nos arquivos.
pub(super) struct VoltaAberta {
    uuid: String,
    texto: String,
    previa: Option<Result<Volta, String>>,
}

/// Os plugins das lojas e a busca.
pub(super) struct LojasAbertas {
    busca: (Entity<InputState>, Subscription),
    dados: Option<Value>,
}

/// Os textos que esperam a caixa de uma conversa que está abrindo (pelo id do agente).
#[derive(Default)]
struct Textos(HashMap<String, String>);
impl gpui::Global for Textos {}

/// O texto que espera a caixa deste agente (uma vez).
pub(crate) fn texto_para(agente: &str, cx: &mut App) -> Option<String> {
    cx.try_global::<Textos>().is_some_and(|t| t.0.contains_key(agente)).then(|| cx.global_mut::<Textos>().0.remove(agente)).flatten()
}

fn fazendo(e: &Edicao) -> &'static str {
    match e {
        Edicao::PluginInstalar { .. } => tr!("Instalando…"),
        Edicao::PluginAtualizar { .. } | Edicao::LojaAtualizar { .. } => tr!("Atualizando…"),
        Edicao::LojaAdicionar { .. } | Edicao::McpAdicionar(_) => tr!("Adicionando…"),
        _ => tr!("Salvando…"),
    }
}

fn falta(e: &Edicao) -> Option<Falta> {
    match e {
        Edicao::McpAdicionar(_) | Edicao::McpTirar { .. } => Some(Falta::Reabrir),
        Edicao::PluginInstalar { .. } | Edicao::PluginAtualizar { .. } | Edicao::PluginTirar { .. } | Edicao::PluginLigar { .. } => Some(Falta::Plugins),
        _ => None,
    }
}

fn escolhida(id: String, rotulo: impl Into<SharedString>, atual: bool, perigo: bool, t: &Tema) -> gpui::Stateful<gpui::Div> {
    let sel = id.clone();
    let hover = t.el_hover;
    div()
        .id(SharedString::from(id))
        .debug_selector(move || sel.clone())
        .flex_none()
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .border_1()
        .border_color(if atual { t.destaque } else { t.linha_forte })
        .bg(t.el_fundo)
        .text_size(px(12.))
        .text_color(if perigo { t.erro } else { t.texto })
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .child(rotulo.into())
}

impl Conversa {
    fn ocupada(&self) -> bool {
        self.estado.as_ref().is_some_and(|e| e.ocupado)
    }

    pub(super) fn fazer(&mut self, a: Acao, window: &mut Window, cx: &mut Context<Self>) {
        match a {
            Acao::Editar(e) => self.editar_no_painel(e, cx),
            Acao::Preencher(f) => self.abrir_forma(f, window, cx),
            Acao::TirarPasta(p) => self.abrir_de_novo(move |s, id| s.mudar_pastas(id, None, Some(&p)), cx),
            Acao::Pedir(p) => {
                let Some(aberto) = self.comando_aberto.as_mut().filter(|p| p.fazendo.is_none()) else { return };
                aberto.fazendo = Some(tr!("Salvando…"));
                aberto.erro = None;
                aberto.feito = None;
                let estilo = match &p {
                    Pergunta::Estilo(e) => Some(e.clone()),
                    _ => None,
                };
                self.perguntar_no_painel(p, cx, move |c, r, cx| {
                    let Some(p) = c.comando_aberto.as_mut() else { return };
                    p.fazendo = None;
                    match r {
                        Ok(_) => {
                            p.feito = Some(tr!("Salvo").into());
                            p.estilo = estilo.or(p.estilo.take());
                            c.ler_painel(cx);
                        }
                        Err(e) => p.erro = Some(e),
                    }
                });
                cx.notify();
            }
        }
    }

    /// Pede a mudança ao Claude Code e relê a lista.
    pub(super) fn editar_no_painel(&mut self, e: Edicao, cx: &mut Context<Self>) {
        let Some((id, s)) = self.nativa() else { return };
        let Some(p) = self.comando_aberto.as_mut().filter(|p| p.fazendo.is_none()) else { return };
        p.fazendo = Some(fazendo(&e));
        p.erro = None;
        p.feito = None;
        p.aceite = None;
        let vez = p.vez;
        cx.spawn(async move |this, cx| {
            let pedido = e.clone();
            let r = cx.background_executor().spawn(async move { s.editar(&id, &pedido) }).await;
            let certo = this
                .update(cx, |c: &mut Conversa, cx| {
                    let Some(p) = c.comando_aberto.as_mut().filter(|p| p.vez == vez) else { return false };
                    p.fazendo = None;
                    cx.notify();
                    let v = match r {
                        Ok(v) => v,
                        Err(e) => {
                            p.erro = Some(e.mensagem);
                            return false;
                        }
                    };
                    if v.get("pedeAceite").is_some() {
                        // a loja instala rodando um comando: ele aparece inteiro, e só roda se você aceitar
                        match np::comando_da_loja(&v) {
                            Some((comando, sha)) => {
                                let mut e = e;
                                if let Edicao::PluginInstalar { aceito, .. } | Edicao::PluginAtualizar { aceito, .. } = &mut e {
                                    *aceito = Some(sha);
                                }
                                p.aceite = Some((comando, e));
                            }
                            None => p.erro = Some(tr!("Este plugin se instala rodando um comando que não dá para aceitar por aqui: use o Claude Code do terminal.").into()),
                        }
                        return false;
                    }
                    let avisos: Vec<&str> = v.get("warnings").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
                    p.feito = Some(if avisos.is_empty() { tr!("Salvo").to_string() } else { format!("{}. {}", tr!("Salvo"), avisos.join(" ")) });
                    p.falta = falta(&e).or(p.falta);
                    p.forma = None;
                    p.lojas = None;
                    p.expandida = None;
                    if matches!(e, Edicao::McpTirar { .. }) {
                        p.servidor = None;
                    }
                    c.ler_painel(cx);
                    true
                })
                .unwrap_or(false);
            if !certo {
                return;
            }
            cx.background_executor().timer(RELER_A_MUDANCA).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                if c.comando_aberto.as_ref().is_some_and(|p| p.vez == vez && !p.lendo && p.fazendo.is_none()) {
                    c.ler_painel(cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    // ---------------------------------------------------------------- reabrir

    /// Fecha e abre a sessão de novo (a conversa é a mesma) e acompanha a nova. No meio de um turno, espera.
    pub(in crate::conversa) fn abrir_de_novo(&mut self, f: impl FnOnce(&sessoes::Sessoes, &str) -> Result<PtyInfo, sessoes::Erro> + Send + 'static, cx: &mut Context<Self>) {
        let Some((id, s)) = self.nativa() else { return };
        cx.notify();
        if self.ocupada() {
            let espere = tr!("Espere ele terminar o turno.").to_string();
            match self.comando_aberto.as_mut() {
                Some(p) => p.erro = Some(espere),
                None => self.aviso = Some(espere),
            }
            return;
        }
        self.msg = Some((tr!("Reabrindo a sessão…").into(), false));
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { f(&s, &id) }).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                c.msg = None;
                match r {
                    Ok(p) => {
                        c.comando_aberto = None;
                        c.abrir_agente(p.agent_id, cx);
                    }
                    Err(e) => match c.comando_aberto.as_mut() {
                        Some(p) => p.erro = Some(e.mensagem),
                        None => c.msg = Some((trf!("Não deu: {e}", e = e.mensagem), true)),
                    },
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `/add-dir`: a pasta escrita (a partir da pasta da sessão) ou a que você escolher.
    pub(crate) fn mais_pasta(&mut self, escrita: String, cx: &mut Context<Self>) {
        if !escrita.is_empty() {
            let base = self.cwd.clone().map(std::path::PathBuf::from).unwrap_or_default();
            let p = match escrita.strip_prefix('~') {
                Some(resto) => crate::links_ui::casa().unwrap_or_default().join(resto.trim_start_matches(['/', '\\'])),
                None => base.join(&escrita),
            };
            // sem os ".." no meio (nem o `\\?\` do Windows)
            let p: std::path::PathBuf = p.components().fold(std::path::PathBuf::new(), |mut a, c| {
                match c {
                    std::path::Component::ParentDir => {
                        a.pop();
                    }
                    std::path::Component::CurDir => {}
                    c => a.push(c),
                }
                a
            });
            self.abrir_de_novo(move |s, id| s.mudar_pastas(id, Some(&p.to_string_lossy()), None), cx);
            return;
        }
        let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr!("Escolher").into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(pastas))) = escolha.await else { return };
            let Some(p) = pastas.into_iter().next() else { return };
            let _ = this.update(cx, |c: &mut Conversa, cx| c.abrir_de_novo(move |s, id| s.mudar_pastas(id, Some(&p.to_string_lossy()), None), cx));
        })
        .detach();
    }

    fn resolver_falta(&mut self, f: Falta, cx: &mut Context<Self>) {
        match f {
            Falta::Reabrir => self.abrir_de_novo(|s, id| s.reabrir(id), cx),
            Falta::Plugins => {
                if self.ocupada() {
                    if let Some(p) = self.comando_aberto.as_mut() {
                        p.erro = Some(tr!("Espere ele terminar o turno.").into());
                    }
                    cx.notify();
                    return;
                }
                let Some(p) = self.comando_aberto.as_mut().filter(|p| p.fazendo.is_none()) else { return };
                p.fazendo = Some(tr!("Recarregando…"));
                p.erro = None;
                self.perguntar_no_painel(Pergunta::RecarregarPlugins, cx, |c, r, _| {
                    let Some(p) = c.comando_aberto.as_mut() else { return };
                    p.fazendo = None;
                    match r {
                        Ok(_) => {
                            p.falta = None;
                            p.feito = Some(tr!("Os plugins já valem nesta sessão.").into());
                        }
                        // sem dar para recarregar, reabrir a sessão resolve
                        Err(e) => {
                            p.falta = Some(Falta::Reabrir);
                            p.erro = Some(e);
                        }
                    }
                });
                cx.notify();
            }
        }
    }

    // ---------------------------------------------------------------- formulários

    pub(super) fn abrir_forma(&mut self, f: Forma, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.comando_aberto.as_mut() else { return };
        let valores = nf::iniciais(&f, &p.eventos);
        p.forma = Some(FormaAberta { qual: f, valores, entradas: HashMap::new(), _subs: Vec::new() });
        p.erro = None;
        p.feito = None;
        p.expandida = None;
        p.rolagem = gpui::ScrollHandle::new();
        self.completar_forma(true, window, cx);
        cx.notify();
    }

    /// Cria os campos que a escolha de agora mostra (os que já existem ficam com o que você escreveu).
    fn completar_forma(&mut self, focar: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.comando_aberto.as_ref() else { return };
        let Some(f) = &p.forma else { return };
        let (mut novas, mut subs) = (Vec::new(), Vec::new());
        for i in nf::itens(&f.qual, &f.valores, &p.eventos) {
            let ItemForma::Campo { chave, exemplo, linhas, .. } = i else { continue };
            if f.entradas.contains_key(chave) {
                continue;
            }
            let valor = f.valores.get(chave).cloned().unwrap_or_default();
            let e = if linhas > 1 {
                Entrada::Bloco(cx.new(|cx| {
                    let mut c = TextareaState::new(window, cx).auto_grow(linhas, 8).placeholder(exemplo);
                    c.set_value(valor, window, cx);
                    c
                }))
            } else {
                let c = cx.new(|cx| {
                    let mut c = InputState::new(window, cx).placeholder(exemplo);
                    c.set_value(valor, window, cx);
                    c
                });
                subs.push(cx.subscribe_in(&c, window, |this: &mut Conversa, _, ev: &InputEvent, _, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        this.mandar_forma(cx);
                    }
                }));
                Entrada::Linha(c)
            };
            novas.push((chave, e));
        }
        if focar && let Some((_, e)) = novas.first() {
            match e {
                Entrada::Linha(c) => c.update(cx, |c, cx| c.focus(window, cx)),
                Entrada::Bloco(c) => c.update(cx, |c, cx| c.focus(window, cx)),
            }
        }
        if let Some(f) = self.comando_aberto.as_mut().and_then(|p| p.forma.as_mut()) {
            f.entradas.extend(novas);
            f._subs.extend(subs);
        }
    }

    fn escolher_na_forma(&mut self, chave: &'static str, valor: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.comando_aberto.as_mut().and_then(|p| p.forma.as_mut()) {
            f.valores.insert(chave, valor);
        }
        self.completar_forma(false, window, cx);
        cx.notify();
    }

    fn mandar_forma(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.comando_aberto.as_mut().filter(|p| p.fazendo.is_none()) else { return };
        let Some(f) = &p.forma else { return };
        let mut v = f.valores.clone();
        v.extend(f.entradas.iter().map(|(k, e)| (*k, e.texto(cx))));
        match nf::montar(&f.qual, &v) {
            Ok(e) => self.editar_no_painel(e, cx),
            Err(e) => {
                p.erro = Some(e);
                cx.notify();
            }
        }
    }

    pub(super) fn forma_el(&self, p: &PainelAberto, f: &FormaAberta, t: &Tema, cx: &mut Context<Self>) -> gpui::Div {
        let rotulo = |r: &'static str| div().text_size(px(11.5)).text_color(t.apagado).child(r);
        div()
            .debug_selector(|| "painel-forma".into())
            .px(px(12.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(px(12.)).text_color(t.apagado).child(f.qual.nota()))
            .children(nf::itens(&f.qual, &f.valores, &p.eventos).into_iter().map(|i| match i {
                ItemForma::Escolha { chave, rotulo: r, opcoes } => {
                    let atual = f.valores.get(chave).cloned().unwrap_or_default();
                    div().flex().flex_col().gap(px(4.)).child(rotulo(r)).child(div().flex().flex_wrap().gap(px(5.)).children(opcoes.into_iter().map(|(v, nome)| {
                        escolhida(format!("forma:{chave}:{v}"), nome, v == atual, false, t)
                            .on_click(cx.listener(move |this, _, window, cx| this.escolher_na_forma(chave, v.clone(), window, cx)))
                    })))
                }
                ItemForma::Campo { chave, rotulo: r, .. } => div().flex().flex_col().gap(px(4.)).child(rotulo(r)).children(f.entradas.get(chave).map(|e| match e {
                    Entrada::Linha(c) => Input::new(c).into_any_element(),
                    Entrada::Bloco(c) => div().px(px(8.)).py(px(4.)).rounded(px(6.)).border_1().border_color(t.linha_forte).child(Textarea::new(c).appearance(false).bordered(false)).into_any_element(),
                })),
            }))
    }

    /// As escolhas da linha aberta.
    pub(super) fn opcoes_el(&self, gi: usize, i: usize, opcoes: &[Opcao], t: &Tema, cx: &mut Context<Self>) -> gpui::Div {
        div().flex().flex_wrap().gap(px(5.)).px(px(8.)).pt(px(2.)).pb(px(6.)).children(opcoes.iter().enumerate().map(|(k, o)| {
            let acao = o.acao.clone();
            let atual = o.atual;
            escolhida(format!("painel-opcao:{gi}:{i}:{k}"), o.rotulo, atual, o.perigo, t).when(!atual, |d| d.on_click(cx.listener(move |this, _, window, cx| this.fazer(acao.clone(), window, cx))))
        }))
    }

    /// O comando que a loja quer rodar, inteiro, e a sua resposta.
    pub(super) fn aceite_el(&self, comando: &str, e: &Edicao, c: &CoresTerm, t: &Tema, cx: &mut Context<Self>) -> gpui::Div {
        let e = e.clone();
        div()
            .debug_selector(|| "plugin-aceite".into())
            .px(px(12.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_color(t.st_esperando).child(tr!("Para instalar este plugin, a loja dele roda este comando no seu computador:")))
            .child(div().px(px(8.)).py(px(6.)).rounded(px(6.)).bg(c.fundo).text_color(c.texto).font_family(SharedString::from(t.fontes.editor.clone())).child(comando.to_string()))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(botao_do_aviso("plugin-aceitar", tr!("Rodar e instalar"), t).on_click(cx.listener(move |this, _, _, cx| this.editar_no_painel(e.clone(), cx))))
                    .child(botao_do_aviso("plugin-recusar", tr!("Não instalar"), t).on_click(cx.listener(|this, _, _, cx| {
                        this.esc_do_painel(cx);
                    }))),
            )
    }

    /// Os botões do pé de cada painel: o que dá para acrescentar e o que falta para a mudança valer.
    pub(super) fn acoes_do_pe(&self, p: &PainelAberto, t: &Tema, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let pe = || div().flex().flex_wrap().items_center().gap(px(6.)).px(px(12.)).py(px(6.)).border_t_1().border_color(t.linha);
        // os do formulário ficam fora da rolagem: num comprido, o "Salvar" sumiria embaixo
        if p.forma.is_some() && p.aceite.is_none() {
            return Some(
                pe().child(botao_do_aviso("forma-salvar", tr!("Salvar"), t).when(p.fazendo.is_some(), |d| d.opacity(0.5)).on_click(cx.listener(|this, _, _, cx| this.mandar_forma(cx))))
                    .child(botao_do_aviso("forma-cancelar", tr!("Cancelar"), t).on_click(cx.listener(|this, _, _, cx| {
                        this.esc_do_painel(cx);
                    }))),
            );
        }
        if p.dentro() || p.dados == Dados::Nada {
            return None;
        }
        let nova = |id, rotulo, f: Forma| botao_do_aviso(id, rotulo, t).on_click(cx.listener(move |this: &mut Conversa, _, window, cx| this.abrir_forma(f.clone(), window, cx)));
        let mut b: Vec<AnyElement> = match p.qual {
            Painel::Permissoes => vec![
                nova("painel-novo", tr!("Adicionar regra…"), Forma::Regra).into_any_element(),
                botao_do_aviso("painel-pasta", tr!("Adicionar pasta…"), t).on_click(cx.listener(|this, _, _, cx| this.mais_pasta(String::new(), cx))).into_any_element(),
            ],
            Painel::Hooks => vec![nova("painel-novo", tr!("Adicionar hook…"), Forma::Hook(None)).into_any_element()],
            Painel::Mcp => vec![nova("painel-novo", tr!("Adicionar servidor…"), Forma::Mcp).into_any_element()],
            Painel::Plugins => vec![
                botao_do_aviso("painel-instalar", tr!("Instalar um plugin…"), t).on_click(cx.listener(|this, _, window, cx| this.abrir_lojas(window, cx))).into_any_element(),
                nova("painel-novo", tr!("Adicionar loja…"), Forma::Loja).into_any_element(),
            ],
            Painel::Sandbox if matches!(&p.dados, Dados::Grupos(g, _) if !g.is_empty()) => vec![nova("painel-novo", tr!("Deixar um comando de fora…"), Forma::Excluir).into_any_element()],
            _ => Vec::new(),
        };
        let aviso = p.falta.map(|f| {
            let (texto, rotulo) = match f {
                Falta::Reabrir => (tr!("Vale quando a sessão abrir de novo."), tr!("Reabrir agora")),
                Falta::Plugins => (tr!("Vale nas próximas sessões."), tr!("Valer já nesta")),
            };
            b.push(botao_do_aviso("painel-valer", rotulo, t).on_click(cx.listener(move |this, _, _, cx| this.resolver_falta(f, cx))).into_any_element());
            texto
        });
        (!b.is_empty()).then(|| {
            pe().children(aviso.map(|a| div().text_size(px(11.5)).text_color(t.st_esperando).child(a))).children(b)
        })
    }

    // ---------------------------------------------------------------- plugins das lojas

    fn abrir_lojas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, s)) = self.nativa() else { return };
        let campo = cx.new(|cx| {
            let c = InputState::new(window, cx).placeholder(tr!("Procurar um plugin"));
            c.focus(window, cx);
            c
        });
        let sub = cx.subscribe(&campo, |this: &mut Conversa, _, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                if let Some(p) = this.comando_aberto.as_mut() {
                    p.expandida = None;
                }
                cx.notify();
            }
        });
        let Some(p) = self.comando_aberto.as_mut() else { return };
        p.lojas = Some(LojasAbertas { busca: (campo, sub), dados: None });
        p.erro = None;
        p.feito = None;
        p.expandida = None;
        p.rolagem = gpui::ScrollHandle::new();
        let vez = p.vez;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { s.editar(&id, &Edicao::Plugins { lojas: true }) }).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                let Some(p) = c.comando_aberto.as_mut().filter(|p| p.vez == vez) else { return };
                let Some(l) = p.lojas.as_mut() else { return };
                match r {
                    Ok(v) => l.dados = Some(v),
                    Err(e) => {
                        l.dados = Some(Value::Null);
                        p.erro = Some(e.mensagem);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn lojas_el(&self, l: &LojasAbertas, t: &Tema, cx: &mut Context<Self>) -> gpui::Div {
        let achados = l.dados.as_ref().map(|v| np::plugins_das_lojas(v, l.busca.0.read(cx).value().as_ref()));
        div()
            .p(px(4.))
            .child(div().px(px(8.)).pt(px(4.)).child(Input::new(&l.busca.0)))
            .child(div().px(px(8.)).py(px(4.)).text_size(px(11.5)).text_color(t.apagado).child(match &achados {
                None => tr!("Lendo as lojas…").to_string(),
                Some((_, 0)) => tr!("Nenhum plugin encontrado.").to_string(),
                Some((_, n)) if *n > np::PLUGINS_A_VISTA => trf!("Os {a} mais instalados de {n}. Procure para achar outro.", a = np::PLUGINS_A_VISTA, n),
                Some(_) => tr!("Um plugin roda no seu computador, com as suas permissões. Instale só os de confiança.").to_string(),
            }))
            .children(achados.into_iter().flat_map(|(g, _)| g).enumerate().map(|(gi, g)| self.grupo_el(gi, &g, t, cx)).collect::<Vec<_>>())
    }

    // ---------------------------------------------------------------- voltar a uma mensagem

    /// As suas mensagens nesta conversa, da mais nova à mais antiga.
    pub(super) fn mensagens_para_voltar(&self) -> Vec<(String, String)> {
        self.log
            .itens
            .iter()
            .rev()
            .filter_map(|i| match i {
                Item::Entrada { entry: TerminalEntry::User { id, text, .. }, .. } => Some((id.strip_suffix(":u")?.to_string(), text.clone())),
                _ => None,
            })
            .collect()
    }

    /// Abre a volta a uma mensagem: antes de mudar qualquer coisa, pergunta o que mudaria nos arquivos.
    pub(crate) fn abrir_volta(&mut self, uuid: String, texto: String, cx: &mut Context<Self>) {
        if self.comando_aberto.as_ref().is_none_or(|p| p.qual != Painel::Voltar) {
            self.abrir_painel(Painel::Voltar, String::new(), cx);
        }
        let Some(p) = self.comando_aberto.as_mut() else { return };
        p.erro = None;
        p.feito = None;
        p.rolagem = gpui::ScrollHandle::new();
        p.volta = Some(VoltaAberta { uuid: uuid.clone(), texto, previa: None });
        self.perguntar_no_painel(Pergunta::VoltarArquivos { mensagem: uuid.clone(), so_ver: true }, cx, move |c, r, _| {
            if let Some(v) = c.comando_aberto.as_mut().and_then(|p| p.volta.as_mut()).filter(|v| v.uuid == uuid) {
                v.previa = Some(r.map(|v| np::volta(&v)));
            }
        });
        cx.notify();
    }

    fn voltar(&mut self, arquivos: bool, conversa: bool, cx: &mut Context<Self>) {
        let ocupada = self.ocupada();
        let Some(p) = self.comando_aberto.as_mut().filter(|p| p.fazendo.is_none()) else { return };
        let Some(v) = &p.volta else { return };
        let uuid = v.uuid.clone();
        cx.notify();
        p.erro = None;
        p.feito = None;
        if ocupada {
            p.erro = Some(tr!("Espere ele terminar o turno.").into());
            return;
        }
        if !arquivos {
            self.voltar_a_conversa(cx);
            return;
        }
        p.fazendo = Some(tr!("Voltando os arquivos…"));
        self.perguntar_no_painel(Pergunta::VoltarArquivos { mensagem: uuid, so_ver: false }, cx, move |c, r, cx| {
            let Some(p) = c.comando_aberto.as_mut() else { return };
            p.fazendo = None;
            match r.map(|v| np::volta(&v)) {
                Ok(v) if v.da => {
                    p.feito = Some(if v.pulados > 0 { trn!(v.pulados, "Os arquivos voltaram; {n} ficou como estava.", "Os arquivos voltaram; {n} ficaram como estavam.") } else { tr!("Os arquivos voltaram.").into() });
                    if conversa {
                        c.voltar_a_conversa(cx);
                    }
                }
                Ok(v) => p.erro = Some(v.motivo.unwrap_or_else(|| tr!("O Claude Code não guardou os arquivos desta mensagem.").into())),
                Err(e) => p.erro = Some(e),
            }
        });
    }

    /// Abre outra conversa com o que veio antes da mensagem e põe o texto dela na caixa. A de agora continua na lista.
    fn voltar_a_conversa(&mut self, cx: &mut Context<Self>) {
        let Some((id, s)) = self.nativa() else { return };
        let Some(p) = self.comando_aberto.as_mut() else { return };
        let Some(v) = &p.volta else { return };
        let (uuid, texto) = (v.uuid.clone(), v.texto.clone());
        p.fazendo = Some(tr!("Voltando a conversa…"));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { s.voltar_conversa(&id, &uuid) }).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                cx.notify();
                match r {
                    Ok(nova) => {
                        c.comando_aberto = None;
                        // a que o leitor cortou (muito longa) não volta pela metade
                        let texto = nucleo::prompts::sem_imagens(&texto);
                        if !texto.ends_with("\n…") && !texto.trim().is_empty() {
                            cx.default_global::<Textos>().0.insert(nova.agent_id.clone(), texto);
                        }
                        c.abrir_agente(nova.agent_id, cx);
                    }
                    Err(e) => {
                        if let Some(p) = c.comando_aberto.as_mut() {
                            p.fazendo = None;
                            p.erro = Some(e.mensagem);
                        }
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn mensagens_el(&self, v: &[(String, String)], t: &Tema, cx: &mut Context<Self>) -> gpui::Div {
        div().p(px(4.)).when(v.is_empty(), |d| d.child(div().px(px(8.)).py(px(4.)).text_color(t.apagado).child(tr!("Ainda não há mensagem sua nesta conversa.")))).children(v.iter().enumerate().map(|(i, (uuid, texto))| {
            let (u, x) = (uuid.clone(), texto.clone());
            div()
                .id(SharedString::from(format!("voltar:{i}")))
                .debug_selector(move || format!("voltar:{i}"))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(5.))
                .truncate()
                .text_color(t.texto)
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .on_click(cx.listener(move |this, _, _, cx| this.abrir_volta(u.clone(), x.clone(), cx)))
                .child(texto.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect::<String>())
        }))
    }

    pub(super) fn volta_el(&self, p: &PainelAberto, v: &VoltaAberta, t: &Tema, cx: &mut Context<Self>) -> gpui::Div {
        let livre = p.fazendo.is_none();
        let botao = |id, rotulo, arquivos: bool, conversa: bool| {
            botao_do_aviso(id, rotulo, t).when(!livre, |d| d.opacity(0.5)).on_click(cx.listener(move |this: &mut Conversa, _, _, cx| this.voltar(arquivos, conversa, cx)))
        };
        let apagado = |s: String| div().text_size(px(12.)).text_color(t.apagado).child(s);
        let muda = matches!(&v.previa, Some(Ok(x)) if x.da && !x.arquivos.is_empty());
        let previa = match &v.previa {
            None => apagado(tr!("Vendo o que mudaria nos arquivos…").into()),
            Some(Err(e)) => apagado(trf!("Os arquivos não dá para voltar: {motivo}", motivo = e)),
            Some(Ok(x)) if !x.da => apagado(x.motivo.as_ref().map_or_else(|| tr!("O Claude Code não guardou os arquivos desta mensagem.").into(), |m| trf!("Os arquivos não dá para voltar: {motivo}", motivo = m))),
            Some(Ok(x)) if x.arquivos.is_empty() => apagado(tr!("Nenhum arquivo mudou desde esta mensagem.").into()),
            Some(Ok(x)) => {
                let base = self.cwd.as_deref().unwrap_or("");
                let curto = |a: &str| a.strip_prefix(base).map(|r| r.trim_start_matches(['/', '\\'])).filter(|r| !base.is_empty() && !r.is_empty()).unwrap_or(a).to_string();
                div()
                    .debug_selector(|| "volta-arquivos".into())
                    .child(div().text_color(t.texto).child(format!("{} (+{} −{})", trn!(x.arquivos.len(), "{n} arquivo volta ao que era", "{n} arquivos voltam ao que eram"), x.linhas.0, x.linhas.1)))
                    .children(x.arquivos.iter().take(ARQUIVOS_A_VISTA).map(|a| apagado(curto(a))))
                    .when(x.arquivos.len() > ARQUIVOS_A_VISTA, |d| d.child(apagado(trf!("e mais {n}", n = x.arquivos.len() - ARQUIVOS_A_VISTA))))
                    .child(apagado(tr!("Só o que o Claude editou com as ferramentas dele; o que um comando mudou fica como está.").into()))
            }
        };
        div()
            .px(px(12.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().max_h(px(80.)).overflow_hidden().text_color(t.texto).child(v.texto.chars().take(400).collect::<String>()))
            .child(previa)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(botao("volta-conversa", tr!("Voltar a conversa"), false, true))
                    .when(muda, |d| d.child(botao("volta-so-arquivos", tr!("Voltar os arquivos"), true, false)).child(botao("volta-os-dois", tr!("Voltar os dois"), true, true))),
            )
            .child(apagado(tr!("Voltar a conversa abre outra, com tudo o que veio antes desta mensagem, e põe o texto dela na caixa. A de agora continua na lista.").into()))
    }
}

#[cfg(test)]
impl Conversa {
    /// Escreve num campo do formulário aberto.
    pub(in crate::conversa) fn escrever_na_forma_de_teste(&mut self, chave: &str, texto: &str, window: &mut Window, cx: &mut Context<Self>) {
        let f = self.comando_aberto.as_ref().and_then(|p| p.forma.as_ref()).expect("formulário aberto");
        match f.entradas.get(chave).expect("campo à vista") {
            Entrada::Linha(c) => c.clone().update(cx, |c, cx| c.set_value(texto.to_string(), window, cx)),
            Entrada::Bloco(c) => c.clone().update(cx, |c, cx| c.set_value(texto.to_string(), window, cx)),
        }
    }

    pub(in crate::conversa) fn buscar_plugin_de_teste(&mut self, texto: &str, window: &mut Window, cx: &mut Context<Self>) {
        let c = self.comando_aberto.as_ref().and_then(|p| p.lojas.as_ref()).expect("lojas abertas").busca.0.clone();
        c.update(cx, |c, cx| c.set_value(texto.to_string(), window, cx));
    }
}
