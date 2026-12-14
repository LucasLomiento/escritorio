//! Abrir modelos 3D no Bambu Studio (o fatiador da Bambu Lab), se estiver instalado: o botão direito na árvore e na aba
//! do arquivo. O app só roda o programa do usuário com os arquivos; quem lê e fatia é ele.
//!
//! Onde ele fica: no Windows, `Program Files\Bambu Studio\bambu-studio.exe` (o instalador), a mesma pasta em
//! `AppData\Local\Programs` ou o PATH; no Linux, o `bambu-studio` do PATH ou o Flatpak (`com.bambulab.BambuStudio`,
//! das pastas `exports/bin` do sistema e do usuário).

use crate::editor_externo::{no_path, Sistema};
use std::path::{Path, PathBuf};

/// As extensões que o Bambu Studio abre (os projetos `.3mf` e as malhas e sólidos que ele importa).
pub const EXTENSOES: [&str; 6] = ["3mf", "stl", "obj", "step", "stp", "amf"];

/// O arquivo é de um modelo que o Bambu Studio abre (pela extensão).
pub fn e_modelo(caminho: &str) -> bool {
    Path::new(caminho).extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSOES.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// O programa do Bambu Studio neste computador (`None`: não está instalado).
pub fn bambu_studio(s: &Sistema) -> Option<PathBuf> {
    if s.windows {
        let instalados = [s.valor("ProgramFiles").map(PathBuf::from), s.valor("LOCALAPPDATA").map(|l| Path::new(&l).join("Programs"))];
        return instalados.into_iter().flatten().map(|base| base.join("Bambu Studio").join("bambu-studio.exe")).find(|p| (s.existe)(p)).or_else(|| no_path("bambu-studio.exe", s));
    }
    const FLATPAK: &str = "com.bambulab.BambuStudio";
    let flatpak = [Some(PathBuf::from("/var/lib/flatpak/exports/bin")), s.valor("HOME").map(|h| Path::new(&h).join(".local/share/flatpak/exports/bin"))];
    no_path("bambu-studio", s).or_else(|| no_path(FLATPAK, s)).or_else(|| flatpak.into_iter().flatten().map(|d| d.join(FLATPAK)).find(|p| (s.existe)(p)))
}

/// O Bambu Studio deste computador (nos testes, o de mentira de [`testes::fingir`]).
pub fn achar() -> Option<PathBuf> {
    #[cfg(test)]
    {
        testes::FALSO.with(|f| f.borrow().0.clone())
    }
    #[cfg(not(test))]
    {
        bambu_studio(&Sistema::deste_computador())
    }
}

/// Roda o Bambu Studio com os arquivos (caminhos absolutos). `false`: não deu para rodar. Nos testes nada roda: o
/// pedido fica anotado.
pub fn abrir(programa: &Path, arquivos: &[PathBuf]) -> bool {
    // sem o prefixo `\\?\` de um caminho canônico do Windows, que nem todo programa entende
    let arquivos: Vec<String> = arquivos.iter().map(|a| a.to_string_lossy().trim_start_matches(r"\\?\").to_string()).collect();
    #[cfg(test)]
    {
        testes::FALSO.with(|f| f.borrow_mut().1.push((programa.to_path_buf(), arquivos)));
        true
    }
    #[cfg(not(test))]
    {
        sessoes::sem_janela(&mut std::process::Command::new(programa)).args(&arquivos).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok()
    }
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};

    type Pedidos = Vec<(PathBuf, Vec<String>)>;

    thread_local! {
        /// O Bambu Studio de mentira desta thread e o que foi pedido a ele.
        pub(super) static FALSO: RefCell<(Option<PathBuf>, Pedidos)> = const { RefCell::new((None, Vec::new())) };
    }

    /// Nos testes desta thread, o Bambu Studio "está instalado" em `programa` (`None`: não está).
    pub fn fingir(programa: Option<&str>) {
        FALSO.with(|f| *f.borrow_mut() = (programa.map(PathBuf::from), Vec::new()));
    }

    /// O que foi pedido ao Bambu Studio de mentira: (programa, arquivos).
    pub fn pedidos() -> Pedidos {
        FALSO.with(|f| f.borrow().1.clone())
    }

    fn com<R>(windows: bool, vars: &[(&str, &str)], arquivos: &[&str], f: impl FnOnce(&Sistema) -> R) -> R {
        let vars: HashMap<String, String> = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let arquivos: HashSet<PathBuf> = arquivos.iter().map(PathBuf::from).collect();
        let var = move |n: &str| vars.get(n).cloned();
        let existe = move |p: &Path| arquivos.contains(p);
        f(&Sistema { windows, var: &var, existe: &existe })
    }

    #[test]
    fn as_extensoes() {
        for c in ["peca.3mf", "a/b/Suporte.STL", "x.obj", "caixa.step", "caixa.STP", "velho.amf"] {
            assert!(e_modelo(c), "{c}");
        }
        for c in ["leia.md", "modelo.blend", "stl", "pasta/3mf", "x.gcode", "imagem.png"] {
            assert!(!e_modelo(c), "{c}");
        }
    }

    #[test]
    fn no_windows() {
        let pf = r"C:\Program Files";
        let local = r"C:\Users\eu\AppData\Local";
        let vars = [("ProgramFiles", pf), ("LOCALAPPDATA", local), ("PATH", r"C:\bin")];
        // os caminhos montados com `join`, como o código (o teste roda também no Linux)
        let exe = |base: &str| Path::new(base).join("Bambu Studio").join("bambu-studio.exe").to_string_lossy().to_string();
        let (instalado, do_usuario) = (exe(pf), exe(&Path::new(local).join("Programs").to_string_lossy()));
        assert_eq!(com(true, &vars, &[&instalado], bambu_studio), Some(PathBuf::from(&instalado)));
        assert_eq!(com(true, &vars, &[&do_usuario], bambu_studio), Some(PathBuf::from(&do_usuario)));
        // os dois: o de Program Files
        assert_eq!(com(true, &vars, &[&do_usuario, &instalado], bambu_studio), Some(PathBuf::from(&instalado)));
        let no_path = Path::new(r"C:\bin").join("bambu-studio.exe").to_string_lossy().to_string();
        assert_eq!(com(true, &vars, &[&no_path], bambu_studio), Some(PathBuf::from(&no_path)));
        assert_eq!(com(true, &vars, &[], bambu_studio), None);
    }

    #[test]
    fn no_linux() {
        let vars = [("PATH", "/usr/bin:/home/eu/bin"), ("HOME", "/home/eu")];
        assert_eq!(com(false, &vars, &["/usr/bin/bambu-studio"], bambu_studio), Some(PathBuf::from("/usr/bin/bambu-studio")));
        let flatpak = "/home/eu/.local/share/flatpak/exports/bin/com.bambulab.BambuStudio";
        assert_eq!(com(false, &vars, &[flatpak], bambu_studio), Some(PathBuf::from(flatpak)));
        let do_sistema = "/var/lib/flatpak/exports/bin/com.bambulab.BambuStudio";
        assert_eq!(com(false, &vars, &[do_sistema], bambu_studio), Some(PathBuf::from(do_sistema)));
        assert_eq!(com(false, &vars, &[], bambu_studio), None);
    }
}
