use swap_core::{AgentId, AgentState, Mode, Ms};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    ToggleEnabled,
    CycleMode,
    SetMode(Mode),
    ToggleCollapsed,
    CancelGrace,
    JumpNow,
    MarkRead,
    GoTo(AgentId),
    Postpone,
    ReturnNoPause,
    ToggleResume,
    OpenLauncher,
    Launch(String),
    Browse,
    CloseLauncher,
    DismissNotice,
    OpenSettings,
    /// Reanuda un juego congelado sin ir a él.
    ThawGame,
    RestartAsAdmin,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentRow {
    pub id: AgentId,
    pub label: String,
    pub state: AgentState,
    pub since: Ms,
    pub failed: bool,
    pub stale: bool,
    pub located: bool,
    pub on_target: bool,
    /// Windows impide controlar su ventana.
    pub blocked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameView {
    pub name: String,
    pub on_target: bool,
    /// Es de administrador y SwapSkreen no.
    pub blocked: bool,
    pub resume: bool,
    /// SwapSkreen ha congelado su proceso.
    pub frozen: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum PhaseView {
    #[default]
    None,
    Grace { until: Ms, total: Ms },
    /// `keys`: atajos de posponer y de volver sin pausar.
    Prewarn { who: String, asks: bool, until: Ms, total: Ms, keys: [String; 2] },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HudState {
    pub enabled: bool,
    pub mode: Mode,
    pub game: Option<GameView>,
    /// Nombre del juego que se está abriendo.
    pub launching: Option<String>,
    pub agents: Vec<AgentRow>,
    pub phase: PhaseView,
    pub collapsed: bool,
    pub notice: Option<String>,
}

impl Default for HudState {
    fn default() -> Self {
        HudState {
            enabled: true,
            mode: Mode::Adaptive,
            game: None,
            launching: None,
            agents: Vec::new(),
            phase: PhaseView::None,
            collapsed: false,
            notice: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub name: String,
    pub path: String,
}

impl HudState {
    pub fn finished(&self) -> usize {
        self.agents.iter().filter(|a| a.state == AgentState::DoneUnread).count()
    }

    pub fn asking(&self) -> usize {
        self.agents.iter().filter(|a| a.state == AgentState::WaitingApproval).count()
    }

    /// Cada cuánto hay que redibujar sin que cambie nada. `None`: nunca.
    pub fn refresh_ms(&self) -> Option<u32> {
        if self.phase != PhaseView::None {
            Some(100)
        } else if self.asking() > 0 {
            Some(500)
        } else if !self.collapsed && self.agents.iter().any(|a| timed(a.state)) {
            Some(1_000)
        } else {
            None
        }
    }

    /// Una explicación breve de por qué no se puede cambiar de ventana.
    pub fn admin_warning(&self) -> Option<String> {
        if let Some(g) = self.game.as_ref().filter(|g| g.blocked) {
            return Some(format!("{} es de administrador: Windows impide pausarlo o cambiar a él.", g.name));
        }
        let a = self.agents.iter().find(|a| a.blocked)?;
        Some(format!("{} es de administrador: Windows impide volver a su ventana.", a.label))
    }
}

pub fn timed(s: AgentState) -> bool {
    matches!(s, AgentState::Busy | AgentState::BusyProvisional | AgentState::WaitingApproval)
}

pub fn clock(ms: Ms) -> String {
    let s = ms / 1_000;
    if s < 3_600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{} h {:02}", s / 3_600, s / 60 % 60) }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Adaptive => "Adaptativo",
        Mode::All => "Todos",
        Mode::Immediate => "Inmediato",
    }
}
