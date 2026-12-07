//! O painel Buscar da IDE (o Ctrl+Shift+F do VS Code): o campo com Aa (maiúsculas), ab (palavra inteira) e .*
//! (expressão regular), Substituir, e os arquivos a incluir e a excluir; a busca roda numa thread (`ide/busca.rs`),
//! ~250 ms depois da última tecla, cancelando a anterior, e os resultados aparecem conforme chegam, por arquivo. O
//! clique abre o arquivo na aba provisória com o termo selecionado; substituir mexe no editor dos arquivos abertos (um
//! Ctrl+Z desfaz, sem salvar) e no disco dos fechados (só dentro da sala, mantendo o fim de linha).

use super::*;
use crate::ide::busca::{self, Achado, Busca as Expressao, Msg, Opcoes};
use crate::ide::icones;
use gpui::{uniform_list, UniformListScrollHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Espera depois da última tecla antes de buscar.
const ESPERA_MS: u64 = 250;
/// A altura de cada linha da lista (os arquivos e as ocorrências têm a mesma: a lista é virtual).
const ALTURA: f32 = 22.;

/// Um arquivo com as ocorrências dele.
struct ArquivoAchado {
    caminho: String,
    achados: Vec<Achado>,
}

/// Uma linha da lista: o cabeçalho de um arquivo ou uma ocorrência dele.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Linha {
    Arquivo(usize),
    Achado(usize, usize),
}

#[derive(Clone, Copy)]
pub(super) enum Alternancia {
    Maiusculas,
    Palavra,
    Regex,
    Ignorados,
}

pub(super) struct Procura {
    campo: Entity<InputState>,
    troca: Entity<InputState>,
    incluir: Entity<InputState>,
    excluir: Entity<InputState>,
    maiusculas: bool,
    palavra: bool,
    regex: bool,
    /// Buscar também nos ignorados pelo .gitignore e nos ocultos.
    ignorados: bool,
    mostrar_troca: bool,
    /// Os campos de incluir e excluir à mostra.
    detalhes: bool,
    /// Os resultados, em ordem de caminho.
    arquivos: Vec<ArquivoAchado>,
    total: usize,
    recolhidos: HashSet<String>,
    linhas: Vec<Linha>,
    buscando: bool,
    limitado: bool,
    erro: Option<String>,
    /// As opções da busca que está na lista (o substituir usa estas).
    feita: Option<Opcoes>,
    /// Cada busca nova (e cada tecla) muda a geração: resposta de uma geração velha é jogada fora.
    geracao: u64,
    cancelar: Option<Arc<AtomicBool>>,
    /// A ocorrência clicada por último (destacada na lista).
    sel: Option<(String, usize)>,
    rolagem: UniformListScrollHandle,
    _subs: Vec<Subscription>,
}

impl Procura {
    fn opcoes(&self, cx: &App) -> Opcoes {
        Opcoes {
            texto: self.campo.read(cx).value().to_string(),
            maiusculas: self.maiusculas,
            palavra: self.palavra,
            regex: self.regex,
            incluir: self.incluir.read(cx).value().to_string(),
            excluir: self.excluir.read(cx).value().to_string(),
            ignorados: self.ignorados,
        }
    }

    fn refazer_linhas(&mut self) {
        self.linhas.clear();
        for (i, a) in self.arquivos.iter().enumerate() {
            self.linhas.push(Linha::Arquivo(i));
            if !self.recolhidos.contains(&a.caminho) {
                self.linhas.extend((0..a.achados.len()).map(|j| Linha::Achado(i, j)));
            }
        }
    }

    fn limpar(&mut self) {
        if let Some(c) = self.cancelar.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.arquivos.clear();
        self.total = 0;
        self.linhas.clear();
        self.buscando = false;
        self.limitado = false;
        self.sel = None;
        self.feita = None;
    }
}

impl Drop for Procura {
    /// A IDE fechou: a busca em andamento para.
    fn drop(&mut self) {
        if let Some(c) = self.cancelar.take() {
            c.store(true, Ordering::Relaxed);
        }
    }
}

/// "1.234" (o separador de milhar do português; "1,234" em inglês).
fn milhar(n: usize) -> String {
    traducao::milhar(n as u64)
}

/// "1 arquivo", "12 arquivos".
fn arquivos_n(n: usize) -> String {
    if n == 1 { trf!("{n} arquivo", n = milhar(n)) } else { trf!("{n} arquivos", n = milhar(n)) }
}

/// "12 resultados em 3 arquivos".
pub fn resumo(total: usize, arquivos: usize) -> String {
    let resultados = if total == 1 { trf!("{n} resultado", n = milhar(total)) } else { trf!("{n} resultados", n = milhar(total)) };
    trf!("{resultados} em {arquivos}", resultados, arquivos = arquivos_n(arquivos))
}

/// "1 ocorrência", "12 ocorrências".
fn ocorrencias(n: usize) -> String {
    if n == 1 { tr!("1 ocorrência").into() } else { trf!("{n} ocorrências", n = milhar(n)) }
}

/// Tabulação vira espaço no trecho (a lista não alinha colunas).
fn sem_tab(s: &str) -> String {
    s.replace('\t', " ")
}

impl Ide {
    fn criar_procura(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.procura.is_some() {
            return;
        }
        let novo = |dica: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(dica));
        let campo = novo(tr!("Buscar"), window, cx);
        let troca = novo(tr!("Substituir"), window, cx);
        let incluir = novo(tr!("ex.: *.rs, src/**"), window, cx);
        let excluir = novo(tr!("ex.: *.min.js, dist"), window, cx);
        let mut subs = Vec::new();
        for c in [&campo, &incluir, &excluir] {
            subs.push(cx.subscribe_in(c, window, |this: &mut Ide, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => this.agendar_busca(cx),
                InputEvent::PressEnter { .. } => this.buscar_agora(cx),
                _ => {}
            }));
        }
        // a troca só redesenha a prévia (riscado e o texto novo)
        subs.push(cx.subscribe_in(&troca, window, |_: &mut Ide, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        }));
        self.procura = Some(Procura {
            campo,
            troca,
            incluir,
            excluir,
            maiusculas: false,
            palavra: false,
            regex: false,
            ignorados: false,
            mostrar_troca: false,
            detalhes: false,
            arquivos: Vec::new(),
            total: 0,
            recolhidos: HashSet::new(),
            linhas: Vec::new(),
            buscando: false,
            limitado: false,
            erro: None,
            feita: None,
            geracao: 0,
            cancelar: None,
            sel: None,
            rolagem: UniformListScrollHandle::new(),
            _subs: subs,
        });
    }

    /// Ctrl+Shift+F (`semear`: o texto selecionado no editor vira a busca) ou a aba Buscar: mostra o painel e põe o
    /// foco no campo, com o texto todo selecionado.
    pub(super) fn abrir_procura(&mut self, semear: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.criar_procura(window, cx);
        self.painel = Painel::Buscar;
        let selecionado = if semear {
            self.ativa().and_then(|i| self.abas.get(i)).and_then(|a| match (&a.vista, &a.diff) {
                (Vista::Editor(ed), None) => Some(ed.read(cx).selected_text().to_string()),
                _ => None,
            })
        } else {
            None
        };
        // só uma linha (como o VS Code); no modo regex, escapado
        let selecionado = selecionado.filter(|s| !s.is_empty() && !s.contains('\n') && s.chars().count() <= 200);
        let Some(p) = self.procura.as_mut() else { return };
        let texto = selecionado.map(|s| if p.regex { regex::escape(&s) } else { s });
        let mudou = texto.is_some();
        p.campo.update(cx, |c, cx| {
            if let Some(t) = texto {
                c.set_value(t, window, cx);
            }
            c.focus(window, cx);
            c.select_all(window, cx);
        });
        if mudou {
            self.buscar_agora(cx);
        }
        cx.notify();
    }

    /// Uma tecla nos campos: a busca em andamento para já e a nova sai depois de `ESPERA_MS` sem outra tecla.
    fn agendar_busca(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.procura.as_mut() else { return };
        p.geracao += 1;
        if let Some(c) = p.cancelar.take() {
            c.store(true, Ordering::Relaxed);
        }
        let g = p.geracao;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ESPERA_MS)).await;
            let _ = this.update(cx, |ide: &mut Ide, cx| {
                if ide.procura.as_ref().is_some_and(|p| p.geracao == g) {
                    ide.buscar_agora(cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Busca já (Enter, uma alternância, depois de substituir): cancela a anterior e começa a lista do zero.
    fn buscar_agora(&mut self, cx: &mut Context<Self>) {
        // o texto dos arquivos abertos (o que está no editor, mesmo sem salvar)
        let abertos: HashMap<String, String> = self
            .abas
            .iter()
            .filter(|a| a.diff.is_none() && !nucleo::caminhos::e_absoluto(&a.caminho))
            .filter_map(|a| match &a.vista {
                Vista::Editor(ed) => Some((a.caminho.clone(), ed.read(cx).value().to_string())),
                _ => None,
            })
            .collect();
        let pasta = self.pasta_foco();
        let sala = self.raiz.clone();
        let Some(p) = self.procura.as_mut() else { return };
        p.limpar();
        p.geracao += 1;
        p.erro = None;
        let opcoes = p.opcoes(cx);
        if opcoes.texto.is_empty() {
            cx.notify();
            return;
        }
        // erro na expressão ou num glob aparece na hora, sem buscar
        if let Err(e) = Expressao::nova(&opcoes).and_then(|_| busca::Filtro::novo(&opcoes.incluir, &opcoes.excluir).map(|_| ())) {
            p.erro = Some(e);
            cx.notify();
            return;
        }
        let g = p.geracao;
        let cancelar = Arc::new(AtomicBool::new(false));
        p.cancelar = Some(cancelar.clone());
        p.buscando = true;
        p.feita = Some(opcoes.clone());
        p.rolagem.scroll_to_item(0, gpui::ScrollStrategy::Top);
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Msg>();
        let trabalho = busca::Trabalho { sala, pasta, opcoes, abertos };
        let iniciou = std::thread::Builder::new()
            .name("buscar".into())
            .spawn(move || busca::rodar(trabalho, &cancelar, &|m| tx.unbounded_send(m).is_ok()))
            .is_ok();
        if !iniciou {
            p.buscando = false;
            p.erro = Some(tr!("Não deu para começar a busca.").into());
            cx.notify();
            return;
        }
        // os resultados chegam aos lotes (no máximo um desenho a cada 60 ms)
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some(m) = rx.next().await {
                let mut lote = vec![m];
                cx.background_executor().timer(Duration::from_millis(60)).await;
                while let Ok(m) = rx.try_recv() {
                    lote.push(m);
                }
                let seguir = this.update(cx, |ide: &mut Ide, cx| ide.receber(g, lote, cx)).unwrap_or(false);
                if !seguir {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Junta um lote de resultados à lista (em ordem de caminho); `false` se a busca já não é a atual.
    fn receber(&mut self, g: u64, lote: Vec<Msg>, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.procura.as_mut().filter(|p| p.geracao == g) else { return false };
        for m in lote {
            match m {
                Msg::Arquivo { caminho, achados } => {
                    p.total += achados.len();
                    let chave = caminho.to_lowercase();
                    let i = p.arquivos.partition_point(|a| a.caminho.to_lowercase() < chave);
                    p.arquivos.insert(i, ArquivoAchado { caminho, achados });
                }
                Msg::Fim { limitado } => {
                    p.buscando = false;
                    p.limitado = limitado;
                    p.cancelar = None;
                }
            }
        }
        p.refazer_linhas();
        cx.notify();
        true
    }

    pub(super) fn alternar(&mut self, qual: Alternancia, cx: &mut Context<Self>) {
        let Some(p) = self.procura.as_mut() else { return };
        match qual {
            Alternancia::Maiusculas => p.maiusculas = !p.maiusculas,
            Alternancia::Palavra => p.palavra = !p.palavra,
            Alternancia::Regex => p.regex = !p.regex,
            Alternancia::Ignorados => p.ignorados = !p.ignorados,
        }
        self.buscar_agora(cx);
    }

    fn alternar_troca(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.procura.as_mut() {
            p.mostrar_troca = !p.mostrar_troca;
        }
        cx.notify();
    }

    fn alternar_detalhes(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.procura.as_mut() {
            p.detalhes = !p.detalhes;
        }
        cx.notify();
    }

    fn alternar_arquivo(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(p) = self.procura.as_mut() else { return };
        let Some(c) = p.arquivos.get(i).map(|a| a.caminho.clone()) else { return };
        if !p.recolhidos.remove(&c) {
            p.recolhidos.insert(c);
        }
        p.refazer_linhas();
        cx.notify();
    }

    /// Recolhe todos (ou abre todos, se já estão recolhidos).
    fn recolher_todos(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.procura.as_mut() else { return };
        if p.arquivos.iter().all(|a| p.recolhidos.contains(&a.caminho)) {
            p.recolhidos.clear();
        } else {
            p.recolhidos = p.arquivos.iter().map(|a| a.caminho.clone()).collect();
        }
        p.refazer_linhas();
        cx.notify();
    }

    /// Abre a ocorrência: o arquivo na aba provisória (fixa com clique duplo), na linha, com o termo selecionado.
    fn abrir_achado(&mut self, i: usize, j: usize, fixo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((caminho, a)) = self.procura.as_ref().and_then(|p| p.arquivos.get(i)).and_then(|f| f.achados.get(j).map(|a| (f.caminho.clone(), a.clone()))) else { return };
        if let Some(p) = self.procura.as_mut() {
            p.sel = Some((caminho.clone(), j));
        }
        self.abrir_arquivo(&caminho, Some((a.linha + 1, 1)), !fixo, window, cx);
        let ed = self.abas.iter().find(|x| x.diff.is_none() && x.caminho == caminho).and_then(|x| match &x.vista {
            Vista::Editor(ed) => Some(ed.clone()),
            _ => None,
        });
        if let Some(ed) = ed {
            let faixa = busca::faixa_no_texto(&ed.read(cx).value(), &a);
            ed.update(cx, |e, cx| e.set_selected_range(faixa, cx));
        }
        cx.notify();
    }

    /// O botão de substituir (num arquivo ou em todos): pergunta antes, com quantas ocorrências e em quantos arquivos.
    fn pedir_substituicao(&mut self, so: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.procura.as_ref() else { return };
        if p.buscando && so.is_none() {
            self.nota(tr!("Espere a busca terminar para substituir tudo.").into());
            cx.notify();
            return;
        }
        let alvos: Vec<&ArquivoAchado> = p.arquivos.iter().filter(|a| so.as_ref().is_none_or(|s| *s == a.caminho)).collect();
        let n: usize = alvos.iter().map(|a| a.achados.len()).sum();
        if n == 0 {
            return;
        }
        let troca = p.troca.read(cx).value().to_string();
        let arquivos = alvos.len();
        let titulo = match &so {
            Some(c) => trf!("Substituir {ocorrencias} em {alvo}?", ocorrencias = ocorrencias(n), alvo = nome_de(c)),
            None => trf!("Substituir {ocorrencias} em {alvo}?", ocorrencias = ocorrencias(n), alvo = arquivos_n(arquivos)),
        };
        let por = if troca.is_empty() { tr!("nada (apagar)").to_string() } else { format!("“{troca}”") };
        let texto = trf!("Vai entrar {por} no lugar. Os arquivos abertos mudam no editor (Ctrl+Z desfaz; falta salvar); os outros são gravados no disco.", por);
        let janela = window.window_handle();
        let fraca = cx.entity().downgrade();
        self.confirmacao = Some(Confirmacao {
            titulo,
            texto,
            botao: tr!("Substituir").into(),
            acao: Rc::new(move |_, cx| {
                // a troca no editor precisa da janela: depois desta tecla ou clique
                let (fraca, so) = (fraca.clone(), so.clone());
                cx.defer(move |cx| {
                    let _ = janela.update(cx, |_, window, cx| {
                        let _ = fraca.update(cx, |ide: &mut Ide, cx| ide.substituir_agora(so, window, cx));
                    });
                });
            }),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    /// Substitui nos arquivos da lista (ou só em `so`): busca de novo no texto atual de cada um (pode ter mudado) com
    /// as opções da busca mostrada e o texto atual do Substituir.
    fn substituir_agora(&mut self, so: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.procura.as_ref() else { return };
        let Some(opcoes) = p.feita.clone() else { return };
        let Ok(expr) = Expressao::nova(&opcoes) else { return };
        let modelo = p.troca.read(cx).value().to_string();
        let caminhos: Vec<String> = p.arquivos.iter().filter(|a| so.as_ref().is_none_or(|s| *s == a.caminho)).map(|a| a.caminho.clone()).collect();
        let (mut trocas, mut arquivos, mut erros, mut no_disco) = (0usize, 0usize, Vec::new(), Vec::new());
        for c in caminhos {
            // aberto num editor: muda lá (uma troca só; um Ctrl+Z desfaz) e fica sem salvar
            let ed = self.abas.iter().find(|a| a.diff.is_none() && a.caminho == c).and_then(|a| match &a.vista {
                Vista::Editor(ed) => Some(ed.clone()),
                _ => None,
            });
            if let Some(ed) = ed {
                let antes = ed.read(cx).value().to_string();
                let (novo, n) = busca::substituir(&antes, &expr, &modelo);
                if let Some((faixa, trecho)) = busca::diferenca(&antes, &novo) {
                    let trecho = trecho.to_string();
                    ed.update(cx, |e, cx| {
                        e.set_selected_range(faixa, cx);
                        e.replace(trecho, window, cx);
                    });
                }
                if n > 0 {
                    trocas += n;
                    arquivos += 1;
                }
                continue;
            }
            // fechado: no disco, só dentro da sala e só UTF-8
            let Some(real) = crate::ide::resolver_dentro(&self.raiz, &c) else {
                erros.push(trf!("{c}: não encontrado", c));
                continue;
            };
            let texto = match std::fs::read(&real).map(String::from_utf8) {
                Ok(Ok(t)) => t,
                Ok(Err(_)) => {
                    erros.push(trf!("{c}: não está em UTF-8", c));
                    continue;
                }
                Err(e) => {
                    erros.push(format!("{c}: {e}"));
                    continue;
                }
            };
            let (novo, n) = busca::substituir(&texto, &expr, &modelo);
            if n == 0 || novo == texto {
                continue;
            }
            match escrita::salvar(&self.raiz, &c, &novo, None, true) {
                Ok(_) => {
                    trocas += n;
                    arquivos += 1;
                    no_disco.push(real);
                }
                Err(e) => erros.push(format!("{c}: {e}")),
            }
        }
        lsp::avisar_mudados(&no_disco, cx);
        if erros.is_empty() {
            let trocadas = if trocas == 1 { trf!("{n} ocorrência substituída", n = milhar(trocas)) } else { trf!("{n} ocorrências substituídas", n = milhar(trocas)) };
            self.nota(trf!("{trocadas} em {arquivos}.", trocadas, arquivos = arquivos_n(arquivos)));
        } else {
            let mais = if erros.len() > 1 { trf!(" (e mais {n})", n = erros.len() - 1) } else { String::new() };
            self.aviso(trf!("Substituídas {ocorrencias}; não deu em {erro}{mais}", ocorrencias = ocorrencias(trocas), erro = erros[0], mais));
        }
        if !no_disco.is_empty() {
            self.reler_git(cx);
        }
        // a lista se refaz com o que sobrou
        self.buscar_agora(cx);
    }

    // ------------------------------------------------------------ desenho

    /// O painel Buscar (no lugar da árvore): os campos em cima e a lista virtual dos resultados embaixo.
    pub(super) fn procura_el(&mut self, t: &Tema, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.criar_procura(window, cx);
        let Some(p) = self.procura.as_ref() else { return div().into_any_element() };
        let tam = px(t.fontes.ui_tamanho * 0.8125);
        let ico = |nome: &str| svg().path(SharedString::from(format!("icons/{nome}.svg")));
        let alternancia = |id: &'static str, icone: &'static str, ligado: bool, dica: &'static str, qual: Alternancia| {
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
                .on_click(cx.listener(move |this, _, _, cx| this.alternar(qual, cx)))
                .child(ico(icone).size(px(14.)).text_color(if ligado { t.texto } else { t.apagado }))
        };
        let caixa = |campo: &Entity<InputState>| {
            div()
                .flex()
                .items_center()
                .gap(px(1.))
                .min_h(px(26.))
                .pl(px(6.))
                .pr(px(2.))
                .rounded(px(4.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.el_fundo)
                .child(div().flex_1().min_w_0().child(Input::new(campo).appearance(false).bordered(false).with_size(Size::Size(tam / 0.875 * 1.05))))
        };
        let botao = |id: &'static str, icone: &'static str, dica: &'static str| {
            div().id(id).flex_none().size(px(22.)).flex().items_center().justify_center().rounded(px(4.)).hover(|d| d.bg(t.hover)).tooltip(crate::dica::dica(dica)).child(ico(icone).size(px(14.)).text_color(t.apagado))
        };
        let rotulo = |s: &'static str| div().mt(px(4.)).mb(px(2.)).text_size(px(11.5)).text_color(t.apagado).child(s);
        let tem_troca = p.mostrar_troca;
        let campos = div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(2.))
            .pl(px(2.))
            .pr(px(10.))
            .pt(px(6.))
            .pb(px(4.))
            .child(
                // a seta da esquerda mostra ou esconde o Substituir (como no VS Code)
                div()
                    .id("busca-troca-seta")
                    .flex_none()
                    .w(px(16.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(3.))
                    .hover(|d| d.bg(t.hover))
                    .tooltip(crate::dica::dica(if tem_troca { tr!("Esconder o Substituir") } else { tr!("Substituir") }))
                    .on_click(cx.listener(|this, _, _, cx| this.alternar_troca(cx)))
                    .child(ico(if tem_troca { "chevron-down" } else { "chevron-right" }).size(px(14.)).text_color(t.apagado)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        caixa(&p.campo)
                            .child(alternancia("busca-aa", "case-sensitive", p.maiusculas, tr!("Diferenciar maiúsculas e minúsculas"), Alternancia::Maiusculas))
                            .child(alternancia("busca-ab", "whole-word", p.palavra, tr!("Palavra inteira"), Alternancia::Palavra))
                            .child(alternancia("busca-re", "regex", p.regex, tr!("Expressão regular (grupos na troca: $1, ${nome})"), Alternancia::Regex)),
                    )
                    .when(tem_troca, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .child(div().flex_1().min_w_0().child(caixa(&p.troca)))
                                .child(botao("busca-trocar-tudo", "replace-all", tr!("Substituir tudo")).on_click(cx.listener(|this, _, window, cx| this.pedir_substituicao(None, window, cx)))),
                        )
                    })
                    .child(
                        div().flex().justify_end().child(
                            div()
                                .id("busca-detalhes")
                                .px(px(4.))
                                .rounded(px(3.))
                                .text_size(px(11.5))
                                .text_color(t.apagado)
                                .hover(|d| d.bg(t.hover).text_color(t.texto))
                                .tooltip(crate::dica::dica(tr!("Arquivos a incluir e a excluir")))
                                .on_click(cx.listener(|this, _, _, cx| this.alternar_detalhes(cx)))
                                .child(if p.detalhes { tr!("menos opções") } else { "…" }),
                        ),
                    )
                    .when(p.detalhes, |d| {
                        d.child(rotulo(tr!("arquivos a incluir")))
                            .child(caixa(&p.incluir))
                            .child(rotulo(tr!("arquivos a excluir")))
                            .child(caixa(&p.excluir).child(alternancia("busca-ign", "eye-off", !p.ignorados, tr!("Usar o .gitignore e o .ignore (desligado: busca também nos ignorados e ocultos)"), Alternancia::Ignorados)))
                    }),
            );
        // o resumo: "12 resultados em 3 arquivos", o aviso do limite, buscando…
        let texto_resumo: Option<(String, bool)> = if let Some(e) = &p.erro {
            Some((e.clone(), true))
        } else if p.feita.is_none() {
            None
        } else if p.arquivos.is_empty() {
            Some((if p.buscando { tr!("Buscando…").into() } else { tr!("Nenhum resultado. Confira as opções e os arquivos excluídos (o .gitignore vale).").into() }, false))
        } else {
            let mut s = resumo(p.total, p.arquivos.len());
            if p.limitado {
                s.push_str(&trf!(" (mostrando os primeiros {n}; refine a busca)", n = milhar(busca::MAX_RESULTADOS)));
            } else if p.buscando {
                s.push_str(tr!(" · buscando…"));
            }
            Some((s, false))
        };
        let todos_recolhidos = !p.arquivos.is_empty() && p.arquivos.iter().all(|a| p.recolhidos.contains(&a.caminho));
        let resumo_el = texto_resumo.map(|(s, erro)| {
            div()
                .flex()
                .flex_none()
                .items_start()
                .gap(px(4.))
                .px(px(12.))
                .pb(px(4.))
                .text_size(tam)
                .text_color(if erro { t.erro } else { t.apagado })
                .child(div().flex_1().min_w_0().child(s))
                .when(!p.arquivos.is_empty(), |d| {
                    d.child(
                        botao("busca-recolher", if todos_recolhidos { "chevrons-up-down" } else { "chevrons-down-up" }, if todos_recolhidos { tr!("Abrir todos") } else { tr!("Recolher todos") })
                            .on_click(cx.listener(|this, _, _, cx| this.recolher_todos(cx))),
                    )
                })
        });
        let n = p.linhas.len();
        let lista = uniform_list("ide-busca-resultados", n, cx.processor(|this: &mut Ide, faixa: std::ops::Range<usize>, _, cx| this.linhas_el(faixa, cx))).track_scroll(&p.rolagem).flex_1().min_h_0().pb(px(16.));
        div().flex().flex_col().size_full().child(campos).children(resumo_el).child(lista).into_any_element()
    }

    /// As linhas visíveis da lista (só elas são montadas).
    fn linhas_el(&mut self, faixa: std::ops::Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = Tema::global(cx).clone();
        let Some(p) = self.procura.as_ref() else { return Vec::new() };
        let tam = px(t.fontes.ui_tamanho * 0.8125);
        let troca = p.mostrar_troca.then(|| p.troca.read(cx).value().to_string());
        let expr = troca.as_ref().and(p.feita.as_ref()).and_then(|o| Expressao::nova(o).ok());
        let mut out = Vec::new();
        for ix in faixa {
            let Some(l) = p.linhas.get(ix).copied() else { break };
            match l {
                Linha::Arquivo(i) => {
                    let a = &p.arquivos[i];
                    let (pasta, nome) = match a.caminho.rsplit_once('/') {
                        Some((d, n)) => (d.to_string(), n.to_string()),
                        None => (String::new(), a.caminho.clone()),
                    };
                    let aberto = !p.recolhidos.contains(&a.caminho);
                    let c = a.caminho.clone();
                    out.push(
                        div()
                            .id(("busca-arq", ix))
                            .group("busca-arq")
                            .w_full()
                            .h(px(ALTURA))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .pl(px(4.))
                            .pr(px(8.))
                            .hover(|d| d.bg(t.hover))
                            .on_click(cx.listener(move |this, _, _, cx| this.alternar_arquivo(i, cx)))
                            .child(svg().path(if aberto { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }).flex_none().size(px(14.)).text_color(t.apagado))
                            .child(icones::de_arquivo(&nome, 16., t.escuro))
                            .child(div().flex_none().max_w(gpui::relative(0.7)).truncate().text_size(px(t.fontes.ui_tamanho * 0.875)).text_color(t.texto).child(nome))
                            .child(div().flex_1().min_w_0().truncate().text_size(tam).text_color(t.apagado).child(pasta))
                            .when(troca.is_some(), |d| {
                                d.child(
                                    div()
                                        .id(("busca-trocar-arq", ix))
                                        .flex_none()
                                        .size(px(18.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(3.))
                                        .opacity(0.)
                                        .group_hover("busca-arq", |s| s.opacity(1.))
                                        .hover(|d| d.bg(t.el_hover))
                                        .tooltip(crate::dica::dica(tr!("Substituir neste arquivo")))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.pedir_substituicao(Some(c.clone()), window, cx);
                                        }))
                                        .child(svg().path("icons/replace-all.svg").size(px(13.)).text_color(t.apagado)),
                                )
                            })
                            .child(div().flex_none().min_w(px(18.)).px(px(5.)).rounded(px(9.)).bg(t.el_fundo).text_color(t.apagado).text_size(px(11.)).flex().justify_center().child(milhar(a.achados.len())))
                            .into_any_element(),
                    );
                }
                Linha::Achado(i, j) => {
                    let arq = &p.arquivos[i];
                    let a = &arq.achados[j];
                    let r = a.realce.clone();
                    let (antes, termo, depois) = (sem_tab(&a.trecho[..r.start]), a.trecho[r.clone()].to_string(), sem_tab(&a.trecho[r.end..]));
                    let novo = match (&troca, &expr) {
                        (Some(m), Some(e)) => Some(e.previa_da_troca(&termo, m)),
                        _ => None,
                    };
                    let sel = p.sel.as_ref().is_some_and(|(c, k)| *c == arq.caminho && *k == j);
                    // o fundo das ocorrências do VS Code (`editor.findMatchHighlightBackground` do Dark+)
                    let realce = gpui::rgba(0xea5c0055);
                    out.push(
                        div()
                            .id(("busca-ach", ix))
                            .w_full()
                            .h(px(ALTURA))
                            .flex()
                            .items_center()
                            .pl(px(38.))
                            .pr(px(8.))
                            .overflow_hidden()
                            .text_size(tam)
                            .font_family(SharedString::from(t.fontes.editor.clone()))
                            .when(sel, |d| d.bg(t.selecionado))
                            .when(!sel, |d| d.hover(|d| d.bg(t.hover)))
                            .tooltip(crate::dica::dica(format!("{}:{}", arq.caminho, a.linha + 1)))
                            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| this.abrir_achado(i, j, ev.click_count() >= 2, window, cx)))
                            .child(
                                div()
                                    .flex()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_color(t.texto)
                                    .child(div().flex_none().child(antes))
                                    .child(match &novo {
                                        Some(_) => div().flex_none().bg(t.vc_apagado.opacity(0.25)).line_through().child(sem_tab(&termo)),
                                        None => div().flex_none().bg(realce).rounded(px(2.)).child(sem_tab(&termo)),
                                    })
                                    .children(novo.map(|n| div().flex_none().bg(t.vc_criado.opacity(0.25)).child(sem_tab(&n.replace('\n', "↵")))))
                                    .child(div().min_w_0().truncate().child(depois)),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn numeros_e_resumo() {
        assert_eq!(milhar(0), "0");
        assert_eq!(milhar(999), "999");
        assert_eq!(milhar(1000), "1.000");
        assert_eq!(milhar(1234567), "1.234.567");
        assert_eq!(resumo(1, 1), "1 resultado em 1 arquivo");
        assert_eq!(resumo(10_000, 312), "10.000 resultados em 312 arquivos");
        assert_eq!(ocorrencias(1), "1 ocorrência");
        assert_eq!(ocorrencias(2500), "2.500 ocorrências");
    }
}
