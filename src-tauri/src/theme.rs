//! Custom themes, kept in `theme/` of the site's GitHub repository (see
//! `github::theme`). Builds read them from there; the theme screen edits
//! them and saves each change as one commit.

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use tauri::AppHandle;

use crate::db::Db;
use crate::error::Result;
use crate::github::theme::{self, Change};

/// Theme files for a build.
pub async fn load_files(app: &AppHandle, db: &Db) -> Result<BTreeMap<String, Vec<u8>>> {
    Ok(theme::load(app, db).await?.files)
}

/// A theme file from the editor; `content` is Base64.
#[derive(serde::Deserialize)]
pub struct ThemeFileInput {
    path: String,
    content: String,
}

pub fn decode_files(files: Vec<ThemeFileInput>) -> Result<BTreeMap<String, Vec<u8>>> {
    files
        .into_iter()
        .map(|f| {
            let bytes = STANDARD
                .decode(&f.content)
                .map_err(|_| crate::error::Error::Invalid(format!("{} の内容を読み取れません", f.path)))?;
            Ok((f.path, bytes))
        })
        .collect()
}

/// The built-in theme, for the editor to show and copy from.
#[tauri::command]
pub fn theme_defaults() -> Vec<ThemeFileData> {
    zwa_site::DEFAULT_THEME
        .iter()
        .map(|(path, source)| ThemeFileData { path: path.to_string(), content: STANDARD.encode(source) })
        .collect()
}

#[derive(Serialize)]
pub struct ThemeFileData {
    path: String,
    /// Base64.
    content: String,
}

#[derive(Serialize)]
pub struct ThemeData {
    /// The commit read; passed back to `theme_save`.
    head: String,
    files: Vec<ThemeFileData>,
}

#[tauri::command]
pub async fn theme_load(app: AppHandle) -> Result<ThemeData> {
    let db = Db::open(&app)?;
    let snapshot = theme::load(&app, &db).await?;
    Ok(ThemeData {
        head: snapshot.head,
        files: snapshot
            .files
            .into_iter()
            .map(|(path, bytes)| ThemeFileData { path, content: STANDARD.encode(bytes) })
            .collect(),
    })
}

/// Commits the changes and returns the new commit. Templates are checked
/// first, so a broken template is never saved.
#[tauri::command]
pub async fn theme_save(app: AppHandle, base: String, changes: Vec<Change>, message: String) -> Result<String> {
    let db = Db::open(&app)?;
    let mut files = theme::load(&app, &db).await?.files;
    for c in &changes {
        match &c.content {
            Some(content) => {
                let bytes = STANDARD
                    .decode(content)
                    .map_err(|_| crate::error::Error::Invalid(format!("{} の内容を読み取れません", c.path)))?;
                files.insert(c.path.clone(), bytes);
            }
            None => {
                files.remove(&c.path);
            }
        }
    }
    zwa_site::check_theme(&files).map_err(|e| crate::error::Error::Invalid(e.to_string()))?;
    theme::save(&db, &base, &changes, &message).await
}
