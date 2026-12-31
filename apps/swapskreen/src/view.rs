//! Traduce el estado del motor a lo que muestra el HUD.
use swap_config::{Corner, Hud, HudInGame};
use swap_hud::Placement;
use swap_win32::monitor::Monitor;

pub fn agent_label(source: &str, cwd: &str) -> String {
    let who = match source {
        "claude-code" => "Claude",
        "codex" => "Codex",
        other => other.strip_prefix("custom:").unwrap_or(other),
    };
    if cwd.is_empty() { who.into() } else { format!("{who} · {cwd}") }
}

pub enum Moment {
    Working,
    InGame,
    /// Aviso de regreso: siempre sobre el juego, porque en el otro monitor no se podría pulsar.
    Alert,
}

/// `target` es `None` si el monitor objetivo está desconectado.
pub fn placement(hud: &Hud, moment: Moment, target: Option<&Monitor>, all: &[Monitor]) -> Placement {
    let Some(target) = target else { return Placement::Hidden };
    match moment {
        Moment::Alert => Placement::Alert { area: target.rect },
        Moment::Working => Placement::Floating { area: target.work, x: hud.x, y: hud.y },
        Moment::InGame if hud.in_game == HudInGame::Hidden => Placement::Hidden,
        Moment::InGame => {
            let mut others = all.iter().filter(|m| m.device_id != target.device_id);
            let chosen = if hud.secondary_monitor.is_empty() {
                others.next()
            } else {
                others.find(|m| m.device_id == hud.secondary_monitor)
            };
            chosen.map_or(Placement::Hidden, |m| Placement::Passive {
                area: m.work,
                right: matches!(hud.secondary_corner, Corner::TopRight | Corner::BottomRight),
                bottom: matches!(hud.secondary_corner, Corner::BottomLeft | Corner::BottomRight),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swap_win32::monitor::Rect;

    fn mon(id: &str, left: i32) -> Monitor {
        let rect = Rect { left, top: 0, right: left + 1920, bottom: 1080 };
        Monitor { handle: 1, name: id.into(), device_id: id.into(), rect, work: rect, primary: left == 0 }
    }

    #[test]
    fn hud_never_covers_the_game() {
        let (one, two) = (mon("1", 0), mon("2", -1920));
        let all = [one.clone(), two.clone()];
        let mut h = Hud::default();
        assert_eq!(placement(&h, Moment::InGame, Some(&one), &all), Placement::Hidden);
        h.in_game = HudInGame::Secondary;
        assert_eq!(placement(&h, Moment::InGame, Some(&one), &all), Placement::Passive { area: two.work, right: true, bottom: false });
        assert_eq!(placement(&h, Moment::InGame, Some(&one), &all[..1]), Placement::Hidden, "monitor 2 desconectado");
        h.secondary_monitor = "3".into();
        assert_eq!(placement(&h, Moment::InGame, Some(&one), &all), Placement::Hidden, "el elegido no está");
        assert_eq!(placement(&h, Moment::Alert, Some(&one), &all), Placement::Alert { area: one.rect });
        assert_eq!(placement(&h, Moment::Working, None, &all), Placement::Hidden);
    }

    #[test]
    fn labels() {
        assert_eq!(agent_label("claude-code", "SwapSkreen"), "Claude · SwapSkreen");
        assert_eq!(agent_label("custom:x", ""), "x");
    }
}
