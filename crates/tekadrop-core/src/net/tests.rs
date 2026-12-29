//! Two or more real devices in one process, over real sockets.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::net::UdpSocket;

use super::identity::Identity;
use super::node::Step;
use super::transfer::{State, View};
use super::wire::{self, Entry, FromReceiver, FromSender, Offer, Open, Profile};
use super::{Config, FileKeyStore, Node};
use crate::devices::DevicePatch;
use crate::transfers::{Filter, Status, Verification};
use crate::{Database, Error};

struct Device {
    node: Arc<Node>,
    db: Database,
    dir: TempDir,
}

impl Device {
    fn downloads(&self) -> PathBuf {
        self.dir.path().join("Downloads")
    }
    fn id(&self) -> &str {
        self.node.fingerprint()
    }
    fn local(&self) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], self.node.port()))
    }
    async fn transfer(&self, id: &str, wanted: State) -> View {
        until(&format!("transfer {wanted:?}"), || {
            let view = self.node.transfers().into_iter().find(|t| t.id == id)?;
            assert!(
                !view.state.ended() || view.state == wanted,
                "ended as {view:?}"
            );
            (view.state == wanted).then_some(view)
        })
        .await
    }
    async fn online(&self, id: &str, wanted: bool) {
        for _ in 0..1500 {
            if self
                .node
                .devices()
                .await
                .unwrap()
                .iter()
                .any(|d| d.device.id == id && d.online == wanted)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("device never became online={wanted}");
    }
}

async fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    for _ in 0..3000 {
        if let Some(value) = check() {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never happened: {what}");
}

async fn start_in(dir: TempDir, change: impl FnOnce(&mut Config)) -> Device {
    std::fs::create_dir_all(dir.path().join("Downloads")).unwrap();
    let db = Database::open(&dir.path().join("tekadrop.db"))
        .await
        .unwrap();
    let mut config = Config::new(
        Box::new(FileKeyStore(dir.path().join("device.key"))),
        dir.path().join("Downloads"),
    );
    config.port = 0;
    config.discovery = false;
    config.disk_reserve = 0;
    change(&mut config);
    let node = Node::start(db.clone(), config, |_| {}).await.unwrap();
    Device { node, db, dir }
}

async fn device() -> Device {
    start_in(tempfile::tempdir().unwrap(), |_| {}).await
}

fn step(d: &Device) -> Option<Step> {
    d.node.pairing().and_then(|p| p.step)
}

async fn digits(d: &Device) -> String {
    until("digits", || match step(d) {
        Some(Step::Confirm { digits }) => digits,
        Some(Step::Failed { error }) => panic!("pairing failed: {error}"),
        _ => None,
    })
    .await
}

async fn pair_at(a: &Device, b: &Device, address: SocketAddr) {
    a.node.pairing_open().unwrap();
    b.node.pairing_open().unwrap();
    a.node.pair_manually(&address.to_string()).unwrap();
    let (x, y) = tokio::join!(digits(a), digits(b));
    assert_eq!(x, y, "both screens show the same digits");
    a.node.pairing_decide(true).unwrap();
    b.node.pairing_decide(true).unwrap();
    until("pairing", || {
        (step(a) == Some(Step::Done) && step(b) == Some(Step::Done)).then_some(())
    })
    .await;
    a.online(b.id(), true).await;
    b.online(a.id(), true).await;
}

async fn pair() -> (Device, Device) {
    let (a, b) = (device().await, device().await);
    pair_at(&a, &b, b.local()).await;
    (a, b)
}

fn write(path: &Path, size: usize, seed: u8) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut x = u32::from(seed) + 1;
    let data: Vec<u8> = (0..size)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        })
        .collect();
    std::fs::write(path, data).unwrap();
    path.to_path_buf()
}

fn hash(path: &Path) -> [u8; 32] {
    Sha256::digest(std::fs::read(path).unwrap()).into()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Sends and accepts, and waits until both sides are done.
async fn deliver(a: &Device, b: &Device, paths: Vec<PathBuf>) -> String {
    let id = a.node.send_files(b.id(), paths).await.unwrap();
    b.transfer(&id, State::Asking).await;
    b.node.transfer_answer(&id, true).unwrap();
    tokio::join!(
        a.transfer(&id, State::Completed),
        b.transfer(&id, State::Completed)
    );
    id
}

// ---- pairing

#[tokio::test(flavor = "multi_thread")]
async fn pairing_needs_both_people() {
    let (a, b) = (device().await, device().await);
    a.node.pairing_open().unwrap();
    // The window is closed there: nothing pops up, the request is refused.
    a.node.pair_manually(&b.local().to_string()).unwrap();
    until("refusal", || {
        (step(&a)
            == Some(Step::Failed {
                error: "pairNotReady".into(),
            }))
        .then_some(())
    })
    .await;
    assert!(b.node.pairing().is_none());

    // One "no" is enough.
    b.node.pairing_open().unwrap();
    a.node.pair_manually(&b.local().to_string()).unwrap();
    tokio::join!(digits(&a), digits(&b));
    a.node.pairing_decide(true).unwrap();
    b.node.pairing_decide(false).unwrap();
    until("decline", || {
        (step(&a)
            == Some(Step::Failed {
                error: "pairDeclined".into(),
            }))
        .then_some(())
    })
    .await;
    assert!(a.db.devices().await.unwrap().is_empty() && b.db.devices().await.unwrap().is_empty());

    pair_at(&a, &b, b.local()).await;
    assert_eq!(a.db.devices().await.unwrap()[0].id, b.id());
    assert_eq!(b.db.devices().await.unwrap()[0].id, a.id());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_works_once_and_only_with_its_secret() {
    let (a, b, c) = (device().await, device().await, device().await);
    for d in [&a, &b, &c] {
        d.node.pairing_open().unwrap();
    }
    let link = |d: &Device, secret: Option<[u8; 32]>| {
        // The link names the network addresses; the test stays on this computer.
        let shown = d.node.pairing().unwrap().link.map(|l| l.text);
        shown.map(|text| {
            let mut link = super::pairing::Link::decode(&text).unwrap();
            link.addresses = vec![d.local()];
            link.secret = secret.unwrap_or(link.secret);
            link.encode()
        })
    };
    let Some(good) = link(&b, None) else {
        eprintln!("skipped: this computer has no network address");
        return;
    };
    c.node
        .pair_manually(&link(&b, Some([0; 32])).unwrap())
        .unwrap();
    until("bad link", || {
        (step(&c)
            == Some(Step::Failed {
                error: "pairBadLink".into(),
            }))
        .then_some(())
    })
    .await;

    a.node.pair_manually(&good).unwrap();
    // The one who shows the link still has to agree.
    until("question", || {
        (step(&b) == Some(Step::Confirm { digits: None })).then_some(())
    })
    .await;
    assert!(b.db.devices().await.unwrap().is_empty());
    b.node.pairing_decide(true).unwrap();
    a.online(b.id(), true).await;

    c.node.pair_manually(&good).unwrap();
    until("used link", || {
        (step(&c)
            == Some(Step::Failed {
                error: "pairBadLink".into(),
            }))
        .then_some(())
    })
    .await;
    assert_eq!(b.db.devices().await.unwrap().len(), 1);

    // A link that names another key never reaches a stranger.
    let mut wrong = super::pairing::Link::decode(&good).unwrap();
    wrong.fingerprint = "ab".repeat(32);
    c.node.pair_manually(&wrong.encode()).unwrap();
    until("wrong key", || {
        (step(&c)
            == Some(Step::Failed {
                error: "unreachable".into(),
            }))
        .then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_in_the_middle_changes_the_digits() {
    // M answers A, and calls B in its own name, passing nothing on that
    // could make both screens agree.
    let (a, m1, m2, b) = (
        device().await,
        device().await,
        device().await,
        device().await,
    );
    for d in [&a, &m1, &m2, &b] {
        d.node.pairing_open().unwrap();
    }
    a.node.pair_manually(&m1.local().to_string()).unwrap();
    m2.node.pair_manually(&b.local().to_string()).unwrap();
    let (x, y) = tokio::join!(digits(&a), digits(&b));
    assert_ne!(x, y);
}

#[tokio::test(flavor = "multi_thread")]
async fn identity_and_trust_survive_a_restart() {
    let (a, b) = pair().await;
    let (id, port) = (b.id().to_string(), b.node.port());
    b.node.shutdown().await;
    a.online(&id, false).await;
    let Device { node, db, dir } = b;
    drop(node);
    db.close().await;
    let b = start_in(dir, |c| c.port = port).await;
    assert_eq!(b.id(), id);
    a.online(&id, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_device_is_shut_out_at_once() {
    let (a, b) = pair().await;
    b.node.device_forget(a.id()).await.unwrap();
    until("offline", || {
        a.node.connection(b.id()).is_none().then_some(())
    })
    .await;
    for _ in 0..300 {
        if a.node.devices().await.unwrap()[0].forgot_us {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(a.node.devices().await.unwrap()[0].forgot_us);
    assert!(b.node.devices().await.unwrap().is_empty());
    assert!(matches!(
        b.node.send_files(a.id(), vec![PathBuf::from("/x")]).await,
        Err(Error::NotTrusted)
    ));
    // Pairing again repairs it.
    pair_at(&a, &b, b.local()).await;
}

/// The person presses Disconnect while a connection is just being made.
#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_is_never_taken_for_removing() {
    let (a, b) = pair().await;
    let pause = |on| DevicePatch {
        paused: Some(on),
        ..Default::default()
    };
    for round in 0..10 {
        let dialling = {
            let (node, id, at) = (a.node.clone(), b.id().to_string(), b.local());
            tokio::spawn(async move { node.dial(&id, at).await })
        };
        // At another moment of the greeting each time.
        tokio::time::sleep(Duration::from_micros(400 * round)).await;
        a.node.device_update(b.id(), pause(true)).await.unwrap();
        assert!(!matches!(dialling.await.unwrap(), Err(Error::NotTrusted)));
        // Too late altogether.
        assert!(matches!(
            a.node.dial(b.id(), b.local()).await,
            Err(Error::Unreachable)
        ));
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(!a.node.devices().await.unwrap()[0].forgot_us);
        assert!(!b.node.devices().await.unwrap()[0].forgot_us);
        a.node.device_update(b.id(), pause(false)).await.unwrap();
        a.online(b.id(), true).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn names_follow_and_local_names_stay() {
    let (a, b) = pair().await;
    let rename = |name: &str| crate::settings::SettingsPatch {
        device_name: Some(name.into()),
        ..Default::default()
    };
    b.db.update_settings(rename("Laptop")).await.unwrap();
    b.node.settings_changed().await.unwrap();
    let mut seen = String::new();
    for _ in 0..200 {
        seen = a.db.devices().await.unwrap()[0].name.clone();
        if seen == "Laptop" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(seen, "Laptop");
    a.node
        .device_update(
            b.id(),
            DevicePatch {
                name: Some("My laptop".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    b.db.update_settings(rename("Other")).await.unwrap();
    b.node.settings_changed().await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(a.db.devices().await.unwrap()[0].name, "My laptop");
}

// ---- transfers

#[tokio::test(flavor = "multi_thread")]
async fn files_and_folders_arrive_unchanged() {
    let (a, b) = pair().await;
    let src = a.dir.path().join("src");
    let paths = vec![
        write(&src.join("small.txt"), 5, 1),
        write(&src.join("empty.bin"), 0, 2),
        write(&src.join("large.bin"), 60_000_001, 3),
        src.join("Photos"),
    ];
    write(&src.join("Photos/été/1.jpg"), 300_000, 4);
    write(&src.join("Photos/2.jpg"), 262_144, 5);
    std::fs::create_dir_all(src.join("Photos/empty folder")).unwrap();
    let id = deliver(&a, &b, paths).await;

    let got = b.downloads();
    assert_eq!(
        names(&got),
        ["Photos", "empty.bin", "large.bin", "small.txt"],
        "and no temporary files"
    );
    for file in [
        "small.txt",
        "empty.bin",
        "large.bin",
        "Photos/été/1.jpg",
        "Photos/2.jpg",
    ] {
        assert_eq!(hash(&src.join(file)), hash(&got.join(file)), "{file}");
    }
    assert!(got.join("Photos/empty folder").is_dir());
    let modified = |p: &Path| {
        p.metadata()
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    };
    assert_eq!(
        modified(&src.join("large.bin")),
        modified(&got.join("large.bin"))
    );

    for d in [&a, &b] {
        let row = d.db.transfers(&Filter::default()).await.unwrap().remove(0);
        assert_eq!(
            (row.status, row.verification),
            (Status::Completed, Verification::Verified)
        );
        assert_eq!(
            (row.file_count, row.root_count, row.item_name.as_str()),
            (5, 4, "small.txt")
        );
    }
    assert_eq!(
        b.db.transfer_place(&id).await.unwrap(),
        got.join("small.txt")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn existing_files_are_kept() {
    let (a, b) = pair().await;
    std::fs::write(b.downloads().join("a.txt"), "mine").unwrap();
    std::fs::create_dir(b.downloads().join("Docs")).unwrap();
    std::fs::write(b.downloads().join("Docs/x.txt"), "mine too").unwrap();
    let file = write(&a.dir.path().join("src/a.txt"), 10, 1);
    write(&a.dir.path().join("src/Docs/x.txt"), 10, 2);
    deliver(&a, &b, vec![file.clone(), a.dir.path().join("src/Docs")]).await;
    deliver(&a, &b, vec![file]).await;
    assert_eq!(
        names(&b.downloads()),
        ["Docs", "Docs (2)", "a (2).txt", "a (3).txt", "a.txt"]
    );
    assert_eq!(std::fs::read(b.downloads().join("a.txt")).unwrap(), b"mine");
    assert_eq!(
        std::fs::read(b.downloads().join("Docs/x.txt")).unwrap(),
        b"mine too"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_arrives_without_consent() {
    let (a, b) = pair().await;
    let file = write(&a.dir.path().join("src/a.txt"), 10, 1);
    let id = a.node.send_files(b.id(), vec![file.clone()]).await.unwrap();
    b.transfer(&id, State::Asking).await;
    assert!(names(&b.downloads()).is_empty());
    b.node.transfer_answer(&id, false).unwrap();
    assert_eq!(
        a.transfer(&id, State::Failed).await.error.as_deref(),
        Some("declined")
    );

    b.node
        .device_update(
            a.id(),
            DevicePatch {
                allow_files: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let id = a.node.send_files(b.id(), vec![file.clone()]).await.unwrap();
    assert_eq!(
        a.transfer(&id, State::Failed).await.error.as_deref(),
        Some("notAllowed")
    );
    assert!(names(&b.downloads()).is_empty());

    let trust = DevicePatch {
        allow_files: Some(true),
        auto_accept: Some(true),
        ..Default::default()
    };
    b.node.device_update(a.id(), trust).await.unwrap();
    let id = a.node.send_files(b.id(), vec![file.clone()]).await.unwrap();
    a.transfer(&id, State::Completed).await;
    assert_eq!(names(&b.downloads()), ["a.txt"]);

    // The question disappears when the sender gives up.
    b.node
        .device_update(
            a.id(),
            DevicePatch {
                auto_accept: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let id = a.node.send_files(b.id(), vec![file]).await.unwrap();
    b.transfer(&id, State::Asking).await;
    a.node.transfer_cancel(&id).unwrap();
    until("question gone", || {
        b.node.transfers().iter().all(|t| t.id != id).then_some(())
    })
    .await;
}

/// Starts a large transfer and stops it early by pausing at the receiver.
async fn paused_transfer(a: &Device, b: &Device) -> (String, PathBuf) {
    let file = write(&a.dir.path().join("src/big.bin"), 80_000_000, 9);
    let id = a.node.send_files(b.id(), vec![file.clone()]).await.unwrap();
    b.transfer(&id, State::Asking).await;
    b.node.transfer_answer(&id, true).unwrap();
    until("first bytes", || {
        b.node
            .transfers()
            .into_iter()
            .find(|t| t.id == id && t.done > 0)
    })
    .await;
    b.node.transfer_pause(&id, true).unwrap();
    let (at_b, at_a) = tokio::join!(
        b.transfer(&id, State::Paused),
        a.transfer(&id, State::Paused)
    );
    assert!(at_b.paused_here && !at_a.paused_here);
    assert!(at_b.done < 80_000_000);
    (id, file)
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_and_resume_from_either_side() {
    let (a, b) = pair().await;
    let (id, file) = paused_transfer(&a, &b).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let done = b.node.transfers()[0].done;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        b.node.transfers()[0].done,
        done,
        "nothing moves while paused"
    );
    // Both paused: both have to continue.
    a.node.transfer_pause(&id, true).unwrap();
    b.node.transfer_pause(&id, false).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_ne!(a.node.transfers()[0].state, State::Completed);
    a.node.transfer_pause(&id, false).unwrap();
    tokio::join!(
        a.transfer(&id, State::Completed),
        b.transfer(&id, State::Completed)
    );
    assert_eq!(hash(&file), hash(&b.downloads().join("big.bin")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_connection_continues_where_it_stopped() {
    let (a, b) = pair().await;
    let (id, file) = paused_transfer(&a, &b).await;
    let pause = |on| DevicePatch {
        paused: Some(on),
        ..Default::default()
    };
    a.node.device_update(b.id(), pause(true)).await.unwrap();
    a.transfer(&id, State::Waiting).await;
    b.transfer(&id, State::Waiting).await;
    let done = b.node.transfers()[0].done;
    assert!(done > 0);
    b.node.transfer_pause(&id, false).unwrap();
    a.node.device_update(b.id(), pause(false)).await.unwrap();
    // Nobody is asked a second time.
    tokio::join!(
        a.transfer(&id, State::Completed),
        b.transfer(&id, State::Completed)
    );
    assert_eq!(hash(&file), hash(&b.downloads().join("big.bin")));
    assert_eq!(names(&b.downloads()), ["big.bin"]);
}

/// A cable to `target` that can be pulled: packets then vanish silently.
async fn cable(target: SocketAddr) -> (SocketAddr, Arc<AtomicBool>) {
    bad_cable(target, 0, Duration::ZERO).await
}

/// Loses `loss` of 1000 packets each way, delays all, and mixes their order.
async fn bad_cable(
    target: SocketAddr,
    loss: u64,
    delay: Duration,
) -> (SocketAddr, Arc<AtomicBool>) {
    let pass = move |socket: Arc<UdpSocket>, packet: Vec<u8>, to: SocketAddr, r: &mut Random| {
        if r.next() % 1000 >= loss {
            let wait =
                delay + Duration::from_micros(if delay.is_zero() { 0 } else { r.next() % 3000 });
            tokio::spawn(async move {
                if !wait.is_zero() {
                    tokio::time::sleep(wait).await;
                }
                let _ = socket.send_to(&packet, to).await;
            });
        }
    };
    let cut = Arc::new(AtomicBool::new(false));
    let front = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let back = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let address = front.local_addr().unwrap();
    let caller = Arc::new(tokio::sync::Mutex::new(None));
    let (f, b, c, who) = (front.clone(), back.clone(), cut.clone(), caller.clone());
    tokio::spawn(async move {
        let (mut buffer, mut r) = (vec![0; 65_536], Random(11));
        while let Ok((n, from)) = f.recv_from(&mut buffer).await {
            *who.lock().await = Some(from);
            if !c.load(Ordering::Relaxed) {
                pass(b.clone(), buffer[..n].to_vec(), target, &mut r);
            }
        }
    });
    let c = cut.clone();
    tokio::spawn(async move {
        let (mut buffer, mut r) = (vec![0; 65_536], Random(13));
        while let Ok((n, _)) = back.recv_from(&mut buffer).await {
            if let (false, Some(to)) = (c.load(Ordering::Relaxed), *caller.lock().await) {
                pass(front.clone(), buffer[..n].to_vec(), to, &mut r);
            }
        }
    });
    (address, cut)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dead_network_is_noticed_and_survived() {
    let (a, b) = (device().await, device().await);
    let (proxy, cut) = cable(b.local()).await;
    // B knows only the proxy's address, so everything passes through it.
    pair_at(&a, &b, proxy).await;
    let (id, file) = paused_transfer(&a, &b).await;
    cut.store(true, Ordering::Relaxed);
    b.node.transfer_pause(&id, false).unwrap();
    a.transfer(&id, State::Waiting).await;
    b.transfer(&id, State::Waiting).await;
    a.online(b.id(), false).await;
    cut.store(false, Ordering::Relaxed);
    a.node.device_retry(b.id()).unwrap();
    tokio::join!(
        a.transfer(&id, State::Completed),
        b.transfer(&id, State::Completed)
    );
    assert_eq!(hash(&file), hash(&b.downloads().join("big.bin")));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_cleans_up_on_both_sides() {
    let (a, b) = pair().await;
    for by_sender in [true, false] {
        let (id, _) = paused_transfer(&a, &b).await;
        let who = if by_sender { &a } else { &b };
        who.node.transfer_cancel(&id).unwrap();
        tokio::join!(
            a.transfer(&id, State::Cancelled),
            b.transfer(&id, State::Cancelled)
        );
        assert!(names(&b.downloads()).is_empty(), "by_sender={by_sender}");
    }
    // The connection is still good.
    let small = write(&a.dir.path().join("src/s"), 3, 1);
    deliver(&a, &b, vec![small]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_disk_is_refused_before_anything_is_sent() {
    let (a, b) = (
        device().await,
        start_in(tempfile::tempdir().unwrap(), |c| {
            c.disk_reserve = u64::MAX / 2
        })
        .await,
    );
    pair_at(&a, &b, b.local()).await;
    let id = a
        .node
        .send_files(b.id(), vec![write(&a.dir.path().join("src/a"), 10, 1)])
        .await
        .unwrap();
    assert_eq!(
        a.transfer(&id, State::Failed).await.error.as_deref(),
        Some("peerDiskFull")
    );
    assert!(b.node.transfers().is_empty() && names(&b.downloads()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_changes_meanwhile_is_not_kept() {
    let (a, b) = pair().await;
    let (good, bad) = (
        write(&a.dir.path().join("src/good"), 10, 1),
        write(&a.dir.path().join("src/bad"), 10, 1),
    );
    let id = a
        .node
        .send_files(b.id(), vec![bad.clone(), good])
        .await
        .unwrap();
    b.transfer(&id, State::Asking).await;
    std::fs::write(&bad, "something else entirely").unwrap();
    b.node.transfer_answer(&id, true).unwrap();
    assert_eq!(
        a.transfer(&id, State::Failed).await.error.as_deref(),
        Some("changed")
    );
    b.transfer(&id, State::Failed).await;
    assert_eq!(names(&b.downloads()), ["good"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn leftovers_of_a_crash_are_removed() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir
        .path()
        .join("Downloads")
        .join(format!(".tekadrop-partial-{}", crate::database::new_id()));
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("0"), "half").unwrap();
    std::fs::create_dir_all(dir.path().join("Downloads/.tekadrop-partial-mine")).unwrap();
    let d = start_in(dir, |_| {}).await;
    assert_eq!(names(&d.downloads()), [".tekadrop-partial-mine"]);
}

// ---- hostile devices: they speak the protocol by hand

struct Hostile {
    endpoint: quinn::Endpoint,
    identity: Identity,
}

impl Hostile {
    /// With `like`, uses the key of a device that is already trusted.
    fn new(dir: &Path) -> Self {
        let identity = Identity::load(&FileKeyStore(dir.join("device.key"))).unwrap();
        Self {
            endpoint: quinn::Endpoint::client("127.0.0.1:0".parse().unwrap()).unwrap(),
            identity,
        }
    }
    async fn connect(&self, to: &Device) -> quinn::Connection {
        self.endpoint
            .connect_with(self.identity.client(None).unwrap(), to.local(), "tekadrop")
            .unwrap()
            .await
            .unwrap()
    }
    fn hello() -> Open {
        Open::Hello {
            profile: Profile {
                name: "x".into(),
                os: "x".into(),
                color: "x".into(),
                version: "x".into(),
                features: vec![],
            },
        }
    }
}

async fn trusted_hostile() -> (Hostile, Device, quinn::Connection) {
    let (a, b) = pair().await;
    b.node
        .device_update(
            a.id(),
            DevicePatch {
                auto_accept: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    a.node.shutdown().await;
    b.online(a.id(), false).await;
    let hostile = Hostile::new(a.dir.path());
    let connection = hostile.connect(&b).await;
    let (mut tx, mut rx) = connection.open_bi().await.unwrap();
    wire::send(&mut tx, &Hostile::hello()).await.unwrap();
    wire::receive_message::<Open>(&mut rx).await.unwrap();
    (hostile, b, connection)
}

fn entry(path: &[&str], size: u64) -> Entry {
    Entry {
        path: path.iter().map(|s| s.to_string()).collect(),
        folder: false,
        size,
        modified: None,
    }
}

async fn offer(
    c: &quinn::Connection,
    entries: Vec<Entry>,
) -> (quinn::SendStream, quinn::RecvStream) {
    let (mut tx, rx) = c.open_bi().await.unwrap();
    let offer = Offer {
        id: crate::database::new_id(),
        files: entries.iter().filter(|e| !e.folder).count() as u64,
        bytes: entries.iter().map(|e| e.size).fold(0, u64::wrapping_add),
        entries: entries.len() as u32,
    };
    wire::send(&mut tx, &Open::Transfer(offer)).await.unwrap();
    wire::send(&mut tx, &FromSender::Entries { entries })
        .await
        .unwrap();
    (tx, rx)
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_get_nothing() {
    let b = device().await;
    let dir = tempfile::tempdir().unwrap();
    let stranger = Hostile::new(dir.path());
    // A greeting, or straight to business: both end the connection.
    for open in [
        Hostile::hello(),
        Open::Transfer(Offer {
            id: crate::database::new_id(),
            files: 1,
            bytes: 1,
            entries: 1,
        }),
    ] {
        let c = stranger.connect(&b).await;
        let (mut tx, mut rx) = c.open_bi().await.unwrap();
        wire::send(&mut tx, &open).await.unwrap();
        assert!(wire::receive_message::<Open>(&mut rx).await.is_err());
        c.closed().await;
    }
    // Silence is cut off too.
    let c = stranger.connect(&b).await;
    tokio::time::timeout(Duration::from_secs(14), c.closed())
        .await
        .unwrap();
    assert!(names(&b.downloads()).is_empty() && b.node.transfers().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn paths_out_of_the_folder_end_the_connection() {
    for path in [
        &["..", "evil"][..],
        &["a", "..", "..", "evil"],
        &["/tmp/evil"],
        &["C:\\evil"],
        &["a\\..\\evil"],
    ] {
        let (_h, b, c) = trusted_hostile().await;
        let (_tx, mut rx) = offer(&c, vec![entry(path, 4)]).await;
        assert!(
            wire::receive_message::<FromReceiver>(&mut rx)
                .await
                .is_err(),
            "{path:?}"
        );
        c.closed().await;
        assert!(names(&b.downloads()).is_empty());
        assert!(!b.dir.path().join("evil").exists());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn false_sizes_are_refused() {
    let (_h, _b, c) = trusted_hostile().await;
    let (_tx, mut rx) = offer(&c, vec![entry(&["a"], u64::MAX), entry(&["b"], 2)]).await;
    assert!(wire::receive_message::<FromReceiver>(&mut rx)
        .await
        .is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn odd_names_are_made_safe_and_damaged_data_is_thrown_away() {
    let (_h, b, c) = trusted_hostile().await;
    let good = data_encoding::HEXLOWER.encode(&Sha256::digest(b"data"));
    let entries = vec![
        entry(&["NUL.txt"], 4),
        entry(&["x.txt:stream"], 4),
        entry(&["damaged"], 4),
    ];
    let (mut tx, mut rx) = offer(&c, entries).await;
    assert!(matches!(
        wire::receive_message(&mut rx).await,
        Ok(FromReceiver::Accept {
            index: 0,
            offset: 0
        })
    ));
    for (index, data) in [(0, &b"data"[..]), (1, b"data"), (2, b"dXta")] {
        wire::send(&mut tx, &FromSender::File { index, offset: 0 })
            .await
            .unwrap();
        wire::send_data(&mut tx, bytes::Bytes::from_static(data))
            .await
            .unwrap();
        wire::send(
            &mut tx,
            &FromSender::FileEnd {
                sha256: Some(good.clone()),
            },
        )
        .await
        .unwrap();
    }
    assert!(matches!(
        wire::receive_message(&mut rx).await,
        Ok(FromReceiver::Done {
            failed: 1,
            mismatch: true
        })
    ));
    assert_eq!(names(&b.downloads()), ["_NUL.txt", "x.txt_stream"]);
    let row = b.db.transfers(&Filter::default()).await.unwrap().remove(0);
    assert_eq!(
        (row.status, row.verification),
        (Status::Failed, Verification::Mismatch)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn more_data_than_announced_is_cut_off() {
    let (_h, b, c) = trusted_hostile().await;
    let (mut tx, mut rx) = offer(&c, vec![entry(&["a"], 4)]).await;
    assert!(matches!(
        wire::receive_message(&mut rx).await,
        Ok(FromReceiver::Accept { .. })
    ));
    wire::send(
        &mut tx,
        &FromSender::File {
            index: 0,
            offset: 0,
        },
    )
    .await
    .unwrap();
    let _ = wire::send_data(&mut tx, bytes::Bytes::from_static(&[0; 5000])).await;
    assert!(wire::receive_message::<FromReceiver>(&mut rx)
        .await
        .is_err());
    until("clean folder", || {
        names(&b.downloads()).is_empty().then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nonsense_does_no_harm() {
    let (_h, b, c) = trusted_hostile().await;
    for bytes in [
        &[0u8, 255, 255, 255, 255][..],
        &[9, 0, 0, 0, 1, 1],
        &[0, 0, 0, 0, 0],
        &[0, 0, 0, 0, 2, b'{', b'}'],
        &[1, 0, 0, 0, 1, 7],
    ] {
        let Ok((mut tx, _rx)) = c.open_bi().await else {
            break;
        };
        let _ = tx.write_all(bytes).await;
        let _ = tx.finish();
    }
    c.closed().await;
    // The device itself is fine and still pairs and receives.
    let a = device().await;
    pair_at(&a, &b, b.local()).await;
    deliver(&a, &b, vec![write(&a.dir.path().join("src/s"), 3, 1)]).await;
}

// ---- clipboard and inbox

type Arrived = Arc<std::sync::Mutex<Vec<String>>>;

/// A device whose clipboard is a list: what arrives is "pasted" there, and
/// reported as copied again, just as a real clipboard watcher does.
async fn clipboard_device() -> (Device, Arrived) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("Downloads")).unwrap();
    let db = Database::open(&dir.path().join("tekadrop.db"))
        .await
        .unwrap();
    let mut config = Config::new(
        Box::new(FileKeyStore(dir.path().join("device.key"))),
        dir.path().join("Downloads"),
    );
    config.port = 0;
    config.discovery = false;
    config.disk_reserve = 0;
    let arrived = Arrived::default();
    let (seen, node_slot) = (
        arrived.clone(),
        Arc::new(std::sync::OnceLock::<Arc<Node>>::new()),
    );
    let slot = node_slot.clone();
    let node = Node::start(db.clone(), config, move |event| {
        if let super::Event::PictureArrived(picture, png) = &event {
            seen.lock()
                .unwrap()
                .push(format!("{}x{}", picture.width(), picture.height()));
            assert_eq!(crate::picture::Picture::from_png(png).unwrap(), **picture);
            // A clipboard that loses the opacity gives a changed picture back.
            let rgba = picture
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect();
            let back =
                crate::picture::Picture::new(picture.width(), picture.height(), rgba).unwrap();
            let node = slot.get().unwrap().clone();
            tokio::spawn(async move { node.copied_picture(back, None, false).await.unwrap() });
        }
        if let super::Event::ClipboardArrived(text) = event {
            seen.lock().unwrap().push(text.clone());
            let node = slot.get().unwrap().clone();
            // Windows changes the line ends on the way.
            tokio::spawn(async move {
                node.copied(text.replace('\n', "\r\n"), false)
                    .await
                    .unwrap()
            });
        }
    })
    .await
    .unwrap();
    node_slot.set(node.clone()).ok().unwrap();
    (Device { node, db, dir }, arrived)
}

async fn allow_clipboard(d: &Device, peer: &Device, on: bool) {
    let sync = crate::settings::SettingsPatch {
        clipboard_sync: Some(on),
        clipboard_record: Some(true),
        ..Default::default()
    };
    d.db.update_settings(sync).await.unwrap();
    d.node
        .device_update(
            peer.id(),
            DevicePatch {
                allow_clipboard: Some(on),
                ..Default::default()
            },
        )
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn copied_text_reaches_allowed_devices_once() {
    use super::share::Copied;
    let ((a, at_a), (b, at_b), (c, at_c)) = (
        clipboard_device().await,
        clipboard_device().await,
        clipboard_device().await,
    );
    pair_at(&a, &b, b.local()).await;
    pair_at(&a, &c, c.local()).await;
    pair_at(&b, &c, c.local()).await;
    let quiet = || tokio::time::sleep(Duration::from_millis(400));

    // Off by default, on both sides.
    assert_eq!(
        a.node.copied("private".into(), false).await.unwrap(),
        Copied::Ignored
    );
    allow_clipboard(&a, &b, true).await;
    a.node.copied("only here".into(), false).await.unwrap();
    for _ in 0..200 {
        if a.node
            .devices()
            .await
            .unwrap()
            .iter()
            .any(|d| d.clipboard_refused)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(a
        .node
        .devices()
        .await
        .unwrap()
        .iter()
        .any(|d| d.device.id == b.id() && d.clipboard_refused));
    assert!(at_b.lock().unwrap().is_empty());

    // Everyone allows everyone: the worst case for loops.
    for (x, y) in [(&a, &b), (&a, &c), (&b, &a), (&b, &c), (&c, &a), (&c, &b)] {
        allow_clipboard(x, y, true).await;
    }
    a.node.copied("hello\nworld".into(), false).await.unwrap();
    until("both got it", || {
        (at_b.lock().unwrap().len() == 1 && at_c.lock().unwrap().len() == 1).then_some(())
    })
    .await;
    quiet().await;
    assert!(at_a.lock().unwrap().is_empty(), "it does not come back");
    assert_eq!(
        (at_b.lock().unwrap().len(), at_c.lock().unwrap().len()),
        (1, 1),
        "and is not passed on"
    );
    // The other direction, and the first text again.
    b.node.copied("answer".into(), false).await.unwrap();
    until("answer", || {
        (at_a.lock().unwrap().as_slice() == ["answer"]).then_some(())
    })
    .await;
    a.node.copied("hello\nworld".into(), false).await.unwrap();
    until("again", || (at_b.lock().unwrap().len() == 2).then_some(())).await;
    // History knows where it came from.
    let history = b.db.clipboard_list("hello").await.unwrap();
    assert_eq!(history[0].source_device.as_deref(), Some(a.id()));

    // Secrets stay, marked or recognized, and are not recorded either.
    quiet().await;
    let before = at_b.lock().unwrap().len();
    assert_eq!(
        a.node.copied("hunter2".into(), true).await.unwrap(),
        Copied::Held
    );
    assert_eq!(
        a.node
            .copied("4111 1111 1111 1111".into(), false)
            .await
            .unwrap(),
        Copied::Held
    );
    quiet().await;
    assert_eq!(at_b.lock().unwrap().len(), before);
    assert!(
        a.db.clipboard_list("hunter").await.unwrap().is_empty()
            && a.db.clipboard_list("4111").await.unwrap().is_empty()
    );

    // One switch stops it.
    allow_clipboard(&b, &a, false).await;
    a.node.copied("after".into(), false).await.unwrap();
    quiet().await;
    assert_eq!(at_b.lock().unwrap().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn large_clipboard_text_and_many_copies() {
    let ((a, _), (b, at_b)) = (clipboard_device().await, clipboard_device().await);
    pair_at(&a, &b, b.local()).await;
    allow_clipboard(&a, &b, true).await;
    allow_clipboard(&b, &a, true).await;
    let big = "é\"\\ ".repeat(200_000);
    a.node.copied(big.clone(), false).await.unwrap();
    until("big text", || {
        (at_b.lock().unwrap().last() == Some(&big)).then_some(())
    })
    .await;
    for i in 0..60 {
        a.node.copied(format!("copy {i}"), false).await.unwrap();
    }
    // Some may be skipped, but the last one always wins.
    until("last copy", || {
        (at_b.lock().unwrap().last().map(String::as_str) == Some("copy 59")).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(at_b.lock().unwrap().last().unwrap(), "copy 59");
}

async fn inbox_of(d: &Device, count: usize) -> Vec<crate::inbox::Item> {
    for _ in 0..1500 {
        let items = d.db.inbox_list(&Default::default()).await.unwrap();
        if items.len() == count {
            return items;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("inbox never had {count} items");
}

#[tokio::test(flavor = "multi_thread")]
async fn inbox_items_are_delivered_even_later() {
    use crate::inbox::{Delivery, Kind};
    let (a, b) = pair().await;
    let to_b = [b.id().to_string()];
    let link =
        a.db.inbox_add("https://example.com", false, vec!["read".into()])
            .await
            .unwrap();
    a.node.inbox_send(&link.id, &to_b).await.unwrap();
    let got = inbox_of(&b, 1).await.remove(0);
    assert_eq!(
        (got.kind, got.tags, got.source_device.as_deref()),
        (Kind::Link, vec!["read".to_string()], Some(a.id()))
    );

    // Away: three items wait, in order, and survive a repeated request.
    a.node
        .device_update(
            b.id(),
            DevicePatch {
                paused: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let snippet = "  indented\n\tcode \"quotes\" \\";
    for (body, is_snippet) in [("first", false), (snippet, true), ("third", false)] {
        let item = a.db.inbox_add(body, is_snippet, vec![]).await.unwrap();
        a.node.inbox_send(&item.id, &to_b).await.unwrap();
        a.node.inbox_send(&item.id, &to_b).await.unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let waiting = a.db.inbox_list(&Default::default()).await.unwrap();
    assert_eq!(
        waiting
            .iter()
            .filter(|i| i.deliveries[0].state == Delivery::Waiting)
            .count(),
        3
    );
    a.node
        .device_update(
            b.id(),
            DevicePatch {
                paused: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let got = inbox_of(&b, 4).await;
    assert_eq!(
        got.iter().map(|i| i.body.as_str()).collect::<Vec<_>>(),
        ["third", snippet, "first", "https://example.com"]
    );
    for _ in 0..200 {
        let all = a.db.inbox_list(&Default::default()).await.unwrap();
        if all
            .iter()
            .all(|i| i.deliveries[0].state == Delivery::Delivered)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(a
        .db
        .inbox_list(&Default::default())
        .await
        .unwrap()
        .iter()
        .all(|i| i.deliveries[0].state == Delivery::Delivered));

    // Refused is said, not hidden.
    b.node
        .device_update(
            a.id(),
            DevicePatch {
                allow_inbox: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let item = a.db.inbox_add("unwanted", false, vec![]).await.unwrap();
    a.node.inbox_send(&item.id, &to_b).await.unwrap();
    for _ in 0..200 {
        if a.db.inbox_get(&item.id).await.unwrap().deliveries[0].state == Delivery::Refused {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        a.db.inbox_get(&item.id).await.unwrap().deliveries[0].state,
        Delivery::Refused
    );
    assert_eq!(b.db.inbox_list(&Default::default()).await.unwrap().len(), 4);

    // A received file is listed too, and points to its transfer.
    let id = deliver(
        &a,
        &b,
        vec![write(&a.dir.path().join("src/doc.pdf"), 10, 1)],
    )
    .await;
    let file = inbox_of(&b, 5)
        .await
        .into_iter()
        .find(|i| i.kind == Kind::File)
        .unwrap();
    assert_eq!(
        (file.body.as_str(), file.transfer_id.as_deref()),
        ("doc.pdf", Some(id.as_str()))
    );
    assert!(a.node.inbox_send(&file.id, &to_b).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn false_items_and_texts_are_refused() {
    let id = crate::database::new_id();
    let item = |id: &str, bytes| Open::Item {
        id: id.into(),
        snippet: false,
        tags: vec![],
        created_at: i64::MAX,
        bytes,
    };
    let long_tags = Open::Item {
        id: id.clone(),
        snippet: false,
        tags: vec!["t".into(); 1],
        created_at: 1,
        bytes: 3,
    };
    for (open, body) in [
        (item("../../x", 1), &b"a"[..]),
        (item(&id, 0), b"a"),
        (item(&id, u32::MAX), b"a"),
        (item(&id, 2), b"more than two"),
        (item(&id, 2), &[0xff, 0xfe]),
        (item(&id, 2), b"  "),
    ] {
        let (_h, b, c) = trusted_hostile().await;
        let (mut tx, mut rx) = c.open_bi().await.unwrap();
        wire::send(&mut tx, &open).await.unwrap();
        let _ = wire::send_data(&mut tx, bytes::Bytes::copy_from_slice(body)).await;
        assert!(
            wire::receive_message::<wire::ShareReply>(&mut rx)
                .await
                .is_err(),
            "{open:?}"
        );
        assert!(b
            .db
            .inbox_list(&Default::default())
            .await
            .unwrap()
            .is_empty());
    }
    // A date in the future is brought back, and clipboard text is refused
    // without permission although the device is trusted.
    let (_h, b, c) = trusted_hostile().await;
    for (open, body, answer) in [
        (item(&id, 3), &b"abc"[..], wire::ShareReply::Accepted),
        (long_tags, b"xyz", wire::ShareReply::Accepted),
        (
            Open::Clipboard { at: 1, bytes: 3 },
            b"abc",
            wire::ShareReply::Refused,
        ),
    ] {
        let (mut tx, mut rx) = c.open_bi().await.unwrap();
        wire::send(&mut tx, &open).await.unwrap();
        let _ = wire::send_data(&mut tx, bytes::Bytes::copy_from_slice(body)).await;
        assert_eq!(
            wire::receive_message::<wire::ShareReply>(&mut rx)
                .await
                .unwrap(),
            answer
        );
    }
    let items = b.db.inbox_list(&Default::default()).await.unwrap();
    assert_eq!(
        (items.len(), items[0].body.as_str()),
        (1, "abc"),
        "the same id does not replace an item"
    );
    assert!(items[0].created_at <= crate::database::now());
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_crash_the_new_connection_is_used() {
    let (a, b) = (device().await, device().await);
    let (wire, cut) = cable(b.local()).await;
    pair_at(&a, &b, wire).await;
    let id = b.id().to_string();
    // B dies, and its goodbye never arrives.
    cut.store(true, Ordering::Relaxed);
    b.node.shutdown().await;
    let old = a.node.connection(&id).unwrap();
    let item = a.db.inbox_add("for later", false, vec![]).await.unwrap();
    a.node
        .inbox_send(&item.id, std::slice::from_ref(&id))
        .await
        .unwrap();
    b.db.device_address(a.id(), &a.local().to_string())
        .await
        .unwrap();
    let Device { node, db, dir } = b;
    drop(node);
    db.close().await;
    let b = start_in(dir, |_| {}).await;
    let began = std::time::Instant::now();
    inbox_of(&b, 1).await;
    assert!(
        old.close_reason().is_none(),
        "it did not wait for the old connection to end"
    );
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "took {:?}",
        began.elapsed()
    );
}

// ---- endurance: `cargo test --release -p tekadrop-core --lib -- --ignored --test-threads 1 --nocapture`

/// Memory in use by this process, in MB (Linux).
fn memory() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.strip_prefix("VmRSS:")?
                .trim()
                .strip_suffix(" kB")?
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0)
        / 1024
}

async fn timed(a: &Device, b: &Device, paths: Vec<PathBuf>) -> (Duration, u64) {
    let began = std::time::Instant::now();
    let id = a.node.send_files(b.id(), paths).await.unwrap();
    let mut most = 0;
    loop {
        most = most.max(memory());
        let states: Vec<State> = [a, b]
            .iter()
            .filter_map(|d| d.node.transfers().into_iter().find(|t| t.id == id))
            .map(|t| t.state)
            .collect();
        assert!(
            !states
                .iter()
                .any(|s| matches!(s, State::Failed | State::Cancelled)),
            "{states:?}"
        );
        if states.len() == 2 && states.iter().all(|s| *s == State::Completed) {
            return (began.elapsed(), most);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn trusting_pair() -> (Device, Device) {
    let (a, b) = pair().await;
    b.node
        .device_update(
            a.id(),
            DevicePatch {
                auto_accept: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    (a, b)
}

#[ignore = "slow, needs 7 GB of disk"]
#[tokio::test(flavor = "multi_thread")]
async fn endurance_a_file_above_4_gigabytes() {
    use std::io::{Seek, SeekFrom, Write};
    let (a, b) = trusting_pair().await;
    let path = write(&a.dir.path().join("src/huge.bin"), 50_000_000, 7);
    let size = 6_500_000_001u64;
    let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    // Something to get wrong on both sides of the 32-bit border.
    for at in [(1u64 << 31) - 5, (1 << 32) - 5, size - 10] {
        file.seek(SeekFrom::Start(at)).unwrap();
        file.write_all(b"0123456789").unwrap();
    }
    drop(file);
    let before = memory();
    let (time, most) = timed(&a, &b, vec![path.clone()]).await;
    println!("6.5 GB in {time:.1?}, memory {before} MB before, at most {most} MB");
    let got = b.downloads().join("huge.bin");
    assert_eq!(got.metadata().unwrap().len(), size);
    assert!(most < before + 150, "memory must not grow with the file");
    std::fs::remove_file(got).unwrap();
}

#[ignore = "slow"]
#[tokio::test(flavor = "multi_thread")]
async fn endurance_many_small_files() {
    let (a, b) = trusting_pair().await;
    let root = a.dir.path().join("src/many");
    for i in 0..20_000 {
        let dir = root.join(format!("d{}", i % 200));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{i}.txt")), i.to_string()).unwrap();
    }
    let (time, most) = timed(&a, &b, vec![root]).await;
    println!("20,000 files in {time:.1?}, at most {most} MB");
    for i in (0..20_000).step_by(371) {
        assert_eq!(
            std::fs::read_to_string(b.downloads().join(format!("many/d{}/{i}.txt", i % 200)))
                .unwrap(),
            i.to_string()
        );
    }
}

#[ignore = "slow"]
#[tokio::test(flavor = "multi_thread")]
async fn endurance_a_connection_that_keeps_breaking() {
    let (a, b) = trusting_pair().await;
    let file = write(&a.dir.path().join("src/big.bin"), 700_000_000, 9);
    let id = a.node.send_files(b.id(), vec![file.clone()]).await.unwrap();
    let mut cuts = 0;
    while a
        .node
        .transfers()
        .iter()
        .any(|t| t.id == id && !t.state.ended())
        && cuts < 200
    {
        for (on, wait) in [(true, 30), (false, 250)] {
            // Alternately from both sides.
            let (x, y) = if cuts % 2 == 0 { (&a, &b) } else { (&b, &a) };
            x.node
                .device_update(
                    y.id(),
                    DevicePatch {
                        paused: Some(on),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
        cuts += 1;
    }
    tokio::join!(
        a.transfer(&id, State::Completed),
        b.transfer(&id, State::Completed)
    );
    println!(
        "700 MB arrived over {cuts} broken connections, memory {} MB",
        memory()
    );
    assert!(cuts >= 3);
    assert_eq!(hash(&file), hash(&b.downloads().join("big.bin")));
    assert_eq!(names(&b.downloads()), ["big.bin"]);
}

#[ignore = "slow"]
#[tokio::test(flavor = "multi_thread")]
async fn endurance_a_good_network() {
    // Ordinary Wi-Fi or cable: 2 ms, one packet in a thousand lost.
    let (a, b) = (device().await, device().await);
    let (wire, _) = bad_cable(b.local(), 1, Duration::from_millis(1)).await;
    pair_at(&a, &b, wire).await;
    b.node
        .device_update(
            a.id(),
            DevicePatch {
                auto_accept: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let file = write(&a.dir.path().join("src/f.bin"), 300_000_000, 3);
    let (time, _) = timed(&a, &b, vec![file.clone()]).await;
    println!(
        "300 MB over a good network in {time:.1?}, {:.1} MB/s",
        300.0 / time.as_secs_f64()
    );
    assert_eq!(hash(&file), hash(&b.downloads().join("f.bin")));
}

#[ignore = "slow"]
#[tokio::test(flavor = "multi_thread")]
async fn endurance_a_bad_network() {
    // Weak Wi-Fi: 3 % of all packets lost, 20 ms each way, order mixed.
    let (a, b) = (device().await, device().await);
    let (wire, _) = bad_cable(b.local(), 30, Duration::from_millis(20)).await;
    pair_at(&a, &b, wire).await;
    b.node
        .device_update(
            a.id(),
            DevicePatch {
                auto_accept: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let file = write(&a.dir.path().join("src/f.bin"), 30_000_000, 3);
    let (time, _) = timed(&a, &b, vec![file.clone()]).await;
    println!(
        "30 MB over a bad network in {time:.1?}, {:.1} MB/s",
        30.0 / time.as_secs_f64()
    );
    assert_eq!(hash(&file), hash(&b.downloads().join("f.bin")));
}

/// A small repeatable random generator (xorshift).
struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn random_names_are_always_safe() {
    let mut r = Random(42);
    let pieces = [
        "..",
        ".",
        "/",
        "\\",
        ":",
        "\0",
        "a",
        "CON",
        "nul",
        "é",
        "\u{202e}",
        " ",
        "\n",
        "*",
        "😀",
        ".txt",
        "x".repeat(300).leak(),
    ];
    for _ in 0..200_000 {
        let name: String = (0..r.below(6))
            .map(|_| pieces[r.below(pieces.len())])
            .collect();
        let safe = super::names::safe(&name);
        assert!(
            !safe.is_empty() && safe.len() <= 210 && safe != "." && safe != "..",
            "{name:?} -> {safe:?}"
        );
        assert!(
            !safe.contains(['/', '\\', ':', '\0', '\n', '*', '\u{202e}']),
            "{name:?} -> {safe:?}"
        );
        assert!(!safe.ends_with(['.', ' ']), "{name:?} -> {safe:?}");
        assert_eq!(super::names::safe(&safe), safe, "stable");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn random_messages_never_break_a_device() {
    let (hostile, b, mut c) = trusted_hostile().await;
    let id = crate::database::new_id();
    let templates = [
        format!(r#"{{"type":"transfer","id":"{id}","files":1,"bytes":4,"entries":1}}"#),
        r#"{"type":"entries","entries":[{"path":["a"],"size":4}]}"#.to_string(),
        r#"{"type":"file","index":0,"offset":0}"#.to_string(),
        r#"{"type":"fileEnd","sha256":null}"#.to_string(),
        r#"{"type":"hello","profile":{"name":"x","os":"x","color":"x","version":"x"}}"#.to_string(),
        r#"{"type":"clipboard","at":1,"bytes":4}"#.to_string(),
        format!(
            r#"{{"type":"item","id":"{id}","snippet":false,"tags":[],"createdAt":1,"bytes":4}}"#
        ),
        r#"{"type":"pause"}"#.to_string(),
    ];
    let mut r = Random(7);
    let mut reconnected = 0;
    for _ in 0..1500 {
        if c.close_reason().is_some() {
            // Broken protocol ends the connection; a new one is a clean start.
            if reconnected == 40 {
                break;
            }
            reconnected += 1;
            c = hostile.connect(&b).await;
            let (mut tx, mut rx) = c.open_bi().await.unwrap();
            let _ = wire::send(&mut tx, &Hostile::hello()).await;
            let _ = wire::receive_message::<Open>(&mut rx).await;
        }
        let Ok(Ok((mut tx, _rx))) = tokio::time::timeout(Duration::from_secs(5), c.open_bi()).await
        else {
            continue;
        };
        for _ in 0..1 + r.below(4) {
            let mut body = templates[r.below(templates.len())].clone().into_bytes();
            for _ in 0..r.below(4) {
                let at = r.below(body.len());
                body[at] = r.next() as u8;
            }
            let mut frame = vec![r.below(2) as u8];
            let length = if r.below(12) == 0 {
                r.next() as u32
            } else {
                body.len() as u32
            };
            frame.extend_from_slice(&length.to_be_bytes());
            frame.extend_from_slice(&body);
            let _ = tx.write_all(&frame).await;
        }
        let _ = tx.finish();
    }
    c.close(0u32.into(), b"");
    println!("{reconnected} connections were ended for breaking the protocol");
    // Nothing escaped, and the device still does its work.
    assert!(!b.dir.path().join("a").exists());
    let a = device().await;
    pair_at(&a, &b, b.local()).await;
    deliver(&a, &b, vec![write(&a.dir.path().join("src/s"), 3, 1)]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn opened_files_are_sent_without_a_path() {
    use crate::outbox::{Outbox, State as Ready};
    let (a, b) = trusting_pair().await;
    let path = write(&a.dir.path().join("src/photo"), 3_000_000, 4);
    let expected = hash(&path);
    let outbox = Outbox::new(|| {});
    outbox
        .add_opened("IMG:1.jpg", std::fs::File::open(&path).unwrap())
        .unwrap();
    // The same open file twice: both read at their own place.
    outbox
        .add_opened("copy.jpg", std::fs::File::open(&path).unwrap())
        .unwrap();
    // Android may take the name away while the file is still open.
    #[cfg(unix)]
    std::fs::remove_file(&path).unwrap();
    assert!(outbox
        .list()
        .iter()
        .all(|e| e.state == Ready::Ready && e.bytes == 3_000_000));
    let id = a
        .node
        .send_files(b.id(), outbox.take().unwrap())
        .await
        .unwrap();
    a.transfer(&id, State::Completed).await;
    assert_eq!(names(&b.downloads()), ["IMG_1.jpg", "copy.jpg"]);
    assert_eq!(hash(&b.downloads().join("IMG_1.jpg")), expected);
    assert_eq!(hash(&b.downloads().join("copy.jpg")), expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn copied_pictures_reach_allowed_devices_once() {
    use super::share::Copied;
    use crate::picture::Picture;
    let ((a, at_a), (b, at_b), (c, at_c)) = (
        clipboard_device().await,
        clipboard_device().await,
        clipboard_device().await,
    );
    let picture = |width: u32, height: u32, seed: u32| {
        let rgba = (0..width * height)
            .flat_map(|i| {
                let v = i.wrapping_mul(2_654_435_761).wrapping_add(seed);
                [v as u8, (v >> 8) as u8, (v >> 16) as u8, (v >> 24) as u8]
            })
            .collect();
        Picture::new(width, height, rgba).unwrap()
    };
    pair_at(&a, &b, b.local()).await;
    pair_at(&a, &c, c.local()).await;
    pair_at(&b, &c, c.local()).await;
    let copied = a.node.copied_picture(picture(9, 9, 0), None, false).await;
    assert_eq!(copied.unwrap(), Copied::Ignored, "off by default");
    for (x, y) in [(&a, &b), (&a, &c), (&b, &a), (&b, &c), (&c, &a), (&c, &b)] {
        allow_clipboard(x, y, true).await;
    }
    // Several megabytes that cannot be made smaller.
    let large = picture(1600, 900, 7);
    a.node
        .copied_picture(large.clone(), None, false)
        .await
        .unwrap();
    until("both got it", || {
        (at_b.lock().unwrap().len() == 1 && at_c.lock().unwrap().len() == 1).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(at_a.lock().unwrap().is_empty(), "it does not come back");
    assert_eq!(at_b.lock().unwrap().as_slice(), ["1600x900"]);
    assert_eq!(at_c.lock().unwrap().as_slice(), ["1600x900"]);

    // Kept in the list on both sides, and can be sent again from there.
    let entry = &b.db.clipboard_list("1600").await.unwrap()[0];
    assert_eq!(entry.source_device.as_deref(), Some(a.id()));
    assert!(entry
        .preview
        .as_ref()
        .unwrap()
        .starts_with("data:image/png"));
    let png = b.db.clipboard_picture(&entry.id).await.unwrap().unwrap();
    assert_eq!(Picture::from_png(&png).unwrap(), large);
    b.node.clipboard_send(&entry.id, a.id()).await.unwrap();
    until("sent by hand", || {
        (at_a.lock().unwrap().as_slice() == ["1600x900"]).then_some(())
    })
    .await;

    // Marked by a password manager.
    let held = a
        .node
        .copied_picture(picture(300, 300, 1), None, true)
        .await;
    assert_eq!(held.unwrap(), Copied::Held);
    // Text after a picture still arrives, in this order.
    a.node
        .copied_picture(picture(20, 10, 2), None, false)
        .await
        .unwrap();
    a.node.copied("after it".into(), false).await.unwrap();
    until("text after picture", || {
        (at_b.lock().unwrap().last().map(String::as_str) == Some("after it")).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(at_b.lock().unwrap().last().unwrap(), "after it");
}

#[tokio::test(flavor = "multi_thread")]
async fn folders_that_only_the_shell_can_open_are_sent() {
    use crate::outbox::{Listed, Outbox};
    let (a, b) = trusting_pair().await;
    let source = a.dir.path().join("secret-place");
    let one = write(&source.join("1"), 2_500_000, 1);
    let two = write(&source.join("2"), 10, 2);
    let expected = (hash(&one), hash(&two));
    let item = |path: &[&str], size: Option<u64>, key: &str| Listed {
        path: path.iter().map(|p| p.to_string()).collect(),
        folder: size.is_none(),
        size: size.unwrap_or(0),
        modified: Some(1_700_000_000_123),
        key: key.into(),
    };
    let inside = vec![
        item(&["empty"], None, ""),
        item(&["Summer: 1"], None, ""),
        item(&["Summer: 1", "a.jpg"], Some(2_500_000), "1"),
        item(&["..", "b.jpg"], Some(10), "2"),
        item(&["gone.jpg"], Some(5), "3"),
    ];
    let open = {
        let source = source.clone();
        Arc::new(move |key: &str| std::fs::File::open(source.join(key)))
    };
    let outbox = Outbox::new(|| {});
    outbox.add_listed("Camera", inside, 0, open);
    let shown = &outbox.list()[0];
    assert_eq!(
        (shown.files, shown.bytes, shown.is_folder),
        (3, 2_500_015, true)
    );
    let id = a
        .node
        .send_files(b.id(), outbox.take().unwrap())
        .await
        .unwrap();
    // One file could not be opened; the rest arrives, and the person is told.
    let view = a.transfer(&id, State::Failed).await;
    assert_eq!(view.error.as_deref(), Some("changed"));
    let folder = b.downloads().join("Camera");
    assert_eq!(names(&b.downloads()), ["Camera"]);
    assert_eq!(hash(&folder.join("Summer_ 1/a.jpg")), expected.0);
    assert!(folder.join("empty").is_dir());
    let mut found = walkdir::WalkDir::new(&folder)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| hash(e.path()))
        .collect::<Vec<_>>();
    found.sort();
    let mut both = vec![expected.0, expected.1];
    both.sort();
    assert_eq!(found, both);
}

/// Wine has no such marks, so there this only shows that nothing breaks.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn received_files_are_marked_for_windows() {
    let (a, b) = trusting_pair().await;
    let path = write(&a.dir.path().join("tool.exe"), 1000, 3);
    let id = a.node.send_files(b.id(), vec![path.clone()]).await.unwrap();
    a.transfer(&id, State::Completed).await;
    let probe = a.dir.path().join("probe");
    std::fs::write(&probe, "x").unwrap();
    let stream = |p: &std::path::Path| format!("{}:Zone.Identifier", p.display());
    if std::fs::write(stream(&probe), "x").is_ok() {
        let mark = std::fs::read_to_string(stream(&b.downloads().join("tool.exe"))).unwrap();
        assert!(mark.contains("ZoneId=3"));
    } else {
        eprintln!("this disk cannot keep marks");
    }
    let date = |p: &std::path::Path| p.metadata().unwrap().modified().unwrap();
    let apart = date(&path)
        .duration_since(date(&b.downloads().join("tool.exe")))
        .unwrap_or_default();
    assert!(apart < Duration::from_secs(2), "the date stays");
}
