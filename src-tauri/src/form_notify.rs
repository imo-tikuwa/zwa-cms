//! Where a contact form's submissions are announced (Discord, Slack, any
//! webhook). The site's Worker sends them (`zwa-core/src/notify.js`); the
//! app stores the targets and sends tests built by the same script.

use std::time::Duration;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::AppHandle;

use crate::db::Db;
use crate::error::{Error, Result};

const MAX_TARGETS: usize = 10;
const MAX_HEADERS: usize = 10;
const MAX_BODY: usize = 10_000;

#[derive(Serialize, Deserialize)]
pub struct Target {
    id: String,
    kind: String,
    url: String,
    enabled: bool,
    /// Field IDs left out of the message.
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    headers: Vec<Header>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    body: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Header {
    name: String,
    value: String,
}

fn kind_name(kind: &str) -> &str {
    match kind {
        "discord" => "Discord",
        "slack" => "Slack",
        _ => "Webhook",
    }
}

/// An https URL; Discord and Slack ones on their webhook hosts.
fn check_url(kind: &str, url: &str) -> Result<()> {
    let name = kind_name(kind);
    let parsed = Url::parse(url.trim())
        .ok()
        .filter(|u| u.scheme() == "https" && u.host_str().is_some())
        .ok_or_else(|| {
            Error::Invalid(format!(
                "{name} の URL は https:// から始まる URL を入力してください"
            ))
        })?;
    let host = parsed.host_str().unwrap_or_default();
    let ok = match kind {
        "discord" => {
            matches!(
                host,
                "discord.com" | "discordapp.com" | "ptb.discord.com" | "canary.discord.com"
            ) && parsed.path().starts_with("/api/webhooks/")
        }
        "slack" => host == "hooks.slack.com",
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "{name} の Webhook の URL ではありません。{name} でコピーした URL を貼り付けてください"
        )))
    }
}

fn check_header(h: &Header) -> Result<()> {
    let name = h.name.trim();
    let token = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c));
    if !token {
        return Err(Error::Invalid(format!(
            "ヘッダーの名前「{name}」は使えません"
        )));
    }
    if ["host", "content-length"].contains(&name.to_ascii_lowercase().as_str()) {
        return Err(Error::Invalid(format!("{name} ヘッダーは指定できません")));
    }
    if h.value.contains(['\r', '\n']) {
        return Err(Error::Invalid(format!(
            "{name} ヘッダーの値に改行は使えません"
        )));
    }
    Ok(())
}

fn validate(targets: &[Target]) -> Result<()> {
    if targets.len() > MAX_TARGETS {
        return Err(Error::Invalid(format!("通知先は {MAX_TARGETS} 件までです")));
    }
    for t in targets {
        if !["discord", "slack", "webhook"].contains(&t.kind.as_str())
            || t.id.is_empty()
            || t.id.len() > 16
            || !t.id.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(Error::Invalid("不正な通知先です".into()));
        }
        check_url(&t.kind, &t.url)?;
        if t.headers.len() > MAX_HEADERS {
            return Err(Error::Invalid(format!(
                "ヘッダーは {MAX_HEADERS} 個までです"
            )));
        }
        t.headers.iter().try_for_each(check_header)?;
        if t.kind == "webhook" && t.body.as_ref().is_none_or(|b| b.trim().is_empty()) {
            return Err(Error::Invalid("Webhook のペイロードを入力してください".into()));
        }
        if t.body.as_ref().is_some_and(|b| b.len() > MAX_BODY) {
            return Err(Error::Invalid(
                "ペイロードのテンプレートが長すぎます".into(),
            ));
        }
    }
    Ok(())
}

/// Takes effect at once: the Worker reads them on each submission.
#[tauri::command]
pub async fn form_set_notify(app: AppHandle, id: i64, targets: Vec<Target>) -> Result<()> {
    validate(&targets)?;
    let targets: Vec<Target> = targets
        .into_iter()
        .map(|t| Target {
            url: t.url.trim().to_string(),
            // A webhook picks its fields in the payload instead.
            exclude: if t.kind == "webhook" { Vec::new() } else { t.exclude },
            headers: if t.kind == "webhook" {
                t.headers
            } else {
                Vec::new()
            },
            body: if t.kind == "webhook" { t.body } else { None },
            ..t
        })
        .collect();
    Db::open(&app)?
        .query(
            "UPDATE forms SET notify = ?1 WHERE id = ?2",
            &[json!(serde_json::to_string(&targets)?), json!(id)],
        )
        .await?;
    Ok(())
}

/// Sends one request built by `notify.js` in the app; the error carries the
/// response so a wrong URL or token shows what the service said.
#[tauri::command]
pub async fn form_notify_test(
    kind: String,
    url: String,
    headers: Vec<Header>,
    body: String,
) -> Result<()> {
    check_url(&kind, &url)?;
    headers.iter().try_for_each(check_header)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let mut req = client.post(url.trim()).body(body);
    for h in &headers {
        req = req.header(h.name.trim(), &h.value);
    }
    let res = req
        .send()
        .await
        .map_err(|e| Error::Invalid(format!("送信できませんでした: {e}")))?;
    let status = res.status();
    if status.is_success() {
        return Ok(());
    }
    let text: String = res
        .text()
        .await
        .unwrap_or_default()
        .chars()
        .take(500)
        .collect();
    Err(Error::Invalid(format!(
        "{} が {status} を返しました: {text}",
        kind_name(&kind)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert!(check_url("discord", "https://discord.com/api/webhooks/1/abc").is_ok());
        assert!(check_url("discord", "https://example.com/api/webhooks/1/abc").is_err());
        assert!(check_url("slack", "https://hooks.slack.com/services/T/B/x").is_ok());
        assert!(check_url("slack", "http://hooks.slack.com/services/T/B/x").is_err());
        assert!(check_url("webhook", "https://example.com/hook").is_ok());
        assert!(check_url("webhook", "ftp://example.com/").is_err());
    }

    #[test]
    fn headers() {
        let h = |n: &str, v: &str| Header {
            name: n.into(),
            value: v.into(),
        };
        assert!(check_header(&h("Authorization", "Bearer x")).is_ok());
        assert!(check_header(&h("Bad Name", "x")).is_err());
        assert!(check_header(&h("Host", "x")).is_err());
        assert!(check_header(&h("X-A", "a\nb")).is_err());
    }
}
