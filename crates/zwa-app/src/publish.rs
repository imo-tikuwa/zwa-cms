//! Publishes the built site to Cloudflare Workers Static Assets (the upload
//! itself lives in `zwa-core`, shared with the CLI), and what the site does
//! not show yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zwa_core::publish_lock::{Holder, PublishLock};
use zwa_core::published::{Manifest, files_of};
use zwa_site::BuildOptions;

use crate::context::Context;
use crate::db::{Db, NOW};
use crate::error::{Error, Result};
use crate::sitebuild::build_to_dir;

#[derive(Clone, Serialize)]
pub struct PublishResult {
    pub url: String,
    pub files: usize,
    pub uploaded: usize,
    pub warnings: Vec<String>,
}

/// How publishing is going, for a progress display.
#[derive(Clone, Serialize)]
pub struct Progress {
    /// What is happening, for people.
    pub stage: &'static str,
    /// Files sent and to send, while uploading.
    pub done: Option<usize>,
    pub total: Option<usize>,
}

impl Progress {
    fn stage(stage: &'static str) -> Self {
        Self { stage, done: None, total: None }
    }
}

/// Builds the site and puts it on Cloudflare, holding the site's publish
/// lock (`holder` is shown to anyone who finds it taken). With `expect`
/// (the fingerprint of an approved `plan`), nothing is sent unless the
/// build is the same.
pub async fn publish(
    ctx: &Context,
    db: &Db,
    holder: Holder,
    progress: &(dyn Fn(Progress) + Sync),
    expect: Option<&str>,
) -> Result<PublishResult> {
    progress(Progress::stage("準備しています"));
    let lock = PublishLock::acquire(&db.d1(), holder)
        .await?
        .map_err(|busy| Error::Invalid(busy.message()))?;
    let result = publish_locked(ctx, db, progress, expect).await;
    if let Err(e) = lock.release(&db.d1()).await {
        log::warn!("publish: could not release the lock (it expires on its own): {e}");
    }
    result
}

/// What a publish sends besides the files.
struct Prepared {
    workers_dev: String,
    site_url: Option<String>,
    forms: Option<zwa_core::turnstile::FormsBackend>,
    auth: Option<zwa_core::basic_auth::BasicAuth>,
    options: BuildOptions,
}

async fn prepare(ctx: &Context, db: &Db, progress: &(dyn Fn(Progress) + Sync)) -> Result<Prepared> {
    let workers_dev =
        zwa_core::deploy::workers_dev_url(&db.client, &db.site.account_id, &db.site.worker_name).await?;
    // Sitemap/RSS need an absolute URL; fall back to workers.dev.
    let site_url = db
        .d1()
        .setting(zwa_site::keys::URL)
        .await?
        .filter(|u| !u.is_empty());
    let hosts = zwa_core::turnstile::hosts(&workers_dev, site_url.as_deref());
    let forms = zwa_core::turnstile::backend(&db.client, &db.d1(), &hosts).await?;
    let auth = zwa_core::basic_auth::load(&db.d1()).await?;
    progress(Progress::stage("テーマを読み込んでいます"));
    let options = BuildOptions {
        base_url: site_url.is_none().then(|| workers_dev.clone()),
        theme_files: crate::theme::load_files(ctx, db).await?,
        ..Default::default()
    };
    Ok(Prepared {
        workers_dev,
        site_url,
        forms,
        auth,
        options,
    })
}

/// The Worker's settings that a publish sends besides the files.
fn worker_key(prepared: &Prepared) -> String {
    zwa_core::published::worker_key(prepared.auth.as_ref(), prepared.forms.is_some())
}

/// Identifies what a publish would put on the site: every file (path and
/// SHA-256), and the Worker's Basic authentication and forms. Builds are
/// deterministic, so the same data and theme give the same fingerprint.
fn fingerprint(files: &[(String, String)], prepared: &Prepared) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (path, digest) in files {
        h.update(path.as_bytes());
        h.update([0]);
        h.update(digest.as_bytes());
    }
    h.update(worker_key(prepared));
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Longest list of paths in [`Changes`]; the counts are always complete.
const LIST_MAX: usize = 100;

/// Paths that would be added, changed or removed.
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Diff {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    /// Totals (the lists stop at 100).
    pub counts: DiffCounts,
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct DiffCounts {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
}

impl Diff {
    fn push(&mut self, kind: u8, path: String) {
        let (list, count) = match kind {
            0 => (&mut self.added, &mut self.counts.added),
            1 => (&mut self.changed, &mut self.counts.changed),
            _ => (&mut self.removed, &mut self.counts.removed),
        };
        *count += 1;
        if list.len() < LIST_MAX {
            list.push(path);
        }
    }
}

/// What a publish would change on the site, compared with the last one.
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Changes {
    /// When the publish compared with happened.
    pub since: String,
    /// Pages, as URL paths ("/posts/hello/").
    pub pages: Diff,
    /// Other files: images, CSS, feeds… (the search index is left out).
    pub files: Diff,
    /// The search index (`pagefind/`) changes.
    pub search_index: bool,
    /// Redirects (`_redirects`) change.
    pub redirects: bool,
    /// Response headers (`_headers`) change.
    pub headers: bool,
    /// Basic authentication or the contact forms are turned on or off, or
    /// the Basic authentication's user or password changes.
    pub worker: bool,
}

/// A page's URL path, for `path` in the build: "posts/a/index.html" →
/// "/posts/a/". None for files that are not pages.
fn page_url(path: &str) -> Option<String> {
    if path == "index.html" {
        return Some("/".into());
    }
    if let Some(dir) = path.strip_suffix("/index.html") {
        return Some(format!("/{dir}/"));
    }
    path.ends_with(".html").then(|| format!("/{path}"))
}

fn compare(old: &Manifest, new: &BTreeMap<String, String>, worker: &str) -> Changes {
    let mut c = Changes {
        since: old.published_at.clone(),
        worker: old.worker != worker,
        ..Default::default()
    };
    let mut note = |kind: u8, path: &str| match path {
        "_redirects" => c.redirects = true,
        "_headers" => c.headers = true,
        p if p.starts_with("pagefind/") => c.search_index = true,
        p => match page_url(p) {
            Some(url) => c.pages.push(kind, url),
            None => c.files.push(kind, format!("/{p}")),
        },
    };
    for (path, hash) in new {
        match old.files.get(path) {
            None => note(0, path),
            Some(h) if h != hash => note(1, path),
            _ => {}
        }
    }
    for path in old.files.keys().filter(|p| !new.contains_key(*p)) {
        note(2, path);
    }
    c
}

/// A dry run of `publish`: what it would send, without sending it.
#[derive(Serialize)]
pub struct Plan {
    /// Pass to `publish` as `expect`.
    pub fingerprint: String,
    pub files: usize,
    pub warnings: Vec<String>,
    /// What the site does not show yet (as `status`).
    pub status: PublishStatus,
    /// The pages and files that would change. None when there is nothing
    /// to compare with: never published from this version, or published
    /// since by an older `zwa` (GitHub Actions before an update).
    pub changes: Option<Changes>,
}

/// Builds the site as `publish` would (into its own folder) and returns its
/// fingerprint. Takes no lock and changes nothing.
pub async fn plan(ctx: &Context, db: &Db) -> Result<Plan> {
    let prepared = prepare(ctx, db, &|_| {}).await?;
    let build = build_to_dir(ctx, db, "plan", &prepared.options).await?;
    let files = files_of(&build.dir)?;
    let status = status(ctx, db).await?;
    let changes = match zwa_core::published::load(&db.d1()).await {
        Some(old) if status.published_at.as_deref() == Some(old.published_at.as_str()) => {
            Some(compare(&old, &files.iter().cloned().collect(), &worker_key(&prepared)))
        }
        _ => None,
    };
    Ok(Plan {
        fingerprint: fingerprint(&files, &prepared),
        files: build.files,
        warnings: build.warnings,
        status,
        changes,
    })
}

async fn publish_locked(
    ctx: &Context,
    db: &Db,
    progress: &(dyn Fn(Progress) + Sync),
    expect: Option<&str>,
) -> Result<PublishResult> {
    // Before the data and the theme are read, so edits saved during the
    // upload stay "not reflected".
    let snapshot_at = db.d1().now().await?;
    let prepared = prepare(ctx, db, progress).await?;
    let worker = &db.site.worker_name;
    log::info!(
        "publish: building {worker} for {}",
        prepared.site_url.as_deref().unwrap_or(&prepared.workers_dev)
    );
    progress(Progress::stage("サイトを作っています"));
    let build = build_to_dir(ctx, db, "publish", &prepared.options).await?;
    for w in &build.warnings {
        log::warn!("publish: {w}");
    }
    let files = files_of(&build.dir)?;
    if let Some(expect) = expect
        && fingerprint(&files, &prepared) != expect
    {
        return Err(Error::Changed(
            "確認した後に記事・設定・テーマが変わったため、公開しませんでした。もう一度確認（dry-run）してください".into(),
        ));
    }
    let summary = zwa_core::deploy::deploy_dir(
        &db.client,
        &db.site.account_id,
        worker,
        &build.dir,
        prepared.forms.as_ref(),
        prepared.auth.as_ref(),
        &|p| {
            progress(match p {
                zwa_core::deploy::Progress::Uploading { done, total } => Progress {
                    stage: "ファイルを送っています",
                    done: Some(done),
                    total: Some(total),
                },
                zwa_core::deploy::Progress::Worker => Progress::stage("公開用の Worker を更新しています"),
            });
        },
    )
    .await?;
    progress(Progress::stage("仕上げています"));
    let theme = zwa_core::theme::fingerprint(&prepared.options.theme_files);
    db.d1().mark_published(&snapshot_at, &build.paths, &theme).await?;
    let manifest = Manifest {
        published_at: snapshot_at,
        files: files.into_iter().collect(),
        worker: worker_key(&prepared),
    };
    if let Err(e) = zwa_core::published::save(&db.d1(), &manifest).await {
        log::warn!("publish: could not record the published files (the next plan cannot list changes): {e}");
    }
    Ok(PublishResult {
        url: format!("{}/", prepared.workers_dev),
        files: summary.files,
        uploaded: summary.uploaded,
        warnings: build.warnings,
    })
}

/// The live site's URL (`site.url`, else workers.dev), or none before the
/// first publish.
pub async fn published_url(db: &Db) -> Result<Option<String>> {
    if db.d1().setting(zwa_core::d1::PUBLISHED_AT).await?.is_none() {
        return Ok(None);
    }
    if let Some(url) = db.d1().setting(zwa_site::keys::URL).await?.filter(|u| !u.is_empty()) {
        return Ok(Some(url));
    }
    let url = zwa_core::deploy::workers_dev_url(&db.client, &db.site.account_id, &db.site.worker_name).await?;
    Ok(Some(format!("{url}/")))
}

#[derive(Serialize)]
pub struct PublishStatus {
    /// When the site was last published (`zwa.published_at`), if ever.
    pub published_at: Option<String>,
    /// Published posts and pages saved since then, and scheduled ones that
    /// became due: the next publish puts them on the site.
    pub pending: Vec<PendingPost>,
    /// Site settings or the theme changed since then.
    pub settings_changed: bool,
}

#[derive(Serialize, Deserialize)]
pub struct PendingPost {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
    title: String,
}

/// What the site does not show yet. Drafts are not counted, so a post turned
/// back into a draft stays on the site until the next publish without being
/// listed here.
pub async fn status(ctx: &Context, db: &Db) -> Result<PublishStatus> {
    let published_at = db.d1().setting(zwa_core::d1::PUBLISHED_AT).await?;
    let at = serde_json::json!(published_at);
    let pending = db
        .rows(
            &format!(
                "SELECT id, type, title FROM posts
                  WHERE status = 'published'
                    AND (published_at IS NULL OR published_at <= {NOW})
                    AND (?1 IS NULL OR updated_at > ?1 OR published_at > ?1)
                  ORDER BY updated_at DESC"
            ),
            std::slice::from_ref(&at),
        )
        .await?;
    #[derive(Deserialize)]
    struct Count {
        n: i64,
    }
    let settings_changed = published_at.is_some()
        && db
            .rows::<Count>(
                "SELECT COUNT(*) AS n FROM settings
                  WHERE updated_at > ?1 AND key NOT IN (?2, ?3, ?4, ?5) AND key NOT LIKE 'ai.%' AND key NOT LIKE 'github.%'",
                &[
                    at,
                    serde_json::json!(zwa_core::d1::PUBLISHED_AT),
                    serde_json::json!(zwa_core::d1::PUBLISHED_THEME),
                    serde_json::json!(zwa_core::publish_lock::KEY),
                    serde_json::json!(crate::external_change::KEY),
                ],
            )
            .await?
            .first()
            .is_some_and(|c| c.n > 0);
    let settings_changed = settings_changed || theme_changed(ctx, db, published_at.as_deref()).await;
    Ok(PublishStatus {
        published_at,
        pending,
        settings_changed,
    })
}

/// `theme/` differs from what the last publish used. A commit after the
/// publish is checked against the recorded fingerprint, so a theme changed
/// and changed back does not count; without one (published by an older
/// version) any later commit counts. Errors (e.g. no GitHub token on this
/// PC) count as no change; publishing reports them.
async fn theme_changed(ctx: &Context, db: &Db, published_at: Option<&str>) -> bool {
    let Some(published_at) = published_at else { return false };
    let result = async {
        let Some(changed) = crate::github::theme::last_changed(ctx, db).await? else {
            return Ok(false);
        };
        if changed.as_str() <= published_at {
            return Ok(false);
        }
        match db.d1().setting(zwa_core::d1::PUBLISHED_THEME).await? {
            Some(recorded) => {
                let files = crate::theme::load_files(ctx, db).await?;
                Ok(zwa_core::theme::fingerprint(&files) != recorded)
            }
            None => Ok(true),
        }
    }
    .await;
    result.unwrap_or_else(|e: crate::error::Error| {
        log::warn!("publish status: could not check the theme on GitHub: {e}");
        false
    })
}

#[cfg(test)]
mod changes_tests {
    use super::*;

    fn manifest(files: &[(&str, &str)]) -> Manifest {
        Manifest {
            published_at: "2026-12-23T00:00:00Z".into(),
            files: files.iter().map(|(p, h)| (p.to_string(), h.to_string())).collect(),
            worker: "auth:none;forms:off".into(),
        }
    }

    #[test]
    fn page_urls() {
        assert_eq!(page_url("index.html").as_deref(), Some("/"));
        assert_eq!(page_url("posts/a/index.html").as_deref(), Some("/posts/a/"));
        assert_eq!(page_url("404.html").as_deref(), Some("/404.html"));
        assert_eq!(page_url("feed.xml"), None);
    }

    #[test]
    fn lists_what_changes() {
        let old = manifest(&[
            ("index.html", "1"),
            ("posts/a/index.html", "2"),
            ("posts/gone/index.html", "3"),
            ("media/x.png", "4"),
            ("pagefind/f1", "5"),
            ("_redirects", "6"),
        ]);
        let new: BTreeMap<String, String> = [
            ("index.html", "1"),
            ("posts/a/index.html", "22"),
            ("posts/new/index.html", "7"),
            ("media/x.png", "4"),
            ("media/y.png", "8"),
            ("pagefind/f2", "9"),
            ("_redirects", "6"),
        ]
        .iter()
        .map(|(p, h)| (p.to_string(), h.to_string()))
        .collect();
        let c = compare(&old, &new, "auth:none;forms:on");
        assert_eq!(c.pages.added, ["/posts/new/"]);
        assert_eq!(c.pages.changed, ["/posts/a/"]);
        assert_eq!(c.pages.removed, ["/posts/gone/"]);
        assert_eq!(c.files.added, ["/media/y.png"]);
        assert!(c.files.changed.is_empty() && c.files.removed.is_empty());
        assert!(c.search_index && c.worker);
        assert!(!c.redirects && !c.headers);

        // Nothing changed.
        let same = compare(&old, &old.files.clone(), &old.worker);
        assert_eq!(same.pages, Diff::default());
        assert!(!same.search_index && !same.worker);
    }

    #[test]
    fn long_lists_stop_but_count() {
        let old = manifest(&[]);
        let new: BTreeMap<String, String> =
            (0..150).map(|i| (format!("posts/p{i:03}/index.html"), "h".to_string())).collect();
        let c = compare(&old, &new, &old.worker);
        assert_eq!(c.pages.added.len(), LIST_MAX);
        assert_eq!(c.pages.counts.added, 150);
    }
}
