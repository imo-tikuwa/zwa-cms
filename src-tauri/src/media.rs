//! Tauri commands for `zwa_app::media`, and the `zwa-media` protocol that
//! shows the current site's media in the webview.

use tauri::http::{Response, StatusCode, header};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, UriSchemeContext, UriSchemeResponder};
use zwa_app::media::{self, Media};

use crate::error::{Error, Result};

pub const SCHEME: &str = "zwa-media";

#[tauri::command]
pub async fn media_list(app: AppHandle) -> Result<Vec<Media>> {
    Ok(media::list(&crate::db::open(&app)?).await?)
}

/// Body: raw file bytes. Headers: `x-filename` (URI-encoded), `x-mime-type`
/// (Tauri's IPC sets `content-type` to `application/octet-stream` itself).
#[tauri::command]
pub async fn media_upload(app: AppHandle, request: Request<'_>) -> Result<Media> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(Error::Invalid("ファイルの内容がありません".into()));
    };
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    let filename = percent_encoding::percent_decode_str(header("x-filename"))
        .decode_utf8_lossy()
        .into_owned();
    let db = crate::db::open(&app)?;
    Ok(media::upload(crate::ctx(&app), &db, &filename, header("x-mime-type"), bytes.clone()).await?)
}

#[tauri::command]
pub async fn media_update(
    app: AppHandle,
    id: i64,
    alt_text: Option<String>,
    caption: Option<String>,
) -> Result<()> {
    Ok(media::update(&crate::db::open(&app)?, id, alt_text, caption).await?)
}

#[tauri::command]
pub async fn media_delete(app: AppHandle, id: i64) -> Result<()> {
    Ok(media::delete(crate::ctx(&app), &crate::db::open(&app)?, id).await?)
}

/// `zwa-media://localhost/<r2 key>` serves the current site's media to the
/// webview (thumbnails, images in the editor).
pub fn protocol(
    ctx: UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let path = request.uri().path().trim_start_matches('/').to_string();
    tauri::async_runtime::spawn(async move {
        let key = percent_encoding::percent_decode_str(&path)
            .decode_utf8_lossy()
            .into_owned();
        let result = async {
            let ctx = crate::ctx(&app);
            let (client, site) = zwa_app::sites::current_site(ctx)?;
            media::read_object(ctx, &client, &site, &key).await
        }
        .await;
        let response = match result {
            Ok(bytes) => Response::builder()
                .header(header::CONTENT_TYPE, zwa_core::mime_from_key(&key))
                .header(header::CACHE_CONTROL, "max-age=3600")
                .body(bytes),
            Err(e) => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Error::from(e).to_string().into_bytes()),
        };
        responder.respond(response.unwrap());
    });
}
