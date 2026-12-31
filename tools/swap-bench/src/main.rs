//! Prueba de la Fase 1. Toma el control del teclado y del foco mientras dura.
//!
//! `swap-bench [ciclos]`            prueba completa
//! `swap-bench [ciclos] --native`   sin tecla de pausa
//! `swap-bench [ciclos] --control`  sin esclusa y con un destello provocado: DEBE fallar
mod sampler;

use fake_game::{parse_rgb, qpc};
use std::path::Path;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::sleep;
use std::time::{Duration, Instant};
use swap_win32::airlock::Airlock;
use swap_win32::focus::{self, Rung};
use swap_win32::input::{KeyCombo, send_combo};
use swap_win32::switcher::{Pair, PauseStrategy, SwitchError};
use swap_win32::{monitor, window};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;

const GAME_RGB: &str = "103060";
const TERM_RGB: &str = "205030";
const VK_ESC: u32 = 0x1b;

static FOREGROUND: Mutex<Vec<(i64, isize)>> = Mutex::new(Vec::new());

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    FOREGROUND.lock().unwrap().push((qpc(), h.0 as isize));
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn wait_window(title: &str) -> Option<window::WindowInfo> {
    let start = Instant::now();
    while start.elapsed() < ms(15_000) {
        if let Some(w) = window::list().into_iter().find(|w| w.title == title) {
            return Some(w);
        }
        sleep(ms(100));
    }
    None
}

fn read_log(path: &Path) -> Vec<(i64, String, u32)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut p = l.split(' ');
            Some((p.next()?.parse().ok()?, p.next()?.to_owned(), p.next()?.parse().ok()?))
        })
        .collect()
}

fn percentile(v: &mut [u128], p: usize) -> u128 {
    v.sort_unstable();
    v.get((v.len().saturating_sub(1)) * p / 100).copied().unwrap_or(0)
}

fn main() {
    swap_win32::init_dpi();
    if std::env::args().any(|a| a == "--nudge") {
        // Proceso auxiliar: genera entrada ajena a cada orden, como haría el usuario.
        for _ in std::io::stdin().lines() {
            swap_win32::input::send_neutral();
            println!();
        }
        return;
    }
    let cycles: usize = std::env::args().nth(1).map_or(200, |a| a.parse().expect("número de ciclos"));
    let bin = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let dir = std::env::temp_dir().join(format!("swapbench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (game_log, term_log, end) = (dir.join("game.log"), dir.join("term.log"), dir.join("fin"));

    // Una ejecución anterior puede estar cerrándose todavía.
    let start = Instant::now();
    while window::list().iter().any(|w| w.title.starts_with("swapbench-")) && start.elapsed() < ms(5000) {
        sleep(ms(100));
    }
    let target = monitor::enumerate().unwrap().into_iter().find(|m| m.primary).unwrap();
    let r = target.rect;
    let mut game_proc = Command::new(bin.join("fake-game.exe"))
        .args([r.left, r.top, r.width(), r.height()].map(|n| n.to_string()))
        .arg(GAME_RGB)
        .arg(&game_log)
        .spawn()
        .expect("fake-game");
    Command::new("wt.exe")
        .args(["-w", "swapbench", "-M", "--pos", &format!("{},{}", r.left + 50, r.top + 50)])
        .args(["nt", "-p", "Git Bash"])
        .arg(bin.join("fake-term.exe"))
        .arg(TERM_RGB)
        .arg(&term_log)
        .arg(&end)
        .spawn()
        .expect("wt");
    let ok = match (wait_window("swapbench-term"), wait_window("swapbench-game")) {
        (Some(term), Some(game)) => {
            sleep(ms(1500)); // animación de apertura de la terminal
            let term = window::list().into_iter().find(|w| w.window == term.window).unwrap_or(term);
            match Pair::new(&term, &game, target) {
                Ok(pair) => measure(cycles, &pair, &game_log, &term_log),
                Err(e) => {
                    println!("no se puede empezar: {e}");
                    false
                }
            }
        }
        _ => {
            println!("no aparecieron las ventanas de prueba");
            false
        }
    };
    std::fs::write(&end, "").unwrap();
    let _ = game_proc.kill();
    let _ = game_proc.wait();
    println!("registros: {}", dir.display());
    std::process::exit(if ok { 0 } else { 1 });
}

/// Lo que haría una implementación ingenua: sirve para comprobar que el banco detecta fallos.
fn naive_return(dev: isize, noise: &KeyCombo, r: monitor::Rect) {
    let bin = std::env::current_exe().unwrap().with_file_name("fake-game.exe");
    let mut flash = Command::new(bin)
        .args([r.left, r.top, r.width(), r.height()].map(|n| n.to_string()))
        .args(["C000C0", "NUL"])
        .spawn()
        .unwrap();
    sleep(ms(250));
    let _ = flash.kill();
    let _ = flash.wait();
    if focus::bring_to_front(dev, false).is_ok() {
        send_combo(noise, ms(40));
    }
    sleep(ms(100));
}

#[allow(clippy::zombie_processes)] // Solo queda sin recoger si el banco aborta.
fn measure(cycles: usize, pair: &Pair, game_log: &Path, term_log: &Path) -> bool {
    let (dev, game) = (pair.dev.hwnd, pair.game.hwnd);
    let airlock = Airlock::new().expect("esclusa");
    let lock = airlock.hwnd();
    let pause = PauseStrategy::Key { combo: KeyCombo::parse("Esc").unwrap(), hold: ms(50), delay: ms(120) };
    let noise = KeyCombo::parse("X").unwrap();
    let flag = |f: &str| std::env::args().any(|a| a == f);
    let (control, native) = (flag("--control"), flag("--native"));
    let pause = if native { PauseStrategy::Native } else { pause };
    let mut nudger = Command::new(std::env::current_exe().unwrap())
        .arg("--nudge")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("auxiliar");
    let mut to_nudger = nudger.stdin.take().unwrap();
    let mut from_nudger = BufReader::new(nudger.stdout.take().unwrap());
    let mut nudge = || {
        let mut line = String::new();
        writeln!(to_nudger).unwrap();
        from_nudger.read_line(&mut line).unwrap();
    };

    if let Err(e) = focus::bring_to_front(dev, true) {
        println!("no se pudo enfocar la terminal: {e}");
        return false;
    }
    sleep(ms(500));

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0,
            WINEVENT_OUTOFCONTEXT,
        );
        let _ = tx.send(!hook.is_invalid());
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    });
    let hooked = rx.recv().unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let (s, m) = (stop.clone(), pair.monitor.handle);
    let sampler = std::thread::spawn(move || sampler::watch(m, [parse_rgb(GAME_RGB), parse_rgb(TERM_RGB)], s));
    let outside = window::snapshot_outside(pair.monitor.handle);

    let (mut good, mut done, mut absorbed, mut injected) = (0, 0, 0, 0);
    let mut spans = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut rungs: [Vec<Rung>; 3] = Default::default();
    let (mut t_go, mut t_back) = (Vec::new(), Vec::new());
    let started = Instant::now();
    for i in 0..cycles {
        done += 1;
        nudge();
        let t = Instant::now();
        let go = pair.to_game();
        t_go.push(t.elapsed().as_millis());
        sleep(ms(60));
        let from = qpc();
        nudge();
        if control {
            let _ = go;
            naive_return(dev, &noise, pair.monitor.rect);
            continue;
        }
        let back = go.and_then(|go| {
            std::thread::scope(|scope| {
                let presser = scope.spawn(|| {
                    if i % 2 == 0 {
                        // Pulsación nueva mientras la esclusa tiene el foco.
                        let t = Instant::now();
                        while window::foreground() != lock && t.elapsed() < ms(2000) {
                            sleep(ms(1));
                        }
                        sleep(ms((i as u64 * 37) % 200));
                        window::foreground() == lock && send_combo(&noise, ms(40))
                    } else {
                        // Tecla del juego que sigue pulsada al entrar en la esclusa.
                        sleep(ms(140));
                        window::foreground() == game && send_combo(&noise, ms(120))
                    }
                });
                let t = Instant::now();
                let back = pair.to_dev(&pause, &airlock);
                t_back.push(t.elapsed().as_millis());
                injected += presser.join().unwrap() as u32;
                back.map(|b| (go, b))
            })
        });
        match back {
            Ok((go, b)) => {
                good += 1;
                absorbed += b.calm.absorbed;
                spans.push((from, qpc()));
                rungs[0].push(go);
                rungs[1].push(b.to_airlock);
                rungs[2].push(b.to_dev);
            }
            Err(e) => {
                errors.push(format!("ciclo {i}: {e}"));
                let front = window::foreground();
                if e == SwitchError::UserMoved && ![dev, game, lock, 0].contains(&front) {
                    println!("interrumpido: hay otra ventana en primer plano ({})", window::class(front));
                    break;
                }
                if errors.len() > 5 {
                    println!("demasiados fallos, se detiene");
                    break;
                }
                let _ = focus::bring_to_front(dev, false);
            }
        }
        sleep(ms(60));
    }
    let elapsed = started.elapsed();
    let inside = window::snapshot_outside(pair.monitor.handle);
    sleep(ms(200));
    stop.store(true, Ordering::Relaxed);
    let frames = sampler.join().unwrap();

    let log = read_log(game_log);
    let paused = spans
        .iter()
        .filter(|(a, b)| {
            let first = |ev: &str, v: u32| {
                log.iter().find(|(t, e, x)| t >= a && t <= b && e == ev && *x == v).map(|l| l.0)
            };
            matches!((first("down", VK_ESC), first("blur", 0)), (Some(k), Some(bl)) if k < bl)
        })
        .count();
    let leaked = read_log(term_log).iter().filter(|(_, e, _)| e == "down").count();
    let fg = FOREGROUND.lock().unwrap();
    let foreign_fg: Vec<_> = fg.iter().filter(|(_, h)| ![dev, game, lock].contains(h)).collect();

    println!("ciclos: {good}/{done} correctos de {cycles} pedidos, {:.0} s", elapsed.as_secs_f32());
    for (name, v) in ["Terminal → Juego", "Juego → Esclusa", "Esclusa → Terminal"].iter().zip(&rungs) {
        let count = |r| v.iter().filter(|x| **x == r).count();
        println!(
            "  {name}: directo {}, entrada neutra {}, hilo {}, ya delante {}",
            count(Rung::Direct), count(Rung::NeutralInput), count(Rung::AttachThread), count(Rung::AlreadyFront)
        );
    }
    println!("ida ms: mediana {} máx {}", percentile(&mut t_go, 50), percentile(&mut t_go, 100));
    println!("vuelta ms: mediana {} máx {}", percentile(&mut t_back, 50), percentile(&mut t_back, 100));
    println!("pausa recibida antes de perder el foco: {paused}/{}", spans.len());
    println!("teclas enviadas durante el cambio: {injected}; absorbidas: {absorbed}; llegadas a la terminal: {leaked}");
    println!("cambios de foco observados: {} (gancho activo: {hooked}); a ventanas ajenas: {}", fg.len(), foreign_fg.len());
    for (_, h) in foreign_fg.iter().take(5) {
        println!("  ajena: {}", window::class(*h));
    }
    println!("ventanas fuera del monitor objetivo: {} antes, idénticas después: {}", outside.len(), outside == inside);
    if outside != inside {
        for w in outside.iter().filter(|w| !inside.contains(w)).chain(inside.iter().filter(|w| !outside.contains(w))) {
            println!("  cambió: {} {:?} minimizada={}", window::class(w.0), w.1, w.2);
        }
    }
    for e in &errors {
        println!("  {e}");
    }
    let clean = match frames {
        Ok(f) => {
            println!(
                "fotogramas: {} vistos, {} no leídos, {} reinicios; con juego {}, con terminal {}; puntos ajenos {}",
                f.seen, f.missed, f.restarts, f.hits[0], f.hits[1], f.foreign.len()
            );
            for (t, x, y, c) in f.foreign.iter().take(12) {
                println!("  qpc {t} ({x},{y}) {c:?}");
            }
            f.foreign.is_empty() && f.hits.iter().all(|&h| h > 0)
        }
        Err(e) => {
            println!("no se pudo observar la pantalla: {e}");
            false
        }
    };
    let _ = nudger.kill();
    let _ = nudger.wait();
    good == cycles && (native || paused == good) && leaked == 0 && injected > 0 && foreign_fg.is_empty() && outside == inside && clean && hooked
}
