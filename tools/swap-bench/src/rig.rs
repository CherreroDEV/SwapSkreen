//! Lo común a los ensayos de la Fase 3: juego y terminal falsos, HUD, sucesos y ratón.
#![allow(dead_code)] // Cada ensayo usa solo una parte.
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};
use swap_ipc::Client;
use swap_win32::monitor::{Monitor, Rect};
use swap_win32::{process, window};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

pub const ESC: u32 = 27;

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Ventanas de un proceso, también las de herramienta: (hwnd, título, visible).
pub fn windows_of(pid: u32) -> Vec<(isize, String, bool)> {
    unsafe extern "system" fn collect(h: HWND, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<isize>)).push(h.0 as isize) };
        true.into()
    }
    let mut all: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
        all.into_iter()
            .filter(|h| {
                let mut p = 0;
                GetWindowThreadProcessId(HWND(*h as _), Some(&mut p));
                p == pid
            })
            .map(|h| (h, window::title(h), IsWindowVisible(HWND(h as _)).as_bool()))
            .collect()
    }
}

pub struct Rig {
    pub dir: PathBuf,
    pub app: u32,
    pub term: isize,
    pub term_pid: u32,
    pub client: Client,
    pub sent: std::cell::Cell<u32>,
    pub failures: u32,
    pub target: Monitor,
}

impl Rig {
    pub fn check(&mut self, what: &str, ok: bool) {
        println!("{} {what}", if ok { "  ok   " } else { "  FALLO" });
        if !ok {
            self.failures += 1;
            println!("         estado: {}", self.client.get("/v1/state").unwrap_or_default());
            println!("         delante: {}; Esc: {}", window::title(window::foreground()), self.escs());
        }
    }
    pub fn until(&self, max: u64, f: impl Fn(&Rig) -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < ms(max) {
            if f(self) {
                return true;
            }
            sleep(ms(10));
        }
        false
    }
    pub fn own(&self, title: &str) -> Option<(isize, Rect)> {
        let w = windows_of(self.app).into_iter().find(|w| w.1 == title && w.2)?;
        Some((w.0, window::rect(w.0)?))
    }
    pub fn hud(&self) -> Option<(isize, Rect)> {
        self.own("SwapSkreen HUD")
    }
    pub fn picker(&self) -> Option<(isize, Rect)> {
        self.own("SwapSkreen: elegir juego")
    }
    pub fn game(&self) -> Option<isize> {
        window::list().into_iter().find(|w| w.title == "swapbench-game").map(|w| w.window.hwnd)
    }
    pub fn in_game(&self) -> bool {
        self.game() == Some(window::foreground())
    }
    pub fn in_term(&self) -> bool {
        window::foreground() == self.term
    }
    pub fn escs(&self) -> usize {
        let text = std::fs::read_to_string(self.dir.join("game.log")).unwrap_or_default();
        text.lines().filter(|l| l.ends_with(&format!(" down {ESC}"))).count()
    }
    pub fn event(&self, kind: &str) {
        self.sent.set(self.sent.get() + 1);
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        let started = process::started_at(self.term_pid).unwrap();
        let body = serde_json::json!({
            "v": 1, "event_id": format!("e{}", self.sent.get()), "source": "claude-code", "session_id": "s", "kind": kind,
            "sent_at_ms": at, "request_fingerprint": "r", "cwd_name": "prueba",
            "origin": { "agent_pid": self.term_pid, "agent_started_at": started, "ancestor_pids": [self.term_pid], "elevated": false }
        });
        self.client.post("/v1/events", &body.to_string()).unwrap();
    }
    pub fn command(&self, json: &str) {
        self.client.post("/v1/commands", json).unwrap();
    }
    pub fn config(&self) -> String {
        std::fs::read_to_string(self.dir.join("config.toml")).unwrap_or_default()
    }
}

/// Clic real del ratón, para comprobar que no cambia la ventana activa.
pub fn click(x: i32, y: i32) {
    let button = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
    };
    unsafe {
        let _ = SetCursorPos(x, y);
        sleep(ms(40));
        SendInput(&[button(MOUSEEVENTF_LEFTDOWN)], size_of::<INPUT>() as i32);
        sleep(ms(40));
        SendInput(&[button(MOUSEEVENTF_LEFTUP)], size_of::<INPUT>() as i32);
    }
}

pub fn inside(r: &Rect, area: &Rect) -> bool {
    r.left >= area.left && r.top >= area.top && r.right <= area.right && r.bottom <= area.bottom
}

/// Arrastra con el ratón, como una persona: pulsar, mover poco a poco y soltar.
pub fn drag(from: (i32, i32), to: (i32, i32)) {
    let button = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
    };
    unsafe {
        let _ = SetCursorPos(from.0, from.1);
        sleep(ms(60));
        SendInput(&[button(MOUSEEVENTF_LEFTDOWN)], size_of::<INPUT>() as i32);
        for i in 1..=30 {
            sleep(ms(10));
            let _ = SetCursorPos(from.0 + (to.0 - from.0) * i / 30, from.1 + (to.1 - from.1) * i / 30);
        }
        sleep(ms(80));
        SendInput(&[button(MOUSEEVENTF_LEFTUP)], size_of::<INPUT>() as i32);
    }
}

/// Sin `now` en los argumentos, espera a que nadie use el equipo. `false`: sigue en uso.
pub fn wait_for_idle() -> bool {
    let start = Instant::now();
    while !std::env::args().any(|a| a == "now") && swap_win32::user_input::idle_ms() < 45_000 {
        if start.elapsed() > Duration::from_secs(1_500) {
            println!("El equipo está en uso; no se ha probado nada.");
            return false;
        }
        sleep(ms(500));
    }
    true
}
