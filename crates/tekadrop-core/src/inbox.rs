use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};

use crate::database::{new_id, now};
use crate::{text, Database, Error, Result};

/// 256 KB of text is a long document. More belongs in a file.
pub const BODY_MAX: usize = 256 * 1024;
const TAG_MAX_CHARS: usize = 32;
const TAGS_MAX: usize = 20;
const PAGE: i64 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum Kind {
    Note,
    Link,
    Snippet,
    File,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub body: String,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub source_device: Option<String>,
    /// The transfer that brought a file.
    pub transfer_id: Option<String>,
    pub deliveries: Vec<DeliveryView>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// How far a copy for another device has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum Delivery {
    Waiting,
    Delivered,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryView {
    pub device_id: String,
    pub state: Delivery,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Filter {
    pub query: String,
    pub kind: Option<Kind>,
    pub tag: Option<String>,
    pub favorites: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TagCount {
    pub tag: String,
    pub count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Markdown,
    Json,
}

/// `#words` typed in a note. A `#` inside an address or after a letter is not a tag.
fn hashtags(body: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in body.split_whitespace() {
        if let Some(rest) = word.strip_prefix('#') {
            let tag: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
                .collect();
            if tag.chars().any(char::is_alphabetic) {
                found.push(tag);
            }
        }
    }
    found
}

fn clean_tags(tags: impl IntoIterator<Item = String>) -> Result<Vec<String>> {
    let tags: BTreeSet<String> = tags
        .into_iter()
        .map(|t| text::clean_label(t.trim().trim_start_matches('#'), TAG_MAX_CHARS).to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tags.len() > TAGS_MAX {
        return Err(Error::Invalid("tags"));
    }
    Ok(tags.into_iter().collect())
}

fn check_body(body: &str) -> Result<()> {
    if body.trim().is_empty() {
        return Err(Error::Empty);
    }
    if body.len() > BODY_MAX {
        return Err(Error::TooLong);
    }
    Ok(())
}

/// Snippets keep their exact layout; the rest is trimmed.
fn tidy(body: &str, snippet: bool) -> (Kind, String) {
    if snippet {
        (Kind::Snippet, body.trim_matches(['\r', '\n']).to_string())
    } else if text::is_web_link(body) {
        (Kind::Link, body.trim().to_string())
    } else {
        (Kind::Note, body.trim().to_string())
    }
}

fn search_text(body: &str, tags: &[String]) -> String {
    text::fold(&format!("{body}\n{}", tags.join(" ")))
}

async fn write_tags(conn: &mut SqliteConnection, id: &str, tags: &[String]) -> Result<()> {
    sqlx::query("DELETE FROM inbox_tags WHERE item_id = ?")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    for tag in tags {
        sqlx::query("INSERT INTO inbox_tags (item_id, tag) VALUES (?, ?)")
            .bind(id)
            .bind(tag)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

impl Database {
    pub async fn inbox_add(&self, body: &str, snippet: bool, tags: Vec<String>) -> Result<Item> {
        check_body(body)?;
        let (kind, body) = tidy(body, snippet);
        let mut all = tags;
        if kind == Kind::Note {
            all.extend(hashtags(&body));
        }
        let tags = clean_tags(all)?;
        let at = now();
        let item = Item {
            id: new_id(),
            kind,
            body,
            favorite: false,
            tags,
            source_device: None,
            transfer_id: None,
            deliveries: Vec::new(),
            created_at: at,
            updated_at: at,
        };
        self.inbox_insert(&item).await?;
        Ok(item)
    }

    /// False when an item with this id is already there.
    async fn inbox_insert(&self, item: &Item) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query(
            "INSERT INTO inbox_items (id, kind, body, search_text, created_at, updated_at, source_device, transfer_id)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&item.id)
        .bind(item.kind)
        .bind(&item.body)
        .bind(search_text(&item.body, &item.tags))
        .bind(item.created_at)
        .bind(item.updated_at)
        .bind(&item.source_device)
        .bind(&item.transfer_id)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        write_tags(&mut tx, &item.id, &item.tags).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Stores an item from another device under the id it has there, so a
    /// repeated delivery changes nothing. `None` when it was already here.
    pub(crate) async fn inbox_receive(
        &self,
        id: &str,
        body: &str,
        snippet: bool,
        tags: Vec<String>,
        created_at: i64,
        source: &str,
    ) -> Result<Option<Item>> {
        check_body(body)?;
        let (kind, body) = tidy(body, snippet);
        let item = Item {
            id: id.to_string(),
            kind,
            body,
            favorite: false,
            tags: clean_tags(tags)?,
            source_device: Some(source.to_string()),
            transfer_id: None,
            deliveries: Vec::new(),
            created_at,
            updated_at: now(),
        };
        Ok(self.inbox_insert(&item).await?.then_some(item))
    }

    /// Notes a received file, so it can be found next to everything else.
    pub(crate) async fn inbox_add_file(
        &self,
        name: String,
        source: &str,
        transfer: &str,
    ) -> Result<()> {
        let at = now();
        let item = Item {
            id: new_id(),
            kind: Kind::File,
            body: name,
            favorite: false,
            tags: Vec::new(),
            source_device: Some(source.to_string()),
            transfer_id: Some(transfer.to_string()),
            deliveries: Vec::new(),
            created_at: at,
            updated_at: at,
        };
        self.inbox_insert(&item).await.map(drop)
    }

    pub(crate) async fn delivery_add(&self, item: &str, device: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO inbox_deliveries (item_id, device_id, state, created_at) VALUES (?, ?, 'waiting', ?)
             ON CONFLICT (item_id, device_id) DO UPDATE SET state = 'waiting'",
        )
        .bind(item)
        .bind(device)
        .bind(now())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn delivery_next(&self, device: &str) -> Result<Option<Item>> {
        let mut query = QueryBuilder::new(
            "SELECT * FROM inbox_items WHERE id = (SELECT item_id FROM inbox_deliveries WHERE state = 'waiting' AND device_id = ",
        );
        query
            .push_bind(device.to_string())
            .push(" ORDER BY created_at, item_id LIMIT 1)");
        Ok(self.inbox_fetch(query).await?.pop())
    }

    pub(crate) async fn delivery_set(
        &self,
        item: &str,
        device: &str,
        state: Delivery,
    ) -> Result<()> {
        sqlx::query("UPDATE inbox_deliveries SET state = ? WHERE item_id = ? AND device_id = ?")
            .bind(state)
            .bind(item)
            .bind(device)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn inbox_update(&self, id: &str, body: &str, tags: Vec<String>) -> Result<()> {
        check_body(body)?;
        let tags = clean_tags(tags)?;
        let mut tx = self.pool.begin().await?;
        let kind: Kind = sqlx::query_scalar("SELECT kind FROM inbox_items WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NotFound)?;
        if kind == Kind::File {
            return Err(Error::Invalid("kind"));
        }
        let (kind, body) = tidy(body, kind == Kind::Snippet);
        sqlx::query("UPDATE inbox_items SET kind = ?, body = ?, search_text = ?, updated_at = ? WHERE id = ?")
            .bind(kind)
            .bind(&body)
            .bind(search_text(&body, &tags))
            .bind(now())
            .bind(id)
            .execute(&mut *tx)
            .await?;
        write_tags(&mut tx, id, &tags).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn inbox_get(&self, id: &str) -> Result<Item> {
        let mut query = QueryBuilder::new("SELECT * FROM inbox_items WHERE id = ");
        query.push_bind(id.to_string());
        self.inbox_fetch(query).await?.pop().ok_or(Error::NotFound)
    }

    pub async fn inbox_list(&self, filter: &Filter) -> Result<Vec<Item>> {
        self.inbox_query(filter, Some(PAGE)).await
    }

    async fn inbox_query(&self, filter: &Filter, limit: Option<i64>) -> Result<Vec<Item>> {
        let mut query = QueryBuilder::new("SELECT * FROM inbox_items WHERE 1 = 1");
        for word in filter.query.split_whitespace() {
            query
                .push(" AND search_text LIKE ")
                .push_bind(text::like_pattern(word))
                .push(" ESCAPE '\\'");
        }
        if let Some(kind) = filter.kind {
            query.push(" AND kind = ").push_bind(kind);
        }
        if filter.favorites {
            query.push(" AND favorite = 1");
        }
        if let Some(tag) = &filter.tag {
            query
                .push(" AND id IN (SELECT item_id FROM inbox_tags WHERE tag = ")
                .push_bind(tag.clone())
                .push(")");
        }
        query.push(" ORDER BY created_at DESC, id");
        if let Some(limit) = limit {
            query.push(" LIMIT ").push_bind(limit);
        }
        self.inbox_fetch(query).await
    }

    async fn inbox_fetch(&self, mut query: QueryBuilder<Sqlite>) -> Result<Vec<Item>> {
        let rows = query.build().fetch_all(&self.pool).await?;
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            items.push(Item {
                id: row.try_get("id")?,
                kind: row.try_get("kind")?,
                body: row.try_get("body")?,
                favorite: row.try_get("favorite")?,
                tags: Vec::new(),
                source_device: row.try_get("source_device")?,
                transfer_id: row.try_get("transfer_id")?,
                deliveries: Vec::new(),
                created_at: row.try_get("created_at")?,
                updated_at: row.try_get("updated_at")?,
            });
        }
        let mut tags: HashMap<String, Vec<String>> = HashMap::new();
        let mut deliveries: HashMap<String, Vec<DeliveryView>> = HashMap::new();
        // Bound parameters per statement are limited, so ask in groups.
        for group in items.chunks(500) {
            let mut query = QueryBuilder::<Sqlite>::new(
                "SELECT item_id, tag FROM inbox_tags WHERE item_id IN (",
            );
            let mut list = query.separated(", ");
            for item in group {
                list.push_bind(item.id.clone());
            }
            query.push(") ORDER BY tag");
            for (id, tag) in query
                .build_query_as::<(String, String)>()
                .fetch_all(&self.pool)
                .await?
            {
                tags.entry(id).or_default().push(tag);
            }
            let mut query = QueryBuilder::<Sqlite>::new(
                "SELECT item_id, device_id, state FROM inbox_deliveries WHERE item_id IN (",
            );
            let mut list = query.separated(", ");
            for item in group {
                list.push_bind(item.id.clone());
            }
            query.push(") ORDER BY device_id");
            for (id, device_id, state) in query
                .build_query_as::<(String, String, Delivery)>()
                .fetch_all(&self.pool)
                .await?
            {
                deliveries
                    .entry(id)
                    .or_default()
                    .push(DeliveryView { device_id, state });
            }
        }
        for item in &mut items {
            item.tags = tags.remove(&item.id).unwrap_or_default();
            item.deliveries = deliveries.remove(&item.id).unwrap_or_default();
        }
        Ok(items)
    }

    pub async fn inbox_tags(&self) -> Result<Vec<TagCount>> {
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT tag, COUNT(*) FROM inbox_tags GROUP BY tag ORDER BY COUNT(*) DESC, tag LIMIT 100",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(tag, count)| TagCount { tag, count })
            .collect())
    }

    pub async fn inbox_set_favorite(&self, id: &str, favorite: bool) -> Result<()> {
        let done = sqlx::query("UPDATE inbox_items SET favorite = ? WHERE id = ?")
            .bind(favorite)
            .bind(id)
            .execute(&self.pool)
            .await?;
        if done.rows_affected() == 0 {
            Err(Error::NotFound)
        } else {
            Ok(())
        }
    }

    pub async fn inbox_delete(&self, id: &str) -> Result<()> {
        let done = sqlx::query("DELETE FROM inbox_items WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        self.checkpoint().await
    }

    pub async fn inbox_clear(&self) -> Result<u64> {
        let done = sqlx::query("DELETE FROM inbox_items")
            .execute(&self.pool)
            .await?;
        self.checkpoint().await?;
        Ok(done.rows_affected())
    }

    /// The whole inbox, oldest first, as a readable or a machine-readable file.
    pub async fn inbox_export(&self, format: ExportFormat) -> Result<String> {
        let mut items = self.inbox_query(&Filter::default(), None).await?;
        items.reverse();
        Ok(match format {
            ExportFormat::Json => serde_json::to_string_pretty(&items)?,
            ExportFormat::Markdown => markdown(&items),
        })
    }
}

fn markdown(items: &[Item]) -> String {
    let mut out = String::from("# TekaDrop\n");
    for item in items {
        out.push_str("\n---\n\n");
        match item.kind {
            Kind::Snippet => {
                // A fence longer than any run of backticks in the snippet.
                let longest = item
                    .body
                    .split(|c| c != '`')
                    .map(str::len)
                    .max()
                    .unwrap_or(0);
                let fence = "`".repeat(longest.max(2) + 1);
                out.push_str(&format!("{fence}\n{}\n{fence}\n", item.body));
            }
            Kind::Link => out.push_str(&format!("<{}>\n", item.body)),
            Kind::Note | Kind::File => out.push_str(&format!("{}\n", item.body)),
        }
        if !item.tags.is_empty() {
            out.push_str(&format!("\nTags: {}\n", item.tags.join(", ")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashtags_are_whole_words() {
        assert_eq!(
            hashtags("Buy #milk, #été #42 a#b https://x.com/#frag #to-do!"),
            ["milk", "été", "to-do"]
        );
    }
}
