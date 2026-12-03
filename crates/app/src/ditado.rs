//! Ditado (port de `client/src/ui/dictation.ts` e `server/dictation/whisper.ts`): grava o microfone e transcreve com
//! o Whisper LOCAL (whisper.cpp: `whisper-cli`), sem mandar a voz a serviço nenhum. O idioma é detectado sozinho
//! (`-l auto`); um resultado fora da lista (o Whisper às vezes confunde português com espanhol) é refeito no idioma
//! principal. Precisa do whisper-cli, do ffmpeg e de um modelo multilíngue `ggml-*.bin`; sem eles, o botão some (como
//! no app original). A gravação é do PipeWire (`pw-record`; no Windows, do ffmpeg pelo DirectShow, no primeiro
//! microfone), num arquivo da pasta de execução do app, apagada no fim.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Gravação mais longa (como no app original).
pub const MAX_GRAVACAO: Duration = Duration::from_secs(180);
/// Idiomas do ditado: o primeiro é o de reserva quando o detectado não está na lista.
const IDIOMAS: [&str; 2] = ["pt", "en"];
/// Do melhor para o mais leve: usa o primeiro que existir.
const MODELOS: [&str; 6] = ["ggml-large-v3-turbo.bin", "ggml-large-v3.bin", "ggml-medium.bin", "ggml-small.bin", "ggml-base.bin", "ggml-tiny.bin"];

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

/// Acha o whisper-cli, o ffmpeg e o melhor modelo multilíngue; `Err` com o que falta.
pub fn achar_whisper(env: &dyn Fn(&str) -> Option<String>, existe: &dyn Fn(&Path) -> bool) -> Result<Whisper, String> {
    let casa = var(env, "HOME").or_else(|| var(env, "USERPROFILE")).unwrap_or_default();
    let path = env("PATH");
    let achar = |var_nome: &str, nome: &str| -> Option<PathBuf> {
        var(env, var_nome)
            .map(PathBuf::from)
            .or_else(|| [format!("/opt/homebrew/bin/{nome}"), format!("/usr/local/bin/{nome}")].into_iter().map(PathBuf::from).find(|p| existe(p)))
            .or_else(|| no_path(nome, path.as_deref(), existe))
            .filter(|p| existe(p))
    };
    let bin = achar("ESCRITORIO_WHISPER_BIN", "whisper-cli").ok_or("whisper-cli (whisper.cpp)")?;
    let ffmpeg = achar("ESCRITORIO_FFMPEG_BIN", "ffmpeg").ok_or("ffmpeg")?;
    let pastas = [format!("{casa}/.local/share/whisper"), format!("{casa}/.whisper"), "/opt/homebrew/share/whisper-cpp".into(), "/usr/local/share/whisper-cpp".into()];
    let modelo = var(env, "ESCRITORIO_WHISPER_MODEL")
        .map(PathBuf::from)
        .or_else(|| MODELOS.iter().flat_map(|m| pastas.iter().map(move |d| Path::new(d).join(m))).find(|p| existe(p)))
        .filter(|p| existe(p))
        .ok_or("um modelo multilíngue do Whisper (ggml-small.bin ou ggml-base.bin em ~/.local/share/whisper)")?;
    let idiomas: Vec<String> = var(env, "ESCRITORIO_DICTATION_LANGS")
        .unwrap_or_default()
        .split(',')
        .map(|l| l.trim().to_lowercase())
        .filter(|l| (2..=3).contains(&l.len()) && l.chars().all(|c| c.is_ascii_lowercase()))
        .collect();
    Ok(Whisper { bin, ffmpeg, modelo, idiomas: if idiomas.is_empty() { IDIOMAS.iter().map(|s| s.to_string()).collect() } else { idiomas } })
}

/// O Whisper deste computador (com o ambiente do processo), ou `None`.
pub fn whisper() -> Option<Whisper> {
    achar_whisper(&|k| std::env::var(k).ok(), &|p| p.is_file()).ok()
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
    let out = Command::new(bin).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(err.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("falhou").trim().chars().take(300).collect())
}

/// Transcreve a gravação (`audio`, em qualquer formato que o ffmpeg leia) numa pasta de trabalho, que fica para quem
/// chamou apagar. Devolve o texto e o idioma.
pub fn transcrever(w: &Whisper, audio: &Path, pasta: &Path) -> Result<(String, String), String> {
    let wav = pasta.join("audio.wav");
    rodar(&w.ffmpeg, &["-nostdin", "-loglevel", "error", "-y", "-i"].map(std::ffi::OsStr::new).into_iter().chain([audio.as_os_str()]).chain(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"].map(std::ffi::OsStr::new)).chain([wav.as_os_str()]).collect::<Vec<_>>())
        .map_err(|e| format!("não deu para ler o áudio ({e})"))?;
    let passada = |idioma: &str| -> Result<(String, String), String> {
        let saida = pasta.join(format!("out-{idioma}"));
        let args: Vec<&std::ffi::OsStr> = vec!["-m".as_ref(), w.modelo.as_os_str(), "-l".as_ref(), idioma.as_ref(), "-f".as_ref(), wav.as_os_str(), "-nt".as_ref(), "-np".as_ref(), "-oj".as_ref(), "-of".as_ref(), saida.as_os_str()];
        rodar(&w.bin, &args).map_err(|e| format!("o Whisper falhou ({e})"))?;
        let raw = std::fs::read_to_string(saida.with_extension("json")).or_else(|_| std::fs::read_to_string(format!("{}.json", saida.display()))).map_err(|e| e.to_string())?;
        ler_json(&raw).ok_or_else(|| "resposta do Whisper ilegível".to_string())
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
        "pt" => "Ditado em português: confira o texto.",
        "en" => "Ditado em inglês: confira o texto.",
        "es" => "Ditado em espanhol: confira o texto.",
        _ => "Ditado pronto: confira o texto.",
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
                let ffmpeg = whisper().map(|w| w.ffmpeg).ok_or_else(|| falhou("o ditado precisa do ffmpeg"))?;
                let microfone = microfone_do_windows(&ffmpeg).ok_or_else(|| falhou("não achei um microfone"))?;
                // sem `-nostdin`: o ffmpeg para com "q" na entrada e fecha o WAV direito
                let mut c = Command::new(ffmpeg);
                c.args(["-hide_banner", "-loglevel", "error", "-f", "dshow", "-i"]).arg(format!("audio={microfone}")).args(["-ar", "16000", "-ac", "1", "-y"]).arg(&arquivo);
                c
            }
        };
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        // no Windows a entrada fica aberta: é por ela que o ffmpeg recebe o "q" de parar
        let entrada = if cfg!(windows) { Stdio::piped() } else { Stdio::null() };
        let filho = cmd.stdin(entrada).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| {
            let _ = std::fs::remove_dir_all(&pasta);
            format!("não deu para abrir o microfone ({e})")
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

    /// Para a gravação e devolve o arquivo e a pasta de trabalho (que passa a ser de quem chamou apagar).
    pub fn parar(mut self) -> Result<(PathBuf, PathBuf), String> {
        self.encerrar();
        let (arquivo, pasta) = (self.arquivo.clone(), std::mem::take(&mut self.pasta));
        if !arquivo.is_file() || std::fs::metadata(&arquivo).map(|m| m.len()).unwrap_or(0) == 0 {
            let _ = std::fs::remove_dir_all(&pasta);
            return Err("a gravação não saiu (o microfone está ligado?)".into());
        }
        Ok((arquivo, pasta))
    }
}

/// Sem janela de console para os programas que o app chama (no Windows).
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// O primeiro microfone que o DirectShow lista (`ffmpeg -list_devices true -f dshow -i dummy`).
#[cfg(windows)]
fn microfone_do_windows(ffmpeg: &Path) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = Command::new(ffmpeg).args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]).stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW).output().ok()?;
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
        let w = achar_whisper(&env, &existe).unwrap();
        assert_eq!(w.bin, PathBuf::from(r"C:\ferramentas\whisper-cli.exe"));
        assert_eq!(w.ffmpeg, PathBuf::from(r"C:\ferramentas\ffmpeg.exe"));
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
        let w = achar_whisper(&env, &existe).unwrap();
        assert_eq!(w.bin, PathBuf::from("/usr/bin/whisper-cli"));
        assert_eq!(w.modelo, PathBuf::from("/casa/.local/share/whisper/ggml-base.bin"));
        assert_eq!(w.idiomas, vec!["pt", "en"]);
        let sem = |p: &Path| p.to_str() == Some("/usr/bin/ffmpeg");
        assert!(achar_whisper(&env, &sem).unwrap_err().contains("whisper-cli"));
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
