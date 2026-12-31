//! Congelar un juego sin pausa propia. Siempre con un vigilante: si SwapSkreen muere, el juego sigue.
//!
//! El vigilante es otro proceso que espera en una tubería. Windows la cierra pase lo que pase con
//! SwapSkreen, y entonces él reanuda el juego. Se crea antes de congelar nada.
use crate::process::{Owned, started_at};
use crate::window::WindowRef;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::*;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

/// Solo permiso para congelar y reanudar: ni leer ni escribir su memoria.
fn open(pid: u32, started: u64) -> Option<Owned> {
    let h = unsafe { OpenProcess(PROCESS_SUSPEND_RESUME | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok() }?;
    (started_at(pid) == Some(started)).then_some(Owned(h))
}

fn thaw(pid: u32, started: u64) -> bool {
    open(pid, started).is_none_or(|h| unsafe { NtResumeProcess(h.0) } >= 0)
}

pub struct Frozen {
    pub game: WindowRef,
    guard: Child,
    pipe: Option<ChildStdin>,
    marker: PathBuf,
}

impl Frozen {
    /// `guard_exe` debe llamar a [`guard`] cuando reciba `--guard <pid> <inicio>`.
    pub fn new(game: WindowRef, guard_exe: &Path, home: &Path) -> Result<Frozen, String> {
        if game.pid == std::process::id() || started_at(game.pid) != Some(game.started_at) {
            return Err("el juego ya no está abierto".into());
        }
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        let mut guard = Command::new(guard_exe)
            .args(["--guard", &game.pid.to_string(), &game.started_at.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
            .spawn()
            .map_err(|e| format!("no se pudo abrir el vigilante: {e}"))?;
        let mut ready = String::new();
        let _ = BufReader::new(guard.stdout.take().expect("tubería")).read_line(&mut ready);
        let pipe = guard.stdin.take();
        let marker = home.join("suspended.txt");
        // Desde aquí, cualquier salida anticipada reanuda y despide al vigilante.
        let frozen = Frozen { game, guard, pipe, marker };
        if ready.trim() != "ok" {
            return Err("el vigilante no puede acceder al juego; no se congela".into());
        }
        // Segunda red: si también muere el vigilante, lo arregla el próximo arranque.
        std::fs::write(&frozen.marker, format!("{} {}", game.pid, game.started_at)).map_err(|e| e.to_string())?;
        let h = open(game.pid, game.started_at).ok_or("Windows no permite congelar este juego")?;
        if unsafe { NtSuspendProcess(h.0) } < 0 {
            return Err("Windows no permite congelar este juego".into());
        }
        Ok(frozen)
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        let ok = thaw(self.game.pid, self.game.started_at);
        if let Some(mut p) = self.pipe.take() {
            // Sin este mensaje, el vigilante lo intenta él.
            if ok {
                let _ = p.write_all(b"fin\n");
            }
        }
        let _ = self.guard.wait();
        let _ = std::fs::remove_file(&self.marker);
    }
}

/// Cuerpo del proceso vigilante. Vuelve cuando el juego ya no puede quedarse congelado.
pub fn guard(pid: u32, started: u64) {
    if open(pid, started).is_none() {
        return;
    }
    let mut out = std::io::stdout();
    if writeln!(out, "ok").and_then(|_| out.flush()).is_err() {
        return;
    }
    let mut last = String::new();
    let _ = std::io::stdin().read_to_string(&mut last);
    if last.trim() != "fin" {
        thaw(pid, started);
    }
}

/// Al arrancar: reanuda un juego que una ejecución anterior dejó congelado.
pub fn recover(home: &Path) -> bool {
    let marker = home.join("suspended.txt");
    let Ok(text) = std::fs::read_to_string(&marker) else { return false };
    let _ = std::fs::remove_file(&marker);
    let mut n = text.split_whitespace();
    match (n.next().and_then(|t| t.parse().ok()), n.next().and_then(|t| t.parse().ok())) {
        (Some(pid), Some(started)) if started_at(pid) == Some(started) => thaw(pid, started),
        _ => false,
    }
}

/// Nombre del anti-cheat instalado junto al juego, si se reconoce alguno. No verlo no garantiza nada.
pub fn anti_cheat(exe: &Path) -> Option<&'static str> {
    const KNOWN: [(&str, &str); 7] = [
        ("easyanticheat", "Easy Anti-Cheat"),
        ("battleye", "BattlEye"),
        ("eaanticheat", "EA AntiCheat"),
        ("start_protected_game", "Easy Anti-Cheat"),
        ("vanguard", "Vanguard"),
        ("nprotect", "nProtect"),
        ("punkbuster", "PunkBuster"),
    ];
    // Unreal guarda el programa varios niveles por debajo de la carpeta del juego.
    exe.ancestors().skip(1).take(4).filter(|d| d.parent().is_some_and(|p| p.parent().is_some())).find_map(|dir| {
        std::fs::read_dir(dir).ok()?.flatten().find_map(|f| {
            let name = f.file_name().to_string_lossy().to_lowercase();
            KNOWN.iter().find(|(k, _)| name.starts_with(k)).map(|(_, n)| *n)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_anti_cheat_above_the_exe() {
        let root = std::env::temp_dir().join(format!("swapac-{}", std::process::id()));
        let bin = root.join("Juego/Binaries/Win64");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(anti_cheat(&bin.join("a.exe")), None);
        std::fs::create_dir_all(root.join("Juego/EasyAntiCheat")).unwrap();
        assert_eq!(anti_cheat(&bin.join("a.exe")), Some("Easy Anti-Cheat"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_itself_and_recycled_pids() {
        let me = std::process::id();
        let own = WindowRef { hwnd: 0, pid: me, started_at: started_at(me).unwrap() };
        assert!(Frozen::new(own, Path::new("x"), Path::new("x")).is_err());
        assert!(open(me, 1).is_none());
    }
}
