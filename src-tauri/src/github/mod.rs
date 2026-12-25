//! GitHub link: a repository per site with a workflow that publishes the
//! site, and a scheduler Worker that starts the workflow when a scheduled
//! post becomes due (`schedule.js`).
//!
//! The user makes the repository on GitHub from the template repository
//! (`TEMPLATE_REPO` in `src/lib/github.ts`), and one fine-grained token for only that
//! repository with Actions and Secrets write. The app sets the Actions
//! secrets with it, then keeps it only in the scheduler Worker: a leak can
//! run the workflow and overwrite (not read) the secrets, but not change
//! the workflow.
//!
//! The Actions workflow gets an account API token made here for it, so the
//! user's own Cloudflare token never leaves this PC.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::multipart::{Form, Part};
use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::AppHandle;

use crate::db::Db;
use crate::error::{Error, Result};
use zwa_app::github::client::{self, GitHub, api_error, str_field};
use zwa_app::github::{keys, set_setting, setting};

pub mod token;

const WORKFLOW: &str = "zwa-publish.yml";
const SCHEDULE_JS: &str = include_str!("schedule.js");
const CRON: &str = "*/5 * * * *";
const COMPATIBILITY_DATE: &str = "2025-09-01";

#[derive(Serialize)]
pub struct GitHubStatus {
    /// `owner/name` when linked.
    repo: Option<String>,
    /// Name of the scheduler Worker when scheduled posts are on.
    schedule: Option<String>,
    /// This PC has a token for the repository (to save the theme).
    has_token: bool,
    /// The site has been published (the scheduler needs that first).
    published: bool,
    /// Forms are on: the Actions token also needs Turnstile.
    forms: bool,
    dispatched_at: Option<String>,
    dispatch_error: Option<String>,
    /// Before linking: the user's Cloudflare token can make tokens (the
    /// link makes one for Actions). None once linked.
    can_make_tokens: Option<bool>,
}

async fn link_status(db: &Db) -> Result<GitHubStatus> {
    let repo = setting(db, keys::REPO).await?;
    let can_make_tokens = if repo.is_none() {
        Some(can_make_tokens(db).await)
    } else {
        None
    };
    Ok(GitHubStatus {
        has_token: repo.is_some() && token::load(&db.site.d1_database_id)?.is_some(),
        repo,
        can_make_tokens,
        schedule: setting(db, keys::SCHEDULE).await?,
        published: setting(db, zwa_core::d1::PUBLISHED_AT).await?.is_some(),
        forms: setting(db, zwa_core::turnstile::SITEKEY).await?.is_some(),
        dispatched_at: setting(db, keys::DISPATCHED_AT).await?,
        dispatch_error: setting(db, keys::DISPATCH_ERROR).await?,
    })
}

/// Listing the account's tokens needs the Account API Tokens permission.
async fn can_make_tokens(db: &Db) -> bool {
    db.client
        .get_json::<Value>(&format!("/accounts/{}/tokens?per_page=1", db.site.account_id))
        .await
        .is_ok()
}

#[tauri::command]
pub async fn github_status(app: AppHandle) -> Result<GitHubStatus> {
    link_status(&crate::db::open(&app)?).await
}

/// Which zwa release the repository's workflow uses, and the newest one.
#[tauri::command]
pub async fn github_zwa_version(app: AppHandle) -> Result<zwa_app::github::zwa_version::ZwaVersion> {
    Ok(zwa_app::github::zwa_version::get(crate::ctx(&app), &crate::db::open(&app)?).await?)
}

/// Makes the workflow use `version` (writes `zwa-version`, one commit).
#[tauri::command]
pub async fn github_set_zwa_version(app: AppHandle, version: String) -> Result<()> {
    Ok(zwa_app::github::zwa_version::set(crate::ctx(&app), &crate::db::open(&app)?, &version).await?)
}

#[derive(Serialize)]
pub struct TokenCheck {
    /// The GitHub user the token belongs to.
    login: String,
    /// A fine-grained token (`github_pat_`), not a classic one.
    fine_grained: bool,
    /// When the token expires (GitHub's header), if it does.
    expires_at: Option<String>,
}

/// What can be checked before using a token. GitHub has no API that lists
/// a fine-grained token's permissions, so those show up only when used.
#[tauri::command]
pub async fn github_check_token(token: String) -> Result<TokenCheck> {
    let gh = GitHub::new(&token);
    let res = gh
        .http
        .get(format!("{}/user", client::API))
        .bearer_auth(&gh.token)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", "zwa-cms")
        .send()
        .await?;
    let status = res.status();
    let expires_at = res
        .headers()
        .get("github-authentication-token-expiration")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "トークンを確認できません。コピーし損ねていないか確認してください（{}）",
            api_error(status, &body)
        )));
    }
    Ok(TokenCheck {
        login: str_field(&body, "login")?,
        fine_grained: gh.token.starts_with("github_pat_"),
        expires_at,
    })
}

/// Makes an account API token for the Actions workflow (the permissions
/// `zwa publish` needs) and returns its value. A token made by an earlier
/// link is deleted first.
async fn create_actions_token(db: &Db, repo: &str) -> Result<String> {
    let account = &db.site.account_id;
    let forms = setting(db, zwa_core::turnstile::SITEKEY).await?.is_some();
    // Checked first, so a missing permission leaves the old token working.
    let token = zwa_app::cf_tokens::create(&db.client, account, &format!("ZWA CMS GitHub Actions ({repo})"), forms).await?;
    if let Some(old) = setting(db, keys::CF_TOKEN_ID).await? {
        // Best effort: it may have been deleted on the dashboard.
        if let Err(e) = zwa_app::cf_tokens::delete(&db.client, account, &old).await {
            log::warn!("github: could not delete the previous Actions token: {e}");
        }
    }
    set_setting(db, keys::CF_TOKEN_ID, &token.id).await?;
    Ok(token.value)
}

/// Makes the Actions token again with this PC's GitHub token, for when the
/// permissions it needs have changed (forms turned on after linking need
/// Turnstile). Does nothing for a site not linked yet.
pub async fn refresh_actions_token(db: &Db) -> Result<()> {
    let Some(repo) = setting(db, keys::REPO).await? else {
        return Ok(());
    };
    let gh = GitHub::new(&token::require(&db.site.d1_database_id)?);
    let (status, key) = gh
        .send(Method::GET, &format!("/repos/{repo}/actions/secrets/public-key"), None)
        .await?;
    if !status.is_success() {
        return Err(api_error(status, &key).into());
    }
    let cf_token = create_actions_token(db, &repo).await?;
    put_secret(&gh, &repo, &key, "CLOUDFLARE_API_TOKEN", &cf_token).await?;
    log::info!("github: Actions token made again for {repo}");
    Ok(())
}

/// DELETE that also accepts a reply without a result.
async fn cf_delete(db: &Db, path: &str) -> Result<()> {
    match db.client.delete_json::<Value>(path).await {
        Ok(_) => Ok(()),
        Err(zwa_core::Error::Cloudflare(m)) if m == "result がありません" => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Encrypts with the repository's public key (libsodium sealed box) and
/// saves an Actions secret.
async fn put_secret(gh: &GitHub, repo: &str, key: &Value, name: &str, value: &str) -> Result<()> {
    let key_bytes: [u8; 32] = STANDARD
        .decode(str_field(key, "key")?)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| Error::Invalid("リポジトリの公開鍵を読み取れません".into()))?;
    let sealed = crypto_box::PublicKey::from(key_bytes)
        .seal(&mut crypto_box::aead::OsRng, value.as_bytes())
        .map_err(|_| Error::Invalid("シークレットを暗号化できません".into()))?;
    gh.call(
        Method::PUT,
        &format!("/repos/{repo}/actions/secrets/{name}"),
        Some(json!({ "encrypted_value": STANDARD.encode(sealed), "key_id": str_field(key, "key_id")? })),
    )
    .await?;
    Ok(())
}

fn schedule_worker(db: &Db) -> String {
    format!("{}-schedule", db.site.worker_name)
}

/// Links the repository the user made from the template: checks the token
/// can reach it, sets the Actions secrets, then uploads the scheduler Worker
/// with the token as a secret and sets its Cron Trigger. Linking again
/// (e.g. with a new token) replaces all of it.
#[tauri::command]
pub async fn github_link(app: AppHandle, token: String, repo: String) -> Result<GitHubStatus> {
    let db = crate::db::open(&app)?;
    let gh = GitHub::new(&token);
    let repo = repo.trim().trim_matches('/');
    let valid = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let repo = match repo.split_once('/') {
        Some((owner, name)) if valid(owner) && valid(name) => repo.to_string(),
        None if valid(repo) => format!("{}/{repo}", str_field(&gh.call(Method::GET, "/user", None).await?, "login")?),
        _ => {
            return Err(Error::Invalid(
                "リポジトリ名は英数字・ハイフン・アンダースコア・ピリオドで入力してください".into(),
            ));
        }
    };
    log::info!("github: linking {repo}");

    let (status, body) = gh.send(Method::GET, &format!("/repos/{repo}"), None).await?;
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "{repo} を読めません。リポジトリ名と、トークンの Repository access に {repo} が入っているか確認してください（{}）",
            api_error(status, &body)
        )));
    }
    let full_name = str_field(&body, "full_name")?;
    let branch = str_field(&body, "default_branch")?;
    let (status, body) = gh
        .send(Method::GET, &format!("/repos/{full_name}/actions/workflows/{WORKFLOW}"), None)
        .await?;
    match status {
        s if s.is_success() => {}
        StatusCode::NOT_FOUND => {
            return Err(Error::Invalid(format!(
                "{full_name} に .github/workflows/{WORKFLOW} がありません。テンプレートから作ったリポジトリか確認してください"
            )));
        }
        StatusCode::FORBIDDEN => {
            return Err(Error::Invalid(format!(
                "{}\nトークンに Actions（Read and write）の権限があるか確認してください",
                api_error(status, &body)
            )));
        }
        s => return Err(api_error(s, &body).into()),
    }
    // Checked before the Cloudflare token is made, so a missing permission
    // does not leave a token behind.
    let (status, key) = gh
        .send(Method::GET, &format!("/repos/{full_name}/actions/secrets/public-key"), None)
        .await?;
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "{}\nトークンに Secrets（Read and write）の権限があるか確認してください",
            api_error(status, &key)
        )));
    }

    check_contents(&gh, &full_name).await?;

    let cf_token = create_actions_token(&db, &full_name).await?;
    put_secret(&gh, &full_name, &key, "CLOUDFLARE_API_TOKEN", &cf_token).await?;
    put_secret(&gh, &full_name, &key, "CLOUDFLARE_ACCOUNT_ID", &db.site.account_id).await?;
    put_secret(&gh, &full_name, &key, "ZWA_SITE_ID", &db.site.id).await?;

    let name = schedule_worker(&db);
    let account = &db.site.account_id;
    let metadata = json!({
        "main_module": "schedule.js",
        "compatibility_date": COMPATIBILITY_DATE,
        "bindings": [
            { "name": "DB", "type": "d1", "database_id": db.site.d1_database_id },
            { "name": "GITHUB_TOKEN", "type": "secret_text", "text": gh.token },
            { "name": "GITHUB_REPO", "type": "plain_text", "text": full_name },
            { "name": "GITHUB_BRANCH", "type": "plain_text", "text": branch },
            { "name": "WORKFLOW", "type": "plain_text", "text": WORKFLOW },
        ],
    });
    let form = Form::new()
        .part("metadata", Part::text(metadata.to_string()).mime_str("application/json").unwrap())
        .part(
            "schedule.js",
            Part::text(SCHEDULE_JS)
                .file_name("schedule.js")
                .mime_str("application/javascript+module")
                .unwrap(),
        );
    // The metadata carries the token; never log it.
    log::info!("github: uploading the scheduler Worker {name}");
    let _: Value = db
        .client
        .multipart(Method::PUT, &format!("/accounts/{account}/workers/scripts/{name}"), form, None)
        .await?;
    let _: Value = db
        .client
        .put_json(
            &format!("/accounts/{account}/workers/scripts/{name}/schedules"),
            json!([{ "cron": CRON }]),
        )
        .await?;

    set_setting(&db, keys::REPO, &full_name).await?;
    set_setting(&db, keys::BRANCH, &branch).await?;
    set_setting(&db, keys::SCHEDULE, &name).await?;
    token::save(&db.site.d1_database_id, &gh.token)?;
    log::info!("github: linked {full_name}");
    link_status(&db).await
}
/// The token can write files (needed to save the theme). Makes a blob no
/// commit refers to, which GitHub cleans up.
async fn check_contents(gh: &GitHub, repo: &str) -> Result<()> {
    let (status, body) = gh
        .send(
            Method::POST,
            &format!("/repos/{repo}/git/blobs"),
            Some(json!({ "content": "", "encoding": "utf-8" })),
        )
        .await?;
    if status.is_success() {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "{}\nトークンに Contents（Read and write）の権限があるか確認してください",
            api_error(status, &body)
        )))
    }
}

/// Registers a token on this PC for a site linked from another PC (or a
/// new token after the old one was revoked). The secrets and the scheduler
/// Worker are left as they are.
#[tauri::command]
pub async fn github_set_token(app: AppHandle, token: String) -> Result<GitHubStatus> {
    let db = crate::db::open(&app)?;
    let repo = setting(&db, keys::REPO)
        .await?
        .ok_or_else(|| Error::Invalid("このサイトは GitHub のリポジトリと連携していません".into()))?;
    let gh = GitHub::new(&token);
    let (status, body) = gh.send(Method::GET, &format!("/repos/{repo}"), None).await?;
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "{repo} を読めません。トークンの Repository access に {repo} が入っているか確認してください（{}）",
            api_error(status, &body)
        )));
    }
    check_contents(&gh, &repo).await?;
    token::save(&db.site.d1_database_id, &gh.token)?;
    log::info!("github: token registered for {repo}");
    link_status(&db).await
}

/// Undoes the link when the site is deleted: removes the scheduler Worker
/// and the Actions token, and this PC's GitHub token. The repository and
/// the token on GitHub are left alone.
pub async fn unlink(db: &Db) -> Result<()> {
    let account = &db.site.account_id;
    if let Some(name) = setting(db, keys::SCHEDULE).await? {
        let name = zwa_core::checked_id(name)?;
        match cf_delete(db, &format!("/accounts/{account}/workers/scripts/{name}")).await {
            // 10007: already gone.
            Err(Error::Cloudflare(m)) if !m.contains("10007") => return Err(Error::Cloudflare(m)),
            _ => {}
        }
    }
    if let Some(id) = setting(db, keys::CF_TOKEN_ID).await?
        && let Err(e) = match zwa_core::checked_id(id.clone()) {
            Ok(id) => cf_delete(db, &format!("/accounts/{account}/tokens/{id}")).await,
            Err(e) => Err(e.into()),
        }
    {
        log::warn!("github: could not delete the Actions token {id}: {e}");
    }
    token::delete(&db.site.d1_database_id)?;
    log::info!("github: unlinked");
    Ok(())
}
