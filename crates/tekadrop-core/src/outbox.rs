//! Files chosen for sending.
//!
//! Paths stay in here. Whoever displays the outbox sees names, sizes and an
//! id, so a compromised interface cannot name a file that was never picked.
//! Files are measured, not read into memory.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::{Error, Result};

const REPORT_EVERY: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Measuring,
    Ready,
    /// The file or folder is gone or cannot be read.
    Unreadable,
}

/// A file or folder inside a folder that only the shell can look into.
#[derive(Debug, Clone)]
pub struct Listed {
    /// Names below the chosen folder.
    pub path: Vec<String>,
    pub folder: bool,
    pub size: u64,
    /// Milliseconds since 1970.
    pub modified: Option<i64>,
    /// How the shell finds it again.
    pub key: String,
}

/// Opens a listed file when its turn comes. Thousands cannot be open at once.
pub type Opener = Arc<dyn Fn(&str) -> std::io::Result<File> + Send + Sync>;

/// Something to send.
#[derive(Clone)]
pub enum Picked {
    Path(PathBuf),
    /// A file that is already open. Android gives apps an open file and no
    /// path they could use.
    Opened {
        name: String,
        file: Arc<File>,
    },
    /// A folder on Android: a list, and someone who opens the files.
    Folder {
        name: String,
        inside: Arc<Vec<Listed>>,
        open: Opener,
    },
    /// One file of such a folder.
    Remote {
        key: String,
        open: Opener,
    },
}

impl From<PathBuf> for Picked {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub is_folder: bool,
    pub files: u64,
    pub bytes: u64,
    /// Links and unreadable files inside a folder. They will not be sent.
    pub skipped: u64,
    pub state: State,
}

struct Slot {
    entry: Entry,
    picked: Picked,
    cancel: CancellationToken,
}

type OnChange = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Outbox {
    slots: Arc<Mutex<Vec<Slot>>>,
    on_change: OnChange,
}

#[derive(Default, Clone, Copy)]
struct Measure {
    files: u64,
    bytes: u64,
    skipped: u64,
}

impl Outbox {
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            slots: Arc::default(),
            on_change: Arc::new(on_change),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Slot>> {
        // The list stays valid even if a holder panicked between two updates.
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn list(&self) -> Vec<Entry> {
        self.lock().iter().map(|s| s.entry.clone()).collect()
    }

    /// Adds files and folders and measures them in the background. Something
    /// already in the list is not added twice. Must run inside a Tokio runtime.
    pub fn add(&self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            // Follows a link the person picked on purpose, and removes `..`.
            let real = path.canonicalize();
            let readable = real.is_ok();
            let real = real.unwrap_or(path);
            let id = crate::database::new_id();
            let cancel = CancellationToken::new();
            {
                let mut slots = self.lock();
                if slots
                    .iter()
                    .any(|s| matches!(&s.picked, Picked::Path(p) if *p == real))
                {
                    continue;
                }
                slots.push(Slot {
                    entry: Entry {
                        id: id.clone(),
                        name: display_name(&real),
                        is_folder: real.is_dir(),
                        files: 0,
                        bytes: 0,
                        skipped: 0,
                        state: if readable {
                            State::Measuring
                        } else {
                            State::Unreadable
                        },
                    },
                    picked: Picked::Path(real.clone()),
                    cancel: cancel.clone(),
                });
            }
            if readable {
                let outbox = self.clone();
                tokio::task::spawn_blocking(move || outbox.measure(&id, &real, &cancel));
            }
        }
        (self.on_change)();
    }

    /// Adds a file that is already open.
    pub fn add_opened(&self, name: &str, file: File) -> Result<()> {
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(Error::Invalid("file"));
        }
        self.lock().push(Slot {
            entry: Entry {
                id: crate::database::new_id(),
                name: crate::net::names::safe(name),
                is_folder: false,
                files: 1,
                bytes: meta.len(),
                skipped: 0,
                state: State::Ready,
            },
            picked: Picked::Opened {
                name: crate::net::names::safe(name),
                file: Arc::new(file),
            },
            cancel: CancellationToken::new(),
        });
        (self.on_change)();
        Ok(())
    }

    /// Adds a folder that the shell has listed.
    pub fn add_listed(&self, name: &str, inside: Vec<Listed>, skipped: u64, open: Opener) {
        let name = crate::net::names::safe(name);
        self.lock().push(Slot {
            entry: Entry {
                id: crate::database::new_id(),
                name: name.clone(),
                is_folder: true,
                files: inside.iter().filter(|f| !f.folder).count() as u64,
                bytes: inside.iter().map(|f| f.size).sum(),
                skipped,
                state: State::Ready,
            },
            picked: Picked::Folder {
                name,
                inside: Arc::new(inside),
                open,
            },
            cancel: CancellationToken::new(),
        });
        (self.on_change)();
    }

    fn measure(&self, id: &str, path: &Path, cancel: &CancellationToken) {
        let mut last = Instant::now();
        let result = measure(path, cancel, |so_far| {
            if last.elapsed() >= REPORT_EVERY {
                last = Instant::now();
                self.update(id, so_far, State::Measuring);
            }
        });
        if cancel.is_cancelled() {
            return;
        }
        match result {
            Ok(total) => self.update(id, total, State::Ready),
            Err(error) => {
                tracing::warn!(code = error.code(), "a chosen file could not be measured");
                self.update(id, Measure::default(), State::Unreadable);
            }
        }
    }

    fn update(&self, id: &str, m: Measure, state: State) {
        if let Some(slot) = self.lock().iter_mut().find(|s| s.entry.id == id) {
            slot.entry.files = m.files;
            slot.entry.bytes = m.bytes;
            slot.entry.skipped = m.skipped;
            slot.entry.state = state;
        }
        (self.on_change)();
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        {
            let mut slots = self.lock();
            let index = slots
                .iter()
                .position(|s| s.entry.id == id)
                .ok_or(Error::NotFound)?;
            slots.remove(index).cancel.cancel();
        }
        (self.on_change)();
        Ok(())
    }

    /// Hands over everything readable for sending and empties the list.
    /// Refuses while something is still being measured, so that what was
    /// shown is what is sent.
    pub fn take(&self) -> Result<Vec<Picked>> {
        let paths = {
            let mut slots = self.lock();
            if slots.iter().any(|s| s.entry.state == State::Measuring) {
                return Err(Error::Invalid("still measuring"));
            }
            let ready = |s: &Slot| s.entry.state == State::Ready;
            if !slots.iter().any(ready) {
                return Err(Error::Empty);
            }
            slots.drain(..).filter(ready).map(|s| s.picked).collect()
        };
        (self.on_change)();
        Ok(paths)
    }

    pub fn clear(&self) {
        for slot in self.lock().drain(..) {
            slot.cancel.cancel();
        }
        (self.on_change)();
    }
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        // A whole drive has no file name.
        .unwrap_or_else(|| {
            let full = path.to_string_lossy();
            full.strip_prefix(r"\\?\").unwrap_or(&full).to_string()
        })
}

fn measure(
    path: &Path,
    cancel: &CancellationToken,
    mut progress: impl FnMut(Measure),
) -> Result<Measure> {
    let mut m = Measure::default();
    let root = std::fs::metadata(path)?;
    if root.is_file() {
        // Opening proves the file can be read, not just seen.
        File::open(path)?;
        return Ok(Measure {
            files: 1,
            bytes: root.len(),
            skipped: 0,
        });
    }
    if !root.is_dir() {
        return Err(Error::Invalid("file type"));
    }
    std::fs::read_dir(path)?;
    // Links inside a folder are skipped: they could lead outside of it.
    for entry in walkdir::WalkDir::new(path).follow_links(false) {
        if cancel.is_cancelled() {
            break;
        }
        match entry {
            Ok(e) if e.file_type().is_dir() => {}
            Ok(e) if e.file_type().is_file() => match e.metadata() {
                Ok(meta) => {
                    m.files += 1;
                    m.bytes += meta.len();
                }
                Err(_) => m.skipped += 1,
            },
            _ => m.skipped += 1,
        }
        progress(m);
    }
    Ok(m)
}
