//! As IAs, o modo de cada uma e os ajustes que o app passa ao servidor (pela variável [`crate::VAR_AJUSTES`]).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// As outras IAs: as três do app e as que a pessoa cadastrar ([`IaPropria`], pelo Codex CLI dela com um serviço que
/// ofereça o Responses API). Gravada pela chave ([`Ia::chave`]): `"chatgpt"`, `"gemini"`, `"nemotron"` ou o id da
/// cadastrada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ia {
    /// O ChatGPT, pelo Codex CLI (`codex exec`).
    Chatgpt,
    /// O Gemini, pelo Antigravity CLI (`agy -p`) ou, sem ele, pelo Gemini CLI (`gemini -p`).
    Gemini,
    /// O Nemotron da NVIDIA, pelo Codex CLI (`codex exec`) apontado para a API da NVIDIA (ver [`PROVEDOR_NVIDIA`]),
    /// com a chave da pessoa na variável [`VAR_CHAVE_NVIDIA`] (o Codex lê; o app só confere se ela existe).
    Nemotron,
    /// Uma IA cadastrada pela pessoa (Configurações > Outras IAs > Suas IAs): o Codex CLI apontado para o serviço dela,
    /// como o Nemotron, com a chave numa variável de ambiente dela. O que ela é (o nome, o endereço, o modelo) está
    /// nos [`Ajustes::proprias`].
    Propria(IdIa),
}

/// O id de uma IA cadastrada (ver [`id_valido`]), guardado uma vez por processo para a [`Ia`] continuar `Copy`: os ids
/// são curtos e poucos (os que a pessoa cadastrou), e um id que não é válido nunca é guardado.
#[derive(Clone, Copy)]
pub struct IdIa(&'static IdGuardado);

struct IdGuardado {
    id: String,
    ferramenta: String,
    titulo: String,
}

static IDS: Mutex<Vec<&'static IdGuardado>> = Mutex::new(Vec::new());

impl IdIa {
    /// O id, se for válido ([`id_valido`]); guardado na primeira vez.
    pub fn novo(id: &str) -> Option<IdIa> {
        if !id_valido(id) {
            return None;
        }
        let mut ids = IDS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(g) = ids.iter().find(|g| g.id == id) {
            return Some(IdIa(g));
        }
        let g: &'static IdGuardado = Box::leak(Box::new(IdGuardado { id: id.to_string(), ferramenta: format!("pedir_ao_{id}"), titulo: titulo_do_id(id) }));
        ids.push(g);
        Some(IdIa(g))
    }

    /// O id, só se já foi guardado (um nome qualquer que chega de fora não guarda nada).
    pub fn existente(id: &str) -> Option<IdIa> {
        IDS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|g| g.id == id).map(|g| IdIa(g))
    }

    pub fn texto(self) -> &'static str {
        &self.0.id
    }
}

impl PartialEq for IdIa {
    fn eq(&self, outro: &IdIa) -> bool {
        self.0.id == outro.0.id
    }
}

impl Eq for IdIa {}

impl std::hash::Hash for IdIa {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.0.id.hash(h);
    }
}

impl std::fmt::Debug for IdIa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0.id)
    }
}

/// O nome de um id quando não se sabe o que a pessoa deu (`deep_seek` → "Deep Seek").
pub fn titulo_do_id(id: &str) -> String {
    id.split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next().map(|x| x.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Ia {
    /// As três do app (as cadastradas estão nos [`Ajustes::proprias`]; todas juntas: [`Ajustes::todas`]).
    pub const TODAS: [Ia; 3] = [Ia::Chatgpt, Ia::Gemini, Ia::Nemotron];

    /// A chave nos arquivos (`chatgpt`, `gemini`, `nemotron` ou o id da cadastrada).
    pub fn chave(self) -> &'static str {
        match self {
            Ia::Chatgpt => "chatgpt",
            Ia::Gemini => "gemini",
            Ia::Nemotron => "nemotron",
            Ia::Propria(id) => id.texto(),
        }
    }

    /// A IA de uma chave: uma das três, ou uma cadastrada (um id válido).
    pub fn da_chave(k: &str) -> Option<Ia> {
        Ia::TODAS.into_iter().find(|ia| ia.chave() == k).or_else(|| IdIa::novo(k).map(Ia::Propria))
    }

    /// É uma das três do app?
    pub fn embutida(self) -> bool {
        !matches!(self, Ia::Propria(_))
    }

    /// O nome que aparece (marca: igual nos dois idiomas). De uma cadastrada, o id com maiúsculas: o nome que a pessoa
    /// deu está nos ajustes ([`Ajustes::nome`]).
    pub fn nome(self) -> &'static str {
        match self {
            Ia::Chatgpt => "ChatGPT",
            Ia::Gemini => "Gemini",
            Ia::Nemotron => "Nemotron",
            Ia::Propria(id) => &id.0.titulo,
        }
    }

    /// Os programas que atendem a IA, na ordem de preferência: o ChatGPT pelo Codex CLI; o Gemini pelo Antigravity CLI
    /// (o `agy`, o que vale com a conta pessoal do Google desde que o Gemini CLI deixou de aceitá-la) e, sem ele, pelo
    /// Gemini CLI (que ainda serve a quem usa uma chave da API); o Nemotron e as cadastradas também pelo Codex CLI,
    /// com a API de cada uma.
    pub fn clis(self) -> &'static [Cli] {
        match self {
            Ia::Chatgpt | Ia::Nemotron | Ia::Propria(_) => &[Cli::Codex],
            Ia::Gemini => &[Cli::Antigravity, Cli::GeminiCli],
        }
    }

    /// A ferramenta no servidor MCP.
    pub fn ferramenta(self) -> &'static str {
        match self {
            Ia::Chatgpt => "pedir_ao_chatgpt",
            Ia::Gemini => "pedir_ao_gemini",
            Ia::Nemotron => "pedir_ao_nemotron",
            Ia::Propria(id) => &id.0.ferramenta,
        }
    }

    /// O nome completo da ferramenta como o Claude Code a mostra (`mcp__office__pedir_ao_gemini`).
    pub fn ferramenta_mcp(self) -> String {
        format!("mcp__{}__{}", crate::SERVIDOR, self.ferramenta())
    }

    /// A IA de uma ferramenta do servidor (das cadastradas, só as que este processo já conhece).
    pub fn da_ferramenta(nome: &str) -> Option<Ia> {
        Ia::TODAS.into_iter().find(|ia| ia.ferramenta() == nome).or_else(|| nome.strip_prefix("pedir_ao_").and_then(IdIa::existente).map(Ia::Propria))
    }

    /// A página oficial de instalação (aberta no navegador só quando a pessoa clica).
    pub fn pagina_de_instalacao(self) -> &'static str {
        self.clis()[0].pagina_de_instalacao()
    }
}

impl Serialize for Ia {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.chave())
    }
}

impl<'de> Deserialize<'de> for Ia {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Ia, D::Error> {
        let k = String::deserialize(d)?;
        Ia::da_chave(&k).ok_or_else(|| serde::de::Error::custom(format!("IA desconhecida: {k}")))
    }
}

/// A variável de ambiente com a chave da API da NVIDIA. Quem lê o valor é o Codex (o `env_key` do provedor); o app e o
/// servidor só conferem se ela existe e não está vazia, sem guardar, anotar nem mostrar o valor.
pub const VAR_CHAVE_NVIDIA: &str = "NVIDIA_API_KEY";

/// A página onde a pessoa cria a chave da API da NVIDIA (aberta no navegador só quando ela clica).
pub const PAGINA_DA_NVIDIA: &str = "https://build.nvidia.com/";

/// A variável de ambiente existe e não está vazia, neste processo? (O valor não sai daqui: nem lido como texto.)
pub fn tem_variavel(nome: &str) -> bool {
    !nome.is_empty() && std::env::var_os(nome).is_some_and(|v| !v.is_empty())
}

/// A variável da chave da NVIDIA existe e não está vazia, neste processo? (O valor não sai daqui.)
pub fn tem_chave_nvidia() -> bool {
    tem_variavel(VAR_CHAVE_NVIDIA)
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

/// Um modelo que as Configurações oferecem para o ChatGPT ou o Gemini: o id (o que vai na linha de comando), o nome que
/// aparece (marca, igual nos dois idiomas) e se ele só vem nos planos mais altos (o ChatGPT Plus e Pro; o Google AI Pro
/// e AI Ultra). Os que não estão no plano da pessoa aparecem marcados, mas podem ser escolhidos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modelo {
    pub id: &'static str,
    pub nome: &'static str,
    pub so_planos_altos: bool,
}

/// Os modelos do ChatGPT pelo Codex CLI (o `-m`). Os ids são os da página de modelos do Codex
/// (learn.chatgpt.com/docs/models, dezembro de 2026: `codex -m gpt-6.2-sol`, `gpt-6.2-astra`, `gpt-6.1-sol`,
/// `gpt-6.1-terra`, `gpt-6-luna`); quais planos têm cada um vem da página de preços (o Gratuito e o Go: só o GPT-6
/// Luna). Sem escolha, nenhum `-m`: o padrão do Codex da pessoa.
pub const MODELOS_CHATGPT: [Modelo; 5] = [
    Modelo { id: "gpt-6.2-sol", nome: "GPT-6.2 Sol", so_planos_altos: true },
    Modelo { id: "gpt-6.2-astra", nome: "GPT-6.2 Astra", so_planos_altos: true },
    Modelo { id: "gpt-6.1-sol", nome: "GPT-6.1 Sol", so_planos_altos: true },
    Modelo { id: "gpt-6.1-terra", nome: "GPT-6.1 Terra", so_planos_altos: true },
    Modelo { id: "gpt-6-luna", nome: "GPT-6 Luna", so_planos_altos: false },
];

/// Os modelos do Gemini pelo Antigravity CLI (o `--model` do `agy`; o esforço faz parte do id), como o `agy models`
/// lista (dezembro de 2026): o Hydrogen no plano gratuito; o Neon e o Carbon (os dois no topo em código) só no AI Pro e
/// no AI Ultra (conferido numa conta do AI Pro). Os orquestradores e os modelos de outras empresas que o `agy` também
/// lista ficam de fora (vão no "Outro"). Sem escolha, nenhum `--model`: o padrão do Antigravity.
pub const MODELOS_GEMINI: [Modelo; 11] = [
    Modelo { id: "gemini-4-hydrogen-low", nome: "Gemini 4 Hydrogen (Low)", so_planos_altos: false },
    Modelo { id: "gemini-4-hydrogen-medium", nome: "Gemini 4 Hydrogen (Medium)", so_planos_altos: false },
    Modelo { id: "gemini-4-hydrogen-high", nome: "Gemini 4 Hydrogen (High)", so_planos_altos: false },
    Modelo { id: "gemini-4-hydrogen-xhigh", nome: "Gemini 4 Hydrogen (Extra High)", so_planos_altos: false },
    Modelo { id: "gemini-4-neon-low", nome: "Gemini 4 Neon (Low)", so_planos_altos: true },
    Modelo { id: "gemini-4-neon-medium", nome: "Gemini 4 Neon (Medium)", so_planos_altos: true },
    Modelo { id: "gemini-4-neon-high", nome: "Gemini 4 Neon (High)", so_planos_altos: true },
    Modelo { id: "gemini-4-neon-xhigh", nome: "Gemini 4 Neon (Extra High)", so_planos_altos: true },
    Modelo { id: "gemini-4-carbon-low", nome: "Gemini 4 Carbon (Low)", so_planos_altos: true },
    Modelo { id: "gemini-4-carbon-medium", nome: "Gemini 4 Carbon (Medium)", so_planos_altos: true },
    Modelo { id: "gemini-4-carbon-high", nome: "Gemini 4 Carbon (High)", so_planos_altos: true },
];

/// O nome de um modelo conhecido do ChatGPT ou do Gemini (o id, se não for um deles).
pub fn nome_do_modelo(id: &str) -> &str {
    MODELOS_CHATGPT.iter().chain(&MODELOS_GEMINI).find(|m| m.id == id).map(|m| m.nome).unwrap_or(id)
}

/// Um provedor do Codex CLI pelo Responses API (o da NVIDIA e o de cada IA cadastrada), passado em cada chamada com
/// `-c chave=valor` (só desta chamada: nada vai para o `~/.codex/config.toml`). O valor é TOML, ou o texto como está
/// quando não é TOML válido: estes vão sem aspas (ver `executor::config_do_codex`).
///
/// Conferido na documentação (dezembro de 2026): o Codex 0.174 aceita `-c` com caminho pontuado e valor em TOML
/// (`codex exec --help`); os campos `name`, `base_url`, `env_key` e `wire_api` de `model_providers.<id>` e que só
/// `"responses"` vale no `wire_api` (o `"chat"` saiu; learn.chatgpt.com/docs/config-file/config-reference); os ids
/// reservados são só `openai`, `ollama` e `lmstudio` (ficam de fora dos ids das cadastradas, ver [`IDS_RESERVADOS`]);
/// `web_search = "disabled"` tira a busca na web (o padrão é `"cached"`, uma ferramenta que uma API de fora pode não
/// ter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Provedor<'a> {
    /// O id do provedor no Codex (`model_providers.<id>`).
    pub id: &'a str,
    /// O nome (só aparece nas mensagens do Codex).
    pub nome: &'a str,
    /// O endereço da API (`base_url`), sem o `/responses`.
    pub url: &'a str,
    /// A variável de ambiente com a chave (`env_key`): quem lê o valor é o Codex.
    pub variavel: &'a str,
}

/// O provedor da NVIDIA. A URL `https://integrate.api.nvidia.com/v1` é a dos exemplos de build.nvidia.com, que usam o
/// Chat Completions; a documentação da NVIDIA só mostra o Codex com um NIM local. Conferido rodando de verdade (com a
/// chave da pessoa, fora dos testes): o Codex 0.174 com estas opções, o `nvidia/nemotron-3.5-super-vl-120b-a12b`,
/// `--sandbox read-only` e o pedido pela entrada leu um arquivo e respondeu (saída 0, a resposta no
/// `--output-last-message`); no stderr, só o aviso de que não há metadados do modelo.
pub const PROVEDOR_NVIDIA: Provedor<'static> = Provedor { id: "nvidia", nome: "NVIDIA", url: "https://integrate.api.nvidia.com/v1", variavel: VAR_CHAVE_NVIDIA };

impl Provedor<'_> {
    /// As opções `-c` (chave, valor), na ordem: o provedor, o nome, o endereço, a variável da chave, o Responses API e a
    /// busca na web desligada.
    pub fn opcoes(&self) -> Vec<(String, String)> {
        let id = self.id;
        vec![
            ("model_provider".to_string(), id.to_string()),
            (format!("model_providers.{id}.name"), self.nome.to_string()),
            (format!("model_providers.{id}.base_url"), self.url.to_string()),
            (format!("model_providers.{id}.env_key"), self.variavel.to_string()),
            (format!("model_providers.{id}.wire_api"), "responses".to_string()),
            ("web_search".to_string(), "disabled".to_string()),
        ]
    }
}

/// Um id de modelo que pode ir na linha de comando (letras, números e `.`, `_`, `-`, `/`, `:`): o `.cmd` do npm passa
/// pelo cmd.exe, então nada de aspas, espaços ou `%`.
pub fn modelo_valido(m: &str) -> bool {
    !m.is_empty() && m.len() <= 200 && m.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':'))
}

/// O máximo de IAs cadastradas.
pub const MAX_PROPRIAS: usize = 8;

/// O tamanho máximo do id de uma cadastrada.
pub const MAX_ID: usize = 24;

/// O tamanho máximo do nome de uma cadastrada.
pub const MAX_NOME: usize = 40;

/// O tamanho máximo do "para que serve" (vai na descrição da ferramenta e no guia).
pub const MAX_PARA_QUE: usize = 300;

/// Os ids que uma cadastrada não pode ter: as IAs do app, o Claude, o provedor da NVIDIA, os provedores reservados do
/// Codex e o "nenhuma" das escolhas de Quem faz o quê.
pub const IDS_RESERVADOS: [&str; 10] = ["chatgpt", "gemini", "nemotron", "claude", "nvidia", "openai", "ollama", "lmstudio", "oss", "nenhuma"];

/// Um id de cadastrada: de 1 a [`MAX_ID`] caracteres, `a-z`, `0-9` e `_`, começando com letra, e fora dos
/// [`IDS_RESERVADOS`]. Vai no nome da ferramenta (`pedir_ao_<id>`) e no provedor do Codex (`model_providers.<id>`).
pub fn id_valido(id: &str) -> bool {
    id.len() <= MAX_ID
        && id.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !IDS_RESERVADOS.contains(&id)
}

/// O id de uma cadastrada pelo nome dela (`"DeepSeek V4"` → `deepseek_v4`): sem acento, em minúsculas, o resto vira
/// `_`; começando com número, ganha `ia_` na frente. Já usado (`usados`) ou reservado: `_2`, `_3`…
pub fn id_do_nome(nome: &str, usados: &[&str]) -> String {
    let mut base = String::new();
    for c in nome.trim().chars().map(sem_acento) {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            base.push(c);
        } else if !base.ends_with('_') {
            base.push('_');
        }
    }
    let mut base = base.trim_matches('_').to_string();
    if !base.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
        base = if base.is_empty() { "ia".to_string() } else { format!("ia_{base}") };
    }
    base.truncate(MAX_ID - 3);
    let base = base.trim_end_matches('_').to_string();
    let livre = |id: &str| id_valido(id) && !usados.contains(&id);
    if livre(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}_{n}")).find(|id| livre(id)).unwrap_or(base)
}

/// A letra sem acento (as do português e as mais comuns); o resto, como está.
fn sem_acento(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
        'ç' | 'Ç' => 'c',
        'ñ' | 'Ñ' => 'n',
        c => c,
    }
}

/// O nome de uma cadastrada: de 1 a [`MAX_NOME`] caracteres, sem controle, aspas nem o que o cmd.exe interpreta.
pub fn nome_valido(nome: &str) -> bool {
    let n = nome.trim();
    !n.is_empty() && n.chars().count() <= MAX_NOME && !n.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '`' | '%' | '&' | '|' | '<' | '>' | '^'))
}

/// O endereço da API de uma cadastrada: `https://`, o servidor (letras, números, `.` e `-`, com a porta se houver) e o
/// caminho (letras, números e `. _ - / :`), sem usuário, senha ou chave (`@`) nem parâmetros (`?`, `#`). Assim ele vai
/// ao Codex sem aspas e a chave nunca fica no endereço.
pub fn conferir_url(url: &str) -> Result<(), &'static str> {
    let Some(resto) = url.strip_prefix("https://") else { return Err(tr!("o endereço precisa começar com https://")) };
    if resto.contains(['@', '?', '#']) {
        return Err(tr!("o endereço não pode ter usuário, senha ou chave (@) nem parâmetros (? ou #): a chave fica na variável de ambiente"));
    }
    if url.len() > 200 || !resto.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':')) {
        return Err(tr!("o endereço tem caracteres que não valem (use só letras, números e . _ - / :)"));
    }
    let servidor = resto.split('/').next().unwrap_or("");
    let (host, porta) = servidor.split_once(':').unwrap_or((servidor, ""));
    let host_ok = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) && !host.starts_with(['.', '-']);
    let porta_ok = (porta.is_empty() && !servidor.ends_with(':')) || (porta.len() <= 5 && porta.chars().all(|c| c.is_ascii_digit()));
    if !host_ok || !porta_ok {
        return Err(tr!("falta o servidor no endereço (como https://api.exemplo.com/v1)"));
    }
    Ok(())
}

/// As variáveis do sistema que não podem ser a da chave (o Codex mandaria o valor delas ao serviço).
const VARIAVEIS_DO_SISTEMA: [&str; 25] = [
    "PATH", "PATHEXT", "HOME", "HOMEDRIVE", "HOMEPATH", "USERPROFILE", "USERNAME", "USER", "USERDOMAIN", "LOGNAME", "APPDATA", "LOCALAPPDATA", "PROGRAMDATA", "PUBLIC", "TEMP", "TMP", "TMPDIR",
    "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "COMPUTERNAME", "OS", "SHELL", "PWD",
];

/// O nome da variável de ambiente da chave de uma cadastrada: letras maiúsculas, números e `_`, sem começar com número
/// (até 64), e nenhuma do sistema (as [`VARIAVEIS_DO_SISTEMA`], as `PROGRAMFILES…`, `PROCESSOR_…`, `XDG_…`, `CODEX_…`
/// e as do app, `ESCRITORIO_…`).
pub fn conferir_variavel(v: &str) -> Result<(), &'static str> {
    let ok = v.len() <= 64 && v.chars().next().is_some_and(|c| c.is_ascii_uppercase() || c == '_') && v.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    if !ok {
        return Err(tr!("o nome da variável precisa ter só letras maiúsculas, números e _, sem começar com número (por exemplo DEEPSEEK_API_KEY)"));
    }
    if VARIAVEIS_DO_SISTEMA.contains(&v) || ["PROGRAMFILES", "PROCESSOR_", "XDG_", "CODEX_", "ESCRITORIO_", "LANG", "LC_"].iter().any(|p| v.starts_with(p)) {
        return Err(tr!("essa variável é do sistema, não de uma chave: use uma só para a chave (por exemplo DEEPSEEK_API_KEY)"));
    }
    Ok(())
}

/// Uma IA cadastrada pela pessoa (Configurações > Outras IAs > Suas IAs): um serviço que ofereça o Responses API da
/// OpenAI (`/v1/responses`), chamado pelo Codex CLI dela, como o Nemotron, com a chave numa variável de ambiente que o
/// app não lê nem guarda (só confere se existe). A ferramenta é `pedir_ao_<id>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IaPropria {
    /// O id ([`id_valido`]; tirado do nome ao cadastrar, com [`id_do_nome`], e fixo depois).
    pub id: String,
    /// O nome que aparece ("DeepSeek").
    pub nome: String,
    /// O endereço da API ([`conferir_url`]), o `base_url` do Codex.
    pub url: String,
    /// A variável de ambiente com a chave ([`conferir_variavel`]), o `env_key` do Codex.
    pub variavel: String,
    /// O modelo ([`modelo_valido`]), o `-m` do Codex.
    pub modelo: String,
    /// O modelo entende imagens: as imagens dadas vão anexadas (`--image`).
    pub imagens: bool,
    /// Para que serve (um texto curto da pessoa, em inglês ou português): vai na descrição da ferramenta e no guia.
    pub para_que: String,
    /// O modo, o limite do dia e o Codex achado.
    #[serde(flatten)]
    pub ajustes: AjustesIa,
}

impl IaPropria {
    /// A [`Ia`] dela (com um id que não vale: nenhuma).
    pub fn ia(&self) -> Option<Ia> {
        IdIa::novo(&self.id).map(Ia::Propria)
    }

    /// Confere o cadastro: o id, o nome, o endereço, a variável e o modelo (o erro, para a pessoa).
    pub fn conferir(&self) -> Result<(), String> {
        if !id_valido(&self.id) {
            return Err(trf!("o id {id} não vale (letras minúsculas, números e _, até {max}, e nenhum das IAs do app)", id = self.id, max = MAX_ID));
        }
        if !nome_valido(&self.nome) {
            return Err(trf!("o nome precisa ter de 1 a {max} caracteres, sem aspas nem % & | < > ^", max = MAX_NOME));
        }
        conferir_url(self.url.trim())?;
        conferir_variavel(self.variavel.trim())?;
        if !modelo_valido(self.modelo.trim()) {
            return Err(tr!("o modelo precisa ser o id como o serviço o mostra (letras, números e . _ - / :)").to_string());
        }
        Ok(())
    }

    /// O nome que vai ao Codex (`model_providers.<id>.name`): só letras, números e `. _ -` (o resto vira `-`), para ir
    /// sem aspas.
    pub fn nome_do_codex(&self) -> String {
        let n: String = self.nome.trim().chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '-' }).collect();
        let n = n.trim_matches('-');
        if n.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) { n.to_string() } else { self.id.clone() }
    }

    /// O servidor do endereço (`api.exemplo.com`), para as mensagens.
    pub fn servidor(&self) -> &str {
        let u = self.url.trim();
        u.strip_prefix("https://").unwrap_or(u).split('/').next().unwrap_or("")
    }

    /// O "para que serve" numa linha só e cortado no [`MAX_PARA_QUE`].
    pub fn para_que(&self) -> String {
        crate::cortar(&self.para_que.split_whitespace().collect::<Vec<_>>().join(" "), MAX_PARA_QUE)
    }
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
            Ia::Chatgpt | Ia::Nemotron | Ia::Propria(_) => Cli::Codex,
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
    /// O modelo do ChatGPT (o `-m` do Codex; vazio = o padrão do Codex, sem `-m`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub modelo_chatgpt: String,
    /// O modelo do Gemini (o `--model` do `agy`; vazio = o padrão do Antigravity, sem `--model`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub modelo_gemini: String,
    /// As IAs cadastradas pela pessoa (ver [`IaPropria`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub proprias: Vec<IaPropria>,
    /// O tempo máximo de uma chamada, em segundos (0 = o padrão, 10 minutos).
    #[serde(skip_serializing_if = "eh_zero")]
    pub tempo_maximo_s: u64,
    /// As ferramentas de imagem locais (`pixelizar_imagem` e `comparar_imagens`, ver [`crate::imagens`]): sem IA
    /// nenhuma, só neste computador. Sem o campo (um app de antes delas), desligadas; o app manda o que está nas
    /// Configurações (ligadas por padrão).
    pub ferramentas_de_imagem: bool,
    /// O controle do computador (`computer_*`, ver [`crate::computador`]): ver a tela, o mouse e o teclado, só neste
    /// computador. Sem o campo (um app de antes dele), desligado; o app manda o que está nas Configurações.
    #[serde(default)]
    pub controle_do_computador: bool,
    /// O PID do Bullpen que abriu a sessão: no controle do computador, ele sai da frente antes de um clique ou de uma
    /// tecla que cairia nele (ver [`crate::computador`]). 0: um app de antes, sem ele.
    #[serde(skip_serializing_if = "eh_zero_u32")]
    pub pid_do_app: u32,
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

fn eh_zero_u32(n: &u32) -> bool {
    *n == 0
}

/// Os ajustes de uma cadastrada que não existe mais: desligada.
static DESLIGADA: AjustesIa = AjustesIa { modo: Modo::Desligado, limite_diario: 0, programa: None };

impl Ajustes {
    pub fn da(&self, ia: Ia) -> &AjustesIa {
        match ia {
            Ia::Chatgpt => &self.chatgpt,
            Ia::Gemini => &self.gemini,
            Ia::Nemotron => &self.nemotron,
            Ia::Propria(_) => self.propria(ia).map(|p| &p.ajustes).unwrap_or(&DESLIGADA),
        }
    }

    /// Os ajustes de uma IA para mudar (`None`: uma cadastrada que não está nos ajustes).
    pub fn da_mut(&mut self, ia: Ia) -> Option<&mut AjustesIa> {
        match ia {
            Ia::Chatgpt => Some(&mut self.chatgpt),
            Ia::Gemini => Some(&mut self.gemini),
            Ia::Nemotron => Some(&mut self.nemotron),
            Ia::Propria(id) => self.proprias.iter_mut().find(|p| p.id == id.texto()).map(|p| &mut p.ajustes),
        }
    }

    /// O cadastro de uma IA cadastrada (a primeira com o id; das três do app, nenhum).
    pub fn propria(&self, ia: Ia) -> Option<&IaPropria> {
        let Ia::Propria(id) = ia else { return None };
        self.proprias.iter().find(|p| p.id == id.texto())
    }

    /// Todas as IAs: as três do app e as cadastradas (as de id válido, sem repetir, até [`MAX_PROPRIAS`]).
    pub fn todas(&self) -> Vec<Ia> {
        let mut v = Ia::TODAS.to_vec();
        for ia in self.proprias.iter().filter_map(IaPropria::ia) {
            if !v.contains(&ia) && v.len() < Ia::TODAS.len() + MAX_PROPRIAS {
                v.push(ia);
            }
        }
        v
    }

    /// O nome que aparece: o que a pessoa deu à cadastrada; das três do app, a marca.
    pub fn nome(&self, ia: Ia) -> &str {
        match self.propria(ia).map(|p| p.nome.trim()).filter(|n| !n.is_empty()) {
            Some(n) => n,
            None => ia.nome(),
        }
    }

    /// A variável de ambiente com a chave que a IA precisa (o Nemotron: a [`VAR_CHAVE_NVIDIA`]; a cadastrada: a dela).
    pub fn variavel(&self, ia: Ia) -> Option<&str> {
        match ia {
            Ia::Nemotron => Some(VAR_CHAVE_NVIDIA),
            Ia::Chatgpt | Ia::Gemini => None,
            Ia::Propria(_) => Some(self.propria(ia).map(|p| p.variavel.trim()).unwrap_or("")),
        }
    }

    /// O modelo do Nemotron (o escolhido, ou o padrão).
    pub fn modelo_nemotron(&self) -> &str {
        let m = self.modelo_nemotron.trim();
        if m.is_empty() { MODELO_NEMOTRON_PADRAO } else { m }
    }

    /// O modelo do ChatGPT escolhido (`None`: o padrão do Codex).
    pub fn modelo_chatgpt(&self) -> Option<&str> {
        Some(self.modelo_chatgpt.trim()).filter(|m| !m.is_empty())
    }

    /// O modelo do Gemini escolhido (`None`: o padrão do Antigravity).
    pub fn modelo_gemini(&self) -> Option<&str> {
        Some(self.modelo_gemini.trim()).filter(|m| !m.is_empty())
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

    /// O programa de uma IA ligada que está pronta para rodar: o [`Ajustes::programa`]; se a IA precisa de uma chave
    /// numa variável de ambiente (o Nemotron e as cadastradas), a variável existindo (`tem_variavel`, ver
    /// [`tem_variavel`]; os testes passam o que querem); e a cadastrada, com o cadastro certo ([`IaPropria::conferir`]).
    pub fn pronta(&self, ia: Ia, path: Option<&OsStr>, tem_variavel: &dyn Fn(&str) -> bool) -> Option<PathBuf> {
        if let Ia::Propria(_) = ia
            && self.propria(ia).is_none_or(|p| p.conferir().is_err())
        {
            return None;
        }
        if let Some(v) = self.variavel(ia)
            && !tem_variavel(v)
        {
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
pub(crate) mod testes {
    use super::*;

    #[test]
    fn nomes_chaves_e_ferramentas() {
        assert_eq!(Ia::Gemini.ferramenta_mcp(), "mcp__office__pedir_ao_gemini");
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
        let a = Ajustes::default();
        assert_eq!((a.variavel(Ia::Nemotron), a.variavel(Ia::Chatgpt), a.variavel(Ia::Gemini)), (Some("NVIDIA_API_KEY"), None, None));
        assert_eq!(Ia::Gemini.pagina_de_instalacao(), "https://antigravity.google/docs/install/");
        assert_eq!(Cli::do_caminho(Ia::Gemini, Path::new("/home/x/.local/bin/agy")), Cli::Antigravity);
        // com barras normais, que o Windows também aceita: o teste vale igual no Linux
        assert_eq!(Cli::do_caminho(Ia::Gemini, Path::new("C:/Users/x/AppData/Local/agy/bin/AGY.exe")), Cli::Antigravity);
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
        assert_eq!(aj.pronta(Ia::Nemotron, Some(&path), &|_| true), None);
        aj.nemotron.modo = Modo::Pedir;
        assert_eq!(aj.pronta(Ia::Nemotron, Some(&path), &|_| true), Some(codex.clone()));
        // sem a chave: não está pronto (o ChatGPT, com o mesmo Codex, não precisa dela)
        assert_eq!(aj.pronta(Ia::Nemotron, Some(&path), &|_| false), None);
        aj.chatgpt.modo = Modo::Auto;
        assert_eq!(aj.pronta(Ia::Chatgpt, Some(&path), &|_| false), Some(codex));
        // sem o Codex: também não
        assert_eq!(aj.pronta(Ia::Nemotron, None, &|_| true), None);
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
        let p: std::collections::HashMap<_, _> = PROVEDOR_NVIDIA.opcoes().into_iter().collect();
        assert_eq!(p["model_provider"], "nvidia");
        assert_eq!(p["model_providers.nvidia.base_url"], "https://integrate.api.nvidia.com/v1");
        assert_eq!(p["model_providers.nvidia.env_key"], "NVIDIA_API_KEY");
        assert_eq!(p["model_providers.nvidia.wire_api"], "responses");
    }

    /// Uma cadastrada pronta para os testes (o id dado; nada de verdade: o endereço é de exemplo).
    pub(crate) fn propria_de_teste(id: &str, modo: Modo) -> IaPropria {
        IaPropria {
            id: id.into(),
            nome: "Exemplo IA".into(),
            url: "https://api.exemplo.com/v1".into(),
            variavel: "EXEMPLO_API_KEY".into(),
            modelo: "exemplo-chat-v2".into(),
            imagens: false,
            para_que: "cheap summaries".into(),
            ajustes: AjustesIa { modo, limite_diario: LIMITE_PADRAO, programa: None },
        }
    }

    #[test]
    fn o_id_sai_do_nome_sem_repetir_nem_reservado() {
        assert_eq!(id_do_nome("DeepSeek", &[]), "deepseek");
        assert_eq!(id_do_nome("  Mistral AI (Médio) ", &[]), "mistral_ai_medio");
        assert_eq!(id_do_nome("Árvore-Çedilha", &[]), "arvore_cedilha");
        assert_eq!(id_do_nome("42 Labs", &[]), "ia_42_labs");
        assert_eq!(id_do_nome("!!!", &[]), "ia");
        assert_eq!(id_do_nome("DeepSeek", &["deepseek"]), "deepseek_2");
        assert_eq!(id_do_nome("DeepSeek", &["deepseek", "deepseek_2"]), "deepseek_3");
        // os nomes das IAs do app e os provedores reservados do Codex não valem
        assert_eq!(id_do_nome("Gemini", &[]), "gemini_2");
        assert_eq!(id_do_nome("OpenAI", &[]), "openai_2");
        assert_eq!(id_do_nome("NVIDIA", &[]), "nvidia_2");
        let longo = id_do_nome(&"x".repeat(80), &[]);
        assert!(id_valido(&longo) && longo.len() <= MAX_ID);
        for ruim in ["", "Maiuscula", "1abc", "com-traco", "chatgpt", "claude", "a b", &"a".repeat(MAX_ID + 1)] {
            assert!(!id_valido(ruim), "{ruim:?}");
        }
        assert_eq!(titulo_do_id("deep_seek_v4"), "Deep Seek V4");
    }

    #[test]
    fn o_endereco_e_a_variavel_da_chave() {
        for bom in ["https://api.exemplo.com/v1", "https://api.exemplo.com:8443/openai/v1", "https://localhost:9000/v1", "https://a-b.exemplo.io"] {
            assert_eq!(conferir_url(bom), Ok(()), "{bom}");
        }
        for ruim in [
            "http://api.exemplo.com/v1",
            "https://usuario:senha@api.exemplo.com/v1",
            "https://api.exemplo.com/v1?key=abc",
            "https://api.exemplo.com/v1#x",
            "https://api.exemplo.com/v 1",
            "https://api.exemplo.com/%20",
            "https://",
            "https://:443/v1",
            "https://api.exemplo.com:porta/v1",
            "ftp://api.exemplo.com",
        ] {
            assert!(conferir_url(ruim).is_err(), "{ruim}");
        }
        assert_eq!(conferir_variavel("DEEPSEEK_API_KEY"), Ok(()));
        assert_eq!(conferir_variavel("_CHAVE2"), Ok(()));
        for ruim in ["", "deepseek_key", "2KEY", "A-B", "A B", "PATH", "USERPROFILE", "ESCRITORIO_IAS", "XDG_DATA_HOME", "CODEX_HOME", &"A".repeat(65)] {
            assert!(conferir_variavel(ruim).is_err(), "{ruim}");
        }
        assert!(nome_valido(" DeepSeek V4 ") && !nome_valido("") && !nome_valido("a\"b") && !nome_valido("100%") && !nome_valido(&"n".repeat(MAX_NOME + 1)));
    }

    #[test]
    fn a_cadastrada_confere_e_vai_ao_codex_sem_aspas() {
        let mut p = propria_de_teste("exemplo", Modo::Auto);
        assert_eq!(p.conferir(), Ok(()));
        assert_eq!((p.servidor(), p.nome_do_codex().as_str()), ("api.exemplo.com", "Exemplo-IA"));
        p.para_que = "  resumos\n\nbaratos  ".into();
        assert_eq!(p.para_que(), "resumos baratos");
        p.para_que = "x".repeat(MAX_PARA_QUE + 50);
        assert_eq!(p.para_que().chars().count(), MAX_PARA_QUE);
        for (campo, valor) in [("url", "http://x.com"), ("variavel", "PATH"), ("modelo", "a b"), ("nome", ""), ("id", "gemini")] {
            let mut q = propria_de_teste("exemplo", Modo::Auto);
            match campo {
                "url" => q.url = valor.into(),
                "variavel" => q.variavel = valor.into(),
                "modelo" => q.modelo = valor.into(),
                "nome" => q.nome = valor.into(),
                _ => q.id = valor.into(),
            }
            assert!(q.conferir().is_err(), "{campo}");
        }
        // o provedor dela: as mesmas seis opções do da NVIDIA
        let prov = Provedor { id: &p.id, nome: "Exemplo-IA", url: &p.url, variavel: &p.variavel };
        let o: Vec<String> = prov.opcoes().into_iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(
            o,
            [
                "model_provider=exemplo",
                "model_providers.exemplo.name=Exemplo-IA",
                "model_providers.exemplo.base_url=https://api.exemplo.com/v1",
                "model_providers.exemplo.env_key=EXEMPLO_API_KEY",
                "model_providers.exemplo.wire_api=responses",
                "web_search=disabled"
            ]
        );
    }

    #[test]
    fn a_cadastrada_nos_ajustes_de_ida_e_volta_e_so_pronta_com_a_variavel() {
        let raiz = tempfile::tempdir().unwrap();
        let codex = raiz.path().join(if cfg!(windows) { "codex.cmd" } else { "codex" });
        std::fs::write(&codex, "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::join_paths([raiz.path()]).unwrap();
        let mut a = Ajustes::default();
        a.proprias.push(propria_de_teste("exemplo_aj", Modo::Pedir));
        let ia = Ia::da_chave("exemplo_aj").unwrap();
        assert_eq!(a.todas(), [Ia::Chatgpt, Ia::Gemini, Ia::Nemotron, ia]);
        assert_eq!((a.nome(ia), a.variavel(ia), ia.nome(), ia.ferramenta()), ("Exemplo IA", Some("EXEMPLO_API_KEY"), "Exemplo Aj", "pedir_ao_exemplo_aj"));
        assert_eq!(ia.ferramenta_mcp(), "mcp__office__pedir_ao_exemplo_aj");
        assert_eq!(Ia::da_ferramenta("pedir_ao_exemplo_aj"), Some(ia));
        assert_eq!(Ia::da_ferramenta("pedir_ao_nunca_cadastrada_xyz"), None);
        assert_eq!(Cli::do_caminho(ia, &codex), Cli::Codex);
        // pronta só com a variável dela (a de outra não serve) e o cadastro certo
        assert_eq!(a.pronta(ia, Some(&path), &|v| v == "EXEMPLO_API_KEY"), Some(codex.clone()));
        assert_eq!(a.pronta(ia, Some(&path), &|v| v == VAR_CHAVE_NVIDIA), None);
        a.proprias[0].url = "http://inseguro.com".into();
        assert_eq!(a.pronta(ia, Some(&path), &|_| true), None);
        a.proprias[0].url = "https://api.exemplo.com/v1".into();
        a.da_mut(ia).unwrap().modo = Modo::Desligado;
        assert_eq!(a.pronta(ia, Some(&path), &|_| true), None);
        // removida: desligada, sem mudar
        let sem = Ajustes::default();
        assert_eq!((sem.da(ia).modo, sem.propria(ia), sem.nome(ia)), (Modo::Desligado, None, "Exemplo Aj"));
        assert!(Ajustes::default().da_mut(ia).is_none());
        // de ida e volta: a chave da IA é o id; os ajustes dela, junto do cadastro
        a.da_mut(ia).unwrap().modo = Modo::Auto;
        let t = serde_json::to_string(&a).unwrap();
        assert!(t.contains("\"proprias\":[{\"id\":\"exemplo_aj\"") && t.contains("\"modo\":\"auto\"") && t.contains("\"limiteDiario\":20"), "{t}");
        assert_eq!(serde_json::from_str::<Ajustes>(&t).unwrap(), a);
        assert_eq!(serde_json::to_value(ia).unwrap(), "exemplo_aj");
        assert_eq!(serde_json::from_value::<Ia>(serde_json::json!("exemplo_aj")).unwrap(), ia);
        assert!(serde_json::from_value::<Ia>(serde_json::json!("Não Vale")).is_err());
        // as repetidas e as de id ruim ficam de fora; no máximo MAX_PROPRIAS
        let mut muitas = Ajustes::default();
        muitas.proprias.push(propria_de_teste("exemplo_aj", Modo::Auto));
        muitas.proprias.push(propria_de_teste("Ruim", Modo::Auto));
        for n in 0..12 {
            muitas.proprias.push(propria_de_teste(&format!("extra_{n}"), Modo::Auto));
        }
        assert_eq!(muitas.todas().len(), Ia::TODAS.len() + MAX_PROPRIAS);
        assert!(!muitas.todas().iter().any(|i| i.chave() == "Ruim"));
    }

    #[test]
    fn os_modelos_do_chatgpt_e_do_gemini() {
        let mut a = Ajustes::default();
        assert_eq!((a.modelo_chatgpt(), a.modelo_gemini()), (None, None));
        a.modelo_chatgpt = " gpt-6.2-sol ".into();
        a.modelo_gemini = "gemini-4-hydrogen-high".into();
        assert_eq!((a.modelo_chatgpt(), a.modelo_gemini()), (Some("gpt-6.2-sol"), Some("gemini-4-hydrogen-high")));
        let t = serde_json::to_string(&a).unwrap();
        assert!(t.contains("\"modeloChatgpt\"") && t.contains("\"modeloGemini\""));
        assert!(!serde_json::to_string(&Ajustes::default()).unwrap().contains("modeloChatgpt"));
        assert!(MODELOS_CHATGPT.iter().chain(&MODELOS_GEMINI).all(|m| modelo_valido(m.id)));
        assert_eq!(MODELOS_CHATGPT.iter().filter(|m| !m.so_planos_altos).map(|m| m.id).collect::<Vec<_>>(), ["gpt-6-luna"]);
        assert_eq!(nome_do_modelo("gemini-4-neon-xhigh"), "Gemini 4 Neon (Extra High)");
        assert_eq!(nome_do_modelo("outro-modelo"), "outro-modelo");
    }
}
