use serde::{Deserialize, Serialize};

use crate::database::now;
use crate::net::identity::fingerprint;
use crate::settings::DEVICE_NAME_MAX;
use crate::{text, Database, Error, Result};

/// A device trusted by a completed pairing. The id is the fingerprint of its
/// public key; the key itself stays in the engine.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    /// The name given here, or else the one the device gives itself.
    pub name: String,
    pub os: String,
    pub color: String,
    pub allow_files: bool,
    /// Receive its files without asking each time.
    pub auto_accept: bool,
    /// Share clipboard text with it, in both directions.
    pub allow_clipboard: bool,
    /// It may put items into the inbox here.
    pub allow_inbox: bool,
    /// Trusted, but kept disconnected on request.
    pub paused: bool,
    pub paired_at: i64,
    pub last_seen_at: Option<i64>,
    #[serde(skip)]
    pub last_address: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct DevicePatch {
    pub name: Option<String>,
    pub allow_files: Option<bool>,
    pub auto_accept: Option<bool>,
    pub paused: Option<bool>,
    pub allow_clipboard: Option<bool>,
    pub allow_inbox: Option<bool>,
}

const SELECT: &str =
    "SELECT id, COALESCE(local_name, name) AS name, os, color, allow_files, auto_accept, allow_clipboard, allow_inbox, paused,
    paired_at, last_seen_at, last_address FROM devices";

impl Database {
    pub async fn devices(&self) -> Result<Vec<Device>> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{SELECT} ORDER BY paired_at, id"
        )))
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn device(&self, id: &str) -> Result<Option<Device>> {
        Ok(
            sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE id = ?")))
                .bind(id)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    /// Called only by a completed pairing. Pairing again keeps the choices
    /// made for a known device.
    pub(crate) async fn device_trust(
        &self,
        public_key: &[u8],
        name: &str,
        os: &str,
        color: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO devices (id, name, os, color, public_key, paired_at) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, os = excluded.os, color = excluded.color, paused = 0",
        )
        .bind(fingerprint(public_key))
        .bind(name)
        .bind(os)
        .bind(color)
        .bind(public_key)
        .bind(now())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn device_seen(
        &self,
        id: &str,
        name: &str,
        os: &str,
        color: &str,
        address: &str,
    ) -> Result<()> {
        sqlx::query("UPDATE devices SET name = ?, os = ?, color = ?, last_address = ?, last_seen_at = ? WHERE id = ?")
            .bind(name)
            .bind(os)
            .bind(color)
            .bind(address)
            .bind(now())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(crate) async fn device_address(&self, id: &str, address: &str) -> Result<()> {
        sqlx::query("UPDATE devices SET last_address = ? WHERE id = ?")
            .bind(address)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(crate) async fn device_left(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE devices SET last_seen_at = ? WHERE id = ?")
            .bind(now())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(crate) async fn device_update(&self, id: &str, patch: DevicePatch) -> Result<()> {
        let name = match patch.name {
            Some(name) => {
                let name = text::clean_label(&name, DEVICE_NAME_MAX);
                if name.is_empty() {
                    return Err(Error::Empty);
                }
                Some(name)
            }
            None => None,
        };
        let done = sqlx::query(
            "UPDATE devices SET local_name = COALESCE(?, local_name), allow_files = COALESCE(?, allow_files),
                    auto_accept = COALESCE(?, auto_accept), paused = COALESCE(?, paused),
                    allow_clipboard = COALESCE(?, allow_clipboard), allow_inbox = COALESCE(?, allow_inbox) WHERE id = ?",
        )
        .bind(name)
        .bind(patch.allow_files)
        .bind(patch.auto_accept)
        .bind(patch.paused)
        .bind(patch.allow_clipboard)
        .bind(patch.allow_inbox)
        .bind(id)
        .execute(&self.pool)
        .await?;
        if done.rows_affected() == 0 {
            Err(Error::NotFound)
        } else {
            Ok(())
        }
    }

    pub(crate) async fn device_forget(&self, id: &str) -> Result<()> {
        let done = sqlx::query("DELETE FROM devices WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        if done.rows_affected() == 0 {
            Err(Error::NotFound)
        } else {
            Ok(())
        }
    }
}
