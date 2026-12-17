//! Um programa do usuário rodando num terminal, preso ao app (o ▶ da IDE: um script Python, Node, um `npm run`…). Não
//! passa por um guardião, de propósito: ao contrário das sessões, ele acaba quando o app fecha (no Windows, o job do
//! processo fecha e encerra tudo o que ele abriu; no Linux, o pty fecha e ele recebe o SIGHUP) ou quando a [`Execucao`]
//! é solta.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use crate::comum::{Spec, Utf8};
use crate::filho::{self, Aberto};
use crate::gerente::{INHERITED_SESSION_VARS, Saida};

/// Quanto a leitura tem para entregar o resto da saída depois que o programa saiu (um filho dele pode segurar o pty).
const ESPERA_SAIDA: Duration = Duration::from_secs(2);

/// O que rodar: o programa (caminho inteiro), os argumentos, a pasta e o tamanho do terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pedido {
    pub programa: PathBuf,
    pub args: Vec<String>,
    pub pasta: PathBuf,
    pub cols: u16,
    pub rows: u16,
}

/// O programa rodando. Soltar encerra.
pub struct Execucao {
    pid: u32,
    entrada: mpsc::Sender<Vec<u8>>,
    mestre: Arc<Option<filho::Mestre>>,
    encerrador: filho::Encerrador,
    acabou: Arc<AtomicBool>,
}

/// O ambiente do app, sem o que o Claude Code põe nas sessões, com o PATH de agora.
fn ambiente() -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
    for k in INHERITED_SESSION_VARS {
        env.remove(k);
    }
    // no Windows a variável costuma se chamar `Path`: troca a que existe, sem criar uma segunda
    if let Ok(path) = crate::ambiente::path_atual().into_string() {
        let chave = env.keys().find(|k| k.eq_ignore_ascii_case("PATH")).cloned().unwrap_or_else(|| "PATH".into());
        env.insert(chave, path);
    }
    env.insert("TERM".into(), "xterm-256color".into());
    env.insert("COLORTERM".into(), "truecolor".into());
    env
}

/// Sem o prefixo `\\?\` de um caminho canônico do Windows, que nem todo programa entende.
fn limpo(p: &std::path::Path) -> String {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(resto) => format!(r"\\{resto}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    }
}

/// Roda o programa. A saída chega pelo canal, que acaba com [`Saida::Fim`] (o código de saída).
pub fn rodar(p: &Pedido) -> io::Result<(Execucao, mpsc::Receiver<Saida>)> {
    // o cmd.exe troca %VAR% e se perde com aspas até dentro de aspas: num lote, um argumento assim não passa inteiro
    #[cfg(windows)]
    if filho::e_lote(&p.programa.to_string_lossy()) && p.args.iter().any(|a| a.contains(['"', '%', '\r', '\n'])) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("argumento que um arquivo em lotes não recebe")));
    }
    let spec = Spec {
        file: limpo(&p.programa),
        args: p.args.clone(),
        cwd: limpo(&p.pasta),
        cols: p.cols,
        rows: p.rows,
        env: ambiente(),
        dir: PathBuf::new(),
        modo: None,
    };
    let Aberto { mut filho, mut leitura, escrita, mestre, encerrador } = filho::abrir_pty(&spec)?;
    let pid = filho.id();
    let mestre = Arc::new(mestre);
    let acabou = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Saida>();

    let (entrada, para_escrever) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        let mut w = escrita;
        for d in para_escrever {
            // o programa saiu: o erro não derruba ninguém
            let _ = w.write_all(&d).and_then(|_| w.flush());
        }
    });

    let (fim_saida_tx, fim_saida) = mpsc::channel::<()>();
    let dados = tx.clone();
    thread::spawn(move || {
        let mut dec = Utf8::default();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match leitura.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let d = dec.decodificar(&buf[..n]);
                    // sem ninguém ouvindo, continua lendo: parar travaria o programa na próxima escrita
                    if !d.is_empty() {
                        let _ = dados.send(Saida::Dados(d));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                // EIO: o programa (e todos que seguravam o pty) saiu
                Err(_) => break,
            }
        }
        let _ = fim_saida_tx.send(());
    });

    let (m, fim) = (mestre.clone(), acabou.clone());
    thread::spawn(move || {
        // sem colher antes de marcar o fim: o PID não é reaproveitado enquanto alguém ainda pode encerrá-lo
        filho::esperar_sem_colher(&filho);
        fim.store(true, Ordering::SeqCst);
        filho::depois_de_sair(m.as_ref().as_ref());
        let _ = fim_saida.recv_timeout(ESPERA_SAIDA);
        let code = filho.wait().ok().and_then(|s| s.code()).unwrap_or(0);
        let _ = tx.send(Saida::Fim(code));
    });
    Ok((Execucao { pid, entrada, mestre, encerrador, acabou }, rx))
}

impl Execucao {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Teclas (ou texto colado) para o programa.
    pub fn escrever(&self, dados: &str) {
        let _ = self.entrada.send(dados.as_bytes().to_vec());
    }

    pub fn redimensionar(&self, cols: u16, rows: u16) {
        if !self.acabou.load(Ordering::SeqCst)
            && let Some(m) = self.mestre.as_ref()
        {
            filho::redimensionar(m, cols, rows);
        }
    }

    /// Encerra o programa e o que ele abriu (nada, se ele já acabou).
    pub fn encerrar(&self) {
        if !self.acabou.load(Ordering::SeqCst) {
            self.encerrador.encerrar();
        }
    }
}

impl Drop for Execucao {
    fn drop(&mut self) {
        self.encerrar();
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::Instant;

    fn ate_o_fim(rx: &mpsc::Receiver<Saida>) -> (String, i32) {
        let (mut texto, ate) = (String::new(), Instant::now() + Duration::from_secs(20));
        loop {
            match rx.recv_timeout(ate.saturating_duration_since(Instant::now())).expect("o programa não acabou") {
                Saida::Dados(d) => texto.push_str(&d),
                Saida::Fim(c) => return (texto, c),
            }
        }
    }

    /// Um script do sistema (`.bat` ou `.sh`) numa pasta com espaço, parênteses e `&` no nome.
    fn script(corpo_windows: &str, corpo_unix: &str) -> (tempfile::TempDir, Pedido) {
        let d = tempfile::tempdir().unwrap();
        let pasta = d.path().join("uma pasta (x86) & tal");
        std::fs::create_dir_all(&pasta).unwrap();
        let (programa, args) = if cfg!(windows) {
            let f = pasta.join("oi.bat");
            std::fs::write(&f, corpo_windows).unwrap();
            (f, vec!["um dois".to_string()])
        } else {
            let f = pasta.join("oi.sh");
            std::fs::write(&f, corpo_unix).unwrap();
            (PathBuf::from("/bin/sh"), vec![f.to_string_lossy().into_owned(), "um dois".into()])
        };
        (d, Pedido { programa, args, pasta, cols: 100, rows: 20 })
    }

    #[test]
    fn roda_le_a_entrada_e_da_o_codigo() {
        let (_d, p) = script("@echo off\r\necho arg=%~1\r\nset /p nome=nome?\r\necho ola %nome%\r\nexit 3\r\n", "echo \"arg=$1\"\nprintf 'nome?'\nread nome\necho \"ola $nome\"\nexit 3\n");
        let (x, rx) = rodar(&p).unwrap();
        assert!(x.pid() > 0);
        x.escrever("ana\r");
        let (texto, code) = ate_o_fim(&rx);
        assert!(texto.contains("arg=um dois"), "{texto:?}");
        assert!(texto.contains("ola ana"), "{texto:?}");
        assert_eq!(code, 3);
        // depois do fim, nada quebra
        x.redimensionar(80, 10);
        x.encerrar();
    }

    #[test]
    fn encerrar_e_soltar_acabam_com_o_programa() {
        let (_d, p) = script("@echo off\r\necho comecou\r\npause\r\n", "echo comecou\nread x\n");
        for soltar in [false, true] {
            let (x, rx) = rodar(&p).unwrap();
            loop {
                if let Saida::Dados(d) = rx.recv_timeout(Duration::from_secs(20)).unwrap()
                    && d.contains("comecou")
                {
                    break;
                }
            }
            let quem = if soltar {
                drop(x);
                None
            } else {
                x.encerrar();
                Some(x)
            };
            ate_o_fim(&rx);
            drop(quem);
        }
    }

    #[test]
    fn programa_que_nao_existe_da_erro() {
        let d = tempfile::tempdir().unwrap();
        let p = Pedido { programa: d.path().join("nada.exe"), args: vec![], pasta: d.path().into(), cols: 80, rows: 24 };
        assert!(rodar(&p).is_err());
    }
}
