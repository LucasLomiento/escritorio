//! O que o guardião ([`crate::guardiao`]) e o gerente ([`crate::conexao`]) combinam: onde ficam o socket e o registro
//! de cada sessão, o que vai neles e as mensagens trocadas pelo socket (port de `pty/guardiao-comum.ts`).
//!
//! Mensagens, uma por linha, em JSON (as mesmas do app original). Guardião → gerente: `{t:'ola', pid, info, cols, rows,
//! modo?}`, `{t:'tela', d}` (a tela montada, ou o diário da sessão nativa, logo ao conectar), `{t:'d', d}` (saída),
//! `{t:'fim', code}`. Gerente → guardião: `{t:'info', info}` (o PtyInfo, para reconectar com o mesmo id), `{t:'w', d}`,
//! `{t:'r', c, r}`, `{t:'k'}` (encerrar), `{t:'ok'}` (viu o fim: o guardião sai).

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// O socket entre o app e o guardião: Unix no Linux; no Windows (10 em diante), o AF_UNIX do próprio Windows, um
/// arquivo na pasta temporária do usuário (só dele).
#[cfg(unix)]
pub(crate) use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
pub(crate) use uds_windows::{UnixListener, UnixStream};

use nucleo::tipos::PtyInfo;
use serde::{Deserialize, Serialize};

/// Modo "tubo" (sessão nativa): o processo roda sem pty, com stdin e stdout.
pub const MODO_TUBO: &str = "tubo";

/// O que o guardião precisa para abrir a sessão. Vai pelo stdin do guardião (tem o ambiente: não passa pelo disco).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    pub file: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub env: BTreeMap<String, String>,
    /// Pasta dos sockets e dos registros.
    pub dir: PathBuf,
    /// `Some("tubo")`: sessão nativa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modo: Option<String>,
}

impl Spec {
    pub fn tubo(&self) -> bool {
        self.modo.as_deref() == Some(MODO_TUBO)
    }
}

/// Registro ao lado do socket (`<pid>.json`): o que um gerente novo precisa para reconectar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Registro {
    pub pid: u32,
    pub guardiao: u32,
    pub info: Option<PtyInfo>,
    pub cols: u16,
    pub rows: u16,
    #[serde(rename = "exitCode", default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modo: Option<String>,
}

/// Guardião → gerente.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum DoGuardiao {
    #[serde(rename = "ola")]
    Ola {
        pid: u32,
        info: Option<Box<PtyInfo>>,
        cols: u16,
        rows: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modo: Option<String>,
    },
    #[serde(rename = "tela")]
    Tela { d: String },
    #[serde(rename = "d")]
    Dados { d: String },
    #[serde(rename = "fim")]
    Fim { code: i32 },
}

/// Gerente → guardião.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ParaGuardiao {
    #[serde(rename = "info")]
    Info { info: Box<PtyInfo> },
    #[serde(rename = "w")]
    Escrever { d: String },
    #[serde(rename = "r")]
    Redimensionar { c: u16, r: u16 },
    #[serde(rename = "k")]
    Encerrar,
    #[serde(rename = "ok")]
    Ok,
}

/// Uma mensagem em uma linha (com o `\n`).
pub(crate) fn linha<T: Serialize>(m: &T) -> String {
    let mut s = serde_json::to_string(m).unwrap_or_default();
    s.push('\n');
    s
}

pub fn socket_de(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("{pid}.sock"))
}

pub fn registro_de(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("{pid}.json"))
}

/// A pasta de execução do usuário (`$XDG_RUNTIME_DIR`, só dele e própria para sockets), ou uma pasta dele no /tmp. No
/// Windows, a pasta temporária já é do usuário (`%TEMP%`, em `AppData\Local`).
fn base_de_execucao() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.to_string_lossy().trim().is_empty()) {
        Some(v) => PathBuf::from(v),
        #[cfg(unix)]
        None => std::env::temp_dir().join(format!("escritorio-rs-{}", rustix::process::getuid().as_raw())),
        #[cfg(windows)]
        None => std::env::temp_dir(),
    }
}

/// `$XDG_RUNTIME_DIR/escritorio-rs`: a pasta de execução deste app (nunca a do app original, `.../escritorio`).
pub fn pasta_de_execucao() -> PathBuf {
    base_de_execucao().join("escritorio-rs")
}

/// Pasta dos guardiões para uma pasta de dados: `$XDG_RUNTIME_DIR/escritorio-rs/<10 hex do sha1 da pasta>`. Um nome curto
/// por pasta de dados (um Escritório de teste não enxerga as sessões do de verdade); o caminho de socket tem limite de
/// uns 100 caracteres, por isso não fica dentro da pasta de dados.
pub fn pasta_dos_guardioes(dados: &Path) -> PathBuf {
    let hash = sha1_smol::Sha1::from(dados.to_string_lossy().as_bytes()).digest().to_string();
    pasta_de_execucao().join(&hash[..10])
}

/// A pasta dos guardiões do app que usa a pasta de dados `dados`: com a pasta de dados padrão (`padrao`), a de sempre,
/// `$XDG_RUNTIME_DIR/escritorio-rs` (depois de atualizar, o app continua achando as sessões que já estavam abertas);
/// com outra (um Escritório de teste, `XDG_DATA_HOME=...`), uma só dela ([`pasta_dos_guardioes`]): ele não enxerga nem
/// adota as sessões do de verdade.
pub fn pasta_dos_guardioes_do_app(dados: &Path, padrao: &Path) -> PathBuf {
    if dados == padrao { pasta_de_execucao() } else { pasta_dos_guardioes(dados) }
}

/// Cria a pasta (e as que faltarem) só para o usuário (700). No Windows, a pasta herda as permissões da pasta do
/// usuário onde fica.
pub(crate) fn criar_pasta(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    fs::create_dir_all(dir)
}

/// Abre um arquivo para escrever, só para o usuário (600) no Linux.
pub(crate) fn abrir_privado(opcoes: &mut fs::OpenOptions, caminho: &Path) -> io::Result<fs::File> {
    #[cfg(unix)]
    opcoes.mode(0o600);
    opcoes.open(caminho)
}

/// Grava o registro de uma vez (arquivo temporário + rename), só para o usuário.
pub(crate) fn gravar_registro(dir: &Path, r: &Registro) -> io::Result<()> {
    let final_ = registro_de(dir, r.pid);
    let tmp = final_.with_extension("json.tmp");
    {
        let mut f = abrir_privado(fs::OpenOptions::new().write(true).create(true).truncate(true), &tmp)?;
        f.write_all(serde_json::to_string(r).unwrap_or_default().as_bytes())?;
    }
    fs::rename(&tmp, &final_)
}

pub fn ler_registro(dir: &Path, pid: u32) -> Option<Registro> {
    serde_json::from_str(&fs::read_to_string(registro_de(dir, pid)).ok()?).ok()
}

/// Decodifica UTF-8 em pedaços (a saída do pty pode partir um caractere entre duas leituras). Sequências inválidas viram
/// U+FFFD, como no Node.
#[derive(Default)]
pub(crate) struct Utf8 {
    resto: Vec<u8>,
}

impl Utf8 {
    pub fn decodificar(&mut self, pedaco: &[u8]) -> String {
        let mut buf = std::mem::take(&mut self.resto);
        buf.extend_from_slice(pedaco);
        let mut out = String::with_capacity(buf.len());
        let mut i = 0;
        while i < buf.len() {
            match std::str::from_utf8(&buf[i..]) {
                Ok(s) => {
                    out.push_str(s);
                    i = buf.len();
                }
                Err(e) => {
                    let ok = e.valid_up_to();
                    out.push_str(std::str::from_utf8(&buf[i..i + ok]).unwrap_or_default());
                    i += ok;
                    match e.error_len() {
                        Some(n) => {
                            out.push('\u{FFFD}');
                            i += n;
                        }
                        None => {
                            self.resto = buf[i..].to_vec();
                            i = buf.len();
                        }
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mensagens_no_formato_do_app_atual() {
        assert_eq!(linha(&ParaGuardiao::Encerrar), "{\"t\":\"k\"}\n");
        assert_eq!(linha(&ParaGuardiao::Redimensionar { c: 80, r: 24 }), "{\"t\":\"r\",\"c\":80,\"r\":24}\n");
        assert_eq!(linha(&DoGuardiao::Fim { code: 3 }), "{\"t\":\"fim\",\"code\":3}\n");
        let m: DoGuardiao = serde_json::from_str("{\"t\":\"ola\",\"pid\":7,\"info\":null,\"cols\":80,\"rows\":24,\"modo\":\"tubo\"}").unwrap();
        assert_eq!(m, DoGuardiao::Ola { pid: 7, info: None, cols: 80, rows: 24, modo: Some("tubo".into()) });
        let d: DoGuardiao = serde_json::from_str("{\"t\":\"d\",\"d\":\"oi\"}").unwrap();
        assert_eq!(d, DoGuardiao::Dados { d: "oi".into() });
    }

    #[test]
    fn app_de_teste_tem_guardioes_proprios_e_o_padrao_os_de_sempre() {
        let padrao = Path::new("/home/eu/.local/share/escritorio-rs");
        assert_eq!(pasta_dos_guardioes_do_app(padrao, padrao), pasta_de_execucao());
        let teste = Path::new("/home/eu/projeto/target/teste/escritorio-rs");
        assert_eq!(pasta_dos_guardioes_do_app(teste, padrao), pasta_dos_guardioes(teste));
        assert_ne!(pasta_dos_guardioes_do_app(teste, padrao), pasta_de_execucao());
    }

    #[test]
    fn pasta_curta_e_diferente_por_pasta_de_dados() {
        let a = pasta_dos_guardioes(Path::new("/home/eu/.local/share/escritorio-rs"));
        let b = pasta_dos_guardioes(Path::new("/tmp/um/caminho/muito/comprido/de/teste/data"));
        assert_ne!(a, b);
        assert!(a.parent().unwrap().ends_with("escritorio-rs"));
        assert!(!a.to_string_lossy().contains("/escritorio/"));
        // um socket <pid>.sock ali cabe com folga no limite de ~100 caracteres (no Windows, 108, a partir da pasta
        // temporária do usuário, `C:\Users\<nome>\AppData\Local\Temp`)
        let limite = if cfg!(windows) { 100 } else { 70 };
        assert!(b.join("4194304.sock").to_string_lossy().len() < limite);
    }

    #[test]
    fn utf8_partido_entre_leituras() {
        let mut d = Utf8::default();
        let bytes = "ação 😀".as_bytes();
        let mut out = String::new();
        for b in bytes {
            out.push_str(&d.decodificar(std::slice::from_ref(b)));
        }
        assert_eq!(out, "ação 😀");
        assert_eq!(d.decodificar(b"a\xffb"), "a\u{FFFD}b");
    }
}
