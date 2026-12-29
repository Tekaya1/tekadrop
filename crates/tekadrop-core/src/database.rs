use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::Result;

/// The local database. Cheap to clone: clones share one pool.
#[derive(Clone)]
pub struct Database {
    pub(crate) pool: SqlitePool,
    /// Held while settings are read, changed and written back.
    pub(crate) settings_lock: Arc<Mutex<()>>,
}

impl Database {
    pub async fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(5))
            // Deleted notes and clipboard text are overwritten, not just unlinked.
            .pragma("secure_delete", "ON");
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;
        restrict_to_owner(path)?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self {
            pool,
            settings_lock: Arc::default(),
        })
    }

    /// Takes over notes, clipboard, history and settings from the time when
    /// the app was called NEXUS. Paired devices stay behind: the two names do
    /// not talk to each other, so they have to be paired again. The old data
    /// is only read. True if there was something to take.
    pub async fn adopt(old: &Path, new: &Path) -> Result<bool> {
        if new.exists() || !old.exists() {
            return Ok(false);
        }
        let mut fresh = new.as_os_str().to_owned();
        fresh.push(".adopting");
        let fresh = std::path::PathBuf::from(fresh);
        let _ = std::fs::remove_file(&fresh);
        let source = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(old)
                    .busy_timeout(Duration::from_secs(5)),
            )
            .await?;
        // A complete copy, also when the old app is still running.
        let copied = sqlx::query("VACUUM INTO ?")
            .bind(fresh.to_string_lossy().into_owned())
            .execute(&source)
            .await;
        source.close().await;
        copied?;
        let copy = Self::open(&fresh).await?;
        sqlx::query("DELETE FROM devices")
            .execute(&copy.pool)
            .await?;
        copy.checkpoint().await?;
        copy.close().await;
        std::fs::rename(&fresh, new)?;
        Ok(true)
    }

    /// Empties the write-ahead log, so deleted text does not linger in it.
    pub(crate) async fn checkpoint(&self) -> Result<()> {
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[cfg(unix)]
fn restrict_to_owner(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

/// On Windows the app data folder already belongs to the signed-in user only.
#[cfg(not(unix))]
fn restrict_to_owner(_path: &Path) -> Result<()> {
    Ok(())
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
