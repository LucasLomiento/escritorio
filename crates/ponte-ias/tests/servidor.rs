//! O servidor MCP de ponta a ponta: o binário `escritorio-ias` aberto como o Claude Code abre (stdio), com programas
//! falsos no lugar do `codex`, do `agy` e do `gemini` (um `.cmd` no Windows, um script sh nos outros), que respondem
//! fixo, anotam os argumentos e a entrada e falham quando é para falhar. O PATH dos testes tem só a pasta dos falsos e a
//! do sistema, e as pastas padrão do `agy` (o `LOCALAPPDATA` e o `HOME`) ficam na pasta do teste: os programas de
//! verdade nunca rodam. Os dados ficam em `target/teste`.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ponte_ias::{Ajustes, AjustesIa, Ia, Modo};
use serde_json::{Value, json};

/// Como o programa falso se comporta.
#[derive(Clone, Copy)]
enum Falso {
    Responde,
    Falha,
    SemLogin,
    Demora,
    /// O `agy`: no `-p`, o JSON; senão lê a linha do `stream-json` da entrada e devolve os eventos.
    AgyResponde,
    /// O `agy` sem login (o erro no stderr).
    AgySemLogin,
    /// O `agy` antigo, que saía sem escrever nada.
    AgyMudo,
    /// O `codex` do Nemotron: como o [`Falso::Responde`], e anota se a variável da chave chegou (só "presente", nunca o
    /// valor).
    NvidiaResponde,
    /// O `codex` de uma IA cadastrada: como o [`Falso::NvidiaResponde`], com a variável da chave dela
    /// (`EXEMPLO_API_KEY`).
    PropriaResponde,
    /// O `codex` com a API da NVIDIA recusando: 401, 404 e 429 (o texto no stderr, como o Codex escreve).
    Nvidia401,
    Nvidia404,
    Nvidia429,
    /// O `codex` que gera imagem: copia o `modelo.png` da pasta dele para `$CODEX_HOME/generated_images/sess/` e diz o
    /// caminho na resposta final.
    CodexImagem,
    /// O `codex` que responde sem gerar imagem.
    CodexSemImagem,
    /// O `codex` sem cota.
    CodexCota,
    /// O `agy` que gera imagem: copia o `modelo.jpg` da pasta dele para `~/.gemini/antigravity-cli/brain/conv-1/` e
    /// devolve o `conversation_id`.
    AgyImagem,
    /// O `agy` sem cota de imagem.
    AgyCota,
}

#[cfg(windows)]
fn script(f: Falso) -> &'static str {
    match f {
        Falso::Responde => {
            "@echo off\r\necho %*> \"%~dp0args.txt\"\r\nfindstr \"^\" > \"%~dp0entrada.txt\"\r\n:laco\r\nif \"%~1\"==\"\" goto fim\r\nif \"%~1\"==\"--output-last-message\" echo resposta do arquivo> \"%~2\"\r\nshift\r\ngoto laco\r\n:fim\r\necho resposta da saida\r\nexit /b 0\r\n"
        }
        Falso::Falha => "@echo off\r\nfindstr \"^\" > nul\r\necho deu ruim 1>&2\r\nexit /b 3\r\n",
        Falso::SemLogin => "@echo off\r\nfindstr \"^\" > nul\r\necho Please set an Auth method in your settings.json 1>&2\r\nexit /b 1\r\n",
        // o ping (um filho) segura a saída: se ele não for encerrado junto, a chamada demora a voltar
        Falso::Demora => "@echo off\r\nping -n 30 127.0.0.1\r\nexit /b 0\r\n",
        // o .cmd passa pelo cmd.exe: o executor manda o pedido pela entrada (stream-json), nunca no -p
        Falso::AgyResponde => {
            "@echo off\r\necho %*> \"%~dp0args.txt\"\r\nfindstr \"^\" > \"%~dp0entrada.txt\"\r\necho {\"event\":\"assistant\",\"message\":{\"content\":\"resposta do agy\"}}\r\necho {\"event\":\"result\",\"status\":\"SUCCESS\"}\r\nexit /b 0\r\n"
        }
        Falso::AgySemLogin => "@echo off\r\nfindstr \"^\" > nul\r\necho Error: authentication required 1>&2\r\nexit /b 1\r\n",
        Falso::AgyMudo => "@echo off\r\nfindstr \"^\" > nul\r\nexit /b 0\r\n",
        Falso::NvidiaResponde => {
            "@echo off\r\necho %*> \"%~dp0args.txt\"\r\nif defined NVIDIA_API_KEY echo presente> \"%~dp0chave.txt\"\r\nfindstr \"^\" > \"%~dp0entrada.txt\"\r\n:laco\r\nif \"%~1\"==\"\" goto fim\r\nif \"%~1\"==\"--output-last-message\" echo resposta do nemotron> \"%~2\"\r\nshift\r\ngoto laco\r\n:fim\r\nexit /b 0\r\n"
        }
        Falso::PropriaResponde => {
            "@echo off\r\necho %*> \"%~dp0args.txt\"\r\nif defined EXEMPLO_API_KEY echo presente> \"%~dp0chave.txt\"\r\nfindstr \"^\" > \"%~dp0entrada.txt\"\r\n:laco\r\nif \"%~1\"==\"\" goto fim\r\nif \"%~1\"==\"--output-last-message\" echo resposta da cadastrada> \"%~2\"\r\nshift\r\ngoto laco\r\n:fim\r\nexit /b 0\r\n"
        }
        Falso::Nvidia401 => "@echo off\r\nfindstr \"^\" > nul\r\necho ERROR: unexpected status 401 Unauthorized: Authentication failed 1>&2\r\nexit /b 1\r\n",
        Falso::Nvidia404 => "@echo off\r\nfindstr \"^\" > nul\r\necho ERROR: unexpected status 404 Not Found 1>&2\r\nexit /b 1\r\n",
        Falso::Nvidia429 => "@echo off\r\nfindstr \"^\" > nul\r\necho ERROR: unexpected status 429 Too Many Requests 1>&2\r\nexit /b 1\r\n",
        // os de imagem: script_de_imagem
        _ => "",
    }
}

#[cfg(unix)]
fn script(f: Falso) -> &'static str {
    match f {
        Falso::Responde => {
            "#!/bin/sh\nd=$(dirname \"$0\")\necho \"$@\" > \"$d/args.txt\"\ncat > \"$d/entrada.txt\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--output-last-message\" ]; then echo \"resposta do arquivo\" > \"$2\"; fi\n  shift\ndone\necho \"resposta da saida\"\n"
        }
        Falso::Falha => "#!/bin/sh\ncat > /dev/null\necho 'deu ruim' >&2\nexit 3\n",
        Falso::SemLogin => "#!/bin/sh\ncat > /dev/null\necho 'Please set an Auth method in your settings.json' >&2\nexit 1\n",
        Falso::Demora => "#!/bin/sh\nsleep 30\n",
        Falso::AgyResponde => {
            "#!/bin/sh\nd=$(dirname \"$0\")\nprintf '%s\\n' \"$@\" > \"$d/args.txt\"\ncat > \"$d/entrada.txt\"\nfor a in \"$@\"; do\n  if [ \"$a\" = \"-p\" ]; then echo '{\"status\":\"SUCCESS\",\"response\":\"resposta do agy\"}'; exit 0; fi\ndone\necho '{\"event\":\"assistant\",\"message\":{\"content\":\"resposta do agy\"}}'\necho '{\"event\":\"result\",\"status\":\"SUCCESS\"}'\n"
        }
        Falso::AgySemLogin => "#!/bin/sh\ncat > /dev/null\necho 'Error: authentication required' >&2\nexit 1\n",
        Falso::AgyMudo => "#!/bin/sh\ncat > /dev/null\n",
        Falso::NvidiaResponde => {
            "#!/bin/sh\nd=$(dirname \"$0\")\nprintf '%s\\n' \"$@\" > \"$d/args.txt\"\nif [ -n \"$NVIDIA_API_KEY\" ]; then echo presente > \"$d/chave.txt\"; fi\ncat > \"$d/entrada.txt\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--output-last-message\" ]; then echo \"resposta do nemotron\" > \"$2\"; fi\n  shift\ndone\n"
        }
        Falso::PropriaResponde => {
            "#!/bin/sh\nd=$(dirname \"$0\")\nprintf '%s\\n' \"$@\" > \"$d/args.txt\"\nif [ -n \"$EXEMPLO_API_KEY\" ]; then echo presente > \"$d/chave.txt\"; fi\ncat > \"$d/entrada.txt\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--output-last-message\" ]; then echo \"resposta da cadastrada\" > \"$2\"; fi\n  shift\ndone\n"
        }
        Falso::Nvidia401 => "#!/bin/sh\ncat > /dev/null\necho 'ERROR: unexpected status 401 Unauthorized: Authentication failed' >&2\nexit 1\n",
        Falso::Nvidia404 => "#!/bin/sh\ncat > /dev/null\necho 'ERROR: unexpected status 404 Not Found' >&2\nexit 1\n",
        Falso::Nvidia429 => "#!/bin/sh\ncat > /dev/null\necho 'ERROR: unexpected status 429 Too Many Requests' >&2\nexit 1\n",
        _ => "",
    }
}

/// Os programas falsos de imagem (uma linha por item; o fim de linha de cada sistema).
fn script_de_imagem(f: Falso) -> Option<String> {
    let win = cfg!(windows);
    let linhas: Vec<&str> = match (f, win) {
        (Falso::CodexImagem, true) => vec![
            "@echo off",
            r#"echo %*> "%~dp0args.txt""#,
            r#"findstr "^" > "%~dp0entrada.txt""#,
            r#"mkdir "%CODEX_HOME%\generated_images\sess" 2>nul"#,
            r#"copy /b "%~dp0modelo.png" "%CODEX_HOME%\generated_images\sess\ig_1.png" >nul"#,
            ":laco",
            r#"if "%~1"=="" goto fim"#,
            r#"if "%~1"=="--output-last-message" echo %CODEX_HOME%\generated_images\sess\ig_1.png> "%~2""#,
            "shift",
            "goto laco",
            ":fim",
            r#"echo {"type":"turn.completed"}"#,
            "exit /b 0",
        ],
        (Falso::CodexImagem, false) => vec![
            "#!/bin/sh",
            r#"d=$(dirname "$0")"#,
            r#"printf '%s\n' "$@" > "$d/args.txt""#,
            r#"cat > "$d/entrada.txt""#,
            r#"mkdir -p "$CODEX_HOME/generated_images/sess""#,
            r#"cp "$d/modelo.png" "$CODEX_HOME/generated_images/sess/ig_1.png""#,
            "while [ $# -gt 0 ]; do",
            r#"  if [ "$1" = "--output-last-message" ]; then echo "$CODEX_HOME/generated_images/sess/ig_1.png" > "$2"; fi"#,
            "  shift",
            "done",
            r#"echo '{"type":"turn.completed"}'"#,
        ],
        (Falso::CodexSemImagem, true) => vec![
            "@echo off",
            r#"findstr "^" > nul"#,
            ":laco",
            r#"if "%~1"=="" goto fim"#,
            r#"if "%~1"=="--output-last-message" echo Desculpe, nao consegui.> "%~2""#,
            "shift",
            "goto laco",
            ":fim",
            "exit /b 0",
        ],
        (Falso::CodexSemImagem, false) => vec![
            "#!/bin/sh",
            "cat > /dev/null",
            "while [ $# -gt 0 ]; do",
            r#"  if [ "$1" = "--output-last-message" ]; then echo 'Desculpe, nao consegui.' > "$2"; fi"#,
            "  shift",
            "done",
        ],
        (Falso::CodexCota, true) => vec!["@echo off", r#"findstr "^" > nul"#, "echo ERROR: You've hit your usage limit. Try again later. 1>&2", "exit /b 1"],
        (Falso::CodexCota, false) => vec!["#!/bin/sh", "cat > /dev/null", r#"echo "ERROR: You've hit your usage limit. Try again later." >&2"#, "exit 1"],
        // o copy guarda a data do original: o copy /b +,, a atualiza (a imagem do agy é procurada pela data)
        (Falso::AgyImagem, true) => vec![
            "@echo off",
            r#"echo %*> "%~dp0args.txt""#,
            r#"findstr "^" > "%~dp0entrada.txt""#,
            r#"set b=%USERPROFILE%\.gemini\antigravity-cli\brain\conv-1"#,
            r#"mkdir "%b%" 2>nul"#,
            r#"copy /b "%~dp0modelo.jpg" "%b%\gato.jpg" >nul"#,
            r#"pushd "%b%""#,
            "copy /b gato.jpg +,, >nul",
            "popd",
            r#"echo {"event":"result","result":{"status":"SUCCESS","response":"pronto","conversation_id":"conv-1"}}"#,
            "exit /b 0",
        ],
        (Falso::AgyImagem, false) => vec![
            "#!/bin/sh",
            r#"d=$(dirname "$0")"#,
            r#"printf '%s\n' "$@" > "$d/args.txt""#,
            r#"cat > "$d/entrada.txt""#,
            r#"b="$HOME/.gemini/antigravity-cli/brain/conv-1""#,
            r#"mkdir -p "$b""#,
            r#"cp "$d/modelo.jpg" "$b/gato.jpg""#,
            r#"for a in "$@"; do"#,
            r#"  if [ "$a" = "-p" ]; then echo '{"status":"SUCCESS","response":"pronto","conversation_id":"conv-1"}'; exit 0; fi"#,
            "done",
            r#"echo '{"event":"result","result":{"status":"SUCCESS","response":"pronto","conversation_id":"conv-1"}}'"#,
        ],
        (Falso::AgyCota, true) => vec![
            "@echo off",
            r#"findstr "^" > nul"#,
            r#"echo {"status":"ERROR","error":"RESOURCE_EXHAUSTED: image quota exceeded (429)","conversation_id":"conv-2"}"#,
            "exit /b 0",
        ],
        (Falso::AgyCota, false) => vec!["#!/bin/sh", "cat > /dev/null", r#"echo '{"status":"ERROR","error":"RESOURCE_EXHAUSTED: image quota exceeded (429)","conversation_id":"conv-2"}'"#],
        _ => return None,
    };
    let fim = if win { "\r\n" } else { "\n" };
    Some(linhas.iter().map(|l| format!("{l}{fim}")).collect())
}

/// Uma pasta de teste: os programas falsos em `bin/`, o projeto em `proj/` e os dados em `dados/`.
struct Cena {
    _dir: tempfile::TempDir,
    raiz: PathBuf,
}

impl Cena {
    fn nova() -> Cena {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).unwrap().join("target").join("teste").join("ponte-ias");
        std::fs::create_dir_all(&base).unwrap();
        let dir = tempfile::tempdir_in(&base).unwrap();
        let raiz = dir.path().to_path_buf();
        for d in ["bin", "proj", "dados"] {
            std::fs::create_dir_all(raiz.join(d)).unwrap();
        }
        Cena { _dir: dir, raiz }
    }

    fn bin(&self) -> PathBuf {
        self.raiz.join("bin")
    }

    fn proj(&self) -> PathBuf {
        self.raiz.join("proj")
    }

    fn dados(&self) -> PathBuf {
        self.raiz.join("dados")
    }

    /// A pasta "pessoal" do servidor (o `LOCALAPPDATA` e o `HOME` dele), onde ficam as pastas padrão do `agy`.
    fn casa(&self) -> PathBuf {
        self.raiz.join("casa")
    }

    /// A pasta padrão do `agy` dentro da [`Cena::casa`].
    fn pasta_padrao_do_agy(&self) -> PathBuf {
        if cfg!(windows) { self.casa().join("agy").join("bin") } else { self.casa().join(".local").join("bin") }
    }

    /// Põe um programa falso em `bin/` (cada um na sua pasta, para os arquivos anotados não se misturarem).
    fn falso(&self, nome: &str, f: Falso) -> PathBuf {
        self.falso_em(&self.bin().join(format!("{nome}-falso")), nome, f)
    }

    fn falso_em(&self, d: &Path, nome: &str, f: Falso) -> PathBuf {
        std::fs::create_dir_all(d).unwrap();
        let arq = d.join(if cfg!(windows) { format!("{nome}.cmd") } else { nome.to_string() });
        std::fs::write(&arq, script_de_imagem(f).unwrap_or_else(|| script(f).to_string())).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&arq, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        arq
    }

    /// O PATH do servidor: a pasta dada e as do sistema (nunca a do npm da pessoa).
    fn path(&self, extra: Option<&Path>) -> std::ffi::OsString {
        let mut v: Vec<PathBuf> = extra.into_iter().map(Path::to_path_buf).collect();
        if cfg!(windows) {
            let raiz = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
            v.extend([raiz.join("System32"), raiz]);
        } else {
            v.push(sistema_sem_ias());
        }
        std::env::join_paths(v).unwrap()
    }

    fn ajustes(&self) -> Ajustes {
        Ajustes { dados: self.dados(), idioma: "pt".into(), ..Default::default() }
    }
}

/// As IAs que podem estar instaladas no sistema (o Codex do pacman fica em `/usr/bin`).
#[cfg(unix)]
const IAS_DO_SISTEMA: [&str; 3] = ["codex", "gemini", "agy"];

/// O `/usr/bin` e o `/bin` sem as IAs que o computador de quem roda os testes tenha: uma pasta do teste com links para
/// todo o resto. Sem isso, "nenhuma IA no PATH" acharia o Codex instalado de verdade.
#[cfg(unix)]
fn sistema_sem_ias() -> PathBuf {
    static PASTA: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PASTA
        .get_or_init(|| {
            let base = Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).unwrap().join("target").join("teste").join("ponte-ias");
            // a mesma pasta em toda execução (os links que faltarem são criados; nunca o de uma IA)
            let d = base.join("sistema-sem-ias");
            std::fs::create_dir_all(&d).unwrap();
            for ia in IAS_DO_SISTEMA {
                let _ = std::fs::remove_file(d.join(ia));
            }
            for sis in ["/usr/bin", "/bin"] {
                let Ok(rd) = std::fs::read_dir(sis) else { continue };
                for e in rd.flatten() {
                    let nome = e.file_name();
                    if IAS_DO_SISTEMA.iter().any(|ia| nome == *ia) || d.join(&nome).symlink_metadata().is_ok() {
                        continue;
                    }
                    let _ = std::os::unix::fs::symlink(e.path(), d.join(&nome));
                }
            }
            d
        })
        .clone()
}

#[cfg(not(unix))]
fn sistema_sem_ias() -> PathBuf {
    unreachable!("no Windows o PATH do teste é o do System32")
}

/// O servidor aberto, como o Claude Code abre.
struct Servidor {
    filho: Child,
    entrada: Option<ChildStdin>,
    linhas: mpsc::Receiver<Value>,
    avisos: Vec<Value>,
}

/// O valor falso da chave nos testes (só no ambiente do servidor aberto aqui; nunca escrito na saída).
const CHAVE_FALSA: &str = "nvapi-chave-falsa-de-teste";

/// A variável da chave da IA cadastrada dos testes (um serviço de exemplo; nada roda de verdade).
const VAR_EXEMPLO: &str = "EXEMPLO_API_KEY";

impl Servidor {
    /// Abre sem a variável da chave da NVIDIA (mesmo que a pessoa que roda os testes a tenha).
    fn abrir(cena: &Cena, ajustes: &Ajustes, path_extra: Option<&Path>) -> Servidor {
        Servidor::abrir_com(cena, ajustes, path_extra, false)
    }

    /// Abre com ou sem a variável da chave da NVIDIA (com: o [`CHAVE_FALSA`]).
    fn abrir_com(cena: &Cena, ajustes: &Ajustes, path_extra: Option<&Path>, chave: bool) -> Servidor {
        let vars: &[&str] = if chave { &[ponte_ias::ajustes::VAR_CHAVE_NVIDIA] } else { &[] };
        Servidor::abrir_com_variaveis(cena, ajustes, path_extra, vars)
    }

    /// Abre com as variáveis de chave dadas (cada uma com o [`CHAVE_FALSA`]); as dos testes que não foram dadas saem do
    /// ambiente (mesmo que a pessoa que roda os testes as tenha).
    fn abrir_com_variaveis(cena: &Cena, ajustes: &Ajustes, path_extra: Option<&Path>, vars: &[&str]) -> Servidor {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_escritorio-ias"));
        for v in [ponte_ias::ajustes::VAR_CHAVE_NVIDIA, VAR_EXEMPLO] {
            cmd.env_remove(v);
        }
        for v in vars {
            cmd.env(v, CHAVE_FALSA);
        }
        let mut filho = cmd
            .current_dir(cena.proj())
            .env(ponte_ias::VAR_AJUSTES, serde_json::to_string(ajustes).unwrap())
            .env("PATH", cena.path(path_extra))
            .env("LOCALAPPDATA", cena.casa())
            .env("HOME", cena.casa())
            // as pastas do Codex e do agy (onde ficam as imagens geradas) também na do teste: nunca as de verdade
            .env("USERPROFILE", cena.casa())
            .env("CODEX_HOME", cena.casa().join(".codex"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let saida = filho.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(saida).lines().map_while(Result::ok) {
                if tx.send(serde_json::from_str::<Value>(&l).unwrap()).is_err() {
                    break;
                }
            }
        });
        let entrada = filho.stdin.take();
        let mut s = Servidor { filho, entrada, linhas: rx, avisos: Vec::new() };
        let r = s.pedir(0, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "teste", "version": "0"}}));
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        s.mandar(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        s
    }

    fn mandar(&mut self, v: Value) {
        let e = self.entrada.as_mut().unwrap();
        writeln!(e, "{v}").unwrap();
        e.flush().unwrap();
    }

    /// A resposta ao pedido `id` (as notificações no caminho ficam em `avisos`).
    fn esperar(&mut self, id: u64, ate: Duration) -> Option<Value> {
        let limite = Instant::now() + ate;
        while let Some(falta) = limite.checked_duration_since(Instant::now()) {
            let Ok(m) = self.linhas.recv_timeout(falta) else { return None };
            if m["id"] == json!(id) {
                return Some(m);
            }
            self.avisos.push(m);
        }
        None
    }

    fn pedir(&mut self, id: u64, metodo: &str, params: Value) -> Value {
        self.mandar(json!({"jsonrpc": "2.0", "id": id, "method": metodo, "params": params}));
        self.esperar(id, Duration::from_secs(30)).unwrap_or_else(|| panic!("sem resposta ao {metodo}"))
    }

    fn ferramentas(&mut self, id: u64) -> Vec<String> {
        let r = self.pedir(id, "tools/list", json!({}));
        r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
    }

    /// Chama uma ferramenta: (o texto, se é erro).
    fn chamar(&mut self, id: u64, nome: &str, args: Value) -> (String, bool) {
        let r = self.pedir(id, "tools/call", json!({"name": nome, "arguments": args}));
        let res = &r["result"];
        (res["content"][0]["text"].as_str().unwrap_or_default().to_string(), res["isError"].as_bool().unwrap())
    }

    /// Fecha a entrada (o Claude Code saiu) e espera o servidor acabar.
    fn fechar(mut self) {
        drop(self.entrada.take());
        let limite = Instant::now() + Duration::from_secs(15);
        while Instant::now() < limite {
            if self.filho.try_wait().unwrap().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.filho.kill();
        panic!("o servidor não saiu com a entrada fechada");
    }
}

fn ligada(modo: Modo, limite: u32, programa: Option<PathBuf>) -> AjustesIa {
    AjustesIa { modo, limite_diario: limite, programa }
}

#[test]
fn lista_so_as_ias_ligadas_e_instaladas() {
    let cena = Cena::nova();
    // nada ligado: nenhuma ferramenta (mesmo com os programas no PATH)
    let gemini = cena.falso("gemini", Falso::Responde);
    let codex = cena.falso("codex", Falso::Responde);
    let mut s = Servidor::abrir(&cena, &cena.ajustes(), gemini.parent());
    assert!(s.ferramentas(1).is_empty());
    let r = s.pedir(2, "ping", json!({}));
    assert_eq!(r["result"], json!({}));
    let r = s.pedir(3, "resources/list", json!({}));
    assert_eq!(r["error"]["code"], -32601);
    s.fechar();

    // ligadas, mas sem programa (o PATH não tem nenhum)
    let mut a = cena.ajustes();
    a.gemini = ligada(Modo::Auto, 0, None);
    a.chatgpt = ligada(Modo::Pedir, 0, None);
    let mut s = Servidor::abrir(&cena, &a, None);
    assert!(s.ferramentas(1).is_empty());
    s.fechar();

    // o Gemini achado no PATH; o ChatGPT pelo caminho que o app achou
    a.chatgpt.programa = Some(codex.clone());
    let mut s = Servidor::abrir(&cena, &a, gemini.parent());
    let r = s.pedir(1, "tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    let nomes: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(nomes, ["pedir_ao_chatgpt", "pedir_ao_gemini"]);
    // no "Só quando eu pedir", a descrição diz isso; as duas dizem para que servem
    let desc = |n: usize| tools[n]["description"].as_str().unwrap().to_string();
    assert!(desc(0).contains("second opinion") && desc(0).ends_with("Only call this tool when the user explicitly asks for ChatGPT."));
    assert!(desc(1).contains("huge logs") && desc(1).contains("PDFs, audio or video") && !desc(1).contains("Only call"));
    // os planos (sem nenhum nos ajustes: o Gratuito) mudam o que se diz: o Luna no ChatGPT, o Hydrogen no Gemini
    assert!(desc(0).contains("ChatGPT Free plan it runs GPT-6 Luna") && desc(1).contains("Gemini 4 Hydrogen"), "{}", desc(0));
    assert_eq!(tools[1]["inputSchema"]["required"], json!(["prompt"]));
    s.fechar();

    // desligada não entra, mesmo instalada
    a.gemini.modo = Modo::Desligado;
    let mut s = Servidor::abrir(&cena, &a, gemini.parent());
    assert_eq!(s.ferramentas(1), ["pedir_ao_chatgpt"]);
    s.fechar();
}

#[test]
fn chamadas_com_sucesso_registro_e_contagem() {
    let cena = Cena::nova();
    let codex = cena.falso("codex", Falso::Responde);
    let gemini = cena.falso("gemini", Falso::Responde);
    std::fs::create_dir_all(cena.proj().join("src")).unwrap();
    let mut a = cena.ajustes();
    a.chatgpt = ligada(Modo::Auto, 0, Some(codex.clone()));
    a.gemini = ligada(Modo::Auto, 0, Some(gemini.clone()));
    let mut s = Servidor::abrir(&cena, &a, None);

    // o Codex: a resposta do --output-last-message, o sandbox só leitura, o pedido pela entrada
    let (texto, erro) = s.chamar(1, "pedir_ao_chatgpt", json!({"prompt": "Revise a função soma", "paths": ["src"]}));
    assert_eq!((texto.as_str(), erro), ("resposta do arquivo", false));
    let args = std::fs::read_to_string(codex.parent().unwrap().join("args.txt")).unwrap();
    for a in ["exec", "--sandbox", "read-only", "--skip-git-repo-check", "--output-last-message"] {
        assert!(args.contains(a), "{a}: {args}");
    }
    assert!(args.trim_end().ends_with(" -"), "{args}");
    let entrada = std::fs::read_to_string(codex.parent().unwrap().join("entrada.txt")).unwrap();
    assert!(entrada.contains("Revise a função soma"));
    assert!(entrada.contains(&cena.proj().join("src").display().to_string()));
    // o arquivo da resposta não fica para trás
    assert!(std::fs::read_dir(cena.dados().join("tmp")).unwrap().next().is_none());

    // o Gemini: a saída padrão, sem poder editar
    let (texto, erro) = s.chamar(2, "pedir_ao_gemini", json!({"prompt": "Resuma o repositório"}));
    assert_eq!((texto.as_str(), erro), ("resposta da saida", false));
    let args = std::fs::read_to_string(gemini.parent().unwrap().join("args.txt")).unwrap();
    assert!(args.contains("--approval-mode default -p") || args.contains("--approval-mode default \"-p\""), "{args}");
    assert!(!args.contains("yolo"));

    // um caminho que não existe: erro, sem rodar e sem contar
    let (texto, erro) = s.chamar(3, "pedir_ao_gemini", json!({"prompt": "x", "paths": ["nao-existe.pdf"]}));
    assert!(erro && texto.starts_with("não achei o caminho"), "{texto}");
    // ferramenta que não existe
    let (texto, erro) = s.chamar(4, "pedir_ao_claude", json!({"prompt": "x"}));
    assert!(erro && texto.contains("ferramenta desconhecida"));
    s.fechar();

    let hoje = ponte_ias::contagem::hoje();
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Chatgpt, &hoje), 1);
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Gemini, &hoje), 1);
    // a ferramenta que não existe não chega a ser uma chamada: fica fora do registro
    let reg = ponte_ias::registro::ler(&cena.dados());
    assert_eq!(reg.len(), 3);
    assert_eq!((reg[0].ia, reg[0].pedido.as_str(), reg[0].resposta, reg[0].erro.as_deref()), (Ia::Chatgpt, "Revise a função soma", "resposta do arquivo".len(), None));
    assert_eq!(reg[0].pasta, cena.proj().display().to_string());
    assert!(reg[2].erro.as_deref().unwrap().starts_with("não achei o caminho"));
}

#[test]
fn erro_do_programa_e_falta_de_login() {
    let cena = Cena::nova();
    let codex = cena.falso("codex", Falso::Falha);
    let gemini = cena.falso("gemini", Falso::SemLogin);
    let mut a = cena.ajustes();
    a.chatgpt = ligada(Modo::Auto, 0, Some(codex));
    a.gemini = ligada(Modo::Pedir, 0, Some(gemini));
    let mut s = Servidor::abrir(&cena, &a, None);
    let (texto, erro) = s.chamar(1, "pedir_ao_chatgpt", json!({"prompt": "oi"}));
    assert!(erro);
    assert!(texto.starts_with("o Codex CLI saiu com erro (3): deu ruim"), "{texto}");

    // sem login: o erro curto e a ferramenta sai da lista (com o aviso ao cliente) até a próxima sessão
    let (texto, erro) = s.chamar(2, "pedir_ao_gemini", json!({"prompt": "oi"}));
    assert_eq!((texto.as_str(), erro), ("o Gemini CLI não está conectado; rode `gemini` no terminal para entrar", true));
    assert_eq!(s.ferramentas(3), ["pedir_ao_chatgpt"]);
    assert!(s.avisos.iter().any(|m| m["method"] == "notifications/tools/list_changed"));
    let (texto, erro) = s.chamar(4, "pedir_ao_gemini", json!({"prompt": "oi"}));
    assert!(erro && texto.contains("ferramenta desconhecida"));
    s.fechar();
    let reg = ponte_ias::registro::ler(&cena.dados());
    assert_eq!(reg.len(), 2);
    assert!(reg[1].erro.as_deref().unwrap().contains("não está conectado"));
}

#[test]
fn tempo_esgotado_encerra_o_programa_e_os_filhos() {
    let cena = Cena::nova();
    let gemini = cena.falso("gemini", Falso::Demora);
    let mut a = cena.ajustes();
    a.gemini = ligada(Modo::Auto, 0, Some(gemini));
    a.tempo_maximo_s = 1;
    let mut s = Servidor::abrir(&cena, &a, None);
    let inicio = Instant::now();
    let (texto, erro) = s.chamar(1, "pedir_ao_gemini", json!({"prompt": "demore"}));
    assert_eq!((texto.as_str(), erro), ("o Gemini CLI não respondeu em 1 s e foi encerrado", true));
    // o filho (que segura a saída) saiu junto: nada de esperar os 30 s dele nem os 3 s da leitura
    assert!(inicio.elapsed() < Duration::from_millis(3500), "{:?}", inicio.elapsed());
    s.fechar();
}

#[test]
fn limite_do_dia() {
    let cena = Cena::nova();
    let gemini = cena.falso("gemini", Falso::Responde);
    let mut a = cena.ajustes();
    a.gemini = ligada(Modo::Auto, 2, Some(gemini));
    let mut s = Servidor::abrir(&cena, &a, None);
    assert!(!s.chamar(1, "pedir_ao_gemini", json!({"prompt": "um"})).1);
    assert!(!s.chamar(2, "pedir_ao_gemini", json!({"prompt": "dois"})).1);
    let (texto, erro) = s.chamar(3, "pedir_ao_gemini", json!({"prompt": "três"}));
    assert!(erro);
    assert_eq!(texto, "limite do dia atingido: 2 chamadas ao Gemini por dia. Para mudar: Configurações > Outras IAs, no Office.");
    s.fechar();
    // outro servidor (outra sessão) divide a mesma conta
    let mut s = Servidor::abrir(&cena, &a, None);
    assert!(s.chamar(1, "pedir_ao_gemini", json!({"prompt": "quatro"})).1);
    s.fechar();
    assert_eq!(ponte_ias::registro::ler(&cena.dados()).len(), 4);
}

#[test]
fn cancelar_encerra_sem_resposta_e_fechar_a_entrada_tambem() {
    let cena = Cena::nova();
    let gemini = cena.falso("gemini", Falso::Demora);
    let mut a = cena.ajustes();
    a.gemini = ligada(Modo::Auto, 0, Some(gemini));
    let mut s = Servidor::abrir(&cena, &a, None);
    s.mandar(json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "pedir_ao_gemini", "arguments": {"prompt": "demore"}}}));
    std::thread::sleep(Duration::from_millis(300));
    s.mandar(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 7, "reason": "teste"}}));
    // cancelada: o cliente não espera resposta; o servidor continua atendendo
    assert!(s.esperar(7, Duration::from_millis(1500)).is_none());
    assert_eq!(s.pedir(8, "ping", json!({}))["result"], json!({}));
    let inicio = Instant::now();
    s.mandar(json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "pedir_ao_gemini", "arguments": {"prompt": "demore de novo"}}}));
    std::thread::sleep(Duration::from_millis(300));
    // o Claude Code saiu no meio: a chamada é encerrada e o servidor sai logo
    s.fechar();
    assert!(inicio.elapsed() < Duration::from_secs(10));
    let reg = ponte_ias::registro::ler(&cena.dados());
    assert_eq!(reg.len(), 2);
    assert!(reg.iter().all(|e| e.erro.as_deref() == Some("cancelado")));
}

#[test]
fn o_gemini_pelo_agy_que_ganha_do_gemini_cli() {
    let cena = Cena::nova();
    let gemini = cena.falso("gemini", Falso::Responde);
    let agy = cena.falso_em(gemini.parent().unwrap(), "agy", Falso::AgyResponde);
    std::fs::create_dir_all(cena.proj().join("docs")).unwrap();
    let mut a = cena.ajustes();
    a.gemini = ligada(Modo::Auto, 0, None);
    // os dois no PATH: o agy
    let mut s = Servidor::abrir(&cena, &a, agy.parent());
    let (texto, erro) = s.chamar(1, "pedir_ao_gemini", json!({"prompt": "Resuma \"o\" repositório", "paths": ["docs"]}));
    assert_eq!((texto.as_str(), erro), ("resposta do agy", false));
    s.fechar();
    let args = std::fs::read_to_string(agy.parent().unwrap().join("args.txt")).unwrap();
    for x in ["--mode", "plan", "--sandbox", "--settings", "--print-timeout", "570s"] {
        assert!(args.contains(x), "{x}: {args}");
    }
    assert!(!args.contains("--disable-slash-commands"), "{args}");
    assert!(!args.contains("dangerously") && !args.contains("approval-mode") && !args.contains("yolo"), "{args}");
    let entrada = std::fs::read_to_string(agy.parent().unwrap().join("entrada.txt")).unwrap();
    if cfg!(windows) {
        // o .cmd: o pedido pela entrada, numa linha de stream-json
        assert!(args.contains("--input-format stream-json --output-format stream-json"), "{args}");
        let v: Value = serde_json::from_str(entrada.trim()).unwrap();
        assert_eq!(v["event"], "user");
        let pedido = v["message"]["content"].as_str().unwrap();
        assert!(pedido.contains("Resuma \"o\" repositório") && pedido.contains("(folder)"), "{pedido}");
    } else {
        // o programa direto: o pedido no -p e a entrada fechada
        assert!(args.contains("--output-format\njson\n-p\n") && args.contains("Resuma \"o\" repositório"), "{args}");
        assert!(entrada.is_empty());
    }
    let reg = ponte_ias::registro::ler(&cena.dados());
    assert_eq!((reg.len(), reg[0].ia, reg[0].resposta), (1, Ia::Gemini, "resposta do agy".len()));

    // só o gemini: ele, como antes
    std::fs::remove_file(&agy).unwrap();
    let mut s = Servidor::abrir(&cena, &a, gemini.parent());
    assert_eq!(s.chamar(1, "pedir_ao_gemini", json!({"prompt": "oi"})), ("resposta da saida".to_string(), false));
    s.fechar();
}

#[test]
fn o_agy_fora_do_path_na_pasta_padrao() {
    let cena = Cena::nova();
    let agy = cena.falso_em(&cena.pasta_padrao_do_agy(), "agy", Falso::AgyResponde);
    let mut a = cena.ajustes();
    a.gemini = ligada(Modo::Pedir, 0, None);
    // o PATH sem nenhum falso: o agy da pasta padrão
    let mut s = Servidor::abrir(&cena, &a, None);
    // pelo agy (e o plano do Google, sem nenhum nos ajustes, o Gratuito), também a gerar_imagem
    assert_eq!(s.ferramentas(1), ["pedir_ao_gemini", "gerar_imagem"]);
    assert_eq!(s.chamar(2, "pedir_ao_gemini", json!({"prompt": "oi"})), ("resposta do agy".to_string(), false));
    s.fechar();
    assert!(agy.parent().unwrap().join("args.txt").is_file());
}

#[test]
fn o_agy_sem_login_e_o_agy_antigo_que_nao_escreve_nada() {
    let cena = Cena::nova();
    let sem = cena.falso("agy", Falso::AgySemLogin);
    let mudo = cena.falso_em(&cena.bin().join("mudo"), "agy", Falso::AgyMudo);
    let mut a = cena.ajustes();
    a.gemini = ligada(Modo::Auto, 0, Some(sem));
    let mut s = Servidor::abrir(&cena, &a, None);
    let (texto, erro) = s.chamar(1, "pedir_ao_gemini", json!({"prompt": "oi"}));
    assert_eq!((texto.as_str(), erro), ("o Antigravity CLI não está conectado: abra um terminal e rode `agy` para entrar com a sua conta do Google", true));
    assert!(s.ferramentas(2).is_empty());
    s.fechar();

    a.gemini.programa = Some(mudo);
    let mut s = Servidor::abrir(&cena, &a, None);
    let (texto, erro) = s.chamar(1, "pedir_ao_gemini", json!({"prompt": "oi"}));
    assert!(erro && texto.contains("agy update"), "{texto}");
    // continua na lista: pode ter sido uma vez
    assert_eq!(s.ferramentas(2), ["pedir_ao_gemini", "gerar_imagem"]);
    s.fechar();
}

#[test]
fn o_nemotron_pelo_codex_so_com_a_chave_da_nvidia() {
    let cena = Cena::nova();
    let codex = cena.falso("codex", Falso::NvidiaResponde);
    std::fs::create_dir_all(cena.proj().join("logs")).unwrap();
    std::fs::write(cena.proj().join("tela.png"), "x").unwrap();
    let mut a = cena.ajustes();
    a.nemotron = ligada(Modo::Auto, 0, Some(codex.clone()));
    a.chatgpt = ligada(Modo::Pedir, 0, Some(codex.clone()));
    // sem a variável da chave: o ChatGPT (o mesmo Codex) sim, o Nemotron não
    let mut s = Servidor::abrir(&cena, &a, None);
    assert_eq!(s.ferramentas(1), ["pedir_ao_chatgpt"]);
    s.fechar();

    // com a chave: as duas, e a descrição do Nemotron diz para que serve e que os dados vão à NVIDIA
    a.modelo_nemotron = "nvidia/nemotron-3.5-lightning-30b-a3b".into();
    let mut s = Servidor::abrir_com(&cena, &a, None, true);
    let r = s.pedir(1, "tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    let nomes: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(nomes, ["pedir_ao_chatgpt", "pedir_ao_nemotron"]);
    let desc = tools[1]["description"].as_str().unwrap();
    assert!(desc.contains("summarizing long logs") && desc.contains("NVIDIA's servers") && desc.contains("Not for hard architecture decisions"), "{desc}");
    assert_eq!(tools[1]["title"], "Ask Nemotron");

    let (texto, erro) = s.chamar(2, "pedir_ao_nemotron", json!({"prompt": "Resuma os logs", "paths": ["logs", "tela.png"]}));
    assert_eq!((texto.as_str(), erro), ("resposta do nemotron", false));
    s.fechar();
    let pasta_do_falso = codex.parent().unwrap();
    let args = std::fs::read_to_string(pasta_do_falso.join("args.txt")).unwrap();
    // o argv: o Codex só leitura, a imagem, o provedor da NVIDIA (cada -c um argumento) e o modelo escolhido
    for x in [
        "exec",
        "--image",
        "--sandbox",
        "read-only",
        "--skip-git-repo-check",
        "--ephemeral",
        "-c",
        "model_provider=nvidia",
        "model_providers.nvidia.name=",
        "model_providers.nvidia.base_url=",
        "https://integrate.api.nvidia.com/v1",
        "model_providers.nvidia.env_key=",
        "NVIDIA_API_KEY",
        "model_providers.nvidia.wire_api=",
        "responses",
        "web_search=",
        "-m",
        "nvidia/nemotron-3.5-lightning-30b-a3b",
        "--output-last-message",
    ] {
        assert!(args.contains(x), "{x}: {args}");
    }
    assert!(args.find("--skip-git-repo-check").unwrap() < args.find("-m").unwrap() && args.find("-m").unwrap() < args.find("--cd").unwrap(), "{args}");
    assert!(!args.contains("dangerously") && !args.contains("workspace-write"), "{args}");
    // a chave chega ao Codex pelo ambiente herdado, nunca pelos argumentos nem pela entrada
    assert_eq!(std::fs::read_to_string(pasta_do_falso.join("chave.txt")).unwrap().trim(), "presente");
    assert!(!args.contains(CHAVE_FALSA));
    let entrada = std::fs::read_to_string(pasta_do_falso.join("entrada.txt")).unwrap();
    assert!(entrada.contains("Resuma os logs") && !entrada.contains(CHAVE_FALSA));
    // contada à parte e anotada no registro, sem a chave
    let hoje = ponte_ias::contagem::hoje();
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Nemotron, &hoje), 1);
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Chatgpt, &hoje), 0);
    let reg = ponte_ias::registro::ler(&cena.dados());
    assert_eq!((reg.len(), reg[0].ia, reg[0].resposta), (1, Ia::Nemotron, "resposta do nemotron".len()));
    let bruto = std::fs::read_to_string(ponte_ias::registro::arquivo(&cena.dados())).unwrap();
    assert!(bruto.contains("\"ia\":\"nemotron\"") && !bruto.contains(CHAVE_FALSA) && !bruto.contains("NVIDIA_API_KEY"));
}

#[test]
fn os_erros_da_api_da_nvidia() {
    let cena = Cena::nova();
    let mut a = cena.ajustes();
    a.modelo_nemotron = "nvidia/modelo-que-nao-existe".into();
    let chamar = |f: Falso| {
        let codex = cena.falso_em(&cena.bin().join(format!("codex-{}", nome_do_erro(f))), "codex", f);
        let mut a = a.clone();
        a.nemotron = ligada(Modo::Auto, 0, Some(codex));
        let mut s = Servidor::abrir_com(&cena, &a, None, true);
        let r = s.chamar(1, "pedir_ao_nemotron", json!({"prompt": "oi"}));
        let lista = s.ferramentas(2);
        s.fechar();
        (r, lista)
    };
    // 401: a chave falta ou não vale; a ferramenta sai da lista (reabrir o Office depois do setx)
    let ((texto, erro), lista) = chamar(Falso::Nvidia401);
    assert!(erro && texto.starts_with("a API da NVIDIA recusou a chave") && texto.contains("setx NVIDIA_API_KEY") && texto.contains("reabra o Office"), "{texto}");
    assert!(lista.is_empty());
    // 404: o modelo, com o nome dele e onde mudar
    let ((texto, erro), lista) = chamar(Falso::Nvidia404);
    assert!(erro && texto.contains("nvidia/modelo-que-nao-existe") && texto.contains("Configurações > Outras IAs > Nemotron"), "{texto}");
    assert_eq!(lista, ["pedir_ao_nemotron"]);
    // 429: o limite da conta
    let ((texto, erro), _) = chamar(Falso::Nvidia429);
    assert!(erro && texto.contains("excesso de pedidos"), "{texto}");
    assert!(!std::fs::read_to_string(ponte_ias::registro::arquivo(&cena.dados())).unwrap().contains(CHAVE_FALSA));
}

/// Um nome de pasta para cada programa falso dos erros.
fn nome_do_erro(f: Falso) -> &'static str {
    match f {
        Falso::Nvidia401 => "401",
        Falso::Nvidia404 => "404",
        Falso::Nvidia429 => "429",
        _ => "outro",
    }
}

/// Um resultado de ferramenta inteiro (o texto, a imagem que veio junto em PNG, se é erro).
fn resultado_com_imagem(s: &mut Servidor, id: u64, nome: &str, args: Value) -> (String, Option<image::RgbaImage>, bool) {
    use base64::Engine;
    let r = s.pedir(id, "tools/call", json!({"name": nome, "arguments": args}));
    let c = r["result"]["content"].as_array().unwrap().clone();
    let texto = c[0]["text"].as_str().unwrap().to_string();
    let imagem = c.iter().find(|x| x["type"] == "image").map(|x| {
        assert_eq!(x["mimeType"], "image/png");
        let bytes = base64::engine::general_purpose::STANDARD.decode(x["data"].as_str().unwrap()).unwrap();
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap().to_rgba8()
    });
    (texto, imagem, r["result"]["isError"].as_bool().unwrap())
}

#[test]
fn ferramentas_de_imagem_locais() {
    use image::{Rgba, RgbaImage};
    let cena = Cena::nova();
    let proj = cena.proj();
    // um sprite 4×4 ampliado 6 vezes, num fundo branco
    let mapa = ["....", ".XO.", ".OX.", "...."];
    let sprite = RgbaImage::from_fn(24, 24, |x, y| match mapa[(y / 6) as usize].as_bytes()[(x / 6) as usize] {
        b'X' => Rgba([30, 30, 160, 255]),
        b'O' => Rgba([240, 140, 20, 255]),
        _ => Rgba([255, 255, 255, 255]),
    });
    sprite.save(proj.join("sprite.png")).unwrap();
    let antes = RgbaImage::from_fn(120, 80, |x, y| Rgba([(x * 2) as u8, (y * 3) as u8, 100, 255]));
    let mut depois = antes.clone();
    for y in 30..40 {
        for x in 50..70 {
            depois.put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
    }
    antes.save(proj.join("antes.png")).unwrap();
    depois.save(proj.join("depois.png")).unwrap();

    // desligadas (o padrão sem o campo): fora da lista, e chamá-las é uma ferramenta desconhecida
    let mut s = Servidor::abrir(&cena, &cena.ajustes(), None);
    assert!(s.ferramentas(1).is_empty());
    let (texto, erro) = s.chamar(2, "comparar_imagens", json!({"a": "antes.png", "b": "depois.png"}));
    assert!(erro && texto.contains("ferramenta desconhecida"), "{texto}");
    s.fechar();

    // ligadas, sem nenhuma IA: só as duas, sem contar no limite do dia
    let mut a = cena.ajustes();
    a.ferramentas_de_imagem = true;
    let mut s = Servidor::abrir(&cena, &a, None);
    let r = s.pedir(1, "tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    let nomes: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(nomes, ["pixelizar_imagem", "comparar_imagens"]);
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["input", "output"]));
    assert_eq!(tools[1]["inputSchema"]["required"], json!(["a", "b"]));
    assert!(tools[0]["description"].as_str().unwrap().contains("no AI"));

    let (texto, imagem, erro) = resultado_com_imagem(&mut s, 2, "comparar_imagens", json!({"a": "antes.png", "b": "depois.png", "output": "diff.png"}));
    assert!(!erro, "{texto}");
    assert!(texto.contains("200 de 9600 pixels diferentes"), "{texto}");
    assert!(texto.contains("- x=50 y=30 w=20 h=10 (200 px)"), "{texto}");
    let diff = imagem.expect("a imagem da diferença vem junto");
    assert_eq!(diff.dimensions(), (120, 80));
    assert_eq!(diff.get_pixel(60, 35).0, [255, 0, 255, 255]);
    assert!(proj.join("diff.png").is_file());

    let (texto, imagem, erro) = resultado_com_imagem(&mut s, 3, "pixelizar_imagem", json!({"input": "sprite.png", "output": "arte/sprite-limpo.png", "background": "auto", "preview_scale": 8}));
    assert!(!erro, "{texto}");
    assert!(texto.contains("células de 6 pixels"), "{texto}");
    let limpo = image::open(proj.join("arte").join("sprite-limpo.png")).unwrap().to_rgba8();
    assert_eq!(limpo.dimensions(), (4, 4));
    assert_eq!(limpo.get_pixel(0, 0)[3], 0);
    assert_eq!(limpo.get_pixel(1, 1).0, [30, 30, 160, 255]);
    assert_eq!(limpo.get_pixel(2, 1).0, [240, 140, 20, 255]);
    assert_eq!(imagem.expect("a prévia vem junto").dimensions(), (32, 32));
    assert!(proj.join("arte").join("sprite-limpo-preview.png").is_file());

    // fora da pasta da sessão: recusado, nada gravado
    let fora = cena.raiz.join("fora.png");
    let (texto, imagem, erro) = resultado_com_imagem(&mut s, 4, "pixelizar_imagem", json!({"input": "sprite.png", "output": fora.display().to_string(), "cell": 6}));
    assert!(erro && imagem.is_none() && texto.starts_with("só gravo dentro da pasta da sessão"), "{texto}");
    assert!(!fora.exists());
    s.fechar();

    // o registro tem as três chamadas (com o erro), e a contagem do dia não mudou
    let locais = ponte_ias::registro::ler_locais(&cena.dados());
    let nomes: Vec<&str> = locais.iter().map(|e| e.ferramenta.as_str()).collect();
    assert_eq!(nomes, ["comparar_imagens", "pixelizar_imagem", "pixelizar_imagem"]);
    assert_eq!(locais[0].caminhos, ["antes.png", "depois.png", "diff.png"]);
    assert!(locais[0].erro.is_none() && locais[2].erro.as_deref().unwrap().starts_with("só gravo"));
    assert!(ponte_ias::registro::ler(&cena.dados()).is_empty());
    let hoje = ponte_ias::contagem::hoje();
    assert!(Ia::TODAS.iter().all(|ia| ponte_ias::contagem::usadas(&cena.dados(), *ia, &hoje) == 0));
}

/// Os modelos que os programas falsos de imagem "geram": um PNG com fundo transparente (o do Codex) e um JPEG (o do
/// agy), na pasta do programa falso.
fn modelos_de_imagem(pasta_do_falso: &Path) {
    use image::{Rgba, RgbaImage};
    let png = RgbaImage::from_fn(64, 48, |x, y| if (16..48).contains(&x) && (8..40).contains(&y) { Rgba([200, 40, 40, 255]) } else { Rgba([0, 0, 0, 0]) });
    png.save(pasta_do_falso.join("modelo.png")).unwrap();
    let jpg = image::RgbImage::from_pixel(40, 30, image::Rgb([20, 120, 220]));
    jpg.save(pasta_do_falso.join("modelo.jpg")).unwrap();
}

fn com_planos(mut a: Ajustes, chatgpt: ponte_ias::roteamento::PlanoChatgpt, google: ponte_ias::roteamento::PlanoGoogle) -> Ajustes {
    a.planos = ponte_ias::roteamento::Planos { chatgpt, google };
    a
}

#[test]
fn gerar_imagem_pelo_chatgpt_no_plus_com_referencia_e_sem_sobrescrever() {
    use ponte_ias::roteamento::{PlanoChatgpt, PlanoGoogle};
    let cena = Cena::nova();
    let codex = cena.falso("codex", Falso::CodexImagem);
    let agy = cena.falso("agy", Falso::AgyImagem);
    modelos_de_imagem(codex.parent().unwrap());
    modelos_de_imagem(agy.parent().unwrap());
    image::RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 255])).save(cena.proj().join("ref.png")).unwrap();
    let mut a = com_planos(cena.ajustes(), PlanoChatgpt::Plus, PlanoGoogle::Gratuito);
    a.chatgpt = ligada(Modo::Auto, 0, Some(codex.clone()));
    a.gemini = ligada(Modo::Pedir, 0, Some(agy.clone()));
    let mut s = Servidor::abrir(&cena, &a, None);
    let r = s.pedir(1, "tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    let g = tools.iter().find(|t| t["name"] == "gerar_imagem").expect("gerar_imagem na lista");
    let d = g["description"].as_str().unwrap();
    assert!(d.contains("Order set in Office: ChatGPT (the Codex image tool") && d.contains(", then Gemini (Nano Banana"), "{d}");
    assert!(!d.contains("Only call this tool"), "{d}");
    assert_eq!(g["inputSchema"]["required"], json!(["prompt", "output"]));
    // o ChatGPT no Plus: o GPT-6.2
    let chatgpt = tools.iter().find(|t| t["name"] == "pedir_ao_chatgpt").unwrap();
    assert!(chatgpt["description"].as_str().unwrap().contains("ChatGPT Plus plan it runs GPT-6.2 Sol"));

    let (texto, imagem, erro) = resultado_com_imagem(&mut s, 2, "gerar_imagem", json!({"prompt": "um gato vermelho", "output": "arte/gato.png", "reference": "ref.png", "transparent_background": true, "size": "32x32"}));
    assert!(!erro, "{texto}");
    let saida = cena.proj().join("arte").join("gato.png");
    assert!(texto.starts_with(&format!("Imagem gerada pelo ChatGPT (a ferramenta de imagem do ChatGPT, pelo Codex CLI) e gravada em {} (64×48 pixels, PNG).", saida.display())), "{texto}");
    assert!(texto.contains("O fundo saiu transparente.") && texto.contains("width 32 e height 32"), "{texto}");
    let gravada = image::open(&saida).unwrap().to_rgba8();
    assert_eq!((gravada.dimensions(), gravada.get_pixel(0, 0)[3], gravada.get_pixel(20, 20).0), ((64, 48), 0, [200, 40, 40, 255]));
    assert_eq!(imagem.expect("a imagem junto").dimensions(), (64, 48));
    // o comando: só leitura, os eventos em JSON, a referência anexada; o pedido com o $imagegen pela entrada
    let pasta = codex.parent().unwrap();
    let args = std::fs::read_to_string(pasta.join("args.txt")).unwrap();
    for x in ["exec", "--image", "ref.png", "--sandbox", "read-only", "--json", "--output-last-message"] {
        assert!(args.contains(x), "{x}: {args}");
    }
    assert!(!args.contains("workspace-write") && !args.contains("dangerously"), "{args}");
    let entrada = std::fs::read_to_string(pasta.join("entrada.txt")).unwrap();
    assert!(entrada.contains("$imagegen") && entrada.contains("um gato vermelho") && entrada.contains("transparent background"), "{entrada}");
    // o arquivo existe: sem overwrite, recusado antes de chamar a IA
    let (texto, erro) = s.chamar(3, "gerar_imagem", json!({"prompt": "outro", "output": "arte/gato.png"}));
    assert!(erro && texto.contains("já existe") && texto.contains("overwrite"), "{texto}");
    // fora da pasta da sessão, também
    let (texto, erro) = s.chamar(4, "gerar_imagem", json!({"prompt": "outro", "output": cena.raiz.join("fora.png").display().to_string()}));
    assert!(erro && texto.starts_with("só gravo dentro da pasta da sessão"), "{texto}");
    let (texto, erro) = s.chamar(5, "gerar_imagem", json!({"prompt": "outro", "output": "arte/gato.png", "overwrite": true}));
    assert!(!erro, "{texto}");
    s.fechar();
    // duas chamadas ao ChatGPT (as recusadas não contam), no registro com a ferramenta; o Gemini não foi chamado
    let hoje = ponte_ias::contagem::hoje();
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Chatgpt, &hoje), 2);
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Gemini, &hoje), 0);
    let reg = ponte_ias::registro::ler(&cena.dados());
    assert_eq!(reg.len(), 2);
    assert!(reg.iter().all(|e| e.ia == Ia::Chatgpt && e.ferramenta.as_deref() == Some("gerar_imagem") && e.erro.is_none()));
    let locais = ponte_ias::registro::ler_locais(&cena.dados());
    assert_eq!(locais.len(), 2);
    assert!(locais.iter().all(|e| e.ferramenta == "gerar_imagem" && e.erro.is_some()));
    // nada foi apagado na pasta do Codex (só lida)
    assert!(cena.casa().join(".codex").join("generated_images").join("sess").join("ig_1.png").is_file());
}

#[test]
fn gerar_imagem_cai_na_alternativa_quando_a_principal_esta_sem_cota() {
    use ponte_ias::roteamento::{PlanoChatgpt, PlanoGoogle};
    let cena = Cena::nova();
    let codex = cena.falso("codex", Falso::CodexImagem);
    let agy = cena.falso("agy", Falso::AgyCota);
    modelos_de_imagem(codex.parent().unwrap());
    // o caso Go + Gratuito: o Gemini primeiro, o ChatGPT depois
    let mut a = com_planos(cena.ajustes(), PlanoChatgpt::Go, PlanoGoogle::Gratuito);
    a.chatgpt = ligada(Modo::Auto, 0, Some(codex));
    a.gemini = ligada(Modo::Auto, 0, Some(agy));
    let mut s = Servidor::abrir(&cena, &a, None);
    let r = s.pedir(1, "tools/list", json!({}));
    let g = r["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "gerar_imagem").unwrap().clone();
    let d = g["description"].as_str().unwrap();
    assert!(d.contains("Order set in Office: Gemini (Nano Banana") && d.contains("ChatGPT Go plan, image generation may not be available"), "{d}");
    let (texto, erro) = s.chamar(2, "gerar_imagem", json!({"prompt": "um gato", "output": "gato.png"}));
    assert!(!erro, "{texto}");
    assert!(texto.starts_with("Imagem gerada pelo ChatGPT"), "{texto}");
    assert!(texto.contains("Antes, sem sucesso:\n- Gemini: o Gemini recusou por cota ou limite de uso: "), "{texto}");
    assert!(cena.proj().join("gato.png").is_file());
    s.fechar();
    let hoje = ponte_ias::contagem::hoje();
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Gemini, &hoje), 1);
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Chatgpt, &hoje), 1);
    let reg = ponte_ias::registro::ler(&cena.dados());
    assert_eq!(reg.iter().map(|e| (e.ia, e.erro.is_some())).collect::<Vec<_>>(), [(Ia::Gemini, true), (Ia::Chatgpt, false)]);
}

#[test]
fn gerar_imagem_pelo_agy_converte_o_jpeg_em_png() {
    use ponte_ias::roteamento::{PlanoChatgpt, PlanoGoogle};
    let cena = Cena::nova();
    let agy = cena.falso("agy", Falso::AgyImagem);
    modelos_de_imagem(agy.parent().unwrap());
    let mut a = com_planos(cena.ajustes(), PlanoChatgpt::Nenhum, PlanoGoogle::Gratuito);
    a.gemini = ligada(Modo::Pedir, 0, Some(agy.clone()));
    let mut s = Servidor::abrir(&cena, &a, None);
    let r = s.pedir(1, "tools/list", json!({}));
    let g = r["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "gerar_imagem").unwrap().clone();
    // a única IA da linha está no "Só quando eu pedir"
    assert!(g["description"].as_str().unwrap().ends_with("Only call this tool when the user explicitly asks for an image."));
    let (texto, imagem, erro) = resultado_com_imagem(&mut s, 2, "gerar_imagem", json!({"prompt": "um céu azul", "output": "ceu.png", "transparent_background": true}));
    assert!(!erro, "{texto}");
    assert!(texto.starts_with("Imagem gerada pelo Gemini (o Nano Banana do Gemini, pelo Antigravity CLI)"), "{texto}");
    assert!(texto.contains("O Gemini não faz fundo transparente") && texto.contains("background \"auto\""), "{texto}");
    let png = std::fs::read(cena.proj().join("ceu.png")).unwrap();
    assert_eq!(image::guess_format(&png).unwrap(), image::ImageFormat::Png);
    assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8().dimensions(), (40, 30));
    assert!(imagem.is_some());
    s.fechar();
    let args = std::fs::read_to_string(agy.parent().unwrap().join("args.txt")).unwrap();
    for x in ["--mode", "accept-edits", "--settings", "--print-timeout"] {
        assert!(args.contains(x), "{x}: {args}");
    }
    assert!(!args.contains("plan") && !args.contains("dangerously") && !args.contains("--sandbox"), "{args}");
    // o pedido chegou (pela entrada no .cmd; no -p no programa direto)
    let entrada = std::fs::read_to_string(agy.parent().unwrap().join("entrada.txt")).unwrap();
    assert!(format!("{args}{entrada}").contains("generate_image"), "{args}{entrada}");
    assert!(cena.casa().join(".gemini").join("antigravity-cli").join("brain").join("conv-1").join("gato.jpg").is_file());
}

#[test]
fn gerar_imagem_sem_imagem_sem_cota_e_fora_da_lista() {
    use ponte_ias::roteamento::{PlanoChatgpt, PlanoGoogle};
    let cena = Cena::nova();
    let codex = cena.falso("codex", Falso::CodexSemImagem);
    let cota = cena.falso_em(&cena.bin().join("cota"), "codex", Falso::CodexCota);
    let mut a = com_planos(cena.ajustes(), PlanoChatgpt::Pro, PlanoGoogle::Nenhum);
    a.chatgpt = ligada(Modo::Auto, 0, Some(codex));
    let mut s = Servidor::abrir(&cena, &a, None);
    let (texto, erro) = s.chamar(1, "gerar_imagem", json!({"prompt": "um gato", "output": "gato.png"}));
    assert!(erro && texto.starts_with("nenhuma IA conseguiu gerar a imagem:\n- ChatGPT: o ChatGPT respondeu, mas não gerou nenhuma imagem"), "{texto}");
    assert!(texto.contains("Desculpe, nao consegui."), "{texto}");
    assert!(!cena.proj().join("gato.png").exists());
    s.fechar();

    a.chatgpt.programa = Some(cota);
    let mut s = Servidor::abrir(&cena, &a, None);
    let (texto, erro) = s.chamar(1, "gerar_imagem", json!({"prompt": "um gato", "output": "gato.png"}));
    assert!(erro && texto.contains("o ChatGPT recusou por cota ou limite de uso: ") && texto.contains("usage limit"), "{texto}");
    s.fechar();

    // o ChatGPT no Gratuito não gera imagem (e o Gemini sem plano): a ferramenta nem aparece
    let a = com_planos(a, PlanoChatgpt::Gratuito, PlanoGoogle::Nenhum);
    let mut s = Servidor::abrir(&cena, &a, None);
    assert_eq!(s.ferramentas(1), ["pedir_ao_chatgpt"]);
    let (texto, erro) = s.chamar(2, "gerar_imagem", json!({"prompt": "um gato", "output": "gato.png"}));
    assert!(erro && texto.starts_with("nenhuma IA pronta gera imagem agora"), "{texto}");
    s.fechar();
    let hoje = ponte_ias::contagem::hoje();
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Chatgpt, &hoje), 2);
}

/// Uma IA cadastrada de exemplo (o endereço não existe: o `codex` é falso).
fn propria(modo: Modo, codex: Option<PathBuf>) -> ponte_ias::ajustes::IaPropria {
    ponte_ias::ajustes::IaPropria {
        id: "exemplo".into(),
        nome: "Exemplo IA".into(),
        url: "https://api.exemplo.com/v1".into(),
        variavel: VAR_EXEMPLO.into(),
        modelo: "exemplo-chat-v2".into(),
        imagens: false,
        para_que: "cheap translations and summaries".into(),
        ajustes: ligada(modo, 0, codex),
    }
}

#[test]
fn a_ia_cadastrada_pelo_codex_so_com_a_variavel_dela() {
    let cena = Cena::nova();
    let codex = cena.falso("codex", Falso::PropriaResponde);
    std::fs::create_dir_all(cena.proj().join("logs")).unwrap();
    let mut a = cena.ajustes();
    a.proprias.push(propria(Modo::Desligado, Some(codex.clone())));
    // desligada: nada, mesmo com a variável
    let mut s = Servidor::abrir_com_variaveis(&cena, &a, None, &[VAR_EXEMPLO]);
    assert!(s.ferramentas(1).is_empty());
    s.fechar();
    // ligada, mas sem a variável dela (a da NVIDIA não serve): nada
    a.proprias[0].ajustes.modo = Modo::Pedir;
    let mut s = Servidor::abrir_com_variaveis(&cena, &a, None, &[ponte_ias::ajustes::VAR_CHAVE_NVIDIA]);
    assert!(s.ferramentas(1).is_empty());
    let (texto, erro) = s.chamar(2, "pedir_ao_exemplo", json!({"prompt": "oi"}));
    assert!(erro && texto.contains("ferramenta desconhecida"));
    s.fechar();
    // com a variável: a ferramenta, com o nome, o "para que serve" e o modo
    let mut s = Servidor::abrir_com_variaveis(&cena, &a, None, &[VAR_EXEMPLO]);
    let r = s.pedir(1, "tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!((tools[0]["name"].as_str().unwrap(), tools[0]["title"].as_str().unwrap()), ("pedir_ao_exemplo", "Ask Exemplo IA"));
    let desc = tools[0]["description"].as_str().unwrap();
    assert!(desc.contains("exemplo-chat-v2 on api.exemplo.com") && desc.contains("\"cheap translations and summaries\"") && desc.ends_with("Only call this tool when the user explicitly asks for Exemplo IA."), "{desc}");
    let (texto, erro) = s.chamar(2, "pedir_ao_exemplo", json!({"prompt": "Traduza o log", "paths": ["logs"]}));
    assert_eq!((texto.as_str(), erro), ("resposta da cadastrada", false));
    s.fechar();
    let pasta_do_falso = codex.parent().unwrap();
    let args = std::fs::read_to_string(pasta_do_falso.join("args.txt")).unwrap();
    let saida_some = |x: &str| args.contains(x);
    for x in [
        "exec",
        "--sandbox",
        "read-only",
        "--skip-git-repo-check",
        "--ephemeral",
        "model_provider=exemplo",
        "model_providers.exemplo.name=Exemplo-IA",
        "model_providers.exemplo.base_url=https://api.exemplo.com/v1",
        "model_providers.exemplo.env_key=EXEMPLO_API_KEY",
        "model_providers.exemplo.wire_api=responses",
        "web_search=disabled",
        "exemplo-chat-v2",
        "--output-last-message",
    ] {
        assert!(saida_some(x), "{x}: {args}");
    }
    assert!(!args.contains("nvidia") && !args.contains(CHAVE_FALSA) && !args.contains("dangerously"), "{args}");
    // a chave chega ao Codex só pelo ambiente herdado
    assert_eq!(std::fs::read_to_string(pasta_do_falso.join("chave.txt")).unwrap().trim(), "presente");
    assert!(!std::fs::read_to_string(pasta_do_falso.join("entrada.txt")).unwrap().contains(CHAVE_FALSA));
    // contada pelo id e anotada no registro, sem a chave
    let ia = Ia::da_chave("exemplo").unwrap();
    let hoje = ponte_ias::contagem::hoje();
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), ia, &hoje), 1);
    assert_eq!(ponte_ias::contagem::usadas(&cena.dados(), Ia::Nemotron, &hoje), 0);
    let reg = ponte_ias::registro::ler(&cena.dados());
    assert_eq!((reg.len(), reg[0].ia), (1, ia));
    let bruto = std::fs::read_to_string(ponte_ias::registro::arquivo(&cena.dados())).unwrap();
    assert!(bruto.contains("\"ia\":\"exemplo\"") && !bruto.contains(CHAVE_FALSA) && !bruto.contains(VAR_EXEMPLO));
}

#[test]
fn os_erros_da_api_da_ia_cadastrada() {
    let cena = Cena::nova();
    let chamar = |f: Falso| {
        let codex = cena.falso_em(&cena.bin().join(format!("codex-p{}", nome_do_erro(f))), "codex", f);
        let mut a = cena.ajustes();
        a.proprias.push(propria(Modo::Auto, Some(codex)));
        let mut s = Servidor::abrir_com_variaveis(&cena, &a, None, &[VAR_EXEMPLO]);
        let r = s.chamar(1, "pedir_ao_exemplo", json!({"prompt": "oi"}));
        let lista = s.ferramentas(2);
        s.fechar();
        (r, lista)
    };
    let ((texto, erro), lista) = chamar(Falso::Nvidia401);
    assert!(erro && texto.starts_with("o Exemplo IA recusou a chave") && texto.contains("setx EXEMPLO_API_KEY") && texto.contains("reabra o Office"), "{texto}");
    assert!(lista.is_empty());
    let ((texto, erro), lista) = chamar(Falso::Nvidia404);
    assert!(erro && texto.contains("exemplo-chat-v2") && texto.contains("Responses API") && texto.contains("Suas IAs"), "{texto}");
    assert_eq!(lista, ["pedir_ao_exemplo"]);
    let ((texto, erro), _) = chamar(Falso::Nvidia429);
    assert!(erro && texto.contains("excesso de pedidos") && texto.contains("Exemplo IA"), "{texto}");
}

#[test]
fn o_modelo_escolhido_do_chatgpt_e_do_gemini_vai_ao_programa() {
    let cena = Cena::nova();
    let codex = cena.falso("codex", Falso::Responde);
    let agy = cena.falso("agy", Falso::AgyResponde);
    let mut a = cena.ajustes();
    a.chatgpt = ligada(Modo::Auto, 0, Some(codex.clone()));
    a.gemini = ligada(Modo::Auto, 0, Some(agy.clone()));
    a.modelo_chatgpt = "gpt-6.2-sol".into();
    a.modelo_gemini = "gemini-4-hydrogen-high".into();
    let mut s = Servidor::abrir(&cena, &a, None);
    assert_eq!(s.chamar(1, "pedir_ao_chatgpt", json!({"prompt": "oi"})), ("resposta do arquivo".to_string(), false));
    assert_eq!(s.chamar(2, "pedir_ao_gemini", json!({"prompt": "oi"})), ("resposta do agy".to_string(), false));
    // a descrição do ChatGPT diz o modelo
    let r = s.pedir(3, "tools/list", json!({}));
    let desc = r["result"]["tools"][0]["description"].as_str().unwrap().to_string();
    assert!(desc.contains("it runs GPT-6.2 Sol (gpt-6.2-sol), the model the user chose in Office") && desc.contains("not included in this plan"), "{desc}");
    s.fechar();
    let args = std::fs::read_to_string(codex.parent().unwrap().join("args.txt")).unwrap();
    assert!(args.contains("-m gpt-6.2-sol") || args.contains("-m\ngpt-6.2-sol"), "{args}");
    assert!(!args.contains("model_provider") && !args.contains("--ephemeral"), "{args}");
    let args = std::fs::read_to_string(agy.parent().unwrap().join("args.txt")).unwrap();
    assert!(args.contains("--model gemini-4-hydrogen-high") || args.contains("--model\ngemini-4-hydrogen-high"), "{args}");
    // um id que não vale: o erro, sem rodar
    a.modelo_chatgpt = "gpt 6".into();
    let mut s = Servidor::abrir(&cena, &a, None);
    let (texto, erro) = s.chamar(1, "pedir_ao_chatgpt", json!({"prompt": "oi"}));
    assert!(erro && texto.starts_with("o modelo do ChatGPT não é válido"), "{texto}");
    s.fechar();
}

#[test]
fn controle_do_computador_so_quando_ligado() {
    let cena = Cena::nova();
    // desligado (o padrão sem o campo): fora da lista, e chamar é uma ferramenta desconhecida
    let mut s = Servidor::abrir(&cena, &cena.ajustes(), None);
    assert!(s.ferramentas(1).is_empty());
    let (texto, erro) = s.chamar(2, "computer_click", json!({"x": -5, "y": -5}));
    assert!(erro && texto.contains("ferramenta desconhecida"), "{texto}");
    s.fechar();

    let mut a = cena.ajustes();
    a.controle_do_computador = true;
    let mut s = Servidor::abrir(&cena, &a, None);
    let r = s.pedir(1, "tools/list", json!({}));
    let nomes: Vec<String> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    if ponte_ias::computador::disponivel() {
        assert_eq!(nomes, ponte_ias::computador::FERRAMENTAS);
        // fora da tela: o erro volta ao Claude e nada se mexe (o teste não toca no mouse de ninguém)
        let (texto, erro) = s.chamar(2, "computer_click", json!({"x": -5, "y": -5}));
        assert!(erro && texto.contains("outside the screenshot"), "{texto}");
        let (texto, erro) = s.chamar(3, "computer_key", json!({"keys": "ctrl+banana"}));
        assert!(erro && texto.contains("unknown key"), "{texto}");
    } else {
        assert!(nomes.is_empty());
    }
    s.fechar();
}
