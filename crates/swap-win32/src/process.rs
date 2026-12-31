use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Security::*;
use windows::Win32::System::Threading::*;
use windows::core::PWSTR;

pub(crate) struct Owned(pub HANDLE);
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
    path(pid)?.rsplit('\\').next().map(str::to_owned)
}

pub fn path(pid: u32) -> Option<String> {
    let p = open(pid)?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).ok()?;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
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

/// Avisa una vez, desde otro hilo, cuando termina el proceso. No consume CPU mientras espera.
pub fn on_exit(pid: u32, notify: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let h = Owned(h);
                WaitForSingleObject(h.0, INFINITE);
            } else if started_at(pid).is_some() {
                return; // existe, pero no se deja vigilar
            }
        }
        notify();
    });
}

/// Procesos padre, del más cercano al más lejano, con el nombre de su ejecutable.
pub fn ancestors(pid: u32) -> Vec<(u32, String)> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut parents = std::collections::HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
        let snap = Owned(snap);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap.0, &mut e).is_ok();
        while more {
            parents.insert(e.th32ProcessID, (e.th32ParentProcessID, crate::monitor::from_wide(&e.szExeFile)));
            more = Process32NextW(snap.0, &mut e).is_ok();
        }
    }
    let mut out = Vec::new();
    let (mut child, mut born) = (pid, started_at(pid).unwrap_or(u64::MAX));
    while let Some(parent) = parents.get(&child).map(|p| p.0).filter(|p| *p != 0) {
        // Un «padre» más joven que su hijo es otro proceso que heredó el PID.
        let Some((_, name)) = parents.get(&parent) else { break };
        let start = started_at(parent).unwrap_or(0);
        if start > born || out.len() > 32 {
            break;
        }
        out.push((parent, name.clone()));
        (child, born) = (parent, start.max(1));
    }
    out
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
    fn own_parent_is_first_ancestor() {
        let a = ancestors(std::process::id());
        assert!(a[0].1.to_lowercase().contains("cargo"), "{a:?}");
    }

    #[test]
    fn missing_process_is_none() {
        assert_eq!(started_at(u32::MAX - 3), None);
        assert_eq!(is_elevated(u32::MAX - 3), None);
    }
}
