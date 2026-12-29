//! Everything between two devices.
//!
//! `docs/PROTOCOL.md` describes what goes over the wire, for other
//! implementations. Trust rests on one thing only: the public key stored when
//! a pairing was confirmed. Discovery, addresses and names prove nothing.

pub mod discovery;
pub mod identity;
pub mod names;
pub mod node;
pub mod pairing;
pub mod share;
pub mod transfer;
pub(crate) mod wire;

#[cfg(test)]
mod tests;

pub use identity::{FileKeyStore, KeyStore};
pub use node::{Config, Event, Node};

/// UDP port tried first, so a known address keeps working after a restart.
pub const DEFAULT_PORT: u16 = 47823;
