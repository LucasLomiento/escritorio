//! A estrutura do arquivo, como no VS Code: a lista dos símbolos (Ctrl+Shift+O, ou "@" na busca rápida), a trilha em
//! cima do editor (pasta › arquivo › função onde está o cursor), as linhas do bloco atual presas no alto ao rolar
//! ("sticky scroll") e o minimapa na direita.
//!
//! Os símbolos vêm do servidor de linguagem (`lsp/estrutura.rs`, o último resultado guardado); num Markdown sem
//! servidor, os títulos. As linhas presas usam os símbolos e, sem eles, as regiões que o editor sabe dobrar. O minimapa
//! desenha cada linha como um traço (o recuo e o comprimento do texto), com a parte à vista marcada; clicar ou arrastar
//! nele rola o editor.

use super::lsp::estrutura as lsp_estrutura;
use super::*;
use gpui::{canvas, Bounds, Hsla, Pixels};
use gpui_kit::component::input::{EditorState, RopeExt};
use linguagens::lsp_types::{DocumentSymbol, SymbolKind};

/// Linhas presas no alto, no máximo (o `editor.stickyScroll.maxLineCount` do VS Code).
const MAX_PRESAS: usize = 5;
/// A largura do minimapa.
pub(super) const LARGURA_MINIMAPA: f32 = 64.;
/// A altura de cada linha no minimapa (encolhe nos arquivos que não cabem).
const LINHA_MINIMAPA: f32 = 2.;
/// A largura de um caractere no minimapa.
const COLUNA_MINIMAPA: f32 = 0.9;
/// Linhas lidas para o minimapa, no máximo (o resto não aparece).
const MAX_LINHAS_MINIMAPA: usize = 50_000;

/// Um símbolo do arquivo numa lista plana (na ordem do arquivo, os de dentro depois do de fora).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Simbolo {
    pub nome: String,
    pub detalhe: Option<String>,
    pub tipo: SymbolKind,
    /// A profundidade (0: no arquivo).
    pub nivel: usize,
    /// O caminho dos de fora ("Ide › salvar").
    pub de: String,
    /// Onde o nome está (de 0).
    pub linha: u32,
    pub coluna: u32,
    /// As linhas que o símbolo cobre (de 0).
    pub ini: u32,
    pub fim: u32,
}

/// Os símbolos em árvore numa lista plana.
pub(crate) fn achatar(v: &[DocumentSymbol]) -> Vec<Simbolo> {
    fn ir(v: &[DocumentSymbol], nivel: usize, de: &str, out: &mut Vec<Simbolo>) {
        let mut v: Vec<&DocumentSymbol> = v.iter().collect();
        v.sort_by_key(|s| (s.range.start.line, s.range.start.character));
        for s in v {
            out.push(Simbolo {
                nome: s.name.clone(),
                detalhe: s.detail.clone().filter(|d| !d.trim().is_empty()),
                tipo: s.kind,
                nivel,
                de: de.to_string(),
                linha: s.selection_range.start.line,
                coluna: s.selection_range.start.character,
                ini: s.range.start.line,
                fim: s.range.end.line,
            });
            if let Some(f) = s.children.as_deref().filter(|f| !f.is_empty()) {
                let de = if de.is_empty() { s.name.clone() } else { format!("{de} › {}", s.name) };
                ir(f, nivel + 1, &de, out);
            }
        }
    }
    let mut out = Vec::new();
    ir(v, 0, "", &mut out);
    out
}

/// Os títulos de um Markdown como símbolos (cada um vai até o próximo do mesmo nível ou mais alto). Os blocos de
/// código ficam de fora.
pub(crate) fn titulos_do_markdown(texto: &str) -> Vec<Simbolo> {
    let mut achados: Vec<(usize, u32, String)> = Vec::new();
    let mut em_codigo = false;
    for (i, l) in texto.lines().enumerate() {
        let t = l.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            em_codigo = !em_codigo;
            continue;
        }
        if em_codigo || l.starts_with("    ") {
            continue;
        }
        let n = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&n) && t[n..].starts_with(' ') {
            let nome = t[n..].trim().trim_end_matches('#').trim().to_string();
            if !nome.is_empty() {
                achados.push((n, i as u32, nome));
            }
        }
    }
    let total = texto.lines().count().max(1) as u32;
    let mut out = Vec::new();
    let mut pilha: Vec<(usize, String)> = Vec::new();
    for (k, (n, linha, nome)) in achados.iter().enumerate() {
        let fim = achados[k + 1..].iter().find(|(m, _, _)| m <= n).map(|(_, l, _)| l.saturating_sub(1)).unwrap_or(total - 1);
        while pilha.last().is_some_and(|(m, _)| m >= n) {
            pilha.pop();
        }
        let de = pilha.iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>().join(" › ");
        out.push(Simbolo { nome: nome.clone(), detalhe: None, tipo: SymbolKind::STRING, nivel: pilha.len(), de, linha: *linha, coluna: 0, ini: *linha, fim });
        pilha.push((*n, nome.clone()));
    }
    out
}

/// Os símbolos que contêm a linha `linha`, de fora para dentro (a trilha).
pub(crate) fn em_volta(simbolos: &[Simbolo], linha: u32) -> Vec<&Simbolo> {
    let mut v: Vec<&Simbolo> = simbolos.iter().filter(|s| s.ini <= linha && linha <= s.fim).collect();
    v.sort_by_key(|s| (s.nivel, s.ini));
    // um por nível (o mais de dentro em cada um, se houver dois)
    let mut out: Vec<&Simbolo> = Vec::new();
    for s in v {
        if out.last().is_some_and(|u| u.nivel == s.nivel) {
            out.pop();
        }
        out.push(s);
    }
    out
}

/// As linhas presas no alto com o topo do editor na linha `primeira`: as que abrem os blocos que continuam abaixo do
/// topo (cada linha presa empurra a vista uma linha para baixo, como no VS Code), até `max`.
pub(crate) fn linhas_presas(blocos: &[(u32, u32)], primeira: u32, max: usize) -> Vec<u32> {
    let mut v: Vec<(u32, u32)> = blocos.iter().copied().filter(|(i, f)| f > i).collect();
    v.sort();
    v.dedup_by_key(|b| b.0);
    let mut presas: Vec<u32> = Vec::new();
    for (ini, fim) in v {
        let topo = primeira + presas.len() as u32;
        // o bloco começa acima do que está à vista e ainda não acabou na linha de baixo das presas
        if ini < topo && fim > topo && presas.last().is_none_or(|u| ini > *u) {
            presas.push(ini);
            if presas.len() == max {
                break;
            }
        }
    }
    presas
}

/// O comprimento e o recuo (em colunas) de cada linha, para o minimapa.
pub(crate) fn tracos(texto: &str) -> Vec<(u16, u16)> {
    texto
        .lines()
        .take(MAX_LINHAS_MINIMAPA)
        .map(|l| {
            let mut recuo = 0usize;
            for c in l.chars() {
                match c {
                    ' ' => recuo += 1,
                    '\t' => recuo += 4,
                    _ => break,
                }
            }
            let resto = l.trim_start().chars().count();
            (recuo.min(400) as u16, resto.min(400) as u16)
        })
        .collect()
}

impl Ide {
    /// O editor da aba ativa (de um arquivo, não de um diff).
    pub(super) fn editor_ativo(&self) -> Option<(Entity<EditorState>, String)> {
        let a = self.abas.get(self.ativa()?)?;
        match &a.vista {
            Vista::Editor(ed) if a.diff.is_none() => Some((ed.clone(), a.caminho.clone())),
            _ => None,
        }
    }

    /// Os símbolos do arquivo de um editor (os do servidor; num Markdown sem eles, os títulos).
    pub(super) fn simbolos_de(&self, ed: &Entity<EditorState>, caminho: &str, cx: &App) -> Vec<Simbolo> {
        match lsp_estrutura::simbolos(ed, cx) {
            Some(s) => achatar(&s),
            None if eh_markdown(caminho) => titulos_do_markdown(&ed.read(cx).value()),
            None => Vec::new(),
        }
    }

    /// Ctrl+Shift+O: a busca rápida com "@", os símbolos do arquivo aberto.
    pub(super) fn simbolos_do_arquivo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((ed, _)) = self.editor_ativo() {
            lsp_estrutura::pedir_simbolos(&ed, cx);
        }
        self.abrir_busca(window, cx);
        if let Some(b) = &self.busca {
            b.campo.update(cx, |c, cx| {
                c.set_value("@", window, cx);
                c.set_cursor_position(gpui_kit::component::input::Position::new(0, 1), window, cx);
            });
        }
        cx.notify();
    }

    /// Os símbolos que casam com o que vem depois do "@" (na ordem do arquivo sem nada digitado; senão, pela nota).
    pub(super) fn simbolos_achados(&self, q: &str, cx: &App) -> Vec<Simbolo> {
        let Some((ed, caminho)) = self.editor_ativo() else { return Vec::new() };
        let todos = self.simbolos_de(&ed, &caminho, cx);
        let q = q.trim_start_matches('@').trim();
        if q.is_empty() {
            return todos;
        }
        let mut v: Vec<(Simbolo, f64)> = todos.into_iter().map(|s| (pontuar(&s.nome, q), s)).filter(|(n, _)| *n > 0.).map(|(n, s)| (s, n)).collect();
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.linha.cmp(&b.0.linha)));
        v.into_iter().map(|(s, _)| s).collect()
    }

    /// Leva o cursor ao símbolo (o nome selecionado, no meio da tela).
    pub(super) fn ir_ao_simbolo(&mut self, s: &Simbolo, window: &mut Window, cx: &mut Context<Self>) {
        self.busca = None;
        if let Some((ed, _)) = self.editor_ativo() {
            self.levar_a_linha(&ed, s.linha + 1, s.coluna + 1, window, cx);
        }
        cx.notify();
    }

    /// A lista dos símbolos na busca rápida.
    pub(super) fn lista_de_simbolos(&self, q: &str, sel: usize, t: &Tema, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let achados = self.simbolos_achados(q, cx);
        if achados.is_empty() {
            let aviso = match self.editor_ativo() {
                None => tr!("Abra um arquivo para ver os símbolos dele."),
                Some((ed, c)) if !lsp_estrutura::da_simbolos(&ed, cx) && !eh_markdown(&c) => tr!("Sem servidor de linguagem que liste os símbolos deste arquivo."),
                Some(_) if q.trim_start_matches('@').trim().is_empty() => tr!("Nenhum símbolo neste arquivo (ou o servidor ainda está lendo)."),
                Some(_) => tr!("Nenhum símbolo com esse nome."),
            };
            return vec![div().px(px(14.)).py(px(12.)).text_color(t.apagado).child(aviso).into_any_element()];
        }
        let vazio = q.trim_start_matches('@').trim().is_empty();
        achados
            .into_iter()
            .enumerate()
            .take(500)
            .map(|(i, s)| {
                let (icone, cor) = lsp_estrutura::icone_do_simbolo(s.tipo);
                let s2 = s.clone();
                let recuo = if vazio { s.nivel as f32 * 14. } else { 0. };
                let extra = if vazio { s.detalhe.clone().unwrap_or_default() } else { s.de.clone() };
                div()
                    .id(SharedString::from(format!("simbolo:{i}")))
                    .debug_selector(move || format!("simbolo:{i}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(10. + recuo))
                    .pr(px(10.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .when(i == sel, |d| d.bg(t.selecionado))
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.ir_ao_simbolo(&s2, window, cx)))
                    .child(gpui::svg().path(icone).flex_none().size(px(14.)).text_color(gpui::rgb(cor)))
                    .child(div().flex_none().text_color(t.texto).child(s.nome.clone()))
                    .child(div().min_w_0().flex_1().truncate().text_size(px(t.fontes.ui_tamanho * 0.8125)).text_color(t.apagado).child(extra))
                    .child(div().flex_none().text_size(px(t.fontes.ui_tamanho * 0.8125)).text_color(t.apagado).child(trf!("linha {n}", n = s.linha + 1)))
                    .into_any_element()
            })
            .collect()
    }

    /// Abre as pastas até `rel` na árvore, seleciona e rola até ele (sem abrir o arquivo).
    pub(super) fn revelar_na_arvore(&mut self, rel: &str, cx: &mut Context<Self>) {
        let partes: Vec<&str> = rel.split('/').collect();
        for i in 1..partes.len() {
            let d = partes[..i].join("/");
            if self.abertas.insert(d.clone()) {
                self.carregar_pasta(&d, cx);
            }
        }
        self.selecao = HashSet::from([rel.to_string()]);
        self.ancora = Some(rel.to_string());
        self.revelar = Some(rel.to_string());
        self.trocar_painel(Painel::Arquivos, cx);
        cx.notify();
    }

    /// A trilha em cima do editor: as pastas e o arquivo (clique: mostra na árvore) e os símbolos onde está o cursor
    /// (clique: a lista dos símbolos).
    pub(super) fn trilha_el(&self, ed: &Entity<EditorState>, caminho: &str, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let linha = ed.read(cx).cursor_position().line;
        let simbolos = self.simbolos_de(ed, caminho, cx);
        let dentro: Vec<Simbolo> = em_volta(&simbolos, linha).into_iter().cloned().collect();
        let tam = px(t.fontes.ui_tamanho * 0.8125);
        let seta = || gpui::svg().path("icons/chevron-right.svg").flex_none().size(px(12.)).text_color(t.apagado).into_any_element();
        let mut partes: Vec<AnyElement> = Vec::new();
        let absoluto = nucleo::caminhos::e_absoluto(caminho);
        let pedacos: Vec<&str> = caminho.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        let n = pedacos.len();
        for (i, p) in pedacos.iter().enumerate() {
            if i > 0 {
                partes.push(seta());
            }
            let rel = pedacos[..=i].join("/");
            let ultimo = i + 1 == n;
            let icone = if ultimo { icones::de_arquivo(p, 14., t.escuro) } else { icones::de_pasta(p, false, 14., t.escuro) };
            partes.push(
                div()
                    .id(SharedString::from(format!("trilha:{i}")))
                    .debug_selector(move || format!("trilha:{i}"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .px(px(2.))
                    .rounded(px(3.))
                    .when(!absoluto, |d| d.hover(|d| d.bg(t.hover).text_color(t.texto)))
                    .when(ultimo || !absoluto, |d| d.child(icone))
                    .child(p.to_string())
                    .when(!absoluto, |d| d.on_click(cx.listener(move |this, _, _, cx| this.revelar_na_arvore(&rel, cx))))
                    .into_any_element(),
            );
        }
        for (i, s) in dentro.iter().enumerate() {
            partes.push(seta());
            let (icone, cor) = lsp_estrutura::icone_do_simbolo(s.tipo);
            partes.push(
                div()
                    .id(SharedString::from(format!("trilha-simbolo:{i}")))
                    .debug_selector(move || format!("trilha-simbolo:{i}"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .px(px(2.))
                    .rounded(px(3.))
                    .hover(|d| d.bg(t.hover).text_color(t.texto))
                    .child(gpui::svg().path(icone).flex_none().size(px(13.)).text_color(gpui::rgb(cor)))
                    .child(s.nome.clone())
                    .on_click(cx.listener(|this, _, window, cx| this.simbolos_do_arquivo(window, cx)))
                    .into_any_element(),
            );
        }
        div()
            .id("ide-trilha")
            .debug_selector(|| "ide-trilha".into())
            .flex_none()
            .h(px(22.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(2.))
            .overflow_x_scroll()
            .text_size(tam)
            .text_color(t.apagado)
            .font_family(SharedString::from(t.fontes.ui.clone()))
            .children(partes)
            .into_any_element()
    }

    /// As linhas do bloco atual presas no alto do editor (clique: vai até a linha).
    pub(super) fn linhas_presas_el(&self, ed: &Entity<EditorState>, caminho: &str, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::preferencias::Preferencias::global(cx).linhas_presas {
            return None;
        }
        let e = ed.read(cx);
        let primeira = e.visible_row_range()?.start as u32;
        if primeira == 0 {
            return None;
        }
        let altura = e.line_height()?;
        let texto_bounds = e.text_bounds()?;
        let caixa = e.input_bounds();
        let simbolos = self.simbolos_de(ed, caminho, cx);
        let e = ed.read(cx);
        let blocos: Vec<(u32, u32)> = if simbolos.is_empty() {
            e.fold_candidates().iter().map(|f| (f.start_line as u32, f.end_line as u32)).collect()
        } else {
            simbolos.iter().map(|s| (s.ini, s.fim)).collect()
        };
        let presas = linhas_presas(&blocos, primeira, MAX_PRESAS);
        if presas.is_empty() {
            return None;
        }
        let texto = e.text().clone();
        // a coluna 0 do texto (depois dos números das linhas), em relação à caixa do editor
        let x0 = (texto_bounds.origin.x - caixa.origin.x + e.scroll_offset().x).max(px(0.));
        let k = &t.editor;
        let linhas: Vec<AnyElement> = presas
            .iter()
            .map(|&l| {
                let ini = texto.line_start_offset(l as usize);
                let fim = texto.line_end_offset(l as usize);
                let conteudo = texto.slice(ini..fim).to_string().replace('\t', "    ");
                let ed2 = ed.clone();
                div()
                    .id(SharedString::from(format!("presa:{l}")))
                    .debug_selector(move || format!("presa:{l}"))
                    .h(altura)
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .bg(t.aba_ativa)
                    .hover(|d| d.bg(t.hover))
                    .child(div().flex_none().w(x0).h_full().flex().items_center().justify_end().pr(px(14.)).text_color(k.numero).child((l + 1).to_string()))
                    .child(div().text_color(t.texto).child(conteudo))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| this.levar_a_linha(&ed2, l + 1, 1, window, cx)))
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .id("ide-linhas-presas")
                .debug_selector(|| "ide-linhas-presas".into())
                .absolute()
                .top_0()
                .left_0()
                .right(px(14.))
                .flex()
                .flex_col()
                .border_b_1()
                .border_color(t.linha)
                .shadow_sm()
                .children(linhas)
                .into_any_element(),
        )
    }

    /// O minimapa: cada linha um traço, a parte à vista marcada; clicar ou arrastar rola o editor até ali.
    pub(super) fn minimapa_el(&self, ed: &Entity<EditorState>, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::preferencias::Preferencias::global(cx).minimapa {
            return None;
        }
        let e = ed.read(cx);
        let linhas = tracos(&e.value());
        let total = linhas.len().max(1);
        let visivel = e.visible_row_range().unwrap_or(0..0);
        let cor_texto = Hsla { a: 0.45, ..t.texto };
        let cor_vista = Hsla { a: if t.escuro { 0.12 } else { 0.1 }, ..t.texto };
        let cor_cursor = Hsla { a: 0.8, ..t.destaque };
        let cursor = e.cursor_position().line as usize;
        let ed_pinta = ed.clone();
        let rolar = move |y: Pixels, b: Bounds<Pixels>, cx: &mut App| {
            let passo = (f32::from(b.size.height) / total as f32).min(LINHA_MINIMAPA);
            let linha = (f32::from(y - b.origin.y) / passo).max(0.) as usize;
            ed_pinta.update(cx, |e, cx| {
                let Some(altura) = e.line_height() else { return };
                let vista = e.visible_row_range().map(|r| r.len()).unwrap_or(20);
                let alvo = linha.saturating_sub(vista / 2) as f64 * f64::from(f32::from(altura));
                e.set_scroll_y_f64(-alvo, cx);
            });
        };
        let (rolar1, rolar2) = (rolar.clone(), rolar);
        let id = ed.entity_id();
        Some(
            div()
                .id("ide-minimapa")
                .debug_selector(|| "ide-minimapa".into())
                .flex_none()
                .w(px(LARGURA_MINIMAPA))
                .h_full()
                .border_l_1()
                .border_color(t.linha)
                .child(
                    canvas(
                        |b, _, _| b,
                        move |b: Bounds<Pixels>, _, window, _| {
                            MINIMAPAS.with(|m| m.borrow_mut().insert(id, b));
                            let passo = (f32::from(b.size.height) / total as f32).min(LINHA_MINIMAPA);
                            // a parte à vista
                            if !visivel.is_empty() {
                                let y = b.origin.y + px(visivel.start as f32 * passo);
                                let h = px((visivel.len() as f32 * passo).max(4.));
                                window.paint_quad(gpui::fill(Bounds::new(point(b.origin.x, y), gpui::size(b.size.width, h)), cor_vista));
                            }
                            // os traços: com mais linhas que pixels, uma a cada tantas (a mais comprida do grupo)
                            let grupo = if passo >= 1. { 1 } else { (1. / passo.max(0.0001)).ceil() as usize };
                            let alto = if grupo == 1 { (passo * 0.75).max(1.) } else { 1. };
                            for (k, pedaco) in linhas.chunks(grupo).enumerate() {
                                let Some((recuo, n)) = pedaco.iter().copied().filter(|(_, n)| *n > 0).max_by_key(|(_, n)| *n) else { continue };
                                let y = b.origin.y + px((k * grupo) as f32 * passo);
                                if y > b.origin.y + b.size.height {
                                    break;
                                }
                                let x = b.origin.x + px(4. + recuo as f32 * COLUNA_MINIMAPA);
                                let w = px((n as f32 * COLUNA_MINIMAPA).max(1.)).min(b.origin.x + b.size.width - x - px(2.));
                                if w > px(0.) {
                                    window.paint_quad(gpui::fill(Bounds::new(point(x, y), gpui::size(w, px(alto))), cor_texto));
                                }
                            }
                            // a linha do cursor
                            let y = b.origin.y + px(cursor as f32 * passo);
                            window.paint_quad(gpui::fill(Bounds::new(point(b.origin.x, y), gpui::size(b.size.width, px(passo.max(1.)))), cor_cursor));
                        },
                    )
                    .size_full(),
                )
                .on_mouse_down(MouseButton::Left, move |ev: &gpui::MouseDownEvent, _, cx| {
                    if let Some(b) = MINIMAPAS.with(|m| m.borrow().get(&id).copied()) {
                        rolar1(ev.position.y, b, cx);
                    }
                })
                .on_mouse_move(move |ev: &gpui::MouseMoveEvent, _, cx| {
                    if ev.pressed_button == Some(MouseButton::Left)
                        && let Some(b) = MINIMAPAS.with(|m| m.borrow().get(&id).copied())
                    {
                        rolar2(ev.position.y, b, cx);
                    }
                })
                .into_any_element(),
        )
    }
}

thread_local! {
    /// Onde cada minimapa (pelo editor) foi pintado por último: os cliques e o arrasto contam a linha por ele.
    static MINIMAPAS: std::cell::RefCell<HashMap<gpui::EntityId, Bounds<Pixels>>> = std::cell::RefCell::new(HashMap::new());
}

#[cfg(test)]
mod testes {
    use super::*;
    use linguagens::lsp_types::{Position, Range as Faixa};

    fn sim(nome: &str, kind: SymbolKind, ini: u32, fim: u32, filhos: Vec<DocumentSymbol>) -> DocumentSymbol {
        #[allow(deprecated)]
        DocumentSymbol {
            name: nome.into(),
            detail: None,
            kind,
            tags: None,
            deprecated: None,
            range: Faixa::new(Position::new(ini, 0), Position::new(fim, 1)),
            selection_range: Faixa::new(Position::new(ini, 3), Position::new(ini, 3 + nome.len() as u32)),
            children: Some(filhos),
        }
    }

    #[test]
    fn achatar_em_ordem_com_o_caminho_e_a_trilha() {
        let v = vec![sim("b", SymbolKind::FUNCTION, 20, 25, vec![]), sim("Ide", SymbolKind::STRUCT, 2, 15, vec![sim("salvar", SymbolKind::METHOD, 5, 9, vec![])])];
        let s = achatar(&v);
        let nomes: Vec<(&str, usize, &str)> = s.iter().map(|s| (s.nome.as_str(), s.nivel, s.de.as_str())).collect();
        assert_eq!(nomes, vec![("Ide", 0, ""), ("salvar", 1, "Ide"), ("b", 0, "")]);
        assert_eq!((s[1].linha, s[1].coluna), (5, 3));
        let trilha: Vec<&str> = em_volta(&s, 7).iter().map(|s| s.nome.as_str()).collect();
        assert_eq!(trilha, vec!["Ide", "salvar"]);
        assert!(em_volta(&s, 17).is_empty());
    }

    #[test]
    fn titulos_do_markdown_sem_os_blocos_de_codigo() {
        let t = "# Um\ntexto\n## Dois\n```\n# não\n```\n### Três ###\n# Quatro\n";
        let s = titulos_do_markdown(t);
        let v: Vec<(&str, usize, u32, u32, &str)> = s.iter().map(|s| (s.nome.as_str(), s.nivel, s.ini, s.fim, s.de.as_str())).collect();
        assert_eq!(v, vec![("Um", 0, 0, 6, ""), ("Dois", 1, 2, 6, "Um"), ("Três", 2, 6, 6, "Um › Dois"), ("Quatro", 0, 7, 7, "")]);
    }

    #[test]
    fn linhas_presas_como_o_vscode() {
        // impl de 0 a 50, fn de 10 a 30, if de 12 a 14
        let b = [(0, 50), (10, 30), (12, 14)];
        assert_eq!(linhas_presas(&b, 0, 5), Vec::<u32>::new());
        assert_eq!(linhas_presas(&b, 5, 5), vec![0]);
        assert_eq!(linhas_presas(&b, 11, 5), vec![0, 10, 12]);
        // o if termina logo abaixo das presas: não prende
        assert_eq!(linhas_presas(&b, 12, 5), vec![0, 10]);
        assert_eq!(linhas_presas(&b, 11, 1), vec![0]);
        assert_eq!(linhas_presas(&b, 40, 5), vec![0]);
    }

    #[test]
    fn tracos_do_minimapa() {
        assert_eq!(tracos("fn a() {\n\tx();\n\n    y\n"), vec![(0, 8), (4, 4), (0, 0), (4, 1)]);
    }
}
