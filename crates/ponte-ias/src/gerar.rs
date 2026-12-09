//! A ferramenta `gerar_imagem`: gera (ou edita, a partir de referências) uma imagem com as outras IAs da pessoa, na
//! ordem da linha "Gerar imagem" da tabela de quem faz o quê ([`crate::roteamento`]): a principal e, se ela falhar ou
//! estiver sem cota, a alternativa. A imagem nasce na pasta do programa (o app só lê lá) e o servidor a copia, em PNG,
//! para o `output` (dentro da pasta da sessão; nunca por cima de um arquivo sem `overwrite`).
//!
//! - **ChatGPT** (o Codex CLI): `codex exec [--image <referência>]… --sandbox read-only --skip-git-repo-check --json
//!   --cd <pasta> --output-last-message <arquivo> -`, com o pedido (que começa com `$imagegen`, o skill de imagem do
//!   Codex, e pede a ferramenta de imagem embutida) pela entrada. A ferramenta roda no servidor da OpenAI e o próprio
//!   Codex grava o arquivo em `$CODEX_HOME/generated_images/` (padrão `~/.codex/generated_images/`); o sandbox read-only
//!   só impede o modelo de copiar para o projeto (quem copia é o servidor). A imagem: um caminho dos eventos do `--json`
//!   ou da resposta final que exista dentro de `generated_images`; senão, a mais nova de lá criada depois do começo da
//!   chamada. Não vale no plano Gratuito; gasta de 3 a 5 vezes a cota de um pedido.
//! - **Gemini** (o Antigravity CLI): `agy [--add-dir <pasta de fora>]… --mode accept-edits --settings <regras>
//!   --print-timeout <s>s` e o pedido no `-p` (`--output-format json`) ou pela entrada (`stream-json`), como nas
//!   perguntas. Não é o modo `plan` (que só tem `read_file` e `run_command`), e as regras desta chamada negam a escrita de
//!   arquivos, todo comando, a web e o MCP (no `agy`, negar ganha de permitir); a ferramenta `generate_image` (o Nano
//!   Banana) não é uma ação de permissão. A imagem fica em `~/.gemini/antigravity-cli/brain/<conversation_id>/` (o id
//!   vem na saída JSON): a mais nova de lá criada depois do começo. Sai em JPEG, sem transparência.
//!
//! Nada disso foi conferido rodando os programas de verdade: segue a documentação deles e projetos de terceiros (ver o
//! `docs/INVENTARIO.md`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use image::RgbaImage;
use serde_json::{Value, json};

use crate::Ia;
use crate::ajustes::Cli;
use crate::executor::{self, Comando, Formato, Saidas};
use crate::imagens::{self, Contexto};
use crate::roteamento::{Rota, Situacao, Tarefa};

/// O nome da ferramenta.
pub const FERRAMENTA: &str = "gerar_imagem";

/// O máximo de referências.
pub const MAX_REFERENCIAS: usize = 8;

/// A definição da ferramenta (em inglês: é para o Claude), com a ordem da [`Rota`] dela. `so_quando_pedir`: todas as
/// IAs da linha estão no modo "Só quando eu pedir".
pub fn definicao(rota: &Rota, s: &Situacao, so_quando_pedir: bool) -> Value {
    let como = |ia: Ia| match ia {
        Ia::Chatgpt => "ChatGPT (the Codex image tool: native transparent backgrounds and edits from reference images; each image uses 3-5x the user's normal ChatGPT quota)",
        _ => "Gemini (Nano Banana through the Antigravity CLI: JPEG without transparency, small quota)",
    };
    let ordem: Vec<&str> = rota.ordem().into_iter().map(como).collect();
    let mut d = format!(
        "Generate or edit an image with the user's other AIs and save it as a PNG inside the project folder. Order set in Bullpen: {}; the next one is tried when one fails or is over quota. Returns which AI made it, the path, the size and a preview. Outputs are at least about 1024 px and never exact pixel art: for sprites or tiles call pixelizar_imagem afterwards (background \"auto\" makes the background transparent). Pass existing sprites or screenshots in `reference` to keep the style and palette, or to edit them; generate one frame per call. The prompt and the references are sent to that AI's company. It can take a few minutes.",
        ordem.join(", then ")
    );
    if rota.ordem().iter().any(|ia| s.aviso(*ia, Tarefa::GerarImagem).is_some()) {
        d.push_str(" On this user's ChatGPT Go plan, image generation may not be available.");
    }
    if so_quando_pedir {
        d.push_str(" Only call this tool when the user explicitly asks for an image.");
    }
    json!({
        "name": FERRAMENTA,
        "title": "Generate image",
        "description": d,
        "inputSchema": {
            "type": "object",
            "properties": {
                "prompt": {"type": "string", "description": "What to draw (or how to change the reference): subject, style, colours, composition. Self-contained: the other AI does not see this conversation."},
                "output": {"type": "string", "description": "Where to save the PNG (must end in .png), absolute or relative to the project folder; only inside the project folder."},
                "reference": {
                    "anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}],
                    "description": "Optional reference images (PNG, JPEG, WebP or GIF) to edit or to follow for style and palette, absolute or relative to the project folder."
                },
                "transparent_background": {"type": "boolean", "description": "Ask for a transparent background (only ChatGPT makes real transparency; otherwise run pixelizar_imagem with background \"auto\")."},
                "size": {"type": "string", "description": "Optional size or aspect hint, for example \"1024x1024\", \"1536x1024\" or \"16:9\". Small sizes such as 32x32 are generated larger: scale them down with pixelizar_imagem."},
                "overwrite": {"type": "boolean", "description": "Replace the output file if it already exists (default false)."}
            },
            "required": ["prompt", "output"],
            "additionalProperties": false
        }
    })
}

/// O que o Claude pediu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pedido {
    pub prompt: String,
    pub saida: PathBuf,
    pub referencias: Vec<PathBuf>,
    pub transparente: bool,
    pub tamanho: Option<String>,
}

/// Lê e confere os argumentos: o pedido, a saída (um `.png` dentro da pasta da sessão, que não exista sem `overwrite`)
/// e as referências (imagens que existem).
pub fn ler_pedido(a: &Value, ctx: &Contexto) -> Result<Pedido, String> {
    let prompt = imagens::texto(a, "prompt").ok_or_else(|| tr!("falta o argumento prompt (o que desenhar)").to_string())?.to_string();
    let saida = ctx.caminho(imagens::texto(a, "output").ok_or_else(|| tr!("falta o argumento output (onde gravar o .png)").to_string())?);
    let lista: Vec<String> = match a.get("reference") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(v)) => v.iter().filter_map(Value::as_str).map(String::from).collect(),
        Some(_) => return Err(tr!("reference precisa ser o caminho de uma imagem ou uma lista de caminhos").to_string()),
    };
    let mut referencias: Vec<PathBuf> = Vec::new();
    for r in lista.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
        let p = ctx.caminho(r);
        if !p.is_file() {
            return Err(trf!("não achei a imagem {caminho}", caminho = p.display()));
        }
        if !executor::eh_imagem(&p) {
            return Err(trf!("a referência precisa ser uma imagem PNG, JPEG, WebP ou GIF: {caminho}", caminho = p.display()));
        }
        if !referencias.contains(&p) {
            referencias.push(p);
        }
    }
    if referencias.len() > MAX_REFERENCIAS {
        return Err(trf!("no máximo {n} referências", n = MAX_REFERENCIAS));
    }
    let tamanho = match imagens::texto(a, "size") {
        None => None,
        Some(t) if t.chars().count() <= 40 && !t.chars().any(char::is_control) => Some(t.to_string()),
        Some(t) => return Err(trf!("size inválido: {valor} (use algo como \"1024x1024\" ou \"16:9\")", valor = t)),
    };
    let entradas: Vec<&Path> = referencias.iter().map(PathBuf::as_path).collect();
    ctx.conferir_saida(&saida, &entradas, imagens::sim(a, "overwrite"))?;
    Ok(Pedido { prompt, saida, referencias, transparente: imagens::sim(a, "transparent_background"), tamanho })
}

/// O texto do pedido para a outra IA (em inglês).
pub fn texto_do_pedido(ia: Ia, p: &Pedido) -> String {
    let mut t = String::new();
    match ia {
        // o skill de imagem do Codex, e a ferramenta embutida dele
        Ia::Chatgpt => t.push_str("$imagegen You are helping another AI assistant (Claude Code). Use your built-in image generation tool to create exactly one image as described below."),
        _ => t.push_str("You are helping another AI assistant (Claude Code). Call your built-in image generation tool (generate_image) right now to create exactly one image as described below."),
    }
    if !p.referencias.is_empty() {
        match ia {
            Ia::Chatgpt => t.push_str(" The attached image(s) are references: edit them if the request asks for a change, otherwise follow their style, palette and subject."),
            _ => {
                t.push_str(" First open and look at these reference image files with read_file:");
                for r in &p.referencias {
                    t.push_str(&format!(" {};", r.display()));
                }
                t.push_str(" edit them if the request asks for a change, otherwise follow their style, palette and subject.");
            }
        }
    }
    if p.transparente {
        match ia {
            Ia::Chatgpt => t.push_str(" The image must have a genuinely transparent background (alpha channel)."),
            _ => t.push_str(" Put the subject on a plain, flat, single-colour background that is easy to remove."),
        }
    }
    if let Some(tam) = &p.tamanho {
        t.push_str(&format!(" Target size or aspect: {tam} (if it is smaller than the tool allows, use the smallest allowed size with the same aspect ratio; it will be scaled down later)."));
    }
    t.push_str(" Do not write, move or copy any files and do not run any commands: just generate the image.");
    match ia {
        Ia::Chatgpt => t.push_str(" When done, reply with only the absolute path of the saved image file."),
        _ => t.push_str(" When done, reply with one short sentence."),
    }
    t.push_str(&format!("\n\nImage request:\n{}\n", p.prompt.trim()));
    t
}

/// As regras do `agy` para gerar imagem (o `--settings` desta chamada): nenhum comando, nenhuma escrita, nada de web nem
/// de MCP. A leitura (das referências) fica.
pub fn permissoes_do_agy() -> Value {
    json!({"permissions": {"deny": ["write_file(*)", "command(*)", "unsandboxed(*)", "read_url(*)", "execute_url(*)", "mcp(*)"]}})
}

/// Monta o comando de uma IA para o pedido.
pub fn montar(ia: Ia, programa: &Path, p: &Pedido, pasta: &Path, tmp: &Path, tempo_maximo: Duration) -> Result<Comando, String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let texto = |p: &Path| p.to_string_lossy().into_owned();
    let pedido = texto_do_pedido(ia, p);
    let cli = Cli::do_caminho(ia, programa);
    let mut c = Comando { ia, programa: programa.to_path_buf(), cli, args: Vec::new(), entrada: None, pasta: pasta.to_path_buf(), env: Vec::new(), saida_em: None, formato: Formato::Texto, regras: None, modelo: None, api: None };
    let _ = std::fs::create_dir_all(tmp);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    match (ia, cli) {
        (Ia::Chatgpt, Cli::Codex) => {
            let saida = tmp.join(format!("codex-imagem-{}-{n}.txt", std::process::id()));
            let mut a = vec!["exec".to_string()];
            for r in &p.referencias {
                a.extend(["--image".to_string(), texto(r)]);
            }
            a.extend(["--sandbox", "read-only", "--skip-git-repo-check", "--json"].map(String::from));
            if let Some((exe, raiz)) = executor::codex_nativo(programa) {
                c.programa = exe;
                c.env.push(("CODEX_MANAGED_PACKAGE_ROOT".to_string(), texto(&raiz)));
                c.env.push(("CODEX_MANAGED_BY_NPM".to_string(), "1".to_string()));
            }
            a.extend(["--cd".to_string(), texto(pasta), "--output-last-message".to_string(), texto(&saida), "-".to_string()]);
            (c.args, c.entrada, c.saida_em) = (a, Some(pedido), Some(saida));
        }
        (Ia::Gemini, Cli::Antigravity) => {
            // as referências de fora da pasta da sessão: a pasta delas entra com o --add-dir
            let base = std::fs::canonicalize(pasta).unwrap_or_else(|_| pasta.to_path_buf());
            let mut de_fora: Vec<PathBuf> = Vec::new();
            for r in &p.referencias {
                if std::fs::canonicalize(r).unwrap_or_else(|_| r.clone()).starts_with(&base) {
                    continue;
                }
                if let Some(d) = r.parent().map(Path::to_path_buf).filter(|d| !de_fora.contains(d)) {
                    de_fora.push(d);
                }
            }
            for d in de_fora {
                c.args.extend(["--add-dir".to_string(), texto(&d)]);
            }
            let regras = tmp.join(format!("agy-imagem-{}-{n}.json", std::process::id()));
            std::fs::write(&regras, permissoes_do_agy().to_string()).map_err(|e| trf!("não consegui gravar as regras do agy: {e}", e))?;
            c.args.extend(["--mode", "accept-edits", "--settings"].map(String::from));
            c.args.push(texto(&regras));
            c.args.push("--print-timeout".to_string());
            c.args.push(format!("{}s", executor::tempo_do_agy(tempo_maximo)));
            c.regras = Some(regras);
            if executor::pedido_no_argumento(programa, &c.args, &pedido) {
                c.args.extend(["--output-format", "json", "-p"].map(String::from));
                c.args.push(pedido);
                c.formato = Formato::Json;
            } else {
                c.args.extend(["--input-format", "stream-json", "--output-format", "stream-json"].map(String::from));
                c.entrada = Some(format!("{}\n", json!({"event": "user", "message": {"content": pedido}})));
                c.formato = Formato::StreamJson;
            }
            c.env.extend([("AGY_CLI_DISABLE_AUTO_UPDATE", "true"), ("NO_COLOR", "1")].map(|(k, v)| (k.to_string(), v.to_string())));
        }
        (Ia::Gemini, _) => return Err(tr!("o Gemini só gera imagem pelo Antigravity CLI (agy); o Gemini CLI não gera").to_string()),
        _ => return Err(trf!("o {ia} não gera imagem", ia = ia.nome())),
    }
    Ok(c)
}

/// A pasta pessoal (no Windows o `USERPROFILE`, nos outros o `HOME`), onde o Codex e o `agy` guardam as coisas deles.
pub fn pasta_pessoal() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) { var("USERPROFILE").or_else(|| var("HOME")) } else { var("HOME") }
}

/// Onde o Codex grava as imagens: `$CODEX_HOME/generated_images` (sem a variável, `~/.codex/generated_images`).
pub fn imagens_do_codex() -> Option<PathBuf> {
    let home = std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| pasta_pessoal().map(|p| p.join(".codex")))?;
    Some(home.join("generated_images"))
}

/// Onde o `agy` guarda as conversas (e as imagens delas): `~/.gemini/antigravity-cli/brain`.
pub fn conversas_do_agy() -> Option<PathBuf> {
    Some(pasta_pessoal()?.join(".gemini").join("antigravity-cli").join("brain"))
}

fn eh_imagem_gerada(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp"))
}

/// As imagens dentro de `raiz` (até 4 pastas abaixo) modificadas a partir de `desde`, da mais nova para a mais velha;
/// as referências copiadas (`ref-…`) e as miniaturas (`…thumb…`) ficam de fora. Só lê.
pub fn imagens_novas(raiz: &Path, desde: SystemTime) -> Vec<PathBuf> {
    fn andar(d: &Path, nivel: u32, desde: SystemTime, v: &mut Vec<(SystemTime, PathBuf)>) {
        let Ok(entradas) = std::fs::read_dir(d) else { return };
        for e in entradas.flatten() {
            let p = e.path();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                if nivel < 4 {
                    andar(&p, nivel + 1, desde, v);
                }
                continue;
            }
            let nome = e.file_name().to_string_lossy().to_ascii_lowercase();
            if !eh_imagem_gerada(&p) || nome.starts_with("ref-") || nome.contains("thumb") {
                continue;
            }
            if let Ok(t) = meta.modified()
                && t >= desde
            {
                v.push((t, p));
            }
        }
    }
    let mut v = Vec::new();
    andar(raiz, 0, desde, &mut v);
    v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    v.into_iter().map(|(_, p)| p).collect()
}

/// Todos os textos de um JSON (os valores, recursivamente).
fn textos_do_json(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| textos_do_json(x, out)),
        Value::Object(o) => o.values().for_each(|x| textos_do_json(x, out)),
        _ => {}
    }
}

/// Os objetos JSON da saída: a saída inteira, ou uma linha por objeto (o `--json` do Codex, o `stream-json` do `agy`).
fn objetos(saida: &str) -> Vec<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(saida.trim()) {
        return vec![v];
    }
    saida.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).collect()
}

/// Os textos de erro dos eventos JSON da saída: os eventos com "error" ou "fail" no tipo (o `error` e o `turn.failed` do
/// `--json` do Codex) e o `error` de qualquer evento. Não pega o resto (que pode repetir o pedido).
pub fn erros_dos_eventos(saida: &str) -> String {
    let mut v = Vec::new();
    for o in objetos(saida).iter().filter(|o| o.is_object()) {
        let tipo = ["type", "event", "status"].iter().filter_map(|k| o.get(*k).and_then(Value::as_str)).collect::<Vec<_>>().join(" ").to_ascii_lowercase();
        if tipo.contains("error") || tipo.contains("fail") {
            textos_do_json(o, &mut v);
        } else if let Some(e) = o.get("error") {
            textos_do_json(e, &mut v);
        }
    }
    v.join("
")
}

/// A imagem que o Codex gerou: um caminho dos eventos do `--json` ou da resposta final que exista dentro de
/// `generated_images` (o último citado); senão a mais nova de lá desde `desde`.
pub fn imagem_do_codex(s: &Saidas, raiz: &Path, desde: SystemTime) -> Option<PathBuf> {
    let base = imagens::real(raiz);
    let mut candidatos = Vec::new();
    for v in objetos(&s.stdout) {
        textos_do_json(&v, &mut candidatos);
    }
    if let Some(r) = &s.do_arquivo {
        candidatos.extend(r.lines().map(|l| l.trim().trim_matches(|c| matches!(c, '`' | '"' | '\'' | '*' | '<' | '>' | '.' | ',' | ';')).to_string()));
    }
    let citado = candidatos.iter().rev().map(|c| PathBuf::from(c.trim())).find(|p| p.is_absolute() && eh_imagem_gerada(p) && p.is_file() && imagens::real(p).starts_with(&base));
    citado.or_else(|| imagens_novas(raiz, desde).into_iter().next())
}

/// O `conversation_id` da saída do `agy` (no JSON ou num dos eventos), se tiver só letras, números, `-` e `_`.
pub fn conversa_do_agy(saida: &str) -> Option<String> {
    fn achar(v: &Value) -> Option<String> {
        match v {
            Value::Object(o) => o
                .iter()
                .find_map(|(k, x)| (k == "conversation_id" || k == "conversationId").then(|| x.as_str().map(String::from)).flatten())
                .or_else(|| o.values().find_map(achar)),
            Value::Array(a) => a.iter().find_map(achar),
            _ => None,
        }
    }
    objetos(saida).iter().find_map(achar).filter(|id| !id.is_empty() && id.len() <= 200 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

/// A imagem que o `agy` gerou: a mais nova da pasta da conversa (sem o id, de todas as conversas) desde `desde`.
pub fn imagem_do_agy(s: &Saidas, raiz: &Path, desde: SystemTime) -> Option<PathBuf> {
    let pasta = match conversa_do_agy(&s.stdout) {
        Some(id) => raiz.join(id),
        None => raiz.to_path_buf(),
    };
    imagens_novas(&pasta, desde).into_iter().next()
}

/// Por que a IA não gerou: a cota (ou o limite de uso) ou o plano.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falha {
    Cota,
    Plano,
}

/// O motivo da falha no texto que o programa escreveu (sem diferença de maiúsculas).
pub fn classificar(texto: &str) -> Option<Falha> {
    let t = texto.to_lowercase();
    let algum = |v: &[&str]| v.iter().any(|a| t.contains(a));
    if algum(&[
        "not available on your plan",
        "not available for your plan",
        "not available on the free",
        "not available for free",
        "not included in your plan",
        "upgrade your plan",
        "requires a paid plan",
        "image generation is not available",
        "image generation is disabled",
        "image generation is not enabled",
    ]) {
        return Some(Falha::Plano);
    }
    if executor::tem_numero(&t, "429") || algum(&["resource_exhausted", "quota", "rate limit", "rate_limit", "too many requests", "usage limit", "at capacity"]) {
        return Some(Falha::Cota);
    }
    None
}

/// A imagem gerada, aberta (o que o crate `image` lê: PNG, JPEG, WebP) e gravada em PNG no `saida`.
pub fn copiar_como_png(origem: &Path, saida: &Path) -> Result<RgbaImage, String> {
    let img = imagens::abrir(origem, imagens::MAX_PIXELS)?;
    imagens::gravar(saida, &img)?;
    Ok(img)
}

/// O PNG que vai junto: o da imagem, se couber em [`imagens::MAX_IMAGEM_JUNTO`]; senão reduzido (o lado maior em 1024,
/// 768, 512, 384 ou 256) até caber. Devolve também o tamanho da que vai, se foi reduzida.
pub fn previa(img: &RgbaImage) -> (Option<Vec<u8>>, Option<(u32, u32)>) {
    if let Ok(v) = imagens::png(img)
        && v.len() <= imagens::MAX_IMAGEM_JUNTO
    {
        return (Some(v), None);
    }
    let maior = img.width().max(img.height()).max(1);
    for lado in [1024u32, 768, 512, 384, 256] {
        if lado >= maior {
            continue;
        }
        let (w, h) = (((img.width() as u64 * lado as u64) / maior as u64).max(1) as u32, ((img.height() as u64 * lado as u64) / maior as u64).max(1) as u32);
        let menor = image::imageops::resize(img, w, h, image::imageops::FilterType::Triangle);
        if let Ok(v) = imagens::png(&menor)
            && v.len() <= imagens::MAX_IMAGEM_JUNTO
        {
            return (Some(v), Some((w, h)));
        }
    }
    (None, None)
}

/// O tamanho pedido, se for `LxA` (com `x` ou `×`).
pub fn tamanho_pedido(t: &str) -> Option<(u32, u32)> {
    let t = t.trim().to_ascii_lowercase().replace('×', "x");
    let (w, h) = t.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

#[cfg(test)]
mod testes {
    use super::*;
    use image::Rgba;

    fn ctx() -> (tempfile::TempDir, Contexto) {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().join("proj");
        std::fs::create_dir_all(&pasta).unwrap();
        let c = Contexto { pasta, temp: dir.path().join("tmp"), max_pixels: imagens::MAX_PIXELS };
        (dir, c)
    }

    #[test]
    fn le_e_confere_o_pedido() {
        let (_d, c) = ctx();
        RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255])).save(c.pasta.join("ref.png")).unwrap();
        let p = ler_pedido(&json!({"prompt": "um gato", "output": "arte/gato.png", "reference": "ref.png", "transparent_background": true, "size": "32x32"}), &c).unwrap();
        assert_eq!(p.saida, c.pasta.join("arte").join("gato.png"));
        assert_eq!(p.referencias, [c.pasta.join("ref.png")]);
        assert!(p.transparente);
        assert_eq!(p.tamanho.as_deref(), Some("32x32"));
        // sem prompt, fora da pasta, não .png, referência que não existe ou não é imagem
        assert!(ler_pedido(&json!({"output": "a.png"}), &c).unwrap_err().contains("prompt"));
        assert!(ler_pedido(&json!({"prompt": "x", "output": "../fora.png"}), &c).unwrap_err().starts_with("só gravo dentro"));
        assert!(ler_pedido(&json!({"prompt": "x", "output": "a.jpg"}), &c).unwrap_err().contains(".png"));
        assert!(ler_pedido(&json!({"prompt": "x", "output": "a.png", "reference": ["sumiu.png"]}), &c).unwrap_err().starts_with("não achei a imagem"));
        std::fs::write(c.pasta.join("notas.txt"), "x").unwrap();
        assert!(ler_pedido(&json!({"prompt": "x", "output": "a.png", "reference": "notas.txt"}), &c).unwrap_err().contains("PNG, JPEG"));
        // por cima: só com overwrite; nunca por cima da referência
        std::fs::write(c.pasta.join("a.png"), "x").unwrap();
        assert!(ler_pedido(&json!({"prompt": "x", "output": "a.png"}), &c).unwrap_err().contains("overwrite"));
        assert!(ler_pedido(&json!({"prompt": "x", "output": "a.png", "overwrite": true}), &c).is_ok());
        assert!(ler_pedido(&json!({"prompt": "x", "output": "ref.png", "reference": "ref.png", "overwrite": true}), &c).unwrap_err().contains("própria imagem"));
    }

    #[test]
    fn os_comandos_das_duas_ias() {
        let (_d, c) = ctx();
        RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255])).save(c.pasta.join("ref.png")).unwrap();
        let p = Pedido { prompt: "um gato".into(), saida: c.pasta.join("g.png"), referencias: vec![c.pasta.join("ref.png")], transparente: true, tamanho: None };
        let codex = montar(Ia::Chatgpt, Path::new("/bin/codex"), &p, &c.pasta, &c.temp, Duration::from_secs(600)).unwrap();
        let r = c.pasta.join("ref.png").to_string_lossy().into_owned();
        let s = codex.saida_em.clone().unwrap().to_string_lossy().into_owned();
        let pasta = c.pasta.to_string_lossy().into_owned();
        assert_eq!(codex.args, ["exec", "--image", &r, "--sandbox", "read-only", "--skip-git-repo-check", "--json", "--cd", &pasta, "--output-last-message", &s, "-"]);
        let e = codex.entrada.unwrap();
        assert!(e.starts_with("$imagegen ") && e.contains("genuinely transparent") && e.ends_with("Image request:\num gato\n"), "{e}");
        let agy = montar(Ia::Gemini, Path::new("/bin/agy"), &p, &c.pasta, &c.temp, Duration::from_secs(600)).unwrap();
        assert_eq!(&agy.args[..3], ["--mode", "accept-edits", "--settings"]);
        assert!(!agy.args.iter().any(|a| a == "plan" || a == "--sandbox" || a.contains("dangerously")));
        let regras: Value = serde_json::from_str(&std::fs::read_to_string(agy.regras.as_ref().unwrap()).unwrap()).unwrap();
        assert_eq!(regras["permissions"]["deny"][1], "command(*)");
        assert!(regras["permissions"].get("allow").is_none());
        assert_eq!(agy.formato, Formato::Json);
        assert!(agy.args.last().unwrap().contains("generate_image") && agy.args.last().unwrap().contains("ref.png"));
        // o Gemini CLI e o Nemotron não geram
        assert!(montar(Ia::Gemini, Path::new("/bin/gemini"), &p, &c.pasta, &c.temp, Duration::from_secs(60)).is_err());
        assert!(montar(Ia::Nemotron, Path::new("/bin/codex"), &p, &c.pasta, &c.temp, Duration::from_secs(60)).is_err());
    }

    #[test]
    fn acha_a_imagem_de_cada_programa() {
        let dir = tempfile::tempdir().unwrap();
        let antes = SystemTime::now() - Duration::from_secs(60);
        let raiz = dir.path().join("generated_images");
        std::fs::create_dir_all(raiz.join("sessao")).unwrap();
        let img = raiz.join("sessao").join("ig_1.png");
        std::fs::write(&img, "x").unwrap();
        std::fs::write(raiz.join("sessao").join("notas.txt"), "x").unwrap();
        // citada no --json
        let s = Saidas { ok: true, stdout: format!("{}\n", json!({"type": "item.completed", "item": {"type": "image_generation", "path": img.display().to_string()}})), ..Default::default() };
        assert_eq!(imagem_do_codex(&s, &raiz, SystemTime::now() + Duration::from_secs(60)), Some(img.clone()));
        // citada só na resposta final, entre crases
        let s = Saidas { ok: true, do_arquivo: Some(format!("`{}`.", img.display())), ..Default::default() };
        assert_eq!(imagem_do_codex(&s, &raiz, SystemTime::now() + Duration::from_secs(60)), Some(img.clone()));
        // um caminho de fora do generated_images não vale; sem nada citado, a mais nova
        let fora = dir.path().join("fora.png");
        std::fs::write(&fora, "x").unwrap();
        let s = Saidas { ok: true, do_arquivo: Some(fora.display().to_string()), ..Default::default() };
        assert_eq!(imagem_do_codex(&s, &raiz, antes), Some(img.clone()));
        assert_eq!(imagem_do_codex(&s, &raiz, SystemTime::now() + Duration::from_secs(60)), None);
        // o agy: o id da conversa no JSON e a pasta dela (sem as referências copiadas)
        let brain = dir.path().join("brain");
        std::fs::create_dir_all(brain.join("abc-1").join("scratch")).unwrap();
        std::fs::create_dir_all(brain.join("outra")).unwrap();
        std::fs::write(brain.join("outra").join("x.png"), "x").unwrap();
        std::fs::write(brain.join("abc-1").join("ref-0.png"), "x").unwrap();
        let gerada = brain.join("abc-1").join("scratch").join("gato.jpg");
        std::fs::write(&gerada, "x").unwrap();
        let s = Saidas { ok: true, stdout: json!({"status": "SUCCESS", "conversation_id": "abc-1", "response": "ok"}).to_string(), ..Default::default() };
        assert_eq!(conversa_do_agy(&s.stdout).as_deref(), Some("abc-1"));
        assert_eq!(imagem_do_agy(&s, &brain, antes), Some(gerada));
        // no stream-json, num evento; um id estranho não vale
        assert_eq!(conversa_do_agy("{\"event\":\"x\"}\n{\"event\":\"result\",\"result\":{\"conversationId\":\"z9\"}}").as_deref(), Some("z9"));
        assert_eq!(conversa_do_agy(&json!({"conversation_id": "../../etc"}).to_string()), None);
    }

    #[test]
    fn falhas_previa_e_tamanho() {
        assert_eq!(classificar("Error: RESOURCE_EXHAUSTED (429)"), Some(Falha::Cota));
        assert_eq!(classificar("You've hit your usage limit"), Some(Falha::Cota));
        assert_eq!(classificar("Image generation is not available on the Free plan"), Some(Falha::Plano));
        assert_eq!(classificar("deu ruim 4290"), None);
        // uma imagem com ruído (um PNG grande): a prévia vem reduzida até caber
        let mut x: u32 = 1;
        let grande = RgbaImage::from_fn(1400, 1000, |_, _| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            Rgba([(x >> 24) as u8, (x >> 16) as u8, (x >> 8) as u8, 255])
        });
        let (png, reduzida) = previa(&grande);
        assert!(png.unwrap().len() <= imagens::MAX_IMAGEM_JUNTO);
        let (w, h) = reduzida.unwrap();
        assert!(w < 1400 && h < 1000 && w > h);
        let pequena = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 0]));
        assert_eq!(previa(&pequena).1, None);
        assert_eq!(tamanho_pedido(" 32×32 "), Some((32, 32)));
        assert_eq!(tamanho_pedido("16:9"), None);
    }
}
