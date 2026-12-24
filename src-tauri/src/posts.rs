//! Tauri commands for `zwa_app::posts`.

use tauri::AppHandle;
use zwa_app::posts::{Post, PostInput, PostSummary};

use crate::error::Result;

#[tauri::command]
pub async fn posts_list(app: AppHandle, kind: String) -> Result<Vec<PostSummary>> {
    Ok(zwa_app::posts::list(&crate::db::open(&app)?, kind).await?)
}

#[tauri::command]
pub async fn post_get(app: AppHandle, id: i64) -> Result<Post> {
    Ok(zwa_app::posts::get(&crate::db::open(&app)?, id).await?)
}

#[tauri::command]
pub async fn post_save(app: AppHandle, input: PostInput) -> Result<Post> {
    Ok(zwa_app::posts::save(&crate::db::open(&app)?, input).await?)
}

#[tauri::command]
pub async fn post_delete(app: AppHandle, id: i64) -> Result<()> {
    Ok(zwa_app::posts::delete(&crate::db::open(&app)?, id).await?)
}
