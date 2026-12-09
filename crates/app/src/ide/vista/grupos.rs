//! Os grupos do editor (o "Dividir à direita" do VS Code: dois grupos lado a lado, cada um com as suas abas e a sua
//! aba ativa) e o arrastar das abas para mudar a ordem ou de grupo. Só a lógica: as abas ficam numa lista só, na ordem
//! em que aparecem, e cada uma sabe o grupo dela (a ordem de um grupo é a ordem das abas dele na lista).

/// No máximo dois grupos (esquerda e direita).
pub const MAX_GRUPOS: usize = 2;

/// O que a lógica precisa saber de uma aba: o grupo onde ela está.
pub trait NoGrupo {
    fn grupo(&self) -> usize;
    fn mudar_grupo(&mut self, g: usize);
}

/// Onde uma aba arrastada cai: no grupo `grupo`, antes da aba `antes` (índice na lista toda) ou no fim do grupo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alvo {
    pub grupo: usize,
    pub antes: Option<usize>,
}

/// A aba seguinte do mesmo grupo (à direita na barra), se houver.
pub fn seguinte<T: NoGrupo>(abas: &[T], i: usize) -> Option<usize> {
    let g = abas.get(i)?.grupo();
    abas.iter().enumerate().skip(i + 1).find(|(_, a)| a.grupo() == g).map(|(j, _)| j)
}

/// A aba anterior do mesmo grupo (à esquerda na barra), se houver.
pub fn anterior<T: NoGrupo>(abas: &[T], i: usize) -> Option<usize> {
    let g = abas.get(i)?.grupo();
    abas[..i.min(abas.len())].iter().rposition(|a| a.grupo() == g)
}

/// O alvo de soltar sobre a aba `i`: na metade da esquerda cai antes dela; na da direita, depois (antes da seguinte do
/// grupo ou no fim).
pub fn alvo_sobre<T: NoGrupo>(abas: &[T], i: usize, metade_direita: bool) -> Option<Alvo> {
    let grupo = abas.get(i)?.grupo();
    let antes = if metade_direita { seguinte(abas, i) } else { Some(i) };
    Some(Alvo { grupo, antes })
}

/// Soltar a aba `de` no alvo não muda nada (ela já está ali)?
pub fn sem_efeito<T: NoGrupo>(abas: &[T], de: usize, alvo: Alvo) -> bool {
    let Some(a) = abas.get(de) else { return true };
    if a.grupo() != alvo.grupo {
        return false;
    }
    match alvo.antes {
        Some(j) => j == de || seguinte(abas, de) == Some(j),
        None => seguinte(abas, de).is_none(),
    }
}

/// Move a aba `de` para o alvo. Devolve o índice novo dela na lista.
pub fn mover<T: NoGrupo>(abas: &mut Vec<T>, de: usize, alvo: Alvo) -> usize {
    if de >= abas.len() {
        return de;
    }
    if alvo.antes == Some(de) {
        abas[de].mudar_grupo(alvo.grupo);
        return de;
    }
    let mut a = abas.remove(de);
    a.mudar_grupo(alvo.grupo);
    let pos = match alvo.antes {
        Some(j) if j > de => j - 1,
        Some(j) => j,
        // no fim do grupo: logo depois da última aba dele (grupo vazio: no fim da lista)
        None => abas.iter().rposition(|x| x.grupo() == alvo.grupo).map(|p| p + 1).unwrap_or(abas.len()),
    };
    let pos = pos.min(abas.len());
    abas.insert(pos, a);
    pos
}

/// O grupo `g` ficou sem abas e havia outro: ele fecha (os grupos depois dele andam uma casa para a esquerda). Devolve
/// quantos grupos sobram.
pub fn fechar_se_vazio<T: NoGrupo>(abas: &mut [T], grupos: usize, g: usize) -> usize {
    if grupos <= 1 || g >= grupos || abas.iter().any(|a| a.grupo() == g) {
        return grupos;
    }
    for a in abas.iter_mut() {
        if a.grupo() > g {
            let n = a.grupo() - 1;
            a.mudar_grupo(n);
        }
    }
    grupos - 1
}

/// Depois de fechar o grupo `g`, o grupo que era `x` passa a ser este.
pub fn renumerar(x: usize, g: usize) -> usize {
    if x > g { x - 1 } else { x }
}

/// A proporção padrão do grupo da esquerda (metade a metade; o duplo clique na divisória volta a ela).
pub const PROPORCAO_PADRAO: f32 = 0.5;
/// A menor largura de um grupo ao puxar a divisória (px).
pub const MIN_LARGURA: f32 = 180.;

/// A proporção do grupo da esquerda com a divisória em `x` (px desde o começo da área dos grupos, de `largura` px):
/// cada grupo fica com pelo menos `MIN_LARGURA` (numa área estreita demais para isso, metade a metade).
pub fn proporcao(x: f32, largura: f32) -> f32 {
    if !x.is_finite() || !largura.is_finite() || largura <= 2. * MIN_LARGURA {
        return PROPORCAO_PADRAO;
    }
    x.clamp(MIN_LARGURA, largura - MIN_LARGURA) / largura
}

/// A proporção lida do arquivo: fora de 10%..90% (ou sem número) volta a metade.
pub fn proporcao_valida(p: Option<f32>) -> f32 {
    p.filter(|p| p.is_finite() && (0.1..=0.9).contains(p)).unwrap_or(PROPORCAO_PADRAO)
}

/// A posição da aba `i` entre as abas do grupo dela (o filho da barra que rola até ela).
pub fn posicao_no_grupo<T: NoGrupo>(abas: &[T], i: usize) -> Option<usize> {
    let g = abas.get(i)?.grupo();
    Some(abas[..i].iter().filter(|a| a.grupo() == g).count())
}

/// Ctrl+Tab (`frente`) e Ctrl+Shift+Tab: a aba seguinte ou a anterior do mesmo grupo, dando a volta nas pontas. None:
/// a aba é a única do grupo (ou não existe).
pub fn vizinha_em_volta<T: NoGrupo>(abas: &[T], i: usize, frente: bool) -> Option<usize> {
    let g = abas.get(i)?.grupo();
    let do_grupo: Vec<usize> = abas.iter().enumerate().filter(|(_, a)| a.grupo() == g).map(|(j, _)| j).collect();
    if do_grupo.len() < 2 {
        return None;
    }
    let p = do_grupo.iter().position(|&j| j == i)?;
    let n = do_grupo.len();
    Some(do_grupo[if frente { (p + 1) % n } else { (p + n - 1) % n }])
}

/// A posição de uma aba que chega de fora (a conversa) no alvo do soltar: o grupo e a ordem dela no grupo (`usize::MAX`:
/// no fim).
pub fn posicao_do_alvo<T: NoGrupo>(abas: &[T], alvo: Alvo) -> (usize, usize) {
    let k = alvo.antes.and_then(|j| posicao_no_grupo(abas, j).filter(|_| abas[j].grupo() == alvo.grupo)).unwrap_or(usize::MAX);
    (alvo.grupo, k)
}

/// O grupo onde entra uma aba guardada para o grupo `g`: ele mesmo se existe; logo à direita (um grupo novo, `true`) se
/// ainda cabe um; senão o grupo em foco.
pub fn grupo_de_entrada(g: usize, grupos: usize, foco: usize) -> (usize, bool) {
    if g < grupos {
        (g, false)
    } else if grupos < MAX_GRUPOS {
        (grupos, true)
    } else {
        (foco.min(grupos.saturating_sub(1)), false)
    }
}

/// Onde entra, na lista toda, uma aba que vai para a ordem `k` do grupo `g`: antes da k-ésima aba dele; passando do fim,
/// logo depois da última dele; com o grupo vazio, no fim da lista.
pub fn indice_para<T: NoGrupo>(abas: &[T], g: usize, k: usize) -> usize {
    let do_grupo: Vec<usize> = abas.iter().enumerate().filter(|(_, a)| a.grupo() == g).map(|(j, _)| j).collect();
    match do_grupo.get(k) {
        Some(&j) => j,
        None => do_grupo.last().map(|j| j + 1).unwrap_or(abas.len()),
    }
}

/// A barra do grupo rola até a aba ativa só quando ela muda (a roda do mouse fica livre no resto do tempo).
pub fn rolar_ate(ativa: Option<&str>, ultima: Option<&str>) -> bool {
    ativa.is_some() && ativa != ultima
}

#[cfg(test)]
mod testes {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    struct A(&'static str, usize);

    impl NoGrupo for A {
        fn grupo(&self) -> usize {
            self.1
        }
        fn mudar_grupo(&mut self, g: usize) {
            self.1 = g;
        }
    }

    fn nomes(v: &[A]) -> Vec<(&'static str, usize)> {
        v.iter().map(|a| (a.0, a.1)).collect()
    }

    #[test]
    fn reordena_no_mesmo_grupo() {
        let mut v = vec![A("a", 0), A("b", 0), A("c", 0)];
        // "a" para depois de "b" (antes de "c")
        assert_eq!(mover(&mut v, 0, Alvo { grupo: 0, antes: Some(2) }), 1);
        assert_eq!(nomes(&v), vec![("b", 0), ("a", 0), ("c", 0)]);
        // "c" para o começo
        assert_eq!(mover(&mut v, 2, Alvo { grupo: 0, antes: Some(0) }), 0);
        assert_eq!(nomes(&v), vec![("c", 0), ("b", 0), ("a", 0)]);
        // "c" para o fim
        assert_eq!(mover(&mut v, 0, Alvo { grupo: 0, antes: None }), 2);
        assert_eq!(nomes(&v), vec![("b", 0), ("a", 0), ("c", 0)]);
    }

    #[test]
    fn soltar_no_mesmo_lugar_nao_muda_nada() {
        let v = vec![A("a", 0), A("b", 0), A("c", 1)];
        assert!(sem_efeito(&v, 0, Alvo { grupo: 0, antes: Some(0) }));
        assert!(sem_efeito(&v, 0, Alvo { grupo: 0, antes: Some(1) }));
        assert!(sem_efeito(&v, 1, Alvo { grupo: 0, antes: None }));
        assert!(!sem_efeito(&v, 0, Alvo { grupo: 0, antes: None }));
        assert!(!sem_efeito(&v, 2, Alvo { grupo: 0, antes: None }));
    }

    #[test]
    fn metade_da_aba_decide_antes_ou_depois() {
        let v = vec![A("a", 0), A("x", 1), A("b", 0)];
        assert_eq!(alvo_sobre(&v, 0, false), Some(Alvo { grupo: 0, antes: Some(0) }));
        // depois de "a" no grupo 0 é antes de "b" (o "x" é do outro grupo)
        assert_eq!(alvo_sobre(&v, 0, true), Some(Alvo { grupo: 0, antes: Some(2) }));
        assert_eq!(alvo_sobre(&v, 2, true), Some(Alvo { grupo: 0, antes: None }));
        assert_eq!(alvo_sobre(&v, 9, true), None);
    }

    #[test]
    fn move_para_o_outro_grupo() {
        let mut v = vec![A("a", 0), A("b", 0), A("x", 1)];
        mover(&mut v, 0, Alvo { grupo: 1, antes: None });
        assert_eq!(nomes(&v), vec![("b", 0), ("x", 1), ("a", 1)]);
        mover(&mut v, 2, Alvo { grupo: 1, antes: Some(1) });
        assert_eq!(nomes(&v), vec![("b", 0), ("a", 1), ("x", 1)]);
        // para um grupo vazio: no fim
        let mut v = vec![A("a", 0), A("b", 0)];
        mover(&mut v, 0, Alvo { grupo: 1, antes: None });
        assert_eq!(nomes(&v), vec![("b", 0), ("a", 1)]);
    }

    #[test]
    fn vizinhas_sao_do_mesmo_grupo() {
        let v = vec![A("a", 0), A("x", 1), A("b", 0), A("y", 1)];
        assert_eq!(seguinte(&v, 0), Some(2));
        assert_eq!(seguinte(&v, 1), Some(3));
        assert_eq!(seguinte(&v, 2), None);
        assert_eq!(anterior(&v, 2), Some(0));
        assert_eq!(anterior(&v, 1), None);
        assert_eq!(anterior(&v, 3), Some(1));
    }

    #[test]
    fn grupo_sem_abas_fecha() {
        // a última aba do grupo da direita saiu: fica um grupo só
        let mut v = vec![A("a", 0), A("b", 0)];
        assert_eq!(fechar_se_vazio(&mut v, 2, 1), 1);
        // a última do grupo da esquerda saiu: o da direita passa a ser o primeiro
        let mut v = vec![A("x", 1), A("y", 1)];
        assert_eq!(fechar_se_vazio(&mut v, 2, 0), 1);
        assert_eq!(nomes(&v), vec![("x", 0), ("y", 0)]);
        // com abas, não fecha; com um grupo só, também não
        let mut v = vec![A("a", 0), A("x", 1)];
        assert_eq!(fechar_se_vazio(&mut v, 2, 1), 2);
        let mut v: Vec<A> = Vec::new();
        assert_eq!(fechar_se_vazio(&mut v, 1, 0), 1);
        assert_eq!(renumerar(1, 0), 0);
        assert_eq!(renumerar(0, 1), 0);
    }

    #[test]
    fn divisoria_respeita_o_minimo() {
        assert_eq!(proporcao(500., 1000.), 0.5);
        assert_eq!(proporcao(300., 1000.), 0.3);
        // não passa do mínimo de cada lado
        assert_eq!(proporcao(10., 1000.), MIN_LARGURA / 1000.);
        assert_eq!(proporcao(990., 1000.), (1000. - MIN_LARGURA) / 1000.);
        // área estreita demais ou números estranhos: metade
        assert_eq!(proporcao(100., 300.), 0.5);
        assert_eq!(proporcao(f32::NAN, 1000.), 0.5);
        assert_eq!(proporcao_valida(Some(0.3)), 0.3);
        assert_eq!(proporcao_valida(Some(0.95)), 0.5);
        assert_eq!(proporcao_valida(Some(f32::NAN)), 0.5);
        assert_eq!(proporcao_valida(None), 0.5);
    }

    #[test]
    fn ctrl_tab_da_a_volta_no_grupo() {
        let v = vec![A("a", 0), A("x", 1), A("b", 0), A("c", 0)];
        assert_eq!(vizinha_em_volta(&v, 0, true), Some(2));
        assert_eq!(vizinha_em_volta(&v, 3, true), Some(0));
        assert_eq!(vizinha_em_volta(&v, 0, false), Some(3));
        assert_eq!(vizinha_em_volta(&v, 2, false), Some(0));
        // sozinha no grupo: fica
        assert_eq!(vizinha_em_volta(&v, 1, true), None);
        assert_eq!(vizinha_em_volta(&v, 9, true), None);
    }

    #[test]
    fn aba_de_fora_entra_no_lugar_guardado() {
        let v = vec![A("a", 0), A("x", 1), A("b", 0), A("y", 1)];
        // antes da segunda do grupo 0 ("b", índice 2 na lista)
        assert_eq!(indice_para(&v, 0, 1), 2);
        assert_eq!(indice_para(&v, 0, 0), 0);
        // no fim do grupo 0: logo depois de "b"
        assert_eq!(indice_para(&v, 0, usize::MAX), 3);
        assert_eq!(indice_para(&v, 1, 1), 3);
        assert_eq!(indice_para(&v, 1, 5), 4);
        // grupo vazio: no fim
        assert_eq!(indice_para(&v, 2, 0), 4);
        assert_eq!(indice_para::<A>(&[], 0, 0), 0);
        // o alvo do soltar vira (grupo, ordem no grupo)
        assert_eq!(posicao_do_alvo(&v, Alvo { grupo: 0, antes: Some(2) }), (0, 1));
        assert_eq!(posicao_do_alvo(&v, Alvo { grupo: 1, antes: Some(1) }), (1, 0));
        assert_eq!(posicao_do_alvo(&v, Alvo { grupo: 1, antes: None }), (1, usize::MAX));
        // um grupo novo à direita
        assert_eq!(posicao_do_alvo(&v, Alvo { grupo: 2, antes: None }), (2, usize::MAX));
        // o grupo: o mesmo, um novo à direita (se cabe) ou o em foco
        assert_eq!(grupo_de_entrada(0, 1, 0), (0, false));
        assert_eq!(grupo_de_entrada(1, 1, 0), (1, true));
        assert_eq!(grupo_de_entrada(1, 2, 0), (1, false));
        assert_eq!(grupo_de_entrada(5, 2, 1), (1, false));
    }

    #[test]
    fn rola_ate_a_aba_ativa() {
        let v = vec![A("a", 0), A("x", 1), A("b", 0), A("y", 1), A("c", 0)];
        assert_eq!(posicao_no_grupo(&v, 0), Some(0));
        assert_eq!(posicao_no_grupo(&v, 2), Some(1));
        assert_eq!(posicao_no_grupo(&v, 4), Some(2));
        assert_eq!(posicao_no_grupo(&v, 3), Some(1));
        assert_eq!(posicao_no_grupo(&v, 9), None);
        // só quando a ativa muda
        assert!(rolar_ate(Some("arquivo:a"), None));
        assert!(rolar_ate(Some("arquivo:b"), Some("arquivo:a")));
        assert!(!rolar_ate(Some("arquivo:a"), Some("arquivo:a")));
        assert!(!rolar_ate(None, Some("arquivo:a")));
    }
}
