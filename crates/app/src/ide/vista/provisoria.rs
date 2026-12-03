//! A aba provisória (a "de prévia" do VS Code): um clique abre o arquivo numa aba de título em itálico que o próximo
//! clique reaproveita, para olhar vários arquivos sem encher a barra de abas. Só há uma; ela fica (vira fixa) com um
//! clique duplo, ao editar ou ao salvar. Só a lógica: qual aba recebe o que foi pedido.

/// Onde fica o arquivo (ou o diff) pedido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destino {
    /// Já está aberto nesta aba: só a ativa.
    Ativar(usize),
    /// Entra no lugar da aba provisória (a antiga fecha).
    Trocar(usize),
    /// Uma aba nova, no fim.
    Nova,
}

/// `abas`: o id de cada aba e se ela é provisória (com mudança sem salvar, não conta como provisória). `provisoria`:
/// o pedido é de um clique só (um clique duplo, criar arquivo... pedem aba fixa).
pub fn destino<'a>(abas: impl IntoIterator<Item = (&'a str, bool)>, id: &str, provisoria: bool) -> Destino {
    let mut trocar = None;
    for (i, (aba, prov)) in abas.into_iter().enumerate() {
        if aba == id {
            return Destino::Ativar(i);
        }
        if provisoria && prov && trocar.is_none() {
            trocar = Some(i);
        }
    }
    trocar.map(Destino::Trocar).unwrap_or(Destino::Nova)
}

/// A aba que já estava aberta continua provisória só se era e o pedido também é (o clique duplo a fixa).
pub fn continua_provisoria(era: bool, pedido: bool) -> bool {
    era && pedido
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn um_clique_reaproveita_a_provisoria() {
        let abas = [("arquivo:a", false), ("arquivo:b", true), ("arquivo:c", false)];
        assert_eq!(destino(abas, "arquivo:d", true), Destino::Trocar(1));
    }

    #[test]
    fn sem_provisoria_abre_uma_nova() {
        let abas = [("arquivo:a", false), ("arquivo:b", false)];
        assert_eq!(destino(abas, "arquivo:d", true), Destino::Nova);
        assert_eq!(destino([], "arquivo:d", true), Destino::Nova);
    }

    #[test]
    fn aberto_so_ativa() {
        // fixo ou provisório, o mesmo arquivo não abre de novo
        let abas = [("arquivo:a", false), ("arquivo:b", true)];
        assert_eq!(destino(abas, "arquivo:a", true), Destino::Ativar(0));
        assert_eq!(destino(abas, "arquivo:b", true), Destino::Ativar(1));
        assert_eq!(destino(abas, "arquivo:b", false), Destino::Ativar(1));
    }

    #[test]
    fn pedido_fixo_nao_tira_a_provisoria() {
        let abas = [("arquivo:a", true)];
        assert_eq!(destino(abas, "arquivo:b", false), Destino::Nova);
    }

    #[test]
    fn diff_e_arquivo_dividem_a_mesma_provisoria() {
        let abas = [("arquivo:a", false), ("diff::a", true)];
        assert_eq!(destino(abas, "arquivo:b", true), Destino::Trocar(1));
        let abas = [("arquivo:a", true)];
        assert_eq!(destino(abas, "diff::a", true), Destino::Trocar(0));
    }

    #[test]
    fn clique_duplo_fixa() {
        assert!(continua_provisoria(true, true));
        assert!(!continua_provisoria(true, false));
        assert!(!continua_provisoria(false, true));
    }
}
