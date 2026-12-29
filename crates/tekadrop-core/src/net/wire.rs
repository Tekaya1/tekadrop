//! Frames and messages. JSON for messages, so that other languages can
//! implement them; raw bytes for file contents.

use bytes::Bytes;
use quinn::{RecvStream, SendStream};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{text, Error, Result};

/// Largest message and largest piece of a file.
pub const MESSAGE_MAX: usize = 256 * 1024;
pub const DATA_MAX: usize = 1024 * 1024;

const MESSAGE: u8 = 0;
const DATA: u8 = 1;

/// Why a connection was closed.
pub mod close {
    pub const BYE: u32 = 0;
    pub const NOT_TRUSTED: u32 = 1;
    pub const BUSY: u32 = 2;
    pub const PROTOCOL: u32 = 3;
    pub const PAUSED: u32 = 4;
}
/// Why a stream was stopped.
pub const CANCELLED: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub os: String,
    pub color: String,
    pub version: String,
    /// What it understands beyond pairing and files.
    #[serde(default)]
    pub features: Vec<String>,
}

impl Profile {
    /// Nothing another device says about itself is shown as it came.
    pub fn cleaned(self) -> Self {
        let or = |text: &str, max, other: &str| {
            let clean = text::clean_label(text, max);
            if clean.is_empty() {
                other.to_string()
            } else {
                clean
            }
        };
        let known = ["apricot", "lemon", "mint", "sky", "lilac", "rose"];
        Self {
            name: or(&self.name, crate::settings::DEVICE_NAME_MAX, "?"),
            os: or(&self.os, 60, "?"),
            color: if known.contains(&self.color.as_str()) {
                self.color
            } else {
                "sky".into()
            },
            version: or(&self.version, 20, "?"),
            features: self.features.into_iter().take(16).collect(),
        }
    }
}

/// The first message of every stream says what the stream is for.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Open {
    Hello {
        profile: Profile,
    },
    #[serde(rename_all = "camelCase")]
    Pair {
        profile: Profile,
        link_proof: Option<String>,
    },
    Transfer(Offer),
    /// Clipboard text of `bytes` bytes follows. `at` is the sender's clock and
    /// only orders its own messages.
    Clipboard {
        at: i64,
        bytes: u32,
    },
    /// A picture from the clipboard; `bytes` bytes of a PNG file follow.
    Picture {
        at: i64,
        bytes: u32,
    },
    /// An inbox item whose text follows.
    #[serde(rename_all = "camelCase")]
    Item {
        id: String,
        snippet: bool,
        tags: Vec<String>,
        created_at: i64,
        bytes: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ShareReply {
    Accepted,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub id: String,
    /// Totals, checked against the entries that follow.
    pub files: u64,
    pub bytes: u64,
    pub entries: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Names from the chosen file or folder down to this entry.
    pub path: Vec<String>,
    #[serde(default)]
    pub folder: bool,
    #[serde(default)]
    pub size: u64,
    /// Milliseconds since 1970.
    #[serde(default)]
    pub modified: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FromSender {
    Entries {
        entries: Vec<Entry>,
    },
    File {
        index: u32,
        offset: u64,
    },
    /// `sha256` is missing when the file changed or could not be read.
    FileEnd {
        sha256: Option<String>,
    },
    Pause,
    Resume,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FromReceiver {
    /// Continue with entry `index` at `offset`.
    Accept {
        index: u32,
        offset: u64,
    },
    Decline {
        reason: String,
    },
    Pause,
    Resume,
    Done {
        failed: u32,
        mismatch: bool,
    },
}

pub async fn send<T: Serialize>(stream: &mut SendStream, message: &T) -> Result<()> {
    let body = serde_json::to_vec(message)?;
    if body.len() > MESSAGE_MAX {
        return Err(Error::Protocol("message too long"));
    }
    let mut frame = Vec::with_capacity(body.len() + 5);
    frame.push(MESSAGE);
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    stream.write_all(&frame).await?;
    Ok(())
}

pub async fn send_data(stream: &mut SendStream, data: Bytes) -> Result<()> {
    debug_assert!(!data.is_empty() && data.len() <= DATA_MAX);
    let mut head = [DATA, 0, 0, 0, 0];
    head[1..].copy_from_slice(&(data.len() as u32).to_be_bytes());
    stream
        .write_all_chunks(&mut [Bytes::copy_from_slice(&head), data])
        .await?;
    Ok(())
}

pub enum Frame<T> {
    Message(T),
    Data(Bytes),
}

/// Reads one frame. The length is checked before any memory is reserved.
/// Not cancel-safe: dropping it halfway loses the place in the stream.
pub async fn receive<T: DeserializeOwned>(stream: &mut RecvStream) -> Result<Frame<T>> {
    let mut head = [0u8; 5];
    stream.read_exact(&mut head).await?;
    let length = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
    let max = match head[0] {
        MESSAGE => MESSAGE_MAX,
        DATA => DATA_MAX,
        _ => return Err(Error::Protocol("unknown frame")),
    };
    if length == 0 || length > max {
        return Err(Error::Protocol("frame length"));
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await?;
    Ok(if head[0] == MESSAGE {
        Frame::Message(serde_json::from_slice(&body).map_err(|_| Error::Protocol("message"))?)
    } else {
        Frame::Data(body.into())
    })
}

pub async fn receive_message<T: DeserializeOwned>(stream: &mut RecvStream) -> Result<T> {
    match receive(stream).await? {
        Frame::Message(message) => Ok(message),
        Frame::Data(_) => Err(Error::Protocol("data where a message belongs")),
    }
}
