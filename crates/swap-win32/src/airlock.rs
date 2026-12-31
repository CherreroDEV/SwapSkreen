//! Esclusa de foco: absorbe las teclas del juego para que nunca lleguen a la terminal.
use crate::focus::{self, FocusError, Rung};
use crate::monitor::Rect;
use crate::{input, window};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

const WIDTH: i32 = 260;
const HEIGHT: i32 = 44;
/// Prácticamente invisible: en el caso normal la esclusa pasa desapercibida.
const HIDDEN_ALPHA: u8 = 1;
const VISIBLE_ALPHA: u8 = 235;
const SHOW_HINT_AFTER: Duration = Duration::from_millis(500);

static ABSORBED: AtomicU32 = AtomicU32::new(0);

pub struct Airlock {
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Calm {
    pub waited: Duration,
    /// Pulsaciones que habrían acabado en la terminal.
    pub absorbed: u32,
}

/// El usuario cambió de ventana mientras se esperaba.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusLost;

impl Airlock {
    pub fn new() -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::spawn(move || match create() {
            Ok(hwnd) => {
                let _ = tx.send(Ok(hwnd.0 as isize));
                let mut msg = MSG::default();
                unsafe {
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(Err(e));
            }
        });
        let hwnd = rx.recv().map_err(|_| windows::core::Error::from(E_FAIL))??;
        Ok(Airlock { hwnd, thread: Some(thread) })
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    pub fn bounds(area: Rect) -> Rect {
        let left = area.left + (area.width() - WIDTH) / 2;
        let top = area.top + 24;
        Rect { left, top, right: left + WIDTH, bottom: top + HEIGHT }
    }

    /// Toma el foco del juego. Nunca usa `AttachThreadInput`, porque delante hay un juego.
    pub fn enter(&self, area: Rect) -> std::result::Result<Rung, FocusError> {
        let b = Self::bounds(area);
        ABSORBED.store(0, Ordering::Relaxed);
        self.set_alpha(HIDDEN_ALPHA);
        unsafe {
            let _ = SetWindowPos(
                HWND(self.hwnd as _), Some(HWND_TOPMOST), b.left, b.top, WIDTH, HEIGHT,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        focus::bring_to_front(self.hwnd, false).inspect_err(|_| self.leave())
    }

    /// Espera a que no haya nada pulsado durante `calm` seguido. Sin límite: entregar el foco
    /// con teclas pulsadas podría aprobar un permiso.
    pub fn wait_calm(&self, calm: Duration) -> std::result::Result<Calm, FocusLost> {
        let start = Instant::now();
        let mut quiet_since = start;
        let mut seen = ABSORBED.load(Ordering::Relaxed);
        let mut hint = false;
        loop {
            if window::foreground() != self.hwnd {
                return Err(FocusLost);
            }
            let absorbed = ABSORBED.load(Ordering::Relaxed);
            if input::any_key_down() || absorbed != seen {
                seen = absorbed;
                quiet_since = Instant::now();
            } else if quiet_since.elapsed() >= calm {
                return Ok(Calm { waited: start.elapsed(), absorbed });
            }
            if !hint && start.elapsed() >= calm + SHOW_HINT_AFTER {
                hint = true;
                self.set_alpha(VISIBLE_ALPHA);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Ocultar solo después de entregar el foco; antes, Windows activaría otra ventana cualquiera.
    pub fn leave(&self) {
        unsafe {
            let _ = ShowWindowAsync(HWND(self.hwnd as _), SW_HIDE);
        }
    }

    fn set_alpha(&self, alpha: u8) {
        unsafe {
            let _ = SetLayeredWindowAttributes(HWND(self.hwnd as _), COLORREF(0), alpha, LWA_ALPHA);
        }
    }
}

impl Drop for Airlock {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as _)), WM_APP, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn create() -> Result<HWND> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("SwapSkreenAirlock");
        // Si ya está registrada, CreateWindowExW la reutiliza.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            class, w!("SwapSkreen"), WS_POPUP, 0, 0, WIDTH, HEIGHT,
            None, None, Some(instance), None,
        )
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                ABSORBED.fetch_add(1, Ordering::Relaxed);
                LRESULT(0)
            }
            WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR | WM_CLOSE => LRESULT(0),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT { left: 0, top: 0, right: WIDTH, bottom: HEIGHT };
                let bg = CreateSolidBrush(COLORREF(0x00241e1c));
                FillRect(dc, &r, bg);
                let _ = DeleteObject(bg.into());
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0x00f0f0f0));
                let old = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
                let mut text: Vec<u16> = "Suelta las teclas para continuar".encode_utf16().collect();
                DrawTextW(dc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                SelectObject(dc, old);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_APP => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
