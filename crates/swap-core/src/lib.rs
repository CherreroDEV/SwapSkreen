//! Lógica de SwapSkreen sin Windows: eventos con su instante entran, efectos salen.
mod agent;
mod engine;
mod types;

pub use agent::{AgentState, AgentView};
pub use engine::{Engine, Phase, Snapshot};
pub use types::*;
mod resume;
pub use resume::{GameKey, PauseLedger};
