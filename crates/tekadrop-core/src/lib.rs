//! The TekaDrop engine.
//!
//! Everything here works without a window, so the desktop app, tests and
//! future platforms share the same rules. Networking is in [`net`].

pub mod clipboard;
pub mod database;
pub mod devices;
pub mod error;
pub mod inbox;
pub mod net;
pub mod notice;
pub mod outbox;
pub mod picture;
pub mod secrets;
pub mod settings;
pub mod system;
pub mod text;
pub mod transfers;

pub use database::Database;
pub use error::{Error, Result};
