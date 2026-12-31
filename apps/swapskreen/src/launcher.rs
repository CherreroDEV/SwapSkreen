//! Abrir un juego desde SwapSkreen y enlazar su ventana cuando aparezca.
use crate::app::{App, Msg};
use crate::log::log;
use std::path::Path;
use swap_config::Game;
use swap_core::Event;
use swap_hud::Recent;
use swap_win32::launch::{self, Watch};
use swap_win32::{process, window};

/// Un juego que se actualiza o carga despacio puede tardar mucho en mostrar su ventana.
const PATIENCE_MS: u64 = 5 * 60_000;

pub struct Launch {
    path: String,
    pub name: String,
    watch: Watch,
    deadline: u64,
    /// Ya se enlazó una ventana. Si se cierra pronto era un lanzador, y se sigue buscando.
    pub linked: bool,
}

impl App {
    pub fn open_launcher(&self) {
        let recent = self
            .config
            .launchable()
            .into_iter()
            .map(|g| Recent { name: g.name.clone(), path: g.launch_path.clone() })
            .collect();
        self.ui.open_picker(recent, self.monitor.work);
    }

    pub fn launch(&mut self, path: String) {
        let mut target = match launch::inspect(Path::new(&path)) {
            Ok(t) => t,
            Err(e) => return self.notify(format!("No se puede abrir: {e}.")),
        };
        let profile = self.config.games.iter().find(|g| g.launch_path.eq_ignore_ascii_case(&path));
        if let Some(g) = profile {
            target.exe = Some(g.exe.clone()).filter(|e| !e.is_empty());
        }
        let name = profile.map(|g| g.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| target.name.clone());
        let windows = window::list();
        let open = profile.and_then(|g| windows.iter().find(|w| g.matches(&w.exe, &w.title))).cloned();
        self.drop_game();
        if let Some(w) = open {
            log!("{name} ya estaba abierto.");
            return self.link(&path, &name, w);
        }
        log!("Abriendo {name}.");
        self.notice = None;
        let deadline = self.now() + PATIENCE_MS;
        self.launch = Some(Launch { watch: Watch::new(target, &windows), path: path.clone(), name, deadline, linked: false });
        self.watch_launch(true);
        let send = self.sender();
        std::thread::spawn(move || {
            if let Err(e) = launch::open(Path::new(&path)) {
                send(Msg::LaunchFailed(path, e));
            }
        });
        self.dispatch(Event::Tick);
    }

    pub fn launch_failed(&mut self, path: &str, error: String) {
        if self.launch.as_ref().is_some_and(|l| l.path == path && !l.linked) {
            self.launch = None;
            self.notify(error);
        }
    }

    pub fn poll_launch(&mut self) {
        let now = self.now();
        let Some(l) = self.launch.as_mut().filter(|_| self.game.is_none()) else { return self.watch_launch(false) };
        if now >= l.deadline {
            let (name, linked) = (l.name.clone(), l.linked);
            self.launch = None;
            self.watch_launch(false);
            if !linked {
                self.notify(format!("No he visto aparecer {name}. Si está abierto, vuelve a elegirlo."));
            }
            return;
        }
        let windows = window::list();
        let found = l.watch.poll(now, &windows, self.monitor.handle, &self.config.general.dev_apps, |w| {
            process::path(w.window.pid)
        });
        if let Some(f) = found {
            let w = windows[f.index].clone();
            l.linked = true;
            let (path, name) = (l.path.clone(), l.name.clone());
            if !f.sure {
                self.notice = Some(format!("Supongo que el juego es {}. Si no, elige otro.", w.exe));
            }
            self.link(&path, &name, w);
        }
    }

    fn link(&mut self, path: &str, name: &str, w: window::WindowInfo) {
        let now = self.now() / 1_000;
        let exe = w.exe.clone();
        self.save(|c| c.link_game(path, &exe, name, now));
        let profile = self.config.games.iter().find(|g| g.launch_path.eq_ignore_ascii_case(path)).cloned();
        self.adopt(w, profile.unwrap_or_else(|| Game { name: name.into(), exe, ..Game::default() }));
    }
}
