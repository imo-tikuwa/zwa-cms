//! Which `zwa` release the site repository's workflow uses (scheduled
//! posts). The workflow reads it from the `zwa-version` file, so a new
//! release changes nothing until it is chosen here; writing the file needs
//! only the Contents permission the app's token has (the workflow file
//! itself would need Workflows).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};

use super::client::api_error;
use super::theme::Repo;
use crate::context::Context;
use crate::db::Db;
use crate::error::{Error, Result};

pub const FILE: &str = "zwa-version";
const WORKFLOW: &str = ".github/workflows/zwa-publish.yml";

#[derive(Serialize)]
pub struct ZwaVersion {
    /// The workflow reads `zwa-version`. Repositories made from the template
    /// before it did build zwa from the main branch instead.
    pub pinned: bool,
    /// The release it uses (e.g. `v0.4.0`), when pinned.
    pub version: Option<String>,
    /// The newest release, when GitHub answered.
    pub latest: Option<String>,
}

/// A file on the branch: its text and blob SHA, None when it is not there.
async fn file(repo: &Repo, path: &str) -> Result<Option<(String, String)>> {
    let (status, body) = repo
        .gh
        .send(Method::GET, &format!("/repos/{}/contents/{path}?ref={}", repo.name, repo.branch), None)
        .await?;
    if status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(api_error(status, &body));
    }
    let content: String = body["content"].as_str().unwrap_or_default().split_whitespace().collect();
    let bytes = STANDARD
        .decode(content)
        .map_err(|_| Error::Invalid(format!("GitHub の {path} を読み取れません")))?;
    Ok(Some((
        String::from_utf8_lossy(&bytes).into_owned(),
        body["sha"].as_str().unwrap_or_default().to_string(),
    )))
}

fn is_tag(v: &str) -> bool {
    v.starts_with('v') && !v.contains('-') && zwa_core::release::numbers(v).is_some()
}

/// `ZWA_DEFAULT_VERSION: v0.4.0` in the workflow: used without the file.
fn default_in(workflow: &str) -> Option<String> {
    workflow
        .lines()
        .find_map(|l| l.trim().strip_prefix("ZWA_DEFAULT_VERSION:"))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| is_tag(v))
}

pub async fn get(ctx: &Context, db: &Db) -> Result<ZwaVersion> {
    let repo = Repo::open(ctx, db).await?;
    let workflow = file(&repo, WORKFLOW).await?.map(|(text, _)| text).unwrap_or_default();
    let pinned = workflow.contains(FILE);
    let version = if pinned {
        match file(&repo, FILE).await? {
            Some((text, _)) => Some(text.trim().to_string()).filter(|v| !v.is_empty()),
            None => None,
        }
        .or_else(|| default_in(&workflow))
    } else {
        None
    };
    let latest = match zwa_core::release::latest().await {
        Ok(r) => r.map(|r| r.tag),
        Err(e) => {
            log::warn!("zwa version: could not read the releases: {e}");
            None
        }
    };
    Ok(ZwaVersion { pinned, version, latest })
}

/// Writes `zwa-version` (one commit). The next run of the workflow uses it.
pub async fn set(ctx: &Context, db: &Db, version: &str) -> Result<()> {
    let version = version.trim();
    if !is_tag(version) {
        return Err(Error::Invalid(format!("zwa の版は v0.4.0 のような形で指定してください（入力: {version}）")));
    }
    let repo = Repo::open(ctx, db).await?;
    let mut body = json!({
        "message": format!("Use zwa {version} for publishing"),
        "content": STANDARD.encode(format!("{version}\n")),
        "branch": repo.branch,
    });
    if let Some((_, sha)) = file(&repo, FILE).await? {
        body["sha"] = Value::String(sha);
    }
    repo.gh
        .call(Method::PUT, &format!("/repos/{}/contents/{FILE}", repo.name), Some(body))
        .await?;
    log::info!("zwa version: {} now uses {version}", repo.name);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_default_from_the_workflow() {
        let wf = "env:\n  # x\n  ZWA_DEFAULT_VERSION: v0.4.0\n  ZWA_SITE_ID: x\n";
        assert_eq!(default_in(wf).as_deref(), Some("v0.4.0"));
        assert_eq!(default_in("env:\n  ZWA_VERSION: main\n"), None);
        assert!(is_tag("v1.2.3"));
        assert!(!is_tag("1.2.3") && !is_tag("v1.2") && !is_tag("v0.3.1-test1") && !is_tag("main"));
    }
}
