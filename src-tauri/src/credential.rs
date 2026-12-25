//! Cloudflare credentials stored in the OS keychain (encrypted while the app
//! lock is on, see `lock`), and the keychain as the secret store of
//! `zwa_app`.

pub use zwa_app::Credential;

use crate::error::{Error, Result};

const SERVICE: &str = "zwa-cms";
const ENTRY: &str = "cloudflare";

pub(crate) fn entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(SERVICE, ENTRY)?)
}

pub fn load() -> Result<Option<Credential>> {
    match entry()?.get_password() {
        Ok(stored) => Ok(Some(serde_json::from_str(&crate::lock::open(stored)?)?)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn save(credential: &Credential) -> Result<()> {
    entry()?.set_password(&crate::lock::seal(&serde_json::to_string(credential)?)?)?;
    Ok(())
}

pub fn delete() -> Result<()> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub struct Keychain;

impl zwa_app::Secrets for Keychain {
    fn cloudflare(&self) -> zwa_app::Result<Option<Credential>> {
        load().map_err(to_app)
    }

    fn github_token(&self, d1_database_id: &str) -> zwa_app::Result<Option<String>> {
        crate::github::token::load(d1_database_id).map_err(to_app)
    }
}

fn to_app(e: Error) -> zwa_app::Error {
    match e {
        Error::Locked => zwa_app::Error::Locked,
        Error::Invalid(m) => zwa_app::Error::Invalid(m),
        Error::Json(e) => zwa_app::Error::Json(e),
        e => zwa_app::Error::Secrets(e.to_string()),
    }
}
