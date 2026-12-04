//! O clique numa notificação com o app fechado (Windows). O toast abre o endereço
//! `escritorio-rs://agente/<id>?conta=…&sessao=…` (ativação por protocolo), e o esquema fica registrado em
//! `HKCU\Software\Classes\escritorio-rs` (pelo app ao abrir e pelo instalador) com o comando `"<exe>" "%1"`. O Windows
//! abre então um processo novo com o endereço: se o app já está aberto (com a mesma pasta de dados), esse processo
//! entrega o endereço pelo cano `\\.\pipe\escritorio-rs-<hash da pasta de dados>` e sai, sem abrir outra janela; senão,
//! ele mesmo vira o app e seleciona o agente quando ele aparecer.
//!
//! Por que protocolo e não o ativador COM (`INotificationActivationCallback` com o `ToastActivatorCLSID`): funciona
//! igual com e sem o instalador (o exe solto registra o esquema sozinho, só em HKCU), o processo novo recebe o endereço
//! na linha de comando (nada de servidor COM, fábrica de classe nem esperar o `Activate` chegar antes de sair), e o
//! mesmo caminho serve ao app aberto e ao fechado. O que o COM daria a mais (botões e campos de resposta dentro da
//! notificação) o app não usa.
//!
//! O endereço pode vir de qualquer lugar (um link numa página, outro programa): ele só traz a janela e seleciona um
//! agente, nada além.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, WaitNamedPipeW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::notificacoes::{self, ESQUEMA, ESQUEMA_TESTE};

/// O AppUserModelID do app (o mesmo do atalho do instalador no menu Iniciar).
pub const AUMID: &str = "Escritorio.EscritorioRs";
/// O de um Escritório de teste (outra pasta de dados).
pub const AUMID_TESTE: &str = "Escritorio.EscritorioRs.Teste";
/// No comando de um Escritório de teste: `"<exe>" --xdg-data-home "<pasta>" "%1"` (o processo que o Windows abre não
/// herda o ambiente do teste).
const OPCAO_DADOS: &str = "--xdg-data-home";

/// Quem este processo é para o Windows: o de verdade (a pasta de dados padrão) ou um de teste, com nome, AUMID e
/// esquema só dele (o de teste nunca regrava o registro do de verdade).
pub struct Identidade {
    pub aumid: &'static str,
    pub nome: &'static str,
    pub esquema: &'static str,
    pub dados: PathBuf,
    pub teste: bool,
}

pub fn identidade() -> &'static Identidade {
    static I: OnceLock<Identidade> = OnceLock::new();
    I.get_or_init(|| {
        let config = nucleo::Config::padrao();
        let teste = config.dados != config.casa.join(".local").join("share").join("escritorio-rs");
        let (aumid, nome, esquema) = if teste { (AUMID_TESTE, "Escritório (teste)", ESQUEMA_TESTE) } else { (AUMID, "Escritório", ESQUEMA) };
        Identidade { aumid, nome, esquema, dados: config.dados, teste }
    })
}

/// O endereço de ativação da linha de comando: `escritorio-rs.exe <endereço>` ou, num de teste,
/// `escritorio-rs.exe --xdg-data-home <pasta> <endereço>` (aí a pasta vira o `XDG_DATA_HOME` deste processo). As
/// posições são fixas: o `%1` do comando registrado é sempre o último, e o que vier depois dele (aspas dentro de um
/// endereço malfeito) não conta. Chamar no começo do `main`, antes de qualquer thread.
pub fn da_linha_de_comando(args: &[OsString]) -> Option<String> {
    let texto = |i: usize| args.get(i).and_then(|a| a.to_str());
    let (url, dados) = if texto(1) == Some(OPCAO_DADOS) { (texto(3)?, texto(2)) } else { (texto(1)?, None) };
    notificacoes::ler_ativacao(url)?;
    if let Some(d) = dados.filter(|d| Path::new(d).is_absolute()) {
        // SAFETY: no começo do `main`, antes de qualquer outra thread (ninguém lê o ambiente ao mesmo tempo).
        unsafe { std::env::set_var("XDG_DATA_HOME", d) };
    }
    Some(url.to_string())
}

fn largo(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// O cano do app que usa a pasta de dados `dados`: um por pasta (um Escritório de teste não conversa com o de
/// verdade). FNV-1a do caminho em minúsculas: o mesmo em qualquer versão do programa.
fn nome_do_cano(dados: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in dados.to_string_lossy().to_lowercase().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!(r"\\.\pipe\escritorio-rs-{h:016x}")
}

/// Entrega o endereço ao app aberto com a mesma pasta de dados (e passa a ele o direito de vir para a frente, que o
/// Windows deu a este processo pelo clique). `false`: nenhum aberto, e este processo vira o app.
pub fn entregar_ao_aberto(url: &str) -> bool {
    let nome = nome_do_cano(&identidade().dados);
    for _ in 0..3 {
        match std::fs::OpenOptions::new().read(true).write(true).open(&nome) {
            Ok(mut cano) => {
                let mut pid = 0u32;
                // SAFETY: o handle é o do cano aberto logo acima, vivo até o fim deste bloco; o pid vai para uma local.
                if unsafe { GetNamedPipeServerProcessId(cano.as_raw_handle() as HANDLE, &mut pid) } != 0 {
                    // SAFETY: só dá ao processo do app aberto o direito de trazer a janela dele para a frente.
                    unsafe { AllowSetForegroundWindow(pid) };
                }
                if cano.write_all(format!("{url}\n").as_bytes()).is_err() {
                    return false;
                }
                let mut resposta = [0u8; 8];
                let _ = cano.read(&mut resposta);
                return true;
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                let w = largo(&nome);
                // SAFETY: `w` é um nome terminado em zero, vivo durante a chamada.
                unsafe { WaitNamedPipeW(w.as_ptr(), 2000) };
            }
            Err(_) => return false,
        }
    }
    false
}

fn criar_cano(nome: &[u16], primeiro: bool) -> HANDLE {
    let abrir = PIPE_ACCESS_DUPLEX | if primeiro { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
    let modo = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    // SAFETY: `nome` termina em zero; sem atributos de segurança (o padrão: só o próprio usuário escreve).
    unsafe { CreateNamedPipeW(nome.as_ptr(), abrir, modo, PIPE_UNLIMITED_INSTANCES, 4096, 4096, 0, std::ptr::null()) }
}

/// Abre o cano deste app (numa thread): cada endereço que chega vira um clique (`notificacoes::cliques`). Com outro
/// Escritório da mesma pasta de dados já aberto, o cano é dele e este fica sem.
pub fn ouvir() {
    let nome = largo(&nome_do_cano(&identidade().dados));
    let primeiro = criar_cano(&nome, true);
    if primeiro == INVALID_HANDLE_VALUE {
        log::warn!("o cano da ativação já é de outro Escritório aberto com a mesma pasta de dados");
        return;
    }
    let primeiro = primeiro as usize;
    let _ = std::thread::Builder::new().name("ativacao".into()).spawn(move || {
        let mut atual = primeiro as HANDLE;
        loop {
            // SAFETY: `atual` é uma instância do cano criada aqui e ainda não usada.
            let ligou = unsafe { ConnectNamedPipe(atual, std::ptr::null_mut()) } != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
            // a próxima instância antes de atender esta: o cano nunca fica sem ninguém esperando
            let proximo = criar_cano(&nome, false);
            // SAFETY: a instância passa a ser do `File`, que a fecha ao sair.
            let cano = unsafe { std::fs::File::from_raw_handle(atual as _) };
            if ligou {
                let _ = std::thread::Builder::new().name("ativacao-pedido".into()).spawn(move || atender(cano));
            }
            if proximo == INVALID_HANDLE_VALUE {
                log::warn!("o cano da ativação parou");
                return;
            }
            atual = proximo;
        }
    });
}

fn atender(mut cano: std::fs::File) {
    let mut lido = Vec::new();
    let mut parte = [0u8; 1024];
    while lido.len() < 4096 && !lido.contains(&b'\n') {
        match cano.read(&mut parte) {
            Ok(0) | Err(_) => break,
            Ok(n) => lido.extend_from_slice(&parte[..n]),
        }
    }
    let texto = String::from_utf8_lossy(&lido);
    if let Some(c) = texto.lines().next().and_then(notificacoes::ler_ativacao) {
        log::info!("ativação pelo cano: {c:?}");
        notificacoes::clicou(c);
    }
    let _ = cano.write_all(b"ok\n");
    // SAFETY: o handle é o do cano, vivo até o fim desta função; espera o outro lado ler a resposta.
    unsafe { FlushFileBuffers(cano.as_raw_handle() as HANDLE) };
}

static PROTOCOLO: AtomicBool = AtomicBool::new(false);

/// O esquema registrado e apontando para este programa (`None`: o toast volta ao clique só com o app aberto).
pub fn protocolo_registrado() -> Option<&'static str> {
    PROTOCOLO.load(Ordering::Relaxed).then(|| identidade().esquema)
}

/// O comando do esquema para este programa: `"<exe>" "%1"`, ou, num de teste, com a pasta de dados dele.
fn comando(exe: &Path, id: &Identidade) -> String {
    let exe = exe.to_string_lossy();
    match id.dados.parent().filter(|_| id.teste) {
        Some(xdg) => format!(r#""{exe}" {OPCAO_DADOS} "{}" "%1""#, xdg.to_string_lossy().trim_end_matches('\\')),
        None => format!(r#""{exe}" "%1""#),
    }
}

/// Registra o esquema do clique (`HKCU\Software\Classes\escritorio-rs`, ou `escritorio-rs-teste` num de teste) para
/// este programa. Só regrava se o comando mudou (outro lugar do exe). Nada em HKLM.
pub fn registrar_protocolo() {
    let id = identidade();
    let Ok(exe) = std::env::current_exe() else { return };
    let comando = comando(&exe, id);
    let base = format!(r"Software\Classes\{}", id.esquema);
    let cu = windows_registry::CURRENT_USER;
    let atual = cu.open(format!(r"{base}\shell\open\command")).and_then(|k| k.get_string("")).ok();
    if atual.as_deref() != Some(comando.as_str()) {
        let gravou = (|| -> windows_registry::Result<()> {
            let k = cu.create(&base)?;
            k.set_string("", format!("URL:{}", id.nome))?;
            k.set_string("URL Protocol", "")?;
            cu.create(format!(r"{base}\DefaultIcon"))?.set_string("", format!(r#""{}",0"#, exe.to_string_lossy()))?;
            cu.create(format!(r"{base}\shell\open\command"))?.set_string("", &comando)?;
            Ok(())
        })();
        if let Err(e) = gravou {
            log::warn!("não deu para registrar o esquema {}: do clique nas notificações: {e}", id.esquema);
            return;
        }
    }
    PROTOCOLO.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod testes {
    use super::*;

    fn args(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_linha_de_comando_tem_posicoes_fixas() {
        let url = "escritorio-rs://agente/pessoal%3A1?conta=pessoal&sessao=s1";
        assert_eq!(da_linha_de_comando(&args(&["exe", url])).as_deref(), Some(url));
        // o que vem depois do endereço (aspas dentro dele) não conta
        assert_eq!(da_linha_de_comando(&args(&["exe", url, "--xdg-data-home", "C:\\outra"])).as_deref(), Some(url));
        // sem endereço, ou com outra coisa: abrir normalmente
        assert_eq!(da_linha_de_comando(&args(&["exe"])), None);
        assert_eq!(da_linha_de_comando(&args(&["exe", "guardiao"])), None);
        assert_eq!(da_linha_de_comando(&args(&["exe", "--xdg-data-home", "C:\\x"])), None);
        assert_eq!(da_linha_de_comando(&args(&["exe", "C:\\pasta"])), None);
    }

    #[test]
    fn o_comando_e_o_cano() {
        let real = Identidade { aumid: AUMID, nome: "Escritório", esquema: ESQUEMA, dados: PathBuf::from(r"C:\Users\a\.local\share\escritorio-rs"), teste: false };
        assert_eq!(comando(Path::new(r"C:\Programas\Escritorio\escritorio-rs.exe"), &real), r#""C:\Programas\Escritorio\escritorio-rs.exe" "%1""#);
        let teste = Identidade { aumid: AUMID_TESTE, nome: "Escritório (teste)", esquema: ESQUEMA_TESTE, dados: PathBuf::from(r"C:\t\dados\escritorio-rs"), teste: true };
        assert_eq!(comando(Path::new(r"C:\w\escritorio-rs.exe"), &teste), r#""C:\w\escritorio-rs.exe" --xdg-data-home "C:\t\dados" "%1""#);
        // um cano por pasta de dados, sem diferença de maiúsculas
        assert_eq!(nome_do_cano(Path::new(r"C:\A\b")), nome_do_cano(Path::new(r"c:\a\B")));
        assert_ne!(nome_do_cano(Path::new(r"C:\a\b")), nome_do_cano(Path::new(r"C:\a\c")));
        assert!(nome_do_cano(Path::new(r"C:\a")).starts_with(r"\\.\pipe\escritorio-rs-"));
    }
}
