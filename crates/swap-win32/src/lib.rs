//! Toda la interacción de SwapSkreen con Windows. Solo APIs públicas de gestión de ventanas.
#[cfg(not(windows))]
compile_error!("SwapSkreen solo funciona en Windows");

pub mod airlock;
pub mod autostart;
pub mod capture;
pub mod focus;
pub mod input;
pub mod launch;
pub mod monitor;
pub mod process;
pub mod surface;
pub mod suspend;
pub mod switcher;
pub mod user_input;
pub mod window;

/// Coordenadas físicas reales en cada monitor. Llamar una vez, antes de crear ventanas.
pub fn init_dpi() {
    use windows::Win32::UI::HiDpi::*;
    // Falla si el proceso ya tiene un modo fijado; en ese caso no hay nada que hacer.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}
