//! Actividad del usuario por Raw Input. Se conserva la clase de tecla, nunca cuál fue.
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Answer,
    Other,
}

/// Empieza o deja de recibir `WM_INPUT` del teclado en `hwnd`, aunque no tenga el foco.
pub fn listen(hwnd: isize, on: bool) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { HWND(hwnd as _) } else { HWND::default() },
    };
    unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32).is_ok() }
}

/// Clasifica un `WM_INPUT`. `None` si no es una pulsación que interese.
pub fn read_key(lparam: isize) -> Option<Key> {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let n = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam as _), RID_INPUT, Some(&mut raw as *mut _ as *mut _), &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if n == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
        return None;
    }
    let k = unsafe { raw.data.keyboard };
    let up = k.Flags as u32 & RI_KEY_BREAK != 0;
    let down = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) < 0 };
    if up {
        return None;
    }
    classify(k.VKey, down(VK_SHIFT), down(VK_CONTROL), down(VK_MENU))
}

pub fn ctrl_down() -> bool {
    unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 }
}

/// Un método de escritura (japonés, chino, coreano…) está activo en la ventana.
pub fn ime_open(hwnd: isize) -> bool {
    use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
    const WM_IME_CONTROL: u32 = 0x0283;
    const IMC_GETOPENSTATUS: usize = 5;
    unsafe {
        let ime = ImmGetDefaultIMEWnd(HWND(hwnd as _));
        let mut open = 0;
        !ime.is_invalid()
            && SendMessageTimeoutW(ime, WM_IME_CONTROL, WPARAM(IMC_GETOPENSTATUS), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut open)).0 != 0
            && open != 0
    }
}

fn classify(vk: u16, shift: bool, ctrl: bool, alt: bool) -> Option<Key> {
    let modifier = matches!(vk, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5 | 0x14 | 0x90 | 0x91 | 0xff);
    // Ctrl+Alt es de los atajos globales.
    if modifier || (ctrl && alt) {
        return None;
    }
    Some(match vk {
        0x0d if !shift => Key::Enter,
        0x31..=0x39 | 0x61..=0x69 | 0x59 | 0x4e if !ctrl && !alt => Key::Answer,
        _ => Key::Other,
    })
}

/// Milisegundos desde la última entrada del usuario en todo el sistema.
pub fn idle_ms() -> u64 {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return 0;
        }
        GetTickCount().wrapping_sub(info.dwTime) as u64
    }
}

/// Posición del puntero y ventana principal que hay debajo.
pub fn pointer() -> (i32, i32, isize) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        let root = GetAncestor(WindowFromPoint(p), GA_ROOT);
        (p.x, p.y, root.0 as isize)
    }
}

/// `hwnd` recibirá `WM_WTSSESSION_CHANGE`.
pub fn watch_session(hwnd: isize) -> bool {
    unsafe { WTSRegisterSessionNotification(HWND(hwnd as _), NOTIFY_FOR_THIS_SESSION).is_ok() }
}

/// Despierta el bucle de mensajes de `hwnd` desde cualquier hilo.
pub fn wake(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as _)), WM_APP, Default::default(), LPARAM(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_without_modifiers_or_hotkeys() {
        assert_eq!(classify(0x0d, false, false, false), Some(Key::Enter));
        assert_eq!(classify(0x0d, true, false, false), Some(Key::Other)); // Shift+Enter: línea nueva
        assert_eq!(classify(0x31, false, false, false), Some(Key::Answer));
        assert_eq!(classify(0x59, false, true, false), Some(Key::Other)); // Ctrl+Y
        assert_eq!(classify(0x41, false, false, false), Some(Key::Other));
        assert_eq!(classify(0x11, false, true, false), None);
        assert_eq!(classify(0x47, false, true, true), None); // Ctrl+Alt+G
    }
}
