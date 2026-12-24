//! Builds the current site and shows it in the local preview
//! (`zwa_app::preview`).

use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, State};
use tokio::sync::Mutex;
use zwa_site::{BuildOptions, SiteData};

use zwa_app::sitebuild::{BuildResult, build_data_to_dir, build_to_dir};

use crate::error::Result;

/// The preview server (`zwa_app::preview`) and the theme editor's data.
#[derive(Default)]
pub struct Preview {
    server: zwa_app::preview::Preview,
    /// Site data the theme editor rebuilds from on every edit (D1 database
    /// ID and the data), read once when the editor opens.
    theme_data: Mutex<Option<(String, Arc<SiteData>)>>,
}

#[derive(Serialize)]
pub struct PreviewResult {
    url: String,
    files: usize,
    warnings: Vec<String>,
}

#[tauri::command]
pub async fn preview_build(app: AppHandle, preview: State<'_, Preview>) -> Result<PreviewResult> {
    let db = crate::db::open(&app)?;
    let options = BuildOptions {
        include_drafts: true,
        live_reload: true,
        theme_files: zwa_app::theme::load_files(crate::ctx(&app), &db).await?,
        ..Default::default()
    };
    let result = build_to_dir(crate::ctx(&app), &db, "preview", &options).await?;
    serve(&preview, result).await
}

/// Points the preview server at a new build (starting it the first time).
async fn serve(preview: &Preview, result: BuildResult) -> Result<PreviewResult> {
    Ok(PreviewResult {
        url: preview.server.serve(result.dir).await?,
        files: result.files,
        warnings: result.warnings,
    })
}

/// Reads the site data again for the theme editor (when it opens, or after
/// the design settings change).
#[tauri::command]
pub async fn theme_preview_reload(app: AppHandle, preview: State<'_, Preview>) -> Result<()> {
    let db = crate::db::open(&app)?;
    let data = db.d1().load_site_data().await?;
    *preview.theme_data.lock().await = Some((db.site.d1_database_id.clone(), Arc::new(data)));
    Ok(())
}

/// Rebuilds the preview with the theme editor's files (the draft, not what
/// is saved on GitHub). Fast: the site data is kept from
/// `theme_preview_reload` and the search index is left out.
#[tauri::command]
pub async fn theme_preview_render(
    app: AppHandle,
    preview: State<'_, Preview>,
    files: Vec<zwa_app::theme::ThemeFileInput>,
    settings: std::collections::BTreeMap<String, String>,
) -> Result<PreviewResult> {
    let (client, site) = zwa_app::sites::current_site(crate::ctx(&app))?;
    let cached = preview.theme_data.lock().await.clone();
    let data = match cached {
        Some((id, data)) if id == site.d1_database_id => data,
        _ => {
            theme_preview_reload(app.clone(), preview.clone()).await?;
            preview.theme_data.lock().await.clone().unwrap().1
        }
    };
    let options = BuildOptions {
        include_drafts: true,
        live_reload: true,
        skip_search: true,
        theme_files: zwa_app::theme::decode_files(files)?,
        ..Default::default()
    };
    // Unsaved design settings (`theme.*`) are shown before they are saved.
    let data = if settings.is_empty() {
        data
    } else {
        let mut d = (*data).clone();
        d.settings.extend(settings);
        Arc::new(d)
    };
    let result = build_data_to_dir(crate::ctx(&app), &client, &site, &data, "theme-preview", &options).await?;
    serve(&preview, result).await
}

#[derive(Serialize, serde::Deserialize)]
pub struct Appearance {
    /// "system", "light" or "dark".
    mode: String,
    /// -1, 0 or 1.
    brightness: i8,
    /// What "system" resolves to in the app right now.
    scheme: String,
}

/// Remembers the app's appearance for preview pages to follow.
#[tauri::command]
pub fn preview_set_appearance(preview: State<'_, Preview>, appearance: Appearance) -> Result<()> {
    preview.server.set_appearance(serde_json::to_string(&appearance)?);
    Ok(())
}

/// URL of the running preview, if any (so the UI can rebuild after saves).
#[tauri::command]
pub async fn preview_url(preview: State<'_, Preview>) -> Result<Option<String>> {
    Ok(preview.server.url().await)
}
