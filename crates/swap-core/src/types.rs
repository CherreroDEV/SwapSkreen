use serde::{Deserialize, Serialize};

/// Milisegundos de un reloj que no retrocede, con origen en la época Unix.
pub type Ms = u64;

/// `<origen>:<sesión>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentId(pub String);

/// Lugar exacto donde vive un agente (ventana, pestaña y panel). Opaco para el motor.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Surface(pub String);

/// De dónde sale lo que se sabe de un agente, de menos a más fiable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    EnterVisual,
    Uia,
    Title,
    Hooks,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Adaptive,
    All,
    Immediate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnPolicy {
    #[default]
    First,
    All,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub mode: Mode,
    pub grace_ms: Ms,
    /// Estabilidad exigida en los modos Todos e Inmediato.
    pub settle_ms: Ms,
    pub reevaluate_after_idle_ms: Ms,
    /// Tiempo sin teclas tras el que se deja de considerar que alguien escribe.
    pub composing_ms: Ms,
    /// Tiempo visible, con el usuario activo, para dar por leído a un agente terminado.
    pub visible_read_ms: Ms,
    /// Sin entrada durante este tiempo, el usuario se considera ausente.
    pub user_active_ms: Ms,
    pub return_policy: ReturnPolicy,
    pub approval_always_interrupts: bool,
    pub approval_settle_ms: Ms,
    pub prewarn_ms: Ms,
    pub postpone_ms: Ms,
    /// Sin noticias durante este tiempo, un agente ocupado deja de contar.
    pub stale_ms: Ms,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::Adaptive,
            grace_ms: 3_000,
            settle_ms: 400,
            reevaluate_after_idle_ms: 8_000,
            composing_ms: 5_000,
            visible_read_ms: 15_000,
            user_active_ms: 60_000,
            return_policy: ReturnPolicy::First,
            approval_always_interrupts: true,
            approval_settle_ms: 300,
            prewarn_ms: 1_500,
            postpone_ms: 30_000,
            stale_ms: 30 * 60_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Dev,
    Game,
    #[default]
    Away,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Enter,
    /// Número, `y` o `n`: puede responder a un permiso.
    Answer,
    Other,
}

/// Lo que cuenta un agente por sus hooks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    SessionStarted,
    SessionEnded,
    PromptSubmitted,
    /// `request` identifica la petición sin revelar su contenido.
    NeedsApproval { request: Option<String> },
    ToolFinished { request: Option<String>, started_at: Option<Ms> },
    TurnCompleted { background_agents: u32 },
    TurnFailed,
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    ForceGame,
    ReturnToAgent {
        #[serde(default)]
        agent: Option<AgentId>,
        #[serde(default = "yes")]
        pause: bool,
    },
    NextReady,
    Postpone,
    MarkRead {
        #[serde(default)]
        agent: Option<AgentId>,
    },
    CancelGrace,
    SetMode { mode: Mode },
    SetEnabled { enabled: bool },
    ToggleEnabled,
    SetAgentEnabled { agent: AgentId, enabled: bool },
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Signal { agent: AgentId, layer: Layer, sent_at: Ms, signal: Signal },
    /// Se ha averiguado dónde vive un agente.
    Bound { agent: AgentId, surface: Surface },
    /// Si la ventana del agente está en el monitor objetivo.
    OnTarget { agent: AgentId, yes: bool },
    /// Qué hay delante y qué superficies se ven.
    Context { place: Place, focused: Option<Surface>, visible: Vec<Surface> },
    /// Tecla en la superficie enfocada. Sin modificadores sueltos.
    Key(KeyKind),
    /// Movimiento, clic o rueda sobre una superficie.
    Pointer { over: Option<Surface> },
    /// Última entrada del usuario en todo el sistema.
    UserInput { at: Ms },
    GameAvailable(bool),
    Locked(bool),
    SwitchDone { ok: bool },
    Command(Command),
    Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    ToGame,
    ToDev { agent: AgentId, from_game: bool, pause: bool },
    Prewarn { agent: AgentId },
    PrewarnCancelled,
}
