//! `zwa update`: replaces this binary with the newest release from the
//! public repository's GitHub releases.
//!
//! Nothing happens on its own: `--check` only tells, and `zwa update` is
//! run on purpose. The download is checked against the release's `.sha256`
//! and the new binary must answer `--version` before it takes the place of
//! the old one, which is kept next to it (`zwa.old`) for `--rollback`.
//! While `zwa serve` runs, nothing is replaced.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sha2::{Digest, Sha256};
use zwa_core::release;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "  zwa update [--check | --rollback] [--runtime-dir <フォルダ>]";

pub async fn main(args: impl Iterator<Item = String>) -> ExitCode {
    let mut check = false;
    let mut rollback = false;
    let mut runtime_dir = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => check = true,
            "--rollback" => rollback = true,
            "--runtime-dir" => match args.next() {
                Some(d) => runtime_dir = Some(PathBuf::from(d)),
                None => return usage("--runtime-dir の値がありません"),
            },
            _ => return usage(&format!("不明な引数です: {arg}")),
        }
    }
    if check && rollback {
        return usage("--check と --rollback は一緒に使えません");
    }
    let result = if check {
        run_check().await
    } else if rollback {
        run_rollback(runtime_dir)
    } else {
        run_update(runtime_dir).await
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("エラー: {e}");
            ExitCode::FAILURE
        }
    }
}

fn usage(msg: &str) -> ExitCode {
    eprintln!("{msg}\n\n使い方:\n{USAGE}");
    ExitCode::from(2)
}

/// The release file for this OS and CPU, if one is built.
fn asset_name(tag: &str) -> Option<String> {
    cfg!(all(target_os = "linux", target_arch = "x86_64")).then(|| format!("zwa-{tag}-x86_64-linux.tar.gz"))
}

async fn latest() -> Result<release::Release, String> {
    release::latest()
        .await
        .map_err(|e| format!("GitHub の Release を確認できません: {e}"))?
        .ok_or_else(|| "GitHub に Release が見つかりません".to_string())
}

async fn run_check() -> Result<(), String> {
    let latest = latest().await?;
    if release::is_newer(&latest.version, VERSION) {
        println!("新しい版があります: {}", latest.version);
        println!("今の版: {VERSION}");
        println!("{}", latest.url);
        if asset_name(&latest.tag).is_some() {
            println!("更新するには zwa update を実行してください");
        } else {
            println!("この OS・CPU 向けの zwa は配布していないため、zwa update では更新できません");
        }
    } else {
        println!("最新の版です: {VERSION}");
    }
    Ok(())
}

/// Holds `zwa serve`'s lock while the binary is replaced.
fn no_server(runtime_dir: Option<PathBuf>) -> Result<Option<std::fs::File>, String> {
    #[cfg(feature = "serve")]
    {
        match crate::serve::lock_for_update(runtime_dir)? {
            Some(lock) => Ok(Some(lock)),
            None => Err("zwa serve が動いています。止めてから、もう一度実行してください".into()),
        }
    }
    #[cfg(not(feature = "serve"))]
    {
        let _ = runtime_dir;
        Ok(None)
    }
}

fn this_binary() -> Result<PathBuf, String> {
    std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| format!("実行中の zwa の場所が分かりません: {e}"))
}

fn old_path(exe: &Path) -> PathBuf {
    let name = exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "zwa".into());
    exe.with_file_name(format!("{name}.old"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The `zwa` binary inside the release archive.
fn extract(archive: &[u8]) -> Result<Vec<u8>, String> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let entries = tar.entries().map_err(|e| format!("ダウンロードしたファイルを展開できません: {e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("ダウンロードしたファイルを展開できません: {e}"))?;
        let is_zwa = entry.header().entry_type().is_file()
            && entry.path().ok().and_then(|p| p.file_name().map(|n| n == "zwa")).unwrap_or(false);
        if is_zwa {
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|e| format!("ダウンロードしたファイルを展開できません: {e}"))?;
            return Ok(bytes);
        }
    }
    Err("ダウンロードしたファイルに zwa が入っていません".into())
}

/// The version a binary reports with `--version` ("zwa 0.4.0" → "0.4.0").
fn version_of(binary: &Path) -> Result<String, String> {
    let out = std::process::Command::new(binary)
        .arg("--version")
        .output()
        .map_err(|e| format!("{} を実行できません: {e}", binary.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let version = text.trim().strip_prefix("zwa ").unwrap_or_default().to_string();
    if out.status.success() && release::numbers(&version).is_some() {
        Ok(version)
    } else {
        Err(format!("{} が版を返しません", binary.display()))
    }
}

fn write_executable(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let _ = std::fs::remove_file(path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o755);
    }
    use std::io::Write;
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

async fn run_update(runtime_dir: Option<PathBuf>) -> Result<(), String> {
    let exe = this_binary()?;
    let _lock = no_server(runtime_dir)?;
    let latest = latest().await?;
    if !release::is_newer(&latest.version, VERSION) {
        println!("最新の版です: {VERSION}");
        return Ok(());
    }
    let name = asset_name(&latest.tag).ok_or_else(|| {
        format!("この OS・CPU 向けの zwa は配布していません。{} を確認してください", latest.url)
    })?;
    let find = |n: &str| {
        latest
            .assets
            .iter()
            .find(|a| a.name == n)
            .ok_or_else(|| format!("Release に {n} がありません: {}", latest.url))
    };
    let archive_asset = find(&name)?;
    let sum_asset = find(&format!("{name}.sha256"))?;

    println!("{VERSION} から {} に更新します", latest.version);
    println!("ダウンロード中: {name}（{} MB）", archive_asset.size.div_ceil(1024 * 1024));
    let archive = release::download(&archive_asset.url)
        .await
        .map_err(|e| format!("{name} をダウンロードできません: {e}"))?;
    let sums = release::download(&sum_asset.url)
        .await
        .map_err(|e| format!("{name}.sha256 をダウンロードできません: {e}"))?;
    let expected = String::from_utf8_lossy(&sums)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if expected.is_empty() || sha256_hex(&archive) != expected {
        return Err(format!("{name} の SHA-256 が {name}.sha256 と一致しません。更新をやめました"));
    }
    println!("SHA-256 を照合しました");
    let binary = extract(&archive)?;

    let old = install(&exe, &binary, &latest.version)?;
    println!("{} に更新しました", latest.version);
    println!("元の版は {} に残しています。戻すには zwa update --rollback を実行してください", old.display());
    Ok(())
}

/// Puts `binary` in place of `exe` once it reports `version`, keeping the
/// old one as `zwa.old`. Returns that path. On any failure `exe` is left as
/// it was.
fn install(exe: &Path, binary: &[u8], version: &str) -> Result<PathBuf, String> {
    // Next to the current binary, so the final rename stays on one file system.
    let new = exe.with_file_name(".zwa.new");
    write_executable(&new, binary).map_err(|e| {
        format!(
            "{} に書き込めません: {e}。zwa を置いたフォルダに書き込める権限で実行してください",
            new.parent().unwrap_or(Path::new(".")).display()
        )
    })?;
    match version_of(&new) {
        Ok(v) if v == version => {}
        Ok(v) => {
            let _ = std::fs::remove_file(&new);
            return Err(format!("ダウンロードした zwa の版が {v} で、{version} ではありません。更新をやめました"));
        }
        Err(e) => {
            let _ = std::fs::remove_file(&new);
            return Err(format!("ダウンロードした zwa を実行できないため、更新をやめました: {e}"));
        }
    }
    let old = old_path(exe);
    if let Err(e) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("{} を {} に移せません: {e}", exe.display(), old.display()));
    }
    if let Err(e) = std::fs::rename(&new, exe) {
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&new);
        return Err(format!("新しい zwa を置けなかったため、元の版のままです: {e}"));
    }
    Ok(old)
}

/// Swaps the binary with `zwa.old`; running it again swaps back.
fn run_rollback(runtime_dir: Option<PathBuf>) -> Result<(), String> {
    let exe = this_binary()?;
    let old = old_path(&exe);
    if !old.exists() {
        return Err(format!("戻せる版がありません。{} がありません", old.display()));
    }
    let _lock = no_server(runtime_dir)?;
    let version = version_of(&old).map_err(|e| format!("元の版を実行できないため、戻しませんでした: {e}"))?;
    let swap = exe.with_file_name(".zwa.swap");
    let _ = std::fs::remove_file(&swap);
    std::fs::rename(&exe, &swap).map_err(|e| format!("{} を移せません: {e}", exe.display()))?;
    if let Err(e) = std::fs::rename(&old, &exe) {
        let _ = std::fs::rename(&swap, &exe);
        return Err(format!("元の版を置けなかったため、今の版のままです: {e}"));
    }
    std::fs::rename(&swap, &old).map_err(|e| format!("{} を {} に移せません: {e}", swap.display(), old.display()))?;
    println!("{version} に戻しました");
    println!("戻す前の版 {VERSION} は {} にあります", old.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (path, bytes) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(&mut header, path, *bytes).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn finds_the_binary_in_the_release_archive() {
        let a = archive(&[("zwa-v0.4.0-x86_64-linux/LICENSE", b"MIT"), ("zwa-v0.4.0-x86_64-linux/zwa", b"bin")]);
        assert_eq!(extract(&a).unwrap(), b"bin");
        let a = archive(&[("zwa-v0.4.0-x86_64-linux/LICENSE", b"MIT")]);
        assert!(extract(&a).is_err());
    }

    #[cfg(unix)]
    fn fake(version: &str) -> Vec<u8> {
        format!("#!/bin/sh\necho zwa {version}\n").into_bytes()
    }

    #[cfg(unix)]
    #[test]
    fn installs_only_a_binary_that_answers_with_the_version() {
        let dir = std::env::temp_dir().join(format!("zwa-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("zwa");
        write_executable(&exe, &fake("0.3.0")).unwrap();

        // Wrong version, or not runnable: nothing changes.
        assert!(install(&exe, &fake("0.3.9"), "0.4.0").is_err());
        assert!(install(&exe, b"\x7fELF broken", "0.4.0").is_err());
        assert_eq!(version_of(&exe).unwrap(), "0.3.0");
        assert!(!old_path(&exe).exists() && !dir.join(".zwa.new").exists());

        let old = install(&exe, &fake("0.4.0"), "0.4.0").unwrap();
        assert_eq!(version_of(&exe).unwrap(), "0.4.0");
        assert_eq!(version_of(&old).unwrap(), "0.3.0");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_files() {
        assert_eq!(old_path(Path::new("/usr/local/bin/zwa")), Path::new("/usr/local/bin/zwa.old"));
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert_eq!(asset_name("v0.4.0").as_deref(), Some("zwa-v0.4.0-x86_64-linux.tar.gz"));
        }
    }
}
