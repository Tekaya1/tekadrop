//! Names that come from another device, made safe for every system.

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::wire::Entry;
use crate::{Error, Result};

const NAME_MAX: usize = 200;
const DEPTH_MAX: usize = 64;

/// Refuses any path that tries to leave its folder. Honest devices never send
/// one, so the whole offer is refused, not repaired.
pub fn check(entry: &Entry) -> Result<()> {
    let bad = Err(Error::Protocol("unsafe path"));
    if entry.path.is_empty() || entry.path.len() > DEPTH_MAX {
        return bad;
    }
    for name in &entry.path {
        if name.is_empty()
            || name.len() > 1024
            || name == "."
            || name == ".."
            || name.contains(['/', '\\', '\0'])
        {
            return bad;
        }
    }
    if entry.folder && entry.size != 0 {
        return bad;
    }
    Ok(())
}

/// A single name that is ordinary on Windows, macOS and Linux: no reserved
/// characters (`a:b` would be a hidden stream on Windows), no device names,
/// no hidden or direction-changing characters ("exe.gpj" tricks).
pub fn safe(name: &str) -> String {
    let mut out: String = name
        .chars()
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'))
        .map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    // Windows drops these silently, which would change the name.
    out.truncate(out.trim_end_matches(['.', ' ']).len());
    let out = out.trim_start();
    let stem = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            n.chars().count() == 1 && n.chars().all(|c| matches!(c, '1'..='9' | '¹' | '²' | '³'))
        })
    };
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT");
    let out = if reserved || out.is_empty() {
        format!("_{out}")
    } else {
        out.to_string()
    };
    shorten(&out)
}

fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= 20 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// Cuts a long name in the middle of its stem, and keeps the extension.
fn shorten(name: &str) -> String {
    if name.len() <= NAME_MAX {
        return name.to_string();
    }
    let (stem, extension) = split(name);
    let mut end = NAME_MAX - extension.len();
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", stem[..end].trim_end())
}

fn numbered(name: &str, folder: bool, n: u32) -> String {
    if n == 1 {
        return name.to_string();
    }
    let (stem, extension) = if folder { (name, "") } else { split(name) };
    format!("{stem} ({n}){extension}")
}

fn first_free(
    dir: &Path,
    name: &str,
    folder: bool,
    create: impl Fn(&Path) -> std::io::Result<()>,
) -> Result<PathBuf> {
    for n in 1..10_000 {
        let path = dir.join(numbered(name, folder, n));
        match create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            // Windows answers "access denied" where a folder has that name.
            Err(_) if path.symlink_metadata().is_ok() => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::Invalid("name"))
}

/// Creates a new, empty file: `name`, or `name (2)`, `name (3)`... The system
/// guarantees that it did not exist, so nothing is ever overwritten.
pub fn reserve_file(dir: &Path, name: &str) -> Result<PathBuf> {
    first_free(dir, name, false, |p| {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map(drop)
    })
}

/// The same for a folder.
pub fn reserve_folder(dir: &Path, name: &str) -> Result<PathBuf> {
    first_free(dir, name, true, |p| std::fs::create_dir(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &[&str]) -> Entry {
        Entry {
            path: path.iter().map(|s| s.to_string()).collect(),
            folder: false,
            size: 1,
            modified: None,
        }
    }

    #[test]
    fn paths_that_leave_the_folder_are_refused() {
        for bad in [
            &[][..],
            &[".."],
            &["a", "..", "b"],
            &["."],
            &[""],
            &["a/b"],
            &["..\\x"],
            &["/etc/passwd"],
            &["C:\\x"],
            &["a\0"],
        ] {
            assert!(check(&entry(bad)).is_err(), "{bad:?}");
        }
        assert!(check(&entry(&["Photos", "...", "été.jpg"])).is_ok());
        assert!(check(&entry(&["x"; 65])).is_err());
    }

    #[test]
    fn names_become_ordinary() {
        for (from, to) in [
            ("report.pdf", "report.pdf"),
            ("été 😀.jpg", "été 😀.jpg"),
            ("file.txt:evil", "file.txt_evil"),
            ("C:", "C_"),
            ("a?.txt. . ", "a_.txt"),
            ("NUL", "_NUL"),
            ("con.txt", "_con.txt"),
            ("COM1 .log", "_COM1 .log"),
            ("COMET.txt", "COMET.txt"),
            ("photo\u{202e}gpj.exe", "photogpj.exe"),
            ("...", "_"),
            ("a\nb", "a_b"),
        ] {
            assert_eq!(safe(from), to, "{from:?}");
        }
        let long = safe(&format!("{}.tar.gz", "é".repeat(300)));
        assert!(long.len() <= NAME_MAX && long.ends_with(".gz"));
    }

    #[test]
    fn existing_files_are_never_touched() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "mine").unwrap();
        std::fs::create_dir(dir.path().join("a (2).txt")).unwrap();
        assert_eq!(
            reserve_file(dir.path(), "a.txt").unwrap(),
            dir.path().join("a (3).txt")
        );
        assert_eq!(std::fs::read(dir.path().join("a.txt")).unwrap(), b"mine");
        assert_eq!(
            reserve_folder(dir.path(), "a.txt").unwrap(),
            dir.path().join("a.txt (2)")
        );
    }
}
