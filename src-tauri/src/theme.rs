//! Tauri commands for `zwa_app::theme`.

use tauri::AppHandle;
use zwa_app::theme::{self, Change, ThemeData, ThemeFileData};

use crate::error::Result;

/// The built-in theme, for the editor to show and copy from.
#[tauri::command]
pub fn theme_defaults() -> Vec<ThemeFileData> {
    theme::defaults()
}

#[tauri::command]
pub async fn theme_load(app: AppHandle) -> Result<ThemeData> {
    Ok(theme::load(crate::ctx(&app), &crate::db::open(&app)?).await?)
}

/// Commits the changes and returns the new commit. Templates are checked
/// first, so a broken template is never saved.
#[tauri::command]
pub async fn theme_save(app: AppHandle, base: String, changes: Vec<Change>, message: String) -> Result<String> {
    Ok(theme::save(crate::ctx(&app), &crate::db::open(&app)?, &base, &changes, &message).await?)
}
