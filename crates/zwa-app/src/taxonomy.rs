//! Categories (hierarchical) and tags (flat). Authors are edited the same
//! way as tags (their `bio` is sent as `description`).

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::{Db, NOW, check_slug, unique_slug_error};
use crate::error::{Error, Result};

#[derive(Serialize, Deserialize)]
pub struct Category {
    id: i64,
    slug: String,
    name: String,
    description: Option<String>,
    parent_id: Option<i64>,
    sort_order: i64,
    post_count: i64,
}

#[derive(Serialize, Deserialize)]
pub struct Tag {
    id: i64,
    slug: String,
    name: String,
    description: Option<String>,
    post_count: i64,
}

#[derive(Deserialize)]
pub struct TermInput {
    pub id: Option<i64>,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    // Categories only.
    #[serde(default)]
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub sort_order: i64,
}

fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(Error::Invalid("名前を入力してください".into()));
    }
    Ok(())
}

pub async fn categories(db: &Db) -> Result<Vec<Category>> {
    db
        .rows(
            "SELECT c.id, c.slug, c.name, c.description, c.parent_id, c.sort_order,
                    (SELECT COUNT(*) FROM post_categories pc WHERE pc.category_id = c.id) AS post_count
             FROM categories c ORDER BY c.sort_order, c.name",
            &[],
        )
        .await
}

pub async fn category_save(db: &Db, input: TermInput) -> Result<i64> {
    check_name(&input.name)?;
    check_slug(&input.slug)?;

    if let (Some(id), Some(parent)) = (input.id, input.parent_id) {
        // Walk up from the new parent; reaching this category means a cycle.
        let parents: Vec<Category> = db
            .rows(
                "SELECT id, slug, name, description, parent_id, sort_order, 0 AS post_count
                 FROM categories",
                &[],
            )
            .await?;
        let mut cur = Some(parent);
        while let Some(c) = cur {
            if c == id {
                return Err(Error::Invalid(
                    "自分自身や子カテゴリーを親にはできません".into(),
                ));
            }
            cur = parents.iter().find(|p| p.id == c).and_then(|p| p.parent_id);
        }
    }

    let params = [
        json!(input.slug.trim()),
        json!(input.name.trim()),
        json!(input.description.filter(|d| !d.trim().is_empty())),
        json!(input.parent_id),
        json!(input.sort_order),
    ];
    match input.id {
        None => {
            let row = db
                .query(
                    "INSERT INTO categories (slug, name, description, parent_id, sort_order)
                     VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
                    &params,
                )
                .await
                .map_err(unique_slug_error)?
                .results
                .pop();
            row.and_then(|r| r.get("id")?.as_i64())
                .ok_or_else(|| Error::Cloudflare("作成したカテゴリーの ID が取得できません".into()))
        }
        Some(id) => {
            let mut params = params.to_vec();
            params.push(json!(id));
            db.query(
                &format!(
                    "UPDATE categories SET slug = ?1, name = ?2, description = ?3,
                       parent_id = ?4, sort_order = ?5, updated_at = {NOW}
                     WHERE id = ?6"
                ),
                &params,
            )
            .await
            .map_err(unique_slug_error)?;
            Ok(id)
        }
    }
}

/// Children move up to the deleted category's parent.
pub async fn category_delete(db: &Db, id: i64) -> Result<()> {
    db
        .exec(&format!(
            "UPDATE categories SET parent_id = (SELECT parent_id FROM categories WHERE id = {id})
               WHERE parent_id = {id};
             DELETE FROM categories WHERE id = {id};"
        ))
        .await
}

pub async fn tags(db: &Db) -> Result<Vec<Tag>> {
    db
        .rows(
            "SELECT t.id, t.slug, t.name, t.description,
                    (SELECT COUNT(*) FROM post_tags pt WHERE pt.tag_id = t.id) AS post_count
             FROM tags t ORDER BY t.name",
            &[],
        )
        .await
}

pub async fn tag_save(db: &Db, input: TermInput) -> Result<i64> {
    check_name(&input.name)?;
    check_slug(&input.slug)?;
    let params = [
        json!(input.slug.trim()),
        json!(input.name.trim()),
        json!(input.description.filter(|d| !d.trim().is_empty())),
    ];
    match input.id {
        None => {
            let row = db
                .query(
                    "INSERT INTO tags (slug, name, description) VALUES (?1, ?2, ?3) RETURNING id",
                    &params,
                )
                .await
                .map_err(unique_slug_error)?
                .results
                .pop();
            row.and_then(|r| r.get("id")?.as_i64())
                .ok_or_else(|| Error::Cloudflare("作成したタグの ID が取得できません".into()))
        }
        Some(id) => {
            let mut params = params.to_vec();
            params.push(json!(id));
            db.query(
                &format!(
                    "UPDATE tags SET slug = ?1, name = ?2, description = ?3, updated_at = {NOW}
                     WHERE id = ?4"
                ),
                &params,
            )
            .await
            .map_err(unique_slug_error)?;
            Ok(id)
        }
    }
}

pub async fn tag_delete(db: &Db, id: i64) -> Result<()> {
    db
        .query("DELETE FROM tags WHERE id = ?1", &[json!(id)])
        .await?;
    Ok(())
}

pub async fn authors(db: &Db) -> Result<Vec<Tag>> {
    db
        .rows(
            "SELECT a.id, a.slug, a.name, a.bio AS description,
                    (SELECT COUNT(*) FROM posts p WHERE p.author_id = a.id) AS post_count
             FROM authors a ORDER BY a.name",
            &[],
        )
        .await
}

pub async fn author_save(db: &Db, input: TermInput) -> Result<i64> {
    check_name(&input.name)?;
    check_slug(&input.slug)?;
    let params = [
        json!(input.slug.trim()),
        json!(input.name.trim()),
        json!(input.description.filter(|d| !d.trim().is_empty())),
    ];
    match input.id {
        None => {
            let row = db
                .query(
                    "INSERT INTO authors (slug, name, bio) VALUES (?1, ?2, ?3) RETURNING id",
                    &params,
                )
                .await
                .map_err(unique_slug_error)?
                .results
                .pop();
            row.and_then(|r| r.get("id")?.as_i64())
                .ok_or_else(|| Error::Cloudflare("作成した著者の ID が取得できません".into()))
        }
        Some(id) => {
            let mut params = params.to_vec();
            params.push(json!(id));
            db.query(
                &format!(
                    "UPDATE authors SET slug = ?1, name = ?2, bio = ?3, updated_at = {NOW}
                     WHERE id = ?4"
                ),
                &params,
            )
            .await
            .map_err(unique_slug_error)?;
            Ok(id)
        }
    }
}

/// Posts keep existing; their author becomes unset (ON DELETE SET NULL).
pub async fn author_delete(db: &Db, id: i64) -> Result<()> {
    db
        .query("DELETE FROM authors WHERE id = ?1", &[json!(id)])
        .await?;
    Ok(())
}
