//! Estrés de la Fase 4. `stress [now]`: casos borde y avalancha; toma el foco unos 40 segundos.
//! `stress soak <minutos>`: solo la avalancha, sin tocar el foco. El bloqueo y la suspensión se
//! simulan con los mismos mensajes que envía Windows.
#[path = "../rig.rs"]
mod rig;

use rig::*;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use swap_ipc::{Client, ClientError};
use swap_win32::{focus, monitor, process, window};
use windows::Win32::Foundation::*;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_WTSSESSION_CHANGE: u32 = 0x02b1;

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Generador sencillo y repetible.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn sleeper() -> Kill {
    let me = std::env::current_exe().unwrap();
    Kill(Command::new(me).arg("--sleep").stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap())
}

/// Memoria privada en KB, identificadores y ms de CPU.
fn usage(pid: u32) -> (usize, u32, u64) {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).unwrap();
        let mut m = PROCESS_MEMORY_COUNTERS::default();
        let _ = K32GetProcessMemoryInfo(h, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        let mut n = 0;
        let _ = GetProcessHandleCount(h, &mut n);
        let (mut c, mut e, mut k, mut u) = Default::default();
        let _ = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
        let _ = CloseHandle(h);
        let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) / 10_000;
        (m.PagefileUsage / 1024, n, t(k) + t(u))
    }
}

fn agents(c: &Client) -> Vec<Value> {
    let v: Value = serde_json::from_str(&c.get("/v1/state").unwrap()).unwrap();
    v["state"]["agents"].as_array().cloned().unwrap_or_default()
}

fn flood(c: &Client, app: u32, seconds: u64) -> u32 {
    println!("Avalancha: 12 agentes mezclados, {seconds} s");
    let mut fails = 0;
    let mut check = |what: String, ok: bool| {
        println!("{} {what}", if ok { "  ok   " } else { "  FALLO" });
        fails += !ok as u32;
    };
    let kinds = ["session_started", "prompt_submitted", "prompt_submitted", "permission_requested", "tool_finished", "tool_finished",
        "turn_completed", "turn_failed", "turn_interrupted", "task_changed", "session_ended"];
    let mut dice = Dice(0x5eed);
    let mut procs: Vec<Kill> = (0..12).map(|_| sleeper()).collect();
    let (start, mut sent, mut slow, mut worst) = (Instant::now(), 0u64, 0, 0u128);
    let mut base = None;
    let mut half = None;
    while start.elapsed().as_secs() < seconds {
        let i = dice.roll(12) as usize;
        // De vez en cuando un agente muere sin despedirse.
        if dice.roll(400) == 0 {
            procs[i] = sleeper();
        }
        let pid = procs[i].0.id();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        let kind = kinds[dice.roll(kinds.len() as u64) as usize];
        let body = json!({
            "v": 1, "event_id": format!("f{sent}"), "source": (["claude-code", "codex", "custom:otro"][i % 3]), "session_id": format!("s{i}-{pid}"),
            "kind": kind,
            // Algunos llegan desordenados.
            "sent_at_ms": now - dice.roll(5) * 40, "request_fingerprint": format!("r{}", dice.roll(3)), "cwd_name": format!("p{i}"),
            "tasks": if kind == "task_changed" { json!({"created": format!("{}", dice.roll(9))}) } else { Value::Null },
            "title": "Una tarea cualquiera",
            "origin": { "agent_pid": pid, "agent_started_at": process::started_at(pid).unwrap_or(0), "ancestor_pids": [pid] }
        });
        let t = Instant::now();
        c.post("/v1/events", &body.to_string()).unwrap();
        if sent.is_multiple_of(97) {
            assert!(matches!(c.post("/v1/events", "{basura"), Err(ClientError::Status(400, _))));
            let _ = c.post("/v1/events", &"x".repeat(20_000));
        }
        let ms_taken = t.elapsed().as_millis();
        worst = worst.max(ms_taken);
        slow += (ms_taken > 100) as u32;
        sent += 1;
        if base.is_none() && start.elapsed().as_secs() >= (seconds / 6).min(60) {
            base = Some(usage(app));
        }
        if half.is_none() && start.elapsed().as_secs() >= seconds / 2 {
            half = Some(usage(app));
        }
        sleep(ms(15));
    }
    let end = usage(app);
    let (base, half) = (base.unwrap(), half.unwrap());
    check(format!("{sent} sucesos; respuesta más lenta {worst} ms, {slow} por encima de 100 ms"), slow <= (sent / 1_000) as u32 + 1);
    check(format!("memoria privada: {} → {} → {} KB", base.0, half.0, end.0), end.0 < base.0 + 4_096);
    check(format!("identificadores: {} → {} → {}", base.1, half.1, end.1), end.1 < base.1 + 60);
    let share = (end.2 - base.2) as f64 / (seconds as f64 - (seconds / 6).min(60) as f64) / 10.0;
    println!("         CPU durante la avalancha: {share:.1} % de un núcleo");
    drop(procs);
    let t = Instant::now();
    while !agents(c).is_empty() && t.elapsed() < Duration::from_secs(5) {
        sleep(ms(50));
    }
    check(format!("al morir los 12 procesos no queda ningún agente ({} ms)", t.elapsed().as_millis()), agents(c).is_empty());
    sleep(ms(1_000));
    let (a, t) = (usage(app), Instant::now());
    sleep(ms(10_000));
    let rest = (usage(app).2 - a.2) as f64 / t.elapsed().as_millis() as f64 * 100.0;
    check(format!("y vuelve al reposo: {rest:.2} % de un núcleo, {} identificadores", a.1), rest < 0.5);
    fails
}

fn main() {
    swap_win32::init_dpi();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--sleep") {
        return sleep(Duration::from_secs(7_200));
    }
    let soak: Option<u64> = args.iter().position(|a| a == "soak").and_then(|i| args.get(i + 1)?.parse().ok());
    if soak.is_none() && !wait_for_idle() {
        std::process::exit(2);
    }
    let bin = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let dir = std::env::temp_dir().join(format!("swapstress-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let keys = ["force_game", "toggle_automation", "next_ready", "mark_read", "postpone_return", "return_no_pause"];
    let hot: String = keys.iter().enumerate().map(|(i, k)| format!("{k} = \"Ctrl+Alt+Shift+F{}\"\n", 13 + i)).collect();
    std::fs::write(dir.join("config.toml"), format!(
        "[general]\nsound = false\nlauncher_on_start = false\n[automation]\ngrace_ms = 1500\nreevaluate_after_idle_ms = 1000\nprewarn_ms = 700\n[hotkeys]\n{hot}[[games]]\nname = \"Falso\"\nexe = \"Falso.exe\"\n"
    )).unwrap();
    let app = Kill(Command::new(bin.join("swapskreenw.exe")).env("SWAPSKREEN_HOME", &dir).stdin(Stdio::null()).spawn().unwrap());
    let start = Instant::now();
    let client = || loop {
        if let Ok(c) = Client::discover(&dir, ms(2_000)) && c.get("/v1/health").is_ok() {
            return c;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "la app no arrancó");
        sleep(ms(20));
    };
    let c = client();
    let pid = app.0.id();
    let failures = std::panic::catch_unwind(|| match soak {
        Some(minutes) => flood(&c, pid, minutes * 60),
        None => edges(&bin, &dir, pid, client()) + flood(&c, pid, 24),
    }).unwrap_or(99);
    drop(app);
    println!("{}  registros: {}", if failures == 0 { "TODO CORRECTO" } else { "HAY FALLOS" }, dir.display());
    std::process::exit(failures as i32);
}

fn edges(bin: &Path, dir: &Path, app: u32, client: Client) -> u32 {
    let target = monitor::enumerate().unwrap().into_iter().find(|m| m.primary).unwrap();
    let r = target.rect;
    std::fs::copy(bin.join("fake-game.exe"), dir.join("Falso.exe")).unwrap();
    let play = || Kill(Command::new(dir.join("Falso.exe")).args([r.left, r.top, r.width(), r.height()].map(|n| n.to_string()))
        .arg("103060").arg(dir.join("game.log")).spawn().unwrap());
    let mut game = play();
    let mut term = Kill(Command::new(bin.join("fake-game.exe")).args([r.left + 100, r.top + 100, 1000, 700].map(|n| n.to_string()))
        .arg("202020").arg(dir.join("term.log")).arg("ventana").spawn().unwrap());
    sleep(ms(800));
    let shown = windows_of(term.0.id()).into_iter().find(|w| w.2).expect("ventana").0;
    let mut t = Rig { dir: dir.into(), app, term: shown, term_pid: term.0.id(), client, sent: 0.into(), failures: 0, target };
    let main = windows_of(app).into_iter().map(|w| w.0).find(|h| window::class(*h) == "SwapSkreenMain").unwrap();
    let tell = |msg: u32, wp: usize| unsafe {
        SendMessageTimeoutW(HWND(main as _), msg, WPARAM(wp), LPARAM(0), SMTO_ABORTIFHUNG, 1_000, None);
    };
    focus::bring_to_front(shown, true).unwrap();
    t.event("session_started");
    sleep(ms(1_100));

    println!("Bloqueo y suspensión");
    for (name, msg, off, on) in [("bloqueada", WM_WTSSESSION_CHANGE, 7, 8), ("dormido", WM_POWERBROADCAST, 4, 18)] {
        t.event("prompt_submitted");
        sleep(ms(400));
        tell(msg, off);
        let hidden = t.until(500, |t| t.hud().is_none());
        t.check(&format!("{name}: el HUD deja de dibujarse"), hidden);
        t.event("turn_completed");
        t.event("prompt_submitted");
        let quiet = !t.until(2_500, Rig::in_game);
        t.check(&format!("{name}: no salta, y sigue recibiendo sucesos"), quiet);
        tell(msg, on);
        let quiet = !t.until(2_500, Rig::in_game);
        let back = t.hud().is_some();
        t.check(&format!("{name}: al volver no hay un salto por plazos vencidos"), quiet && back);
        t.event("prompt_submitted");
        let ok = t.until(4_000, Rig::in_game);
        t.check(&format!("{name}: el siguiente mensaje sí salta"), ok);
        t.event("permission_requested");
        let ok = t.until(5_000, Rig::in_term);
        t.check(&format!("{name}: y vuelve"), ok);
        sleep(ms(300));
    }

    println!("Cierres forzados");
    t.event("prompt_submitted");
    t.until(4_000, Rig::in_game);
    game.0.kill().unwrap();
    let gone = |t: &Rig| t.client.get("/v1/state").unwrap().contains(r#""game":null"#);
    let ok = t.until(2_000, gone);
    t.check("juego terminado a la fuerza: se da cuenta", ok);
    drop(game);
    let _ = focus::bring_to_front(shown, true);
    sleep(ms(300));
    game = play();
    let ok = t.until(4_000, |t| !gone(t));
    t.check("al reabrirlo lo reconoce", ok);
    sleep(ms(500));
    let _ = focus::bring_to_front(shown, true);
    sleep(ms(300));
    t.event("prompt_submitted");
    let ok = t.until(4_000, Rig::in_game);
    t.check("y vuelve a saltar", ok);
    // El agente muere mientras avisa de que ha terminado.
    t.event("turn_completed");
    term.0.kill().unwrap();
    let ok = t.until(2_000, |t| agents(&t.client).is_empty());
    sleep(ms(1_200));
    t.check("agente terminado a la fuerza: desaparece y no saca del juego", ok && t.in_game());
    drop(game);
    t.failures
}
