//! The site's theme, kept in `theme/` of its GitHub repository and read and
//! written with the Git Data API (no local clone). Files there override the
//! built-in theme's; `theme/README.md` is the guide and is not a theme file.
//!
//! Saving makes one commit for all changed files. It is refused when
//! `theme/` changed on GitHub since it was read (e.g. a push from VS Code),
//! so neither side's edits are lost.

use std::collections::BTreeMap;
use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use super::client::{GitHub, str_field};
use super::{keys, setting};
use crate::context::Context;
use crate::db::Db;
use crate::error::{Error, Result};

const DIR: &str = "theme";
const GUIDE: &str = "README.md";
const MAX_FILES: usize = 300;
/// Largest file the theme accepts. Themes are for templates, CSS and small
/// design parts (icons, patterns, fonts); bigger images belong in the media
/// library, where they can be replaced without a commit.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "ico", "tif", "tiff", "heic"];

/// Checks one file's contents (Base64) before anything is sent to GitHub.
fn check_content(path: &str, content: &str) -> Result<()> {
    let bytes = STANDARD
        .decode(content.trim())
        .map_err(|_| Error::Invalid(format!("テーマのファイル {path} の内容が Base64 として読めません")))?;
    if bytes.len() <= MAX_FILE_BYTES {
        return Ok(());
    }
    let size = format!("{} KB", bytes.len().div_ceil(1024));
    let image = path
        .rsplit_once('.')
        .is_some_and(|(_, ext)| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()));
    Err(Error::Invalid(if image {
        format!(
            "{path} は {size} で、テーマに置ける上限の 1 MB を超えています。大きい画像はメディアにアップロードし、CSS やテンプレートから /media/... で参照してください。参照した画像は公開に含まれます"
        )
    } else {
        format!("{path} は {size} で、テーマに置ける上限の 1 MB を超えています")
    }))
}

/// The theme as read from the repository.
#[derive(Serialize)]
pub struct Snapshot {
    /// The commit it was read from; passed back when saving.
    pub head: String,
    /// Path (below `theme/`) to contents.
    #[serde(skip)]
    pub files: BTreeMap<String, Vec<u8>>,
}

pub struct Repo {
    pub(crate) gh: GitHub,
    pub(crate) name: String,
    pub(crate) branch: String,
}

impl Repo {
    pub async fn open(ctx: &Context, db: &Db) -> Result<Self> {
        let name = setting(db, keys::REPO)
            .await?
            .ok_or_else(|| Error::Invalid("このサイトは GitHub のリポジトリと連携していません".into()))?;
        let branch = setting(db, keys::BRANCH).await?.unwrap_or_else(|| "main".into());
        Ok(Self {
            gh: GitHub::new(&require_token(ctx, db)?),
            name,
            branch,
        })
    }

    async fn get(&self, path: &str) -> Result<Value> {
        self.gh.call(Method::GET, &format!("/repos/{}{path}", self.name), None).await
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value> {
        self.gh.call(Method::POST, &format!("/repos/{}{path}", self.name), Some(body)).await
    }

    async fn head(&self) -> Result<String> {
        let r = self.get(&format!("/git/ref/heads/{}", self.branch)).await?;
        r["object"]["sha"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| Error::Invalid("GitHub の応答にコミットがありません".into()))
    }

    /// The commit's root tree and its `theme` subtree (None when there is no `theme/`).
    async fn trees(&self, commit: &str) -> Result<(String, Option<String>)> {
        let c = self.get(&format!("/git/commits/{commit}")).await?;
        let root = str_field(&c["tree"], "sha")?;
        let t = self.get(&format!("/git/trees/{root}")).await?;
        let theme = t["tree"].as_array().and_then(|entries| {
            entries
                .iter()
                .find(|e| e["path"] == DIR && e["type"] == "tree")
                .and_then(|e| e["sha"].as_str().map(String::from))
        });
        Ok((root, theme))
    }
}

/// The site's GitHub token on this machine, or an error asking for one.
pub fn require_token(ctx: &Context, db: &Db) -> Result<String> {
    ctx.secrets.github_token(&db.site.d1_database_id)?.ok_or_else(|| {
        Error::Invalid("この PC に GitHub のトークンが登録されていません。「サイト情報」→「GitHub」で登録してください".into())
    })
}

fn blob_cache(ctx: &Context) -> PathBuf {
    ctx.cache_dir.join("github-blobs")
}

/// Blobs never change for a SHA, so they are cached on disk.
async fn blob(ctx: &Context, repo: &Repo, sha: &str) -> Result<Vec<u8>> {
    let path = blob_cache(ctx).join(sha);
    if let Ok(bytes) = std::fs::read(&path) {
        return Ok(bytes);
    }
    let b = repo.get(&format!("/git/blobs/{sha}")).await?;
    let content: String = str_field(&b, "content")?.split_whitespace().collect();
    let bytes = STANDARD
        .decode(content)
        .map_err(|_| Error::Invalid(format!("GitHub の blob {sha} を読み取れません")))?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, &bytes)?;
    Ok(bytes)
}

/// Reads `theme/` at the branch's latest commit.
pub async fn load(ctx: &Context, db: &Db) -> Result<Snapshot> {
    let repo = Repo::open(ctx, db).await?;
    let head = repo.head().await?;
    let (_, theme) = repo.trees(&head).await?;
    let mut files = BTreeMap::new();
    if let Some(tree) = theme {
        let t = repo.get(&format!("/git/trees/{tree}?recursive=1")).await?;
        if t["truncated"] == true {
            return Err(Error::Invalid("theme/ のファイルが多すぎて読み込めません".into()));
        }
        for e in t["tree"].as_array().into_iter().flatten() {
            let path = str_field(e, "path")?;
            // As `zwa_core::theme::read_dir` (the CLI reads the checkout with it).
            let skipped = path.split('/').any(|p| p.starts_with('.'))
                || path.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(GUIDE));
            if e["type"] != "blob" || skipped {
                continue;
            }
            files.insert(path, blob(ctx, &repo, &str_field(e, "sha")?).await?);
            if files.len() > MAX_FILES {
                return Err(Error::Invalid(format!("theme/ のファイル数が多すぎます（上限 {MAX_FILES}）")));
            }
        }
    }
    log::info!("theme: read {} files from {} at {head}", files.len(), repo.name);
    Ok(Snapshot { head, files })
}

/// A change to one file below `theme/`: new contents, or None to delete it.
#[derive(Deserialize)]
pub struct Change {
    pub path: String,
    /// Base64, so images can be saved too.
    pub content: Option<String>,
}

/// Names Windows keeps for devices or changes when writing a file.
fn is_windows_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()));
    device || name.ends_with(['.', ' '])
}

pub(crate) fn check_path(path: &str) -> Result<()> {
    let ok = !path.is_empty()
        && !path.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(GUIDE))
        && path
            .split('/')
            .all(|p| zwa_core::is_safe_segment(p) && !p.starts_with('.') && !is_windows_name(p));
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(format!("テーマのファイル名に使えません: {path}")))
    }
}

/// Commits `changes` on top of the branch. `base` is the commit the editor
/// read; if `theme/` changed on GitHub since then, nothing is saved.
/// Returns the new commit.
pub async fn save(ctx: &Context, db: &Db, base: &str, changes: &[Change], message: &str) -> Result<String> {
    if changes.is_empty() {
        return Err(Error::Invalid("保存する変更がありません".into()));
    }
    for c in changes {
        check_path(&c.path)?;
        if let Some(content) = &c.content {
            check_content(&c.path, content)?;
        }
    }
    let repo = Repo::open(ctx, db).await?;
    let head = repo.head().await?;
    let (root, theme_now) = repo.trees(&head).await?;
    if head != base {
        let (_, theme_then) = repo.trees(base).await?;
        if theme_now != theme_then {
            return Err(Error::Invalid(
                "GitHub の theme/ が、読み込んだ後に変更されています（別の PC や VS Code からの push など）。読み込み直してから、もう一度編集してください".into(),
            ));
        }
    }

    let mut entries = Vec::new();
    for c in changes {
        let path = format!("{DIR}/{}", c.path);
        let sha = match &c.content {
            Some(content) => {
                let b = repo.post("/git/blobs", json!({ "content": content, "encoding": "base64" })).await?;
                json!(str_field(&b, "sha")?)
            }
            None => Value::Null,
        };
        entries.push(json!({ "path": path, "mode": "100644", "type": "blob", "sha": sha }));
    }
    let tree = repo.post("/git/trees", json!({ "base_tree": root, "tree": entries })).await?;
    let commit = repo
        .post(
            "/git/commits",
            json!({ "message": message, "tree": str_field(&tree, "sha")?, "parents": [head] }),
        )
        .await?;
    let sha = str_field(&commit, "sha")?;
    // Not forced: a push between reading the head and here makes this fail
    // instead of dropping that push.
    repo.gh
        .call(
            Method::PATCH,
            &format!("/repos/{}/git/refs/heads/{}", repo.name, repo.branch),
            Some(json!({ "sha": sha, "force": false })),
        )
        .await?;
    log::info!("theme: committed {} change(s) to {} as {sha}", changes.len(), repo.name);
    Ok(sha)
}

/// When `theme/` last changed on the branch (ISO 8601), for the count of
/// changes not on the site yet. None when it has never had a commit.
pub async fn last_changed(ctx: &Context, db: &Db) -> Result<Option<String>> {
    let repo = Repo::open(ctx, db).await?;
    let commits = repo
        .get(&format!("/commits?sha={}&path={DIR}&per_page=1", repo.branch))
        .await?;
    Ok(commits[0]["commit"]["committer"]["date"].as_str().map(String::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_that_leave_the_theme_are_refused() {
        for ok in ["base.html", "img/bg.png", "fonts/a b.woff2", "icons/console.svg"] {
            assert!(check_path(ok).is_ok(), "{ok}");
        }
        for bad in ["", "README.md", "/a", "../a", "a/../b", ".git/config", "..\\..\\x.bat", "C:x", "a/nul.png", "a."] {
            assert!(check_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn large_files_are_refused_before_saving() {
        let small = STANDARD.encode(vec![0u8; MAX_FILE_BYTES]);
        let large = STANDARD.encode(vec![0u8; MAX_FILE_BYTES + 1]);
        assert!(check_content("img/icon.png", &small).is_ok());
        assert!(check_content("fonts/a.woff2", &small).is_ok());
        let msg = check_content("img/hero.JPG", &large).unwrap_err().to_string();
        assert!(msg.contains("メディアにアップロード"), "{msg}");
        let msg = check_content("fonts/a.woff2", &large).unwrap_err().to_string();
        assert!(!msg.contains("メディア"), "{msg}");
        assert!(check_content("style.css", "not base64!").is_err());
    }
}
