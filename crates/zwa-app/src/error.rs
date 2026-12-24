#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("サインインしていません")]
    NotSignedIn,
    #[error("アプリがロックされています。Windows Hello で解除してください")]
    Locked,
    #[error("{0}")]
    Invalid(String),
    #[error("Cloudflare API エラー: {0}")]
    Cloudflare(String),
    /// What was checked before changed since (e.g. a publish plan).
    #[error("{0}")]
    Changed(String),
    /// From the secret store; the message is complete as it is.
    #[error("{0}")]
    Secrets(String),
    #[error("通信エラー: {}", zwa_core::error::http_message(.0))]
    Http(#[from] reqwest::Error),
    #[error("設定ファイルの操作に失敗しました: {0}")]
    Io(#[from] std::io::Error),
    #[error("データの変換に失敗しました: {0}")]
    Json(#[from] serde_json::Error),
}

impl From<zwa_core::Error> for Error {
    fn from(e: zwa_core::Error) -> Self {
        match e {
            zwa_core::Error::Invalid(m) => Error::Invalid(m),
            zwa_core::Error::Cloudflare(m) => Error::Cloudflare(m),
            zwa_core::Error::Http(e) => Error::Http(e),
            zwa_core::Error::Io(e) => Error::Io(e),
            zwa_core::Error::Json(e) => Error::Json(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
