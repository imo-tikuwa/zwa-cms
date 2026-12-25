//! A small GitHub REST client (no SDK).

use reqwest::{Method, StatusCode};
use serde_json::Value;

use crate::error::{Error, Result};

pub const API: &str = "https://api.github.com";

pub struct GitHub {
    pub http: reqwest::Client,
    pub token: String,
}

impl GitHub {
    pub fn new(token: &str) -> Self {
        Self {
            // Without these, a request that is never answered waits forever.
            http: reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(30))
                .read_timeout(std::time::Duration::from_secs(120))
                .build()
                .expect("HTTP client"),
            token: token.trim().to_string(),
        }
    }

    pub async fn send(&self, method: Method, path: &str, body: Option<Value>) -> Result<(StatusCode, Value)> {
        zwa_core::check_api_path(path)?;
        let mut req = self
            .http
            .request(method, format!("{API}{path}"))
            .bearer_auth(&self.token)
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .header("user-agent", "zwa-cms");
        if let Some(body) = body {
            req = req.json(&body);
        }
        let res = req.send().await?;
        let status = res.status();
        let text = res.text().await?;
        let value = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        Ok((status, value))
    }

    /// `GET /user` with the token's expiry (GitHub's header, when it has one).
    pub async fn user(&self) -> Result<(StatusCode, Value, Option<String>)> {
        let res = self
            .http
            .get(format!("{API}/user"))
            .bearer_auth(&self.token)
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
        Ok((status, body, expires_at))
    }

    /// Like `send`, but any status other than 2xx is an error.
    pub async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
        let (status, value) = self.send(method, path, body).await?;
        if status.is_success() {
            Ok(value)
        } else {
            Err(api_error(status, &value))
        }
    }
}

pub fn api_error(status: StatusCode, body: &Value) -> Error {
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .map(String::from)
        .unwrap_or_else(|| body.to_string());
    Error::Invalid(format!("GitHub API エラー（HTTP {status}）: {message}"))
}

pub fn str_field(v: &Value, key: &str) -> Result<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| Error::Invalid(format!("GitHub の応答に {key} がありません")))
}

