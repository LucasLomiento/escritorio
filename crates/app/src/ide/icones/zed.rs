//! O tema de ícones do Zed: o escolhido em `"icon_theme"` no `settings.json` dele, quando é de uma extensão instalada
//! (`<dados do Zed>/extensions/installed/<extensão>/icon_themes/*.json`). O "Zed (Default)" vem dentro do programa do
//! Zed e não fica no disco: com ele (ou sem nenhum), o app desenha os seus, de uma cor só.
//!
//! Os caminhos dos SVGs são relativos à pasta da extensão; um caminho que sairia dela (`..`, absoluto) é ignorado.

use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// O tema embutido no Zed (sem arquivo no disco).
pub const PADRAO_DO_ZED: &str = "Zed (Default)";

/// Um tema de ícones lido de uma extensão do Zed.
#[derive(Debug, Default)]
pub struct TemaDeIcones {
    pub nome: String,
    /// A pasta padrão (fechada, aberta).
    pasta: (Option<PathBuf>, Option<PathBuf>),
    /// As pastas com ícone próprio, pelo nome (`src`, `.git`).
    pastas: HashMap<String, (Option<PathBuf>, Option<PathBuf>)>,
    /// Nome inteiro do arquivo -> tipo (`Makefile` -> `make`).
    nomes: HashMap<String, String>,
    /// Final do nome, sem o ponto -> tipo (`rs` -> `rust`, `test.ts` -> `typescript-test`).
    finais: HashMap<String, String>,
    /// Tipo -> SVG.
    icones: HashMap<String, PathBuf>,
}

impl TemaDeIcones {
    /// O SVG de um arquivo pelo nome, como o Zed procura: o nome inteiro, depois o que vem depois de cada ponto, do
    /// mais comprido ao mais curto (`a.test.ts`: `test.ts`, `ts`), e por fim o tipo `default`.
    pub fn de_arquivo(&self, nome: &str) -> Option<&Path> {
        let nome = nome.rsplit(['/', '\\']).next().unwrap_or(nome);
        let tipo_de = |s: &str| {
            let menor = s.to_lowercase();
            [s, menor.as_str()].into_iter().find_map(|x| self.nomes.get(x).or_else(|| self.finais.get(x)).cloned())
        };
        let mut tipo = tipo_de(nome);
        let mut resto = nome;
        while tipo.is_none() {
            let Some((_, depois)) = resto.split_once('.') else { break };
            if !depois.is_empty() {
                tipo = tipo_de(depois);
            }
            resto = depois;
        }
        tipo.and_then(|t| self.icones.get(&t)).or_else(|| self.icones.get("default")).map(PathBuf::as_path)
    }

    /// O SVG de uma pasta (aberta ou fechada): a do nome, se o tema tiver, senão a padrão.
    pub fn de_pasta(&self, nome: &str, aberta: bool) -> Option<&Path> {
        let propria = self.pastas.get(nome).or_else(|| self.pastas.get(&nome.to_lowercase()));
        propria.and_then(|par| lado(par, aberta)).or_else(|| lado(&self.pasta, aberta))
    }
}

/// O desenho da pasta aberta (ou, sem ele, o da fechada) ou o da fechada.
fn lado(par: &(Option<PathBuf>, Option<PathBuf>), aberta: bool) -> Option<&Path> {
    if aberta { par.1.as_deref().or(par.0.as_deref()) } else { par.0.as_deref() }
}

/// Qual tema vale em cada aparência (`"mode"`: "system" segue o app, "light"/"dark" fixam um).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Modo {
    #[default]
    Sistema,
    Claro,
    Escuro,
}

/// O tema de ícones escolhido no Zed, já lido (nenhum: o "Zed (Default)" ou um que não está instalado).
#[derive(Debug, Default)]
pub struct Escolha {
    modo: Modo,
    claro: Option<Arc<TemaDeIcones>>,
    escuro: Option<Arc<TemaDeIcones>>,
}

impl Escolha {
    /// O tema para o app escuro ou claro.
    pub fn para(&self, escuro: bool) -> Option<&TemaDeIcones> {
        let escuro = match self.modo {
            Modo::Sistema => escuro,
            Modo::Claro => false,
            Modo::Escuro => true,
        };
        if escuro { self.escuro.as_deref() } else { self.claro.as_deref() }
    }

    #[cfg(test)]
    pub fn algum(&self) -> bool {
        self.claro.is_some() || self.escuro.is_some()
    }
}

/// A pasta das extensões instaladas do Zed: `$XDG_DATA_HOME/zed` (ou `~/.local/share/zed`); no macOS,
/// `~/Library/Application Support/Zed`; no Windows, `%LOCALAPPDATA%\Zed`.
pub fn pasta_das_extensoes() -> PathBuf {
    let casa = PathBuf::from(nucleo::caminhos::casa());
    let dados = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| casa.join("AppData").join("Local")).join("Zed")
    } else if cfg!(target_os = "macos") {
        casa.join("Library").join("Application Support").join("Zed")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| casa.join(".local").join("share")).join("zed")
    };
    dados.join("extensions").join("installed")
}

/// Lê a escolha do `settings.json` do Zed e procura os temas nas extensões instaladas.
pub fn ler(settings: &Map<String, Value>, extensoes: &Path) -> Escolha {
    let (modo, claro, escuro) = match settings.get("icon_theme") {
        Some(Value::String(n)) => (Modo::Sistema, n.clone(), n.clone()),
        Some(Value::Object(o)) => {
            let modo = match o.get("mode").and_then(Value::as_str) {
                Some("light") => Modo::Claro,
                Some("dark") => Modo::Escuro,
                _ => Modo::Sistema,
            };
            let nome = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            (modo, nome("light"), nome("dark"))
        }
        _ => return Escolha::default(),
    };
    let procurados: Vec<&str> = [claro.as_str(), escuro.as_str()].into_iter().filter(|n| !n.is_empty() && *n != PADRAO_DO_ZED).collect();
    let achados = if procurados.is_empty() { HashMap::new() } else { procurar(extensoes, &procurados) };
    let pegar = |n: &str| achados.get(n).cloned();
    Escolha { modo, claro: pegar(&claro), escuro: pegar(&escuro) }
}

/// Os temas com esses nomes nas extensões (o primeiro achado de cada nome).
fn procurar(extensoes: &Path, nomes: &[&str]) -> HashMap<String, Arc<TemaDeIcones>> {
    let mut achados = HashMap::new();
    let Ok(rd) = std::fs::read_dir(extensoes) else { return achados };
    let mut pastas: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    pastas.sort();
    for raiz in pastas {
        let Ok(arqs) = std::fs::read_dir(raiz.join("icon_themes")) else { continue };
        let mut jsons: Vec<PathBuf> = arqs.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json"))).collect();
        jsons.sort();
        for j in jsons {
            // um arquivo de tema de ícones é pequeno: um gigante não é lido
            if std::fs::metadata(&j).map(|m| m.len()).unwrap_or(u64::MAX) > 4 << 20 {
                continue;
            }
            let Some(v) = std::fs::read_to_string(&j).ok().and_then(|t| crate::tema::ler_jsonc(&t)) else { continue };
            for t in v.get("themes").and_then(Value::as_array).into_iter().flatten() {
                let Some(nome) = t.get("name").and_then(Value::as_str) else { continue };
                if nomes.contains(&nome) && !achados.contains_key(nome) {
                    achados.insert(nome.to_string(), Arc::new(montar(nome, t, &raiz)));
                }
            }
        }
    }
    achados
}

/// Um caminho do tema (`./icons/rust.svg`) dentro da pasta da extensão; fora dela (ou vazio), nada.
fn resolver(raiz: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel.trim());
    let ok = rel.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) && rel.components().any(|c| matches!(c, Component::Normal(_)));
    ok.then(|| raiz.join(rel))
}

fn montar(nome: &str, t: &Value, raiz: &Path) -> TemaDeIcones {
    let par = |v: Option<&Value>| -> (Option<PathBuf>, Option<PathBuf>) {
        let lado = |k: &str| v.and_then(|v| v.get(k)).and_then(Value::as_str).and_then(|r| resolver(raiz, r));
        (lado("collapsed"), lado("expanded"))
    };
    let mapa = |k: &str| -> HashMap<String, String> {
        t.get(k).and_then(Value::as_object).map(|m| m.iter().filter_map(|(a, b)| b.as_str().map(|b| (a.clone(), b.to_string()))).collect()).unwrap_or_default()
    };
    TemaDeIcones {
        nome: nome.to_string(),
        pasta: par(t.get("directory_icons")),
        pastas: t.get("named_directory_icons").and_then(Value::as_object).map(|m| m.iter().map(|(k, v)| (k.clone(), par(Some(v)))).collect()).unwrap_or_default(),
        nomes: mapa("file_stems"),
        finais: mapa("file_suffixes"),
        icones: t
            .get("file_icons")
            .and_then(Value::as_object)
            .map(|m| m.iter().filter_map(|(k, v)| v.get("path").and_then(Value::as_str).and_then(|r| resolver(raiz, r)).map(|p| (k.clone(), p))).collect())
            .unwrap_or_default(),
    }
}

/// Uma pasta de extensões falsa com um tema de ícones ("Meus Ícones Escuro" e "Meus Ícones Claro", da extensão
/// `meus-icones`), em `target/teste/icones-zed/<nome>`.
#[cfg(test)]
pub(crate) fn extensoes(nome_da_pasta: &str) -> PathBuf {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/icones-zed").join(nome_da_pasta);
    let _ = std::fs::remove_dir_all(&base);
    let ext = base.join("meus-icones");
    std::fs::create_dir_all(ext.join("icon_themes")).unwrap();
    let tema = serde_json::json!({
        "name": "Meus Ícones",
        "themes": [
            {
                "name": "Meus Ícones Escuro",
                "appearance": "dark",
                "directory_icons": { "collapsed": "./icons/pasta.svg", "expanded": "./icons/pasta-aberta.svg" },
                "named_directory_icons": { "src": { "collapsed": "./icons/src.svg", "expanded": "./icons/src-aberta.svg" }, ".git": { "collapsed": "./icons/git.svg" } },
                "file_stems": { "Makefile": "make", "eslint.config.js": "eslint" },
                "file_suffixes": { "rs": "rust", "ts": "typescript", "test.ts": "teste", "sh": "fora" },
                "file_icons": {
                    "rust": { "path": "./icons/rust.svg" },
                    "typescript": { "path": "icons/ts.svg" },
                    "teste": { "path": "./icons/teste.svg" },
                    "make": { "path": "./icons/make.svg" },
                    "eslint": { "path": "./icons/eslint.svg" },
                    "fora": { "path": "../../../segredo.svg" },
                    "default": { "path": "./icons/arquivo.svg" }
                }
            },
            { "name": "Meus Ícones Claro", "appearance": "light", "file_icons": { "default": { "path": "./icons/claro.svg" } } }
        ]
    });
    std::fs::write(ext.join("icon_themes/meus.json"), tema.to_string()).unwrap();
    base
}

#[cfg(test)]
mod testes {
    use super::*;

    fn settings(v: Value) -> Map<String, Value> {
        serde_json::json!({ "icon_theme": v }).as_object().unwrap().clone()
    }

    #[test]
    fn acha_o_tema_e_procura_como_o_zed() {
        let base = extensoes("procura");
        let raiz = base.join("meus-icones");
        let e = ler(&settings(Value::String("Meus Ícones Escuro".into())), &base);
        let t = e.para(true).expect("o tema escuro");
        assert_eq!(t.nome, "Meus Ícones Escuro");
        // a extensão, o final com mais de um ponto, o nome inteiro (também em minúsculas não precisa) e o default
        assert_eq!(t.de_arquivo("main.rs"), Some(raiz.join("icons/rust.svg").as_path()));
        assert_eq!(t.de_arquivo("crates/x/lib.rs"), Some(raiz.join("icons/rust.svg").as_path()));
        assert_eq!(t.de_arquivo("a.ts"), Some(raiz.join("icons/ts.svg").as_path()));
        assert_eq!(t.de_arquivo("a.test.ts"), Some(raiz.join("icons/teste.svg").as_path()));
        assert_eq!(t.de_arquivo("Makefile"), Some(raiz.join("icons/make.svg").as_path()));
        assert_eq!(t.de_arquivo("eslint.config.js"), Some(raiz.join("icons/eslint.svg").as_path()));
        assert_eq!(t.de_arquivo("notas.txt"), Some(raiz.join("icons/arquivo.svg").as_path()));
        assert_eq!(t.de_arquivo("SEM_PONTO"), Some(raiz.join("icons/arquivo.svg").as_path()));
        // um caminho que sairia da pasta da extensão não entra: cai no default
        assert_eq!(t.de_arquivo("x.sh"), Some(raiz.join("icons/arquivo.svg").as_path()));
        // pastas: a do nome, a padrão; a aberta sem desenho próprio usa a fechada
        assert_eq!(t.de_pasta("src", false), Some(raiz.join("icons/src.svg").as_path()));
        assert_eq!(t.de_pasta("src", true), Some(raiz.join("icons/src-aberta.svg").as_path()));
        assert_eq!(t.de_pasta(".git", true), Some(raiz.join("icons/git.svg").as_path()));
        assert_eq!(t.de_pasta("docs", false), Some(raiz.join("icons/pasta.svg").as_path()));
        assert_eq!(t.de_pasta("docs", true), Some(raiz.join("icons/pasta-aberta.svg").as_path()));
        // com um nome só, o mesmo tema nas duas aparências
        assert_eq!(e.para(false).map(|t| t.nome.as_str()), Some("Meus Ícones Escuro"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn modo_claro_escuro_e_padrao_do_zed() {
        let base = extensoes("modo");
        let par = |modo: &str| settings(serde_json::json!({ "mode": modo, "light": "Meus Ícones Claro", "dark": "Meus Ícones Escuro" }));
        let sistema = ler(&par("system"), &base);
        assert_eq!(sistema.para(true).map(|t| t.nome.as_str()), Some("Meus Ícones Escuro"));
        assert_eq!(sistema.para(false).map(|t| t.nome.as_str()), Some("Meus Ícones Claro"));
        // "dark" fixa o escuro mesmo com o app claro
        assert_eq!(ler(&par("dark"), &base).para(false).map(|t| t.nome.as_str()), Some("Meus Ícones Escuro"));
        assert_eq!(ler(&par("light"), &base).para(true).map(|t| t.nome.as_str()), Some("Meus Ícones Claro"));
        // o padrão do Zed, um tema que não está instalado e nenhuma escolha: nenhum tema (o app desenha os seus)
        assert!(!ler(&settings(Value::String(PADRAO_DO_ZED.into())), &base).algum());
        assert!(!ler(&settings(Value::String("Não Instalado".into())), &base).algum());
        assert!(!ler(&Map::new(), &base).algum());
        assert!(!ler(&settings(Value::String("Meus Ícones Escuro".into())), &base.join("nao-existe")).algum());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn caminho_fora_da_extensao_nao_entra() {
        let r = Path::new("/ext");
        assert_eq!(resolver(r, "./icons/a.svg"), Some(PathBuf::from("/ext/icons/a.svg")));
        assert_eq!(resolver(r, "icons/a.svg"), Some(PathBuf::from("/ext/icons/a.svg")));
        assert_eq!(resolver(r, "../a.svg"), None);
        assert_eq!(resolver(r, "icons/../../a.svg"), None);
        assert_eq!(resolver(r, "/etc/a.svg"), None);
        assert_eq!(resolver(r, ""), None);
        assert_eq!(resolver(r, "."), None);
    }
}
