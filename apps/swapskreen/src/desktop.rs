//! Observa las aplicaciones de chat que el usuario haya activado. Sin ninguna, no existe este hilo.
use crate::log::log;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use swap_adapters::desktop::{Change, Reading, Tracker, chatgpt_page, claude_page};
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

type Reader = fn(&Uia, isize) -> Reading;

/// Lector de cada aplicación conocida.
fn reader(id: &str) -> Option<Reader> {
    match id {
        "claude-chat" => Some(|uia, hwnd| match uia.web_page(hwnd, "https://claude.ai") {
            Some(p) => Reading { page: claude_page(&p.url), working: p.stop },
            None => Reading { page: None, working: false },
        }),
        // Solo el chat normal: «Trabaja con Codex» ya llega por sus hooks.
        "chatgpt-chat" => Some(|uia, hwnd| match uia.mode_page(hwnd) {
            Some(p) => Reading { page: chatgpt_page(p.mode.as_deref(), p.field.as_deref(), &p.conversation), working: p.stop },
            None => Reading { page: None, working: false },
        }),
        _ => None,
    }
}

pub fn supported(a: &DesktopAgent) -> bool {
    a.enabled && a.detection == Detection::Uia && reader(&a.id).is_some()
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
                let (Some(w), Some(read)) = (*found, reader(&a.id)) else { continue };
                let gone = !w.is_valid();
                // Para empezar una respuesta hay que estar delante; lo demás no hace falta mirarlo.
                if !gone && !tracker.working() && window::foreground() != w.hwnd {
                    continue;
                }
                let reading = (!gone).then(|| read(&uia, w.hwnd));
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

/// Diagnóstico: qué se reconoce ahora en cada aplicación, sin mostrar su contenido.
pub fn describe() -> Result<(), String> {
    use swap_adapters::desktop::Page;
    let uia = Uia::new().map_err(|e| e.to_string())?;
    for (id, name, exe) in [("claude-chat", "Claude Desktop", "claude.exe"), ("chatgpt-chat", "ChatGPT Desktop", "ChatGPT.exe")] {
        let (Some(w), Some(read)) = (main_window(exe), reader(id)) else {
            println!("{name}: no está abierto");
            continue;
        };
        let mut r = read(&uia, w.hwnd);
        // La primera consulta despierta su accesibilidad.
        for _ in 0..10 {
            if r.page.is_some() {
                break;
            }
            std::thread::sleep(TICK);
            r = read(&uia, w.hwnd);
        }
        let t = Instant::now();
        read(&uia, w.hwnd);
        let page = match r.page {
            Some(Page::Chat(_)) => "chat",
            Some(Page::Other) => "otra sección (no se sigue por aquí)",
            None => "no se reconoce",
        };
        println!("{name}: {page}; respondiendo: {}; {} ms por consulta", if r.working { "sí" } else { "no" }, t.elapsed().as_millis());
    }
    Ok(())
}

/// La ventana principal, nunca una flotante.
fn main_window(exe: &str) -> Option<WindowRef> {
    window::list().into_iter().find(|w| w.exe.eq_ignore_ascii_case(exe) && !w.companion).map(|w| w.window)
}
