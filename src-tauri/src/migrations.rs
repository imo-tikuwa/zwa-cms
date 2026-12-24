//! Applies pending migrations to the current site (`zwa_app::migrations`).

use tauri::AppHandle;

use crate::error::Result;

/// Called by the UI when a site becomes current.
#[tauri::command]
pub async fn site_migrate(app: AppHandle) -> Result<()> {
    let ctx = crate::ctx(&app);
    Ok(zwa_app::migrations::ensure(ctx, &zwa_app::db::Db::open(ctx)?).await?)
}
