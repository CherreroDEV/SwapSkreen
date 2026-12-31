//! Contrato local v1 (§7): HTTP en 127.0.0.1 con token.
mod client;
mod server;
mod wire;

pub use client::{Client, ClientError};
pub use server::{Incoming, Server, StateBoard};
pub use wire::*;

pub const PREFERRED_PORT: u16 = 47615;
pub const MAX_BODY: usize = 16 * 1024;

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("Windows no proporcionó números aleatorios");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}
