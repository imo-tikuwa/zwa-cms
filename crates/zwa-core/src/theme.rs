//! Theme folders: reading and checking them. A site's theme lives in
//! `theme/` of its GitHub repository; files there override the built-in
//! theme's.

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::{Error, Result};

const MAX_FILES: usize = 300;
const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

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
