//! `zwa serve`: a local HTTP API for running sites without the desktop app,
//! for scripts and agents on the same machine.
//!
//! - Listens on 127.0.0.1 at a random port; every request needs
//!   `Authorization: Bearer <token>`.
//! - The port and token are written to a runtime file only the user can
//!   read (`runtime::path`); clients read them from there.
//! - One server per user (a file lock). It is not resident: it exits after
//!   a while without requests (`--idle-minutes`, 0 = never) or on Ctrl-C,
//!   and removes the runtime file.
//! - Sites and secrets come from the config directory (`dirs`):
//!   `settings.json` (the registered sites, as in the app) and
//!   `secrets.json` (mode 0600).

mod api;
pub mod config;
mod dirs;
mod plans;
mod runtime;
mod secrets;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

pub const USAGE: &str =
    "  zwa serve   [--idle-minutes <分>] [--config-dir <フォルダ>] [--runtime-dir <フォルダ>]";

struct Args {
    idle_minutes: u64,
    config_dir: Option<std::path::PathBuf>,
    runtime_dir: Option<std::path::PathBuf>,
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut idle_minutes = 30;
    let mut config_dir = None;
    let mut runtime_dir = None;
    let mut it = args;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--idle-minutes" => {
                idle_minutes = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--idle-minutes には分を数字で指定してください")?;
            }
            "--config-dir" => config_dir = Some(it.next().ok_or("--config-dir の値がありません")?.into()),
            "--runtime-dir" => runtime_dir = Some(it.next().ok_or("--runtime-dir の値がありません")?.into()),
            _ => return Err(format!("不明な引数です: {arg}")),
        }
    }
    Ok(Args {
        idle_minutes,
        config_dir,
        runtime_dir,
    })
}

/// Errors are printed to stderr, as `log` lines from the shared crates are.
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{}] {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

pub async fn main(args: impl Iterator<Item = String>) -> ExitCode {
    let args = match parse_args(args) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}\n\n使い方:\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let _ = log::set_logger(&StderrLog).map(|()| log::set_max_level(log::LevelFilter::Info));
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("エラー: {e}");
            ExitCode::FAILURE
        }
    }
}

/// For `zwa update`: the server's lock, so no server runs while the binary
/// is replaced (and none starts meanwhile). None while one runs.
pub fn lock_for_update(runtime_dir: Option<std::path::PathBuf>) -> Result<Option<std::fs::File>, String> {
    let dir = match runtime_dir {
        Some(d) => d,
        None => dirs::Dirs::from_env()?.runtime,
    };
    runtime::try_lock(&dir)
}

/// `kill` (SIGTERM) stops the server as Ctrl-C does, so the runtime file
/// is removed then too.
async fn terminate() {
    #[cfg(unix)]
    if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        s.recv().await;
        return;
    }
    std::future::pending::<()>().await
}

async fn run(args: Args) -> Result<(), String> {
    let mut dirs = dirs::Dirs::from_env()?;
    if let Some(d) = args.config_dir {
        dirs.config = d;
    }
    if let Some(d) = args.runtime_dir {
        dirs.runtime = d;
    }
    let _lock = runtime::lock(&dirs.runtime)?;
    let token = runtime::new_token()?;
    let ctx = zwa_app::Context::new(
        dirs.config.clone(),
        dirs.cache.clone(),
        dirs.data.clone(),
        Box::new(secrets::FileSecrets::new(dirs.config.join(secrets::FILE))),
    );
    let state = Arc::new(api::State::new(ctx, token.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("待ち受けを始められません: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let runtime_file = runtime::RuntimeFile::write(&dirs.runtime, addr.port(), &token)?;
    eprintln!("zwa serve: http://{addr}/ で待ち受けています。接続情報: {}", runtime_file.path.display());

    let idle = (args.idle_minutes > 0).then(|| Duration::from_secs(args.idle_minutes * 60));
    let shutdown = {
        let state = state.clone();
        async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => eprintln!("zwa serve: 終了します"),
                _ = terminate() => eprintln!("zwa serve: 終了します"),
                _ = state.idle_for(idle) => eprintln!("zwa serve: {} 分間リクエストがなかったので終了します", args.idle_minutes),
            }
        }
    };
    let result = axum::serve(listener, api::router(state.clone()))
        .with_graceful_shutdown(shutdown)
        .await
        .map_err(|e| e.to_string());
    // A publish keeps going after its client has gone; stopping now would
    // leave the site half sent.
    if state.is_publishing() {
        eprintln!("zwa serve: 公開が終わるまで待ちます。もう一度 Ctrl-C で中断します");
        tokio::select! {
            _ = state.publishing_done() => {}
            _ = tokio::signal::ctrl_c() => eprintln!("zwa serve: 公開を中断しました"),
        }
    }
    drop(runtime_file);
    result
}
