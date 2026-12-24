//! Site setup commands (`zwa_app::sites`).

use serde::Serialize;
use tauri::AppHandle;
use zwa_app::sites::{self, SitesState};

use crate::cloudflare::D1Database;
use crate::error::{Error, Result};

#[tauri::command]
pub fn sites_state(app: AppHandle) -> Result<SitesState> {
    Ok(sites::state(crate::ctx(&app))?)
}

#[tauri::command]
pub fn site_select(app: AppHandle, database_id: String) -> Result<SitesState> {
    Ok(sites::select(crate::ctx(&app), database_id)?)
}

/// Removes the site from this machine's list (and its GitHub token).
/// Cloudflare resources are kept.
#[tauri::command]
pub fn site_forget(app: AppHandle, database_id: String) -> Result<SitesState> {
    crate::github::token::delete(&database_id)?;
    Ok(sites::forget(crate::ctx(&app), &database_id)?)
}

#[tauri::command]
pub async fn site_create(app: AppHandle, site_id: String, title: String) -> Result<SitesState> {
    Ok(sites::create(crate::ctx(&app), site_id, title).await?)
}

#[tauri::command]
pub async fn site_connect_candidates(app: AppHandle) -> Result<Vec<D1Database>> {
    Ok(sites::connect_candidates(crate::ctx(&app)).await?)
}

#[tauri::command]
pub async fn site_connect(app: AppHandle, database_id: String) -> Result<SitesState> {
    Ok(sites::connect(crate::ctx(&app), &database_id).await?)
}

#[derive(Serialize)]
pub struct DeleteResult {
    state: SitesState,
    /// Things left behind that the user may want to remove by hand.
    warnings: Vec<String>,
}

/// Deletes the current site and everything the app made for it on
/// Cloudflare: the scheduler Worker and Actions token (GitHub), the
/// Turnstile widget, the Worker, the R2 bucket and the D1 database. The
/// GitHub repository and tokens are left alone.
#[tauri::command]
pub async fn site_delete(app: AppHandle, site_id: String) -> Result<DeleteResult> {
    let db = crate::db::open(&app)?;
    if site_id != db.site.id {
        return Err(Error::Invalid("サイト ID が一致しません".into()));
    }
    let mut warnings = Vec::new();
    log::info!("site delete {}: start", db.site.id);

    crate::github::unlink(&db).await?;
    if let Some(w) = crate::forms::forms_disable(app.clone()).await? {
        log::warn!("site delete {}: {w}", db.site.id);
        warnings.push(w);
    }
    sites::delete_resources(&db).await?;

    let state = site_forget(app, db.site.d1_database_id.clone())?;
    Ok(DeleteResult { state, warnings })
}
