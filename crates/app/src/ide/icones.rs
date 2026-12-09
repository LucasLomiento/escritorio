//! Os ícones de arquivos e pastas (árvore, abas, busca, alterações), em dois estilos (Configurações > Aparência >
//! "Ícones dos arquivos"): Zed (o padrão: o tema de ícones escolhido no Zed, se for de uma extensão instalada; senão,
//! um ícone do Lucide de uma cor só por família, na cor do tema) e VS Code (os coloridos do Material Icon Theme). As
//! tabelas daqui decidem o tipo de cada arquivo nos dois.
//!
//! Os SVGs vêm de `assets/icones-arquivos` (subconjunto do Material Icon Theme, MIT; ver o LICENSE de lá) e vão
//! embutidos no binário. O `svg()` da GPUI pinta tudo de uma cor só, então cada ícone vira imagem (resvg) no tamanho
//! exato em pixels da tela, uma vez só por tamanho: o cache guarda a imagem e a árvore só reaproveita.

use gpui::{img, px, size, App, DevicePixels, Global, Hsla, ImageCacheError, ImageSource, Img, RenderImage, Styled, SvgSize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub mod zed;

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

// ---------------------------------------------------------------- o estilo Zed

/// O ícone de uma cor só (do Lucide, que vem com o gpui-kit) de cada tipo das tabelas: um por família, como os do
/// Zed, pintado na cor do tema. O Claude é o desenho dele, também de uma cor (ver [`Origem::ClaudeDeUmaCor`]).
fn de_uma_cor(tipo: &str) -> &'static str {
    match tipo {
        "folder-open" => "folder-open",
        t if t.starts_with("folder") => {
            if t.ends_with("-open") {
                "folder-open"
            } else {
                "folder"
            }
        }
        "json" | "tsconfig" => "file-braces",
        "toml" | "toml_light" | "yaml" | "settings" | "editorconfig" | "gradle" | "makefile" | "cmake" => "file-cog",
        "tune" => "file-sliders",
        "markdown" | "readme" => "book-open",
        "document" | "pdf" | "word" => "file-text",
        "changelog" | "log" => "file-clock",
        "contributing" => "users",
        "license" => "scale",
        "console" | "powershell" => "file-terminal",
        "docker" => "container",
        "git" => "git-branch",
        "nodejs" | "npm" | "go-mod" => "package",
        "lock" => "file-lock",
        "key" => "file-key",
        "certificate" => "file-badge",
        "database" => "database",
        "image" | "svg" | "favicon" => "file-image",
        "video" => "file-video-camera",
        "audio" => "file-music",
        "zip" => "file-archive",
        "font" => "file-type",
        "3d" => "file-axis-3d",
        "table" => "file-spreadsheet",
        "powerpoint" => "presentation",
        "exe" | "dll" | "lib" => "binary",
        "test-ts" | "test-js" | "test-jsx" => "test-tube-diagonal",
        "jupyter" => "notebook-text",
        "file" => "file",
        // as linguagens e o resto do código
        _ => "file-code",
    }
}

/// O tema de ícones do Zed já lido (ver [`zed`]); trocado junto com o tema de cores.
#[derive(Default)]
pub struct IconesDoZed(pub zed::Escolha);
impl Global for IconesDoZed {}

/// Lê de novo o tema de ícones escolhido no Zed (o `settings.json` da pasta dada) e esquece as imagens desenhadas.
pub fn carregar_do_zed(pasta_zed: &std::path::Path, cx: &mut App) {
    let settings = std::fs::read_to_string(pasta_zed.join("settings.json")).ok().and_then(|t| crate::tema::ler_jsonc(&t)).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let escolha = zed::ler(&settings, &zed::pasta_das_extensoes());
    if let Some(t) = escolha.para(true).or(escolha.para(false)) {
        log::info!("ícones: o tema do Zed {:?}", t.nome);
    }
    cx.set_global(IconesDoZed(escolha));
    cx.set_global(Cache::default());
}

/// O que se pede: um arquivo ou uma pasta pelo nome, ou um tipo das tabelas (`console`, `claude`, para as abas).
#[derive(Clone, Debug)]
enum Alvo {
    Arquivo(String),
    Pasta(String, bool),
    Tipo(&'static str),
}

/// De onde vem o desenho.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Origem {
    /// Os coloridos do Material Icon Theme (o estilo VS Code), embutidos.
    Material(&'static str),
    /// Um do Lucide, na cor do tema.
    Lucide(&'static str),
    /// O logo do Claude (o do Material) com a cor do tema no lugar da dele.
    ClaudeDeUmaCor,
    /// Um SVG do tema de ícones do Zed (com o `currentColor`, se tiver, na cor do tema).
    DoZed(PathBuf),
}

/// O estilo VS Code (os coloridos) está escolhido nas Configurações?
fn coloridos(cx: &App) -> bool {
    cx.try_global::<crate::preferencias::Preferencias>().is_some_and(|p| p.icones_do_vscode())
}

fn origem(alvo: &Alvo, escuro: bool, cx: &App) -> Origem {
    let tipo = match alvo {
        Alvo::Arquivo(n) => do_arquivo(n),
        Alvo::Pasta(n, aberta) => da_pasta(n, *aberta),
        Alvo::Tipo(t) => t,
    };
    if coloridos(cx) {
        return Origem::Material(tipo);
    }
    let do_zed = cx.try_global::<IconesDoZed>().and_then(|z| z.0.para(escuro)).and_then(|t| match alvo {
        Alvo::Arquivo(n) => t.de_arquivo(n),
        Alvo::Pasta(n, aberta) => t.de_pasta(n, *aberta),
        Alvo::Tipo(_) => None,
    });
    match (do_zed, alvo) {
        (Some(p), _) => Origem::DoZed(p.to_path_buf()),
        (None, Alvo::Tipo("claude")) => Origem::ClaudeDeUmaCor,
        (None, Alvo::Tipo("console")) => Origem::Lucide("square-terminal"),
        (None, _) if tipo == "claude" => Origem::ClaudeDeUmaCor,
        (None, _) => Origem::Lucide(de_uma_cor(tipo)),
    }
}

/// Um SVG de fora (do tema do Zed): só `.svg` e de tamanho razoável.
fn ler_svg(p: &std::path::Path) -> Option<Vec<u8>> {
    let svg = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    (svg && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= 1 << 20)).then(|| std::fs::read(p).ok()).flatten()
}

/// A cor em `#rrggbb` e a opacidade dela.
fn hex_e_alfa(cor: Hsla) -> (String, f32) {
    let c = gpui::Rgba::from(cor);
    let b = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
    (format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b)), c.a.clamp(0., 1.))
}

/// Pinta o SVG com a cor: o `currentColor` (e, com `todas`, cada `fill`/`stroke` de cor fixa) vira a cor, e a
/// transparência dela vai no `opacity` da raiz.
fn pintar(svg: &[u8], cor: Hsla, todas: bool) -> Vec<u8> {
    let (hex, alfa) = hex_e_alfa(cor);
    let mut s = String::from_utf8_lossy(svg).replace("currentColor", &hex);
    if todas {
        for attr in ["fill=\"#", "stroke=\"#"] {
            let mut out = String::with_capacity(s.len());
            let mut resto = s.as_str();
            while let Some(i) = resto.find(attr) {
                let depois = &resto[i + attr.len()..];
                let Some(f) = depois.find('"') else { break };
                out.push_str(&resto[..i]);
                out.push_str(&attr[..attr.len() - 1]);
                out.push_str(&hex);
                out.push('"');
                resto = &depois[f + 1..];
            }
            out.push_str(resto);
            s = out;
        }
    }
    if alfa < 0.999
        && let Some(i) = s.find("<svg")
    {
        s.insert_str(i + 4, &format!(" opacity=\"{alfa:.3}\""));
    }
    s.into_bytes()
}

/// A cor dos ícones de uma cor só: a do texto apagado do tema (como os ícones de arquivo do Zed).
fn cor_do_tema(cx: &App) -> Hsla {
    cx.try_global::<crate::tema::Tema>().map(|t| t.apagado).unwrap_or_else(|| gpui::hsla(0., 0., 0.6, 1.))
}

/// A cor como um número (RGBA, 8 bits cada), para a chave do cache.
fn chave_da_cor(cor: Hsla) -> u32 {
    let c = gpui::Rgba::from(cor);
    let b = |x: f32| (x.clamp(0., 1.) * 255.).round() as u32;
    (b(c.r) << 24) | (b(c.g) << 16) | (b(c.b) << 8) | b(c.a)
}

type Imagem = Result<Arc<RenderImage>, ImageCacheError>;

/// As imagens já desenhadas: (de onde, tema escuro, cor, lado em pixels da tela).
#[derive(Default)]
struct Cache(HashMap<(Origem, bool, u32, i32), Imagem>);
impl Global for Cache {}

fn rasterizado(alvo: &Alvo, escuro: bool, lado: f32, escala: f32, cx: &mut App) -> Imagem {
    let px_tela = (lado * escala).round().max(1.) as i32;
    let o = origem(alvo, escuro, cx);
    let cor = cor_do_tema(cx);
    let chave = (o.clone(), escuro, chave_da_cor(cor), px_tela);
    if let Some(i) = cx.try_global::<Cache>().and_then(|c| c.0.get(&chave)) {
        return i.clone();
    }
    let bytes: Option<Vec<u8>> = match &o {
        Origem::Material(n) => Some(svg_de(n, escuro).to_vec()),
        Origem::ClaudeDeUmaCor => Some(pintar(svg_de("claude", escuro), cor, true)),
        Origem::Lucide(n) => cx.asset_source().load(&format!("icons/{n}.svg")).ok().flatten().map(|b| pintar(&b, cor, false)),
        Origem::DoZed(p) => ler_svg(p).map(|b| pintar(&b, cor, false)),
    };
    // sem o desenho (o pacote de ícones fora do app, um arquivo do tema que sumiu): o colorido do mesmo tipo
    let bytes = bytes.unwrap_or_else(|| {
        let tipo = match alvo {
            Alvo::Arquivo(n) => do_arquivo(n),
            Alvo::Pasta(n, aberta) => da_pasta(n, *aberta),
            Alvo::Tipo(t) => t,
        };
        svg_de(tipo, escuro).to_vec()
    });
    let r = cx.svg_renderer();
    let i = r
        .parse_svg(&bytes)
        .and_then(|s| r.render_parsed(&s, SvgSize::ExactSize(size(DevicePixels(px_tela), DevicePixels(px_tela)))))
        .map_err(ImageCacheError::from);
    cx.default_global::<Cache>().0.insert(chave, i.clone());
    i
}

fn elemento(alvo: Alvo, lado: f32, escuro: bool) -> Img {
    img(ImageSource::Custom(Arc::new(move |window, cx| Some(rasterizado(&alvo, escuro, lado, window.scale_factor(), cx))))).flex_none().size(px(lado))
}

/// O ícone de um tipo das tabelas (`console`, `claude`) num quadrado de `lado` px, no estilo escolhido.
pub fn icone(tipo: &'static str, lado: f32, escuro: bool) -> Img {
    elemento(Alvo::Tipo(tipo), lado, escuro)
}

/// O ícone de um arquivo pelo nome, no estilo escolhido (Zed: o tema de ícones dele ou os de uma cor só; VS Code: os
/// coloridos).
pub fn de_arquivo(nome: &str, lado: f32, escuro: bool) -> Img {
    elemento(Alvo::Arquivo(nome.to_string()), lado, escuro)
}

/// O ícone de uma pasta (aberta ou fechada) pelo nome, no estilo escolhido.
pub fn de_pasta(nome: &str, aberta: bool, lado: f32, escuro: bool) -> Img {
    elemento(Alvo::Pasta(nome.to_string(), aberta), lado, escuro)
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

    /// Todo tipo das tabelas tem um ícone de uma cor no pacote do gpui-kit (o que o app embute).
    #[test]
    fn os_de_uma_cor_existem() {
        use gpui::AssetSource;
        let mut nomes: Vec<&str> = SVGS.iter().map(|(n, _)| *n).map(de_uma_cor).collect();
        nomes.push("square-terminal");
        for n in nomes {
            let b = gpui_kit::assets::AllAssets.load(&format!("icons/{n}.svg")).unwrap();
            assert!(b.is_some_and(|b| !b.is_empty()), "falta o icons/{n}.svg");
        }
        assert_eq!(de_uma_cor("rust"), "file-code");
        assert_eq!(de_uma_cor("folder-src"), "folder");
        assert_eq!(de_uma_cor("folder-src-open"), "folder-open");
        assert_eq!(de_uma_cor("markdown"), "book-open");
    }

    /// A imagem de um SVG pintado: (o maior alfa, a soma de cada canal onde há tinta).
    fn tinta(svg: &[u8]) -> (u8, [u64; 3]) {
        let r = gpui::SvgRenderer::new(Arc::new(()));
        let s = r.parse_svg(svg).unwrap();
        let i = r.render_parsed(&s, SvgSize::ExactSize(size(DevicePixels(32), DevicePixels(32)))).unwrap();
        let mut alfa = 0u8;
        let mut soma = [0u64; 3];
        for px in i.as_bytes(0).unwrap().as_chunks::<4>().0 {
            alfa = alfa.max(px[3]);
            if px[3] > 0 {
                for k in 0..3 {
                    soma[k] += u64::from(px[k]);
                }
            }
        }
        (alfa, soma)
    }

    #[test]
    fn pintar_troca_a_cor() {
        use gpui::AssetSource;
        // um ícone de verdade do pacote (traço em `currentColor`)
        let svg = gpui_kit::assets::AllAssets.load("icons/file-code.svg").unwrap().unwrap().to_vec();
        let vermelho = gpui::hsla(0., 1., 0.5, 1.);
        let azul = gpui::hsla(240. / 360., 1., 0.5, 1.);
        let p = pintar(&svg, vermelho, false);
        let texto = String::from_utf8(p.clone()).unwrap();
        assert!(!texto.contains("currentColor") && texto.contains("#ff0000"));
        // a mesma forma, em cores diferentes: só o canal da cor tem tinta (a imagem da GPUI é BGRA)
        let (a1, v) = tinta(&p);
        let (a2, z) = tinta(&pintar(&svg, azul, false));
        assert_eq!((a1, a2), (255, 255));
        assert!(v[2] > 0 && v[0] == 0 && v[1] == 0, "vermelho: {v:?}");
        assert!(z[0] > 0 && z[1] == 0 && z[2] == 0, "azul: {z:?}");
        // a transparência da cor vai no opacity da raiz
        let (a3, _) = tinta(&pintar(&svg, gpui::hsla(0., 1., 0.5, 0.5), false));
        assert!((120..=136).contains(&a3), "alfa {a3}");
        // `todas`: as cores fixas também (o logo do Claude, laranja no Material)
        let claude = String::from_utf8(pintar(svg_de("claude", true), azul, true)).unwrap();
        assert!(claude.contains("#0000ff") && !claude.contains("#ff7043"));
    }

    /// De onde vem o desenho: o padrão é o estilo Zed (os de uma cor, ou os do tema de ícones do Zed, se houver), e o
    /// VS Code, os coloridos.
    #[test]
    fn origem_segue_a_escolha_e_o_tema_do_zed() {
        let cx = gpui::TestAppContext::single();
        let base = zed::extensoes("origem");
        let raiz = base.join("meus-icones");
        cx.update(|cx| {
            cx.set_global(crate::preferencias::Preferencias::default());
            let arq = |n: &str| Alvo::Arquivo(n.into());
            // sem tema de ícones no Zed: os de uma cor
            assert_eq!(origem(&arq("main.rs"), true, cx), Origem::Lucide("file-code"));
            assert_eq!(origem(&Alvo::Pasta("src".into(), true), true, cx), Origem::Lucide("folder-open"));
            assert_eq!(origem(&arq("CLAUDE.md"), true, cx), Origem::ClaudeDeUmaCor);
            assert_eq!(origem(&Alvo::Tipo("claude"), true, cx), Origem::ClaudeDeUmaCor);
            assert_eq!(origem(&Alvo::Tipo("console"), true, cx), Origem::Lucide("square-terminal"));
            // com o tema de uma extensão escolhido no Zed: os dele (as abas continuam com os de uma cor)
            let settings = serde_json::json!({ "icon_theme": "Meus Ícones Escuro" }).as_object().unwrap().clone();
            cx.set_global(IconesDoZed(zed::ler(&settings, &base)));
            assert_eq!(origem(&arq("main.rs"), true, cx), Origem::DoZed(raiz.join("icons/rust.svg")));
            assert_eq!(origem(&Alvo::Pasta("src".into(), false), true, cx), Origem::DoZed(raiz.join("icons/src.svg")));
            assert_eq!(origem(&Alvo::Tipo("console"), true, cx), Origem::Lucide("square-terminal"));
            // VS Code: os coloridos, com ou sem o tema do Zed
            cx.set_global(crate::preferencias::Preferencias { icones_arquivos: "vscode".into(), ..Default::default() });
            assert_eq!(origem(&arq("main.rs"), true, cx), Origem::Material("rust"));
            assert_eq!(origem(&Alvo::Pasta("src".into(), true), true, cx), Origem::Material("folder-src-open"));
        });
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn svg_de_fora_so_svg_e_pequeno() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/icones-svg-de-fora");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("a.svg"), "<svg/>").unwrap();
        std::fs::write(base.join("a.txt"), "<svg/>").unwrap();
        std::fs::write(base.join("grande.svg"), vec![b' '; (1 << 20) + 1]).unwrap();
        assert_eq!(ler_svg(&base.join("a.svg")).as_deref(), Some(&b"<svg/>"[..]));
        assert_eq!(ler_svg(&base.join("a.txt")), None);
        assert_eq!(ler_svg(&base.join("grande.svg")), None);
        assert_eq!(ler_svg(&base.join("nao-existe.svg")), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}
