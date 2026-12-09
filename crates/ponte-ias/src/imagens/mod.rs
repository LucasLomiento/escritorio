//! As ferramentas de imagem locais do servidor: `pixelizar_imagem` (deixa uma imagem em pixel art limpo: a grade, a cor
//! dominante de cada célula, a paleta e o fundo transparente) e `comparar_imagens` (os pixels e as regiões que mudam
//! entre duas imagens, com a imagem da diferença). Sem IA nenhuma e sem rede: rodam aqui, não contam no limite do dia,
//! e cada chamada fica no `registro.jsonl`. Leem PNG, JPEG, WebP, BMP e GIF (o primeiro quadro), até [`MAX_PIXELS`];
//! gravam só PNG, só dentro da pasta da sessão ou da pasta temporária do servidor (`<dados>/tmp`), e nunca por cima
//! da entrada nem (sem `overwrite`) de um arquivo que já existe.

pub mod comparar;
pub mod paleta;
pub mod pixel;

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine;
use image::{ImageEncoder, ImageReader, RgbaImage};
use serde_json::{Value, json};

use crate::registro::{self, EntradaLocal};

pub const PIXELIZAR: &str = "pixelizar_imagem";
pub const COMPARAR: &str = "comparar_imagens";
pub const FERRAMENTAS: [&str; 2] = [PIXELIZAR, COMPARAR];

/// O maior tamanho de imagem aceito (50 megapixels), na entrada e na prévia.
pub const MAX_PIXELS: u64 = 50_000_000;

/// A maior imagem (o PNG) que volta ao Claude junto com o texto.
pub const MAX_IMAGEM_JUNTO: usize = 1_000_000;

/// O maior lado do resultado do `pixelizar_imagem` (é pixel art).
pub const MAX_LADO: u32 = 4096;

/// A tolerância padrão do fundo (por canal, 0 a 255).
pub const TOLERANCIA_FUNDO: u8 = 24;

/// A tolerância padrão da comparação (por canal).
pub const TOLERANCIA_COMPARAR: u8 = 8;

/// Os arquivos da comparação sem `output` ficam na pasta temporária por um dia.
const VIDA_TEMPORARIOS: Duration = Duration::from_secs(24 * 3600);

const DESCRICAO_PIXELIZAR: &str = "Turn an image into clean pixel art, locally (no AI, nothing leaves this computer, no daily limit). Use it after generating or receiving an image meant to be a sprite or tile (AI drafts never respect a pixel grid or a palette), or to recover the real pixels of an upscaled pixel-art image. It snaps the image to a grid (auto-detected for upscaled pixel art, or the given width/height or cell size), takes the dominant colour of each cell (crisp edges, no blending), optionally maps every pixel to a palette or reduces it to N colours, and can make the background transparent. Returns the size, the palette used and a preview image: look at it and call again with other options (size, palette, background) if needed.";

const DESCRICAO_COMPARAR: &str = "Compare two images locally (no AI, nothing leaves this computer, no daily limit), for example before/after screenshots in a visual regression check. Returns whether they are identical, the share of changed pixels, the changed regions as boxes (x, y, width, height) and a diff image (b dimmed, changed pixels in magenta, regions outlined in cyan). Compare locally first, then interpret the regions yourself (look at the diff image, or at those areas of the screenshots).";

/// As definições das duas ferramentas (em inglês: são para o Claude).
pub fn definicoes() -> Vec<Value> {
    let saida = "Where to save the PNG result (must end in .png), absolute or relative to the project folder. Only inside the project folder or Bullpen's temp folder; never over the input.";
    let sobrescrever = json!({"type": "boolean", "description": "Replace the output file if it already exists (default false)."});
    vec![
        json!({
            "name": PIXELIZAR,
            "title": "Pixelate image (local)",
            "description": DESCRICAO_PIXELIZAR,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": {"type": "string", "description": "The image to convert (PNG, JPEG, WebP, BMP, or the first frame of a GIF), absolute or relative to the project folder."},
                    "output": {"type": "string", "description": saida},
                    "width": {"type": "integer", "minimum": 1, "maximum": MAX_LADO, "description": "Target width in pixels. With only width or only height, the other follows the aspect ratio."},
                    "height": {"type": "integer", "minimum": 1, "maximum": MAX_LADO, "description": "Target height in pixels."},
                    "cell": {"type": "integer", "minimum": 2, "maximum": 1024, "description": "Size of one art pixel (a cell) in the input, in input pixels, for an upscaled pixel-art image. Omit width, height and cell to auto-detect the grid."},
                    "palette": {
                        "anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}],
                        "description": "Map every pixel to the nearest colour of this palette: a palette file (.gpl GIMP palette, .hex with one colour per line, or an image whose distinct colours form the palette), or a list of \"#rrggbb\" colours."
                    },
                    "colors": {"type": "integer", "minimum": 2, "maximum": 256, "description": "Instead of palette: reduce to this many colours (median cut plus k-means, deterministic)."},
                    "background": {"type": "string", "description": "\"none\" (default) keeps the background; \"auto\" makes the area connected to the four corners transparent (flood fill within tolerance); \"#rrggbb\" makes that colour transparent everywhere."},
                    "tolerance": {"type": "integer", "minimum": 0, "maximum": 255, "description": "Background tolerance per channel, 0-255 (default 24)."},
                    "preview_scale": {"type": "integer", "minimum": 1, "maximum": 64, "description": "Also save <output>-preview.png enlarged this many times (nearest neighbour), for a human to look at."},
                    "overwrite": sobrescrever
                },
                "required": ["input", "output"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": COMPARAR,
            "title": "Compare images (local)",
            "description": DESCRICAO_COMPARAR,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "a": {"type": "string", "description": "The first image (for example the screenshot before), absolute or relative to the project folder."},
                    "b": {"type": "string", "description": "The second image (for example the screenshot after)."},
                    "tolerance": {"type": "integer", "minimum": 0, "maximum": 255, "description": "A pixel counts as changed when some channel differs by more than this, 0-255 (default 8)."},
                    "output": {"type": "string", "description": "Where to save the diff image (.png). Default: a file in Bullpen's temp folder."},
                    "overwrite": sobrescrever
                },
                "required": ["a", "b"],
                "additionalProperties": false
            }
        }),
    ]
}

/// Atende uma chamada, anota no registro e devolve o resultado da ferramenta. `pasta` é a pasta da sessão; `dados`,
/// a pasta de dados das outras IAs (o registro e a pasta temporária).
pub fn atender(nome: &str, args: &Value, pasta: &Path, dados: &Path) -> Value {
    let em = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
    let inicio = Instant::now();
    let ctx = Contexto { pasta: pasta.to_path_buf(), temp: dados.join("tmp"), max_pixels: MAX_PIXELS };
    let r = chamar(nome, args, &ctx);
    let e = EntradaLocal {
        em,
        ferramenta: nome.to_string(),
        pasta: pasta.display().to_string(),
        caminhos: caminhos(args),
        ms: inicio.elapsed().as_millis() as u64,
        erro: r.as_ref().err().cloned(),
    };
    if let Err(e) = registro::anotar_local(dados, &e) {
        eprintln!("escritorio-ias: não consegui anotar no registro: {e}");
    }
    match r {
        Ok(s) => s.valor(),
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

/// Uma das duas ferramentas.
pub fn chamar(nome: &str, args: &Value, ctx: &Contexto) -> Result<Saida, String> {
    match nome {
        PIXELIZAR => pixelizar(args, ctx),
        COMPARAR => comparar_imagens(args, ctx),
        _ => Err(trf!("ferramenta desconhecida: {nome}", nome)),
    }
}

/// Os caminhos dos argumentos, para o registro.
fn caminhos(args: &Value) -> Vec<String> {
    ["input", "a", "b", "palette", "output"].iter().filter_map(|k| texto(args, k).map(String::from)).collect()
}

/// Onde a ferramenta roda.
pub struct Contexto {
    /// A pasta da sessão: os caminhos relativos partem dela, e a saída pode ir para dentro dela.
    pub pasta: PathBuf,
    /// A pasta temporária do servidor (a outra onde a saída pode ir).
    pub temp: PathBuf,
    /// O maior tamanho de imagem aceito, em pixels.
    pub max_pixels: u64,
}

impl Contexto {
    /// Um caminho dos argumentos: absoluto, ou relativo à pasta da sessão (sem `.` nem `..`).
    pub fn caminho(&self, s: &str) -> PathBuf {
        let p = Path::new(s.trim());
        normalizar(&if p.is_absolute() { p.to_path_buf() } else { self.pasta.join(p) })
    }

    /// Confere onde a saída vai: um `.png`, dentro da pasta da sessão ou da temporária, que não é nenhuma das
    /// entradas, e (sem `sobrescrever`) que ainda não existe.
    pub fn conferir_saida(&self, p: &Path, entradas: &[&Path], sobrescrever: bool) -> Result<(), String> {
        let caminho = p.display().to_string();
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
            return Err(trf!("a saída precisa ser um arquivo .png: {caminho}", caminho));
        }
        let _ = fs::create_dir_all(&self.temp);
        let r = real(p);
        if ![&self.pasta, &self.temp].iter().any(|raiz| r.starts_with(real(raiz))) {
            return Err(trf!(
                "só gravo dentro da pasta da sessão ({pasta}) ou na pasta temporária do Bullpen ({temp}); escolha outro lugar para {caminho}",
                pasta = self.pasta.display(),
                temp = self.temp.display(),
                caminho
            ));
        }
        if entradas.iter().any(|e| real(e) == r) {
            return Err(trf!("a saída não pode ser a própria imagem de entrada: {caminho}", caminho));
        }
        if p.is_dir() {
            return Err(trf!("{caminho} é uma pasta", caminho));
        }
        if p.exists() && !sobrescrever {
            return Err(trf!("{caminho} já existe; passe overwrite: true para substituir", caminho));
        }
        Ok(())
    }

    /// Um arquivo novo na pasta temporária (`<temp>/imagens/<prefixo>-<data>-<pid>-<n>.png`); os de mais de um dia
    /// saem.
    fn temporario(&self, prefixo: &str) -> Result<PathBuf, String> {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = self.temp.join("imagens");
        fs::create_dir_all(&dir).map_err(|e| trf!("não consegui criar a pasta {pasta}: {e}", pasta = dir.display(), e))?;
        if let Ok(v) = fs::read_dir(&dir) {
            for e in v.flatten() {
                let velho = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|d| d > VIDA_TEMPORARIOS);
                if velho && e.path().extension().is_some_and(|x| x == "png") {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
        let data = chrono::Local::now().format("%Y%m%d-%H%M%S");
        Ok(dir.join(format!("{prefixo}-{data}-{}-{}.png", std::process::id(), N.fetch_add(1, Ordering::Relaxed))))
    }
}

/// Tira os `.` e resolve os `..` sem olhar o disco.
fn normalizar(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            outro => out.push(outro.as_os_str()),
        }
    }
    out
}

/// O caminho real: a parte que existe resolvida no disco (os links seguidos), mais o resto como está.
pub(crate) fn real(p: &Path) -> PathBuf {
    let p = normalizar(p);
    let mut resto: Vec<OsString> = Vec::new();
    let mut base = p.as_path();
    loop {
        if let Ok(mut c) = base.canonicalize() {
            for x in resto.iter().rev() {
                c.push(x);
            }
            return c;
        }
        match (base.parent(), base.file_name()) {
            (Some(pai), Some(nome)) => {
                resto.push(nome.to_os_string());
                base = pai;
            }
            _ => return p,
        }
    }
}

/// Abre uma imagem (pelo conteúdo, não pela extensão) como RGBA, se não passar de `max_pixels`.
pub fn abrir(caminho: &Path, max_pixels: u64) -> Result<RgbaImage, String> {
    let nome = caminho.display().to_string();
    if !caminho.is_file() {
        return Err(trf!("não achei a imagem {caminho}", caminho = nome));
    }
    let erro = |e: &dyn std::fmt::Display| trf!("não consegui ler a imagem {caminho}: {e}", caminho = nome, e);
    let leitor = || ImageReader::open(caminho).map_err(|e| erro(&e))?.with_guessed_format().map_err(|e| erro(&e));
    let (w, h) = leitor()?.into_dimensions().map_err(|e| erro(&e))?;
    if w as u64 * h as u64 > max_pixels {
        return Err(trf!(
            "a imagem {caminho} tem {w}×{h} pixels ({mp} megapixels); o limite é {limite} megapixels",
            caminho = nome,
            w,
            h,
            mp = format!("{:.1}", (w as f64 * h as f64) / 1e6),
            limite = format!("{}", max_pixels as f64 / 1e6)
        ));
    }
    let mut l = leitor()?;
    l.no_limits();
    Ok(l.decode().map_err(|e| erro(&e))?.to_rgba8())
}

/// A imagem em PNG.
pub fn png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut v = Vec::new();
    image::codecs::png::PngEncoder::new(&mut v)
        .write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8)
        .map_err(|e| trf!("não consegui gerar o PNG: {e}", e))?;
    Ok(v)
}

pub(crate) fn gravar(caminho: &Path, img: &RgbaImage) -> Result<(), String> {
    let bytes = png(img)?;
    let erro = |e: std::io::Error| trf!("não consegui gravar {caminho}: {e}", caminho = caminho.display(), e);
    if let Some(pai) = caminho.parent() {
        fs::create_dir_all(pai).map_err(erro)?;
    }
    fs::write(caminho, bytes).map_err(erro)
}

/// O resultado de uma ferramenta: o texto e, se houver, a imagem que vai junto (PNG).
pub struct Saida {
    pub texto: String,
    pub imagem: Option<Vec<u8>>,
}

impl Saida {
    /// O resultado no formato do MCP (o texto e a imagem em base64).
    pub fn valor(&self) -> Value {
        let mut conteudo = vec![json!({"type": "text", "text": self.texto})];
        if let Some(png) = &self.imagem {
            conteudo.push(json!({"type": "image", "data": base64::engine::general_purpose::STANDARD.encode(png), "mimeType": "image/png"}));
        }
        json!({"content": conteudo, "isError": false})
    }
}

pub(crate) fn texto<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// Um inteiro dos argumentos (também aceito como texto, `"8"`), entre `min` e `max`.
fn inteiro(a: &Value, k: &str, min: u32, max: u32) -> Result<Option<u32>, String> {
    let v = match a.get(k) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    match v {
        Some(n) if n.fract() == 0.0 && n >= min as f64 && n <= max as f64 => Ok(Some(n as u32)),
        _ => Err(trf!("{nome} precisa ser um número inteiro de {min} a {max}", nome = k, min, max)),
    }
}

pub(crate) fn sim(a: &Value, k: &str) -> bool {
    match a.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s.trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// `<pasta>/<nome>-preview.png`.
fn caminho_da_previa(saida: &Path) -> PathBuf {
    let nome = saida.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    saida.with_file_name(format!("{nome}-preview.png"))
}

/// O PNG que vai junto, se couber em [`MAX_IMAGEM_JUNTO`].
fn junto(img: &RgbaImage) -> Option<Vec<u8>> {
    png(img).ok().filter(|v| v.len() <= MAX_IMAGEM_JUNTO)
}

enum Fundo {
    Nenhum,
    Auto,
    Cor([u8; 3]),
}

fn pixelizar(a: &Value, ctx: &Contexto) -> Result<Saida, String> {
    let entrada = ctx.caminho(texto(a, "input").ok_or_else(|| tr!("falta o argumento input (a imagem de entrada)").to_string())?);
    let saida = ctx.caminho(texto(a, "output").ok_or_else(|| tr!("falta o argumento output (onde gravar o .png)").to_string())?);
    let sobrescrever = sim(a, "overwrite");
    let largura = inteiro(a, "width", 1, MAX_LADO)?;
    let altura = inteiro(a, "height", 1, MAX_LADO)?;
    let celula = inteiro(a, "cell", 2, 1024)?;
    let cores = inteiro(a, "colors", 2, paleta::MAX_CORES as u32)?;
    let escala = inteiro(a, "preview_scale", 1, 64)?;
    let tolerancia = inteiro(a, "tolerance", 0, 255)?.map(|t| t as u8).unwrap_or(TOLERANCIA_FUNDO);
    let fundo = match texto(a, "background").unwrap_or("none") {
        f if f.eq_ignore_ascii_case("none") => Fundo::Nenhum,
        f if f.eq_ignore_ascii_case("auto") => Fundo::Auto,
        f => Fundo::Cor(paleta::ler_hex(f).ok_or_else(|| trf!("background inválido: {valor} (use \"none\", \"auto\" ou \"#rrggbb\")", valor = f))?),
    };
    if celula.is_some() && (largura.is_some() || altura.is_some()) {
        return Err(tr!("use width/height ou cell, não os dois").to_string());
    }
    let tem_paleta = a.get("palette").is_some_and(|p| !p.is_null());
    if tem_paleta && cores.is_some() {
        return Err(tr!("use palette ou colors, não os dois").to_string());
    }
    ctx.conferir_saida(&saida, &[&entrada], sobrescrever)?;
    let previa = escala.map(|_| caminho_da_previa(&saida));
    if let Some(p) = &previa {
        ctx.conferir_saida(p, &[&entrada], sobrescrever)?;
    }
    // a paleta antes do trabalho: um erro nela aparece logo
    let paleta = match a.get("palette") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let p = ctx.caminho(s);
            if !p.is_file() && s.trim_start().starts_with('#') {
                Some((paleta::da_lista(&[s.as_str()])?, tr!("da lista").to_string()))
            } else {
                Some((paleta::do_arquivo(&p, ctx.max_pixels)?, p.display().to_string()))
            }
        }
        Some(Value::Array(v)) => {
            let itens: Vec<&str> = v.iter().filter_map(Value::as_str).collect();
            Some((paleta::da_lista(&itens)?, tr!("da lista").to_string()))
        }
        Some(_) => return Err(tr!("palette precisa ser o caminho de um arquivo de paleta ou uma lista de cores \"#rrggbb\"").to_string()),
    };

    let mut img = abrir(&entrada, ctx.max_pixels)?;
    let (w0, h0) = img.dimensions();
    let mut linhas = Vec::new();
    // a grade é achada antes de tirar o fundo (o fundo tirado com tolerância pode deixar uma beirada fora da grade)
    let (xs, ys) = if let Some(k) = celula {
        let (xs, ys) = (pixel::faixas_da_grade(w0, k, 0), pixel::faixas_da_grade(h0, k, 0));
        linhas.push(trf!("Células de {celula} pixels (dadas) → {w}×{h} células.", celula = k, w = xs.len(), h = ys.len()));
        (xs, ys)
    } else if largura.is_some() || altura.is_some() {
        let proporcional = |dado: u32, de: u32, para: u32| ((dado as u64 * para as u64 + de as u64 / 2) / de.max(1) as u64).clamp(1, MAX_LADO as u64) as u32;
        let w = largura.unwrap_or_else(|| proporcional(altura.unwrap_or(1), h0, w0));
        let h = altura.unwrap_or_else(|| proporcional(w, w0, h0));
        linhas.push(trf!(
            "Tamanho pedido: {w}×{h} (cada célula com cerca de {cx}×{cy} pixels da entrada).",
            w,
            h,
            cx = format!("{:.1}", w0 as f64 / w as f64),
            cy = format!("{:.1}", h0 as f64 / h as f64)
        ));
        (pixel::faixas_iguais(w0, w), pixel::faixas_iguais(h0, h))
    } else {
        let g = pixel::detectar_grade(&img).ok_or_else(|| {
            tr!("não achei uma grade de pixel art nesta imagem (ela não parece pixel art ampliado); passe width e height (o tamanho final, em pixels) ou cell (o tamanho de cada pixel da arte na imagem)").to_string()
        })?;
        let (xs, ys) = (pixel::faixas_da_grade(w0, g.celula, g.ox), pixel::faixas_da_grade(h0, g.celula, g.oy));
        linhas.push(trf!(
            "Grade detectada: células de {celula} pixels, começando em x={ox}, y={oy} ({confianca}% das bordas caem nela) → {w}×{h} células.",
            celula = g.celula,
            ox = g.ox,
            oy = g.oy,
            confianca = format!("{:.0}", g.confianca * 100.0),
            w = xs.len(),
            h = ys.len()
        ));
        (xs, ys)
    };
    if xs.is_empty() || ys.is_empty() {
        return Err(tr!("a imagem é pequena demais para essa grade").to_string());
    }
    if xs.len() > MAX_LADO as usize || ys.len() > MAX_LADO as usize {
        return Err(trf!("o resultado teria {w}×{h} pixels; o máximo é {max} de cada lado", w = xs.len(), h = ys.len(), max = MAX_LADO));
    }
    if let Some(e) = escala
        && (xs.len() as u64 * e as u64) * (ys.len() as u64 * e as u64) > ctx.max_pixels
    {
        return Err(tr!("a prévia ficaria grande demais; use um preview_scale menor").to_string());
    }
    match fundo {
        Fundo::Nenhum => {}
        Fundo::Auto => {
            let n = pixel::fundo_auto(&mut img, tolerancia);
            linhas.push(trf!("Fundo: {n} pixels da entrada ficaram transparentes (a partir dos cantos, tolerância {tolerancia}).", n, tolerancia));
        }
        Fundo::Cor(c) => {
            let n = pixel::fundo_cor(&mut img, c, tolerancia);
            linhas.push(trf!("Fundo: {n} pixels da cor {cor} ficaram transparentes (tolerância {tolerancia}).", n, cor = paleta::hex(c), tolerancia));
        }
    }
    let mut out = pixel::reduzir(&img, &xs, &ys);
    if let Some((p, origem)) = &paleta {
        paleta::aplicar(&mut out, p);
        linhas.push(trf!("Paleta: {n} cores, {origem}.", n = p.len(), origem));
    } else if let Some(n) = cores {
        let p = paleta::quantizar(&paleta::histograma(&out), n as usize);
        paleta::aplicar(&mut out, &p);
        linhas.push(trf!("Cores reduzidas a {n} (corte pela mediana e k-means).", n = p.len()));
    }
    // as cores do resultado, da mais usada para a menos
    let mut usadas: Vec<([u8; 3], u32)> = paleta::histograma(&out).into_iter().collect();
    usadas.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let transparentes = out.pixels().filter(|p| p[3] == 0).count();
    if usadas.len() <= 32 {
        let lista: Vec<String> = usadas.iter().map(|(c, _)| paleta::hex(*c)).collect();
        linhas.push(trf!("Cores no resultado ({n}): {lista}.", n = usadas.len(), lista = lista.join(", ")));
    } else {
        linhas.push(trf!("Cores no resultado: {n}.", n = usadas.len()));
    }
    if transparentes > 0 {
        linhas.push(trf!("Pixels transparentes no resultado: {n}.", n = transparentes));
    }
    gravar(&saida, &out)?;
    linhas.insert(
        0,
        trf!("Gravei {saida} ({w}×{h} pixels), de {entrada} ({w0}×{h0} pixels).", saida = saida.display(), w = out.width(), h = out.height(), entrada = entrada.display(), w0, h0),
    );
    // a imagem que vai junto: a prévia, ou o resultado ampliado até uns 512 pixels
    let ver = match (escala, &previa) {
        (Some(e), Some(p)) => {
            let grande = pixel::ampliar(&out, e);
            gravar(p, &grande)?;
            linhas.push(trf!("Prévia: {caminho} (×{escala}, {w}×{h} pixels).", caminho = p.display(), escala = e, w = grande.width(), h = grande.height()));
            grande
        }
        _ => pixel::ampliar(&out, (512 / out.width().max(out.height())).clamp(1, 16)),
    };
    let imagem = junto(&ver);
    if imagem.is_none() {
        linhas.push(tr!("A imagem passou de 1 MB e não vai junto; abra o arquivo.").to_string());
    }
    Ok(Saida { texto: linhas.join("\n"), imagem })
}

fn comparar_imagens(a: &Value, ctx: &Contexto) -> Result<Saida, String> {
    let pa = ctx.caminho(texto(a, "a").ok_or_else(|| tr!("falta o argumento a (a primeira imagem)").to_string())?);
    let pb = ctx.caminho(texto(a, "b").ok_or_else(|| tr!("falta o argumento b (a segunda imagem)").to_string())?);
    let tolerancia = inteiro(a, "tolerance", 0, 255)?.map(|t| t as u8).unwrap_or(TOLERANCIA_COMPARAR);
    let saida = match texto(a, "output") {
        Some(s) => {
            let p = ctx.caminho(s);
            ctx.conferir_saida(&p, &[&pa, &pb], sim(a, "overwrite"))?;
            p
        }
        None => ctx.temporario("comparar")?,
    };
    let ia = abrir(&pa, ctx.max_pixels)?;
    let ib = abrir(&pb, ctx.max_pixels)?;
    let c = comparar::comparar(&ia, &ib, tolerancia);
    let mut linhas = Vec::new();
    if ia.dimensions() != ib.dimensions() {
        linhas.push(trf!(
            "Tamanhos diferentes: a tem {wa}×{ha} pixels e b tem {wb}×{hb}; comparei só a área comum ({w}×{h}, a partir do canto de cima à esquerda).",
            wa = ia.width(),
            ha = ia.height(),
            wb = ib.width(),
            hb = ib.height(),
            w = c.largura,
            h = c.altura
        ));
    }
    if c.total() == 0 {
        return Err(tr!("as imagens não têm área em comum").to_string());
    }
    if c.diferentes == 0 {
        linhas.push(trf!("Iguais: nenhum pixel muda mais que {tolerancia} em nenhum canal ({w}×{h} pixels comparados).", tolerancia, w = c.largura, h = c.altura));
    } else {
        let pct = c.diferentes as f64 * 100.0 / c.total() as f64;
        let pct = if pct < 0.01 { "<0.01".to_string() } else { format!("{pct:.2}") };
        linhas.push(trf!("{n} de {total} pixels diferentes ({pct}%; tolerância {tolerancia} por canal).", n = c.diferentes, total = c.total(), pct, tolerancia));
        linhas.push(tr!("Regiões alteradas (x, y, largura, altura), da maior para a menor:").to_string());
        for r in &c.regioes {
            linhas.push(format!("- x={} y={} w={} h={} ({} px)", r.x, r.y, r.w, r.h, r.pixels));
        }
        if c.outras > 0 {
            linhas.push(trn!(c.outras, "… e mais {n} região menor.", "… e mais {n} regiões menores."));
        }
    }
    gravar(&saida, &comparar::desenhar(&ib, &c, 1))?;
    linhas.push(trf!("Imagem da diferença: {caminho} (b escurecida, pixels diferentes em magenta, regiões em ciano).", caminho = saida.display()));
    // a imagem que vai junto (só com diferença): reduzida até caber
    let mut imagem = None;
    if c.diferentes > 0 {
        let mut s = c.largura.max(c.altura).div_ceil(1024).max(1);
        while s <= 64 {
            imagem = junto(&comparar::desenhar(&ib, &c, s));
            if imagem.is_some() {
                break;
            }
            s *= 2;
        }
        match imagem {
            Some(_) if s > 1 => linhas.push(trf!("A imagem que vai junto está reduzida {s} vezes; o arquivo tem o tamanho real.", s)),
            Some(_) => {}
            None => linhas.push(tr!("A imagem passou de 1 MB e não vai junto; abra o arquivo.").to_string()),
        }
    }
    Ok(Saida { texto: linhas.join("\n"), imagem })
}

#[cfg(test)]
mod testes {
    use super::*;
    use image::Rgba;

    struct Cena {
        _dir: tempfile::TempDir,
        ctx: Contexto,
    }

    fn cena() -> Cena {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        let temp = dir.path().join("dados").join("tmp");
        fs::create_dir_all(&pasta).unwrap();
        Cena { ctx: Contexto { pasta, temp, max_pixels: MAX_PIXELS }, _dir: dir }
    }

    fn salvar(c: &Cena, nome: &str, img: &RgbaImage) -> PathBuf {
        let p = c.ctx.pasta.join(nome);
        img.save(&p).unwrap();
        p
    }

    #[test]
    fn pixeliza_um_sprite_ampliado_com_fundo_e_paleta() {
        let c = cena();
        salvar(&c, "grande.png", &pixel::ampliar(&pixel::testes::sprite(), 7));
        std::fs::write(c.ctx.pasta.join("p.hex"), "141e14\nff0000\nffff00\nffffff\n").unwrap();
        let s = chamar(PIXELIZAR, &json!({"input": "grande.png", "output": "saida/limpo.png", "background": "auto", "palette": "p.hex", "preview_scale": 4}), &c.ctx).unwrap();
        assert!(s.texto.contains("células de 7 pixels"), "{}", s.texto);
        assert!(s.texto.contains("8×8 pixels"), "{}", s.texto);
        let out = image::open(c.ctx.pasta.join("saida").join("limpo.png")).unwrap().to_rgba8();
        assert_eq!(out.dimensions(), (8, 8));
        assert_eq!(out.get_pixel(0, 0)[3], 0);
        assert_eq!(out.get_pixel(1, 1).0, [0x14, 0x1e, 0x14, 255]);
        assert_eq!(out.get_pixel(2, 2).0, [255, 0, 0, 255]);
        // o buraco cercado fica, com a cor da paleta mais perto do verde-claro
        assert_eq!(out.get_pixel(3, 3).0, [255, 255, 255, 255]);
        let previa = image::open(c.ctx.pasta.join("saida").join("limpo-preview.png")).unwrap();
        assert_eq!((previa.width(), previa.height()), (32, 32));
        assert!(s.imagem.is_some());
        let v = s.valor();
        assert_eq!(v["content"][1]["type"], "image");
        assert_eq!(v["content"][1]["mimeType"], "image/png");
    }

    #[test]
    fn tamanho_dado_quantizar_e_sem_grade() {
        let c = cena();
        let degrade = RgbaImage::from_fn(64, 64, |x, y| Rgba([(x * 4) as u8, ((x * 37 + y * 91) % 256) as u8, (y * 4) as u8, 255]));
        salvar(&c, "foto.png", &degrade);
        let e = chamar(PIXELIZAR, &json!({"input": "foto.png", "output": "a.png"}), &c.ctx).err().unwrap();
        assert!(e.contains("width e height"), "{e}");
        let s = chamar(PIXELIZAR, &json!({"input": "foto.png", "output": "a.png", "width": 16, "colors": 4}), &c.ctx).unwrap();
        let out = image::open(c.ctx.pasta.join("a.png")).unwrap().to_rgba8();
        assert_eq!(out.dimensions(), (16, 16));
        assert!(paleta::histograma(&out).len() <= 4);
        assert!(s.texto.contains("Cores no resultado"));
        // o mesmo pedido dá o mesmo resultado
        chamar(PIXELIZAR, &json!({"input": "foto.png", "output": "b.png", "width": 16, "colors": 4}), &c.ctx).unwrap();
        assert_eq!(fs::read(c.ctx.pasta.join("a.png")).unwrap(), fs::read(c.ctx.pasta.join("b.png")).unwrap());
        // argumentos inválidos
        for args in [json!({"input": "foto.png", "output": "c.png", "width": 0}), json!({"input": "foto.png", "output": "c.png", "cell": 4, "width": 8}), json!({"input": "foto.png", "output": "c.png", "width": 8, "colors": 4, "palette": ["#000000"]}), json!({"input": "foto.png", "output": "c.png", "width": 8, "background": "verde"})] {
            assert!(chamar(PIXELIZAR, &args, &c.ctx).is_err(), "{args}");
        }
        assert!(!c.ctx.pasta.join("c.png").exists());
    }

    #[test]
    fn recusa_gravar_fora_por_cima_e_na_entrada() {
        let c = cena();
        let entrada = salvar(&c, "x.png", &pixel::testes::sprite());
        let fora = c._dir.path().join("fora.png");
        let e = chamar(PIXELIZAR, &json!({"input": "x.png", "output": fora.display().to_string(), "width": 4}), &c.ctx).err().unwrap();
        assert!(e.starts_with("só gravo dentro da pasta da sessão"), "{e}");
        let e = chamar(PIXELIZAR, &json!({"input": "x.png", "output": "../fora.png", "width": 4}), &c.ctx).err().unwrap();
        assert!(e.starts_with("só gravo dentro"), "{e}");
        assert!(!fora.exists());
        // não .png
        assert!(chamar(PIXELIZAR, &json!({"input": "x.png", "output": "y.jpg", "width": 4}), &c.ctx).err().unwrap().contains(".png"));
        // a própria entrada: nem com overwrite
        let e = chamar(PIXELIZAR, &json!({"input": "x.png", "output": "./x.png", "width": 4, "overwrite": true}), &c.ctx).err().unwrap();
        assert!(e.contains("própria imagem de entrada"), "{e}");
        assert_eq!(image::open(&entrada).unwrap().to_rgba8(), pixel::testes::sprite());
        // um arquivo que existe: só com overwrite
        fs::write(c.ctx.pasta.join("y.png"), "antigo").unwrap();
        let e = chamar(PIXELIZAR, &json!({"input": "x.png", "output": "y.png", "width": 4}), &c.ctx).err().unwrap();
        assert!(e.contains("já existe") && e.contains("overwrite"), "{e}");
        assert_eq!(fs::read(c.ctx.pasta.join("y.png")).unwrap(), b"antigo");
        chamar(PIXELIZAR, &json!({"input": "x.png", "output": "y.png", "width": 4, "overwrite": true}), &c.ctx).unwrap();
        assert_eq!(image::open(c.ctx.pasta.join("y.png")).unwrap().width(), 4);
        // a pasta temporária vale
        let tmp = c.ctx.temp.join("z.png");
        chamar(PIXELIZAR, &json!({"input": "x.png", "output": tmp.display().to_string(), "width": 4}), &c.ctx).unwrap();
        assert!(tmp.is_file());
    }

    #[test]
    fn limite_de_pixels_e_imagem_que_nao_existe() {
        let mut c = cena();
        salvar(&c, "x.png", &RgbaImage::from_pixel(20, 20, Rgba([1, 2, 3, 255])));
        c.ctx.max_pixels = 399;
        let e = chamar(COMPARAR, &json!({"a": "x.png", "b": "x.png"}), &c.ctx).err().unwrap();
        assert!(e.contains("20×20") && e.contains("limite"), "{e}");
        let e = chamar(PIXELIZAR, &json!({"input": "sumiu.png", "output": "y.png", "width": 2}), &c.ctx).err().unwrap();
        assert!(e.starts_with("não achei a imagem"), "{e}");
        // um arquivo que não é imagem
        fs::write(c.ctx.pasta.join("falso.png"), "não sou png").unwrap();
        c.ctx.max_pixels = MAX_PIXELS;
        let e = chamar(COMPARAR, &json!({"a": "falso.png", "b": "x.png"}), &c.ctx).err().unwrap();
        assert!(e.starts_with("não consegui ler a imagem"), "{e}");
    }

    #[test]
    fn compara_iguais_diferentes_e_tamanhos_diferentes() {
        let c = cena();
        let a = RgbaImage::from_fn(40, 30, |x, y| Rgba([(x * 5) as u8, (y * 7) as u8, 60, 255]));
        salvar(&c, "a.png", &a);
        salvar(&c, "a2.png", &a);
        let s = chamar(COMPARAR, &json!({"a": "a.png", "b": "a2.png"}), &c.ctx).unwrap();
        assert!(s.texto.starts_with("Iguais"), "{}", s.texto);
        assert!(s.imagem.is_none());
        // sem output: na pasta temporária
        assert!(s.texto.contains(&c.ctx.temp.join("imagens").display().to_string()), "{}", s.texto);

        let mut b = a.clone();
        for y in 4..9 {
            for x in 20..26 {
                b.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
        }
        salvar(&c, "b.png", &b);
        let s = chamar(COMPARAR, &json!({"a": "a.png", "b": "b.png", "output": "diff.png"}), &c.ctx).unwrap();
        assert!(s.texto.contains("30 de 1200 pixels diferentes (2.50%"), "{}", s.texto);
        assert!(s.texto.contains("- x=20 y=4 w=6 h=5 (30 px)"), "{}", s.texto);
        assert!(s.imagem.is_some());
        assert_eq!(image::open(c.ctx.pasta.join("diff.png")).unwrap().width(), 40);
        // tamanhos diferentes: a área comum
        let maior = RgbaImage::from_fn(50, 30, |x, y| if x < 40 { *a.get_pixel(x, y) } else { Rgba([0, 0, 0, 255]) });
        salvar(&c, "maior.png", &maior);
        let s = chamar(COMPARAR, &json!({"a": "a.png", "b": "maior.png"}), &c.ctx).unwrap();
        assert!(s.texto.starts_with("Tamanhos diferentes: a tem 40×30 pixels e b tem 50×30"), "{}", s.texto);
        assert!(s.texto.contains("Iguais"), "{}", s.texto);
        // a saída não pode ser uma das entradas
        let e = chamar(COMPARAR, &json!({"a": "a.png", "b": "b.png", "output": "b.png", "overwrite": true}), &c.ctx).err().unwrap();
        assert!(e.contains("própria imagem de entrada"), "{e}");
    }

    #[test]
    fn le_jpeg_bmp_gif_e_webp() {
        let c = cena();
        let img = RgbaImage::from_pixel(16, 8, Rgba([200, 30, 30, 255]));
        let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
        for nome in ["x.jpg", "x.bmp", "x.gif", "x.webp"] {
            let p = c.ctx.pasta.join(nome);
            if nome.ends_with(".jpg") {
                rgb.save(&p).unwrap();
            } else {
                img.save(&p).unwrap();
            }
            let lida = abrir(&p, MAX_PIXELS).unwrap_or_else(|e| panic!("{nome}: {e}"));
            assert_eq!(lida.dimensions(), (16, 8), "{nome}");
            let px = lida.get_pixel(5, 5);
            assert!(px[0].abs_diff(200) < 12 && px[1].abs_diff(30) < 12, "{nome}: {px:?}");
        }
    }

    #[test]
    fn caminhos_normalizados_e_reais() {
        assert_eq!(normalizar(Path::new("/a/b/../c/./d")), PathBuf::from("/a/c/d"));
        let dir = tempfile::tempdir().unwrap();
        let r = real(&dir.path().join("nao").join("existe.png"));
        assert!(r.starts_with(real(dir.path())) && r.ends_with(Path::new("nao").join("existe.png")));
        assert_eq!(caminho_da_previa(Path::new("/x/sprite.png")), PathBuf::from("/x/sprite-preview.png"));
    }
}
