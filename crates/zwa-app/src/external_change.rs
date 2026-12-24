//! Changes made through `zwa serve`, for the app to notice. After each
//! change the server writes one row in `settings` ([`KEY`]); the app polls
//! it and asks to reload when it moves (or while the server publishes).
//! Not counted as an unpublished settings change.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::Result;
use crate::db::Db;

pub const KEY: &str = "zwa.external_change";

/// The last change through the API server.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Change {
    /// The connection's name (as made in the app's "外部ツール連携").
    pub connection: String,
    /// What was done, for people: "記事・固定ページを更新" and so on.
    pub action: String,
    /// Differs on every change, even two in the same second.
    pub id: String,
    /// When, UTC (`updated_at` of the row).
    #[serde(default)]
    pub at: String,
}

#[derive(Serialize)]
pub struct State {
    pub change: Option<Change>,
    /// The API server (or another `zwa` command) is publishing now.
    pub publishing: bool,
}

/// Records a change made through the API server.
pub async fn record(db: &Db, connection: &str, action: &str) -> Result<()> {
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        .to_string();
    let value = json!({ "connection": connection, "action": action, "id": id }).to_string();
    db.query(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value,
           updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
        &[json!(KEY), json!(value)],
    )
    .await?;
    Ok(())
}

/// The last change, and whether a `zwa` command holds the publish lock.
pub async fn state(db: &Db) -> Result<State> {
    #[derive(Deserialize)]
    struct Row {
        key: String,
        value: String,
        updated_at: String,
        fresh: i64,
    }
    let rows: Vec<Row> = db
        .rows(
            &format!(
                "SELECT key, value, updated_at,
                        updated_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-{} minutes') AS fresh
                   FROM settings WHERE key IN (?1, ?2)",
                zwa_core::publish_lock::LEASE_MINUTES
            ),
            &[json!(KEY), json!(zwa_core::publish_lock::KEY)],
        )
        .await?;
    let mut state = State { change: None, publishing: false };
    for row in rows {
        if row.key == KEY {
            state.change = serde_json::from_str::<Change>(&row.value).ok().map(|c| Change { at: row.updated_at, ..c });
        } else {
            #[derive(Deserialize)]
            struct Lock {
                by: Option<String>,
            }
            let by = serde_json::from_str::<Lock>(&row.value).ok().and_then(|l| l.by);
            state.publishing = row.fresh == 1 && by.as_deref() == Some("cli");
        }
    }
    Ok(state)
}
