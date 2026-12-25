//! Cloudflare access and publishing shared by the ZWA CMS desktop app and
//! the `zwa` CLI.

pub mod basic_auth;
pub mod cloudflare;
pub mod d1;
pub mod deploy;
pub mod error;
pub mod images;
pub mod publish_lock;
pub mod published;
pub mod release;
pub mod theme;
pub mod turnstile;

pub use error::{Error, Result};

pub fn mime_from_key(key: &str) -> &'static str {
    match key
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("pdf") => "application/pdf",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Whether `seg` can be one part of a path below a folder without leaving
/// it, on any OS. On Windows `\\` separates folders too, `C:` starts another
/// path, and names of only dots and spaces are read as `.` or `..`; these are
/// refused everywhere, since a site made on one OS is opened on another.
pub fn is_safe_segment(seg: &str) -> bool {
    !seg.chars().all(|c| c == '.' || c == ' ') && !seg.contains(['/', '\\', ':']) && !seg.contains(char::is_control)
}

/// `dir/rel` (`rel` uses `/`), or None when it would escape `dir`.
pub fn safe_join(dir: &std::path::Path, rel: &str) -> Option<std::path::PathBuf> {
    let mut path = dir.to_path_buf();
    for seg in rel.split('/') {
        if !is_safe_segment(seg) {
            return None;
        }
        path.push(seg);
    }
    Some(path)
}

/// Whether `id` can go into an API path as it is. IDs read back from D1 are
/// checked with this, so a changed value cannot point a request elsewhere.
pub fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// An ID or resource name read from D1, checked with [`is_safe_id`].
pub fn checked_id(id: String) -> Result<String> {
    if is_safe_id(&id) {
        Ok(id)
    } else {
        Err(Error::Invalid(format!("D1 に保存されている ID が正しくありません: {id}")))
    }
}

/// Refuses an API path with a `.` or `..` part, also when percent-encoded:
/// the URL parser would resolve it, so the request (perhaps a DELETE) would
/// go to another resource. Media keys and IDs come from D1.
pub fn check_api_path(path: &str) -> Result<()> {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let resolved = path.split('/').any(|seg| {
        let seg = percent_encoding::percent_decode_str(seg).decode_utf8_lossy();
        seg == "." || seg == ".." || seg.contains(char::is_control)
    });
    if resolved || path.contains('\\') {
        return Err(Error::Invalid(format!("不正な API のパスです: {path}")));
    }
    Ok(())
}

/// Writes `bytes` to `dir/rel`, rejecting paths that would escape `dir`.
pub fn write_file(dir: &std::path::Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let path = safe_join(dir, rel).ok_or_else(|| Error::Invalid(format!("不正な出力パスです: {rel}")))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn paths_stay_below_the_folder() {
        let dir = Path::new("out");
        for ok in ["index.html", "posts/こんにちは/index.html", "media/2026/12/a.b.jpg", "a/..b/c", "hello./index.html"] {
            assert!(safe_join(dir, ok).is_some(), "{ok}");
        }
        for bad in [
            "", "/", "/etc/passwd", "a//b", ".", "..", "a/../../b", "a/./b",
            // Windows only, refused everywhere.
            "..\\..\\x.bat", "media/..\\..\\x.bat", "a\\b", "C:/x", "C:\\x", "media/C:x", "a:stream", ".. /x", "... /x", "a/ /b",
            "a\0b", "a\nb",
        ] {
            assert!(safe_join(dir, bad).is_none(), "{bad:?}");
            assert!(write_file(dir, bad, b"x").is_err(), "{bad:?}");
        }
    }

    #[test]
    fn api_paths_are_not_resolved_elsewhere() {
        for ok in ["/accounts/a/r2/buckets/b/objects/media/2026/a%2Ejpg", "/accounts?per_page=50", "/repos/o/r/contents/a..b"] {
            assert!(check_api_path(ok).is_ok(), "{ok}");
        }
        for bad in ["/a/../b", "/a/%2E%2E/b", "/a/%2e./b", "/a/./b", "/a\\..\\b", "/a/.."] {
            assert!(check_api_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ids_cannot_change_the_api_path() {
        assert!(is_safe_id("0x4AAAAAAA_b-c"));
        for bad in ["", "..", "a/b", "../d1/database/x", "a?b", "a%2fb"] {
            assert!(!is_safe_id(bad), "{bad}");
        }
    }
}
