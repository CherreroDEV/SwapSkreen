//! Agente falso de consola: `fake-agent <claude|codex> <sesión> <swap-hook.exe> <carpeta>`
//!
//! Cada Enter envía un prompt. Los demás hooks llegan como líneas JSON en `<sesión>.cmd`.
use fake_game::{log, open_log};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Console::*;
use windows::Win32::System::Threading::WaitForSingleObject;

fn main() -> windows::core::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (source, session, relay, dir) = (&a[0], &a[1], &a[2], Path::new(&a[3]));
    open_log(dir.join(format!("{session}.log")).to_str().unwrap());
    let hook = |fields: &str| {
        let mut p = Command::new(relay)
            .arg(source)
            .env("SWAPSKREEN_HOME", dir)
            .env_remove("CLAUDE_CODE_ENTRYPOINT")
            .stdin(Stdio::piped())
            .spawn()
            .expect("relé");
        let json = format!(r#"{{"session_id":"{session}","cwd":"C:\\prueba\\{session}",{fields}}}"#);
        p.stdin.take().unwrap().write_all(json.as_bytes()).unwrap();
        p.wait().expect("relé");
    };
    println!("agente falso {session}");
    unsafe {
        let input = GetStdHandle(STD_INPUT_HANDLE)?;
        SetConsoleMode(input, CONSOLE_MODE(0))?;
        hook(r#""hook_event_name":"SessionStart","source":"startup""#);
        let orders = dir.join(format!("{session}.cmd"));
        while !dir.join("fin").exists() {
            if let Ok(text) = std::fs::read_to_string(&orders) {
                let _ = std::fs::remove_file(&orders);
                text.lines().for_each(&hook);
            }
            if WaitForSingleObject(input, 20) != WAIT_OBJECT_0 {
                continue;
            }
            let mut rec = [INPUT_RECORD::default(); 16];
            let mut n = 0;
            ReadConsoleInputW(input, &mut rec, &mut n)?;
            for e in &rec[..n as usize] {
                let k = e.Event.KeyEvent;
                if e.EventType as u32 == KEY_EVENT && k.bKeyDown.as_bool() {
                    log("down", k.wVirtualKeyCode as u32);
                    if k.wVirtualKeyCode == 13 {
                        hook(r#""hook_event_name":"UserPromptSubmit","prompt":"secreto""#);
                    }
                }
            }
        }
    }
    Ok(())
}
