//! A busca no arquivo aberto (Ctrl+F) e o substituir (Ctrl+H), como o "Find" do VS Code, no lugar do painel do
//! gpui-kit (o editor nasce com `searchable(false)`: o atalho sobe do editor até aqui). Digitando, o editor já vai à
//! primeira ocorrência a partir do cursor e a seleciona; Enter e F3 vão à próxima, Shift+Enter e Shift+F3 à anterior.
//! Aa (Alt+C), palavra inteira (Alt+W), expressão regular (Alt+R, com $1 e ${nome} na troca) e buscar só no trecho
//! selecionado (Alt+L). As ocorrências ficam realçadas no texto e marcadas na barra de rolagem, com "3 de 12" no
//! painel. Substituir (Enter no campo da troca) troca a atual e vai à próxima; Substituir tudo (Ctrl+Alt+Enter) é uma
//! troca só (um Ctrl+Z desfaz). Alt+Enter põe um cursor em cada ocorrência. Esc fecha e deixa a ocorrência
//! selecionada; o texto buscado fica para a próxima vez. Ctrl+F com texto selecionado (ou com o cursor numa palavra)
//! começa por ele.

use super::*;
use crate::ide::busca::{self, Busca as Expressao, Opcoes};
use gpui::{Div, EntityId, Focusable, Hsla, KeyBinding, Stateful, WeakEntity};
use gpui_kit::component::input::{self as kit, EditorState, OverviewRulerDecoration, OverviewRulerDecorationCollection, OverviewRulerLane, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle};
use std::ops::Range;

gpui::actions!(
    escritorio_localizar,
    [
        /// A próxima ocorrência (F3).
        ProximoAchado,
        /// A ocorrência anterior (Shift+F3).
        AchadoAnterior,
        AlternarMaiusculas,
        AlternarPalavra,
        AlternarRegex,
        /// Buscar só no trecho selecionado.
        AlternarNaSelecao,
        SubstituirTodos,
        /// Um cursor em cada ocorrência.
        SelecionarAchados,
    ]
);

/// O contexto das teclas: o editor da IDE e o painel por cima dele.
pub(crate) const CONTEXTO: &str = "EditorDaIde";
/// Mais que isso não é realçado (como no VS Code, que para em 19.999).
const MAX_ACHADOS: usize = 19_999;

/// As teclas do painel (fixas, como as do painel do gpui-kit; o Ctrl+F e o Ctrl+H ficam nos atalhos).
pub(crate) fn ligar_teclas(cx: &mut App) {
    let c = Some(CONTEXTO);
    cx.bind_keys([
        KeyBinding::new("f3", ProximoAchado, c),
        KeyBinding::new("shift-f3", AchadoAnterior, c),
        KeyBinding::new("alt-c", AlternarMaiusculas, c),
        KeyBinding::new("alt-w", AlternarPalavra, c),
        KeyBinding::new("alt-r", AlternarRegex, c),
        KeyBinding::new("alt-l", AlternarNaSelecao, c),
        KeyBinding::new("ctrl-alt-enter", SubstituirTodos, c),
        KeyBinding::new("alt-enter", SelecionarAchados, c),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Opcao {
    Maiusculas,
    Palavra,
    Regex,
}

/// A busca no arquivo: uma por vez, presa ao editor do último Ctrl+F.
pub(super) struct Localizar {
    editor: WeakEntity<EditorState>,
    id: EntityId,
    aberto: bool,
    /// O editor deixa trocar (não é a vista de uma diferença).
    editavel: bool,
    campo: Entity<InputState>,
    troca: Entity<InputState>,
    maiusculas: bool,
    palavra: bool,
    regex: bool,
    mostrar_troca: bool,
    /// "Buscar na seleção": só dentro deste trecho.
    escopo: Option<Range<usize>>,
    /// A seleção quando a busca abriu (andar pelas ocorrências muda a seleção; o "Buscar na seleção" usa esta).
    selecao_inicial: Range<usize>,
    /// De onde a busca começa a cada tecla: a seleção ao abrir; depois, a ocorrência a que se foi.
    ancora: usize,
    achados: Vec<Range<usize>>,
    atual: Option<usize>,
    limitado: bool,
    erro: Option<String>,
    realces: Option<RangeDecorationCollection>,
    regua: Option<OverviewRulerDecorationCollection>,
    _campos: Vec<Subscription>,
    _editor: Option<Subscription>,
}

impl Localizar {
    /// O que o painel mostra ao lado do campo: "3 de 12", "? de 12" (o cursor saiu das ocorrências) ou nada achado.
    fn contagem(&self, cx: &App) -> Option<(String, bool)> {
        if self.campo.read(cx).value().is_empty() {
            return None;
        }
        if self.erro.is_some() {
            return Some((tr!("Expressão inválida").into(), true));
        }
        if self.achados.is_empty() {
            return Some((tr!("Nenhum resultado").into(), true));
        }
        let n = if self.limitado { format!("{}+", traducao::milhar(self.achados.len() as u64)) } else { traducao::milhar(self.achados.len() as u64) };
        Some((
            match self.atual {
                Some(i) => trf!("{i} de {n}", i = traducao::milhar(i as u64 + 1), n),
                None => trf!("? de {n}", n),
            },
            false,
        ))
    }

    fn opcoes(&self, cx: &App) -> Opcoes {
        Opcoes { texto: self.campo.read(cx).value().to_string(), maiusculas: self.maiusculas, palavra: self.palavra, regex: self.regex, ..Default::default() }
    }

    fn foco_no_painel(&self, window: &Window, cx: &App) -> bool {
        self.campo.read(cx).focus_handle(cx).is_focused(window) || self.troca.read(cx).focus_handle(cx).is_focused(window)
    }

    #[cfg(test)]
    pub(super) fn campo_de_teste(&self) -> &Entity<InputState> {
        &self.campo
    }

    #[cfg(test)]
    pub(super) fn troca_de_teste(&self) -> &Entity<InputState> {
        &self.troca
    }

    /// Tira os realces do editor.
    fn apagar_realces(&mut self, cx: &mut App) {
        if let Some(r) = self.realces.take() {
            r.dispose(cx);
        }
        if let Some(r) = self.regua.take() {
            r.dispose(cx);
        }
    }
}

/// O texto com as ocorrências `faixas` trocadas (os grupos no modo regex; uma troca com quebra de linha ganha o fim de
/// linha do arquivo).
pub(super) fn trocar_em(texto: &str, expr: &Expressao, faixas: &[Range<usize>], modelo: &str) -> String {
    let fim = busca::fim_de_linha(texto);
    let mut out = String::with_capacity(texto.len());
    let mut pos = 0;
    for f in faixas {
        out.push_str(&texto[pos..f.start]);
        out.push_str(&troca_de(texto, expr, f, modelo, fim));
        pos = f.end;
    }
    out.push_str(&texto[pos..]);
    out
}

fn troca_de(texto: &str, expr: &Expressao, f: &Range<usize>, modelo: &str, fim: &str) -> String {
    let novo = expr.troca_de(texto, f, modelo);
    if novo.contains('\n') { linguagens::edicao::com_fim_de_linha(&novo, fim) } else { novo }
}

/// A ocorrência para onde ir a partir da seleção `sel`: a seguinte (ou a anterior) à que está selecionada; com o
/// cursor fora delas, a primeira depois dele (ou a última antes), dando a volta no fim do arquivo.
pub(super) fn vizinha(achados: &[Range<usize>], sel: &Range<usize>, frente: bool) -> Option<usize> {
    let n = achados.len();
    if n == 0 {
        return None;
    }
    Some(match achados.iter().position(|r| r == sel) {
        Some(i) if frente => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None if frente => achados.iter().position(|r| r.start >= sel.end).unwrap_or(0),
        None => achados.iter().rposition(|r| r.end <= sel.start).unwrap_or(n - 1),
    })
}

impl Ide {
    /// Ctrl+F (com `troca`, Ctrl+H) no editor `ed` ou no painel: abre a busca começando pelo texto selecionado (ou pela
    /// palavra do cursor) e põe o foco no campo, com o texto todo selecionado.
    pub(super) fn abrir_localizar(&mut self, ed: &Entity<EditorState>, troca: bool, editavel: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (texto, sel) = {
            let e = ed.read(cx);
            (e.value().to_string(), e.selected_range())
        };
        self.criar_localizar(window, cx);
        let ja_no_painel = self.localizar.as_ref().is_some_and(|l| l.aberto && l.id == ed.entity_id() && l.foco_no_painel(window, cx));
        self.prender_localizar(ed, editavel, cx);
        let Some(l) = self.localizar.as_mut() else { return };
        if !ja_no_painel {
            let semente = if sel.is_empty() {
                let r = super::comandos_editor::palavra_em(&texto, sel.start);
                texto.get(r).unwrap_or_default().to_string()
            } else {
                texto.get(sel.clone()).unwrap_or_default().to_string()
            };
            if !semente.is_empty() && !semente.contains('\n') {
                let semente = if l.regex { regex::escape(&semente) } else { semente };
                l.campo.update(cx, |c, cx| c.set_value(semente, window, cx));
            }
            l.selecao_inicial = sel.clone();
            l.ancora = sel.start;
        }
        l.aberto = true;
        l.mostrar_troca = l.editavel && (troca || l.mostrar_troca);
        let campo = if troca && l.mostrar_troca { l.troca.clone() } else { l.campo.clone() };
        campo.update(cx, |c, cx| {
            c.focus(window, cx);
            c.select_all(window, cx);
        });
        self.recalcular_localizar(!ja_no_painel, cx);
    }

    /// Os campos do painel, uma vez.
    fn criar_localizar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.localizar.is_some() {
            return;
        }
        let campo = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Buscar")));
        let troca = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Substituir")));
        let subs = vec![
            cx.subscribe_in(&campo, window, |this: &mut Ide, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.recalcular_localizar(true, cx),
                InputEvent::PressEnter { shift, .. } => this.ir_localizar(!shift, window, cx),
                _ => {}
            }),
            cx.subscribe_in(&troca, window, |this: &mut Ide, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.substituir_um(window, cx);
                }
            }),
        ];
        self.localizar = Some(Localizar {
            editor: WeakEntity::new_invalid(),
            id: cx.entity_id(),
            aberto: false,
            editavel: true,
            campo,
            troca,
            maiusculas: false,
            palavra: false,
            regex: false,
            mostrar_troca: false,
            escopo: None,
            selecao_inicial: 0..0,
            ancora: 0,
            achados: Vec::new(),
            atual: None,
            limitado: false,
            erro: None,
            realces: None,
            regua: None,
            _campos: subs,
            _editor: None,
        });
    }

    /// Prende a busca ao editor `ed` (saindo de outro, os realces de lá somem) e acompanha o texto dele.
    fn prender_localizar(&mut self, ed: &Entity<EditorState>, editavel: bool, cx: &mut Context<Self>) {
        let Some(l) = self.localizar.as_mut() else { return };
        if l.id != ed.entity_id() || l.editor.upgrade().is_none() {
            l.apagar_realces(cx);
            l.id = ed.entity_id();
            l.editor = ed.downgrade();
            l.escopo = None;
            l.atual = None;
            l._editor = Some(cx.subscribe(ed, |this: &mut Ide, _, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    this.recalcular_localizar(false, cx);
                }
            }));
        }
        l.editavel = editavel;
        if !editavel {
            l.mostrar_troca = false;
        }
    }

    /// Para os testes: quantas ocorrências, a atual, o texto buscado e se o Substituir está à mostra.
    #[cfg(test)]
    pub(super) fn estado_localizar(&self, cx: &App) -> Option<(usize, Option<usize>, String, bool)> {
        self.localizar.as_ref().filter(|l| l.aberto).map(|l| (l.achados.len(), l.atual, l.campo.read(cx).value().to_string(), l.mostrar_troca))
    }

    /// Para os testes: o foco está num campo do painel.
    #[cfg(test)]
    pub(super) fn foco_na_busca(&self, window: &Window, cx: &App) -> bool {
        self.localizar.as_ref().is_some_and(|l| l.foco_no_painel(window, cx))
    }

    /// A busca está aberta neste editor?
    pub(super) fn localizar_aberto(&self, ed: &Entity<EditorState>) -> bool {
        self.localizar.as_ref().is_some_and(|l| l.aberto && l.id == ed.entity_id())
    }

    /// O editor da busca aberta.
    fn editor_da_busca(&self) -> Option<Entity<EditorState>> {
        self.localizar.as_ref().filter(|l| l.aberto).and_then(|l| l.editor.upgrade())
    }

    /// Busca de novo (o texto buscado, as opções ou o arquivo mudaram). `saltar`: vai à primeira ocorrência a partir
    /// da âncora e a seleciona (digitando no campo); sem ele (o arquivo mudou), só acompanha.
    pub(super) fn recalcular_localizar(&mut self, saltar: bool, cx: &mut Context<Self>) {
        let Some(ed) = self.editor_da_busca() else { return };
        let t = Tema::global(cx).clone();
        let Some(l) = self.localizar.as_mut() else { return };
        let texto = ed.read(cx).value().to_string();
        let antes = l.atual.and_then(|i| l.achados.get(i).cloned());
        if let Some(e) = l.escopo.as_mut() {
            e.end = e.end.min(texto.len());
            e.start = e.start.min(e.end);
        }
        l.achados.clear();
        l.limitado = false;
        l.erro = None;
        let op = l.opcoes(cx);
        if !op.texto.is_empty() {
            match Expressao::nova(&op) {
                Ok(x) => {
                    let mut v = match &l.escopo {
                        Some(e) => x.achar(&texto, usize::MAX).into_iter().filter(|r| r.start >= e.start && r.end <= e.end).collect(),
                        None => x.achar(&texto, MAX_ACHADOS + 1),
                    };
                    if v.len() > MAX_ACHADOS {
                        v.truncate(MAX_ACHADOS);
                        l.limitado = true;
                    }
                    l.achados = v;
                }
                Err(e) => l.erro = Some(e),
            }
        }
        l.atual = if saltar {
            let a = l.escopo.as_ref().map_or(l.ancora, |e| l.ancora.max(e.start));
            (!l.achados.is_empty()).then(|| l.achados.iter().position(|r| r.start >= a).unwrap_or(0))
        } else {
            antes.and_then(|a| l.achados.iter().position(|r| r.start >= a.start))
        };
        if saltar && let Some(r) = l.atual.and_then(|i| l.achados.get(i).cloned()) {
            ed.update(cx, |e, cx| e.set_selected_range(r, cx));
        }
        pintar(l, &ed, &t, cx);
        cx.notify();
    }

    /// A próxima ocorrência (ou a anterior) a partir da seleção do editor.
    pub(super) fn ir_localizar(&mut self, frente: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor_da_busca() else { return };
        let t = Tema::global(cx).clone();
        let Some(l) = self.localizar.as_mut() else { return };
        let sel = ed.read(cx).selected_range();
        let Some(i) = vizinha(&l.achados, &sel, frente) else { return };
        let r = l.achados[i].clone();
        l.atual = Some(i);
        l.ancora = r.start;
        ed.update(cx, |e, cx| e.set_selected_range(r, cx));
        pintar(l, &ed, &t, cx);
        cx.notify();
    }

    /// F3 e Shift+F3 no editor: com a busca fechada, reabre com o texto de antes (sem tirar o foco do editor); sem
    /// texto buscado ainda, abre o painel.
    fn f3(&mut self, ed: &Entity<EditorState>, frente: bool, editavel: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.localizar_aberto(ed) {
            let tem_texto = self.localizar.as_ref().is_some_and(|l| !l.campo.read(cx).value().is_empty());
            if !tem_texto {
                self.abrir_localizar(ed, false, editavel, window, cx);
                return;
            }
            self.prender_localizar(ed, editavel, cx);
            if let Some(l) = self.localizar.as_mut() {
                l.aberto = true;
            }
            self.recalcular_localizar(false, cx);
        }
        self.ir_localizar(frente, window, cx);
    }

    /// Esc: fecha, deixa a ocorrência selecionada e devolve o foco ao editor.
    pub(super) fn fechar_localizar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ed = self.editor_da_busca();
        if let Some(l) = self.localizar.as_mut() {
            l.aberto = false;
            l.escopo = None;
            l.apagar_realces(cx);
        }
        if let Some(ed) = ed {
            ed.update(cx, |e, cx| e.focus(window, cx));
        }
        cx.notify();
    }

    /// Aa, ab e .*: busca de novo a partir de onde estava.
    pub(super) fn alternar_localizar(&mut self, o: Opcao, cx: &mut Context<Self>) {
        let Some(l) = self.localizar.as_mut().filter(|l| l.aberto) else { return };
        match o {
            Opcao::Maiusculas => l.maiusculas = !l.maiusculas,
            Opcao::Palavra => l.palavra = !l.palavra,
            Opcao::Regex => l.regex = !l.regex,
        }
        if let Some(r) = l.atual.and_then(|i| l.achados.get(i)) {
            l.ancora = r.start;
        }
        self.recalcular_localizar(true, cx);
    }

    /// Buscar na seleção (liga com o trecho selecionado; desliga voltando ao arquivo todo).
    pub(super) fn alternar_na_selecao(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.editor_da_busca() else { return };
        let Some(l) = self.localizar.as_mut() else { return };
        if l.escopo.take().is_none() {
            let sel = ed.read(cx).selected_range();
            // a seleção de agora, se não for só uma ocorrência que a busca selecionou; senão, a de quando abriu
            let trecho = if !sel.is_empty() && !l.achados.contains(&sel) { sel } else { l.selecao_inicial.clone() };
            if trecho.is_empty() {
                self.nota(tr!("Selecione o trecho onde buscar e ligue de novo.").into());
                cx.notify();
                return;
            }
            l.ancora = trecho.start;
            l.escopo = Some(trecho);
        }
        self.recalcular_localizar(true, cx);
    }

    /// Substituir: troca a ocorrência selecionada e vai à próxima (se a seleção não está numa, primeiro vai até ela).
    pub(super) fn substituir_um(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor_da_busca() else { return };
        let Some(l) = self.localizar.as_mut().filter(|l| l.editavel) else { return };
        let (texto, sel) = {
            let e = ed.read(cx);
            (e.value().to_string(), e.selected_range())
        };
        let Ok(expr) = Expressao::nova(&l.opcoes(cx)) else { return };
        if !l.achados.contains(&sel) {
            self.ir_localizar(true, window, cx);
            return;
        }
        let modelo = l.troca.read(cx).value().to_string();
        let novo = troca_de(&texto, &expr, &sel, &modelo, busca::fim_de_linha(&texto));
        l.ancora = sel.start + novo.len();
        if let Some(e) = l.escopo.as_mut() {
            e.end = (e.end + novo.len()).saturating_sub(sel.len());
        }
        ed.update(cx, |e, cx| e.replace(novo, window, cx));
        self.recalcular_localizar(true, cx);
    }

    /// Substituir tudo (no trecho, com "Buscar na seleção"): uma troca só no editor, que um Ctrl+Z desfaz.
    pub(super) fn substituir_todos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor_da_busca() else { return };
        self.recalcular_localizar(false, cx);
        let Some(l) = self.localizar.as_mut().filter(|l| l.editavel && !l.achados.is_empty()) else { return };
        let Ok(expr) = Expressao::nova(&l.opcoes(cx)) else { return };
        let texto = ed.read(cx).value().to_string();
        let modelo = l.troca.read(cx).value().to_string();
        let n = l.achados.len();
        let novo = trocar_em(&texto, &expr, &l.achados, &modelo);
        if let Some(e) = l.escopo.as_mut() {
            e.end = (e.end + novo.len()).saturating_sub(texto.len());
        }
        if let Some((faixa, trecho)) = busca::diferenca(&texto, &novo) {
            let trecho = trecho.to_string();
            ed.update(cx, |e, cx| {
                e.set_selected_range(faixa, cx);
                e.replace(trecho, window, cx);
            });
        }
        self.nota(traducao::trn!(n, "{n} ocorrência substituída", "{n} ocorrências substituídas"));
        self.recalcular_localizar(false, cx);
    }

    /// Alt+Enter: um cursor em cada ocorrência, e a busca fecha (como no VS Code).
    pub(super) fn selecionar_achados(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor_da_busca() else { return };
        let Some(achados) = self.localizar.as_ref().map(|l| l.achados.clone()).filter(|a| !a.is_empty()) else { return };
        self.fechar_localizar(window, cx);
        ed.update(cx, |e, cx| {
            e.set_selected_range(achados[0].clone(), cx);
            for r in achados.into_iter().skip(1) {
                e.add_selection(r, cx);
            }
        });
    }

    /// Mostra ou esconde a linha do Substituir.
    fn alternar_troca_localizar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.localizar.as_mut().filter(|l| l.editavel) else { return };
        l.mostrar_troca = !l.mostrar_troca;
        let campo = if l.mostrar_troca { l.troca.clone() } else { l.campo.clone() };
        campo.update(cx, |c, cx| c.focus(window, cx));
        cx.notify();
    }

    /// Liga no elemento do editor o Ctrl+F e o Ctrl+H (que o editor deixa subir), o Esc e as teclas do painel.
    pub(super) fn localizar_no_editor(&self, d: Stateful<Div>, ed: &Entity<EditorState>, editavel: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (e1, e2, e3, e4, e5) = (ed.clone(), ed.clone(), ed.clone(), ed.clone(), ed.clone());
        let aberto = |this: &Ide, ed: &Entity<EditorState>| this.localizar_aberto(ed);
        macro_rules! no_painel {
            ($d:expr, $acao:ty, $f:expr) => {{
                let ed = ed.clone();
                $d.on_action(cx.listener(move |this, _: &$acao, window, cx| {
                    if aberto(this, &ed) {
                        let f: fn(&mut Ide, &mut Window, &mut Context<Ide>) = $f;
                        f(this, window, cx);
                    } else {
                        cx.propagate();
                    }
                }))
            }};
        }
        let d = d
            .key_context(CONTEXTO)
            .on_action(cx.listener(move |this, _: &kit::Search, window, cx| this.abrir_localizar(&e1, false, editavel, window, cx)))
            .on_action(cx.listener(move |this, _: &kit::Replace, window, cx| this.abrir_localizar(&e2, true, editavel, window, cx)))
            .on_action(cx.listener(move |this, _: &ProximoAchado, window, cx| this.f3(&e3, true, editavel, window, cx)))
            .on_action(cx.listener(move |this, _: &AchadoAnterior, window, cx| this.f3(&e4, false, editavel, window, cx)))
            .on_action(cx.listener(move |this, _: &kit::Escape, window, cx| {
                if this.localizar_aberto(&e5) {
                    this.fechar_localizar(window, cx);
                } else {
                    cx.propagate();
                }
            }));
        let d = no_painel!(d, AlternarMaiusculas, |this, _, cx| this.alternar_localizar(Opcao::Maiusculas, cx));
        let d = no_painel!(d, AlternarPalavra, |this, _, cx| this.alternar_localizar(Opcao::Palavra, cx));
        let d = no_painel!(d, AlternarRegex, |this, _, cx| this.alternar_localizar(Opcao::Regex, cx));
        let d = no_painel!(d, AlternarNaSelecao, |this, _, cx| this.alternar_na_selecao(cx));
        let d = no_painel!(d, SubstituirTodos, |this, window, cx| this.substituir_todos(window, cx));
        no_painel!(d, SelecionarAchados, |this, window, cx| this.selecionar_achados(window, cx))
    }

    /// O painel, no canto de cima do editor `ed` (só no editor onde a busca está aberta).
    pub(super) fn localizar_el(&self, ed: &Entity<EditorState>, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let l = self.localizar.as_ref().filter(|l| l.aberto && l.id == ed.entity_id())?;
        let tam = px(t.fontes.ui_tamanho * 0.8125);
        let ico = |nome: &str| svg().path(SharedString::from(format!("icons/{nome}.svg")));
        let alternancia = |id: &'static str, icone: &'static str, ligado: bool, dica: &'static str, o: Opcao| {
            div()
                .id(id)
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .border_1()
                .border_color(if ligado { t.foco } else { gpui::transparent_black() })
                .when(ligado, |d| d.bg(t.foco.opacity(0.18)))
                .when(!ligado, |d| d.hover(|d| d.bg(t.hover)))
                .tooltip(crate::dica::dica(dica))
                .on_click(cx.listener(move |this, _, _, cx| this.alternar_localizar(o, cx)))
                .child(ico(icone).size(px(14.)).text_color(if ligado { t.texto } else { t.apagado }))
        };
        let botao = |id: &'static str, icone: &'static str, dica: &'static str, ativo: bool| {
            div()
                .id(id)
                .flex_none()
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .when(ativo, |d| d.hover(|d| d.bg(t.hover)))
                .when(!ativo, |d| d.opacity(0.4))
                .tooltip(crate::dica::dica(dica))
                .child(ico(icone).size(px(15.)).text_color(t.texto))
        };
        let caixa = |campo: &Entity<InputState>, erro: bool| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(1.))
                .h(px(26.))
                .pl(px(6.))
                .pr(px(2.))
                .rounded(px(3.))
                .border_1()
                .border_color(if erro { t.erro } else { t.linha_forte })
                .bg(t.el_fundo)
                .child(div().flex_1().min_w_0().child(Input::new(campo).appearance(false).bordered(false).with_size(Size::Size(tam / 0.875 * 1.05))))
        };
        let tem = !l.achados.is_empty();
        let contagem = l.contagem(cx);
        let primeira = div()
            .flex()
            .items_center()
            .gap(px(3.))
            .when(l.editavel, |d| {
                d.child(
                    div()
                        .id("localizar-seta")
                        .flex_none()
                        .w(px(16.))
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.))
                        .hover(|d| d.bg(t.hover))
                        .tooltip(crate::dica::dica(if l.mostrar_troca { tr!("Esconder o Substituir") } else { tr!("Substituir (Ctrl+H)") }))
                        .on_click(cx.listener(|this, _, window, cx| this.alternar_troca_localizar(window, cx)))
                        .child(ico(if l.mostrar_troca { "chevron-down" } else { "chevron-right" }).size(px(14.)).text_color(t.apagado)),
                )
            })
            .child(
                caixa(&l.campo, l.erro.is_some())
                    .child(alternancia("localizar-aa", "case-sensitive", l.maiusculas, tr!("Diferenciar maiúsculas e minúsculas (Alt+C)"), Opcao::Maiusculas))
                    .child(alternancia("localizar-ab", "whole-word", l.palavra, tr!("Palavra inteira (Alt+W)"), Opcao::Palavra))
                    .child(alternancia("localizar-re", "regex", l.regex, tr!("Expressão regular (Alt+R; grupos na troca: $1, ${nome})"), Opcao::Regex)),
            )
            .child(
                div()
                    .id("localizar-contagem")
                    .debug_selector(|| "localizar-contagem".into())
                    .flex_none()
                    .min_w(px(78.))
                    .px(px(4.))
                    .text_size(tam)
                    .whitespace_nowrap()
                    .when_some(contagem, |d, (s, ruim)| d.text_color(if ruim { t.erro } else { t.apagado }).child(s))
                    .when_some(l.erro.clone(), |d, e| d.tooltip(crate::dica::dica(e))),
            )
            .child(botao("localizar-anterior", "arrow-up", tr!("Ocorrência anterior (Shift+Enter, Shift+F3)"), tem).on_click(cx.listener(|this, _, window, cx| this.ir_localizar(false, window, cx))))
            .child(botao("localizar-proximo", "arrow-down", tr!("Próxima ocorrência (Enter, F3)"), tem).on_click(cx.listener(|this, _, window, cx| this.ir_localizar(true, window, cx))))
            .child(
                botao("localizar-na-selecao", "square-dashed-text", tr!("Buscar na seleção (Alt+L)"), true)
                    .when(l.escopo.is_some(), |d| d.border_1().border_color(t.foco).bg(t.foco.opacity(0.18)))
                    .on_click(cx.listener(|this, _, _, cx| this.alternar_na_selecao(cx))),
            )
            .child(botao("localizar-fechar", "x", tr!("Fechar (Esc)"), true).on_click(cx.listener(|this, _, window, cx| this.fechar_localizar(window, cx))));
        let segunda = (l.mostrar_troca && l.editavel).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(3.))
                .child(div().flex_none().w(px(16.)))
                .child(caixa(&l.troca, false))
                .child(botao("localizar-substituir", "replace", tr!("Substituir (Enter)"), tem).on_click(cx.listener(|this, _, window, cx| this.substituir_um(window, cx))))
                .child(botao("localizar-substituir-tudo", "replace-all", tr!("Substituir tudo (Ctrl+Alt+Enter)"), tem).on_click(cx.listener(|this, _, window, cx| this.substituir_todos(window, cx))))
                // o espaço da contagem e dos outros botões, para os dois campos ficarem do mesmo tamanho
                .child(div().flex_none().w(px(78. + 22. * 2. + 9.)))
        });
        Some(
            div()
                .id("localizar")
                .debug_selector(|| "localizar".into())
                .occlude()
                .absolute()
                .top_0()
                .right(px(16.))
                .w(px(470.))
                .max_w(gpui::relative(0.92))
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(4.))
                .py(px(4.))
                .bg(t.caixa.fundo)
                .border_1()
                .border_t_0()
                .border_color(t.caixa.borda)
                .rounded_b(px(4.))
                .shadow_md()
                .font_family(SharedString::from(t.fontes.ui.clone()))
                .text_size(tam)
                .text_color(t.texto)
                .child(primeira)
                .children(segunda)
                .into_any_element(),
        )
    }
}

/// Realça as ocorrências no texto (a atual mais forte; o trecho do "Buscar na seleção" por baixo) e as marca na barra
/// de rolagem.
fn pintar(l: &mut Localizar, ed: &Entity<EditorState>, t: &Tema, cx: &mut App) {
    let mut faixas: Vec<RangeDecoration> = Vec::with_capacity(l.achados.len() + 1);
    if let Some(e) = &l.escopo {
        faixas.push(RangeDecoration::new(e.clone()).with_style(RangeDecorationStyle::Fill).with_color(t.editor.achado_escopo));
    }
    faixas.extend(l.achados.iter().enumerate().map(|(i, r)| {
        let cor = if Some(i) == l.atual { t.editor.achado_atual } else { t.editor.achado };
        RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Fill).with_color(cor)
    }));
    let marca = Hsla { a: t.editor.achado.a.max(0.75), ..t.editor.achado };
    let marcas: Vec<OverviewRulerDecoration> = l.achados.iter().map(|r| OverviewRulerDecoration::new(r.clone()).with_lane(OverviewRulerLane::Center).with_color(marca)).collect();
    match &l.realces {
        Some(c) => c.set(faixas, cx),
        None => l.realces = Some(ed.update(cx, |e, cx| e.create_range_decorations_collection(faixas, cx))),
    }
    match &l.regua {
        Some(c) => c.set(marcas, cx),
        None => l.regua = Some(ed.update(cx, |e, cx| e.create_overview_ruler_decorations_collection(marcas, cx))),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_vizinha_da_a_volta() {
        let a = vec![2..4, 10..12, 20..22];
        // na selecionada: a seguinte e a anterior, com a volta
        assert_eq!(vizinha(&a, &(10..12), true), Some(2));
        assert_eq!(vizinha(&a, &(20..22), true), Some(0));
        assert_eq!(vizinha(&a, &(2..4), false), Some(2));
        // o cursor fora delas: a primeira depois dele, a última antes
        assert_eq!(vizinha(&a, &(5..5), true), Some(1));
        assert_eq!(vizinha(&a, &(25..25), true), Some(0));
        assert_eq!(vizinha(&a, &(15..15), false), Some(1));
        assert_eq!(vizinha(&a, &(0..0), false), Some(2));
        assert_eq!(vizinha(&[], &(0..0), true), None);
    }

    #[test]
    fn trocar_em_usa_os_grupos_e_o_fim_de_linha() {
        let op = Opcoes { texto: r"(\w+)=(\d)".into(), regex: true, ..Default::default() };
        let x = Expressao::nova(&op).unwrap();
        let t = "a=1\r\nb=2\r\n";
        let f = x.achar(t, usize::MAX);
        assert_eq!(trocar_em(t, &x, &f, "$2:$1"), "1:a\r\n2:b\r\n");
        // só as faixas pedidas (o "Buscar na seleção")
        assert_eq!(trocar_em(t, &x, &f[1..], "$1\\n$2"), "a=1\r\nb\r\n2\r\n");
    }
}
