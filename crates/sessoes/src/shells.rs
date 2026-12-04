//! Os shells do terminal comum que este computador tem, para a escolha nas Configurações (Terminal): no Windows, o
//! PowerShell 7 (`pwsh`), o Windows PowerShell, o Prompt de Comando, o Git Bash e o WSL; nos outros sistemas, os de
//! `/etc/shells`. Só aparecem os achados. "Automático" (chave vazia) é o de sempre (ver `Sessoes::criar_shell`).

use std::path::{Path, PathBuf};

/// Um shell achado: o programa e os argumentos com que ele abre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpcaoShell {
    /// Como fica gravado nas preferências (no Linux, o caminho).
    pub chave: String,
    /// O nome mostrado, em português (`traducao::traduzir` ao mostrar).
    pub nome: String,
    pub programa: PathBuf,
    pub args: Vec<String>,
}

/// O que o computador tem: as variáveis de ambiente, quais arquivos existem, o `/etc/shells` e se o WSL tem uma
/// distribuição instalada (de mentira nos testes, para rodar a lógica do Windows também no Linux).
pub struct Sistema<'a> {
    pub windows: bool,
    pub var: &'a dyn Fn(&str) -> Option<String>,
    pub existe: &'a dyn Fn(&Path) -> bool,
    pub ler: &'a dyn Fn(&Path) -> Option<String>,
    pub wsl_com_distro: bool,
}

fn var_do_sistema(n: &str) -> Option<String> {
    std::env::var(n).ok().filter(|v| !v.is_empty())
}

fn arquivo_existe(p: &Path) -> bool {
    crate::gerente::e_executavel(p)
}

fn ler_arquivo(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

/// O WSL tem uma distribuição? (`HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`, `DefaultDistribution`; o
/// `wsl.exe` existe mesmo sem nenhuma, e aí só mostra como instalar.)
#[cfg(windows)]
fn wsl_com_distro() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (chave, valor) = (w(r"Software\Microsoft\Windows\CurrentVersion\Lxss"), w("DefaultDistribution"));
    let mut tamanho: u32 = 0;
    // SAFETY: chave e valor terminam em zero; sem buffer, a função só diz o tamanho do valor
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, chave.as_ptr(), valor.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut tamanho) };
    r == 0 && tamanho > 2
}

#[cfg(not(windows))]
fn wsl_com_distro() -> bool {
    false
}

impl Sistema<'static> {
    pub fn deste_computador() -> Self {
        Sistema { windows: cfg!(windows), var: &var_do_sistema, existe: &arquivo_existe, ler: &ler_arquivo, wsl_com_distro: wsl_com_distro() }
    }
}

impl Sistema<'_> {
    /// Variável sem diferença de maiúsculas (no Windows `Path` e `PATH` são a mesma).
    fn valor(&self, n: &str) -> Option<String> {
        (self.var)(n).filter(|v| !v.is_empty())
    }

    /// `nome` numa pasta do PATH (separado por `;` no Windows, `:` nos outros).
    fn no_path(&self, nome: &str) -> Option<PathBuf> {
        let sep = if self.windows { ';' } else { ':' };
        let barra = if self.windows { '\\' } else { '/' };
        let path = self.valor("PATH").or_else(|| self.valor("Path"))?;
        path.split(sep).filter(|d| !d.trim().is_empty()).map(|d| PathBuf::from(format!("{}{barra}{nome}", d.trim().trim_end_matches(['\\', '/'])))).find(|p| (self.existe)(p))
    }
}

fn opcao(chave: &str, nome: &str, programa: PathBuf, args: &[&str]) -> OpcaoShell {
    OpcaoShell { chave: chave.into(), nome: nome.into(), programa, args: args.iter().map(|a| a.to_string()).collect() }
}

/// Os shells achados, na ordem em que aparecem na escolha.
pub fn opcoes(s: &Sistema) -> Vec<OpcaoShell> {
    if s.windows { no_windows(s) } else { de_etc_shells(s) }
}

/// A opção de chave `chave`, se ainda existir neste computador (vazia = Automático: `None`).
pub fn escolher(chave: &str, s: &Sistema) -> Option<OpcaoShell> {
    if chave.is_empty() {
        return None;
    }
    opcoes(s).into_iter().find(|o| o.chave == chave)
}

fn no_windows(s: &Sistema) -> Vec<OpcaoShell> {
    let achar = |cands: Vec<Option<PathBuf>>| cands.into_iter().flatten().find(|p| (s.existe)(p));
    let raiz = s.valor("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let em = |var: &str, resto: &str| s.valor(var).map(|b| PathBuf::from(format!(r"{}\{resto}", b.trim_end_matches('\\'))));
    let mut v = Vec::new();
    // PowerShell 7: o do PATH (o instalador põe; o da Microsoft Store fica em WindowsApps), senão onde ele instala
    if let Some(p) = achar(vec![s.no_path("pwsh.exe"), em("ProgramFiles", r"PowerShell\7\pwsh.exe"), em("LOCALAPPDATA", r"Microsoft\WindowsApps\pwsh.exe")]) {
        v.push(opcao("pwsh", "PowerShell 7", p, &[]));
    }
    if let Some(p) = achar(vec![Some(PathBuf::from(format!(r"{raiz}\System32\WindowsPowerShell\v1.0\powershell.exe")))]) {
        v.push(opcao("powershell", "Windows PowerShell", p, &[]));
    }
    if let Some(p) = achar(vec![s.valor("COMSPEC").map(PathBuf::from), Some(PathBuf::from(format!(r"{raiz}\System32\cmd.exe")))]) {
        v.push(opcao("cmd", tm!("Prompt de Comando"), p, &[]));
    }
    // Git Bash: o bash.exe do Git for Windows (não o `System32\bash.exe`, que é o WSL); pelo git.exe do PATH
    // (`<Git>\cmd\git.exe`) quando instalado noutro lugar. `--login -i` lê o perfil, como o atalho do Git Bash.
    let do_git = s.no_path("git.exe").and_then(|g| {
        let txt = g.to_string_lossy().into_owned();
        let pasta = txt.rsplit_once('\\')?.0.rsplit_once('\\')?.0.to_string();
        Some(PathBuf::from(format!(r"{pasta}\bin\bash.exe")))
    });
    if let Some(p) = achar(vec![em("ProgramFiles", r"Git\bin\bash.exe"), em("ProgramFiles(x86)", r"Git\bin\bash.exe"), em("LOCALAPPDATA", r"Programs\Git\bin\bash.exe"), do_git]) {
        v.push(opcao("gitbash", "Git Bash", p, &["--login", "-i"]));
    }
    if s.wsl_com_distro
        && let Some(p) = achar(vec![Some(PathBuf::from(format!(r"{raiz}\System32\wsl.exe")))])
    {
        v.push(opcao("wsl", "WSL", p, &[]));
    }
    v
}

/// `/etc/shells`: os que existem, um por nome (o `/usr/bin/bash` some se o `/bin/bash` já veio); os de entrar sem
/// shell (`nologin`, `false`) ficam de fora.
fn de_etc_shells(s: &Sistema) -> Vec<OpcaoShell> {
    let Some(texto) = (s.ler)(Path::new("/etc/shells")) else { return Vec::new() };
    let mut v: Vec<OpcaoShell> = Vec::new();
    for l in texto.lines().map(str::trim).filter(|l| l.starts_with('/')) {
        let nome = l.rsplit('/').next().unwrap_or(l);
        if matches!(nome, "nologin" | "false" | "true") || v.iter().any(|o| o.nome == nome) || !(s.existe)(Path::new(l)) {
            continue;
        }
        v.push(opcao(l, nome, PathBuf::from(l), &[]));
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// Um computador de mentira: as variáveis, os arquivos que existem e o `/etc/shells`.
    fn com<R>(windows: bool, vars: &[(&str, &str)], arquivos: &[&str], wsl: bool, etc: Option<&str>, f: impl FnOnce(&Sistema) -> R) -> R {
        let vars: HashMap<String, String> = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let arquivos: HashSet<PathBuf> = arquivos.iter().map(PathBuf::from).collect();
        let etc = etc.map(String::from);
        let var = move |n: &str| vars.get(n).cloned();
        let existe = move |p: &Path| arquivos.contains(p);
        let ler = move |p: &Path| if p == Path::new("/etc/shells") { etc.clone() } else { None };
        f(&Sistema { windows, var: &var, existe: &existe, ler: &ler, wsl_com_distro: wsl })
    }

    fn resumo(v: &[OpcaoShell]) -> Vec<(String, String, Vec<String>)> {
        v.iter().map(|o| (o.chave.clone(), o.programa.to_string_lossy().into_owned(), o.args.clone())).collect()
    }

    const VARS: &[(&str, &str)] = &[
        ("SystemRoot", r"C:\Windows"),
        ("ProgramFiles", r"C:\Program Files"),
        ("LOCALAPPDATA", r"C:\Users\eu\AppData\Local"),
        ("COMSPEC", r"C:\Windows\system32\cmd.exe"),
        ("PATH", r"C:\Windows\system32;C:\Users\eu\AppData\Local\Microsoft\WindowsApps;D:\Ferramentas\Git\cmd\"),
    ];

    #[test]
    fn windows_mostra_so_os_achados_com_o_git_bash_em_modo_de_login() {
        let todos = [
            r"C:\Users\eu\AppData\Local\Microsoft\WindowsApps\pwsh.exe",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            r"C:\Windows\system32\cmd.exe",
            r"D:\Ferramentas\Git\cmd\git.exe",
            r"D:\Ferramentas\Git\bin\bash.exe",
            r"C:\Windows\System32\wsl.exe",
        ];
        com(true, VARS, &todos, true, None, |s| {
            let v = opcoes(s);
            assert_eq!(
                resumo(&v),
                [
                    ("pwsh".into(), todos[0].into(), vec![]),
                    ("powershell".into(), todos[1].into(), vec![]),
                    ("cmd".into(), todos[2].into(), vec![]),
                    ("gitbash".into(), todos[4].into(), vec!["--login".to_string(), "-i".to_string()]),
                    ("wsl".into(), todos[5].into(), vec![]),
                ]
            );
            assert_eq!(v.iter().map(|o| o.nome.as_str()).collect::<Vec<_>>(), ["PowerShell 7", "Windows PowerShell", "Prompt de Comando", "Git Bash", "WSL"]);
            assert_eq!(escolher("gitbash", s).map(|o| o.programa), Some(PathBuf::from(todos[4])));
            assert_eq!(escolher("", s), None);
            assert_eq!(escolher("nao-existe", s), None);
        });
        // sem o PowerShell 7, sem o Git, o WSL sem distribuição: ficam o Windows PowerShell e o cmd
        com(true, VARS, &[todos[1], todos[2], todos[5]], false, None, |s| {
            assert_eq!(opcoes(s).iter().map(|o| o.chave.as_str()).collect::<Vec<_>>(), ["powershell", "cmd"]);
            assert_eq!(escolher("pwsh", s), None);
        });
        // o Git no lugar de sempre, achado sem estar no PATH; o pwsh onde o instalador põe
        let pf = [r"C:\Program Files\Git\bin\bash.exe", r"C:\Program Files\PowerShell\7\pwsh.exe"];
        com(true, &VARS[..4], &pf, false, None, |s| {
            assert_eq!(resumo(&opcoes(s)).into_iter().map(|(k, p, _)| (k, p)).collect::<Vec<_>>(), [("pwsh".to_string(), pf[1].to_string()), ("gitbash".to_string(), pf[0].to_string())]);
        });
    }

    #[test]
    fn linux_le_o_etc_shells_sem_repetir_nem_os_que_nao_existem() {
        let etc = "# /etc/shells\n/bin/sh\n/bin/bash\n/usr/bin/bash\n/usr/bin/zsh\n/usr/bin/fish\n/usr/sbin/nologin\n";
        com(false, &[], &["/bin/sh", "/bin/bash", "/usr/bin/bash", "/usr/bin/zsh", "/usr/sbin/nologin"], true, Some(etc), |s| {
            assert_eq!(opcoes(s).iter().map(|o| (o.chave.as_str(), o.nome.as_str())).collect::<Vec<_>>(), [("/bin/sh", "sh"), ("/bin/bash", "bash"), ("/usr/bin/zsh", "zsh")]);
            assert_eq!(escolher("/usr/bin/zsh", s).map(|o| o.args), Some(vec![]));
        });
        com(false, &[], &[], false, None, |s| assert!(opcoes(s).is_empty()));
    }
}
