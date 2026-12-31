use crate::types::*;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Idle,
    Busy,
    /// Deducido de una tecla tras un permiso; ningún hook lo ha confirmado.
    BusyProvisional,
    WaitingApproval,
    DoneUnread,
}

#[derive(Clone, Debug)]
pub(crate) struct Agent {
    pub id: AgentId,
    pub layer: Layer,
    pub state: AgentState,
    pub since: Ms,
    pub last_event: Ms,
    pub last_sent: Ms,
    pub surface: Option<Surface>,
    pub enabled: bool,
    /// Fuera del monitor objetivo solo se informa de él: no mueve nada.
    pub on_target: bool,
    /// Última vez que se supo que era el que se veía en su ventana.
    pub shown_at: Ms,
    pub failed: bool,
    /// Ya se avisó de este pendiente, o el usuario eligió ir al juego sabiéndolo.
    pub notified: bool,
    pub read_ms: Ms,
    /// Peticiones sin responder.
    pub requests: Vec<Option<String>>,
    pub answered: Vec<String>,
    pub answered_at: Ms,
}

impl Agent {
    pub fn new(id: AgentId, layer: Layer, now: Ms) -> Self {
        Agent {
            id,
            layer,
            state: AgentState::Idle,
            since: now,
            last_event: now,
            last_sent: 0,
            surface: None,
            enabled: true,
            on_target: true,
            shown_at: 0,
            failed: false,
            notified: false,
            read_ms: 0,
            requests: Vec::new(),
            answered: Vec::new(),
            answered_at: 0,
        }
    }

    pub fn set(&mut self, state: AgentState, now: Ms) {
        if self.state != state {
            self.state = state;
            self.since = now;
            self.notified = false;
        }
        self.read_ms = 0;
        if state != AgentState::DoneUnread {
            self.failed = false;
        }
        if !matches!(state, AgentState::WaitingApproval | AgentState::BusyProvisional) {
            self.requests.clear();
            self.answered.clear();
        }
    }

    /// Sin superficie no hay adónde volver, así que no provoca cambios.
    pub fn takes_part(&self) -> bool {
        self.enabled && self.on_target && self.surface.is_some()
    }

    pub fn is_pending(&self) -> bool {
        matches!(self.state, AgentState::WaitingApproval | AgentState::DoneUnread)
    }

    /// Responde a la petición más antigua. Devuelve si no queda ninguna.
    pub fn answer(&mut self, now: Ms) -> bool {
        // «1» seguido de Enter es una sola respuesta.
        if now < self.answered_at + 300 {
            return false;
        }
        self.answered_at = now;
        if !self.requests.is_empty()
            && let Some(r) = self.requests.remove(0)
        {
            self.answered.push(r);
        }
        self.requests.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AgentView {
    pub id: AgentId,
    pub layer: Layer,
    pub state: AgentState,
    pub since: Ms,
    pub composing: bool,
    pub enabled: bool,
    pub located: bool,
    pub on_target: bool,
    pub failed: bool,
    pub stale: bool,
}
