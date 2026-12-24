//! The sites registered on this machine and the chosen account, in
//! `settings.json` in the config directory.
//!
//! The file may hold other keys (the desktop app's own preferences); saving
//! here keeps them.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::context::Context;
use crate::error::Result;

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Registry {
    pub account_id: Option<String>,
    #[serde(default)]
    pub sites: Vec<Site>,
    /// D1 database ID of the site being edited.
    pub current_site: Option<String>,
}

/// Local pointer to a site's Cloudflare resources. The site's own data
/// (including these names) lives in its D1 `settings` table, so another
/// machine can re-register it with "connect existing site".
#[derive(Clone, Serialize, Deserialize)]
pub struct Site {
    pub id: String,
    pub title: String,
    pub account_id: String,
    pub d1_database_id: String,
    pub d1_database_name: String,
    pub r2_bucket: String,
    pub worker_name: String,
}

pub fn path(ctx: &Context) -> PathBuf {
    ctx.config_dir.join("settings.json")
}

/// The whole file as a JSON object (empty when there is none yet).
pub fn read_object(ctx: &Context) -> Result<Map<String, Value>> {
    match std::fs::read_to_string(path(ctx)) {
        Ok(json) => Ok(serde_json::from_str(&json)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e.into()),
    }
}

pub fn write_object(ctx: &Context, object: &Map<String, Value>) -> Result<()> {
    let path = path(ctx);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(object)?)?;
    Ok(())
}

pub fn load(ctx: &Context) -> Result<Registry> {
    Ok(serde_json::from_value(Value::Object(read_object(ctx)?))?)
}

pub fn save(ctx: &Context, registry: &Registry) -> Result<()> {
    let mut object = read_object(ctx)?;
    let Value::Object(fields) = serde_json::to_value(registry)? else {
        unreachable!("Registry serializes to an object");
    };
    object.extend(fields);
    write_object(ctx, &object)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoSecrets;
    impl crate::Secrets for NoSecrets {
        fn cloudflare(&self) -> Result<Option<crate::Credential>> {
            Ok(None)
        }
        fn github_token(&self, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
    }

    #[test]
    fn save_keeps_other_keys() {
        let dir = std::env::temp_dir().join(format!("zwa-app-registry-{}", std::process::id()));
        let ctx = Context::new(dir.clone(), dir.clone(), dir.clone(), Box::new(NoSecrets));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path(&ctx), r#"{"keep_in_tray": true, "account_id": "old"}"#).unwrap();

        let mut registry = load(&ctx).unwrap();
        assert_eq!(registry.account_id.as_deref(), Some("old"));
        registry.account_id = Some("new".into());
        save(&ctx, &registry).unwrap();

        let object = read_object(&ctx).unwrap();
        assert_eq!(object["keep_in_tray"], Value::Bool(true));
        assert_eq!(object["account_id"], Value::String("new".into()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
