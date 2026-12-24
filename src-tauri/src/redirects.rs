//! Tauri commands for `zwa_app::redirects`.

use tauri::AppHandle;
use zwa_app::redirects::{Redirect, RedirectInput};

use crate::error::Result;

#[tauri::command]
pub async fn redirects_list(app: AppHandle) -> Result<Vec<Redirect>> {
    Ok(zwa_app::redirects::list(&crate::db::open(&app)?).await?)
}

#[tauri::command]
pub async fn redirect_save(app: AppHandle, input: RedirectInput) -> Result<()> {
    Ok(zwa_app::redirects::save(&crate::db::open(&app)?, input).await?)
}

#[tauri::command]
pub async fn redirect_delete(app: AppHandle, id: i64) -> Result<()> {
    Ok(zwa_app::redirects::delete(&crate::db::open(&app)?, id).await?)
}
