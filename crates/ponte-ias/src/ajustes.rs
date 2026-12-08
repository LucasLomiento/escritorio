//! As IAs, o modo de cada uma e os ajustes que o app passa ao servidor (pela variável [`crate::VAR_AJUSTES`]).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// As outras IAs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ia {
    /// O ChatGPT, pelo Codex CLI (`codex exec`).
    Chatgpt,
    /// O Gemini, pelo Gemini CLI (`gemini -p`).
    Gemini,
}

impl Ia {
    pub const TODAS: [Ia; 2] = [Ia::Chatgpt, Ia::Gemini];

    /// A chave nos arquivos (`chatgpt`, `gemini`).
    pub fn chave(self) -> &'static str {
        match self {
            Ia::Chatgpt => "chatgpt",
            Ia::Gemini => "gemini",
        }
    }

    /// O nome que aparece (marca: igual nos dois idiomas).
    pub fn nome(self) -> &'static str {
        match self {
            Ia::Chatgpt => "ChatGPT",
            Ia::Gemini => "Gemini",
        }
    }

    /// O programa procurado no PATH.
    pub fn programa(self) -> &'static str {
        match self {
            Ia::Chatgpt => "codex",
            Ia::Gemini => "gemini",
        }
    }

    /// O nome do programa (marca).
    pub fn nome_do_cli(self) -> &'static str {
        match self {
            Ia::Chatgpt => "Codex CLI",
            Ia::Gemini => "Gemini CLI",
        }
    }

    /// O comando que faz o login (rodado pela pessoa, no terminal).
    pub fn comando_de_login(self) -> &'static str {
        match self {
            Ia::Chatgpt => "codex login",
            Ia::Gemini => "gemini",
        }
    }

    /// A ferramenta no servidor MCP.
    pub fn ferramenta(self) -> &'static str {
        match self {
            Ia::Chatgpt => "pedir_ao_chatgpt",
            Ia::Gemini => "pedir_ao_gemini",
        }
    }

    /// O nome completo da ferramenta como o Claude Code a mostra (`mcp__bullpen__pedir_ao_gemini`).
    pub fn ferramenta_mcp(self) -> String {
        format!("mcp__{}__{}", crate::SERVIDOR, self.ferramenta())
    }

    /// A IA de uma ferramenta do servidor.
    pub fn da_ferramenta(nome: &str) -> Option<Ia> {
        Ia::TODAS.into_iter().find(|ia| ia.ferramenta() == nome)
    }

    /// A página oficial de instalação (aberta no navegador só quando a pessoa clica).
    pub fn pagina_de_instalacao(self) -> &'static str {
        match self {
            Ia::Chatgpt => "https://developers.openai.com/codex/cli",
            Ia::Gemini => "https://github.com/google-gemini/gemini-cli",
        }
    }
}

/// Quando o Claude pode chamar a IA.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modo {
    /// A ferramenta nem é registrada.
    #[default]
    Desligado,
    /// Só quando a pessoa pede explicitamente (o guia e a descrição da ferramenta dizem isso ao Claude).
    Pedir,
    /// Quando o Claude achar que ajuda (o guia diz para quê serve cada uma).
    Auto,
}

impl Modo {
    pub const TODOS: [Modo; 3] = [Modo::Desligado, Modo::Pedir, Modo::Auto];

    pub fn chave(self) -> &'static str {
        match self {
            Modo::Desligado => "desligado",
            Modo::Pedir => "pedir",
            Modo::Auto => "auto",
        }
    }

    /// O modo de uma chave (o que não for conhecido: desligado).
    pub fn da_chave(k: &str) -> Modo {
        Modo::TODOS.into_iter().find(|m| m.chave() == k).unwrap_or_default()
    }

    pub fn ligado(self) -> bool {
        self != Modo::Desligado
    }
}

/// O limite de chamadas por dia de cada IA, por padrão.
pub const LIMITE_PADRAO: u32 = 20;

/// O tempo máximo de uma chamada, por padrão (10 minutos).
pub const TEMPO_MAXIMO_S: u64 = 600;

/// Os ajustes de uma IA.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AjustesIa {
    pub modo: Modo,
    /// Chamadas por dia (0 = sem limite).
    pub limite_diario: u32,
    /// O programa achado pelo app (o servidor procura de novo no PATH dele se este não existir mais).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub programa: Option<PathBuf>,
}

/// O que o app passa ao servidor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ajustes {
    /// A pasta de dados das outras IAs (`<dados>/outras-ias`): a contagem do dia e o registro.
    pub dados: PathBuf,
    /// O idioma das mensagens (a preferência do app: "auto", "pt" ou "en").
    pub idioma: String,
    pub chatgpt: AjustesIa,
    pub gemini: AjustesIa,
    /// O tempo máximo de uma chamada, em segundos (0 = o padrão, 10 minutos).
    #[serde(skip_serializing_if = "eh_zero")]
    pub tempo_maximo_s: u64,
}

fn eh_zero(n: &u64) -> bool {
    *n == 0
}

impl Ajustes {
    pub fn da(&self, ia: Ia) -> &AjustesIa {
        match ia {
            Ia::Chatgpt => &self.chatgpt,
            Ia::Gemini => &self.gemini,
        }
    }

    pub fn da_mut(&mut self, ia: Ia) -> &mut AjustesIa {
        match ia {
            Ia::Chatgpt => &mut self.chatgpt,
            Ia::Gemini => &mut self.gemini,
        }
    }

    pub fn tempo_maximo(&self) -> Duration {
        Duration::from_secs(if self.tempo_maximo_s == 0 { TEMPO_MAXIMO_S } else { self.tempo_maximo_s })
    }

    /// Os ajustes da variável [`crate::VAR_AJUSTES`] (sem ela, ou ilegível: `None`).
    pub fn do_ambiente() -> Option<Ajustes> {
        std::env::var(crate::VAR_AJUSTES).ok().and_then(|t| serde_json::from_str(&t).ok())
    }

    /// O programa de uma IA ligada: o que o app achou, se ainda existe; senão o do PATH. Desligada ou sem programa: `None`.
    pub fn programa(&self, ia: Ia, path: Option<&OsStr>) -> Option<PathBuf> {
        let a = self.da(ia);
        if !a.modo.ligado() {
            return None;
        }
        a.programa.clone().filter(|p| p.is_file()).or_else(|| procurar(ia.programa(), path))
    }
}

/// Os nomes que valem para um programa numa pasta do PATH. No Windows, o `.exe` e os do npm (`.cmd`, o `.bat` de
/// instaladores antigos e o `.ps1`); o arquivo sem extensão que o npm também deixa é o do Git Bash e fica de fora.
fn nomes(programa: &str) -> Vec<String> {
    if cfg!(windows) { [".exe", ".cmd", ".bat", ".ps1"].iter().map(|e| format!("{programa}{e}")).collect() } else { vec![programa.to_string()] }
}

/// Procura o programa nas pastas do PATH, na ordem delas.
pub fn procurar(programa: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    let path = path?;
    std::env::split_paths(path).filter(|d| !d.as_os_str().is_empty()).find_map(|d| nomes(programa).into_iter().map(|n| d.join(n)).find(|f| executavel(f)))
}

#[cfg(unix)]
fn executavel(f: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    f.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executavel(f: &Path) -> bool {
    f.is_file()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_chaves_e_ferramentas() {
        assert_eq!(Ia::Gemini.ferramenta_mcp(), "mcp__bullpen__pedir_ao_gemini");
        assert_eq!(Ia::da_ferramenta("pedir_ao_chatgpt"), Some(Ia::Chatgpt));
        assert_eq!(Ia::da_ferramenta("outra"), None);
        for m in Modo::TODOS {
            assert_eq!(Modo::da_chave(m.chave()), m);
        }
        assert_eq!(Modo::da_chave("bobagem"), Modo::Desligado);
        assert_eq!(serde_json::to_value(Modo::Pedir).unwrap(), "pedir");
    }

    #[test]
    fn ajustes_de_ida_e_volta_e_tempo_padrao() {
        let mut a = Ajustes { dados: PathBuf::from("/d"), idioma: "en".into(), ..Default::default() };
        a.gemini = AjustesIa { modo: Modo::Auto, limite_diario: 5, programa: Some(PathBuf::from("/bin/gemini")) };
        let t = serde_json::to_string(&a).unwrap();
        assert!(!t.contains("tempoMaximoS"));
        assert_eq!(serde_json::from_str::<Ajustes>(&t).unwrap(), a);
        assert_eq!(a.tempo_maximo(), Duration::from_secs(600));
        // o que faltar fica no padrão
        let parcial: Ajustes = serde_json::from_str(r#"{"gemini": {"modo": "pedir"}}"#).unwrap();
        assert_eq!(parcial.gemini.modo, Modo::Pedir);
        assert_eq!(parcial.chatgpt.modo, Modo::Desligado);
    }

    #[test]
    fn procura_no_path_na_ordem_e_ignora_o_que_nao_presta() {
        let raiz = tempfile::tempdir().unwrap();
        let (a, b) = (raiz.path().join("a"), raiz.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let nome = if cfg!(windows) { "gemini.cmd" } else { "gemini" };
        let f = b.join(nome);
        std::fs::write(&f, "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // no Windows, o arquivo sem extensão (o do Git Bash) não vale
        if cfg!(windows) {
            std::fs::write(a.join("gemini"), "x").unwrap();
        }
        let path = std::env::join_paths([a.clone(), b.clone()]).unwrap();
        assert_eq!(procurar("gemini", Some(&path)), Some(f.clone()));
        assert_eq!(procurar("codex", Some(&path)), None);
        assert_eq!(procurar("gemini", None), None);
        if cfg!(windows) {
            // o .exe ganha do .cmd na mesma pasta; o .ps1 sozinho também vale
            std::fs::write(b.join("gemini.exe"), "x").unwrap();
            assert_eq!(procurar("gemini", Some(&path)), Some(b.join("gemini.exe")));
            std::fs::write(a.join("codex.ps1"), "x").unwrap();
            assert_eq!(procurar("codex", Some(&path)), Some(a.join("codex.ps1")));
        }
        // desligada: nada, mesmo instalada; o programa que o app achou e sumiu: o do PATH
        let mut aj = Ajustes::default();
        assert_eq!(aj.programa(Ia::Gemini, Some(&path)), None);
        aj.gemini = AjustesIa { modo: Modo::Pedir, limite_diario: 0, programa: Some(raiz.path().join("sumiu")) };
        assert!(aj.programa(Ia::Gemini, Some(&path)).is_some());
    }
}
