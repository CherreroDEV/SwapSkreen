//! Bucle principal: convierte lo que ocurre en Windows en eventos del motor y ejecuta sus efectos.
use crate::launcher::Launch;
use crate::live::{check_keys, hotkey_command, register_hotkeys};
use crate::log::log;
use crate::view::{self, Moment};
use crate::binder::{self, Enter, Enters};
use crate::workers::{self, Job, Look, Seen, Switched};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use swap_config::{Config, Game, Pause};
use swap_core::{AgentId, AgentState, Command, Effect, Engine, Event, KeyKind, Layer, Mode, PauseLedger, Phase, Place, Signal, Snapshot, Surface};
use swap_hud::{Action, AgentRow, GameView, HudState, Placement, PhaseView, Ui, UiEvent};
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
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

const WM_FRONT: u32 = WM_APP + 1;
const WM_LOCK: u32 = WM_APP + 2;
const WM_MONITORS: u32 = WM_APP + 3;
const WM_SLEEP: u32 = WM_APP + 4;
const TIMER_DEADLINE: usize = 1;
const TIMER_POLL: usize = 2;
const TIMER_SETTLE: usize = 3;
const TIMER_LAUNCH: usize = 4;
const LAUNCH_MS: u32 = 500;
const TIMER_OBSERVER: usize = 5;
const TIMER_FROZEN: usize = 6;
const FROZEN_MS: u32 = 200;
/// UI Automation tiene límites de 500 ms por consulta; pasado esto, el hilo está colgado.
const OBSERVER_MS: u32 = 2_000;
const MAX_RESTARTS: u32 = 3;
/// Una ventana recién creada tarda en tener título, tamaño y monitor definitivos.
const SETTLE_MS: u32 = 500;
const POLL_MS: u32 = 250;
/// Antigüedad máxima del Enter que se asocia a un prompt o a una sesión recién abierta.
/// Una aplicación de escritorio pone título a una conversación nueva unos segundos después.
const TITLE_MS: u64 = 20_000;
const ENTER_PROMPT: u64 = 2_000;
const ENTER_SESSION: u64 = 10_000;

pub static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn post(msg: u32, wp: usize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(WINDOW.load(Ordering::Relaxed) as _)), msg, WPARAM(wp), LPARAM(0));
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    const WM_WTSSESSION_CHANGE: u32 = 0x02b1;
    // Bloqueo (7) y desbloqueo (8) de la sesión.
    if msg == WM_WTSSESSION_CHANGE && matches!(wp.0, 7 | 8) {
        post(WM_LOCK, (wp.0 == 7) as usize);
    }
    // Suspensión (4) y vuelta (18) del equipo.
    if msg == WM_POWERBROADCAST && matches!(wp.0, 4 | 18) {
        post(WM_SLEEP, (wp.0 == 4) as usize);
    }
    if msg == WM_DISPLAYCHANGE || msg == WM_SETTINGCHANGE {
        post(WM_MONITORS, 0);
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

/// Provoca una vez el fallo indicado en `SWAPSKREEN_FAULT`. Solo en compilaciones de prueba.
#[cfg(debug_assertions)]
pub fn fault(name: &str, f: impl FnOnce()) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if std::env::var("SWAPSKREEN_FAULT").is_ok_and(|v| v == name) && !DONE.swap(true, Ordering::SeqCst) {
        f();
    }
}

#[allow(clippy::large_enum_variant)] // Vive lo que tarda en procesarse.
pub enum Msg {
    Ipc(Incoming),
    Seen(Seen),
    Switched(Switched),
    /// PID e inicio del proceso que ha terminado.
    AgentExited(u32, u64),
    GameExited(u32),
    Ui(UiEvent),
    LaunchFailed(String, String),
    Desktop(crate::desktop::Update),
    /// Respuesta a la petición de permisos de administrador.
    Elevated(Result<(), String>),
}

struct AgentInfo {
    source: String,
    project: String,
    label: String,
    /// Resumen del prompt y título de su ventana. Nunca se registran ni se publican.
    prompt: Option<String>,
    window: Option<String>,
    tasks: crate::tasks::Tally,
    pid: u32,
    ancestors: Vec<u32>,
    surface: Option<String>,
    on_target: bool,
    elevated: bool,
}

struct PendingBind {
    agent: AgentId,
    sent_at: u64,
    within: u64,
    deadline: u64,
}

pub struct App {
    pub home: PathBuf,
    pub config: Config,
    pub monitor: Monitor,
    pub monitors: Vec<Monitor>,
    pub engine: Engine,
    board: Arc<StateBoard>,
    pub server: Server,
    tx: Sender<Msg>,
    look: Sender<Look>,
    jobs: Sender<(Job, Monitor)>,
    airlock: isize,
    epoch: (u64, Instant),
    agents: HashMap<AgentId, AgentInfo>,
    enters: Enters,
    binds: Vec<PendingBind>,
    /// En la última consulta, Windows esperaba al juego congelado.
    frozen_waits: bool,
    /// Procesos de agentes con un hilo esperando a que terminen.
    watched_pids: Vec<(u32, u64)>,
    locked: bool,
    asleep: bool,
    /// Reinicios seguidos del observador sin respuesta.
    restarts: u32,
    pub game: Option<(WindowRef, Game)>,
    game_blocked: bool,
    pub game_on_target: bool,
    pub launch: Option<Launch>,
    pub ui: Ui,
    pub notice: Option<String>,
    ledger: PauseLedger,
    in_game: bool,
    /// Regreso en curso: partida que se deja y si queda en pausa.
    leaving: Option<((u32, u64), bool)>,
    /// Interruptor rápido: solo para esta sesión.
    resume: Option<bool>,
    admin: bool,
    pub game_arg: Option<String>,
    /// Monitor objetivo elegido durante un cambio en curso.
    pub next_monitor: Option<Monitor>,
    /// Observador de aplicaciones de chat, si hay alguna activada.
    desktop: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Respaldo para otras ventanas, si hay alguna activada.
    generic: Option<Sender<crate::generic::Note>>,
    /// Ventanas que muestran ahora su chat, y no otra sección.
    chats: Vec<isize>,
    /// Último suceso recibido de cada tipo de agente.
    sources: HashMap<String, u64>,
    front: isize,
    listening: bool,
    polling: bool,
    pointer: (i32, i32),
    last_input: u64,
    last_key: u64,
    last_prompt: u64,
    /// Último prompt escrito por el usuario.
    titled_at: u64,
    last_line: String,
}

pub struct Start {
    pub home: PathBuf,
    pub config: Config,
    pub monitor: Monitor,
    pub game: Option<String>,
    /// Ofrecer un juego si no hay ninguno abierto.
    pub offer_game: bool,
}

pub fn run(start: Start) -> Result<(), String> {
    let Start { home, mut config, monitor, game, offer_game } = start;
    let game_arg = game.clone();
    if let Some(text) = game {
        let by_exe = text.to_lowercase().ends_with(".exe");
        let (exe, title_pattern) = if by_exe { (text, String::new()) } else { (String::new(), text) };
        config.games.insert(0, Game { exe, title_pattern, ..Game::default() });
    }
    check_keys(&config).map_err(|(field, e)| format!("{field}: {e}"))?;
    if swap_win32::suspend::recover(&home) {
        log!("SwapSkreen se cerró de golpe con un juego congelado; me aseguro de que siga en marcha.");
    }
    let hwnd = create_window().map_err(|e| e.to_string())?;
    WINDOW.store(hwnd, Ordering::Relaxed);
    let taken = register_hotkeys(hwnd, &config.hotkeys);
    let taken = (!taken.is_empty()).then(|| {
        let list: Vec<&str> = taken.iter().map(|(_, text)| text.as_str()).collect();
        log!("Atajos que ya usa otro programa: {}", list.join(", "));
        format!("Atajo ocupado por otro programa: {}.", list.join(", "))
    });
    let (tx, rx) = mpsc::channel();
    let board = Arc::new(StateBoard::default());
    let (s1, s2, s3, s4) = (sender(&tx), sender(&tx), sender(&tx), sender(&tx));
    let mut server = Server::start(&home, board.clone(), move |i| s1(Msg::Ipc(i))).map_err(|e| e.to_string())?;
    server.set_titles(config.hud.task_titles).map_err(|e| e.to_string())?;
    let look = workers::observer(move |s| s2(Msg::Seen(s)));
    let (ready_tx, ready_rx) = mpsc::channel();
    let jobs = workers::switcher(ready_tx, move |s| s3(Msg::Switched(s)));
    let airlock = ready_rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "no se pudo crear la esclusa")?;

    let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis() as u64;
    let epoch = (unix, Instant::now());
    let ui = Ui::start(epoch, move |e| s4(Msg::Ui(e))).map_err(|e| format!("no se pudo crear el HUD: {e}"))?;
    let mut app = App {
        home,
        monitors: monitor::enumerate().unwrap_or_default(),
        engine: Engine::new(config.automation.clone(), unix),
        config,
        monitor,
        board,
        server,
        tx,
        look,
        jobs,
        airlock,
        epoch,
        agents: HashMap::new(),
        enters: Enters::default(),
        binds: Vec::new(),
        frozen_waits: false,
        watched_pids: Vec::new(),
        locked: false,
        asleep: false,
        restarts: 0,
        game: None,
        game_blocked: false,
        game_on_target: true,
        launch: None,
        ui,
        notice: taken,
        ledger: PauseLedger::default(),
        in_game: false,
        leaving: None,
        resume: None,
        admin: process::is_elevated(std::process::id()) == Some(true),
        game_arg,
        next_monitor: None,
        desktop: None,
        generic: None,
        chats: Vec::new(),
        sources: HashMap::new(),
        front: 0,
        listening: false,
        polling: false,
        pointer: (0, 0),
        last_input: 0,
        last_key: 0,
        last_prompt: 0,
        titled_at: 0,
        last_line: String::new(),
    };
    unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_front), 0, 0, WINEVENT_OUTOFCONTEXT);
        // Al soltar una ventana arrastrada puede haber cambiado de monitor.
        SetWinEventHook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, None, Some(on_front), 0, 0, WINEVENT_OUTOFCONTEXT);
        SetConsoleCtrlHandler(Some(on_ctrl_c), true).map_err(|e| e.to_string())?;
    }
    if !user_input::watch_session(hwnd) {
        log!("aviso: no se podrá detectar el bloqueo de Windows");
    }
    log!("SwapSkreen en marcha en 127.0.0.1:{}. Ctrl+C para salir.", app.server.runtime.port);
    app.watch_desktop();
    app.find_game();
    if app.game.is_none() {
        log!("Esperando a que se abra el juego.");
        if offer_game && app.config.general.launcher_on_start {
            app.open_launcher();
        }
    }
    app.refresh_front();
    app.dispatch(Event::Tick);
    app.pump(rx);
    if workers::thaw() {
        log!("Juego reanudado al cerrar.");
    }
    // Retira el HUD, el icono de la bandeja y runtime.json.
    drop(app);
    log!("SwapSkreen cerrado.");
    std::process::exit(0);
}

fn sender(tx: &Sender<Msg>) -> impl Fn(Msg) + Send + Sync + use<> {
    let tx = tx.clone();
    move |m: Msg| {
        let _ = tx.send(m);
        post(WM_APP, 0);
    }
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

impl App {
    fn pump(&mut self, rx: Receiver<Msg>) {
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            match msg.message {
                WM_CLOSE => return,
                WM_HOTKEY => {
                    if let Some(c) = hotkey_command(msg.wParam.0) {
                        self.note_user_input();
                        self.dispatch(Event::Command(c));
                    }
                }
                WM_INPUT => {
                    if let Some(key) = user_input::read_key(msg.lParam.0) {
                        self.last_key = self.now();
                        if let Some(g) = &self.generic {
                            let _ = g.send(crate::generic::Note::Key { hwnd: self.front, key, ctrl: user_input::ctrl_down() });
                        }
                        let _ = self.look.send(Look::Key { hwnd: self.front, key, at: self.last_key });
                    }
                }
                #[cfg(debug_assertions)]
                WM_FRONT if std::env::var("SWAPSKREEN_FAULT").is_ok_and(|v| v == "avisos") => {}
                WM_FRONT => {
                    self.refresh_front();
                    // Entre dos ventanas puede no haber ninguna activa: se vuelve a mirar enseguida.
                    let soon = if window::foreground() == 0 { 50 } else { SETTLE_MS };
                    unsafe { SetTimer(Some(HWND(WINDOW.load(Ordering::Relaxed) as _)), TIMER_SETTLE, soon, None) };
                }
                WM_TIMER if msg.wParam.0 == TIMER_SETTLE => {
                    unsafe {
                        let _ = KillTimer(msg.hwnd.into(), TIMER_SETTLE);
                    }
                    self.refresh_front();
                }
                WM_LOCK => {
                    self.locked = msg.wParam.0 == 1;
                    self.hold();
                }
                WM_SLEEP => {
                    self.asleep = msg.wParam.0 == 1;
                    self.hold();
                }
                WM_TIMER if msg.wParam.0 == TIMER_DEADLINE => {
                    self.settle_binds();
                    self.dispatch(Event::Tick);
                }
                WM_TIMER if msg.wParam.0 == TIMER_POLL => self.poll(),
                WM_TIMER if msg.wParam.0 == TIMER_LAUNCH => self.poll_launch(),
                WM_TIMER if msg.wParam.0 == TIMER_FROZEN => self.watch_frozen(),
                WM_TIMER if msg.wParam.0 == TIMER_OBSERVER => self.observer_stuck(),
                WM_MONITORS => self.monitors_changed(),
                _ => {}
            }
            unsafe { DispatchMessageW(&msg) };
            while let Ok(m) = rx.try_recv() {
                self.receive(m);
            }
        }
    }

    pub fn sender(&self) -> impl Fn(Msg) + Send + Sync + use<> {
        sender(&self.tx)
    }

    /// Con la sesión bloqueada o el equipo dormido no se mueve nada. Al volver tampoco, hasta que
    /// algo cambie: los plazos vencidos mientras tanto ya no significan nada.
    fn hold(&mut self) {
        let still = self.locked || self.asleep;
        log!("{}", if still { "Sesión bloqueada o equipo en suspensión." } else { "De vuelta." });
        self.dispatch(Event::Locked(still));
        if !still {
            self.monitors_changed();
        }
    }

    pub fn now(&self) -> u64 {
        self.epoch.0 + self.epoch.1.elapsed().as_millis() as u64
    }

    fn receive(&mut self, m: Msg) {
        match m {
            Msg::Ipc(Incoming::Command(c)) => self.dispatch(Event::Command(c)),
            Msg::Ipc(Incoming::Event(e)) => self.agent_event(e),
            Msg::Ipc(Incoming::OpenLauncher) => self.open_launcher(),
            // Solo lo que ya está en un perfil: la red local no elige qué se ejecuta.
            Msg::Ipc(Incoming::Launch(path)) => {
                if self.config.games.iter().any(|g| !path.is_empty() && g.launch_path == path) {
                    self.launch(path);
                }
            }
            Msg::Ipc(Incoming::GetConfig { reply }) => {
                let (status, json) = self.get_config();
                reply.send(status, json);
            }
            Msg::Ipc(Incoming::PutConfig { body, reply }) => {
                let (status, json) = self.put_config(&body);
                reply.send(status, json);
            }
            Msg::Ui(UiEvent::Action(a)) => self.act(a),
            Msg::Ui(UiEvent::Moved { monitor, x, y }) => self.save(|c| {
                c.hud.monitor = monitor.clone();
                (c.hud.x, c.hud.y) = (x, y);
            }),
            Msg::Desktop(u) => self.desktop_update(u),
            Msg::LaunchFailed(path, e) => self.launch_failed(&path, e),
            Msg::Elevated(Ok(())) => post(WM_CLOSE, 0),
            Msg::Elevated(Err(e)) => self.notify(format!("Sigo sin permisos de administrador: {e}")),
            Msg::Seen(s) => self.seen(s),
            Msg::Switched(s) => self.switched(s),
            Msg::AgentExited(pid, started) => {
                self.watched_pids.retain(|w| *w != (pid, started));
                let gone: Vec<AgentId> = self.agents.iter().filter(|(_, a)| a.pid == pid).map(|(id, _)| id.clone()).collect();
                gone.iter().for_each(|id| self.forget(id));
            }
            Msg::GameExited(pid) => {
                if self.game.as_ref().is_some_and(|(w, _)| w.pid == pid) {
                    log!("El juego se ha cerrado.");
                    self.drop_game();
                    self.watch_launch(self.launch.is_some());
                }
            }
        }
    }

    // ---- HUD y bandeja ----

    fn act(&mut self, a: Action) {
        use Command as C;
        let command = match a {
            Action::ToggleEnabled => C::ToggleEnabled,
            Action::CycleMode => {
                let next = match self.engine.settings().mode {
                    Mode::Adaptive => Mode::All,
                    Mode::All => Mode::Immediate,
                    Mode::Immediate => Mode::Adaptive,
                };
                return self.act(Action::SetMode(next));
            }
            Action::SetMode(mode) => {
                self.save(|c| c.automation.mode = mode);
                C::SetMode { mode }
            }
            Action::CancelGrace => C::CancelGrace,
            Action::JumpNow => C::ForceGame,
            Action::MarkRead => C::MarkRead { agent: None },
            Action::GoTo(agent) => C::ReturnToAgent { agent: Some(agent), pause: true },
            Action::Postpone => C::Postpone,
            Action::ReturnNoPause => C::ReturnToAgent { agent: None, pause: false },
            Action::ToggleCollapsed => return self.save(|c| c.hud.collapsed = !c.hud.collapsed),
            Action::ToggleResume => {
                self.resume = Some(!self.resumes());
                return self.dispatch(Event::Tick);
            }
            Action::DismissNotice => {
                self.notice = None;
                return self.dispatch(Event::Tick);
            }
            Action::OpenSettings => return self.open_settings(),
            Action::ThawGame => {
                workers::thaw();
                self.ledger.forget();
                return self.dispatch(Event::Tick);
            }
            Action::OpenLauncher => return self.open_launcher(),
            Action::Launch(path) => return self.launch(path),
            Action::RestartAsAdmin => return self.restart_as_admin(),
            Action::Quit => return post(WM_CLOSE, 0),
            // Los resuelve el propio selector.
            Action::Browse | Action::CloseLauncher => return,
        };
        self.dispatch(Event::Command(command));
    }

    pub fn notify(&mut self, text: String) {
        log!("{text}");
        self.notice = Some(text);
        self.dispatch(Event::Tick);
    }

    /// Cambia la configuración sobre lo que haya en disco: respeta lo editado a mano entretanto
    /// y nunca guarda el juego temporal de `--game`.
    pub fn save(&mut self, change: impl Fn(&mut Config)) {
        change(&mut self.config);
        let saved = Config::load(&self.home).and_then(|mut c| {
            change(&mut c);
            c.save(&self.home).map_err(|e| e.to_string())
        });
        match saved {
            Ok(()) => self.dispatch(Event::Tick),
            Err(e) => self.notify(format!("No se han guardado los ajustes: {e}")),
        }
    }

    fn restart_as_admin(&self) {
        let send = self.sender();
        let mut args = format!("--replace {}", std::process::id());
        if let Some(g) = &self.game_arg {
            args += &format!(" --game \"{}\"", g.replace('"', ""));
        }
        std::thread::spawn(move || {
            let result = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| swap_win32::launch::open_as_admin(&exe.with_file_name("swapskreenw.exe"), &args));
            send(Msg::Elevated(result));
        });
    }

    fn monitors_changed(&mut self) {
        self.monitors = monitor::enumerate().unwrap_or_default();
        if let Some(m) = self.monitors.iter().find(|m| m.device_id == self.monitor.device_id) {
            self.monitor = m.clone();
        }
        self.refresh_front();
        self.dispatch(Event::Tick);
    }

    /// Si debe quitarse la pausa al entrar en el juego actual.
    fn resumes(&self) -> bool {
        self.resume.unwrap_or_else(|| self.game.as_ref().is_some_and(|(_, g)| g.resume_on_enter))
    }

    fn show_hud(&mut self, s: &Snapshot) {
        let settings = self.engine.settings();
        let phase = match &s.phase {
            Phase::Grace { until } => PhaseView::Grace {
                until: *until,
                total: if s.mode == Mode::Adaptive { settings.grace_ms } else { settings.settle_ms },
            },
            Phase::Prewarn { agent, until } => PhaseView::Prewarn {
                who: self.title(agent).unwrap_or_else(|| self.label(agent)),
                asks: s.agents.iter().any(|a| a.id == *agent && a.state == AgentState::WaitingApproval),
                until: *until,
                total: self.engine.prewarn(),
                keys: [self.config.hotkeys.postpone_return.clone(), self.config.hotkeys.return_no_pause.clone()],
            },
            _ => PhaseView::None,
        };
        let moment = match (&phase, s.place) {
            (PhaseView::Prewarn { .. }, _) => Moment::Alert,
            (_, Place::Game) => Moment::InGame,
            _ => Moment::Working,
        };
        let target = self.monitors.iter().find(|m| m.device_id == self.monitor.device_id);
        // Con Windows bloqueado nadie lo ve: sin esto seguiría animándose.
        let placement = if s.locked {
            Placement::Hidden
        } else {
            view::placement(&self.config.hud, moment, target, &self.monitors)
        };
        let agents = s
            .agents
            .iter()
            .map(|a| AgentRow {
                id: a.id.clone(),
                label: self.label(&a.id),
                title: self.title(&a.id),
                state: a.state,
                since: a.since,
                failed: a.failed,
                stale: a.stale,
                located: a.located,
                on_target: a.on_target,
                blocked: !self.admin && self.agents.get(&a.id).is_some_and(|i| i.elevated),
                progress: self.agents.get(&a.id).and_then(|i| i.tasks.count()),
            })
            .collect();
        let hud = HudState {
            enabled: s.enabled,
            mode: s.mode,
            game: self.game.as_ref().map(|(_, g)| GameView {
                name: [&g.name, &g.exe, &g.title_pattern].into_iter().find(|t| !t.is_empty()).cloned().unwrap_or_default(),
                on_target: self.game_on_target,
                blocked: self.game_blocked,
                resume: self.resumes(),
                frozen: workers::frozen().is_some(),
            }),
            launching: self.launch.as_ref().filter(|l| !l.linked).map(|l| l.name.clone()),
            agents,
            phase,
            // En el Monitor 2 solo informa: basta la píldora.
            collapsed: self.config.hud.collapsed || matches!(placement, Placement::Passive { .. }),
            notice: self.notice.clone(),
        };
        self.ui.update(swap_hud::View { hud, placement, opacity: self.config.hud.opacity });
    }

    // ---- Agentes ----

    fn agent_event(&mut self, e: WireEvent) {
        self.check_front();
        let now = self.now();
        self.sources.insert(e.source.clone(), now);
        let id = e.agent();
        if e.kind == Kind::SessionEnded {
            return self.forget(&id);
        }
        let new = !self.agents.contains_key(&id);
        if new {
            let label = view::agent_label(&e.source, &e.cwd_name);
            log!("Nuevo agente: {label}");
            if e.origin.elevated {
                log!("  Se ejecuta como administrador: Windows no dejará volver a su ventana. Usa un perfil sin elevar.");
            }
            let pid = e.origin.agent_pid;
            let info = AgentInfo { source: e.source.clone(), project: e.cwd_name.clone(), label, prompt: None, window: None, tasks: Default::default(), pid, ancestors: e.origin.ancestor_pids.clone(), surface: None, on_target: true, elevated: e.origin.elevated };
            self.agents.insert(id.clone(), info);
            // Un mismo proceso puede abrir muchas sesiones: basta con vigilarlo una vez.
            let started = e.origin.agent_started_at;
            if process::started_at(pid) == Some(started) && !self.watched_pids.contains(&(pid, started)) {
                self.watched_pids.push((pid, started));
                let send = self.sender();
                process::on_exit(pid, move || send(Msg::AgentExited(pid, started)));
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
        if let Some(a) = self.agents.get_mut(&id) {
            if e.kind == Kind::PromptSubmitted && !e.automatic {
                a.tasks.clear();
                a.prompt = e.title.clone();
                a.window = None;
                self.titled_at = now;
            }
            if let Some(t) = &e.tasks {
                a.tasks.note(t, e.sent_at_ms);
            }
        }
        self.sample_title();
        if e.kind == Kind::PromptSubmitted {
            self.last_prompt = self.last_prompt.max(e.sent_at_ms);
        }
        match e.signal() {
            Some(signal) => {
                self.dispatch(Event::Signal { agent: id.clone(), layer: Layer::Hooks, sent_at: e.sent_at_ms, signal });
                // Su Enter pudo localizarlo antes de que el motor supiera que existe.
                let surface = self.agents.get(&id).filter(|_| new).and_then(|a| a.surface.clone());
                if let Some(s) = surface {
                    self.dispatch(Event::Bound { agent: id, surface: Surface(s) });
                }
            }
            None => self.dispatch(Event::Tick),
        }
        self.check_monitors();
    }

    fn forget(&mut self, id: &AgentId) {
        if let Some(a) = self.agents.remove(id) {
            log!("Agente cerrado: {}", a.label);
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
                    log!("No sé en qué ventana está {}; lo sabré con su próximo prompt.", info.label);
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
    pub fn check_monitors(&mut self) {
        let target = self.monitor.handle;
        self.game_on_target = self.game.as_ref().is_none_or(|(g, _)| monitor::of_window(g.hwnd) == target);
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
            || self.watched(hwnd)
            // Por su proceso: una ventana recién creada todavía no tiene título.
            || window::exe(hwnd)
                .is_some_and(|exe| self.config.general.dev_apps.iter().any(|d| d.eq_ignore_ascii_case(&exe)))
    }

    /// Ventana que el usuario ha pedido vigilar con el respaldo.
    fn watched(&self, hwnd: isize) -> bool {
        self.generic.is_some() && {
            let (exe, title) = (window::exe(hwnd).unwrap_or_default(), window::title(hwnd));
            let mut all = self.config.desktop_agents.iter().filter(|a| crate::generic::enabled(a));
            all.any(|a| crate::generic::matches(a, &exe, &title))
        }
    }

    pub fn switching(&self) -> bool {
        matches!(self.engine.snapshot().phase, Phase::ToGame | Phase::ToDev { .. })
    }

    pub fn refresh_front(&mut self) {
        let front = window::foreground();
        // Sin ventana activa o en mitad de un cambio nuestro: aún no significa nada.
        if front == 0 || front == self.airlock || self.switching() {
            return;
        }
        self.front = front;
        self.find_game();
        self.check_monitors();
        let in_game = self.game.as_ref().is_some_and(|(g, _)| g.hwnd == front);
        if in_game != self.in_game {
            // Entró o salió por su cuenta: no se sabe si dejó el juego en pausa.
            self.in_game = in_game;
            self.ledger.forget();
        }
        if in_game {
            // Entró a mano en un juego congelado.
            workers::thaw();
            self.context(Place::Game, None);
        } else if self.is_dev(front) {
            let _ = self.look.send(Look::Front { hwnd: front });
            if self.watched(front) && let Some(g) = &self.generic {
                let _ = g.send(crate::generic::Note::Front);
            }
            unsafe { SetTimer(Some(HWND(WINDOW.load(Ordering::Relaxed) as _)), TIMER_OBSERVER, OBSERVER_MS, None) };
        } else {
            self.context(Place::Away, None);
        }
    }

    /// Sin el observador no se sabría que el usuario ha vuelto a la terminal: se sustituye.
    fn observer_stuck(&mut self) {
        unsafe {
            let _ = KillTimer(Some(HWND(WINDOW.load(Ordering::Relaxed) as _)), TIMER_OBSERVER);
        }
        if self.restarts >= MAX_RESTARTS {
            return self.notify("No consigo leer la terminal. Reinicia SwapSkreen.".into());
        }
        self.restarts += 1;
        log!("El observador de terminales no responde; lo reinicio.");
        let send = self.sender();
        self.look = workers::observer(move |s| send(Msg::Seen(s)));
        self.refresh_front();
    }

    /// Al activar a mano un juego congelado, Windows espera a que conteste y mientras tanto no hay
    /// ventana activa ni aviso de cambio. Solo se mira mientras haya un juego congelado.
    fn watch_frozen(&mut self) {
        let hwnd = Some(HWND(WINDOW.load(Ordering::Relaxed) as _));
        let Some(game) = workers::frozen() else {
            unsafe {
                let _ = KillTimer(hwnd, TIMER_FROZEN);
            }
            return;
        };
        let front = window::foreground();
        let waiting = front == 0 || front == game.hwnd;
        // Dos veces seguidas: entre dos ventanas normales también hay un instante sin ninguna.
        if waiting && self.frozen_waits && !self.switching() {
            log!("Has entrado en el juego congelado; lo reanudo.");
            workers::thaw();
            self.ledger.forget();
            self.dispatch(Event::Tick);
        }
        self.frozen_waits = waiting;
    }

    /// Windows puede no avisar de un cambio de ventana. Un agente que da señales es buen momento para mirar.
    fn check_front(&mut self) {
        let front = window::foreground();
        if front != 0 && front != self.front && front != self.airlock && !self.switching() {
            log!("Cambio de ventana sin aviso de Windows; actualizo.");
            self.refresh_front();
            // El motor debe saber que se salió del juego antes de recibir el suceso que lo ha delatado;
            // el detalle del panel llega después, desde el observador.
            if self.is_dev(front) {
                self.context(Place::Dev, None);
            }
        }
    }

    // ---- Chats de escritorio ----

    /// Empieza a observar los chats activados, o deja de hacerlo.
    pub fn watch_desktop(&mut self) {
        if let Some(old) = self.desktop.take() {
            old.store(false, Ordering::Relaxed);
        }
        self.chats.clear();
        let gone: Vec<AgentId> = self.agents.keys().filter(|id| id.0.starts_with("desktop:")).cloned().collect();
        gone.iter().for_each(|id| self.forget(id));
        let wanted: Vec<_> = self.config.desktop_agents.iter().filter(|a| crate::desktop::supported(a)).cloned().collect();
        if !wanted.is_empty() {
            let send = self.sender();
            self.desktop = Some(crate::desktop::start(wanted, move |u| send(Msg::Desktop(u))));
        }
        let wanted: Vec<_> = self.config.desktop_agents.iter().filter(|a| crate::generic::enabled(a)).cloned().collect();
        self.generic = (!wanted.is_empty()).then(|| {
            let send = self.sender();
            crate::generic::start(wanted, move |u| send(Msg::Desktop(u)))
        });
    }

    fn desktop_update(&mut self, u: crate::desktop::Update) {
        use swap_adapters::desktop::Change;
        // Un aviso de un observador ya parado.
        if self.desktop.is_none() && self.generic.is_none() {
            return;
        }
        let (id, hwnd, now) = (AgentId(u.agent.clone()), u.window.hwnd, self.now());
        let signal = match u.change {
            Change::Closed => {
                self.chats.retain(|h| *h != hwnd);
                return self.forget(&id);
            }
            Change::Visible(yes) => {
                self.chats.retain(|h| *h != hwnd);
                if yes {
                    self.chats.push(hwnd);
                }
                return self.refresh_front();
            }
            Change::Opened => {
                log!("Nuevo agente: {}", u.name);
                self.agents.insert(id.clone(), AgentInfo {
                    source: "desktop".into(), project: String::new(), label: u.name, prompt: None, window: None,
                    tasks: Default::default(), pid: u.window.pid, ancestors: Vec::new(), surface: None, on_target: true,
                    elevated: false,
                });
                Signal::SessionStarted
            }
            Change::Started => Signal::PromptSubmitted,
            Change::AlreadyWorking => Signal::ToolFinished { request: None, started_at: Some(now + 1) },
            Change::Finished => Signal::TurnCompleted { background_agents: 0 },
            Change::Lost => Signal::Interrupted,
        };
        if self.config.hud.task_titles && let Some(a) = self.agents.get_mut(&id) {
            a.window = u.title;
        }
        self.dispatch(Event::Signal { agent: id.clone(), layer: u.layer, sent_at: now, signal });
        if u.change == Change::Opened {
            let window = surface::of_window(hwnd);
            self.bind(id, if u.layer == Layer::Uia { format!("{window}#chat") } else { window });
        }
    }

    /// Una ventana de escritorio con el chat a la vista no es la misma superficie que su otra sección.
    fn section(&self, s: String) -> Surface {
        let chat = !s.contains('/') && surface::hwnd_of(&s).is_some_and(|h| self.chats.contains(&h));
        Surface(if chat { format!("{s}#chat") } else { s })
    }

    fn context(&mut self, place: Place, view: Option<&View>) {
        let focused = view.and_then(View::focused).map(|s| self.section(s));
        let visible = view.map(View::visible).unwrap_or_default().into_iter().map(|s| self.section(s)).collect();
        self.dispatch(Event::Context { place, focused, visible });
    }

    fn seen(&mut self, s: Seen) {
        self.restarts = 0;
        unsafe {
            let _ = KillTimer(Some(HWND(WINDOW.load(Ordering::Relaxed) as _)), TIMER_OBSERVER);
        }
        // Llegó tarde: el usuario ya está en otra ventana.
        if s.view.hwnd != self.front || self.switching() {
            return;
        }
        self.context(Place::Dev, Some(&s.view));
        self.sample_title();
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
            let over = over.map(|s| self.section(s));
            self.dispatch(Event::Pointer { over });
        }
    }

    pub fn find_game(&mut self) {
        // Mientras se abre uno elegido, no se enlaza otro que siga abierto.
        let opening = self.launch.as_ref().is_some_and(|l| !l.linked);
        if self.game.as_ref().is_some_and(|(w, _)| w.is_valid()) || self.config.games.is_empty() || opening {
            return;
        }
        let windows = window::list();
        // Si hay varios abiertos, el último al que se jugó. El de `--game` va siempre primero.
        let mut games: Vec<&Game> = self.config.games.iter().collect();
        let fixed = self.game_arg.is_some() as usize;
        games[fixed..].sort_by_key(|g| std::cmp::Reverse(g.last_played));
        let found = games
            .into_iter()
            .find_map(|g| windows.iter().find(|w| g.matches(&w.exe, &w.title)).map(|w| (w.clone(), g.clone())));
        match found {
            Some((w, g)) => self.adopt(w, g),
            None if self.game.is_some() => self.drop_game(),
            None => {}
        }
    }

    /// Enlaza la ventana del juego.
    pub fn adopt(&mut self, w: window::WindowInfo, g: Game) {
        log!("Juego: {} ({})", w.title, w.exe);
        self.game_blocked = w.elevated != Some(false) && !self.admin;
        if self.game_blocked {
            log!("  Se ejecuta como administrador: Windows no dejará enviarle teclas.");
        }
        let (send, pid) = (self.sender(), w.window.pid);
        process::on_exit(pid, move || send(Msg::GameExited(pid)));
        self.engine.set_prewarn(g.prewarn_ms);
        self.game_on_target = w.monitor == self.monitor.handle;
        self.game = Some((w.window, g));
        self.dispatch(Event::GameAvailable(true));
        self.refresh_front();
    }

    pub fn drop_game(&mut self) {
        self.engine.set_prewarn(None);
        self.game_blocked = false;
        workers::thaw();
        self.ledger.forget();
        if self.game.take().is_some() {
            self.dispatch(Event::GameAvailable(false));
        }
    }

    pub fn watch_launch(&self, on: bool) {
        let hwnd = Some(HWND(WINDOW.load(Ordering::Relaxed) as _));
        unsafe {
            if on {
                SetTimer(hwnd, TIMER_LAUNCH, LAUNCH_MS, None);
            } else {
                let _ = KillTimer(hwnd, TIMER_LAUNCH);
            }
        }
    }

    // ---- Actividad ----

    fn note_user_input(&mut self) {
        let at = self.now().saturating_sub(user_input::idle_ms());
        self.last_input = at;
        self.dispatch(Event::UserInput { at });
    }

    fn poll(&mut self) {
        self.sample_title();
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

    pub fn dispatch(&mut self, event: Event) {
        let now = self.now();
        let effects = self.engine.handle(now, event);
        self.carry_out(effects);
    }

    pub fn carry_out(&mut self, effects: Vec<Effect>) {
        for effect in effects {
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
        self.show_hud(&snap);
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
                    let g = self.game.as_ref().map(|(_, g)| g).expect("hay juego");
                    let send = (g.pause != Pause::Suspend || g.resume_always) && self.ledger.should_resume((game.pid, game.started_at), self.resumes(), g.resume_always);
                    let resume = send.then(|| {
                        let key = KeyCombo::parse(g.resume_key()).expect("validada al cargar");
                        (key, Duration::from_millis(g.resume_delay_ms))
                    });
                    let _ = self.jobs.send((Job::ToGame { game, resume }, self.monitor.clone()));
                }
            }
            Effect::ToDev { agent, from_game, pause } => {
                let surface = self.agents.get(&agent).and_then(|a| a.surface.clone()).unwrap_or_default();
                let key = game.map(|g| (g.pid, g.started_at));
                let last_input = self.now().saturating_sub(user_input::idle_ms());
                let already = pause && key.is_some_and(|k| self.ledger.already_paused(k, self.now(), last_input));
                let profile = self.game.as_ref().map(|(_, g)| g).filter(|_| pause && !already);
                let paused = pause && self.game.as_ref().is_some_and(|(_, g)| g.pause != Pause::None);
                self.leaving = key.filter(|_| from_game).map(|k| (k, paused));
                let pause = match profile {
                    Some(g) if g.pause == Pause::Key => PauseStrategy::Key {
                        combo: KeyCombo::parse(&g.pause_key).expect("validada al arrancar"),
                        hold: Duration::from_millis(50),
                        delay: Duration::from_millis(g.pause_delay_ms),
                    },
                    Some(g) if g.pause == Pause::Native => PauseStrategy::Native,
                    _ => PauseStrategy::None,
                };
                let freeze = profile.filter(|g| from_game && g.pause == Pause::Suspend && g.suspend_confirmed).and_then(|_| {
                    let guard = std::env::current_exe().ok()?;
                    Some(workers::Freeze { guard, home: self.home.clone() })
                });
                let job = Job::ToDev { surface, game: game.filter(|_| from_game), pause, freeze };
                let _ = self.jobs.send((job, self.monitor.clone()));
            }
            Effect::Prewarn { agent } => {
                log!("{} te espera. Vuelvo enseguida ({} para posponer).", self.label(&agent), self.config.hotkeys.postpone_return);
                beep(self.config.general.sound);
            }
            Effect::PrewarnCancelled => log!("Regreso cancelado."),
        }
    }

    fn switched(&mut self, s: Switched) {
        let to_game = self.engine.snapshot().phase == Phase::ToGame;
        let ok = s.result.is_ok();
        match &s.result {
            Ok(t) => log!("Cambio {t}."),
            Err(e) => log!("No se pudo cambiar: {e}."),
        }
        match self.leaving.take() {
            Some((key, paused)) if ok => {
                self.in_game = false;
                self.ledger.left(key, paused);
            }
            Some(_) => self.ledger.forget(),
            None if ok && to_game => {
                self.in_game = true;
                self.ledger.entered(self.now(), s.resumed);
            }
            None => {}
        }
        if let Some(note) = &s.note {
            log!("{note}");
            self.ledger.forget();
            self.notice = s.note.clone();
        }
        if let (Err(e), true) = (&s.result, !to_game) {
            self.notice = Some(format!("No he podido volver: {e}."));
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
        if workers::frozen().is_some() {
            self.frozen_waits = false;
            unsafe { SetTimer(Some(HWND(WINDOW.load(Ordering::Relaxed) as _)), TIMER_FROZEN, FROZEN_MS, None) };
        }
        if let Some(m) = self.next_monitor.take() {
            self.set_monitor(m);
        }
        self.refresh_front();
    }

    /// En qué trabaja, si se sabe y el usuario quiere verlo. Solo para el HUD.
    fn title(&self, id: &AgentId) -> Option<String> {
        let a = self.agents.get(id).filter(|_| self.config.hud.task_titles)?;
        a.window.clone().or_else(|| a.prompt.clone())
    }

    /// Al apagar la opción no queda nada guardado.
    pub fn forget_titles(&mut self) {
        for a in self.agents.values_mut() {
            (a.prompt, a.window) = (None, None);
        }
    }

    /// Lee el título de la ventana de delante para el agente que se ve en ella.
    fn sample_title(&mut self) {
        if !self.config.hud.task_titles || window::foreground() != self.front {
            return;
        }
        let Some(id) = self.engine.active_agent() else { return };
        let (front, now) = (self.front, self.now());
        let Some(a) = self.agents.get_mut(&id) else { return };
        let Some(surface) = a.surface.as_deref().filter(|s| surface::hwnd_of(s) == Some(front)) else { return };
        // Sin panel propio, la ventana puede cambiar de conversación sin avisar: solo vale tras su prompt.
        // El de un chat observado lo trae su observador.
        if surface.contains('#') || !surface.contains('/') && now > self.titled_at + TITLE_MS {
            return;
        }
        if let Some(t) = swap_adapters::title::from_window(&window::title(front), &a.project) {
            a.window = Some(t);
        }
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
                json["source"] = self.agents.get(&a.id).map(|i| i.source.clone()).into();
                json["elevated"] = self.agents.get(&a.id).is_some_and(|i| i.elevated).into();
                json["label"] = self.label(&a.id).into();
                json["app"] = self.host_app(&a.id).into();
            }
        }
        v["sources"] = serde_json::to_value(&self.sources).expect("serializable");
        v["game"] = match &self.game {
            Some((_, g)) => serde_json::json!({
                "name": g.name, "exe": g.exe, "blocked": self.game_blocked, "on_target": self.game_on_target,
                "frozen": workers::frozen().is_some(),
            }),
            None => serde_json::Value::Null,
        };
        self.board.publish(v.to_string());
        let line = self.describe(snap);
        if line != self.last_line {
            log!("  {line}");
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
