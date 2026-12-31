//! ¿Sigue el juego en pausa? Nadie puede leerlo de su memoria, así que se deduce con prudencia.
use crate::Ms;

/// PID e instante de inicio: distingue una partida nueva del mismo juego.
pub type GameKey = (u32, u64);

/// Una visita tan corta y sin tocar nada no da tiempo a reanudar. No puede ser mayor:
/// un mando o una emisora no cuentan como entrada para Windows.
const UNTOUCHED_MS: Ms = 3_000;

#[derive(Debug, Default)]
pub struct PauseLedger {
    /// Juego que SwapSkreen dejó en pausa y nadie ha vuelto a tocar.
    paused: Option<GameKey>,
    entered_at: Option<Ms>,
}

impl PauseLedger {
    /// Un regreso nuestro ha terminado bien. `paused`: se envió la pausa o el juego se pausa solo.
    pub fn left(&mut self, game: GameKey, paused: bool) {
        self.paused = paused.then_some(game);
        self.entered_at = None;
    }

    /// El usuario entró o salió del juego por su cuenta, o un cambio falló: ya no se sabe nada.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    pub fn should_resume(&self, game: GameKey, enabled: bool, always: bool) -> bool {
        enabled && (always || self.paused == Some(game))
    }

    /// Un salto nuestro ha llegado al juego.
    pub fn entered(&mut self, now: Ms, resumed: bool) {
        if resumed {
            self.paused = None;
        }
        self.entered_at = Some(now);
    }

    /// Repetir la pausa la quitaría: muchos juegos usan la misma tecla para las dos cosas.
    pub fn already_paused(&self, game: GameKey, now: Ms, last_input: Ms) -> bool {
        self.paused == Some(game)
            && self.entered_at.is_some_and(|t| now < t + UNTOUCHED_MS && last_input <= t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: GameKey = (10, 1);

    #[test]
    fn first_jump_never_sends_the_key() {
        assert!(!PauseLedger::default().should_resume(G, true, false));
    }

    #[test]
    fn resumes_only_what_we_paused() {
        let mut l = PauseLedger::default();
        l.left(G, true);
        assert!(l.should_resume(G, true, false));
        assert!(!l.should_resume(G, false, false), "desactivado en el perfil");
        assert!(!l.should_resume(G, false, true), "«siempre» no activa la opción por sí solo");
        assert!(!l.should_resume((10, 2), true, false), "otra partida");
        l.entered(100, true);
        assert!(!l.should_resume(G, true, false), "solo una vez");
    }

    #[test]
    fn return_without_pausing_does_not_resume() {
        let mut l = PauseLedger::default();
        l.left(G, true);
        l.entered(0, true);
        l.left(G, false);
        assert!(!l.should_resume(G, true, false));
        assert!(l.should_resume(G, true, true), "salvo «enviar siempre»");
    }

    #[test]
    fn manual_visit_forgets() {
        let mut l = PauseLedger::default();
        l.left(G, true);
        l.forget();
        assert!(!l.should_resume(G, true, false));
    }

    #[test]
    fn pause_is_not_repeated_on_an_untouched_game() {
        let mut l = PauseLedger::default();
        l.left(G, true);
        l.entered(1_000, false);
        assert!(l.already_paused(G, 2_000, 900));
        assert!(!l.already_paused(G, 2_000, 1_500), "ha tocado algo");
        assert!(!l.already_paused(G, 5_000, 900), "pudo jugar con mando");
        l.entered(1_000, true);
        assert!(!l.already_paused(G, 2_000, 900), "se reanudó: hay que pausar");
    }
}
