//! HUD, selector de juegos e icono de bandeja. No conoce el motor: recibe un modelo y devuelve acciones.
pub mod dialog;
mod model;
pub mod paint;
mod place;
pub mod scene;
mod tray;
mod ui;

pub use model::{Action, AgentRow, GameView, HudState, PhaseView, Recent};
pub use place::Placement;
pub use ui::{Ui, UiEvent, View};
