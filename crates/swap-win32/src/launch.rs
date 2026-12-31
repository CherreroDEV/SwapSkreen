//! Abrir un juego desde un `.exe`, un `.lnk` o un `.url` de Steam o similares, y reconocer su ventana.
use crate::process;
use crate::window::WindowInfo;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR, w};

/// Protocolos que abren un juego. Cualquier otro (webs, archivos, scripts) se rechaza.
const SCHEMES: [&str; 8] =
    ["steam", "com.epicgames.launcher", "uplay", "ubisoft", "origin2", "link2ea", "battlenet", "goggalaxy"];

/// Ventanas que aparecen al abrir un juego y no son el juego.
const NOT_GAMES: [&str; 22] = [
    "steam.exe", "steamwebhelper.exe", "gameoverlayui.exe", "epicgameslauncher.exe", "epicwebhelper.exe",
    "ubisoftconnect.exe", "upc.exe", "eadesktop.exe", "ealauncher.exe", "origin.exe", "battle.net.exe",
    "galaxyclient.exe", "launcher.exe", "rockstar games launcher.exe", "socialclubhelper.exe", "launcherpatcher.exe",
    "explorer.exe", "applicationframehost.exe", "easyanticheat.exe", "easyanticheat_eos.exe", "crashreportclient.exe",
    "unitycrashhandler64.exe",
];

/// Lo que se sabe del juego antes de abrirlo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    /// Ejecutable esperado, si se conoce.
    pub exe: Option<String>,
    /// Carpeta de instalación.
    pub dir: Option<PathBuf>,
    /// Programas intermedios que no son el juego.
    pub ignore: Vec<String>,
    /// Anchura mínima de la ventana del juego, en píxeles.
    pub min_width: i32,
}

fn com<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let out = f();
        if ok {
            CoUninitialize();
        }
        out
    }
}

pub fn inspect(path: &Path) -> Result<Target, String> {
    if !path.is_file() {
        return Err(format!("no existe {}", path.display()));
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let found = match extension(path).as_str() {
        "exe" => Target { dir: game_dir(path), ..Target::default() },
        "lnk" => {
            let (target, args) = com(|| read_link(path)).map_err(|e| format!("no se pudo leer el acceso directo: {e}"))?;
            match steam_id(&args) {
                Some(id) => Target { dir: steam_dir(id), ..Target::default() },
                None => Target { dir: target.as_deref().and_then(game_dir), ..Target::default() },
            }
        }
        "url" => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let url = url_of(&decode(&bytes))?;
            let dir = match steam_id(&url) {
                Some(id) => steam_dir(id),
                None => epic_app(&url).and_then(|app| epic_dir(&app)),
            };
            Target { dir, ..Target::default() }
        }
        _ => return Err("solo se admiten .exe, .lnk y .url".into()),
    };
    Ok(Target { name, ..found })
}

/// Lo abre como si hicieras doble clic. Puede tardar: conviene llamarlo desde otro hilo.
pub fn open(path: &Path) -> Result<(), String> {
    let (file, args) = if process::is_elevated(std::process::id()) == Some(true) {
        // El Explorador lo abre con tus permisos normales, no con los nuestros.
        (HSTRING::from("explorer.exe"), HSTRING::from(format!("\"{}\"", path.display())))
    } else {
        (HSTRING::from(path), HSTRING::new())
    };
    let dir = HSTRING::from(path.parent().unwrap_or(Path::new("")));
    com(|| unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: if args.is_empty() { PCWSTR::null() } else { PCWSTR(args.as_ptr()) },
            // Un acceso directo ya indica su carpeta de trabajo.
            lpDirectory: if extension(path) == "exe" { PCWSTR(dir.as_ptr()) } else { PCWSTR::null() },
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|e| format!("Windows no pudo abrirlo: {}", e.message()))
    })
}

/// Abre `exe` como administrador. Windows pide confirmación; bloquea hasta que se responde.
pub fn open_as_admin(exe: &Path, args: &str) -> Result<(), String> {
    let (file, args) = (HSTRING::from(exe), HSTRING::from(args));
    com(|| unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|e| e.message())
    })
}

fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

fn read_link(path: &Path) -> windows::core::Result<(Option<PathBuf>, String)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(path), STGM_READ)?;
        let (mut target, mut args) = ([0u16; 1024], [0u16; 1024]);
        // Los de aplicaciones de la Tienda no tienen destino en disco.
        let _ = link.GetPath(&mut target, std::ptr::null_mut(), 0);
        let _ = link.GetArguments(&mut args);
        let target = crate::monitor::from_wide(&target);
        Ok(((!target.is_empty()).then(|| target.into()), crate::monitor::from_wide(&args)))
    }
}

/// Algunos lanzadores guardan el `.url` en UTF-16.
fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xff, 0xfe, rest @ ..] => {
            let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            String::from_utf16_lossy(&units)
        }
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn url_of(text: &str) -> Result<String, String> {
    let url = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("URL="))
        .ok_or("el archivo .url no contiene ninguna dirección")?;
    let scheme = url.split_once(':').map_or("", |(s, _)| s).to_ascii_lowercase();
    if SCHEMES.contains(&scheme.as_str()) {
        Ok(url.into())
    } else {
        Err(format!("«{scheme}:» no es el protocolo de un lanzador de juegos conocido"))
    }
}

/// De `steam://rungameid/N`, `steam://run/N` o `-applaunch N`.
fn steam_id(text: &str) -> Option<u64> {
    let rest = ["steam://rungameid/", "steam://run/", "-applaunch "].iter().find_map(|p| text.split_once(p))?.1;
    rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

/// Valor de `"clave" "valor"` en los archivos de Steam.
fn vdf_values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |l| {
        let mut parts = l.split('"').skip(1).step_by(2);
        (parts.next()? == key).then(|| parts.next().map(|v| v.replace("\\\\", "\\")))?
    })
}

fn steam_dir(id: u64) -> Option<PathBuf> {
    let mut buf = [0u16; 512];
    let mut len = size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, w!("Software\\Valve\\Steam"), w!("SteamPath"), RRF_RT_REG_SZ, None,
            Some(buf.as_mut_ptr().cast()), Some(&mut len),
        )
        .ok()
        .ok()?;
    }
    steam_dir_in(&PathBuf::from(crate::monitor::from_wide(&buf)), id)
}

fn steam_dir_in(steam: &Path, id: u64) -> Option<PathBuf> {
    let index = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let libraries = vdf_values(&index, "path").map(PathBuf::from).chain([steam.to_owned()]);
    libraries.into_iter().find_map(|lib| {
        let apps = lib.join("steamapps");
        let manifest = std::fs::read_to_string(apps.join(format!("appmanifest_{id}.acf"))).ok()?;
        let dir = vdf_values(&manifest, "installdir").next()?;
        Some(apps.join("common").join(dir))
    })
}

fn epic_app(url: &str) -> Option<String> {
    let app = url.split_once("://apps/")?.1.split('?').next()?.replace("%3A", ":").replace("%3a", ":");
    app.rsplit(':').next().map(str::to_owned)
}

fn epic_dir(app: &str) -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("ProgramData")?).join("Epic/EpicGamesLauncher/Data/Manifests");
    std::fs::read_dir(root).ok()?.flatten().find_map(|f| {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(f.path()).ok()?).ok()?;
        (v["AppName"] == app).then(|| v["InstallLocation"].as_str().map(PathBuf::from))?
    })
}

/// Carpeta de un programa, salvo que sea de uso general: ahí cualquier ventana parecería el juego.
fn game_dir(exe: &Path) -> Option<PathBuf> {
    let name = exe.file_name()?.to_string_lossy().to_lowercase();
    let dir = exe.parent()?;
    let lower = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    let last = lower.rsplit('\\').next().unwrap_or("");
    let shared = dir.parent().is_none()
        || lower.contains("\\windows")
        || ["desktop", "escritorio", "downloads", "descargas", "documents", "games", "juegos", "program files", "program files (x86)"]
            .contains(&last)
        || std::env::var("USERPROFILE").is_ok_and(|h| h.eq_ignore_ascii_case(&dir.to_string_lossy()));
    (!shared && !NOT_GAMES.contains(&name.as_str())).then(|| dir.to_owned())
}

fn inside(path: &str, dir: &Path) -> bool {
    let norm = |s: &str| s.to_lowercase().replace('/', "\\");
    let dir = norm(&dir.to_string_lossy());
    norm(path).strip_prefix(dir.trim_end_matches('\\')).is_some_and(|r| r.starts_with('\\'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub index: usize,
    /// `false`: es una ventana nueva y grande, pero nada demuestra que sea el juego.
    pub sure: bool,
}

/// Busca la ventana del juego recién abierto entre las que van apareciendo.
pub struct Watch {
    target: Target,
    before: Vec<isize>,
    first_seen: HashMap<isize, u64>,
}

impl Watch {
    pub fn new(target: Target, now: &[WindowInfo]) -> Watch {
        Watch { target, before: now.iter().map(|w| w.window.hwnd).collect(), first_seen: HashMap::new() }
    }

    /// `path` da la ruta del programa dueño de cada ventana; `ignore`, programas de desarrollo.
    pub fn poll(
        &mut self,
        now: u64,
        windows: &[WindowInfo],
        monitor: isize,
        ignore: &[String],
        path: impl Fn(&WindowInfo) -> Option<String>,
    ) -> Option<Found> {
        let mut guess = None;
        for (index, w) in windows.iter().enumerate() {
            let exe = w.exe.to_lowercase();
            let big = |height| w.minimized || (w.rect.width() >= self.target.min_width && w.rect.height() >= height);
            let ignored = ignore.iter().chain(&self.target.ignore).any(|i| i.eq_ignore_ascii_case(&exe));
            if exe.is_empty() || NOT_GAMES.contains(&exe.as_str()) || ignored {
                continue;
            }
            let age = now.saturating_sub(*self.first_seen.entry(w.window.hwnd).or_insert(now));
            let known = self.target.exe.as_ref().is_some_and(|e| e.eq_ignore_ascii_case(&exe));
            let ours = known
                || self.target.dir.as_ref().is_some_and(|d| path(w).is_some_and(|p| inside(&p, d)));
            if ours && big(300) && age >= 1_000 {
                return Some(Found { index, sure: true });
            }
            let new = !self.before.contains(&w.window.hwnd) && w.monitor == monitor && w.class != "ConsoleWindowClass";
            if self.target.dir.is_none() && self.target.exe.is_none() && new && big(480) && age >= 3_000 {
                guess.get_or_insert(Found { index, sure: false });
            }
        }
        guess
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Rect;
    use crate::window::WindowRef;

    fn win(hwnd: isize, exe: &str, size: i32) -> WindowInfo {
        WindowInfo {
            window: WindowRef { hwnd, pid: 1, started_at: 1 },
            title: "t".into(),
            class: "c".into(),
            exe: exe.into(),
            monitor: 7,
            rect: Rect { left: 0, top: 0, right: size, bottom: size },
            minimized: false,
            companion: true, // un juego sin bordes no tiene botón de maximizar
            elevated: Some(false),
        }
    }

    #[test]
    fn only_game_launchers_are_allowed() {
        assert_eq!(url_of("[InternetShortcut]\r\nIconIndex=0\r\nURL=steam://rungameid/3240220\r\n").unwrap(), "steam://rungameid/3240220");
        assert!(url_of("URL=com.epicgames.launcher://apps/x?action=launch").is_ok());
        for bad in ["URL=https://example.com", "URL=file:///C:/x.bat", "URL=javascript:x", "URL=", "nada", "URL=C:\\x.exe"] {
            assert!(url_of(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_utf16_shortcuts() {
        let text = "[InternetShortcut]\r\nURL=steam://run/7\r\n";
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(url_of(&decode(&wide)).unwrap(), "steam://run/7");
        assert_eq!(url_of(&decode(text.as_bytes())).unwrap(), "steam://run/7");
    }

    #[test]
    fn reads_ids() {
        assert_eq!(steam_id("steam://rungameid/3240220"), Some(3240220));
        assert_eq!(steam_id("-silent -applaunch 42 -x"), Some(42));
        assert_eq!(steam_id("--processStart Discord.exe"), None);
        assert_eq!(epic_app("com.epicgames.launcher://apps/ns%3Aitem%3AFortnite?action=launch").as_deref(), Some("Fortnite"));
    }

    #[test]
    fn finds_steam_folder_in_any_library() {
        let root = std::env::temp_dir().join(format!("swapsteam-{}", std::process::id()));
        let lib = root.join("biblioteca");
        std::fs::create_dir_all(lib.join("steamapps")).unwrap();
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        let escaped = lib.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(root.join("steamapps/libraryfolders.vdf"), format!("\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{escaped}\"\n")).unwrap();
        std::fs::write(lib.join("steamapps/appmanifest_42.acf"), "\t\"appid\"\t\"42\"\n\t\"installdir\"\t\t\"Mi Juego\"\n").unwrap();
        assert_eq!(steam_dir_in(&root, 42), Some(lib.join("steamapps").join("common").join("Mi Juego")));
        assert_eq!(steam_dir_in(&root, 43), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shared_folders_prove_nothing() {
        assert!(game_dir(Path::new(r"C:\Games\Liftoff - Drones\Liftoff.exe")).is_some());
        for bad in [r"C:\Users\x\Desktop\Plutonium.exe", r"C:\a.exe", r"C:\Program Files (x86)\Steam\steam.exe", r"C:\Windows\System32\cmd.exe", r"C:\Games\a.exe"] {
            assert_eq!(game_dir(Path::new(bad)), None, "{bad}");
        }
        assert!(inside(r"c:\games\Sim\bin\sim.exe", Path::new("C:/Games/sim")));
        assert!(!inside(r"C:\Games\Sim2\sim.exe", Path::new(r"C:\Games\Sim")));
    }

    #[test]
    fn window_in_game_folder_wins() {
        let t = Target { dir: Some(r"C:\G\Sim".into()), ..Target::default() };
        let mut w = Watch::new(t, &[]);
        let list = [win(1, "steam.exe", 900), win(2, "otra.exe", 900), win(3, "sim.exe", 900)];
        let path = |w: &WindowInfo| Some(if w.exe == "otra.exe" { r"C:\x\otra.exe".into() } else { format!(r"C:\G\Sim\{}", w.exe) });
        assert_eq!(w.poll(0, &list, 7, &[], path), None, "puede ser una pantalla de carga");
        assert_eq!(w.poll(1_000, &list, 7, &[], path), Some(Found { index: 2, sure: true }));
        assert_eq!(w.poll(9_000, &list[..2], 7, &[], path), None, "con carpeta conocida no se adivina");
    }

    #[test]
    fn intermediate_windows_are_skipped() {
        let t = Target { ignore: vec!["Updater.exe".into()], min_width: 800, ..Target::default() };
        let mut w = Watch::new(t, &[]);
        let mut console = win(1, "boot.exe", 900);
        console.class = "ConsoleWindowClass".into();
        let list = [console, win(2, "updater.exe", 900), win(3, "chica.exe", 700), win(4, "juego.exe", 900)];
        w.poll(0, &list, 7, &[], |_| None);
        assert_eq!(w.poll(3_000, &list, 7, &[], |_| None).map(|f| f.index), Some(3));
    }

    #[test]
    fn guess_needs_a_new_big_lasting_window_on_target() {
        let old = win(1, "vieja.exe", 900);
        let mut w = Watch::new(Target::default(), std::slice::from_ref(&old));
        let mut other = win(4, "lejos.exe", 900);
        other.monitor = 8;
        let list = [old, win(2, "code.exe", 900), win(3, "aviso.exe", 200), other, win(5, "juego.exe", 900)];
        let ignore = ["Code.exe".to_string()];
        assert_eq!(w.poll(0, &list, 7, &ignore, |_| None), None);
        assert_eq!(w.poll(2_900, &list, 7, &ignore, |_| None), None);
        assert_eq!(w.poll(3_000, &list, 7, &ignore, |_| None), Some(Found { index: 4, sure: false }));
    }
}
