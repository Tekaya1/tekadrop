//! Clipboard history. This module only stores what it is given: reading the
//! system clipboard is the shell's job, and happens only when asked or when
//! sharing or recording was turned on.

use std::sync::Arc;

use bytes::Bytes;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::database::{new_id, now};
use crate::picture::Picture;
use crate::{text, Database, Error, Result};

pub const TEXT_MAX: usize = 1024 * 1024;
/// Pictures are large, so fewer of them are kept. Pinned ones do not count.
pub const PICTURES_KEEP: u32 = 20;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub body: String,
    pub pinned: bool,
    /// A small copy of a picture, as a `data:` address. Text has none.
    pub preview: Option<String>,
    pub source_device: Option<String>,
    pub created_at: i64,
}

const COLUMNS: &str = "id, body, pinned, source_device, created_at,
    (SELECT preview FROM clipboard_pictures WHERE entry_id = clipboard_entries.id) AS preview";

impl Database {
    /// Saves text. The same text again moves to the top instead of repeating.
    pub async fn clipboard_add(&self, body: &str, source: Option<&str>) -> Result<Entry> {
        if body.trim().is_empty() {
            return Err(Error::Empty);
        }
        if body.len() > TEXT_MAX {
            return Err(Error::TooLong);
        }
        let hash = Sha256::digest(body.as_bytes()).to_vec();
        let entry = sqlx::query_as(
            "INSERT INTO clipboard_entries (id, kind, body, content_hash, search_text, created_at, source_device)
             VALUES (?, 'text', ?, ?, ?, ?, ?)
             ON CONFLICT (content_hash) DO UPDATE SET created_at = excluded.created_at, source_device = excluded.source_device
             RETURNING id, body, pinned, source_device, created_at, NULL AS preview",
        )
        .bind(new_id())
        .bind(body)
        .bind(hash)
        .bind(text::fold(body))
        .bind(now())
        .bind(source)
        .fetch_one(&self.pool)
        .await?;
        let keep = self.settings().await?.clipboard_keep;
        self.clipboard_trim(keep).await?;
        Ok(entry)
    }

    /// Saves a picture. The same one again moves to the top.
    pub async fn clipboard_add_picture(
        &self,
        picture: Arc<Picture>,
        png: Bytes,
        source: Option<&str>,
    ) -> Result<Entry> {
        let shown = picture.clone();
        let (hash, preview) =
            tokio::task::spawn_blocking(move || Ok((shown.hash(), shown.preview()?)))
                .await
                .map_err(|e| Error::System(e.to_string()))
                .and_then(|made: Result<_>| made)?;
        let size = format!("{} × {}", picture.width(), picture.height());
        let mut change = self.pool.begin().await?;
        let id: String = sqlx::query_scalar(
            "INSERT INTO clipboard_entries (id, kind, body, content_hash, search_text, created_at, source_device)
             VALUES (?, 'image', ?, ?, ?, ?, ?)
             ON CONFLICT (content_hash) DO UPDATE SET created_at = excluded.created_at, source_device = excluded.source_device
             RETURNING id",
        )
        .bind(new_id())
        .bind(&size)
        .bind(hash.to_vec())
        .bind(text::fold(&format!("image {size} {}x{}", picture.width(), picture.height())))
        .bind(now())
        .bind(source)
        .fetch_one(&mut *change)
        .await?;
        sqlx::query(
            "INSERT OR IGNORE INTO clipboard_pictures (entry_id, png, preview) VALUES (?, ?, ?)",
        )
        .bind(&id)
        .bind(png.as_ref())
        .bind(preview)
        .execute(&mut *change)
        .await?;
        change.commit().await?;
        let keep = self.settings().await?.clipboard_keep;
        self.clipboard_trim(keep).await?;
        self.clipboard_get(&id).await
    }

    /// The PNG file of an entry; `None` if it is text.
    pub async fn clipboard_picture(&self, id: &str) -> Result<Option<Bytes>> {
        let png: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT png FROM clipboard_pictures WHERE entry_id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(png.map(Bytes::from))
    }

    pub async fn clipboard_list(&self, query: &str) -> Result<Vec<Entry>> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM clipboard_entries WHERE search_text LIKE ? ESCAPE '\\'
             ORDER BY pinned DESC, created_at DESC LIMIT 1000"
        )))
        .bind(text::like_pattern(query))
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn clipboard_get(&self, id: &str) -> Result<Entry> {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM clipboard_entries WHERE id = ?"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Error::NotFound)
    }

    pub async fn clipboard_set_pinned(&self, id: &str, pinned: bool) -> Result<()> {
        let done = sqlx::query("UPDATE clipboard_entries SET pinned = ? WHERE id = ?")
            .bind(pinned)
            .bind(id)
            .execute(&self.pool)
            .await?;
        if done.rows_affected() == 0 {
            Err(Error::NotFound)
        } else {
            Ok(())
        }
    }

    pub async fn clipboard_delete(&self, id: &str) -> Result<()> {
        let done = sqlx::query("DELETE FROM clipboard_entries WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        self.checkpoint().await
    }

    pub async fn clipboard_clear(&self) -> Result<u64> {
        let done = sqlx::query("DELETE FROM clipboard_entries")
            .execute(&self.pool)
            .await?;
        self.checkpoint().await?;
        Ok(done.rows_affected())
    }

    /// Deletes the oldest entries beyond `keep`. Pinned ones never count.
    pub(crate) async fn clipboard_trim(&self, keep: u32) -> Result<()> {
        let done = sqlx::query(
            "DELETE FROM clipboard_entries WHERE id IN (
                SELECT id FROM clipboard_entries WHERE pinned = 0
                ORDER BY created_at DESC, rowid DESC LIMIT -1 OFFSET ?1)
             OR id IN (
                SELECT id FROM clipboard_entries WHERE pinned = 0 AND kind = 'image'
                ORDER BY created_at DESC, rowid DESC LIMIT -1 OFFSET ?2)",
        )
        .bind(keep)
        .bind(PICTURES_KEEP)
        .execute(&self.pool)
        .await?;
        if done.rows_affected() > 0 {
            self.checkpoint().await?;
        }
        Ok(())
    }
}
