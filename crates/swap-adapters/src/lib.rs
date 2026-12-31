//! Traduce los hooks de cada agente al contrato común e instala sus entradas.
pub mod desktop;
pub mod install;
mod translate;

pub use translate::{Source, Translated, translate};
pub mod title;
pub mod visual;
