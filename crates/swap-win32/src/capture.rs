//! Miniatura de una ventana aunque otra la tape. No se guarda ni sirve para leer su contenido.
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};

const COLUMNS: i32 = 32;
const ROWS: i32 = 18;

/// Color medio de cada celda. `None` si está minimizada o no se deja capturar.
pub fn thumbnail(hwnd: isize) -> Option<Vec<[u8; 3]>> {
    /// Incluye lo que dibuja la GPU, como hacen los navegadores.
    const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
    if crate::window::is_minimized(hwnd) {
        return None;
    }
    let r = crate::window::rect(hwnd)?;
    let (w, h) = (r.width(), r.height());
    if w < COLUMNS || h < ROWS {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        let (big, small) = (CreateCompatibleDC(Some(screen)), CreateCompatibleDC(Some(screen)));
        let (full, tiny) = (CreateCompatibleBitmap(screen, w, h), CreateCompatibleBitmap(screen, COLUMNS, ROWS));
        let (old_big, old_small) = (SelectObject(big, full.into()), SelectObject(small, tiny.into()));
        let mut px = vec![0u8; (COLUMNS * ROWS * 4) as usize];
        let ok = PrintWindow(HWND(hwnd as _), big, PW_RENDERFULLCONTENT).as_bool() && {
            // HALFTONE promedia todos los píxeles de cada celda.
            SetStretchBltMode(small, HALFTONE);
            let _ = StretchBlt(small, 0, 0, COLUMNS, ROWS, Some(big), 0, 0, w, h, SRCCOPY);
            SelectObject(small, old_small);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: COLUMNS,
                    biHeight: -ROWS,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            GetDIBits(small, tiny, 0, ROWS as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS) == ROWS
        };
        SelectObject(big, old_big);
        SelectObject(small, old_small);
        let _ = (DeleteObject(full.into()), DeleteObject(tiny.into()), DeleteDC(big), DeleteDC(small));
        ReleaseDC(None, screen);
        ok.then(|| px.chunks(4).map(|c| [c[0], c[1], c[2]]).collect())
    }
}
