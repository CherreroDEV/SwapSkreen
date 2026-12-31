//! Prueba completa de la Fase 3: selector, lanzador, HUD y reanudación, con juego y terminal falsos.
//! `phase3 [secondary] [now]`. Sin `now`, espera a que nadie use el equipo. Toma el foco del monitor principal alrededor de medio minuto.
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use swap_ipc::Client;
use swap_win32::input::{KeyCombo, send_combo};
use swap_win32::monitor::{self, Monitor, Rect};
use swap_win32::{focus, process, user_input, window};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

const ESC: u32 = 27;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Ventanas de un proceso, también las de herramienta: (hwnd, título, visible).
fn windows_of(pid: u32) -> Vec<(isize, String, bool)> {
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

struct Rig {
    dir: PathBuf,
    app: u32,
    term: isize,
    term_pid: u32,
    client: Client,
    sent: std::cell::Cell<u32>,
    failures: u32,
    target: Monitor,
}

impl Rig {
    fn check(&mut self, what: &str, ok: bool) {
        println!("{} {what}", if ok { "  ok   " } else { "  FALLO" });
        if !ok {
            self.failures += 1;
            println!("         estado: {}", self.client.get("/v1/state").unwrap_or_default());
            println!("         delante: {}; Esc: {}", window::title(window::foreground()), self.escs());
        }
    }
    fn until(&self, max: u64, f: impl Fn(&Rig) -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < ms(max) {
            if f(self) {
                return true;
            }
            sleep(ms(10));
        }
        false
    }
    fn own(&self, title: &str) -> Option<(isize, Rect)> {
        let w = windows_of(self.app).into_iter().find(|w| w.1 == title && w.2)?;
        Some((w.0, window::rect(w.0)?))
    }
    fn hud(&self) -> Option<(isize, Rect)> {
        self.own("SwapSkreen HUD")
    }
    fn picker(&self) -> Option<(isize, Rect)> {
        self.own("SwapSkreen: elegir juego")
    }
    fn game(&self) -> Option<isize> {
        window::list().into_iter().find(|w| w.title == "swapbench-game").map(|w| w.window.hwnd)
    }
    fn in_game(&self) -> bool {
        self.game() == Some(window::foreground())
    }
    fn in_term(&self) -> bool {
        window::foreground() == self.term
    }
    fn escs(&self) -> usize {
        let text = std::fs::read_to_string(self.dir.join("game.log")).unwrap_or_default();
        text.lines().filter(|l| l.ends_with(&format!(" down {ESC}"))).count()
    }
    fn event(&self, kind: &str) {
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
    fn command(&self, json: &str) {
        self.client.post("/v1/commands", json).unwrap();
    }
    fn config(&self) -> String {
        std::fs::read_to_string(self.dir.join("config.toml")).unwrap_or_default()
    }
}

/// Clic real del ratón, para comprobar que no cambia la ventana activa.
fn click(x: i32, y: i32) {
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

fn inside(r: &Rect, area: &Rect) -> bool {
    r.left >= area.left && r.top >= area.top && r.right <= area.right && r.bottom <= area.bottom
}

fn config(secondary: bool, link: &Path) -> String {
    format!(
        r#"
[general]
sound = false
[automation]
grace_ms = 900
reevaluate_after_idle_ms = 2000
[hud]
in_game = "{}"
[hotkeys]
force_game = "Ctrl+Alt+Shift+F13"
toggle_automation = "Ctrl+Alt+Shift+F14"
next_ready = "Ctrl+Alt+Shift+F15"
mark_read = "Ctrl+Alt+Shift+F16"
postpone_return = "Ctrl+Alt+Shift+F17"
return_no_pause = "Ctrl+Alt+Shift+F18"
[[games]]
name = "Falso"
launch_path = '{}'
prewarn_ms = 1200
resume_on_enter = true
"#,
        if secondary { "secondary" } else { "hidden" },
        link.display()
    )
}

fn stop(c: &mut Child) {
    let _ = c.kill();
    let _ = c.wait();
}

fn main() {
    swap_win32::init_dpi();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    let secondary = has("secondary");
    let wait = Instant::now();
    while !has("now") && user_input::idle_ms() < 45_000 {
        if wait.elapsed() > Duration::from_secs(1500) {
            println!("El equipo está en uso; no se ha probado nada.");
            std::process::exit(2);
        }
        sleep(ms(500));
    }
    let bin = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let dir = std::env::temp_dir().join(format!("swapfase3-{}", std::process::id()));
    // El juego va en su propia carpeta, como uno instalado.
    std::fs::create_dir_all(dir.join("Juego")).unwrap();
    std::fs::copy(bin.join("fake-game.exe"), dir.join("Juego/Falso.exe")).unwrap();
    let all = monitor::enumerate().unwrap();
    let target = all.iter().find(|m| m.primary).unwrap().clone();
    let r = target.rect;
    let link = dir.join("Falso.lnk");
    let script = format!(
        "$l=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$l.TargetPath='{}';$l.Arguments='{} {} {} {} 103060 \"{}\"';$l.Save()",
        link.display(), dir.join("Juego\\Falso.exe").display(), r.left, r.top, r.width(), r.height(), dir.join("game.log").display()
    );
    assert!(Command::new("powershell").args(["-NoProfile", "-Command", &script]).status().unwrap().success());
    std::fs::write(dir.join("config.toml"), config(secondary, &link)).unwrap();

    let mut term = Command::new(bin.join("fake-game.exe"))
        .args([r.left + 100, r.top + 100, 1000, 700].map(|n| n.to_string()))
        .arg("202020")
        .arg(dir.join("term.log"))
        .arg("ventana")
        .spawn()
        .unwrap();
    sleep(ms(800));
    let mut app = Command::new(bin.join("swapskreenw.exe"))
        .env("SWAPSKREEN_HOME", &dir)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let ids = (app.id(), term.id());
    let failures = std::panic::catch_unwind(|| scenario(&dir, ids, target, &all, secondary)).unwrap_or(99);
    let closed = (0..300).any(|_| {
        sleep(ms(10));
        app.try_wait().ok().flatten().is_some()
    });
    println!("{} se cierra limpiamente", if closed && !dir.join("runtime.json").exists() { "  ok   " } else { "  FALLO" });
    let failures = failures + !closed as u32;
    stop(&mut app);
    stop(&mut term);
    for w in window::list().into_iter().filter(|w| w.exe == "Falso.exe") {
        unsafe { PostMessageW(Some(HWND(w.window.hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0)).ok() };
    }
    println!("{}  registros: {}", if failures == 0 { "TODO CORRECTO" } else { "HAY FALLOS" }, dir.display());
    std::process::exit(failures as i32);
}

fn scenario(dir: &Path, (app, term_pid): (u32, u32), target: Monitor, all: &[Monitor], secondary: bool) -> u32 {
    let term = windows_of(term_pid).into_iter().find(|w| w.2).expect("terminal falsa").0;
    let start = Instant::now();
    let client = loop {
        if let Ok(c) = Client::discover(dir, ms(500)) {
            break c;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "la app no arrancó");
        sleep(ms(20));
    };
    let mut t = Rig {
        dir: dir.into(), app, term, term_pid, client, sent: 0.into(), failures: 0, target: target.clone(),
    };

    let ok = t.until(3_000, |t| t.picker().is_some_and(|p| p.0 == window::foreground()));
    t.check("al abrir aparece el selector, con el teclado", ok);
    let ok = t.until(2_000, |t| t.hud().is_some_and(|h| inside(&h.1, &t.target.work)));
    t.check("el HUD está en el monitor objetivo", ok);
    send_combo(&KeyCombo::parse("Esc").unwrap(), ms(30));
    let ok = t.until(1_000, |t| t.picker().is_none());
    t.check("Esc lo cierra y queda en modo escucha", ok);
    // Abrir la aplicación por segunda vez vuelve a mostrarlo.
    let bin = std::env::current_exe().unwrap().with_file_name("swapskreenw.exe");
    let again = Command::new(bin).env("SWAPSKREEN_HOME", dir).status().unwrap();
    let ok = again.success() && t.until(2_000, |t| t.picker().is_some_and(|p| p.0 == window::foreground()));
    t.check("abrirla otra vez muestra el selector", ok);

    send_combo(&KeyCombo::parse("Enter").unwrap(), ms(30));
    let ok = t.until(8_000, |t| t.config().contains("exe = \"Falso.exe\""));
    t.check("lanza el .lnk, reconoce la ventana y la guarda en el perfil", ok);

    focus::bring_to_front(term, false).unwrap();
    sleep(ms(300));
    // Clic real en el botón de plegar.
    let (_, r) = t.hud().unwrap();
    let k = r.width() as f32 / 316.0;
    click(r.right - (24.0 * k) as i32, r.top + (20.0 * k) as i32);
    let ok = t.until(1_500, |t| t.config().contains("collapsed = true"));
    t.check("el HUD responde al clic y recuerda que está plegado", ok);
    let ok = t.in_term();
    t.check("el clic no quita el foco a la terminal", ok);
    let small = t.hud().unwrap().1;
    t.check("plegado sigue en su esquina", small.width() < r.width() && small.right == r.right && small.bottom == r.bottom);

    sleep(ms(1_200));
    t.event("session_started");
    sleep(ms(1_200)); // se localiza por su árbol de procesos
    t.event("prompt_submitted");
    let ok = t.until(6_000, Rig::in_game);
    t.check("salta al juego", ok);
    sleep(ms(600));
    let n = t.escs();
    t.check("el primer salto no envía Esc", n == 0);
    let hud = t.hud();
    if secondary {
        let other = all.iter().find(|m| m.device_id != target.device_id).expect("hace falta un segundo monitor");
        let there = hud.is_some_and(|h| inside(&h.1, &other.rect));
        t.check("HUD aparcado en el Monitor 2", there);
        let r = hud.map(|h| h.1).unwrap();
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let under = unsafe { WindowFromPoint(POINT { x, y }).0 as isize };
        t.check("los clics lo atraviesan", Some(under) != hud.map(|h| h.0));
    } else {
        t.check("HUD oculto durante el juego", hud.is_none());
    }

    t.event("permission_requested");
    let ok = t.until(1_000, |t| t.hud().is_some_and(|h| inside(&h.1, &t.target.rect) && h.1.width() > 380)) && t.in_game();
    t.check("el aviso sale en el Monitor 1 sin quitar el foco al juego", ok);
    let ok = t.until(5_000, Rig::in_term);
    t.check("vuelve a la terminal", ok);
    let n = t.escs();
    t.check("ha pausado una vez", n == 1);
    sleep(ms(500));

    t.event("tool_finished");
    let ok = t.until(8_000, Rig::in_game) && t.until(1_000, |t| t.escs() == 2);
    t.check("al volver al juego quita la pausa", ok);
    sleep(ms(300));
    t.event("turn_completed");
    t.until(1_000, |t| t.hud().is_some_and(|h| h.1.width() > 380));
    t.command(r#"{"command":"return_to_agent","pause":false}"#);
    let ok = t.until(5_000, Rig::in_term);
    sleep(ms(300));
    let n = t.escs();
    t.check("«Volver sin pausar» vuelve sin tocar el juego", ok && n == 2);
    t.command(r#"{"command":"mark_read"}"#);
    t.event("prompt_submitted");
    let ok = t.until(8_000, Rig::in_game);
    sleep(ms(700));
    let n = t.escs();
    t.check("y el salto siguiente no envía Esc", ok && n == 2);

    let log = std::fs::read_to_string(dir.join("term.log")).unwrap_or_default();
    t.check("ninguna Esc llegó a la terminal", !log.contains(" down 27"));
    let main = windows_of(app).into_iter().map(|w| w.0).find(|h| window::class(*h) == "SwapSkreenMain").unwrap();
    unsafe { PostMessageW(Some(HWND(main as _)), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap() };
    t.failures
}
