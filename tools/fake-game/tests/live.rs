//! Casos de fallo con ventanas reales. Toman el foco unos segundos:
//! `cargo test -p fake-game --test live -- --ignored --test-threads=1`
use std::path::PathBuf;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};
use swap_win32::airlock::Airlock;
use swap_win32::focus;
use swap_win32::input::{KeyCombo, send_combo};
use swap_win32::monitor;
use swap_win32::switcher::{Pair, PauseStrategy, SwitchError};
use swap_win32::window::{self, WindowInfo};

struct Fake {
    child: Child,
    info: WindowInfo,
    log: PathBuf,
}

impl Fake {
    #[allow(clippy::zombie_processes)] // `Drop` lo recoge; si falla antes, la prueba ya ha fallado.
    fn start(name: &str, x: i32) -> Fake {
        let log = std::env::temp_dir().join(format!("swap-live-{}-{name}.log", std::process::id()));
        let child = Command::new(env!("CARGO_BIN_EXE_fake-game"))
            .args([&x.to_string(), "300", "300", "200", "404040"])
            .arg(&log)
            .spawn()
            .unwrap();
        let start = Instant::now();
        loop {
            if let Some(info) = window::list().into_iter().find(|w| w.window.pid == child.id()) {
                return Fake { child, info, log };
            }
            assert!(start.elapsed() < Duration::from_secs(5), "no apareció la ventana");
            sleep(Duration::from_millis(20));
        }
    }

    fn keys(&self) -> usize {
        std::fs::read_to_string(&self.log).unwrap().lines().filter(|l| l.contains(" down ")).count()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.log);
    }
}

fn setup() -> (Fake, Fake, Pair, Airlock, PauseStrategy) {
    swap_win32::init_dpi();
    let target = monitor::enumerate().unwrap().into_iter().find(|m| m.primary).unwrap();
    let (dev, game) = (Fake::start("dev", 200), Fake::start("game", 600));
    let pair = Pair::new(&dev.info, &game.info, target).unwrap();
    let pause = PauseStrategy::Key {
        combo: KeyCombo::parse("F9").unwrap(),
        hold: Duration::from_millis(30),
        delay: Duration::from_millis(60),
    };
    (dev, game, pair, Airlock::new().unwrap(), pause)
}

#[test]
#[ignore = "toma el foco"]
fn closed_game_is_reported_and_never_focused() {
    let (_dev, mut game, pair, airlock, pause) = setup();
    game.child.kill().unwrap();
    game.child.wait().unwrap();
    assert_eq!(pair.to_game().unwrap_err(), SwitchError::GameGone);
    assert_eq!(pair.to_dev(&pause, &airlock).unwrap_err(), SwitchError::GameGone);
}

#[test]
#[ignore = "toma el foco"]
fn user_elsewhere_cancels_without_typing() {
    let (dev, game, pair, airlock, pause) = setup();
    focus::bring_to_front(dev.info.window.hwnd, true).unwrap();
    assert_eq!(pair.to_dev(&pause, &airlock).unwrap_err(), SwitchError::UserMoved);
    assert_eq!((dev.keys(), game.keys()), (0, 0));
    assert_eq!(window::foreground(), dev.info.window.hwnd);
}

#[test]
#[ignore = "toma el foco"]
fn held_modifier_cancels_before_the_pause_key() {
    let (_dev, game, pair, airlock, pause) = setup();
    pair.to_game().unwrap();
    let holder = std::thread::spawn(|| {
        send_combo(&KeyCombo::parse("Shift+X").unwrap(), Duration::from_millis(2200));
    });
    sleep(Duration::from_millis(150));
    assert_eq!(pair.to_dev(&pause, &airlock).unwrap_err(), SwitchError::KeysHeld);
    holder.join().unwrap();
    // Solo Shift y X; F9 no llegó a enviarse.
    assert_eq!(game.keys(), 2);
}

#[test]
#[ignore = "toma el foco"]
fn user_leaving_the_airlock_is_respected() {
    let (dev, game, pair, airlock, pause) = setup();
    pair.to_game().unwrap();
    let (lock, other) = (airlock.hwnd(), game.info.window.hwnd);
    let user = std::thread::spawn(move || {
        let start = Instant::now();
        while window::foreground() != lock && start.elapsed() < Duration::from_secs(2) {
            sleep(Duration::from_millis(1));
        }
        // Una persona no reacciona en el mismo milisegundo en que entra la esclusa.
        sleep(Duration::from_millis(50));
        focus::bring_to_front(other, false).unwrap();
    });
    assert_eq!(pair.to_dev(&pause, &airlock).unwrap_err(), SwitchError::UserMoved);
    user.join().unwrap();
    assert_eq!(window::foreground(), other);
    assert_eq!(dev.keys(), 0);
}
