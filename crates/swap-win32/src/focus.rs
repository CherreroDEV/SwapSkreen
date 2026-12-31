use crate::{input, window};
use std::fmt;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Peldaño de la escalera con el que se consiguió el foco.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rung {
    AlreadyFront,
    Direct,
    NeutralInput,
    AttachThread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusError {
    Gone,
    Hung,
    Denied,
}

impl fmt::Display for FocusError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            FocusError::Gone => "la ventana ya no existe",
            FocusError::Hung => "la ventana no responde",
            FocusError::Denied => "Windows ha denegado el cambio de foco",
        })
    }
}

const SETTLE: Duration = Duration::from_millis(80);
/// Margen cuando Windows ya ha respondido que no; suele ser definitivo.
const REFUSED: Duration = Duration::from_millis(10);

/// Trae la ventana al frente y lo verifica. Recorre la escalera una sola vez.
///
/// `allow_attach` debe ser `false` si la ventana en primer plano es un juego.
pub fn bring_to_front(hwnd: isize, allow_attach: bool) -> Result<Rung, FocusError> {
    let target = HWND(hwnd as _);
    let is_front = || window::foreground() == hwnd;
    unsafe {
        if !IsWindow(Some(target)).as_bool() {
            return Err(FocusError::Gone);
        }
        if IsHungAppWindow(target).as_bool() {
            return Err(FocusError::Hung);
        }
        if window::is_minimized(hwnd) {
            let _ = ShowWindowAsync(target, SW_RESTORE);
            input::wait_while(Duration::from_millis(500), || window::is_minimized(hwnd));
        }
        if is_front() {
            return Ok(Rung::AlreadyFront);
        }
        let request = || {
            let accepted = SetForegroundWindow(target).as_bool();
            input::wait_while(if accepted { SETTLE } else { REFUSED }, || !is_front())
        };
        if request() {
            return Ok(Rung::Direct);
        }
        input::send_neutral();
        if request() {
            return Ok(Rung::NeutralInput);
        }
        let front = HWND(window::foreground() as _);
        if allow_attach && !front.is_invalid() && !IsHungAppWindow(front).as_bool() {
            let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, None));
            if other != 0 && other != me && AttachThreadInput(me, other, true).as_bool() {
                let _ = SetForegroundWindow(target);
                let _ = AttachThreadInput(me, other, false);
                if input::wait_while(SETTLE, || !is_front()) {
                    return Ok(Rung::AttachThread);
                }
            }
        }
        Err(if IsWindow(Some(target)).as_bool() { FocusError::Denied } else { FocusError::Gone })
    }
}
