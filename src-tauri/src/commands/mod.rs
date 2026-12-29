//! The only doors between the interface and the engine. Each command is thin:
//! rules live in `tekadrop-core`.

pub mod app;
pub mod clipboard;
pub mod devices;
pub mod inbox;
pub mod transfer;

use serde::Serialize;
use tekadrop_core::Error;

/// An error on its way to the interface. The detail is logged here, once, and
/// the interface receives only the code.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Failure(Error);

impl<E: Into<Error>> From<E> for Failure {
    fn from(error: E) -> Self {
        let error = error.into();
        tracing::warn!(code = error.code(), detail = %error, "command failed");
        Self(error)
    }
}

pub type Reply<T> = Result<T, Failure>;
