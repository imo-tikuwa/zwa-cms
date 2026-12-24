//! Secrets for `zwa serve`, read from `secrets.json` in the config
//! directory on every use (so a token can be replaced without a restart):
//!
//! ```json
//! {
//!   "cloudflare": { "kind": "api_token", "token": "..." },
//!   "github": { "<D1 database ID>": "github_pat_..." }
//! }
//! ```
//!
//! On Unix the file must be readable by its owner only (mode 0600); it is
//! not read otherwise.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;
use zwa_app::{Credential, Error, Result, Secrets};

pub const FILE: &str = "secrets.json";

#[derive(Deserialize, Default)]
struct File {
    cloudflare: Option<Credential>,
    #[serde(default)]
    github: BTreeMap<String, String>,
}

pub struct FileSecrets {
    path: PathBuf,
}

impl FileSecrets {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn read(&self) -> Result<File> {
        let bytes = match std::fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(File::default()),
            Err(e) => return Err(Error::Secrets(format!("{} を読めません: {e}", self.path.display()))),
        };
        check_mode(&self.path)?;
        serde_json::from_slice(&bytes)
            .map_err(|e| Error::Secrets(format!("{} の形式が正しくありません: {e}", self.path.display())))
    }
}

#[cfg(unix)]
fn check_mode(path: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    if mode & 0o077 != 0 {
        return Err(Error::Secrets(format!(
            "{} を自分以外も読める設定になっているため、読みません。chmod 600 で権限を絞ってください",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_mode(_: &std::path::Path) -> Result<()> {
    Ok(())
}

impl Secrets for FileSecrets {
    fn cloudflare(&self) -> Result<Option<Credential>> {
        Ok(self.read()?.cloudflare)
    }

    fn github_token(&self, d1_database_id: &str) -> Result<Option<String>> {
        Ok(self.read()?.github.remove(d1_database_id))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn refuses_a_readable_file() {
        let dir = std::env::temp_dir().join(format!("zwa-secrets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        std::fs::write(&path, r#"{"cloudflare":{"kind":"api_token","token":"t"},"github":{"db":"g"}}"#).unwrap();
        let secrets = FileSecrets::new(path.clone());

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(secrets.cloudflare().is_err());

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(secrets.cloudflare().unwrap().unwrap().bearer(), "t");
        assert_eq!(secrets.github_token("db").unwrap().as_deref(), Some("g"));
        assert_eq!(secrets.github_token("other").unwrap(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
