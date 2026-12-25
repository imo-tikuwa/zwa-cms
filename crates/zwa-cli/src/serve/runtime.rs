//! The running server's lock and its connection file.
//!
//! `serve.json` in the runtime directory holds what a client needs:
//!
//! ```json
//! { "url": "http://127.0.0.1:41234/", "port": 41234, "token": "...", "pid": 1234 }
//! ```
//!
//! It is created readable by the user only and removed when the server
//! stops. `serve.lock` next to it is held while the server runs, so a
//! second `zwa serve` stops with an error instead of replacing it.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const FILE: &str = "serve.json";
const LOCK: &str = "serve.lock";

fn create_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{} を作れません: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Takes the lock for this user's server; held until the file is dropped.
pub fn lock(dir: &Path) -> Result<File, String> {
    try_lock(dir)?.ok_or_else(|| {
        format!(
            "zwa serve はすでに動いています。接続情報は {} にあります",
            dir.join(FILE).display()
        )
    })
}

/// Like `lock`, but None while a server holds it.
pub fn try_lock(dir: &Path) -> Result<Option<File>, String> {
    create_dir(dir)?;
    let path = dir.join(LOCK);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("{} を開けません: {e}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(format!("{} をロックできません: {e}", path.display())),
    }
}

/// A random bearer token (256 bits, hex).
pub fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("乱数を作れません: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The connection file; removed on drop.
pub struct RuntimeFile {
    pub path: PathBuf,
}

impl RuntimeFile {
    pub fn write(dir: &Path, port: u16, token: &str) -> Result<Self, String> {
        create_dir(dir)?;
        let path = dir.join(FILE);
        // A file left by a crashed server: we hold the lock, so it is stale.
        let _ = std::fs::remove_file(&path);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let json = serde_json::json!({
            "url": format!("http://127.0.0.1:{port}/"),
            "port": port,
            "token": token,
            "pid": std::process::id(),
        });
        let mut file = options
            .open(&path)
            .map_err(|e| format!("{} を作れません: {e}", path.display()))?;
        file.write_all(json.to_string().as_bytes())
            .map_err(|e| format!("{} に書き込めません: {e}", path.display()))?;
        Ok(Self { path })
    }
}

impl Drop for RuntimeFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("zwa-runtime-{name}-{}", std::process::id()))
    }

    #[test]
    fn runtime_file_is_private_and_removed() {
        let dir = temp("file");
        let file = RuntimeFile::write(&dir, 4321, "tok").unwrap();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&file.path).unwrap()).unwrap();
        assert_eq!(json["port"], 4321);
        assert_eq!(json["token"], "tok");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file.path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let path = file.path.clone();
        drop(file);
        assert!(!path.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn second_lock_fails() {
        let dir = temp("lock");
        let first = lock(&dir).unwrap();
        assert!(lock(&dir).is_err());
        drop(first);
        assert!(lock(&dir).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tokens_are_random() {
        let a = new_token().unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, new_token().unwrap());
    }
}
