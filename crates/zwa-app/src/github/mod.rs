//! The site's GitHub repository: the REST client, the link's D1 settings,
//! and the theme kept in `theme/`. Linking itself is done by the desktop
//! app.

use serde_json::json;

use crate::db::{Db, NOW};
use crate::error::Result;

pub mod client;
pub mod theme;
pub mod zwa_version;

/// `settings` keys (D1). `github.dispatched_at` / `github.dispatch_count` /
/// `github.dispatch_error` are written by the scheduler Worker.
pub mod keys {
    pub const REPO: &str = "github.repo";
    pub const BRANCH: &str = "github.branch";
    pub const CF_TOKEN_ID: &str = "github.cf_token_id";
    pub const SCHEDULE: &str = "github.schedule";
    pub const DISPATCHED_AT: &str = "github.dispatched_at";
    pub const DISPATCH_ERROR: &str = "github.dispatch_error";
}

/// A setting, with empty values read as unset.
pub async fn setting(db: &Db, key: &str) -> Result<Option<String>> {
    Ok(db.d1().setting(key).await?.filter(|v| !v.is_empty()))
}

pub async fn set_setting(db: &Db, key: &str, value: &str) -> Result<()> {
    db.query(
        &format!(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = {NOW}"
        ),
        &[json!(key), json!(value)],
    )
    .await?;
    Ok(())
}
