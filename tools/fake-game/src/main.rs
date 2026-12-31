//! Juego falso sin bordes: `fake-game <x> <y> <ancho> <alto> <RRGGBB> <registro> [ventana]`
//! Con `ventana` tiene marco y botón de maximizar, como una aplicación corriente.
#![windows_subsystem = "windows"]
use fake_game::{log, open_log, parse_rgb};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => log("down", wp.0 as u32),
        WM_KEYUP | WM_SYSKEYUP => log("up", wp.0 as u32),
        WM_SETFOCUS => log("focus", 0),
        WM_KILLFOCUS => log("blur", 0),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}

fn main() -> windows::core::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| a[i].parse::<i32>().expect("número");
    let [r, g, b] = parse_rgb(&a[4]);
    open_log(&a[5]);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("SwapSkreenFakeGame");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            hbrBackground: CreateSolidBrush(COLORREF(u32::from_le_bytes([r, g, b, 0]))),
            ..Default::default()
        });
        CreateWindowExW(
            WINDOW_EX_STYLE(0), class, if a.len() > 6 { w!("swapbench-app") } else { w!("swapbench-game") },
            if a.len() > 6 { WS_OVERLAPPEDWINDOW } else { WS_POPUP } | WS_VISIBLE,
            n(0), n(1), n(2), n(3), None, None, Some(instance), None,
        )?;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
