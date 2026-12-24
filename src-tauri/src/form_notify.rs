//! Tauri commands for `zwa_app::form_notify`.

use tauri::AppHandle;
use zwa_app::form_notify::{self, Header, Target};

use crate::error::Result;

/// Takes effect at once: the Worker reads them on each submission.
#[tauri::command]
pub async fn form_set_notify(app: AppHandle, id: i64, targets: Vec<Target>) -> Result<()> {
    Ok(form_notify::set(&crate::db::open(&app)?, id, targets).await?)
}

/// Sends one request built by `notify.js` in the app; the error carries the
/// response so a wrong URL or token shows what the service said.
#[tauri::command]
pub async fn form_notify_test(kind: String, url: String, headers: Vec<Header>, body: String) -> Result<()> {
    Ok(form_notify::test(kind, url, headers, body).await?)
}
