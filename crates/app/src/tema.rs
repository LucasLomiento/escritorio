//! O visual do Zed desta máquina (port de `server/zed.ts` e `client/src/ide/zed.ts` do app original): o tema escolhido em
//! `~/.config/zed/settings.json` (com os `theme_overrides`), procurado em `~/.config/zed/themes`, mais as fontes e a
//! altura de linha. Sem Zed ou com tema embutido, ficam as cores padrão do app original.

use gpui::{App, Global, Hsla, Rgba};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// Fontes embutidas do Zed com o nome da fonte equivalente que o app carrega.
fn fonte_equivalente(nome: &str) -> String {
    match nome {
        ".ZedMono" | "Zed Mono" | "Lilex" | "Zed Plex Mono" => "Lilex".into(),
        ".ZedSans" | "Zed Sans" | "Zed Plex Sans" => "IBM Plex Sans".into(),
        ".SystemUIFont" => "IBM Plex Sans".into(),
        outro => outro.to_string(),
    }
}

#[derive(Clone, Debug)]
pub struct Fontes {
    pub editor: String,
    pub editor_tamanho: f32,
    pub ui: String,
    pub ui_tamanho: f32,
}

/// As cores da interface. Os nomes seguem as variáveis do app original (`--z-*`, `--v-*`, `--st-*`).
#[derive(Clone, Debug)]
pub struct Tema {
    pub escuro: bool,
    pub fontes: Fontes,
    /// Fundo da janela (`background`, com a transparência do tema).
    pub janela: Hsla,
    /// Barra de cima (`title_bar.background`).
    pub titulo: Hsla,
    pub elevado: Hsla,
    pub texto: Hsla,
    pub apagado: Hsla,
    pub fraco: Hsla,
    pub destaque: Hsla,
    pub icone: Hsla,
    pub linha: Hsla,
    pub linha_forte: Hsla,
    pub hover: Hsla,
    pub selecionado: Hsla,
    pub el_fundo: Hsla,
    pub el_hover: Hsla,
    pub sucesso: Hsla,
    pub aviso: Hsla,
    pub info: Hsla,
    pub erro: Hsla,
    // estados dos agentes
    pub st_trabalhando: Hsla,
    pub st_esperando: Hsla,
    pub st_shell: Hsla,
    pub st_pronto: Hsla,
    pub st_ocioso: Hsla,
    pub st_offline: Hsla,
    // git (a árvore, as alterações e o diff da IDE)
    pub vc_criado: Hsla,
    pub vc_modificado: Hsla,
    pub vc_apagado: Hsla,
    pub vc_conflito: Hsla,
    pub vc_ignorado: Hsla,
    pub vc_modificado_fundo: Hsla,
    /// Painéis da IDE (árvore) e as abas.
    pub painel: Hsla,
    pub abas: Hsla,
    pub aba_ativa: Hsla,
    pub foco: Hsla,
}

impl Global for Tema {}

impl Tema {
    pub fn global(cx: &App) -> &Tema {
        cx.global::<Tema>()
    }
}

/// `#rgb`, `#rgba`, `#rrggbb` ou `#rrggbbaa`.
pub fn cor(hex: &str) -> Option<Hsla> {
    let h = hex.trim().strip_prefix('#')?;
    let dig = |s: &str| u8::from_str_radix(s, 16).ok();
    let (r, g, b, a) = match h.len() {
        3 | 4 => {
            let c: Vec<u8> = h.chars().map(|c| dig(&c.to_string()).map(|v| v * 17)).collect::<Option<_>>()?;
            (c[0], c[1], c[2], if h.len() == 4 { c[3] } else { 255 })
        }
        6 | 8 => (dig(&h[0..2])?, dig(&h[2..4])?, dig(&h[4..6])?, if h.len() == 8 { dig(&h[6..8])? } else { 255 }),
        _ => return None,
    };
    Some(Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }.into())
}

/// `color-mix(in srgb, a N%, b)` do CSS: `n` de `a` e o resto de `b` (com os alfas).
pub fn misturar(a: Hsla, b: Hsla, n: f32) -> Hsla {
    let (x, y) = (gpui::Rgba::from(a), gpui::Rgba::from(b));
    let m = |p: f32, q: f32| p * n + q * (1. - n);
    Hsla::from(gpui::Rgba { r: m(x.r, y.r), g: m(x.g, y.g), b: m(x.b, y.b), a: m(x.a, y.a) })
}

fn c(hex: &str) -> Hsla {
    cor(hex).unwrap_or_default()
}

/// JSON com comentários (`//` e `/* */`) e vírgula sobrando, como o settings.json do Zed.
pub fn ler_jsonc(texto: &str) -> Option<Value> {
    let b = texto.as_bytes();
    let mut out = String::with_capacity(texto.len());
    let mut i = 0;
    let mut em_string = false;
    let chars: Vec<char> = texto.chars().collect();
    let _ = b;
    while i < chars.len() {
        let ch = chars[i];
        if em_string {
            out.push(ch);
            if ch == '\\' {
                if let Some(n) = chars.get(i + 1) {
                    out.push(*n);
                }
                i += 2;
                continue;
            }
            if ch == '"' {
                em_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            em_string = true;
            out.push(ch);
            i += 1;
        } else if ch == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    let sem_virgula = regex::Regex::new(r",(\s*[}\]])").ok()?.replace_all(&out, "$1").into_owned();
    serde_json::from_str(&sem_virgula).ok()
}

fn modo_do_omarchy() -> Option<bool> {
    let casa = nucleo::caminhos::casa();
    let cores = std::fs::read_to_string(Path::new(&casa).join(".local/state/omarchy/current/theme/colors.toml")).ok()?;
    let claro = regex::Regex::new(r#"(?m)^\s*mode\s*=\s*"light""#).ok()?.is_match(&cores);
    Some(!claro)
}

/// O tema e as fontes do Zed (o que o app original chama de `lerVisualZed`).
pub fn ler_visual_zed(pasta: &Path) -> (Option<Map<String, Value>>, bool, Fontes) {
    let cfg = std::fs::read_to_string(pasta.join("settings.json")).ok().and_then(|t| ler_jsonc(&t)).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let num = |v: Option<&Value>, d: f32| v.and_then(Value::as_f64).map(|x| x as f32).filter(|x| *x > 4.0 && *x < 64.0).unwrap_or(d);
    let fonte = |v: Option<&Value>, d: &str| v.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(fonte_equivalente).unwrap_or_else(|| d.to_string());
    let fontes = Fontes {
        editor: fonte(cfg.get("buffer_font_family"), "Lilex"),
        editor_tamanho: num(cfg.get("buffer_font_size"), 15.0),
        ui: fonte(cfg.get("ui_font_family"), "IBM Plex Sans"),
        ui_tamanho: num(cfg.get("ui_font_size"), 16.0),
    };
    let mut escuro = modo_do_omarchy().unwrap_or(true);
    let nome = match cfg.get("theme") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Object(o)) => {
            match o.get("mode").and_then(Value::as_str) {
                Some("light") => escuro = false,
                Some("dark") => escuro = true,
                _ => {}
            }
            let pega = |k: &str| o.get(k).and_then(Value::as_str).map(String::from);
            if escuro { pega("dark").or_else(|| pega("light")) } else { pega("light").or_else(|| pega("dark")) }
        }
        _ => None,
    };
    let Some(nome) = nome else { return (None, escuro, fontes) };
    let mut tema: Option<Map<String, Value>> = None;
    if let Ok(dir) = std::fs::read_dir(pasta.join("themes")) {
        let mut arquivos: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        arquivos.sort();
        for f in arquivos {
            let Some(fam) = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
            let Some(temas) = fam.get("themes").and_then(Value::as_array) else { continue };
            if let Some(achado) = temas.iter().find(|t| t.get("name").and_then(Value::as_str) == Some(nome.as_str())) {
                if let Some(estilo) = achado.get("style").and_then(Value::as_object) {
                    tema = Some(estilo.clone());
                    match achado.get("appearance").and_then(Value::as_str) {
                        Some("light") => escuro = false,
                        Some("dark") => escuro = true,
                        _ => {}
                    }
                    break;
                }
            }
        }
    }
    // theme_overrides (e o nome antigo experimental.theme_overrides) por tema
    if let Some(t) = tema.as_mut() {
        let ov = cfg.get("theme_overrides").or_else(|| cfg.get("experimental.theme_overrides")).and_then(Value::as_object);
        if let Some(ov) = ov {
            let extra = ov.get(&nome).and_then(Value::as_object).unwrap_or(ov);
            for (k, v) in extra {
                if k != "syntax" && (v.is_string() || v.is_null()) {
                    t.insert(k.clone(), v.clone());
                }
            }
        }
    }
    (tema, escuro, fontes)
}

/// Monta as cores a partir do tema do Zed (a primeira chave que existir), com os padrões do app original.
pub fn montar(tema: Option<&Map<String, Value>>, escuro: bool, fontes: Fontes) -> Tema {
    let pega = |chaves: &[&str], padrao: &str| -> Hsla {
        if let Some(t) = tema {
            for k in chaves {
                if let Some(v) = t.get(*k).and_then(Value::as_str).and_then(cor) {
                    return v;
                }
            }
        }
        c(padrao)
    };
    let destaque = pega(&["text.accent", "icon.accent"], "#6aa8ff");
    let apagado = pega(&["text.muted"], "#9aa4b8");
    Tema {
        escuro,
        fontes,
        janela: pega(&["background"], "#0f1117"),
        titulo: pega(&["title_bar.background", "elevated_surface.background"], "#151821"),
        elevado: pega(&["elevated_surface.background"], "#171a22"),
        texto: pega(&["text"], "#e6e9ef"),
        apagado,
        fraco: pega(&["text.placeholder", "text.muted"], "#6b7280"),
        destaque,
        icone: pega(&["icon"], "#e6e9ef"),
        linha: pega(&["border.variant"], "#a0b0d229"),
        linha_forte: pega(&["border"], "#a0b0d240"),
        hover: pega(&["ghost_element.hover"], "#ffffff0f"),
        selecionado: pega(&["ghost_element.selected", "element.selected"], "#7cc8ff24"),
        el_fundo: pega(&["element.background"], "#ffffff0f"),
        el_hover: pega(&["element.hover"], "#ffffff1a"),
        sucesso: pega(&["success", "created"], "#4fd18b"),
        aviso: pega(&["warning", "modified"], "#ffb547"),
        info: pega(&["info", "text.accent"], "#3cd8d2"),
        erro: pega(&["error"], "#ff6b6b"),
        st_trabalhando: pega(&["success", "created"], "#4fd18b"),
        st_esperando: pega(&["warning", "modified"], "#ffb547"),
        st_shell: pega(&["info", "text.accent"], "#3cd8d2"),
        st_pronto: destaque,
        st_ocioso: apagado,
        st_offline: apagado,
        vc_criado: pega(&["created", "version_control.added"], "#98c379"),
        vc_modificado: pega(&["modified", "version_control.modified"], "#e5c07b"),
        vc_apagado: pega(&["deleted", "version_control.deleted"], "#e06c75"),
        vc_conflito: pega(&["conflict", "version_control.conflict"], "#e5c07b"),
        vc_ignorado: pega(&["ignored", "version_control.ignored"], "#5c6370"),
        vc_modificado_fundo: pega(&["version_control.modified_background", "modified.background"], "#e5c07b26"),
        painel: pega(&["panel.background"], "#21252b"),
        abas: pega(&["tab_bar.background"], "#21252b"),
        aba_ativa: pega(&["tab.active_background"], "#282c34"),
        foco: pega(&["border.focused"], "#61afef"),
    }
}

/// A pasta das configurações do Zed: `~/.config/zed`; no Windows, `%APPDATA%\Zed`.
fn pasta_do_zed() -> PathBuf {
    #[cfg(windows)]
    if let Some(dados) = std::env::var_os("APPDATA").filter(|d| Path::new(d).is_absolute()) {
        return PathBuf::from(dados).join("Zed");
    }
    Path::new(&nucleo::caminhos::casa()).join(".config").join("zed")
}

/// Lê o Zed e põe o tema como global (e nos componentes do gpui-kit, para a busca e os menus combinarem).
pub fn carregar(cx: &mut App) {
    let (tema, escuro, fontes) = ler_visual_zed(&pasta_do_zed());
    let t = montar(tema.as_ref(), escuro, fontes);
    aplicar_nos_componentes(&t, cx);
    match &tema {
        Some(estilo) => aplicar_sintaxe(estilo, escuro, cx),
        // sem Zed (o caso comum no Windows): o realce padrão do gpui-kit é o claro, que deixava a margem dos números e a
        // linha atual brancas no app escuro
        None => {
            use gpui_kit::component::highlighter::HighlightTheme;
            gpui_kit::component::Theme::global_mut(cx).highlight_theme = if escuro { HighlightTheme::default_dark() } else { HighlightTheme::default_light() };
        }
    }
    cx.set_global(t);
}

/// As cores de sintaxe do Zed no editor (o realce do gpui-kit lê o mesmo formato de tema do Zed).
fn aplicar_sintaxe(estilo: &Map<String, Value>, escuro: bool, cx: &mut App) {
    use gpui_kit::component::highlighter::HighlightTheme;
    // valores nulos e chaves que o gpui-kit não conhece ficam de fora (ele recusaria o tema inteiro por um nulo)
    let limpo: Map<String, Value> = estilo.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect();
    let json = serde_json::json!({ "name": "Zed", "appearance": if escuro { "dark" } else { "light" }, "style": limpo });
    match serde_json::from_value::<HighlightTheme>(json) {
        Ok(h) => gpui_kit::component::Theme::global_mut(cx).highlight_theme = std::sync::Arc::new(h),
        Err(e) => eprintln!("escritorio: tema de sintaxe do Zed não entrou: {e}"),
    }
}

fn aplicar_nos_componentes(t: &Tema, cx: &mut App) {
    use gpui_kit::component::Theme;
    // `update` (e não `global_mut`): as cores e os tokens andam juntos. O fundo da raiz vem do token; com só a cor
    // trocada, ele ficava no cinza claro do tema padrão e a janela inteira saía cinza, sem a transparência.
    Theme::update(cx, |k| {
        k.font_family = t.fontes.ui.clone().into();
        k.mono_font_family = t.fontes.editor.clone().into();
        k.mono_font_size = gpui::px(t.fontes.editor_tamanho);
        k.font_size = gpui::px(13.);
        k.radius = gpui::px(6.);
        let c = &mut k.colors;
        c.foreground = t.texto;
        c.muted_foreground = t.fraco;
        c.background = gpui::transparent_black();
        c.border = t.linha;
        c.input = t.linha;
        c.ring = t.linha_forte;
        c.accent = t.hover;
        c.accent_foreground = t.texto;
        c.list_hover = t.hover;
        c.popover = t.elevado;
        c.primary = t.destaque;
        c.caret = t.destaque;
        c.selection = Hsla { a: 0.2, ..t.destaque };
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn jsonc_com_comentarios_e_virgula_sobrando() {
        let v = ler_jsonc("{ // nome\n \"a\": \"x//y\", /* bloco */ \"b\": [1, 2,], }").unwrap();
        assert_eq!(v["a"], "x//y");
        assert_eq!(v["b"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn cores_em_hex() {
        let x: Rgba = cor("#0c0b0cbf").unwrap().into();
        assert!((x.a - 0.749).abs() < 0.01);
        assert!(cor("#fff").is_some());
        assert!(cor("azul").is_none());
    }
}
