//! Panel de ajustes. Proceso aparte: habla con SwapSkreen por el IPC local y desaparece al cerrarlo.
//! El token nunca llega a la página web; solo lo usa este lado.
#![windows_subsystem = "windows"]

use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::Duration;
use swap_ipc::{Client, ClientError};
use swap_win32::{monitor, process, suspend, window};
use tauri::{WebviewUrl, WebviewWindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR};

const TITLE: &str = "SwapSkreen · Ajustes";

/// Lo que ve la página: `field` señala el campo que hay que corregir.
fn call(f: impl FnOnce(&Client) -> Result<String, ClientError>) -> Result<Value, Value> {
    let result = Client::discover(&swap_config::home(), Duration::from_secs(4)).and_then(|c| f(&c));
    match result {
        Ok(text) => Ok(serde_json::from_str(&text).unwrap_or(Value::Null)),
        Err(ClientError::NotRunning) => Err(json!({ "status": 0, "error": "SwapSkreen no está en marcha" })),
        Err(ClientError::Status(status, body)) => {
            let mut v: Value = serde_json::from_str(&body).unwrap_or_else(|_| json!({ "error": body }));
            v["status"] = status.into();
            Err(v)
        }
    }
}

fn sibling(name: &str) -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(name)
}

#[tauri::command(async)]
fn get_config() -> Result<Value, Value> {
    call(|c| c.get("/v1/config"))
}

#[tauri::command(async)]
fn put_config(rev: String, config: Value) -> Result<Value, Value> {
    call(|c| c.put("/v1/config", &json!({ "rev": rev, "config": config }).to_string()))
}

#[tauri::command(async)]
fn get_state() -> Result<Value, Value> {
    call(|c| c.get("/v1/state"))
}

#[tauri::command(async)]
fn command(body: Value) -> Result<Value, Value> {
    call(|c| c.post("/v1/commands", &body.to_string()))
}

/// Abre el juego de un perfil guardado.
#[tauri::command(async)]
fn launch(path: String) -> Result<Value, Value> {
    call(|c| c.post("/v1/launcher", &json!({ "path": path }).to_string()))
}

#[tauri::command(async)]
fn start_core() -> Result<(), String> {
    std::process::Command::new(sibling("swapskreenw.exe")).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn monitors() -> Vec<Value> {
    let mut all = monitor::enumerate().unwrap_or_default();
    all.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    all.iter()
        .enumerate()
        .map(|(i, m)| {
            json!({
                "number": i + 1, "id": m.device_id, "primary": m.primary,
                "x": m.rect.left, "y": m.rect.top, "w": m.rect.width(), "h": m.rect.height(),
            })
        })
        .collect()
}

/// Ventanas entre las que elegir un juego, de delante hacia atrás.
#[tauri::command(async)]
fn windows() -> Vec<Value> {
    window::list()
        .into_iter()
        .filter(|w| w.window.pid != std::process::id() && !w.exe.eq_ignore_ascii_case("explorer.exe"))
        .map(|w| {
            json!({
                "exe": w.exe, "title": w.title, "w": w.rect.width(), "h": w.rect.height(),
                "minimized": w.minimized, "elevated": w.elevated != Some(false),
            })
        })
        .collect()
}

#[tauri::command(async)]
fn pick_game(window: tauri::WebviewWindow) -> Option<String> {
    swap_hud::dialog::pick_game(HWND(window.hwnd().ok()?.0 as _))
}

/// Qué se sabe de un juego antes de permitir congelarlo. `exe` debe estar abierto o venir de su acceso directo.
#[tauri::command(async)]
fn anti_cheat(exe: String, launch_path: String) -> Option<&'static str> {
    // GTA Online usa BattlEye aunque no siempre esté junto al juego.
    if exe.to_lowercase().starts_with("gta") {
        return Some("BattlEye (GTA Online)");
    }
    let open = window::list().into_iter().find(|w| w.exe.eq_ignore_ascii_case(&exe));
    let open = open.and_then(|w| process::path(w.window.pid)).map(PathBuf::from);
    let known = swap_win32::launch::inspect(launch_path.as_ref()).ok().and_then(|t| t.dir).map(|d| d.join("x.exe"));
    open.into_iter().chain(known).find_map(|p| suspend::anti_cheat(&p))
}

/// Usa el mismo instalador que la línea de órdenes: diff, copia de seguridad y fusión.
#[tauri::command(async)]
fn hooks(action: String, source: String) -> Result<String, String> {
    // `uninstall` sin `--yes` solo enseña lo que quitaría.
    let (verb, write) = match action.as_str() {
        "diff" => ("diff", false),
        "diff-uninstall" => ("uninstall", false),
        "install" => ("install", true),
        "uninstall" => ("uninstall", true),
        _ => return Err("orden desconocida".into()),
    };
    if !["claude", "codex"].contains(&source.as_str()) {
        return Err("orden desconocida".into());
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = std::process::Command::new(sibling("swapskreen.exe"));
    c.args(["hooks", verb, &source]).creation_flags(CREATE_NO_WINDOW);
    if write {
        c.arg("--yes");
    }
    let out = c.output().map_err(|e| format!("no se encuentra swapskreen.exe: {e}"))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
    if out.status.success() { Ok(text(&out.stdout)) } else { Err(text(&out.stderr)) }
}

/// Símbolo que se escribe con AltGr + esa tecla en el teclado actual. `Ctrl+Alt` equivale a AltGr.
#[tauri::command(async)]
fn altgr_symbol(key: String) -> Option<String> {
    let vk = swap_win32::input::KeyCombo::parse(&key).ok()?.key as u32;
    unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        let mut state = [0u8; 256];
        for k in [VK_CONTROL, VK_MENU, VK_LCONTROL, VK_RMENU] {
            state[k.0 as usize] = 0x80;
        }
        let mut out = [0u16; 8];
        // El indicador 4 evita alterar las teclas muertas que el usuario tenga a medias.
        let n = ToUnicodeEx(vk, MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, Some(layout)), &state, &mut out, 4, Some(layout));
        let text = String::from_utf16_lossy(&out[..n.unsigned_abs().min(8) as usize]);
        (!text.trim().is_empty() && !text.chars().any(char::is_control)).then_some(text)
    }
}

/// `off`, `on`, `elsewhere` o `blocked`.
#[tauri::command(async)]
fn autostart_status() -> &'static str {
    use swap_win32::autostart::{NAME, Status, status};
    match status(NAME, &sibling("swapskreenw.exe")) {
        Status::Off => "off",
        Status::On => "on",
        Status::Elsewhere(_) => "elsewhere",
        Status::BlockedByWindows => "blocked",
    }
}

#[tauri::command(async)]
fn set_autostart(on: bool) -> Result<(), String> {
    swap_win32::autostart::set(swap_win32::autostart::NAME, &sibling("swapskreenw.exe"), on)
}

#[tauri::command(async)]
fn play_sound() {
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
    }
}

fn main() {
    swap_win32::init_dpi();
    unsafe {
        // Un solo panel: si ya está abierto, se trae al frente.
        if let Ok(h) = FindWindowW(PCWSTR::null(), &HSTRING::from(TITLE)) {
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
            return;
        }
    }
    // Nada de lo que hace Edge por su cuenta en segundo plano.
    let mut browser = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-background-networking \
                       --disable-component-update --disable-domain-reliability --disable-sync --no-pings"
        .to_owned();
    // Solo para `tools/panel-test`: permite manejar el panel desde la prueba.
    if let Some(port) = std::env::var("SWAPSKREEN_PANEL_TEST_PORT").ok().and_then(|p| p.parse::<u16>().ok()) {
        browser += &format!(" --remote-debugging-port={port}");
    }
    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title(TITLE)
                .inner_size(980.0, 720.0)
                .min_inner_size(760.0, 520.0)
                .data_directory(swap_config::home().join("webview"))
                .additional_browser_args(&browser)
                // La página solo puede ser la nuestra.
                .on_navigation(|url| url.host_str() == Some("tauri.localhost") || url.scheme() == "tauri")
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config, put_config, get_state, command, launch, start_core, monitors, windows, pick_game, anti_cheat,
            hooks, altgr_symbol, play_sound, autostart_status, set_autostart
        ])
        .run(tauri::generate_context!())
        .expect("no se pudo abrir el panel");
}
