//! Programa de consola que anota cada tecla recibida: `fake-term <RRGGBB> <registro> <archivo-fin>`
use fake_game::{log, open_log, parse_rgb};
use std::io::Write;
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Console::*;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::w;

fn main() -> windows::core::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [r, g, b] = parse_rgb(&a[0]);
    open_log(&a[1]);
    let fill = || {
        print!("\x1b[?25l\x1b[48;2;{r};{g};{b}m\x1b[2J\x1b[Hbanco de pruebas");
        let _ = std::io::stdout().flush();
    };
    unsafe {
        let _ = SetConsoleTitleW(w!("swapbench-term"));
        let input = GetStdHandle(STD_INPUT_HANDLE)?;
        SetConsoleMode(input, ENABLE_WINDOW_INPUT)?;
        fill();
        while !std::path::Path::new(&a[2]).exists() {
            if WaitForSingleObject(input, 200) != WAIT_OBJECT_0 {
                continue;
            }
            let mut rec = [INPUT_RECORD::default(); 32];
            let mut n = 0;
            ReadConsoleInputW(input, &mut rec, &mut n)?;
            for e in &rec[..n as usize] {
                match e.EventType as u32 {
                    KEY_EVENT if e.Event.KeyEvent.bKeyDown.as_bool() => {
                        log("down", e.Event.KeyEvent.wVirtualKeyCode as u32)
                    }
                    WINDOW_BUFFER_SIZE_EVENT => fill(),
                    _ => {}
                }
            }
        }
    }
    Ok(())
}
