//! Último recurso para ventanas sin hooks ni lectura fiable: se supone que un mensaje enviado
//! empieza una respuesta, y que esta acaba cuando la ventana deja de moverse.
//! Prefiere no enterarse a equivocarse: ante la duda no dice nada.
use crate::desktop::Change;

/// Miniatura de la ventana, en celdas de color medio.
pub type Grid = Vec<[u8; 3]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Enter,
    CtrlEnter,
    /// Cualquier otra, incluidas Shift+Enter y pegar.
    Typing,
}

/// Lo que tarda como mucho una aplicación en vaciar el cuadro tras enviar.
const CONFIRM_MS: u64 = 1_000;
/// Sin ningún movimiento, la respuesta ha terminado.
const STILL_MS: u64 = 6_000;
/// Si tras enviar no se mueve nada, no era lo que parecía.
const NOTHING_MS: u64 = 30_000;

#[derive(Default)]
pub struct Visual {
    typed: bool,
    sent_at: Option<u64>,
    work: Option<Work>,
}

struct Work {
    since: u64,
    moved_at: u64,
    moved: bool,
    last: Option<Grid>,
}

impl Visual {
    pub fn working(&self) -> bool {
        self.work.is_some()
    }

    /// Hay un envío por confirmar.
    pub fn pending(&self) -> bool {
        self.sent_at.is_some()
    }

    /// `ctrl_sends`: en esta aplicación se envía con Ctrl+Enter y Enter hace una línea nueva.
    /// `ime`: hay un método de escritura activo; su Enter acepta una palabra, no envía.
    pub fn key(&mut self, now: u64, press: Press, ctrl_sends: bool, ime: bool) {
        let sends = press == if ctrl_sends { Press::CtrlEnter } else { Press::Enter };
        if !sends {
            self.typed = true;
        } else if self.typed && !ime {
            self.sent_at = Some(now);
        }
    }

    /// `empty`: si el cuadro de texto ha quedado vacío. `None`: no se puede leer.
    pub fn field(&mut self, now: u64, empty: Option<bool>) -> Option<Change> {
        let sent = self.sent_at?;
        if empty == Some(true) {
            (self.sent_at, self.typed) = (None, false);
            if self.work.is_some() {
                return None; // otro mensaje mientras respondía
            }
            self.work = Some(Work { since: now, moved_at: now, moved: false, last: None });
            return Some(Change::Started);
        }
        if now >= sent + CONFIRM_MS {
            // Sigue lleno (línea nueva, lista de sugerencias) o no se sabe: no se da por enviado.
            self.sent_at = None;
        }
        None
    }

    /// `None`: la ventana no se puede ver ahora, por ejemplo por estar en otra pestaña.
    pub fn look(&mut self, now: u64, grid: Option<Grid>) -> Option<Change> {
        let w = self.work.as_mut()?;
        let Some(grid) = grid else {
            w.moved_at = now;
            w.last = None;
            return None;
        };
        if let Some(last) = &w.last {
            if differs(last, &grid) {
                (w.moved, w.moved_at) = (true, now);
                w.last = Some(grid);
            }
        } else {
            w.last = Some(grid);
        }
        let done = w.moved && now >= w.moved_at + STILL_MS;
        let nothing = !w.moved && now >= w.since + NOTHING_MS;
        if done || nothing {
            self.work = None;
            return Some(if done { Change::Finished } else { Change::Lost });
        }
        None
    }
}

/// Un cursor que parpadea apenas altera el color medio de su celda.
fn differs(a: &Grid, b: &Grid) -> bool {
    if a.len() != b.len() {
        return true;
    }
    let change = |(x, y): (&[u8; 3], &[u8; 3])| x.iter().zip(y).map(|(p, q)| p.abs_diff(*q)).max().unwrap_or(0);
    let (mut some, mut strong) = (0, false);
    for d in a.iter().zip(b).map(change) {
        some += (d > 6) as u32;
        strong |= d > 20;
    }
    strong || some >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(v: u8) -> Option<Grid> {
        Some(vec![[v; 3]; 12])
    }
    fn typed() -> Visual {
        let mut v = Visual::default();
        v.key(0, Press::Typing, false, false);
        v
    }

    #[test]
    fn from_enter_to_stillness() {
        let mut v = typed();
        v.key(10, Press::Enter, false, false);
        assert_eq!(v.field(260, Some(false)), None, "todavía no se ha vaciado");
        assert_eq!(v.field(510, Some(true)), Some(Change::Started));
        assert_eq!(v.look(1_000, grid(10)), None);
        assert_eq!(v.look(2_000, grid(90)), None);
        assert_eq!(v.look(7_900, grid(90)), None);
        assert_eq!(v.look(8_000, grid(90)), Some(Change::Finished));
        assert!(!v.working());
    }

    #[test]
    fn nothing_starts_without_a_real_send() {
        // Campo vacío: Enter sin haber escrito.
        let mut v = Visual::default();
        v.key(0, Press::Enter, false, false);
        assert!(!v.pending());
        // Shift+Enter solo escribe.
        let mut v = typed();
        v.key(1, Press::Typing, false, false);
        assert!(!v.pending());
        // Método de escritura: Enter acepta una palabra.
        v.key(2, Press::Enter, false, true);
        assert!(!v.pending());
        // El cuadro sigue lleno, o no se puede leer.
        for state in [Some(false), None] {
            let mut v = typed();
            v.key(0, Press::Enter, false, false);
            assert_eq!(v.field(500, state), None);
            assert_eq!(v.field(1_000, state), None);
            assert!(!v.pending() && !v.working());
        }
    }

    #[test]
    fn apps_that_send_with_ctrl_enter() {
        let mut v = typed();
        v.key(1, Press::Enter, true, false);
        assert!(!v.pending(), "línea nueva");
        v.key(2, Press::CtrlEnter, true, false);
        assert!(v.pending());
        // Y al revés: donde envía Enter, Ctrl+Enter no.
        let mut v = typed();
        v.key(1, Press::CtrlEnter, false, false);
        assert!(!v.pending());
    }

    #[test]
    fn hidden_tab_and_blinking_cursor() {
        let mut v = typed();
        v.key(0, Press::Enter, false, false);
        v.field(100, Some(true));
        v.look(200, grid(10));
        v.look(300, grid(90));
        assert_eq!(v.look(9_000, None), None, "otra pestaña delante: no se sabe");
        assert_eq!(v.look(9_500, grid(90)), None);
        let mut blink = grid(90).unwrap();
        blink[3] = [96, 96, 96];
        assert_eq!(v.look(14_000, Some(blink)), None);
        assert_eq!(v.look(15_000, grid(90)), Some(Change::Finished));
    }

    #[test]
    fn no_movement_is_not_an_answer() {
        let mut v = typed();
        v.key(0, Press::Enter, false, false);
        v.field(100, Some(true));
        assert_eq!(v.look(1_000, grid(1)), None);
        assert_eq!(v.look(30_100, grid(1)), Some(Change::Lost));
    }
}
