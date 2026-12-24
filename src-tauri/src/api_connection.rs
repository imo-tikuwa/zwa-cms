//! "外部ツール連携" in the app settings: connections for `zwa serve` on
//! another machine (`zwa_app::api_connection`).

use tauri::AppHandle;
use zwa_app::api_connection::{self, Connection, CreateInput, Created, GitHubCheck};

use crate::error::Result;

#[tauri::command]
pub fn api_connection_list(app: AppHandle) -> Result<Vec<Connection>> {
    Ok(api_connection::list(crate::ctx(&app))?)
}

/// The code `zwa config request` printed next to the key.
#[tauri::command]
pub fn api_connection_code(recipient: String) -> String {
    api_connection::confirm_code(&recipient)
}

#[tauri::command]
pub async fn api_connection_check_github(app: AppHandle, site: String, token: String) -> Result<GitHubCheck> {
    Ok(api_connection::check_github(crate::ctx(&app), &site, &token).await?)
}

#[tauri::command]
pub async fn api_connection_create(app: AppHandle, input: CreateInput) -> Result<Created> {
    log::info!("api connection: exporting {:?} for {} site(s)", input.name, input.sites.len());
    Ok(api_connection::create(crate::ctx(&app), input).await?)
}

/// Returns a warning when the Cloudflare token could not be deleted.
#[tauri::command]
pub async fn api_connection_delete(app: AppHandle, id: String) -> Result<Option<String>> {
    Ok(api_connection::delete(crate::ctx(&app), &id).await?)
}

/// The last change made to the open site through `zwa serve`, and whether
/// it is publishing; the app polls this (`src/lib/externalChange.ts`).
#[tauri::command]
pub async fn external_change_state(app: AppHandle) -> Result<zwa_app::external_change::State> {
    let db = crate::db::open(&app)?;
    Ok(zwa_app::external_change::state(&db).await?)
}
