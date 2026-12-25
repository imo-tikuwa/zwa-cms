//! Sites: creating (or reconnecting) the D1 database and R2 bucket, the list
//! registered on this machine, and deleting a site's resources. The Worker
//! is created on first publish, since it cannot exist without uploaded
//! assets.

use serde::Serialize;
use serde_json::{Value, json};
use zwa_core::cloudflare::{Client, D1Database};

use crate::context::Context;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::migrations;
use crate::registry::{self, Site};

const KEY_TITLE: &str = "site.title";
const KEY_SITE_ID: &str = "zwa.site_id";
const KEY_R2_BUCKET: &str = "zwa.r2_bucket";
const KEY_WORKER_NAME: &str = "zwa.worker_name";

/// Resource names derived from a site ID. The site ID must satisfy the
/// strictest of the three naming rules (R2 bucket / Worker name):
/// lowercase letters, digits and hyphens.
pub struct ResourceNames {
    pub d1: String,
    pub r2: String,
    pub worker: String,
}

impl ResourceNames {
    pub fn for_site(site_id: &str) -> Self {
        Self {
            d1: format!("zwa-{site_id}"),
            r2: format!("zwa-{site_id}-media"),
            worker: format!("zwa-{site_id}"),
        }
    }
}

fn validate_site_id(id: &str) -> Result<()> {
    let ok = (2..=32).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(
            "サイト ID は英小文字で始まる 2〜32 文字の英小文字・数字・ハイフンにしてください"
                .into(),
        ))
    }
}

/// The site currently being edited, with a client for its account.
pub fn current_site(ctx: &Context) -> Result<(Client, Site)> {
    let registry = registry::load(ctx)?;
    let site = registry
        .current_site
        .and_then(|id| registry.sites.into_iter().find(|s| s.d1_database_id == id))
        .ok_or_else(|| Error::Invalid("サイトを選択してください".into()))?;
    Ok((ctx.client()?, site))
}

fn require_account(ctx: &Context) -> Result<String> {
    registry::load(ctx)?
        .account_id
        .ok_or_else(|| Error::Invalid("Cloudflare アカウントを選択してください".into()))
}

#[derive(Serialize)]
pub struct SitesState {
    pub sites: Vec<Site>,
    pub current_site: Option<String>,
}

/// The sites of the chosen account and the current one.
pub fn state(ctx: &Context) -> Result<SitesState> {
    let registry = registry::load(ctx)?;
    let account_id = registry.account_id.clone();
    let sites: Vec<Site> = registry
        .sites
        .into_iter()
        .filter(|s| Some(&s.account_id) == account_id.as_ref())
        .collect();
    let current_site = registry
        .current_site
        .filter(|id| sites.iter().any(|s| &s.d1_database_id == id));
    Ok(SitesState {
        sites,
        current_site,
    })
}

fn register(ctx: &Context, site: Site) -> Result<SitesState> {
    let mut registry = registry::load(ctx)?;
    registry
        .sites
        .retain(|s| s.d1_database_id != site.d1_database_id);
    registry.current_site = Some(site.d1_database_id.clone());
    registry.sites.push(site);
    registry::save(ctx, &registry)?;
    state(ctx)
}

pub fn select(ctx: &Context, database_id: String) -> Result<SitesState> {
    let mut registry = registry::load(ctx)?;
    registry.current_site = Some(database_id);
    registry::save(ctx, &registry)?;
    state(ctx)
}

/// Removes the site from this machine's list. Cloudflare resources are
/// kept; the caller removes the site's secrets.
pub fn forget(ctx: &Context, database_id: &str) -> Result<SitesState> {
    let mut registry = registry::load(ctx)?;
    registry.sites.retain(|s| s.d1_database_id != database_id);
    if registry.current_site.as_deref() == Some(database_id) {
        registry.current_site = None;
    }
    registry::save(ctx, &registry)?;
    state(ctx)
}

/// Creates the site's resources. Safe to re-run after a partial failure:
/// existing resources with the same names are reused.
pub async fn create(ctx: &Context, site_id: String, title: String) -> Result<SitesState> {
    validate_site_id(&site_id)?;
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err(Error::Invalid("サイト名を入力してください".into()));
    }
    let account_id = require_account(ctx)?;
    let client = ctx.client()?;
    let names = ResourceNames::for_site(&site_id);
    log::info!("site create {site_id}: start");

    let existing = client.d1_list(&account_id).await?;
    let db = match existing.into_iter().find(|d| d.name == names.d1) {
        Some(db) => db,
        None => client.d1_create(&account_id, &names.d1).await?,
    };
    log::info!("site create {site_id}: D1 {} ready", names.d1);

    let buckets = client.r2_list(&account_id).await.map_err(r2_hint)?;
    if !buckets.iter().any(|b| b.name == names.r2) {
        client
            .r2_create(&account_id, &names.r2)
            .await
            .map_err(r2_hint)?;
    }
    log::info!("site create {site_id}: R2 {} ready", names.r2);

    migrations::apply(&client, &account_id, &db.uuid).await?;
    log::info!("site create {site_id}: migrations applied");

    for (key, value) in [
        (KEY_TITLE, title.as_str()),
        (KEY_SITE_ID, site_id.as_str()),
        (KEY_R2_BUCKET, names.r2.as_str()),
        (KEY_WORKER_NAME, names.worker.as_str()),
    ] {
        client
            .d1_query(
                &account_id,
                &db.uuid,
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value,
                   updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
                &[json!(key), json!(value)],
            )
            .await?;
    }

    register(
        ctx,
        Site {
            id: site_id,
            title,
            account_id,
            d1_database_id: db.uuid,
            d1_database_name: db.name,
            r2_bucket: names.r2,
            worker_name: names.worker,
        },
    )
}

/// R2 must be enabled once per account in the dashboard before the API works.
fn r2_hint(e: zwa_core::Error) -> Error {
    match Error::from(e) {
        Error::Cloudflare(msg) if msg.contains("10042") => Error::Cloudflare(format!(
            "{msg}\nR2 が有効になっていません。Cloudflare ダッシュボードの「R2」から一度有効化してください。"
        )),
        e => e,
    }
}

/// D1 databases in the account that are not registered on this machine.
pub async fn connect_candidates(ctx: &Context) -> Result<Vec<D1Database>> {
    let account_id = require_account(ctx)?;
    let registered = registry::load(ctx)?.sites;
    Ok(ctx
        .client()?
        .d1_list(&account_id)
        .await?
        .into_iter()
        .filter(|d| !registered.iter().any(|s| s.d1_database_id == d.uuid))
        .collect())
}

/// Registers a site that was set up elsewhere, reading its resource names
/// from its D1 `settings` table.
pub async fn connect(ctx: &Context, database_id: &str) -> Result<SitesState> {
    let account_id = require_account(ctx)?;
    let client = ctx.client()?;
    let db = client
        .d1_list(&account_id)
        .await?
        .into_iter()
        .find(|d| d.uuid == database_id)
        .ok_or_else(|| Error::Invalid("データベースが見つかりません".into()))?;

    let not_a_site = || Error::Invalid(format!("{} は ZWA CMS のサイトではありません", db.name));
    let rows = client
        .d1_query(
            &account_id,
            &db.uuid,
            "SELECT key, value FROM settings WHERE key IN (?1, ?2, ?3, ?4)",
            &[
                json!(KEY_TITLE),
                json!(KEY_SITE_ID),
                json!(KEY_R2_BUCKET),
                json!(KEY_WORKER_NAME),
            ],
        )
        .await
        .map_err(|_| not_a_site())?;
    let get = |key: &str| -> Option<String> {
        rows.iter()
            .flat_map(|r| &r.results)
            .find(|row| row.get("key").and_then(Value::as_str) == Some(key))
            .and_then(|row| row.get("value")?.as_str().map(String::from))
    };

    // Run pending migrations so an older site works with this version.
    migrations::apply(&client, &account_id, &db.uuid).await?;

    register(
        ctx,
        Site {
            id: zwa_core::checked_id(get(KEY_SITE_ID).ok_or_else(not_a_site)?)?,
            title: get(KEY_TITLE).unwrap_or_else(|| db.name.clone()),
            account_id,
            r2_bucket: zwa_core::checked_id(get(KEY_R2_BUCKET).ok_or_else(not_a_site)?)?,
            worker_name: zwa_core::checked_id(get(KEY_WORKER_NAME).ok_or_else(not_a_site)?)?,
            d1_database_id: db.uuid,
            d1_database_name: db.name,
        },
    )
}

/// Deletes the site's Worker, R2 bucket and D1 database. The caller removes
/// what it made elsewhere first (GitHub, Turnstile).
///
/// The D1 database goes last, since it lists the rest: after a failure the
/// site stays in the list and deleting it again picks up where it stopped.
pub async fn delete_resources(db: &Db) -> Result<()> {
    use futures_util::{StreamExt, TryStreamExt, stream};

    let site = &db.site;
    let account = &site.account_id;

    // Not there yet if the site was never published.
    match cf_delete(
        &db.client,
        &format!("/accounts/{account}/workers/scripts/{}", site.worker_name),
    )
    .await
    {
        Err(Error::Cloudflare(m)) if m.contains("10007") => {}
        r => r?,
    }
    log::info!("site delete {}: Worker removed", site.id);

    let bucket_exists = db
        .client
        .r2_list(account)
        .await?
        .iter()
        .any(|b| b.name == site.r2_bucket);
    if bucket_exists {
        // A bucket must be empty to be deleted. The app only writes media
        // (listed in `media`).
        #[derive(serde::Deserialize)]
        struct Key {
            r2_key: String,
        }
        let keys: Vec<String> = db
            .rows::<Key>("SELECT r2_key FROM media", &[])
            .await?
            .into_iter()
            .map(|k| k.r2_key)
            .collect();
        log::info!(
            "site delete {}: removing {} R2 objects",
            site.id,
            keys.len()
        );
        stream::iter(keys)
            .map(|key| {
                let (client, bucket) = (&db.client, &site.r2_bucket);
                async move { client.r2_delete(account, bucket, &key).await }
            })
            .buffer_unordered(8)
            .try_collect::<Vec<()>>()
            .await?;
        cf_delete(&db.client, &format!("/accounts/{account}/r2/buckets/{}", site.r2_bucket))
            .await
            .map_err(|e| {
                Error::Invalid(format!(
                    "R2 バケット {} を削除できませんでした。アプリが把握していないファイルが残っている場合は、Cloudflare ダッシュボードの R2 で空にしてから、もう一度削除してください。\n{e}",
                    site.r2_bucket
                ))
            })?;
    }
    log::info!("site delete {}: R2 bucket removed", site.id);

    cf_delete(
        &db.client,
        &format!("/accounts/{account}/d1/database/{}", site.d1_database_id),
    )
    .await?;
    log::info!("site delete {}: D1 database removed", site.id);
    Ok(())
}

/// DELETE that may answer with a null `result`.
async fn cf_delete(client: &Client, path: &str) -> Result<()> {
    match client.delete_json::<Value>(path).await {
        Ok(_) => Ok(()),
        Err(zwa_core::Error::Cloudflare(m)) if m == "result がありません" => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_ids() {
        for ok in ["ab", "my-site", "site2"] {
            assert!(validate_site_id(ok).is_ok(), "{ok}");
        }
        for bad in ["a", "2site", "Site", "my--site", "site-", "my_site"] {
            assert!(validate_site_id(bad).is_err(), "{bad}");
        }
    }
}
