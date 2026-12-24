//! Tauri commands for `zwa_app::taxonomy`.

use tauri::AppHandle;
use zwa_app::taxonomy::{Category, Tag, TermInput};

use crate::error::Result;

#[tauri::command]
pub async fn categories_list(app: AppHandle) -> Result<Vec<Category>> {
    Ok(zwa_app::taxonomy::categories(&crate::db::open(&app)?).await?)
}

#[tauri::command]
pub async fn category_save(app: AppHandle, input: TermInput) -> Result<i64> {
    Ok(zwa_app::taxonomy::category_save(&crate::db::open(&app)?, input).await?)
}

#[tauri::command]
pub async fn category_delete(app: AppHandle, id: i64) -> Result<()> {
    Ok(zwa_app::taxonomy::category_delete(&crate::db::open(&app)?, id).await?)
}

#[tauri::command]
pub async fn tags_list(app: AppHandle) -> Result<Vec<Tag>> {
    Ok(zwa_app::taxonomy::tags(&crate::db::open(&app)?).await?)
}

#[tauri::command]
pub async fn tag_save(app: AppHandle, input: TermInput) -> Result<i64> {
    Ok(zwa_app::taxonomy::tag_save(&crate::db::open(&app)?, input).await?)
}

#[tauri::command]
pub async fn tag_delete(app: AppHandle, id: i64) -> Result<()> {
    Ok(zwa_app::taxonomy::tag_delete(&crate::db::open(&app)?, id).await?)
}

#[tauri::command]
pub async fn authors_list(app: AppHandle) -> Result<Vec<Tag>> {
    Ok(zwa_app::taxonomy::authors(&crate::db::open(&app)?).await?)
}

#[tauri::command]
pub async fn author_save(app: AppHandle, input: TermInput) -> Result<i64> {
    Ok(zwa_app::taxonomy::author_save(&crate::db::open(&app)?, input).await?)
}

#[tauri::command]
pub async fn author_delete(app: AppHandle, id: i64) -> Result<()> {
    Ok(zwa_app::taxonomy::author_delete(&crate::db::open(&app)?, id).await?)
}
