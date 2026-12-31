//! Cambio bidireccional entre una ventana dev y un juego del mismo monitor.
use crate::airlock::{Airlock, Calm};
use crate::focus::{self, FocusError, Rung};
use crate::input::{self, KeyCombo};
use crate::monitor::{self, Monitor};
use crate::window::{self, WindowInfo, WindowRef};
use crate::process;
use std::fmt;
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum PauseStrategy {
    Key { combo: KeyCombo, hold: Duration, delay: Duration },
    /// El juego se pausa solo al perder el foco.
    Native,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchError {
    SameWindow,
    WrongMonitor,
    /// La ventana es de administrador y SwapSkreen no.
    Elevated,
    DevGone,
    GameGone,
    /// El usuario tomó el control: se abandona sin pelear por el foco.
    UserMoved,
    KeysHeld,
    Airlock(FocusError),
    Focus(FocusError),
}

impl fmt::Display for SwitchError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::SameWindow => f.write_str("la ventana dev y el juego son la misma"),
            Self::WrongMonitor => f.write_str("las dos ventanas deben estar en el monitor objetivo"),
            Self::Elevated => f.write_str(
                "una ventana se ejecuta como administrador; usa un perfil sin elevar o abre SwapSkreen como administrador",
            ),
            Self::DevGone => f.write_str("la ventana dev ya no existe"),
            Self::GameGone => f.write_str("el juego se ha cerrado"),
            Self::UserMoved => f.write_str("has cambiado de ventana; cambio cancelado"),
            Self::KeysHeld => f.write_str("hay teclas pulsadas; cambio cancelado"),
            Self::Airlock(e) => write!(f, "la esclusa no obtuvo el foco: {e}"),
            Self::Focus(e) => write!(f, "no se pudo completar el cambio: {e}"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ReturnReport {
    pub to_airlock: Rung,
    pub to_dev: Rung,
    pub calm: Calm,
}

const CALM: Duration = Duration::from_millis(300);
const RECHECK: Duration = Duration::from_millis(20);
const RELEASE: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug)]
pub struct Pair {
    pub dev: WindowRef,
    pub game: WindowRef,
    pub monitor: Monitor,
}

impl Pair {
    pub fn new(dev: &WindowInfo, game: &WindowInfo, monitor: Monitor) -> Result<Self, SwitchError> {
        let own_elevated = process::is_elevated(std::process::id()) == Some(true);
        check(dev, game, monitor.handle, own_elevated)?;
        Ok(Pair { dev: dev.window, game: game.window, monitor })
    }

    fn validate(&self) -> Result<(), SwitchError> {
        if !self.game.is_valid() {
            return Err(SwitchError::GameGone);
        }
        if !self.dev.is_valid() {
            return Err(SwitchError::DevGone);
        }
        let here = |w: &WindowRef| monitor::of_window(w.hwnd) == self.monitor.handle;
        if !here(&self.dev) || !here(&self.game) {
            return Err(SwitchError::WrongMonitor);
        }
        Ok(())
    }

    /// El juego perdió el foco: distingue un cierre de un cambio hecho por el usuario.
    fn lost_game(&self) -> SwitchError {
        if self.game.is_valid() { SwitchError::UserMoved } else { SwitchError::GameGone }
    }

    pub fn to_game(&self) -> Result<Rung, SwitchError> {
        self.validate()?;
        let origin = window::foreground();
        if !input::wait_while(RELEASE, input::any_key_down) {
            return Err(SwitchError::KeysHeld);
        }
        if window::foreground() != origin {
            return Err(SwitchError::UserMoved);
        }
        focus::bring_to_front(self.game.hwnd, true).map_err(SwitchError::Focus)
    }

    pub fn to_dev(&self, pause: &PauseStrategy, airlock: &Airlock) -> Result<ReturnReport, SwitchError> {
        self.to_dev_with(pause, airlock, || {}, |_| {})
    }

    /// `prepare` se ejecuta con la esclusa cerrada y no debe mover el foco: elige pestaña y panel.
    /// `hand_over` entrega el foco a lo elegido, ya sin teclas pulsadas.
    pub fn to_dev_with<T>(
        &self,
        pause: &PauseStrategy,
        airlock: &Airlock,
        prepare: impl FnOnce() -> T,
        hand_over: impl FnOnce(T),
    ) -> Result<ReturnReport, SwitchError> {
        self.validate()?;
        let in_game = || window::foreground() == self.game.hwnd;
        if !in_game() {
            return Err(SwitchError::UserMoved);
        }
        if let PauseStrategy::Key { combo, hold, delay } = pause {
            // Con Ctrl pulsado, Esc abriría el menú Inicio.
            if !input::wait_while(RELEASE, input::modifiers_down) {
                return Err(SwitchError::KeysHeld);
            }
            if !in_game() {
                return Err(self.lost_game());
            }
            input::send_combo(combo, *hold);
            std::thread::sleep(*delay);
            if !in_game() {
                return Err(self.lost_game());
            }
        }
        let to_airlock = airlock.enter(self.monitor.rect).map_err(SwitchError::Airlock)?;
        let result = airlock
            .wait_calm(CALM)
            .map_err(|_| SwitchError::UserMoved)
            .and_then(|mut calm| {
                let chosen = prepare();
                // Pudo pulsarse algo mientras se elegía el panel.
                let after = airlock.wait_calm(RECHECK).map_err(|_| SwitchError::UserMoved)?;
                calm.absorbed = after.absorbed;
                calm.waited += after.waited;
                hand_over(chosen);
                // Delante está nuestra propia ventana o ya la terminal, no el juego.
                let to_dev = focus::bring_to_front(self.dev.hwnd, false).map_err(SwitchError::Focus)?;
                Ok(ReturnReport { to_airlock, to_dev, calm })
            });
        airlock.leave();
        result
    }
}

/// Trae al frente una ventana del monitor objetivo cuando no se sale de un juego.
pub fn focus_single(target: &WindowInfo, monitor: &Monitor) -> Result<Rung, SwitchError> {
    let own_elevated = process::is_elevated(std::process::id()) == Some(true);
    if !own_elevated && target.elevated != Some(false) {
        return Err(SwitchError::Elevated);
    }
    if target.monitor != monitor.handle {
        return Err(SwitchError::WrongMonitor);
    }
    let origin = window::foreground();
    if !input::wait_while(RELEASE, input::any_key_down) {
        return Err(SwitchError::KeysHeld);
    }
    if window::foreground() != origin {
        return Err(SwitchError::UserMoved);
    }
    focus::bring_to_front(target.window.hwnd, true).map_err(SwitchError::Focus)
}

/// Quita la pausa del juego recién enfocado. `false`: no se ha enviado nada.
pub fn resume(game: &WindowRef, key: &KeyCombo, delay: Duration) -> bool {
    let in_game = || window::foreground() == game.hwnd;
    std::thread::sleep(delay);
    // El salto pudo pedirse con Ctrl+Alt+G: con Ctrl pulsado, Esc abriría el menú Inicio.
    in_game()
        && input::wait_while(RELEASE, input::modifiers_down)
        && in_game()
        && input::send_combo(key, Duration::from_millis(50))
}

fn check(dev: &WindowInfo, game: &WindowInfo, target: isize, own_elevated: bool) -> Result<(), SwitchError> {
    if dev.window.hwnd == game.window.hwnd {
        return Err(SwitchError::SameWindow);
    }
    // Sin datos se supone lo peor: SendInput no avisa cuando Windows lo bloquea.
    if !own_elevated && [dev, game].iter().any(|w| w.elevated != Some(false)) {
        return Err(SwitchError::Elevated);
    }
    if [dev, game].iter().any(|w| w.monitor != target) {
        return Err(SwitchError::WrongMonitor);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Rect;

    fn win(hwnd: isize, monitor: isize, elevated: Option<bool>) -> WindowInfo {
        WindowInfo {
            window: WindowRef { hwnd, pid: 1, started_at: 1 },
            title: "t".into(),
            class: "c".into(),
            exe: "e.exe".into(),
            monitor,
            rect: Rect { left: 0, top: 0, right: 10, bottom: 10 },
            minimized: false,
            companion: false,
            elevated,
        }
    }

    #[test]
    fn accepts_two_normal_windows_on_target() {
        assert_eq!(check(&win(1, 7, Some(false)), &win(2, 7, Some(false)), 7, false), Ok(()));
    }

    #[test]
    fn rejects_same_window() {
        let w = win(1, 7, Some(false));
        assert_eq!(check(&w, &w, 7, false), Err(SwitchError::SameWindow));
    }

    #[test]
    fn rejects_window_on_other_monitor() {
        let (a, b) = (win(1, 7, Some(false)), win(2, 8, Some(false)));
        assert_eq!(check(&a, &b, 7, false), Err(SwitchError::WrongMonitor));
        assert_eq!(check(&b, &a, 7, false), Err(SwitchError::WrongMonitor));
    }

    #[test]
    fn elevated_or_unknown_needs_elevation() {
        for e in [Some(true), None] {
            assert_eq!(check(&win(1, 7, e), &win(2, 7, Some(false)), 7, false), Err(SwitchError::Elevated));
            assert_eq!(check(&win(1, 7, e), &win(2, 7, Some(false)), 7, true), Ok(()));
        }
    }
}
