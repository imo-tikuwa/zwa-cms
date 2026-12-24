//! Tauri commands for `zwa_app::forms`.

use tauri::AppHandle;
use zwa_app::forms::{self, EnableResult, Form, FormInput, FormsStatus, Inbox, SubmissionFilter, SubmissionPage};

use crate::error::{Error, Result};

#[tauri::command]
pub async fn forms_status(app: AppHandle) -> Result<FormsStatus> {
    Ok(zwa_app::forms::status(&crate::db::open(&app)?).await?)
}

/// Creates the Turnstile widget, which turns forms on, and makes the GitHub
/// Actions token again with Turnstile.
#[tauri::command]
pub async fn forms_enable(app: AppHandle) -> Result<EnableResult> {
    let db = crate::db::open(&app)?;
    if forms::status(&db).await?.enabled {
        return Ok(EnableResult::Enabled);
    }
    let result = forms::enable(&db).await?;
    if matches!(result, EnableResult::Enabled) {
        // The Actions token was made without Turnstile while forms were off,
        // and the workflow's publish would fail without it.
        crate::github::refresh_actions_token(&db).await.map_err(|e| {
            Error::Invalid(format!(
                "問い合わせフォームは有効になりましたが、GitHub Actions 用の Cloudflare トークンを作り直せませんでした。予約投稿の公開が失敗するので、「サイト情報」→「GitHub」の「トークンを作り直す」で連携し直してください: {e}"
            ))
        })?;
    }
    Ok(result)
}

#[tauri::command]
pub async fn forms_disable(app: AppHandle) -> Result<Option<String>> {
    Ok(zwa_app::forms::disable(&crate::db::open(&app)?).await?)
}

#[tauri::command]
pub async fn forms_list(app: AppHandle) -> Result<Vec<Form>> {
    Ok(zwa_app::forms::list(&crate::db::open(&app)?).await?)
}

#[tauri::command]
pub async fn form_save(app: AppHandle, input: FormInput) -> Result<i64> {
    Ok(zwa_app::forms::save(&crate::db::open(&app)?, input).await?)
}

#[tauri::command]
pub async fn form_delete(app: AppHandle, id: i64) -> Result<()> {
    Ok(zwa_app::forms::delete(&crate::db::open(&app)?, id).await?)
}

#[tauri::command]
pub async fn submission_set_read(app: AppHandle, id: i64, read: bool) -> Result<()> {
    Ok(zwa_app::forms::set_read(&crate::db::open(&app)?, id, read).await?)
}

#[tauri::command]
pub async fn submission_delete(app: AppHandle, id: i64) -> Result<()> {
    Ok(zwa_app::forms::delete_submission(&crate::db::open(&app)?, id).await?)
}

#[tauri::command]
pub async fn submissions_list(
    app: AppHandle,
    form_id: i64,
    filter: Option<SubmissionFilter>,
    limit: i64,
) -> Result<SubmissionPage> {
    Ok(forms::submissions(&crate::db::open(&app)?, form_id, filter, limit).await?)
}

/// Polled while the app runs. Notifies (when the window is hidden) about
/// submissions newer than `seen_id`, the `latest_id` of the previous poll.
#[tauri::command]
pub async fn submissions_poll(app: AppHandle, seen_id: Option<i64>) -> Result<Inbox> {
    let db = crate::db::open(&app)?;
    let inbox = forms::inbox(&db).await?;
    if let (Some(seen), Some(latest)) = (seen_id, inbox.latest_id)
        && latest > seen
    {
        crate::tray::notify_if_hidden(
            &app,
            &format!("{} の問い合わせ", db.site.title),
            &format!("新しい問い合わせがあります（未読 {} 件）", inbox.unread),
        );
    }
    Ok(inbox)
}
