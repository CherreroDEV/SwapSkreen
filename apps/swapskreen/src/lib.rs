//! SwapSkreen: cambia entre agentes de IA y un juego dentro de un mismo monitor.
mod app;
mod binder;
mod desktop;
mod generic;
mod hooks;
mod launcher;
mod live;
mod log;
mod tasks;
mod view;
mod workers;

use std::time::Duration;
use swap_config::Config;
use swap_ipc::Client;
use swap_win32::monitor::{self, Monitor};
use swap_win32::window;

const USAGE: &str = "Uso:
  swapskreen run [--game <texto>]     vigila a los agentes y cambia de ventana
  swapskreen shortcut <archivo>       qué se sabe de un .exe, .lnk o .url antes de abrirlo
  swapskreen status                   estado de la instancia en marcha
  swapskreen chats                    qué se reconoce en Claude y ChatGPT Desktop
  swapskreen monitors | windows       lista monitores o ventanas
  swapskreen hooks diff <claude|codex>
  swapskreen hooks install <claude|codex> --yes
  swapskreen hooks uninstall <claude|codex> [--yes]

<texto> es parte del título o el nombre del .exe. Para el uso diario, `swapskreenw.exe` hace
lo mismo sin consola y ofrece elegir un juego. Sin --game se usa la lista [[games]] de
%USERPROFILE%\\.swapskreen\\config.toml";

pub fn cli() {
    swap_win32::init_dpi();
    if run_guard() {
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["monitors"] => print_monitors(),
        ["windows"] => print_windows(),
        ["status"] => status(),
        ["chats"] => desktop::describe(),
        ["run"] => run(None, false),
        ["run", "--game", text] => run(Some(text), false),
        ["shortcut", path] => swap_win32::launch::inspect(std::path::Path::new(path)).map(|t| println!("{t:#?}")),
        ["hooks", ref rest @ ..] => hooks::command(rest).unwrap_or_else(|| Err(USAGE.into())),
        _ => Err(USAGE.into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// `--guard <pid> <inicio>`: este proceso solo vigila que un juego no se quede congelado.
fn run_guard() -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [flag, pid, started] = &a[..] else { return false };
    if flag != "--guard" {
        return false;
    }
    if let (Ok(pid), Ok(started)) = (pid.parse(), started.parse()) {
        swap_win32::suspend::guard(pid, started);
    }
    true
}

/// Sin consola. Si ya hay una instancia, le pide que muestre el selector de juegos.
pub fn windowless() {
    swap_win32::init_dpi();
    if run_guard() {
        return;
    }
    let mut args = std::env::args().skip(1);
    let (mut game, mut replaced, mut startup) = (None, None, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--game" => game = args.next(),
            // Al iniciar sesión nadie ha pedido jugar todavía.
            "--startup" => startup = true,
            "--replace" => replaced = args.next().and_then(|p| p.parse::<u32>().ok()),
            _ => {}
        }
    }
    if let Some(pid) = replaced {
        let (tx, rx) = std::sync::mpsc::channel();
        swap_win32::process::on_exit(pid, move || _ = tx.send(()));
        let _ = rx.recv_timeout(Duration::from_secs(10));
    } else if Client::discover(&swap_config::home(), Duration::from_millis(500))
        .and_then(|c| if startup { c.get("/v1/health") } else { c.post("/v1/launcher", "") })
        .is_ok()
    {
        return;
    }
    let installed = swap_config::home().join("bin").join("swap-hook.exe");
    if let Ok(me) = std::env::current_exe() {
        log::open(&swap_config::home());
        match hooks::refresh_relay(&me.with_file_name("swap-hook.exe"), &installed) {
            Ok(true) => log::line(format_args!("Relé de los hooks actualizado.")),
            Ok(false) => {}
            Err(e) => log::line(format_args!("No se pudo actualizar el relé de los hooks: {e}")),
        }
    }
    if let Err(e) = run(game.as_deref(), game.is_none() && !startup) {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
        use windows::core::{HSTRING, w};
        unsafe { MessageBoxW(None, &HSTRING::from(e), w!("SwapSkreen"), MB_ICONERROR) };
        std::process::exit(1);
    }
}

/// El principal es siempre el 1; el resto, de izquierda a derecha.
fn monitors() -> Result<Vec<Monitor>, String> {
    let mut all = monitor::enumerate().map_err(|e| e.to_string())?;
    all.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    Ok(all)
}

fn print_monitors() -> Result<(), String> {
    for (i, m) in monitors()?.iter().enumerate() {
        let r = m.rect;
        let main = if m.primary { " (principal)" } else { "" };
        println!("{}  {}x{} en ({}, {}){main}\n   {}", i + 1, r.width(), r.height(), r.left, r.top, m.device_id);
    }
    Ok(())
}

fn print_windows() -> Result<(), String> {
    let monitors = monitors()?;
    for w in window::list() {
        let n = monitors.iter().position(|m| m.handle == w.monitor).map_or("-".into(), |i| (i + 1).to_string());
        let admin = if w.elevated == Some(false) { "" } else { " [administrador]" };
        println!("monitor {n}  {:<24} {}{admin}", w.exe, w.title);
    }
    Ok(())
}

fn status() -> Result<(), String> {
    let text = Client::discover(&swap_config::home(), Duration::from_secs(2))
        .and_then(|c| c.get("/v1/state"))
        .map_err(|_| "SwapSkreen no está en marcha")?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&v["state"]).unwrap_or_default());
    Ok(())
}

fn run(game: Option<&str>, offer_game: bool) -> Result<(), String> {
    let home = swap_config::home();
    if Client::discover(&home, Duration::from_millis(300)).and_then(|c| c.get("/v1/health")).is_ok() {
        return Err("SwapSkreen ya está en marcha".into());
    }
    log::open(&home);
    let config = Config::load(&home)?;
    let all = monitors()?;
    let target = match config.general.target_monitor.as_str() {
        "" => all.into_iter().next(),
        id => all.into_iter().find(|m| m.device_id == id),
    }
    .ok_or("el monitor objetivo de config.toml no está conectado")?;
    app::run(app::Start { home, config, monitor: target, game: game.map(str::to_owned), offer_game })
}
