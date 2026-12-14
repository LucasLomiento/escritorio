//! A máquina de verdade no Windows: a captura pelo GDI (a área de trabalho inteira, em pixels de verdade) e o mouse e
//! o teclado pelo `SendInput`. O processo passa a enxergar os pixels de verdade (DPI por monitor) antes de tudo.

use std::sync::Once;
use std::time::Duration;

use image::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext, SetThreadDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VkKeyScanW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GW_OWNER, GetAncestor, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_MINIMIZE, SetCursorPos, ShowWindowAsync, WindowFromPoint,
};

use super::{Botao, Maquina, Retangulo, Tecla};

const DENTE: i32 = 120;

/// A máquina deste computador; `app` é o PID do Bullpen que abriu a sessão (0: nenhum), que sai da frente das ações.
pub struct Windows {
    app: u32,
}

impl Windows {
    pub fn nova(app: u32) -> Self {
        static DPI: Once = Once::new();
        // SAFETY: só muda como este processo (e esta thread) enxerga os pixels; sem ponteiros.
        DPI.call_once(|| unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        });
        // a thread também (vale mesmo se o processo já tinha outro modo): as coordenadas do mouse, da tela e da captura
        // ficam todas em pixels de verdade, com monitores de escalas diferentes
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Windows { app }
    }

    /// A janela é do Bullpen (o processo dela é o do app)?
    fn do_app(&self, j: HWND) -> bool {
        if self.app == 0 || j.is_null() {
            return false;
        }
        let mut pid = 0u32;
        // SAFETY: a janela veio do próprio Windows; o pid vai para uma local.
        unsafe { GetWindowThreadProcessId(j, &mut pid) };
        pid == self.app
    }
}

/// As janelas de cima (sem dona) de um processo, à vista e não minimizadas.
fn janelas_do_processo(pid: u32) -> Vec<HWND> {
    struct Busca {
        pid: u32,
        achadas: Vec<HWND>,
    }
    unsafe extern "system" fn cada(j: HWND, l: LPARAM) -> i32 {
        // SAFETY: `l` é o ponteiro da `Busca` abaixo, viva durante o EnumWindows.
        let b = unsafe { &mut *(l as *mut Busca) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(j, &mut pid) };
        if pid == b.pid && unsafe { IsWindowVisible(j) } != 0 && unsafe { IsIconic(j) } == 0 && unsafe { GetWindow(j, GW_OWNER) }.is_null() {
            b.achadas.push(j);
        }
        1
    }
    let mut b = Busca { pid, achadas: Vec::new() };
    // SAFETY: a função de volta só usa a `Busca`, que vive até o fim da chamada.
    unsafe { EnumWindows(Some(cada), &mut b as *mut Busca as LPARAM) };
    b.achadas
}

fn mandar(entradas: &[INPUT]) -> Result<(), String> {
    if entradas.is_empty() {
        return Ok(());
    }
    let n = unsafe { SendInput(entradas.len() as u32, entradas.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    if n as usize == entradas.len() {
        Ok(())
    } else {
        Err("Windows blocked the input (a program running as administrator may be in front, or the screen is locked)".into())
    }
}

fn mouse(flags: u32, dados: i32) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: dados as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn teclado(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

/// As teclas de um caractere em Unicode (aperta e solta cada unidade UTF-16).
fn unicode(c: char, out: &mut Vec<INPUT>) {
    let mut buf = [0u16; 2];
    for u in c.encode_utf16(&mut buf).iter() {
        out.push(teclado(0, *u, KEYEVENTF_UNICODE));
        out.push(teclado(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
    }
}

impl Maquina for Windows {
    fn tela(&self) -> Result<Retangulo, String> {
        let (x, y, w, h) = unsafe {
            (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
        };
        if w <= 0 || h <= 0 {
            return Err("could not read the screen size".into());
        }
        Ok(Retangulo { x, y, w: w as u32, h: h as u32 })
    }

    fn capturar(&self, r: Retangulo) -> Result<RgbaImage, String> {
        let (w, h) = (r.w as i32, r.h as i32);
        let mut bgra = vec![0u8; r.w as usize * r.h as usize * 4];
        unsafe {
            let tela = GetDC(std::ptr::null_mut());
            if tela.is_null() {
                return Err("could not read the screen".into());
            }
            let mem = CreateCompatibleDC(tela);
            let bmp = CreateCompatibleBitmap(tela, w, h);
            let antigo = SelectObject(mem, bmp);
            let ok = BitBlt(mem, 0, 0, w, h, tela, r.x, r.y, SRCCOPY | CAPTUREBLT) != 0;
            SelectObject(mem, antigo);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // negativo: as linhas de cima para baixo
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let linhas = if ok { GetDIBits(mem, bmp, 0, h as u32, bgra.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS) } else { 0 };
            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), tela);
            if linhas != h {
                return Err("could not capture the screen (is it locked?)".into());
            }
        }
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            px[3] = 255;
        }
        RgbaImage::from_raw(r.w, r.h, bgra).ok_or_else(|| "could not build the screenshot".into())
    }

    fn app_no_ponto(&self, x: i32, y: i32) -> bool {
        // SAFETY: só consultas ao Windows, com valores daqui.
        let j = unsafe { WindowFromPoint(POINT { x, y }) };
        !j.is_null() && self.do_app(unsafe { GetAncestor(j, GA_ROOT) })
    }

    fn app_em_foco(&self) -> bool {
        // SAFETY: só uma consulta ao Windows.
        self.do_app(unsafe { GetForegroundWindow() })
    }

    fn tirar_o_app(&self) {
        if self.app == 0 {
            return;
        }
        for j in janelas_do_processo(self.app) {
            // SAFETY: a janela veio do EnumWindows; o pedido não espera o Bullpen responder.
            unsafe { ShowWindowAsync(j, SW_MINIMIZE) };
        }
    }

    fn cursor(&self) -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
    }

    fn mover(&self, x: i32, y: i32) -> Result<(), String> {
        if unsafe { SetCursorPos(x, y) } != 0 { Ok(()) } else { Err("could not move the mouse".into()) }
    }

    fn botao(&self, b: Botao, apertado: bool) -> Result<(), String> {
        let f = match (b, apertado) {
            (Botao::Esquerdo, true) => MOUSEEVENTF_LEFTDOWN,
            (Botao::Esquerdo, false) => MOUSEEVENTF_LEFTUP,
            (Botao::Direito, true) => MOUSEEVENTF_RIGHTDOWN,
            (Botao::Direito, false) => MOUSEEVENTF_RIGHTUP,
            (Botao::Meio, true) => MOUSEEVENTF_MIDDLEDOWN,
            (Botao::Meio, false) => MOUSEEVENTF_MIDDLEUP,
        };
        mandar(&[mouse(f, 0)])
    }

    fn rolar(&self, dy: i32, dx: i32) -> Result<(), String> {
        let mut v = Vec::new();
        if dy != 0 {
            v.push(mouse(MOUSEEVENTF_WHEEL, dy * DENTE));
        }
        if dx != 0 {
            v.push(mouse(MOUSEEVENTF_HWHEEL, dx * DENTE));
        }
        mandar(&v)
    }

    fn tecla(&self, t: Tecla, apertada: bool) -> Result<(), String> {
        let solta = if apertada { 0 } else { KEYEVENTF_KEYUP };
        match t {
            Tecla::Vk { vk, estendida } => mandar(&[teclado(vk, 0, solta | if estendida { KEYEVENTF_EXTENDEDKEY } else { 0 })]),
            Tecla::Caractere(c) => {
                // a tecla do caractere no teclado de agora (para atalhos como ctrl+/); sem ela, o caractere em Unicode
                let vk = if (c as u32) < 0x10000 { unsafe { VkKeyScanW(c as u16) } } else { -1 };
                if vk != -1 {
                    mandar(&[teclado((vk & 0xFF) as u16, 0, solta)])
                } else if apertada {
                    let mut v = Vec::new();
                    unicode(c, &mut v);
                    mandar(&v)
                } else {
                    Ok(())
                }
            }
        }
    }

    fn digitar(&self, texto: &str) -> Result<(), String> {
        // em pedaços, para o programa da frente dar conta
        let chars: Vec<char> = texto.chars().filter(|c| *c != '\r').collect();
        for pedaco in chars.chunks(40) {
            let mut v = Vec::new();
            for &c in pedaco {
                if c == '\n' {
                    v.push(teclado(0x0D, 0, 0));
                    v.push(teclado(0x0D, 0, KEYEVENTF_KEYUP));
                } else {
                    unicode(c, &mut v);
                }
            }
            mandar(&v)?;
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    fn esperar(&self, d: Duration) {
        std::thread::sleep(d);
    }
}
