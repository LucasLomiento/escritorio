//! O clique numa edição da conversa abre o diff do arquivo na IDE da sala onde ele fica (`links_ui::AbrirDiffNaIde`);
//! sem mudança no git, o arquivo na linha. Fora de todas as salas, abre como os outros caminhos clicados.

use super::Principal;
use gpui::Context;
use std::path::Path;

/// O caminho de `abs` relativo à sala mais funda que o contém, com a sala.
pub fn sala_e_relativo<'a>(abs: &Path, salas: &'a [nucleo::tipos::RoomInfo]) -> Option<(&'a nucleo::tipos::RoomInfo, String)> {
    let sala = salas.iter().filter(|r| !r.path.is_empty() && abs.starts_with(&r.path)).max_by_key(|r| r.path.len())?;
    let rel = abs.strip_prefix(&sala.path).ok()?.to_string_lossy().replace('\\', "/");
    Some((sala, rel))
}

impl Principal {
    pub(super) fn abrir_diff_na_ide(&mut self, abs: &Path, pos: Option<(u32, u32)>, cx: &mut Context<Self>) -> bool {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some((sala, rel)) = sala_e_relativo(abs, &snap.rooms).map(|(s, r)| (s.clone(), r)) else { return self.abrir_na_ide(abs, pos, cx) };
        self.garantir_ide(&sala, &snap, cx);
        if let Some((_, ide)) = &self.ide {
            ide.update(cx, |i, cx| i.abrir_diff_ou_caminho(&rel, pos, cx));
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn sala(id: &str, path: &str) -> nucleo::tipos::RoomInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "name": id, "path": path })).unwrap()
    }

    #[test]
    fn a_sala_mais_funda_e_o_caminho_dentro_dela() {
        let base = std::env::temp_dir();
        let projeto = base.join("projeto");
        let sub = projeto.join("sub");
        let salas = vec![sala("a", &projeto.to_string_lossy()), sala("b", &sub.to_string_lossy()), sala("c", "")];
        let (s, rel) = sala_e_relativo(&sub.join("src").join("a.rs"), &salas).unwrap();
        assert_eq!((s.id.as_str(), rel.as_str()), ("b", "src/a.rs"));
        let (s, rel) = sala_e_relativo(&projeto.join("b.rs"), &salas).unwrap();
        assert_eq!((s.id.as_str(), rel.as_str()), ("a", "b.rs"));
        assert!(sala_e_relativo(&base.join("outro").join("c.rs"), &salas).is_none());
    }
}
