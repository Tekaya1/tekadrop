use crate::net::pairing::Refusal;
use serde::{ser::SerializeStruct, Serialize, Serializer};

pub type Result<T> = std::result::Result<T, Error>;

/// Every failure has a stable code. The interface translates the code; the
/// technical text goes to the log only, so paths and queries never reach it.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("database could not be upgraded: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("file error: {0}")]
    Io(std::io::Error),
    #[error("stored data is not readable: {0}")]
    Corrupt(#[from] serde_json::Error),
    #[error("not found")]
    NotFound,
    #[error("the text is empty")]
    Empty,
    #[error("the text is too long")]
    TooLong,
    #[error("invalid value for {0}")]
    Invalid(&'static str),
    #[error("the folder cannot be written to")]
    FolderNotWritable,
    #[error("clipboard error: {0}")]
    Clipboard(String),
    #[error("system error: {0}")]
    System(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("the other device broke the protocol: {0}")]
    Protocol(&'static str),
    #[error("the other device cannot be reached")]
    Unreachable,
    #[error("the other device is not trusted")]
    NotTrusted,
    #[error("the other device refused to pair: {0:?}")]
    PairingRefused(Refusal),
    #[error("the pairing was declined")]
    PairingDeclined,
    #[error("cancelled")]
    Cancelled,
    #[error("the other device declined: {0}")]
    Declined(&'static str),
    #[error("not enough disk space")]
    DiskFull,
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Database(_) | Self::Migration(_) | Self::Corrupt(_) => "database",
            Self::Io(_) => "file",
            Self::NotFound => "notFound",
            Self::Empty => "empty",
            Self::TooLong => "tooLong",
            Self::Invalid(_) => "invalid",
            Self::FolderNotWritable => "folderNotWritable",
            Self::Clipboard(_) => "clipboard",
            Self::System(_) => "system",
            Self::Network(_) => "network",
            Self::Protocol(_) => "protocol",
            Self::Unreachable => "unreachable",
            Self::NotTrusted => "notTrusted",
            Self::PairingRefused(Refusal::NotReady) => "pairNotReady",
            Self::PairingRefused(Refusal::Busy) => "pairBusy",
            Self::PairingRefused(Refusal::BadLink) => "pairBadLink",
            Self::PairingDeclined => "pairDeclined",
            Self::Cancelled => "cancelled",
            Self::Declined(reason) => reason,
            Self::DiskFull => "diskFull",
        }
    }
}

impl Serialize for Error {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("Error", 1)?;
        s.serialize_field("code", self.code())?;
        s.end()
    }
}

macro_rules! from_network {
    ($($kind:ty),*) => {$(
        impl From<$kind> for Error {
            fn from(error: $kind) -> Self {
                Self::Network(error.to_string())
            }
        }
    )*};
}
from_network!(
    quinn::ConnectError,
    quinn::ConnectionError,
    quinn::ClosedStream
);

/// A stream ended on purpose is a cancellation, not a network fault.
impl From<quinn::ReadExactError> for Error {
    fn from(error: quinn::ReadExactError) -> Self {
        match error {
            quinn::ReadExactError::ReadError(quinn::ReadError::Reset(_)) => Self::Cancelled,
            error => Self::Network(error.to_string()),
        }
    }
}

impl From<quinn::WriteError> for Error {
    fn from(error: quinn::WriteError) -> Self {
        match error {
            quinn::WriteError::Stopped(_) => Self::Cancelled,
            error => Self::Network(error.to_string()),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Self::DiskFull,
            _ => Self::Io(error),
        }
    }
}
