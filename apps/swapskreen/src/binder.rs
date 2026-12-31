//! Averigua en qué panel vive un agente: donde se pulsó Enter justo antes de su prompt.
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enter {
    pub at: u64,
    pub surface: String,
    /// Proceso dueño de la ventana.
    pub owner: u32,
}

#[derive(Default)]
pub struct Enters(VecDeque<Enter>);

impl Enters {
    pub fn push(&mut self, e: Enter) {
        if self.0.len() == 16 {
            self.0.pop_front();
        }
        self.0.push_back(e);
    }

    /// El Enter más reciente anterior a `sent_at`, si su ventana es compatible con el agente.
    ///
    /// `window_owners`: procesos con ventanas visibles. Si entre los padres del agente hay uno
    /// que no es el dueño de la ventana del Enter, el agente vive en otra parte.
    pub fn find(&self, sent_at: u64, within: u64, ancestors: &[u32], window_owners: &[u32]) -> Option<&Enter> {
        let hosted = ancestors.iter().any(|a| window_owners.contains(a));
        self.0
            .iter()
            .rev()
            .filter(|e| e.at <= sent_at + 50 && e.at + within >= sent_at)
            .find(|e| ancestors.contains(&e.owner) || !hosted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enters(list: &[(u64, &str, u32)]) -> Enters {
        let mut e = Enters::default();
        for &(at, s, owner) in list {
            e.push(Enter { at, surface: s.into(), owner });
        }
        e
    }
    fn at<'a>(e: &'a Enters, sent: u64, anc: &[u32], own: &[u32]) -> Option<&'a str> {
        e.find(sent, 2_000, anc, own).map(|e| e.surface.as_str())
    }

    #[test]
    fn picks_latest_enter_before_the_prompt() {
        let e = enters(&[(1_000, "a", 9), (1_500, "b", 9), (3_000, "c", 9)]);
        assert_eq!(at(&e, 1_600, &[5, 9], &[9]), Some("b"));
        assert_eq!(at(&e, 5_100, &[5, 9], &[9]), None); // demasiado antiguo
        assert_eq!(at(&e, 900, &[5, 9], &[9]), None); // todos posteriores
    }

    #[test]
    fn skips_windows_of_another_host() {
        let e = enters(&[(1_000, "terminal", 9), (1_100, "vscode", 7)]);
        assert_eq!(at(&e, 1_200, &[5, 9], &[7, 9]), Some("terminal"));
        assert_eq!(at(&e, 1_200, &[5, 8], &[7, 8, 9]), None);
        // Terminal predeterminada: el agente no desciende de ninguna ventana.
        assert_eq!(at(&e, 1_200, &[5, 4], &[7, 9]), Some("vscode"));
    }
}
