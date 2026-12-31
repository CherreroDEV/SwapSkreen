use serde::{Deserialize, Serialize};
use swap_core::{AgentId, Signal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    SessionStarted,
    SessionEnded,
    PromptSubmitted,
    PermissionRequested,
    QuestionAsked,
    ToolFinished,
    TurnCompleted,
    TurnFailed,
    TurnInterrupted,
    /// Solo cambia el recuento de tareas.
    TaskChanged,
}

/// Progreso contable. Los identificadores no dicen de qué trata la tarea.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tasks {
    Created(String),
    Completed(String),
    /// El plan entero: hechas y totales.
    Plan { done: u32, total: u32 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    pub agents: u32,
    pub shells: u32,
}

/// De dónde viene el suceso; sirve para localizar la ventana.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Origin {
    pub agent_pid: u32,
    pub agent_started_at: u64,
    pub ancestor_pids: Vec<u32>,
    pub wt_session: Option<String>,
    pub elevated: bool,
}

/// Solo metadatos: ni prompt, ni respuesta, ni argumentos.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEvent {
    pub v: u32,
    pub event_id: String,
    pub source: String,
    pub session_id: String,
    pub kind: Kind,
    pub sent_at_ms: u64,
    #[serde(default)]
    pub turn_id: Option<String>,
    #[serde(default)]
    pub request_fingerprint: Option<String>,
    /// Inicio de la herramienta que ha terminado, si el agente lo informa.
    #[serde(default)]
    pub tool_started_at_ms: Option<u64>,
    #[serde(default)]
    pub background: Background,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Tasks>,
    /// Resumen de la tarea, hasta 36 caracteres. Solo se envía si el usuario lo permite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// El prompt no lo ha escrito el usuario.
    #[serde(default)]
    pub automatic: bool,
    #[serde(default)]
    pub cwd_name: String,
    #[serde(default)]
    pub origin: Origin,
}

impl WireEvent {
    pub fn agent(&self) -> AgentId {
        AgentId(format!("{}:{}", self.source, self.session_id))
    }

    /// `None`: no afecta al estado del agente.
    pub fn signal(&self) -> Option<Signal> {
        let request = self.request_fingerprint.clone();
        Some(match self.kind {
            Kind::SessionStarted => Signal::SessionStarted,
            Kind::SessionEnded => Signal::SessionEnded,
            Kind::PromptSubmitted => Signal::PromptSubmitted,
            Kind::PermissionRequested | Kind::QuestionAsked => Signal::NeedsApproval { request },
            Kind::ToolFinished => Signal::ToolFinished { request, started_at: self.tool_started_at_ms },
            Kind::TurnCompleted => Signal::TurnCompleted { background_agents: self.background.agents },
            Kind::TurnFailed => Signal::TurnFailed,
            Kind::TurnInterrupted => Signal::Interrupted,
            Kind::TaskChanged => return None,
        })
    }
}

/// `runtime.json`: cómo encontrar la instancia en marcha.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runtime {
    pub port: u16,
    pub pid: u32,
    pub token: String,
    /// El usuario permite mostrar en qué trabaja cada agente. Sin esto, el relé no envía ningún resumen.
    #[serde(default)]
    pub titles: bool,
}
