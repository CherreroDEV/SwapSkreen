//! SwapSkreen, Fase 2: motor adaptativo sin interfaz gráfica. El HUD llega en la Fase 3.
mod app;
mod binder;
mod hooks;
mod workers;

use std::time::Duration;
use swap_config::Config;
use swap_ipc::Client;
use swap_win32::monitor::{self, Monitor};
use swap_win32::window;

const USAGE: &str = "Uso:
  swapskreen run [--game <texto>]     vigila a los agentes y cambia de ventana
  swapskreen status                   estado de la instancia en marcha
  swapskreen monitors | windows       lista monitores o ventanas
  swapskreen hooks diff <claude|codex>
  swapskreen hooks install <claude|codex> --yes
  swapskreen hooks uninstall <claude|codex> [--yes]

<texto> es parte del título o el nombre del .exe. Sin --game se usa la lista [[games]] de
%USERPROFILE%\\.swapskreen\\config.toml";

fn main() {
    swap_win32::init_dpi();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["monitors"] => print_monitors(),
        ["windows"] => print_windows(),
        ["status"] => status(),
        ["run"] => run(None),
        ["run", "--game", text] => run(Some(text)),
        ["hooks", ref rest @ ..] => hooks::command(rest).unwrap_or_else(|| Err(USAGE.into())),
        _ => Err(USAGE.into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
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

fn run(game: Option<&str>) -> Result<(), String> {
    let home = swap_config::home();
    if Client::discover(&home, Duration::from_millis(300)).and_then(|c| c.get("/v1/health")).is_ok() {
        return Err("SwapSkreen ya está en marcha".into());
    }
    let config = Config::load(&home)?;
    let all = monitors()?;
    let target = match config.general.target_monitor.as_str() {
        "" => all.into_iter().next(),
        id => all.into_iter().find(|m| m.device_id == id),
    }
    .ok_or("el monitor objetivo de config.toml no está conectado")?;
    app::run(home, config, target, game.map(str::to_owned))
}
