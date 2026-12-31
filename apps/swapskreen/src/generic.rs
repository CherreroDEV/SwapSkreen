//! Respaldo para ventanas elegidas por el usuario. Sin ninguna activada, este hilo no existe;
//! sin una respuesta en marcha, duerme.
use crate::desktop::Update;
use crate::log::log;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use swap_adapters::desktop::Change;
use swap_adapters::title;
use swap_adapters::visual::{Press, Visual};
use swap_config::{DesktopAgent, Detection};
use swap_core::Layer;
use swap_win32::surface::Uia;
use swap_win32::user_input::{self, Key};
use swap_win32::window::{self, WindowRef};
use swap_win32::capture;

pub enum Note {
    /// Una ventana vigilada ha pasado delante.
    Front,
    Key { hwnd: isize, key: Key, ctrl: bool },
}

struct Watched {
    agent: DesktopAgent,
    window: Option<WindowRef>,
    open: bool,
    visual: Visual,
}

pub fn enabled(a: &DesktopAgent) -> bool {
    a.enabled && a.detection == Detection::EnterVisual
}

pub fn matches(a: &DesktopAgent, exe: &str, title: &str) -> bool {
    a.exe.eq_ignore_ascii_case(exe) && title.to_lowercase().contains(&a.title_pattern.to_lowercase())
}

/// Termina al soltar el extremo devuelto.
pub fn start(agents: Vec<DesktopAgent>, send: impl Fn(Update) + Send + 'static) -> Sender<Note> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let uia = match Uia::new() {
            Ok(u) => u,
            Err(e) => return log!("UI Automation no está disponible: {e}"),
        };
        let start = Instant::now();
        let mut all: Vec<Watched> =
            agents.into_iter().map(|agent| Watched { agent, window: None, open: false, visual: Visual::default() }).collect();
        loop {
            let wait = match () {
                _ if all.iter().any(|w| w.visual.pending()) => 250,
                _ if all.iter().any(|w| w.visual.working()) => 1_000,
                _ if all.iter().any(|w| w.open) => 5_000,
                _ => 3_600_000,
            };
            let note = match rx.recv_timeout(Duration::from_millis(wait)) {
                Ok(n) => Some(n),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let now = start.elapsed().as_millis() as u64;
            match note {
                // La primera consulta despierta la accesibilidad; así estará lista al enviar.
                Some(Note::Front) => _ = uia.focused_field_empty(),
                Some(Note::Key { hwnd, key, ctrl }) => {
                    let (exe, title) = (window::exe(hwnd).unwrap_or_default(), window::title(hwnd));
                    if let Some(w) = all.iter_mut().find(|w| matches(&w.agent, &exe, &title)) {
                        let press = match key {
                            Key::Enter if ctrl => Press::CtrlEnter,
                            Key::Enter => Press::Enter,
                            _ => Press::Typing,
                        };
                        // Mientras responde en una ventana no se cambia a otra.
                        if !w.visual.working() {
                            w.window = WindowRef::from_hwnd(hwnd);
                        }
                        w.visual.key(now, press, w.agent.ctrl_enter_sends, key == Key::Enter && user_input::ime_open(hwnd));
                    }
                }
                None => {}
            }
            for w in &mut all {
                let Some(win) = w.window else { continue };
                let mut out = Vec::new();
                if !win.is_valid() {
                    if w.open {
                        out.push(Change::Closed);
                    }
                    (w.window, w.open, w.visual) = (None, false, Visual::default());
                } else {
                    if w.visual.pending() {
                        let empty = (window::foreground() == win.hwnd).then(|| uia.focused_field_empty()).flatten();
                        out.extend(w.visual.field(now, empty));
                    }
                    if w.visual.working() {
                        let shown = matches(&w.agent, &window::exe(win.hwnd).unwrap_or_default(), &window::title(win.hwnd));
                        out.extend(w.visual.look(now, shown.then(|| capture::thumbnail(win.hwnd)).flatten()));
                    }
                    if !w.open && !out.is_empty() {
                        w.open = true;
                        out.insert(0, Change::Opened);
                    }
                }
                for change in out {
                    send(Update {
                        agent: format!("desktop:{}", w.agent.id),
                        name: w.agent.name.clone(),
                        window: win,
                        change,
                        title: title::from_window(&window::title(win.hwnd), &w.agent.title_pattern),
                        layer: Layer::EnterVisual,
                    });
                }
            }
        }
    });
    tx
}
