//! Os emojis das atividades viram ícones do Lucide na interface. O núcleo descreve cada ferramenta com um emoji
//! (`nucleo::atividade`: "💬 Escrevendo a resposta", "✏️ Editando main.rs"), que continua nos dados e nas notificações
//! do sistema (que só mostram texto); aqui, a barra lateral, a gaveta, o feed, o rodapé e a conversa desenham o ícone
//! no lugar dele, na cor do texto (os de concluído, erro e aviso, na cor deles). Emoji sem ícone aqui aparece como
//! veio (nada some).

use crate::tema::Tema;
use gpui::{prelude::*, px, svg, AnyElement, Hsla, SharedString};

/// O nome do ícone do Lucide para o emoji (com ou sem o seletor de variação U+FE0F).
pub fn nome(emoji: &str) -> Option<&'static str> {
    let e = emoji.trim().trim_end_matches('\u{fe0f}');
    Some(match e {
        "💬" => "message-square",
        "💭" => "brain",
        "📨" => "inbox",
        "📬" => "inbox",
        "📖" | "📕" => "book-open",
        "📓" => "notebook",
        "🔎" | "🔍" => "search",
        "✏" => "pencil",
        "📝" => "file-pen",
        "💻" => "terminal",
        "📟" | "🖥" => "monitor",
        "⏳" => "hourglass",
        "🕒" => "clock",
        "🧪" => "flask-conical",
        "🌐" | "🕸" => "globe",
        "🗒" | "📋" => "list-todo",
        "👥" => "users",
        "✋" => "hand",
        "👋" => "hand",
        "✅" | "✔" => "circle-check",
        "❌" => "circle-x",
        "🛑" => "octagon-x",
        "🚫" => "ban",
        "⚠" => "triangle-alert",
        "❓" => "circle-question-mark",
        "📦" => "package",
        "🚀" => "rocket",
        "⬇" => "download",
        "🌿" => "git-branch",
        "🔀" => "git-merge",
        "🏷" => "tag",
        "🍒" => "cherry",
        "🐙" => "github",
        "📂" => "folder-open",
        "🗂" => "folder-tree",
        "📄" => "file-text",
        "📜" => "scroll-text",
        "🔌" => "plug",
        "🎨" => "palette",
        "🖼" => "image",
        "📸" => "camera",
        "🖱" => "mouse-pointer-click",
        "🧭" => "compass",
        "🐳" => "container",
        "☁" => "cloud",
        "🗄" => "database",
        "🔢" => "hash",
        "🏗" | "🛠" => "hammer",
        "🧰" => "wrench",
        "🧹" | "🧽" => "brush-cleaning",
        "🧩" => "puzzle",
        "📣" => "megaphone",
        "📤" => "send",
        "✉" => "mail",
        "🚪" => "door-open",
        "☕" => "coffee",
        "💤" => "moon",
        "🔐" => "lock",
        "🤖" => "bot",
        "🔁" => "repeat",
        _ => return None,
    })
}

/// A cor própria do ícone (concluído, erro, aviso); `None`: a do texto ao lado.
pub fn cor(emoji: &str, t: &Tema) -> Option<Hsla> {
    match nome(emoji)? {
        "circle-check" => Some(t.sucesso),
        "circle-x" | "octagon-x" | "ban" => Some(t.erro),
        "triangle-alert" | "hand" => Some(t.st_esperando),
        _ => None,
    }
}

/// O ícone do emoji, do tamanho dado, na cor dele ou em `padrao`; sem ícone, o próprio emoji como texto. Vazio: nada.
pub fn icone(emoji: &str, tamanho: f32, padrao: Hsla, t: &Tema) -> Option<AnyElement> {
    if emoji.trim().is_empty() {
        return None;
    }
    Some(match nome(emoji) {
        Some(n) => svg().path(SharedString::from(format!("icons/{n}.svg"))).flex_none().size(px(tamanho)).text_color(cor(emoji, t).unwrap_or(padrao)).into_any_element(),
        None => gpui::div().flex_none().text_size(px(tamanho)).child(emoji.to_string()).into_any_element(),
    })
}

/// O ícone e o texto numa linha que se corta no fim ("✏️ Editando main.rs" com o lápis desenhado).
pub fn com_texto(emoji: &str, texto: impl Into<SharedString>, tamanho: f32, cor: Hsla, t: &Tema) -> gpui::Div {
    gpui::div()
        .flex()
        .items_center()
        .gap(px(4.))
        .min_w_0()
        .text_size(px(tamanho))
        .text_color(cor)
        .children(icone(emoji, tamanho, cor, t))
        .child(gpui::div().min_w_0().truncate().child(texto.into()))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Os ícones existem no pacote do gpui-kit (um nome errado ficaria em branco na tela).
    #[test]
    fn os_icones_existem() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/icone_emoji.rs");
        let fonte = std::fs::read_to_string(pasta).unwrap();
        let nomes: Vec<&str> = fonte.lines().filter_map(|l| l.split("=> \"").nth(1)).filter_map(|r| r.split('"').next()).collect();
        assert!(nomes.len() > 40);
        for n in nomes {
            let caminho = format!("icons/{n}.svg");
            assert!(gpui::AssetSource::load(&gpui_kit::assets::AllAssets, &caminho).ok().flatten().is_some(), "falta o ícone {n}");
        }
    }

    #[test]
    fn com_e_sem_o_seletor_de_variacao() {
        assert_eq!(nome("✏️"), Some("pencil"));
        assert_eq!(nome("✏"), Some("pencil"));
        assert_eq!(nome("⬇️"), Some("download"));
        assert_eq!(nome("🦄"), None);
        assert_eq!(nome(""), None);
    }

    /// Todo emoji que o núcleo usa nas atividades tem ícone aqui.
    #[test]
    fn todos_os_emojis_das_atividades() {
        let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../nucleo/src");
        let emoji = regex::Regex::new(r#""([\x{1F000}-\x{1FAFF}\x{2600}-\x{27BF}\x{2B00}-\x{2BFF}]\x{FE0F}?)""#).unwrap();
        let mut faltam = Vec::new();
        for arq in ["atividade.rs", "modelo/office.rs", "modelo/office/outras_ias.rs", "cauda.rs"] {
            let texto = std::fs::read_to_string(raiz.join(arq)).unwrap();
            for c in emoji.captures_iter(&texto) {
                let e = c[1].to_string();
                if nome(&e).is_none() && !faltam.contains(&e) {
                    faltam.push(e);
                }
            }
        }
        assert!(faltam.is_empty(), "sem ícone: {faltam:?}");
    }
}
