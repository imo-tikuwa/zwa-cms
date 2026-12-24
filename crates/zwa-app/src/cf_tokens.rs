//! Cloudflare account API tokens that the app makes for other programs
//! (the GitHub Actions workflow, the API server on another machine): only
//! the permissions publishing needs, never the user's own token.

use serde_json::{Value, json};
use zwa_core::cloudflare::Client;

use crate::error::{Error, Result};

/// Needed on the user's token to make these.
pub const TOKENS_PERMISSION: &str = "Account · Account API Tokens · Edit";

pub struct Token {
    pub id: String,
    pub value: String,
}

fn permission_error(e: zwa_core::Error) -> Error {
    if zwa_core::turnstile::is_permission_error(&e) {
        Error::Invalid(format!(
            "Cloudflare のトークンを作れません。アプリで使っているユーザー API トークンに {TOKENS_PERMISSION} の権限を追加してください（{e}）"
        ))
    } else {
        e.into()
    }
}

fn field(v: &Value, key: &str) -> Result<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| Error::Cloudflare(format!("トークンの応答に {key} がありません")))
}

/// D1, Workers R2 Storage and Workers Scripts edit, plus Turnstile when a
/// site has forms (publishing reads the widget's secret).
pub async fn create(client: &Client, account: &str, name: &str, turnstile: bool) -> Result<Token> {
    let groups: Vec<Value> = client
        .get_json(&format!("/accounts/{account}/tokens/permission_groups"))
        .await
        .map_err(permission_error)?;
    // Names as the API lists them ("Write" is "Edit" in the dashboard).
    let mut wanted = vec![
        ("D1", &["D1 Write"][..]),
        ("Workers R2 Storage", &["Workers R2 Storage Write"][..]),
        ("Workers Scripts", &["Workers Scripts Write"][..]),
    ];
    if turnstile {
        wanted.push(("Turnstile", &["Turnstile Sites Write", "Turnstile Write"][..]));
    }
    let mut ids = Vec::new();
    for (label, names) in &wanted {
        let id = groups
            .iter()
            .find(|g| g["name"].as_str().is_some_and(|n| names.contains(&n)))
            .and_then(|g| g["id"].as_str())
            .ok_or_else(|| Error::Invalid(format!("Cloudflare の権限「{label}」が見つかりません")))?;
        ids.push(json!({ "id": id }));
    }
    let created: Value = client
        .post_json(
            &format!("/accounts/{account}/tokens"),
            json!({
                "name": name,
                "policies": [{
                    "effect": "allow",
                    "resources": { format!("com.cloudflare.api.account.{account}"): "*" },
                    "permission_groups": ids,
                }],
            }),
        )
        .await
        .map_err(permission_error)?;
    Ok(Token {
        id: field(&created, "id")?,
        value: field(&created, "value")?,
    })
}

pub async fn delete(client: &Client, account: &str, id: &str) -> Result<()> {
    match client.delete_json::<Value>(&format!("/accounts/{account}/tokens/{id}")).await {
        Ok(_) => Ok(()),
        // The API answers a delete with no result.
        Err(zwa_core::Error::Cloudflare(m)) if m == "result がありません" => Ok(()),
        Err(e) => Err(e.into()),
    }
}
