//! O logo do app (a marca do Bullpen), escolhido em Configurações > Aparência: o home plate com o `>_` (o padrão) ou o
//! campo de beisebol. Os desenhos saem de `ferramentas/logo.ps1` (pixel art numa grade de 16x16) para
//! `assets/brand/`. Trocar o logo com o app aberto troca a marca da barra de cima e, no Windows, o ícone das janelas
//! (`WM_SETICON`, com os ícones embutidos no executável pelo `build.rs`: recurso 1 o home plate, 2 o campo) e o das
//! notificações (o `IconUri` do AppUserModelID). O ícone do arquivo `.exe`, o do instalador e o dos atalhos são o home
//! plate (o recurso 1 e o `homeplate.ico`); no Linux, o `homeplate-512.png`, e a notificação usa um ícone do sistema.

use gpui::{App, Image, ImageFormat};
use std::sync::{Arc, LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Logo {
    /// O campo de beisebol (o primeiro logo).
    Campo,
    /// A base do rebatedor com o prompt `>_` (o logo principal).
    HomePlate,
}

static IMAGEM_CAMPO: LazyLock<Arc<Image>> = LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, Logo::Campo.png().to_vec())));
static IMAGEM_HOME_PLATE: LazyLock<Arc<Image>> = LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, Logo::HomePlate.png().to_vec())));

impl Logo {
    pub const TODOS: [Logo; 2] = [Logo::HomePlate, Logo::Campo];

    /// A chave guardada nas preferências.
    pub fn chave(self) -> &'static str {
        match self {
            Logo::Campo => "campo",
            Logo::HomePlate => "homeplate",
        }
    }

    /// O logo de uma chave das preferências: vazia ou desconhecida (uma versão mais nova) é o home plate.
    pub fn da_chave(chave: &str) -> Logo {
        Logo::TODOS.into_iter().find(|l| l.chave() == chave).unwrap_or(Logo::HomePlate)
    }

    pub fn nome(self) -> &'static str {
        match self {
            Logo::Campo => tr!("Campo"),
            Logo::HomePlate => tr!("Home plate"),
        }
    }

    /// O arquivo de `assets/brand/` (128 px) da barra de cima e das notificações (o `png` embutido; os testes conferem).
    #[cfg(test)]
    pub fn arquivo(self) -> &'static str {
        match self {
            Logo::Campo => "logo-mark@4x.png",
            Logo::HomePlate => "homeplate-mark@4x.png",
        }
    }

    /// O PNG embutido (o `arquivo`).
    pub fn png(self) -> &'static [u8] {
        match self {
            Logo::Campo => include_bytes!("../assets/brand/logo-mark@4x.png"),
            Logo::HomePlate => include_bytes!("../assets/brand/homeplate-mark@4x.png"),
        }
    }

    /// A imagem para a interface (uma só por logo, para a GPUI não carregar de novo a cada quadro).
    pub fn imagem(self) -> Arc<Image> {
        match self {
            Logo::Campo => IMAGEM_CAMPO.clone(),
            Logo::HomePlate => IMAGEM_HOME_PLATE.clone(),
        }
    }

    /// O ícone das notificações na pasta de dados: um nome por logo, porque o Windows guarda o ícone pelo caminho.
    pub fn arquivo_da_notificacao(self) -> &'static str {
        match self {
            Logo::Campo => "notificacao-campo.png",
            Logo::HomePlate => "notificacao-homeplate.png",
        }
    }

    /// O recurso de ícone no executável (ver `build.rs`).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn recurso(self) -> u16 {
        match self {
            Logo::HomePlate => 1,
            Logo::Campo => 2,
        }
    }
}

/// O logo escolhido nas Configurações.
pub fn atual(cx: &App) -> Logo {
    crate::preferencias::Preferencias::global(cx).logo()
}

/// Põe o logo no ícone de uma janela (título e barra de tarefas). Só no Windows; com o campo também (a janela pode ter
/// estado com o outro).
#[cfg(windows)]
pub fn icone_da_janela(window: &gpui::Window, logo: Logo) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, WM_SETICON,
    };
    // o do raw-window-handle (a GPUI tem um window_handle() dela, o id da janela)
    let Ok(h) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(w) = h.as_raw() else { return };
    let hwnd = w.hwnd.get() as *mut core::ffi::c_void;
    // SAFETY: o módulo do próprio executável e um recurso dele (MAKEINTRESOURCE); LR_SHARED: o sistema cuida do
    // ícone (não se destrói); a janela é desta thread e está viva (veio da GPUI agora)
    unsafe {
        let modulo = GetModuleHandleW(std::ptr::null());
        let nome = logo.recurso() as usize as *const u16;
        for (tipo, cx, cy) in [(ICON_BIG, SM_CXICON, SM_CYICON), (ICON_SMALL, SM_CXSMICON, SM_CYSMICON)] {
            let icone = LoadImageW(modulo, nome, IMAGE_ICON, GetSystemMetrics(cx), GetSystemMetrics(cy), LR_SHARED);
            if !icone.is_null() {
                SendMessageW(hwnd, WM_SETICON, tipo as usize, icone as isize);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn icone_da_janela(_window: &gpui::Window, _logo: Logo) {}

/// Depois de trocar o logo nas Configurações: a barra de cima (redesenha), o ícone de todas as janelas e o das
/// notificações.
pub fn aplicar(cx: &mut App) {
    let logo = atual(cx);
    for janela in cx.windows() {
        let _ = janela.update(cx, |_, window, _| icone_da_janela(window, logo));
    }
    crate::notificacoes::icone(logo);
    cx.refresh_windows();
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::preferencias::Preferencias;

    #[test]
    fn a_preferencia_do_logo_le_e_grava() {
        // sem a chave (as preferências de antes): o home plate
        assert_eq!(Preferencias::default().logo(), Logo::HomePlate);
        let antigas: Preferencias = serde_json::from_str(r#"{"volume": 30}"#).unwrap();
        assert_eq!(antigas.logo(), Logo::HomePlate);
        // gravada e lida de volta
        let mut p = antigas;
        p.logo = Logo::Campo.chave().into();
        let j = serde_json::to_value(&p).unwrap();
        assert_eq!(j["logo"], "campo");
        let lida: Preferencias = serde_json::from_value(j).unwrap();
        assert_eq!((lida.logo(), lida.volume), (Logo::Campo, 30));
        // uma chave que esta versão não conhece volta ao home plate, sem estragar o resto
        let futura: Preferencias = serde_json::from_str(r#"{"logo": "bola", "volume": 10}"#).unwrap();
        assert_eq!((futura.logo(), futura.volume), (Logo::HomePlate, 10));
        for l in Logo::TODOS {
            assert_eq!(Logo::da_chave(l.chave()), l);
        }
    }

    #[test]
    fn cada_logo_usa_o_seu_arquivo() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("brand");
        assert_eq!(Logo::Campo.arquivo(), "logo-mark@4x.png");
        assert_eq!(Logo::HomePlate.arquivo(), "homeplate-mark@4x.png");
        for l in Logo::TODOS {
            // o PNG embutido é o do arquivo, e os dois são diferentes
            assert_eq!(l.png(), std::fs::read(pasta.join(l.arquivo())).unwrap().as_slice(), "{l:?}");
            assert!(l.png().starts_with(b"\x89PNG"), "{l:?}");
        }
        assert_ne!(Logo::Campo.png(), Logo::HomePlate.png());
        assert_ne!(Logo::Campo.arquivo_da_notificacao(), Logo::HomePlate.arquivo_da_notificacao());
        assert_eq!((Logo::HomePlate.recurso(), Logo::Campo.recurso()), (1, 2));
        // o .ico de cada um, para o build.rs
        assert!(pasta.join("escritorio.ico").is_file() && pasta.join("homeplate.ico").is_file());
        // a imagem da interface é a mesma a cada pedido (a GPUI não recarrega)
        assert!(Arc::ptr_eq(&Logo::HomePlate.imagem(), &Logo::HomePlate.imagem()));
        assert!(!Arc::ptr_eq(&Logo::Campo.imagem(), &Logo::HomePlate.imagem()));
    }
}
