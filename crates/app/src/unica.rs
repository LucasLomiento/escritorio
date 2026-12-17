//! Um Office só por pasta de dados (Linux). Com a janela fechada, o app fica na bandeja; abri-lo de novo pelo menu de
//! aplicativos não abre um segundo: o novo entrega o pedido ao aberto e sai, e o aberto mostra a janela. O aberto segura
//! uma trava (`app-<hash>.lock`, solta sozinha quando ele sai) e atende num socket (`app-<hash>.sock`), os dois em
//! `$XDG_RUNTIME_DIR/escritorio-rs`. O hash é o da pasta de dados: um Office de teste não conversa com o de verdade.
//! Tudo local; o socket é só do usuário (a pasta é 700).

use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// O app aberto: a trava (o arquivo aberto a segura) e o socket onde ele atende.
pub struct Dono {
    _trava: File,
    socket: UnixListener,
}

pub enum Inicio {
    /// Outro Office com a mesma pasta de dados está aberto e recebeu o pedido: este sai.
    Entregue,
    /// Este é o Office aberto.
    Dono(Dono),
    /// Não deu para saber (sem pasta de execução, por exemplo): este abre como sempre, sem atender ninguém.
    Sem,
}

/// `$XDG_RUNTIME_DIR/escritorio-rs/app-<hash>` (sem a extensão) para a pasta de dados.
pub fn base(dados: &Path) -> PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in dados.to_string_lossy().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    sessoes::pasta_de_execucao().join(format!("app-{h:016x}"))
}

/// Na abertura, antes da janela: entrega o pedido ao Office aberto, se houver, ou passa a ser ele.
pub fn comecar(base: &Path) -> Inicio {
    let (trava, socket) = (base.with_extension("lock"), base.with_extension("sock"));
    if let Some(pasta) = base.parent() {
        let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(pasta);
    }
    let Ok(arquivo) = File::options().create(true).truncate(false).write(true).open(&trava) else { return Inicio::Sem };
    if arquivo.try_lock().is_err() {
        // a trava é do aberto; ele pode estar abrindo ainda (sem o socket): tenta por até 3 s
        for _ in 0..30 {
            if entregar(&socket) {
                return Inicio::Entregue;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        return Inicio::Sem;
    }
    // a trava é deste: um socket que sobrou é de um Office que já saiu
    let _ = std::fs::remove_file(&socket);
    match UnixListener::bind(&socket) {
        Ok(s) => Inicio::Dono(Dono { _trava: arquivo, socket: s }),
        Err(e) => {
            log::warn!("não deu para atender os pedidos de abrir em {}: {e}", socket.display());
            Inicio::Sem
        }
    }
}

/// Pede ao Office aberto que mostre a janela. `false`: ninguém atendeu.
fn entregar(socket: &Path) -> bool {
    let Ok(mut s) = UnixStream::connect(socket) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    if s.write_all(b"abrir\n").is_err() {
        return false;
    }
    let mut r = [0u8; 8];
    matches!(s.read(&mut r), Ok(n) if r[..n].starts_with(b"ok"))
}

/// Atende os pedidos numa thread: cada "abrir" chama `abrir` (que leva o pedido à thread da interface).
pub fn ouvir(dono: Dono, abrir: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("abrir-de-novo".into()).spawn(move || {
        let Dono { _trava, socket } = dono;
        for conexao in socket.incoming() {
            let Ok(mut c) = conexao else { continue };
            let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
            let mut lido = [0u8; 64];
            let n = c.read(&mut lido).unwrap_or(0);
            if lido[..n].starts_with(b"abrir") {
                abrir();
                let _ = c.write_all(b"ok\n");
            }
        }
    });
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn o_segundo_entrega_o_pedido_ao_primeiro_e_sai() {
        let pasta = tempfile::tempdir().unwrap();
        let base = pasta.path().join("run").join("app-teste");
        let Inicio::Dono(dono) = comecar(&base) else { panic!("o primeiro vira o aberto") };
        let (tx, rx) = mpsc::channel();
        ouvir(dono, move || {
            let _ = tx.send(());
        });
        assert!(matches!(comecar(&base), Inicio::Entregue), "o segundo entrega e sai");
        rx.recv_timeout(Duration::from_secs(2)).expect("o aberto recebeu o pedido");
        assert!(matches!(comecar(&base), Inicio::Entregue), "e de novo");
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn um_socket_que_sobrou_de_um_crew_que_saiu_nao_impede_abrir() {
        let pasta = tempfile::tempdir().unwrap();
        let base = pasta.path().join("app-teste");
        // o socket e a trava de um que caiu (a trava solta sozinha com o processo)
        drop(UnixListener::bind(base.with_extension("sock")).unwrap());
        std::fs::write(base.with_extension("lock"), "").unwrap();
        assert!(matches!(comecar(&base), Inicio::Dono(_)));
    }

    #[test]
    fn cada_pasta_de_dados_tem_o_seu() {
        let a = base(Path::new("/home/ana/.local/share/escritorio-rs"));
        let b = base(Path::new("/home/ana/teste/escritorio-rs"));
        assert_ne!(a, b);
        assert!(a.file_name().unwrap().to_string_lossy().starts_with("app-"));
        assert_eq!(a.parent().unwrap(), sessoes::pasta_de_execucao());
    }
}
