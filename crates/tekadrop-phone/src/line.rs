//! The connection to the app: one JSON message per line, over a private Unix
//! socket. A line can carry open files, because Android hands files over open
//! and without a path.

use std::io::{IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::Mutex;

use rustix::net::{recvmsg, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

/// Longest line (pictures and lists of folders come as open files): an inbox text of 256 KB, clipboard text of 1 MB, escaped.
const LINE_MAX: usize = 8 << 20;

pub struct Writer(Mutex<UnixStream>);

impl Writer {
    pub fn new(stream: UnixStream) -> Self {
        Self(Mutex::new(stream))
    }

    pub fn send(&self, message: &serde_json::Value) {
        let mut line = message.to_string();
        line.push('\n');
        let mut stream = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(error) = stream.write_all(line.as_bytes()) {
            // The reader notices the same and ends the program.
            tracing::warn!(%error, "the app cannot be reached");
        }
    }
}

pub struct Reader {
    stream: UnixStream,
    rest: Vec<u8>,
    files: Vec<OwnedFd>,
}

impl Reader {
    pub fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            rest: Vec::new(),
            files: Vec::new(),
        }
    }

    /// The next line and the files that came with it. `None`: the app is gone.
    pub fn next(&mut self) -> std::io::Result<Option<(Vec<u8>, Vec<OwnedFd>)>> {
        let mut looked = 0;
        loop {
            if let Some(end) = self.rest[looked..].iter().position(|b| *b == b'\n') {
                let mut line: Vec<u8> = self.rest.drain(..=looked + end).collect();
                line.pop();
                return Ok(Some((line, std::mem::take(&mut self.files))));
            }
            looked = self.rest.len();
            if looked > LINE_MAX {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            let mut buffer = [0u8; 65_536];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(8))];
            let mut extra = RecvAncillaryBuffer::new(&mut space);
            let read = recvmsg(
                &self.stream,
                &mut [IoSliceMut::new(&mut buffer)],
                &mut extra,
                RecvFlags::CMSG_CLOEXEC,
            )?;
            for message in extra.drain() {
                if let RecvAncillaryMessage::ScmRights(files) = message {
                    self.files.extend(files);
                }
            }
            if read.bytes == 0 {
                return Ok(None);
            }
            self.rest.extend_from_slice(&buffer[..read.bytes]);
        }
    }
}
