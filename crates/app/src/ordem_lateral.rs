//! A ordem que a pessoa deu na barra lateral arrastando: a dos projetos (as salas, os subprojetos e os projetos vazios)
//! e a das conversas de cada projeto. Cada lista guarda ids; a ordem vale entre os do mesmo nível (os irmãos), e os
//! que não estão na lista (novos) ficam depois, na ordem de sempre. Guardada no `interface.json` (`ordemLateral`,
//! `ordemAgentes`).

use crate::modelo::{No, SalaArvore};
use crate::vazios::ItemLateral;

/// Quantos ids cada lista guarda no máximo (os mais antigos saem).
pub const MAX_IDS: usize = 2_000;

/// Põe `v` na ordem da lista: os que estão nela primeiro, na posição dela; os outros depois, na ordem em que vieram.
pub fn ordenar<T>(v: &mut [T], ordem: &[String], id: impl Fn(&T) -> &str) {
    if ordem.is_empty() {
        return;
    }
    v.sort_by_key(|x| ordem.iter().position(|o| o == id(x)).unwrap_or(usize::MAX));
}

/// Leva `arrastado` para junto de `alvo` entre os `irmaos` (na ordem que aparece): descendo, fica depois do alvo;
/// subindo, antes. A lista guarda a nova ordem dos irmãos (no fim, sem os outros níveis mudarem). Sem os dois entre os
/// irmãos, ou o mesmo: nada muda (`false`).
pub fn reordenar(ordem: &mut Vec<String>, irmaos: &[String], arrastado: &str, alvo: &str) -> bool {
    let (Some(de), Some(para)) = (irmaos.iter().position(|i| i == arrastado), irmaos.iter().position(|i| i == alvo)) else { return false };
    if de == para {
        return false;
    }
    let mut nova: Vec<String> = irmaos.iter().filter(|i| *i != arrastado).cloned().collect();
    let i = nova.iter().position(|x| x == alvo).unwrap_or(0);
    nova.insert(if de < para { i + 1 } else { i }, arrastado.to_string());
    ordem.retain(|o| !irmaos.contains(o));
    ordem.extend(nova);
    if ordem.len() > MAX_IDS {
        let sobra = ordem.len() - MAX_IDS;
        ordem.drain(..sobra);
    }
    true
}

/// O id de um item do primeiro nível (uma sala ou um projeto vazio).
pub fn id_do_item(i: &ItemLateral) -> &str {
    match i {
        ItemLateral::Sala(s) => &s.grupo.sala.id,
        ItemLateral::Vazio(v) => &v.id,
    }
}

/// Aplica as duas ordens na árvore da barra lateral: o primeiro nível, os subprojetos e os de dentro dos projetos
/// vazios, e as conversas de cada sala.
pub fn aplicar(itens: &mut [ItemLateral], salas: &[String], agentes: &[String]) {
    ordenar(itens, salas, id_do_item);
    for i in itens.iter_mut() {
        match i {
            ItemLateral::Sala(s) => aplicar_na_sala(s, salas, agentes),
            ItemLateral::Vazio(v) => {
                ordenar(&mut v.filhos, salas, |s: &SalaArvore| &s.grupo.sala.id);
                for s in &mut v.filhos {
                    aplicar_na_sala(s, salas, agentes);
                }
            }
        }
    }
}

fn aplicar_na_sala(s: &mut SalaArvore, salas: &[String], agentes: &[String]) {
    ordenar(&mut s.grupo.nos, agentes, |n: &No| &n.agente.id);
    ordenar(&mut s.filhos, salas, |f: &SalaArvore| &f.grupo.sala.id);
    for f in &mut s.filhos {
        aplicar_na_sala(f, salas, agentes);
    }
}

/// Os irmãos de um projeto na barra lateral (os ids do mesmo nível, na ordem que aparece), e quem é a mãe: `""` no
/// primeiro nível, senão o id da sala ou do projeto vazio de cima.
pub fn irmaos_de(itens: &[ItemLateral], id: &str) -> Option<(String, Vec<String>)> {
    let topo: Vec<String> = itens.iter().map(|i| id_do_item(i).to_string()).collect();
    if topo.iter().any(|i| i == id) {
        return Some((String::new(), topo));
    }
    fn nas_salas(mae: &str, salas: &[SalaArvore], id: &str) -> Option<(String, Vec<String>)> {
        if salas.iter().any(|s| s.grupo.sala.id == id) {
            return Some((mae.to_string(), salas.iter().map(|s| s.grupo.sala.id.clone()).collect()));
        }
        salas.iter().find_map(|s| nas_salas(&s.grupo.sala.id, &s.filhos, id))
    }
    itens.iter().find_map(|i| match i {
        ItemLateral::Sala(s) => nas_salas(&s.grupo.sala.id, &s.filhos, id),
        ItemLateral::Vazio(v) => nas_salas(&v.id, &v.filhos, id),
    })
}

/// As conversas (do primeiro nível, sem os subagentes) de uma sala, na ordem que aparecem.
pub fn agentes_da_sala(itens: &[ItemLateral], sala: &str) -> Option<Vec<String>> {
    fn nas_salas(salas: &[SalaArvore], sala: &str) -> Option<Vec<String>> {
        salas.iter().find_map(|s| if s.grupo.sala.id == sala { Some(s.grupo.nos.iter().map(|n| n.agente.id.clone()).collect()) } else { nas_salas(&s.filhos, sala) })
    }
    itens.iter().find_map(|i| match i {
        ItemLateral::Sala(s) => nas_salas(std::slice::from_ref(s), sala),
        ItemLateral::Vazio(v) => nas_salas(&v.filhos, sala),
    })
}

/// Para cada projeto da árvore, a mãe dele (`""` no primeiro nível): quem pode trocar de lugar com quem.
pub fn maes(itens: &[ItemLateral]) -> std::collections::HashMap<String, String> {
    fn nas_salas(mae: &str, salas: &[SalaArvore], m: &mut std::collections::HashMap<String, String>) {
        for s in salas {
            m.insert(s.grupo.sala.id.clone(), mae.to_string());
            nas_salas(&s.grupo.sala.id, &s.filhos, m);
        }
    }
    let mut m = std::collections::HashMap::new();
    for i in itens {
        m.insert(id_do_item(i).to_string(), String::new());
        match i {
            ItemLateral::Sala(s) => nas_salas(&s.grupo.sala.id, &s.filhos, &mut m),
            ItemLateral::Vazio(v) => nas_salas(&v.id, &v.filhos, &mut m),
        }
    }
    m
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn ordena_pela_lista_e_os_novos_ficam_depois() {
        let mut v = vec!["a", "b", "c", "d"];
        ordenar(&mut v, &ids(&["c", "a"]), |x| x);
        assert_eq!(v, ["c", "a", "b", "d"]);
        let mut w = vec!["a", "b"];
        ordenar(&mut w, &[], |x| x);
        assert_eq!(w, ["a", "b"]);
    }

    #[test]
    fn descendo_fica_depois_e_subindo_fica_antes() {
        let irmaos = ids(&["a", "b", "c", "d"]);
        let mut ordem = ids(&["x", "b"]);
        assert!(reordenar(&mut ordem, &irmaos, "a", "c"));
        assert_eq!(ordem, ids(&["x", "b", "c", "a", "d"]));
        let mut ordem = Vec::new();
        assert!(reordenar(&mut ordem, &irmaos, "d", "b"));
        assert_eq!(ordem, ids(&["a", "d", "b", "c"]));
        // o mesmo, ou de fora dos irmãos: nada
        assert!(!reordenar(&mut ordem, &irmaos, "b", "b"));
        assert!(!reordenar(&mut ordem, &irmaos, "z", "b"));
        // a ordem nova vale: aplicada aos irmãos na ordem de antes, dá a nova
        let mut v = irmaos.clone();
        ordenar(&mut v, &ordem, |x: &String| x);
        assert_eq!(v, ids(&["a", "d", "b", "c"]));
    }

    #[test]
    fn a_lista_nao_cresce_sem_fim() {
        let mut ordem: Vec<String> = (0..MAX_IDS).map(|i| format!("velho{i}")).collect();
        assert!(reordenar(&mut ordem, &ids(&["a", "b"]), "a", "b"));
        assert_eq!(ordem.len(), MAX_IDS);
        assert_eq!(&ordem[MAX_IDS - 2..], ids(&["b", "a"]).as_slice());
    }
}
