use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::{BOOL, PCWSTR, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

#[derive(Clone, Debug)]
pub struct Monitor {
    pub handle: isize,
    /// `\\.\DISPLAY1`: puede cambiar al reconectar.
    pub name: String,
    /// Ruta de la interfaz del dispositivo: estable, es la que se guarda.
    pub device_id: String,
    pub rect: Rect,
    pub work: Rect,
    pub primary: bool,
}

pub(crate) fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn enumerate() -> Result<Vec<Monitor>> {
    unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<isize>)).push(h.0 as isize) };
        true.into()
    }
    let mut handles: Vec<isize> = Vec::new();
    unsafe {
        EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut handles as *mut _ as isize)).ok()?;
    }
    Ok(handles.into_iter().filter_map(describe).collect())
}

fn describe(handle: isize) -> Option<Monitor> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe {
        GetMonitorInfoW(HMONITOR(handle as _), &mut info as *mut _ as *mut MONITORINFO).ok().ok()?;
    }
    let mut dev = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
    let found = unsafe {
        EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut dev, EDD_GET_DEVICE_INTERFACE_NAME)
    };
    let name = from_wide(&info.szDevice);
    Some(Monitor {
        handle,
        device_id: if found.as_bool() { from_wide(&dev.DeviceID) } else { name.clone() },
        name,
        rect: info.monitorInfo.rcMonitor.into(),
        work: info.monitorInfo.rcWork.into(),
        primary: info.monitorInfo.dwFlags & 1 != 0,
    })
}

/// Monitor que contiene la mayor parte de la ventana; 0 si no está en ninguno.
/// Si está minimizada, el monitor en el que reaparecerá.
pub fn of_window(hwnd: isize) -> isize {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, IsIconic, WINDOWPLACEMENT};
    let h = HWND(hwnd as _);
    if unsafe { IsIconic(h) }.as_bool() {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if unsafe { GetWindowPlacement(h, &mut p) }.is_ok() {
            return unsafe { MonitorFromRect(&p.rcNormalPosition, MONITOR_DEFAULTTONULL).0 as isize };
        }
    }
    unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONULL).0 as isize }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_with_negative_x() {
        let left = Rect { left: -1920, top: 0, right: 0, bottom: 1080 };
        assert_eq!((left.width(), left.height()), (1920, 1080));
        assert!(left.contains(-1, 10));
        assert!(!left.contains(0, 10));
    }

    #[test]
    fn finds_exactly_one_primary() {
        let all = enumerate().unwrap();
        assert_eq!(all.iter().filter(|m| m.primary).count(), 1);
        assert!(all.iter().all(|m| !m.device_id.is_empty() && m.rect.width() > 0));
    }
}
