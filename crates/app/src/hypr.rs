//! A janela separada da conversa no Hyprland (port da parte de `app/main.cjs` do app original): uma janela nova entra no
//! mosaico, dividindo a tela com a principal. O app pede ao Hyprland (config em Lua, 0.56+) por `hyprctl eval`: uma
//! regra que flutua a janela ao aparecer (casa pela classe do app e pelo título que ela tem nesse momento) e, depois
//! que ela aparece, o tamanho, o monitor e o lugar guardados. O Wayland não conta a posição ao programa: o lugar é lido
//! do Hyprland a cada 2 s enquanto a janela separada está aberta. Sem Hyprland, ou se o `eval` falhar, nada disso roda e
//! a janela fica onde o sistema puser.
//!
//! Tudo aqui bloqueia (chama o `hyprctl`): rodar fora da thread da interface.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::process::Command;

/// Título da janela até ela estar no lugar (a regra do Hyprland casa por ele).
pub const TITULO: &str = "Terminal · Office";
/// A classe (app_id) das janelas deste app.
pub const CLASSE: &str = "escritorio-rs";

/// Tamanho e, no Hyprland, o monitor e o lugar dentro dele (x/y relativos ao canto do monitor).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Geometria {
    pub width: f64,
    pub height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
}

impl Default for Geometria {
    fn default() -> Self {
        Geometria { width: 920., height: 680., monitor: None, x: None, y: None }
    }
}

fn arquivo() -> std::path::PathBuf {
    nucleo::Config::padrao().dados.join("janela-terminal.json")
}

/// A geometria guardada (com limites: um arquivo estragado não abre uma janela de 1 px nem de 50 mil).
pub fn ler_geometria() -> Geometria {
    let mut g = Geometria::default();
    let Some(v) = std::fs::read_to_string(arquivo()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return g };
    let num = |k: &str| v.get(k).and_then(|x| x.as_f64()).filter(|n| n.is_finite());
    let ok = |n: Option<f64>, min: f64| n.filter(|n| *n >= min && *n <= 8000.);
    if let (Some(w), Some(h)) = (ok(num("width"), 420.), ok(num("height"), 260.)) {
        g.width = w.round();
        g.height = h.round();
    }
    if let (Some(m), Some(x), Some(y)) = (v.get("monitor").and_then(|m| m.as_str()), num("x"), num("y")) {
        g.monitor = Some(m.to_string());
        g.x = Some(x.round());
        g.y = Some(y.round());
    }
    g
}

fn gravar_geometria(g: &Geometria) {
    let arq = arquivo();
    if let Some(d) = arq.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = arq.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec(g).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &arq);
    }
}

pub fn no_hyprland() -> bool {
    // os testes nunca mexem nas janelas de verdade
    !cfg!(test) && std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

fn hyprctl(args: &[&str]) -> Option<String> {
    if cfg!(test) {
        return None;
    }
    let o = Command::new("hyprctl").args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn json(args: &[&str]) -> Vec<Value> {
    hyprctl(args).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

/// Roda um trecho de Lua no Hyprland; `false` se a config não for em Lua ou o trecho falhar.
fn lua(codigo: &str) -> bool {
    hyprctl(&["eval", &format!("(function() {codigo} end)()")]).is_some()
}

/// Texto como string de Lua (aspas duplas, sem quebra de linha).
pub fn lua_str(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '\\' | '"' => {
                out.push('\\');
                out.push(ch);
            }
            '\r' | '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A regra que faz as janelas de conversa nascerem flutuando (uma por sessão do Hyprland; some no `hyprctl reload`).
pub fn regra_flutua() {
    let classe = lua_str(&format!("^{}$", regex::escape(CLASSE)));
    let titulo = lua_str(&format!("^{}$", regex::escape(TITULO)));
    lua(&format!(
        "if not _G.escritorio_rs_terminal_flutua then _G.escritorio_rs_terminal_flutua = hl.window_rule({{ match = {{ class = {classe}, title = {titulo} }}, float = true }}) end"
    ));
}

/// Depois que a janela aparece: flutua (se a regra não pegou), dá o tamanho e leva ao monitor e lugar guardados.
/// `deslocar` (px): as outras janelas abrem um pouco para o lado e para baixo, sem cobrir a separada. Devolve o
/// endereço da janela no Hyprland.
pub fn arrumar(deslocar: f64) -> Option<String> {
    let pid = std::process::id() as u64;
    let mut c = None;
    for _ in 0..40 {
        c = json(&["-j", "clients"]).into_iter().find(|x| x["pid"].as_u64() == Some(pid) && x["title"].as_str() == Some(TITULO));
        if c.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let c = c?;
    let endereco = c["address"].as_str()?.to_string();
    let g = ler_geometria();
    let mon = g.monitor.as_ref().and_then(|nome| json(&["-j", "monitors"]).into_iter().find(|m| m["name"].as_str() == Some(nome.as_str())));
    let mut passos = Vec::new();
    if !c["floating"].as_bool().unwrap_or(false) {
        passos.push(r#"hl.dispatch(hl.dsp.window.float({ action = "enable", window = A }))"#.to_string());
    }
    passos.push(format!("hl.dispatch(hl.dsp.window.resize({{ x = {}, y = {}, window = A }}))", g.width, g.height));
    match (mon, g.x, g.y) {
        (Some(m), Some(gx), Some(gy)) => {
            // o monitor em pixels lógicos; a janela fica com pelo menos um pedaço da barra de cima à vista
            let f = |k: &str| m[k].as_f64().unwrap_or(0.);
            let giro = m["transform"].as_i64().unwrap_or(0) % 2 == 1;
            let escala = m["scale"].as_f64().filter(|s| *s > 0.).unwrap_or(1.);
            let largura = (if giro { f("height") } else { f("width") }) / escala;
            let altura = (if giro { f("width") } else { f("height") }) / escala;
            let x = f("x") + (gx + deslocar).min(largura - 120.).max(0.);
            let y = f("y") + (gy + deslocar).min(altura - 60.).max(0.);
            if c["monitor"].as_i64() != m["id"].as_i64() {
                passos.push(format!("hl.dispatch(hl.dsp.window.move({{ monitor = {}, window = A }}))", lua_str(m["name"].as_str().unwrap_or(""))));
            }
            passos.push(format!("hl.dispatch(hl.dsp.window.move({{ x = {}, y = {}, window = A }}))", x.round(), y.round()));
        }
        _ => passos.push("hl.dispatch(hl.dsp.window.center({ window = A }))".to_string()),
    }
    lua(&format!("local A = {}; {}", lua_str(&format!("address:{endereco}")), passos.join("; ")));
    Some(endereco)
}

/// Tamanho, monitor e lugar da janela como o Hyprland a vê (nada se não estiver flutuando ou estiver em tela cheia).
fn lugar(endereco: &str) -> Option<Geometria> {
    let c = json(&["-j", "clients"]).into_iter().find(|x| x["address"].as_str() == Some(endereco))?;
    let mon = json(&["-j", "monitors"]).into_iter().find(|m| m["id"].as_i64() == c["monitor"].as_i64())?;
    let cheia = c["fullscreen"].as_bool().unwrap_or(false) || c["fullscreen"].as_i64().unwrap_or(0) != 0;
    if !c["floating"].as_bool().unwrap_or(false) || cheia || c["hidden"].as_bool().unwrap_or(false) {
        return None;
    }
    let n = |v: &Value, i: usize| v.get(i).and_then(|x| x.as_f64()).unwrap_or(0.);
    Some(Geometria {
        width: n(&c["size"], 0),
        height: n(&c["size"], 1),
        monitor: mon["name"].as_str().map(String::from),
        x: Some(n(&c["at"], 0) - mon["x"].as_f64().unwrap_or(0.)),
        y: Some(n(&c["at"], 1) - mon["y"].as_f64().unwrap_or(0.)),
    })
}

/// Grava o lugar se mudou desde a última vez.
pub fn guardar_lugar(endereco: &str) {
    if let Some(g) = lugar(endereco)
        && g != ler_geometria() {
            gravar_geometria(&g);
        }
}

/// A janela está numa área de trabalho aberta em algum monitor (inclusive a especial, se estiver à mostra)?
pub fn a_vista(endereco: &str) -> bool {
    let Some(c) = json(&["-j", "clients"]).into_iter().find(|x| x["address"].as_str() == Some(endereco)) else { return false };
    if c["hidden"].as_bool().unwrap_or(false) || !c["mapped"].as_bool().unwrap_or(true) {
        return false;
    }
    let abertas: Vec<i64> = json(&["-j", "monitors"])
        .iter()
        .flat_map(|m| [m["activeWorkspace"]["id"].as_i64(), m["specialWorkspace"]["id"].as_i64()])
        .flatten()
        .filter(|id| *id != 0)
        .collect();
    c["workspace"]["id"].as_i64().is_some_and(|id| abertas.contains(&id))
}

/// O título da janela principal: "Office", ou "(3) Office" com avisos.
fn titulo_da_principal(t: &str) -> bool {
    let resto = match t.strip_prefix('(').and_then(|r| r.split_once(") ")) {
        Some((n, resto)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => resto,
        _ => t,
    };
    resto == "Office"
}

/// Foca a janela principal deste processo (o Hyprland troca para a área de trabalho dela); `false` se não achou.
pub fn focar_principal() -> bool {
    let pid = i64::from(std::process::id());
    let Some(c) = json(&["-j", "clients"]).into_iter().find(|c| c["pid"].as_i64() == Some(pid) && titulo_da_principal(c["title"].as_str().unwrap_or(""))) else {
        return false;
    };
    let Some(endereco) = c["address"].as_str() else { return false };
    lua(&format!("hl.dispatch(hl.dsp.focus({{ window = {} }}))", lua_str(&format!("address:{endereco}"))))
}

/// Leva até a janela: o foco vai para ela (o Hyprland troca para a área de trabalho em que ela está) e, entre as
/// flutuantes, ela fica por cima. `false`: a janela não existe mais ou o Hyprland não respondeu.
pub fn ir_para(endereco: &str) -> bool {
    if !json(&["-j", "clients"]).iter().any(|c| c["address"].as_str() == Some(endereco)) {
        return false;
    }
    let ok = lua(&format!("hl.dispatch(hl.dsp.focus({{ window = {} }}))", lua_str(&format!("address:{endereco}"))));
    if ok {
        subir(endereco);
    }
    ok
}

/// Sobe entre as flutuantes, sem foco (pedir foco leva o cursor junto no Hyprland).
pub fn subir(endereco: &str) {
    lua(&format!("hl.dispatch(hl.dsp.window.alter_zorder({{ mode = \"top\", window = {} }}))", lua_str(&format!("address:{endereco}"))));
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn string_de_lua_escapa_aspas_e_quebras() {
        assert_eq!(lua_str(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(lua_str("um\ndois"), "\"um dois\"");
    }

    #[test]
    fn titulo_da_janela_principal() {
        assert!(titulo_da_principal("Office"));
        assert!(titulo_da_principal("(3) Office"));
        assert!(!titulo_da_principal("Terminal · Office"));
        assert!(!titulo_da_principal("() Office"));
        assert!(!titulo_da_principal("(a) Office"));
    }
}
