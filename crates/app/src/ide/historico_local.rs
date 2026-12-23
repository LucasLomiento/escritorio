//! O histórico local dos arquivos (a "Linha do tempo" do VS Code, `workbench.localHistory`): uma cópia de cada versão
//! salva na IDE e de cada mudança que chega pelo disco num arquivo aberto (um agente que editou, um `git checkout`),
//! na pasta de dados do app (`<dados>/historico-local/<hash da sala e do caminho>/`), fora do projeto. Dá para comparar
//! uma versão com o arquivo de agora e restaurá-la, mesmo sem commit.
//!
//! Como no VS Code: até [`MAX_ENTRADAS`] versões por arquivo (a mais velha sai), arquivos de até [`MAX_TAMANHO`], e
//! duas gravações da mesma origem com menos de [`JANELA_JUNTAR_MS`] entre elas viram uma (o salvar sozinho não enche
//! a lista). Uma versão igual à última não entra. Antes da primeira versão de um arquivo entra a que estava no disco
//! ("Antes"), para dar para voltar até ela.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A pasta, dentro da pasta de dados do app.
pub const PASTA: &str = "historico-local";
/// Versões guardadas por arquivo (o `workbench.localHistory.maxFileEntries` do VS Code).
pub const MAX_ENTRADAS: usize = 50;
/// Arquivos maiores que isto não entram (o `workbench.localHistory.maxFileSize`).
pub const MAX_TAMANHO: usize = 256 * 1024;
/// Gravações seguidas da mesma origem dentro disto viram uma (o `workbench.localHistory.mergeWindow`).
pub const JANELA_JUNTAR_MS: i64 = 10_000;

/// De onde veio a versão.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Origem {
    /// Como estava no disco antes da primeira versão guardada.
    Antes,
    /// Salva na IDE (Ctrl+S, o salvar sozinho, formatar ao salvar).
    Salvo,
    /// Mudou no disco com o arquivo aberto (um agente, o git, outro programa).
    Disco,
    /// Restaurada daqui.
    Restaurado,
}

impl Origem {
    pub fn nome(self) -> &'static str {
        match self {
            Origem::Antes => tr!("Antes"),
            Origem::Salvo => tr!("Salvo"),
            Origem::Disco => tr!("Mudou no disco"),
            Origem::Restaurado => tr!("Restaurado"),
        }
    }
}

/// Uma versão guardada.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entrada {
    /// Quando (ms; também o nome do arquivo da cópia).
    pub em: i64,
    pub origem: Origem,
    pub tamanho: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Indice {
    raiz: String,
    caminho: String,
    entradas: Vec<Entrada>,
}

/// O histórico local, numa pasta.
pub struct Historico {
    pasta: PathBuf,
}

impl Historico {
    /// O da pasta de dados do app. Nos testes, uma pasta em `target/teste` (salvar na IDE de teste guarda versões, e
    /// nada pode ir para a pasta de dados de verdade, mesmo sem o `XDG_DATA_HOME` dos testes).
    pub fn novo() -> Historico {
        if cfg!(test) {
            return Historico::em(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/teste").join(PASTA));
        }
        Historico::em(nucleo::Config::padrao().dados.join(PASTA))
    }

    pub fn em(pasta: PathBuf) -> Historico {
        Historico { pasta }
    }

    fn dir(&self, raiz: &str, caminho: &str) -> PathBuf {
        let nome = super::vista::nome_do_guardado(raiz, caminho);
        self.pasta.join(nome.trim_end_matches(".json"))
    }

    fn ler_indice(&self, raiz: &str, caminho: &str) -> Indice {
        std::fs::read(self.dir(raiz, caminho).join("indice.json")).ok().and_then(|b| serde_json::from_slice::<Indice>(&b).ok()).filter(|i| i.raiz == raiz && i.caminho == caminho).unwrap_or_default()
    }

    fn gravar_indice(&self, raiz: &str, caminho: &str, i: &Indice) -> bool {
        let dir = self.dir(raiz, caminho);
        let Ok(json) = serde_json::to_vec_pretty(i) else { return false };
        let tmp = dir.join("indice.json.tmp");
        std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, dir.join("indice.json")).is_ok()
    }

    /// As versões de um arquivo, da mais nova para a mais velha.
    pub fn listar(&self, raiz: &str, caminho: &str) -> Vec<Entrada> {
        let mut v = self.ler_indice(raiz, caminho).entradas;
        v.sort_by_key(|e| std::cmp::Reverse(e.em));
        v
    }

    /// O texto de uma versão.
    pub fn ler(&self, raiz: &str, caminho: &str, em: i64) -> Option<String> {
        std::fs::read_to_string(self.dir(raiz, caminho).join(format!("{em}.txt"))).ok()
    }

    /// Guarda uma versão (`antes`: o texto que estava no disco, guardado primeiro se o arquivo ainda não tem
    /// histórico). Devolve se guardou (igual à última, grande demais ou sem gravar: não).
    pub fn registrar(&self, raiz: &str, caminho: &str, texto: &str, origem: Origem, antes: Option<&str>, agora: i64) -> bool {
        if texto.len() > MAX_TAMANHO {
            return false;
        }
        let dir = self.dir(raiz, caminho);
        if std::fs::create_dir_all(&dir).is_err() {
            return false;
        }
        let mut i = self.ler_indice(raiz, caminho);
        i.raiz = raiz.to_string();
        i.caminho = caminho.to_string();
        i.entradas.sort_by_key(|e| e.em);
        // a primeira versão: antes dela, a que estava no disco
        if i.entradas.is_empty()
            && let Some(a) = antes.filter(|a| *a != texto && a.len() <= MAX_TAMANHO)
            && std::fs::write(dir.join(format!("{}.txt", agora - 1)), a).is_ok()
        {
            i.entradas.push(Entrada { em: agora - 1, origem: Origem::Antes, tamanho: a.len() });
        }
        if let Some(u) = i.entradas.last()
            && self.ler(raiz, caminho, u.em).as_deref() == Some(texto)
        {
            return false;
        }
        // a mesma origem há pouco: a nova toma o lugar da última (o "Antes" fica)
        if let Some(u) = i.entradas.last().cloned()
            && u.origem == origem
            && origem != Origem::Antes
            && agora - u.em < JANELA_JUNTAR_MS
        {
            let _ = std::fs::remove_file(dir.join(format!("{}.txt", u.em)));
            i.entradas.pop();
        }
        let mut em = agora;
        if i.entradas.last().is_some_and(|u| u.em >= em) {
            em = i.entradas.last().map(|u| u.em + 1).unwrap_or(em);
        }
        if std::fs::write(dir.join(format!("{em}.txt")), texto).is_err() {
            return false;
        }
        i.entradas.push(Entrada { em, origem, tamanho: texto.len() });
        while i.entradas.len() > MAX_ENTRADAS {
            let velha = i.entradas.remove(0);
            let _ = std::fs::remove_file(dir.join(format!("{}.txt", velha.em)));
        }
        self.gravar_indice(raiz, caminho, &i)
    }

    /// O arquivo mudou de nome ou de lugar: o histórico vai junto.
    pub fn mover(&self, raiz: &str, de: &str, para: &str) {
        let (a, b) = (self.dir(raiz, de), self.dir(raiz, para));
        if !a.is_dir() || b.exists() {
            return;
        }
        let mut i = self.ler_indice(raiz, de);
        if std::fs::rename(&a, &b).is_ok() {
            i.caminho = para.to_string();
            self.gravar_indice(raiz, para, &i);
        }
    }

    /// Apaga as versões de um arquivo.
    #[cfg(test)]
    pub fn apagar(&self, raiz: &str, caminho: &str) {
        let _ = std::fs::remove_dir_all(self.dir(raiz, caminho));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> Historico {
        let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("target").join("teste").join("historico-local").join(nome);
        let _ = std::fs::remove_dir_all(&d);
        Historico::em(d)
    }

    #[test]
    fn guarda_o_antes_junta_as_seguidas_e_ignora_as_iguais() {
        let h = pasta("basico");
        assert!(h.registrar("/sala", "a.txt", "v1", Origem::Salvo, Some("v0"), 100_000));
        let v = h.listar("/sala", "a.txt");
        assert_eq!(v.iter().map(|e| e.origem).collect::<Vec<_>>(), vec![Origem::Salvo, Origem::Antes]);
        assert_eq!(h.ler("/sala", "a.txt", v[1].em).as_deref(), Some("v0"));
        // igual à última: não entra
        assert!(!h.registrar("/sala", "a.txt", "v1", Origem::Salvo, None, 101_000));
        // a mesma origem em menos de 10 s: toma o lugar
        assert!(h.registrar("/sala", "a.txt", "v2", Origem::Salvo, None, 103_000));
        let v = h.listar("/sala", "a.txt");
        assert_eq!(v.len(), 2);
        assert_eq!(h.ler("/sala", "a.txt", v[0].em).as_deref(), Some("v2"));
        // outra origem, ou depois da janela: uma nova
        assert!(h.registrar("/sala", "a.txt", "v3", Origem::Disco, None, 104_000));
        assert!(h.registrar("/sala", "a.txt", "v4", Origem::Disco, None, 200_000));
        assert_eq!(h.listar("/sala", "a.txt").len(), 4);
        // outra sala, outro histórico
        assert!(h.listar("/outra", "a.txt").is_empty());
    }

    #[test]
    fn limite_de_versoes_e_de_tamanho_e_mover() {
        let h = pasta("limites");
        for k in 0..(MAX_ENTRADAS as i64 + 5) {
            assert!(h.registrar("/s", "b.rs", &format!("v{k}"), Origem::Salvo, None, k * 20_000));
        }
        let v = h.listar("/s", "b.rs");
        assert_eq!(v.len(), MAX_ENTRADAS);
        assert_eq!(h.ler("/s", "b.rs", v[0].em).as_deref(), Some(format!("v{}", MAX_ENTRADAS + 4).as_str()));
        assert!(!h.registrar("/s", "b.rs", &"x".repeat(MAX_TAMANHO + 1), Origem::Salvo, None, 9_999_999));
        h.mover("/s", "b.rs", "src/b.rs");
        assert!(h.listar("/s", "b.rs").is_empty());
        assert_eq!(h.listar("/s", "src/b.rs").len(), MAX_ENTRADAS);
        h.apagar("/s", "src/b.rs");
        assert!(h.listar("/s", "src/b.rs").is_empty());
    }
}
