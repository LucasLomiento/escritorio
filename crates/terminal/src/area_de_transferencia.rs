//! Arquivos na área de transferência do Windows, como o Explorador de Arquivos põe ao copiar: um `CF_HDROP` com os
//! caminhos e o "Preferred DropEffect" de cópia. Colados (Ctrl+V) no Explorador, na área de trabalho, no Slack ou num
//! e-mail, vão como os próprios arquivos (e pastas).

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::{CF_HDROP, DROPEFFECT_COPY};
use windows_sys::Win32::UI::Shell::DROPFILES;

/// Põe os arquivos e pastas (caminhos absolutos) na área de transferência para colar como arquivos. Falso se não deu
/// (lista vazia, caminho com zero no meio, área presa por outro programa ou sem memória): quem chama cai no texto.
pub fn copiar_arquivos_para_o_clipboard(caminhos: &[PathBuf]) -> bool {
    let Some(hdrop) = conteudo_hdrop(caminhos) else { return false };
    let nome: Vec<u16> = "Preferred DropEffect".encode_utf16().chain([0]).collect();
    // SAFETY: texto terminado em zero, vivo durante a chamada.
    let efeito = unsafe { RegisterClipboardFormatW(nome.as_ptr()) };
    if !abrir() {
        return false;
    }
    // SAFETY: a área foi aberta por esta thread logo acima e é fechada logo abaixo.
    let ok = unsafe { EmptyClipboard() } != 0 && por(CF_HDROP as u32, &hdrop);
    // sem ele o Explorador também cola como cópia; com ele não há dúvida (e não vira recorte)
    if ok && efeito != 0 {
        por(efeito, &DROPEFFECT_COPY.to_le_bytes());
    }
    // SAFETY: fecha a área aberta acima.
    unsafe { CloseClipboard() };
    ok
}

/// Abre a área de transferência (sem janela dona), com algumas tentativas curtas: outro programa pode estar com ela.
fn abrir() -> bool {
    for i in 0..5 {
        // SAFETY: sem janela dona; quem abre fecha com `CloseClipboard`.
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10 * (i + 1)));
    }
    false
}

/// Um bloco `GlobalAlloc(GMEM_MOVEABLE)` com os bytes na área aberta; se o sistema recusar, o bloco é liberado aqui (se
/// aceitar, passa a ser dele).
fn por(formato: u32, bytes: &[u8]) -> bool {
    let h = bloco_global(bytes);
    if h.is_null() {
        return false;
    }
    // SAFETY: bloco móvel e destravado, como o `SetClipboardData` pede; a área está aberta por quem chama.
    if unsafe { SetClipboardData(formato, h) }.is_null() {
        // SAFETY: o sistema não ficou com o bloco: ainda é nosso e ninguém mais o usa.
        unsafe { GlobalFree(h) };
        return false;
    }
    true
}

/// Os bytes num bloco `GlobalAlloc(GMEM_MOVEABLE)`; nulo se faltar memória.
fn bloco_global(bytes: &[u8]) -> HGLOBAL {
    // SAFETY: o bloco tem `bytes.len()` bytes (ou mais), é travado só para a cópia e destravado antes de voltar; se
    // não der para travar, é liberado.
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if h.is_null() {
            return h;
        }
        let p = GlobalLock(h);
        if p.is_null() {
            GlobalFree(h);
            return std::ptr::null_mut();
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast::<u8>(), bytes.len());
        GlobalUnlock(h);
        h
    }
}

/// O conteúdo do `CF_HDROP`: um `DROPFILES` (nomes em UTF-16 logo depois dele) e os caminhos, cada um terminado em
/// zero, com um zero a mais no fim. None sem caminho ou se algum tiver um zero no meio.
fn conteudo_hdrop(caminhos: &[PathBuf]) -> Option<Vec<u8>> {
    if caminhos.is_empty() {
        return None;
    }
    let mut nomes: Vec<u16> = Vec::new();
    for c in caminhos {
        let w = largo_sem_prefixo(c);
        if w.is_empty() || w.contains(&0) {
            return None;
        }
        nomes.extend_from_slice(&w);
        nomes.push(0);
    }
    nomes.push(0);
    let cab = std::mem::size_of::<DROPFILES>();
    let df = DROPFILES { pFiles: cab as u32, fWide: 1, ..Default::default() };
    // SAFETY: `DROPFILES` é `repr(C, packed(1))` só de inteiros (sem enchimento): os `cab` bytes dele são válidos.
    let cabecalho = unsafe { std::slice::from_raw_parts((&raw const df).cast::<u8>(), cab) };
    let mut out = Vec::with_capacity(cab + nomes.len() * 2);
    out.extend_from_slice(cabecalho);
    out.extend(nomes.iter().flat_map(|u| u.to_le_bytes()));
    Some(out)
}

/// O caminho em UTF-16 sem o prefixo `\\?\` do `canonicalize`, que o Explorador não aceita: `\\?\C:\x` vira `C:\x` e
/// `\\?\UNC\srv\pasta` vira `\\srv\pasta`.
fn largo_sem_prefixo(p: &Path) -> Vec<u16> {
    let w: Vec<u16> = p.as_os_str().encode_wide().collect();
    let largo = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let (unc, longo) = (largo(r"\\?\UNC\"), largo(r"\\?\"));
    if w.starts_with(&unc) {
        largo(r"\\").into_iter().chain(w[unc.len()..].iter().copied()).collect()
    } else if w.starts_with(&longo) {
        w[longo.len()..].to_vec()
    } else {
        w
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::DataExchange::{GetClipboardData, IsClipboardFormatAvailable};
    use windows_sys::Win32::UI::Shell::DragQueryFileW;

    /// Lê de volta os arquivos do `CF_HDROP` e o "Preferred DropEffect"; None se a área não abriu ou não tem arquivos.
    fn ler_da_area() -> Option<(Vec<PathBuf>, Option<u32>)> {
        if !abrir() {
            return None;
        }
        // SAFETY: a área está aberta por esta thread; os handles são do sistema e só são lidos antes de fechá-la.
        let lidos = unsafe {
            let h = if IsClipboardFormatAvailable(CF_HDROP as u32) != 0 { GetClipboardData(CF_HDROP as u32) } else { std::ptr::null_mut() };
            if h.is_null() {
                None
            } else {
                let n = DragQueryFileW(h, u32::MAX, std::ptr::null_mut(), 0);
                let arquivos = (0..n)
                    .map(|i| {
                        let tam = DragQueryFileW(h, i, std::ptr::null_mut(), 0);
                        let mut buf = vec![0u16; tam as usize + 1];
                        let lido = DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32);
                        PathBuf::from(OsString::from_wide(&buf[..lido as usize]))
                    })
                    .collect();
                let nome: Vec<u16> = "Preferred DropEffect".encode_utf16().chain([0]).collect();
                let he = GetClipboardData(RegisterClipboardFormatW(nome.as_ptr()));
                let p = if he.is_null() { std::ptr::null_mut() } else { GlobalLock(he) };
                let efeito = (!p.is_null()).then(|| std::ptr::read_unaligned(p.cast::<u32>()));
                if !p.is_null() {
                    GlobalUnlock(he);
                }
                Some((arquivos, efeito))
            }
        };
        // SAFETY: fecha a área aberta acima.
        unsafe { CloseClipboard() };
        lidos
    }

    /// Tenta algumas vezes: a área de transferência é de todos, e outro programa pode estar com ela aberta.
    fn com_tentativas<T>(mut f: impl FnMut() -> Option<T>) -> Option<T> {
        for _ in 0..20 {
            if let Some(v) = f() {
                return Some(v);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    }

    #[test]
    fn copia_arquivos_e_le_de_volta() {
        let pasta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/area-de-transferencia");
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let (a, b) = (pasta.join("um arquivo.txt"), pasta.join("anotação.md"));
        std::fs::write(&a, "um").unwrap();
        std::fs::write(&b, "dois").unwrap();
        // como na IDE: o canonicalize, com o prefixo \\?\ que precisa sair
        let caminhos = vec![std::fs::canonicalize(&a).unwrap(), std::fs::canonicalize(&b).unwrap()];
        assert!(caminhos[0].as_os_str().to_string_lossy().starts_with(r"\\?\"));
        assert!(com_tentativas(|| copiar_arquivos_para_o_clipboard(&caminhos).then_some(())).is_some(), "não deu para pôr na área de transferência");
        let (lidos, efeito) = com_tentativas(ler_da_area).expect("não deu para ler a área de transferência");
        let esperado: Vec<PathBuf> = caminhos.iter().map(|c| PathBuf::from(c.to_string_lossy().trim_start_matches(r"\\?\"))).collect();
        assert_eq!(lidos, esperado);
        assert_eq!(efeito, Some(DROPEFFECT_COPY));
    }

    #[test]
    fn tira_o_prefixo_longo() {
        let s = |p: &str| String::from_utf16(&largo_sem_prefixo(Path::new(p))).unwrap();
        assert_eq!(s(r"\\?\C:\proj\a.rs"), r"C:\proj\a.rs");
        assert_eq!(s(r"\\?\UNC\srv\pasta\b"), r"\\srv\pasta\b");
        assert_eq!(s(r"C:\proj"), r"C:\proj");
        assert!(conteudo_hdrop(&[]).is_none());
        let c = conteudo_hdrop(&[PathBuf::from(r"C:\a")]).unwrap();
        // 20 bytes do DROPFILES (pFiles = 20, fWide = 1), "C:\a", o zero dele e o zero do fim
        assert_eq!(c.len(), 20 + (4 + 2) * 2);
        assert_eq!(&c[..4], &20u32.to_le_bytes());
        assert_eq!(&c[16..20], &1i32.to_le_bytes());
    }
}
