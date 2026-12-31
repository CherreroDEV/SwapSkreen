//! Ejecutable de la Fase 1: cambio manual con atajos globales. El HUD llega en la Fase 3.
use std::time::Duration;
use swap_win32::airlock::Airlock;
use swap_win32::input::KeyCombo;
use swap_win32::monitor::{self, Monitor};
use swap_win32::switcher::{Pair, PauseStrategy};
use swap_win32::window::{self, WindowInfo};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

const USAGE: &str = "Uso:
  swapskreen monitors
  swapskreen windows
  swapskreen run --dev <texto> --game <texto> [--monitor <n>] [--pause <tecla|native|none>]

<texto> es parte del título o del nombre del .exe. --monitor usa el número de `monitors` (1 por defecto).
Atajos durante `run`: Ctrl+Alt+G va al juego, Ctrl+Alt+N vuelve a desarrollo. Ctrl+C sale.";

fn main() {
    swap_win32::init_dpi();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("monitors") => print_monitors(),
        Some("windows") => print_windows(),
        Some("run") => run(&args[1..]),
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
        println!("{}  {}x{} en ({}, {}){main}", i + 1, r.width(), r.height(), r.left, r.top);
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

fn find<'a>(all: &'a [WindowInfo], text: &str) -> Result<&'a WindowInfo, String> {
    let needle = text.to_lowercase();
    let hits: Vec<_> = all
        .iter()
        .filter(|w| w.title.to_lowercase().contains(&needle) || w.exe.to_lowercase().contains(&needle))
        .collect();
    match hits[..] {
        [one] => Ok(one),
        [] => Err(format!("ninguna ventana coincide con {text:?}")),
        _ => {
            let names: Vec<_> = hits.iter().map(|w| format!("  {} — {}", w.exe, w.title)).collect();
            Err(format!("{text:?} coincide con varias ventanas:\n{}", names.join("\n")))
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let (mut dev, mut game, mut number, mut pause) = (None, None, 1usize, "Esc".to_string());
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or(USAGE)?.clone();
        match flag.as_str() {
            "--dev" => dev = Some(value),
            "--game" => game = Some(value),
            "--monitor" => number = value.parse().map_err(|_| "número de monitor no válido")?,
            "--pause" => pause = value,
            _ => return Err(USAGE.into()),
        }
    }
    let target = monitors()?
        .into_iter()
        .nth(number.wrapping_sub(1))
        .ok_or("ese monitor no existe")?;
    let pause = match pause.as_str() {
        "native" => PauseStrategy::Native,
        "none" => PauseStrategy::None,
        key => PauseStrategy::Key {
            combo: KeyCombo::parse(key)?,
            hold: Duration::from_millis(50),
            delay: Duration::from_millis(120),
        },
    };
    let all = window::list();
    let (dev, game) = (find(&all, &dev.ok_or(USAGE)?)?, find(&all, &game.ok_or(USAGE)?)?);
    let pair = Pair::new(dev, game, target).map_err(|e| e.to_string())?;
    let airlock = Airlock::new().map_err(|e| e.to_string())?;

    const TO_GAME: i32 = 1;
    const TO_DEV: i32 = 2;
    for (id, key, name) in [(TO_GAME, VK_G, "Ctrl+Alt+G"), (TO_DEV, VK_N, "Ctrl+Alt+N")] {
        unsafe { RegisterHotKey(None, id, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, key.0 as u32) }
            .map_err(|_| format!("{name} ya lo usa otro programa"))?;
    }
    println!("Dev: {}\nJuego: {}\nListo.", dev.title, game.title);

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        if msg.message != WM_HOTKEY {
            continue;
        }
        let outcome = match msg.wParam.0 as i32 {
            TO_GAME => pair.to_game().map(|r| format!("al juego ({r:?})")),
            _ => pair
                .to_dev(&pause, &airlock)
                .map(|r| format!("a desarrollo ({:?}, {:?}); {} teclas absorbidas", r.to_airlock, r.to_dev, r.calm.absorbed)),
        };
        match outcome {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("{e}"),
        }
    }
    Ok(())
}
