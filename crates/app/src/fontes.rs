//! As fontes embutidas no binário (IBM Plex Sans na interface, Lilex no código e no terminal, os símbolos do Claude Code
//! no Noto Sans Symbols): o app não depende das fontes instaladas no sistema. Todas com licença OFL (em assets/fonts).

use gpui::App;
use std::borrow::Cow;

const FONTES: &[&[u8]] = &[
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Bold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Italic.ttf"),
    include_bytes!("../assets/fonts/Lilex-Regular.ttf"),
    include_bytes!("../assets/fonts/Lilex-Bold.ttf"),
    include_bytes!("../assets/fonts/Lilex-Italic.ttf"),
    // ⏺ ✻ ✳ ⏵ ❯ ✔ ☐ (Symbols 2) e ⎿ → (Symbols): sem uma fonte de texto com eles, o substituto automático pega a de emoji
    include_bytes!("../assets/fonts/NotoSansSymbols2-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansSymbols-Regular.ttf"),
];

pub fn carregar(cx: &mut App) {
    let lista = FONTES.iter().map(|b| Cow::Borrowed(*b)).collect();
    if let Err(e) = cx.text_system().add_fonts(lista) {
        eprintln!("escritorio: fontes embutidas não carregaram: {e}");
    }
}
