//! Observa las aplicaciones de chat que el usuario haya activado. Sin ninguna, no existe este hilo.
use crate::log::log;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use swap_adapters::desktop::{Change, Reading, Tracker, claude_page};
use swap_adapters::title;
use swap_config::{DesktopAgent, Detection};
use swap_core::Layer;
use swap_win32::surface::Uia;
use swap_win32::window::{self, WindowRef};

const TICK: Duration = Duration::from_millis(500);

/// Cada consulta le cuesta unos milisegundos a la aplicación observada: solo las necesarias.
fn pause_after(tracker: &Tracker) -> Duration {
    Duration::from_millis(match () {
        _ if tracker.working() => 1_000,
        _ if tracker.visible() => 1_500,
        // En otra sección no hay nada que ver, salvo que se vuelva al chat.
        _ => 3_000,
    })
}

pub struct Update {
    /// `desktop:<id>`
    pub agent: String,
    pub name: String,
    pub window: WindowRef,
    pub change: Change,
    pub title: Option<String>,
    pub layer: Layer,
}

/// Solo se siguen por UIA las que tienen lectura comprobada. ChatGPT Desktop llega por los hooks de Codex.
pub fn supported(a: &DesktopAgent) -> bool {
    a.enabled && a.detection == Detection::Uia && a.id == "claude-chat"
}

/// Al poner el indicador devuelto a `false`, el hilo termina.
pub fn start(agents: Vec<DesktopAgent>, send: impl Fn(Update) + Send + 'static) -> Arc<AtomicBool> {
    let on = Arc::new(AtomicBool::new(true));
    let alive = on.clone();
    std::thread::spawn(move || {
        let uia = match Uia::new() {
            Ok(u) => u,
            Err(e) => return log!("UI Automation no está disponible: {e}"),
        };
        let start = Instant::now();
        let mut all: Vec<(DesktopAgent, Tracker, Option<WindowRef>, Instant)> =
            agents.into_iter().map(|a| (a, Tracker::default(), None, start)).collect();
        while alive.load(Ordering::Relaxed) {
            for (a, tracker, found, look_at) in &mut all {
                let now = start.elapsed().as_millis() as u64;
                if Instant::now() < *look_at {
                    continue;
                }
                if found.is_none() {
                    *look_at = Instant::now() + Duration::from_secs(5);
                    *found = main_window(&a.exe);
                }
                let Some(w) = *found else { continue };
                let gone = !w.is_valid();
                // Para empezar una respuesta hay que estar delante; lo demás no hace falta mirarlo.
                if !gone && !tracker.working() && window::foreground() != w.hwnd {
                    continue;
                }
                let reading = (!gone).then(|| match uia.web_page(w.hwnd, "https://claude.ai") {
                    Some(p) => Reading { page: claude_page(&p.url), working: p.stop },
                    None => Reading { page: None, working: false },
                });
                let changes = tracker.step(now, reading);
                *look_at = Instant::now() + pause_after(tracker);
                if gone {
                    *found = None;
                }
                for change in changes {
                    let title = title::from_window(&window::title(w.hwnd), "");
                    send(Update { agent: format!("desktop:{}", a.id), name: a.name.clone(), window: w, change, title, layer: Layer::Uia });
                }
            }
            std::thread::sleep(TICK);
        }
    });
    on
}

/// La ventana principal, nunca una flotante.
fn main_window(exe: &str) -> Option<WindowRef> {
    window::list().into_iter().find(|w| w.exe.eq_ignore_ascii_case(exe) && !w.companion).map(|w| w.window)
}
