//! This PC's app preferences, in `settings.json` in the app config
//! directory. The same file holds the registered sites and the chosen
//! account (`zwa_app::registry`); each side keeps the other's keys.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::AppHandle;

use crate::error::Result;

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Stay in the tray when the window is closed, instead of quitting.
    /// Off by default (until 2026-11-02 it was the default, as the inverse
    /// `quit_on_close`, which is now ignored).
    #[serde(default)]
    pub keep_in_tray: bool,
    /// No desktop notification when AI or publishing finishes while the
    /// window is hidden.
    #[serde(default, alias = "ai_notify_off")]
    pub notify_off: bool,
    /// No system sound when a confirmation or warning appears (Windows).
    #[serde(default)]
    pub sound_off: bool,
    /// Claude model for sites that don't choose one (`ai.model` unset).
    #[serde(default)]
    pub ai_default_model: Option<String>,
    /// Secrets are encrypted and opened with Windows Hello (src/lock).
    #[serde(default)]
    pub lock_enabled: bool,
    /// Minutes without use before locking (0 = only at startup). Unset = 30.
    #[serde(default)]
    pub lock_minutes: Option<u32>,
    /// Don't look for a newer version on GitHub (src/update_check.rs).
    #[serde(default)]
    pub update_check_off: bool,
    /// When GitHub was last asked (Unix seconds), and what it said.
    #[serde(default)]
    pub update_checked_at: Option<u64>,
    #[serde(default)]
    pub update_latest: Option<crate::update_check::Latest>,
    /// The rest of the file (the registry), written back unchanged.
    #[serde(flatten)]
    rest: Map<String, Value>,
}

pub fn load(app: &AppHandle) -> Result<Settings> {
    let object = zwa_app::registry::read_object(crate::ctx(app))?;
    Ok(serde_json::from_value(Value::Object(object))?)
}

pub fn save(app: &AppHandle, settings: &Settings) -> Result<()> {
    let Value::Object(object) = serde_json::to_value(settings)? else {
        unreachable!("Settings serializes to an object");
    };
    Ok(zwa_app::registry::write_object(crate::ctx(app), &object)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_registry_keys() {
        let json = r#"{"account_id":"a","sites":[{"id":"x"}],"current_site":"d","keep_in_tray":true}"#;
        let mut settings: Settings = serde_json::from_str(json).unwrap();
        assert!(settings.keep_in_tray);
        settings.sound_off = true;
        let out = serde_json::to_value(&settings).unwrap();
        assert_eq!(out["account_id"], "a");
        assert_eq!(out["sites"][0]["id"], "x");
        assert_eq!(out["current_site"], "d");
        assert_eq!(out["sound_off"], true);
    }
}
