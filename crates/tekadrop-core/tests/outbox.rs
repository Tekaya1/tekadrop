use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tekadrop_core::outbox::{Outbox, State};

async fn settle(outbox: &Outbox) {
    for _ in 0..500 {
        if outbox.list().iter().all(|e| e.state != State::Measuring) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("measuring never finished");
}

#[tokio::test]
async fn measures_files_and_folders_without_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Photos");
    std::fs::create_dir_all(folder.join("2026")).unwrap();
    std::fs::write(folder.join("a.jpg"), [0; 100]).unwrap();
    std::fs::write(folder.join("2026/b.jpg"), [0; 50]).unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello").unwrap();

    let changes = Arc::new(AtomicUsize::new(0));
    let seen = changes.clone();
    let outbox = Outbox::new(move || {
        seen.fetch_add(1, Ordering::Relaxed);
    });
    outbox.add([folder.clone(), file.clone(), folder.join("../note.txt")]);
    settle(&outbox).await;
    let list = outbox.list();
    assert_eq!(list.len(), 2);
    assert_eq!(
        (
            list[0].name.as_str(),
            list[0].is_folder,
            list[0].files,
            list[0].bytes
        ),
        ("Photos", true, 2, 150)
    );
    assert_eq!((list[1].files, list[1].bytes), (1, 5));
    assert!(changes.load(Ordering::Relaxed) >= 3);
    // Nothing that reaches the interface contains the path.
    let json = serde_json::to_string(&list).unwrap();
    assert!(!json.contains(dir.path().to_str().unwrap()));

    outbox.remove(&list[0].id).unwrap();
    assert!(outbox.remove(&list[0].id).is_err());
    outbox.clear();
    assert!(outbox.list().is_empty());
}

#[tokio::test]
async fn missing_files_are_reported_not_hidden() {
    let outbox = Outbox::new(|| {});
    outbox.add(["/definitely/not/here.txt".into()]);
    assert_eq!(outbox.list()[0].state, State::Unreadable);
}

/// Windows really takes the room, so less there, but more than 32 bits hold.
const HUGE: u64 = if cfg!(windows) { 5 << 30 } else { 50 << 30 };

#[tokio::test]
async fn size_of_a_huge_file_is_read_without_reading_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.iso");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(HUGE)
        .unwrap();
    let outbox = Outbox::new(|| {});
    outbox.add([path]);
    settle(&outbox).await;
    assert_eq!(outbox.list()[0].bytes, HUGE);
}

#[cfg(unix)]
#[tokio::test]
async fn links_inside_a_folder_are_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secret"), "0123456789").unwrap();
    let folder = dir.path().join("shared");
    std::fs::create_dir(&folder).unwrap();
    std::os::unix::fs::symlink(dir.path().join("secret"), folder.join("link")).unwrap();
    std::os::unix::fs::symlink(&folder, folder.join("loop")).unwrap();
    let outbox = Outbox::new(|| {});
    outbox.add([folder]);
    settle(&outbox).await;
    let entry = &outbox.list()[0];
    assert_eq!((entry.files, entry.bytes, entry.skipped), (0, 0, 2));
}
