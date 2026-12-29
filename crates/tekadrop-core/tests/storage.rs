use tekadrop_core::inbox::{ExportFormat, Filter, Kind};
use tekadrop_core::settings::{DeviceColor, Language, SettingsPatch, Theme};
use tekadrop_core::{transfers, Database, Error};

async fn open() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(&dir.path().join("data/tekadrop.db"))
        .await
        .unwrap();
    (dir, db)
}

#[tokio::test]
async fn settings_survive_a_restart_and_identity_never_changes() {
    let (dir, db) = open().await;
    let first = db.settings().await.unwrap();
    assert!(!first.device_id.is_empty() && !first.device_name.is_empty());
    assert_eq!(first.theme, Theme::Dark);
    db.update_settings(SettingsPatch {
        device_name: Some("  Bureau \n Tunis ".into()),
        device_color: Some(DeviceColor::Mint),
        theme: Some(Theme::Light),
        language: Some(Language::Fr),
        ..Default::default()
    })
    .await
    .unwrap();
    db.close().await;

    let db = Database::open(&dir.path().join("data/tekadrop.db"))
        .await
        .unwrap();
    let again = db.settings().await.unwrap();
    assert_eq!(again.device_id, first.device_id);
    assert_eq!(again.device_name, "Bureau Tunis");
    assert_eq!(again.language, Language::Fr);
}

#[tokio::test]
async fn bad_settings_are_refused_and_change_nothing() {
    let (_dir, db) = open().await;
    let before = db.settings().await.unwrap();
    let blank = SettingsPatch {
        device_name: Some(" \u{202e} ".into()),
        ..Default::default()
    };
    assert!(matches!(db.update_settings(blank).await, Err(Error::Empty)));
    let zero = SettingsPatch {
        clipboard_keep: Some(0),
        ..Default::default()
    };
    assert!(matches!(
        db.update_settings(zero).await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(db.settings().await.unwrap(), before);
    // The interface cannot smuggle in a folder or another identity.
    assert!(serde_json::from_str::<SettingsPatch>(r#"{"downloadDir":"/etc"}"#).is_err());
    assert!(serde_json::from_str::<SettingsPatch>(r#"{"deviceId":"x"}"#).is_err());
}

#[tokio::test]
async fn simultaneous_changes_do_not_overwrite_each_other() {
    let (_dir, db) = open().await;
    db.settings().await.unwrap();
    let theme = SettingsPatch {
        theme: Some(Theme::Light),
        ..Default::default()
    };
    let language = SettingsPatch {
        language: Some(Language::Fr),
        ..Default::default()
    };
    let color = SettingsPatch {
        device_color: Some(DeviceColor::Rose),
        ..Default::default()
    };
    let (a, b, c) = tokio::join!(
        db.update_settings(theme),
        db.update_settings(language),
        db.update_settings(color)
    );
    a.and(b).and(c).unwrap();
    let s = db.settings().await.unwrap();
    assert_eq!(
        (s.theme, s.language, s.device_color),
        (Theme::Light, Language::Fr, DeviceColor::Rose)
    );
}

#[tokio::test]
async fn download_folder_must_be_writable() {
    let (dir, db) = open().await;
    let missing = dir.path().join("missing");
    assert!(matches!(
        db.set_download_dir(&missing).await,
        Err(Error::FolderNotWritable)
    ));
    let s = db.set_download_dir(dir.path()).await.unwrap();
    assert_eq!(s.download_dir.as_deref(), Some(dir.path()));
    // The write test leaves nothing behind.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[tokio::test]
async fn inbox_sorts_kinds_and_collects_tags() {
    let (_dir, db) = open().await;
    let note = db
        .inbox_add(" Call the bank #Work #work ", false, vec![])
        .await
        .unwrap();
    assert_eq!(
        (note.kind, note.tags.as_slice()),
        (Kind::Note, &["work".to_string()][..])
    );
    let link = db
        .inbox_add("https://example.com/#top", false, vec!["#Read".into()])
        .await
        .unwrap();
    assert_eq!(
        (link.kind, link.tags.as_slice()),
        (Kind::Link, &["read".to_string()][..])
    );
    let code = db
        .inbox_add("\n  #include <x>\n", true, vec![])
        .await
        .unwrap();
    assert_eq!(
        (code.kind, code.body.as_str()),
        (Kind::Snippet, "  #include <x>")
    );
    assert!(code.tags.is_empty());
    assert!(matches!(
        db.inbox_add(" \n ", false, vec![]).await,
        Err(Error::Empty)
    ));
    let huge = "a".repeat(tekadrop_core::inbox::BODY_MAX + 1);
    assert!(matches!(
        db.inbox_add(&huge, false, vec![]).await,
        Err(Error::TooLong)
    ));
}

#[tokio::test]
async fn inbox_search_ignores_accents_and_treats_wildcards_as_text() {
    let (_dir, db) = open().await;
    db.inbox_add("Réserver l'hôtel à Sousse", false, vec!["été".into()])
        .await
        .unwrap();
    let discount = db
        .inbox_add("Discount 50% off", false, vec![])
        .await
        .unwrap();
    db.inbox_set_favorite(&discount.id, true).await.unwrap();
    let find = |q: &str| Filter {
        query: q.into(),
        ..Default::default()
    };
    for q in ["hotel", "SOUSSE reserver", "ete"] {
        assert_eq!(db.inbox_list(&find(q)).await.unwrap().len(), 1, "{q}");
    }
    assert_eq!(db.inbox_list(&find("%")).await.unwrap().len(), 1);
    assert_eq!(db.inbox_list(&find("' OR 1=1 --")).await.unwrap().len(), 0);
    let favorites = Filter {
        favorites: true,
        ..Default::default()
    };
    assert_eq!(db.inbox_list(&favorites).await.unwrap()[0].id, discount.id);
    let tagged = Filter {
        tag: Some("été".into()),
        ..Default::default()
    };
    assert_eq!(db.inbox_list(&tagged).await.unwrap().len(), 1);
}

#[tokio::test]
async fn inbox_edit_delete_and_export() {
    let (_dir, db) = open().await;
    let item = db.inbox_add("first #old", false, vec![]).await.unwrap();
    db.inbox_update(&item.id, "https://example.com", vec!["new".into()])
        .await
        .unwrap();
    let edited = db.inbox_get(&item.id).await.unwrap();
    assert_eq!(
        (edited.kind, edited.tags),
        (Kind::Link, vec!["new".to_string()])
    );
    assert_eq!(db.inbox_tags().await.unwrap().len(), 1);
    db.inbox_add("a ``` b", true, vec![]).await.unwrap();

    let md = db.inbox_export(ExportFormat::Markdown).await.unwrap();
    assert!(md.contains("<https://example.com>") && md.contains("````\na ``` b\n````"));
    let json: serde_json::Value =
        serde_json::from_str(&db.inbox_export(ExportFormat::Json).await.unwrap()).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 2);

    db.inbox_delete(&item.id).await.unwrap();
    assert!(matches!(
        db.inbox_delete(&item.id).await,
        Err(Error::NotFound)
    ));
    assert!(db.inbox_tags().await.unwrap().is_empty());
    assert_eq!(db.inbox_clear().await.unwrap(), 1);
}

#[tokio::test]
async fn export_is_not_cut_at_one_page() {
    let (_dir, db) = open().await;
    for i in 0..620 {
        db.inbox_add(&format!("note {i} #all"), false, vec![])
            .await
            .unwrap();
    }
    let json: serde_json::Value =
        serde_json::from_str(&db.inbox_export(ExportFormat::Json).await.unwrap()).unwrap();
    let items = json.as_array().unwrap();
    assert_eq!(items.len(), 620);
    assert!(items.iter().all(|i| i["tags"][0] == "all"));
}

#[tokio::test]
async fn clipboard_does_not_repeat_and_keeps_pins() {
    let (_dir, db) = open().await;
    let pinned = db.clipboard_add("keep me", None).await.unwrap();
    db.clipboard_set_pinned(&pinned.id, true).await.unwrap();
    for text in ["a", "b", "c", "a"] {
        db.clipboard_add(text, None).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(3)).await;
    }
    let bodies =
        |v: Vec<tekadrop_core::clipboard::Entry>| v.into_iter().map(|e| e.body).collect::<Vec<_>>();
    assert_eq!(
        bodies(db.clipboard_list("").await.unwrap()),
        ["keep me", "a", "c", "b"]
    );
    db.update_settings(SettingsPatch {
        clipboard_keep: Some(2),
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(
        bodies(db.clipboard_list("").await.unwrap()),
        ["keep me", "a", "c"]
    );
}

#[tokio::test]
async fn deleted_text_is_gone_from_the_disk() {
    let (dir, db) = open().await;
    let secret = "correct-horse-battery-staple";
    let entry = db.clipboard_add(secret, None).await.unwrap();
    db.clipboard_delete(&entry.id).await.unwrap();
    db.close().await;
    for file in std::fs::read_dir(dir.path().join("data")).unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
    }
}

#[tokio::test]
async fn new_installation_has_no_devices_or_transfers() {
    let (_dir, db) = open().await;
    assert!(db.devices().await.unwrap().is_empty());
    assert!(db
        .transfers(&transfers::Filter::default())
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        db.transfer_totals().await.unwrap(),
        transfers::Totals::default()
    );
}

#[tokio::test]
async fn history_filters_and_totals() {
    let (dir, db) = open().await;
    db.close().await;
    let url = format!("sqlite://{}", dir.path().join("data/tekadrop.db").display());
    let raw = sqlx::SqlitePool::connect(&url).await.unwrap();
    for (id, dir, status, bytes) in [
        ("1", "sent", "completed", 10),
        ("2", "received", "completed", 5),
        ("3", "sent", "failed", 99),
    ] {
        sqlx::query("INSERT INTO transfers (id, direction, peer_id, source_name, destination_name, item_name, file_count, total_bytes, status, verification, search_text, started_at, finished_at) VALUES (?, ?, NULL, 'A', 'B', 'Été.zip', 1, ?, ?, 'pending', 'ete.zip a b', 1, 2)")
            .bind(id).bind(dir).bind(bytes).bind(status)
            .execute(&raw).await.unwrap();
    }
    raw.close().await;
    let db = Database::open(&dir.path().join("data/tekadrop.db"))
        .await
        .unwrap();
    let f = |q: &str, direction, status| transfers::Filter {
        query: q.into(),
        direction,
        status,
    };
    assert_eq!(db.transfers(&f("ÉTÉ", None, None)).await.unwrap().len(), 3);
    assert_eq!(
        db.transfers(&f("", Some(transfers::Direction::Sent), None))
            .await
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        db.transfers(&f("zip", None, Some(transfers::Status::Failed)))
            .await
            .unwrap()[0]
            .id,
        "3"
    );
    let totals = db.transfer_totals().await.unwrap();
    assert_eq!(
        (totals.sent_bytes, totals.received_bytes, totals.completed),
        (10, 5, 2)
    );
}

#[tokio::test]
async fn data_from_nexus_moves_over_once() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (
        dir.path().join("old/nexus.db"),
        dir.path().join("tekadrop.db"),
    );
    assert!(!Database::adopt(&old, &new).await.unwrap());
    assert!(!new.exists() && !old.exists());

    // The old app is still open, so its newest note is only in the log file.
    let running = Database::open(&old).await.unwrap();
    let raw = sqlx::SqlitePool::connect(&format!("sqlite://{}", old.display()))
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO devices (id, name, os, color, public_key, paired_at) VALUES ('p', 'Phone', 'Android', 'mint', x'01', 1);
         INSERT INTO inbox_items (id, kind, body, source_device, search_text, created_at, updated_at) VALUES ('1', 'note', 'from the phone', 'p', 'from the phone', 1, 1);
         INSERT INTO inbox_deliveries VALUES ('1', 'p', 'waiting', 1);",
    )
    .execute(&raw)
    .await
    .unwrap();
    raw.close().await;
    running
        .inbox_add("mine #work", false, vec![])
        .await
        .unwrap();

    assert!(Database::adopt(&old, &new).await.unwrap());
    let db = Database::open(&new).await.unwrap();
    let items = db.inbox_list(&Default::default()).await.unwrap();
    assert_eq!(items.len(), 2);
    assert!(items
        .iter()
        .all(|i| i.source_device.is_none() && i.deliveries.is_empty()));
    assert_eq!(
        db.settings().await.unwrap().device_name,
        running.settings().await.unwrap().device_name
    );
    // Never a second time, and nothing is taken away from the old one.
    db.inbox_clear().await.unwrap();
    assert!(!Database::adopt(&old, &new).await.unwrap());
    assert!(db.inbox_list(&Default::default()).await.unwrap().is_empty());
    assert_eq!(
        running.inbox_list(&Default::default()).await.unwrap().len(),
        2
    );
}

#[tokio::test]
async fn data_from_version_0_1_survives_the_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old");
    std::fs::create_dir(&old).unwrap();
    std::fs::write(
        old.join("0001_foundation.sql"),
        include_str!("../migrations/0001_foundation.sql"),
    )
    .unwrap();
    let path = dir.path().join("tekadrop.db");
    let raw = sqlx::SqlitePool::connect(&format!("sqlite://{}?mode=rwc", path.display()))
        .await
        .unwrap();
    sqlx::migrate::Migrator::new(old)
        .await
        .unwrap()
        .run(&raw)
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO settings VALUES (1, '{"deviceId":"x","deviceName":"My PC","deviceColor":"mint","theme":"light","language":"fr","downloadDir":null,"clipboardKeep":50,"welcomed":true}');
           INSERT INTO inbox_items VALUES ('1', 'note', 'keep me', 1, NULL, 'keep me', 1, 1);"#,
    )
    .execute(&raw)
    .await
    .unwrap();
    raw.close().await;

    let db = Database::open(&path).await.unwrap();
    let s = db.settings().await.unwrap();
    assert_eq!(
        (
            s.device_name.as_str(),
            s.welcomed,
            s.discoverable,
            s.notifications
        ),
        ("My PC", true, true, true)
    );
    assert_eq!(
        db.inbox_list(&Filter::default()).await.unwrap()[0].body,
        "keep me"
    );
}

#[tokio::test]
async fn pictures_are_kept_but_not_without_limit() {
    use std::sync::Arc;
    use tekadrop_core::picture::Picture;
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(&dir.path().join("db")).await.unwrap();
    let mut first = None;
    for i in 0..25u8 {
        let picture = Arc::new(Picture::new(2, 1, vec![i, 0, 0, 255, 0, i, 0, 255]).unwrap());
        let png = picture.to_png().unwrap();
        let entry = db
            .clipboard_add_picture(picture.clone(), png.clone(), None)
            .await
            .unwrap();
        // The same again does not repeat.
        db.clipboard_add_picture(picture, png, None).await.unwrap();
        if i == 0 {
            db.clipboard_set_pinned(&entry.id, true).await.unwrap();
            first = Some(entry.id);
        }
    }
    db.clipboard_add("2 texts", None).await.unwrap();
    let list = db.clipboard_list("").await.unwrap();
    assert_eq!(list.iter().filter(|e| e.preview.is_some()).count(), 21);
    assert_eq!(list[0].id, first.clone().unwrap());
    assert_eq!(list[0].body, "2 × 1");
    assert!(db.clipboard_list("2 texts").await.unwrap()[0]
        .preview
        .is_none());
    // The content goes with the entry.
    let id = first.unwrap();
    db.clipboard_delete(&id).await.unwrap();
    assert!(db.clipboard_picture(&id).await.unwrap().is_none());
}
