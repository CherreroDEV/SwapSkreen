//! Ajustes que cambian en marcha: lectura, comprobación y aplicación de `/v1/config`.
use crate::app::{App, WINDOW};
use crate::log::log;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use swap_config::{Config, Hotkeys};
use swap_core::{Command, Event};
use swap_win32::input::KeyCombo;
use swap_win32::monitor::{self, Monitor};
use swap_win32::window;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

type Problem = (String, String);

fn hotkeys(h: &Hotkeys) -> [(&'static str, &str); 6] {
    [
        ("force_game", &h.force_game),
        ("toggle_automation", &h.toggle_automation),
        ("next_ready", &h.next_ready),
        ("mark_read", &h.mark_read),
        ("postpone_return", &h.postpone_return),
        ("return_no_pause", &h.return_no_pause),
    ]
}

/// En el mismo orden que `hotkeys`.
pub fn hotkey_command(id: usize) -> Option<Command> {
    [
        Command::ForceGame,
        Command::ToggleEnabled,
        Command::NextReady,
        Command::MarkRead { agent: None },
        Command::Postpone,
        Command::ReturnToAgent { agent: None, pause: false },
    ]
    .into_iter()
    .nth(id)
}

/// Teclas que se entienden, sin repetir y que no estorben al escribir.
pub fn check_keys(c: &Config) -> Result<(), Problem> {
    let mut seen: Vec<(KeyCombo, &str)> = Vec::new();
    for (name, text) in hotkeys(&c.hotkeys) {
        let field = format!("hotkeys.{name}");
        let mut combo = KeyCombo::parse(text).map_err(|e| (field.clone(), e))?;
        combo.modifiers.sort();
        let strong = combo.modifiers.iter().any(|m| [VK_CONTROL.0, VK_MENU.0].contains(m));
        if !strong && !(VK_F1.0..=VK_F24.0).contains(&combo.key) {
            return Err((field, format!("{text} se pulsaría al escribir; añade Ctrl o Alt")));
        }
        if let Some((_, other)) = seen.iter().find(|(k, _)| *k == combo) {
            return Err((field, format!("{text} ya está asignado a otra acción ({other})")));
        }
        seen.push((combo, name));
    }
    for (i, g) in c.games.iter().enumerate() {
        KeyCombo::parse(&g.pause_key).map_err(|e| (format!("games.{i}.pause_key"), e))?;
        KeyCombo::parse(g.resume_key()).map_err(|e| (format!("games.{i}.resume_key"), e))?;
    }
    Ok(())
}

/// Sustituye los atajos registrados. Devuelve los que ya usa otro programa: campo y texto.
pub fn register_hotkeys(hwnd: isize, h: &Hotkeys) -> Vec<(&'static str, String)> {
    let hwnd = Some(HWND(hwnd as _));
    let mut taken = Vec::new();
    for (i, (name, text)) in hotkeys(h).into_iter().enumerate() {
        unsafe {
            let _ = UnregisterHotKey(hwnd, i as i32);
        }
        let Ok(combo) = KeyCombo::parse(text) else { continue };
        let mods = combo.modifiers.iter().fold(MOD_NOREPEAT, |all, m| {
            all | match VIRTUAL_KEY(*m) {
                VK_CONTROL => MOD_CONTROL,
                VK_MENU => MOD_ALT,
                _ => MOD_SHIFT,
            }
        });
        if unsafe { RegisterHotKey(hwnd, i as i32, mods, combo.key as u32) }.is_err() {
            taken.push((name, text.to_owned()));
        }
    }
    taken
}

fn unregister_hotkeys(hwnd: isize) {
    for i in 0..6 {
        unsafe {
            let _ = UnregisterHotKey(Some(HWND(hwnd as _)), i);
        }
    }
}

fn problem(field: &str, error: impl std::fmt::Display) -> String {
    json!({ "field": field, "error": error.to_string() }).to_string()
}

impl App {
    pub fn get_config(&self) -> (u16, String) {
        // La revisión, antes que el contenido: si cambia entremedias, el guardado se rechaza.
        let rev = Config::revision(&self.home);
        match Config::load(&self.home) {
            Ok(c) => (200, json!({ "rev": rev, "config": c }).to_string()),
            Err(e) => (500, problem("", e)),
        }
    }

    pub fn put_config(&mut self, body: &[u8]) -> (u16, String) {
        let Ok(mut v) = serde_json::from_slice::<Value>(body) else { return (400, problem("", "formato")) };
        if v["rev"] != Config::revision(&self.home) {
            return (409, problem("", "la configuración ha cambiado entretanto"));
        }
        let new: Config = match serde_json::from_value(v["config"].take()) {
            Ok(c) => c,
            Err(e) => return (400, problem("", e)),
        };
        if let Err((field, e)) = new.validate().and_then(|_| check_keys(&new)) {
            return (422, problem(&field, e));
        }
        let monitors = monitor::enumerate().unwrap_or_default();
        let target = match new.general.target_monitor.as_str() {
            "" => monitors.iter().find(|m| m.primary),
            id => monitors.iter().find(|m| m.device_id == id),
        };
        let Some(target) = target.cloned() else {
            return (422, problem("general.target_monitor", "ese monitor no está conectado"));
        };
        let hwnd = WINDOW.load(Ordering::Relaxed);
        let keys_changed = new.hotkeys != self.config.hotkeys;
        if keys_changed {
            // Primero se sueltan todos: así dos acciones pueden intercambiar sus atajos.
            unregister_hotkeys(hwnd);
            let old = hotkeys(&self.config.hotkeys);
            let taken = register_hotkeys(hwnd, &new.hotkeys);
            // Uno que ya estaba ocupado antes no impide guardar lo demás.
            if let Some((name, text)) = taken.into_iter().find(|(n, t)| !old.contains(&(*n, t.as_str()))) {
                unregister_hotkeys(hwnd);
                register_hotkeys(hwnd, &self.config.hotkeys);
                return (422, problem(&format!("hotkeys.{name}"), format!("{text} ya lo usa otro programa")));
            }
        }
        if let Err(e) = new.save_with_backup(&self.home) {
            if keys_changed {
                unregister_hotkeys(hwnd);
                register_hotkeys(hwnd, &self.config.hotkeys);
            }
            return (500, problem("", format!("no se pudo guardar: {e}")));
        }
        self.apply_config(new, target);
        log!("Ajustes aplicados.");
        (200, json!({ "rev": Config::revision(&self.home) }).to_string())
    }

    fn apply_config(&mut self, mut new: Config, target: Monitor) {
        if self.game_arg.is_some() && !self.config.games.is_empty() {
            // El juego de `--game` es de esta sesión y no está en el archivo.
            new.games.insert(0, self.config.games.remove(0));
        }
        let desktop = new.desktop_agents != self.config.desktop_agents;
        self.config = new;
        if desktop {
            self.watch_desktop();
        }
        if let Err(e) = self.server.set_titles(self.config.hud.task_titles) {
            log!("No se pudo avisar a los relés: {e}");
        }
        if !self.config.hud.task_titles {
            self.forget_titles();
        }
        let now = self.now();
        let effects = self.engine.apply_settings(now, self.config.automation.clone());
        self.carry_out(effects);
        if target.device_id != self.monitor.device_id {
            if self.switching() {
                self.next_monitor = Some(target);
            } else {
                self.set_monitor(target);
            }
        }
        self.refresh_profile();
        self.refresh_front();
        self.dispatch(Event::Tick);
    }

    /// El perfil del juego abierto puede haber cambiado, o ya no existir.
    fn refresh_profile(&mut self) {
        if let Some((w, old)) = &mut self.game
            && let Some(info) = window::describe(w.hwnd)
        {
            let mut mine = self.config.games.iter().filter(|g| g.matches(&info.exe, &info.title));
            let same = mine.clone().find(|g| g.launch_path == old.launch_path);
            match same.or_else(|| mine.next()) {
                Some(g) => {
                    *old = g.clone();
                    let prewarn = g.prewarn_ms;
                    self.engine.set_prewarn(prewarn);
                }
                None => self.drop_game(),
            }
        }
        self.find_game();
    }

    pub fn set_monitor(&mut self, m: Monitor) {
        log!("Monitor objetivo: {}x{} en ({}, {})", m.rect.width(), m.rect.height(), m.rect.left, m.rect.top);
        self.monitor = m;
        self.check_monitors();
        self.refresh_front();
        self.dispatch(Event::Tick);
    }

    /// El panel es otro proceso: al cerrarlo libera toda su memoria.
    pub fn open_settings(&mut self) {
        let exe = std::env::current_exe().map(|e| e.with_file_name("swapskreen-settings.exe"));
        let opened = exe.map_err(|e| e.to_string()).and_then(|e| {
            std::process::Command::new(&e).env("SWAPSKREEN_HOME", &self.home).spawn().map_err(|e| e.to_string())
        });
        if let Err(e) = opened {
            self.notify(format!("No se pudo abrir el panel de ajustes: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_rules() {
        assert_eq!(check_keys(&Config::default()), Ok(()));
        let with = |text: &str| {
            let mut c = Config::default();
            c.hotkeys.mark_read = text.into();
            check_keys(&c).map_err(|e| e.0)
        };
        assert_eq!(with("F9"), Ok(()));
        for bad in ["L", "Shift+L", "Alt+Ctrl+G", "Ctrl+Alt+ñ", ""] {
            assert_eq!(with(bad), Err("hotkeys.mark_read".into()), "{bad}");
        }
    }

    #[test]
    fn every_hotkey_has_a_command() {
        assert!((0..6).all(|i| hotkey_command(i).is_some()) && hotkey_command(6).is_none());
    }
}
