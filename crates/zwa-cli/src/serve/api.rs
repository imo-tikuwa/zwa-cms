//! The HTTP API. JSON in and out; errors are
//! `{"error": "<message>", "code": "<code>"}` with the message as the app
//! shows it. The endpoints are listed in `docs/api.md`.
//!
//! `{site}` is the site ID (`zwa-<id>` resources).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use std::collections::{BTreeMap, HashMap};

use axum::extract::{DefaultBodyLimit, Path, Query, Request};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use zwa_app::db::Db;
use zwa_app::forms::FormInput;
use zwa_app::posts::{Post, PostInput};
use zwa_app::preview::Preview;
use zwa_app::redirects::RedirectInput;
use zwa_app::taxonomy::TermInput;
use zwa_core::publish_lock::Holder;

use super::plans::{PlanError, Plans};
use zwa_app::{Context, Error};

/// What keeps the server from stopping as idle: requests (other than
/// `/v1/health`) and their running time, and pages served by the preview.
#[derive(Default)]
pub struct Activity {
    last: std::sync::Mutex<Option<Instant>>,
    running: AtomicUsize,
}

impl Activity {
    pub fn touch(&self) {
        *self.last.lock().unwrap() = Some(Instant::now());
    }

    /// How long nothing has happened (zero while a request runs).
    fn idle(&self, started: Instant) -> Duration {
        if self.running.load(Ordering::SeqCst) > 0 {
            return Duration::ZERO;
        }
        self.last.lock().unwrap().unwrap_or(started).elapsed()
    }
}

/// Counts a request as running until dropped (also when it is cancelled).
struct Running<'a>(&'a Activity);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Ordering::SeqCst);
        self.0.touch();
    }
}

pub struct State {
    ctx: Context,
    token: String,
    started: Instant,
    activity: Arc<Activity>,
    preview: Preview,
    plans: Plans,
    /// One publish at a time from this server, so a plan is used once.
    publishing: tokio::sync::Mutex<()>,
    /// The last publish started for each site since the server started.
    jobs: std::sync::Mutex<HashMap<String, Job>>,
}

impl State {
    pub fn new(ctx: Context, token: String) -> Self {
        let activity = Arc::new(Activity::default());
        let a = activity.clone();
        Self {
            plans: Plans::new(&ctx.data_dir),
            ctx,
            token,
            started: Instant::now(),
            preview: Preview::with_activity(Arc::new(move || a.touch())),
            activity,
            publishing: tokio::sync::Mutex::new(()),
            jobs: Default::default(),
        }
    }

    /// Waits for a publish that is running (or queued) to finish, so that
    /// stopping the server does not cut it off halfway.
    pub async fn publishing_done(&self) {
        drop(self.publishing.lock().await);
    }

    pub fn is_publishing(&self) -> bool {
        self.publishing.try_lock().is_err()
    }

    fn update_job(&self, site: &str, f: impl FnOnce(&mut Job)) {
        if let Some(job) = self.jobs.lock().unwrap().get_mut(site) {
            f(job);
        }
    }

    /// Resolves once nothing has happened for `idle` (never with None).
    pub async fn idle_for(&self, idle: Option<Duration>) {
        let Some(idle) = idle else {
            return std::future::pending().await;
        };
        loop {
            let since = self.activity.idle(self.started);
            if since >= idle {
                return;
            }
            tokio::time::sleep((idle - since).min(Duration::from_secs(15))).await;
        }
    }

    /// Notes a change for the app (`zwa_app::external_change`). A failure
    /// only loses the notice, so it is logged and not returned.
    async fn record_change(&self, site: &str, action: &str) {
        let name = zwa_app::api_connection::imported(&self.ctx.config_dir)
            .map(|c| c.name)
            .unwrap_or_else(|| "外部ツール".into());
        let result = match self.db(site).await {
            Ok(db) => zwa_app::external_change::record(&db, &name, action).await.map_err(|e| e.to_string()),
            Err(e) => Err(e.message),
        };
        if let Err(e) = result {
            log::warn!("{site}: could not record the change for the app: {e}");
        }
    }

    /// The site's database, with pending migrations applied once per run.
    async fn db(&self, site: &str) -> Result<Db, ApiError> {
        let db = Db::for_site(&self.ctx, site)?;
        zwa_app::migrations::ensure(&self.ctx, &db).await?;
        Ok(db)
    }
}

type Shared = Arc<State>;

#[derive(Clone)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        let (status, code) = match &e {
            Error::Invalid(_) => (StatusCode::BAD_REQUEST, "invalid"),
            Error::Changed(_) => (StatusCode::CONFLICT, "plan_stale"),
            Error::NotSignedIn | Error::Locked | Error::Secrets(_) => (StatusCode::SERVICE_UNAVAILABLE, "credentials"),
            Error::Cloudflare(_) | Error::Http(_) => (StatusCode::BAD_GATEWAY, "upstream"),
            Error::Io(_) | Error::Json(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        };
        Self::new(status, code, e.to_string())
    }
}

impl From<PlanError> for ApiError {
    fn from(e: PlanError) -> Self {
        let status = match e {
            PlanError::NotFound => StatusCode::NOT_FOUND,
            PlanError::Expired => StatusCode::GONE,
            PlanError::Used => StatusCode::CONFLICT,
            PlanError::OtherSite => StatusCode::BAD_REQUEST,
        };
        Self::new(status, e.code(), e.message())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "error": self.message, "code": self.code })),
        )
            .into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

/// Compares without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn auth(axum::extract::State(state): axum::extract::State<Shared>, req: Request, next: Next) -> Response {
    let given = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if !given.is_some_and(|t| same(t.as_bytes(), state.token.as_bytes())) {
        return ApiError::new(StatusCode::UNAUTHORIZED, "unauthorized", "トークンが正しくありません").into_response();
    }
    // Polling health must not keep the server from stopping.
    if req.uri().path() == "/v1/health" {
        return next.run(req).await;
    }
    state.activity.running.fetch_add(1, Ordering::SeqCst);
    let _running = Running(&state.activity);
    let change = change_action(req.method(), req.uri().path());
    let res = next.run(req).await;
    if let Some((site, action)) = change.filter(|_| res.status().is_success()) {
        let state = state.clone();
        tokio::spawn(async move { state.record_change(&site, action).await });
    }
    res
}

/// For a request that changes a site: the site and what it did, as the
/// app shows it ("外部ツールがサイトを変更しました"). Preview and the
/// publish plan change nothing; a publish is recorded when it finishes.
fn change_action(method: &axum::http::Method, path: &str) -> Option<(String, &'static str)> {
    use axum::http::Method;
    let rest = path.strip_prefix("/v1/sites/")?;
    let mut parts = rest.split('/');
    let site = parts.next()?.to_string();
    let what = match parts.next()? {
        "posts" => "記事・固定ページ",
        "categories" => "カテゴリー",
        "tags" => "タグ",
        "authors" => "著者",
        "redirects" => "リダイレクト",
        "settings" => "サイト設定",
        "media" => "メディア",
        "theme" => "テーマ",
        "forms" => "フォーム",
        "submissions" => "問い合わせ",
        _ => return None,
    };
    // A theme draft stays on this PC; only committing it changes the site.
    if what == "テーマ" && parts.next() == Some("draft") {
        return (*method == Method::POST && parts.next() == Some("commit")).then_some((site, "テーマを保存"));
    }
    let action = match (*method == Method::POST, *method == Method::DELETE, what) {
        (true, _, "メディア") => "メディアをアップロード",
        (true, _, _) => match what {
            "記事・固定ページ" => "記事・固定ページを作成",
            "カテゴリー" => "カテゴリーを作成",
            "タグ" => "タグを作成",
            "著者" => "著者を作成",
            "リダイレクト" => "リダイレクトを作成",
            "フォーム" => "フォームを作成",
            _ => return None,
        },
        (_, true, _) => match what {
            "記事・固定ページ" => "記事・固定ページを削除",
            "カテゴリー" => "カテゴリーを削除",
            "タグ" => "タグを削除",
            "著者" => "著者を削除",
            "リダイレクト" => "リダイレクトを削除",
            "メディア" => "メディアを削除",
            "フォーム" => "フォームを削除",
            "問い合わせ" => "問い合わせを削除",
            _ => return None,
        },
        _ if *method == Method::PUT || *method == Method::PATCH => match what {
            "記事・固定ページ" => "記事・固定ページを更新",
            "カテゴリー" => "カテゴリーを更新",
            "タグ" => "タグを更新",
            "著者" => "著者を更新",
            "リダイレクト" => "リダイレクトを更新",
            "サイト設定" => "サイト設定を更新",
            "メディア" => "メディアを更新",
            "テーマ" => "テーマを保存",
            "フォーム" => "フォームを更新",
            "問い合わせ" => "問い合わせを更新",
            _ => return None,
        },
        _ => return None,
    };
    Some((site, action))
}

pub fn router(state: Shared) -> Router {
    let site = Router::new()
        .route("/posts", get(post_list).post(post_create))
        .route("/posts/{id}", get(post_get).put(post_update).delete(post_delete))
        .route("/categories", get(categories).post(category_create))
        .route("/categories/{id}", put(category_update).delete(category_delete))
        .route("/tags", get(tags).post(tag_create))
        .route("/tags/{id}", put(tag_update).delete(tag_delete))
        .route("/authors", get(authors).post(author_create))
        .route("/authors/{id}", put(author_update).delete(author_delete))
        .route("/redirects", get(redirects).post(redirect_create))
        .route("/redirects/{id}", put(redirect_update).delete(redirect_delete))
        .route("/settings", get(settings).put(settings_update))
        .route(
            "/media",
            get(media).post(media_upload).layer(DefaultBodyLimit::max(zwa_app::media::MAX_BYTES + 1024)),
        )
        .route("/media/{id}", patch(media_update).delete(media_delete))
        // Room for a few files at the per-file limit, so an oversized file gets
        // the theme's own message instead of a bare 413.
        .route(
            "/theme",
            get(theme).put(theme_save).layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/theme/draft",
            get(theme_draft)
                .put(theme_draft_put)
                .delete(theme_draft_delete)
                .layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/theme/draft/commit", post(theme_draft_commit))
        .route("/forms", get(forms).post(form_create))
        .route("/forms/{id}", put(form_update).delete(form_delete))
        .route("/forms/{id}/submissions", get(submissions))
        .route("/submissions/{id}", patch(submission_update).delete(submission_delete))
        .route("/preview", post(preview))
        .route("/publish/status", get(publish_status))
        .route("/publish/plan", post(publish_plan))
        .route("/publish", post(publish));
    Router::new()
        .route("/v1/health", get(health))
        .route("/v1/sites", get(sites))
        .route("/v1/theme/defaults", get(theme_defaults))
        .nest("/v1/sites/{site}", site)
        .fallback(|| async {
            ApiError::new(StatusCode::NOT_FOUND, "not_found", "そのような API はありません")
        })
        .layer(middleware::from_fn_with_state(state.clone(), auth))
        .with_state(state)
}

type St = axum::extract::State<Shared>;

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "version": env!("CARGO_PKG_VERSION") }))
}

#[derive(Serialize)]
struct SiteInfo {
    id: String,
    title: String,
    /// When this connection's GitHub token for the site expires (GitHub's
    /// format, e.g. `2027-12-23 10:00:00 +0900`); null if unknown or never.
    github_token_expires_at: Option<String>,
}

async fn sites(axum::extract::State(state): St) -> ApiResult<Vec<SiteInfo>> {
    let registry = zwa_app::registry::load(&state.ctx)?;
    Ok(Json(
        registry
            .sites
            .into_iter()
            .map(|s| SiteInfo {
                github_token_expires_at: zwa_app::api_connection::github_expires(&state.ctx.config_dir, &s.id),
                id: s.id,
                title: s.title,
            })
            .collect(),
    ))
}

// Posts and pages.

#[derive(Deserialize)]
struct PostsQuery {
    #[serde(rename = "type", default = "post_type")]
    kind: String,
}

fn post_type() -> String {
    "post".into()
}

async fn post_list(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Query(q): Query<PostsQuery>,
) -> ApiResult<Vec<zwa_app::posts::PostSummary>> {
    if !matches!(q.kind.as_str(), "post" | "page") {
        return Err(Error::Invalid("type は post か page にしてください".into()).into());
    }
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::posts::list(&db, q.kind).await?))
}

async fn post_get(axum::extract::State(state): St, Path((site, id)): Path<(String, i64)>) -> ApiResult<Post> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::posts::get(&db, id).await?))
}

/// `forward=false` keeps the old URL from forwarding to the new one when a
/// published post's URL changes (on by default, as in the editor).
#[derive(Deserialize)]
struct SaveQuery {
    #[serde(default = "yes")]
    forward: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize)]
struct Saved {
    post: Post,
    redirects: zwa_app::moved::Changes,
}

async fn post_create(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Query(q): Query<SaveQuery>,
    Json(mut input): Json<PostInput>,
) -> ApiResult<Saved> {
    input.id = None;
    let db = state.db(&site).await?;
    let (post, redirects) = zwa_app::moved::save(&db, input, q.forward).await?;
    Ok(Json(Saved { post, redirects }))
}

/// `updated_at` must be the value read: a post changed since (e.g. in the
/// app) is not overwritten.
async fn post_update(
    axum::extract::State(state): St,
    Path((site, id)): Path<(String, i64)>,
    Query(q): Query<SaveQuery>,
    Json(mut input): Json<PostInput>,
) -> ApiResult<Saved> {
    input.id = Some(id);
    let db = state.db(&site).await?;
    let (post, redirects) = zwa_app::moved::save(&db, input, q.forward).await?;
    Ok(Json(Saved { post, redirects }))
}

#[derive(Deserialize)]
struct DeleteQuery {
    updated_at: Option<String>,
}

/// Needs `?updated_at=` as read, like an update: a post changed since, or a
/// mistaken ID, is not deleted.
async fn post_delete(
    axum::extract::State(state): St,
    Path((site, id)): Path<(String, i64)>,
    Query(q): Query<DeleteQuery>,
) -> ApiResult<()> {
    let Some(updated_at) = q.updated_at.filter(|u| !u.is_empty()) else {
        return Err(Error::Invalid("削除する記事の updated_at を ?updated_at= で指定してください".into()).into());
    };
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::posts::delete_checked(&db, id, &updated_at).await?))
}

// Categories, tags, authors.

#[derive(Serialize)]
struct Id {
    id: i64,
}

macro_rules! terms {
    ($list:ident, $create:ident, $update:ident, $delete:ident, $ty:ty, $l:path, $s:path, $d:path) => {
        async fn $list(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<Vec<$ty>> {
            let db = state.db(&site).await?;
            Ok(Json($l(&db).await?))
        }
        async fn $create(
            axum::extract::State(state): St,
            Path(site): Path<String>,
            Json(mut input): Json<TermInput>,
        ) -> ApiResult<Id> {
            input.id = None;
            let db = state.db(&site).await?;
            Ok(Json(Id { id: $s(&db, input).await? }))
        }
        async fn $update(
            axum::extract::State(state): St,
            Path((site, id)): Path<(String, i64)>,
            Json(mut input): Json<TermInput>,
        ) -> ApiResult<Id> {
            input.id = Some(id);
            let db = state.db(&site).await?;
            Ok(Json(Id { id: $s(&db, input).await? }))
        }
        async fn $delete(axum::extract::State(state): St, Path((site, id)): Path<(String, i64)>) -> ApiResult<()> {
            let db = state.db(&site).await?;
            Ok(Json($d(&db, id).await?))
        }
    };
}

use zwa_app::taxonomy as tx;
terms!(categories, category_create, category_update, category_delete, tx::Category, tx::categories, tx::category_save, tx::category_delete);
terms!(tags, tag_create, tag_update, tag_delete, tx::Tag, tx::tags, tx::tag_save, tx::tag_delete);
terms!(authors, author_create, author_update, author_delete, tx::Tag, tx::authors, tx::author_save, tx::author_delete);

// Redirects.

async fn redirects(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<Vec<zwa_app::redirects::Redirect>> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::redirects::list(&db).await?))
}

async fn redirect_create(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Json(mut input): Json<RedirectInput>,
) -> ApiResult<()> {
    input.id = None;
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::redirects::save(&db, input).await?))
}

async fn redirect_update(
    axum::extract::State(state): St,
    Path((site, id)): Path<(String, i64)>,
    Json(mut input): Json<RedirectInput>,
) -> ApiResult<()> {
    input.id = Some(id);
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::redirects::save(&db, input).await?))
}

async fn redirect_delete(axum::extract::State(state): St, Path((site, id)): Path<(String, i64)>) -> ApiResult<()> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::redirects::delete(&db, id).await?))
}

// Site settings (the ones the settings and theme screens edit).

async fn settings(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<BTreeMap<String, String>> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::site_settings::get(&db).await?))
}

/// Changes only the keys given.
async fn settings_update(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Json(values): Json<BTreeMap<String, String>>,
) -> ApiResult<()> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::site_settings::save(&state.ctx, &db, values).await?))
}

// Media.

async fn media(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<Vec<zwa_app::media::Media>> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::media::list(&db).await?))
}

/// The body is the file. `X-Filename` (percent-encoded) names it;
/// `Content-Type` is its type (else guessed from the name).
async fn media_upload(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult<zwa_app::media::Media> {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let filename = percent_decode_str(header("x-filename")).decode_utf8_lossy().into_owned();
    if filename.trim().is_empty() {
        return Err(Error::Invalid("X-Filename でファイル名を指定してください".into()).into());
    }
    let db = state.db(&site).await?;
    Ok(Json(
        zwa_app::media::upload(&state.ctx, &db, &filename, header("content-type"), body.to_vec()).await?,
    ))
}

#[derive(Deserialize)]
struct MediaInput {
    alt_text: Option<String>,
    caption: Option<String>,
}

async fn media_update(
    axum::extract::State(state): St,
    Path((site, id)): Path<(String, i64)>,
    Json(input): Json<MediaInput>,
) -> ApiResult<()> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::media::update(&db, id, input.alt_text, input.caption).await?))
}

async fn media_delete(axum::extract::State(state): St, Path((site, id)): Path<(String, i64)>) -> ApiResult<()> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::media::delete(&state.ctx, &db, id).await?))
}

// Theme (`theme/` of the site's GitHub repository).

async fn theme_defaults() -> Json<Vec<zwa_app::theme::ThemeFileData>> {
    Json(zwa_app::theme::defaults())
}

async fn theme(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<zwa_app::theme::ThemeData> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::theme::load(&state.ctx, &db).await?))
}

#[derive(Deserialize)]
struct ThemeSave {
    /// `head` from GET .../theme.
    base: String,
    changes: Vec<zwa_app::theme::Change>,
    message: String,
}

#[derive(Serialize)]
struct Commit {
    commit: String,
}

async fn theme_save(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Json(input): Json<ThemeSave>,
) -> ApiResult<Commit> {
    let db = state.db(&site).await?;
    let commit = zwa_app::theme::save(&state.ctx, &db, &input.base, &input.changes, &input.message).await?;
    Ok(Json(Commit { commit }))
}

/// The theme draft kept on this PC (null when there is none).
async fn theme_draft(
    axum::extract::State(state): St,
    Path(site): Path<String>,
) -> ApiResult<Option<zwa_app::theme_draft::Draft>> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::theme_draft::get(&state.ctx, &db)?))
}

#[derive(Deserialize)]
struct ThemeDraftPut {
    changes: Vec<zwa_app::theme::Change>,
}

async fn theme_draft_put(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Json(input): Json<ThemeDraftPut>,
) -> ApiResult<zwa_app::theme_draft::Draft> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::theme_draft::put(&state.ctx, &db, &input.changes).await?))
}

#[derive(Serialize)]
struct Discarded {
    discarded: bool,
}

async fn theme_draft_delete(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<Discarded> {
    let db = state.db(&site).await?;
    Ok(Json(Discarded { discarded: zwa_app::theme_draft::discard(&state.ctx, &db)? }))
}

#[derive(Deserialize)]
struct ThemeDraftCommit {
    message: String,
}

async fn theme_draft_commit(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Json(input): Json<ThemeDraftCommit>,
) -> ApiResult<Commit> {
    let db = state.db(&site).await?;
    let commit = zwa_app::theme_draft::commit(&state.ctx, &db, &input.message).await?;
    Ok(Json(Commit { commit }))
}

// Forms and submissions.

async fn forms(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<Vec<zwa_app::forms::Form>> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::forms::list(&db).await?))
}

async fn form_create(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Json(mut input): Json<FormInput>,
) -> ApiResult<Id> {
    input.id = None;
    let db = state.db(&site).await?;
    Ok(Json(Id { id: zwa_app::forms::save(&db, input).await? }))
}

async fn form_update(
    axum::extract::State(state): St,
    Path((site, id)): Path<(String, i64)>,
    Json(mut input): Json<FormInput>,
) -> ApiResult<Id> {
    input.id = Some(id);
    let db = state.db(&site).await?;
    Ok(Json(Id { id: zwa_app::forms::save(&db, input).await? }))
}

async fn form_delete(axum::extract::State(state): St, Path((site, id)): Path<(String, i64)>) -> ApiResult<()> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::forms::delete(&db, id).await?))
}

#[derive(Deserialize)]
struct SubmissionsQuery {
    #[serde(default)]
    unread: bool,
    from: Option<String>,
    to: Option<String>,
    keyword: Option<String>,
    #[serde(default = "fifty")]
    limit: i64,
}

fn fifty() -> i64 {
    50
}

async fn submissions(
    axum::extract::State(state): St,
    Path((site, id)): Path<(String, i64)>,
    Query(q): Query<SubmissionsQuery>,
) -> ApiResult<zwa_app::forms::SubmissionPage> {
    let filter = zwa_app::forms::SubmissionFilter {
        unread: q.unread,
        from: q.from,
        to: q.to,
        keyword: q.keyword,
        choices: Vec::new(),
    };
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::forms::submissions(&db, id, Some(filter), q.limit).await?))
}

#[derive(Deserialize)]
struct SubmissionInput {
    read: bool,
}

async fn submission_update(
    axum::extract::State(state): St,
    Path((site, id)): Path<(String, i64)>,
    Json(input): Json<SubmissionInput>,
) -> ApiResult<()> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::forms::set_read(&db, id, input.read).await?))
}

async fn submission_delete(axum::extract::State(state): St, Path((site, id)): Path<(String, i64)>) -> ApiResult<()> {
    let db = state.db(&site).await?;
    Ok(Json(zwa_app::forms::delete_submission(&db, id).await?))
}

// Preview and publishing.

#[derive(Serialize)]
struct PreviewResult {
    url: String,
    files: usize,
    warnings: Vec<String>,
}

/// Builds the site with drafts and serves it on 127.0.0.1 (another random
/// port; it reloads open pages on the next build).
async fn preview(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<PreviewResult> {
    let db = state.db(&site).await?;
    let options = zwa_site::BuildOptions {
        include_drafts: true,
        live_reload: true,
        theme_files: zwa_app::theme_draft::preview_files(&state.ctx, &db).await?,
        ..Default::default()
    };
    let build = zwa_app::sitebuild::build_to_dir(&state.ctx, &db, "preview", &options).await?;
    Ok(Json(PreviewResult {
        url: state.preview.serve(build.dir).await?,
        files: build.files,
        warnings: build.warnings,
    }))
}

/// A publish started through this server. Kept in memory only: after a
/// restart, `published_at` in the status tells whether it went through.
#[derive(Clone, Serialize)]
struct Job {
    plan_id: String,
    /// "running", "done" or "failed".
    state: &'static str,
    /// Unix time, seconds.
    started_at: u64,
    finished_at: Option<u64>,
    /// While running: the current stage (None while waiting for another
    /// site's publish to finish).
    progress: Option<zwa_app::publish::Progress>,
    /// When done.
    result: Option<zwa_app::publish::PublishResult>,
    /// When failed: as the error response would have been.
    error: Option<JobError>,
}

#[derive(Clone, Serialize)]
struct JobError {
    error: String,
    code: &'static str,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Serialize)]
struct StatusResult {
    #[serde(flatten)]
    status: zwa_app::publish::PublishStatus,
    /// The last publish started through this server, if any.
    job: Option<Job>,
    /// The site's publish lock, while anyone holds it (this server, the
    /// app, GitHub Actions). After a crash it stays until `expires_at`.
    lock: Option<zwa_core::publish_lock::Held>,
}

async fn publish_status(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<StatusResult> {
    let db = state.db(&site).await?;
    let status = zwa_app::publish::status(&state.ctx, &db).await?;
    let job = state.jobs.lock().unwrap().get(&site).cloned();
    let lock = zwa_core::publish_lock::current(&db.d1()).await.map_err(Error::from)?;
    Ok(Json(StatusResult { status, job, lock }))
}

#[derive(Serialize)]
struct PlanResult {
    plan_id: String,
    /// Unix time, seconds. Until then the plan survives restarts of the server.
    expires_at: u64,
    files: usize,
    warnings: Vec<String>,
    status: zwa_app::publish::PublishStatus,
    /// The pages and files that would change, or null (nothing to compare
    /// with: see `zwa_app::publish::Plan::changes`).
    changes: Option<zwa_app::publish::Changes>,
}

/// A dry run: builds what publishing would send and records it. Nothing on
/// the site changes.
async fn publish_plan(axum::extract::State(state): St, Path(site): Path<String>) -> ApiResult<PlanResult> {
    let db = state.db(&site).await?;
    let mut plan = zwa_app::publish::plan(&state.ctx, &db).await?;
    let drafted = zwa_app::theme_draft::count(&state.ctx, &db)?;
    if drafted > 0 {
        plan.warnings.push(format!(
            "GitHub に保存していないテーマの下書きが {drafted} ファイルあります。下書きは公開に含まれません。含めるには、先に下書きを保存してください"
        ));
    }
    let (plan_id, expires_at) = state
        .plans
        .create(&site, &plan.fingerprint)
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e))?;
    Ok(Json(PlanResult {
        plan_id,
        expires_at,
        files: plan.files,
        warnings: plan.warnings,
        status: plan.status,
        changes: plan.changes,
    }))
}

#[derive(Deserialize)]
struct PublishInput {
    plan_id: String,
}

/// Publishes what `publish/plan` showed. Refused (`plan_stale`) when the
/// build differs from it, e.g. a post was edited since.
///
/// The publish runs on its own task: if the client goes away it still
/// finishes, and `publish/status` shows how it went (`job`).
async fn publish(
    axum::extract::State(state): St,
    Path(site): Path<String>,
    Json(input): Json<PublishInput>,
) -> ApiResult<zwa_app::publish::PublishResult> {
    {
        let mut jobs = state.jobs.lock().unwrap();
        if jobs.get(&site).is_some_and(|j| j.state == "running") {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "publish_running",
                "このサイトは公開中です。publish/status で終わるのを待ってください",
            ));
        }
        state.plans.check(&input.plan_id, &site)?;
        jobs.insert(
            site.clone(),
            Job {
                plan_id: input.plan_id.clone(),
                state: "running",
                started_at: unix_now(),
                finished_at: None,
                progress: None,
                result: None,
                error: None,
            },
        );
    }
    let task = tokio::spawn({
        let state = state.clone();
        let site = site.clone();
        async move {
            let result = run_publish(&state, &site, &input.plan_id).await;
            state.update_job(&site, |job| {
                job.finished_at = Some(unix_now());
                job.progress = None;
                match &result {
                    Ok(r) => {
                        job.state = "done";
                        job.result = Some(r.clone());
                    }
                    Err(e) => {
                        job.state = "failed";
                        job.error = Some(JobError {
                            error: e.message.clone(),
                            code: e.code,
                        });
                    }
                }
            });
            result
        }
    });
    match task.await {
        Ok(result) => result.map(Json),
        Err(e) => Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())),
    }
}

async fn run_publish(
    state: &State,
    site: &str,
    plan_id: &str,
) -> Result<zwa_app::publish::PublishResult, ApiError> {
    let _one = state.publishing.lock().await;
    // Keeps the server from stopping as idle when the client has gone.
    state.activity.running.fetch_add(1, Ordering::SeqCst);
    let _running = Running(&state.activity);
    // Checked again: the plan may have been used while this waited.
    let fingerprint = state.plans.check(plan_id, site)?;
    let db = state.db(site).await?;
    log::info!("publish {site}: plan {plan_id}");
    let progress = |p: zwa_app::publish::Progress| state.update_job(site, |job| job.progress = Some(p));
    let result = zwa_app::publish::publish(&state.ctx, &db, Holder::Cli, &progress, Some(&fingerprint)).await;
    match &result {
        Ok(_) => {
            log::info!("publish {site}: done");
            state.record_change(site, "サイトを公開").await;
            if let Err(e) = state.plans.mark_used(plan_id) {
                log::warn!("publish {site}: could not mark the plan used: {e}");
            }
        }
        Err(e) => log::warn!("publish {site}: {e}"),
    }
    Ok(result?)
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use tower::ServiceExt;

    use super::*;

    struct NoSecrets;
    impl zwa_app::Secrets for NoSecrets {
        fn cloudflare(&self) -> zwa_app::Result<Option<zwa_app::Credential>> {
            Ok(None)
        }
        fn github_token(&self, _: &str) -> zwa_app::Result<Option<String>> {
            Ok(None)
        }
    }

    fn app() -> Router {
        let dir = std::env::temp_dir().join(format!("zwa-api-{}", std::process::id()));
        let ctx = Context::new(dir.clone(), dir.clone(), dir, Box::new(NoSecrets));
        router(Arc::new(State::new(ctx, "secret".into())))
    }

    async fn get(path: &str, token: Option<&str>) -> (StatusCode, serde_json::Value) {
        let mut req = Request::builder().uri(path);
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let res = app().oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    #[tokio::test]
    async fn needs_the_token() {
        assert_eq!(get("/v1/health", None).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(get("/v1/health", Some("wrong")).await.0, StatusCode::UNAUTHORIZED);
        // Unknown paths are hidden behind the token too.
        assert_eq!(get("/nothing", None).await.0, StatusCode::UNAUTHORIZED);
        let (status, body) = get("/v1/health", Some("secret")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn errors_are_json() {
        let (status, body) = get("/nothing", Some("secret")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body["error"].is_string());
        assert_eq!(body["code"], "not_found");
        let (status, body) = get("/v1/sites/none/posts", Some("secret")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"], "サイト none は登録されていません");
        assert_eq!(body["code"], "invalid");
        // Nested routes see both path parameters.
        let (status, body) = get("/v1/sites/none/posts/3", Some("secret")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid");
        assert_eq!(get("/v1/sites", Some("secret")).await.1, serde_json::json!([]));
        assert!(get("/v1/theme/defaults", Some("secret")).await.1.as_array().is_some_and(|a| !a.is_empty()));
    }

    #[tokio::test]
    async fn unknown_plans_are_refused_before_anything_runs() {
        let req = Request::builder()
            .method("POST")
            .uri("/v1/sites/none/publish")
            .header(header::AUTHORIZATION, "Bearer secret")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"plan_id":"nope"}"#))
            .unwrap();
        let res = app().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["code"], "plan_not_found");
    }

    fn publish_req(plan_id: &str) -> Request {
        Request::builder()
            .method("POST")
            .uri("/v1/sites/none/publish")
            .header(header::AUTHORIZATION, "Bearer secret")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(r#"{{"plan_id":"{plan_id}"}}"#)))
            .unwrap()
    }

    #[tokio::test]
    async fn publishing_goes_on_without_the_client() {
        let dir = std::env::temp_dir().join(format!("zwa-api-job-{}", std::process::id()));
        let ctx = Context::new(dir.clone(), dir.clone(), dir.clone(), Box::new(NoSecrets));
        let state = Arc::new(State::new(ctx, "secret".into()));
        let (plan, _) = state.plans.create("none", "fp").unwrap();

        // The client goes away right after sending.
        let call = router(state.clone()).oneshot(publish_req(&plan));
        tokio::select! {
            biased;
            _ = call => {}
            _ = std::future::ready(()) => {}
        }
        let job = loop {
            let job = state.jobs.lock().unwrap().get("none").cloned().expect("job recorded");
            if job.state != "running" {
                break job;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        // The site is not registered here, so it fails, and says why.
        assert_eq!(job.state, "failed");
        assert_eq!(job.plan_id, plan);
        assert_eq!(job.error.unwrap().code, "invalid");
        assert!(job.finished_at.is_some());

        // While one runs, another for the same site is refused.
        state.update_job("none", |j| j.state = "running");
        let res = router(state.clone()).oneshot(publish_req(&plan)).await.unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["code"], "publish_running");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn running_requests_are_not_idle() {
        let activity = Activity::default();
        let started = Instant::now() - Duration::from_secs(600);
        assert!(activity.idle(started) >= Duration::from_secs(600));
        activity.running.fetch_add(1, Ordering::SeqCst);
        assert_eq!(activity.idle(started), Duration::ZERO);
        drop(Running(&activity));
        assert!(activity.idle(started) < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn health_does_not_count_as_use() {
        let dir = std::env::temp_dir().join(format!("zwa-api-idle-{}", std::process::id()));
        let ctx = Context::new(dir.clone(), dir.clone(), dir, Box::new(NoSecrets));
        let state = Arc::new(State::new(ctx, "secret".into()));
        let req = || {
            Request::builder()
                .header(header::AUTHORIZATION, "Bearer secret")
        };
        router(state.clone())
            .oneshot(req().uri("/v1/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(state.activity.last.lock().unwrap().is_none());
        router(state.clone())
            .oneshot(req().uri("/v1/sites").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(state.activity.last.lock().unwrap().is_some());
    }

    #[test]
    fn names_changes() {
        use axum::http::Method;
        let a = |m: Method, p: &str| change_action(&m, p).map(|(s, a)| format!("{s} {a}"));
        assert_eq!(a(Method::POST, "/v1/sites/blog/posts").as_deref(), Some("blog 記事・固定ページを作成"));
        assert_eq!(a(Method::PUT, "/v1/sites/blog/posts/3").as_deref(), Some("blog 記事・固定ページを更新"));
        assert_eq!(a(Method::DELETE, "/v1/sites/blog/media/2").as_deref(), Some("blog メディアを削除"));
        assert_eq!(a(Method::POST, "/v1/sites/blog/media").as_deref(), Some("blog メディアをアップロード"));
        assert_eq!(a(Method::PATCH, "/v1/sites/blog/submissions/1").as_deref(), Some("blog 問い合わせを更新"));
        // Reading, previewing and planning change nothing.
        assert_eq!(a(Method::GET, "/v1/sites/blog/posts"), None);
        assert_eq!(a(Method::POST, "/v1/sites/blog/preview"), None);
        assert_eq!(a(Method::POST, "/v1/sites/blog/publish/plan"), None);
        assert_eq!(a(Method::POST, "/v1/sites/blog/publish"), None);
        assert_eq!(a(Method::GET, "/v1/sites"), None);
        // A theme draft stays on this PC until it is committed.
        assert_eq!(a(Method::PUT, "/v1/sites/blog/theme").as_deref(), Some("blog テーマを保存"));
        assert_eq!(a(Method::PUT, "/v1/sites/blog/theme/draft"), None);
        assert_eq!(a(Method::DELETE, "/v1/sites/blog/theme/draft"), None);
        assert_eq!(a(Method::POST, "/v1/sites/blog/theme/draft/commit").as_deref(), Some("blog テーマを保存"));
    }

    #[test]
    fn compares_tokens() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
    }
}
