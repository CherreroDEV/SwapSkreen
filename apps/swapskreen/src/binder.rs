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
    /// `host`: proceso con ventana que aloja al agente. Si se conoce, el Enter tuvo que ser en él.
    pub fn find(&self, sent_at: u64, within: u64, host: Option<u32>) -> Option<&Enter> {
        self.0
            .iter()
            .rev()
            .filter(|e| e.at <= sent_at + 50 && e.at + within >= sent_at)
            .find(|e| host.is_none_or(|h| h == e.owner))
    }
}

/// El antepasado más cercano que tiene ventanas. Los de más arriba solo lo lanzaron: el
/// Explorador, por ejemplo, es padre de casi todo y suele tener ventanas abiertas.
pub fn host(ancestors: &[u32], window_owners: &[(u32, bool)]) -> Option<u32> {
    let found = ancestors.iter().find_map(|a| window_owners.iter().find(|(pid, _)| pid == a))?;
    let is_shell = found.1;
    (!is_shell).then_some(found.0)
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
    fn at(e: &Enters, sent: u64, host: Option<u32>) -> Option<&str> {
        e.find(sent, 2_000, host).map(|e| e.surface.as_str())
    }

    #[test]
    fn picks_latest_enter_before_the_prompt() {
        let e = enters(&[(1_000, "a", 9), (1_500, "b", 9), (3_000, "c", 9)]);
        assert_eq!(at(&e, 1_600, Some(9)), Some("b"));
        assert_eq!(at(&e, 5_100, Some(9)), None); // demasiado antiguo
        assert_eq!(at(&e, 900, Some(9)), None); // todos posteriores
    }

    #[test]
    fn skips_windows_of_another_host() {
        let e = enters(&[(1_000, "terminal", 9), (1_100, "vscode", 7)]);
        assert_eq!(at(&e, 1_200, Some(9)), Some("terminal"));
        assert_eq!(at(&e, 1_200, Some(8)), None);
        // Terminal predeterminada: el agente no desciende de ninguna ventana.
        assert_eq!(at(&e, 1_200, None), Some("vscode"));
    }

    #[test]
    fn host_is_the_nearest_window_owner_and_never_the_shell() {
        // Cadena real de Claude Desktop: agente, aplicación, Explorador con una carpeta abierta.
        let chain = [18848, 16652, 28552];
        assert_eq!(host(&chain, &[(28552, true), (16652, false)]), Some(16652));
        assert_eq!(host(&chain, &[(28552, true)]), None);
        assert_eq!(host(&chain, &[(1, false)]), None);
    }
}
