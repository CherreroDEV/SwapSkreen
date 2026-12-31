//! Hilos auxiliares: observación por UIA y cambios de ventana.
use crate::log::log;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};
use swap_win32::airlock::Airlock;
use swap_win32::input::KeyCombo;
use swap_win32::monitor::Monitor;
use swap_win32::suspend::Frozen;
use swap_win32::surface::{self, Reached, Uia, View};
use swap_win32::switcher::{self, Pair, PauseStrategy, SwitchError};
use swap_win32::user_input::Key;
use swap_win32::window::{self, WindowRef};

/// Petición al observador, siempre sobre la ventana en primer plano.
pub enum Look {
    /// Cambió la ventana activa.
    Front { hwnd: isize },
    Key { hwnd: isize, key: Key, at: u64 },
    /// El puntero se movió o hizo clic o rueda; `under` es la ventana que tiene debajo.
    Pointer { hwnd: isize, x: i32, y: i32, under: isize },
}

pub struct Seen {
    pub view: View,
    pub key: Option<(Key, u64)>,
    pub pointer: Option<(i32, i32, isize)>,
}

/// Una vista tan reciente vale para teclas normales; Enter y respuestas exigen una nueva.
const FRESH: Duration = Duration::from_millis(300);

pub fn observer(out: impl Fn(Seen) + Send + 'static) -> Sender<Look> {
    let (tx, rx) = mpsc::channel::<Look>();
    std::thread::spawn(move || {
        let uia = match Uia::new() {
            Ok(u) => u,
            Err(e) => return log!("UI Automation no está disponible: {e}"),
        };
        let mut last: Option<(Instant, View)> = None;
        for look in rx {
            let (hwnd, key, pointer, reuse) = match look {
                Look::Front { hwnd } => (hwnd, None, None, false),
                Look::Key { hwnd, key, at } => (hwnd, Some((key, at)), None, key == Key::Other),
                Look::Pointer { hwnd, x, y, under } => (hwnd, None, Some((x, y, under)), false),
            };
            let cached = last
                .as_ref()
                .filter(|(t, v)| reuse && v.hwnd == hwnd && t.elapsed() < FRESH)
                .map(|(_, v)| v.clone());
            let view = cached.unwrap_or_else(|| {
                #[cfg(debug_assertions)]
                crate::app::fault("observador", || std::thread::sleep(Duration::from_secs(3600)));
                let v = uia.view(hwnd);
                last = Some((Instant::now(), v.clone()));
                v
            });
            out(Seen { view, key, pointer });
        }
    });
    tx
}

/// Congelar el juego al salir de él: programa vigilante y carpeta de datos.
pub struct Freeze {
    pub guard: PathBuf,
    pub home: PathBuf,
}

/// Juego congelado, si lo hay. Al soltarlo se reanuda.
static FROZEN: Mutex<Option<Frozen>> = Mutex::new(None);

pub fn frozen() -> Option<WindowRef> {
    FROZEN.lock().unwrap().as_ref().map(|f| f.game)
}

/// Devuelve si había algo que reanudar.
pub fn thaw() -> bool {
    FROZEN.lock().unwrap().take().is_some()
}

pub enum Job {
    /// `resume`: tecla que quita la pausa y espera previa, con el juego ya delante.
    ToGame { game: WindowRef, resume: Option<(KeyCombo, Duration)> },
    ToDev { surface: String, game: Option<WindowRef>, pause: PauseStrategy, freeze: Option<Freeze> },
}

pub struct Switched {
    pub result: Result<String, String>,
    /// El juego ya no está en pausa: se envió la tecla o se descongeló.
    pub resumed: bool,
    /// Algo que el usuario debe saber aunque el cambio haya ido bien.
    pub note: Option<String>,
    /// Vista de la terminal al terminar un regreso.
    pub view: Option<View>,
}

/// `ready` recibe el HWND de la esclusa, para no confundirla con una ventana ajena.
pub fn switcher(ready: Sender<isize>, out: impl Fn(Switched) + Send + 'static) -> Sender<(Job, Monitor)> {
    let (tx, rx) = mpsc::channel::<(Job, Monitor)>();
    std::thread::spawn(move || {
        let (uia, airlock) = match (Uia::new(), Airlock::new()) {
            (Ok(u), Ok(a)) => (u, a),
            (Err(e), _) => return log!("UI Automation no está disponible: {e}"),
            (_, Err(e)) => return log!("no se pudo crear la esclusa: {e}"),
        };
        let _ = ready.send(airlock.hwnd());
        for (job, monitor) in rx {
            let (mut resumed, mut note) = (false, None);
            let (result, view) = match job {
                Job::ToGame { game, resume } => (to_game(game, resume, &monitor, &mut resumed), None),
                Job::ToDev { surface, game, pause, freeze } => {
                    to_dev(&surface, game, &pause, freeze, &monitor, &uia, &airlock, &mut note)
                }
            };
            out(Switched { result: result.map_err(|e| e.to_string()), resumed, note, view });
        }
    });
    tx
}

fn live(w: WindowRef) -> Option<window::WindowInfo> {
    window::describe(w.hwnd).filter(|i| i.window == w)
}

fn to_game(
    game: WindowRef,
    resume: Option<(KeyCombo, Duration)>,
    monitor: &Monitor,
    resumed: &mut bool,
) -> Result<String, SwitchError> {
    let info = live(game).ok_or(SwitchError::GameGone)?;
    if thaw() {
        *resumed = true;
        // Un juego recién reanudado aún no atiende a Windows.
        std::thread::sleep(Duration::from_millis(80));
    }
    switcher::focus_single(&info, monitor)?;
    let Some((key, delay)) = resume else { return Ok("al juego".into()) };
    let sent = switcher::resume(&game, &key, delay);
    *resumed |= sent;
    Ok(if sent { "al juego, sin pausa" } else { "al juego; no se ha podido quitar la pausa" }.into())
}

#[allow(clippy::too_many_arguments)] // Todo lo que necesita un cambio; solo se llama aquí.
fn to_dev(
    target: &str,
    game: Option<WindowRef>,
    pause: &PauseStrategy,
    freeze: Option<Freeze>,
    monitor: &Monitor,
    uia: &Uia,
    airlock: &Airlock,
    note: &mut Option<String>,
) -> (Result<String, SwitchError>, Option<View>) {
    let Some(dev) = surface::hwnd_of(target).and_then(window::describe) else {
        return (Err(SwitchError::DevGone), None);
    };
    let mut reached = Reached::Window;
    let result = match game {
        Some(game) => live(game)
            .ok_or(SwitchError::GameGone)
            .and_then(|g| Pair::new(&dev, &g, monitor.clone()))
            .and_then(|p| {
                let prepare = || {
                    if let Some(f) = &freeze {
                        // Tiempo para que el juego suelte el ratón y sepa que ya no está delante.
                        std::thread::sleep(Duration::from_millis(150));
                        match Frozen::new(game, &f.guard, &f.home) {
                            Ok(z) => *FROZEN.lock().unwrap() = Some(z),
                            Err(e) => *note = Some(format!("El juego sigue en marcha: {e}.")),
                        }
                    }
                    uia.select(target)
                };
                p.to_dev_with(pause, airlock, prepare, |t| {
                    reached = t.reached;
                    t.focus();
                })
            })
            .map(|r| r.calm.absorbed),
        None => {
            let t = uia.select(target);
            reached = t.reached;
            switcher::focus_single(&dev, monitor).map(|_| {
                t.focus();
                0
            })
        }
    };
    if result.is_err() {
        thaw();
    }
    let text = result.map(|absorbed| {
        let place = match reached {
            Reached::Pane => "a su panel",
            Reached::Tab => "a su pestaña (panel no encontrado)",
            Reached::Window => "a su ventana",
        };
        let keys = if absorbed > 0 { format!("; {absorbed} teclas absorbidas") } else { String::new() };
        format!("{place}{keys}")
    });
    let view = text.is_ok().then(|| {
        std::thread::sleep(Duration::from_millis(30));
        uia.view(dev.window.hwnd)
    });
    (text, view)
}
