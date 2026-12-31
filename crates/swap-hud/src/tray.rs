use crate::model::{Action, HudState, mode_name};
use crate::paint::Painter;
use crate::scene::{self, TrayIcon};
use swap_core::Mode;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR};

pub const WM_TRAY: u32 = WM_APP + 20;

pub struct Tray {
    owner: HWND,
    icon: HICON,
    shown: Option<(TrayIcon, String)>,
}

fn look(h: &HudState) -> (TrayIcon, String) {
    let pending = h.finished() + h.asking();
    let icon = match () {
        _ if !h.enabled => TrayIcon::Paused,
        _ if pending > 0 => TrayIcon::Pending,
        _ => TrayIcon::Active,
    };
    let mut tip = format!("SwapSkreen: {}", if h.enabled { "activo" } else { "en pausa" });
    if pending > 0 {
        tip += &format!(", {pending} pendiente{}", if pending == 1 { "" } else { "s" });
    }
    (icon, tip)
}

impl Tray {
    pub fn new(owner: HWND) -> Tray {
        Tray { owner, icon: HICON::default(), shown: None }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.owner,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        if let Some((_, tip)) = &self.shown {
            for (to, from) in d.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
                *to = from;
            }
        }
        d
    }

    pub fn update(&mut self, h: &HudState, painter: &mut Painter) {
        let now = look(h);
        if self.shown.as_ref() == Some(&now) {
            return;
        }
        let Ok(icon) = painter.icon(&scene::tray(now.0), 1.0) else { return };
        let old = std::mem::replace(&mut self.icon, icon);
        self.shown = Some(now);
        self.show();
        unsafe {
            if !old.is_invalid() {
                let _ = DestroyIcon(old);
            }
        }
    }

    /// También sirve cuando el Explorador se reinicia y pierde todos los iconos.
    pub fn show(&self) {
        let d = self.data();
        unsafe {
            if !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
                let _ = Shell_NotifyIconW(NIM_ADD, &d);
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

/// Bloquea hasta que se elige algo o se cierra el menú.
pub fn menu(owner: HWND, h: &HudState) -> Option<Action> {
    let mut actions: Vec<Action> = Vec::new();
    unsafe {
        let (menu, modes) = (CreatePopupMenu().ok()?, CreatePopupMenu().ok()?);
        let mut add = |to: HMENU, text: &str, flags: MENU_ITEM_FLAGS, action: Option<Action>| {
            let id = match action {
                Some(a) => {
                    actions.push(a);
                    actions.len()
                }
                None => 0,
            };
            let _ = AppendMenuW(to, MF_STRING | flags, id, &HSTRING::from(text));
        };
        let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        add(menu, &look(h).1, MF_GRAYED, None);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(menu, if h.enabled { "Pausar automatización" } else { "Activar automatización" }, MF_ENABLED, Some(Action::ToggleEnabled));
        for m in [Mode::Adaptive, Mode::All, Mode::Immediate] {
            add(modes, mode_name(m), check(m == h.mode), Some(Action::SetMode(m)));
        }
        let _ = AppendMenuW(menu, MF_POPUP, modes.0 as usize, &HSTRING::from("Modo"));
        let read = if h.finished() > 0 { MF_ENABLED } else { MF_GRAYED };
        add(menu, "Marcar como leídos", read, Some(Action::MarkRead));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(menu, if h.game.is_some() { "Cambiar de juego…" } else { "Lanzar juego…" }, MF_ENABLED, Some(Action::OpenLauncher));
        if h.game.as_ref().is_some_and(|g| g.frozen) {
            add(menu, "Reanudar el juego congelado", MF_ENABLED, Some(Action::ThawGame));
        }
        if let Some(g) = &h.game {
            add(menu, "Quitar la pausa al volver", check(g.resume), Some(Action::ToggleResume));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(menu, "Ajustes…", MF_ENABLED, Some(Action::OpenSettings));
        if swap_win32::process::is_elevated(std::process::id()) != Some(true) {
            add(menu, "Reiniciar como administrador", MF_ENABLED, Some(Action::RestartAsAdmin));
        }
        add(menu, "Salir", MF_ENABLED, Some(Action::Quit));

        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let before = GetForegroundWindow();
        // Sin esto, el menú no se cierra al pulsar fuera.
        let _ = SetForegroundWindow(owner);
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, owner, None).0;
        let _ = DestroyMenu(menu);
        // El teclado no debe quedarse en una ventana que no lo usa.
        if GetForegroundWindow() == owner && !before.is_invalid() {
            let _ = SetForegroundWindow(before);
        }
        actions.into_iter().nth((id as usize).checked_sub(1)?)
    }
}
