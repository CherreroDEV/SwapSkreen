//! Registro compartido por las ventanas de prueba: `<qpc> <suceso> <valor>` por línea.
use std::fs::File;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

static LOG: OnceLock<Mutex<File>> = OnceLock::new();

/// Reloj común a todos los procesos.
pub fn qpc() -> i64 {
    let mut t = 0;
    unsafe {
        let _ = windows::Win32::System::Performance::QueryPerformanceCounter(&mut t);
    }
    t
}

pub fn open_log(path: &str) {
    let _ = LOG.set(Mutex::new(File::create(path).expect("no se pudo crear el registro")));
}

pub fn log(event: &str, value: u32) {
    if let Some(f) = LOG.get() {
        let _ = writeln!(f.lock().unwrap(), "{} {event} {value}", qpc());
    }
}

pub fn parse_rgb(hex: &str) -> [u8; 3] {
    let v = u32::from_str_radix(hex, 16).expect("color RRGGBB");
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}
