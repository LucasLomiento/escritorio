//! Roda o programa de uma IA na pasta da sessão: o `codex exec` (o sandbox read-only do Codex; no Nemotron e nas IAs
//! cadastradas, o mesmo `codex exec` com o provedor da API nas opções `-c` desta chamada), o `agy -p` do
//! Antigravity CLI (o modo `plan`, só de busca e leitura) ou o `gemini -p` do Gemini CLI (o modo de aprovação padrão,
//! que fora do modo interativo não deixa editar nem rodar comandos). Os argumentos vão numa lista, sem shell. O pedido
//! vai pela entrada padrão (o `.cmd` do npm passa pelo cmd.exe, que não aceita quebra de linha num argumento); no `agy`,
//! que só lê a entrada no formato `stream-json`, vai no próprio `-p` quando cabe na linha de comando, e pela entrada
//! nesse formato quando não cabe. No tempo máximo (ou cancelado pelo Claude Code), o programa e os filhos dele são
//! encerrados pelo PID: o grupo do processo no Linux e no macOS, o Job Object em que ele entrou no Windows.
//!
//! O `agy` (conferido com o 1.5.26): o `plan` é só um prefixo no pedido (o `/plan`, por isso sem o
//! `--disable-slash-commands`, que o desliga), e fora do terminal ele só tem o `read_file` e o `run_command`; sem
//! listar a pasta pelo terminal ele não acha nada. Então vai um `--settings` (só desta chamada, nunca gravado) com as
//! regras: negar a escrita de arquivos, a web e o MCP, e liberar só comandos de listar e procurar, sem `|`, `;`, `>`,
//! `$(...)` nem `(...)`. O resto pede aprovação, e fora do terminal o que pede aprovação é negado.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::ajustes::{self, Cli, Provedor};
use crate::{Ajustes, Ia};

/// O tamanho máximo da resposta devolvida ao Claude, em caracteres (passando, vai cortada e com aviso).
pub const MAX_RESPOSTA: usize = 40_000;

/// O máximo guardado de cada saída do programa (o resto é lido e jogado fora).
const MAX_SAIDA: usize = 8 * 1024 * 1024;

/// O tamanho máximo da linha de comando do `agy` com o pedido no `-p` (em unidades UTF-16, contando as aspas e as barras
/// que o escape pode dobrar). O Windows aceita 32.767; passando disto, o pedido vai pela entrada (`stream-json`).
pub const MAX_LINHA_DE_COMANDO: usize = 24_000;

/// O que o Claude pediu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pedido {
    pub prompt: String,
    /// Arquivos ou pastas para dar de contexto (absolutos ou relativos à pasta da sessão).
    pub caminhos: Vec<String>,
}

/// O programa a rodar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comando {
    /// A IA da chamada (o Nemotron lê os erros da API da NVIDIA).
    pub ia: Ia,
    pub programa: PathBuf,
    /// O programa que é (dá os nomes das mensagens e o jeito de ler a saída).
    pub cli: Cli,
    pub args: Vec<String>,
    /// O que vai na entrada padrão (o pedido inteiro); `None`: a entrada fica fechada (o `agy -p`, que com uma entrada
    /// aberta e sem terminal podia ficar esperando, nas versões antigas).
    pub entrada: Option<String>,
    pub pasta: PathBuf,
    pub env: Vec<(String, String)>,
    /// O arquivo onde o programa deixa a resposta final (o `--output-last-message` do Codex).
    pub saida_em: Option<PathBuf>,
    pub formato: Formato,
    /// O arquivo das regras do `agy` desta chamada (o `--settings`), apagado no fim.
    pub regras: Option<PathBuf>,
    /// O modelo pedido (o `-m` do Codex, o `--model` do `agy`; `None`: o padrão do programa): entra na mensagem de
    /// modelo não achado.
    pub modelo: Option<String>,
    /// A API da chamada (o Nemotron e as cadastradas): o Codex apontado para ela; os erros são os dela.
    pub api: Option<Api>,
}

/// A API de uma IA pelo Codex CLI (o Nemotron e as cadastradas): o provedor e o que as mensagens dizem dela.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Api {
    /// O id do provedor no Codex (`nvidia`, ou o id da cadastrada).
    pub id: String,
    /// O nome que vai ao Codex (sem espaço nem aspas).
    pub nome_do_codex: String,
    /// O nome que aparece nas mensagens ("NVIDIA", "DeepSeek").
    pub nome: String,
    pub url: String,
    /// A variável de ambiente da chave (só o nome: o valor o Codex lê do ambiente herdado).
    pub variavel: String,
    /// As imagens dadas vão anexadas (`--image`).
    pub imagens: bool,
}

impl Api {
    /// A da NVIDIA (o Nemotron).
    pub fn nvidia() -> Api {
        let p = ajustes::PROVEDOR_NVIDIA;
        Api { id: p.id.into(), nome_do_codex: p.nome.into(), nome: p.nome.into(), url: p.url.into(), variavel: p.variavel.into(), imagens: true }
    }

    /// A de uma IA cadastrada.
    pub fn da_propria(p: &ajustes::IaPropria, nome: &str) -> Api {
        Api { id: p.id.clone(), nome_do_codex: p.nome_do_codex(), nome: nome.to_string(), url: p.url.trim().to_string(), variavel: p.variavel.trim().to_string(), imagens: p.imagens }
    }

    pub fn provedor(&self) -> Provedor<'_> {
        Provedor { id: &self.id, nome: &self.nome_do_codex, url: &self.url, variavel: &self.variavel }
    }
}

/// Como a resposta vem na saída padrão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formato {
    /// O texto da resposta (o Codex e o Gemini CLI).
    Texto,
    /// Um objeto JSON com `status` e `response` (o `agy --output-format json`); se não for JSON, o texto.
    Json,
    /// Um evento JSON por linha (o `agy --output-format stream-json`).
    StreamJson,
}

/// Como terminou.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fim {
    Resposta(String),
    /// O programa está instalado, mas sem login.
    SemLogin,
    Erro(String),
    TempoEsgotado,
    Cancelado,
}

/// O começo do que vai ao outro programa (em inglês: é para a outra IA).
const PREAMBULO: &str = "You are helping another AI assistant (Claude Code) that is working in this folder. Answer its request below in plain text. Read whatever you need, but do not modify any files and do not run commands that change anything.";

/// O que o `agy` precisa saber a mais: o que ele pode usar (o resto é negado).
#[cfg(windows)]
const PREAMBULO_AGY: &str = "Read files with read_file. Terminal access is limited to simple read-only listing and search commands, without pipes, redirection or subexpressions (for example: Get-ChildItem -Recurse -Name, or Select-String -Path *.rs -Pattern TODO); anything else is denied.";
#[cfg(not(windows))]
const PREAMBULO_AGY: &str = "Read files with read_file. Terminal access is limited to simple read-only listing and search commands, without redirection or subexpressions (for example: ls -R, or grep -rn TODO src); anything else is denied.";

/// Os comandos que o `agy` pode rodar sem pedir: os de listar e procurar. No Windows a regra é a linha inteira (uma
/// regex), sem os caracteres que encadeiam ou rodam outro comando; no Linux e no macOS a regra é o começo do comando,
/// palavra por palavra (e o que vem depois de um `|` ou `;` é conferido de novo).
#[cfg(windows)]
fn comandos_liberados_do_agy() -> Vec<String> {
    vec![r"command(regex:(Get-ChildItem|gci|dir|ls|tree|Get-Location|pwd|Select-String|findstr)( [^;&|<>`$(){}@
]*)?)".to_string()]
}
#[cfg(not(windows))]
fn comandos_liberados_do_agy() -> Vec<String> {
    ["ls", "pwd", "tree", "grep"].iter().map(|c| format!("command({c})")).collect()
}

/// As regras do `agy` desta chamada (o `--settings`): a escrita de arquivos, os comandos fora do sandbox, a web e o MCP
/// negados; só os comandos de listar e procurar liberados.
pub fn permissoes_do_agy() -> Value {
    serde_json::json!({
        "permissions": {
            "allow": comandos_liberados_do_agy(),
            "deny": ["write_file(*)", "unsandboxed(*)", "read_url(*)", "execute_url(*)", "mcp(*)"],
        }
    })
}

/// O texto do `-p` do Gemini: ele junta o que veio pela entrada padrão antes deste texto.
pub const PROMPT_GEMINI: &str = "Answer the request given above.";

/// Um `-c chave=valor` do Codex. O Codex lê o valor como TOML e, se não for TOML válido, usa o texto como está
/// (`codex exec --help`): um valor simples (letras, números, `_ . / : -`, que não seja `true`, `false`, `inf`, `nan` nem
/// comece com número) vai sem aspas, porque as aspas não passam inteiras pelo cmd.exe do `codex.cmd` do npm (conferido
/// rodando de verdade: a chamada saía sem escrever nada); o resto vai como texto TOML entre aspas, com `\` e `"`
/// escapados.
pub fn config_do_codex(chave: &str, valor: &str) -> String {
    let simples = valor.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && valor.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | ':' | '-'))
        && !["true", "false", "inf", "nan"].contains(&valor);
    if simples {
        return format!("{chave}={valor}");
    }
    let mut v = String::with_capacity(valor.len() + 2);
    for c in valor.chars() {
        match c {
            '\\' => v.push_str("\\\\"),
            '"' => v.push_str("\\\""),
            c if c.is_control() => v.push_str(&format!("\\u{:04X}", c as u32)),
            c => v.push(c),
        }
    }
    format!("{chave}=\"{v}\"")
}

/// As opções do Codex que o apontam para uma API ([`Provedor::opcoes`], cada uma num `-c`) e o modelo (`-m`). Cada
/// opção e cada valor é um argumento separado (sem shell).
pub fn args_do_provedor(p: &Provedor, modelo: &str) -> Vec<String> {
    let mut a = Vec::new();
    for (k, v) in p.opcoes() {
        a.push("-c".to_string());
        a.push(config_do_codex(&k, &v));
    }
    a.extend(["-m".to_string(), modelo.to_string()]);
    a
}

/// O `codex.exe` de verdade por trás do `codex.cmd` (ou `.ps1`, `.bat`) que o npm deixa na pasta global: o mesmo que o
/// `codex.js` do pacote acha (`node_modules/@openai/codex/node_modules/@openai/codex-win32-<arq>/vendor/<alvo>/bin`, ou o
/// `vendor` do próprio pacote). Rodado direto, os argumentos não passam pelo cmd.exe nem pelo node. Devolve o programa e
/// a raiz do pacote (o `CODEX_MANAGED_PACKAGE_ROOT` que o `codex.js` passa); sem achar, `None` (fica o `.cmd`).
pub fn codex_nativo(programa: &Path) -> Option<(PathBuf, PathBuf)> {
    let script = programa.extension().is_some_and(|e| ["cmd", "bat", "ps1"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    if !script {
        return None;
    }
    let raiz = programa.parent()?.join("node_modules").join("@openai").join("codex");
    let alvos: [(&str, &str); 2] = [("codex-win32-x64", "x86_64-pc-windows-msvc"), ("codex-win32-arm64", "aarch64-pc-windows-msvc")];
    // a arquitetura deste programa primeiro (no Windows ARM, um app x64 roda emulado, e o codex de ARM também serve)
    let ordem: Vec<(&str, &str)> = if cfg!(target_arch = "aarch64") { alvos.iter().rev().copied().collect() } else { alvos.to_vec() };
    ordem
        .iter()
        .flat_map(|(pacote, alvo)| {
            let no_pacote = raiz.join("node_modules").join("@openai").join(pacote).join("vendor").join(alvo).join("bin").join("codex.exe");
            [no_pacote, raiz.join("vendor").join(alvo).join("bin").join("codex.exe")]
        })
        .find(|f| f.is_file())
        .map(|f| (f, raiz))
}

/// Monta o comando de uma chamada (`tempo_maximo`: o da chamada, que o `agy` também recebe, um pouco menor). Dos
/// `ajustes` vêm o modelo escolhido de cada IA (o `-m` do Codex no ChatGPT, o `--model` do `agy` no Gemini; sem
/// escolha, nenhum) e, no Nemotron e nas cadastradas, a API. Os caminhos que não existem são recusados (o Claude pode
/// corrigir).
pub fn montar(ia: Ia, programa: &Path, pedido: &Pedido, pasta: &Path, tmp: &Path, tempo_maximo: Duration, ajustes: &Ajustes) -> Result<Comando, String> {
    let prompt = pedido.prompt.trim();
    if prompt.is_empty() {
        return Err(tr!("o pedido (prompt) está vazio").into());
    }
    let (modelo, api) = match ia {
        Ia::Chatgpt => (ajustes.modelo_chatgpt().map(String::from), None),
        Ia::Gemini => (ajustes.modelo_gemini().map(String::from), None),
        Ia::Nemotron => (Some(ajustes.modelo_nemotron().to_string()), Some(Api::nvidia())),
        Ia::Propria(_) => {
            let p = ajustes.propria(ia).ok_or_else(|| trf!("a IA {ia} não está mais cadastrada no Bullpen", ia = ia.chave()))?;
            p.conferir().map_err(|e| trf!("o cadastro de {ia} não vale: {e}. Para mudar: Configurações > Outras IAs > Suas IAs, no Bullpen.", ia = ajustes.nome(ia), e))?;
            (Some(p.modelo.trim().to_string()), Some(Api::da_propria(p, ajustes.nome(ia))))
        }
    };
    if let Some(m) = &modelo
        && !ajustes::modelo_valido(m)
    {
        return Err(trf!("o modelo do {ia} não é válido: {modelo}. Para mudar: Configurações > Outras IAs > {ia}, no Bullpen.", ia = ajustes.nome(ia), modelo = m));
    }
    let mut caminhos: Vec<PathBuf> = Vec::new();
    for c in pedido.caminhos.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
        let p = Path::new(c);
        let abs = if p.is_absolute() { p.to_path_buf() } else { pasta.join(p) };
        if !abs.exists() {
            return Err(trf!("não achei o caminho {caminho}", caminho = abs.display()));
        }
        if !caminhos.contains(&abs) {
            caminhos.push(abs);
        }
    }
    let mut entrada = format!("{PREAMBULO}\n\n{prompt}\n");
    if !caminhos.is_empty() {
        entrada.push_str("\nFiles and folders to read for context:\n");
        for c in &caminhos {
            entrada.push_str(&format!("- {}{}\n", c.display(), if c.is_dir() { " (folder)" } else { "" }));
        }
    }
    let texto = |p: &Path| p.to_string_lossy().into_owned();
    // o Gemini (pelos dois programas) só lê dentro da pasta e das incluídas: as pastas de fora (a de um arquivo de fora)
    // entram com a opção de cada um
    let de_fora = || {
        let base = std::fs::canonicalize(pasta).unwrap_or_else(|_| pasta.to_path_buf());
        let mut v: Vec<PathBuf> = Vec::new();
        for c in &caminhos {
            if std::fs::canonicalize(c).unwrap_or_else(|_| c.clone()).starts_with(&base) {
                continue;
            }
            let d = if c.is_dir() { c.clone() } else { c.parent().map(Path::to_path_buf).unwrap_or_else(|| c.clone()) };
            if !v.contains(&d) {
                v.push(d);
            }
        }
        v
    };
    let cli = Cli::do_caminho(ia, programa);
    let mut c = Comando { ia, programa: programa.to_path_buf(), cli, args: Vec::new(), entrada: None, pasta: pasta.to_path_buf(), env: Vec::new(), saida_em: None, formato: Formato::Texto, regras: None, modelo, api };
    match cli {
        Cli::Codex => {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let _ = std::fs::create_dir_all(tmp);
            let saida = tmp.join(format!("codex-{}-{}.txt", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
            let mut a = vec!["exec".to_string()];
            // as imagens vão anexadas (numa API, só se o modelo entende imagens); o --image aceita vários valores, então
            // vem antes das outras opções
            if c.api.as_ref().is_none_or(|api| api.imagens) {
                for img in caminhos.iter().filter(|c| eh_imagem(c)) {
                    a.extend(["--image".to_string(), texto(img)]);
                }
            }
            a.extend(["--sandbox", "read-only", "--skip-git-repo-check"].map(String::from));
            match (&c.api, &c.modelo) {
                // o Nemotron e as cadastradas: o mesmo Codex, sem guardar a sessão em disco, com o provedor da API e o
                // modelo só desta chamada
                (Some(api), Some(m)) => {
                    a.push("--ephemeral".to_string());
                    a.extend(args_do_provedor(&api.provedor(), m));
                }
                // o ChatGPT com um modelo escolhido
                (None, Some(m)) => a.extend(["-m".to_string(), m.clone()]),
                _ => {}
            }
            // o codex.cmd do npm: o codex.exe dele direto, com o que o codex.js passaria no ambiente
            if let Some((exe, raiz)) = codex_nativo(programa) {
                c.programa = exe;
                c.env.push(("CODEX_MANAGED_PACKAGE_ROOT".to_string(), texto(&raiz)));
                c.env.push(("CODEX_MANAGED_BY_NPM".to_string(), "1".to_string()));
            }
            a.extend(["--cd".to_string(), texto(pasta), "--output-last-message".to_string(), texto(&saida), "-".to_string()]);
            (c.args, c.entrada, c.saida_em) = (a, Some(entrada), Some(saida));
        }
        Cli::GeminiCli => {
            for d in de_fora() {
                c.args.extend(["--include-directories".to_string(), texto(&d)]);
            }
            c.args.extend(["--approval-mode", "default", "-p", PROMPT_GEMINI].map(String::from));
            c.entrada = Some(entrada);
            // sem login, o Gemini CLI abriria o navegador sozinho: assim ele só falha (e a ferramenta avisa)
            c.env.push(("NO_BROWSER".to_string(), "true".to_string()));
        }
        Cli::Antigravity => {
            for d in de_fora() {
                c.args.extend(["--add-dir".to_string(), texto(&d)]);
            }
            // o plan (sem ele, o agy fora do terminal entra no auto, que edita e roda comandos), o --sandbox (restringe
            // o terminal) e as regras desta chamada (ver o começo do arquivo); nunca o --dangerously-skip-permissions: o
            // que pedir aprovação é negado e o agy segue. O tempo do agy acaba um pouco antes do daqui (que é quem
            // garante: encerra pelo PID)
            static SEQ_AGY: AtomicU64 = AtomicU64::new(0);
            let _ = std::fs::create_dir_all(tmp);
            let regras = tmp.join(format!("agy-regras-{}-{}.json", std::process::id(), SEQ_AGY.fetch_add(1, Ordering::Relaxed)));
            std::fs::write(&regras, permissoes_do_agy().to_string()).map_err(|e| trf!("não consegui gravar as regras do agy: {e}", e))?;
            c.args.extend(["--mode", "plan", "--sandbox", "--settings"].map(String::from));
            c.args.push(texto(&regras));
            // o modelo escolhido (o esforço faz parte do id)
            if let Some(m) = &c.modelo {
                c.args.extend(["--model".to_string(), m.clone()]);
            }
            c.args.push("--print-timeout".to_string());
            c.args.push(format!("{}s", tempo_do_agy(tempo_maximo)));
            entrada = entrada.replacen(PREAMBULO, &format!("{PREAMBULO} {PREAMBULO_AGY}"), 1);
            c.regras = Some(regras);
            if pedido_no_argumento(programa, &c.args, &entrada) {
                c.args.extend(["--output-format", "json", "-p"].map(String::from));
                c.args.push(entrada);
                c.formato = Formato::Json;
            } else {
                c.args.extend(["--input-format", "stream-json", "--output-format", "stream-json"].map(String::from));
                c.entrada = Some(format!("{}\n", serde_json::json!({"event": "user", "message": {"content": entrada}})));
                c.formato = Formato::StreamJson;
            }
            // sem se atualizar no meio da chamada e sem as cores do terminal
            c.env.extend([("AGY_CLI_DISABLE_AUTO_UPDATE", "true"), ("NO_COLOR", "1")].map(|(k, v)| (k.to_string(), v.to_string())));
        }
    }
    Ok(c)
}

/// O `--print-timeout` do `agy`, em segundos: um pouco menos que o tempo máximo da chamada (nunca 0, que é sem limite).
pub fn tempo_do_agy(tempo_maximo: Duration) -> u64 {
    let s = tempo_maximo.as_secs();
    s.saturating_sub((s / 20).max(5)).max(1)
}

/// O pedido do `agy` pode ir no `-p`? Só se a linha de comando inteira couber no [`MAX_LINHA_DE_COMANDO`] e se o
/// programa abrir direto: um `.cmd`/`.bat` passa pelo cmd.exe (que não aceita quebra de linha num argumento) e um
/// `.ps1` pelo PowerShell.
pub fn pedido_no_argumento(programa: &Path, args: &[String], pedido: &str) -> bool {
    let script = programa.extension().is_some_and(|e| ["cmd", "bat", "ps1"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    // cada aspa e cada barra pode virar duas no escape; mais as aspas e o espaço de cada argumento
    let custo = |t: &str| t.encode_utf16().count() + t.chars().filter(|c| *c == '"' || *c == '\\').count() + 3;
    let linha = custo(&programa.to_string_lossy()) + args.iter().map(|a| custo(a)).sum::<usize>() + custo("-p") + custo(pedido);
    !script && linha <= MAX_LINHA_DE_COMANDO
}

pub(crate) fn eh_imagem(p: &Path) -> bool {
    p.is_file() && p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"))
}

/// O processo do sistema para o programa: o `.ps1` do npm pelo Windows PowerShell; o resto direto (o `.cmd` e o `.bat`,
/// o Rust passa pelo cmd.exe com os argumentos escapados).
fn processo(programa: &Path, args: &[String]) -> Command {
    let ps1 = programa.extension().is_some_and(|e| e.eq_ignore_ascii_case("ps1"));
    if cfg!(windows) && ps1 {
        let raiz = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let mut c = Command::new(raiz.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        c.args(["-NoProfile", "-NonInteractive", "-File"]).arg(programa).args(args);
        c
    } else {
        let mut c = Command::new(programa);
        c.args(args);
        c
    }
}

/// Lê uma saída numa thread (sem travar o programa com o tubo cheio); o resultado chega pelo canal.
fn ler_em_fundo(r: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut guardado = Vec::new();
        if let Some(mut r) = r {
            let mut buf = [0u8; 16 * 1024];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let cabe = MAX_SAIDA.saturating_sub(guardado.len()).min(n);
                guardado.extend_from_slice(&buf[..cabe]);
            }
        }
        let _ = tx.send(guardado);
    });
    rx
}

/// O que o programa deixou, quando saiu sozinho (sem ser encerrado).
#[derive(Clone, Debug, Default)]
pub struct Saidas {
    /// Saiu com sucesso.
    pub ok: bool,
    /// O código de saída (`None`: sem código, encerrado por sinal).
    pub codigo: Option<i32>,
    /// A saída padrão, sem as cores do terminal.
    pub stdout: String,
    pub stderr: String,
    /// O conteúdo do [`Comando::saida_em`] (a resposta final do Codex), se ele deixou.
    pub do_arquivo: Option<String>,
}

/// Roda o comando até o fim, o tempo máximo ou o cancelamento.
pub fn rodar(c: &Comando, limite: Duration, cancelado: &AtomicBool) -> Fim {
    match executar(c, limite, cancelado) {
        Ok(s) => interpretar(c, &s),
        Err(fim) => fim,
    }
}

/// Roda o comando e devolve o que ele deixou; encerrado (tempo máximo ou cancelado) ou sem abrir, o [`Fim`] disso.
pub fn executar(c: &Comando, limite: Duration, cancelado: &AtomicBool) -> Result<Saidas, Fim> {
    let inicio = Instant::now();
    let mut cmd = processo(&c.programa, &c.args);
    cmd.current_dir(&c.pasta).stdin(if c.entrada.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in &c.env {
        cmd.env(k, v);
    }
    grupo::preparar(&mut cmd);
    let mut filho = match cmd.spawn() {
        Ok(f) => f,
        Err(e) => return Err(Fim::Erro(trf!("não consegui abrir o {programa}: {e}", programa = c.programa.display(), e))),
    };
    let g = grupo::Grupo::novo(&filho);
    if let (Some(mut si), Some(entrada)) = (filho.stdin.take(), c.entrada.clone()) {
        // fechar a entrada (o fim da thread) é o que diz ao programa que o pedido acabou
        thread::spawn(move || {
            let _ = si.write_all(entrada.as_bytes());
        });
    }
    let (out, err) = (ler_em_fundo(filho.stdout.take()), ler_em_fundo(filho.stderr.take()));
    let receber = |rx: &mpsc::Receiver<Vec<u8>>| rx.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    let parar = |filho: &mut Child, fim: Fim| {
        g.encerrar(filho);
        let _ = filho.wait();
        let _ = (receber(&out), receber(&err));
        if let Some(s) = &c.saida_em {
            let _ = std::fs::remove_file(s);
        }
        if let Some(r) = &c.regras {
            let _ = std::fs::remove_file(r);
        }
        fim
    };
    let status = loop {
        match filho.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if cancelado.load(Ordering::SeqCst) {
            return Err(parar(&mut filho, Fim::Cancelado));
        }
        if inicio.elapsed() >= limite {
            return Err(parar(&mut filho, Fim::TempoEsgotado));
        }
        thread::sleep(Duration::from_millis(40));
    };
    // o programa saiu: o que ficou dele (um filho esquecido) sai também, e os tubos fecham
    g.encerrar_restos();
    if let Some(r) = &c.regras {
        let _ = std::fs::remove_file(r);
    }
    let (stdout, stderr) = (limpar(&String::from_utf8_lossy(&receber(&out))), limpar(&String::from_utf8_lossy(&receber(&err))));
    let do_arquivo = c.saida_em.as_ref().and_then(|s| {
        let t = std::fs::read_to_string(s).ok();
        let _ = std::fs::remove_file(s);
        t
    });
    Ok(Saidas { ok: status.is_some_and(|s| s.success()), codigo: status.and_then(|s| s.code()), stdout, stderr, do_arquivo })
}

/// O [`Fim`] do que o programa deixou: a resposta, a falta de login ou o erro (com o detalhe).
pub fn interpretar(c: &Comando, s: &Saidas) -> Fim {
    let (ok, stdout, stderr, do_arquivo) = (s.ok, &s.stdout, &s.stderr, s.do_arquivo.clone());
    let lida = match c.formato {
        Formato::Texto => Lida::Resposta(do_arquivo.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| stdout.trim().to_string())),
        Formato::Json => ler_json(stdout),
        Formato::StreamJson => ler_stream_json(stdout),
    };
    let (resposta, erro_do_programa) = match lida {
        Lida::Resposta(t) => (t, None),
        Lida::Erro(e) => (String::new(), Some(e)),
    };
    if ok && !resposta.is_empty() {
        return Fim::Resposta(resposta);
    }
    // a saída em JSON pode repetir o pedido (que pode falar de login): só o erro que o programa deu e o stderr
    let texto_da_saida = if c.formato == Formato::Texto { stdout.as_str() } else { "" };
    let tudo = format!("{}\n{texto_da_saida}\n{stderr}", erro_do_programa.as_deref().unwrap_or(""));
    if let Some(api) = &c.api {
        // a API pelo Codex: a chave, o modelo ou o limite (o login do Codex não conta aqui)
        let modelo = c.modelo.as_deref().unwrap_or(ajustes::MODELO_NEMOTRON_PADRAO);
        let nvidia = c.ia == Ia::Nemotron;
        match erro_da_api(&tudo) {
            Some(ErroApi::Chave) => return Fim::SemLogin,
            Some(ErroApi::Modelo) if nvidia => {
                return Fim::Erro(trf!("a NVIDIA não achou o modelo {modelo} (ou não aceitou o pedido do Codex, que usa o Responses API). Confira o modelo em Configurações > Outras IAs > Nemotron, no Bullpen.", modelo));
            }
            Some(ErroApi::Modelo) => {
                return Fim::Erro(trf!(
                    "o {servico} não achou o modelo {modelo} ou não oferece a Responses API, que o Codex usa (404). Confira o endereço e o modelo em Configurações > Outras IAs > Suas IAs, no Bullpen.",
                    servico = api.nome,
                    modelo
                ));
            }
            Some(ErroApi::Limite) if nvidia => return Fim::Erro(tr!("a API da NVIDIA recusou por excesso de pedidos (429: o limite da sua conta). Espere um pouco e tente de novo.").to_string()),
            Some(ErroApi::Limite) => return Fim::Erro(trf!("o {servico} recusou por excesso de pedidos (429: o limite da sua conta). Espere um pouco e tente de novo.", servico = api.nome)),
            None => {}
        }
    } else if parece_sem_login(c.cli, &tudo) {
        return Fim::SemLogin;
    }
    // o detalhe vai ao Claude e ao registro: nada que pareça uma chave
    let stderr = esconder_chaves(stderr);
    let stdout = esconder_chaves(stdout);
    let erro_do_programa = erro_do_programa.map(|e| esconder_chaves(&e));
    let detalhe = cauda(match &erro_do_programa {
        Some(e) if !e.trim().is_empty() => e,
        _ if !stderr.trim().is_empty() => &stderr,
        // os eventos do stream-json (com o pedido de volta) não dizem nada à pessoa
        _ if c.formato != Formato::StreamJson => &stdout,
        _ => "",
    });
    if ok && erro_do_programa.is_none() {
        if c.cli == Cli::Antigravity && stdout.trim().is_empty() && stderr.trim().is_empty() {
            // as versões antigas do agy, sem terminal, saíam sem escrever nada
            return Fim::Erro(tr!("o Antigravity CLI terminou sem escrever nada; atualize o agy (rode `agy update` ou o instalador de novo)").to_string());
        }
        if c.cli == Cli::Codex && stdout.trim().is_empty() && stderr.trim().is_empty() {
            // saiu bem sem resposta e sem erro (como o codex.cmd com aspas que o cmd.exe estragou): nunca uma resposta vazia
            return Fim::Erro(tr!("o Codex CLI terminou sem escrever nada (nem resposta nem erro)").to_string());
        }
        return Fim::Erro(if detalhe.is_empty() { tr!("o programa terminou sem resposta").to_string() } else { trf!("o programa terminou sem resposta: {detalhe}", detalhe) });
    }
    if ok {
        return Fim::Erro(trf!("o {cli} não conseguiu responder: {detalhe}", cli = c.cli.nome(), detalhe));
    }
    let codigo = s.codigo.map(|c| c.to_string()).unwrap_or_else(|| "?".into());
    Fim::Erro(trf!("o {cli} saiu com erro ({codigo}): {detalhe}", cli = c.cli.nome(), codigo, detalhe))
}

/// O que se leu da saída JSON do `agy`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lida {
    /// A resposta (vazia se não veio nenhuma).
    Resposta(String),
    /// O `agy` disse que não deu certo (o `error` dele, ou o `status`).
    Erro(String),
}

/// Os `status` do `agy` que querem dizer que a chamada não deu certo (o `RUNNING` e o `WAITING` são de quem ainda não
/// acabou).
const STATUS_DE_ERRO: [&str; 4] = ["ERROR", "CANCELED", "INTERRUPTED", "INVALID"];

/// O texto do `error` de um objeto (um texto, ou um objeto com `message`).
fn erro_do_objeto(v: &Value) -> Option<String> {
    match v.get("error")? {
        Value::String(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
        Value::Object(o) => o.get("message").and_then(Value::as_str).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).or_else(|| Some(Value::Object(o.clone()).to_string())),
        _ => None,
    }
}

/// O resultado de um objeto com `status` (o JSON do `agy -p`, ou o último evento do `stream-json`).
fn do_status(v: &Value) -> Option<Lida> {
    let status = v.get("status").and_then(Value::as_str)?.to_ascii_uppercase();
    if STATUS_DE_ERRO.contains(&status.as_str()) {
        return Some(Lida::Erro(erro_do_objeto(v).unwrap_or_else(|| trf!("o agy terminou com o status {status}", status))));
    }
    if status == "SUCCESS" {
        return Some(Lida::Resposta(v.get("response").or_else(|| v.get("result")).and_then(Value::as_str).unwrap_or("").trim().to_string()));
    }
    None
}

/// A saída do `agy --output-format json`: o `response` se o `status` for `SUCCESS`; senão o `error`. Se não for JSON
/// (uma versão que não conhece a opção), a saída é a resposta.
pub fn ler_json(saida: &str) -> Lida {
    let t = saida.trim();
    // o objeto inteiro, ou a última linha que é um objeto (se algo veio antes dele)
    let objeto = serde_json::from_str::<Value>(t).ok().filter(Value::is_object).or_else(|| t.lines().rev().find_map(|l| serde_json::from_str::<Value>(l.trim()).ok().filter(Value::is_object)));
    match objeto {
        Some(v) => do_status(&v).unwrap_or_else(|| match erro_do_objeto(&v) {
            Some(e) => Lida::Erro(e),
            None => Lida::Resposta(v.get("response").and_then(Value::as_str).unwrap_or("").trim().to_string()),
        }),
        None => Lida::Resposta(t.to_string()),
    }
}

/// O texto de uma mensagem: um texto, ou uma lista de partes (`{"type": "text", "text": …}` ou textos).
fn texto_da_mensagem(v: &Value) -> Option<String> {
    let t = match v {
        Value::String(t) => t.clone(),
        Value::Array(partes) => partes.iter().filter_map(|p| p.as_str().or_else(|| p.get("text").and_then(Value::as_str))).collect::<Vec<_>>().join(""),
        Value::Object(_) => return v.get("content").or_else(|| v.get("text")).and_then(texto_da_mensagem),
        _ => return None,
    };
    Some(t).filter(|t| !t.trim().is_empty())
}

/// A saída do `agy --output-format stream-json` (um evento por linha; o formato dos eventos não está documentado em
/// detalhe, então a leitura é cuidadosa): o último evento com `status` (de quem acabou) decide; sem o texto nele, o
/// último `response`/`result`; senão a última mensagem inteira que não é do usuário; senão os pedaços (`delta`) juntos;
/// senão o último `error`. Nada disso: a resposta vazia.
pub fn ler_stream_json(saida: &str) -> Lida {
    let eventos: Vec<Value> = saida.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).filter(Value::is_object).collect();
    // o 1.5.26 manda o fim como {"event":"result","result":{"status":…,"response":…}}
    let dentro = |v: &Value| v.get("result").filter(|r| r.is_object()).and_then(do_status);
    if let Some(l) = eventos.iter().rev().find_map(|v| dentro(v).or_else(|| do_status(v))) {
        // um SUCCESS sem o texto: a resposta pode estar nos eventos de antes
        if !matches!(&l, Lida::Resposta(t) if t.is_empty()) {
            return l;
        }
    }
    if let Some(t) = eventos.iter().rev().find_map(|v| v.get("response").or_else(|| v.get("result")).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())) {
        return Lida::Resposta(t.to_string());
    }
    let tipo = |v: &Value| ["event", "type", "role"].iter().filter_map(|k| v.get(*k).and_then(Value::as_str)).collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    let do_usuario = |v: &Value| tipo(v).contains("user") || v.get("message").and_then(|m| m.get("role")).and_then(Value::as_str) == Some("user");
    let pedaco = |v: &Value| tipo(v).contains("delta") || tipo(v).contains("chunk");
    let mensagem = |v: &Value| v.get("message").or_else(|| v.get("content")).or_else(|| v.get("text")).and_then(texto_da_mensagem);
    if let Some(t) = eventos.iter().rev().filter(|v| !do_usuario(v) && !pedaco(v)).find_map(mensagem) {
        return Lida::Resposta(t.trim().to_string());
    }
    let pedacos: String = eventos.iter().filter(|v| !do_usuario(v) && pedaco(v)).filter_map(|v| v.get("delta").or_else(|| v.get("text")).or_else(|| v.get("content")).and_then(texto_da_mensagem)).collect();
    if !pedacos.trim().is_empty() {
        return Lida::Resposta(pedacos.trim().to_string());
    }
    match eventos.iter().rev().find_map(erro_do_objeto) {
        Some(e) => Lida::Erro(e),
        None => Lida::Resposta(String::new()),
    }
}

/// O fim de uma saída (o erro costuma estar nas últimas linhas).
fn cauda(s: &str) -> String {
    let s = s.trim();
    let n = s.chars().count();
    if n <= 1500 { s.to_string() } else { format!("…{}", s.chars().skip(n - 1500).collect::<String>()) }
}

/// Tira as sequências de cor do terminal (ESC [ … letra) e o retorno de carro.
pub fn limpar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if ('@'..='~').contains(&d) {
                        break;
                    }
                }
            }
            continue;
        }
        if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// A saída diz que falta o login? (Só olhada quando o programa falhou ou não respondeu.)
pub fn parece_sem_login(cli: Cli, texto: &str) -> bool {
    let t = texto.to_lowercase();
    let comuns = [
        "not logged in",
        "please log in",
        "please login",
        "log in again",
        "login required",
        "not authenticated",
        "unauthenticated",
        "401 unauthorized",
        "authentication required",
        "re-authenticate",
        "reauthenticate",
    ];
    let proprios: &[&str] = match cli {
        Cli::Codex => &["codex login", "openai_api_key"],
        Cli::Antigravity => &["sign in", "signed in", "sign-in", "auth required"],
        Cli::GeminiCli => &["auth method", "gemini_api_key", "google_genai_use", "authorization code", "authorize this app"],
    };
    comuns.iter().chain(proprios).any(|a| t.contains(a))
}

/// O que deu errado na API (da NVIDIA ou de uma cadastrada), lido no texto que o Codex escreveu quando falhou.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErroApi {
    /// 401/403, chave que falta ou não vale.
    Chave,
    /// 404: o modelo não existe (ou a URL não tem o que o Codex pede: o Responses API).
    Modelo,
    /// 429: excesso de pedidos.
    Limite,
}

/// O número aparece sozinho no texto (sem outro dígito colado)?
pub(crate) fn tem_numero(t: &str, n: &str) -> bool {
    t.match_indices(n).any(|(i, _)| {
        let antes = t[..i].chars().next_back();
        let depois = t[i + n.len()..].chars().next();
        !antes.is_some_and(|c| c.is_ascii_digit()) && !depois.is_some_and(|c| c.is_ascii_digit())
    })
}

/// O erro da API no texto (sem diferença de maiúsculas): a chave (401, 403, "unauthorized", "invalid api key", a
/// variável que falta), o modelo (404, "model not found") ou o limite (429, "rate limit", "too many requests"). Só
/// olhado quando a chamada falhou.
pub fn erro_da_api(texto: &str) -> Option<ErroApi> {
    let t = texto.to_lowercase();
    let algum = |v: &[&str]| v.iter().any(|a| t.contains(a));
    if tem_numero(&t, "401")
        || tem_numero(&t, "403")
        || algum(&[
            "unauthorized",
            "forbidden",
            "invalid api key",
            "invalid_api_key",
            "incorrect api key",
            "api key is invalid",
            "authentication failed",
            "not authenticated",
            "unauthenticated",
            "nvidia_api_key",
            "missing environment variable",
        ])
    {
        return Some(ErroApi::Chave);
    }
    if tem_numero(&t, "404") || algum(&["model not found", "model_not_found", "unknown model"]) {
        return Some(ErroApi::Modelo);
    }
    if tem_numero(&t, "429") || algum(&["rate limit", "rate_limit", "too many requests"]) {
        return Some(ErroApi::Limite);
    }
    None
}

/// Os começos das chaves de API que se conhecem pelo formato: o da NVIDIA (`nvapi-`) e o `sk-` de muitos serviços
/// compatíveis com a API da OpenAI (este só no começo de uma palavra: "task-1" não é chave).
const PREFIXOS_DE_CHAVE: [&str; 2] = ["nvapi-", "sk-"];

/// Troca o que parece uma chave de API (`nvapi-…`, `sk-…`) pelo começo e `***`: o texto de um erro vai ao Claude e ao
/// registro, e a chave nunca. (O valor da variável não é lido: é o formato das chaves.)
pub fn esconder_chaves(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut resto = s;
    loop {
        let baixo = resto.to_ascii_lowercase();
        let achado = PREFIXOS_DE_CHAVE
            .iter()
            .filter_map(|p| {
                baixo.match_indices(p).find(|(i, _)| *p == "nvapi-" || !resto[..*i].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).map(|(i, _)| (i, *p))
            })
            .min_by_key(|(i, _)| *i);
        let Some((i, p)) = achado else { break };
        let depois = &resto[i + p.len()..];
        let fim = depois.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(depois.len());
        out.push_str(&resto[..i]);
        out.push_str(p);
        out.push_str("***");
        resto = &depois[fim..];
    }
    out.push_str(resto);
    out
}

/// A resposta cortada no [`MAX_RESPOSTA`], com aviso quando cortada.
pub fn cortar_resposta(s: &str) -> String {
    let total = s.chars().count();
    if total <= MAX_RESPOSTA {
        return s.to_string();
    }
    format!("{}\n\n{}", crate::cortar(s, MAX_RESPOSTA), trf!("[resposta cortada: tinha {total} caracteres; aqui estão os primeiros {limite}]", total, limite = MAX_RESPOSTA))
}

#[cfg(unix)]
mod grupo {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    /// O programa abre num grupo de processos próprio (o id do grupo é o PID dele): encerrar o grupo leva os filhos.
    pub fn preparar(cmd: &mut Command) {
        cmd.process_group(0);
    }

    pub struct Grupo(i32);

    impl Grupo {
        pub fn novo(f: &Child) -> Grupo {
            Grupo(f.id() as i32)
        }

        pub fn encerrar(&self, f: &mut Child) {
            // SAFETY: kill com o PID do grupo que este processo abriu
            if self.0 <= 0 || unsafe { libc::kill(-self.0, libc::SIGKILL) } != 0 {
                let _ = f.kill();
            }
        }

        pub fn encerrar_restos(&self) {
            if self.0 > 0 {
                // SAFETY: o grupo que este processo abriu; vazio, o kill só falha
                unsafe { libc::kill(-self.0, libc::SIGKILL) };
            }
        }
    }
}

#[cfg(windows)]
mod grupo {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    /// Sem janela de console piscando.
    pub fn preparar(cmd: &mut Command) {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    /// O Job Object do programa (os processos que ele abrir entram junto). Fechado, encerra o que sobrou.
    pub struct Grupo(Option<HANDLE>);

    impl Grupo {
        pub fn novo(f: &Child) -> Grupo {
            // SAFETY: chamadas da API com ponteiros válidos; o handle do processo é do Child, vivo aqui
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Grupo(None);
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const core::ffi::c_void, std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
                if AssignProcessToJobObject(job, f.as_raw_handle() as HANDLE) == 0 {
                    CloseHandle(job);
                    return Grupo(None);
                }
                Grupo(Some(job))
            }
        }

        pub fn encerrar(&self, f: &mut Child) {
            match self.0 {
                // SAFETY: o job criado em `novo`, ainda aberto
                Some(job) if unsafe { TerminateJobObject(job, 1) } != 0 => {}
                _ => {
                    let _ = f.kill();
                }
            }
        }

        pub fn encerrar_restos(&self) {
            if let Some(job) = self.0 {
                // SAFETY: o job criado em `novo`, ainda aberto
                unsafe { TerminateJobObject(job, 0) };
            }
        }
    }

    impl Drop for Grupo {
        fn drop(&mut self) {
            if let Some(job) = self.0.take() {
                // SAFETY: fechado uma vez só
                unsafe { CloseHandle(job) };
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn monta_o_codex_so_leitura_com_o_pedido_na_entrada() {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        std::fs::create_dir_all(pasta.join("src")).unwrap();
        std::fs::write(pasta.join("tela.png"), "x").unwrap();
        let p = Pedido { prompt: "  Revise o diff  ".into(), caminhos: vec!["src".into(), "tela.png".into(), "src".into(), " ".into()] };
        let c = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, &pasta, &dir.path().join("tmp"), Duration::from_secs(600), &Ajustes::default()).unwrap();
        let img = pasta.join("tela.png").to_string_lossy().into_owned();
        let saida = c.saida_em.clone().unwrap().to_string_lossy().into_owned();
        let pasta_s = pasta.to_string_lossy().into_owned();
        assert_eq!(c.args, ["exec", "--image", &img, "--sandbox", "read-only", "--skip-git-repo-check", "--cd", &pasta_s, "--output-last-message", &saida, "-"]);
        let entrada = c.entrada.clone().unwrap();
        assert!(entrada.contains("\n\nRevise o diff\n"));
        assert!(entrada.contains(&format!("- {} (folder)\n", pasta.join("src").display())));
        assert_eq!(entrada.matches("(folder)").count(), 1);
        assert!(c.env.is_empty());
        assert_eq!((c.cli, c.formato), (Cli::Codex, Formato::Texto));
        // dois comandos, dois arquivos de saída
        let d = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, &pasta, &dir.path().join("tmp"), Duration::from_secs(600), &Ajustes::default()).unwrap();
        assert_ne!(c.saida_em, d.saida_em);
    }

    #[test]
    fn monta_o_nemotron_pelo_codex_com_o_provedor_da_nvidia() {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::write(pasta.join("tela.png"), "x").unwrap();
        let p = Pedido { prompt: "Resuma o log".into(), caminhos: vec!["tela.png".into()] };
        let tmp = dir.path().join("tmp");
        let c = montar(Ia::Nemotron, Path::new("/bin/codex"), &p, &pasta, &tmp, Duration::from_secs(600), &Ajustes::default()).unwrap();
        let img = pasta.join("tela.png").to_string_lossy().into_owned();
        let saida = c.saida_em.clone().unwrap().to_string_lossy().into_owned();
        let pasta_s = pasta.to_string_lossy().into_owned();
        // o argv inteiro: o mesmo do ChatGPT (só leitura, a imagem, o pedido pela entrada) com o provedor e o modelo
        assert_eq!(
            c.args,
            [
                "exec",
                "--image",
                &img,
                "--sandbox",
                "read-only",
                "--skip-git-repo-check",
                "--ephemeral",
                "-c",
                "model_provider=nvidia",
                "-c",
                "model_providers.nvidia.name=NVIDIA",
                "-c",
                "model_providers.nvidia.base_url=https://integrate.api.nvidia.com/v1",
                "-c",
                "model_providers.nvidia.env_key=NVIDIA_API_KEY",
                "-c",
                "model_providers.nvidia.wire_api=responses",
                "-c",
                "web_search=disabled",
                "-m",
                "nvidia/nemotron-3.5-super-vl-120b-a12b",
                "--cd",
                &pasta_s,
                "--output-last-message",
                &saida,
                "-"
            ]
        );
        assert_eq!((c.ia, c.cli, c.formato, c.modelo.as_deref()), (Ia::Nemotron, Cli::Codex, Formato::Texto, Some("nvidia/nemotron-3.5-super-vl-120b-a12b")));
        assert!(c.entrada.unwrap().contains("\n\nResuma o log\n"));
        // a chave nunca vai nos argumentos nem no ambiente do comando (o Codex a lê da variável herdada)
        assert!(c.env.is_empty());
        // outro modelo, escolhido nas Configurações
        let c = montar(Ia::Nemotron, Path::new("/bin/codex"), &p, &pasta, &tmp, Duration::from_secs(600), &Ajustes { modelo_nemotron: " moonshotai/kimi-k3.1-pro ".into(), ..Default::default() }).unwrap();
        let i = c.args.iter().position(|a| a == "-m").unwrap();
        assert_eq!(c.args[i + 1], "moonshotai/kimi-k3.1-pro");
        // um modelo com o que o cmd.exe interpretaria: recusado antes de rodar
        let e = montar(Ia::Nemotron, Path::new("/bin/codex"), &p, &pasta, &tmp, Duration::from_secs(600), &Ajustes { modelo_nemotron: "a\" & calc".into(), ..Default::default() }).unwrap_err();
        assert!(e.starts_with("o modelo do Nemotron não é válido"), "{e}");
        // o ChatGPT continua sem nada disso
        let c = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, &pasta, &tmp, Duration::from_secs(600), &Ajustes::default()).unwrap();
        assert!(!c.args.iter().any(|a| a == "-c" || a == "-m" || a == "--ephemeral") && c.modelo.is_none());
    }

    #[test]
    fn o_codex_cmd_do_npm_vira_o_codex_exe_dele() {
        let dir = tempfile::tempdir().unwrap();
        let npm = dir.path().join("npm");
        std::fs::create_dir_all(&npm).unwrap();
        let cmd = npm.join("codex.cmd");
        std::fs::write(&cmd, "x").unwrap();
        let raiz = npm.join("node_modules").join("@openai").join("codex");
        let exe_de = |pacote: &str, alvo: &str| raiz.join("node_modules").join("@openai").join(pacote).join("vendor").join(alvo).join("bin").join("codex.exe");
        // sem o pacote nativo: fica o .cmd
        assert_eq!(codex_nativo(&cmd), None);
        let p = Pedido { prompt: "oi".into(), caminhos: vec![] };
        let c = montar(Ia::Chatgpt, &cmd, &p, dir.path(), &dir.path().join("tmp"), Duration::from_secs(600), &Ajustes::default()).unwrap();
        assert_eq!((c.programa.as_path(), c.env.is_empty()), (cmd.as_path(), true));
        // o arm64 sozinho também serve
        let arm = exe_de("codex-win32-arm64", "aarch64-pc-windows-msvc");
        std::fs::create_dir_all(arm.parent().unwrap()).unwrap();
        std::fs::write(&arm, "x").unwrap();
        assert_eq!(codex_nativo(&cmd), Some((arm.clone(), raiz.clone())));
        // com o x64: o da arquitetura deste programa
        let x64 = exe_de("codex-win32-x64", "x86_64-pc-windows-msvc");
        std::fs::create_dir_all(x64.parent().unwrap()).unwrap();
        std::fs::write(&x64, "x").unwrap();
        let esperado = if cfg!(target_arch = "aarch64") { arm.clone() } else { x64.clone() };
        assert_eq!(codex_nativo(&cmd), Some((esperado.clone(), raiz.clone())));
        // o .ps1 e o .CMD também; um .exe ou o arquivo sem extensão, não
        assert!(codex_nativo(&npm.join("codex.ps1")).is_some() && codex_nativo(&npm.join("CODEX.CMD")).is_some());
        assert_eq!(codex_nativo(&npm.join("codex.exe")), None);
        assert_eq!(codex_nativo(&npm.join("codex")), None);
        // nas duas IAs do Codex: o exe direto, com o ambiente que o codex.js passaria
        for ia in [Ia::Chatgpt, Ia::Nemotron] {
            let c = montar(ia, &cmd, &p, dir.path(), &dir.path().join("tmp"), Duration::from_secs(600), &Ajustes::default()).unwrap();
            assert_eq!(c.programa, esperado);
            assert_eq!(c.env, [("CODEX_MANAGED_PACKAGE_ROOT".to_string(), raiz.to_string_lossy().into_owned()), ("CODEX_MANAGED_BY_NPM".to_string(), "1".to_string())]);
        }
    }

    #[test]
    fn o_codex_que_sai_bem_sem_escrever_nada_e_erro() {
        let dir = tempfile::tempdir().unwrap();
        let mudo = falso(dir.path(), "codex", &["findstr \"^\" > nul", "exit /b 0"], &["cat > /dev/null", "exit 0"]);
        let p = Pedido { prompt: "oi".into(), caminhos: vec![] };
        for ia in [Ia::Chatgpt, Ia::Nemotron] {
            let c = montar(ia, &mudo, &p, dir.path(), &dir.path().join("tmp"), Duration::from_secs(600), &Ajustes::default()).unwrap();
            assert_eq!(rodar(&c, Duration::from_secs(20), &AtomicBool::new(false)), Fim::Erro("o Codex CLI terminou sem escrever nada (nem resposta nem erro)".into()));
        }
    }

    #[test]
    fn o_valor_do_c_e_texto_toml() {
        // simples: sem aspas (o Codex usa o texto quando não é TOML)
        assert_eq!(config_do_codex("a.b", "x"), "a.b=x");
        assert_eq!(config_do_codex("u", "https://h.com/v1"), "u=https://h.com/v1");
        // o que o TOML leria como outra coisa, ou com espaço: TOML entre aspas
        assert_eq!(config_do_codex("k", "true"), "k=\"true\"");
        assert_eq!(config_do_codex("k", "1.5"), "k=\"1.5\"");
        assert_eq!(config_do_codex("k", "a b"), "k=\"a b\"");
        assert_eq!(config_do_codex("k", r#"a"b\c"#), r#"k="a\"b\\c""#);
        assert_eq!(config_do_codex("k", "a\nb"), "k=\"a\\u000Ab\"");
    }

    #[test]
    fn reconhece_os_erros_da_nvidia() {
        use ErroApi::*;
        assert_eq!(erro_da_api("Error: unexpected status 401 Unauthorized: Authentication failed"), Some(Chave));
        assert_eq!(erro_da_api("http 403 FORBIDDEN"), Some(Chave));
        assert_eq!(erro_da_api("Invalid API key provided"), Some(Chave));
        assert_eq!(erro_da_api("Missing environment variable: `NVIDIA_API_KEY`."), Some(Chave));
        assert_eq!(erro_da_api("unexpected status 404 Not Found: Function not found for account"), Some(Modelo));
        assert_eq!(erro_da_api("error: Model not found"), Some(Modelo));
        assert_eq!(erro_da_api("unexpected status 429 Too Many Requests"), Some(Limite));
        assert_eq!(erro_da_api("Rate limit reached, retry later"), Some(Limite));
        // números colados em outros não contam
        assert_eq!(erro_da_api("linha 14010: deu ruim; 4290 tokens"), None);
        assert_eq!(erro_da_api("stream disconnected"), None);
    }

    #[test]
    fn esconde_o_que_parece_uma_chave() {
        assert_eq!(esconder_chaves("Bearer nvapi-AbC_123-xyz recusado"), "Bearer nvapi-*** recusado");
        assert_eq!(esconder_chaves("NVAPI-zz, nvapi-yy."), "nvapi-***, nvapi-***.");
        assert_eq!(esconder_chaves("sem chave aqui"), "sem chave aqui");
        // o sk- dos serviços compatíveis, só no começo de uma palavra
        assert_eq!(esconder_chaves("Incorrect API key provided: sk-abc123XYZ. e task-12 e risk-free"), "Incorrect API key provided: sk-***. e task-12 e risk-free");
        assert_eq!(esconder_chaves("sk-a nvapi-b"), "sk-*** nvapi-***");
    }

    /// Os ajustes com uma IA cadastrada de exemplo (nada de verdade: o endereço é de exemplo).
    fn com_propria(imagens: bool) -> (Ajustes, Ia) {
        let mut p = crate::ajustes::testes::propria_de_teste("exemplo_ex", crate::Modo::Auto);
        p.nome = "Exemplo Serviço".into();
        p.imagens = imagens;
        let a = Ajustes { proprias: vec![p], ..Default::default() };
        (a, Ia::da_chave("exemplo_ex").unwrap())
    }

    #[test]
    fn os_modelos_escolhidos_do_chatgpt_e_do_gemini() {
        let dir = tempfile::tempdir().unwrap();
        let p = Pedido { prompt: "oi".into(), caminhos: vec![] };
        let tmp = dir.path().join("tmp");
        let t = Duration::from_secs(600);
        // sem escolha: nenhum -m (o padrão do Codex) e nenhum --model (o do Antigravity)
        let c = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, dir.path(), &tmp, t, &Ajustes::default()).unwrap();
        assert!(!c.args.iter().any(|a| a == "-m") && c.modelo.is_none());
        let agy = dir.path().join("agy");
        std::fs::write(&agy, "x").unwrap();
        let c = montar(Ia::Gemini, &agy, &p, dir.path(), &tmp, t, &Ajustes::default()).unwrap();
        assert!(!c.args.iter().any(|a| a == "--model"));
        // escolhidos: o -m logo depois do --skip-git-repo-check, sem o provedor de nenhuma API
        let a = Ajustes { modelo_chatgpt: "gpt-6.2-sol".into(), modelo_gemini: " gemini-4-hydrogen-high ".into(), ..Default::default() };
        let c = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, dir.path(), &tmp, t, &a).unwrap();
        let saida = c.saida_em.clone().unwrap().to_string_lossy().into_owned();
        let pasta = dir.path().to_string_lossy().into_owned();
        assert_eq!(c.args, ["exec", "--sandbox", "read-only", "--skip-git-repo-check", "-m", "gpt-6.2-sol", "--cd", &pasta, "--output-last-message", &saida, "-"]);
        assert!(c.api.is_none());
        let c = montar(Ia::Gemini, &agy, &p, dir.path(), &tmp, t, &a).unwrap();
        let i = c.args.iter().position(|x| x == "--model").unwrap();
        assert_eq!(c.args[i + 1], "gemini-4-hydrogen-high");
        assert!(c.args[i - 2] == "--settings" && c.args[i + 2] == "--print-timeout", "{:?}", c.args);
        // pelo Gemini CLI, não (os ids são do agy)
        let c = montar(Ia::Gemini, Path::new("gemini"), &p, dir.path(), &tmp, t, &a).unwrap();
        assert!(!c.args.iter().any(|x| x == "--model" || x == "-m"));
        // um id com o que o cmd.exe interpretaria: recusado antes de rodar
        let ruim = Ajustes { modelo_chatgpt: "gpt\" & calc".into(), modelo_gemini: "a b".into(), ..Default::default() };
        let e = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, dir.path(), &tmp, t, &ruim).unwrap_err();
        assert!(e.starts_with("o modelo do ChatGPT não é válido") && e.contains("Outras IAs > ChatGPT"), "{e}");
        let e = montar(Ia::Gemini, &agy, &p, dir.path(), &tmp, t, &ruim).unwrap_err();
        assert!(e.starts_with("o modelo do Gemini não é válido"), "{e}");
    }

    #[test]
    fn monta_a_cadastrada_pelo_codex_com_o_provedor_dela() {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::write(pasta.join("tela.png"), "x").unwrap();
        let p = Pedido { prompt: "Resuma".into(), caminhos: vec!["tela.png".into()] };
        let tmp = dir.path().join("tmp");
        let (a, ia) = com_propria(false);
        let c = montar(ia, Path::new("/bin/codex"), &p, &pasta, &tmp, Duration::from_secs(600), &a).unwrap();
        let saida = c.saida_em.clone().unwrap().to_string_lossy().into_owned();
        let pasta_s = pasta.to_string_lossy().into_owned();
        // sem entender imagens: a imagem não vai anexada (só o caminho no pedido)
        assert_eq!(
            c.args,
            [
                "exec",
                "--sandbox",
                "read-only",
                "--skip-git-repo-check",
                "--ephemeral",
                "-c",
                "model_provider=exemplo_ex",
                "-c",
                "model_providers.exemplo_ex.name=Exemplo-Servi-o",
                "-c",
                "model_providers.exemplo_ex.base_url=https://api.exemplo.com/v1",
                "-c",
                "model_providers.exemplo_ex.env_key=EXEMPLO_API_KEY",
                "-c",
                "model_providers.exemplo_ex.wire_api=responses",
                "-c",
                "web_search=disabled",
                "-m",
                "exemplo-chat-v2",
                "--cd",
                &pasta_s,
                "--output-last-message",
                &saida,
                "-"
            ]
        );
        assert!(c.entrada.as_deref().unwrap().contains("tela.png"));
        assert_eq!(c.api.as_ref().map(|x| x.nome.as_str()), Some("Exemplo Serviço"));
        assert!(c.env.is_empty());
        // entendendo imagens: --image
        let (a, ia) = com_propria(true);
        let c = montar(ia, Path::new("/bin/codex"), &p, &pasta, &tmp, Duration::from_secs(600), &a).unwrap();
        assert_eq!(&c.args[..3], ["exec", "--image", &pasta.join("tela.png").to_string_lossy()]);
        // o cadastro que não vale (ou que sumiu): recusado antes de rodar
        let mut ruim = a.clone();
        ruim.proprias[0].url = "https://chave@api.exemplo.com".into();
        let e = montar(ia, Path::new("/bin/codex"), &p, &pasta, &tmp, Duration::from_secs(600), &ruim).unwrap_err();
        assert!(e.starts_with("o cadastro de Exemplo Serviço não vale"), "{e}");
        let e = montar(ia, Path::new("/bin/codex"), &p, &pasta, &tmp, Duration::from_secs(600), &Ajustes::default()).unwrap_err();
        assert!(e.contains("não está mais cadastrada"), "{e}");
    }

    #[test]
    fn roda_a_cadastrada_e_traduz_os_erros_da_api_dela() {
        let dir = tempfile::tempdir().unwrap();
        let nao = AtomicBool::new(false);
        let t = Duration::from_secs(20);
        let p = Pedido { prompt: "oi".into(), caminhos: vec![] };
        let (a, ia) = com_propria(false);
        let comando = |nome: &str, linha_cmd: &str, linha_sh: &str| {
            let prog = falso(dir.path(), nome, &["findstr \"^\" > nul", linha_cmd, "exit /b 1"], &["cat > /dev/null", linha_sh, "exit 1"]);
            montar(ia, &prog, &p, dir.path(), &dir.path().join("tmp"), t, &a).unwrap()
        };
        let c = comando("p401", "echo Error: unexpected status 401 Unauthorized 1>&2", "echo 'Error: unexpected status 401 Unauthorized' >&2");
        assert_eq!(rodar(&c, t, &nao), Fim::SemLogin);
        let c = comando("p404", "echo Error: unexpected status 404 Not Found 1>&2", "echo 'Error: unexpected status 404 Not Found' >&2");
        let Fim::Erro(e) = rodar(&c, t, &nao) else { panic!("devia ser erro") };
        assert!(e.contains("Exemplo Serviço") && e.contains("exemplo-chat-v2") && e.contains("Responses API") && e.contains("Suas IAs"), "{e}");
        let c = comando("p429", "echo Error: 429 Too Many Requests 1>&2", "echo 'Error: 429 Too Many Requests' >&2");
        let Fim::Erro(e) = rodar(&c, t, &nao) else { panic!("devia ser erro") };
        assert!(e.starts_with("o Exemplo Serviço recusou por excesso de pedidos (429"), "{e}");
        let c = comando("pout", "echo falhou com sk-segredo123 1>&2", "echo 'falhou com sk-segredo123' >&2");
        let Fim::Erro(e) = rodar(&c, t, &nao) else { panic!("devia ser erro") };
        assert!(e.contains("sk-***") && !e.contains("segredo123"), "{e}");
    }

    #[test]
    fn roda_o_nemotron_e_traduz_os_erros_da_nvidia() {
        let dir = tempfile::tempdir().unwrap();
        let nao = AtomicBool::new(false);
        let t = Duration::from_secs(20);
        let p = Pedido { prompt: "oi".into(), caminhos: vec![] };
        let comando = |nome: &str, linha_cmd: &str, linha_sh: &str| {
            let prog = falso(dir.path(), nome, &["findstr \"^\" > nul", linha_cmd, "exit /b 1"], &["cat > /dev/null", linha_sh, "exit 1"]);
            montar(Ia::Nemotron, &prog, &p, dir.path(), &dir.path().join("tmp"), t, &Ajustes { modelo_nemotron: "nvidia/teste-1".into(), ..Default::default() }).unwrap()
        };
        // a chave: como a falta de login (o servidor diz o que fazer e tira a ferramenta da lista)
        let c = comando("n401", "echo Error: unexpected status 401 Unauthorized 1>&2", "echo 'Error: unexpected status 401 Unauthorized' >&2");
        assert_eq!(rodar(&c, t, &nao), Fim::SemLogin);
        // o modelo: diz qual e onde muda
        let c = comando("n404", "echo Error: unexpected status 404 Not Found 1>&2", "echo 'Error: unexpected status 404 Not Found' >&2");
        let Fim::Erro(e) = rodar(&c, t, &nao) else { panic!("devia ser erro") };
        assert!(e.contains("nvidia/teste-1") && e.contains("Configurações > Outras IAs > Nemotron"), "{e}");
        // o limite
        let c = comando("n429", "echo Error: 429 Too Many Requests 1>&2", "echo 'Error: 429 Too Many Requests' >&2");
        let Fim::Erro(e) = rodar(&c, t, &nao) else { panic!("devia ser erro") };
        assert!(e.contains("429"), "{e}");
        // outro erro: o detalhe, sem a chave
        let c = comando("nout", "echo falhou com nvapi-segredo123 1>&2", "echo 'falhou com nvapi-segredo123' >&2");
        let Fim::Erro(e) = rodar(&c, t, &nao) else { panic!("devia ser erro") };
        assert!(e.contains("nvapi-***") && !e.contains("segredo123"), "{e}");
        // o "codex login" do ChatGPT não vale no Nemotron (não é o login do Codex)
        let c = comando("nlogin", "echo Not logged in. Run codex login 1>&2", "echo 'Not logged in. Run codex login' >&2");
        assert!(matches!(rodar(&c, t, &nao), Fim::Erro(_)));
    }

    #[test]
    fn monta_o_gemini_sem_editar_e_inclui_as_pastas_de_fora() {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        let fora = dir.path().join("logs");
        std::fs::create_dir_all(pasta.join("docs")).unwrap();
        std::fs::create_dir_all(&fora).unwrap();
        std::fs::write(fora.join("a.log"), "x").unwrap();
        std::fs::write(fora.join("b.log"), "x").unwrap();
        let p = Pedido { prompt: "Resuma".into(), caminhos: vec!["docs".into(), fora.join("a.log").to_string_lossy().into(), fora.join("b.log").to_string_lossy().into()] };
        let c = montar(Ia::Gemini, Path::new("gemini"), &p, &pasta, dir.path(), Duration::from_secs(600), &Ajustes::default()).unwrap();
        let fora_s = fora.to_string_lossy().into_owned();
        assert_eq!(c.cli, Cli::GeminiCli);
        assert_eq!(c.args, ["--include-directories", &fora_s, "--approval-mode", "default", "-p", PROMPT_GEMINI]);
        assert_eq!(c.env, [("NO_BROWSER".to_string(), "true".to_string())]);
        assert!(c.saida_em.is_none());
        assert!(c.entrada.unwrap().contains("\n\nResuma\n"));
        assert!(!c.args.iter().any(|a| a == "-y" || a == "--yolo" || a == "yolo" || a == "auto_edit"));
    }

    /// Um pedido com aspas, barras, acentos e quebras de linha (o que o escape do Windows tem de aguentar).
    fn pedido_dificil(n: usize) -> String {
        "Leia \"src\\main.rs\" e diga: é seguro?\n- linha 2\n".repeat(n)
    }

    #[test]
    fn monta_o_agy_curto_no_argumento_em_modo_plan() {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        let fora = dir.path().join("logs");
        std::fs::create_dir_all(pasta.join("docs")).unwrap();
        std::fs::create_dir_all(&fora).unwrap();
        std::fs::write(fora.join("a.log"), "x").unwrap();
        let agy = dir.path().join(if cfg!(windows) { "agy.exe" } else { "agy" });
        let prompt = pedido_dificil(3);
        let p = Pedido { prompt: prompt.clone(), caminhos: vec!["docs".into(), fora.join("a.log").to_string_lossy().into()] };
        let c = montar(Ia::Gemini, &agy, &p, &pasta, dir.path(), Duration::from_secs(600), &Ajustes::default()).unwrap();
        let fora_s = fora.to_string_lossy().into_owned();
        assert_eq!((c.cli, c.formato), (Cli::Antigravity, Formato::Json));
        let regras = c.regras.clone().expect("as regras do agy");
        let regras_s = regras.to_string_lossy().into_owned();
        assert_eq!(c.args, ["--add-dir", &fora_s, "--mode", "plan", "--sandbox", "--settings", &regras_s, "--print-timeout", "570s", "--output-format", "json", "-p", &c.args[12]]);
        // o plan é um comando de barra: nada que desligue a expansão deles
        assert!(!c.args.iter().any(|a| a == "--disable-slash-commands"));
        // as regras gravadas na pasta temporária
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&regras).unwrap()).unwrap();
        assert_eq!(v, permissoes_do_agy());
        // o pedido inteiro no -p (o preâmbulo, o que o agy pode usar, o pedido e os caminhos), e a entrada fechada
        assert!(c.args[12].starts_with(&format!("{PREAMBULO} {PREAMBULO_AGY}")) && c.args[12].contains(prompt.trim()));
        assert!(c.args[12].contains(&format!("- {} (folder)
", pasta.join("docs").display())));
        assert!(c.args[12].contains(&fora.join("a.log").display().to_string()));
        assert_eq!(c.entrada, None);
        assert_eq!(c.pasta, pasta);
        assert!(c.saida_em.is_none());
        assert_eq!(c.env, [("AGY_CLI_DISABLE_AUTO_UPDATE".to_string(), "true".to_string()), ("NO_COLOR".to_string(), "1".to_string())]);
        assert!(!c.args.iter().any(|a| a.contains("dangerously") || a == "auto" || a == "accept-edits" || a == "--approval-mode"));
    }

    #[test]
    fn monta_o_agy_longo_pela_entrada_em_stream_json() {
        let dir = tempfile::tempdir().unwrap();
        let agy = dir.path().join(if cfg!(windows) { "agy.exe" } else { "agy" });
        // um pouco abaixo do limite cabe; acima, vai pela entrada
        let caber = |n: usize| montar(Ia::Gemini, &agy, &Pedido { prompt: pedido_dificil(n), caminhos: vec![] }, dir.path(), dir.path(), Duration::from_secs(600), &Ajustes::default()).unwrap();
        let unidades = pedido_dificil(1).encode_utf16().count() + 3;
        assert_eq!(caber(MAX_LINHA_DE_COMANDO / unidades / 2).formato, Formato::Json);
        let c = caber(MAX_LINHA_DE_COMANDO / unidades + 1);
        assert_eq!(c.formato, Formato::StreamJson);
        let regras_s = c.regras.as_ref().unwrap().to_string_lossy().into_owned();
        assert_eq!(c.args, ["--mode", "plan", "--sandbox", "--settings", &regras_s, "--print-timeout", "570s", "--input-format", "stream-json", "--output-format", "stream-json"]);
        assert!(!c.args.iter().any(|a| a == "-p" || a == "--print" || a == "--prompt"));
        // uma linha de NDJSON com o pedido inteiro, e o fim de linha
        let entrada = c.entrada.unwrap();
        assert!(entrada.ends_with('\n') && entrada.trim_end().lines().count() == 1);
        let v: Value = serde_json::from_str(entrada.trim_end()).unwrap();
        assert_eq!(v["event"], "user");
        let texto = v["message"]["content"].as_str().unwrap();
        assert!(texto.starts_with(PREAMBULO) && texto.contains(pedido_dificil(2).trim()));
        // um programa que passa pelo cmd.exe ou pelo PowerShell: sempre pela entrada (o .cmd não aceita quebra de linha)
        for nome in ["agy.cmd", "agy.BAT", "agy.ps1"] {
            let c = montar(Ia::Gemini, &dir.path().join(nome), &Pedido { prompt: "curto".into(), caminhos: vec![] }, dir.path(), dir.path(), Duration::from_secs(600), &Ajustes::default()).unwrap();
            assert_eq!((c.cli, c.formato), (Cli::Antigravity, Formato::StreamJson), "{nome}");
        }
    }

    #[test]
    fn as_regras_do_agy_negam_escrever_e_so_liberam_listar() {
        let v = permissoes_do_agy();
        let deny: Vec<&str> = v["permissions"]["deny"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        for d in ["write_file(*)", "read_url(*)", "execute_url(*)", "mcp(*)", "unsandboxed(*)"] {
            assert!(deny.contains(&d), "{d}");
        }
        let allow: Vec<&str> = v["permissions"]["allow"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(!allow.is_empty() && allow.iter().all(|a| a.starts_with("command(")) && !allow.contains(&"command(*)"));
        #[cfg(windows)]
        {
            // a linha inteira: nada que encadeie, redirecione ou rode outro comando
            assert_eq!(allow.len(), 1);
            assert!(allow[0].starts_with("command(regex:(") && allow[0].contains("( [^;&|<>`$(){}@"), "{}", allow[0]);
        }
    }

    #[test]
    fn o_tempo_do_agy_fica_abaixo_do_tempo_maximo() {
        assert_eq!(tempo_do_agy(Duration::from_secs(600)), 570);
        assert_eq!(tempo_do_agy(Duration::from_secs(60)), 55);
        assert_eq!(tempo_do_agy(Duration::from_secs(3)), 1);
        assert_eq!(tempo_do_agy(Duration::ZERO), 1);
    }

    #[test]
    fn le_a_saida_json_do_agy() {
        assert_eq!(ler_json(r#"{"status":"SUCCESS","response":"  a resposta \n","conversation_id":"c1","num_turns":2}"#), Lida::Resposta("a resposta".into()));
        assert_eq!(ler_json(r#"{"status":"ERROR","error":"quota exceeded"}"#), Lida::Erro("quota exceeded".into()));
        assert_eq!(ler_json(r#"{"status":"ERROR","error":{"code":7,"message":"Authentication required"}}"#), Lida::Erro("Authentication required".into()));
        assert_eq!(ler_json(r#"{"status":"CANCELED"}"#), Lida::Erro("o agy terminou com o status CANCELED".into()));
        // algo antes do objeto; e uma versão sem a opção: o texto é a resposta
        assert_eq!(ler_json("aviso qualquer\n{\"status\":\"SUCCESS\",\"response\":\"ok\"}"), Lida::Resposta("ok".into()));
        assert_eq!(ler_json("  só texto \n"), Lida::Resposta("só texto".into()));
        assert_eq!(ler_json(""), Lida::Resposta(String::new()));
    }

    #[test]
    fn le_a_saida_stream_json_do_agy() {
        let com_status = r#"{"event":"user","message":{"content":"pedido"}}
{"event":"tool","name":"view_file","status":"RUNNING"}
{"event":"tool","name":"run_command","error":"denied in headless mode"}
{"event":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"parcial"}]}}
{"event":"result","status":"SUCCESS","response":"a resposta final"}"#;
        assert_eq!(ler_stream_json(com_status), Lida::Resposta("a resposta final".into()));
        // sem o texto no fim: a última mensagem que não é do usuário (o erro de uma ferramenta negada não conta)
        let sem = "{\"event\":\"user\",\"message\":{\"content\":\"pedido\"}}\n{\"event\":\"tool\",\"error\":\"denied\"}\nlixo\n{\"event\":\"assistant\",\"message\":{\"content\":\"a mensagem\"}}\n{\"event\":\"done\",\"status\":\"SUCCESS\"}";
        assert_eq!(ler_stream_json(sem), Lida::Resposta("a mensagem".into()));
        // só pedaços
        let pedacos = "{\"type\":\"text_delta\",\"delta\":\"Olá, \"}\n{\"type\":\"text_delta\",\"delta\":\"mundo\"}";
        assert_eq!(ler_stream_json(pedacos), Lida::Resposta("Olá, mundo".into()));
        // o fim com erro
        assert_eq!(ler_stream_json("{\"event\":\"result\",\"status\":\"ERROR\",\"error\":\"authentication required\"}"), Lida::Erro("authentication required".into()));
        // o formato do 1.5.26: o fim dentro de "result" (e as ferramentas negadas no meio)
        let real = r#"{"event":"init","conversation_id":"c1","init":{"cwd":"/proj","permission_mode":"request-review"}}
{"event":"step_update","step_update":{"step_index":2,"state":"ERROR","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","error":{"type":"TOOL_ERROR","message":"denied"}}}}
{"event":"result","result":{"conversation_id":"c1","status":"SUCCESS","response":"A pasta tem um README.\n","num_turns":1}}"#;
        assert_eq!(ler_stream_json(real), Lida::Resposta("A pasta tem um README.".into()));
        assert_eq!(ler_stream_json(r#"{"event":"result","result":{"status":"ERROR","error":"quota exceeded"}}"#), Lida::Erro("quota exceeded".into()));
        // só o pedido de volta, ou nada: vazia
        assert_eq!(ler_stream_json("{\"event\":\"user\",\"message\":{\"content\":\"pedido\"}}"), Lida::Resposta(String::new()));
        assert_eq!(ler_stream_json(""), Lida::Resposta(String::new()));
    }

    #[test]
    fn recusa_pedido_vazio_e_caminho_que_nao_existe() {
        let dir = tempfile::tempdir().unwrap();
        let t = Duration::from_secs(600);
        assert_eq!(montar(Ia::Gemini, Path::new("agy"), &Pedido { prompt: " \n".into(), caminhos: vec![] }, dir.path(), dir.path(), t, &Ajustes::default()).unwrap_err(), "o pedido (prompt) está vazio");
        let e = montar(Ia::Gemini, Path::new("g"), &Pedido { prompt: "x".into(), caminhos: vec!["nao-existe.pdf".into()] }, dir.path(), dir.path(), t, &Ajustes::default()).unwrap_err();
        assert!(e.starts_with("não achei o caminho ") && e.ends_with("nao-existe.pdf"), "{e}");
    }

    /// Um programa falso (um `.cmd` no Windows, um script sh nos outros) com as linhas dadas para cada sistema.
    fn falso(dir: &Path, nome: &str, cmd: &[&str], sh: &[&str]) -> PathBuf {
        let arq = dir.join(if cfg!(windows) { format!("{nome}.cmd") } else { nome.to_string() });
        let corpo = if cfg!(windows) { format!("@echo off\r\n{}\r\n", cmd.join("\r\n")) } else { format!("#!/bin/sh\n{}\n", sh.join("\n")) };
        std::fs::write(&arq, corpo).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&arq, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        arq
    }

    /// O comando do `agy -p` (o formato JSON e a entrada fechada) com um programa qualquer no lugar.
    fn agy_com_p(programa: PathBuf, pasta: &Path) -> Comando {
        let args = ["--mode", "plan", "--output-format", "json", "-p", "curto"].map(String::from).to_vec();
        Comando { ia: Ia::Gemini, programa, cli: Cli::Antigravity, args, entrada: None, pasta: pasta.to_path_buf(), env: Vec::new(), saida_em: None, formato: Formato::Json, regras: None, modelo: None, api: None }
    }

    #[test]
    fn roda_o_agy_com_p_e_a_entrada_fechada() {
        let dir = tempfile::tempdir().unwrap();
        let nao = AtomicBool::new(false);
        let t = Duration::from_secs(20);
        // a entrada fechada: o programa que lê a entrada não fica esperando
        let json_ok = r#"{"status":"SUCCESS","response":"resposta do agy"}"#;
        let ok = falso(dir.path(), "ok", &["findstr \"^\" > nul", &format!("echo {json_ok}"), "exit /b 0"], &["cat > /dev/null", &format!("echo '{json_ok}'")]);
        let inicio = Instant::now();
        assert_eq!(rodar(&agy_com_p(ok, dir.path()), t, &nao), Fim::Resposta("resposta do agy".into()));
        assert!(inicio.elapsed() < Duration::from_secs(10));
        // sem login (no stderr)
        let sem = falso(dir.path(), "sem", &["echo Error: authentication required 1>&2", "exit /b 1"], &["echo 'Error: authentication required' >&2", "exit 1"]);
        assert_eq!(rodar(&agy_com_p(sem, dir.path()), t, &nao), Fim::SemLogin);
        // o status de erro com saída 0
        let json_erro = r#"{"status":"ERROR","error":"weekly quota exceeded"}"#;
        let erro = falso(dir.path(), "erro", &[&format!("echo {json_erro}"), "exit /b 0"], &[&format!("echo '{json_erro}'")]);
        assert_eq!(rodar(&agy_com_p(erro, dir.path()), t, &nao), Fim::Erro("o Antigravity CLI não conseguiu responder: weekly quota exceeded".into()));
        // saiu bem sem escrever nada: atualizar o agy
        let mudo = falso(dir.path(), "mudo", &["exit /b 0"], &["exit 0"]);
        let Fim::Erro(e) = rodar(&agy_com_p(mudo, dir.path()), t, &nao) else { panic!("devia ser erro") };
        assert!(e.contains("agy update"), "{e}");
        // um texto que não é JSON (uma versão sem a opção): é a resposta
        let texto = falso(dir.path(), "texto", &["echo resposta em texto", "exit /b 0"], &["echo 'resposta em texto'"]);
        assert_eq!(rodar(&agy_com_p(texto, dir.path()), t, &nao), Fim::Resposta("resposta em texto".into()));
        // no stream-json, o pedido de volta que fala de login não é falta de login
        let eco = r#"{"event":"user","message":{"content":"revise a tela de sign in"}}"#;
        let falhou = falso(dir.path(), "eco", &["findstr \"^\" > nul", &format!("echo {eco}"), "echo travou 1>&2", "exit /b 2"], &["cat > /dev/null", &format!("echo '{eco}'"), "echo travou >&2", "exit 2"]);
        let mut c = agy_com_p(falhou, dir.path());
        (c.formato, c.entrada) = (Formato::StreamJson, Some(format!("{eco}\n")));
        assert_eq!(rodar(&c, t, &nao), Fim::Erro("o Antigravity CLI saiu com erro (2): travou".into()));
    }

    #[test]
    fn corta_a_resposta_com_aviso_e_limpa_as_cores() {
        assert_eq!(cortar_resposta("curta"), "curta");
        let longa = "á".repeat(MAX_RESPOSTA + 10);
        let c = cortar_resposta(&longa);
        assert!(c.starts_with(&"á".repeat(MAX_RESPOSTA)));
        assert!(c.ends_with(&format!("[resposta cortada: tinha {} caracteres; aqui estão os primeiros {}]", MAX_RESPOSTA + 10, MAX_RESPOSTA)));
        assert_eq!(limpar("\u{1b}[1;32mok\u{1b}[0m\r\nfim"), "ok\nfim");
    }

    #[test]
    fn reconhece_a_falta_de_login() {
        assert!(parece_sem_login(Cli::GeminiCli, "Please set an Auth method in your settings.json or specify GEMINI_API_KEY"));
        assert!(parece_sem_login(Cli::Codex, "Error: Not logged in. Run `codex login`."));
        assert!(parece_sem_login(Cli::Codex, "unexpected status 401 Unauthorized"));
        assert!(!parece_sem_login(Cli::GeminiCli, "Error: quota exceeded"));
        assert!(parece_sem_login(Cli::Antigravity, "Error: Authentication required. Run agy to sign in."));
        assert!(parece_sem_login(Cli::Antigravity, "You are not signed in"));
        assert!(parece_sem_login(Cli::Antigravity, "LOGIN REQUIRED"));
        assert!(!parece_sem_login(Cli::Antigravity, "Error: weekly quota exceeded"));
    }
}
