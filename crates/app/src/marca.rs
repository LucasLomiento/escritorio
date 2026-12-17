//! O logo do app (a marca do Office): o monitor com o prompt `>_`, em pixel art numa grade de 16x16. Os desenhos saem
//! de `ferramentas/logo.py` para `assets/brand/`: a marca da barra de cima e da bandeja, o ícone do programa no Linux
//! e, no Windows, o do executável, o da janela (`WM_SETICON`, com o ícone embutido pelo `build.rs`) e o das
//! notificações (o `IconUri` do AppUserModelID); no Linux a notificação usa um ícone do sistema.

use gpui::{Image, ImageFormat};
use std::sync::{Arc, LazyLock};

/// O PNG de 128 px (`assets/brand/logo-mark@4x.png`).
pub const PNG: &[u8] = include_bytes!("../assets/brand/logo-mark@4x.png");

/// O ícone das notificações na pasta de dados (no Windows, que guarda o ícone pelo caminho).
#[cfg_attr(not(windows), allow(dead_code))]
pub const ARQUIVO_DA_NOTIFICACAO: &str = "notificacao-office.png";

static IMAGEM: LazyLock<Arc<Image>> = LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, PNG.to_vec())));

/// A imagem para a interface (uma só, para a GPUI não carregar de novo a cada quadro).
pub fn imagem() -> Arc<Image> {
    IMAGEM.clone()
}

/// Põe o logo no ícone de uma janela (título e barra de tarefas). Só no Windows.
#[cfg(windows)]
pub fn icone_da_janela(window: &gpui::Window) {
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
        // o recurso 1 do `build.rs`
        let nome = std::ptr::without_provenance::<u16>(1);
        for (tipo, cx, cy) in [(ICON_BIG, SM_CXICON, SM_CYICON), (ICON_SMALL, SM_CXSMICON, SM_CYSMICON)] {
            let icone = LoadImageW(modulo, nome, IMAGE_ICON, GetSystemMetrics(cx), GetSystemMetrics(cy), LR_SHARED);
            if !icone.is_null() {
                SendMessageW(hwnd, WM_SETICON, tipo as usize, icone as isize);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn icone_da_janela(_window: &gpui::Window) {}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_logo_embutido_e_o_do_arquivo() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("brand");
        assert_eq!(PNG, std::fs::read(pasta.join("logo-mark@4x.png")).unwrap().as_slice());
        assert!(PNG.starts_with(b"\x89PNG"));
        // o .ico do build.rs e o PNG do instalador do Linux
        assert!(pasta.join("escritorio.ico").is_file() && pasta.join("icon-512.png").is_file());
        // a imagem da interface é a mesma a cada pedido (a GPUI não recarrega)
        assert!(Arc::ptr_eq(&imagem(), &imagem()));
    }

    /// Um atalho de um nome de antes que fica no menu Iniciar tem o mesmo AppUserModelID do Office, e a barra de
    /// tarefas mostra o ícone dele: o instalador apaga os atalhos de todos os nomes antigos.
    #[test]
    fn o_instalador_tira_os_atalhos_dos_nomes_de_antes() {
        let iss = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../pacote/windows/escritorio.iss");
        let iss = std::fs::read_to_string(iss).unwrap();
        for nome in ["Escritório", "Bullpen", "Crew"] {
            for lugar in ["autodesktop", "autoprograms"] {
                let linha = format!("Type: files; Name: \"{{{lugar}}}\\{nome}.lnk\"");
                assert!(iss.contains(&linha), "falta no [InstallDelete]: {linha}");
            }
        }
    }
}
