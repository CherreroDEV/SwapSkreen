//! Mensajes en la consola, si la hay, y en `logs\swapskreen.log`. Solo metadatos, nunca contenido.
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use windows::Win32::System::SystemInformation::GetLocalTime;

static FILE: OnceLock<Mutex<File>> = OnceLock::new();
const MAX: u64 = 1024 * 1024;

pub fn open(home: &Path) {
    let dir = home.join("logs");
    let path = dir.join("swapskreen.log");
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX) {
        let _ = std::fs::rename(&path, dir.join("swapskreen.old.log"));
    }
    if let Ok(f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = FILE.set(Mutex::new(f));
    }
}

pub fn line(text: std::fmt::Arguments) {
    // Sin consola, `println!` falla en silencio o entra en pánico según el identificador heredado.
    let _ = writeln!(std::io::stdout(), "{text}");
    if let Some(f) = FILE.get() {
        let t = unsafe { GetLocalTime() };
        let stamp = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        let _ = writeln!(f.lock().unwrap(), "{stamp}  {text}");
    }
}

macro_rules! log {
    ($($t:tt)*) => { $crate::log::line(format_args!($($t)*)) };
}
pub(crate) use log;
