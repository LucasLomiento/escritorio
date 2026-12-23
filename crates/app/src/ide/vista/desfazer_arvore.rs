//! Desfazer na árvore de arquivos (Ctrl+Z com o foco nela), como no VS Code: o último mover, renomear, colar, copiar
//! arrastando, soltar de fora, arquivo ou pasta novos. Mover e renomear voltam o item para onde estava (as abas
//! acompanham); o que foi criado ou copiado vai para a lixeira (dá para recuperar de lá). Guarda as últimas
//! [`MAX_PASSOS`] operações; cada Ctrl+Z desfaz uma.
//!
//! O que foi para a lixeira não volta daqui (a Lixeira do Windows não tem um "restaurar" simples para o app chamar):
//! o Ctrl+Z avisa onde recuperar. O "Substituir" de um arrasto, que manda o que estava no destino para a lixeira,
//! também não traz esse de volta.

use super::*;

/// Operações guardadas, no máximo.
pub const MAX_PASSOS: usize = 30;

/// Uma operação da árvore que dá para desfazer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feito {
    /// Itens que mudaram de lugar ou de nome: (de onde, para onde).
    Movidos(Vec<(String, String)>),
    /// Itens que passaram a existir (criados, colados, copiados).
    Criados(Vec<String>),
    /// Itens mandados para a lixeira.
    Lixeira(Vec<String>),
}

/// As trocas que desfazem um mover: cada item volta, do último para o primeiro.
pub(crate) fn de_volta(pares: &[(String, String)]) -> Vec<(String, String)> {
    pares.iter().rev().map(|(de, para)| (para.clone(), de.clone())).collect()
}

impl Ide {
    /// Guarda uma operação para o Ctrl+Z (as mais velhas saem).
    pub(super) fn lembrar_feito(&mut self, f: Feito) {
        let vazio = match &f {
            Feito::Movidos(v) => v.is_empty(),
            Feito::Criados(v) | Feito::Lixeira(v) => v.is_empty(),
        };
        if vazio {
            return;
        }
        self.feitos.push(f);
        if self.feitos.len() > MAX_PASSOS {
            self.feitos.remove(0);
        }
    }

    /// Ctrl+Z na árvore: desfaz a última operação.
    pub(super) fn desfazer_na_arvore(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.feitos.pop() else {
            self.nota(tr!("Nada para desfazer na árvore.").into());
            cx.notify();
            return;
        };
        match f {
            Feito::Movidos(pares) => {
                let mut voltaram = Vec::new();
                for (de, para) in de_volta(&pares) {
                    match escrita::renomear(&self.raiz, &de, &para) {
                        Ok(n) => voltaram.push((de, n)),
                        Err(e) => {
                            self.aviso(trf!("Não desfez {nome}: {e}", nome = nome_de(&de), e));
                            break;
                        }
                    }
                }
                if !voltaram.is_empty() {
                    self.depois_de_mover(&voltaram, cx);
                    lsp::avisar_movidos(&self.raiz, &voltaram, false, cx);
                    for (_, para) in &voltaram {
                        self.carregar_pasta(&pai(para), cx);
                    }
                    self.selecao = voltaram.iter().map(|(_, p)| p.clone()).collect();
                    self.ancora = voltaram.first().map(|(_, p)| p.clone());
                    self.arquivos = None;
                    self.reler_git(cx);
                    self.nota(if voltaram.len() == 1 { trf!("{nome} voltou para onde estava.", nome = nome_de(&voltaram[0].1)) } else { trf!("{n} itens voltaram para onde estavam.", n = voltaram.len()) });
                }
            }
            Feito::Criados(itens) => {
                // só os que ainda existem (o resto já saiu por outro caminho)
                let ainda: Vec<String> = itens.into_iter().filter(|c| resolver_dentro(&self.raiz, c).is_some_and(|p| p.symlink_metadata().is_ok())).collect();
                if ainda.is_empty() {
                    self.nota(tr!("O que foi criado já não está mais lá.").into());
                } else {
                    match escrita::para_lixeira(&self.raiz, &ainda) {
                        Ok(foram) => {
                            self.esquecer_itens(&foram, cx);
                            for c in &foram {
                                self.carregar_pasta(&pai(c), cx);
                            }
                            self.arquivos = None;
                            self.reler_git(cx);
                            self.nota(if foram.len() == 1 { trf!("Desfeito: {nome} foi para a lixeira.", nome = nome_de(&foram[0])) } else { trf!("Desfeito: {n} itens foram para a lixeira.", n = foram.len()) });
                        }
                        Err(e) => self.aviso(e),
                    }
                }
            }
            Feito::Lixeira(itens) => {
                let nome = if itens.len() == 1 { nome_de(&itens[0]) } else { trf!("{n} itens", n = itens.len()) };
                self.aviso(trf!("{nome} está na lixeira do sistema: restaure por lá (o app não traz de volta da lixeira).", nome));
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn voltar_na_ordem_contraria() {
        let p = vec![("a.txt".to_string(), "d/a.txt".to_string()), ("b".to_string(), "d/b".to_string())];
        assert_eq!(de_volta(&p), vec![("d/b".to_string(), "b".to_string()), ("d/a.txt".to_string(), "a.txt".to_string())]);
    }
}
