//! What the operations need from the program running them: where files go
//! and how to get the secrets.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::Result;

/// A Cloudflare credential, kept as a tagged JSON value so an OAuth variant
/// (access/refresh token) can be added later without changing callers.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Credential {
    ApiToken { token: String },
}

impl Credential {
    pub fn bearer(&self) -> &str {
        match self {
            Credential::ApiToken { token } => token,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Credential::ApiToken { .. } => "api_token",
        }
    }
}

/// Read access to the secrets. The desktop app keeps them in the OS
/// keychain (encrypted while its lock is on).
pub trait Secrets: Send + Sync {
    fn cloudflare(&self) -> Result<Option<Credential>>;
    /// The GitHub token for a site, keyed by its D1 database ID.
    fn github_token(&self, d1_database_id: &str) -> Result<Option<String>>;
}

pub struct Context {
    /// Holds `settings.json`, the sites registered on this machine.
    pub config_dir: PathBuf,
    /// Downloaded media, resized images, GitHub blobs.
    pub cache_dir: PathBuf,
    /// Build output (`sites/<D1 database ID>/<name>`).
    pub data_dir: PathBuf,
    pub secrets: Box<dyn Secrets>,
    /// Sites whose migrations were checked in this session.
    pub(crate) migrated: Mutex<HashSet<String>>,
}

impl Context {
    pub fn new(
        config_dir: PathBuf,
        cache_dir: PathBuf,
        data_dir: PathBuf,
        secrets: Box<dyn Secrets>,
    ) -> Self {
        Self {
            config_dir,
            cache_dir,
            data_dir,
            secrets,
            migrated: Mutex::default(),
        }
    }

    pub fn credential(&self) -> Result<Credential> {
        self.secrets.cloudflare()?.ok_or(crate::Error::NotSignedIn)
    }

    /// A Cloudflare API client for the signed-in credential.
    pub fn client(&self) -> Result<zwa_core::cloudflare::Client> {
        Ok(zwa_core::cloudflare::Client::new(self.credential()?.bearer()))
    }
}
