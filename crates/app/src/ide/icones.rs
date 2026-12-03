//! Os ícones coloridos de arquivos e pastas (árvore, abas, busca, alterações), como o Material Icon Theme do VS Code.
//!
//! Os SVGs vêm de `assets/icones-arquivos` (subconjunto do Material Icon Theme, MIT; ver o LICENSE de lá) e vão
//! embutidos no binário. O `svg()` da GPUI pinta tudo de uma cor só, então cada ícone vira imagem (resvg) no tamanho
//! exato em pixels da tela, uma vez só por tamanho: o cache guarda a imagem e a árvore só reaproveita.

use gpui::{img, px, size, App, DevicePixels, Global, ImageCacheError, ImageSource, Img, RenderImage, Styled, SvgSize};
use std::collections::HashMap;
use std::sync::Arc;

macro_rules! embutidos {
    ($($nome:literal),* $(,)?) => {
        &[$(($nome, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icones-arquivos/", $nome, ".svg")) as &[u8])),*]
    };
}

/// Todos os SVGs embutidos, pelo nome do arquivo (sem ".svg"). `_light` é a variante do tema claro.
static SVGS: &[(&str, &[u8])] = embutidos![
    "3d", "assembly", "audio", "c", "certificate", "changelog", "claude", "cmake", "console", "contributing", "cpp",
    "csharp", "css", "dart", "database", "dll", "docker", "document", "editorconfig", "exe", "favicon", "file", "font",
    "git", "go-mod", "go", "gradle", "graphql", "h", "hpp", "html", "image", "java", "javascript", "json", "jupyter",
    "key", "kotlin", "less", "lib", "license", "lock", "log", "lua", "makefile", "markdown", "nix", "nodejs", "npm",
    "pdf", "php", "powerpoint", "powershell", "proto", "python", "react", "react_ts", "readme", "ruby", "rust", "sass",
    "settings", "svelte", "svg", "swift", "table", "terraform", "test-js", "test-jsx", "test-ts", "toml", "toml_light",
    "tsconfig", "tune", "typescript-def", "typescript", "video", "visualstudio", "vite", "vue", "webassembly", "word",
    "xml", "yaml", "zig", "zip",
    "folder", "folder-open", "folder-benchmark", "folder-benchmark-open", "folder-claude", "folder-claude-open",
    "folder-components", "folder-components-open", "folder-config", "folder-config-open", "folder-core",
    "folder-core-open", "folder-dist", "folder-dist-open", "folder-docs", "folder-docs-open", "folder-examples",
    "folder-examples-open", "folder-font", "folder-font-open", "folder-git", "folder-git-open", "folder-github",
    "folder-github-open", "folder-images", "folder-images-open", "folder-lib", "folder-lib-open", "folder-log",
    "folder-log-open", "folder-node", "folder-node-open", "folder-plugin", "folder-plugin-open", "folder-public",
    "folder-public-open", "folder-resource", "folder-resource-open", "folder-scripts", "folder-scripts-open",
    "folder-src", "folder-src-open", "folder-target", "folder-target-open", "folder-temp", "folder-temp-open",
    "folder-test", "folder-test-open", "folder-tools", "folder-tools-open", "folder-vscode", "folder-vscode-open",
];

/// Nomes inteiros (em minúsculas) que pesam mais que a extensão: `Cargo.toml` é Rust, não TOML.
const POR_NOME: &[(&str, &[&str])] = &[
    ("rust", &["cargo.toml", "rust-toolchain", "rust-toolchain.toml", "rustfmt.toml", ".rustfmt.toml", "clippy.toml", ".clippy.toml"]),
    ("lock", &["cargo.lock", "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lock", "bun.lockb", "poetry.lock", "uv.lock", "gemfile.lock", "composer.lock", "flake.lock"]),
    ("nodejs", &["package.json", ".nvmrc", ".node-version"]),
    ("npm", &[".npmrc", ".npmignore"]),
    ("tsconfig", &["tsconfig.json", "jsconfig.json"]),
    ("go-mod", &["go.mod", "go.sum", "go.work", "go.work.sum"]),
    ("docker", &["dockerfile", "containerfile", ".dockerignore", "docker-compose.yml", "docker-compose.yaml", "compose.yml", "compose.yaml"]),
    ("git", &[".gitignore", ".gitattributes", ".gitmodules", ".gitkeep", ".git-blame-ignore-revs", ".gitmessage", ".mailmap"]),
    ("makefile", &["makefile", "gnumakefile", "justfile", ".justfile"]),
    ("cmake", &["cmakelists.txt"]),
    ("claude", &["claude.md", "claude.local.md"]),
    ("editorconfig", &[".editorconfig"]),
    ("favicon", &["favicon.ico", "favicon.svg", "favicon.png"]),
    ("license", &["license", "licence", "copying", "unlicense"]),
    ("readme", &["readme"]),
    ("changelog", &["changelog", "changes", "history.md"]),
    ("contributing", &["contributing"]),
    ("tune", &[".env"]),
];

/// Começos de nome: `README.pt.md`, `LICENSE-MIT`, `.env.local`, `Dockerfile.dev`, `vite.config.ts`, `tsconfig.app.json`.
const POR_COMECO: &[(&str, &[&str])] = &[
    ("readme", &["readme."]),
    ("license", &["license.", "license-", "licence.", "licence-", "copying."]),
    ("changelog", &["changelog."]),
    ("contributing", &["contributing."]),
    ("tune", &[".env."]),
    ("docker", &["dockerfile.", "docker-compose."]),
    ("vite", &["vite.config."]),
    ("tsconfig", &["tsconfig."]),
];

/// Finais com mais de um ponto, antes da extensão simples: `a.test.ts` é teste, `x.d.ts` é declaração.
const POR_FINAL: &[(&str, &[&str])] = &[
    ("typescript-def", &[".d.ts", ".d.mts", ".d.cts"]),
    ("test-ts", &[".test.ts", ".spec.ts", ".test.mts", ".spec.mts", ".test.cts", ".spec.cts"]),
    ("test-jsx", &[".test.tsx", ".spec.tsx", ".test.jsx", ".spec.jsx"]),
    ("test-js", &[".test.js", ".spec.js", ".test.mjs", ".spec.mjs", ".test.cjs", ".spec.cjs"]),
    ("docker", &[".dockerfile"]),
];

/// A extensão (depois do último ponto, em minúsculas).
const POR_EXTENSAO: &[(&str, &[&str])] = &[
    ("rust", &["rs", "ron"]),
    ("toml", &["toml"]),
    ("typescript", &["ts", "mts", "cts"]),
    ("react_ts", &["tsx"]),
    ("react", &["jsx"]),
    ("javascript", &["js", "mjs", "cjs"]),
    ("python", &["py", "pyi", "pyw", "pyx"]),
    ("jupyter", &["ipynb"]),
    ("go", &["go"]),
    ("c", &["c"]),
    ("cpp", &["cpp", "cc", "cxx", "c++", "ino"]),
    ("h", &["h"]),
    ("hpp", &["hpp", "hh", "hxx", "h++", "inl"]),
    ("csharp", &["cs", "csx"]),
    ("visualstudio", &["csproj", "sln", "slnx", "vcxproj", "fsproj", "vbproj"]),
    ("java", &["java", "class", "jar"]),
    ("kotlin", &["kt", "kts"]),
    ("html", &["html", "htm", "xhtml"]),
    ("css", &["css"]),
    ("sass", &["scss", "sass"]),
    ("less", &["less"]),
    ("json", &["json", "jsonc", "json5", "jsonl", "ndjson"]),
    ("yaml", &["yaml", "yml"]),
    ("markdown", &["md", "markdown", "mdx", "mdc"]),
    ("console", &["sh", "bash", "zsh", "fish", "ksh", "bat", "cmd"]),
    ("powershell", &["ps1", "psm1", "psd1"]),
    ("database", &["sql", "sqlite", "sqlite3", "db", "db3"]),
    ("lock", &["lock"]),
    ("image", &["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "avif", "heic", "jxl", "psd"]),
    ("svg", &["svg"]),
    ("pdf", &["pdf"]),
    ("zip", &["zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "zst", "deb", "rpm", "apk", "dmg", "iso"]),
    ("font", &["ttf", "otf", "woff", "woff2", "eot"]),
    ("3d", &["stl", "obj", "3mf", "step", "stp", "iges", "igs", "fbx", "glb", "gltf", "ply", "blend", "dae", "3ds", "usdz"]),
    ("xml", &["xml", "xsd", "xsl", "xslt", "plist", "xaml", "rss"]),
    ("tune", &["env"]),
    ("settings", &["ini", "cfg", "conf", "config", "properties", "desktop", "service"]),
    ("log", &["log"]),
    ("exe", &["exe", "msi", "appimage"]),
    ("dll", &["dll", "so", "dylib"]),
    ("lib", &["a", "lib", "o", "rlib"]),
    ("video", &["mp4", "mov", "mkv", "webm", "avi", "m4v"]),
    ("audio", &["mp3", "wav", "ogg", "flac", "m4a", "aac", "opus"]),
    ("table", &["csv", "tsv", "xls", "xlsx", "ods"]),
    ("word", &["doc", "docx", "odt", "rtf"]),
    ("powerpoint", &["ppt", "pptx", "odp"]),
    ("key", &["pem", "key", "pub", "p12", "pfx", "asc", "gpg"]),
    ("certificate", &["crt", "cer", "cert"]),
    ("lua", &["lua"]),
    ("ruby", &["rb", "gemspec"]),
    ("php", &["php"]),
    ("swift", &["swift"]),
    ("dart", &["dart"]),
    ("vue", &["vue"]),
    ("svelte", &["svelte"]),
    ("zig", &["zig"]),
    ("nix", &["nix"]),
    ("document", &["txt", "text"]),
    ("webassembly", &["wasm", "wat"]),
    ("proto", &["proto"]),
    ("graphql", &["graphql", "gql"]),
    ("terraform", &["tf", "tfvars", "hcl"]),
    ("cmake", &["cmake"]),
    ("gradle", &["gradle"]),
    ("assembly", &["asm", "s"]),
    ("makefile", &["mk"]),
    ("git", &["patch", "diff"]),
];

/// Pastas com ícone próprio (fechada, aberta), pelo nome sem os pontos e sublinhados das pontas (`.git`, `__tests__`).
const PASTAS: &[((&str, &str), &[&str])] = &[
    (("folder-src", "folder-src-open"), &["src", "source", "sources", "code"]),
    (("folder-dist", "folder-dist-open"), &["dist", "build", "out", "output", "release"]),
    (("folder-git", "folder-git-open"), &["git", "githooks", "patches", "husky"]),
    (("folder-github", "folder-github-open"), &["github"]),
    (("folder-vscode", "folder-vscode-open"), &["vscode"]),
    (("folder-claude", "folder-claude-open"), &["claude"]),
    (("folder-node", "folder-node-open"), &["node_modules", "node"]),
    (("folder-target", "folder-target-open"), &["target"]),
    (("folder-test", "folder-test-open"), &["test", "tests", "testing", "spec", "specs", "e2e", "integration"]),
    (("folder-docs", "folder-docs-open"), &["doc", "docs", "documentation", "wiki"]),
    (("folder-resource", "folder-resource-open"), &["assets", "asset", "resources", "resource", "res", "static"]),
    (("folder-images", "folder-images-open"), &["images", "image", "img", "imgs", "icons", "icon", "screenshots", "pictures"]),
    (("folder-font", "folder-font-open"), &["fonts", "font"]),
    (("folder-scripts", "folder-scripts-open"), &["scripts", "script", "xtask"]),
    (("folder-config", "folder-config-open"), &["config", "configs", "conf", "cfg", "settings", "configuration"]),
    (("folder-lib", "folder-lib-open"), &["lib", "libs", "crates", "vendor", "vendors", "third_party", "third-party"]),
    (("folder-public", "folder-public-open"), &["public", "www", "wwwroot"]),
    (("folder-tools", "folder-tools-open"), &["tools", "tooling"]),
    (("folder-temp", "folder-temp-open"), &["tmp", "temp", "cache"]),
    (("folder-log", "folder-log-open"), &["log", "logs"]),
    (("folder-components", "folder-components-open"), &["components", "component", "widgets"]),
    (("folder-plugin", "folder-plugin-open"), &["plugins", "plugin", "extensions", "addons"]),
    (("folder-examples", "folder-examples-open"), &["examples", "example", "samples", "sample", "demo", "demos"]),
    (("folder-benchmark", "folder-benchmark-open"), &["bench", "benches", "benchmark", "benchmarks"]),
    (("folder-core", "folder-core-open"), &["core"]),
];

fn procurar(tabela: &'static [(&'static str, &[&str])], achou: impl Fn(&str) -> bool) -> Option<&'static str> {
    tabela.iter().find(|(_, xs)| xs.iter().any(|x| achou(x))).map(|(i, _)| *i)
}

/// O ícone de um arquivo pelo nome (só o nome, sem a pasta).
pub fn do_arquivo(nome: &str) -> &'static str {
    let n = nome.rsplit(['/', '\\']).next().unwrap_or(nome).to_lowercase();
    if let Some(i) = procurar(POR_NOME, |x| x == n) {
        return i;
    }
    if let Some(i) = procurar(POR_COMECO, |x| n.starts_with(x)) {
        return i;
    }
    if let Some(i) = procurar(POR_FINAL, |x| n.ends_with(x) && n.len() > x.len()) {
        return i;
    }
    // ".bashrc" não tem extensão: o ponto do começo só esconde o arquivo
    match n.rsplit_once('.') {
        Some((antes, ext)) if !antes.is_empty() => procurar(POR_EXTENSAO, |x| x == ext).unwrap_or("file"),
        _ => "file",
    }
}

/// O ícone de uma pasta (aberta ou fechada) pelo nome.
pub fn da_pasta(nome: &str, aberta: bool) -> &'static str {
    let n = nome.to_lowercase();
    let n = n.trim_start_matches('.').trim_matches('_');
    let (fechada, aberta_) = PASTAS.iter().find(|(_, xs)| xs.contains(&n)).map(|(i, _)| *i).unwrap_or(("folder", "folder-open"));
    if aberta { aberta_ } else { fechada }
}

/// O SVG do ícone; no tema claro, a variante `_light` se houver. Nome desconhecido cai no arquivo genérico.
fn svg_de(nome: &str, escuro: bool) -> &'static [u8] {
    let achar = |n: &str| SVGS.iter().find(|(x, _)| *x == n).map(|(_, b)| *b);
    (if escuro { None } else { achar(&format!("{nome}_light")) }).or_else(|| achar(nome)).or_else(|| achar("file")).unwrap_or_default()
}

type Imagem = Result<Arc<RenderImage>, ImageCacheError>;

/// As imagens já desenhadas: (ícone, tema escuro, lado em pixels da tela).
#[derive(Default)]
struct Cache(HashMap<(&'static str, bool, i32), Imagem>);
impl Global for Cache {}

fn rasterizado(nome: &'static str, escuro: bool, lado: f32, escala: f32, cx: &mut App) -> Imagem {
    let px_tela = (lado * escala).round().max(1.) as i32;
    let chave = (nome, escuro, px_tela);
    if let Some(i) = cx.try_global::<Cache>().and_then(|c| c.0.get(&chave)) {
        return i.clone();
    }
    let r = cx.svg_renderer();
    let i = r
        .parse_svg(svg_de(nome, escuro))
        .and_then(|s| r.render_parsed(&s, SvgSize::ExactSize(size(DevicePixels(px_tela), DevicePixels(px_tela)))))
        .map_err(ImageCacheError::from);
    cx.default_global::<Cache>().0.insert(chave, i.clone());
    i
}

/// O elemento do ícone, colorido, num quadrado de `lado` px.
pub fn icone(nome: &'static str, lado: f32, escuro: bool) -> Img {
    img(ImageSource::Custom(Arc::new(move |window, cx| Some(rasterizado(nome, escuro, lado, window.scale_factor(), cx))))).flex_none().size(px(lado))
}

/// Atalho: o ícone colorido de um arquivo pelo nome.
pub fn de_arquivo(nome: &str, lado: f32, escuro: bool) -> Img {
    icone(do_arquivo(nome), lado, escuro)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn por_extensao() {
        assert_eq!(do_arquivo("main.rs"), "rust");
        assert_eq!(do_arquivo("MAIN.RS"), "rust");
        assert_eq!(do_arquivo("App.TSX"), "react_ts");
        assert_eq!(do_arquivo("index.js"), "javascript");
        assert_eq!(do_arquivo("x.mjs"), "javascript");
        assert_eq!(do_arquivo("a.py"), "python");
        assert_eq!(do_arquivo("foto.JPEG"), "image");
        assert_eq!(do_arquivo("peca.3mf"), "3d");
        assert_eq!(do_arquivo("peca.STEP"), "3d");
        assert_eq!(do_arquivo("logo.svg"), "svg");
        assert_eq!(do_arquivo("dados.tar.gz"), "zip");
        assert_eq!(do_arquivo("run.ps1"), "powershell");
        assert_eq!(do_arquivo("x.h"), "h");
        assert_eq!(do_arquivo("x.hpp"), "hpp");
        assert_eq!(do_arquivo("notas.txt"), "document");
    }

    #[test]
    fn varios_pontos() {
        assert_eq!(do_arquivo("a.test.ts"), "test-ts");
        assert_eq!(do_arquivo("a.spec.tsx"), "test-jsx");
        assert_eq!(do_arquivo("b.test.js"), "test-js");
        assert_eq!(do_arquivo("tipos.d.ts"), "typescript-def");
        assert_eq!(do_arquivo("componente.module.css"), "css");
        assert_eq!(do_arquivo("vite.config.ts"), "vite");
        assert_eq!(do_arquivo("tsconfig.app.json"), "tsconfig");
        // o final sozinho não é nome de teste
        assert_eq!(do_arquivo(".d.ts"), "typescript");
    }

    #[test]
    fn sem_extensao_e_nomes_especiais() {
        assert_eq!(do_arquivo("Cargo.toml"), "rust");
        assert_eq!(do_arquivo("pyproject.toml"), "toml");
        assert_eq!(do_arquivo("Cargo.lock"), "lock");
        assert_eq!(do_arquivo("package.json"), "nodejs");
        assert_eq!(do_arquivo("Dockerfile"), "docker");
        assert_eq!(do_arquivo("Dockerfile.dev"), "docker");
        assert_eq!(do_arquivo(".gitignore"), "git");
        assert_eq!(do_arquivo("README.md"), "readme");
        assert_eq!(do_arquivo("readme"), "readme");
        assert_eq!(do_arquivo("LICENSE"), "license");
        assert_eq!(do_arquivo("LICENSE-MIT"), "license");
        assert_eq!(do_arquivo("Makefile"), "makefile");
        assert_eq!(do_arquivo("CLAUDE.md"), "claude");
        assert_eq!(do_arquivo(".env"), "tune");
        assert_eq!(do_arquivo(".env.local"), "tune");
        assert_eq!(do_arquivo("go.mod"), "go-mod");
        assert_eq!(do_arquivo("sem_extensao"), "file");
        assert_eq!(do_arquivo(".bashrc"), "file");
        assert_eq!(do_arquivo("arquivo."), "file");
        assert_eq!(do_arquivo("x.desconhecida"), "file");
        assert_eq!(do_arquivo("crates/app/src/main.rs"), "rust");
    }

    #[test]
    fn pastas() {
        assert_eq!(da_pasta("src", false), "folder-src");
        assert_eq!(da_pasta("src", true), "folder-src-open");
        assert_eq!(da_pasta(".git", false), "folder-git");
        assert_eq!(da_pasta(".github", true), "folder-github-open");
        assert_eq!(da_pasta("node_modules", false), "folder-node");
        assert_eq!(da_pasta("__tests__", false), "folder-test");
        assert_eq!(da_pasta("Docs", false), "folder-docs");
        assert_eq!(da_pasta("qualquer", false), "folder");
        assert_eq!(da_pasta("qualquer", true), "folder-open");
    }

    /// Todo ícone citado nas tabelas existe embutido, e todo SVG da pasta está na tabela.
    #[test]
    fn tabelas_e_pasta_batem() {
        let tem = |n: &str| SVGS.iter().any(|(x, _)| *x == n);
        for t in [POR_NOME, POR_COMECO, POR_FINAL, POR_EXTENSAO] {
            for (i, _) in t {
                assert!(tem(i), "falta o SVG de {i}");
            }
        }
        for ((f, a), _) in PASTAS {
            assert!(tem(f) && tem(a), "falta o SVG de {f}");
        }
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icones-arquivos");
        for e in std::fs::read_dir(pasta).unwrap() {
            let nome = e.unwrap().file_name().to_string_lossy().to_string();
            if let Some(n) = nome.strip_suffix(".svg") {
                assert!(tem(n), "{nome} não está na tabela");
            }
        }
    }

    /// Todos os SVGs abrem e viram imagem (o mesmo caminho da GPUI na tela).
    #[test]
    fn todos_desenham() {
        let r = gpui::SvgRenderer::new(Arc::new(()));
        for (n, b) in SVGS {
            let s = r.parse_svg(b).unwrap_or_else(|e| panic!("{n}: {e}"));
            r.render_parsed(&s, SvgSize::ExactSize(size(DevicePixels(16), DevicePixels(16)))).unwrap_or_else(|e| panic!("{n}: {e}"));
        }
        assert_eq!(svg_de("toml", false), svg_de("toml_light", true));
        assert_eq!(svg_de("nao-existe", true), svg_de("file", true));
    }
}
