use swap_win32::monitor::Rect;

#[derive(Clone, Debug, PartialEq)]
pub enum Placement {
    Hidden,
    /// Movible y pulsable. `x` e `y`, de 0 a 1 dentro del espacio libre.
    Floating { area: Rect, x: f32, y: f32 },
    /// Aviso centrado arriba, pulsable.
    Alert { area: Rect },
    /// Informativo: los clics lo atraviesan.
    Passive { area: Rect, right: bool, bottom: bool },
}

const EDGE: i32 = 12;
const MAGNET: i32 = 28;

impl Placement {
    /// Esquina superior izquierda de una ventana de `w`×`h` píxeles.
    pub fn origin(&self, w: i32, h: i32) -> Option<(i32, i32)> {
        let free = |a: &Rect| ((a.width() - w).max(0), (a.height() - h).max(0));
        match self {
            Placement::Hidden => None,
            Placement::Floating { area, x, y } => {
                let (fw, fh) = free(area);
                Some((area.left + (fw as f32 * x).round() as i32, area.top + (fh as f32 * y).round() as i32))
            }
            Placement::Alert { area } => Some((area.left + free(area).0 / 2, area.top + EDGE * 3)),
            Placement::Passive { area, right, bottom } => {
                let (fw, fh) = free(area);
                let at = |far: bool, room: i32| if far { room - EDGE } else { EDGE }.clamp(0, room);
                Some((area.left + at(*right, fw), area.top + at(*bottom, fh)))
            }
        }
    }
}

/// Al soltar: no sale del monitor y se pega al borde si queda cerca. Devuelve la posición de 0 a 1.
pub fn snap(left: i32, top: i32, w: i32, h: i32, area: &Rect) -> (f32, f32) {
    let axis = |pos: i32, start: i32, room: i32| {
        let p = (pos - start).clamp(0, room.max(0));
        match () {
            _ if room <= 0 || p <= MAGNET => 0.0,
            _ if p >= room - MAGNET => 1.0,
            _ => p as f32 / room as f32,
        }
    };
    (axis(left, area.left, area.width() - w), axis(top, area.top, area.height() - h))
}

#[cfg(test)]
mod tests {
    use super::*;
    const LEFT: Rect = Rect { left: -1920, top: 0, right: 0, bottom: 1040 };

    #[test]
    fn snaps_with_negative_x() {
        assert_eq!(snap(-1900, 20, 300, 200, &LEFT), (0.0, 0.0));
        assert_eq!(snap(-310, 830, 300, 200, &LEFT), (1.0, 1.0));
        let (x, _) = snap(-1110, 400, 300, 200, &LEFT);
        assert!((x - 0.5).abs() < 0.001);
        assert_eq!(snap(500, -90, 300, 200, &LEFT), (1.0, 0.0), "soltada en otro monitor");
    }

    #[test]
    fn growing_keeps_the_same_edge() {
        let p = Placement::Floating { area: LEFT, x: 1.0, y: 1.0 };
        assert_eq!(p.origin(300, 200), Some((-300, 840)));
        assert_eq!(p.origin(300, 400), Some((-300, 640)));
        assert_eq!(p.origin(3000, 2000), Some((-1920, 0)), "nunca fuera por la izquierda");
    }

    #[test]
    fn passive_corners_stay_inside() {
        let at = |right, bottom| Placement::Passive { area: LEFT, right, bottom }.origin(300, 200).unwrap();
        assert_eq!(at(false, false), (-1908, 12));
        assert_eq!(at(true, true), (-312, 828));
    }
}
