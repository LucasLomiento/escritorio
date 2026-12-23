//! As cores do app. De onde vêm (a escolha "Tema de cores" das Configurações, [`Origem`]):
//! - o VS Code desta máquina (`tema_vscode`): o tema de `workbench.colorTheme`, ou um dos temas instalados;
//! - o Zed (port de `server/zed.ts` e `client/src/ide/zed.ts` do app original): o tema escolhido em
//!   `~/.config/zed/settings.json` (com os `theme_overrides`), procurado em `~/.config/zed/themes`, mais as fontes;
//! - as cores padrão do app original.
//!
//! No automático, o Zed quando ele está configurado; senão o VS Code, se instalado. O `settings.json` do editor seguido
//! é vigiado ([`vigiar`]): trocar o tema lá troca aqui.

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
    /// A altura da linha do editor em pixels (a do VS Code); `None` = a do gpui-kit.
    pub editor_altura_linha: Option<f32>,
    /// `Some(false)` desliga as ligaduras no editor (o padrão do VS Code); `None` = as da fonte.
    pub editor_ligaduras: Option<bool>,
}

impl Default for Fontes {
    fn default() -> Self {
        Fontes { editor: "Lilex".into(), editor_tamanho: 15.0, ui: "IBM Plex Sans".into(), ui_tamanho: 16.0, editor_altura_linha: None, editor_ligaduras: None }
    }
}

/// As cores do editor de código (o do gpui-kit): o texto sem realce, os números das linhas, a seleção e o cursor.
#[derive(Clone, Debug)]
pub struct CoresEditor {
    pub texto: Hsla,
    /// Os números das linhas (e o da linha do cursor), pela margem do editor (`GutterStyle`).
    pub numero: Hsla,
    pub numero_atual: Hsla,
    pub selecao: Hsla,
    pub cursor: Hsla,
    /// A busca no arquivo (Ctrl+F): as ocorrências, a atual e o trecho de "Buscar na seleção" (no VS Code,
    /// `editor.findMatchHighlightBackground`, `editor.findMatchBackground` e `editor.findRangeHighlightBackground`).
    pub achado: Hsla,
    pub achado_atual: Hsla,
    pub achado_escopo: Hsla,
}

/// As caixas por cima do editor (o erro e o hover ao passar o mouse, o autocompletar, as ações de código, o renomear):
/// sempre opacas. No VS Code, `editorHoverWidget.*` (que cai em `editorWidget.*`) e `editorError.foreground`…
#[derive(Clone, Debug)]
pub struct CoresCaixa {
    pub fundo: Hsla,
    pub borda: Hsla,
    pub texto: Hsla,
    /// A fonte e o código do diagnóstico (`pyright(reportCallIssue)`).
    pub fraco: Hsla,
    pub erro: Hsla,
    pub aviso: Hsla,
    pub info: Hsla,
    pub dica: Hsla,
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
    /// Painéis da IDE (árvore) e as abas.
    pub painel: Hsla,
    pub abas: Hsla,
    pub aba_ativa: Hsla,
    pub foco: Hsla,
    pub editor: CoresEditor,
    pub caixa: CoresCaixa,
    /// As cores do terminal quando o tema traz as dele (o VS Code); `None` = as do foot com o texto do tema.
    pub terminal: Option<terminal::Cores>,
}

impl Global for Tema {}

impl Tema {
    pub fn global(cx: &App) -> &Tema {
        cx.global::<Tema>()
    }

    /// Um véu por cima do fundo (realce, faixa sutil): branco no tema escuro, preto no claro.
    pub fn tinta(&self, alfa: f32) -> Hsla {
        tinta(self.escuro, alfa)
    }
}

/// Um véu por cima do fundo: branco no tema escuro, preto (um pouco mais leve) no claro.
pub fn tinta(escuro: bool, alfa: f32) -> Hsla {
    if escuro { gpui::hsla(0., 0., 1., alfa) } else { gpui::hsla(0., 0., 0., alfa * 0.8) }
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
        ..Fontes::default()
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
            if let Some(achado) = temas.iter().find(|t| t.get("name").and_then(Value::as_str) == Some(nome.as_str()))
                && let Some(estilo) = achado.get("style").and_then(Value::as_object) {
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
    let texto = pega(&["text"], "#e6e9ef");
    let fraco = pega(&["text.placeholder", "text.muted"], "#6b7280");
    // as caixas por cima do editor: a superfície elevada sobre o fundo da janela, opaca (o fundo do Zed pode ter
    // transparência)
    let opaco = crate::tema_vscode::sobre(pega(&["background"], "#0f1117"), if escuro { c("#000000") } else { c("#ffffff") });
    let caixa_fundo = crate::tema_vscode::sobre(pega(&["elevated_surface.background"], "#171a22"), opaco);
    let caixa = CoresCaixa {
        fundo: caixa_fundo,
        borda: crate::tema_vscode::sobre(pega(&["border"], "#a0b0d240"), caixa_fundo),
        texto,
        fraco: crate::tema_vscode::sobre(apagado, caixa_fundo),
        erro: pega(&["error"], "#ff6b6b"),
        aviso: pega(&["warning", "modified"], "#ffb547"),
        info: pega(&["info", "text.accent"], "#3cd8d2"),
        dica: pega(&["hint", "text.muted"], "#9aa4b8"),
    };
    Tema {
        // sem tema do Zed, as cores são as padrão (escuras), mesmo com o sistema no modo claro
        escuro: escuro || tema.is_none(),
        fontes,
        janela: pega(&["background"], "#0f1117"),
        titulo: pega(&["title_bar.background", "elevated_surface.background"], "#151821"),
        elevado: pega(&["elevated_surface.background"], "#171a22"),
        texto,
        apagado,
        fraco,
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
        painel: pega(&["panel.background"], "#21252b"),
        abas: pega(&["tab_bar.background"], "#21252b"),
        aba_ativa: pega(&["tab.active_background"], "#282c34"),
        foco: pega(&["border.focused"], "#61afef"),
        editor: CoresEditor {
            texto,
            numero: pega(&["editor.line_number"], "#6b7280"),
            numero_atual: pega(&["editor.active_line_number", "text"], "#e6e9ef"),
            selecao: Hsla { a: 0.2, ..destaque },
            cursor: destaque,
            achado: pega(&["search.match_background"], if escuro { "#ea5c0055" } else { "#ea5c0040" }),
            achado_atual: Hsla { a: 0.45, ..destaque },
            achado_escopo: if escuro { c("#3a3d4166") } else { c("#b4b4b44d") },
        },
        caixa,
        terminal: None,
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

/// De onde vêm as cores: `Preferencias::tema` ("" = automático, "vscode", "vscode:<tema>", "zed", "app").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origem {
    /// O VS Code; com um nome, aquele tema instalado em vez do de `workbench.colorTheme`.
    VsCode(Option<String>),
    Zed,
    App,
}

impl Origem {
    pub fn da_preferencia(p: &str) -> Option<Origem> {
        match p {
            "vscode" => Some(Origem::VsCode(None)),
            "zed" => Some(Origem::Zed),
            "app" => Some(Origem::App),
            _ => p.strip_prefix("vscode:").filter(|k| !k.is_empty()).map(|k| Origem::VsCode(Some(k.to_string()))),
        }
    }

    pub fn preferencia(&self) -> String {
        match self {
            Origem::VsCode(None) => "vscode".into(),
            Origem::VsCode(Some(k)) => format!("vscode:{k}"),
            Origem::Zed => "zed".into(),
            Origem::App => "app".into(),
        }
    }
}

/// O que as Configurações mostram (a origem em uso e os temas do VS Code achados) e o que o vigia confere.
#[derive(Clone, Debug, Default)]
pub struct EstadoDoTema {
    /// A origem em uso (a escolhida ou a do automático).
    pub origem: Option<Origem>,
    /// A do automático.
    pub automatica: Option<Origem>,
    pub vscode: Option<crate::tema_vscode::Instalacao>,
    pub temas_vscode: Vec<crate::tema_vscode::TemaInstalado>,
    /// O tema que o VS Code mostra (o de `workbench.colorTheme`).
    pub tema_do_vscode: Option<String>,
    pub tem_zed: bool,
    /// O realce semântico, para as Configurações ("ligado pelo tema", "desligado no settings.json"…); None: o tema não é
    /// do VS Code.
    pub semantico: Option<String>,
    /// Os arquivos lidos e a data de cada um: mudou algum, o tema é lido de novo.
    vigiados: Vec<(PathBuf, Option<std::time::SystemTime>)>,
}

impl Global for EstadoDoTema {}

/// As cores do realce semântico do tema em uso (vindas do servidor de linguagem, por cima do tree-sitter). None: o tema
/// não é do VS Code ou o realce semântico está desligado (no tema ou no `settings.json` dele). Trocado a cada leitura do
/// tema (quem pinta observa este global).
#[derive(Clone, Default)]
pub struct SemanticoDoTema(pub Option<std::sync::Arc<crate::tema_semantico::RealceSemantico>>);

impl Global for SemanticoDoTema {}

fn data(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl EstadoDoTema {
    fn mudou(&self) -> bool {
        self.vigiados.iter().any(|(p, d)| data(p) != *d)
    }
}

/// As fontes do editor do VS Code que existem aqui (a primeira da lista de `editor.fontFamily` que estiver instalada).
fn fontes_do_vscode(settings: &Map<String, Value>, cx: &App) -> Fontes {
    let f = crate::tema_vscode::fonte_do_editor(settings);
    let instaladas = cx.text_system().all_font_names();
    let genericas = ["monospace", "serif", "sans-serif", "ui-monospace", "system-ui", "cursive", "fantasy"];
    let existe = |n: &str| ["Lilex", "IBM Plex Sans"].contains(&n) || instaladas.iter().any(|x| x.eq_ignore_ascii_case(n));
    let editor = f.familias.iter().filter(|n| !genericas.contains(&n.to_ascii_lowercase().as_str())).find(|n| existe(n)).cloned().unwrap_or_else(|| "Lilex".into());
    Fontes { editor, editor_tamanho: f.tamanho, editor_altura_linha: Some(f.altura_linha), editor_ligaduras: Some(f.ligaduras), ..Fontes::default() }
}

/// Lê as cores da origem escolhida nas Configurações e põe o tema como global (e nos componentes do gpui-kit, para o
/// editor, a busca e os menus combinarem). Chamada de novo quando a escolha muda ou o arquivo seguido muda.
pub fn carregar(cx: &mut App) {
    use gpui_kit::component::highlighter::HighlightTheme;
    separar_controle();
    let pref = cx.try_global::<crate::preferencias::Preferencias>().map(|p| p.tema.clone()).unwrap_or_default();
    let instalacao = crate::tema_vscode::instalacoes().into_iter().next();
    let pasta_zed = pasta_do_zed();
    let tem_zed = pasta_zed.join("settings.json").is_file();
    let automatica = if tem_zed {
        Origem::Zed
    } else if instalacao.is_some() {
        Origem::VsCode(None)
    } else {
        Origem::App
    };
    let mut origem = Origem::da_preferencia(&pref).unwrap_or_else(|| automatica.clone());
    if matches!(origem, Origem::VsCode(_)) && instalacao.is_none() {
        origem = Origem::App;
    }
    let temas_vscode = instalacao.as_ref().map(|i| i.temas()).unwrap_or_default();
    let settings_vscode = instalacao.as_ref().map(|i| i.ler_settings()).unwrap_or_default();
    let tema_do_vscode = crate::tema_vscode::carregar(&temas_vscode, &settings_vscode, None).map(|(_, t)| t.rotulo);
    let mut vigiados: Vec<PathBuf> = Vec::new();
    // o tema, o realce e se o realce de controle (if, return…) tem cor própria
    let mut montado: Option<(Tema, HighlightTheme)> = None;
    let (mut semantico, mut semantico_texto) = (None, None);
    if let (Origem::VsCode(forcado), Some(inst)) = (&origem, &instalacao) {
        vigiados.push(inst.settings.clone());
        match crate::tema_vscode::carregar(&temas_vscode, &settings_vscode, forcado.as_deref()) {
            Some((lido, escolhido)) => {
                vigiados.push(escolhido.caminho.clone());
                // montado no idioma da hora: trocar de idioma só o refaz na próxima leitura do tema
                semantico_texto = Some(match (lido.semantico(), lido.semantico_do_usuario.is_some()) {
                    (true, true) => tr!("Realce semântico: ligado no settings.json"),
                    (true, false) => tr!("Realce semântico: ligado pelo tema"),
                    (false, true) => tr!("Realce semântico: desligado no settings.json"),
                    (false, false) => tr!("Realce semântico: desligado pelo tema"),
                }.to_string());
                if lido.semantico() {
                    let contrib = crate::tema_semantico::Contribuicoes::da_instalacao(inst);
                    semantico = Some(std::sync::Arc::new(crate::tema_semantico::RealceSemantico::novo(&lido, contrib)));
                }
                let t = crate::tema_vscode::montar(&lido, fontes_do_vscode(&settings_vscode, cx));
                match serde_json::from_value::<HighlightTheme>(crate::tema_vscode::realce_json(&lido)) {
                    Ok(h) => montado = Some((t, h)),
                    Err(e) => log::warn!("tema do VS Code: o realce não entrou: {e}"),
                }
            }
            None => log::warn!("tema do VS Code: nenhum tema achado"),
        }
        if montado.is_none() {
            origem = Origem::App;
            (semantico, semantico_texto) = (None, None);
        }
    }
    let (t, realce) = match montado {
        Some(m) => m,
        None => {
            let zed = origem == Origem::Zed;
            if zed {
                vigiados.push(pasta_zed.join("settings.json"));
            }
            let (tema, escuro, fontes) = if zed { ler_visual_zed(&pasta_zed) } else { (None, modo_do_omarchy().unwrap_or(true), Fontes::default()) };
            let t = montar(tema.as_ref(), escuro, fontes);
            // sem tema do Zed (o caso comum no Windows): o realce padrão do gpui-kit, no modo do app (o claro deixava a
            // margem dos números e a linha atual brancas no app escuro)
            let padrao = || (*if escuro { HighlightTheme::default_dark() } else { HighlightTheme::default_light() }).clone();
            let mut h = tema.as_ref().and_then(|estilo| sintaxe_do_zed(estilo, escuro)).unwrap_or_else(padrao);
            // as palavras de controle seguem as outras palavras-chave (o Zed e o padrão não as separam)
            h.style.syntax.preproc = h.style.syntax.keyword;
            h.style.syntax.primary = h.style.syntax.keyword;
            h.style.syntax.enum_ = h.style.syntax.type_;
            (t, h)
        }
    };
    aplicar_nos_componentes(&t, cx);
    gpui_kit::component::Theme::global_mut(cx).highlight_theme = std::sync::Arc::new(realce);
    // o realce dos blocos de código do markdown (o hover, a documentação do autocompletar) é instalado com o tema:
    // sem isto, ficava o realce claro padrão do gpui-kit (texto quase invisível no fundo escuro)
    gpui_kit::component::Theme::sync_base(cx);
    cx.set_global(t);
    cx.set_global(SemanticoDoTema(semantico));
    // os ícones do Zed seguem o settings.json dele, qualquer que seja a origem das cores
    crate::ide::icones::carregar_do_zed(&pasta_zed, cx);
    let settings_zed = pasta_zed.join("settings.json");
    if tem_zed && !vigiados.contains(&settings_zed) {
        vigiados.push(settings_zed);
    }
    cx.set_global(EstadoDoTema {
        origem: Some(origem),
        automatica: Some(automatica),
        vscode: instalacao,
        temas_vscode,
        tema_do_vscode,
        tem_zed,
        semantico: semantico_texto,
        vigiados: vigiados.into_iter().map(|p| (p.clone(), data(&p))).collect(),
    });
}

/// Troca a escolha "Tema de cores" (grava nas preferências), lê de novo e redesenha.
pub fn escolher(origem: Option<Origem>, cx: &mut App) {
    let valor = origem.map(|o| o.preferencia()).unwrap_or_default();
    crate::preferencias::Preferencias::mudar(cx, move |p| p.tema = valor);
    carregar(cx);
    cx.refresh_windows();
}

/// A cada 2 s, confere se o `settings.json` seguido (ou o arquivo do tema) mudou; mudou, lê de novo.
pub fn vigiar(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
            cx.update(|cx| {
                if cx.try_global::<EstadoDoTema>().is_some_and(EstadoDoTema::mudou) {
                    carregar(cx);
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();
}

/// As cores de sintaxe do Zed no editor (o realce do gpui-kit lê o mesmo formato de tema do Zed).
fn sintaxe_do_zed(estilo: &Map<String, Value>, escuro: bool) -> Option<gpui_kit::component::highlighter::HighlightTheme> {
    // valores nulos e chaves que o gpui-kit não conhece ficam de fora (ele recusaria o tema inteiro por um nulo)
    let limpo: Map<String, Value> = estilo.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect();
    let json = serde_json::json!({ "name": "Zed", "appearance": if escuro { "dark" } else { "light" }, "style": limpo });
    serde_json::from_value(json).map_err(|e| eprintln!("escritorio: tema de sintaxe do Zed não entrou: {e}")).ok()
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
        // o texto, o cursor e a seleção do editor de código vêm daqui (os números das linhas, do GutterStyle do editor)
        c.foreground = t.editor.texto;
        c.muted_foreground = t.fraco;
        c.background = gpui::transparent_black();
        c.border = t.linha;
        c.input = t.linha;
        c.ring = t.linha_forte;
        c.accent = t.hover;
        c.accent_foreground = t.texto;
        c.list_hover = t.hover;
        // as caixas do editor (autocompletar, ações de código): o fundo opaco e o texto do tema
        c.popover = t.caixa.fundo;
        c.popover_foreground = t.caixa.texto;
        c.primary = t.destaque;
        c.caret = t.editor.cursor;
        c.selection = t.editor.selecao;
    });
}

// ---------------------------------------------------------------- as palavras de controle

/// As palavras de controle (if, return, match…) de cada linguagem. O VS Code as pinta à parte (`keyword.control`: roxo
/// no Dark+); as consultas do tree-sitter do gpui-kit as marcam como `@keyword`, junto com `fn`, `let`, `pub`… E o
/// gpui-kit só conhece uma lista fixa de nomes de captura: elas vão para `@preproc`, que nenhuma das linguagens
/// embutidas usa para outra coisa (e que no VS Code também é `keyword.control.directive`), e o tema dá a `preproc` a cor
/// de `keyword.control` (ou a de `keyword`, no Zed e no padrão).
const CONTROLE: &[(&str, &[&str])] = &[
    ("rust", &["if", "else", "match", "for", "while", "loop", "return", "break", "continue", "in", "await", "yield"]),
    ("typescript", &["if", "else", "switch", "case", "default", "for", "while", "do", "return", "break", "continue", "try", "catch", "finally", "throw", "await", "yield", "import", "export", "from", "as", "with"]),
    ("tsx", &["if", "else", "switch", "case", "default", "for", "while", "do", "return", "break", "continue", "try", "catch", "finally", "throw", "await", "yield", "import", "export", "from", "as", "with"]),
    ("javascript", &["if", "else", "switch", "case", "default", "for", "while", "do", "return", "break", "continue", "try", "catch", "finally", "throw", "await", "yield", "import", "export", "from", "as", "with"]),
    ("python", &["if", "elif", "else", "for", "while", "return", "break", "continue", "pass", "try", "except", "finally", "raise", "with", "yield", "await", "import", "from", "as", "match", "case"]),
    ("go", &["if", "else", "for", "range", "switch", "case", "default", "return", "break", "continue", "goto", "fallthrough", "select", "defer", "go"]),
    ("c", &["if", "else", "switch", "case", "default", "for", "while", "do", "return", "break", "continue", "goto", "#include", "#define", "#if", "#ifdef", "#ifndef", "#else", "#elif", "#endif"]),
    ("cpp", &["if", "else", "switch", "case", "default", "for", "while", "do", "return", "break", "continue", "goto", "try", "catch", "throw", "co_await", "co_return", "co_yield", "#include", "#define", "#if", "#ifdef", "#ifndef", "#else", "#elif", "#endif"]),
    ("csharp", &["if", "else", "switch", "case", "default", "for", "foreach", "while", "do", "return", "break", "continue", "goto", "try", "catch", "finally", "throw", "yield", "await"]),
    ("java", &["if", "else", "switch", "case", "default", "for", "while", "do", "return", "break", "continue", "try", "catch", "finally", "throw", "yield"]),
    ("php", &["if", "else", "elseif", "switch", "case", "default", "for", "foreach", "while", "do", "return", "break", "continue", "try", "catch", "finally", "throw", "match"]),
    ("ruby", &["if", "elsif", "else", "unless", "case", "when", "while", "until", "for", "return", "break", "next", "redo", "retry", "yield", "begin", "rescue", "ensure"]),
    ("bash", &["if", "then", "elif", "else", "fi", "case", "esac", "for", "while", "until", "do", "done", "in"]),
];

/// As palavras de declaração que as gramáticas do VS Code marcam como `storage.type` (const, function, class, struct,
/// def…), e não como `keyword`: o Monokai e o Solarized as pintam de outra cor. Vão para `@primary`, outro nome do
/// gpui-kit que nenhuma linguagem embutida usa; o tema dá a ele a cor de `storage.type` (ou a de `keyword`).
const DECLARACAO: &[(&str, &[&str])] = &[
    ("rust", &["struct", "enum", "trait", "type", "let", "mod", "extern", "const", "static", "union"]),
    ("typescript", &["const", "let", "var", "function", "class", "interface", "type", "enum", "namespace", "module", "get", "set"]),
    ("tsx", &["const", "let", "var", "function", "class", "interface", "type", "enum", "namespace", "module", "get", "set"]),
    ("javascript", &["const", "let", "var", "function", "class", "get", "set"]),
    ("python", &["def", "class", "lambda", "async"]),
];

/// As capturas que já separam o controle (`@keyword.conditional`, `@keyword.repeat`…; Zig, Lua, Kotlin, Swift…).
const CAPTURAS_DE_CONTROLE: &[&str] = &["@keyword.conditional", "@keyword.repeat", "@keyword.return", "@keyword.exception", "@keyword.coroutine", "@keyword.control"];

/// Os tipos embutidos que a gramática do VS Code marca como `support.type` e a consulta do tree-sitter como uma variável
/// qualquer (ou como `@type`, numa anotação).
const TIPOS_EMBUTIDOS: &[(&str, &[&str])] = &[(
    "python",
    &["bool", "bytearray", "bytes", "classmethod", "complex", "dict", "float", "frozenset", "int", "list", "object", "property", "set", "slice", "staticmethod", "str", "tuple", "type", "super"],
)];

/// A consulta de realce de uma linguagem ajustada às cores do VS Code: as palavras de controle como `@preproc` na frente
/// (a primeira captura de um mesmo trecho é a que vale no gpui-kit), as de declaração como `@primary`, os tipos
/// embutidos como `@enum`, e outros nomes de captura trocados. Só entram as palavras que a gramática tem (uma que não
/// existe derrubaria a consulta).
pub fn consulta_ajustada(nome: &str, linguagem: &tree_sitter::Language, consulta: &str) -> String {
    let da_lista = |l: &[(&str, &'static [&'static str])]| l.iter().find(|(n, _)| *n == nome).map(|(_, p)| *p).unwrap_or(&[]);
    let (palavras, declaracao, tipos) = (da_lista(CONTROLE), da_lista(DECLARACAO), da_lista(TIPOS_EMBUTIDOS));
    let validas_de = |lista: &[&str]| -> Vec<String> {
        lista
            .iter()
            .map(|p| format!("\"{}\"", p.replace('\\', "\\\\").replace('"', "\\\"")))
            .filter(|p| tree_sitter::Query::new(linguagem, &format!("{p} @preproc")).is_ok())
            .collect()
    };
    let validas = validas_de(palavras);
    let declaracao = validas_de(declaracao);
    let mut resto = consulta.to_string();
    for c in CAPTURAS_DE_CONTROLE {
        // só o nome inteiro (`@keyword.return` e não `@keyword.returned`)
        let re = regex::Regex::new(&format!(r"{}\b(\.[\w.]+)?", regex::escape(c))).expect("regex");
        resto = re.replace_all(&resto, "@preproc").into_owned();
    }
    // `self`, `this` e `super` como `@variable.special` (o `variable.language` do VS Code; o Zed também os marca
    // assim), em vez de `@variable.builtin`, que o gpui-kit pinta como qualquer variável
    let re = regex::Regex::new(r"\((self|this|super)\)(\s*)@variable\.builtin\b").expect("regex");
    resto = re.replace_all(&resto, "($1)$2@variable.special").into_owned();
    // `@constant.builtin` (true, false, null, None, undefined…) cai em `constant` no gpui-kit, a cor das constantes em
    // maiúsculas: vai para `@boolean` (o `constant.language` do VS Code). Os números do Rust, que a consulta do gpui-kit
    // também marca assim, vão para `@number`.
    let re = regex::Regex::new(r"\((integer_literal|float_literal)\)(\s*)@constant\.builtin\b").expect("regex");
    resto = re.replace_all(&resto, "($1)$2@number").into_owned();
    let re = regex::Regex::new(r"@constant\.builtin\b").expect("regex");
    resto = re.replace_all(&resto, "@boolean").into_owned();
    // as expressões regulares do JavaScript/TypeScript (`@string.special`) com a cor de `string.regexp`
    let re = regex::Regex::new(r"\(regex\)(\s*)@string\.special\b").expect("regex");
    resto = re.replace_all(&resto, "(regex)$1@string.regex").into_owned();
    // os tipos embutidos (string, number, i64…: `support.type` no VS Code; o Monokai os pinta de outra cor que os tipos
    // declarados) em `@enum`, que nenhuma consulta embutida usa; o tema dá a ele a cor de `support.type` (ou a de `type`)
    let re = regex::Regex::new(r"@type\.builtin\b").expect("regex");
    resto = re.replace_all(&resto, "@enum").into_owned();
    let mut frente = String::new();
    if !validas.is_empty() {
        frente.push_str(&format!("; palavras de controle (Escritório)\n[{}] @preproc\n\n", validas.join(" ")));
    }
    if !declaracao.is_empty() {
        frente.push_str(&format!("; palavras de declaração (Escritório)\n[{}] @primary\n\n", declaracao.join(" ")));
    }
    if !tipos.is_empty() {
        let lista = tipos.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(" ");
        for padrao in [
            format!("(type (identifier) @enum (#any-of? @enum {lista}))"),
            format!("(call function: (identifier) @enum (#any-of? @enum {lista}))"),
            format!("((identifier) @enum (#any-of? @enum {lista}))"),
        ] {
            if tree_sitter::Query::new(linguagem, &padrao).is_ok() {
                frente.push_str(&format!("; tipos embutidos (Escritório)\n{padrao}\n\n"));
            }
        }
    }
    // as constantes em maiúsculas do JavaScript/TypeScript: a consulta do gpui-kit as marca depois de
    // `(identifier) @variable`, e a primeira captura é a que vale; uma cópia na frente as deixa com a cor de
    // `variable.other.constant`, como no VS Code
    const CONSTANTE: &str = r#"(#match? @constant "^_*[A-Z_][A-Z\\d_]*$")"#;
    let constante = format!("((identifier) @constant {CONSTANTE})");
    if resto.contains(CONSTANTE) && tree_sitter::Query::new(linguagem, &constante).is_ok() {
        frente.push_str(&format!("; constantes em maiúsculas (Escritório)\n{constante}\n\n"));
    }
    // o mesmo para as outras convenções de nome (`((identifier) @constructor (#match? … "^[A-Z]"))` no Python…), que
    // vêm de consultas escritas para o Zed, onde a última captura é a que vale: uma cópia na frente, as constantes antes
    let re = regex::Regex::new(r#"\(\(identifier\)\s*@([\w.]+)\s*\(#(?:match|eq)\?\s*@[\w.]+\s*"(?:[^"\\]|\\.)*"\)\)"#).expect("regex");
    let mut copias: Vec<(bool, String)> = re.captures_iter(&resto).map(|c| (&c[1] != "constant", c[0].to_string())).collect();
    copias.sort_by_key(|(depois, _)| *depois);
    for (_, padrao) in copias {
        if padrao != constante && tree_sitter::Query::new(linguagem, &padrao).is_ok() {
            frente.push_str(&format!("; convenção de nome (Escritório)\n{padrao}\n\n"));
        }
    }
    frente + &resto
}

/// Registra de novo as linguagens do gpui-kit com as palavras de controle separadas ([`CONTROLE`]). Uma vez só; uma
/// consulta que não compilar fica a original.
fn separar_controle() {
    use gpui_kit::component::highlighter::LanguageRegistry;
    static FEITO: std::sync::Once = std::sync::Once::new();
    FEITO.call_once(|| {
        let registro = LanguageRegistry::singleton();
        let mut nomes: Vec<String> = registro.languages().iter().map(|n| n.to_string()).collect();
        nomes.sort();
        for nome in nomes {
            let Some(mut config) = registro.language(&nome) else { continue };
            let Some(linguagem) = config.language.clone() else { continue };
            let nova = consulta_ajustada(&nome, &linguagem, &config.highlights);
            if nova == config.highlights.as_ref() {
                continue;
            }
            match tree_sitter::Query::new(&linguagem, &nova) {
                Ok(_) => {
                    config.highlights = nova.into();
                    registro.register(&nome, &config);
                }
                Err(e) => log::warn!("realce: as palavras de controle de {nome} ficaram de fora: {e}"),
            }
        }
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

    /// As palavras de controle saem com a cor de `preproc` (a de `keyword.control` no tema do VS Code) e as outras
    /// palavras-chave com a de `keyword`, no realce de verdade do gpui-kit.
    #[test]
    fn palavras_de_controle_com_cor_propria() {
        use gpui_kit::component::Rope;
        use gpui_kit::component::highlighter::{HighlightTheme, LanguageRegistry, SyntaxHighlighter};
        separar_controle();
        // todas as consultas novas compilam (as que não compilam ficam as originais) e as de controle entraram
        for (nome, _) in CONTROLE {
            if let Some(c) = LanguageRegistry::singleton().language(nome)
                && c.language.is_some()
            {
                assert!(c.highlights.contains("@preproc"), "{nome}");
            }
        }
        let tema: HighlightTheme = serde_json::from_value(serde_json::json!({
            "name": "t", "appearance": "dark",
            "style": { "syntax": { "keyword": { "color": "#0000ffff" }, "preproc": { "color": "#ff00ffff" }, "variable": { "color": "#777777ff" }, "variable.special": { "color": "#00ff00ff" }, "number": { "color": "#123456ff" }, "boolean": { "color": "#654321ff" }, "constant": { "color": "#999999ff" }, "string": { "color": "#111111ff" }, "string.regex": { "color": "#abcdefff" }, "primary": { "color": "#0abcdeff" }, "enum": { "color": "#fedcbaff" }, "constructor": { "color": "#c0ffeeff" }, "type": { "color": "#0f0f0fff" } } }
        }))
        .unwrap();
        let cor_em = |lang: &str, codigo: &str, trecho: &str| -> String {
            let mut h = SyntaxHighlighter::new(lang);
            h.update(None, &Rope::from(codigo), None);
            let pos = codigo.find(trecho).unwrap();
            h.styles(&(0..codigo.len()), &tema)
                .into_iter()
                .filter(|(r, _)| r.contains(&pos))
                .filter_map(|(_, s)| s.color)
                .next_back()
                .map(crate::tema_vscode::hex)
                .unwrap_or_default()
        };
        let rust = "fn f(x: bool) -> i32 { if x { return 1; } let y = 2; y }";
        assert_eq!(cor_em("rust", rust, "fn"), "#0000ffff");
        // `let` é `storage.type` na gramática do VS Code
        assert_eq!(cor_em("rust", rust, "let"), "#0abcdeff");
        assert_eq!(cor_em("python", "def f(): pass", "def"), "#0abcdeff");
        assert_eq!(cor_em("rust", rust, "if"), "#ff00ffff");
        assert_eq!(cor_em("rust", rust, "return"), "#ff00ffff");
        assert!(LanguageRegistry::singleton().language("rust").unwrap().highlights.contains("(self) @variable.special"));
        let metodo = "impl A { fn f(&self) -> i32 { self.x + 10 } }";
        assert_eq!(cor_em("rust", metodo, "self."), "#00ff00ff");
        assert_eq!(cor_em("rust", metodo, "10"), "#123456ff");
        assert_eq!(cor_em("python", "x = None", "None"), "#654321ff");
        let py = "import os
def f(x):
    if x:
        return 1
";
        assert_eq!(cor_em("python", py, "def"), "#0abcdeff");
        assert_eq!(cor_em("python", py, "if"), "#ff00ffff");
        assert_eq!(cor_em("python", py, "import"), "#ff00ffff");
        let ts = "import { a } from 'b';
const c = () => { if (a) { return 1; } };";
        assert_eq!(cor_em("typescript", ts, "const"), "#0abcdeff");
        assert_eq!(cor_em("typescript", ts, "if"), "#ff00ffff");
        assert_eq!(cor_em("typescript", ts, "from"), "#ff00ffff");
        // as constantes em maiúsculas e as expressões regulares do TypeScript
        let ts = "const LIMITE = 1;
const v = LIMITE + 2;
const r = /a+/g;";
        assert_eq!(cor_em("typescript", ts, "LIMITE + 2"), "#999999ff");
        assert_eq!(cor_em("typescript", ts, "v ="), "#777777ff");
        assert_eq!(cor_em("typescript", ts, "/a+/"), "#abcdefff");
        assert_eq!(cor_em("typescript", "let n: number = 1;", "number"), "#fedcbaff");
        assert_eq!(cor_em("rust", "let n: i64 = 1;", "i64"), "#fedcbaff");
        // no Python: os tipos embutidos (numa anotação, numa chamada), as classes e as constantes
        let py = "LIMITE = 3
class Ponto:
    x: float
def f(a: Ponto) -> int:
    return int(a.x) + LIMITE
";
        assert_eq!(cor_em("python", py, "float"), "#fedcbaff");
        assert_eq!(cor_em("python", py, "int:"), "#fedcbaff");
        assert_eq!(cor_em("python", py, "int(a"), "#fedcbaff");
        assert_eq!(cor_em("python", py, "Ponto:"), "#c0ffeeff");
        assert_eq!(cor_em("python", py, "LIMITE\n"), "#999999ff");
        assert_eq!(cor_em("rust", "const LIMITE: i64 = 1;", "LIMITE"), "#999999ff");
    }

    #[test]
    fn cores_em_hex() {
        let x: Rgba = cor("#0c0b0cbf").unwrap().into();
        assert!((x.a - 0.749).abs() < 0.01);
        assert!(cor("#fff").is_some());
        assert!(cor("azul").is_none());
    }
}
