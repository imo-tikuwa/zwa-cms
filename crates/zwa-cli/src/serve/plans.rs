//! Approved publish plans. `POST .../publish/plan` builds the site and
//! records its fingerprint here; `POST .../publish` with the plan's ID
//! publishes only if the build is still the same.
//!
//! Plans are kept in `plans.json` in the data directory (readable by the
//! user only), so one made before the server stopped for being idle still
//! works after it is started again, until it expires.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// How long a plan can wait for approval.
pub const LIFETIME_SECS: u64 = 24 * 60 * 60;
const KEEP_EXPIRED_SECS: u64 = 7 * 24 * 60 * 60;
const FILE: &str = "plans.json";

#[derive(Serialize, Deserialize, Clone)]
struct Record {
    id: String,
    site: String,
    fingerprint: String,
    /// Unix time, seconds.
    expires_at: u64,
    used: bool,
}

/// Why a plan cannot be used; `code` is part of the API.
#[derive(Debug, PartialEq)]
pub enum PlanError {
    NotFound,
    Expired,
    Used,
    OtherSite,
}

impl PlanError {
    pub fn code(&self) -> &'static str {
        match self {
            PlanError::NotFound => "plan_not_found",
            PlanError::Expired => "plan_expired",
            PlanError::Used => "plan_used",
            PlanError::OtherSite => "plan_other_site",
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            PlanError::NotFound => "その plan_id はありません。もう一度確認（dry-run）してください",
            PlanError::Expired => "その plan_id は期限が切れています。もう一度確認（dry-run）してください",
            PlanError::Used => "その plan_id はもう公開に使われています。もう一度確認（dry-run）してください",
            PlanError::OtherSite => "その plan_id は別のサイトのものです",
        }
    }
}

pub struct Plans {
    path: PathBuf,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

impl Plans {
    pub fn new(data_dir: &std::path::Path) -> Self {
        Self { path: data_dir.join(FILE) }
    }

    fn read(&self) -> Vec<Record> {
        std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn write(&self, records: &[Record]) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_vec(records).map_err(|e| e.to_string())?;
        let tmp = self.path.with_extension("tmp");
        {
            use std::io::Write;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut f = options.open(&tmp).map_err(|e| e.to_string())?;
            f.write_all(&json).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }

    /// Records a plan; returns its ID and when it expires (Unix seconds).
    pub fn create(&self, site: &str, fingerprint: &str) -> Result<(String, u64), String> {
        let now = now();
        // Expired plans are kept a while, to answer "expired" rather than
        // "not found".
        let mut records: Vec<Record> = self
            .read()
            .into_iter()
            .filter(|r| r.expires_at + KEEP_EXPIRED_SECS > now)
            .collect();
        let id = super::runtime::new_token()?[..32].to_string();
        let expires_at = now + LIFETIME_SECS;
        records.push(Record {
            id: id.clone(),
            site: site.to_string(),
            fingerprint: fingerprint.to_string(),
            expires_at,
            used: false,
        });
        self.write(&records)?;
        Ok((id, expires_at))
    }

    /// The fingerprint of a plan that can still be used for `site`.
    pub fn check(&self, id: &str, site: &str) -> Result<String, PlanError> {
        let record = self.read().into_iter().find(|r| r.id == id).ok_or(PlanError::NotFound)?;
        if record.site != site {
            return Err(PlanError::OtherSite);
        }
        if record.used {
            return Err(PlanError::Used);
        }
        if record.expires_at <= now() {
            return Err(PlanError::Expired);
        }
        Ok(record.fingerprint)
    }

    /// After a successful publish: the plan cannot be used again.
    pub fn mark_used(&self, id: &str) -> Result<(), String> {
        let mut records = self.read();
        for r in records.iter_mut().filter(|r| r.id == id) {
            r.used = true;
        }
        self.write(&records)
    }

    #[cfg(test)]
    fn expire(&self, id: &str) {
        let mut records = self.read();
        for r in records.iter_mut().filter(|r| r.id == id) {
            r.expires_at = 0;
        }
        self.write(&records).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle() {
        let dir = std::env::temp_dir().join(format!("zwa-plans-{}", std::process::id()));
        let plans = Plans::new(&dir);
        let (id, expires_at) = plans.create("site", "fp").unwrap();
        assert!(expires_at > now());
        assert_eq!(plans.check(&id, "site"), Ok("fp".into()));
        assert_eq!(plans.check(&id, "other"), Err(PlanError::OtherSite));
        assert_eq!(plans.check("nope", "site"), Err(PlanError::NotFound));

        // Survives a restart: a new store over the same file.
        let again = Plans::new(&dir);
        assert_eq!(again.check(&id, "site"), Ok("fp".into()));

        again.mark_used(&id).unwrap();
        assert_eq!(plans.check(&id, "site"), Err(PlanError::Used));

        let (id2, _) = plans.create("site", "fp2").unwrap();
        plans.expire(&id2);
        assert_eq!(plans.check(&id2, "site"), Err(PlanError::Expired));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
