//! Where `zwa serve` keeps its files. XDG directories, each overridable:
//!
//! - config: `ZWA_CONFIG_DIR`, else `$XDG_CONFIG_HOME/zwa` (`~/.config/zwa`)
//! - cache: `ZWA_CACHE_DIR`, else `$XDG_CACHE_HOME/zwa` (`~/.cache/zwa`)
//! - data (build output): `ZWA_DATA_DIR`, else `$XDG_DATA_HOME/zwa`
//!   (`~/.local/share/zwa`)
//! - runtime (connection file, lock): `ZWA_RUNTIME_DIR`, else
//!   `$XDG_RUNTIME_DIR/zwa`, else `$XDG_STATE_HOME/zwa`
//!   (`~/.local/state/zwa`)
//!
//! `zwa serve --config-dir` and `--runtime-dir` take precedence over all of
//! these.

use std::path::PathBuf;

pub struct Dirs {
    pub config: PathBuf,
    pub cache: PathBuf,
    pub data: PathBuf,
    pub runtime: PathBuf,
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn home() -> Result<PathBuf, String> {
    var("HOME")
        .or_else(|| var("USERPROFILE"))
        .ok_or_else(|| "ホームディレクトリがわかりません（HOME を設定してください）".into())
}

fn pick(own: &str, xdg: &str, fallback: &[&str]) -> Result<PathBuf, String> {
    if let Some(p) = var(own) {
        return Ok(p);
    }
    if let Some(p) = var(xdg) {
        return Ok(p.join("zwa"));
    }
    let mut p = home()?;
    for seg in fallback {
        p.push(seg);
    }
    Ok(p.join("zwa"))
}

impl Dirs {
    pub fn from_env() -> Result<Self, String> {
        let config = pick("ZWA_CONFIG_DIR", "XDG_CONFIG_HOME", &[".config"])?;
        let runtime = match var("ZWA_RUNTIME_DIR").or_else(|| var("XDG_RUNTIME_DIR").map(|p| p.join("zwa"))) {
            Some(p) => p,
            None => pick("ZWA_RUNTIME_DIR", "XDG_STATE_HOME", &[".local", "state"])?,
        };
        Ok(Self {
            cache: pick("ZWA_CACHE_DIR", "XDG_CACHE_HOME", &[".cache"])?,
            data: pick("ZWA_DATA_DIR", "XDG_DATA_HOME", &[".local", "share"])?,
            config,
            runtime,
        })
    }
}
