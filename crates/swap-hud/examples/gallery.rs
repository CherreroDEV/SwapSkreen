//! Dibuja los estados del HUD en un solo BMP: `cargo run -p swap-hud --example gallery -- salida.bmp`
use swap_core::{AgentId, AgentState::*, Mode};
use swap_hud::scene::{self, Scene, TrayIcon};
use swap_hud::{AgentRow, GameView, HudState, PhaseView, Recent, paint::Painter};

fn main() {
    let out = std::env::args().nth(1).expect("ruta del BMP");
    let agent = |label: &str, state, since| AgentRow {
        id: AgentId(label.into()), label: label.into(), title: None, state, since, failed: false, stale: false, located: true, on_target: true, blocked: false, progress: None,
    };
    let now = 600_000;
    let game = GameView { name: "Liftoff Micro Drones".into(), on_target: true, blocked: false, resume: true, frozen: false };
    let busy = vec![
        AgentRow { title: Some("Arreglar el inicio de sesión con Google".into()), ..agent("Claude · tienda-web", Busy, now - 83_000) },
        AgentRow { title: Some("Migrar la base de datos".into()), ..agent("Codex · backend", WaitingApproval, now - 12_000) },
        agent("claude-code · un-proyecto-de-nombre-largo", DoneUnread, now),
        AgentRow { progress: Some((3, 7)), ..agent("codex · web", Busy, now - 45_000) },
        AgentRow { failed: true, ..agent("codex · api", DoneUnread, now) },
        agent("claude · notas", Idle, now),
    ];
    let base = HudState { game: Some(game.clone()), agents: busy.clone(), ..HudState::default() };
    let grace = PhaseView::Grace { until: now + 1_800, total: 3_000 };
    let recent: Vec<Recent> = ["Liftoff Micro Drones", "Grand Theft Auto V Enhanced", "Uncrashed"].map(|n| Recent { name: n.into(), path: n.into() }).to_vec();
    let scenes: Vec<Scene> = vec![
        scene::hud(&HudState::default(), now, false),
        scene::hud(&base, now, true),
        scene::hud(&HudState { phase: grace.clone(), agents: busy[..1].to_vec(), ..base.clone() }, now, false),
        scene::hud(&HudState { game: Some(GameView { blocked: true, resume: false, frozen: true, ..game }), notice: Some("He supuesto que la ventana del juego es «Sim.exe». Si no lo es, elige otro.".into()), mode: Mode::All, enabled: false, ..base.clone() }, now, false),
        scene::hud(&HudState { collapsed: true, ..base.clone() }, now, true),
        scene::hud(&HudState { collapsed: true, phase: grace, agents: busy[..1].to_vec(), ..base.clone() }, now, false),
        scene::hud(&HudState { phase: PhaseView::Prewarn { who: "codex · backend".into(), asks: true, until: now + 900, total: 1_500, keys: ["Ctrl+Alt+Z".into(), "Ctrl+Alt+X".into()] }, ..base }, now, false),
        scene::picker(&recent, Some(0)),
        scene::tray(TrayIcon::Active), scene::tray(TrayIcon::Paused), scene::tray(TrayIcon::Pending),
    ];
    let (w, h) = (1400usize, 1600usize);
    let mut px = vec![0x60u8; w * h * 4];
    let mut p = Painter::new().unwrap();
    let (mut x, mut y, mut row) = (16, 16, 0);
    for s in scenes {
        let c = p.draw(&s, 1.25).unwrap();
        let (cw, ch) = (c.w as usize, c.h as usize);
        if x + cw + 16 > w {
            (x, y, row) = (16, y + row + 16, 0);
        }
        for j in 0..ch {
            for i in 0..cw {
                let (from, to) = ((j * cw + i) * 4, ((y + j) * w + x + i) * 4);
                let a = 255 - c.pixels()[from + 3] as u32;
                for k in 0..3 {
                    px[to + k] = (c.pixels()[from + k] as u32 + px[to + k] as u32 * a / 255) as u8;
                }
            }
        }
        x += cw + 16;
        row = row.max(ch);
    }
    let mut f = b"BM".to_vec();
    for n in [54 + px.len() as u32, 0, 54, 40, w as u32, (-(h as i32)) as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        f.extend(n.to_le_bytes());
    }
    f.extend(px);
    std::fs::write(out, f).unwrap();
}
