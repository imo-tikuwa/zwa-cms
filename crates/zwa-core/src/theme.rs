//! Theme folders: reading and checking them. A site's theme lives in
//! `theme/` of its GitHub repository; files there override the built-in
//! theme's.

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::{Error, Result};

const MAX_FILES: usize = 300;
const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// A short digest of a theme's files (paths and contents), recorded when the
/// site is published, so a theme changed and changed back does not count as
/// a change. The app (files from GitHub) and the CLI (the checkout) read the
/// same files, so they get the same value.
pub fn fingerprint(files: &BTreeMap<String, Vec<u8>>) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (path, bytes) in files {
        h.update((path.len() as u64).to_le_bytes());
        h.update(path.as_bytes());
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    h.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// The built-in theme as files, for a fresh copy to edit.
pub fn default_files() -> BTreeMap<String, Vec<u8>> {
    zwa_site::DEFAULT_THEME
        .iter()
        .map(|(name, source)| (name.to_string(), source.as_bytes().to_vec()))
        .collect()
}

/// Reads a theme folder. Hidden files and folders and README.md are
/// skipped; paths use `/`.
pub fn read_dir(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('.') || name.eq_ignore_ascii_case("README.md") {
                continue;
            }
            if path.is_dir() {
                walk(&path, root, out)?;
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if std::fs::metadata(&path)?.len() > MAX_FILE_BYTES {
                return Err(Error::Invalid(format!(
                    "10MB を超えるファイルがあります: {rel}"
                )));
            }
            out.insert(rel, std::fs::read(&path)?);
            if out.len() > MAX_FILES {
                return Err(Error::Invalid(format!(
                    "ファイル数が多すぎます（上限 {MAX_FILES}）"
                )));
            }
        }
        Ok(())
    }
    if !root.is_dir() {
        return Err(Error::Invalid(format!(
            "フォルダが見つかりません: {}",
            root.display()
        )));
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out)?;
    Ok(out)
}

/// Rejects an empty theme or templates that do not compile.
pub fn check(files: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    if files.is_empty() {
        return Err(Error::Invalid("フォルダにファイルがありません".into()));
    }
    zwa_site::check_theme(files).map_err(|e| Error::Invalid(e.to_string()))
}

#[cfg(test)]
mod fingerprint_tests {
    use super::*;

    #[test]
    fn same_files_same_fingerprint() {
        let a = BTreeMap::from([("style.css".to_string(), b"a".to_vec()), ("base.html".to_string(), b"b".to_vec())]);
        let mut b = a.clone();
        assert_eq!(fingerprint(&a), fingerprint(&b));
        b.insert("style.css".into(), b"c".to_vec());
        assert_ne!(fingerprint(&a), fingerprint(&b));
        // Moving bytes between the path and the contents changes it too.
        let c = BTreeMap::from([("ab".to_string(), b"c".to_vec())]);
        let d = BTreeMap::from([("a".to_string(), b"bc".to_vec())]);
        assert_ne!(fingerprint(&c), fingerprint(&d));
        assert_eq!(fingerprint(&BTreeMap::new()).len(), 32);
    }
}
