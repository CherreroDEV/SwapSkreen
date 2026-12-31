//! Arranque con Windows por la clave `Run` del usuario: sin administrador y visible en
//! Configuración → Aplicaciones → Inicio.
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Aquí anota Windows lo que el usuario desactiva desde Configuración o el Administrador de tareas.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");

pub const NAME: &str = "SwapSkreen";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    On,
    /// Apunta a otra carpeta: se movió o hay otra copia.
    Elsewhere(String),
    /// Está dado de alta, pero el usuario lo desactivó en Windows.
    BlockedByWindows,
}

fn command(exe: &Path) -> String {
    format!("\"{}\" --startup", exe.display())
}

fn read(key: PCWSTR, name: &str, kind: REG_ROUTINE_FLAGS, buf: &mut [u8]) -> Option<usize> {
    let mut len = buf.len() as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, &HSTRING::from(name), kind, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
    };
    r.is_ok().then_some(len as usize)
}

fn remove(key: PCWSTR, name: &str) -> Result<(), String> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, &HSTRING::from(name)) } {
        WIN32_ERROR(0) | ERROR_FILE_NOT_FOUND => Ok(()),
        e => Err(e.to_hresult().message()),
    }
}

pub fn status(name: &str, exe: &Path) -> Status {
    let mut buf = [0u8; 2048];
    let Some(n) = read(RUN, name, RRF_RT_REG_SZ, &mut buf) else { return Status::Off };
    let wide: Vec<u16> = buf[..n].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    let now = crate::monitor::from_wide(&wide);
    if !now.eq_ignore_ascii_case(&command(exe)) {
        return Status::Elsewhere(now);
    }
    let mut flag = [0u8; 64];
    // Un primer byte impar significa desactivado.
    match read(APPROVED, name, RRF_RT_REG_BINARY, &mut flag) {
        Some(n) if n > 0 && flag[0] & 1 == 1 => Status::BlockedByWindows,
        _ => Status::On,
    }
}

/// Alta o baja. La baja no deja nada en el registro.
pub fn set(name: &str, exe: &Path, on: bool) -> Result<(), String> {
    if !on {
        remove(RUN, name)?;
        return remove(APPROVED, name);
    }
    if !exe.is_file() {
        return Err(format!("no existe {}", exe.display()));
    }
    let value: Vec<u16> = command(exe).encode_utf16().chain([0]).collect();
    let r = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN, &HSTRING::from(name), REG_SZ.0, Some(value.as_ptr().cast()), (value.len() * 2) as u32)
    };
    r.ok().map_err(|e| e.message())?;
    // Volver a activarlo aquí es la decisión más reciente del usuario.
    remove(APPROVED, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_off_leaves_nothing_behind() {
        // Nombre propio: no toca el arranque real.
        let name = format!("SwapSkreenTest{}", std::process::id());
        let me = std::env::current_exe().unwrap();
        assert_eq!(status(&name, &me), Status::Off);
        set(&name, &me, true).unwrap();
        assert_eq!(status(&name, &me), Status::On);
        assert!(matches!(status(&name, Path::new("C:\\otra\\swapskreenw.exe")), Status::Elsewhere(c) if c.ends_with("--startup")));
        let off = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, APPROVED, &HSTRING::from(&name), REG_BINARY.0, Some(off.as_ptr().cast()), 12).ok().unwrap();
        }
        assert_eq!(status(&name, &me), Status::BlockedByWindows);
        set(&name, &me, true).unwrap();
        assert_eq!(status(&name, &me), Status::On);
        set(&name, &me, false).unwrap();
        assert_eq!(status(&name, &me), Status::Off);
        assert_eq!(read(APPROVED, &name, RRF_RT_REG_BINARY, &mut [0; 64]), None);
        set(&name, &me, false).unwrap();
        assert!(set(&name, Path::new("C:\\no\\existe.exe"), true).is_err());
    }
}
