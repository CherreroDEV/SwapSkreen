use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Security::*;
use windows::Win32::System::Threading::*;
use windows::core::PWSTR;

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Acceso mínimo: no permite leer memoria ni modificar el proceso.
fn open(pid: u32) -> Option<Owned> {
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().map(Owned) }
}

/// Instante de creación. Junto al PID identifica un proceso aunque el PID se recicle.
pub fn started_at(pid: u32) -> Option<u64> {
    let p = open(pid)?;
    let (mut c, mut e, mut k, mut u) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetProcessTimes(p.0, &mut c, &mut e, &mut k, &mut u).ok()? };
    Some(((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
}

pub fn exe_name(pid: u32) -> Option<String> {
    let p = open(pid)?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).ok()?;
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    path.rsplit('\\').next().map(str::to_owned)
}

/// `None` si Windows no deja consultarlo; conviene tratarlo como elevado.
pub fn is_elevated(pid: u32) -> Option<bool> {
    let p = open(pid)?;
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(p.0, TOKEN_QUERY, &mut token).ok()? };
    let token = Owned(token);
    let mut info = TOKEN_ELEVATION::default();
    let mut len = 0;
    unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some(&mut info as *mut _ as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .ok()?;
    }
    Some(info.TokenIsElevated != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_own_process() {
        let me = std::process::id();
        assert!(started_at(me).unwrap() > 0);
        assert!(exe_name(me).unwrap().ends_with(".exe"));
        assert!(is_elevated(me).is_some());
    }

    #[test]
    fn missing_process_is_none() {
        assert_eq!(started_at(u32::MAX - 3), None);
        assert_eq!(is_elevated(u32::MAX - 3), None);
    }
}
