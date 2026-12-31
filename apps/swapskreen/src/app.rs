//! Bucle principal: convierte lo que ocurre en Windows en eventos del motor y ejecuta sus efectos.
use crate::binder::{self, Enter, Enters};
use crate::workers::{self, Job, Look, Seen, Switched};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use swap_config::{Config, Game, Pause};
use swap_core::{AgentId, AgentState, Command, Effect, Engine, Event, KeyKind, Layer, Phase, Place, Signal, Snapshot, Surface};
use swap_ipc::{Incoming, Kind, Server, StateBoard, WireEvent};
use swap_win32::input::KeyCombo;
use swap_win32::monitor::Monitor;
use swap_win32::surface::{self, View};
use swap_win32::switcher::PauseStrategy;
use swap_win32::user_input::{self, Key};
use swap_win32::window::{self, WindowRef};
use swap_win32::{monitor, process};
use windows::Win32::Foundation::*;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

const WM_FRONT: u32 = WM_APP + 1;
const WM_LOCK: u32 = WM_APP + 2;
const TIMER_DEADLINE: usize = 1;
const TIMER_POLL: usize = 2;
const TIMER_SETTLE: usize = 3;
/// Una ventana recién creada tarda en tener título, tamaño y monitor definitivos.
const SETTLE_MS: u32 = 500;
const POLL_MS: u32 = 250;
/// Antigüedad máxima del Enter que se asocia a un prompt o a una sesión recién abierta.
const ENTER_PROMPT: u64 = 2_000;
const ENTER_SESSION: u64 = 10_000;

static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn post(msg: u32, wp: usize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(WINDOW.load(Ordering::Relaxed) as _)), msg, WPARAM(wp), LPARAM(0));
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    const WM_WTSSESSION_CHANGE: u32 = 0x02b1;
    if msg == WM_WTSSESSION_CHANGE && matches!(wp.0, 7 | 8) {
        post(WM_LOCK, (wp.0 == 7) as usize);
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

unsafe extern "system" fn on_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    post(WM_FRONT, 0);
}

unsafe extern "system" fn on_ctrl_c(_: u32) -> BOOL {
    post(WM_CLOSE, 0);
    // Tiempo para que el bucle borre runtime.json antes de que Windows cierre el proceso.
    std::thread::sleep(Duration::from_secs(2));
    true.into()
}

enum Msg {
    Ipc(Incoming),
    Seen(Seen),
    Switched(Switched),
    AgentExited(AgentId, u32),
    GameExited(u32),
}

struct AgentInfo {
    label: String,
    pid: u32,
    ancestors: Vec<u32>,
    surface: Option<String>,
    on_target: bool,
}

struct PendingBind {
    agent: AgentId,
    sent_at: u64,
    within: u64,
    deadline: u64,
}

struct App {
    config: Config,
    monitor: Monitor,
    engine: Engine,
    board: Arc<StateBoard>,
    tx: Sender<Msg>,
    look: Sender<Look>,
    jobs: Sender<Job>,
    airlock: isize,
    epoch: (u64, Instant),
    agents: HashMap<AgentId, AgentInfo>,
    enters: Enters,
    binds: Vec<PendingBind>,
    game: Option<(WindowRef, Game)>,
    front: isize,
    listening: bool,
    polling: bool,
    pointer: (i32, i32),
    last_input: u64,
    last_key: u64,
    last_prompt: u64,
    last_line: String,
}

pub fn run(home: PathBuf, mut config: Config, monitor: Monitor, game: Option<String>) -> Result<(), String> {
    if let Some(text) = game {
        let by_exe = text.to_lowercase().ends_with(".exe");
        let (exe, title_pattern) = if by_exe { (text, String::new()) } else { (String::new(), text) };
        config.games.insert(0, Game { exe, title_pattern, ..Game::default() });
    }
    for g in &config.games {
        KeyCombo::parse(&g.pause_key).map_err(|e| format!("tecla de pausa de {:?}: {e}", g.name))?;
    }
    let hwnd = create_window().map_err(|e| e.to_string())?;
    WINDOW.store(hwnd, Ordering::Relaxed);
    let hotkeys = register_hotkeys(hwnd, &config)?;
    let (tx, rx) = mpsc::channel();
    let sender = |tx: &Sender<Msg>| {
        let tx = tx.clone();
        move |m: Msg| {
            let _ = tx.send(m);
            user_input::wake(hwnd);
        }
    };
    let board = Arc::new(StateBoard::default());
    let (s1, s2, s3) = (sender(&tx), sender(&tx), sender(&tx));
    let server = Server::start(&home, board.clone(), move |i| s1(Msg::Ipc(i))).map_err(|e| e.to_string())?;
    let look = workers::observer(move |s| s2(Msg::Seen(s)));
    let (ready_tx, ready_rx) = mpsc::channel();
    let jobs = workers::switcher(monitor.clone(), ready_tx, move |s| s3(Msg::Switched(s)));
    let airlock = ready_rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "no se pudo crear la esclusa")?;

    let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis() as u64;
    let mut app = App {
        engine: Engine::new(config.automation.clone(), unix),
        config,
        monitor,
        board,
        tx,
        look,
        jobs,
        airlock,
        epoch: (unix, Instant::now()),
        agents: HashMap::new(),
        enters: Enters::default(),
        binds: Vec::new(),
        game: None,
        front: 0,
        listening: false,
        polling: false,
        pointer: (0, 0),
        last_input: 0,
        last_key: 0,
        last_prompt: 0,
        last_line: String::new(),
    };
    unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_front), 0, 0, WINEVENT_OUTOFCONTEXT);
        // Al soltar una ventana arrastrada puede haber cambiado de monitor.
        SetWinEventHook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, None, Some(on_front), 0, 0, WINEVENT_OUTOFCONTEXT);
        SetConsoleCtrlHandler(Some(on_ctrl_c), true).map_err(|e| e.to_string())?;
    }
    if !user_input::watch_session(hwnd) {
        eprintln!("aviso: no se podrá detectar el bloqueo de Windows");
    }
    println!("SwapSkreen en marcha en 127.0.0.1:{}. Ctrl+C para salir.", server.runtime.port);
    for d in app.config.desktop_agents.iter().filter(|d| d.enabled) {
        println!("aviso: {} está activado, pero su detección llega en la Fase 4.", d.name);
    }
    app.find_game();
    if app.game.is_none() {
        println!("Esperando a que se abra el juego.");
    }
    app.refresh_front();
    app.pump(rx, &hotkeys);
    drop(server);
    println!("SwapSkreen cerrado.");
    std::process::exit(0);
}

fn create_window() -> windows::core::Result<isize> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("SwapSkreenMain");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None,
        )?;
        Ok(h.0 as isize)
    }
}

fn register_hotkeys(hwnd: isize, config: &Config) -> Result<Vec<Command>, String> {
    let h = &config.hotkeys;
    let list = [
        (&h.force_game, Command::ForceGame),
        (&h.toggle_automation, Command::ToggleEnabled),
        (&h.next_ready, Command::NextReady),
        (&h.mark_read, Command::MarkRead { agent: None }),
        (&h.postpone_return, Command::Postpone),
    ];
    let mut out = Vec::new();
    for (i, (text, command)) in list.into_iter().enumerate() {
        let combo = KeyCombo::parse(text).map_err(|e| format!("atajo {text:?}: {e}"))?;
        let mut mods = MOD_NOREPEAT;
        for m in &combo.modifiers {
            mods |= match VIRTUAL_KEY(*m) {
                VK_CONTROL => MOD_CONTROL,
                VK_MENU => MOD_ALT,
                _ => MOD_SHIFT,
            };
        }
        unsafe { RegisterHotKey(Some(HWND(hwnd as _)), i as i32, mods, combo.key as u32) }
            .map_err(|_| format!("el atajo {text} ya lo usa otro programa; cámbialo en config.toml"))?;
        out.push(command);
    }
    Ok(out)
}

impl App {
    fn pump(&mut self, rx: Receiver<Msg>, hotkeys: &[Command]) {
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            match msg.message {
                WM_CLOSE => return,
                WM_HOTKEY => {
                    if let Some(c) = hotkeys.get(msg.wParam.0) {
                        self.note_user_input();
                        self.dispatch(Event::Command(c.clone()));
                    }
                }
                WM_INPUT => {
                    if let Some(key) = user_input::read_key(msg.lParam.0) {
                        self.last_key = self.now();
                        let _ = self.look.send(Look::Key { hwnd: self.front, key, at: self.last_key });
                    }
                }
                WM_FRONT => {
                    self.refresh_front();
                    unsafe { SetTimer(Some(HWND(WINDOW.load(Ordering::Relaxed) as _)), TIMER_SETTLE, SETTLE_MS, None) };
                }
                WM_TIMER if msg.wParam.0 == TIMER_SETTLE => {
                    unsafe {
                        let _ = KillTimer(msg.hwnd.into(), TIMER_SETTLE);
                    }
                    self.refresh_front();
                }
                WM_LOCK => self.dispatch(Event::Locked(msg.wParam.0 == 1)),
                WM_TIMER if msg.wParam.0 == TIMER_DEADLINE => {
                    self.settle_binds();
                    self.dispatch(Event::Tick);
                }
                WM_TIMER if msg.wParam.0 == TIMER_POLL => self.poll(),
                _ => {}
            }
            unsafe { DispatchMessageW(&msg) };
            while let Ok(m) = rx.try_recv() {
                self.receive(m);
            }
        }
    }

    fn now(&self) -> u64 {
        self.epoch.0 + self.epoch.1.elapsed().as_millis() as u64
    }

    fn receive(&mut self, m: Msg) {
        match m {
            Msg::Ipc(Incoming::Command(c)) => self.dispatch(Event::Command(c)),
            Msg::Ipc(Incoming::Event(e)) => self.agent_event(e),
            Msg::Seen(s) => self.seen(s),
            Msg::Switched(s) => self.switched(s),
            Msg::AgentExited(id, pid) => {
                if self.agents.get(&id).is_some_and(|a| a.pid == pid) {
                    self.forget(&id);
                }
            }
            Msg::GameExited(pid) => {
                if self.game.as_ref().is_some_and(|(w, _)| w.pid == pid) {
                    self.game = None;
                    println!("El juego se ha cerrado.");
                    self.dispatch(Event::GameAvailable(false));
                }
            }
        }
    }

    // ---- Agentes ----

    fn agent_event(&mut self, e: WireEvent) {
        let id = e.agent();
        if e.kind == Kind::SessionEnded {
            return self.forget(&id);
        }
        if !self.agents.contains_key(&id) {
            let label = format!("{} · {}", e.source, e.cwd_name);
            println!("Nuevo agente: {label}");
            if e.origin.elevated {
                println!("  Se ejecuta como administrador: Windows no dejará volver a su ventana. Usa un perfil sin elevar.");
            }
            let pid = e.origin.agent_pid;
            let info = AgentInfo { label, pid, ancestors: e.origin.ancestor_pids.clone(), surface: None, on_target: true };
            self.agents.insert(id.clone(), info);
            if process::started_at(pid) == Some(e.origin.agent_started_at) {
                let (tx, id) = (self.tx.clone(), id.clone());
                process::on_exit(pid, move || {
                    let _ = tx.send(Msg::AgentExited(id, pid));
                    post(WM_APP, 0);
                });
            }
        }
        let within = match e.kind {
            Kind::PromptSubmitted => Some(ENTER_PROMPT),
            _ if self.agents[&id].surface.is_none() => Some(ENTER_SESSION),
            _ => None,
        };
        if let Some(within) = within {
            let deadline = self.now() + 800;
            self.binds.retain(|b| b.agent != id);
            self.binds.push(PendingBind { agent: id.clone(), sent_at: e.sent_at_ms, within, deadline });
            self.settle_binds();
        }
        if e.kind == Kind::PromptSubmitted {
            self.last_prompt = self.last_prompt.max(e.sent_at_ms);
        }
        self.dispatch(Event::Signal { agent: id, layer: Layer::Hooks, sent_at: e.sent_at_ms, signal: e.signal() });
        self.check_monitors();
    }

    fn forget(&mut self, id: &AgentId) {
        if let Some(a) = self.agents.remove(id) {
            println!("Agente cerrado: {}", a.label);
        }
        self.binds.retain(|b| b.agent != *id);
        self.dispatch(Event::Signal { agent: id.clone(), layer: Layer::Hooks, sent_at: u64::MAX, signal: Signal::SessionEnded });
    }

    /// Intenta localizar a los agentes pendientes; al agotar el plazo recurre a su árbol de procesos.
    fn settle_binds(&mut self) {
        if self.binds.is_empty() {
            return;
        }
        let windows = window::list();
        let owners: Vec<(u32, bool)> =
            windows.iter().map(|w| (w.window.pid, w.exe.eq_ignore_ascii_case("explorer.exe"))).collect();
        let now = self.now();
        for b in std::mem::take(&mut self.binds) {
            let Some(info) = self.agents.get(&b.agent) else { continue };
            let host = binder::host(&info.ancestors, &owners);
            if let Some(e) = self.enters.find(b.sent_at, b.within, host) {
                let surface = e.surface.clone();
                self.bind(b.agent, surface);
            } else if now < b.deadline {
                self.binds.push(b);
            } else if info.surface.is_none() {
                let mut mine = windows.iter().filter(|w| Some(w.window.pid) == host && !w.companion);
                if let (Some(only), None) = (mine.next(), mine.next()) {
                    self.bind(b.agent, surface::of_window(only.window.hwnd));
                } else {
                    println!("No sé en qué ventana está {}; lo sabré con su próximo prompt.", info.label);
                }
            }
        }
    }

    fn bind(&mut self, id: AgentId, surface: String) {
        // En un panel solo cabe un agente: el anterior ya no está.
        let old: Vec<AgentId> = self
            .agents
            .iter()
            .filter(|(other, a)| **other != id && surface.contains('/') && a.surface.as_ref() == Some(&surface))
            .map(|(other, _)| other.clone())
            .collect();
        old.iter().for_each(|o| self.forget(o));
        if let Some(a) = self.agents.get_mut(&id) {
            a.surface = Some(surface.clone());
            self.dispatch(Event::Bound { agent: id, surface: Surface(surface) });
            self.check_monitors();
            // La ventana de delante puede haber pasado a ser de desarrollo.
            self.refresh_front();
        }
    }

    /// Un agente en el otro monitor se muestra, pero no provoca ningún cambio.
    fn check_monitors(&mut self) {
        let target = self.monitor.handle;
        let mut changed = Vec::new();
        for (id, a) in &mut self.agents {
            let Some(hwnd) = a.surface.as_deref().and_then(surface::hwnd_of) else { continue };
            let here = monitor::of_window(hwnd) == target;
            if here != a.on_target {
                a.on_target = here;
                changed.push((id.clone(), here));
            }
        }
        for (agent, yes) in changed {
            self.dispatch(Event::OnTarget { agent, yes });
        }
    }

    // ---- Ventanas ----

    fn is_dev(&self, hwnd: isize) -> bool {
        // Las ventanitas flotantes no son un sitio de trabajo: ni se vuelve a ellas ni cuentan como dev.
        if monitor::of_window(hwnd) != self.monitor.handle || window::is_companion(hwnd) {
            return false;
        }
        let hosts_agent = |a: &AgentInfo| a.surface.as_deref().and_then(surface::hwnd_of) == Some(hwnd);
        self.agents.values().any(hosts_agent)
            // Por su proceso: una ventana recién creada todavía no tiene título.
            || window::exe(hwnd)
                .is_some_and(|exe| self.config.general.dev_apps.iter().any(|d| d.eq_ignore_ascii_case(&exe)))
    }

    fn switching(&self) -> bool {
        matches!(self.engine.snapshot().phase, Phase::ToGame | Phase::ToDev { .. })
    }

    fn refresh_front(&mut self) {
        let front = window::foreground();
        // Sin ventana activa o en mitad de un cambio nuestro: aún no significa nada.
        if front == 0 || front == self.airlock || self.switching() {
            return;
        }
        self.front = front;
        self.find_game();
        self.check_monitors();
        if self.game.as_ref().is_some_and(|(g, _)| g.hwnd == front) {
            self.context(Place::Game, None);
        } else if self.is_dev(front) {
            let _ = self.look.send(Look::Front { hwnd: front });
        } else {
            self.context(Place::Away, None);
        }
    }

    fn context(&mut self, place: Place, view: Option<&View>) {
        let focused = view.and_then(View::focused).map(Surface);
        let visible = view.map(View::visible).unwrap_or_default().into_iter().map(Surface).collect();
        self.dispatch(Event::Context { place, focused, visible });
    }

    fn seen(&mut self, s: Seen) {
        // Llegó tarde: el usuario ya está en otra ventana.
        if s.view.hwnd != self.front || self.switching() {
            return;
        }
        self.context(Place::Dev, Some(&s.view));
        if let Some((key, at)) = s.key {
            if key == Key::Enter
                && let (Some(surface), Some(w)) = (s.view.focused(), WindowRef::from_hwnd(s.view.hwnd))
            {
                self.enters.push(Enter { at, surface, owner: w.pid });
                self.settle_binds();
            }
            self.note_user_input();
            // El hook puede adelantar al Enter que lo provocó; esa tecla ya no cuenta como escribir.
            if at <= self.last_prompt {
                return;
            }
            self.dispatch(Event::Key(match key {
                Key::Enter => KeyKind::Enter,
                Key::Answer => KeyKind::Answer,
                Key::Other => KeyKind::Other,
            }));
        }
        if let Some((x, y, under)) = s.pointer {
            let over = if under == s.view.hwnd {
                s.view.at(x, y)
            } else {
                self.is_dev(under).then(|| surface::of_window(under))
            };
            self.dispatch(Event::Pointer { over: over.map(Surface) });
        }
    }

    fn find_game(&mut self) {
        if self.game.as_ref().is_some_and(|(w, _)| w.is_valid()) || self.config.games.is_empty() {
            return;
        }
        let had = self.game.take().is_some();
        let found = window::list()
            .into_iter()
            .find_map(|w| self.config.games.iter().find(|g| g.matches(&w.exe, &w.title)).map(|g| (w, g.clone())));
        if let Some((w, g)) = found {
            println!("Juego: {} ({})", w.title, w.exe);
            if w.elevated != Some(false) && process::is_elevated(std::process::id()) != Some(true) {
                println!("  Se ejecuta como administrador: Windows no dejará enviarle teclas.");
            }
            let (tx, pid) = (self.tx.clone(), w.window.pid);
            process::on_exit(pid, move || {
                let _ = tx.send(Msg::GameExited(pid));
                post(WM_APP, 0);
            });
            self.game = Some((w.window, g));
            self.dispatch(Event::GameAvailable(true));
        } else if had {
            self.dispatch(Event::GameAvailable(false));
        }
    }

    // ---- Actividad ----

    fn note_user_input(&mut self) {
        let at = self.now().saturating_sub(user_input::idle_ms());
        self.last_input = at;
        self.dispatch(Event::UserInput { at });
    }

    fn poll(&mut self) {
        let at = self.now().saturating_sub(user_input::idle_ms());
        if at <= self.last_input + 30 {
            return;
        }
        self.note_user_input();
        let (x, y, under) = user_input::pointer();
        let moved = (x, y) != self.pointer;
        self.pointer = (x, y);
        // Hubo entrada y no fue el teclado: clic o rueda.
        if moved || at > self.last_key + 60 {
            let _ = self.look.send(Look::Pointer { hwnd: self.front, x, y, under });
        }
    }

    // ---- Motor ----

    fn dispatch(&mut self, event: Event) {
        let now = self.now();
        for effect in self.engine.handle(now, event) {
            self.execute(effect);
        }
        let snap = self.engine.snapshot();
        let hwnd = WINDOW.load(Ordering::Relaxed);
        let dev = snap.place == Place::Dev && !snap.locked;
        if dev != self.listening {
            self.listening = dev;
            user_input::listen(hwnd, dev);
        }
        let poll = dev && snap.agents.iter().any(|a| a.state != AgentState::Idle);
        if poll != self.polling {
            self.polling = poll;
            unsafe {
                if poll {
                    SetTimer(Some(HWND(hwnd as _)), TIMER_POLL, POLL_MS, None);
                } else {
                    let _ = KillTimer(Some(HWND(hwnd as _)), TIMER_POLL);
                }
            }
        }
        let next = self.binds.iter().map(|b| b.deadline).chain(self.engine.next_deadline()).min();
        unsafe {
            match next {
                Some(t) => {
                    let wait = t.saturating_sub(self.now()).clamp(1, 60_000) as u32;
                    SetTimer(Some(HWND(hwnd as _)), TIMER_DEADLINE, wait, None);
                }
                None => {
                    let _ = KillTimer(Some(HWND(hwnd as _)), TIMER_DEADLINE);
                }
            }
        }
        self.publish(&snap);
    }

    fn execute(&mut self, effect: Effect) {
        let beep = |on: bool| unsafe {
            if on {
                let _ = MessageBeep(MB_ICONASTERISK);
            }
        };
        let game = self.game.as_ref().map(|(w, _)| *w);
        match effect {
            Effect::ToGame => {
                if let Some(game) = game {
                    let _ = self.jobs.send(Job::ToGame { game });
                }
            }
            Effect::ToDev { agent, from_game, pause } => {
                let surface = self.agents.get(&agent).and_then(|a| a.surface.clone()).unwrap_or_default();
                let profile = self.game.as_ref().map(|(_, g)| g).filter(|_| pause);
                let pause = match profile {
                    Some(g) if g.pause == Pause::Key => PauseStrategy::Key {
                        combo: KeyCombo::parse(&g.pause_key).expect("validada al arrancar"),
                        hold: Duration::from_millis(50),
                        delay: Duration::from_millis(g.pause_delay_ms),
                    },
                    Some(g) if g.pause == Pause::Native => PauseStrategy::Native,
                    _ => PauseStrategy::None,
                };
                let _ = self.jobs.send(Job::ToDev { surface, game: game.filter(|_| from_game), pause });
            }
            Effect::Prewarn { agent } => {
                println!("{} te espera. Vuelvo enseguida ({} para posponer).", self.label(&agent), self.config.hotkeys.postpone_return);
                beep(self.config.general.sound);
            }
            Effect::PrewarnCancelled => println!("Regreso cancelado."),
        }
    }

    fn switched(&mut self, s: Switched) {
        let to_game = self.engine.snapshot().phase == Phase::ToGame;
        let ok = s.result.is_ok();
        match &s.result {
            Ok(t) => println!("Cambio {t}."),
            Err(e) => println!("No se pudo cambiar: {e}."),
        }
        // El motor debe saber dónde está el usuario antes de dar el cambio por terminado.
        if ok && to_game {
            self.front = self.game.as_ref().map_or(0, |(g, _)| g.hwnd);
            self.context(Place::Game, None);
        } else if let Some(v) = &s.view {
            self.front = v.hwnd;
            self.context(Place::Dev, Some(v));
        }
        self.dispatch(Event::SwitchDone { ok });
        self.refresh_front();
    }

    fn label(&self, id: &AgentId) -> String {
        self.agents.get(id).map_or_else(|| id.0.clone(), |a| a.label.clone())
    }

    /// Programa en cuya ventana vive: `WindowsTerminal.exe`, `claude.exe`…
    fn host_app(&self, id: &AgentId) -> Option<String> {
        window::exe(surface::hwnd_of(self.agents.get(id)?.surface.as_deref()?)?)
    }

    fn publish(&mut self, snap: &Snapshot) {
        let mut v = serde_json::to_value(snap).expect("serializable");
        if let Some(list) = v["agents"].as_array_mut() {
            for (json, a) in list.iter_mut().zip(&snap.agents) {
                json["label"] = self.label(&a.id).into();
                json["app"] = self.host_app(&a.id).into();
            }
        }
        self.board.publish(v.to_string());
        let line = self.describe(snap);
        if line != self.last_line {
            println!("  {line}");
            self.last_line = line;
        }
    }

    fn describe(&self, s: &Snapshot) -> String {
        let mut parts = Vec::new();
        if !s.enabled {
            parts.push("automatización en pausa".to_owned());
        }
        match &s.phase {
            Phase::Grace { .. } => parts.push("cuenta atrás hacia el juego".into()),
            Phase::Prewarn { .. } => parts.push("aviso de regreso".into()),
            _ => {}
        }
        for a in &s.agents {
            let state = match a.state {
                AgentState::Idle => "en reposo",
                AgentState::Busy if a.stale => "ocupado, sin señal",
                AgentState::Busy => "ocupado",
                AgentState::BusyProvisional => "ocupado (sin confirmar)",
                AgentState::WaitingApproval => "PIDE PERMISO",
                AgentState::DoneUnread if a.failed => "ERROR, sin leer",
                AgentState::DoneUnread => "LISTO, sin leer",
            };
            let located = match (a.located, a.on_target) {
                (false, _) => " (sin localizar)",
                (_, false) => " (en otro monitor)",
                _ => "",
            };
            parts.push(format!("{}: {state}{located}", self.label(&a.id)));
        }
        if parts.is_empty() { "sin agentes".into() } else { parts.join(" | ") }
    }
}
