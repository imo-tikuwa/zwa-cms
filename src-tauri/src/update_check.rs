//! Tells whether a newer version is on the project's GitHub releases. Only
//! a notice: the user downloads the installer from the release page. At most
//! once a day (the answer is kept in the settings), and off in the app
//! settings ("ウィンドウと通知").

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::error::Result;
use crate::settings;

/// Releases of the public repository, newest first (pre-releases too: every
/// v0.x release is one).
const RELEASES: &str = "https://api.github.com/repos/imo-tikuwa/zwa-cms/releases?per_page=10";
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

/// `1.2.3` from `v1.2.3` or `1.2.3-rc1`; none if it is not three numbers.
fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.trim_start_matches('v').split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let v = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(v)
}

fn is_newer(latest: &str, current: &str) -> bool {
    matches!((numbers(latest), numbers(current)), (Some(l), Some(c)) if l > c)
}

async fn fetch() -> Result<Option<Latest>> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        html_url: String,
        draft: bool,
    }
    let releases: Vec<Release> = reqwest::Client::new()
        .get(RELEASES)
        .header(reqwest::header::USER_AGENT, "zwa-cms")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(releases
        .into_iter()
        .find(|r| !r.draft && numbers(&r.tag_name).is_some())
        .map(|r| Latest {
            version: r.tag_name.trim_start_matches('v').to_string(),
            url: r.html_url,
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
        .filter(|l| is_newer(&l.version, &current))
        .map(|l| UpdateInfo {
            version: l.version,
            url: l.url,
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.3.2", "0.3.1"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.99.0"));
        assert!(!is_newer("0.3.1", "0.3.1"));
        assert!(!is_newer("0.3.0", "0.3.1"));
        assert!(!is_newer("0.3.1-test1", "0.3.1"));
        assert!(!is_newer("nightly", "0.3.1"));
        assert_eq!(numbers("v1.2"), None);
    }
}
