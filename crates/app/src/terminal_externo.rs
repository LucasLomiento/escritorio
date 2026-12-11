//! "Abrir um terminal nesta pasta": o terminal do sistema (fora do Office, sem o Claude Code) na pasta da sessão, para
//! rodar comandos. Qual: no Linux, o da variável `TERMINAL` (a escolha do usuário; no Omarchy, o `xdg-terminal-exec`),
//! o `xdg-terminal-exec` (o padrão do freedesktop), o `x-terminal-emulator` (Debian e Ubuntu) ou o primeiro conhecido
//! que estiver instalado; no Windows, o Windows Terminal ou o PowerShell numa janela nova; no macOS, o Terminal.
//!
//! O processo nasce na pasta (o terminal e o shell dele começam nela); os que não herdam a pasta (o GNOME Terminal, que
//! abre pelo servidor dele, o Konsole e o WezTerm) ganham a pasta nos argumentos.

use crate::editor_externo::{no_path, partir, Sistema};
use std::path::{Path, PathBuf};

/// O programa, os argumentos e, no Windows, se precisa de um console novo (o PowerShell sem o Windows Terminal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lancamento {
    pub programa: PathBuf,
    pub args: Vec<String>,
    pub console_novo: bool,
}

/// Os terminais procurados no PATH quando não há `TERMINAL` nem os padrões do sistema, na ordem.
const CONHECIDOS: [&str; 13] = ["ghostty", "kitty", "alacritty", "foot", "wezterm", "gnome-terminal", "kgx", "konsole", "xfce4-terminal", "tilix", "terminator", "st", "xterm"];

/// O que abrir para a pasta (`None`: nenhum terminal achado). Só a escolha, sem rodar nada.
pub fn comando(pasta: &str, s: &Sistema) -> Option<Lancamento> {
    if s.windows {
        let wt = no_path("wt.exe", s).or_else(|| s.valor("LOCALAPPDATA").map(|l| Path::new(&l).join("Microsoft").join("WindowsApps").join("wt.exe")).filter(|p| (s.existe)(p)));
        if let Some(wt) = wt {
            return Some(Lancamento { programa: wt, args: vec!["-d".into(), pasta.into()], console_novo: false });
        }
        let ps = no_path("pwsh.exe", s).or_else(|| no_path("powershell.exe", s)).unwrap_or_else(|| "powershell.exe".into());
        return Some(Lancamento { programa: ps, args: vec!["-NoExit".into()], console_novo: true });
    }
    // a escolha do usuário: o primeiro pedaço é o programa, o resto vai junto
    if let Some(v) = s.valor("TERMINAL") {
        let mut partes = partir(&v).into_iter();
        if let Some(prog) = partes.next() {
            let achado = if prog.contains('/') { Some(PathBuf::from(&prog)).filter(|p| (s.existe)(p)) } else { no_path(&prog, s) };
            if let Some(p) = achado {
                let mut args: Vec<String> = partes.collect();
                args.extend(pasta_nos_args(&p, pasta));
                return Some(Lancamento { programa: p, args, console_novo: false });
            }
        }
    }
    ["xdg-terminal-exec", "x-terminal-emulator"].into_iter().chain(CONHECIDOS).find_map(|n| {
        let p = no_path(n, s)?;
        let args = pasta_nos_args(&p, pasta);
        Some(Lancamento { programa: p, args, console_novo: false })
    })
}

/// Os argumentos da pasta para os terminais que não começam na pasta em que nascem.
fn pasta_nos_args(programa: &Path, pasta: &str) -> Vec<String> {
    match programa.file_name().map(|n| n.to_string_lossy().to_string()).as_deref() {
        Some("gnome-terminal") | Some("kgx") => vec![format!("--working-directory={pasta}")],
        Some("konsole") => vec!["--workdir".into(), pasta.into()],
        Some("wezterm") => vec!["start".into(), "--cwd".into(), pasta.into()],
        _ => Vec::new(),
    }
}

/// Abre o terminal na pasta. `Err` com o texto para mostrar.
pub fn abrir(pasta: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};
    if !Path::new(pasta).is_dir() {
        return Err(trf!("A pasta não existe mais: {pasta}", pasta));
    }
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.args(["-a", "Terminal", pasta]);
        c
    } else {
        let Some(l) = comando(pasta, &Sistema::deste_computador()) else {
            return Err(tr!("Não achei um terminal neste computador. Defina a variável TERMINAL com o seu.").into());
        };
        let mut c = Command::new(&l.programa);
        c.args(&l.args);
        #[cfg(windows)]
        if l.console_novo {
            use std::os::windows::process::CommandExt;
            // CREATE_NEW_CONSOLE: o PowerShell numa janela dele (o app não tem console)
            c.creation_flags(0x0000_0010);
        }
        #[cfg(not(windows))]
        let _ = l.console_novo;
        c
    };
    cmd.current_dir(pasta).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match cmd.spawn() {
        Ok(mut filho) => {
            // quem abriu espera em outra thread: o processo que terminar não fica pendurado (zumbi) até o app fechar
            std::thread::spawn(move || {
                let _ = filho.wait();
            });
            Ok(())
        }
        Err(e) => Err(trf!("Não deu para abrir o terminal: {erro}", erro = e.to_string())),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::{HashMap, HashSet};

    fn com<R>(windows: bool, vars: &[(&str, &str)], arquivos: &[&str], f: impl FnOnce(&Sistema) -> R) -> R {
        let vars: HashMap<String, String> = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let arquivos: HashSet<PathBuf> = arquivos.iter().map(PathBuf::from).collect();
        let var = move |n: &str| vars.get(n).cloned();
        let existe = move |p: &Path| arquivos.contains(p);
        f(&Sistema { windows, var: &var, existe: &existe })
    }

    fn l(programa: &str, args: &[&str]) -> Option<Lancamento> {
        Some(Lancamento { programa: programa.into(), args: args.iter().map(|a| a.to_string()).collect(), console_novo: false })
    }

    #[test]
    fn linux_segue_a_variavel_terminal() {
        let arq = ["/usr/bin/xdg-terminal-exec", "/usr/bin/foot", "/usr/bin/kitty"];
        assert_eq!(com(false, &[("PATH", "/usr/bin"), ("TERMINAL", "kitty")], &arq, |s| comando("/p", s)), l("/usr/bin/kitty", &[]));
        // com argumentos e caminho completo
        assert_eq!(com(false, &[("PATH", "/usr/bin"), ("TERMINAL", "/usr/bin/foot -o x=1")], &arq, |s| comando("/p", s)), l("/usr/bin/foot", &["-o", "x=1"]));
        // a da variável que não existe: os padrões do sistema
        assert_eq!(com(false, &[("PATH", "/usr/bin"), ("TERMINAL", "sumiu")], &arq, |s| comando("/p", s)), l("/usr/bin/xdg-terminal-exec", &[]));
    }

    #[test]
    fn linux_sem_variavel_vai_pelos_padroes_e_pelos_conhecidos() {
        assert_eq!(com(false, &[("PATH", "/usr/bin")], &["/usr/bin/x-terminal-emulator", "/usr/bin/foot"], |s| comando("/p", s)), l("/usr/bin/x-terminal-emulator", &[]));
        assert_eq!(com(false, &[("PATH", "/bin:/usr/bin")], &["/usr/bin/alacritty", "/usr/bin/xterm"], |s| comando("/p", s)), l("/usr/bin/alacritty", &[]));
        // os que não começam na pasta em que nascem: a pasta nos argumentos
        assert_eq!(com(false, &[("PATH", "/usr/bin")], &["/usr/bin/gnome-terminal"], |s| comando("/p q", s)), l("/usr/bin/gnome-terminal", &["--working-directory=/p q"]));
        assert_eq!(com(false, &[("PATH", "/usr/bin")], &["/usr/bin/konsole"], |s| comando("/p", s)), l("/usr/bin/konsole", &["--workdir", "/p"]));
        assert_eq!(com(false, &[("PATH", "/usr/bin")], &["/usr/bin/wezterm"], |s| comando("/p", s)), l("/usr/bin/wezterm", &["start", "--cwd", "/p"]));
        // nenhum
        assert_eq!(com(false, &[("PATH", "/usr/bin")], &[], |s| comando("/p", s)), None);
    }

    #[test]
    fn windows_terminal_ou_powershell_num_console_novo() {
        // (os caminhos montados como o código monta: no Linux o `join` usa a barra normal)
        let apps = r"C:\Users\eu\AppData\Local\Microsoft\WindowsApps";
        let wt = Path::new(apps).join("wt.exe");
        let wt_s = wt.to_string_lossy().to_string();
        let achado = com(true, &[("PATH", apps)], &[wt_s.as_str()], |s| comando(r"C:\p", s)).unwrap();
        assert_eq!(achado, Lancamento { programa: wt, args: vec!["-d".into(), r"C:\p".into()], console_novo: false });
        // sem o Windows Terminal: o PowerShell (o 7, se houver), num console novo, nascendo na pasta
        let ps = com(true, &[("PATH", r"C:\Windows")], &[], |s| comando(r"C:\p", s)).unwrap();
        assert_eq!((ps.programa, ps.args, ps.console_novo), (PathBuf::from("powershell.exe"), vec!["-NoExit".to_string()], true));
    }
}
