//! Redirects when a published post's URL changes, as the editor does when
//! it saves (`src/PostEditor.tsx`): the live URL (as of the last publish)
//! forwards to the new one, redirects to the live URL follow it, the post's
//! own URL is never a redirect's source (e.g. after changing the slug
//! back), and redirects to the URL saved before (not yet on the site)
//! follow the post.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;
use zwa_site::PostData;

use crate::db::Db;
use crate::error::Result;
use crate::posts::{self, Post, PostInput};
use crate::redirects::{self, Redirect, RedirectInput};

#[derive(Debug, PartialEq)]
enum Op {
    Delete(i64),
    /// Point an existing redirect at the new URL.
    Repoint(i64),
    /// Add (or replace, with the ID) the redirect from the live URL.
    Forward { id: Option<i64>, from: String },
}

/// What saving changes, given the redirects before it.
fn plan(list: &[Redirect], to: &str, before: Option<&str>, live: Option<&str>, forward: bool) -> Vec<Op> {
    let mut ops: Vec<Op> = list.iter().filter(|r| r.from_path == to).map(|r| Op::Delete(r.id)).collect();
    if let Some(before) = before.filter(|b| *b != to && Some(*b) != live) {
        ops.extend(
            list.iter()
                .filter(|r| r.to_path == before && r.from_path != to)
                .map(|r| Op::Repoint(r.id)),
        );
    }
    let Some(moved) = live.filter(|l| *l != to) else {
        return ops;
    };
    let in_place = list.iter().any(|r| r.from_path == moved && r.to_path == to)
        && !list.iter().any(|r| r.to_path == moved && r.from_path != moved);
    if forward && !in_place {
        ops.push(Op::Forward {
            id: list.iter().find(|r| r.from_path == moved).map(|r| r.id),
            from: moved.to_string(),
        });
        ops.extend(
            list.iter()
                .filter(|r| r.to_path == moved && r.from_path != to)
                .map(|r| Op::Repoint(r.id)),
        );
    }
    ops
}

/// A redirect that saving added or removed.
#[derive(Serialize, Debug, PartialEq)]
pub struct Change {
    pub from_path: String,
    pub to_path: String,
}

#[derive(Serialize, Default)]
pub struct Changes {
    pub added: Vec<Change>,
    pub removed: Vec<Change>,
}

/// The paths of posts on the site, read without their bodies.
async fn path_of(db: &Db, id: i64) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct Setting {
        key: String,
        value: String,
    }
    let settings: BTreeMap<String, String> = db
        .rows::<Setting>(
            "SELECT key, value FROM settings WHERE key IN (?1, ?2)",
            &[json!(zwa_site::keys::PERMALINK_POST), json!(zwa_site::keys::UTC_OFFSET)],
        )
        .await?
        .into_iter()
        .map(|s| (s.key, s.value))
        .collect();
    let posts: Vec<PostData> = db
        .rows(
            "SELECT id, type, status, slug, '' AS title, '' AS body, body_format, NULL AS excerpt,
                    parent_id, sort_order, published_at, updated_at
             FROM posts WHERE type = 'page' OR id = ?1",
            &[json!(id)],
        )
        .await?;
    let refs: Vec<&PostData> = posts.iter().collect();
    Ok(posts
        .iter()
        .find(|p| p.id == id)
        .map(|p| zwa_site::urls::path_for(&settings, &refs, p)))
}

/// Saves a post and, when it is published, updates the redirects as the
/// editor does. `forward` is the editor's "forward from the old URL" switch
/// (on by default there).
pub async fn save(db: &Db, input: PostInput, forward: bool) -> Result<(Post, Changes)> {
    let (before, live) = match input.id {
        Some(id) => (path_of(db, id).await?, posts::get(db, id).await?.live_path),
        None => (None, None),
    };
    let post = posts::save(db, input).await?;
    let mut changes = Changes::default();
    if post.status != "published" {
        return Ok((post, changes));
    }
    let Some(to) = path_of(db, post.id).await? else {
        return Ok((post, changes));
    };
    let list = redirects::list(db).await?;
    let find = |id: i64| list.iter().find(|r| r.id == id).unwrap();
    for op in plan(&list, &to, before.as_deref(), live.as_deref(), forward) {
        match op {
            Op::Delete(id) => {
                redirects::delete(db, id).await?;
                let r = find(id);
                changes.removed.push(Change { from_path: r.from_path.clone(), to_path: r.to_path.clone() });
            }
            Op::Repoint(id) => {
                let r = find(id);
                redirects::save(
                    db,
                    RedirectInput { id: Some(id), from_path: r.from_path.clone(), to_path: to.clone(), status_code: r.status_code },
                )
                .await?;
                changes.added.push(Change { from_path: r.from_path.clone(), to_path: to.clone() });
            }
            Op::Forward { id, from } => {
                redirects::save(db, RedirectInput { id, from_path: from.clone(), to_path: to.clone(), status_code: 301 })
                    .await?;
                changes.added.push(Change { from_path: from, to_path: to.clone() });
            }
        }
    }
    Ok((post, changes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: i64, from: &str, to: &str) -> Redirect {
        Redirect { id, from_path: from.into(), to_path: to.into(), status_code: 301 }
    }

    #[test]
    fn slug_changed_after_publish() {
        // Live at /posts/a/, saved as /posts/b/.
        assert_eq!(
            plan(&[], "/posts/b/", Some("/posts/a/"), Some("/posts/a/"), true),
            vec![Op::Forward { id: None, from: "/posts/a/".into() }]
        );
        // The switch off: nothing.
        assert_eq!(plan(&[], "/posts/b/", Some("/posts/a/"), Some("/posts/a/"), false), vec![]);
        // Older redirects to the live URL follow.
        let list = [r(1, "/old/", "/posts/a/")];
        assert_eq!(
            plan(&list, "/posts/b/", Some("/posts/a/"), Some("/posts/a/"), true),
            vec![Op::Forward { id: None, from: "/posts/a/".into() }, Op::Repoint(1)]
        );
    }

    #[test]
    fn changed_twice_before_publish() {
        // a (live) -> b saved already with a redirect a -> b; now c.
        let list = [r(1, "/posts/a/", "/posts/b/")];
        assert_eq!(
            plan(&list, "/posts/c/", Some("/posts/b/"), Some("/posts/a/"), true),
            vec![Op::Repoint(1), Op::Forward { id: Some(1), from: "/posts/a/".into() }]
        );
        // Saved again without changes: the redirect is in place.
        assert_eq!(plan(&list, "/posts/b/", Some("/posts/b/"), Some("/posts/a/"), true), vec![]);
    }

    #[test]
    fn slug_changed_back() {
        // b -> a again: the redirect a -> b would loop, so it goes.
        let list = [r(1, "/posts/a/", "/posts/b/")];
        assert_eq!(plan(&list, "/posts/a/", Some("/posts/b/"), Some("/posts/a/"), true), vec![Op::Delete(1)]);
    }
}
