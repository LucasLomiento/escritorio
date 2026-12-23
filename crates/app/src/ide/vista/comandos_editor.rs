//! Os comandos de edição do VS Code que o editor do gpui-kit não traz: comentar a linha (Ctrl+/), mover e copiar
//! linhas (Alt+↑/↓, Shift+Alt+↑/↓), apagar a linha, selecionar a linha (Ctrl+L), inserir linha abaixo e acima
//! (Ctrl+Enter), a próxima ocorrência e todas (Ctrl+D, Ctrl+Shift+L), o par do colchete (Ctrl+Shift+\), ir para a linha
//! (Ctrl+G) e a seleção em coluna com o botão do meio do mouse. As teclas ficam no registro dos atalhos
//! (`crate::atalhos`), que as liga às ações daqui. Cada comando é uma troca só no texto (um passo do desfazer), feita
//! pela API pública do editor; com vários cursores, vale o principal.

use std::ops::Range;

use gpui::{Context, Div, Entity, EntityId, InteractiveElement, MouseButton, Pixels, Point, Stateful, Window};
use gpui_kit::component::input::{EditorState, InputHitArea};

use super::Ide;

gpui::actions!(
    escritorio_editor,
    [
        AlternarComentario,
        MoverLinhaAcima,
        MoverLinhaAbaixo,
        CopiarLinhaAcima,
        CopiarLinhaAbaixo,
        ApagarLinha,
        SelecionarLinha,
        InserirLinhaAbaixo,
        InserirLinhaAcima,
        ProximaOcorrencia,
        TodasAsOcorrencias,
        IrParaColchete,
        IrParaLinha,
        FormatarDocumento,
        SimbolosDoArquivo,
    ]
);

// ---------------------------------------------------------------- o texto (sem janela)

/// Uma troca no texto: `faixa` vira `texto`; depois, a seleção é `selecao` (com o cursor no começo se `invertida`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Troca {
    pub faixa: Range<usize>,
    pub texto: String,
    pub selecao: Range<usize>,
    pub invertida: bool,
}

/// Como a linguagem comenta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comentario {
    Linha(&'static str),
    Bloco(&'static str, &'static str),
}

/// O comentário pela extensão do arquivo (ou pelo nome, como o Makefile); `None`: a linguagem não tem.
pub fn comentario_do_arquivo(caminho: &str) -> Option<Comentario> {
    let nome = caminho.rsplit(['/', '\\']).next().unwrap_or(caminho).to_lowercase();
    if matches!(nome.as_str(), "makefile" | "dockerfile" | "gemfile" | "rakefile" | "cmakelists.txt" | ".gitignore" | ".env" | ".editorconfig") {
        return Some(Comentario::Linha("#"));
    }
    let ext = nome.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    Some(match ext {
        "rs" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" | "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "cs" | "java" | "kt" | "kts" | "go"
        | "swift" | "scala" | "dart" | "php" | "zig" | "jsonc" | "json5" | "proto" | "glsl" | "hlsl" | "wgsl" | "vert" | "frag" | "sol" | "groovy" | "gradle"
        | "v" | "odin" | "d" | "fs" | "fsx" | "scss" | "less" => Comentario::Linha("//"),
        "py" | "pyw" | "pyi" | "sh" | "bash" | "zsh" | "fish" | "rb" | "yml" | "yaml" | "toml" | "pl" | "pm" | "r" | "ps1" | "psm1" | "psd1" | "ex" | "exs"
        | "nim" | "jl" | "cmake" | "mk" | "conf" | "ini" | "cfg" | "properties" | "tf" | "hcl" | "nix" | "gd" | "coffee" | "cr" | "dockerfile" | "env" => {
            Comentario::Linha("#")
        }
        "sql" | "lua" | "hs" | "elm" | "ada" | "adb" | "ads" | "vhd" | "vhdl" => Comentario::Linha("--"),
        "lisp" | "clj" | "cljs" | "cljc" | "edn" | "el" | "scm" | "rkt" | "asm" | "s" => Comentario::Linha(";"),
        "tex" | "sty" | "cls" | "m" | "erl" | "hrl" | "pro" => Comentario::Linha("%"),
        "vb" | "vbs" | "bas" => Comentario::Linha("'"),
        "bat" | "cmd" => Comentario::Linha("REM"),
        "css" => Comentario::Bloco("/*", "*/"),
        "html" | "htm" | "xml" | "xhtml" | "svg" | "md" | "markdown" | "vue" | "svelte" | "xaml" | "csproj" | "plist" => Comentario::Bloco("<!--", "-->"),
        _ => return None,
    })
}

fn inicio_da_linha(t: &str, o: usize) -> usize {
    t[..o].rfind('\n').map_or(0, |i| i + 1)
}

fn fim_da_linha(t: &str, o: usize) -> usize {
    t[o..].find('\n').map_or(t.len(), |i| o + i)
}

/// As linhas que a seleção toca: do começo da primeira ao fim da última (sem o `\n`). Como no VS Code, uma seleção
/// que termina no começo de uma linha não leva essa linha.
fn bloco(t: &str, sel: &Range<usize>) -> Range<usize> {
    let ini = inicio_da_linha(t, sel.start);
    let fim_sel = if sel.end > sel.start && sel.end > ini && t[..sel.end].ends_with('\n') { sel.end - 1 } else { sel.end };
    ini..fim_da_linha(t, fim_sel.max(ini))
}

fn recuo(linha: &str) -> &str {
    &linha[..linha.len() - linha.trim_start_matches([' ', '\t']).len()]
}

/// Leva um ponto do texto de antes para o de depois, dadas as trocas (posição de antes, bytes tirados, bytes postos),
/// em ordem.
fn mapear(o: usize, trocas: &[(usize, usize, usize)]) -> usize {
    let mut d: isize = 0;
    for &(p, tirou, pos) in trocas {
        if o > p {
            if o >= p + tirou {
                d += pos as isize - tirou as isize;
            } else {
                // dentro do trecho tirado: vai para o fim do que entrou
                return (p as isize + d + pos as isize) as usize;
            }
        }
    }
    (o as isize + d) as usize
}

/// Comenta ou descomenta as linhas da seleção (Ctrl+/). Com comentário de linha: se todas as linhas com texto já estão
/// comentadas, tira; senão, põe no recuo da menos recuada. Com comentário de bloco, envolve as linhas (ou tira).
pub fn alternar_comentario(t: &str, sel: Range<usize>, c: Comentario, invertida: bool) -> Troca {
    let b = bloco(t, &sel);
    let trecho = &t[b.clone()];
    let mut trocas: Vec<(usize, usize, usize)> = Vec::new();
    let novo = match c {
        Comentario::Linha(tok) => {
            let linhas: Vec<&str> = trecho.split('\n').collect();
            let com_texto: Vec<&&str> = linhas.iter().filter(|l| !l.trim().is_empty()).collect();
            let tirar = !com_texto.is_empty() && com_texto.iter().all(|l| l.trim_start().starts_with(tok));
            let menor = com_texto.iter().map(|l| recuo(l).len()).min().unwrap_or(0);
            let mut pos = b.start;
            let mut saida = Vec::with_capacity(linhas.len());
            for l in &linhas {
                if l.trim().is_empty() && !com_texto.is_empty() {
                    saida.push(l.to_string());
                } else if tirar {
                    let r = recuo(l).len();
                    let depois = &l[r + tok.len()..];
                    let espaco = usize::from(depois.starts_with(' '));
                    trocas.push((pos + r, tok.len() + espaco, 0));
                    saida.push(format!("{}{}", &l[..r], &depois[espaco..]));
                } else {
                    let r = menor.min(l.len());
                    trocas.push((pos + r, 0, tok.len() + 1));
                    saida.push(format!("{}{tok} {}", &l[..r], &l[r..]));
                }
                pos += l.len() + 1;
            }
            saida.join("\n")
        }
        Comentario::Bloco(a, z) => {
            let r = recuo(trecho).len();
            let miolo = trecho[r..].trim_end();
            if miolo.starts_with(a) && miolo.ends_with(z) && miolo.len() >= a.len() + z.len() {
                let dentro = &miolo[a.len()..miolo.len() - z.len()];
                let (ia, iz) = (usize::from(dentro.starts_with(' ')), usize::from(dentro.len() > 1 && dentro.ends_with(' ')));
                let fim_miolo = b.start + r + miolo.len();
                trocas.push((b.start + r, a.len() + ia, 0));
                trocas.push((fim_miolo - z.len() - iz, z.len() + iz, 0));
                format!("{}{}{}", &trecho[..r], &dentro[ia..dentro.len() - iz], &trecho[r + miolo.len()..])
            } else {
                let fim = b.start + r + miolo.len();
                trocas.push((b.start + r, 0, a.len() + 1));
                trocas.push((fim, 0, z.len() + 1));
                format!("{}{a} {miolo} {z}{}", &trecho[..r], &trecho[r + miolo.len()..])
            }
        }
    };
    let selecao = mapear(sel.start, &trocas)..mapear(sel.end, &trocas);
    Troca { faixa: b, texto: novo, selecao, invertida }
}

/// Move as linhas da seleção uma para cima ou para baixo (Alt+↑/↓); `None` na borda do arquivo.
pub fn mover_linhas(t: &str, sel: Range<usize>, cima: bool, invertida: bool) -> Option<Troca> {
    let b = bloco(t, &sel);
    let linhas = &t[b.clone()];
    if cima {
        if b.start == 0 {
            return None;
        }
        let ant = inicio_da_linha(t, b.start - 1);
        let anterior = &t[ant..b.start - 1];
        let d = anterior.len() + 1;
        Some(Troca { faixa: ant..b.end, texto: format!("{linhas}\n{anterior}"), selecao: sel.start - d..sel.end - d, invertida })
    } else {
        if b.end >= t.len() {
            return None;
        }
        let prox_fim = fim_da_linha(t, b.end + 1);
        let seguinte = &t[b.end + 1..prox_fim];
        let d = seguinte.len() + 1;
        Some(Troca { faixa: b.start..prox_fim, texto: format!("{seguinte}\n{linhas}"), selecao: sel.start + d..sel.end + d, invertida })
    }
}

/// Copia as linhas da seleção para cima ou para baixo (Shift+Alt+↑/↓); a seleção fica na cópia de baixo ao descer.
pub fn copiar_linhas(t: &str, sel: Range<usize>, cima: bool, invertida: bool) -> Troca {
    let b = bloco(t, &sel);
    let linhas = &t[b.clone()];
    if cima {
        Troca { faixa: b.start..b.start, texto: format!("{linhas}\n"), selecao: sel, invertida }
    } else {
        let d = linhas.len() + 1;
        Troca { faixa: b.end..b.end, texto: format!("\n{linhas}"), selecao: sel.start + d..sel.end + d, invertida }
    }
}

/// Apaga as linhas da seleção; o cursor fica na mesma coluna da linha que sobe para o lugar.
pub fn apagar_linhas(t: &str, sel: Range<usize>) -> Troca {
    let b = bloco(t, &sel);
    let coluna = sel.start - b.start;
    let (faixa, novo_ini) = if b.end < t.len() {
        (b.start..b.end + 1, b.start)
    } else if b.start > 0 {
        (b.start - 1..b.end, inicio_da_linha(t, b.start - 1))
    } else {
        (b.clone(), 0)
    };
    // o texto que fica e a linha onde o cursor cai
    let resto = format!("{}{}", &t[..faixa.start], &t[faixa.end..]);
    let tam = fim_da_linha(&resto, novo_ini.min(resto.len())) - novo_ini.min(resto.len());
    let c = novo_ini.min(resto.len()) + coluna.min(tam);
    Troca { faixa, texto: String::new(), selecao: c..c, invertida: false }
}

/// Ctrl+L: a linha inteira (com o fim de linha); de novo, a seleção cresce mais uma linha.
pub fn selecionar_linha(t: &str, sel: Range<usize>) -> Range<usize> {
    let ini = inicio_da_linha(t, sel.start);
    let linha_inteira = sel.end > sel.start && sel.start == ini && t[..sel.end].ends_with('\n');
    let de = if linha_inteira { sel.end } else { inicio_da_linha(t, sel.end) };
    let fim = fim_da_linha(t, de.min(t.len()));
    ini..(fim + 1).min(t.len())
}

/// Ctrl+Enter (abaixo) e Ctrl+Shift+Enter (acima): uma linha nova com o recuo da do cursor, sem quebrar a atual.
pub fn inserir_linha(t: &str, sel: Range<usize>, acima: bool) -> Troca {
    let ini = inicio_da_linha(t, sel.start);
    let r = recuo(&t[ini..fim_da_linha(t, ini)]).to_string();
    if acima {
        let c = ini + r.len();
        Troca { faixa: ini..ini, texto: format!("{r}\n"), selecao: c..c, invertida: false }
    } else {
        let fim = fim_da_linha(t, sel.end);
        let c = fim + 1 + r.len();
        Troca { faixa: fim..fim, texto: format!("\n{r}"), selecao: c..c, invertida: false }
    }
}

fn de_palavra(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A palavra em volta de `o` (letras, números, `_`); vazia fora de uma.
pub fn palavra_em(t: &str, o: usize) -> Range<usize> {
    let ini = t[..o].char_indices().rev().take_while(|(_, c)| de_palavra(*c)).last().map_or(o, |(i, _)| i);
    let fim = t[o..].char_indices().find(|(_, c)| !de_palavra(*c)).map_or(t.len(), |(i, _)| o + i);
    ini..fim
}

fn palavra_inteira_em(t: &str, r: &Range<usize>) -> bool {
    let antes = t[..r.start].chars().next_back().is_none_or(|c| !de_palavra(c));
    let depois = t[r.end..].chars().next().is_none_or(|c| !de_palavra(c));
    antes && depois
}

/// Todas as ocorrências de `agulha` (só as palavras inteiras, se `inteira`), sem se sobrepor.
pub fn ocorrencias(t: &str, agulha: &str, inteira: bool) -> Vec<Range<usize>> {
    if agulha.is_empty() {
        return Vec::new();
    }
    let mut v = Vec::new();
    let mut de = 0;
    while let Some(i) = t[de..].find(agulha) {
        let r = de + i..de + i + agulha.len();
        de = r.end;
        if !inteira || palavra_inteira_em(t, &r) {
            v.push(r);
        }
    }
    v
}

/// A próxima ocorrência depois de `depois_de` (dando a volta no arquivo), que não seja nenhuma de `ja`.
pub fn proxima_ocorrencia(t: &str, agulha: &str, inteira: bool, depois_de: usize, ja: &[Range<usize>]) -> Option<Range<usize>> {
    let todas = ocorrencias(t, agulha, inteira);
    let livre = |r: &&Range<usize>| !ja.contains(r);
    todas.iter().filter(|r| r.start >= depois_de).find(livre).or_else(|| todas.iter().find(livre)).cloned()
}

/// O par do colchete junto do cursor (no cursor ou logo antes): a posição do outro; `None` sem colchete ou sem par.
pub fn par_do_colchete(t: &str, cursor: usize) -> Option<usize> {
    const PARES: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
    let em = |o: usize| t[o..].chars().next();
    let candidatos = [Some(cursor).filter(|&o| o < t.len()), t[..cursor].char_indices().next_back().map(|(i, _)| i)];
    for o in candidatos.into_iter().flatten() {
        let Some(c) = em(o) else { continue };
        if let Some(&(a, z)) = PARES.iter().find(|(a, _)| *a == c) {
            let mut n = 0i32;
            for (i, x) in t[o..].char_indices() {
                n += i32::from(x == a) - i32::from(x == z);
                if n == 0 {
                    return Some(o + i);
                }
            }
            return None;
        }
        if let Some(&(a, z)) = PARES.iter().find(|(_, z)| *z == c) {
            let mut n = 0i32;
            for (i, x) in t[..=o].char_indices().rev() {
                n += i32::from(x == z) - i32::from(x == a);
                if n == 0 {
                    return Some(i);
                }
            }
            return None;
        }
    }
    None
}

/// "42", "42:7", ":42" (Ctrl+G): a linha e a coluna (contadas de 1).
pub fn linha_e_coluna(s: &str) -> Option<(u32, u32)> {
    let s = s.trim().trim_start_matches(':');
    let (l, c) = s.split_once([':', ',']).unwrap_or((s, "1"));
    let l: u32 = l.trim().parse().ok().filter(|l| *l > 0)?;
    let c: u32 = c.trim().parse().ok().filter(|c| *c > 0).unwrap_or(1);
    Some((l, c))
}

/// As alturas (no meio de cada linha) de `de` até `ate`, de linha em linha: a seleção em coluna passa por elas.
pub fn alturas_da_coluna(de: f32, ate: f32, altura_da_linha: f32) -> Vec<f32> {
    if altura_da_linha <= 0.0 {
        return vec![de];
    }
    let n = ((ate - de).abs() / altura_da_linha).round().min(5000.0) as usize;
    let passo = if ate >= de { altura_da_linha } else { -altura_da_linha };
    (0..=n).map(|k| de + passo * k as f32).collect()
}

// ---------------------------------------------------------------- no editor

/// O Ctrl+D em andamento: a primeira seleção, a última achada, o texto procurado e se é a palavra inteira.
pub struct Ocorrencias {
    editor: EntityId,
    principal: Range<usize>,
    achadas: Vec<Range<usize>>,
    agulha: String,
    inteira: bool,
}

/// A seleção em coluna com o botão do meio: o editor e onde o botão desceu.
pub struct Coluna {
    editor: EntityId,
    de: Point<Pixels>,
}

/// Um comando do editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comando {
    Comentar,
    Mover(bool),
    Copiar(bool),
    Apagar,
    SelecionarLinha,
    Inserir(bool),
    Proxima,
    Todas,
    Colchete,
}

impl Ide {
    /// Faz o comando no editor (com o caminho do arquivo, para saber como comentar).
    pub(super) fn comando_do_editor(&mut self, ed: &Entity<EditorState>, caminho: &str, c: Comando, window: &mut Window, cx: &mut Context<Self>) {
        let (texto, sel, inv) = {
            let e = ed.read(cx);
            (e.text().to_string(), e.selected_range(), e.is_selection_reversed())
        };
        let troca = match c {
            Comando::Comentar => comentario_do_arquivo(caminho).map(|k| alternar_comentario(&texto, sel, k, inv)),
            Comando::Mover(cima) => mover_linhas(&texto, sel, cima, inv),
            Comando::Copiar(cima) => Some(copiar_linhas(&texto, sel, cima, inv)),
            Comando::Apagar => Some(apagar_linhas(&texto, sel)),
            Comando::Inserir(acima) => Some(inserir_linha(&texto, sel, acima)),
            Comando::SelecionarLinha => {
                let r = selecionar_linha(&texto, sel);
                ed.update(cx, |e, cx| e.set_selected_range(r, cx));
                None
            }
            Comando::Proxima => {
                self.proxima_ocorrencia(ed, &texto, sel, cx);
                None
            }
            Comando::Todas => {
                let (r, inteira) = if sel.is_empty() { (palavra_em(&texto, sel.start), true) } else { (sel.clone(), false) };
                let agulha = texto[r.clone()].to_string();
                let todas = ocorrencias(&texto, &agulha, inteira);
                if !todas.is_empty() {
                    ed.update(cx, |e, cx| {
                        e.set_selected_range(r.clone(), cx);
                        for o in todas.into_iter().filter(|o| *o != r) {
                            e.add_selection(o, cx);
                        }
                    });
                }
                self.ocorrencias = None;
                None
            }
            Comando::Colchete => {
                if let Some(o) = par_do_colchete(&texto, sel.end) {
                    ed.update(cx, |e, cx| e.set_selected_range(o..o, cx));
                }
                None
            }
        };
        if let Some(t) = troca {
            ed.update(cx, |e, cx| {
                e.set_selected_range(t.faixa.clone(), cx);
                e.replace(t.texto.clone(), window, cx);
                e.set_selected_range_with_direction(t.selecao.clone(), t.invertida, cx);
            });
        }
        cx.notify();
    }

    /// Ctrl+D: sem seleção, a palavra do cursor; com ela, mais um cursor na próxima ocorrência.
    fn proxima_ocorrencia(&mut self, ed: &Entity<EditorState>, texto: &str, sel: Range<usize>, cx: &mut Context<Self>) {
        let id = ed.entity_id();
        if sel.is_empty() {
            let r = palavra_em(texto, sel.start);
            if r.is_empty() {
                return;
            }
            ed.update(cx, |e, cx| e.set_selected_range(r.clone(), cx));
            self.ocorrencias = Some(Ocorrencias { editor: id, principal: r.clone(), achadas: vec![r.clone()], agulha: texto[r].to_string(), inteira: true });
            return;
        }
        let seguindo = self.ocorrencias.as_ref().is_some_and(|o| o.editor == id && o.principal == sel && texto.get(sel.clone()) == Some(o.agulha.as_str()));
        if !seguindo {
            self.ocorrencias = Some(Ocorrencias { editor: id, principal: sel.clone(), achadas: vec![sel.clone()], agulha: texto[sel.clone()].to_string(), inteira: false });
        }
        let Some(o) = self.ocorrencias.as_mut() else { return };
        let depois = o.achadas.last().map_or(sel.end, |r| r.end);
        if let Some(r) = proxima_ocorrencia(texto, &o.agulha, o.inteira, depois, &o.achadas) {
            o.achadas.push(r.clone());
            ed.update(cx, |e, cx| e.add_selection(r, cx));
        }
    }

    /// Ctrl+G: a busca de arquivos abre com ":" (o número da linha vai depois, como no VS Code).
    pub(super) fn ir_para_linha(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.abrir_busca(window, cx);
        if let Some(b) = &self.busca {
            b.campo.update(cx, |c, cx| {
                c.set_value(":", window, cx);
                c.set_cursor_position(gpui_kit::component::input::Position::new(0, 1), window, cx);
            });
        }
        cx.notify();
    }

    /// Leva o cursor do editor à linha e à coluna (contadas de 1) e foca nele.
    pub(super) fn levar_a_linha(&mut self, ed: &Entity<EditorState>, linha: u32, coluna: u32, window: &mut Window, cx: &mut Context<Self>) {
        ed.update(cx, |e, cx| {
            e.set_cursor_position(gpui_kit::component::input::Position::new(linha.saturating_sub(1), coluna.saturating_sub(1)), window, cx);
            e.focus(window, cx);
        });
        cx.notify();
    }

    /// O botão do meio desceu no editor: começa a seleção em coluna ali.
    pub(super) fn coluna_comeca(&mut self, ed: &Entity<EditorState>, em: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.coluna = Some(Coluna { editor: ed.entity_id(), de: em });
        ed.update(cx, |e, cx| {
            e.focus(window, cx);
            if let Some(InputHitArea::Text { offset, .. }) = e.hit_test(em).map(|h| h.area) {
                e.set_selected_range(offset..offset, cx);
            }
        });
        cx.notify();
    }

    /// O mouse andou com o botão do meio apertado: um cursor (ou uma seleção) em cada linha do retângulo.
    pub(super) fn coluna_anda(&mut self, ed: &Entity<EditorState>, ate: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(c) = self.coluna.as_ref().filter(|c| c.editor == ed.entity_id()) else { return };
        let de = c.de;
        ed.update(cx, |e, cx| {
            let Some(h) = e.line_height() else { return };
            let mut faixas: Vec<Range<usize>> = Vec::new();
            for y in alturas_da_coluna(f32::from(de.y), f32::from(ate.y), f32::from(h)) {
                let ponto = |x: Pixels| match e.hit_test(gpui::point(x, gpui::px(y))).map(|h| h.area) {
                    Some(InputHitArea::Text { offset, .. }) => Some(offset),
                    _ => None,
                };
                if let (Some(a), Some(b)) = (ponto(de.x), ponto(ate.x)) {
                    let r = a.min(b)..a.max(b);
                    if !faixas.contains(&r) {
                        faixas.push(r);
                    }
                }
            }
            let Some((primeira, resto)) = faixas.split_first() else { return };
            e.set_selected_range_with_direction(primeira.clone(), ate.x < de.x, cx);
            for r in resto {
                e.add_selection(r.clone(), cx);
            }
        });
        cx.notify();
    }

    /// O botão do meio subiu: a seleção em coluna fica como está.
    pub(super) fn coluna_termina(&mut self) {
        self.coluna = None;
    }

    /// Liga os comandos e o botão do meio no elemento do editor (`editavel`: os que mudam o texto também).
    pub(super) fn comandos_no_editor(&self, d: Stateful<Div>, ed: &Entity<EditorState>, caminho: &str, editavel: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (e1, e2, e3) = (ed.clone(), ed.clone(), ed.clone());
        let mut d = d
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                this.coluna_comeca(&e1, ev.position, window, cx);
                cx.stop_propagation();
            }))
            .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                if ev.pressed_button == Some(MouseButton::Middle) {
                    this.coluna_anda(&e2, ev.position, cx);
                }
            }))
            .on_mouse_up(MouseButton::Middle, cx.listener(|this, _: &gpui::MouseUpEvent, _, _| this.coluna_termina()))
            .on_action(cx.listener(|this, _: &IrParaLinha, window, cx| this.ir_para_linha(window, cx)))
            // a estrutura do arquivo (`estrutura.rs`)
            .on_action(cx.listener(|this, _: &SimbolosDoArquivo, window, cx| this.simbolos_do_arquivo(window, cx)));
        macro_rules! ligar {
            ($acao:ty, $comando:expr) => {{
                let (ed, caminho) = (e3.clone(), caminho.to_string());
                d = d.on_action(cx.listener(move |this, _: &$acao, window, cx| this.comando_do_editor(&ed, &caminho, $comando, window, cx)));
            }};
        }
        // os que só mexem na seleção valem também onde não se edita
        ligar!(SelecionarLinha, Comando::SelecionarLinha);
        ligar!(ProximaOcorrencia, Comando::Proxima);
        ligar!(TodasAsOcorrencias, Comando::Todas);
        ligar!(IrParaColchete, Comando::Colchete);
        if editavel {
            ligar!(AlternarComentario, Comando::Comentar);
            ligar!(MoverLinhaAcima, Comando::Mover(true));
            ligar!(MoverLinhaAbaixo, Comando::Mover(false));
            ligar!(CopiarLinhaAcima, Comando::Copiar(true));
            ligar!(CopiarLinhaAbaixo, Comando::Copiar(false));
            ligar!(ApagarLinha, Comando::Apagar);
            ligar!(InserirLinhaAbaixo, Comando::Inserir(false));
            ligar!(InserirLinhaAcima, Comando::Inserir(true));
            // formatar pelo servidor de linguagem (`salvar_sozinho.rs`)
            d = d.on_action(cx.listener(|this, _: &FormatarDocumento, window, cx| this.formatar_documento(window, cx)));
        }
        d
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn aplicar(t: &str, tr: &Troca) -> String {
        format!("{}{}{}", &t[..tr.faixa.start], tr.texto, &t[tr.faixa.end..])
    }

    #[test]
    fn comentar_e_descomentar_linhas() {
        let t = "fn a() {\n    x();\n\n    y();\n}\n";
        // o cursor no meio do x(): comenta só essa linha, no recuo dela; o cursor anda junto
        let c = t.find("x()").unwrap() + 1;
        let tr = alternar_comentario(t, c..c, Comentario::Linha("//"), false);
        let n = aplicar(t, &tr);
        assert_eq!(n, "fn a() {\n    // x();\n\n    y();\n}\n");
        assert_eq!(&n[tr.selecao.start..tr.selecao.start + 2], "()");
        // de novo: descomenta
        let tr2 = alternar_comentario(&n, tr.selecao.clone(), Comentario::Linha("//"), false);
        assert_eq!(aplicar(&n, &tr2), t);
        assert_eq!(tr2.selecao, c..c);
        // várias linhas: no recuo da menos recuada, a linha vazia fica como está
        let ini = t.find("    x").unwrap();
        let fim = t.find("y();").unwrap() + 2;
        let tr = alternar_comentario(t, ini..fim, Comentario::Linha("//"), false);
        assert_eq!(aplicar(t, &tr), "fn a() {\n    // x();\n\n    // y();\n}\n");
        // uma comentada e outra não: comenta as duas
        let m = "// a\nb\n";
        assert_eq!(aplicar(m, &alternar_comentario(m, 0..6, Comentario::Linha("//"), false)), "// // a\n// b\n");
        // a seleção que termina no começo da linha seguinte não leva essa linha
        let s = "a\nb\nc";
        assert_eq!(aplicar(s, &alternar_comentario(s, 0..4, Comentario::Linha("#"), false)), "# a\n# b\nc");
        // sem espaço depois do marcador também descomenta
        assert_eq!(aplicar("#x", &alternar_comentario("#x", 0..0, Comentario::Linha("#"), false)), "x");
    }

    #[test]
    fn comentario_de_bloco_e_por_arquivo() {
        let t = "  <p>oi</p>\n";
        let tr = alternar_comentario(t, 3..3, Comentario::Bloco("<!--", "-->"), false);
        let n = aplicar(t, &tr);
        assert_eq!(n, "  <!-- <p>oi</p> -->\n");
        assert_eq!(aplicar(&n, &alternar_comentario(&n, 3..3, Comentario::Bloco("<!--", "-->"), false)), t);
        assert_eq!(comentario_do_arquivo("src/main.rs"), Some(Comentario::Linha("//")));
        assert_eq!(comentario_do_arquivo("C:\\x\\a.PY"), Some(Comentario::Linha("#")));
        assert_eq!(comentario_do_arquivo("q.sql"), Some(Comentario::Linha("--")));
        assert_eq!(comentario_do_arquivo("Makefile"), Some(Comentario::Linha("#")));
        assert_eq!(comentario_do_arquivo("a.css"), Some(Comentario::Bloco("/*", "*/")));
        assert_eq!(comentario_do_arquivo("dados.json"), None);
    }

    #[test]
    fn mover_copiar_e_apagar_linhas() {
        let t = "um\ndois\ntres";
        let c = 4; // em "dois"
        let tr = mover_linhas(t, c..c, true, false).unwrap();
        assert_eq!(aplicar(t, &tr), "dois\num\ntres");
        assert_eq!(tr.selecao, 1..1);
        let tr = mover_linhas(t, c..c, false, false).unwrap();
        assert_eq!(aplicar(t, &tr), "um\ntres\ndois");
        assert_eq!(&aplicar(t, &tr)[tr.selecao.start..], "ois");
        assert!(mover_linhas(t, 0..0, true, false).is_none());
        assert!(mover_linhas(t, 9..9, false, false).is_none());
        let tr = copiar_linhas(t, c..c, false, false);
        assert_eq!(aplicar(t, &tr), "um\ndois\ndois\ntres");
        assert_eq!(tr.selecao, 9..9);
        let tr = copiar_linhas(t, c..c, true, false);
        assert_eq!(aplicar(t, &tr), "um\ndois\ndois\ntres");
        assert_eq!(tr.selecao, c..c);
        let tr = apagar_linhas(t, c..c);
        assert_eq!(aplicar(t, &tr), "um\ntres");
        assert_eq!(tr.selecao, 4..4);
        // a última linha: some com o fim de linha de antes
        let tr = apagar_linhas(t, 10..10);
        assert_eq!(aplicar(t, &tr), "um\ndois");
        assert_eq!(aplicar("só", &apagar_linhas("só", 0..0)), "");
    }

    #[test]
    fn selecionar_e_inserir_linha() {
        let t = "um\ndois\ntres";
        assert_eq!(selecionar_linha(t, 4..4), 3..8);
        assert_eq!(selecionar_linha(t, 3..8), 3..12);
        assert_eq!(selecionar_linha(t, 3..12), 3..12);
        let r = "    a();\n";
        let tr = inserir_linha(r, 5..5, false);
        assert_eq!(aplicar(r, &tr), "    a();\n    \n");
        assert_eq!(tr.selecao, 13..13);
        let tr = inserir_linha(r, 5..5, true);
        assert_eq!(aplicar(r, &tr), "    \n    a();\n");
        assert_eq!(tr.selecao, 4..4);
    }

    #[test]
    fn ocorrencias_colchetes_e_linha() {
        let t = "let ab = a + ab; // ab\nabc";
        assert_eq!(palavra_em(t, 5), 4..6);
        assert_eq!(palavra_em(t, 7), 7..7);
        assert_eq!(ocorrencias(t, "ab", true).len(), 3);
        assert_eq!(ocorrencias(t, "ab", false).len(), 4);
        let ja: Vec<Range<usize>> = std::iter::once(4..6).collect();
        assert_eq!(proxima_ocorrencia(t, "ab", true, 6, &ja), Some(13..15));
        // dá a volta e para quando todas já estão
        let todas = ocorrencias(t, "ab", true);
        assert_eq!(proxima_ocorrencia(t, "ab", true, 100, &todas), None);
        assert_eq!(proxima_ocorrencia(t, "ab", true, 100, &todas[1..]), Some(4..6));
        let c = "f(a, [b], {c})";
        assert_eq!(par_do_colchete(c, 1), Some(13));
        assert_eq!(par_do_colchete(c, 14), Some(1));
        assert_eq!(par_do_colchete(c, 5), Some(7));
        assert_eq!(par_do_colchete(c, 3), None);
        assert_eq!(par_do_colchete("(", 0), None);
        assert_eq!(linha_e_coluna(":42"), Some((42, 1)));
        assert_eq!(linha_e_coluna("42:7"), Some((42, 7)));
        assert_eq!(linha_e_coluna(":0"), None);
        assert_eq!(linha_e_coluna(":"), None);
        assert_eq!(alturas_da_coluna(10.0, 40.0, 10.0), vec![10.0, 20.0, 30.0, 40.0]);
        assert_eq!(alturas_da_coluna(40.0, 22.0, 10.0), vec![40.0, 30.0, 20.0]);
    }
}
