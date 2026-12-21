//! O PATH de agora. Um processo guarda o ambiente com que nasceu: no Windows, o app que se atualiza sozinho passa o
//! dele ao instalador, que abre a versão nova com ele, e assim por diante. Se o PATH do usuário mudou depois (o Claude
//! Code instalado pelo npm, o `claude.exe` de `~\.local\bin` que saiu), o app não via a mudança e não achava o
//! `claude`. Aqui o PATH do processo ganha, no fim, as pastas do PATH do usuário e do sistema que estão no registro
//! (`HKCU\Environment` e `HKLM\...\Session Manager\Environment`), como um processo novo do Windows veria.

use std::ffi::OsString;

/// O PATH do processo com, no fim, as pastas de `registro` que faltam nele (sem repetir; no Windows, sem diferença de
/// maiúsculas nem da barra do fim). A ordem do processo fica: quem abriu o app com um PATH próprio continua mandando.
/// No Windows, as aspas saem de cada pasta: uma aspa sem par no PATH do sistema (`C:\Program Files\Tailscale"`, deixada
/// por um instalador) faz o `std::env::split_paths` juntar todas as pastas depois dela numa só, e o que mora nelas (o
/// `pwsh` da Microsoft Store, em `WindowsApps`) some para o app e para os programas que ele abre.
pub fn juntar_path(processo: &str, registro: &[String], windows: bool) -> String {
    let sep = if windows { ';' } else { ':' };
    let chave = |d: &str| {
        let d = d.trim().trim_matches('"').trim_end_matches(['\\', '/']);
        if windows { d.to_lowercase() } else { d.to_string() }
    };
    let mut vistas: Vec<String> = Vec::new();
    let mut saida: Vec<String> = Vec::new();
    for d in processo.split(sep).chain(registro.iter().flat_map(|r| r.split(sep))) {
        let k = chave(d);
        if k.is_empty() || vistas.contains(&k) {
            continue;
        }
        vistas.push(k);
        saida.push(if windows { d.trim().replace('"', "") } else { d.trim().to_string() });
    }
    saida.join(&sep.to_string())
}

/// O PATH de agora: o do processo mais as pastas novas do registro (só no Windows; nos outros, o do processo).
pub fn path_atual() -> OsString {
    let processo = std::env::var("PATH").unwrap_or_default();
    #[cfg(windows)]
    {
        let registro: Vec<String> = [path_do_registro(true), path_do_registro(false)].into_iter().flatten().collect();
        OsString::from(juntar_path(&processo, &registro, true))
    }
    #[cfg(not(windows))]
    {
        OsString::from(processo)
    }
}

/// O `Path` do sistema (`maquina`) ou do usuário no registro, com as variáveis (`%USERPROFILE%`) já trocadas.
#[cfg(windows)]
fn path_do_registro(maquina: bool) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (raiz, chave) = if maquina { (HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment") } else { (HKEY_CURRENT_USER, "Environment") };
    let (chave, valor) = (w(chave), w("Path"));
    let mut tamanho: u32 = 0;
    // SAFETY: chave e valor terminam em zero; sem buffer, a função só diz o tamanho (em bytes). Com RRF_RT_REG_SZ, um
    // REG_EXPAND_SZ vem com as variáveis trocadas.
    let r = unsafe { RegGetValueW(raiz, chave.as_ptr(), valor.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut tamanho) };
    if r != 0 || tamanho < 2 {
        return None;
    }
    // a expansão pode pedir mais do que o tamanho dito: uma folga
    let mut buf = vec![0u16; tamanho as usize / 2 + 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: o buffer tem `bytes` bytes; a função escreve até lá e diz quanto escreveu
    let r = unsafe { RegGetValueW(raiz, chave.as_ptr(), valor.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes) };
    if r != 0 {
        return None;
    }
    let n = (bytes as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..n]);
    Some(s.trim_end_matches('\0').to_string())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn as_pastas_novas_entram_no_fim() {
        // o processo nasceu sem a pasta do npm; o registro tem ela agora
        let processo = r"C:\Windows\system32;C:\Users\eu\.local\bin;C:\Program Files\Git\cmd";
        let registro = [r"C:\Windows\system32;C:\Windows".to_string(), r"C:\Users\eu\.local\bin\;C:\Users\eu\AppData\Roaming\npm;".to_string()];
        assert_eq!(juntar_path(processo, &registro, true), r"C:\Windows\system32;C:\Users\eu\.local\bin;C:\Program Files\Git\cmd;C:\Windows;C:\Users\eu\AppData\Roaming\npm");
        // sem diferença de maiúsculas no Windows; vazios e aspas não contam
        assert_eq!(juntar_path(r#"C:\A;;"C:\B""#, &[r"c:\a\;C:\C".to_string()], true), r"C:\A;C:\B;C:\C");
        // nos outros sistemas, ':' e maiúsculas contam
        assert_eq!(juntar_path("/usr/bin:/bin", &["/usr/bin:/Bin:/opt/x".to_string()], false), "/usr/bin:/bin:/Bin:/opt/x");
        assert_eq!(juntar_path("", &[], true), "");
    }

    /// Uma aspa sem par (`C:\Program Files\Tailscale"`) não engole as pastas depois dela: o `split_paths` volta a ver
    /// cada uma (a `WindowsApps`, onde mora o `pwsh` da Microsoft Store).
    #[test]
    fn uma_aspa_sem_par_nao_esconde_as_pastas_seguintes() {
        let processo = r#"C:\Windows\System32\WindowsPowerShell\v1.0\;C:\Program Files\Tailscale";C:\Users\eu\AppData\Local\Microsoft\WindowsApps"#;
        let p = juntar_path(processo, &[], true);
        assert_eq!(p, r"C:\Windows\System32\WindowsPowerShell\v1.0\;C:\Program Files\Tailscale;C:\Users\eu\AppData\Local\Microsoft\WindowsApps");
        #[cfg(windows)]
        {
            let pastas: Vec<_> = std::env::split_paths(&p).collect();
            assert_eq!(pastas.len(), 3);
            assert_eq!(pastas[2], std::path::PathBuf::from(r"C:\Users\eu\AppData\Local\Microsoft\WindowsApps"));
        }
    }

    /// O PATH do sistema no registro (só lido): existe em todo Windows e vem com as variáveis trocadas.
    #[cfg(windows)]
    #[test]
    fn o_path_do_sistema_vem_do_registro() {
        let p = path_do_registro(true).expect("o Path de HKLM");
        assert!(p.to_lowercase().contains(r"\windows"), "{p}");
        assert!(!p.contains("%SystemRoot%"), "{p}");
        assert!(!p.contains('\0'));
    }
}
