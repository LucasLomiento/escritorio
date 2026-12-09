//! Ditado (port de `client/src/ui/dictation.ts` e `server/dictation/whisper.ts`): grava o microfone e transcreve com
//! o Whisper LOCAL (whisper.cpp: `whisper-cli`), sem mandar a voz a serviço nenhum. O idioma é detectado sozinho
//! (`-l auto`); um resultado fora da lista (o Whisper às vezes confunde português com espanhol) é refeito no idioma
//! principal. Precisa do whisper-cli, do ffmpeg e de um modelo multilíngue `ggml-*.bin`: no Novo agente, sem eles, o
//! botão some (como no app original); na caixa da conversa o microfone fica sempre, e o clique sem eles abre um cartão
//! com o que falta e como instalar ([`instrucoes`]; o app não baixa nem instala nada). A gravação é do PipeWire
//! (`pw-record`; no Windows, do ffmpeg pelo DirectShow, no primeiro microfone), num arquivo da pasta de execução do
//! app, apagada no fim.
//!
//! No Windows, "Procurar de novo" acha o que foi instalado com o app aberto: lê também o PATH e as variáveis do
//! usuário no registro (o `setx` e o winget mudam lá, não no processo) e a pasta de atalhos do winget.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Gravação mais longa (como no app original).
pub const MAX_GRAVACAO: Duration = Duration::from_secs(180);
/// Idiomas do ditado: o primeiro é o de reserva quando o detectado não está na lista.
const IDIOMAS: [&str; 2] = ["pt", "en"];
/// Do melhor para o mais leve: usa o primeiro que existir.
const MODELOS: [&str; 6] = ["ggml-large-v3-turbo.bin", "ggml-large-v3.bin", "ggml-medium.bin", "ggml-small.bin", "ggml-base.bin", "ggml-tiny.bin"];

/// O que falta para o ditado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falta {
    Whisper,
    Ffmpeg,
    Modelo,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Whisper {
    pub bin: PathBuf,
    pub ffmpeg: PathBuf,
    pub modelo: PathBuf,
    pub idiomas: Vec<String>,
}

fn no_path(nome: &str, path: Option<&str>, existe: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    // no Windows o PATH separa com ";" (o ":" é do disco, `C:\`) e o programa tem `.exe`
    #[cfg(windows)]
    let (sep, nomes) = (';', [format!("{nome}.exe"), nome.to_string()]);
    #[cfg(not(windows))]
    let (sep, nomes) = (':', [nome.to_string()]);
    path?.split(sep).filter(|d| !d.is_empty()).flat_map(|d| nomes.iter().map(move |n| Path::new(d).join(n))).find(|p| existe(p))
}

fn var(env: &dyn Fn(&str) -> Option<String>, k: &str) -> Option<String> {
    env(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// As pastas onde o modelo é procurado (a primeira é a que o cartão do que falta sugere).
pub fn pastas_do_modelo(casa: &str, pasta_app: Option<&Path>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = pasta_app.map(Path::to_path_buf).into_iter().collect();
    v.extend([format!("{casa}/.local/share/whisper"), format!("{casa}/.whisper"), "/opt/homebrew/share/whisper-cpp".into(), "/usr/local/share/whisper-cpp".into()].map(PathBuf::from));
    v
}

/// Acha o whisper-cli, o ffmpeg e o melhor modelo multilíngue; `Err` com tudo o que falta. `pasta_app`: a pasta do
/// Whisper nos dados do app (`<dados>/whisper`), onde dá para descompactar o whisper.cpp e pôr o modelo.
pub fn achar_whisper(env: &dyn Fn(&str) -> Option<String>, existe: &dyn Fn(&Path) -> bool, pasta_app: Option<&Path>) -> Result<Whisper, Vec<Falta>> {
    let casa = var(env, "HOME").or_else(|| var(env, "USERPROFILE")).unwrap_or_default();
    let path = env("PATH");
    let na_pasta_app = |nome: &str| -> Option<PathBuf> {
        let exe = if cfg!(windows) { format!("{nome}.exe") } else { nome.to_string() };
        // o zip do whisper.cpp para o Windows traz os programas numa pasta Release
        let p = pasta_app?;
        [p.join(&exe), p.join("Release").join(&exe), p.join("bin").join(&exe)].into_iter().find(|c| existe(c))
    };
    let achar = |var_nome: &str, nome: &str| -> Option<PathBuf> {
        var(env, var_nome)
            .map(PathBuf::from)
            .or_else(|| [format!("/opt/homebrew/bin/{nome}"), format!("/usr/local/bin/{nome}")].into_iter().map(PathBuf::from).find(|p| existe(p)))
            .or_else(|| no_path(nome, path.as_deref(), existe))
            .or_else(|| na_pasta_app(nome))
            .filter(|p| existe(p))
    };
    let bin = achar("ESCRITORIO_WHISPER_BIN", "whisper-cli");
    let ffmpeg = achar("ESCRITORIO_FFMPEG_BIN", "ffmpeg");
    let pastas = pastas_do_modelo(&casa, pasta_app);
    let modelo = var(env, "ESCRITORIO_WHISPER_MODEL")
        .map(PathBuf::from)
        .or_else(|| MODELOS.iter().flat_map(|m| pastas.iter().map(move |d| d.join(m))).find(|p| existe(p)))
        .filter(|p| existe(p));
    let (Some(bin), Some(ffmpeg), Some(modelo)) = (bin.clone(), ffmpeg.clone(), modelo.clone()) else {
        let faltas = [(bin.is_none(), Falta::Whisper), (ffmpeg.is_none(), Falta::Ffmpeg), (modelo.is_none(), Falta::Modelo)];
        return Err(faltas.into_iter().filter(|(f, _)| *f).map(|(_, x)| x).collect());
    };
    let idiomas: Vec<String> = var(env, "ESCRITORIO_DICTATION_LANGS")
        .unwrap_or_default()
        .split(',')
        .map(|l| l.trim().to_lowercase())
        .filter(|l| (2..=3).contains(&l.len()) && l.chars().all(|c| c.is_ascii_lowercase()))
        .collect();
    Ok(Whisper { bin, ffmpeg, modelo, idiomas: if idiomas.is_empty() { IDIOMAS.iter().map(|s| s.to_string()).collect() } else { idiomas } })
}

/// A pasta do Whisper nos dados do app: dá para descompactar o whisper.cpp e pôr o modelo nela.
pub fn pasta_do_app() -> PathBuf {
    nucleo::Config::padrao().dados.join("whisper")
}

/// O Whisper deste computador (com o ambiente do processo), ou `None`.
pub fn whisper() -> Option<Whisper> {
    procurar().ok()
}

/// Procura o Whisper agora, com o que foi instalado depois de o app abrir (no Windows: o PATH e as variáveis do
/// usuário no registro e os atalhos do winget). `Err` com tudo o que falta.
pub fn procurar() -> Result<Whisper, Vec<Falta>> {
    let pasta = pasta_do_app();
    achar_whisper(&ambiente_atual, &|p| p.is_file(), Some(&pasta))
}

/// Uma variável do ambiente do processo; no Windows, também a do usuário no registro (o `setx` grava lá) e o PATH
/// junto com o do usuário, o do sistema e a pasta de atalhos do winget (`winget install` põe o programa lá).
fn ambiente_atual(k: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let processo = std::env::var(k).ok();
        if k.eq_ignore_ascii_case("PATH") {
            let mut partes: Vec<String> = processo.into_iter().collect();
            partes.extend(registro::path_do_usuario_e_do_sistema());
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                partes.push(format!(r"{local}\Microsoft\WinGet\Links"));
            }
            return Some(partes.join(";"));
        }
        processo.filter(|v| !v.trim().is_empty()).or_else(|| registro::do_usuario(k))
    }
    #[cfg(not(windows))]
    {
        std::env::var(k).ok()
    }
}

#[cfg(windows)]
mod registro {
    /// `%USERPROFILE%\x` → `C:\Users\eu\x` (o REG_EXPAND_SZ do registro).
    pub fn expandir(v: &str) -> String {
        let mut out = String::new();
        let mut resto = v;
        while let Some(i) = resto.find('%') {
            out.push_str(&resto[..i]);
            let depois = &resto[i + 1..];
            match depois.find('%') {
                Some(j) if j > 0 => {
                    let nome = &depois[..j];
                    match std::env::var(nome) {
                        Ok(x) => out.push_str(&x),
                        Err(_) => out.push_str(&resto[i..i + j + 2]),
                    }
                    resto = &depois[j + 1..];
                }
                _ => {
                    out.push('%');
                    resto = depois;
                }
            }
        }
        out.push_str(resto);
        out
    }

    /// Uma variável do usuário (`HKCU\Environment`), só lida.
    pub fn do_usuario(k: &str) -> Option<String> {
        let v = windows_registry::CURRENT_USER.open("Environment").ok()?.get_string(k).ok()?;
        Some(expandir(&v)).filter(|v| !v.trim().is_empty())
    }

    /// O PATH do usuário e o do sistema, como estão agora no registro (só lidos).
    pub fn path_do_usuario_e_do_sistema() -> Vec<String> {
        let sistema = windows_registry::LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment").and_then(|c| c.get_string("Path")).ok();
        do_usuario("Path").into_iter().chain(sistema.map(|s| expandir(&s))).collect()
    }
}

/// Como instalar o que falta, no cartão do microfone: o título, a explicação e os comandos (copiáveis).
#[derive(Clone, Debug, PartialEq)]
pub struct Instrucao {
    pub falta: Falta,
    pub titulo: String,
    pub texto: String,
    pub comandos: Vec<String>,
}

/// As instruções para o que falta, para este sistema. `pasta_app`: a pasta do Whisper nos dados do app.
pub fn instrucoes(faltas: &[Falta], pasta_app: &Path) -> Vec<Instrucao> {
    let pasta = pasta_app.display().to_string();
    faltas
        .iter()
        .map(|f| match f {
            Falta::Ffmpeg => Instrucao {
                falta: *f,
                titulo: tr!("ffmpeg: grava o microfone e converte o áudio").into(),
                texto: if cfg!(windows) {
                    tr!("Instale pelo winget, no PowerShell ou no Prompt de Comando:").into()
                } else {
                    tr!("Instale pelo gerenciador de pacotes do sistema (o pacote ffmpeg).").into()
                },
                comandos: if cfg!(windows) { vec!["winget install Gyan.FFmpeg".into()] } else { Vec::new() },
            },
            Falta::Whisper => Instrucao {
                falta: *f,
                titulo: tr!("whisper.cpp: transcreve a voz, aqui no computador").into(),
                texto: if cfg!(windows) {
                    trf!("Baixe o whisper-bin-x64.zip em github.com/ggml-org/whisper.cpp/releases e descompacte na pasta abaixo (o whisper-cli.exe fica em {pasta}\\Release). Ou ponha a pasta dele no PATH, ou aponte a variável ESCRITORIO_WHISPER_BIN para o whisper-cli.exe.", pasta)
                } else {
                    trf!("Instale o whisper.cpp (github.com/ggml-org/whisper.cpp) e deixe o whisper-cli no PATH, ou aponte a variável ESCRITORIO_WHISPER_BIN para ele. Também vale pôr o programa em {pasta}.", pasta)
                },
                comandos: vec![pasta.clone()],
            },
            Falta::Modelo => Instrucao {
                falta: *f,
                titulo: tr!("Modelo do Whisper (ggml-small.bin, uns 470 MB)").into(),
                texto: trf!("Baixe o ggml-small.bin em huggingface.co/ggerganov/whisper.cpp e ponha em {pasta}, ou aponte a variável ESCRITORIO_WHISPER_MODEL para o arquivo. Um modelo multilíngue (sem \".en\" no nome) entende português.", pasta),
                comandos: if cfg!(windows) {
                    vec![
                        format!("New-Item -ItemType Directory -Force \"{pasta}\""),
                        format!("curl.exe -L -o \"{}\" https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin", pasta_app.join("ggml-small.bin").display()),
                    ]
                } else {
                    vec![format!("mkdir -p '{pasta}' && curl -L -o '{}' https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin", pasta_app.join("ggml-small.bin").display())]
                },
            },
        })
        .collect()
}

/// O microfone da caixa: pronto, faltando algo (o clique abre o cartão), gravando (vermelho, com o tempo) ou
/// transcrevendo.
#[derive(Clone, Debug, PartialEq)]
pub enum EstadoMic {
    Pronto,
    Falta(Vec<Falta>),
    Gravando(Duration),
    Transcrevendo,
}

pub fn estado_microfone(achado: Option<&Result<Whisper, Vec<Falta>>>, gravando: Option<Duration>, transcrevendo: bool) -> EstadoMic {
    if let Some(d) = gravando {
        return EstadoMic::Gravando(d);
    }
    if transcrevendo {
        return EstadoMic::Transcrevendo;
    }
    match achado {
        Some(Ok(_)) => EstadoMic::Pronto,
        Some(Err(f)) => EstadoMic::Falta(f.clone()),
        // ainda não procurou: o clique procura
        None => EstadoMic::Pronto,
    }
}

/// A dica do microfone (como a da extensão: "Tap or hold to record  Ctrl+D").
pub fn dica_microfone(e: &EstadoMic, tecla: &str) -> String {
    match e {
        EstadoMic::Pronto => trf!("Clique ou segure para gravar  {tecla}", tecla),
        EstadoMic::Falta(_) => tr!("Ditado: falta instalar o Whisper local (clique para ver como)").into(),
        EstadoMic::Gravando(d) => trf!("Gravando {tempo}: clique (ou {tecla}) para parar e transcrever", tempo = tempo(*d), tecla),
        EstadoMic::Transcrevendo => tr!("Transcrevendo…").into(),
    }
}

/// Texto e idioma do JSON do whisper-cli (`-oj`).
pub fn ler_json(raw: &str) -> Option<(String, String)> {
    let d: serde_json::Value = serde_json::from_str(raw).ok()?;
    let partes: Vec<&str> = d.get("transcription").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|t| t.get("text").and_then(|x| x.as_str())).collect()).unwrap_or_default();
    let junto = partes.join(" ");
    let re = regex::Regex::new(r"(?i)\[(BLANK_AUDIO|MUSIC|Música|SILENCE)\]|\((?:silence|música|music)\)").expect("regex");
    let limpo = re.replace_all(&junto, "");
    let texto = limpo.split_whitespace().collect::<Vec<_>>().join(" ");
    let idioma = d.get("result").and_then(|r| r.get("language")).and_then(|l| l.as_str()).unwrap_or("").to_string();
    Some((texto, idioma))
}

fn rodar(bin: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let out = sessoes::sem_janela(&mut Command::new(bin)).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or(tr!("falhou")).trim().chars().take(300).collect())
}

/// Transcreve a gravação (`audio`, em qualquer formato que o ffmpeg leia) numa pasta de trabalho, que fica para quem
/// chamou apagar. Devolve o texto e o idioma.
pub fn transcrever(w: &Whisper, audio: &Path, pasta: &Path) -> Result<(String, String), String> {
    let wav = pasta.join("audio.wav");
    rodar(&w.ffmpeg, &["-nostdin", "-loglevel", "error", "-y", "-i"].map(std::ffi::OsStr::new).into_iter().chain([audio.as_os_str()]).chain(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"].map(std::ffi::OsStr::new)).chain([wav.as_os_str()]).collect::<Vec<_>>())
        .map_err(|e| trf!("não deu para ler o áudio ({e})", e))?;
    let passada = |idioma: &str| -> Result<(String, String), String> {
        let saida = pasta.join(format!("out-{idioma}"));
        let args: Vec<&std::ffi::OsStr> = vec!["-m".as_ref(), w.modelo.as_os_str(), "-l".as_ref(), idioma.as_ref(), "-f".as_ref(), wav.as_os_str(), "-nt".as_ref(), "-np".as_ref(), "-oj".as_ref(), "-of".as_ref(), saida.as_os_str()];
        rodar(&w.bin, &args).map_err(|e| trf!("o Whisper falhou ({e})", e))?;
        let raw = std::fs::read_to_string(saida.with_extension("json")).or_else(|_| std::fs::read_to_string(format!("{}.json", saida.display()))).map_err(|e| e.to_string())?;
        ler_json(&raw).ok_or_else(|| tr!("resposta do Whisper ilegível").to_string())
    };
    let primeira = passada("auto")?;
    if primeira.1.is_empty() || w.idiomas.contains(&primeira.1) || primeira.0.is_empty() {
        return Ok(primeira);
    }
    let principal = w.idiomas.first().cloned().unwrap_or_else(|| "pt".into());
    let de_novo = passada(&principal)?;
    Ok((de_novo.0, principal))
}

/// Aviso de ditado pronto, com o idioma reconhecido.
pub fn aviso_pronto(idioma: &str) -> &'static str {
    match idioma {
        "pt" => tr!("Ditado em português: confira o texto."),
        "en" => tr!("Ditado em inglês: confira o texto."),
        "es" => tr!("Ditado em espanhol: confira o texto."),
        _ => tr!("Ditado pronto: confira o texto."),
    }
}

/// O texto ditado no meio do que já está no campo: espaço antes e depois quando falta.
pub fn com_espacos(antes: &str, depois: &str, texto: &str) -> String {
    let t = texto.trim();
    if t.is_empty() {
        return String::new();
    }
    let lead = if !antes.is_empty() && !antes.ends_with(char::is_whitespace) { " " } else { "" };
    let trail = if !depois.is_empty() && !depois.starts_with(char::is_whitespace) { " " } else { "" };
    format!("{lead}{t}{trail}")
}

/// Uma gravação em andamento: o `pw-record` (ou o comando de `ESCRITORIO_RS_GRAVADOR`) gravando num arquivo.
pub struct Gravacao {
    filho: Option<Child>,
    pub arquivo: PathBuf,
    pub pasta: PathBuf,
    pub inicio: Instant,
}

/// Pasta de trabalho de um ditado (na pasta de execução do app, só do usuário).
pub fn pasta_de_trabalho() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("escritorio-rs").join("ditado");
    let p = base.join(format!("{}-{}", std::process::id(), crate::escritorio::agora_ms()));
    std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700));
    }
    Ok(p)
}

impl Gravacao {
    pub fn comecar() -> Result<Gravacao, String> {
        let pasta = pasta_de_trabalho()?;
        let arquivo = pasta.join("gravacao.wav");
        let mut cmd = match std::env::var("ESCRITORIO_RS_GRAVADOR").ok().filter(|v| !v.trim().is_empty()) {
            Some(c) => {
                let mut c = Command::new(c.trim());
                c.arg(&arquivo);
                c
            }
            #[cfg(not(windows))]
            None => {
                let mut c = Command::new("pw-record");
                c.args(["--rate", "16000", "--channels", "1"]).arg(&arquivo);
                c
            }
            #[cfg(windows)]
            None => {
                let falhou = |motivo: &str| {
                    let _ = std::fs::remove_dir_all(&pasta);
                    motivo.to_string()
                };
                let ffmpeg = whisper().map(|w| w.ffmpeg).ok_or_else(|| falhou(tr!("o ditado precisa do ffmpeg")))?;
                let microfone = microfone_do_windows(&ffmpeg).ok_or_else(|| {
                    falhou(tr!("não achei um microfone: ligue um e confira em Configurações > Privacidade e segurança > Microfone se os aplicativos da área de trabalho podem usá-lo"))
                })?;
                // sem `-nostdin`: o ffmpeg para com "q" na entrada e fecha o WAV direito
                let mut c = Command::new(ffmpeg);
                c.args(["-hide_banner", "-loglevel", "error", "-f", "dshow", "-i"]).arg(format!("audio={microfone}")).args(["-ar", "16000", "-ac", "1", "-y"]).arg(&arquivo);
                c
            }
        };
        sessoes::sem_janela(&mut cmd);
        // no Windows a entrada fica aberta: é por ela que o ffmpeg recebe o "q" de parar
        let entrada = if cfg!(windows) { Stdio::piped() } else { Stdio::null() };
        // o que o gravador diz vai para um arquivo da pasta: se ele parar sozinho, o motivo aparece
        let erros = std::fs::File::create(pasta.join("gravador.txt")).map(Stdio::from).unwrap_or_else(|_| Stdio::null());
        let filho = cmd.stdin(entrada).stdout(Stdio::null()).stderr(erros).spawn().map_err(|e| {
            let _ = std::fs::remove_dir_all(&pasta);
            trf!("não deu para abrir o microfone ({e})", e)
        })?;
        Ok(Gravacao { filho: Some(filho), arquivo, pasta, inicio: Instant::now() })
    }

    /// Encerra o gravador (SIGTERM no próprio processo, pelo PID: o SIGINT pode vir ignorado de quem abriu o app; no
    /// Windows, "q" na entrada do ffmpeg; sem resposta em 3 s, à força) e espera ele sair.
    fn encerrar(&mut self) {
        let Some(mut filho) = self.filho.take() else { return };
        #[cfg(unix)]
        if let Some(p) = rustix::process::Pid::from_raw(filho.id() as i32) {
            let _ = rustix::process::kill_process(p, rustix::process::Signal::TERM);
        }
        #[cfg(windows)]
        if let Some(mut entrada) = filho.stdin.take() {
            use std::io::Write;
            let _ = entrada.write_all(b"q");
        }
        let fim = Instant::now() + Duration::from_secs(3);
        loop {
            match filho.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < fim => std::thread::sleep(Duration::from_millis(50)),
                _ => {
                    let _ = filho.kill();
                    let _ = filho.wait();
                    break;
                }
            }
        }
    }

    /// O gravador parou sozinho (o microfone sumiu, está em uso ou sem permissão)? Devolve o motivo.
    pub fn parou_sozinho(&mut self) -> Option<String> {
        let filho = self.filho.as_mut()?;
        match filho.try_wait() {
            Ok(Some(_)) => {
                self.filho = None;
                let dito = std::fs::read_to_string(self.pasta.join("gravador.txt")).unwrap_or_default();
                let motivo = dito.lines().rfind(|l| !l.trim().is_empty()).map(|l| l.trim().chars().take(200).collect::<String>());
                Some(match motivo {
                    Some(m) => trf!("o microfone parou ({m})", m),
                    None => tr!("o microfone parou de gravar").into(),
                })
            }
            _ => None,
        }
    }

    /// Para a gravação e devolve o arquivo e a pasta de trabalho (que passa a ser de quem chamou apagar).
    pub fn parar(mut self) -> Result<(PathBuf, PathBuf), String> {
        self.encerrar();
        let (arquivo, pasta) = (self.arquivo.clone(), std::mem::take(&mut self.pasta));
        if !arquivo.is_file() || std::fs::metadata(&arquivo).map(|m| m.len()).unwrap_or(0) == 0 {
            let _ = std::fs::remove_dir_all(&pasta);
            return Err(tr!("a gravação não saiu (o microfone está ligado?)").into());
        }
        Ok((arquivo, pasta))
    }
}

/// O primeiro microfone que o DirectShow lista (`ffmpeg -list_devices true -f dshow -i dummy`).
#[cfg(windows)]
fn microfone_do_windows(ffmpeg: &Path) -> Option<String> {
    let out = sessoes::sem_janela(&mut Command::new(ffmpeg)).args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]).stdin(Stdio::null()).output().ok()?;
    primeiro_microfone(&String::from_utf8_lossy(&out.stderr))
}

/// Na lista do DirectShow, as linhas com `(audio)` trazem o nome do microfone entre aspas.
#[cfg_attr(not(windows), allow(dead_code))]
fn primeiro_microfone(lista: &str) -> Option<String> {
    lista.lines().filter(|l| l.contains("(audio)")).find_map(|l| {
        let ini = l.find('"')? + 1;
        let fim = ini + l[ini..].find('"')?;
        Some(l[ini..fim].to_string()).filter(|n| !n.is_empty())
    })
}

/// Painel fechado no meio da gravação: o gravador para e a pasta some.
impl Drop for Gravacao {
    fn drop(&mut self) {
        self.encerrar();
        if !self.pasta.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.pasta);
        }
    }
}

/// "0:07"
pub fn tempo(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn microfone_da_lista_do_directshow() {
        let lista = "[dshow @ 0001] \"Câmera HD\" (video)\n[dshow @ 0001]   Alternative name \"@device_pnp_x\"\n[dshow @ 0001] \"Microfone (Realtek(R) Audio)\" (audio)\n";
        assert_eq!(primeiro_microfone(lista).as_deref(), Some("Microfone (Realtek(R) Audio)"));
        assert_eq!(primeiro_microfone("nada aqui"), None);
    }

    #[cfg(windows)]
    #[test]
    fn acha_o_whisper_no_windows() {
        let env = |k: &str| match k {
            "USERPROFILE" => Some(r"C:\Users\eu".to_string()),
            "PATH" => Some(r"C:\Windows;C:\ferramentas".to_string()),
            _ => None,
        };
        let existe = |p: &Path| [r"C:\ferramentas\whisper-cli.exe", r"C:\ferramentas\ffmpeg.exe", r"C:\Users\eu/.local/share/whisper\ggml-base.bin"].contains(&p.to_str().unwrap());
        let w = achar_whisper(&env, &existe, None).unwrap();
        assert_eq!(w.bin, PathBuf::from(r"C:\ferramentas\whisper-cli.exe"));
        assert_eq!(w.ffmpeg, PathBuf::from(r"C:\ferramentas\ffmpeg.exe"));
        // o zip do whisper.cpp descompactado na pasta do app (Release\whisper-cli.exe) e o modelo nela
        let app = Path::new(r"C:\dados\whisper");
        let so_app = |p: &Path| [r"C:\dados\whisper\Release\whisper-cli.exe", r"C:\ferramentas\ffmpeg.exe", r"C:\dados\whisper\ggml-small.bin"].contains(&p.to_str().unwrap());
        let w = achar_whisper(&env, &so_app, Some(app)).unwrap();
        assert_eq!(w.bin, app.join("Release").join("whisper-cli.exe"));
        assert_eq!(w.modelo, app.join("ggml-small.bin"));
        // nada: falta tudo, na ordem do cartão
        assert_eq!(achar_whisper(&env, &|_: &Path| false, Some(app)).unwrap_err(), vec![Falta::Whisper, Falta::Ffmpeg, Falta::Modelo]);
    }

    #[cfg(windows)]
    #[test]
    fn variaveis_do_registro_expandidas() {
        let casa = std::env::var("USERPROFILE").unwrap();
        assert_eq!(registro::expandir(r"%USERPROFILE%\x"), format!(r"{casa}\x"));
        assert_eq!(registro::expandir("sem nada"), "sem nada");
        assert_eq!(registro::expandir("50% e %NAO_EXISTE_ESCRITORIO%"), "50% e %NAO_EXISTE_ESCRITORIO%");
    }

    #[cfg(unix)]
    #[test]
    fn acha_o_whisper() {
        let env = |k: &str| match k {
            "HOME" => Some("/casa".to_string()),
            "PATH" => Some("/usr/bin".to_string()),
            _ => None,
        };
        let existe = |p: &Path| ["/usr/bin/whisper-cli", "/usr/bin/ffmpeg", "/casa/.local/share/whisper/ggml-base.bin"].contains(&p.to_str().unwrap());
        let w = achar_whisper(&env, &existe, None).unwrap();
        assert_eq!(w.bin, PathBuf::from("/usr/bin/whisper-cli"));
        assert_eq!(w.modelo, PathBuf::from("/casa/.local/share/whisper/ggml-base.bin"));
        assert_eq!(w.idiomas, vec!["pt", "en"]);
        let sem = |p: &Path| p.to_str() == Some("/usr/bin/ffmpeg");
        assert_eq!(achar_whisper(&env, &sem, None).unwrap_err(), vec![Falta::Whisper, Falta::Modelo]);
    }

    #[test]
    fn estado_do_microfone_e_o_que_falta() {
        let w = Whisper { bin: "w".into(), ffmpeg: "f".into(), modelo: "m".into(), idiomas: vec!["pt".into()] };
        assert_eq!(estado_microfone(Some(&Ok(w.clone())), None, false), EstadoMic::Pronto);
        assert_eq!(estado_microfone(None, None, false), EstadoMic::Pronto);
        let falta = Err(vec![Falta::Ffmpeg]);
        assert_eq!(estado_microfone(Some(&falta), None, false), EstadoMic::Falta(vec![Falta::Ffmpeg]));
        assert_eq!(estado_microfone(Some(&Ok(w)), Some(Duration::from_secs(7)), false), EstadoMic::Gravando(Duration::from_secs(7)));
        assert_eq!(estado_microfone(Some(&falta), None, true), EstadoMic::Transcrevendo);
        assert_eq!(dica_microfone(&EstadoMic::Pronto, "Ctrl+D"), "Clique ou segure para gravar  Ctrl+D");
        assert!(dica_microfone(&EstadoMic::Gravando(Duration::from_secs(7)), "Ctrl+D").contains("0:07"));
        // as instruções: uma por falta, na ordem, com a pasta do app; o winget só com o id certo do ffmpeg
        let pasta = Path::new("/dados/whisper");
        let i = instrucoes(&[Falta::Whisper, Falta::Ffmpeg, Falta::Modelo], pasta);
        assert_eq!(i.iter().map(|x| x.falta).collect::<Vec<_>>(), [Falta::Whisper, Falta::Ffmpeg, Falta::Modelo]);
        assert!(i[0].texto.contains("github.com/ggml-org/whisper.cpp") && i[0].texto.contains("ESCRITORIO_WHISPER_BIN"));
        assert!(i[2].texto.contains("ggml-small.bin") && i[2].texto.contains("ESCRITORIO_WHISPER_MODEL"));
        assert!(i[2].comandos.iter().any(|c| c.contains("huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin")));
        if cfg!(windows) {
            assert_eq!(i[1].comandos, ["winget install Gyan.FFmpeg"]);
        }
        assert!(instrucoes(&[], pasta).is_empty());
        assert_eq!(pastas_do_modelo("/casa", Some(pasta))[0], pasta);
    }

    #[test]
    fn le_o_json() {
        let (t, l) = ler_json(r#"{"result":{"language":"pt"},"transcription":[{"text":" olá [BLANK_AUDIO] "},{"text":"mundo"}]}"#).unwrap();
        assert_eq!(t, "olá mundo");
        assert_eq!(l, "pt");
    }

    #[test]
    fn espacos() {
        assert_eq!(com_espacos("abc", "", " oi "), " oi");
        assert_eq!(com_espacos("abc ", "def", "oi"), "oi ");
        assert_eq!(com_espacos("", "", "   "), "");
        assert_eq!(tempo(Duration::from_secs(67)), "1:07");
    }
}
