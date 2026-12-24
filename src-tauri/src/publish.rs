//! Publishing commands (`zwa_app::publish`).

use tauri::{AppHandle, Emitter};
use zwa_app::publish::{self, PublishResult, PublishStatus};
use zwa_core::publish_lock::Holder;

use crate::error::Result;

#[tauri::command]
pub async fn site_publish(app: AppHandle) -> Result<PublishResult> {
    let started = std::time::Instant::now();
    log::info!("publish: started");
    let result = async {
        let db = crate::db::open(&app)?;
        // `publish-progress` events for the screen shown while publishing.
        let progress = |p: publish::Progress| {
            let _ = app.emit("publish-progress", p);
        };
        Ok(publish::publish(crate::ctx(&app), &db, Holder::App, &progress, None).await?)
    }
    .await;
    match &result {
        Ok(r) => log::info!(
            "publish: done in {:.1}s, {} files ({} uploaded), {} warnings: {}",
            started.elapsed().as_secs_f32(),
            r.files,
            r.uploaded,
            r.warnings.len(),
            r.url
        ),
        Err(e) => log::error!("publish: failed after {:.1}s: {e}", started.elapsed().as_secs_f32()),
    }
    // The user may have closed the window to the tray while waiting.
    let body = match &result {
        Ok(r) if r.warnings.is_empty() => format!("公開しました: {}", r.url),
        Ok(r) => format!("公開しました（警告 {} 件）: {}", r.warnings.len(), r.url),
        Err(e) => format!("公開に失敗しました: {e}"),
    };
    crate::tray::notify_if_hidden(&app, "ZWA CMS の公開", &body);
    result
}

/// The live site's URL (`site.url`, else workers.dev), or none before the
/// first publish.
#[tauri::command]
pub async fn published_url(app: AppHandle) -> Result<Option<String>> {
    Ok(publish::published_url(&crate::db::open(&app)?).await?)
}

/// What the site does not show yet.
#[tauri::command]
pub async fn publish_status(app: AppHandle) -> Result<PublishStatus> {
    Ok(publish::status(crate::ctx(&app), &crate::db::open(&app)?).await?)
}
