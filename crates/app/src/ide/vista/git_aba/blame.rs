//! "Mostrar autor das linhas" no editor, como o GitLens: o autor, a data e o assunto do commit que mudou a linha do
//! cursor, em texto apagado depois do fim dela. O editor do gpui-kit não tem texto virtual no fim da linha, então o
//! texto é pintado por cima, numa camada sem clique (`autor_da_linha_el`), na posição que o próprio editor dá para o
//! fim da linha no último desenho (`range_to_bounds`): acompanha a rolagem e a quebra de linha.
//!
//! O blame de cada arquivo aberto é lido de novo quando o texto, a versão no disco ou o HEAD mudam (meio segundo depois
//! da última mudança). Com mudança ainda não salva, o blame é o do texto do editor (`git blame --contents -`): as
//! linhas novas aparecem como "Você, sem commit".

use super::*;
use gpui::{canvas, TextAlign, TextRun};
use gpui_kit::component::input::RopeExt;

/// Espera depois da última mudança antes de ler o blame de novo.
pub(in crate::ide::vista) const ESPERA_MS: u64 = 500;

/// O que, mudando, pede o blame de novo: o tamanho do texto, a versão no disco e o HEAD.
pub(in crate::ide::vista) type Chave = (usize, Option<String>, Option<String>);

/// O blame guardado de um arquivo aberto.
pub(in crate::ide::vista) struct NoEditor {
    chave: Chave,
    pub(in crate::ide::vista) linhas: Vec<LinhaBlame>,
}

/// O texto mostrado para uma linha.
pub(in crate::ide::vista) fn texto_da_linha(l: &LinhaBlame) -> String {
    if l.sem_commit() {
        return tr!("Você, sem commit").into();
    }
    format!("{}, {} • {}", l.autor, quando(l.em), l.assunto)
}

impl Ide {
    pub(in crate::ide::vista) fn alternar_autor_das_linhas(&mut self, cx: &mut Context<Self>) {
        self.ga.autor_linhas = !self.ga.autor_linhas;
        if !self.ga.autor_linhas {
            self.ga.blame_editor.clear();
            self.ga.blame_pedido = None;
        }
        cx.notify();
    }

    /// O editor ativo de cada grupo (o caminho, o editor e se tem mudança não salva).
    fn editores_a_vista(&self) -> Vec<(String, Entity<EditorState>, bool)> {
        (0..self.grupos)
            .filter_map(|g| self.ativa_do(g))
            .filter_map(|i| self.abas.get(i))
            .filter_map(|a| match (&a.vista, &a.diff) {
                (Vista::Editor(ed), None) if !a.caminho.is_empty() && relativo_seguro(&a.caminho).is_some() => Some((a.caminho.clone(), ed.clone(), a.sujo)),
                _ => None,
            })
            .collect()
    }

    fn chave_do_blame(&self, caminho: &str, ed: &Entity<EditorState>, cx: &App) -> Chave {
        let versao = self.abas.iter().find(|a| a.diff.is_none() && a.caminho == caminho).and_then(|a| a.versao.clone());
        (ed.read(cx).text().len(), versao, self.git.as_ref().and_then(|g| g.head.clone()))
    }

    /// Antes de desenhar: o blame dos editores à vista que mudaram é pedido (depois de `ESPERA_MS`).
    pub(in crate::ide::vista) fn preparar_autor_das_linhas(&mut self, cx: &mut Context<Self>) {
        if !self.ga.autor_linhas || self.git.is_none() {
            return;
        }
        for (caminho, ed, _) in self.editores_a_vista() {
            let chave = self.chave_do_blame(&caminho, &ed, cx);
            let em_dia = self.ga.blame_editor.get(&caminho).is_some_and(|b| b.chave == chave);
            let pedido = self.ga.blame_pedido.as_ref().is_some_and(|(c, k)| *c == caminho && *k == chave);
            if em_dia || pedido {
                continue;
            }
            self.ga.blame_pedido = Some((caminho.clone(), chave.clone()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(ESPERA_MS)).await;
                // ainda é o mesmo texto? (senão, o desenho seguinte pede de novo)
                let pedir = this.update(cx, |ide: &mut Ide, cx| {
                    let (_, ed, sujo) = ide.editores_a_vista().into_iter().find(|(c, _, _)| *c == caminho)?;
                    (ide.chave_do_blame(&caminho, &ed, cx) == chave).then(|| (ide.raiz.clone(), sujo.then(|| ed.read(cx).value().to_string())))
                });
                let Ok(Some((raiz, texto))) = pedir else {
                    let _ = this.update(cx, |ide: &mut Ide, cx| {
                        ide.ga.blame_pedido = None;
                        cx.notify();
                    });
                    return;
                };
                let c2 = caminho.clone();
                let r = cx.background_executor().spawn(async move { gg::blame(&raiz, &c2, texto.as_deref()) }).await;
                let _ = this.update(cx, |ide: &mut Ide, cx| {
                    if ide.ga.blame_pedido.as_ref().is_some_and(|(c, k)| *c == caminho && *k == chave) {
                        ide.ga.blame_pedido = None;
                    }
                    // fora do git (arquivo novo, ignorado): nada a mostrar, sem pedir de novo até mudar
                    ide.ga.blame_editor.insert(caminho, NoEditor { chave, linhas: r.unwrap_or_default() });
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// A camada com o autor da linha do cursor (None: desligado ou sem blame ainda).
    pub(in crate::ide::vista) fn autor_da_linha_el(&self, caminho: &str, ed: &Entity<EditorState>, t: &Tema, cx: &App) -> Option<AnyElement> {
        if !self.ga.autor_linhas {
            return None;
        }
        let b = self.ga.blame_editor.get(caminho)?;
        // o blame é de outro texto (ainda não relido): nada, para não mostrar o autor de outra linha
        if b.chave != self.chave_do_blame(caminho, ed, cx) {
            return None;
        }
        let linha = ed.read(cx).cursor_position().line as usize;
        let texto = texto_da_linha(b.linhas.get(linha)?);
        let ed = ed.clone();
        let (familia, tamanho, cor) = (t.fontes.editor.clone(), t.fontes.editor_tamanho, t.apagado.opacity(0.7));
        Some(
            canvas(
                |_, _, _| (),
                move |limites, _, window, cx| {
                    let st = ed.read(cx);
                    let fim = st.text().line_end_offset(linha);
                    let Some(onde) = st.range_to_bounds(&(fim..fim)) else { return };
                    let x = onde.origin.x + px(28.);
                    // fora da área do editor (rolado para o lado): não pinta
                    if x > limites.right() - px(40.) {
                        return;
                    }
                    let run = TextRun { len: texto.len(), font: gpui::font(SharedString::from(familia.clone())), color: cor, background_color: None, underline: None, strikethrough: None };
                    let forma = window.text_system().shape_line(SharedString::from(texto.clone()), px(tamanho * 0.9), &[run], None);
                    window.with_content_mask(Some(gpui::ContentMask { bounds: limites }), |window| {
                        let _ = forma.paint(point(x, onde.origin.y), onde.size.height, TextAlign::Left, None, window, cx);
                    });
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }
}
