#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("Cloudflare API エラー: {0}")]
    Cloudflare(String),
    #[error("通信エラー: {}", http_message(.0))]
    Http(#[from] reqwest::Error),
    #[error("ファイルの操作に失敗しました: {0}")]
    Io(#[from] std::io::Error),
    #[error("データの変換に失敗しました: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A reqwest error with its causes: its own message is often only
/// "error sending request", and the reason (a certificate, a refused
/// connection) is further down the chain.
pub fn http_message(e: &reqwest::Error) -> String {
    let mut out = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(cause) = source {
        let text = cause.to_string();
        if !out.contains(&text) {
            out.push_str(": ");
            out.push_str(&text);
        }
        source = cause.source();
    }
    out
}
