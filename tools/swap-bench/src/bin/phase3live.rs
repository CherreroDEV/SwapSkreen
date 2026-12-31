//! Segundo ensayo de la Fase 3: HUD entre monitores, ajustes en caliente y juego congelado.
//! `phase3live [now]`. Toma el foco y el ratón unos 40 segundos. Necesita dos monitores.
#[path = "../rig.rs"]
mod rig;

use rig::*;
use serde_json::Value;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use swap_ipc::{Client, ClientError};
use swap_win32::monitor::{self, Monitor};
use swap_win32::{focus, window};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(bin: &Path, dir: &Path) -> (Kill, Client) {
    let _ = std::fs::remove_file(dir.join("runtime.json"));
    let app = Command::new(bin.join("swapskreenw.exe")).env("SWAPSKREEN_HOME", dir).stdin(Stdio::null()).spawn().unwrap();
    let app = Kill(app);
    let t = Instant::now();
    loop {
        if let Ok(c) = Client::discover(dir, ms(2_000))
            && c.get("/v1/health").is_ok()
        {
            return (app, c);
        }
        assert!(t.elapsed() < Duration::from_secs(5), "la app no arrancó");
        sleep(ms(20));
    }
}

/// Un proceso congelado no contesta a los mensajes de Windows.
fn responds(hwnd: isize) -> bool {
    let mut out = 0;
    unsafe { SendMessageTimeoutW(HWND(hwnd as _), WM_NULL, WPARAM(0), LPARAM(0), SMTO_BLOCK, 250, Some(&mut out)).0 != 0 }
}

fn config(client: &Client) -> Value {
    serde_json::from_str(&client.get("/v1/config").unwrap()).unwrap()
}

fn put(client: &Client, change: impl Fn(&mut Value)) -> Result<String, ClientError> {
    let mut v = config(client);
    change(&mut v["config"]);
    client.put("/v1/config", &v.to_string())
}

fn main() {
    swap_win32::init_dpi();
    if !wait_for_idle() {
        std::process::exit(2);
    }
    let bin = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let dir = std::env::temp_dir().join(format!("swapfase3b-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.toml"),
        r#"
[general]
sound = false
launcher_on_start = false
[automation]
grace_ms = 5000
reevaluate_after_idle_ms = 1000
prewarn_ms = 700
[hotkeys]
force_game = "Ctrl+Alt+Shift+F13"
toggle_automation = "Ctrl+Alt+Shift+F14"
next_ready = "Ctrl+Alt+Shift+F15"
mark_read = "Ctrl+Alt+Shift+F16"
postpone_return = "Ctrl+Alt+Shift+F17"
return_no_pause = "Ctrl+Alt+Shift+F18"
[[games]]
name = "Falso"
exe = "Falso.exe"
"#,
    )
    .unwrap();
    let all = monitor::enumerate().unwrap();
    let target = all.iter().find(|m| m.primary).unwrap().clone();
    let other = all.iter().find(|m| !m.primary).expect("hace falta un segundo monitor").clone();
    std::fs::copy(bin.join("fake-game.exe"), dir.join("Falso.exe")).unwrap();
    let r = target.rect;
    let game = Kill(
        Command::new(dir.join("Falso.exe"))
            .args([r.left, r.top, r.width(), r.height()].map(|n| n.to_string()))
            .arg("103060")
            .arg(dir.join("game.log"))
            .spawn()
            .unwrap(),
    );
    let term = Kill(
        Command::new(bin.join("fake-game.exe"))
            .args([r.left + 100, r.top + 100, 1000, 700].map(|n| n.to_string()))
            .arg("202020")
            .arg(dir.join("term.log"))
            .arg("ventana")
            .spawn()
            .unwrap(),
    );
    sleep(ms(700));
    let failures = std::panic::catch_unwind(|| scenario(&bin, &dir, &target, &other, game.0.id(), term.0.id())).unwrap_or(99);
    drop((game, term));
    println!("{}  registros: {}", if failures == 0 { "TODO CORRECTO" } else { "HAY FALLOS" }, dir.display());
    std::process::exit(failures as i32);
}

/// Prompt, salto al juego y permiso: deja al usuario en la terminal con el juego en pausa.
fn round(t: &Rig) -> bool {
    t.event("prompt_submitted");
    let there = t.until(4_000, Rig::in_game);
    sleep(ms(300));
    t.event("permission_requested");
    there && t.until(5_000, Rig::in_term)
}

fn scenario(bin: &Path, dir: &Path, target: &Monitor, other: &Monitor, game_pid: u32, term_pid: u32) -> u32 {
    let shown = |pid| windows_of(pid).into_iter().find(|w| w.2).expect("ventana falsa").0;
    let (game, term) = (shown(game_pid), shown(term_pid));
    let (mut app, client) = start(bin, dir);
    let mut t = Rig { dir: dir.to_owned(), app: app.0.id(), term, term_pid, client, sent: 0.into(), failures: 0, target: target.clone() };
    focus::bring_to_front(term, true).unwrap();
    assert!(t.until(3_000, |t| t.hud().is_some()), "sin HUD");

    println!("1. HUD en cualquier monitor");
    let grab = |r: monitor::Rect| (r.left + (245.0 * r.width() as f32 / 340.0) as i32, r.top + (20.0 * r.width() as f32 / 340.0) as i32);
    let r = t.hud().unwrap().1;
    let from = grab(r);
    // Se suelta a pocos píxeles del borde izquierdo del otro monitor.
    let to = (other.work.left + 15 + (from.0 - r.left), other.work.top + other.work.height() / 2);
    // Las notificaciones de Windows salen en esa misma esquina y recibirían el clic.
    let under = || unsafe { GetAncestor(WindowFromPoint(POINT { x: from.0, y: from.1 }), GA_ROOT).0 as isize };
    let hud = t.hud().unwrap().0;
    if under() != hud {
        println!("         el HUD está tapado por {:?} ({:?}); espero a que se quite", window::title(under()), window::exe(under()));
        t.until(15_000, |_| under() == hud);
    }
    drag(from, to);
    let ok = t.until(2_000, |t| t.hud().is_some_and(|h| h.1.left == other.work.left && inside(&h.1, &other.work)));
    t.check(&format!("se arrastra al Monitor 2 (X={}) y se pega a su borde", other.rect.left), ok);
    let c = config(&t.client);
    t.check("guarda el monitor y la posición", c["config"]["hud"]["monitor"] == other.device_id.as_str() && c["config"]["hud"]["x"] == 0.0);
    let ok = t.in_term();
    t.check("sin quitar el foco a la terminal", ok);
    let parked = t.hud().unwrap().1;

    if std::env::args().any(|a| a == "drag") {
        return t.failures; // solo el arrastre, para repetirlo muchas veces
    }
    println!("2. Ajustes en caliente");
    let stale = config(&t.client);
    let ok = put(&t.client, |c| c["automation"]["grace_ms"] = 600.into()).is_ok();
    t.check("acepta un cambio", ok);
    let again = t.client.put("/v1/config", &stale.to_string());
    t.check("rechaza una versión antigua", matches!(again, Err(ClientError::Status(409, _))));
    unsafe { RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT, VK_F20.0 as u32).unwrap() };
    let busy = put(&t.client, |c| c["hotkeys"]["next_ready"] = "Ctrl+Alt+Shift+F20".into());
    let named = matches!(&busy, Err(ClientError::Status(422, b)) if b.contains("hotkeys.next_ready"));
    t.check("un atajo ocupado se rechaza y dice cuál", named && !t.config().contains("F20"));
    let old = unsafe { RegisterHotKey(None, 2, MOD_CONTROL | MOD_ALT | MOD_SHIFT, VK_F15.0 as u32) };
    t.check("y los anteriores siguen activos", old.is_err());
    let ok = put(&t.client, |c| c["hotkeys"]["next_ready"] = "Ctrl+Alt+Shift+F19".into()).is_ok();
    let free = unsafe { RegisterHotKey(None, 2, MOD_CONTROL | MOD_ALT | MOD_SHIFT, VK_F15.0 as u32) };
    let taken = unsafe { RegisterHotKey(None, 3, MOD_CONTROL | MOD_ALT | MOD_SHIFT, VK_F19.0 as u32) };
    t.check("un atajo nuevo vale al momento y el viejo se libera", ok && free.is_ok() && taken.is_err());
    let no = put(&t.client, |c| c["games"][0]["pause"] = "suspend".into());
    t.check("congelar sin aceptar la advertencia se rechaza", matches!(no, Err(ClientError::Status(422, _))));

    println!("3. Juego congelado");
    let ok = put(&t.client, |c| {
        c["games"][0]["pause"] = "suspend".into();
        c["games"][0]["suspend_confirmed"] = true.into();
    });
    t.check("aceptada, se activa con el juego abierto", ok.is_ok());
    t.event("session_started");
    sleep(ms(1_100));
    let begin = Instant::now();
    t.event("prompt_submitted");
    let ok = t.until(4_000, Rig::in_game);
    t.check(&format!("la cuenta atrás nueva ya vale ({} ms)", begin.elapsed().as_millis()), ok && begin.elapsed() < ms(2_000));
    sleep(ms(300));
    // La fila del agente es más alta que el aviso «sin agentes»: crece, pero no cambia de sitio ni de borde.
    let now = t.hud().map(|h| h.1);
    let stays = now.is_some_and(|r| {
        r.left == parked.left && r.right == parked.right && r.top.abs_diff(parked.top) <= 12
            && r.height().abs_diff(parked.height()) <= 12 && inside(&r, &other.work)
    });
    t.check(&format!("al jugar, el HUD sigue en el Monitor 2 ({parked:?} → {now:?})"), stays);
    t.event("permission_requested");
    let alert = t.until(1_000, |t| t.hud().is_some_and(|h| inside(&h.1, &t.target.rect)));
    t.check("pero el aviso sale en el Monitor 1", alert);
    let ok = t.until(5_000, Rig::in_term) && t.until(1_000, |_| !responds(game));
    t.check("al volver, el juego queda congelado", ok);
    sleep(ms(300));
    let back = t.hud().is_some_and(|h| h.1.left == other.work.left);
    t.check("y el HUD regresa al Monitor 2", back);
    t.event("tool_finished");
    let ok = t.until(4_000, Rig::in_game) && t.until(1_000, |_| responds(game));
    t.check("se reanuda al volver a él", ok);
    let n = t.escs();
    t.check("sin enviarle ninguna tecla", n == 0);

    t.event("permission_requested");
    let frozen = t.until(5_000, Rig::in_term) && t.until(1_000, |_| !responds(game));
    let _ = focus::bring_to_front(game, true);
    let ok = frozen && t.until(2_000, |_| responds(game));
    t.check("entrar a mano también lo reanuda", ok);
    let _ = focus::bring_to_front(term, true);
    sleep(ms(400));

    let frozen = round(&t) && t.until(1_000, |_| !responds(game));
    app.0.kill().unwrap();
    app.0.wait().unwrap();
    let begin = Instant::now();
    let ok = frozen && t.until(3_000, |_| responds(game));
    t.check(&format!("si SwapSkreen muere de golpe, el vigilante lo reanuda ({} ms)", begin.elapsed().as_millis()), ok);

    println!("4. Tras reiniciar");
    let (mut app, client) = start(bin, dir);
    (t.app, t.client) = (app.0.id(), client);
    let ok = t.until(3_000, |t| t.hud().is_some_and(|h| h.1.left == parked.left && h.1.bottom.abs_diff(parked.bottom) < 80));
    t.check("el HUD vuelve al mismo sitio del Monitor 2", ok);
    let c = &config(&t.client)["config"];
    let kept = c["automation"]["grace_ms"] == 600 && c["hotkeys"]["next_ready"] == "Ctrl+Alt+Shift+F19" && c["games"][0]["pause"] == "suspend";
    t.check("y se conservan todos los ajustes", kept);
    // Monitor objetivo en caliente: el agente pasa a estar «en otro monitor» y nada se mueve.
    focus::bring_to_front(term, true).unwrap();
    t.event("session_started");
    sleep(ms(1_100));
    let on_target = |t: &Rig| {
        let v: Value = serde_json::from_str(&t.client.get("/v1/state").unwrap()).unwrap();
        v["state"]["agents"][0]["on_target"].as_bool()
    };
    put(&t.client, |c| c["general"]["target_monitor"] = other.device_id.clone().into()).unwrap();
    let ok = t.until(1_500, |t| on_target(t) == Some(false));
    t.check("cambiar el monitor objetivo vale al momento", ok);
    put(&t.client, |c| c["general"]["target_monitor"] = target.device_id.clone().into()).unwrap();
    let ok = t.until(1_500, |t| on_target(t) == Some(true));
    t.check("y volver al anterior también", ok);

    let frozen = round(&t) && t.until(1_000, |_| !responds(game));
    let main = windows_of(t.app).into_iter().map(|w| w.0).find(|h| window::class(*h) == "SwapSkreenMain").unwrap();
    unsafe { PostMessageW(Some(HWND(main as _)), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap() };
    let ok = frozen && t.until(3_000, |_| responds(game));
    t.check("al cerrar SwapSkreen el juego se reanuda", ok);
    let ended = (0..200).any(|_| {
        sleep(ms(10));
        app.0.try_wait().ok().flatten().is_some()
    });
    t.check("no queda ni vigilante ni marca", ended && !dir.join("suspended.txt").exists());
    t.failures
}
