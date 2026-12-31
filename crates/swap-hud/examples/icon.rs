//! Genera el icono del panel con el mismo dibujo que la bandeja: `icon -- salida.ico`
use swap_hud::{paint::Painter, scene::{self, TrayIcon}};

fn main() {
    let mut p = Painter::new().unwrap();
    let sizes = [16u32, 32, 48, 256];
    let images: Vec<Vec<u8>> = sizes.map(|n| {
        let c = p.draw(&scene::tray(TrayIcon::Active), n as f32 / 32.0).unwrap();
        let mut b = Vec::new();
        for v in [40, n, n * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0u32] {
            b.extend(v.to_le_bytes());
        }
        for row in c.pixels().chunks(n as usize * 4).rev() {
            // El formato quiere el color sin premultiplicar.
            for px in row.chunks(4) {
                let a = px[3] as u32;
                b.extend([0, 1, 2].map(|i| (px[i] as u32 * 255).checked_div(a).unwrap_or(0).min(255) as u8));
                b.push(px[3]);
            }
        }
        b.resize(b.len() + (n.div_ceil(32) * 4 * n) as usize, 0);
        b
    }).to_vec();
    let mut out = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut at = 6 + 16 * sizes.len() as u32;
    for (n, i) in sizes.iter().zip(&images) {
        out.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((i.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += i.len() as u32;
    }
    images.iter().for_each(|i| out.extend(i));
    std::fs::write(std::env::args().nth(1).expect("ruta"), out).unwrap();
}
