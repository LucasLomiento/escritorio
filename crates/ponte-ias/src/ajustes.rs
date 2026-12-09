//! As IAs, o modo de cada uma e os ajustes que o app passa ao servidor (pela variável [`crate::VAR_AJUSTES`]).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// As outras IAs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ia {
    /// O ChatGPT, pelo Codex CLI (`codex exec`).
    Chatgpt,
    /// O Gemini, pelo Antigravity CLI (`agy -p`) ou, sem ele, pelo Gemini CLI (`gemini -p`).
    Gemini,
    /// O Nemotron da NVIDIA, pelo Codex CLI (`codex exec`) apontado para a API da NVIDIA (ver [`PROVEDOR_NVIDIA`]),
    /// com a chave da pessoa na variável [`VAR_CHAVE_NVIDIA`] (o Codex lê; o app só confere se ela existe).
    Nemotron,
}

impl Ia {
    pub const TODAS: [Ia; 3] = [Ia::Chatgpt, Ia::Gemini, Ia::Nemotron];

    /// A chave nos arquivos (`chatgpt`, `gemini`, `nemotron`).
    pub fn chave(self) -> &'static str {
        match self {
            Ia::Chatgpt => "chatgpt",
            Ia::Gemini => "gemini",
            Ia::Nemotron => "nemotron",
        }
    }

    /// O nome que aparece (marca: igual nos dois idiomas).
    pub fn nome(self) -> &'static str {
        match self {
            Ia::Chatgpt => "ChatGPT",
            Ia::Gemini => "Gemini",
            Ia::Nemotron => "Nemotron",
        }
    }

    /// Os programas que atendem a IA, na ordem de preferência: o ChatGPT pelo Codex CLI; o Gemini pelo Antigravity CLI
    /// (o `agy`, o que vale com a conta pessoal do Google desde que o Gemini CLI deixou de aceitá-la) e, sem ele, pelo
    /// Gemini CLI (que ainda serve a quem usa uma chave da API); o Nemotron também pelo Codex CLI, com a API da NVIDIA.
    pub fn clis(self) -> &'static [Cli] {
        match self {
            Ia::Chatgpt | Ia::Nemotron => &[Cli::Codex],
            Ia::Gemini => &[Cli::Antigravity, Cli::GeminiCli],
        }
    }

    /// A ferramenta no servidor MCP.
    pub fn ferramenta(self) -> &'static str {
        match self {
            Ia::Chatgpt => "pedir_ao_chatgpt",
            Ia::Gemini => "pedir_ao_gemini",
            Ia::Nemotron => "pedir_ao_nemotron",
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
        self.clis()[0].pagina_de_instalacao()
    }

    /// Além do programa, a IA precisa de uma chave numa variável de ambiente? (O Nemotron: a [`VAR_CHAVE_NVIDIA`].)
    pub fn variavel_da_chave(self) -> Option<&'static str> {
        match self {
            Ia::Nemotron => Some(VAR_CHAVE_NVIDIA),
            Ia::Chatgpt | Ia::Gemini => None,
        }
    }
}

/// A variável de ambiente com a chave da API da NVIDIA. Quem lê o valor é o Codex (o `env_key` do provedor); o app e o
/// servidor só conferem se ela existe e não está vazia, sem guardar, anotar nem mostrar o valor.
pub const VAR_CHAVE_NVIDIA: &str = "NVIDIA_API_KEY";

/// A página onde a pessoa cria a chave da API da NVIDIA (aberta no navegador só quando ela clica).
pub const PAGINA_DA_NVIDIA: &str = "https://build.nvidia.com/";

/// A variável da chave da NVIDIA existe e não está vazia, neste processo? (O valor não sai daqui.)
pub fn tem_chave_nvidia() -> bool {
    std::env::var_os(VAR_CHAVE_NVIDIA).is_some_and(|v| !v.is_empty())
}

/// O modelo do Nemotron por padrão: o Nemotron 3.5 Super VL (120B, 12B ativos; texto, imagem e vídeo; chamada de
/// ferramentas), o Super mais novo entre os "Free Inference Endpoints" de build.nvidia.com (dezembro de 2026). O id é o
/// da página dele (build.nvidia.com/nvidia/nemotron-3.5-super-vl-120b-a12b), que usa o mesmo `org/nome` da API; os
/// exemplos de lá deixam o `model` em branco, então o id não foi conferido numa chamada de verdade.
pub const MODELO_NEMOTRON_PADRAO: &str = "nvidia/nemotron-3.5-super-vl-120b-a12b";

/// Os modelos Nemotron que as Configurações oferecem (o id e o nome que aparece; marcas, iguais nos dois idiomas): os da
/// lista de inferência grátis de build.nvidia.com em dezembro de 2026. Qualquer outro que a API sirva vai no campo
/// "Outro" (outro modelo da NVIDIA pelo Responses API; os de parceiros, como o Kimi, só existem pelo Chat Completions).
pub const MODELOS_NEMOTRON: [(&str, &str); 4] = [
    (MODELO_NEMOTRON_PADRAO, "Nemotron 3.5 Super VL"),
    ("nvidia/nemotron-3.5-lightning-30b-a3b", "Nemotron 3.5 Lightning"),
    ("nvidia/nemotron-3-ultra-550b-a55b", "Nemotron 3 Ultra"),
    // imagem, áudio e vídeo no modelo (pelo Codex, só as imagens anexadas passam); conferido pelo Responses API
    ("nvidia/nemotron-3-nano-omni-30b-a3b-reasoning", "Nemotron 3 Nano Omni"),
];

/// O provedor da NVIDIA para o Codex CLI, passado em cada chamada com `-c chave=valor` (só desta chamada: nada vai para
/// o `~/.codex/config.toml`). O valor é TOML, ou o texto como está quando não é TOML válido: estes vão sem aspas (ver
/// `executor::config_do_codex`).
///
/// Conferido na documentação (dezembro de 2026): o Codex 0.174 aceita `-c` com caminho pontuado e valor em TOML
/// (`codex exec --help`); os campos `name`, `base_url`, `env_key` e `wire_api` de `model_providers.<id>` e que só
/// `"responses"` vale no `wire_api` (o `"chat"` saiu; learn.chatgpt.com/docs/config-file/config-reference); `nvidia`
/// não é um id reservado (só `openai`, `ollama` e `lmstudio`); `web_search = "disabled"` tira a busca na web (o padrão
/// é `"cached"`, uma ferramenta que a API da NVIDIA não tem). A URL `https://integrate.api.nvidia.com/v1` é a dos
/// exemplos de build.nvidia.com, que usam o Chat Completions; a documentação da NVIDIA só mostra o Codex com um NIM
/// local. Conferido rodando de verdade (com a chave da pessoa, fora dos testes): o Codex 0.174 com estas opções, o
/// `nvidia/nemotron-3.5-super-vl-120b-a12b`, `--sandbox read-only` e o pedido pela entrada leu um arquivo e respondeu
/// (saída 0, a resposta no `--output-last-message`); no stderr, só o aviso de que não há metadados do modelo.
pub const PROVEDOR_NVIDIA: [(&str, &str); 6] = [
    ("model_provider", "nvidia"),
    ("model_providers.nvidia.name", "NVIDIA"),
    ("model_providers.nvidia.base_url", "https://integrate.api.nvidia.com/v1"),
    ("model_providers.nvidia.env_key", VAR_CHAVE_NVIDIA),
    ("model_providers.nvidia.wire_api", "responses"),
    ("web_search", "disabled"),
];

/// Um id de modelo que pode ir na linha de comando (letras, números e `.`, `_`, `-`, `/`, `:`): o `.cmd` do npm passa
/// pelo cmd.exe, então nada de aspas, espaços ou `%`.
pub fn modelo_valido(m: &str) -> bool {
    !m.is_empty() && m.len() <= 200 && m.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':'))
}

/// O programa (de linha de comando) que atende uma IA.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cli {
    /// O Codex CLI (`codex exec`), do ChatGPT.
    Codex,
    /// O Antigravity CLI (`agy -p`), do Gemini: entra com a conta do Google (rodando `agy` uma vez no terminal).
    Antigravity,
    /// O Gemini CLI (`gemini -p`): desde junho de 2026 não aceita mais a conta pessoal do Google, só a chave da API
    /// (ou o Code Assist Standard/Enterprise).
    GeminiCli,
}

impl Cli {
    /// O nome do programa (o procurado no PATH).
    pub fn programa(self) -> &'static str {
        match self {
            Cli::Codex => "codex",
            Cli::Antigravity => "agy",
            Cli::GeminiCli => "gemini",
        }
    }

    /// O nome que aparece (marca).
    pub fn nome(self) -> &'static str {
        match self {
            Cli::Codex => "Codex CLI",
            Cli::Antigravity => "Antigravity CLI",
            Cli::GeminiCli => "Gemini CLI",
        }
    }

    /// O comando que faz o login (rodado pela pessoa, no terminal).
    pub fn comando_de_login(self) -> &'static str {
        match self {
            Cli::Codex => "codex login",
            Cli::Antigravity => "agy",
            Cli::GeminiCli => "gemini",
        }
    }

    /// A página oficial de instalação.
    pub fn pagina_de_instalacao(self) -> &'static str {
        match self {
            Cli::Codex => "https://developers.openai.com/codex/cli",
            Cli::Antigravity => "https://antigravity.google/docs/install/",
            Cli::GeminiCli => "https://github.com/google-gemini/gemini-cli",
        }
    }

    /// O programa de um caminho achado para a IA (pelo nome do arquivo: `agy` é o Antigravity; no Gemini, o resto é o
    /// Gemini CLI, como era antes do `agy`).
    pub fn do_caminho(ia: Ia, programa: &Path) -> Cli {
        match ia {
            Ia::Chatgpt | Ia::Nemotron => Cli::Codex,
            Ia::Gemini => {
                let nome = programa.file_stem().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                if nome == Cli::Antigravity.programa() { Cli::Antigravity } else { Cli::GeminiCli }
            }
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
    pub nemotron: AjustesIa,
    /// O modelo do Nemotron na API da NVIDIA (vazio = [`MODELO_NEMOTRON_PADRAO`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub modelo_nemotron: String,
    /// O tempo máximo de uma chamada, em segundos (0 = o padrão, 10 minutos).
    #[serde(skip_serializing_if = "eh_zero")]
    pub tempo_maximo_s: u64,
    /// As ferramentas de imagem locais (`pixelizar_imagem` e `comparar_imagens`, ver [`crate::imagens`]): sem IA
    /// nenhuma, só neste computador. Sem o campo (um app de antes delas), desligadas; o app manda o que está nas
    /// Configurações (ligadas por padrão).
    pub ferramentas_de_imagem: bool,
    /// Os planos da pessoa (Configurações > Outras IAs > Seus planos): pesam na tabela de quem faz o quê, no guia e na
    /// descrição das ferramentas (ver [`crate::roteamento`]).
    pub planos: crate::roteamento::Planos,
    /// As escolhas da pessoa na tabela de quem faz o quê (só as trocadas; o resto segue a recomendada).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub escolhas: crate::roteamento::Escolhas,
}

fn eh_zero(n: &u64) -> bool {
    *n == 0
}

impl Ajustes {
    pub fn da(&self, ia: Ia) -> &AjustesIa {
        match ia {
            Ia::Chatgpt => &self.chatgpt,
            Ia::Gemini => &self.gemini,
            Ia::Nemotron => &self.nemotron,
        }
    }

    pub fn da_mut(&mut self, ia: Ia) -> &mut AjustesIa {
        match ia {
            Ia::Chatgpt => &mut self.chatgpt,
            Ia::Gemini => &mut self.gemini,
            Ia::Nemotron => &mut self.nemotron,
        }
    }

    /// O modelo do Nemotron (o escolhido, ou o padrão).
    pub fn modelo_nemotron(&self) -> &str {
        let m = self.modelo_nemotron.trim();
        if m.is_empty() { MODELO_NEMOTRON_PADRAO } else { m }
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
        a.programa.clone().filter(|p| p.is_file()).or_else(|| achar(ia, path))
    }

    /// O programa de uma IA ligada que está pronta para rodar: o [`Ajustes::programa`] e, se a IA precisa de uma chave
    /// numa variável de ambiente (o Nemotron), `tem_chave` (ver [`tem_chave_nvidia`]; os testes passam o que querem).
    pub fn pronta(&self, ia: Ia, path: Option<&OsStr>, tem_chave: bool) -> Option<PathBuf> {
        if ia.variavel_da_chave().is_some() && !tem_chave {
            return None;
        }
        self.programa(ia, path)
    }
}

/// O programa de uma IA nas pastas do `path`: o primeiro dos [`Ia::clis`] achado (o `agy` em qualquer pasta ganha do
/// `gemini`). Quem chama junta ao PATH as [`pastas_padrao`] (ver [`path_com_padrao`]).
pub fn achar(ia: Ia, path: Option<&OsStr>) -> Option<PathBuf> {
    ia.clis().iter().find_map(|c| procurar(c.programa(), path))
}

/// As pastas onde os instaladores oficiais deixam os programas e que podem não estar no PATH: a do `agy` (no Windows,
/// `%LOCALAPPDATA%gyin`; nos outros, `~/.local/bin`).
pub fn pastas_padrao() -> Vec<PathBuf> {
    pastas_padrao_com(&|k| std::env::var_os(k))
}

/// As [`pastas_padrao`] com as variáveis de `var` (testes: uma pasta de mentira no lugar do `LOCALAPPDATA`/`HOME`).
pub fn pastas_padrao_com(var: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    if cfg!(windows) {
        var("LOCALAPPDATA").filter(|v| !v.is_empty()).map(|l| PathBuf::from(l).join("agy").join("bin")).into_iter().collect()
    } else {
        var("HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join(".local").join("bin")).into_iter().collect()
    }
}

/// O `path` com as `extras` no fim (as que ele ainda não tem).
pub fn path_com(path: Option<&OsStr>, extras: impl IntoIterator<Item = PathBuf>) -> Option<OsString> {
    let mut pastas: Vec<PathBuf> = path.map(|p| std::env::split_paths(p).collect()).unwrap_or_default();
    for e in extras {
        if !pastas.contains(&e) {
            pastas.push(e);
        }
    }
    std::env::join_paths(pastas).ok()
}

/// O `path` com as [`pastas_padrao`] no fim.
pub fn path_com_padrao(path: Option<&OsStr>) -> Option<OsString> {
    path_com(path, pastas_padrao())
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
        assert_eq!(Ia::da_ferramenta("pedir_ao_nemotron"), Some(Ia::Nemotron));
        assert_eq!((Ia::Nemotron.chave(), Ia::Nemotron.nome()), ("nemotron", "Nemotron"));
        assert_eq!(serde_json::to_value(Ia::Nemotron).unwrap(), "nemotron");
        for m in Modo::TODOS {
            assert_eq!(Modo::da_chave(m.chave()), m);
        }
        assert_eq!(Modo::da_chave("bobagem"), Modo::Desligado);
        assert_eq!(serde_json::to_value(Modo::Pedir).unwrap(), "pedir");
    }

    #[test]
    fn o_programa_de_cada_ia() {
        assert_eq!(Ia::Gemini.clis(), [Cli::Antigravity, Cli::GeminiCli]);
        assert_eq!(Ia::Chatgpt.clis(), [Cli::Codex]);
        assert_eq!(Ia::Nemotron.clis(), [Cli::Codex]);
        assert_eq!(Cli::do_caminho(Ia::Nemotron, Path::new(r"C:\npm\codex.cmd")), Cli::Codex);
        assert_eq!((Ia::Nemotron.variavel_da_chave(), Ia::Chatgpt.variavel_da_chave(), Ia::Gemini.variavel_da_chave()), (Some("NVIDIA_API_KEY"), None, None));
        assert_eq!(Ia::Gemini.pagina_de_instalacao(), "https://antigravity.google/docs/install/");
        assert_eq!(Cli::do_caminho(Ia::Gemini, Path::new("/home/x/.local/bin/agy")), Cli::Antigravity);
        assert_eq!(Cli::do_caminho(Ia::Gemini, Path::new(r"C:\Users\x\AppData\Local\agy\bin\AGY.exe")), Cli::Antigravity);
        assert_eq!(Cli::do_caminho(Ia::Gemini, Path::new("/usr/bin/gemini")), Cli::GeminiCli);
        assert_eq!(Cli::do_caminho(Ia::Gemini, Path::new(r"C:\npm\gemini.cmd")), Cli::GeminiCli);
        assert_eq!(Cli::do_caminho(Ia::Chatgpt, Path::new("/usr/bin/codex")), Cli::Codex);
        assert_eq!((Cli::Antigravity.programa(), Cli::Antigravity.comando_de_login(), Cli::Antigravity.nome()), ("agy", "agy", "Antigravity CLI"));
    }

    #[test]
    fn o_agy_ganha_do_gemini_e_as_pastas_padrao_vao_no_fim() {
        let raiz = tempfile::tempdir().unwrap();
        let (a, b) = (raiz.path().join("a"), raiz.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let pronto = |f: PathBuf| {
            std::fs::write(&f, "x").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            f
        };
        let ext = if cfg!(windows) { ".exe" } else { "" };
        let gemini = pronto(a.join(format!("gemini{ext}")));
        let so_a = std::env::join_paths([&a]).unwrap();
        // só o gemini: ele (quem usa a chave da API)
        assert_eq!(achar(Ia::Gemini, Some(&so_a)), Some(gemini.clone()));
        // o agy fora do PATH, numa pasta padrão: entra no fim e ganha
        let agy = pronto(b.join(format!("agy{ext}")));
        let com = path_com(Some(&so_a), [b.clone(), a.clone()]).unwrap();
        assert_eq!(std::env::split_paths(&com).collect::<Vec<_>>(), [a.clone(), b.clone()]);
        assert_eq!(achar(Ia::Gemini, Some(&com)), Some(agy.clone()));
        assert_eq!(achar(Ia::Chatgpt, Some(&com)), None);
        // sem PATH, só as pastas padrão
        assert_eq!(path_com(None, [b.clone()]).unwrap(), b.clone().into_os_string());
        let mut aj = Ajustes::default();
        aj.gemini.modo = Modo::Auto;
        assert_eq!(aj.programa(Ia::Gemini, Some(&com)), Some(agy));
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

    #[test]
    fn o_nemotron_so_fica_pronto_com_o_codex_e_a_chave() {
        let raiz = tempfile::tempdir().unwrap();
        let codex = raiz.path().join(if cfg!(windows) { "codex.cmd" } else { "codex" });
        std::fs::write(&codex, "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::join_paths([raiz.path()]).unwrap();
        let mut aj = Ajustes::default();
        // desligado: nada, com ou sem a chave
        assert_eq!(aj.pronta(Ia::Nemotron, Some(&path), true), None);
        aj.nemotron.modo = Modo::Pedir;
        assert_eq!(aj.pronta(Ia::Nemotron, Some(&path), true), Some(codex.clone()));
        // sem a chave: não está pronto (o ChatGPT, com o mesmo Codex, não precisa dela)
        assert_eq!(aj.pronta(Ia::Nemotron, Some(&path), false), None);
        aj.chatgpt.modo = Modo::Auto;
        assert_eq!(aj.pronta(Ia::Chatgpt, Some(&path), false), Some(codex));
        // sem o Codex: também não
        assert_eq!(aj.pronta(Ia::Nemotron, None, true), None);
    }

    #[test]
    fn o_modelo_do_nemotron_e_o_provedor_da_nvidia() {
        let mut a = Ajustes::default();
        assert_eq!(a.modelo_nemotron(), "nvidia/nemotron-3.5-super-vl-120b-a12b");
        assert!(!serde_json::to_string(&a).unwrap().contains("modeloNemotron"));
        a.modelo_nemotron = " moonshotai/kimi-k3.1-pro ".into();
        assert_eq!(a.modelo_nemotron(), "moonshotai/kimi-k3.1-pro");
        let t = serde_json::to_string(&a).unwrap();
        assert!(t.contains("\"modeloNemotron\""));
        assert_eq!(serde_json::from_str::<Ajustes>(&t).unwrap(), a);
        assert!(MODELOS_NEMOTRON.iter().any(|(m, _)| *m == MODELO_NEMOTRON_PADRAO));
        assert!(MODELOS_NEMOTRON.iter().all(|(m, _)| modelo_valido(m)));
        for ruim in ["", "a b", "x\"y", "100%", "a&b", "m\nn"] {
            assert!(!modelo_valido(ruim), "{ruim:?}");
        }
        // o provedor: a URL da API, a variável da chave e o único wire_api do Codex 0.17x
        let p: std::collections::HashMap<_, _> = PROVEDOR_NVIDIA.into_iter().collect();
        assert_eq!(p["model_provider"], "nvidia");
        assert_eq!(p["model_providers.nvidia.base_url"], "https://integrate.api.nvidia.com/v1");
        assert_eq!(p["model_providers.nvidia.env_key"], "NVIDIA_API_KEY");
        assert_eq!(p["model_providers.nvidia.wire_api"], "responses");
    }
}
