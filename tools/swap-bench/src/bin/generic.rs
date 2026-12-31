//! Respaldo genérico con un navegador real (Edge, perfil temporal) y una página de chat de mentira.
//! `generic [now]`. Toma el teclado unos 40 segundos.
#[path = "../rig.rs"]
mod rig;

use rig::*;
use serde_json::Value;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use swap_ipc::Client;
use swap_win32::input::{KeyCombo, send_combo};
use swap_win32::{focus, monitor, window};

/// Enter envía; Shift+Enter hace una línea nueva. Responde una línea cada 150 ms durante 5 s.
const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>Chat de prueba</title>
<style>body{font:22px sans-serif;margin:20px}textarea{width:90%;height:90px;font:inherit}</style>
<textarea autofocus></textarea><div id="o"></div><script>
const t=document.querySelector("textarea");t.addEventListener("keydown",e=>{if(e.key!=="Enter"||e.shiftKey)return;e.preventDefault();
if(!t.value.trim())return;t.value="";let n=0;const i=setInterval(()=>{o.prepend(Object.assign(document.createElement("p"),{textContent:"respuesta "+n+" ".repeat(n)+"█".repeat(n)}));if(++n>33)clearInterval(i)},150)});</script>"#;

fn main() {
    swap_win32::init_dpi();
    if !wait_for_idle() {
        std::process::exit(2);
    }
    let bin = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let dir = std::env::temp_dir().join(format!("swapgenerico-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("chat.html"), PAGE).unwrap();
    let keys = ["force_game", "toggle_automation", "next_ready", "mark_read", "postpone_return", "return_no_pause"];
    let hot: String = keys.iter().enumerate().map(|(i, k)| format!("{k} = \"Ctrl+Alt+Shift+F{}\"\n", 13 + i)).collect();
    std::fs::write(
        dir.join("config.toml"),
        format!("[general]\nsound = false\nlauncher_on_start = false\n[hotkeys]\n{hot}[[desktop_agents]]\nid = \"web\"\nname = \"Web\"\nexe = \"msedge.exe\"\ntitle_pattern = \"Chat de prueba\"\ndetection = \"enter_visual\"\nenabled = true\n"),
    )
    .unwrap();
    let edge = ["ProgramFiles(x86)", "ProgramFiles"].iter().filter_map(std::env::var_os)
        .map(|p| std::path::PathBuf::from(p).join("Microsoft/Edge/Application/msedge.exe")).find(|p| p.exists()).expect("Edge");
    let r = monitor::enumerate().unwrap().into_iter().find(|m| m.primary).unwrap().rect;
    let mut app = Command::new(bin.join("swapskreenw.exe")).env("SWAPSKREEN_HOME", &dir).stdin(Stdio::null()).spawn().unwrap();
    Command::new(edge)
        .arg(format!("--app=file:///{}", dir.join("chat.html").display().to_string().replace('\\', "/")))
        .arg(format!("--user-data-dir={}", dir.join("edge").display()))
        .args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--disable-background-networking", "--window-size=1000,700", "--window-position=60,60"])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let page = loop {
        if let Some(w) = window::list().into_iter().find(|w| w.exe == "msedge.exe" && w.title.starts_with("Chat de prueba")) {
            break w.window.hwnd;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "Edge no abrió la página");
        sleep(ms(100));
    };
    let client = Client::discover(&dir, ms(2_000)).expect("SwapSkreen en marcha");
    let state = || -> String {
        let v: Value = serde_json::from_str(&client.get("/v1/state").unwrap()).unwrap();
        v["state"]["agents"][0]["state"].as_str().unwrap_or("ninguno").into()
    };
    let wait = |want: &str, max: u64| {
        let t = Instant::now();
        while t.elapsed() < ms(max) {
            if state() == want {
                return Some(t.elapsed().as_millis());
            }
            sleep(ms(50));
        }
        None
    };
    let press = |k: &str| {
        assert_eq!(window::foreground(), page, "la página no está delante; no se escribe en otra ventana");
        send_combo(&KeyCombo::parse(k).unwrap(), ms(25));
        sleep(ms(40));
    };
    let mut failures = 0;
    let mut check = |what: &str, ok: bool| {
        println!("{} {what}{}", if ok { "  ok   " } else { "  FALLO" }, if ok { String::new() } else { format!("  estado: {}", state()) });
        failures += !ok as i32;
    };
    focus::bring_to_front(page, true).unwrap();
    sleep(ms(3_000)); // la accesibilidad del navegador tarda en despertar

    press("Enter");
    check("Enter con el cuadro vacío no es un mensaje", wait("busy", 1_500).is_none());
    "HOLA".chars().for_each(|c| press(&c.to_string()));
    press("Shift+Enter");
    check("Shift+Enter es una línea nueva", wait("busy", 1_500).is_none());
    press("A");
    press("Enter");
    let d = wait("busy", 2_000);
    check(&format!("Enter con texto sí ({d:?} ms)"), d.is_some());
    let mut cover = Command::new(bin.join("fake-game.exe"))
        .args([r.left, r.top, r.width(), r.height()].map(|n| n.to_string()))
        .arg("103060").arg(dir.join("game.log")).spawn().unwrap();
    let early = wait("done_unread", 4_000);
    check("no se da por terminado mientras responde, tapada por un juego", early.is_none());
    let d = wait("done_unread", 12_000);
    check(&format!("detecta el final con la ventana tapada ({d:?} ms después)"), d.is_some());
    for p in [&mut cover, &mut app] {
        let _ = p.kill();
        let _ = p.wait();
    }
    use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
    let _ = unsafe { PostMessageW(Some(HWND(page as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    println!("{}", if failures == 0 { "TODO CORRECTO" } else { "HAY FALLOS" });
    std::process::exit(failures);
}
