//! Os servidores de linguagem conhecidos e onde achar cada um. O app nunca baixa nem instala servidor: usa o que já
//! está no PATH ou num lugar padrão (`~/.cargo/bin`, a pasta global do npm, `~/go/bin`, o LLVM…). O usuário acrescenta
//! outros (ou desliga algum) em `linguagens.json`, na pasta de dados do app:
//!
//! ```json
//! {
//!   "servidores": [
//!     { "nome": "zls", "extensoes": { "zig": "zig" }, "comando": ["zls"], "marcadores": ["build.zig"] }
//!   ],
//!   "desligados": ["clangd"]
//! }
//! ```

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Definicao {
    /// O nome mostrado ("rust-analyzer").
    pub nome: String,
    /// Extensão do arquivo (sem ponto, minúscula) → id da linguagem no LSP (`languageId`).
    pub extensoes: BTreeMap<String, String>,
    /// Comandos alternativos: vale o primeiro cujo programa existe.
    pub comandos: Vec<Vec<String>>,
    /// Arquivos que marcam a raiz do projeto (`Cargo.toml`, `package.json`…).
    pub marcadores: Vec<String>,
    /// A raiz é o marcador mais de cima (o workspace do Cargo, o go.work), não o mais perto do arquivo.
    pub raiz_mais_alta: bool,
    /// `initializationOptions`.
    pub opcoes: Option<Value>,
}

fn def(nome: &str, ext: &[(&str, &str)], comandos: &[&[&str]], marcadores: &[&str], mais_alta: bool) -> Definicao {
    Definicao {
        nome: nome.into(),
        extensoes: ext.iter().map(|(e, l)| (e.to_string(), l.to_string())).collect(),
        comandos: comandos.iter().map(|c| c.iter().map(|s| s.to_string()).collect()).collect(),
        marcadores: marcadores.iter().map(|s| s.to_string()).collect(),
        raiz_mais_alta: mais_alta,
        opcoes: None,
    }
}

pub fn conhecidos() -> Vec<Definicao> {
    vec![
        def("rust-analyzer", &[("rs", "rust")], &[&["rust-analyzer"]], &["Cargo.toml"], false),
        def(
            "typescript-language-server",
            &[
                ("ts", "typescript"),
                ("mts", "typescript"),
                ("cts", "typescript"),
                ("tsx", "typescriptreact"),
                ("js", "javascript"),
                ("mjs", "javascript"),
                ("cjs", "javascript"),
                ("jsx", "javascriptreact"),
            ],
            &[&["typescript-language-server", "--stdio"]],
            &["tsconfig.json", "jsconfig.json", "package.json"],
            false,
        ),
        def(
            "Python",
            &[("py", "python"), ("pyi", "python")],
            // o basedpyright antes: ele manda o realce semântico (o pyright não) e responde às mesmas configurações
            &[&["basedpyright-langserver", "--stdio"], &["pyright-langserver", "--stdio"], &["pylsp"], &["jedi-language-server"]],
            &["pyproject.toml", "setup.py", "setup.cfg", "requirements.txt", "Pipfile"],
            false,
        ),
        def("gopls", &[("go", "go")], &[&["gopls"]], &["go.work", "go.mod"], true),
        def(
            "clangd",
            &[("c", "c"), ("h", "c"), ("cpp", "cpp"), ("cc", "cpp"), ("cxx", "cpp"), ("hpp", "cpp"), ("hh", "cpp"), ("hxx", "cpp")],
            &[&["clangd"]],
            &["compile_commands.json", "compile_flags.txt", ".clangd", "CMakeLists.txt"],
            false,
        ),
    ]
}

/// Um servidor do arquivo do usuário.
#[derive(Deserialize)]
struct DoUsuario {
    nome: String,
    #[serde(default)]
    extensoes: BTreeMap<String, String>,
    #[serde(default)]
    comando: Option<Vec<String>>,
    #[serde(default)]
    comandos: Vec<Vec<String>>,
    #[serde(default)]
    marcadores: Vec<String>,
    #[serde(default)]
    raiz_mais_alta: bool,
    #[serde(default)]
    opcoes: Option<Value>,
}

#[derive(Deserialize, Default)]
struct Arquivo {
    #[serde(default)]
    servidores: Vec<DoUsuario>,
    #[serde(default)]
    desligados: Vec<String>,
}

/// Os conhecidos mais os do usuário (que vêm antes: um servidor dele para `.py` ganha do pyright), sem os
/// desligados. Arquivo ausente ou com erro: só os conhecidos (o erro vai no segundo valor, para o app mostrar).
pub fn carregar(arquivo: &Path) -> (Vec<Definicao>, Option<String>) {
    let mut defs = conhecidos();
    let Ok(texto) = std::fs::read_to_string(arquivo) else { return (defs, None) };
    let a: Arquivo = match serde_json::from_str(&texto) {
        Ok(a) => a,
        Err(e) => return (defs, Some(format!("{}: {e}", arquivo.display()))),
    };
    let mut deles: Vec<Definicao> = a
        .servidores
        .into_iter()
        .filter_map(|u| {
            let mut comandos = u.comandos;
            if let Some(c) = u.comando {
                comandos.insert(0, c);
            }
            comandos.retain(|c| !c.is_empty());
            (!comandos.is_empty() && !u.extensoes.is_empty()).then(|| Definicao {
                nome: u.nome,
                extensoes: u.extensoes.into_iter().map(|(e, l)| (e.trim_start_matches('.').to_lowercase(), l)).collect(),
                comandos,
                marcadores: u.marcadores,
                raiz_mais_alta: u.raiz_mais_alta,
                opcoes: u.opcoes,
            })
        })
        .collect();
    // o do usuário com o mesmo nome de um conhecido substitui o conhecido
    defs.retain(|d| !deles.iter().any(|u| u.nome == d.nome) && !a.desligados.contains(&d.nome));
    deles.retain(|d| !a.desligados.contains(&d.nome));
    deles.extend(defs);
    (deles, None)
}

/// A definição (e o `languageId`) para um arquivo, pela extensão.
pub fn para_arquivo<'a>(defs: &'a [Definicao], arquivo: &Path) -> Option<(&'a Definicao, String)> {
    let ext = arquivo.extension()?.to_string_lossy().to_lowercase();
    defs.iter().find_map(|d| d.extensoes.get(&ext).map(|l| (d, l.clone())))
}

/// A raiz do projeto do arquivo: a pasta com um marcador, do arquivo para cima, sem passar de `limite` (a pasta da
/// sala). Sem marcador, o próprio limite.
pub fn raiz_para(d: &Definicao, arquivo: &Path, limite: &Path) -> PathBuf {
    if d.marcadores.iter().any(|m| m == "Cargo.toml") {
        return raiz_cargo(arquivo, limite);
    }
    let mut achadas = Vec::new();
    let mut p = arquivo.parent();
    while let Some(dir) = p {
        if !dir.starts_with(limite) {
            break;
        }
        if d.marcadores.iter().any(|m| dir.join(m).exists()) {
            achadas.push(dir.to_path_buf());
            if !d.raiz_mais_alta {
                break;
            }
        }
        if dir == limite {
            break;
        }
        p = dir.parent();
    }
    achadas.pop().unwrap_or_else(|| limite.to_path_buf())
}

/// No Rust: o pacote mais perto do arquivo, ou o workspace de cima que o inclui (`members`). Um projeto solto dentro
/// da pasta de outro workspace (um exemplo, um teste) fica com a raiz dele: senão o rust-analyzer analisaria o
/// workspace errado e rodaria o `cargo check` lá.
fn raiz_cargo(arquivo: &Path, limite: &Path) -> PathBuf {
    let dentro = |d: &Path| d.starts_with(limite);
    let Some(pacote) = arquivo.ancestors().skip(1).take_while(|d| dentro(d)).find(|d| d.join("Cargo.toml").is_file()) else {
        return limite.to_path_buf();
    };
    let toml = |d: &Path| std::fs::read_to_string(d.join("Cargo.toml")).unwrap_or_default();
    if toml(pacote).contains("[workspace]") {
        return pacote.to_path_buf();
    }
    for d in pacote.ancestors().skip(1).take_while(|d| dentro(d)) {
        let t = toml(d);
        if t.contains("[workspace]") {
            let rel = pacote.strip_prefix(d).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            return if membro_do_workspace(&t, &rel) { d.to_path_buf() } else { pacote.to_path_buf() };
        }
    }
    pacote.to_path_buf()
}

/// O pacote em `rel` (relativo à pasta do workspace, com "/") está nos `members` (e não no `exclude`)?
pub fn membro_do_workspace(toml: &str, rel: &str) -> bool {
    let lista = |chave: &str| -> Vec<String> {
        let Some(i) = toml.find("[workspace]") else { return Vec::new() };
        let resto = &toml[i..];
        let Some(j) = resto.find(&format!("{chave} =")).or_else(|| resto.find(&format!("{chave}="))) else { return Vec::new() };
        let resto = &resto[j..];
        let (Some(a), Some(b)) = (resto.find('['), resto.find(']')) else { return Vec::new() };
        if b < a {
            return Vec::new();
        }
        resto[a + 1..b].split(',').map(|s| s.trim().trim_matches(['"', '\'']).trim_end_matches('/').to_string()).filter(|s| !s.is_empty()).collect()
    };
    let casa = |padrao: &str| {
        let (p, r): (Vec<&str>, Vec<&str>) = (padrao.split('/').collect(), rel.split('/').collect());
        p.len() == r.len() && p.iter().zip(&r).all(|(p, r)| segmento_casa(p, r))
    };
    lista("members").iter().any(|m| casa(m)) && !lista("exclude").iter().any(|m| casa(m))
}

/// `*` vale qualquer trecho dentro do nome (o glob dos `members` do Cargo, sem `**`).
fn segmento_casa(padrao: &str, nome: &str) -> bool {
    let partes: Vec<&str> = padrao.split('*').collect();
    if partes.len() == 1 {
        return padrao == nome;
    }
    let (primeira, ultima) = (partes[0], partes[partes.len() - 1]);
    if !nome.starts_with(primeira) || !nome[primeira.len()..].ends_with(ultima) || nome.len() < primeira.len() + ultima.len() {
        return false;
    }
    let mut resto = &nome[primeira.len()..nome.len() - ultima.len()];
    for meio in &partes[1..partes.len() - 1] {
        match resto.find(meio) {
            Some(i) => resto = &resto[i + meio.len()..],
            None => return false,
        }
    }
    true
}

// ---------------------------------------------------------------- achar o programa

/// Como rodar um servidor: o programa e os argumentos (os do comando vêm depois destes).
#[derive(Clone, Debug, PartialEq)]
pub struct Lancamento {
    pub programa: PathBuf,
    pub args: Vec<OsString>,
}

fn casa() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

/// Subpastas `prefixo*` de `base` com `fim` dentro (as versões do Python, do nvm…).
fn versoes(base: &Path, prefixo: &str, fim: &str) -> Vec<PathBuf> {
    let Ok(l) = std::fs::read_dir(base) else { return Vec::new() };
    let mut v: Vec<PathBuf> = l.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(prefixo)).map(|e| e.path().join(fim)).collect();
    v.sort();
    v.reverse();
    v
}

/// Os lugares padrão onde os instaladores põem os servidores (além do PATH: o app aberto pelo menu do sistema
/// costuma ter um PATH mais curto que o do terminal).
pub fn pastas_conhecidas() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let casa = casa();
    if let Some(c) = std::env::var_os("CARGO_HOME") {
        v.push(PathBuf::from(c).join("bin"));
    }
    if let Some(c) = &casa {
        v.push(c.join(".cargo").join("bin"));
        v.push(c.join("go").join("bin"));
        v.push(c.join(".local").join("bin"));
    }
    if let Some(g) = std::env::var_os("GOPATH") {
        v.push(PathBuf::from(g).join("bin"));
    }
    if cfg!(windows) {
        if let Some(a) = std::env::var_os("APPDATA").map(PathBuf::from) {
            v.push(a.join("npm"));
            v.extend(versoes(&a.join("Python"), "Python", "Scripts"));
        }
        if let Some(l) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            v.extend(versoes(&l.join("Programs").join("Python"), "Python", "Scripts"));
            v.push(l.join("Microsoft").join("WinGet").join("Links"));
        }
        if let Some(c) = &casa {
            v.push(c.join("scoop").join("shims"));
        }
        for pf in ["ProgramFiles", "ProgramW6432"] {
            if let Some(p) = std::env::var_os(pf).map(PathBuf::from) {
                v.push(p.join("LLVM").join("bin"));
                v.push(p.join("nodejs"));
                v.push(p.join("Go").join("bin"));
            }
        }
    } else {
        if let Some(c) = &casa {
            v.push(c.join(".npm-global").join("bin"));
            v.extend(versoes(&c.join(".nvm").join("versions").join("node"), "v", "bin"));
        }
        for p in ["/usr/local/bin", "/usr/bin", "/opt/homebrew/bin", "/usr/local/go/bin", "/snap/bin"] {
            v.push(PathBuf::from(p));
        }
    }
    v
}

fn pastas_de_busca() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    v.extend(pastas_conhecidas());
    v
}

#[cfg(unix)]
fn executavel(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executavel(p: &Path) -> bool {
    p.is_file()
}

/// O arquivo do programa `nome` numa das pastas (no Windows, com as extensões de executável).
pub fn achar_programa(nome: &str, pastas: &[PathBuf]) -> Option<PathBuf> {
    let direto = Path::new(nome);
    let candidatos = |base: PathBuf| -> Vec<PathBuf> {
        if !cfg!(windows) {
            return vec![base];
        }
        // "x" → x.exe, x.cmd…; "x.exe" também vale como está
        let mut v: Vec<PathBuf> = [".exe", ".cmd", ".bat", ".com"]
            .iter()
            .map(|e| {
                let mut s = base.clone().into_os_string();
                s.push(e);
                PathBuf::from(s)
            })
            .collect();
        let ext = base.extension().map(|e| e.to_string_lossy().to_lowercase());
        if ext.is_some_and(|e| ["exe", "cmd", "bat", "com"].contains(&e.as_str())) {
            v.insert(0, base);
        }
        v
    };
    if direto.is_absolute() {
        return candidatos(direto.to_path_buf()).into_iter().find(|c| executavel(c));
    }
    pastas.iter().flat_map(|d| candidatos(d.join(nome))).find(|c| executavel(c))
}

/// O script JS que um `.cmd` do npm roda (`"%dp0%\node_modules\pacote\bin\x.js"`), com a pasta do `.cmd` no lugar
/// do `%dp0%`.
pub fn script_do_cmd_npm(conteudo: &str, pasta: &Path) -> Option<PathBuf> {
    for marca in ["%dp0%\\", "%~dp0\\", "%dp0%", "%~dp0"] {
        let mut resto = conteudo;
        while let Some(i) = resto.find(marca) {
            let depois = &resto[i + marca.len()..];
            let fim = depois.find(['"', '\r', '\n']).unwrap_or(depois.len());
            let rel = depois[..fim].trim_start_matches(['\\', '/']);
            let l = rel.to_lowercase();
            if [".js", ".cjs", ".mjs"].iter().any(|e| l.ends_with(e)) {
                let mut p = pasta.to_path_buf();
                for parte in rel.split(['\\', '/']).filter(|s| !s.is_empty()) {
                    p.push(parte);
                }
                return Some(p);
            }
            resto = &depois[fim..];
        }
    }
    None
}

/// Como rodar o comando (o primeiro item é o programa), ou None se o programa não está em lugar nenhum. No Windows,
/// `Command` não roda um `.cmd` direto: o do npm vira `node script.js` (sem console no meio); outro `.cmd` vai pelo
/// `cmd /c`.
pub fn localizar(comando: &[String]) -> Option<Lancamento> {
    let (nome, resto) = comando.split_first()?;
    let pastas = pastas_de_busca();
    let prog = achar_programa(nome, &pastas)?;
    let resto: Vec<OsString> = resto.iter().map(OsString::from).collect();
    let ext = prog.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if cfg!(windows) && (ext == "cmd" || ext == "bat") {
        let pasta = prog.parent().map(Path::to_path_buf).unwrap_or_default();
        if let Some(script) = std::fs::read_to_string(&prog).ok().and_then(|c| script_do_cmd_npm(&c, &pasta)).filter(|s| s.is_file()) {
            let node = Some(pasta.join("node.exe")).filter(|n| n.is_file()).or_else(|| achar_programa("node", &pastas))?;
            let mut args = vec![script.into_os_string()];
            args.extend(resto);
            return Some(Lancamento { programa: node, args });
        }
        let cmd = std::env::var_os("ComSpec").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("cmd.exe"));
        let mut args: Vec<OsString> = vec!["/d".into(), "/c".into(), prog.into_os_string()];
        args.extend(resto);
        return Some(Lancamento { programa: cmd, args });
    }
    Some(Lancamento { programa: prog, args: resto })
}

/// As `initializationOptions` de uma partida. O typescript-language-server não acha sozinho o TypeScript instalado
/// globalmente (só o do projeto): sem `node_modules/typescript` na raiz (ou acima), vai o `tsserver.path` do
/// TypeScript ao lado do servidor (instalado junto: `npm i -g typescript-language-server typescript`).
pub fn opcoes_de_inicio(def: &Definicao, lanc: &Lancamento, raiz: &Path) -> Option<Value> {
    let mut opcoes = def.opcoes.clone();
    let e_ts = def.comandos.iter().any(|c| c.first().is_some_and(|p| p.contains("typescript-language-server")));
    let ja_tem = opcoes.as_ref().is_some_and(|o| o.get("tsserver").and_then(|t| t.get("path")).is_some());
    if !e_ts || ja_tem || tsserver_acima(raiz).is_some() {
        return opcoes;
    }
    // o script do servidor (node + script, no Windows) ou o programa (no Linux, um link para o script)
    let script = lanc.args.first().map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file()).unwrap_or_else(|| lanc.programa.clone());
    let script = std::fs::canonicalize(&script).unwrap_or(script);
    let tsserver = script.ancestors().filter(|a| a.file_name().is_some_and(|n| n == "node_modules")).map(|a| a.join("typescript").join("lib").join("tsserver.js")).find(|t| t.is_file())?;
    let caminho = crate::uri::sem_prefixo_longo(&tsserver);
    let o = opcoes.get_or_insert_with(|| serde_json::json!({}));
    if let Some(m) = o.as_object_mut() {
        m.insert("tsserver".into(), serde_json::json!({ "path": caminho }));
    }
    opcoes
}

/// O `node_modules/typescript/lib/tsserver.js` do projeto (na raiz ou numa pasta acima).
fn tsserver_acima(raiz: &Path) -> Option<PathBuf> {
    raiz.ancestors().map(|a| a.join("node_modules").join("typescript").join("lib").join("tsserver.js")).find(|t| t.is_file())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tsserver_global_quando_o_projeto_nao_tem() {
        let d = pasta_de_teste("tsserver");
        let global = d.join("npm").join("node_modules");
        let script = global.join("typescript-language-server").join("lib").join("cli.mjs");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "").unwrap();
        let ts = global.join("typescript").join("lib").join("tsserver.js");
        std::fs::create_dir_all(ts.parent().unwrap()).unwrap();
        std::fs::write(&ts, "").unwrap();
        let projeto = d.join("projeto");
        std::fs::create_dir_all(&projeto).unwrap();
        let def = conhecidos().into_iter().find(|d| d.nome == "typescript-language-server").unwrap();
        let lanc = Lancamento { programa: PathBuf::from("node"), args: vec![script.into_os_string(), "--stdio".into()] };
        let o = opcoes_de_inicio(&def, &lanc, &projeto).expect("opções com o tsserver");
        let caminho = o["tsserver"]["path"].as_str().unwrap().to_string();
        assert!(caminho.ends_with("tsserver.js") && !caminho.starts_with(r"\\?\"), "{caminho}");
        // com o TypeScript do projeto, fica o dele (o servidor o acha sozinho)
        let local = projeto.join("node_modules").join("typescript").join("lib");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("tsserver.js"), "").unwrap();
        assert_eq!(opcoes_de_inicio(&def, &lanc, &projeto), None);
        // outro servidor: nada muda
        let py = conhecidos().into_iter().find(|d| d.nome == "Python").unwrap();
        assert_eq!(opcoes_de_inicio(&py, &lanc, &d), None);
    }

    fn pasta_de_teste(nome: &str) -> PathBuf {
        let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("target").join("teste").join("linguagens").join(nome);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn cmd_do_npm_vira_node_e_script() {
        let shim = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\typescript-language-server\\lib\\cli.mjs\" %*\r\n";
        let pasta = PathBuf::from("npm");
        assert_eq!(script_do_cmd_npm(shim, &pasta), Some(pasta.join("node_modules").join("typescript-language-server").join("lib").join("cli.mjs")));
        assert_eq!(script_do_cmd_npm("@echo off\r\nprograma.exe %*\r\n", &pasta), None);
    }

    #[test]
    fn acha_o_programa_e_resolve_o_cmd() {
        let d = pasta_de_teste("programas");
        let nome = if cfg!(windows) { "servidor-falso.exe" } else { "servidor-falso" };
        std::fs::write(d.join(nome), "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(d.join(nome), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(achar_programa("servidor-falso", std::slice::from_ref(&d)), Some(d.join(nome)));
        assert_eq!(achar_programa("nao-existe-mesmo", std::slice::from_ref(&d)), None);
        if cfg!(windows) {
            // um .cmd do npm, com o node.exe ao lado: vira node + script
            std::fs::write(d.join("node.exe"), "").unwrap();
            std::fs::create_dir_all(d.join("node_modules").join("x")).unwrap();
            std::fs::write(d.join("node_modules").join("x").join("cli.js"), "").unwrap();
            std::fs::write(d.join("x-ls.cmd"), "\"%_prog%\"  \"%dp0%\\node_modules\\x\\cli.js\" %*\r\n").unwrap();
            let prog = achar_programa("x-ls", std::slice::from_ref(&d)).unwrap();
            assert_eq!(prog, d.join("x-ls.cmd"));
            let abs = d.join("x-ls");
            let l = localizar(&[abs.to_string_lossy().to_string(), "--stdio".into()]).unwrap();
            assert_eq!(l.programa, d.join("node.exe"));
            assert_eq!(l.args, vec![OsString::from(d.join("node_modules").join("x").join("cli.js")), OsString::from("--stdio")]);
        }
    }

    #[test]
    fn raiz_pelo_marcador() {
        let d = pasta_de_teste("raiz");
        let crate_ = d.join("ws").join("crates").join("a");
        std::fs::create_dir_all(crate_.join("src")).unwrap();
        std::fs::write(d.join("ws").join("Cargo.toml"), "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"crates/fora\"]\n").unwrap();
        std::fs::write(crate_.join("Cargo.toml"), "[package]").unwrap();
        std::fs::create_dir_all(d.join("web").join("src")).unwrap();
        std::fs::write(d.join("web").join("package.json"), "{}").unwrap();
        let defs = conhecidos();
        let (rust, lang) = para_arquivo(&defs, &crate_.join("src").join("lib.rs")).unwrap();
        assert_eq!(lang, "rust");
        // o Rust sobe até o workspace que inclui o pacote; um pacote solto lá dentro fica com a raiz dele
        assert_eq!(raiz_para(rust, &crate_.join("src").join("lib.rs"), &d), d.join("ws"));
        let solto = d.join("ws").join("exemplos").join("b");
        std::fs::create_dir_all(solto.join("src")).unwrap();
        std::fs::write(solto.join("Cargo.toml"), "[package]").unwrap();
        assert_eq!(raiz_para(rust, &solto.join("src").join("main.rs"), &d), solto);
        assert!(membro_do_workspace("[workspace]\nmembers = [\n  \"crates/*\",\n  \"app\",\n]\n", "crates/x"));
        assert!(membro_do_workspace("[workspace]\nmembers = [\"app\"]", "app"));
        assert!(!membro_do_workspace("[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"crates/fora\"]", "crates/fora"));
        assert!(!membro_do_workspace("[workspace]\nmembers = [\"crates/a*\"]", "crates/b"));
        assert!(membro_do_workspace("[workspace]\nmembers = [\"crates/a*z\"]", "crates/abcz"));
        let (ts, lang) = para_arquivo(&defs, &d.join("web").join("src").join("App.TSX")).unwrap();
        assert_eq!(lang, "typescriptreact");
        assert_eq!(raiz_para(ts, &d.join("web").join("src").join("App.tsx"), &d), d.join("web"));
        // sem marcador: a sala; e nunca acima dela
        assert_eq!(raiz_para(ts, &d.join("solto.ts"), &d), d);
        assert_eq!(raiz_para(rust, &crate_.join("src").join("lib.rs"), &crate_), crate_);
        assert!(para_arquivo(&defs, Path::new("x.md")).is_none());
    }

    #[test]
    fn arquivo_do_usuario() {
        let d = pasta_de_teste("config");
        let arq = d.join("linguagens.json");
        std::fs::write(&arq, r#"{"servidores":[{"nome":"zls","extensoes":{".ZIG":"zig"},"comando":["zls"]},{"nome":"pylsp","extensoes":{"py":"python"},"comandos":[["pylsp"]]}],"desligados":["clangd"]}"#).unwrap();
        let (defs, erro) = carregar(&arq);
        assert!(erro.is_none());
        assert_eq!(para_arquivo(&defs, Path::new("a.zig")).map(|(d, _)| d.nome.clone()), Some("zls".into()));
        // o do usuário vem antes do conhecido para a mesma extensão
        assert_eq!(para_arquivo(&defs, Path::new("a.py")).map(|(d, _)| d.nome.clone()), Some("pylsp".into()));
        assert!(para_arquivo(&defs, Path::new("a.cpp")).is_none());
        assert!(para_arquivo(&defs, Path::new("a.rs")).is_some());
        std::fs::write(&arq, "{ quebrado").unwrap();
        let (defs, erro) = carregar(&arq);
        assert!(erro.is_some());
        assert_eq!(defs, conhecidos());
        assert_eq!(carregar(&d.join("nao-existe.json")), (conhecidos(), None));
    }
}

// ---------------------------------------------------------------- para a tela de configuração

/// Um servidor como a tela de configuração mostra: as extensões, os programas que ele procura e onde achou o primeiro
/// que existe (None: não está instalado).
#[derive(Clone, Debug, PartialEq)]
pub struct Situacao {
    pub nome: String,
    pub extensoes: Vec<String>,
    pub programas: Vec<String>,
    /// O programa achado (o primeiro da lista que existe: o que o app vai rodar) e onde.
    pub achado: Option<(String, PathBuf)>,
}

/// A situação de cada servidor (procura o programa no PATH e nos lugares padrão: rode fora da thread da interface).
pub fn situacao(defs: &[Definicao]) -> Vec<Situacao> {
    let pastas = pastas_de_busca();
    defs.iter()
        .map(|d| Situacao {
            nome: d.nome.clone(),
            extensoes: d.extensoes.keys().cloned().collect(),
            programas: d.comandos.iter().filter_map(|c| c.first().cloned()).collect(),
            achado: d.comandos.iter().find_map(|c| Some((c.first()?.clone(), achar_programa(c.first()?, &pastas)?))),
        })
        .collect()
}
