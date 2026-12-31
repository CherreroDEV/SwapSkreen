use crate::{monitor, monitor::Rect, process};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

/// Referencia segura a una ventana: Windows recicla los HWND, así que se valida con PID e inicio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowRef {
    pub hwnd: isize,
    pub pid: u32,
    pub started_at: u64,
}

impl WindowRef {
    pub fn from_hwnd(hwnd: isize) -> Option<Self> {
        let pid = pid_of(hwnd)?;
        Some(WindowRef { hwnd, pid, started_at: process::started_at(pid)? })
    }

    pub fn is_valid(&self) -> bool {
        Self::from_hwnd(self.hwnd).as_ref() == Some(self)
    }
}

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub window: WindowRef,
    pub title: String,
    pub class: String,
    pub exe: String,
    pub monitor: isize,
    pub rect: Rect,
    pub minimized: bool,
    /// Ventanita flotante de una aplicación, no su ventana principal.
    pub companion: bool,
    /// `None`: Windows no deja consultarlo.
    pub elevated: Option<bool>,
}

fn pid_of(hwnd: isize) -> Option<u32> {
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(HWND(hwnd as _), Some(&mut pid)) };
    (tid != 0 && pid != 0).then_some(pid)
}

pub fn title(hwnd: isize) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(HWND(hwnd as _), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn class(hwnd: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(HWND(hwnd as _), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Ejecutable dueño de la ventana, aunque aún no sea visible.
pub fn exe(hwnd: isize) -> Option<String> {
    process::exe_name(pid_of(hwnd)?)
}

pub fn rect(hwnd: isize) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as _), &mut r).ok()? };
    Some(r.into())
}

pub fn is_minimized(hwnd: isize) -> bool {
    unsafe { IsIconic(HWND(hwnd as _)).as_bool() }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Las ventanas rápidas flotan sobre las demás o no se pueden maximizar.
pub fn is_companion(hwnd: isize) -> bool {
    let h = HWND(hwnd as _);
    let (style, ex) = unsafe { (GetWindowLongPtrW(h, GWL_STYLE) as u32, GetWindowLongPtrW(h, GWL_EXSTYLE) as u32) };
    companion_style(style, ex)
}

fn companion_style(style: u32, ex: u32) -> bool {
    ex & (WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0) != 0 || style & WS_MAXIMIZEBOX.0 == 0
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut v as *mut _ as *mut _, 4);
    }
    v != 0
}

/// Ventanas visibles de nivel superior, de delante hacia atrás.
pub fn list() -> Vec<WindowInfo> {
    unsafe extern "system" fn collect(h: HWND, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<isize>)).push(h.0 as isize) };
        true.into()
    }
    let mut all: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
    }
    all.into_iter().filter_map(describe).collect()
}

/// `None` si no es una ventana visible con título.
pub fn describe(hwnd: isize) -> Option<WindowInfo> {
    let h = HWND(hwnd as _);
    if !unsafe { IsWindowVisible(h) }.as_bool() || is_cloaked(h) {
        return None;
    }
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    if ex & WS_EX_TOOLWINDOW.0 != 0 {
        return None;
    }
    let title = title(hwnd);
    if title.is_empty() {
        return None;
    }
    let window = WindowRef::from_hwnd(hwnd)?;
    Some(WindowInfo {
        window,
        title,
        class: class(hwnd),
        exe: process::exe_name(window.pid).unwrap_or_default(),
        monitor: monitor::of_window(hwnd),
        rect: rect(hwnd)?,
        minimized: is_minimized(hwnd),
        companion: is_companion(hwnd),
        elevated: process::is_elevated(window.pid),
    })
}

/// Estado de las ventanas que NO están en el monitor objetivo, en orden Z.
pub fn snapshot_outside(target: isize) -> Vec<(isize, Rect, bool)> {
    list()
        .into_iter()
        .filter(|w| w.monitor != target)
        .map(|w| (w.window.hwnd, w.rect, w.minimized))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_main_windows_from_companions() {
        // Estilos reales de la ventana principal de Claude Desktop.
        assert!(!companion_style(0x14C7_0000, 0x0028_0100));
        assert!(companion_style(0x14C7_0000, 0x0028_0108)); // siempre encima
        assert!(companion_style(0x9400_0000, 0x0008_0000)); // sin marco ni maximizar
    }

    #[test]
    fn bogus_hwnd_has_no_reference() {
        assert_eq!(WindowRef::from_hwnd(0x7fff_fff0), None);
    }

    #[test]
    fn recycled_pid_is_rejected() {
        let hwnd = unsafe { GetDesktopWindow().0 as isize };
        if let Some(mut r) = WindowRef::from_hwnd(hwnd) {
            assert!(r.is_valid());
            r.started_at += 1;
            assert!(!r.is_valid());
        }
    }
}
