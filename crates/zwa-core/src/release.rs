//! Releases of the public repository on GitHub: where the app and the CLI
//! are distributed. Used by the app's update notice and `zwa update`.

use serde::Deserialize;

use crate::error::Result;

/// Releases, newest first (pre-releases too: every v0.x release is one).
const RELEASES: &str = "https://api.github.com/repos/imo-tikuwa/zwa-cms/releases?per_page=10";

pub struct Release {
    /// Without the leading "v".
    pub version: String,
    /// The tag, e.g. `v0.4.0`.
    pub tag: String,
    /// The release page.
    pub url: String,
    pub assets: Vec<Asset>,
}

#[derive(Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    pub size: u64,
}

/// `1.2.3` from `v1.2.3` or `1.2.3-rc1`; none if it is not three numbers.
pub fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.trim_start_matches('v').split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let v = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(v)
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((numbers(latest), numbers(current)), (Some(l), Some(c)) if l > c)
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("zwa-cms")
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_default()
}

/// The newest release (not a draft, with a version-number tag).
pub async fn latest() -> Result<Option<Release>> {
    #[derive(Deserialize)]
    struct Raw {
        tag_name: String,
        html_url: String,
        draft: bool,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    let releases: Vec<Raw> = http()
        .get(RELEASES)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(releases
        .into_iter()
        .find(|r| !r.draft && numbers(&r.tag_name).is_some())
        .map(|r| Release {
            version: r.tag_name.trim_start_matches('v').to_string(),
            tag: r.tag_name,
            url: r.html_url,
            assets: r.assets,
        }))
}

/// Downloads a release file.
pub async fn download(url: &str) -> Result<Vec<u8>> {
    let res = http().get(url).send().await?.error_for_status()?;
    Ok(res.bytes().await?.to_vec())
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
