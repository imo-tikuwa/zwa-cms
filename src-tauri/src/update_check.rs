//! Tells whether a newer version is on the project's GitHub releases. Only
//! a notice: the user downloads the installer from the release page. At most
//! once a day (the answer is kept in the settings), and off in the app
//! settings ("ウィンドウと通知").

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::error::Result;
use crate::settings;

const INTERVAL_SECS: u64 = 24 * 60 * 60;

/// The newest release, as last seen.
#[derive(Clone, Serialize, Deserialize)]
pub struct Latest {
    /// Without the leading "v".
    pub version: String,
    /// The release page.
    pub url: String,
}

#[derive(Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

async fn fetch() -> Result<Option<Latest>> {
    Ok(zwa_core::release::latest().await?.map(|r| Latest {
        version: r.version,
        url: r.url,
    }))
}

/// The newer version, if there is one. Errors (offline, rate limits) only go
/// to the log and count as none.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<UpdateInfo>> {
    let mut s = settings::load(&app)?;
    if s.update_check_off {
        return Ok(None);
    }
    if s.update_checked_at.is_none_or(|at| now().saturating_sub(at) >= INTERVAL_SECS) {
        match fetch().await {
            Ok(latest) => {
                s.update_latest = latest;
                s.update_checked_at = Some(now());
                settings::save(&app, &s)?;
            }
            Err(e) => log::warn!("update check: {e}"),
        }
    }
    let current = app.package_info().version.to_string();
    Ok(s.update_latest
        .filter(|l| zwa_core::release::is_newer(&l.version, &current))
        .map(|l| UpdateInfo {
            version: l.version,
            url: l.url,
        }))
}
