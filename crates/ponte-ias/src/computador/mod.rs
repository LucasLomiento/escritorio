//! O controle do computador pelo servidor do Bullpen: ver a tela, mover e clicar o mouse, arrastar, rolar, digitar e
//! apertar teclas (`computer_*`). Roda só neste computador, sem IA nenhuma e sem rede; cada chamada passa pela
//! permissão do Claude Code, como qualquer ferramenta, e fica no `registro.jsonl` (sem o texto digitado). As
//! coordenadas são as da captura que o Claude vê (a tela inteira reduzida, ver [`escala`]); o servidor as leva para
//! os pixels de verdade. No Windows; nos outros sistemas as ferramentas não aparecem.

#[cfg(windows)]
mod windows;

use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine;
use image::RgbaImage;
use serde_json::{Value, json};

use crate::registro::{self, EntradaLocal};

pub const VER_TELA: &str = "computer_screenshot";
pub const CLICAR: &str = "computer_click";
pub const MOVER: &str = "computer_move";
pub const ARRASTAR: &str = "computer_drag";
pub const ROLAR: &str = "computer_scroll";
pub const DIGITAR: &str = "computer_type";
pub const TECLAS: &str = "computer_key";
pub const ESPERAR: &str = "computer_wait";
pub const FERRAMENTAS: [&str; 8] = [VER_TELA, CLICAR, MOVER, ARRASTAR, ROLAR, DIGITAR, TECLAS, ESPERAR];

/// O maior lado da captura que volta ao Claude (o que ele enxerga sem reduzir de novo).
pub const MAX_LADO: u32 = 1568;
/// O maior número de pixels da captura que volta ao Claude.
pub const MAX_PIXELS: u64 = 1_150_000;
/// O maior texto de uma chamada do `computer_type`.
pub const MAX_TEXTO: usize = 5000;
/// A maior espera do `computer_wait`.
pub const MAX_ESPERA_S: f64 = 30.0;
/// Depois de uma ação, o tempo para a tela mudar antes da captura que volta junto.
const ASSENTAR: Duration = Duration::from_millis(500);

/// As ferramentas existem neste sistema?
pub fn disponivel() -> bool {
    cfg!(windows)
}

/// Um retângulo em pixels de verdade (a área de trabalho inteira pode começar em negativo, com vários monitores).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retangulo {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Botao {
    Esquerdo,
    Direito,
    Meio,
}

/// Uma tecla: o código virtual do Windows (com o "estendida" das setas, Home, End…) ou um caractere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tecla {
    Vk { vk: u16, estendida: bool },
    Caractere(char),
}

/// O que o servidor faz na máquina (a de verdade no Windows; uma de mentira nos testes, que não mexem no mouse).
pub trait Maquina {
    /// A área de trabalho inteira, em pixels de verdade.
    fn tela(&self) -> Result<Retangulo, String>;
    fn capturar(&self, r: Retangulo) -> Result<RgbaImage, String>;
    fn cursor(&self) -> Option<(i32, i32)>;
    fn mover(&self, x: i32, y: i32) -> Result<(), String>;
    fn botao(&self, b: Botao, apertado: bool) -> Result<(), String>;
    /// Rola: `dy` positivo para cima, `dx` positivo para a direita, em "dentes" da roda.
    fn rolar(&self, dy: i32, dx: i32) -> Result<(), String>;
    fn tecla(&self, t: Tecla, apertada: bool) -> Result<(), String>;
    fn digitar(&self, texto: &str) -> Result<(), String>;
    fn esperar(&self, d: Duration);
    /// A janela no ponto (em pixels de verdade) é do Bullpen, o app que abriu a sessão?
    fn app_no_ponto(&self, _x: i32, _y: i32) -> bool {
        false
    }
    /// O Bullpen está em foco (o teclado iria para ele)?
    fn app_em_foco(&self) -> bool {
        false
    }
    /// Minimiza as janelas do Bullpen que estão à vista.
    fn tirar_o_app(&self) {}
}

/// O Bullpen no caminho da ação: o ponto cai numa janela dele (sem ponto: ele está em foco e o teclado iria para ele).
/// Uma janela da frente que se fecha ou se esconde faz o Windows ativar a seguinte, que costuma ser o Bullpen (onde a
/// pessoa estava): o clique cairia na lista de agentes e o texto na caixa de mensagem. Ele é minimizado antes e a ação
/// segue na janela que estava atrás; se ainda estiver lá, a ação não acontece. A nota para o resultado.
fn sair_do_caminho(m: &dyn Maquina, pontos: &[(i32, i32)]) -> Result<&'static str, String> {
    let no_caminho = |m: &dyn Maquina| if pontos.is_empty() { m.app_em_foco() } else { pontos.iter().any(|&(x, y)| m.app_no_ponto(x, y)) };
    if !no_caminho(m) {
        return Ok("");
    }
    m.tirar_o_app();
    m.esperar(Duration::from_millis(400));
    if no_caminho(m) {
        return Err("Bullpen (the app running this session) is in front at that spot and could not be minimized, so nothing was done. Bring the target window to the front (for example, click its taskbar button), take a screenshot and try again.".into());
    }
    Ok(" Bullpen (the app running this session) was in front and was minimized first.")
}

/// A redução da tela para a captura: o maior lado até [`MAX_LADO`] e até [`MAX_PIXELS`] (nunca aumenta).
pub fn escala(w: u32, h: u32) -> f64 {
    if w == 0 || h == 0 {
        return 1.0;
    }
    let lado = MAX_LADO as f64 / w.max(h) as f64;
    let area = (MAX_PIXELS as f64 / (w as f64 * h as f64)).sqrt();
    lado.min(area).min(1.0)
}

/// O tamanho da captura de uma tela.
pub fn tamanho_da_captura(tela: Retangulo) -> (u32, u32) {
    let e = escala(tela.w, tela.h);
    (((tela.w as f64 * e).round() as u32).max(1), ((tela.h as f64 * e).round() as u32).max(1))
}

/// Um ponto da captura em pixels de verdade (fora da captura: erro).
pub fn para_a_tela(tela: Retangulo, x: f64, y: f64) -> Result<(i32, i32), String> {
    let (w, h) = tamanho_da_captura(tela);
    if !(x.is_finite() && y.is_finite()) || x < 0.0 || y < 0.0 || x >= w as f64 || y >= h as f64 {
        return Err(format!("({x}, {y}) is outside the screenshot ({w}x{h}); take a new computer_screenshot and use its coordinates"));
    }
    let e = escala(tela.w, tela.h);
    let px = tela.x + ((x / e).floor() as i32).min(tela.w as i32 - 1);
    let py = tela.y + ((y / e).floor() as i32).min(tela.h as i32 - 1);
    Ok((px, py))
}

/// Um ponto da tela na captura (para mostrar onde o mouse está).
pub fn na_captura(tela: Retangulo, x: i32, y: i32) -> (i64, i64) {
    let e = escala(tela.w, tela.h);
    (((x - tela.x) as f64 * e).round() as i64, ((y - tela.y) as f64 * e).round() as i64)
}

/// Lê "ctrl+shift+s", "enter", "alt+f4"… Várias combinações separadas por espaço vão uma depois da outra.
pub fn ler_teclas(texto: &str) -> Result<Vec<Vec<Tecla>>, String> {
    let combos: Vec<Vec<Tecla>> = texto
        .split_whitespace()
        .map(|combo| combo.split('+').filter(|p| !p.is_empty()).map(tecla).collect::<Result<Vec<_>, _>>())
        .collect::<Result<_, _>>()?;
    if combos.is_empty() || combos.iter().any(Vec::is_empty) {
        return Err(format!("no keys in \"{texto}\"; use names like ctrl+s, enter, alt+tab, f5"));
    }
    if combos.len() > 50 {
        return Err("too many key combinations at once (at most 50)".into());
    }
    Ok(combos)
}

fn tecla(nome: &str) -> Result<Tecla, String> {
    let vk = |vk: u16| Ok(Tecla::Vk { vk, estendida: false });
    let ext = |vk: u16| Ok(Tecla::Vk { vk, estendida: true });
    let n = nome.to_lowercase();
    match n.as_str() {
        "ctrl" | "control" => vk(0x11),
        "shift" => vk(0x10),
        "alt" | "option" => vk(0x12),
        "win" | "windows" | "super" | "meta" | "cmd" | "command" => ext(0x5B),
        "enter" | "return" => vk(0x0D),
        "tab" => vk(0x09),
        "esc" | "escape" => vk(0x1B),
        "space" => vk(0x20),
        "backspace" => vk(0x08),
        "delete" | "del" => ext(0x2E),
        "insert" | "ins" => ext(0x2D),
        "home" => ext(0x24),
        "end" => ext(0x23),
        "pageup" | "pgup" => ext(0x21),
        "pagedown" | "pgdn" => ext(0x22),
        "up" => ext(0x26),
        "down" => ext(0x28),
        "left" => ext(0x25),
        "right" => ext(0x27),
        "capslock" => vk(0x14),
        "printscreen" | "prtsc" => ext(0x2C),
        "menu" | "apps" => ext(0x5D),
        "plus" => Ok(Tecla::Caractere('+')),
        _ => {
            if let Some(f) = n.strip_prefix('f').and_then(|r| r.parse::<u16>().ok()).filter(|f| (1..=24).contains(f)) {
                return vk(0x6F + f);
            }
            let mut cs = n.chars();
            match (cs.next(), cs.next()) {
                (Some(c @ 'a'..='z'), None) => vk(c.to_ascii_uppercase() as u16),
                (Some(c @ '0'..='9'), None) => vk(c as u16),
                (Some(c), None) => Ok(Tecla::Caractere(c)),
                _ => Err(format!("unknown key \"{nome}\"")),
            }
        }
    }
}

fn botao_de(a: &Value) -> Result<Botao, String> {
    match a.get("button").and_then(Value::as_str).unwrap_or("left") {
        "left" => Ok(Botao::Esquerdo),
        "right" => Ok(Botao::Direito),
        "middle" => Ok(Botao::Meio),
        b => Err(format!("unknown button \"{b}\" (left, right or middle)")),
    }
}

fn numero(a: &Value, k: &str) -> Result<f64, String> {
    a.get(k).and_then(Value::as_f64).ok_or_else(|| format!("missing \"{k}\" (a number, in screenshot pixels)"))
}

fn ponto(a: &Value, k: &str) -> Result<(f64, f64), String> {
    match a.get(k).and_then(Value::as_array).map(Vec::as_slice) {
        Some([x, y]) => Ok((x.as_f64().ok_or("x must be a number")?, y.as_f64().ok_or("y must be a number")?)),
        _ => Err(format!("missing \"{k}\": [x, y] in screenshot pixels")),
    }
}

/// O que volta ao Claude: o texto e, se houver, a imagem (JPEG).
pub struct Saida {
    pub texto: String,
    pub imagem: Option<Vec<u8>>,
}

impl Saida {
    pub fn valor(self) -> Value {
        let mut c = vec![json!({"type": "text", "text": self.texto})];
        if let Some(jpg) = self.imagem {
            c.push(json!({"type": "image", "data": base64::engine::general_purpose::STANDARD.encode(jpg), "mimeType": "image/jpeg"}));
        }
        json!({"content": c})
    }
}

fn jpeg(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80).encode_image(&rgb).map_err(|e| format!("could not encode the screenshot: {e}"))?;
    Ok(out)
}

/// A captura da tela inteira, reduzida, com o texto que explica as coordenadas.
fn captura(m: &dyn Maquina, antes: &str) -> Result<Saida, String> {
    let tela = m.tela()?;
    let (w, h) = tamanho_da_captura(tela);
    let img = m.capturar(tela)?;
    let img = if img.dimensions() == (w, h) { img } else { image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle) };
    let mouse = m.cursor().map(|(x, y)| na_captura(tela, x, y)).map(|(x, y)| format!(" The mouse is at ({x}, {y})."));
    let texto = format!(
        "{antes}Screenshot of the whole screen ({}x{} pixels) shown at {w}x{h}. Use this image's pixel coordinates in computer_click, computer_move, computer_drag and computer_scroll.{}",
        tela.w,
        tela.h,
        mouse.unwrap_or_default()
    );
    Ok(Saida { texto, imagem: Some(jpeg(&img)?) })
}

/// Um trecho da tela em mais detalhe (para ler letra pequena); as coordenadas para clicar continuam as da captura inteira.
fn zoom(m: &dyn Maquina, a: &Value) -> Result<Saida, String> {
    let tela = m.tela()?;
    let r = a.get("region").and_then(Value::as_array).ok_or("region must be [x, y, width, height]")?;
    let v: Vec<f64> = r.iter().filter_map(Value::as_f64).collect();
    let [x, y, w, h] = v[..] else { return Err("region must be [x, y, width, height] in screenshot pixels".into()) };
    if w <= 0.0 || h <= 0.0 {
        return Err("region width and height must be positive".into());
    }
    let (x0, y0) = para_a_tela(tela, x, y)?;
    let (cw, ch) = tamanho_da_captura(tela);
    let (x1, y1) = para_a_tela(tela, (x + w).min(cw as f64 - 0.01), (y + h).min(ch as f64 - 0.01))?;
    let real = Retangulo { x: x0, y: y0, w: (x1 - x0 + 1).max(1) as u32, h: (y1 - y0 + 1).max(1) as u32 };
    let img = m.capturar(real)?;
    let e = escala(real.w, real.h);
    let (zw, zh) = (((real.w as f64 * e).round() as u32).max(1), ((real.h as f64 * e).round() as u32).max(1));
    let img = if (zw, zh) == img.dimensions() { img } else { image::imageops::resize(&img, zw, zh, image::imageops::FilterType::Triangle) };
    let texto = format!(
        "Zoomed view of the region [{x}, {y}, {w}, {h}] of the screenshot, at {zw}x{zh}. This image's coordinates are NOT for clicking: keep using the full screenshot's coordinates."
    );
    Ok(Saida { texto, imagem: Some(jpeg(&img)?) })
}

/// Com os modificadores apertados ("ctrl", "shift"…), faz `f` e solta na ordem contrária.
fn com_modificadores(m: &dyn Maquina, a: &Value, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let mods: Vec<Tecla> = match a.get("modifiers") {
        Some(Value::String(s)) => s.split('+').filter(|p| !p.trim().is_empty()).map(|p| tecla(p.trim())).collect::<Result<_, _>>()?,
        Some(Value::Array(v)) => v.iter().filter_map(Value::as_str).map(tecla).collect::<Result<_, _>>()?,
        _ => Vec::new(),
    };
    for t in &mods {
        m.tecla(*t, true)?;
    }
    let r = f();
    for t in mods.iter().rev() {
        let _ = m.tecla(*t, false);
    }
    r
}

/// Depois de uma ação: a captura (se o Claude não pediu sem ela).
fn depois(m: &dyn Maquina, a: &Value, feito: String) -> Result<Saida, String> {
    if a.get("screenshot").and_then(Value::as_bool) == Some(false) {
        return Ok(Saida { texto: feito, imagem: None });
    }
    m.esperar(ASSENTAR);
    captura(m, &format!("{feito} "))
}

/// Uma das ferramentas, na máquina dada.
pub fn chamar(nome: &str, a: &Value, m: &dyn Maquina) -> Result<Saida, String> {
    match nome {
        VER_TELA => {
            if a.get("region").is_some_and(|r| !r.is_null()) {
                zoom(m, a)
            } else {
                captura(m, "")
            }
        }
        MOVER => {
            let tela = m.tela()?;
            let (x, y) = (numero(a, "x")?, numero(a, "y")?);
            let (px, py) = para_a_tela(tela, x, y)?;
            m.mover(px, py)?;
            depois(m, a, format!("Moved the mouse to ({x}, {y})."))
        }
        CLICAR => {
            let tela = m.tela()?;
            let (x, y) = (numero(a, "x")?, numero(a, "y")?);
            let (px, py) = para_a_tela(tela, x, y)?;
            let b = botao_de(a)?;
            let vezes = a.get("clicks").and_then(Value::as_u64).unwrap_or(1).clamp(1, 3);
            let nota = sair_do_caminho(m, &[(px, py)])?;
            m.mover(px, py)?;
            com_modificadores(m, a, || {
                for _ in 0..vezes {
                    m.botao(b, true)?;
                    m.botao(b, false)?;
                }
                Ok(())
            })?;
            depois(m, a, format!("Clicked ({x}, {y}) {vezes}x.{nota}"))
        }
        ARRASTAR => {
            let tela = m.tela()?;
            let (de, para) = (ponto(a, "from")?, ponto(a, "to")?);
            let (x0, y0) = para_a_tela(tela, de.0, de.1)?;
            let (x1, y1) = para_a_tela(tela, para.0, para.1)?;
            let nota = sair_do_caminho(m, &[(x0, y0), (x1, y1)])?;
            m.mover(x0, y0)?;
            com_modificadores(m, a, || {
                m.botao(Botao::Esquerdo, true)?;
                // em passos, para o programa ver o arrasto
                let passos = 12;
                for i in 1..=passos {
                    let x = x0 + (x1 - x0) * i / passos;
                    let y = y0 + (y1 - y0) * i / passos;
                    if let Err(e) = m.mover(x, y) {
                        let _ = m.botao(Botao::Esquerdo, false);
                        return Err(e);
                    }
                    m.esperar(Duration::from_millis(15));
                }
                m.botao(Botao::Esquerdo, false)
            })?;
            depois(m, a, format!("Dragged from ({}, {}) to ({}, {}).{nota}", de.0, de.1, para.0, para.1))
        }
        ROLAR => {
            let tela = m.tela()?;
            let (x, y) = (numero(a, "x")?, numero(a, "y")?);
            let (px, py) = para_a_tela(tela, x, y)?;
            let n = a.get("amount").and_then(Value::as_i64).unwrap_or(3).clamp(1, 30) as i32;
            let (dy, dx) = match a.get("direction").and_then(Value::as_str).unwrap_or("down") {
                "down" => (-n, 0),
                "up" => (n, 0),
                "left" => (0, -n),
                "right" => (0, n),
                d => return Err(format!("unknown direction \"{d}\" (up, down, left or right)")),
            };
            let nota = sair_do_caminho(m, &[(px, py)])?;
            m.mover(px, py)?;
            com_modificadores(m, a, || m.rolar(dy, dx))?;
            depois(m, a, format!("Scrolled at ({x}, {y}).{nota}"))
        }
        DIGITAR => {
            let texto = a.get("text").and_then(Value::as_str).ok_or("missing \"text\"")?;
            if texto.is_empty() {
                return Err("\"text\" is empty".into());
            }
            if texto.chars().count() > MAX_TEXTO {
                return Err(format!("text too long (at most {MAX_TEXTO} characters per call)"));
            }
            let nota = sair_do_caminho(m, &[])?;
            m.digitar(texto)?;
            depois(m, a, format!("Typed {} characters.{nota}", texto.chars().count()))
        }
        TECLAS => {
            let texto = a.get("keys").and_then(Value::as_str).ok_or("missing \"keys\" (like ctrl+s or enter)")?;
            let combos = ler_teclas(texto)?;
            let nota = sair_do_caminho(m, &[])?;
            for combo in combos {
                for t in &combo {
                    m.tecla(*t, true)?;
                }
                for t in combo.iter().rev() {
                    m.tecla(*t, false)?;
                }
                m.esperar(Duration::from_millis(30));
            }
            depois(m, a, format!("Pressed {texto}.{nota}"))
        }
        ESPERAR => {
            let s = a.get("seconds").and_then(Value::as_f64).unwrap_or(1.0);
            if !(0.0..=MAX_ESPERA_S).contains(&s) {
                return Err(format!("seconds must be between 0 and {MAX_ESPERA_S}"));
            }
            m.esperar(Duration::from_secs_f64(s));
            depois(m, a, format!("Waited {s} s."))
        }
        _ => Err(format!("unknown tool: {nome}")),
    }
}

/// Uma chamada de verdade: na máquina deste computador, anotada no registro (sem o texto digitado). `app`: o PID do
/// Bullpen que abriu a sessão (0: um app de antes, sem ele), que sai da frente das ações.
pub fn atender(nome: &str, a: &Value, pasta: &Path, dados: &Path, app: u32) -> Value {
    let em = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
    let inicio = Instant::now();
    let r = rodar(nome, a, app);
    let e = EntradaLocal { em, ferramenta: nome.to_string(), pasta: pasta.display().to_string(), caminhos: Vec::new(), ms: inicio.elapsed().as_millis() as u64, erro: r.as_ref().err().cloned() };
    if let Err(e) = registro::anotar_local(dados, &e) {
        eprintln!("escritorio-ias: não consegui anotar no registro: {e}");
    }
    match r {
        Ok(s) => s.valor(),
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

#[cfg(windows)]
fn rodar(nome: &str, a: &Value, app: u32) -> Result<Saida, String> {
    chamar(nome, a, &windows::Windows::nova(app))
}

#[cfg(not(windows))]
fn rodar(_nome: &str, _a: &Value, _app: u32) -> Result<Saida, String> {
    Err("controlling the computer is only available on Windows for now".into())
}

/// As definições das ferramentas (em inglês: são para o Claude). Vazio onde não há como controlar o computador.
pub fn definicoes() -> Vec<Value> {
    if !disponivel() {
        return Vec::new();
    }
    let xy = |o: &str| json!({"type": "number", "description": format!("{o} in the latest computer_screenshot's pixels")});
    let tela = json!({"type": "boolean", "description": "Return a screenshot after the action (default true; false saves a step when you will act again right away)."});
    let mods = json!({"type": "array", "items": {"type": "string"}, "description": "Keys held during the action, like [\"ctrl\"] or [\"shift\"]."});
    vec![
        json!({
            "name": VER_TELA,
            "title": "See the screen",
            "description": "Take a screenshot of this computer's whole screen (all monitors). Start here before using the mouse or keyboard, and after anything that changes the screen. The image is scaled down; its pixel coordinates are the ones the other computer_* tools take. Pass region [x, y, width, height] (in screenshot pixels) for a sharper zoomed view of a small area, to read small text; zoomed images are not for coordinates.",
            "inputSchema": {"type": "object", "properties": {"region": {"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4, "description": "Optional [x, y, width, height] to zoom into."}}},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }),
        json!({
            "name": CLICAR,
            "title": "Click",
            "description": "Move the mouse to (x, y) and click. Use clicks 2 for a double click, button right for a context menu, modifiers to hold keys (ctrl+click…). Returns a screenshot afterwards.",
            "inputSchema": {"type": "object", "properties": {"x": xy("x"), "y": xy("y"), "button": {"type": "string", "enum": ["left", "right", "middle"]}, "clicks": {"type": "integer", "minimum": 1, "maximum": 3}, "modifiers": mods, "screenshot": tela}, "required": ["x", "y"]},
            "annotations": {"destructiveHint": true, "openWorldHint": false}
        }),
        json!({
            "name": MOVER,
            "title": "Move the mouse",
            "description": "Move the mouse to (x, y) without clicking (to hover over a menu or a tooltip).",
            "inputSchema": {"type": "object", "properties": {"x": xy("x"), "y": xy("y"), "screenshot": tela}, "required": ["x", "y"]},
            "annotations": {"openWorldHint": false}
        }),
        json!({
            "name": ARRASTAR,
            "title": "Drag",
            "description": "Press the left button at from, move to to and release (to drag a file, a window, a slider or a selection).",
            "inputSchema": {"type": "object", "properties": {"from": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "to": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "modifiers": mods, "screenshot": tela}, "required": ["from", "to"]},
            "annotations": {"destructiveHint": true, "openWorldHint": false}
        }),
        json!({
            "name": ROLAR,
            "title": "Scroll",
            "description": "Scroll with the mouse wheel over (x, y). amount is in wheel notches (default 3).",
            "inputSchema": {"type": "object", "properties": {"x": xy("x"), "y": xy("y"), "direction": {"type": "string", "enum": ["up", "down", "left", "right"]}, "amount": {"type": "integer", "minimum": 1, "maximum": 30}, "modifiers": mods, "screenshot": tela}, "required": ["x", "y"]},
            "annotations": {"openWorldHint": false}
        }),
        json!({
            "name": DIGITAR,
            "title": "Type text",
            "description": "Type text into whatever has the keyboard focus (click the field first). Any language and symbols; a newline presses Enter. For shortcuts use computer_key.",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}, "screenshot": tela}, "required": ["text"]},
            "annotations": {"destructiveHint": true, "openWorldHint": false}
        }),
        json!({
            "name": TECLAS,
            "title": "Press keys",
            "description": "Press a key or a shortcut, like enter, esc, tab, ctrl+s, ctrl+shift+t, alt+tab, alt+f4, win+r, f5, up, pagedown. Several separated by spaces are pressed one after another (\"ctrl+a ctrl+c\").",
            "inputSchema": {"type": "object", "properties": {"keys": {"type": "string"}, "screenshot": tela}, "required": ["keys"]},
            "annotations": {"destructiveHint": true, "openWorldHint": false}
        }),
        json!({
            "name": ESPERAR,
            "title": "Wait",
            "description": "Wait a few seconds (for a program to open or a page to load), then take a screenshot.",
            "inputSchema": {"type": "object", "properties": {"seconds": {"type": "number", "minimum": 0, "maximum": MAX_ESPERA_S}, "screenshot": tela}},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }),
    ]
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::cell::RefCell;

    /// Uma máquina de mentira: anota o que faria (os testes não mexem no mouse nem no teclado de ninguém).
    struct Falsa {
        tela: Retangulo,
        feito: RefCell<Vec<String>>,
        /// Onde está a janela do Bullpen (e se ele tem o foco); `teimoso`: minimizar não tira ele da frente.
        app: std::cell::Cell<Option<Retangulo>>,
        app_foco: std::cell::Cell<bool>,
        teimoso: bool,
    }

    impl Falsa {
        fn nova(x: i32, y: i32, w: u32, h: u32) -> Self {
            Falsa { tela: Retangulo { x, y, w, h }, feito: RefCell::default(), app: Default::default(), app_foco: Default::default(), teimoso: false }
        }
        fn feito(&self) -> Vec<String> {
            self.feito.take()
        }
    }

    impl Maquina for Falsa {
        fn tela(&self) -> Result<Retangulo, String> {
            Ok(self.tela)
        }
        fn capturar(&self, r: Retangulo) -> Result<RgbaImage, String> {
            self.feito.borrow_mut().push(format!("capturar {} {} {} {}", r.x, r.y, r.w, r.h));
            Ok(RgbaImage::from_pixel(r.w, r.h, image::Rgba([10, 20, 30, 255])))
        }
        fn cursor(&self) -> Option<(i32, i32)> {
            Some((self.tela.x, self.tela.y))
        }
        fn mover(&self, x: i32, y: i32) -> Result<(), String> {
            self.feito.borrow_mut().push(format!("mover {x} {y}"));
            Ok(())
        }
        fn botao(&self, b: Botao, apertado: bool) -> Result<(), String> {
            self.feito.borrow_mut().push(format!("{b:?} {}", if apertado { "baixo" } else { "cima" }));
            Ok(())
        }
        fn rolar(&self, dy: i32, dx: i32) -> Result<(), String> {
            self.feito.borrow_mut().push(format!("rolar {dy} {dx}"));
            Ok(())
        }
        fn tecla(&self, t: Tecla, apertada: bool) -> Result<(), String> {
            self.feito.borrow_mut().push(format!("{t:?} {}", if apertada { "baixo" } else { "cima" }));
            Ok(())
        }
        fn digitar(&self, texto: &str) -> Result<(), String> {
            self.feito.borrow_mut().push(format!("digitar {texto}"));
            Ok(())
        }
        fn esperar(&self, _d: Duration) {}
        fn app_no_ponto(&self, x: i32, y: i32) -> bool {
            self.app.get().is_some_and(|r| x >= r.x && y >= r.y && x < r.x + r.w as i32 && y < r.y + r.h as i32)
        }
        fn app_em_foco(&self) -> bool {
            self.app_foco.get()
        }
        fn tirar_o_app(&self) {
            self.feito.borrow_mut().push("minimizar o Bullpen".into());
            if !self.teimoso {
                self.app.set(None);
                self.app_foco.set(false);
            }
        }
    }

    #[test]
    fn o_bullpen_na_frente_sai_antes_do_clique_e_da_tecla() {
        let m = Falsa::nova(0, 0, 800, 600);
        // o Bullpen ocupa a esquerda: o clique ali minimiza ele antes e segue
        m.app.set(Some(Retangulo { x: 0, y: 0, w: 300, h: 600 }));
        let s = chamar(CLICAR, &json!({"x": 32, "y": 52, "screenshot": false}), &m).unwrap();
        assert_eq!(m.feito(), ["minimizar o Bullpen", "mover 32 52", "Esquerdo baixo", "Esquerdo cima"]);
        assert!(s.texto.contains("was minimized first"), "{}", s.texto);
        // fora dele, nada muda
        m.app.set(Some(Retangulo { x: 0, y: 0, w: 300, h: 600 }));
        let s = chamar(CLICAR, &json!({"x": 500, "y": 52, "screenshot": false}), &m).unwrap();
        assert_eq!(m.feito(), ["mover 500 52", "Esquerdo baixo", "Esquerdo cima"]);
        assert!(!s.texto.contains("minimized"));
        // o arrasto que termina nele e a rolagem em cima dele também
        assert!(chamar(ARRASTAR, &json!({"from": [500, 10], "to": [10, 10], "screenshot": false}), &m).is_ok());
        assert_eq!(m.feito().first().map(String::as_str), Some("minimizar o Bullpen"));
        // o teclado: só com o Bullpen em foco
        let s = chamar(DIGITAR, &json!({"text": "oi", "screenshot": false}), &m).unwrap();
        assert_eq!(m.feito(), ["digitar oi"]);
        assert!(!s.texto.contains("minimized"));
        m.app_foco.set(true);
        let s = chamar(TECLAS, &json!({"keys": "enter", "screenshot": false}), &m).unwrap();
        assert_eq!(m.feito().first().map(String::as_str), Some("minimizar o Bullpen"));
        assert!(s.texto.contains("was minimized first"));
    }

    #[test]
    fn o_bullpen_que_nao_sai_da_frente_impede_a_acao() {
        let mut m = Falsa::nova(0, 0, 800, 600);
        m.teimoso = true;
        m.app.set(Some(Retangulo { x: 0, y: 0, w: 800, h: 600 }));
        let Err(e) = chamar(CLICAR, &json!({"x": 32, "y": 52}), &m) else { panic!("o clique aconteceu") };
        assert!(e.contains("nothing was done"), "{e}");
        // nem o mouse se mexeu
        assert_eq!(m.feito(), ["minimizar o Bullpen"]);
        m.app_foco.set(true);
        assert!(chamar(DIGITAR, &json!({"text": "oi"}), &m).is_err());
        assert_eq!(m.feito(), ["minimizar o Bullpen"]);
    }

    #[test]
    fn escala_e_coordenadas() {
        // 2560x1440 cabe em 1568 de lado e em 1,15 MP
        let t = Retangulo { x: 0, y: 0, w: 2560, h: 1440 };
        let (w, h) = tamanho_da_captura(t);
        assert!(w <= MAX_LADO && (w as u64 * h as u64) <= MAX_PIXELS + 2000, "{w}x{h}");
        // uma tela pequena não aumenta
        assert_eq!(tamanho_da_captura(Retangulo { x: 0, y: 0, w: 800, h: 600 }), (800, 600));
        assert_eq!(para_a_tela(Retangulo { x: 0, y: 0, w: 800, h: 600 }, 10.0, 20.0), Ok((10, 20)));
        // vários monitores: a área começa em negativo
        let dois = Retangulo { x: -1920, y: 0, w: 3840, h: 1080 };
        let (w, _) = tamanho_da_captura(dois);
        assert_eq!(para_a_tela(dois, 0.0, 0.0), Ok((-1920, 0)));
        let (fim, _) = para_a_tela(dois, w as f64 - 0.5, 0.0).unwrap();
        assert!(fim <= 1919, "{fim}");
        assert_eq!(na_captura(dois, -1920, 0), (0, 0));
        // fora da captura: erro, sem mexer em nada
        assert!(para_a_tela(t, -1.0, 5.0).is_err());
        let (tw, th) = tamanho_da_captura(t);
        assert!(para_a_tela(t, tw as f64, 5.0).is_err() && para_a_tela(t, 5.0, th as f64).is_err());
        assert!(para_a_tela(t, f64::NAN, 5.0).is_err());
    }

    #[test]
    fn teclas() {
        assert_eq!(ler_teclas("ctrl+s").unwrap(), vec![vec![Tecla::Vk { vk: 0x11, estendida: false }, Tecla::Vk { vk: 0x53, estendida: false }]]);
        assert_eq!(ler_teclas("Enter").unwrap(), vec![vec![Tecla::Vk { vk: 0x0D, estendida: false }]]);
        assert_eq!(ler_teclas("alt+F4").unwrap()[0][1], Tecla::Vk { vk: 0x73, estendida: false });
        assert_eq!(ler_teclas("up").unwrap()[0][0], Tecla::Vk { vk: 0x26, estendida: true });
        assert_eq!(ler_teclas("ctrl+a ctrl+c").unwrap().len(), 2);
        assert_eq!(ler_teclas("ctrl+plus").unwrap()[0][1], Tecla::Caractere('+'));
        assert_eq!(ler_teclas("ctrl+/").unwrap()[0][1], Tecla::Caractere('/'));
        assert!(ler_teclas("").is_err());
        assert!(ler_teclas("ctrl+banana").is_err());
        assert!(ler_teclas("f25").is_err());
    }

    #[test]
    fn clicar_leva_para_a_tela_de_verdade_e_devolve_a_captura() {
        let m = Falsa::nova(0, 0, 800, 600);
        let s = chamar(CLICAR, &json!({"x": 100, "y": 50, "clicks": 2, "modifiers": ["ctrl"]}), &m).unwrap();
        assert_eq!(
            m.feito(),
            [
                "mover 100 50",
                "Vk { vk: 17, estendida: false } baixo",
                "Esquerdo baixo",
                "Esquerdo cima",
                "Esquerdo baixo",
                "Esquerdo cima",
                "Vk { vk: 17, estendida: false } cima",
                "capturar 0 0 800 600"
            ]
        );
        assert!(s.texto.starts_with("Clicked (100, 50) 2x. Screenshot") && s.imagem.is_some());
        let v = s.valor();
        assert_eq!(v["content"][1]["mimeType"], "image/jpeg");
        // sem a captura, só o texto
        let s = chamar(CLICAR, &json!({"x": 1, "y": 1, "button": "right", "screenshot": false}), &m).unwrap();
        assert!(s.imagem.is_none());
        assert_eq!(m.feito(), ["mover 1 1", "Direito baixo", "Direito cima"]);
        // fora da tela ou sem coordenadas: erro e nada feito
        assert!(chamar(CLICAR, &json!({"x": 900, "y": 1}), &m).is_err());
        assert!(chamar(CLICAR, &json!({"y": 1}), &m).is_err());
        assert!(chamar(CLICAR, &json!({"x": 1, "y": 1, "button": "quarto"}), &m).is_err());
        assert!(m.feito().is_empty());
    }

    #[test]
    fn a_captura_reduzida_e_o_zoom() {
        let m = Falsa::nova(0, 0, 3200, 1800);
        let s = chamar(VER_TELA, &json!({}), &m).unwrap();
        let (w, h) = tamanho_da_captura(m.tela);
        assert!(s.texto.contains(&format!("shown at {w}x{h}")) && s.texto.contains("The mouse is at (0, 0)"), "{}", s.texto);
        let img = image::load_from_memory(s.imagem.as_ref().unwrap()).unwrap();
        assert_eq!((img.width(), img.height()), (w, h));
        assert_eq!(m.feito(), ["capturar 0 0 3200 1800"]);
        // o zoom captura o pedaço em pixels de verdade
        let s = chamar(VER_TELA, &json!({"region": [0, 0, 100, 50]}), &m).unwrap();
        assert!(s.texto.contains("NOT for clicking"));
        let feito = m.feito();
        assert_eq!(feito.len(), 1);
        assert!(feito[0].starts_with("capturar 0 0 "), "{feito:?}");
        assert!(chamar(VER_TELA, &json!({"region": [0, 0, -1, 5]}), &m).is_err());
    }

    #[test]
    fn arrastar_rolar_digitar_teclas_e_esperar() {
        let m = Falsa::nova(0, 0, 800, 600);
        chamar(ARRASTAR, &json!({"from": [10, 10], "to": [70, 10], "screenshot": false}), &m).unwrap();
        let f = m.feito();
        assert_eq!(f.first().map(String::as_str), Some("mover 10 10"));
        assert_eq!(f[1], "Esquerdo baixo");
        assert_eq!(f.iter().rfind(|x| x.starts_with("mover")).map(String::as_str), Some("mover 70 10"));
        assert_eq!(f.last().map(String::as_str), Some("Esquerdo cima"));
        chamar(ROLAR, &json!({"x": 5, "y": 5, "direction": "down", "screenshot": false}), &m).unwrap();
        assert_eq!(m.feito(), ["mover 5 5", "rolar -3 0"]);
        assert!(chamar(ROLAR, &json!({"x": 5, "y": 5, "direction": "diagonal"}), &m).is_err());
        let s = chamar(DIGITAR, &json!({"text": "olá\nmundo", "screenshot": false}), &m).unwrap();
        assert_eq!(s.texto, "Typed 9 characters.");
        assert_eq!(m.feito(), ["digitar olá\nmundo"]);
        assert!(chamar(DIGITAR, &json!({"text": ""}), &m).is_err());
        assert!(chamar(DIGITAR, &json!({"text": "x".repeat(MAX_TEXTO + 1)}), &m).is_err());
        chamar(TECLAS, &json!({"keys": "ctrl+s", "screenshot": false}), &m).unwrap();
        assert_eq!(
            m.feito(),
            ["Vk { vk: 17, estendida: false } baixo", "Vk { vk: 83, estendida: false } baixo", "Vk { vk: 83, estendida: false } cima", "Vk { vk: 17, estendida: false } cima"]
        );
        assert!(chamar(ESPERAR, &json!({"seconds": 99}), &m).is_err());
        assert!(chamar(ESPERAR, &json!({"seconds": 0.1}), &m).unwrap().imagem.is_some());
        assert!(chamar("computer_nada", &json!({}), &m).is_err());
    }

    #[test]
    fn as_definicoes_so_onde_ha_como() {
        let d = definicoes();
        if disponivel() {
            let nomes: Vec<&str> = d.iter().filter_map(|v| v["name"].as_str()).collect();
            assert_eq!(nomes, FERRAMENTAS);
        } else {
            assert!(d.is_empty());
        }
    }
}
