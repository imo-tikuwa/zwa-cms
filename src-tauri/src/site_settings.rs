//! Tauri commands for `zwa_app::site_settings`.

use std::collections::BTreeMap;

use tauri::AppHandle;
use zwa_app::site_settings;

use crate::error::Result;

#[tauri::command]
pub async fn site_settings_get(app: AppHandle) -> Result<BTreeMap<String, String>> {
    Ok(site_settings::get(&crate::db::open(&app)?).await?)
}

#[tauri::command]
pub async fn site_settings_save(app: AppHandle, values: BTreeMap<String, String>) -> Result<()> {
    Ok(site_settings::save(crate::ctx(&app), &crate::db::open(&app)?, values).await?)
}

#[tauri::command]
pub async fn basic_auth_get(app: AppHandle) -> Result<Option<String>> {
    Ok(site_settings::basic_auth_get(&crate::db::open(&app)?).await?)
}

#[tauri::command]
pub async fn basic_auth_set(app: AppHandle, user: String, password: String) -> Result<()> {
    Ok(site_settings::basic_auth_set(&crate::db::open(&app)?, &user, &password).await?)
}

#[tauri::command]
pub async fn basic_auth_clear(app: AppHandle) -> Result<()> {
    Ok(site_settings::basic_auth_clear(&crate::db::open(&app)?).await?)
}
