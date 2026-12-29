//! Transfer history. Rows are written by the transfer engine.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite};

use crate::database::now;
use crate::{text, Database, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum Direction {
    Sent,
    Received,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum Status {
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum Verification {
    Pending,
    Verified,
    Mismatch,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: String,
    pub direction: Direction,
    pub source_name: String,
    pub destination_name: String,
    pub item_name: String,
    /// Files and folders chosen; `item_name` is the first.
    pub root_count: i64,
    pub file_count: i64,
    pub total_bytes: i64,
    pub status: Status,
    pub verification: Verification,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Filter {
    pub query: String,
    pub direction: Option<Direction>,
    pub status: Option<Status>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub sent_bytes: i64,
    pub received_bytes: i64,
    pub completed: i64,
}

/// What is known when a transfer starts.
pub(crate) struct Record<'a> {
    pub id: &'a str,
    pub direction: Direction,
    pub peer_id: &'a str,
    pub source_name: &'a str,
    pub destination_name: &'a str,
    pub item_name: &'a str,
    pub root_count: u32,
    pub file_count: i64,
    pub total_bytes: i64,
}

impl Database {
    pub(crate) async fn transfer_start(&self, r: &Record<'_>) -> Result<()> {
        sqlx::query(
            "INSERT INTO transfers (id, direction, peer_id, source_name, destination_name, item_name, root_count,
                    file_count, total_bytes, status, verification, search_text, started_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'running', 'pending', ?, ?)",
        )
        .bind(r.id)
        .bind(r.direction)
        .bind(r.peer_id)
        .bind(r.source_name)
        .bind(r.destination_name)
        .bind(r.item_name)
        .bind(r.root_count)
        .bind(r.file_count)
        .bind(r.total_bytes)
        .bind(text::fold(&format!("{} {} {}", r.item_name, r.source_name, r.destination_name)))
        .bind(now())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn transfer_end(
        &self,
        id: &str,
        status: Status,
        verification: Verification,
        error: Option<&str>,
        place: Option<&Path>,
    ) -> Result<()> {
        sqlx::query("UPDATE transfers SET status = ?, verification = ?, error = ?, folder = ?, finished_at = ? WHERE id = ?")
            .bind(status)
            .bind(verification)
            .bind(error)
            .bind(place.map(|p| p.to_string_lossy().into_owned()))
            .bind(now())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Where the first received file or folder is.
    pub async fn transfer_place(&self, id: &str) -> Result<PathBuf> {
        let place: Option<String> = sqlx::query_scalar("SELECT folder FROM transfers WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?
            .flatten();
        place.map(PathBuf::from).ok_or(Error::NotFound)
    }

    /// Transfers cut off by closing the app cannot continue.
    pub(crate) async fn transfers_interrupted(&self) -> Result<()> {
        sqlx::query("UPDATE transfers SET status = 'failed', error = 'interrupted', finished_at = ? WHERE status IN ('running', 'paused')")
            .bind(now())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn transfers_clear(&self) -> Result<u64> {
        let done = sqlx::query("DELETE FROM transfers WHERE status NOT IN ('running', 'paused')")
            .execute(&self.pool)
            .await?;
        self.checkpoint().await?;
        Ok(done.rows_affected())
    }

    pub async fn transfers(&self, filter: &Filter) -> Result<Vec<Transfer>> {
        let mut query = QueryBuilder::<Sqlite>::new(
            "SELECT id, direction, source_name, destination_name, item_name, root_count, file_count,
                    total_bytes, status, verification, started_at, finished_at, error FROM transfers WHERE 1 = 1",
        );
        for word in filter.query.split_whitespace() {
            query
                .push(" AND search_text LIKE ")
                .push_bind(text::like_pattern(word))
                .push(" ESCAPE '\\'");
        }
        if let Some(direction) = filter.direction {
            query.push(" AND direction = ").push_bind(direction);
        }
        if let Some(status) = filter.status {
            query.push(" AND status = ").push_bind(status);
        }
        query.push(" ORDER BY started_at DESC LIMIT 500");
        Ok(query.build_query_as().fetch_all(&self.pool).await?)
    }

    pub async fn transfer_totals(&self) -> Result<Totals> {
        Ok(sqlx::query_as(
            "SELECT COALESCE(SUM(CASE WHEN direction = 'sent' THEN total_bytes END), 0) AS sent_bytes,
                    COALESCE(SUM(CASE WHEN direction = 'received' THEN total_bytes END), 0) AS received_bytes,
                    COUNT(*) AS completed
             FROM transfers WHERE status = 'completed'",
        )
        .fetch_one(&self.pool)
        .await?)
    }
}
