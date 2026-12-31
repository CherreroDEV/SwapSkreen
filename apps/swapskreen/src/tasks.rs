//! Recuento de las tareas de un agente en el turno actual.
use std::collections::HashMap;
use swap_ipc::Tasks;

#[derive(Default)]
pub struct Tally {
    /// Identificador y si está hecha.
    each: HashMap<String, bool>,
    plan: Option<(u32, u32)>,
    plan_at: u64,
}

impl Tally {
    pub fn clear(&mut self) {
        *self = Tally::default();
    }

    pub fn note(&mut self, t: &Tasks, sent_at: u64) {
        match t {
            // Los avisos pueden llegar desordenados: una hecha no vuelve a estar pendiente.
            Tasks::Created(id) => _ = self.each.entry(id.clone()).or_insert(false),
            Tasks::Completed(id) => _ = self.each.insert(id.clone(), true),
            Tasks::Plan { done, total } if sent_at >= self.plan_at => {
                self.plan = Some((*done, *total));
                self.plan_at = sent_at;
            }
            Tasks::Plan { .. } => {}
        }
    }

    pub fn count(&self) -> Option<(u32, u32)> {
        if self.each.is_empty() {
            return self.plan;
        }
        Some((self.each.values().filter(|d| **d).count() as u32, self.each.len() as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_in_any_order() {
        let mut t = Tally::default();
        assert_eq!(t.count(), None);
        t.note(&Tasks::Completed("1".into()), 0);
        t.note(&Tasks::Created("1".into()), 0);
        t.note(&Tasks::Created("2".into()), 0);
        assert_eq!(t.count(), Some((1, 2)));
        t.clear();
        t.note(&Tasks::Plan { done: 2, total: 3 }, 20);
        t.note(&Tasks::Plan { done: 1, total: 3 }, 10);
        assert_eq!(t.count(), Some((2, 3)), "un aviso atrasado no retrocede");
    }
}
