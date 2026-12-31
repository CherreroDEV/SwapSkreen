//! Observa cada fotograma que Windows compone en un monitor y anota colores inesperados.
use fake_game::qpc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result};

#[derive(Default, Debug)]
pub struct Frames {
    pub seen: u32,
    /// Fotogramas compuestos que no dio tiempo a leer.
    pub missed: u32,
    pub restarts: u32,
    /// (qpc, x, y, color)
    pub foreign: Vec<(i64, u32, u32, [u8; 3])>,
    /// Fotogramas en los que se vio cada color esperado.
    pub hits: [u32; 2],
}

const COLS: u32 = 6;
const ROWS: u32 = 4;

/// Evita la barra de título, la esclusa, la barra de desplazamiento y la de tareas.
fn points(w: u32, h: u32) -> Vec<(u32, u32)> {
    (0..ROWS)
        .flat_map(|r| (0..COLS).map(move |c| (r, c)))
        .map(|(r, c)| (w * (8 + c * 16) / 100, h * (20 + r * 23) / 100))
        .collect()
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 6)
}

pub fn watch(monitor: isize, expected: [[u8; 3]; 2], stop: Arc<AtomicBool>) -> Result<Frames> {
    let mut out = Frames::default();
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let (adapter, output) = (0..)
            .map_while(|i| factory.EnumAdapters1(i).ok())
            .flat_map(|a| (0..).map_while(move |j| a.EnumOutputs(j).ok().map(|o| (a.clone(), o))))
            .find(|(_, o)| o.GetDesc().is_ok_and(|d| d.Monitor.0 as isize == monitor))
            .ok_or(DXGI_ERROR_NOT_FOUND)?;
        let (mut device, mut ctx) = (None, None);
        D3D11CreateDevice(
            &adapter, D3D_DRIVER_TYPE_UNKNOWN, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx),
        )?;
        let (device, ctx) = (device.unwrap(), ctx.unwrap());
        let output: IDXGIOutput1 = output.cast()?;
        let area = output.GetDesc()?.DesktopCoordinates;
        let pts = points((area.right - area.left) as u32, (area.bottom - area.top) as u32);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: pts.len() as u32, Height: 1, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut staging = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging: ID3D11Texture2D = staging.unwrap();
        let mut dup = output.DuplicateOutput(&device)?;

        while !stop.load(Ordering::Relaxed) {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            match dup.AcquireNextFrame(100, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    out.restarts += 1;
                    drop(dup);
                    dup = output.DuplicateOutput(&device)?;
                    continue;
                }
                Err(e) => return Err(e),
            }
            // Sin imagen nueva: solo se movió el puntero.
            if info.LastPresentTime != 0 {
                out.seen += 1;
                out.missed += info.AccumulatedFrames.saturating_sub(1);
                let frame: ID3D11Texture2D = res.unwrap().cast()?;
                for (i, &(x, y)) in pts.iter().enumerate() {
                    let b = D3D11_BOX { left: x, top: y, front: 0, right: x + 1, bottom: y + 1, back: 1 };
                    ctx.CopySubresourceRegion(&staging, 0, i as u32, 0, 0, &frame, 0, Some(&b));
                }
                let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                let px = std::slice::from_raw_parts(map.pData as *const [u8; 4], pts.len());
                let mut hit = [false; 2];
                for (p, &(x, y)) in px.iter().zip(&pts) {
                    let c = [p[2], p[1], p[0]];
                    match expected.iter().position(|&e| close(c, e)) {
                        Some(i) => hit[i] = true,
                        None => out.foreign.push((qpc(), x, y, c)),
                    }
                }
                for i in 0..2 {
                    out.hits[i] += hit[i] as u32;
                }
                ctx.Unmap(&staging, 0);
            }
            dup.ReleaseFrame()?;
        }
    }
    Ok(out)
}
