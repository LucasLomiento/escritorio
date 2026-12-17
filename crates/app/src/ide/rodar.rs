//! O que o ▶ da IDE roda: o programa de cada tipo de arquivo (Python, Node, shell…), achado neste computador, e os
//! scripts de um `package.json`. Só a escolha: quem roda é `execucoes.rs`.

use crate::editor_externo::{no_path, Sistema};
use std::path::{Path, PathBuf};

/// O que o ▶ faz com um arquivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    /// Abre no navegador, pelo servidor ao vivo (`ao_vivo.rs`).
    Html,
    Script(Linguagem),
    /// O `package.json`: escolhe um dos scripts dele.
    Pacote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linguagem {
    Python,
    JavaScript,
    TypeScript,
    Shell,
    PowerShell,
    Lote,
    Go,
    Ruby,
    Php,
    Perl,
    Lua,
    R,
    Julia,
}

impl Linguagem {
    /// O nome do programa que falta, para o aviso.
    pub fn programa(self) -> &'static str {
        match self {
            Linguagem::Python => "Python",
            Linguagem::JavaScript | Linguagem::TypeScript => "Node.js",
            Linguagem::Shell => "bash",
            Linguagem::PowerShell => "PowerShell",
            Linguagem::Lote => "cmd",
            Linguagem::Go => "Go",
            Linguagem::Ruby => "Ruby",
            Linguagem::Php => "PHP",
            Linguagem::Perl => "Perl",
            Linguagem::Lua => "Lua",
            Linguagem::R => "R",
            Linguagem::Julia => "Julia",
        }
    }
}

/// O que dá para fazer com o arquivo, pelo nome (`None`: nada).
pub fn tipo(caminho: &str, windows: bool) -> Option<Tipo> {
    let nome = caminho.rsplit(['/', '\\']).next()?.to_lowercase();
    if nome == "package.json" {
        return Some(Tipo::Pacote);
    }
    let (antes, ext) = nome.rsplit_once('.')?;
    // ".py" sozinho é um arquivo oculto sem extensão; um `.d.ts` só tem tipos
    if antes.is_empty() || nome.ends_with(".d.ts") {
        return None;
    }
    use Linguagem::*;
    Some(Tipo::Script(match ext {
        "html" | "htm" => return Some(Tipo::Html),
        "py" => Python,
        "js" | "mjs" | "cjs" => JavaScript,
        "ts" | "mts" | "cts" => TypeScript,
        "sh" | "bash" => Shell,
        "ps1" => PowerShell,
        "bat" | "cmd" if windows => Lote,
        "go" => Go,
        "rb" => Ruby,
        "php" => Php,
        "pl" => Perl,
        "lua" => Lua,
        "r" => R,
        "jl" => Julia,
        _ => return None,
    }))
}

/// O programa e os argumentos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comando {
    pub programa: PathBuf,
    pub args: Vec<String>,
}

/// O atalho da Microsoft Store (`...\WindowsApps\python.exe`): existe em todo Windows e, sem o programa instalado, só
/// manda para a loja.
pub fn da_loja(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
}

/// O primeiro no PATH que não seja o atalho da loja.
fn no_path_sem_a_loja(nome: &str, s: &Sistema) -> Option<PathBuf> {
    let existe = |p: &Path| !da_loja(p) && (s.existe)(p);
    no_path(nome, &Sistema { windows: s.windows, var: s.var, existe: &existe })
}

/// A pasta do arquivo e as de cima dela, até a raiz do projeto.
fn pastas_acima<'a>(arquivo: &'a Path, raiz: &'a Path) -> impl Iterator<Item = &'a Path> {
    arquivo.ancestors().skip(1).take_while(move |p| p.starts_with(raiz))
}

/// O Python do ambiente virtual mais perto do arquivo; sem ele, o do PATH. No Windows, o `py` antes do da loja.
fn python(arquivo: &Path, raiz: &Path, s: &Sistema) -> Option<PathBuf> {
    let (pasta, exe) = if s.windows { ("Scripts", "python.exe") } else { ("bin", "python") };
    let do_projeto = pastas_acima(arquivo, raiz).flat_map(|p| [".venv", "venv"].map(|v| p.join(v).join(pasta).join(exe))).find(|p| (s.existe)(p));
    if do_projeto.is_some() {
        return do_projeto;
    }
    if s.windows {
        return no_path_sem_a_loja("python.exe", s).or_else(|| no_path_sem_a_loja("py.exe", s)).or_else(|| no_path("python.exe", s));
    }
    no_path("python3", s).or_else(|| no_path("python", s))
}

/// O bash: no Windows, o do Git (o `bash.exe` do System32 e o da loja são do WSL, que vê os arquivos em outro lugar).
fn bash(s: &Sistema) -> Option<PathBuf> {
    if !s.windows {
        return no_path("bash", s).or_else(|| no_path("sh", s));
    }
    let bases = [s.valor("ProgramFiles").map(PathBuf::from), s.valor("LOCALAPPDATA").map(|l| Path::new(&l).join("Programs"))];
    bases.into_iter().flatten().map(|b| b.join("Git").join("bin").join("bash.exe")).find(|p| (s.existe)(p)).or_else(|| {
        let existe = |p: &Path| !da_loja(p) && !p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("System32")) && (s.existe)(p);
        no_path("bash.exe", &Sistema { windows: true, var: s.var, existe: &existe })
    })
}

/// O comando que roda o arquivo (`arquivo` e `raiz` absolutos). `None`: falta o programa neste computador.
pub fn comando(l: Linguagem, arquivo: &Path, raiz: &Path, s: &Sistema) -> Option<Comando> {
    let alvo = arquivo.to_string_lossy().into_owned();
    let exe = |nome: &str| no_path(&if s.windows { format!("{nome}.exe") } else { nome.to_string() }, s);
    let com = |programa: PathBuf, antes: &[&str]| Some(Comando { programa, args: antes.iter().map(|a| a.to_string()).chain([alvo.clone()]).collect() });
    match l {
        Linguagem::Python => com(python(arquivo, raiz, s)?, &[]),
        Linguagem::JavaScript | Linguagem::TypeScript => {
            let Some(node) = exe("node") else {
                return exe("bun").or_else(|| exe("deno")).and_then(|p| com(p, &["run"]));
            };
            // o `tsx` do projeto, se houver (o Node sozinho só tira os tipos, e só nas versões novas)
            let tsx = pastas_acima(arquivo, raiz).map(|p| p.join("node_modules").join("tsx").join("dist").join("cli.mjs")).find(|p| l == Linguagem::TypeScript && (s.existe)(p));
            match tsx {
                Some(t) => com(node, &[&t.to_string_lossy()]),
                None => com(node, &[]),
            }
        }
        Linguagem::Shell => {
            let alvo = if s.windows { alvo.replace('\\', "/") } else { alvo };
            Some(Comando { programa: bash(s)?, args: vec![alvo] })
        }
        Linguagem::PowerShell => {
            let p = exe("pwsh").or_else(|| exe("powershell"))?;
            // a política padrão do Windows não deixa rodar script nenhum; isto vale só para este, que o usuário mandou rodar
            let antes: &[&str] = if s.windows { &["-NoLogo", "-ExecutionPolicy", "Bypass", "-File"] } else { &["-NoLogo", "-File"] };
            com(p, antes)
        }
        Linguagem::Lote => Some(Comando { programa: arquivo.to_path_buf(), args: Vec::new() }),
        Linguagem::Go => com(exe("go")?, &["run"]),
        Linguagem::Ruby => com(exe("ruby")?, &[]),
        Linguagem::Php => com(exe("php")?, &[]),
        Linguagem::Perl => com(exe("perl")?, &[]),
        Linguagem::Lua => com(exe("lua")?, &[]),
        Linguagem::R => com(exe("Rscript")?, &[]),
        Linguagem::Julia => com(exe("julia")?, &[]),
    }
}

/// Os scripts do `package.json`, na ordem do arquivo: (nome, comando). Só os de nome comum (sem espaço nem sinais que um
/// shell leia); os `pre…` e `post…` de outro script ficam de fora, porque rodam junto com ele.
pub fn scripts_do_pacote(texto: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(texto) else { return Vec::new() };
    let Some(s) = v.get("scripts").and_then(|s| s.as_object()) else { return Vec::new() };
    let comum = |n: &str| !n.is_empty() && !n.starts_with('-') && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_:./".contains(c));
    let junto = |n: &str| ["pre", "post"].iter().any(|p| n.strip_prefix(p).is_some_and(|resto| s.contains_key(resto)));
    s.iter().filter(|(n, _)| comum(n) && !junto(n)).filter_map(|(n, c)| Some((n.clone(), c.as_str()?.to_string()))).collect()
}

/// O comando que roda um script do `package.json`: com o gerenciador do projeto (pelo arquivo de versões mais perto),
/// se estiver instalado; senão com o npm.
pub fn comando_do_pacote(pacote: &Path, raiz: &Path, script: &str, s: &Sistema) -> Option<Comando> {
    const TRAVAS: [(&str, &str); 5] = [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun"), ("package-lock.json", "npm")];
    let gerente = pastas_acima(pacote, raiz).find_map(|p| TRAVAS.iter().find(|(t, _)| (s.existe)(&p.join(t)))).map(|(_, g)| *g).unwrap_or("npm");
    let programa = no_path(gerente, s).or_else(|| no_path("npm", s))?;
    Some(Comando { programa, args: vec!["run".into(), script.into()] })
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::{HashMap, HashSet};

    fn com<R>(windows: bool, vars: &[(&str, &str)], arquivos: &[PathBuf], f: impl FnOnce(&Sistema) -> R) -> R {
        let vars: HashMap<String, String> = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let arquivos: HashSet<PathBuf> = arquivos.iter().cloned().collect();
        let var = move |n: &str| vars.get(n).cloned();
        let existe = move |p: &Path| arquivos.contains(p);
        f(&Sistema { windows, var: &var, existe: &existe })
    }

    /// Um caminho com o separador de quem roda o teste (o código usa `join`).
    fn p(partes: &[&str]) -> PathBuf {
        partes.iter().collect()
    }

    #[test]
    fn o_tipo_pelo_nome() {
        use Linguagem::*;
        for (c, t) in [
            ("a/index.html", Tipo::Html),
            ("INDEX.HTM", Tipo::Html),
            ("x/main.py", Tipo::Script(Python)),
            ("a.mjs", Tipo::Script(JavaScript)),
            ("a.ts", Tipo::Script(TypeScript)),
            ("a.test.ts", Tipo::Script(TypeScript)),
            ("instalar.sh", Tipo::Script(Shell)),
            ("web/package.json", Tipo::Pacote),
            ("x.bat", Tipo::Script(Lote)),
        ] {
            assert_eq!(tipo(c, true), Some(t), "{c}");
        }
        for c in ["leia.md", "tipos.d.ts", ".py", "py", "package-lock.json", "a.tsx", "a.rs", "pasta.py/leia"] {
            assert_eq!(tipo(c, true), None, "{c}");
        }
        assert_eq!(tipo("x.bat", false), None);
    }

    #[test]
    fn o_python_do_projeto_antes_do_sistema_e_o_da_loja_por_ultimo() {
        let raiz = p(&["proj"]);
        let arq = p(&["proj", "api", "main.py"]);
        let (sis, loja, py) = (p(&["Python", "python.exe"]), p(&["WindowsApps", "python.exe"]), p(&["Win", "py.exe"]));
        let do_proj = p(&["proj", ".venv", "Scripts", "python.exe"]);
        let da_api = p(&["proj", "api", "venv", "Scripts", "python.exe"]);
        let vars = [("PATH", "WindowsApps;Python;Win")];
        let qual = |arqs: &[&PathBuf]| com(true, &vars, &arqs.iter().map(|a| (*a).clone()).collect::<Vec<_>>(), |s| comando(Linguagem::Python, &arq, &raiz, s)).map(|c| c.programa);
        assert_eq!(qual(&[&loja, &sis, &py, &do_proj, &da_api]), Some(da_api));
        assert_eq!(qual(&[&loja, &sis, &py, &do_proj]), Some(do_proj));
        assert_eq!(qual(&[&loja, &sis, &py]), Some(sis));
        assert_eq!(qual(&[&loja, &py]), Some(py));
        assert_eq!(qual(&[&loja]), Some(loja));
        assert_eq!(qual(&[]), None);
        // um ambiente virtual fora do projeto não conta
        assert_eq!(qual(&[&p(&[".venv", "Scripts", "python.exe"])]), None);
    }

    #[test]
    fn typescript_com_o_tsx_do_projeto() {
        let (raiz, arq) = (p(&["proj"]), p(&["proj", "src", "a.ts"]));
        let (node, tsx) = (p(&["bin", "node"]), p(&["proj", "node_modules", "tsx", "dist", "cli.mjs"]));
        let vars = [("PATH", "bin")];
        let args = |l, arqs: &[PathBuf]| com(false, &vars, arqs, |s| comando(l, &arq, &raiz, s)).map(|c| c.args);
        let a = arq.to_string_lossy().to_string();
        assert_eq!(args(Linguagem::TypeScript, &[node.clone(), tsx.clone()]), Some(vec![tsx.to_string_lossy().to_string(), a.clone()]));
        assert_eq!(args(Linguagem::TypeScript, std::slice::from_ref(&node)), Some(vec![a.clone()]));
        assert_eq!(args(Linguagem::JavaScript, &[node, tsx]), Some(vec![a.clone()]));
        assert_eq!(args(Linguagem::JavaScript, &[p(&["bin", "bun"])]), Some(vec!["run".into(), a]));
        assert_eq!(args(Linguagem::JavaScript, &[]), None);
    }

    #[test]
    fn o_bash_do_windows_e_o_do_git() {
        let (raiz, arq) = (p(&["proj"]), p(&["proj", "x.sh"]));
        let wsl = p(&["System32", "bash.exe"]);
        let git = p(&["PF", "Git", "bin", "bash.exe"]);
        let vars = [("PATH", "System32"), ("ProgramFiles", "PF")];
        let c = com(true, &vars, &[wsl.clone(), git.clone()], |s| comando(Linguagem::Shell, &arq, &raiz, s)).unwrap();
        assert_eq!((c.programa, c.args), (git, vec!["proj/x.sh".to_string()]));
        assert_eq!(com(true, &vars, &[wsl], |s| comando(Linguagem::Shell, &arq, &raiz, s)), None);
    }

    #[test]
    fn os_scripts_do_pacote() {
        let t = r#"{"name":"x","scripts":{"dev":"vite","prebuild":"limpar","build":"vite build","preview":"vite preview","a & b":"x","-x":"y","n":1}}"#;
        let mut nomes: Vec<String> = scripts_do_pacote(t).into_iter().map(|(n, _)| n).collect();
        nomes.sort();
        assert_eq!(nomes, ["build", "dev", "preview"]);
        assert!(scripts_do_pacote("{").is_empty() && scripts_do_pacote("{}").is_empty());
    }

    #[test]
    fn o_gerenciador_do_projeto() {
        let (raiz, pac) = (p(&["proj"]), p(&["proj", "web", "package.json"]));
        let (npm, pnpm) = (p(&["bin", "npm"]), p(&["bin", "pnpm"]));
        let trava = p(&["proj", "pnpm-lock.yaml"]);
        let vars = [("PATH", "bin")];
        let qual = |arqs: &[PathBuf]| com(false, &vars, arqs, |s| comando_do_pacote(&pac, &raiz, "dev", s));
        assert_eq!(qual(&[npm.clone(), pnpm.clone(), trava.clone()]), Some(Comando { programa: pnpm.clone(), args: vec!["run".into(), "dev".into()] }));
        // sem o pnpm instalado, o npm; sem trava, o npm
        assert_eq!(qual(&[npm.clone(), trava]).map(|c| c.programa), Some(npm.clone()));
        assert_eq!(qual(&[npm.clone(), pnpm]).map(|c| c.programa), Some(npm));
        assert_eq!(qual(&[]), None);
    }
}
