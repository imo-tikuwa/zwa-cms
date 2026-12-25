//! A theme draft: changes to `theme/` kept on this PC until they are done,
//! so trying things out does not add commits to the site's repository.
//! Preview builds the repository's theme with the draft on top; publishing
//! uses the repository only, and committing the draft makes one commit.
//!
//! The app's theme screen keeps its draft in the window; this one is for
//! the local API (`zwa serve`). It lives in the data folder, one file per
//! site (by D1 database ID, which stays the same if the site is registered
//! again under another ID).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use crate::context::Context;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::github::theme::{self, Change};

/// Serializes read-modify-write of draft files within this process.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, PartialEq)]
struct Stored {
    /// The repository commit the draft started from.
    base: String,
    /// Path (below `theme/`) to new contents (Base64), or None to delete.
    changes: BTreeMap<String, Option<String>>,
}

/// The draft as the API shows it.
#[derive(Serialize)]
pub struct Draft {
    pub base: String,
    pub changes: Vec<DraftChange>,
}

#[derive(Serialize)]
pub struct DraftChange {
    pub path: String,
    /// Base64; null when the draft deletes the file.
    pub content: Option<String>,
}

impl From<Stored> for Draft {
    fn from(s: Stored) -> Self {
        Self {
            base: s.base,
            changes: s
                .changes
                .into_iter()
                .map(|(path, content)| DraftChange { path, content })
                .collect(),
        }
    }
}

fn file(ctx: &Context, db: &Db) -> PathBuf {
    ctx.data_dir
        .join("theme-drafts")
        .join(format!("{}.json", db.site.d1_database_id))
}

fn read(ctx: &Context, db: &Db) -> Result<Option<Stored>> {
    match std::fs::read(file(ctx, db)) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn write(ctx: &Context, db: &Db, stored: &Stored) -> Result<()> {
    crate::api_connection::write_private(&file(ctx, db), &serde_json::to_vec(stored)?)
}

fn decode(path: &str, content: &str) -> Result<Vec<u8>> {
    STANDARD
        .decode(content.trim())
        .map_err(|_| Error::Invalid(format!("テーマのファイル {path} の内容が Base64 として読めません")))
}

/// Applies the draft's changes to the repository's files.
fn apply(files: &mut BTreeMap<String, Vec<u8>>, changes: &BTreeMap<String, Option<String>>) -> Result<()> {
    for (path, content) in changes {
        match content {
            Some(c) => {
                files.insert(path.clone(), decode(path, c)?);
            }
            None => {
                files.remove(path);
            }
        }
    }
    Ok(())
}

/// The site's draft, if there is one.
pub fn get(ctx: &Context, db: &Db) -> Result<Option<Draft>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    Ok(read(ctx, db)?.map(Draft::from))
}

/// Number of files the draft changes; 0 when there is none.
pub fn count(ctx: &Context, db: &Db) -> Result<usize> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    Ok(read(ctx, db)?.map_or(0, |s| s.changes.len()))
}

/// Adds changes to the draft (starting one from the repository's current
/// commit if there is none). A later change to the same path replaces the
/// earlier one. Refused, leaving the draft as it was, when a template in
/// the result does not compile.
pub async fn put(ctx: &Context, db: &Db, changes: &[Change]) -> Result<Draft> {
    if changes.is_empty() {
        return Err(Error::Invalid("下書きに入れる変更がありません".into()));
    }
    for c in changes {
        theme::check_path(&c.path)?;
        if let Some(content) = &c.content {
            decode(&c.path, content)?;
        }
    }
    // Read GitHub before taking the lock (it may take a while).
    let snapshot = theme::load(ctx, db).await?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut stored = read(ctx, db)?.unwrap_or(Stored {
        base: snapshot.head.clone(),
        changes: BTreeMap::new(),
    });
    for c in changes {
        stored.changes.insert(c.path.clone(), c.content.clone());
    }
    let mut files = snapshot.files;
    apply(&mut files, &stored.changes)?;
    zwa_site::check_theme(&files).map_err(|e| Error::Invalid(e.to_string()))?;
    write(ctx, db, &stored)?;
    Ok(stored.into())
}

/// Throws the draft away. Returns whether there was one.
pub fn discard(ctx: &Context, db: &Db) -> Result<bool> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match std::fs::remove_file(file(ctx, db)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Theme files for a preview: the repository's, with the draft on top.
pub async fn preview_files(ctx: &Context, db: &Db) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut files = theme::load(ctx, db).await?.files;
    let stored = {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read(ctx, db)?
    };
    if let Some(stored) = stored {
        apply(&mut files, &stored.changes)?;
    }
    Ok(files)
}

/// Saves the draft to the repository as one commit, then removes it.
/// Refused like any theme save: a file over the size limit, a broken
/// template, or `theme/` changed on GitHub since the draft started.
pub async fn commit(ctx: &Context, db: &Db, message: &str) -> Result<String> {
    let stored = {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read(ctx, db)?
    }
    .ok_or_else(|| Error::Invalid("テーマの下書きがありません".into()))?;
    let changes: Vec<Change> = stored
        .changes
        .iter()
        .map(|(path, content)| Change { path: path.clone(), content: content.clone() })
        .collect();
    let sha = crate::theme::save(ctx, db, &stored.base, &changes, message).await?;
    // Keep a draft that was changed while the commit was being made.
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if read(ctx, db)?.as_ref() == Some(&stored) {
        let _ = std::fs::remove_file(file(ctx, db));
    }
    Ok(sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_replaces_and_deletes() {
        let mut files = BTreeMap::from([
            ("style.css".to_string(), b"a".to_vec()),
            ("old.html".to_string(), b"x".to_vec()),
        ]);
        let changes = BTreeMap::from([
            ("style.css".to_string(), Some(STANDARD.encode("b"))),
            ("old.html".to_string(), None),
            ("img/i.png".to_string(), Some(STANDARD.encode([1u8, 2]))),
        ]);
        apply(&mut files, &changes).unwrap();
        assert_eq!(files["style.css"], b"b");
        assert!(!files.contains_key("old.html"));
        assert_eq!(files["img/i.png"], [1, 2]);
    }
}
