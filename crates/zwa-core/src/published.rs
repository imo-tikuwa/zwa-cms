//! What the last publish put on the site (table `published_files`), so the
//! next publish plan can list the pages and files that would change. Written
//! by every publish: the app, `zwa serve` and `zwa publish` (GitHub Actions).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::basic_auth::BasicAuth;
use crate::d1::D1;
use crate::Result;

#[derive(Serialize, Deserialize)]
pub struct Manifest {
    /// `zwa.published_at` of that publish: if the setting moved on, someone
    /// published without recording this (an older `zwa`), so it is stale.
    pub published_at: String,
    /// Path to SHA-256 (hex) of every file.
    pub files: BTreeMap<String, String>,
    /// [`worker_key`] of that publish.
    pub worker: String,
}

/// Every file of a build: path and SHA-256 (hex), sorted by path.
pub fn files_of(dir: &Path) -> Result<Vec<(String, String)>> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, String)>) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(&path, base, out)?;
            } else {
                let rel = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                let digest = Sha256::digest(std::fs::read(&path)?);
                out.push((rel, digest.iter().map(|b| format!("{b:02x}")).collect()));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files)?;
    files.sort();
    Ok(files)
}

/// The Worker's settings that a publish sends besides the files.
pub fn worker_key(auth: Option<&BasicAuth>, forms: bool) -> String {
    let auth = match auth {
        Some(a) => format!("auth:{}:{}", a.user, a.hash),
        None => "auth:none".into(),
    };
    format!("{auth};forms:{}", if forms { "on" } else { "off" })
}

/// The record of the last publish, if there is one that can be read.
pub async fn load(d1: &D1<'_>) -> Option<Manifest> {
    #[derive(Deserialize)]
    struct Row {
        manifest: String,
    }
    let rows: Vec<Row> = d1
        .rows("SELECT manifest FROM published_files WHERE id = 1", &[])
        .await
        .ok()?;
    serde_json::from_str(&rows.into_iter().next()?.manifest).ok()
}

pub async fn save(d1: &D1<'_>, manifest: &Manifest) -> Result<()> {
    d1.query(
        "INSERT INTO published_files (id, manifest) VALUES (1, ?1)
         ON CONFLICT (id) DO UPDATE SET manifest = excluded.manifest,
           updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
        &[json!(serde_json::to_string(manifest)?)],
    )
    .await?;
    Ok(())
}
