//! O mesmo arquivo nos dois grupos (o "Dividir à direita" do VS Code): cada grupo tem o seu editor (o `EditorState` do
//! gpui-kit é dono do próprio texto; não dá para dois editores dividirem um buffer), e o que muda num vai para o outro.
//! A cada mudança, a diferença entre os dois textos (o começo e o fim iguais ficam; só o meio é trocado) é aplicada no
//! outro editor como uma edição só, mantendo o cursor e a seleção dele no lugar. Quando os dois já são iguais, nada é
//! feito: é isso que impede o vaivém (a edição aplicada no outro avisa a mudança, que acha os textos iguais). O desfazer
//! de cada editor desfaz o que foi digitado nele (e o outro acompanha); a edição que veio do outro entra no desfazer
//! como uma troca só. O estado de modificado, salvar e o texto não salvo guardado são do arquivo (as duas abas juntas).
//! Só o editor da aba original fala com o servidor de linguagem (a cópia fica sem os sublinhados e o autocompletar).

use super::{Aba, Ide, Vista};
use gpui::{Context, Window};
use std::ops::Range;

/// A troca que leva `antes` a `depois`: a faixa de `antes` (em bytes) e o texto que entra no lugar. None se iguais.
pub fn diferenca(antes: &str, depois: &str) -> Option<(Range<usize>, String)> {
    if antes == depois {
        return None;
    }
    let (a, d) = (antes.as_bytes(), depois.as_bytes());
    let mut ini = a.iter().zip(d).take_while(|(x, y)| x == y).count();
    while !antes.is_char_boundary(ini) || !depois.is_char_boundary(ini) {
        ini -= 1;
    }
    let max_fim = a.len().min(d.len()) - ini;
    let mut fim = a.iter().rev().zip(d.iter().rev()).take(max_fim).take_while(|(x, y)| x == y).count();
    while !antes.is_char_boundary(a.len() - fim) || !depois.is_char_boundary(d.len() - fim) {
        fim -= 1;
    }
    Some((ini..a.len() - fim, depois[ini..d.len() - fim].to_string()))
}

/// Onde fica a posição `p` (bytes) depois de trocar `faixa` por `novo` bytes: antes dela não muda; depois, anda junto;
/// dentro do trecho trocado, vai para o fim do texto novo.
pub fn ajustar(p: usize, faixa: &Range<usize>, novo: usize) -> usize {
    if p <= faixa.start {
        p
    } else if p >= faixa.end {
        p - (faixa.end - faixa.start) + novo
    } else {
        faixa.start + novo
    }
}

impl Ide {
    /// O editor `de` mudou: as outras abas do mesmo arquivo recebem a mudança.
    pub(super) fn espelhar(&mut self, de: gpui::EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(origem) = self.abas.iter().find(|a| matches!(&a.vista, Vista::Editor(e) if e.entity_id() == de)) else { return };
        let (caminho, Vista::Editor(ed)) = (origem.caminho.clone(), &origem.vista) else { return };
        let texto = ed.read(cx).value().to_string();
        let gemeos: Vec<_> = self
            .abas
            .iter()
            .filter(|a| a.diff.is_none() && a.caminho == caminho)
            .filter_map(|a| match &a.vista {
                Vista::Editor(e) if e.entity_id() != de => Some(e.clone()),
                _ => None,
            })
            .collect();
        for g in gemeos {
            g.update(cx, |e, cx| {
                let atual = e.value().to_string();
                let Some((faixa, novo)) = diferenca(&atual, &texto) else { return };
                let sel = e.selected_range();
                let (ini, fim) = (ajustar(sel.start, &faixa, novo.len()), ajustar(sel.end, &faixa, novo.len()));
                e.set_selected_range(faixa, cx);
                e.replace(novo, window, cx);
                e.set_selected_range(ini..fim, cx);
            });
        }
    }

    /// Uma cópia da aba `i` para o grupo `grupo` (o mesmo arquivo; o texto acompanha o original). Só editores de texto
    /// e imagens; None para o resto (diff, modelo 3D, aviso).
    pub(super) fn criar_gemea(&mut self, i: usize, grupo: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<Aba> {
        let a = self.abas.get(i)?;
        if a.diff.is_some() {
            return None;
        }
        let mut nova = Aba::vazia(a.id.clone(), a.caminho.clone());
        nova.grupo = grupo;
        nova.tamanho = a.tamanho;
        nova.previa = a.previa;
        match &a.vista {
            Vista::Imagem(p) => {
                nova.vista = Vista::Imagem(p.clone());
                Some(nova)
            }
            Vista::Editor(ed) => {
                let (atual, pos) = {
                    let e = ed.read(cx);
                    (e.value().to_string(), e.cursor_position())
                };
                let (salvo, versao, sujo, conflito, recuperado, guardado) = (a.texto_salvo.clone(), a.versao.clone(), a.sujo, a.conflito, a.recuperado, a.guardado);
                self.criar_editor(&mut nova, salvo.clone(), false, window, cx);
                if let Vista::Editor(e2) = &nova.vista {
                    e2.update(cx, |e, cx| {
                        if atual != salvo {
                            e.set_value(atual, window, cx);
                        }
                        e.set_cursor_position(pos, window, cx);
                    });
                }
                nova.versao = versao;
                (nova.sujo, nova.conflito, nova.recuperado, nova.guardado) = (sujo, conflito, recuperado, guardado);
                Some(nova)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn aplicar(antes: &str, depois: &str) -> String {
        match diferenca(antes, depois) {
            None => antes.to_string(),
            Some((f, novo)) => format!("{}{}{}", &antes[..f.start], novo, &antes[f.end..]),
        }
    }

    #[test]
    fn troca_so_o_meio() {
        assert_eq!(diferenca("abc", "abc"), None);
        assert_eq!(diferenca("abc", "abXc"), Some((2..2, "X".into())));
        assert_eq!(diferenca("abXc", "abc"), Some((2..3, String::new())));
        assert_eq!(diferenca("", "novo"), Some((0..0, "novo".into())));
        assert_eq!(diferenca("velho", ""), Some((0..5, String::new())));
        // repetição: o começo igual tem prioridade, o fim não come o que o começo já usou
        assert_eq!(diferenca("aaa", "aaaa"), Some((3..3, "a".into())));
        assert_eq!(diferenca("aaaa", "aa"), Some((2..4, String::new())));
        for (a, d) in [("fn main() {}\n", "fn main() {\n    x\n}\n"), ("linha\r\nduas", "linha\nduas"), ("x", "y"), ("ab", "ba")] {
            assert_eq!(aplicar(a, d), d);
        }
    }

    #[test]
    fn acentos_nao_se_partem() {
        // "á" e "ã" começam com o mesmo byte (0xC3): a troca não pode começar no meio do caractere
        let (a, d) = ("olá", "olã");
        let (f, novo) = diferenca(a, d).unwrap();
        assert!(a.is_char_boundary(f.start) && a.is_char_boundary(f.end));
        assert_eq!(novo, "ã");
        assert_eq!(aplicar(a, d), d);
        for (a, d) in [("ação", "aço"), ("😀x", "😃x"), ("é", "e\u{301}"), ("xé", "é")] {
            assert_eq!(aplicar(a, d), d);
        }
    }

    #[test]
    fn cursor_do_outro_fica_no_lugar() {
        // trocar 10..12 por 5 bytes
        let f = 10..12;
        assert_eq!(ajustar(3, &f, 5), 3);
        assert_eq!(ajustar(10, &f, 5), 10);
        assert_eq!(ajustar(11, &f, 5), 15);
        assert_eq!(ajustar(12, &f, 5), 15);
        assert_eq!(ajustar(20, &f, 5), 23);
        // apagar
        assert_eq!(ajustar(20, &(10..15), 0), 15);
    }
}
