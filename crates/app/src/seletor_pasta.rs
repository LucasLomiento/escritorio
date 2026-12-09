//! O seletor de pastas que começa numa pasta ("Adicionar subpasta…" abre dentro da pasta do projeto). A GPUI não deixa
//! escolher onde o diálogo dela abre: no Windows, fora dos testes, vai o diálogo do sistema (`IFileOpenDialog`) com a
//! pasta inicial, numa thread dele; nos outros sistemas e nos testes (o seletor fingido da janela de teste), o da GPUI.

use gpui::{App, SharedString, Window};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

/// A pasta escolhida (`None`: cancelou ou não deu para abrir o diálogo).
pub type Escolha = Pin<Box<dyn Future<Output = Option<PathBuf>>>>;

/// Abre o seletor de uma pasta só, começando em `inicio`; `rotulo` é o do botão de confirmar.
pub fn escolher_pasta_em(inicio: &Path, rotulo: SharedString, window: &Window, cx: &mut App) -> Escolha {
    #[cfg(all(windows, not(test)))]
    if let Some(dono) = janela_do_windows(window) {
        let (tx, rx) = futures::channel::oneshot::channel();
        let (inicio, rotulo) = (inicio.to_path_buf(), rotulo.to_string());
        std::thread::spawn(move || {
            let r = windows_dialogo::escolher(&inicio, &rotulo, dono);
            if let Err(e) = &r {
                log::warn!("seletor de pastas: {e}");
            }
            let _ = tx.send(r.ok().flatten());
        });
        return Box::pin(async move { rx.await.ok().flatten() });
    }
    let _ = (inicio, window);
    let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(rotulo) });
    Box::pin(async move { escolha.await.ok()?.ok()??.into_iter().next() })
}

/// O HWND da janela da GPUI (o dono do diálogo, que fica na frente dela), como número para ir a outra thread.
#[cfg(all(windows, not(test)))]
fn janela_do_windows(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let h = HasWindowHandle::window_handle(window).ok()?;
    match h.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
        _ => None,
    }
}

#[cfg(all(windows, not(test)))]
mod windows_dialogo {
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    use windows::core::{HRESULT, HSTRING};

    /// O diálogo de escolher pasta do Windows, aberto em `inicio`, na frente da janela `dono`. Roda numa thread só dele
    /// (o COM é iniciado e encerrado aqui).
    pub fn escolher(inicio: &Path, rotulo: &str, dono: isize) -> windows::core::Result<Option<PathBuf>> {
        // SAFETY: COM de apartamento nesta thread, encerrado no fim se foi iniciado aqui; as interfaces são soltas
        // (Drop) antes do CoUninitialize; o texto devolvido pelo GetDisplayName é liberado com o CoTaskMemFree
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            let r = (|| {
                let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
                d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
                // a pasta inicial que não dá para abrir não impede o diálogo (ele abre onde abriria)
                if let Ok(pasta) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(inicio.as_os_str()), None) {
                    let _ = d.SetFolder(&pasta);
                }
                d.SetOkButtonLabel(&HSTRING::from(rotulo))?;
                if let Err(e) = d.Show(Some(HWND(dono as *mut core::ffi::c_void))) {
                    return if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) { Ok(None) } else { Err(e) };
                }
                let nome = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let texto = nome.to_string();
                CoTaskMemFree(Some(nome.0 as *const core::ffi::c_void));
                Ok(texto.ok().map(PathBuf::from))
            })();
            if com.is_ok() {
                CoUninitialize();
            }
            r
        }
    }
}
