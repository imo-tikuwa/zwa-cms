//! GitHub tokens on this PC, one per site, kept in a single keychain entry
//! as `{d1_database_id: token}` (encrypted while the app lock is on).

use std::collections::BTreeMap;

use crate::error::{Error, Result};

const SERVICE: &str = "zwa-cms";
const ENTRY: &str = "github";

pub(crate) fn entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(SERVICE, ENTRY)?)
}

fn load_all() -> Result<BTreeMap<String, String>> {
    match entry()?.get_password() {
        Ok(stored) => Ok(serde_json::from_str(&crate::lock::open(stored)?)?),
        Err(keyring::Error::NoEntry) => Ok(BTreeMap::new()),
        Err(e) => Err(e.into()),
    }
}

fn save_all(tokens: &BTreeMap<String, String>) -> Result<()> {
    if tokens.is_empty() {
        return match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        };
    }
    entry()?.set_password(&crate::lock::seal(&serde_json::to_string(tokens)?)?)?;
    Ok(())
}

pub fn load(site: &str) -> Result<Option<String>> {
    Ok(load_all()?.remove(site))
}

/// The site's token, or an error asking for one.
pub fn require(site: &str) -> Result<String> {
    load(site)?.ok_or_else(|| {
        Error::Invalid("この PC に GitHub のトークンが登録されていません。「サイト情報」→「GitHub」で登録してください".into())
    })
}

pub fn save(site: &str, token: &str) -> Result<()> {
    let mut all = load_all()?;
    all.insert(site.to_string(), token.trim().to_string());
    save_all(&all)
}

pub fn delete(site: &str) -> Result<()> {
    let mut all = load_all()?;
    if all.remove(site).is_some() {
        save_all(&all)?;
    }
    Ok(())
}
